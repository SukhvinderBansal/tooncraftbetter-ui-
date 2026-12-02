"""Draws ToonCraft's app icon and writes every size the apps, their installers and the repository
use, all from one drawing (`draw`). Needs Pillow. Run from anywhere:

    python tools/app-icon/make_icon.py

The drawing is a placeholder (a ball bouncing, its earlier places faint as onion skin shows them)
until the app's own icon is chosen. To change the icon, change `draw` alone and run this again:
every file below follows, and the apps and packages pick them up from where they are.

`draw` paints the Android adaptive icon's whole square, 108 units across (launchers show about its
middle 72, cut round or rounded, and keep the middle 66 whole), as three layers: the background
(opaque, out to every edge), the foreground (the mark, clear round it) and the monochrome (the
mark's shape in white, which themed icons tint). The rest is cut from those: the tile the desktop
shows is the middle 72 units of the background and foreground together, on a rounded square.

Writes:
- assets/app-icon/tooncraft-1024.png, tooncraft-512.png, tooncraft-256.png: the tile (the README;
  the Mac app's icon, made from the 1024 one by packaging/macos/icns.py; the desktop window's icon,
  the 256 one).
- assets/app-icon/tooncraft.ico: the tile at every size Windows shows (the .exe and its installer).
- assets/app-icon/hicolor/<n>x<n>/apps/tooncraft.png: the tile at the sizes Linux desktops look up
  for the app's menu entry and window (copied as they are into the packages' share/icons/).
- assets/app-icon/tooncraft-mark.png: the mark alone, clear round it, 1024 px across (for an About
  page, the project's page and the like).
- android/app/src/main/res/drawable-<density>dpi/ic_launcher_background.png,
  ic_launcher_foreground.png and ic_launcher_monochrome.png: the adaptive icon's layers (108 dp)
  at each density, which res/mipmap-anydpi/ic_launcher.xml puts together.

The same drawing always writes the same bytes, so running it again changes nothing in git.
"""

import os

from PIL import Image, ImageChops, ImageDraw

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
ICONS = os.path.join(ROOT, 'assets', 'app-icon')
RES = os.path.join(ROOT, 'android', 'app', 'src', 'main', 'res')

# The adaptive icon's square in units, the part of it the tile shows, and the pixels a unit is
# drawn at (shrunk after, which smooths every edge): the tile's 72 units are then 1,440 px, past
# the largest size written.
UNITS = 108
TILE_UNITS = 72
PX = 20
S = UNITS * PX
# the tile's corners, in units of its 72 (a fifth of its side and a little more)
TILE_RADIUS = 16

# Android's densities and their pixels a dp
DENSITIES = [('mdpi', 1), ('hdpi', 1.5), ('xhdpi', 2), ('xxhdpi', 3), ('xxxhdpi', 4)]
TILE_PNGS = (1024, 512, 256)
ICO_SIZES = (16, 20, 24, 32, 40, 48, 64, 128, 256)
HICOLOR = (16, 24, 32, 48, 64, 128, 256, 512)
MARK = 1024


def u(v):
    """`v` units in pixels on the drawing."""
    return v * PX


def ellipse(layer, cx, cy, rx, ry, fill):
    """An ellipse round (`cx`, `cy`), its radii `rx` and `ry`, in units, on its own clear layer
    composited over `layer` (so a translucent fill blends with what is under it)."""
    shape = Image.new('RGBA', layer.size, (0, 0, 0, 0))
    ImageDraw.Draw(shape).ellipse((u(cx - rx), u(cy - ry), u(cx + rx), u(cy + ry)), fill=fill)
    layer.alpha_composite(shape)


def bar(layer, x0, x1, y, thick, fill):
    """A level bar with round ends from `x0` to `x1` at height `y`, `thick` across, in units."""
    shape = Image.new('RGBA', layer.size, (0, 0, 0, 0))
    ImageDraw.Draw(shape).rounded_rectangle(
        (u(x0), u(y - thick / 2), u(x1), u(y + thick / 2)), radius=u(thick / 2), fill=fill)
    layer.alpha_composite(shape)


