"""Exercise home timer routing and receipt recovery with two loopback Stations."""
import argparse
import json
import os
import secrets
import sqlite3
import ssl
import subprocess
import tempfile
from contextlib import ExitStack, closing
from http.cookiejar import CookieJar
from pathlib import Path
from urllib.request import HTTPCookieProcessor, HTTPSHandler, Request, build_opener

from alarm_recovery import recorder, wait_for
from panel_pairing import certificate, free_port, start, stop


class Station:
    def __init__(self, binary, directory):
        self.binary = binary
        self.directory = directory
        subprocess.run([binary, "setup", directory], check=True, timeout=15)
        self.port = free_port()
        self.env = dict(os.environ, GOODWIN_APLAY=str(recorder(directory)))
        self.sounds = directory / "sounds"
        self.sounds.touch()
        self.release = directory / "release-player"
        self.release.touch()

    def serve(self, stack):
        args = ["serve", self.directory, f"127.0.0.1:{self.port}"]
        return start(stack, self.binary, args, self.port, self.env)


def check(bin_dir):
    suffix = ".exe" if os.name == "nt" else ""
    server, speaker = (bin_dir / (name + suffix) for name in ("goodwin-server", "goodwin"))
    with tempfile.TemporaryDirectory() as temp, ExitStack() as stack:
        root = Path(temp)
        host_dir = root / "server"
        certificate(root)
        cert = root / "cert.pem"
        port = free_port()
        address = f"127.0.0.1:{port}"
        host_args = ["serve", host_dir, address, cert, root / "key.pem"]

        def cli(command, *args):
            return subprocess.check_output([server, command, host_dir, *args], text=True, timeout=10).strip()

        cli("init")
        home = cli("home", "Home")
        host = start(stack, server, host_args, port)
        client = build_opener(HTTPSHandler(context=ssl.create_default_context(cafile=cert)),
                              HTTPCookieProcessor(CookieJar()))

        def api(path, body=None, expected=200):
            data = json.dumps(body).encode() if body is not None else None
            request = Request(f"https://{address}{path}", data, {"Content-Type": "application/json"})
            with client.open(request, timeout=10) as response:
                assert response.status == expected, (path, response.status, expected)
                return json.load(response) if response.status != 204 else None

        password = secrets.token_urlsafe(24)
        api("/api/setup", {"password": password, "confirmation": password}, 204)
        # The panel provisions the first owner. Add a second member to the test home.
        with closing(sqlite3.connect(host_dir / "homes.sqlite3")) as db, db:
            db.execute("INSERT INTO users (id,password_hash) VALUES (2,'unused')")
            db.execute("INSERT INTO memberships (home,user_id) VALUES (?,2)", (home,))

        home_path = f"/api/homes/{home}"
        timers_path = home_path + "/timers"

        def enroll(name):
            room = cli("room", home, name)
            station = Station(speaker, root / name)
            invite = cli("invite", home, room, name)
            subprocess.run([speaker, "pair-server", station.directory, "wss://" + address, home, cert],
                           input=invite + "\n", text=True, check=True, timeout=15)
            return station, room, station.serve(stack)

        kitchen, kitchen_room, kitchen_process = enroll("Kitchen")
        living, living_room, living_process = enroll("Living room")

        def devices():
            return {d["roomId"]: d for d in api(home_path)["devices"]}

        def both_online():
            paired = devices()
            return (paired.keys() == {kitchen_room, living_room}
                    and all(d["inventoryLive"] for d in paired.values()))

        wait_for(both_online)
        paired = devices()
        kitchen_id, living_id = paired[kitchen_room]["id"], paired[living_room]["id"]

        def status(timer):
            return next(t["status"] for t in api(timers_path)["timers"] if t["id"] == timer["id"])

        def wait_for_completion(timer):
            wait_for(lambda: status(timer) == "completed", f"timer {timer['id']} to complete")

        def counts(kitchen_count, living_count):
            actual = (kitchen.sounds.stat().st_size, living.sounds.stat().st_size)
            expected = (kitchen_count, living_count)
            assert actual == expected, f"Kitchen and living room playback counts: expected {expected}, got {actual}"

        def request(operation, **options):
            return {"operation": operation, "origin": kitchen_id, "seconds": 5, **options}

        other = api(timers_path, request("other-member"), 201)
        cli("presence", home, "2", living_id)
        assert status(other) == "scheduled"
        wait_for_completion(other)
        counts(1, 0)
        print("PASS another member in the living room leaves the alarm in the kitchen", flush=True)

        fixed = api(timers_path, request("explicit-kitchen", room=kitchen_room), 201)
        cli("presence", home, "1", living_id)
        assert status(fixed) == "scheduled"
        wait_for_completion(fixed)
        counts(2, 0)
        print("PASS the explicit kitchen alarm stays there after the owner moves", flush=True)

        cli("presence", home, "1", kitchen_id)
        living.release.unlink()
        follow_request = request("follow-owner")
        follow = api(timers_path, follow_request, 201)
        cli("presence", home, "1", living_id)
        assert status(follow) == "scheduled"
        wait_for(lambda: living.sounds.stat().st_size > 0, "the living room to receive the follow-me WAV")
        counts(2, 1)
        assert status(follow) == "started"

        # The player has consumed the WAV. Disconnect before it can return success.
        stop(host)
        living.release.touch()

        def receipt_saved():
            with closing(sqlite3.connect(living.directory / "home-alarm-receipts.sqlite3")) as db:
                return db.execute("SELECT status FROM receipts").fetchall() == [("completed",)]

        wait_for(receipt_saved)
        stop(living_process)
        stop(kitchen_process)
        start(stack, server, host_args, port)
        assert status(follow) == "started"
        kitchen.serve(stack)
        living.serve(stack)
        wait_for(both_online)
        wait_for_completion(follow)
        assert api(timers_path, follow_request) == follow
        # Give both reconnected Stations another opportunity to pick up a duplicate.
        last_poll = {room: d["lastSeen"] for room, d in devices().items()}

        def both_polled_again():
            paired = devices()
            return all(paired[room]["inventoryLive"] and paired[room]["lastSeen"] > last_poll[room]
                       for room in (kitchen_room, living_room))

        wait_for(both_polled_again)
        counts(2, 1)
        assert all(status(timer) == "completed" for timer in (other, fixed, follow))
        print("PASS follow-me rang once in the living room and recovered after all three processes restarted", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin-dir", type=Path, default=Path("target/debug"))
    check(parser.parse_args().bin_dir.resolve())
