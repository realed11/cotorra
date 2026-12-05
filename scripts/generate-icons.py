#!/usr/bin/env python3
"""Draws the app icon and the menu-bar icons from their SVG sources.

    python3 scripts/generate-icons.py

Reads   src-tauri/icons/src/app-icon.svg     the Dock icon, on its macOS tile
        src-tauri/icons/src/tray-glyph.svg   the bird in one colour
Writes  src-tauri/icons/*.png and icon.icns
        src-tauri/resources/tray_*.png

The drawing is done by `tauri icon`, from this project's own dependencies, and
macOS's `iconutil` packs the .icns. Run it twice and nothing changes. Nothing
is written until every file has been drawn.
"""

import re
import shutil
import subprocess
import sys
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

# The glyph is drawn in the app icon's coordinates, inside this square. The
# badges below are placed in it, so the source must keep it.
VIEW = (45, 80, 860, 860)
GAP = 40  # clear space between a badge and the bird

# tray.rs picks the light drawing in a dark menu bar and the dark one in a light menu bar.
INKS = {"": "#FFFFFF", "_dark": "#000000"}

# Badges sit under the bill, in the empty lower right corner, and stay a pixel
# clear of the edge. macOS shows the tray icon as a template, so only the
# shapes count there; the colours are for anyone who opens the files.
DOTS = [(590, 830, 50), (715, 830, 50), (840, 830, 50)]
WARNING = (749, 790, 132)


def box():
    x, y, w, h = VIEW
    return f'x="{x}" y="{y}" width="{w}" height="{h}"'


def warning_badge():
    """A disc whose exclamation mark is a hole, so that it still shows in a template image."""
    x, y, r = WARNING
    return (
        f'<mask id="mark" maskUnits="userSpaceOnUse" {box()}><circle cx="{x}" cy="{y}" r="{r}" fill="white"/>'
        f'<rect x="{x - 22}" y="{y - 82}" width="44" height="104" rx="22" fill="black"/>'
        f'<circle cx="{x}" cy="{y + 62}" r="24" fill="black"/></mask>'
        f'<rect {box()} fill="#FFB224" mask="url(#mark)"/>'
    )


# state -> (circles to clear around the badge, the badge drawn in a given ink)
BADGES = {
    "idle": ([], lambda ink: ""),
    "recording": ([(770, 790, 118)], lambda ink: '<circle cx="770" cy="790" r="118" fill="#FF453A"/>'),
    "transcribing": (DOTS, lambda ink: "".join(f'<circle cx="{x}" cy="{y}" r="{r}" fill="{ink}"/>' for x, y, r in DOTS)),
    "idle_warning": ([WARNING], lambda ink: warning_badge()),
}


def draw(svg, out, sizes):
    """Has `tauri icon` draw an SVG file as square PNGs; returns {pixels: file}."""
    done = subprocess.run(
        [str(TAURI), "icon", str(svg), "-o", str(out), "--png", ",".join(str(size) for size in sizes)],
        capture_output=True,
        text=True,
    )
    drawn = {size: out / f"{size}x{size}.png" for size in sizes}
    if done.returncode != 0 or not all(png.is_file() for png in drawn.values()):
        sys.exit(f"`tauri icon` could not draw {svg.name}:\n{done.stdout}{done.stderr}")
    return drawn


def app_icon(tmp, written):
    drawn = draw(ICONS / "src" / "app-icon.svg", tmp / "app", sorted({*APP_PNGS.values(), *ICONSET.values()}))
    for name, pixels in APP_PNGS.items():
        written[ICONS / name] = drawn[pixels]
    # `tauri icon` can write the .icns too, but in a different order each time;
    # iconutil gives the same file for the same drawings.
    iconset = tmp / "icon.iconset"
    iconset.mkdir()
    for name, pixels in ICONSET.items():
        shutil.copyfile(drawn[pixels], iconset / name)
    subprocess.run(["iconutil", "-c", "icns", str(iconset), "-o", str(tmp / "icon.icns")], check=True)
    written[ICONS / "icon.icns"] = tmp / "icon.icns"


def tray_glyph():
    """The inside of tray-glyph.svg, as a function of the ink colour."""
    source = re.sub(r"<!--.*?-->", "", (ICONS / "src" / "tray-glyph.svg").read_text(), flags=re.S)
    root = re.search(r"<svg\b([^>]*)>(.*)</svg>", source, re.S)
    view = re.search(r'viewBox="([^"]*)"', root.group(1)) if root else None
    if not view or tuple(float(n) for n in view.group(1).split()) != VIEW:
        sys.exit(f"tray-glyph.svg must keep viewBox {VIEW}: the badges are placed in it")
    # Only the element marked id="ink" takes the colour; the mask's own black and white stay.
    inked = re.compile(r'(<[^>]*\bid="ink"[^>]*\bfill=")[^"]*(")')
    if len(inked.findall(root.group(2))) != 1:
        sys.exit('tray-glyph.svg must have one element with id="ink" and a fill after it')
    return lambda ink: inked.sub(rf"\g<1>{ink}\g<2>", root.group(2))


def tray_svg(glyph, state, ink):
    clear, badge = BADGES[state]
    holes = "".join(f'<circle cx="{x}" cy="{y}" r="{r + GAP}" fill="black"/>' for x, y, r in clear)
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{TRAY_PIXELS}" height="{TRAY_PIXELS}" viewBox="{" ".join(map(str, VIEW))}">'
        f'<mask id="clear" maskUnits="userSpaceOnUse" {box()}><rect {box()} fill="white"/>{holes}</mask>'
        f'<g mask="url(#clear)">{glyph(ink)}</g>{badge(ink)}</svg>'
    )


def tray_icons(tmp, written):
    glyph = tray_glyph()
    for state in BADGES:
        for suffix, ink in INKS.items():
            name = f"tray_{state}{suffix}"
            (tmp / f"{name}.svg").write_text(tray_svg(glyph, state, ink))
            written[RESOURCES / f"{name}.png"] = draw(tmp / f"{name}.svg", tmp / name, [TRAY_PIXELS])[TRAY_PIXELS]


def main():
    if not TAURI.is_file():
        sys.exit(f"{TAURI.relative_to(ROOT)} is missing: install the project's dependencies first")
    with tempfile.TemporaryDirectory() as tmp:
        written = {}
        app_icon(Path(tmp), written)
        tray_icons(Path(tmp), written)
        for target, drawn in written.items():
            shutil.copyfile(drawn, target)
    print(len(written), "files written to", ICONS.relative_to(ROOT), "and", RESOURCES.relative_to(ROOT))


if __name__ == "__main__":
    main()
