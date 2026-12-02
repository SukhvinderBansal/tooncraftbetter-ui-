# App icon

Every file here, and the Android launcher's layers (`android/app/src/main/res/drawable-*dpi/
ic_launcher_{background,foreground,monochrome}.png`), is drawn in code by
[`tools/app-icon/make_icon.py`](../../tools/app-icon/make_icon.py) (Pillow) from one drawing; run
it again after changing the drawing and every size follows. Original work by the ToonCraft
contributors, MIT OR Apache-2.0, like the code. For now the drawing is a placeholder (a ball
bouncing, its earlier places faint as onion skin shows them, on an ink tile), until the app's own
icon is chosen.

| File | Used by |
|---|---|
| `tooncraft-1024.png` | the Mac app's icon (`packaging/macos/icns.py`) |
| `tooncraft-512.png` | the README |
| `tooncraft-256.png` | the desktop app's window icon |
| `tooncraft.ico` | the Windows `.exe` (`desktop/build.rs`) and its installer (`packaging/windows`) |
| `hicolor/<n>x<n>/apps/tooncraft.png` | the Linux packages' menu entry and window (`packaging/linux`) |
| `tooncraft-mark.png` | the mark alone, clear round it, for an About page or the project's page |

The Android app doesn't ship this folder (its assets leave out `app-icon`); its launcher icon is
the adaptive icon in `res/`, its middle 72 dp the tile shown here.
