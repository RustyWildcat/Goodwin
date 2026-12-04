"""Package the Linux ARM64 Goodwin build."""

import argparse
import hashlib
import io
import json
import shlex
import tarfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PROFILES = {p["id"]: p for p in json.loads((ROOT / "shared/station-profiles.json").read_text(encoding="utf-8"))}
GUIDE = """# Goodwin on Yandex Station ({board})

Extract the archive into a writable executable directory on a prepared Station.
Station firmware with BusyBox tar uses a separate gzip command.

```sh
gzip -dc ./{archive_name} | tar -xf -
cd {prefix}
sha256sum -c SHA256SUMS
./goodwin setup ./goodwin-data
GOODWIN_PANEL_ADDRESS=0.0.0.0:8787 ./start.sh
```

Open the Station's address on port 8787 to create the panel password and sign in.
The first visitor who completes setup sets the password.
Install a provider package in the Plugins panel to enable inference.
Download a wake word model in Settings → Activation and microphone.

For an existing Goodwin installation, reuse its configured data directory with
`GOODWIN_DATA_DIR` and skip setup. Stop the current Goodwin process before
starting the new one.
Use a trusted network for the HTTP panel.
"""


def add_bytes(archive: tarfile.TarFile, name: str, data: bytes, mode: int = 0o644) -> None:
    info = tarfile.TarInfo(name)
    info.size = len(data)
    info.mode = mode
    archive.addfile(info, io.BytesIO(data))


def licenses(binary: bytes) -> bytes:
    license_text = (ROOT / "LICENSE").read_bytes()
    if b"goodwin.plugins.wamr.v1" in binary:
        license_text += b"\n\nWAMR\n\n" + (ROOT / "licenses/wamr-apache-2.0.txt").read_bytes()
        license_text += (
            b"\n\nSymphonia and symphonia-opus (MPL-2.0)\n\n"
            b"Source for the distributed versions is available from the crates.io packages "
            b"listed in the Goodwin Cargo.lock.\n\n"
            + (ROOT / "plugins/vpn/engines/mpl-2.0.txt").read_bytes()
        )
    if b"goodwin.plugins.wasmi.v1" in binary:
        license_text += b"\n\nWasmi\n\n" + (ROOT / "licenses/wasmi-mit.txt").read_bytes()
    marker = (ROOT / "shared/wake-tflite-capability.txt").read_bytes().strip()
    if marker not in binary:
        return license_text
    sources = ROOT / "target/wake-tflite"
    for title, directory in (
        ("TensorFlow Lite Micro", sources / "tflite-micro"),
        ("LiveKit WakeWord", sources / "livekit-wakeword"),
        ("FlatBuffers", sources / "deps/flatbuffers"),
    ):
        license_text += b"\n\n" + title.encode() + b"\n\n" + (directory / "LICENSE").read_bytes()
        notice = directory / "NOTICE"
        if notice.is_file():
            license_text += b"\n" + notice.read_bytes()
    return license_text


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--profile", choices=PROFILES, default="mini3")
    parser.add_argument("--binary", type=Path)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    profile = PROFILES[args.profile]
    target = profile["target"]
    prefix = f"goodwin-{args.profile}"
    arch = target.split("-")[0]
    output = args.output or ROOT / "target" / f"{prefix}-{arch}.tar.gz"
    binary = (args.binary or ROOT / "target" / target / "release/goodwin").read_bytes()
    if (arch != "aarch64" or binary[:7] != b"\x7fELF\x02\x01\x01" or
            binary[16:18] not in (b"\x02\0", b"\x03\0") or binary[18:20] != b"\xb7\x00"):
        parser.error(f"Expected an executable ELF for {target}")
    if f"Goodwin/station-build/v1/{args.profile}/{target}\0".encode() not in binary:
        parser.error(f"Build Goodwin for {target} with --features model-{args.profile}")

    files = {
        "goodwin": (binary, 0o755),
        "start.sh": ((ROOT / "scripts/start-station.sh").read_text().encode(), 0o755),
        "LICENSE": (licenses(binary), 0o644),
        "README.md": (GUIDE.format(archive_name=shlex.quote(output.name), board=profile["board"], prefix=prefix).encode(), 0o644),
    }
    checksums = "".join(f"{hashlib.sha256(data).hexdigest()}  {name}\n"
                        for name, (data, _) in files.items())
    output.parent.mkdir(parents=True, exist_ok=True)
    with tarfile.open(output, "w:gz", format=tarfile.GNU_FORMAT) as archive:
        for name, (data, mode) in files.items():
            add_bytes(archive, f"{prefix}/{name}", data, mode)
        add_bytes(archive, f"{prefix}/SHA256SUMS", checksums.encode())
    print(output.resolve())


if __name__ == "__main__":
    main()
