"""Boot a disposable KUYASE Station and run a host-side test against its ADB endpoint."""

import argparse
from contextlib import ExitStack
import hashlib
import multiprocessing
import os
from pathlib import Path
import re
import shutil
import signal
import socket
import struct
import subprocess
import sys
import tarfile
import tempfile
import time
import zipfile


KUYASE_VERSION = "1.5.0"
WINDOWS = os.name == "nt"
QEMU_VERSION = "11.1.0" if WINDOWS else "10.2.1"
ARCHIVE, DIGEST = (
    ("kuyase-headless-win64.zip", "70199e6268573598ad3dc300189a440aa928502c26cb597236ef8c2ca52302f4")
    if WINDOWS else
    ("kuyase-headless-linux64.tar.gz", "eae7afcca46f12252e96f6a61c6ee8638fb0b7d0ea0995b6082ae0dc44e2ce1f")
)


def validate_image(image):
    if image.suffix.lower() != ".ext4" or not image.is_file():
        raise ValueError(f"expected a prepared .ext4 file: {image}")
    with image.open("rb") as stream:
        stream.seek(1024)
        sb = stream.read(1024)
    if len(sb) != 1024 or sb[56:58] != b"\x53\xef":
        raise ValueError(f"missing ext filesystem superblock: {image}")
    blocks = struct.unpack_from("<I", sb, 4)[0]
    if struct.unpack_from("<I", sb, 96)[0] & 0x80:  # EXT4_FEATURE_INCOMPAT_64BIT
        blocks |= struct.unpack_from("<I", sb, 0x150)[0] << 32
    log_block_size = struct.unpack_from("<I", sb, 24)[0]
    if not blocks or log_block_size > 6 or image.stat().st_size < blocks * (1024 << log_block_size):
        raise ValueError(f"invalid or truncated ext filesystem: {image}")


def unpack_kuyase(package, root):
    with package.open("rb") as stream:
        if hashlib.file_digest(stream, "sha256").hexdigest() != DIGEST:
            raise ValueError(f"expected the official KUYASE {KUYASE_VERSION} {ARCHIVE}")
        stream.seek(0)
        if WINDOWS:
            with zipfile.ZipFile(stream) as archive:
                archive.extractall(root)
        else:
            with tarfile.open(fileobj=stream, mode="r:gz") as archive:
                archive.extractall(root, filter="data")
    return root / ("kuyase-headless.exe" if WINDOWS else "kuyase-headless")


def free_ports(count):
    with ExitStack() as stack:
        ports = []
        for _ in range(count):
            sock = stack.enter_context(socket.socket())
            sock.bind(("127.0.0.1", 0))
            ports.append(sock.getsockname()[1])
        return ports


def remaining(deadline, stage):
    seconds = deadline - time.monotonic()
    if seconds <= 0:
        raise TimeoutError(f"{stage} timed out")
    return seconds


def record(args, filename, message):
    if args.artifacts:
        (args.artifacts / filename).write_text(message + "\n", encoding="utf-8")


