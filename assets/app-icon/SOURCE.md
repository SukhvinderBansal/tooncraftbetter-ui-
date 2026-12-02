# App icon

Every file here, the Android launcher's layers (`android/app/src/main/res/drawable-*dpi/
ic_launcher_{background,foreground,monochrome}.png`), is written by
[`tools/app-icon/make_icon.py`](../../tools/app-icon/make_icon.py) (Pillow) from one drawing; run
it again after changing the drawing and every size follows. Original work by the ToonCraft
contributors, MIT OR Apache-2.0, like the code. For now the drawing is a placeholder (a ball
bouncing, its earlier places faint as onion skin shows them, on an ink tile) that the script draws
itself, until the app's own icon is chosen.

The chosen icon comes in as pictures rendered elsewhere, all square, 1024 px:

```
python tools/app-icon/make_icon.py --tile <tile.png> --foreground <foreground.png> \
    [--monochrome <silhouette.png>] [--background <background.png> | --background '#RRGGBB']
```

- `--tile`: the whole icon, the mark on its ground (its corners are rounded by the script, as the
  placeholder's are); the desktop, Windows, Linux and Mac icons are cut from
  it.
- `--foreground`: the mark alone on a clear ground, placed as on the tile; its whole square is shrunk
  onto the middle 66 of the adaptive icon's 108 units (every launcher's shape keeps that whole), so
  the mark keeps its place, for the launcher's foreground (and `tooncraft-mark.png`).
- `--monochrome` (optional): the mark's silhouette for themed launchers, placed as the foreground;
  without it, the foreground's own shape. Either way it is made solid white.
- `--background` (optional): the launcher's background, a square picture to every edge or one
  colour; without it, a fall from the tile's colour near its top to its colour near its bottom.

Record the rendered pictures' source (the script and the commit that drew them) here when the icon
is chosen.

| File | Used by |
|---|---|
| `tooncraft-1024.png` | the Mac app's icon (`packaging/macos/icns.py`) |
| `tooncraft-512.png` | the README |
| `tooncraft-256.png` | the desktop app's window icon |
| `tooncraft.ico` | the Windows `.exe` (`desktop/build.rs`) and its installer (`packaging/windows`) |
| `hicolor/<n>x<n>/apps/tooncraft.png` | the Linux packages' menu entry and window (`packaging/linux`) |
| `tooncraft-mark.png` | the mark alone, clear round it, for an About page or the project's page |

The Android app doesn't ship this folder (its assets leave out `app-icon`); its launcher icon is
the adaptive icon in `res/`, its middle 72 dp the tile shown here, its monochrome layer (which themed
launchers tint) the mark's shape made solid; the script checks every layer before it writes them.
