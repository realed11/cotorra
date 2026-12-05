#!/usr/bin/env python3
"""Draws the app icon and the menu-bar icons from their SVG sources.

    python3 scripts/generate-icons.py

Reads   src-tauri/icons/src/app-icon.svg     the Dock icon, on its macOS tile
        src-tauri/icons/src/tray-glyph.svg   the bird in one colour
Writes  src-tauri/icons/*.png and icon.icns
        src-tauri/resources/tray_*.png

The drawing is done by `tauri icon`, from this project's own dependencies, and
macOS's `iconutil` packs the .icns. Run it twice and nothing changes.
"""

import re
import shutil
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ICONS = ROOT / "src-tauri" / "icons"
RESOURCES = ROOT / "src-tauri" / "resources"

TAURI = ROOT / "node_modules" / ".bin" / "tauri"

# The PNGs Tauri bundles: file name -> pixels.
APP_PNGS = {"32x32.png": 32, "64x64.png": 64, "128x128.png": 128, "128x128@2x.png": 256, "icon.png": 512}
# What an .iconset holds: every point size at 1x and 2x.
ICONSET = {f"icon_{pt}x{pt}{'@2x' if scale == 2 else ''}.png": pt * scale for pt in (16, 32, 128, 256, 512) for scale in (1, 2)}
TRAY_PIXELS = 64

# The glyph is drawn in the app icon's coordinates; this is its square.
VIEW = "45 80 860 860"
GAP = 40  # clear space between a badge and the bird

# Badges sit under the bill, in the empty lower right corner. Each is
# (circles to clear around it, drawing). macOS shows the tray icon as a
# template, so only the shapes count there; the colours are for anyone who
# opens the files.
DOTS = [(590, 830, 50), (715, 830, 50), (840, 830, 50)]
BADGES = {
    "idle": ([], ""),
    "recording": ([(770, 790, 118)], '<circle cx="770" cy="790" r="118" fill="#FF453A"/>'),
    "transcribing": (DOTS, "".join(f'<circle cx="{x}" cy="{y}" r="{r}" fill="INK"/>' for x, y, r in DOTS)),
    # The exclamation mark is a hole, so that it still shows in a template image.
    "idle_warning": (
        [(765, 790, 132)],
        '<mask id="mark" maskUnits="userSpaceOnUse" x="45" y="80" width="860" height="860">'
        '<circle cx="765" cy="790" r="132" fill="white"/>'
        '<rect x="743" y="708" width="44" height="104" rx="22" fill="black"/><circle cx="765" cy="852" r="24" fill="black"/></mask>'
        '<rect x="45" y="80" width="860" height="860" fill="#FFB224" mask="url(#mark)"/>',
    ),
}


def draw(svg, out, sizes):
    """Has `tauri icon` draw an SVG file as square PNGs; returns {pixels: file}."""
    subprocess.run(
        [str(TAURI), "icon", str(svg), "-o", str(out), "--png", ",".join(str(size) for size in sizes)],
        check=True,
        capture_output=True,
    )
    return {size: out / f"{size}x{size}.png" for size in sizes}


def app_icon(tmp):
    drawn = draw(ICONS / "src" / "app-icon.svg", tmp / "app", sorted({*APP_PNGS.values(), *ICONSET.values()}))
    for name, pixels in APP_PNGS.items():
        shutil.copyfile(drawn[pixels], ICONS / name)
    # `tauri icon` can write the .icns too, but in a different order each time;
    # iconutil gives the same file for the same drawings.
    iconset = tmp / "icon.iconset"
    iconset.mkdir()
    for name, pixels in ICONSET.items():
        shutil.copyfile(drawn[pixels], iconset / name)
    subprocess.run(["iconutil", "-c", "icns", str(iconset), "-o", str(ICONS / "icon.icns")], check=True)


def tray_svg(glyph, state, ink):
    clear, badge = BADGES[state]
    holes = "".join(f'<circle cx="{x}" cy="{y}" r="{r + GAP}" fill="black"/>' for x, y, r in clear)
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{TRAY_PIXELS}" height="{TRAY_PIXELS}" viewBox="{VIEW}">'
        '<mask id="clear" maskUnits="userSpaceOnUse" x="45" y="80" width="860" height="860">'
        f'<rect x="45" y="80" width="860" height="860" fill="white"/>{holes}</mask>'
        f'<g mask="url(#clear)">{glyph.replace("#000000", ink)}</g>{badge.replace("INK", ink)}</svg>'
    )


def tray_icons(tmp):
    source = (ICONS / "src" / "tray-glyph.svg").read_text()
    glyph = re.search(r"<svg[^>]*>(.*)</svg>", re.sub(r"<!--.*?-->", "", source, flags=re.S), re.S).group(1)
    for state in BADGES:
        # tray.rs picks the light drawing in a dark menu bar and the dark one in a light menu bar.
        for suffix, ink in (("", "#FFFFFF"), ("_dark", "#000000")):
            name = f"tray_{state}{suffix}"
            (tmp / f"{name}.svg").write_text(tray_svg(glyph, state, ink))
            drawn = draw(tmp / f"{name}.svg", tmp / name, [TRAY_PIXELS])
            shutil.copyfile(drawn[TRAY_PIXELS], RESOURCES / f"{name}.png")


def main():
    with tempfile.TemporaryDirectory() as tmp:
        app_icon(Path(tmp))
        tray_icons(Path(tmp))
    print("icons written to", ICONS.relative_to(ROOT), "and", RESOURCES.relative_to(ROOT))


if __name__ == "__main__":
    main()
