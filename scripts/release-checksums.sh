#!/usr/bin/env bash
set -euo pipefail

if (( $# != 1 )); then
  echo "Usage: bash scripts/release-checksums.sh ASSET_DIRECTORY" >&2
  exit 2
fi

profiles=$(jq -er '.[].id' "$(dirname "$0")/../shared/station-profiles.json")
plugins=$(jq -er 'to_entries[] | "\(.key)-\(.value).tar.gz"' "$(dirname "$0")/../shared/official-plugins.json")
python3 "$(dirname "$0")/plugin-release-index.py" "$1"
cd -- "$1"
assets=(plugin-registry.json)
while IFS= read -r profile; do
  assets+=("goodwin-$profile-aarch64.tar.gz")
done <<< "$profiles"
while IFS= read -r plugin; do
  assets+=("$plugin")
done <<< "$plugins"
assets+=(vless-{stream,http2,xtls}-linux-aarch64.gz
  goodwin-installer-windows-x64.exe goodwin-installer-{linux-x64,macos-arm64,macos-x64}.tar.gz
  goodwin-companion-android-arm64.apk)

for asset in "${assets[@]}"; do
  if [[ ! -s $asset ]]; then
    echo "Missing or empty release asset: $asset" >&2
    exit 1
  fi
done
shopt -s nullglob
packages=(*.gz *.exe *.apk plugin-registry.json)
if (( ${#packages[@]} != ${#assets[@]} )); then
  echo "Unexpected release packages in $PWD" >&2
  exit 1
fi
gzip -t -- *.gz
manifest=$(mktemp .SHA256SUMS.XXXXXXXX)
trap 'rm -f -- "$manifest"' EXIT
sha256sum -- "${assets[@]}" > "$manifest"
sha256sum --strict -c "$manifest"
mv -- "$manifest" SHA256SUMS
