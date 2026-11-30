"""Rebuild the installer icons and README banners from the panel logo.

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
IMAGES = ROOT / "guides/images"


def export_covers():
    labels = {
        "en": ("Goodwin", "A voice assistant for smart speakers"),
        "ru": ("Гудвин", "Голосовой ассистент для умных колонок"),
    }
    logo = SOURCE.read_text(encoding="utf-8").replace("<svg ", '<svg x="60" y="46" ', 1)
    with Image.open(IMAGES / "speaker.webp") as illustration:
        artwork = illustration.resize((720, 480), Image.Resampling.LANCZOS)
        for language, (name, description) in labels.items():
            panel = f"""<svg xmlns="http://www.w3.org/2000/svg" width="880" height="480">
              <rect width="880" height="480" fill="#103e30"/>
              {logo}
              <g font-family="DejaVu Sans, Arial, sans-serif">
                <text x="54" y="276" fill="#f3faed" font-size="139" letter-spacing="-6" font-weight="bold">{name}</text>
                <path d="M60 320 H117" stroke="#dff080" stroke-width="5"/>
                <text x="60" y="395" fill="#e1f4e3" font-size="36">{description}</text>
              </g>
            </svg>"""
            banner = Image.new("RGB", (1600, 480))
            with Image.open(BytesIO(svg_to_bytes(svg_string=panel))) as lettering:
                banner.paste(lettering, (0, 0))
            banner.paste(artwork, (880, 0))
            banner.save(IMAGES / f"cover-{language}.webp", quality=94, method=6)


def main():
    png = svg_to_bytes(svg_path=str(SOURCE), width=1024, height=1024)
    with Image.open(BytesIO(png)) as master:
        master.resize((256, 256), Image.Resampling.LANCZOS).save(ICONS / "goodwin.png")
        master.save(ICONS / "goodwin.ico", sizes=[(n, n) for n in (16, 24, 32, 48, 64, 128, 256)])
        master.save(ICONS / "goodwin.icns")
    export_covers()


if __name__ == "__main__":
    main()
