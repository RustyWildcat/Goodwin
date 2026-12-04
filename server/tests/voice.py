"""Two paired Station processes with loopback microphones, players and a PCM worker."""
import argparse
import json
import os
import queue
import shlex
import socketserver
import struct
import subprocess
import sys
import tempfile
import threading
from contextlib import ExitStack
from pathlib import Path
from urllib.error import HTTPError
from urllib.request import Request, urlopen

from alarm_recovery import wait_for
from panel_pairing import certificate, free_port, start


def varint(number):
    result = bytearray()
    while number >= 128:
        result.append((number & 127) | 128)
        number >>= 7
    result.append(number)
    return bytes(result)


def field(number, data):
    return varint(number * 8 + 2) + varint(len(data)) + data


class Microphone(socketserver.BaseRequestHandler):
    def handle(self):
        samples = queue.Queue()
        self.server.samples = samples
        try:
            while True:
                try:
                    pcm = samples.get(timeout=.05)
                except queue.Empty:
                    pcm = bytes(640)
                channel = field(2, b"vqe_0") + field(3, pcm)
                frame = field(158, field(1, channel))
                self.request.sendall(struct.pack("<I", len(frame)) + frame)
        except OSError:
            pass


def record(directory):
    with tempfile.NamedTemporaryFile(dir=directory, suffix=".pcm", delete=False, buffering=0) as out:
        while chunk := sys.stdin.buffer.read(960):
            out.write(chunk)


def worker(root):
    pcm = sys.stdin.buffer.read()
    tag = max(sample for (sample,) in struct.iter_unpack("<h", pcm))
    sample = struct.pack("<h", tag)
    sys.stdout.buffer.write(sample * 4800)
    sys.stdout.buffer.flush()
    wait_for(lambda: (root / f"release-{tag}").exists())
    sys.stdout.buffer.write(struct.pack("<h", -tag) * 4800)
    sys.stdout.buffer.flush()
    (root / f"finished-{tag}").touch()


class Station:
    def __init__(self, stack, binary, root, name, address, home, invite):
        self.dir = root / name
        subprocess.run([binary, "setup", self.dir, "open"], check=True, timeout=15)
        subprocess.run([binary, "pair-server", self.dir, "wss://" + address, home, root / "cert.pem"],
                       input=invite + "\n", text=True, check=True, timeout=15)
        config_path = self.dir / "config.json"
        config = json.loads(config_path.read_bytes())
        config["settings"]["transcription_gain"] = 2.0
        config_path.write_text(json.dumps(config), encoding="utf-8")
        self.mic = stack.enter_context(socketserver.ThreadingTCPServer(("127.0.0.1", 0), Microphone))
        self.mic.daemon_threads = True
        threading.Thread(target=self.mic.serve_forever, daemon=True).start()
        stack.callback(self.mic.shutdown)
        args = [sys.executable, str(Path(__file__).resolve()), "--record", str(self.dir)]
        if os.name == "nt":
            player = self.dir / "player.cmd"
            player.write_text("@" + subprocess.list2cmdline(args) + "\n")
        else:
            player = self.dir / "player"
            player.write_text("#!/bin/sh\nexec " + shlex.join(args) + '\n')
            player.chmod(0o700)
        self.port = free_port()
        env = dict(os.environ, GOODWIN_APLAY=str(player), GOODWIN_MICROPHONE=f"127.0.0.1:{self.mic.server_address[1]}")
        start(stack, binary, ["serve", self.dir, f"127.0.0.1:{self.port}"], self.port, env)
        wait_for(lambda: self.api("home-server")["state"] == "online" and self.api("state")["microphone"])

    def api(self, path, body=None, method=None):
        data = json.dumps(body).encode() if body is not None else None
        request = Request(f"http://127.0.0.1:{self.port}/api/{path}", data,
                          {"Content-Type": "application/json"}, method=method)
        with urlopen(request, timeout=5) as response:
            if response.status != 204:
                return json.load(response)

    def say(self, sample):
        # A square wave distinguishable from the constant reply, including
        # after the interruption detector downsamples the microphone to 2 kHz.
        period = struct.pack("<h", sample) * 16 + struct.pack("<h", -sample) * 16
        self.mic.samples.put(period * 100 + bytes(640 * 36))

    def audio(self):
        return [file.read_bytes() for file in self.dir.glob("*.pcm")]

    def heard(self, sample):
        return any(struct.pack("<h", sample) * 100 in audio for audio in self.audio())


