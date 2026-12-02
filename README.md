<p align="center">
  <img src="assets/app-icon/tooncraft-512.png" alt="ToonCraft's app icon" width="128">
</p>

<h1 align="center">ToonCraft</h1>

<p align="center">
  <b>A free, open-source 2D animation app for Android tablets and the desktop (Windows, Linux and macOS).</b><br>
  Draw frame by frame, move things with keyframes, rig them with bones, add sound and export a movie. Its own engine, written from scratch in Rust.
</p>

<p align="center">
  <a href="https://github.com/artcraft-android/tooncraft/releases/latest"><img src="https://raw.githubusercontent.com/Kunzisoft/Github-badge/main/get-it-on-github.png" alt="Get it on GitHub" height="60"></a>
</p>

<p align="center">
  <a href="https://discord.gg/gypGes3Uca"><img alt="Discord: join the community" src="https://img.shields.io/badge/Discord-join%20the%20community-5865F2?style=flat&logo=discord&logoColor=white"></a>
  <img alt="Engine: Rust" src="https://img.shields.io/badge/engine-Rust-lightblue?style=flat&logo=rust&logoColor=white">
  <img alt="Renderer: wgpu" src="https://img.shields.io/badge/renderer-wgpu-lightblue?style=flat">
  <img alt="Android 9 or newer" src="https://img.shields.io/badge/Android-9%2B-blue?style=flat">
  <img alt="Desktop: Windows, Linux and macOS" src="https://img.shields.io/badge/desktop-Windows%20%C2%B7%20Linux%20%C2%B7%20macOS-blue?style=flat">
  <img alt="License: MIT OR Apache-2.0" src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue?style=flat">
  <img alt="Status: beta" src="https://img.shields.io/badge/status-beta-lightblue?style=flat">
</p>

<p align="center">
  <a href="#what-you-can-do">What you can do</a> ·
  <a href="#download">Download</a> ·
  <a href="#help-and-feedback">Help and feedback</a> ·
  <a href="#building-it-yourself">Building it yourself</a> ·
  <a href="#licence">Licence</a>
</p>

<!--
  Screenshots or a short GIF of the app go here, e.g.:

  <p align="center">
    <img src="docs/images/demo.gif" alt="…" width="100%">
    <br>
    <sub>…</sub>
  </p>
-->

<br>

ToonCraft is for making cartoons: sketch a walk cycle frame by frame, slide a character across the
screen with keyframes, bend an arm with bones, drop in a soundtrack and export the result as a movie
or a GIF. It's made for tablets with a pen, and works with a finger, on phones (the interface
scales to fit) and on the desktop with a mouse or a pen tablet. The tablet and desktop apps are the
same app over the same engine, so a project moves between them as it is.

It's free and open source, with no account, no ads and nothing sent anywhere: your projects stay on
your device.

## What you can do

**Animate**
- Draw frame by frame on a timeline of rows. Drag a drawing's ends to hold it for more frames or
  fewer, and see the drawings before and after the current one with onion skin.
- Animate with keyframes: position, scale, rotation, opacity and more, each eased by a curve of its
  own, along motion paths you can shape, with layers turning along their path if you like.
- Make symbols: reusable animated clips you place in a scene as often as you want, each playing
  on its own timeline, with markers to pick which part plays. Keep them in the Library, in folders.
- Rig characters with bones: lay bones, bind layers to them, pose them frame by frame and let IK
  chains reach for their targets. Pixel and vector drawings bend with them.
- Move a camera through the scene, key it like a layer, and give layers parallax.
- Play it back as you work, looped, at the frame rate you choose.

**Draw**
- 48 brushes in 8 sets to start with (sketch, ink, paint, vector, pixel, airbrush, watercolour,
  fill), and a brush editor with every setting: shape and grain, pressure and tilt, smoothing,
  wet paint, dual brushes and more.
- Bring brushes you already have: brush files in the `.brush`, `.brushset`, `.abr`, `.kpp`,
  `.bundle`, `.gbr`, `.gih`, `.vbr` and `.sut` formats come in as new brush collections.
- Pixel layers, vector layers and editable paths and shapes, text layers (right-to-left scripts and
  colour emoji too), groups, blend modes, masks and locked transparency.
- Fill with gap closing, smudge and liquify, select (freehand, rectangle, ellipse, soft edges),
  transform, bend with perspective, warp and mesh, and use drawing guides, a ruler and symmetry.
- Effects on layers and groups: blur, drop shadow, stroke, colour filters, noise and more, all of
  them keyable.
- A colour wheel, values, palettes you can import and share, and gradient fills on paths.

**Sound, pictures and video**
- Add sound rows: import sounds or record your own, split them and set their volume; they play in
  step with the frames and go into your movies.
- Put videos, pictures and picture sequences into the timeline to trace over or animate.
- Import layered `.psd` files as projects.

**Export**
- Movies as MP4 or MOV (MOV can keep transparency), animated GIFs, PNG and JPEG pictures or picture
  sequences, and layered `.psd` files (one frame, a sequence, or a frame animation).
- Save the project file to back up your work or carry it to another device.