def run_guest(args, root):
    validate_image(args.image)
    record(args, "stage.txt", "boot and ADB readiness")
    qemu = shutil.which("qemu-system-aarch64")
    if not qemu and WINDOWS:
        qemu = shutil.which("qemu-system-aarch64", path=r"C:\Program Files\qemu")
    if not qemu:
        raise ValueError("qemu-system-aarch64 is missing from PATH")
    version = subprocess.check_output([qemu, "--version"], text=True, timeout=10).splitlines()[0]
    if not re.match(rf"QEMU emulator version {re.escape(QEMU_VERSION)}(?:\s|$)", version):
        raise ValueError(f"expected QEMU {QEMU_VERSION}, found {version}")
    kuyase = unpack_kuyase(args.package, root)
    work = root / "work"
    work.mkdir()
    shutil.copyfile(args.image, work / f"{args.board}-system.ext4")
    bridge_port, adb_port, server_port = free_ports(3)
    serial = f"127.0.0.1:{adb_port}"
    env = {k: v for k, v in os.environ.items() if not k.startswith("KUYASE_")}
    env.update(
        PATH=str(Path(qemu).resolve().parent) + os.pathsep + env["PATH"],
        # The outer deadline also covers KUYASE's built-in ADB probe.
        KUYASE_BOOT_TIMEOUT_SECS=str(args.boot_timeout + 1),
        ANDROID_SERIAL=serial, GOODWIN_BRIDGE_PORT=str(bridge_port),
        ADB_SERVER_SOCKET=f"tcp:{server_port}",
        ADB_MDNS_AUTO_CONNECT="0",
    )
    command = [kuyase, "run", "--headless", "--keep-alive", "--snapshot", "--board", args.board,
               "--mode", "stub", "--bridge-port", str(bridge_port), "--adb-port", str(adb_port)]
    print(f"Booting {args.board} with KUYASE {KUYASE_VERSION}, QEMU {QEMU_VERSION} (ADB {serial})", flush=True)
    deadline = time.monotonic() + args.boot_timeout
    log = root / "kuyase.log"
    with log.open("wb") as output:
        guest = subprocess.Popen(command, cwd=root, env=dict(env, TMPDIR=str(root), TEMP=str(root), TMP=str(root)),
                                 stdout=output, stderr=subprocess.STDOUT)
    # KUYASE emits READY after checking the bridge board slug and hostname over ADB.
    marker = f"Headless VM '{args.board}' READY ".encode()
    while marker not in log.read_bytes():
        if guest.poll() is not None:
            raise RuntimeError(f"KUYASE exited during boot ({guest.returncode})")
        time.sleep(min(0.1, remaining(deadline, "ADB readiness")))
    print(f"{args.board} is ready over ADB", flush=True)
    if guest.poll() is not None:
        raise RuntimeError("KUYASE exited after the ADB check")
    if not args.command:
        return 0

    # Keep the test's ADB server in our process tree. A daemonized server could
    # outlive the scenario and retain port forwards or a connection to the guest.
    adb = shutil.which("adb")
    if not adb:
        raise ValueError("host scenarios require Android platform-tools (adb) on PATH")
    adb_env = dict(env, HOME=str(root), USERPROFILE=str(root), ANDROID_SDK_HOME=str(root),
                   ANDROID_USER_HOME=str(root / ".android"), TMPDIR=str(root), TEMP=str(root), TMP=str(root))
    with (root / "adb.log").open("wb") as output:
        server = subprocess.Popen([adb, "--one-device", serial, "server", "nodaemon"], env=adb_env,
                                  stdout=output, stderr=subprocess.STDOUT)
    while True:
        if server.poll() is not None:
            raise RuntimeError(f"private ADB server exited ({server.returncode})")
        try:
            with socket.create_connection(("127.0.0.1", server_port), timeout=0.1):
                break
        except OSError:
            time.sleep(min(0.1, remaining(deadline, "ADB server startup")))
    subprocess.run([adb, "connect", serial], env=env, check=True,
                   timeout=remaining(deadline, "ADB connection"))
    reply = subprocess.check_output([adb, "-s", serial, "shell", "hostname"], env=env, text=True,
                                    timeout=remaining(deadline, "ADB hostname")).strip()
    if reply != f"qemu-{args.board}":
        raise RuntimeError(f"unexpected ADB hostname: {reply!r}")
    if args.artifacts:
        env["GOODWIN_KUYASE_ARTIFACTS"] = str(args.artifacts)
    env["GOODWIN_KUYASE_BOARD"] = args.board
    try:
        record(args, "stage.txt", "host scenario")
        scenario = subprocess.Popen(args.command, env=env)
        deadline = time.monotonic() + args.scenario_timeout
        while scenario.poll() is None:
            if guest.poll() is not None or server.poll() is not None:
                raise RuntimeError("guest or ADB server exited during the scenario")
            time.sleep(min(0.1, remaining(deadline, "scenario")))
        return scenario.returncode if scenario.returncode >= 0 else 128 - scenario.returncode
    finally:
        if args.artifacts and guest.poll() is None and server.poll() is None:
            # Collect even if the scenario hung. A failed fresh install may have no journal yet.
            with (args.artifacts / "goodwin.log").open("wb") as output:
                try:
                    subprocess.run([adb, "-s", serial, "shell", "tail -c 65536 /tmp/goodwin.log"],
                                   env=env, stdout=output, stderr=subprocess.STDOUT, timeout=5)
                except (OSError, subprocess.TimeoutExpired) as error:
                    output.write(str(error).encode())