# ---- the drawing ---------------------------------------------------------------------------------
# A placeholder, until the app's icon is chosen. Everything in units of the 108-unit square, the
# mark inside the middle 66 (within 33 of (54, 54)).

INK_TOP = (24, 24, 30)
INK_BOTTOM = (14, 14, 18)
BALL = (255, 138, 61)
GROUND = (88, 88, 104)
# the ball's three places, earliest first: its middle, radii and how strongly it shows (the two
# before the last faint, as onion skin shows the drawings before)
BALLS = [((36, 38), (8, 8), 0.28), ((50, 48), (8, 8), 0.55), ((64, 62.5), (11, 9), 1.0)]
GROUND_Y = 73


def draw():
    """The icon's three layers, each S x S (RGBA): background, foreground and monochrome."""
    background = Image.new('RGBA', (S, S))
    # a soft fall from a lighter ink at the top to a darker one at the bottom
    column = Image.new('RGBA', (1, S))
    for y in range(S):
        t = y / (S - 1)
        column.putpixel((0, y), tuple(round(a + (b - a) * t) for a, b in zip(INK_TOP, INK_BOTTOM)) + (255,))
    background.paste(column.resize((S, S), Image.NEAREST))

    foreground = Image.new('RGBA', (S, S), (0, 0, 0, 0))
    monochrome = Image.new('RGBA', (S, S), (255, 255, 255, 0))
    bar(foreground, 38, 80, GROUND_Y, 3, GROUND + (255,))
    bar(monochrome, 38, 80, GROUND_Y, 3, (255, 255, 255, 128))
    for (cx, cy), (rx, ry), strength in BALLS:
        a = round(255 * strength)
        ellipse(foreground, cx, cy, rx, ry, BALL + (a,))
        ellipse(monochrome, cx, cy, rx, ry, (255, 255, 255, a))
    # the last ball's shine
    (cx, cy), (rx, ry), _ = BALLS[-1]
    ellipse(foreground, cx - rx * 0.38, cy - ry * 0.42, rx * 0.3, ry * 0.22, (255, 255, 255, 90))
    return background, foreground, monochrome


# ---- the files -----------------------------------------------------------------------------------


def middle(layer):
    """The tile's part of a layer: its middle TILE_UNITS of UNITS."""
    edge = (UNITS - TILE_UNITS) // 2 * PX
    return layer.crop((edge, edge, S - edge, S - edge))


def rounded(picture):
    """`picture` cut to the tile's rounded square."""
    side = picture.size[0]
    mask = Image.new('L', (side, side), 0)
    ImageDraw.Draw(mask).rounded_rectangle((0, 0, side - 1, side - 1), radius=TILE_RADIUS * PX, fill=255)
    out = picture.copy()
    out.putalpha(ImageChops.multiply(picture.getchannel('A'), mask))
    return out


def save(image, path, size):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    image.resize((size, size), Image.LANCZOS).save(path, optimize=True)
    return os.path.relpath(path, ROOT).replace(os.sep, '/')


def main():
    background, foreground, monochrome = draw()
    written = []

    whole = background.copy()
    whole.alpha_composite(foreground)
    tile = rounded(middle(whole))
    for size in TILE_PNGS:
        written.append(save(tile, os.path.join(ICONS, f'tooncraft-{size}.png'), size))
    ico = os.path.join(ICONS, 'tooncraft.ico')
    tile.resize((256, 256), Image.LANCZOS).save(ico, sizes=[(n, n) for n in ICO_SIZES])
    written.append(os.path.relpath(ico, ROOT).replace(os.sep, '/'))
    for size in HICOLOR:
        written.append(save(tile, os.path.join(ICONS, 'hicolor', f'{size}x{size}', 'apps', 'tooncraft.png'), size))
    written.append(save(middle(foreground), os.path.join(ICONS, 'tooncraft-mark.png'), MARK))

    for bucket, scale in DENSITIES:
        size = round(UNITS * scale)
        for name, layer in (('background', background), ('foreground', foreground), ('monochrome', monochrome)):
            written.append(save(layer, os.path.join(RES, f'drawable-{bucket}', f'ic_launcher_{name}.png'), size))

    for path in written:
        print('wrote', path)


if __name__ == '__main__':
    main()
