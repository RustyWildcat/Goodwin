#!/usr/bin/env bash
set -euo pipefail

usage() {
  echo "Usage: bash scripts/build-wasm-plugins.sh [--jobs N] [--package-dir DIR]"
}

jobs=4
package_dir=
while (( $# )); do
  case "$1" in
    --jobs) jobs=${2:?--jobs requires a number}; shift 2 ;;
    --jobs=*) jobs=${1#*=}; shift ;;
    --package-dir) package_dir=${2:?--package-dir requires a directory}; shift 2 ;;
    -h|--help) usage; exit 0 ;;
    *) usage >&2; exit 2 ;;
  esac
done
if [[ ! $jobs =~ ^-?[1-9][0-9]*$ ]]; then
  echo "--jobs requires a nonzero integer" >&2
  exit 2
fi
if [[ -n $package_dir ]]; then
  mkdir -p -- "$package_dir"
  package_dir=$(cd -- "$package_dir" && pwd)
fi

cd "$(dirname "$0")/.."
guests=target/wasm-plugins
target=wasm32-unknown-unknown
python=python3
if [[ ${OS:-} == Windows_NT ]]; then python=python; fi
mkdir -p "$guests"
if [[ -z $package_dir ]]; then
  zig cc -target wasm32-freestanding -Oz -ffreestanding -nostdlib -Wl,--no-entry -Wl,--strip-all \
    -Wl,-z,stack-size=16384 -Wl,--max-memory=1048576 src/plugins/process/fixtures/limits.c -o "$guests/limits.wasm"
fi

build_guest() {
  local plugin=$1 kind=$2 stack_kib=$3 memory_kib=$4 artifact="goodwin-$1"
  local selector=(--bin "$artifact")
  if [[ $kind == lib ]]; then
    selector=(--lib)
    artifact=${artifact//-/_}
  fi
  cargo rustc --locked -p "goodwin-$plugin" "${selector[@]}" --release --target "$target" --target-dir target \
    --config 'profile.release.lto="fat"' --config profile.release.codegen-units=1 --config 'profile.release.opt-level="z"' \
    --jobs "$jobs" -- -C strip=symbols -C "link-arg=-zstack-size=$((stack_kib * 1024))" \
    -C "link-arg=--max-memory=$((memory_kib * 1024))"
  cp "target/$target/release/$artifact.wasm" "$guests/$plugin.wasm"
  if [[ -n $package_dir ]]; then
    shift 4
    "$python" scripts/package-plugin.py "plugins/$plugin" "$guests/$plugin.wasm" wasm32 \
      "$package_dir/$plugin-wasm32.tar.gz" "$@"
  fi
}

for plugin in gpt-live elevenlabs-live qwen-omni-realtime gemini-live; do
  build_guest "$plugin" lib 256 65536
done
build_guest alarms lib 64 512 --wasm-state-file alarms.json
build_guest timers bin 64 512 --wasm-state-file timers.json
build_guest memory bin 64 2048
build_guest openai-compatible bin 256 65536
build_guest smart-dns bin 64 512
build_guest wake-dataset bin 256 8192
build_guest youtube bin 128 16384
