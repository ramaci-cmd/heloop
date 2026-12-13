<div align="center">
  <img src="assets/icon/heloop-wordmark.png" alt="heloop" width="420">
  <p><strong>Not Apple. Not Spotify. Just Music.</strong><br>Independent by design. Music without the noise.</p>
  <p>A native Rust music player built with <code>egui</code>, <code>rodio</code>, and <code>symphonia</code>.</p>

  <p>
    <a href="https://github.com/ramaci-cmd/heloop/releases/latest"><img src="https://img.shields.io/github/v/release/ramaci-cmd/heloop?style=flat-square&color=a855f7&labelColor=0d1117" alt="Latest release"></a>
    <a href="https://github.com/ramaci-cmd/heloop/releases"><img src="https://img.shields.io/github/downloads/ramaci-cmd/heloop/total?style=flat-square&color=a855f7&labelColor=0d1117" alt="Downloads"></a>
    <img src="https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Android-333?style=flat-square&labelColor=0d1117" alt="Platforms: Windows, macOS, Android">
    <a href="LICENSE"><img src="https://img.shields.io/github/license/ramaci-cmd/heloop?style=flat-square&color=333&labelColor=0d1117" alt="GPL-3.0 license"></a>
  </p>

  <p>
    <a href="https://discord.gg/cWQSGjpXM">Community</a> ·
    <a href="https://github.com/ramaci-cmd/heloop/releases/latest">Get heloop</a> ·
    <a href="#what-it-can-do">Features</a> ·
    <a href="#get-heloop">Install</a> ·
    <a href="#work-on-the-source">Source code</a>
  </p>
</div>

> heloop is an independent, unofficial app. It is not affiliated with or endorsed by YouTube, Google, or Apple.

## Why the name heloop?

heloop is a playful parody of a familiar subscription music app. The name pokes fun at subscriptions that seem to keep getting more expensive, while the artwork reflects our reaction to a recent icon redesign that some listeners say they preferred in its earlier form. It's our creative take on the subject, not an official product or a statement on behalf of every listener.

## A look around

<img src="docs/readme/hero.jpg" alt="heloop desktop player showing playback controls and album artwork" width="100%">

<details>
<summary>More screenshots</summary>

| Home | Search |
| --- | --- |
| <img src="docs/readme/home.jpg" alt="heloop home view" width="100%"> | <img src="docs/readme/search.jpg" alt="heloop search view" width="100%"> |

| Themes & Settings | Listen Together |
| --- | --- |
| <img src="docs/readme/settings-themes.jpg" alt="heloop settings and themes" width="100%"> | <img src="docs/readme/listen-together.jpg" alt="heloop Listen Together session" width="100%"> |

| Artist | Spotify Transfer |
| --- | --- |
| <img src="docs/readme/artist.jpg" alt="heloop artist page" width="100%"> | <img src="docs/readme/spotify-transfer.jpg" alt="heloop Spotify transfer tool" width="100%"> |

</details>

## What it can do

### Listen and manage playback

- Explore YouTube Music content, including tracks, albums, artists, playlists, mixes, radio and charts.
- Use shuffle, repeat, autoplay, queue controls, prefetching, volume normalization and output selection.
- Save supported tracks for offline listening.
- Crossfade between songs or let Automix choose a transition for the pair.
- Connect configured add-on sources for a higher-quality match, including lossless, hi-res or Dolby Atmos when available; YouTube audio remains the fallback.

### Make the player yours

- Follow time-synced lyrics, adjust their timing, and choose translation or romanization options.
- Keep playback controls in the player, tray and system media controls.
- Share a listening session with Listen Together, or connect Discord Rich Presence and Last.fm scrobbling.
- Sign in to access supported YouTube Music recommendations, playlists, likes, history and uploads.
- Move playlists and liked tracks from Spotify with the transfer tool.

Sign-in and selected integrations may open a system web view. Features that depend on external services or add-on sources work only while those services provide a compatible response.

## Get heloop

Download the current [heloop release](https://github.com/ramaci-cmd/heloop/releases/latest).

- **Windows:** Download and run `heloop.exe` (or install via the Inno Setup installer).
- **macOS:** Open the Apple Silicon DMG and move heloop to Applications.
- **Android:** Download and install the APK from releases.

## Work on the source

### Prerequisites for Windows

- Rust 1.80+ from [rustup.rs](https://rustup.rs/) (default target `stable-x86_64-pc-windows-gnu` or `stable-x86_64-pc-windows-msvc`).
- C/C++ compiler and binutils (`gcc`, `g++`, `windres` from MinGW/w64devkit or MSVC Build Tools) for compiling C dependencies like `rquickjs-sys` and resource embedding.
- Microsoft Edge WebView2 runtime (pre-installed on Windows 10 and 11).

### Build Instructions

Clone and build the release binary:

```sh
git clone https://github.com/ramaci-cmd/heloop.git
cd heloop
cargo build --release
```

The executable is generated at `target/release/heloop.exe`. Ensure `WebView2Loader.dll` (generated during build in `target/release/build/webview2-com-sys/...`) is placed beside `heloop.exe`.

### Packaging for Windows

The Windows installer script is located at `installer/heloop.iss`. To create the standalone setup wizard, compile it using [Inno Setup 6](https://jrsoftware.org/isinfo.php):

```sh
iscc /DAppVersion=1.0.14 /DBinDir=..\target\release installer\heloop.iss
```

### Diagnostic logs

When reporting a problem, include the relevant log after removing tokens or other private data:

- **Windows:** `%APPDATA%\Heloop\data\heloop.log`
- **macOS:** `~/Library/Application Support/Heloop/data/heloop.log`

The previous run is retained as `heloop.prev.log`. Sign-in helper processes write separate `heloop-login.log`, `heloop-spotify.log` and `heloop-turnstile.log` files nearby.

## Project notes

- heloop does not bypass subscriptions, DRM or regional restrictions.
- Hi-res and spatial-audio options depend on a configured source having a playable version of the selected track.
- YouTube Music, lyric providers, Discord, Last.fm, Spotify and other external services may change independently of this app.
- heloop is distributed under [GPL-3.0](LICENSE); the project lineage and selected runtime components are credited below.

## Contributing

Bug reports and pull requests are welcome. For a useful report, include your OS, steps to reproduce, what you expected and the relevant redacted logs.

## Acknowledgements

- [Jacky Chan's BitChord PC Continued](https://github.com/jackychan4891/BitChord-PC-Continued) — the original PC application in this desktop project lineage.
- [LoserDenji's Bitchord Desktop Revived](https://github.com/LoserDenji/Bitchord-Desktop-Revived) — continued desktop development. The heloop macOS DMG was adapted from their DMG package; its branding and contents were changed for heloop.
- [egui](https://github.com/emilk/egui), [rodio](https://github.com/RustAudio/rodio) and Symphonia — interface and audio components used by this project.

heloop is maintained by **ramaci-cmd** as an independent project. It is not an official BitChord build.