def check(bin_dir):
    suffix = ".exe" if os.name == "nt" else ""
    server, station = (bin_dir / (name + suffix) for name in ("goodwin-server", "goodwin"))
    with tempfile.TemporaryDirectory() as temp, ExitStack() as stack:
        root = Path(temp)
        directory = root / "server"
        certificate(root)

        def cli(command, *args):
            return subprocess.check_output([server, command, directory, *args], text=True, timeout=10).strip()

        cli("init")
        home = cli("home", "Home")
        port = free_port()
        address = f"127.0.0.1:{port}"
        start(stack, server, ["serve", directory, address, root / "cert.pem", root / "key.pem",
                              "--voice-worker", sys.executable, Path(__file__).resolve(), "--worker", root], port)

        def enroll(name):
            room = cli("room", home, name)
            return Station(stack, station, root, name, address, home, cli("invite", home, room, name))

        kitchen, living = enroll("Kitchen"), enroll("Living")
        kitchen.api("test", {"mode": "manual"})
        kitchen.api("settings/microphone", {"muted": True}, "PUT")
        assert kitchen.api("state")["last"]["error"] == "microphone_muted"
        try:
            kitchen.api("test", {"mode": "manual"})
        except HTTPError as error:
            assert error.code == 409 and json.load(error)["error"] == "microphone_muted"
        else:
            raise AssertionError("Muted Station accepted an activation")
        kitchen.api("settings/microphone", {"muted": False}, "PUT")
        wait_for(lambda: kitchen.api("state")["microphone"], "local microphone to reopen")
        for speaker in (kitchen, living):
            speaker.api("test", {"mode": "manual"})
        kitchen.say(500)
        living.say(700)
        wait_for(lambda: kitchen.heard(1000) and living.heard(1400), "both replies at their origin")

        kitchen.say(900)
        wait_for(lambda: kitchen.heard(1800), "a new reply after speech interrupted the kitchen player")
        (root / "release-1000").touch()
        assert living.api("state")["active"]["stage"] == "playing"

        # Revocation breaks only the kitchen's authenticated socket. The final
        # chunk from its worker cannot be delivered on the expired lease.
        device = next(d for d in json.loads(cli("devices", home)) if d["name"] == "Kitchen")
        cli("revoke", home, device["id"])
        (root / "release-1800").touch()
        wait_for(lambda: kitchen.api("state")["active"] is None, "kitchen request to terminate")
        assert kitchen.api("state")["last"]["error"] in ("provider_unavailable", "provider_failed")
        assert living.api("state")["active"]["stage"] == "playing"
        (root / "release-1400").touch()
        wait_for(lambda: living.api("state")["active"] is None, "living room playback to finish")
        assert living.api("state")["last"]["error"] is None
        assert living.api("state")["last_voice"]["home_server"] == "wss://" + address
        assert living.audio() == [struct.pack("<h", 1400) * 4800 + struct.pack("<h", -1400) * 4800]
        assert not kitchen.heard(-1000) and not kitchen.heard(-1800) and not kitchen.heard(1400)
        assert not (root / "finished-1000").exists(), "interrupted worker outlived its turn"
        print("PASS independent replies, kitchen speech interruption, late audio and disconnect isolation")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--bin-dir", type=Path, default=Path("target/debug"))
    parser.add_argument("--worker", type=Path)
    parser.add_argument("--record", type=Path)
    args = parser.parse_args()
    if args.worker:
        worker(args.worker)
    elif args.record:
        record(args.record)
    else:
        check(args.bin_dir)
