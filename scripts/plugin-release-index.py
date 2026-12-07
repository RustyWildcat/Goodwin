"""Write the official plugin update index from the packages being released."""

import json
import sys
import tarfile
from pathlib import Path


def build_index(directory):
    catalog = Path(__file__).resolve().parents[1] / "shared" / "official-plugins.json"
    entries = []
    for plugin_id, target in json.loads(catalog.read_text()).items():
        with tarfile.open(directory / f"{plugin_id}-{target}.tar.gz", "r:gz") as archive:
            manifest = json.load(archive.extractfile("manifest.json"))
        if manifest["id"] != plugin_id or manifest["target"] != target:
            raise ValueError(f"Unexpected package identity for {plugin_id}")
        entries.append({
            "id": plugin_id,
            "target": target,
            "version": manifest["version"],
            "api_version": manifest["apiVersion"],
            "linux_only": any(manifest.get(key) for key in ("wasmAudio", "wasmWebSocket", "wasmSmartDns")),
        })
    (directory / "plugin-registry.json").write_text(json.dumps(entries, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    build_index(Path(sys.argv[1]))
