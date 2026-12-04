"""Exercise the headless runner with a prepared image and the real emulator."""

import argparse
import hashlib
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import time


def scenario(mode):
    marker = "/data/goodwin-kuyase-test"
    result = subprocess.check_output(
        ["adb", "shell", f"if test -f {marker}; then echo dirty; else touch {marker} && echo clean; fi"],
        text=True,
    )
    if result.strip() != "clean":
        raise RuntimeError(f"unexpected guest data: {result!r}")
    print("TEST_PORTS", os.environ["ANDROID_SERIAL"].split(":")[-1],
          os.environ["ADB_SERVER_SOCKET"].split(":")[-1], os.environ["GOODWIN_BRIDGE_PORT"], flush=True)
    if mode == "timeout":
        time.sleep(120)
    return 37 if mode == "fail" else 0


def checksum(image):
    with image.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").digest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--image", type=Path, required=True)
    parser.add_argument("--package", type=Path)
    args = parser.parse_args()
    runner = [sys.executable, Path(__file__).with_name("test-kuyase.py")]
    if args.package:
        runner += ["--package", args.package]
    original = checksum(args.image)
    with tempfile.TemporaryDirectory() as directory:
        # Check only directories created by this suite.
        env = dict(os.environ, TMPDIR=directory, TEMP=directory, TMP=directory)

        def verify(arguments, expected):
            result = subprocess.run(runner + arguments, env=env, capture_output=True,
                                    text=True, errors="replace", timeout=210)
            if result.returncode != expected:
                raise RuntimeError(f"expected exit {expected}, got {result.returncode}\n{result.stdout}{result.stderr}")
            assert not list(Path(directory).glob("goodwin-kuyase-*")), "temporary run directory survived"
            return result

        invalid = Path(directory) / "invalid.ext4"
        invalid.write_bytes(bytes(2048))
        invalid_run = verify(["--image", invalid], 125)
        assert "superblock" in invalid_run.stderr and "Booting" not in invalid_run.stdout

        # A readable superblock with no guest init must never reach ADB readiness.
        with args.image.open("rb") as source:
            header = bytearray(source.read(2048))
        invalid.write_bytes(header)
        truncated = verify(["--image", invalid], 125)
        assert "truncated" in truncated.stderr
        with invalid.open("r+b") as stream:
            stream.truncate(args.image.stat().st_size)
        boot = verify(["--image", invalid, "--boot-timeout", "1"], 124)
        assert "ADB readiness timed out" in boot.stderr
        print("preflight and boot timeout passed", flush=True)

        for mode, expected in (("pass", 0), ("fail", 37), ("timeout", 124)):
            result = verify(["--image", args.image, "--scenario-timeout", "3" if mode == "timeout" else "60",
                             "--", sys.executable, __file__, "--guest-test", mode], expected)
            ports = next(line for line in result.stdout.splitlines() if line.startswith("TEST_PORTS ")).split()[1:]
            for port in ports:
                with socket.socket() as sock:
                    sock.settimeout(1)
                    assert sock.connect_ex(("127.0.0.1", int(port))) != 0, f"port {port} still accepting connections"
            print(f"{mode}: exit {expected}, guest data isolated, ports closed", flush=True)
    assert checksum(args.image) == original, "source image changed"


if __name__ == "__main__":
    if sys.argv[1:2] == ["--guest-test"]:
        sys.exit(scenario(sys.argv[2]))
    main()
