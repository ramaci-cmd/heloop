<div align="center">
  <img src="assets/branding/notmusic-logo.png" alt="notMusic" width="620">
  <p><strong>Not Apple. Not Spotify. Just Music.</strong><br>Independent by design. Music without the noise.</p>
  <p>A native music experience for macOS and iOS, built with Rust and Swift.</p>

  <p>
    <a href="https://github.com/fumakill4/notMusic/releases/latest"><img src="https://img.shields.io/github/v/release/fumakill4/notMusic?style=flat-square&color=a855f7&labelColor=0d1117" alt="Latest release"></a>
    <a href="https://github.com/fumakill4/notMusic/releases"><img src="https://img.shields.io/github/downloads/fumakill4/notMusic/total?style=flat-square&color=a855f7&labelColor=0d1117" alt="Downloads"></a>
    <img src="https://img.shields.io/badge/platform-macOS%20%7C%20iOS-333?style=flat-square&labelColor=0d1117" alt="Platforms: macOS and iOS">
    <a href="LICENSE"><img src="https://img.shields.io/github/license/fumakill4/notMusic?style=flat-square&color=333&labelColor=0d1117" alt="GPL-3.0 license"></a>
  </p>

  <p>
    <a href="https://discord.gg/cWQSGjpXM">Community</a> ·
    <a href="https://github.com/fumakill4/notMusic/releases/latest">Get notMusic</a> ·
    <a href="#what-it-can-do">Features</a> ·
    <a href="#run-notmusic">Install</a> ·
    <a href="#work-on-the-source">Source code</a>
  </p>
</div>

> notMusic is an independent, unofficial app. It is not affiliated with or endorsed by YouTube, Google, or Apple.

## Why the name notMusic?

notMusic is a playful parody of a familiar subscription music app. The name pokes fun at subscriptions that seem to keep getting more expensive, while the artwork reflects our reaction to a recent icon redesign that some listeners say they preferred in its earlier form. It's our creative take on the subject, not an official product or a statement on behalf of every listener.

## A look around

These screenshots come from notMusic running on macOS and iOS.

### macOS

<img src="docs/readme/notmusic-macos.jpg" alt="notMusic for macOS showing its player, synced lyrics and playback controls" width="100%">

### iOS

<p align="center"><img src="docs/readme/notmusic-ios.jpg" alt="notMusic for iOS browsing music with its compact player and tab bar" width="360"></p>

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

The macOS desktop app and iOS app use native interfaces. Sign-in and selected integrations may open a system web view. Features that depend on external services or add-on sources work only while those services provide a compatible response.

## Get notMusic

Download the current [notMusic release](https://github.com/fumakill4/notMusic/releases/latest).

- **Windows:** Download and run `notmusic.exe` (or install via the Inno Setup installer).
- **macOS:** Open the Apple Silicon DMG and move notMusic to Applications.
- **iOS:** Download the unsigned IPA and install it with your signing tool.

## Work on the source

### Prerequisites for Windows
- Rust 1.80+ from [rustup.rs](https://rustup.rs/) (default target `stable-x86_64-pc-windows-gnu` or `stable-x86_64-pc-windows-msvc`).
- C/C++ compiler and binutils (`gcc`, `g++`, `windres` from MinGW/w64devkit or MSVC Build Tools) for compiling C dependencies like `rquickjs-sys` and resource embedding.
- Microsoft Edge WebView2 runtime (pre-installed on Windows 10 and 11).

### Build Instructions
Clone and build the release binary:

```sh
git clone https://github.com/fumakill4/notMusic.git
cd notMusic
cargo build --release
```

The executable is generated at `target/release/notmusic.exe`. Ensure `WebView2Loader.dll` (generated during build in `target/release/build/webview2-com-sys/...`) is placed beside `notmusic.exe`.

### Packaging for Windows
The Windows installer script is located at `installer/notmusic.iss`. To create the standalone setup wizard, compile it using [Inno Setup 6](https://jrsoftware.org/isinfo.php):
```sh
iscc /DAppVersion=1.0.0 /DBinDir=..\target\release installer\notmusic.iss
```

### Diagnostic logs

When reporting a problem, include the relevant log after removing tokens or other private data:

- **Windows:** `%APPDATA%\NotMusic\data\notmusic.log`
- **macOS:** `~/Library/Application Support/NotMusic/data/notmusic.log`

The previous run is retained as `notmusic.prev.log`. Sign-in helper processes write separate `notmusic-login.log`, `notmusic-spotify.log` and `notmusic-turnstile.log` files nearby.

## Project notes

- notMusic does not bypass subscriptions, DRM or regional restrictions.
- Hi-res and spatial-audio options depend on a configured source having a playable version of the selected track.
- YouTube Music, lyric providers, Discord, Last.fm, Spotify and other external services may change independently of this app.
- notMusic is distributed under [GPL-3.0](LICENSE); the project lineage and selected runtime components are credited below.

## Contributing

Bug reports and pull requests are welcome. For a useful report, include your OS, steps to reproduce, what you expected and the relevant redacted logs.

## Acknowledgements

- [Jacky Chan's BitChord PC Continued](https://github.com/jackychan4891/BitChord-PC-Continued) — the original PC application in this desktop project lineage.
- [LoserDenji's Bitchord Desktop Revived](https://github.com/LoserDenji/Bitchord-Desktop-Revived) — continued desktop development. The notMusic macOS DMG was adapted from their DMG package; its branding and contents were changed for notMusic.
- [egui](https://github.com/emilk/egui), [rodio](https://github.com/RustAudio/rodio) and Symphonia — interface and audio components used by this project.

notMusic is maintained by **Fumakill4** as an independent project. It is not an official BitChord build.
