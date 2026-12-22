#!/usr/bin/env python3
"""Generate packaging icons from the geometry of assets/Z.svg.

Creates a dark rounded-square (#111318) icon with the ZCode Z mark rendered in a
crisp white/silver gradient. Requires rsvg-convert and Pillow for raster export.
macOS .icns is intentionally built on macOS with `iconutil` (see
scripts/package-macos.sh) from the generated PNG sizes.
"""
from __future__ import annotations

import shutil
import subprocess
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

from PIL import Image

REPO_ROOT = Path(__file__).resolve().parent.parent
Z_SVG = REPO_ROOT / "assets" / "Z.svg"
OUT_DIR = REPO_ROOT / "packaging" / "icons"
PNG_SIZES = [1024, 512, 256, 128, 48, 32, 16]
ICO_SIZES = [(16, 16), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)]
BACKGROUND = "#111318"


def extract_z_path() -> str:
    if not Z_SVG.is_file():
        raise SystemExit(f"missing source SVG: {Z_SVG}")
    root = ET.parse(Z_SVG).getroot()
    paths = []
    for elem in root.iter():
        tag = elem.tag.rsplit("}", 1)[-1]
        if tag == "path" and elem.attrib.get("d"):
            paths.append((elem, elem.attrib["d"]))
    if not paths:
        raise SystemExit(f"no <path d=...> found in {Z_SVG}")
    # assets/Z.svg has a blurred glow copy and the crisp main Z path; prefer the
    # main path carrying a stroke, otherwise keep the last/longest path.
    stroked = [d for elem, d in paths if elem.attrib.get("stroke")]
    return stroked[-1] if stroked else max((d for _, d in paths), key=len)


def build_icon_svg(z_path: str) -> str:
    # assets/Z.svg viewBox is 436x360 (the Z occupies x=19..417, y=21..340).
    # Uniformly scale the viewBox to 678x560 and center it on a 1024 canvas:
    # 1.5556 * 436 = 678.24, 1.5556 * 360 = 560.0; offsets (173, 232).
    return f'''<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">
  <defs>
    <linearGradient id="zcodeRuneZ" x1="217.97" y1="20.5" x2="217.97" y2="340.5" gradientUnits="userSpaceOnUse">
      <stop offset="0" stop-color="#FFFFFF"/>
      <stop offset="0.55" stop-color="#E9ECF1"/>
      <stop offset="1" stop-color="#BAC2CE"/>
    </linearGradient>
  </defs>
  <rect width="1024" height="1024" rx="224" fill="{BACKGROUND}"/>
  <g transform="translate(173 232) scale(1.5556)">
    <path d="{z_path}" fill="url(#zcodeRuneZ)"/>
  </g>
</svg>
'''


def main() -> int:
    rsvg = shutil.which("rsvg-convert")
    if not rsvg:
        raise SystemExit("rsvg-convert is required to rasterize packaging/icons/icon.svg")
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    svg_path = OUT_DIR / "icon.svg"
    svg_path.write_text(build_icon_svg(extract_z_path()), encoding="utf-8")

    base_png = OUT_DIR / "icon-1024.png"
    subprocess.run([rsvg, "-w", "1024", "-h", "1024", "-o", str(base_png), str(svg_path)], check=True)
    with Image.open(base_png) as source:
        image = source.convert("RGBA")
    image.save(base_png, format="PNG", optimize=True)

    for size in PNG_SIZES:
        out = OUT_DIR / f"icon-{size}.png"
        if size == 1024:
            continue
        image.resize((size, size), Image.Resampling.LANCZOS).save(out, format="PNG", optimize=True)

    ico_path = OUT_DIR / "zcode-rune.ico"
    image.save(ico_path, format="ICO", sizes=ICO_SIZES)
    print(f"generated {len(PNG_SIZES)} PNGs, icon.svg and zcode-rune.ico in {OUT_DIR}")
    return 0


if __name__ == "__main__":
    sys.exit(main())