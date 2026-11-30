"""Rebuild installer icons from the panel and README logo.

Install the export tools with: python -m pip install resvg-py Pillow
Then run: python scripts/export-logo.py
"""

from io import BytesIO
from pathlib import Path

from PIL import Image
from resvg_py import svg_to_bytes


ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "web/src/assets/goodwin.svg"
ICONS = ROOT / "installer/icons"


def main():
    png = svg_to_bytes(svg_path=str(SOURCE), width=1024, height=1024)
    with Image.open(BytesIO(png)) as master:
        master.resize((256, 256), Image.Resampling.LANCZOS).save(ICONS / "goodwin.png")
        master.save(ICONS / "goodwin.ico", sizes=[(n, n) for n in (16, 24, 32, 48, 64, 128, 256)])
        master.save(ICONS / "goodwin.icns")


if __name__ == "__main__":
    main()
