"""Loopback acceptance test for the Goodwin Server and Station binaries."""
import argparse
import io
import json
import os
import shlex
import sqlite3
import subprocess
import sys
import tempfile
import time
import wave
from contextlib import ExitStack, closing
from pathlib import Path

from panel_pairing import certificate, free_port, start, stop


def wait_for(predicate, description=None):
    deadline = time.monotonic() + 40
    while time.monotonic() < deadline:
        if predicate():
            return
        time.sleep(.05)
    raise TimeoutError(f"Timed out waiting for {description or predicate.__name__}")


def record_wave(root):
    with wave.open(io.BytesIO(sys.stdin.buffer.read()), "rb") as sound:
        pcm = sound.readframes(sound.getnframes())
        assert sound.getsampwidth() == 2 and any(pcm), "Expected a non-silent PCM16 alarm"
        assert len(pcm) == sound.getnframes() * sound.getnchannels() * sound.getsampwidth()
    with (root / "sounds").open("ab") as output:
        output.write(b"!")
    wait_for(lambda: (root / "release-player").exists())


def recorder(root):
    script = str(Path(__file__).resolve())
    if os.name == "nt":
        wrapper = root / "player.cmd"
        wrapper.write_text(f'@"{sys.executable}" "{script}" --record "{root}"\n')
    else:
        wrapper = root / "player"
        wrapper.write_text("#!/bin/sh\nexec " + shlex.join([sys.executable, script, "--record", str(root)]) + "\n")
        wrapper.chmod(0o700)
    return wrapper


def check(bin_dir):
    suffix = ".exe" if os.name == "nt" else ""
    server, speaker = (bin_dir / (name + suffix) for name in ("goodwin-server", "goodwin"))
    with tempfile.TemporaryDirectory() as temp, ExitStack() as stack:
        root = Path(temp)
        host_dir, station_dir = root / "server", root / "station"

        def cli(command, *args):
            return subprocess.check_output([server, command, host_dir, *args], text=True, timeout=10).strip()

        certificate(root)
        cli("init")
        home = cli("home", "Home")
        room = cli("room", home, "Kitchen")
        invite = cli("invite", home, room, "Mini")
        port = free_port()
        address = f"127.0.0.1:{port}"
        host_args = ["serve", host_dir, address, root / "cert.pem", root / "key.pem"]
        host = start(stack, server, host_args, port)
        subprocess.run([speaker, "setup", station_dir], check=True)
        subprocess.run([speaker, "pair-server", station_dir, "wss://" + address, home, root / "cert.pem"],
                       input=invite + "\n", text=True, check=True, timeout=15)
        device = json.loads(cli("devices", home))[0]["id"]
        station_port = free_port()
        station_args = ["serve", station_dir, f"127.0.0.1:{station_port}"]
        env = dict(os.environ, GOODWIN_APLAY=str(recorder(root)))
        sounds = root / "sounds"
        sounds.touch()
        release = root / "release-player"
        station = start(stack, speaker, station_args, station_port, env)

        for count, expected in enumerate(("completed", "unknown"), 1):
            operation = f"timer-{count}"
            command = cli("play-alarm", home, device, operation, "90")
            wait_for(lambda: sounds.stat().st_size == count)
            # The output consumed the WAV. The player's exit gates the completion write.
            stop(host)
            if expected == "completed":
                release.touch()

                def receipt_saved():
                    with closing(sqlite3.connect(station_dir / "home-alarm-receipts.sqlite3")) as db:
                        return db.execute("SELECT status FROM receipts WHERE id=?", (command,)).fetchone() == ("completed",)

                wait_for(receipt_saved)
            station.kill()
            station.wait(timeout=10)
            release.touch()
            host = start(stack, server, host_args, port)
            assert cli("play-alarm", home, device, operation, "90") == command
            station = start(stack, speaker, station_args, station_port, env)
            wait_for(lambda: json.loads(cli("command", home, command))["status"] == expected)
            assert sounds.stat().st_size == count
            release.unlink()
            print(f"PASS recovered {expected} after both processes restarted, one playback", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--bin-dir", type=Path, default=Path("target/debug"))
    parser.add_argument("--record", type=Path)
    args = parser.parse_args()
    if args.record:
        record_wave(args.record)
    else:
        check(args.bin_dir.resolve())
