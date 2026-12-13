<div align="center">
  <img src="assets/icon/heloop-wordmark.png" alt="heloop" width="380">
  <p><strong>Fluid transitions. Native speed. Your music, uninterrupted.</strong></p>
  <p>A native Rust music player powered by <code>egui</code>, <code>rodio</code>, <code>symphonia</code>, and <code>stratum-dsp</code>.</p>

  <p>
    <a href="https://github.com/ramaci-cmd/heloop/releases/latest"><img src="https://img.shields.io/github/v/release/ramaci-cmd/heloop?style=flat-square&color=a855f7&labelColor=0d1117" alt="Latest release"></a>
    <a href="https://github.com/ramaci-cmd/heloop/releases"><img src="https://img.shields.io/github/downloads/ramaci-cmd/heloop/total?style=flat-square&color=a855f7&labelColor=0d1117" alt="Downloads"></a>
    <img src="https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux%20%7C%20Android-333?style=flat-square&labelColor=0d1117" alt="Platforms: Windows, macOS, Linux, Android">
    <a href="LICENSE"><img src="https://img.shields.io/github/license/ramaci-cmd/heloop?style=flat-square&color=333&labelColor=0d1117" alt="GPL-3.0 license"></a>
  </p>

  <p>
    <a href="https://discord.gg/cWQSGjpXM">Discord</a> ·
    <a href="https://github.com/ramaci-cmd/heloop/releases/latest">Releases</a> ·
    <a href="#highlights">Highlights</a> ·
    <a href="#building-from-source">Build</a>
  </p>
</div>

> **Disclaimer:** `heloop` is an independent open-source project and is not affiliated with or endorsed by YouTube, Google, Spotify, Apple, or Discord.

---

## Highlights

* **Smart Audio Transitions & Automix**
  `heloop` analyzes upcoming tracks with `stratum-dsp` for BPM, beat grids, and outro fade-outs to choose between gapless playback, clean handoffs, and beat-aligned crossfades—with configurable transition intensity and duration.
* **Multi-Source Playback & Hi-Res Add-ons**
  Stream from YouTube Music, connect compatible Hi-Res / Lossless / Dolby Atmos add-on gateways (`hires-addon`), or save tracks offline. Supports ReplayGain/loudness normalization and bit-perfect WASAPI Exclusive output on Windows.
* **Spotify Library & Playlist Transfer**
  Sign in via official Spotify OAuth 2.0 PKCE to browse your Spotify library and playlists, or transfer playlists and Liked Songs to YouTube Music.
* **Neobrutalist UI with Adaptive Performance**
  Built in native Rust (`egui` + `wgpu`/`glow`) with a music-reactive shader backdrop, theme presets, mini-player, and an Adaptive Performance Profile (`Auto`, `Power Saver`, `Balanced`, `Performance`) that scales visual FPS without touching audio quality.
* **Time-Synced Lyrics**
  Live synced lyrics with per-track timing offset, romanization, translation, and customizable typography.
* **Desktop & Social Integrations**
  Official local Discord Rich Presence IPC (desktop), Last.fm scrobbling, system media controls, system tray, and optional self-hosted Listen Together rooms (`HELOOP_JAM_SERVER`).

---

## Screenshots

<img src="docs/readme/hero.jpg" alt="heloop player overview" width="100%">

<details>
<summary>Gallery</summary>

| Home | Search |
| --- | --- |
| <img src="docs/readme/home.jpg" alt="Home" width="100%"> | <img src="docs/readme/search.jpg" alt="Search" width="100%"> |

| Themes & Settings | Artist |
| --- | --- |
| <img src="docs/readme/settings-themes.jpg" alt="Settings and themes" width="100%"> | <img src="docs/readme/artist.jpg" alt="Artist page" width="100%"> |

| Spotify Transfer | |
| --- | --- |
| <img src="docs/readme/spotify-transfer.jpg" alt="Spotify transfer" width="100%"> | |

</details>

---

## Installation

Download the latest build for your platform from [GitHub Releases](https://github.com/ramaci-cmd/heloop/releases/latest):

* **Windows:** Run the Inno Setup installer or portable `heloop.exe`.
* **macOS:** Open the Apple Silicon `.dmg` and drag `heloop` into **Applications**.
* **Linux:** Extract the release tarball or install using `linux/install.sh`.
* **Android:** Install the release `.apk`.

---

## Building from Source

### Prerequisites (Windows)

* [Rust](https://rustup.rs/) 1.85+ (edition 2024).
* C/C++ toolchain (`gcc`/`g++`/`windres` via MinGW/w64devkit, or MSVC Build Tools) for resource embedding and native crates.
* Microsoft Edge WebView2 Runtime (built into Windows 10/11).

### Compile & Run

```sh
git clone https://github.com/ramaci-cmd/heloop.git
cd heloop
cargo build --release
```

The binary will be at `target/release/heloop.exe` (keep `WebView2Loader.dll` beside it if distributing portable builds).

To build the Windows installer with [Inno Setup 6](https://jrsoftware.org/isinfo.php):

```sh
iscc /DAppVersion=<version> /DBinDir=..\target\release installer\heloop.iss
```

---

## Diagnostics & Logs

When opening an issue, attach the relevant log (with any personal tokens redacted):

* **Windows:** `%APPDATA%\Heloop\data\heloop.log`
* **macOS:** `~/Library/Application Support/Heloop/data/heloop.log`
* **Linux:** `~/.local/share/Heloop/data/heloop.log`

Previous session logs are kept as `heloop.prev.log`, alongside helper logs (`heloop-login.log`, `heloop-spotify.log`, `heloop-turnstile.log`).

---

## License & Credits

`heloop` is licensed under the **GNU General Public License v3.0** ([LICENSE](LICENSE)).

Built with open-source Rust crates including [egui](https://github.com/emilk/egui), [rodio](https://github.com/RustAudio/rodio), [symphonia](https://github.com/pdeljanov/Symphonia), [wgpu](https://github.com/gfx-rs/wgpu), and [stratum-dsp](https://crates.io/crates/stratum-dsp). Maintained by **ramaci-cmd**.