**Feel at home**
- Dark and light themes, a left-handed layout, the interface size you like, keyboard shortcuts,
  a pressure curve, and a pen's side button set to what you want.
- Your work saves itself every 30 seconds and whenever you leave the app, and the app can remind
  you to keep a backup.

ToonCraft is in beta: things move fast, and some corners are still rough. Tell us what you find
(see [Help and feedback](#help-and-feedback)).

## Download

Get the latest version from the **[Releases page](https://github.com/artcraft-android/tooncraft/releases/latest)**.
No GitHub account is needed: pick the file for your device under Assets.

| Your device | The file to pick | Notes |
|---|---|---|
| Android tablet or phone | `tooncraft-<version>-android-arm64.apk` | Almost every device from the last several years. Android 9 or newer. |
| Older 32-bit Android device | `tooncraft-<version>-android-legacy-armeabi-v7a.apk` | Only if the arm64 one won't install. |
| Windows PC | `tooncraft-<version>-windows-x64.msi` | The installer. Or `…-windows-x64-portable.zip` to run without installing. |
| Windows on an ARM laptop | `tooncraft-<version>-windows-arm64.msi` | Or `…-windows-arm64-portable.zip`. Only for ARM laptops: any other PC says the app can't run. |
| Linux PC | `tooncraft-<version>-linux-x86_64.AppImage` | Runs on any distro. Or the `.deb` for Debian-based distros, or the `.tar.gz`. |
| Linux on ARM | `tooncraft-<version>-linux-aarch64.AppImage` | ARM boards and laptops. Also as `.deb` and `.tar.gz`. |
| Mac | `tooncraft-<version>-macos-universal.dmg` | Apple silicon and Intel Macs, macOS 11 or newer. |

`SHA256SUMS.txt` lists every file's checksum, if you'd like to check your download.

<details>
  <summary>Installing tips</summary>

- **Android:** open the APK and allow installing from your browser or file manager when Android
  asks. Later versions install over the earlier one and keep your projects.
- **Windows:** the app isn't code-signed yet, so Windows may warn about an unknown publisher the
  first time: choose *More info*, then *Run anyway*.
- **Linux:** make the AppImage runnable (`chmod +x tooncraft-*.AppImage`), then run it; it adds
  itself to your app menu. The `.deb` installs with `sudo apt install ./tooncraft-*.deb`. The app
  needs Vulkan, and `ffmpeg` installed to make and import movies and to read most sound formats
  (WAV and AIFF work without it).
- **Mac:** open the `.dmg` and drag ToonCraft into Applications. If macOS says it can't check the
  app, open it once from *System Settings › Privacy & Security › Open Anyway*. Making and importing
  movies, and reading most sound formats, need `ffmpeg` installed.

</details>

## Help and feedback

- **Chat with us and other animators** on [Discord](https://discord.gg/gypGes3Uca): questions,
  ideas, and what you've made.
- **Found a bug?** [Open an issue](https://github.com/artcraft-android/tooncraft/issues/new). Say
  what you did, what you expected and what happened instead, and which device you use; a
  screenshot helps.
- **After a crash or a freeze,** open the app's **Help › Share Log** (on the projects screen, or in
  the editor's menu) and attach the file it gives you, `tooncraft-log.txt`, to your report. It shows
  what led up to the problem, and the names of your folders and files are left out of it.

## Building it yourself

One Gradle command builds the Android app: it compiles the Rust engine with
[cargo-ndk](https://github.com/bbqsrc/cargo-ndk) and generates the Kotlin bindings.

```
# the Android app (from android/)
./gradlew :app:assembleDebug -Ptooncraft.abis=arm64-v8a

# the desktop app (from the repository's root)
cargo run --release -p tooncraft-desktop

# the tests
cargo test --workspace
```

<details>
  <summary>What you need</summary>

```
rustup (Rust 1.95 or newer), with the aarch64-linux-android target for Android
cargo install cargo-ndk --version "^4" --locked
Android SDK (API 37) and NDK 29.0.14206865
JDK 17
on Linux, ALSA's headers (libasound2-dev)
```
</details>

| Path | What |
|---|---|
| `crates/engine` | the animation and drawing model: projects, layers, brushes, keyframes, bones, effects, file formats (no GPU) |
| `crates/gpu` | the renderer (wgpu) |
| `crates/core` | the app itself, shared by both interfaces: state, tools, gestures, undo, the timeline, the Library, exports |
| `android` | the Android app (Kotlin and Jetpack Compose, over the core through UniFFI) |
| `desktop` | the desktop app (egui) |
| `packaging` | the Windows installer and the Linux and Mac packages, as the release workflow builds them |

More in [docs/architecture.md](docs/architecture.md).

## Licence

[MIT](LICENSE-MIT) OR [Apache-2.0](LICENSE-APACHE), at your option. What you make with ToonCraft is
yours.

- **Third-party material:** the Inter font and the libraries the apps are built with are listed in
  [NOTICE](NOTICE).
- **Every asset** (icons, brush shapes and grains, palettes, fonts), with its author, source and
  licence, is in [ATTRIBUTION.md](ATTRIBUTION.md).