def worker(start, args, root):
    if not WINDOWS:
        os.setsid()
    start.wait()
    try:
        code = run_guest(args, root)
    except (TimeoutError, subprocess.TimeoutExpired) as error:
        print(error, file=sys.stderr)
        record(args, "failure.txt", str(error))
        code = 124
    except (OSError, ValueError, RuntimeError, subprocess.CalledProcessError) as error:
        print(error, file=sys.stderr)
        record(args, "failure.txt", str(error))
        code = 125
    if code:
        for log in (root / "work" / f"{args.board}-serial.log", root / "kuyase.log", root / "adb.log"):
            if log.is_file():
                with log.open("rb") as stream:
                    stream.seek(max(0, log.stat().st_size - 2048))
                    print(stream.read().decode(errors="replace"), file=sys.stderr)
    sys.exit(code)


def supervise(args, root):
    ctx = multiprocessing.get_context("spawn")
    start = ctx.Event()
    process = ctx.Process(target=worker, args=(start, args, root))
    if WINDOWS:
        try:
            import win32job
        except ImportError:
            raise ValueError("Windows requires pywin32: python -m pip install pywin32==311") from None
        job = win32job.CreateJobObject(None, root.name)
        info = win32job.QueryInformationJobObject(job, win32job.JobObjectExtendedLimitInformation)
        info["BasicLimitInformation"]["LimitFlags"] |= win32job.JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        win32job.SetInformationJobObject(job, win32job.JobObjectExtendedLimitInformation, info)
    process.start()
    try:
        if WINDOWS:
            win32job.AssignProcessToJobObject(job, process.sentinel)
        start.set()
        process.join()
        return process.exitcode
    finally:
        if WINDOWS:
            win32job.TerminateJobObject(job, 1)
            while win32job.QueryInformationJobObject(job, win32job.JobObjectBasicAccountingInformation)["ActiveProcesses"]:
                time.sleep(0.02)
            job.Close()
        else:
            try:
                os.killpg(process.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
        if process.is_alive():
            process.kill()
        process.join()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--image", required=True, type=Path)
    parser.add_argument("--board", default="bergamot", help="canonical KUYASE board slug")
    parser.add_argument("--package", type=Path, default=Path("target") / f"kuyase-{KUYASE_VERSION}" / ARCHIVE)
    parser.add_argument("--boot-timeout", type=int, default=180, metavar="SECONDS")
    parser.add_argument("--scenario-timeout", type=int, default=300, metavar="SECONDS")
    parser.add_argument("--artifacts", type=Path, help="empty directory for stage and guest logs")
    parser.add_argument("command", nargs=argparse.REMAINDER, help="host command and arguments after --")
    args = parser.parse_args()
    if not re.fullmatch(r"[a-z0-9][a-z0-9_-]*", args.board) or args.board in ("all", "auto"):
        parser.error("--board requires one canonical board slug")
    if min(args.boot_timeout, args.scenario_timeout) < 1:
        parser.error("timeouts must be positive")
    if args.command[:1] == ["--"]:
        args.command.pop(0)
    if args.artifacts:
        args.artifacts = args.artifacts.resolve()
        args.artifacts.mkdir(parents=True, exist_ok=True)
        if any(args.artifacts.iterdir()):
            parser.error("--artifacts must be empty")
    record(args, "stage.txt", "image preflight")
    if not args.image.exists():
        print(f"Test image missing: {args.image}", file=sys.stderr)
        record(args, "failure.txt", f"Test image missing: {args.image}")
        return 66
    directory = tempfile.TemporaryDirectory(prefix="goodwin-kuyase-")
    try:
        code = supervise(args, Path(directory.name))
        if code == 0:
            record(args, "stage.txt", "passed")
        return code
    finally:
        if args.artifacts:
            root = Path(directory.name)
            for log in (root / "work" / f"{args.board}-serial.log", root / "kuyase.log", root / "adb.log"):
                if log.is_file():
                    shutil.copyfile(log, args.artifacts / log.name)
        # Windows can keep a QEMU disk handle locked briefly after job termination.
        deadline = time.monotonic() + 10
        while True:
            try:
                directory.cleanup()
                break
            except PermissionError as error:
                if getattr(error, "winerror", None) != 32 or time.monotonic() >= deadline:
                    raise
                time.sleep(0.05)


if __name__ == "__main__":
    signal.signal(signal.SIGTERM, signal.default_int_handler)
    try:
        sys.exit(main())
    except KeyboardInterrupt:
        sys.exit(130)
    except (OSError, ValueError) as exc:
        sys.exit(str(exc))
