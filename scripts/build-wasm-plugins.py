"""Build the packaged WASM plugins and the host's WASM test fixture."""

import argparse
import shutil
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--jobs", type=int, default=4)
    args = parser.parse_args()
    fixture_dir = ROOT / "target/wasm-plugins"
    fixture_dir.mkdir(parents=True, exist_ok=True)
    subprocess.run(
        ["zig", "cc", "-target", "wasm32-freestanding", "-Oz", "-ffreestanding", "-nostdlib",
         "-Wl,--no-entry", "-Wl,--strip-all", "-Wl,-z,stack-size=16384", "-Wl,--max-memory=1048576",
         ROOT / "src/plugins/process/fixtures/limits.c", "-o", fixture_dir / "limits.wasm"],
        check=True,
    )
    live = ("gpt-live", "elevenlabs-live", "qwen-omni-realtime", "gemini-live")
    for plugin, stack, memory in (
        *((plugin, 256 * 1024, 64 * 1024 * 1024) for plugin in live),
        ("timers", 64 * 1024, 512 * 1024),
        ("memory", 64 * 1024, 2 * 1024 * 1024),
        ("openai-compatible", 256 * 1024, 64 * 1024 * 1024),
        ("wake-dataset", 256 * 1024, 8 * 1024 * 1024),
    ):
        target = ["--lib"] if plugin in live else ["--bin", f"goodwin-{plugin}"]
        subprocess.run(
            ["cargo", "rustc", "--locked", "-p", f"goodwin-{plugin}", *target,
             "--release", "--target", "wasm32-unknown-unknown", "--target-dir", ROOT / "target",
             "--config", 'profile.release.lto="fat"', "--config", "profile.release.codegen-units=1",
             "--config", 'profile.release.opt-level="z"',
             "--jobs", str(args.jobs), "--", "-C", "strip=symbols",
             "-C", f"link-arg=-zstack-size={stack}", "-C", f"link-arg=--max-memory={memory}"],
            cwd=ROOT,
            check=True,
        )
        artifact = f"goodwin-{plugin}"
        if plugin in live:
            artifact = artifact.replace("-", "_")
        shutil.copyfile(ROOT / f"target/wasm32-unknown-unknown/release/{artifact}.wasm", fixture_dir / f"{plugin}.wasm")


if __name__ == "__main__":
    main()
