# Comprehensive Technical Reverse-Engineering Paper: notMusic

---

## Documentation Metadata & Versioning

- **Application Name:** notMusic (Internal Crate Identifier: `notmusic`, Legacy / Protocol Name: `ytm-rs`)
- **Repository URL:** `https://github.com/fumakill4/notMusic`
- **License:** GNU General Public License v3.0 (`GPL-3.0-only`)
- **Documentation Generation Date:** November 15, 2026
- **Project Version:** `1.0.0` [Source: `NotMusic/Cargo.toml`, line 3]
- **Internal Build Number:** `5` [Source: `NotMusic/src/lib.rs`, line 47; `NotMusic/src/main.rs`, line 54]
- **Rust Edition & Toolchain:** Rust Edition 2024 (`rustc 1.100.0 (0ef1bc386 2026-11-09)`, `cargo 1.100.0`)
- **Host Toolchain & OS:** Windows 10/11 x86_64, MinGW-w64 GCC 16.2.0 (w64devkit), Microsoft Edge WebView2
- **Android Target Environment:** Package `com.notmusic.app`, Minimum SDK 26, Target SDK 33, `cargo-apk`
- **Git Commit Hash at Snapshot:** `42b3517` (`42b3517 docs: use genuine notMusic app screenshots`)
- **Repository State:** Clean tracking branch `main`, local modifications in tree adding cross-platform Android native activity support, responsive layout scaling, and Turnstile headless fallbacks.
- **Documentation Scope:** Full reverse-engineering of all desktop, Android, cloud worker, and build script components in the active workspace (`c:\Users\Elang\Documents\hiress projek`).
- **Known Analysis Limitations:** iOS Swift wrapper sources are packaged externally; iOS capabilities are reverse-engineered from shared engine bindings and asset declarations.

---

## Ground Truth Priority Hierarchy

For future engineers and autonomous AI agents modifying this codebase, the following strict hierarchy of truth applies:

1. **Current Application Source Code:** Actual Rust implementation in `NotMusic/src/`, `build.rs`, and `server/src/`.
2. **Current Configuration and Build Files:** `Cargo.toml`, `Cargo.lock`, `installer/notmusic.iss`, and shell/PowerShell build scripts.
3. **Existing Automated Unit & Integration Tests:** Embedded test modules (`#[cfg(test)]`) and verified compiler constraints.
4. **This Technical Paper (`TECHNICAL_PAPER.md`):** Comprehensive reverse-engineered architecture reference.
5. **Comments and Legacy Documentation:** Source code inline comments, `README.md`, and changelogs.

If any statement in this paper contradicts the current source code, the source code represents reality, and this paper must be updated accordingly.

---

## Table of Contents

- [Chapter 1 — Executive Overview](#chapter-1--executive-overview)
  - [1.7 Project Lineage, Daily Reports & Multi-Build Evolution](#17-project-lineage-daily-reports--multi-build-evolution)
- [Chapter 2 — System Architecture & Subsystem Boundaries](#chapter-2--system-architecture--subsystem-boundaries)
- [Chapter 3 — Project Directory & File Structure](#chapter-3--project-directory--file-structure)
- [Chapter 4 — Code Architecture & Module Organization](#chapter-4--code-architecture--module-organization)
- [Chapter 5 — Core Application Logic & Functional Workflows](#chapter-5--core-application-logic--functional-workflows)
- [Chapter 6 — Application Lifecycle & Execution Flow](#chapter-6--application-lifecycle--execution-flow)
- [Chapter 7 — Data Architecture, Storage & Data Flow](#chapter-7--data-architecture-storage--data-flow)
- [Chapter 8 — User Interface & Interaction Architecture](#chapter-8--user-interface--interaction-architecture)
  - [8.6 Mobile UI Architecture & Responsive Dynamic Reflow](#86-mobile-ui-architecture--responsive-dynamic-reflow)
- [Chapter 9 — Dependencies & External Integrations](#chapter-9--dependencies--external-integrations)
- [Chapter 10 — Error Handling, Reliability & Diagnostic Architecture](#chapter-10--error-handling-reliability--diagnostic-architecture)
- [Chapter 11 — Security Architecture & Credential Protection](#chapter-11--security-architecture--credential-protection)
- [Chapter 12 — Performance, Concurrency & Resource Management](#chapter-12--performance-concurrency--resource-management)
  - [12.4 Performance Profiles & Battery Modes (PerfMode)](#124-performance-profiles--battery-modes-perfmode)
- [Chapter 13 — Build, Compilation & Deployment Pipelines](#chapter-13--build-compilation--deployment-pipelines)
  - [13.6 Workspace Build Toolchain & Workarounds Architecture](#136-workspace-build-toolchain--workarounds-architecture)
- [Chapter 14 — Technical Limitations & Improvement Opportunities](#chapter-14--technical-limitations--improvement-opportunities)
- [Chapter 15 — Complete Feature & Component Reference Catalog](#chapter-15--complete-feature--component-reference-catalog)
- [Chapter 16 — AI-Assisted Codebase Analysis & Diagnostic Reference](#chapter-16--ai-assisted-codebase-analysis--diagnostic-reference)
  - [16.1 AI-Oriented Documentation Framework](#161-ai-oriented-documentation-framework)
  - [16.2 Function-Level Technical Reference](#162-function-level-technical-reference)
  - [16.3 System Invariants & Structural Constraints](#163-system-invariants--structural-constraints)
  - [16.4 Dependency & Impact Analysis Matrix](#164-dependency--impact-analysis-matrix)
  - [16.5 Comprehensive Diagnostic & Troubleshooting Reference](#165-comprehensive-diagnostic--troubleshooting-reference)
  - [16.6 Code Verification & Automated Testing Map](#166-code-verification--automated-testing-map)
  - [16.7 AI Autonomous Modification Guidelines](#167-ai-autonomous-modification-guidelines)
- [Chapter 17 — Glossary of Technical Terms](#chapter-17--glossary-of-technical-terms)
- [Chapter 18 — Final Architecture Summary](#chapter-18--final-architecture-summary)

---

## Chapter 1 — Executive Overview

### 1.1 Application Name and Purpose
**notMusic** is a high-performance, native music player application written in Rust. Designed as an independent, lightweight alternative to resource-heavy web/Electron-based music clients (such as the official YouTube Music desktop web wrapper or Spotify desktop), notMusic provides an uncompromised native client experience for YouTube Music. It combines YouTube Music's extensive catalog with multi-source lossless/hi-res audio matching, Dolby Atmos decoding, time-synced syllable-by-syllable karaoke lyrics, real-time shared listening sessions ("Jam"), Spotify library migration, and extensive platform integrations (Windows SMTC, taskbar thumbnail controls, macOS Now Playing, Linux MPRIS, and Android native audio).

### 1.2 Problems the Application Solves
1. **Resource Consumption of Electron/Web Players:** Typical music streaming clients consume hundreds of megabytes of RAM and induce continuous background CPU/GPU load. notMusic compiles to a native binary using `egui` and `rodio`/`symphonia`, running with low memory footprints (~40–80 MB resident set size) and near-zero idle CPU usage.
2. **Audio Quality Constraints:** Standard YouTube Music streams are limited to 128 kbps AAC/Opus (or 256 kbps AAC for Premium). notMusic implements an intelligent hi-res addon system that queries external audiophile sources for 24-bit FLAC, ALAC, or Dolby Atmos (E-AC-3 JOC) renditions, automatically falling back to YouTube audio only when hi-res matches do not exist.
3. **Synchronized Lyrics Deficits:** Standard music services often lack synchronized lyrics or restrict word-by-word timing. notMusic integrates 16 lyric providers across 8 distinct lyric networks (Better Lyrics, Unison, Musixmatch, LRCLib, lrc.red, etc.), featuring syllable-level precision, Romanization, multi-language translation, and right-to-left (RTL) Arabic/Hebrew shaping.
4. **Platform-Native Fluidity:** Web wrappers lack tight operating system integration. notMusic embeds deeply into platform subsystems: Windows Credential Manager for authentication, Windows DWM for custom title bar styling and corner rounding, Windows Taskbar thumbnail toolbar (`ITaskbarList3`), system tray minimize/restore, Discord Rich Presence, and Last.fm scrobbling.
5. **Catalog Lock-in:** Migrating playlists and liked songs from Spotify to YouTube Music normally requires paid third-party web services. notMusic builds in an automated, fuzzy-scored Spotify-to-YouTube Music migration engine with human-in-the-loop review.

### 1.3 Target Users and Use Cases
- **Audiophiles and High-Fidelity Enthusiasts:** Users seeking lossless CD-quality (16-bit/44.1 kHz), hi-res (24-bit/96 kHz+), or spatial Dolby Atmos audio while retaining YouTube Music's recommendation algorithms and discovery feeds.
- **Resource-Conscious Desktop Users & Gamers:** Users running resource-intensive games or development environments who require a zero-bloat background audio player with global hotkeys and Discord integration.
- **Karaoke & International Music Listeners:** Listeners of K-Pop, J-Pop, C-Pop, anime soundtracks, or Arabic/Hebrew songs who need real-time romanized, translated, or right-to-left syllable-synced lyrics.
- **Collaborative Listeners:** Friends or remote co-workers sharing synchronous, low-latency audio playback ("Jam" rooms) without passing proprietary audio streams through a relay server.

### 1.4 Main Features and Capabilities
- **YouTube Music Streaming Engine:** Anonymous playback via the Apple `VISIONOS` InnerTube client (requiring no cipher deobfuscation or PO tokens) and signed-in 256 kbps high-quality playback for Premium accounts via `web_music` client.
- **In-Process JavaScript Challenge Solver:** Embedded QuickJS engine (`rquickjs`) that compiles and evaluates YouTube's `base.js` bytecode to solve signature and throttling `n`-parameter challenges in memory.
- **Lossless & Dolby Atmos Subsystem:** Dynamic querying of hi-res addon providers; parallel downloading of DASH MPD manifests; software decoding of Dolby E-AC-3 JOC streams into 16-bit stereo PCM via `filmcraft-ac3`.
- **High-Performance Audio Pipeline:** Lock-free atomic audio status monitoring (`AudioStatus`), smooth position extrapolation, cubic loudness volume curve, ReplayGain/YouTube loudness normalization, automatic crossfading, and DJ-style Automix transitions.
- **GPU-Accelerated Visuals & Shaders:** Real-time fluid mesh gradient background rendered via OpenGL (`glow`) or Vulkan/Metal (`wgpu`), with audio-reactive displacement driven by an output loudness meter.
- **20+ Designer Theme Presets:** Visual aesthetics replicating Apple Music v3, Spotify, Tidal, Ad NextGen, Fluent, Glassy Blur, Lucid, and custom dynamic covers with embedded preview assets.
- **Advanced Synchronized Karaoke:** Word-by-word and syllable-by-syllable text layout engine supporting cubic Bézier easing, Gaussian blur text glow shaders, progressive character lighting, and instrumental breaks with progress dots.
- **Spotify Migration Wizard:** OAuth-authenticated extraction of Spotify playlists and Liked Songs, multi-pass title/artist fuzzy scoring against YouTube Music, conflict resolution (`Doubt`), and batched playlist writing.
- **Real-Time "Jam" Sessions:** Cloudflare Durable Object WebSocket relay synchronizing playback positions, play/pause states, and track queues among up to 16 participants with clock drift compensation.
- **Cross-Platform Deployments:** Native support for Windows (x86_64 PE with embedded SegmentHeap manifest), Android APK (`cargo-apk` native activity), macOS (`.app` bundle and DMG), and Linux.

### 1.5 Technology Stack

| Layer | Technologies / Crates |
| :--- | :--- |
| **Language & Toolchain** | Rust 2024 Edition (`rustc 1.100.0`), Cargo |
| **UI Framework** | `egui 0.37.0`, `eframe 0.37.0` (Glow / WGPU backends) |
| **Audio Core & Decoding**| `rodio 0.22.2`, `cpal`, `symphonia 0.5.5` (AAC, MP4, FLAC, ALAC, MP3, Vorbis), `filmcraft-ac3 0.9.0` (Dolby Atmos), `rusty-opus 1.0.2` |
| **Async Runtime & Net** | `tokio 1.53.2` (multi-threaded), `reqwest 0.12` (Gzip, SOCKS5, Rustls/Native-TLS), `futures-util 0.3.34` |
| **JS Engine & Scripting**| `rquickjs 0.14.0` (QuickJS C library embedded for signature solving) |
| **OS Integrations** | `windows 0.62.2` (Win32, DWM, GDI, Shell, COM), `keyring 3.6.3` (Credential Manager / Keychain / Secret Service), `souvlaki 0.8.3` (SMTC / MPRIS), `tray-icon 0.26.1` |
| **Webview & Auth** | `wry 0.57.0`, `tao 0.37.1` (Edge WebView2 child process isolation) |
| **Cloud Infrastructure**| Cloudflare Workers, Rust `workers-rs 0.7.4`, Durable Objects (SQLite-backed) |

### 1.6 General Technical Characteristics
- **Binary Architecture:** Dual-target compilation as both a standalone executable binary (`[[bin]] name = "notmusic"`) and a shared/static library (`[lib] crate-type = ["cdylib", "rlib"]`) for Android JNI native activity.
- **Memory Safety:** Strict adherence to safe Rust; isolated `unsafe` blocks exclusively for Win32 API calls, QuickJS FFI bindings, raw window handle extraction, and OpenGL string queries.
- **Heap Optimization:** Windows PE manifest embeds `SegmentHeap` configuration, mitigating long-term heap fragmentation and returning physical pages to the OS after large JSON parses or image decodes.
- **Multi-Process Architecture:** Webviews for Google authentication, Spotify login, and Cloudflare Turnstile token acquisition are isolated into dedicated child processes (`--login`, `--spotify-login`, `--turnstile`), ensuring web rendering crashes cannot bring down audio playback.

### 1.7 Project Lineage, Daily Reports & Multi-Build Evolution

#### 1.7.1 Historical Lineage
The codebase has evolved through four major generational phases preserved in project archives and commit history:
1. **Jacky Chan's BitChord PC Continued:** The original desktop application establishing the native Rust/egui/rodio architecture for YouTube Music playback.
2. **LoserDenji's Bitchord Desktop Revived:** Continued desktop maintenance, refining the macOS bundle structure and Apple Silicon packaging.
3. **Not BitChord / BitChord Sample:** Transitional prototype retained in workspace historical reports (`NotMusic/Daily Report/`), proving the feasibility of high-performance desktop music players without Electron or React.
4. **notMusic 1.0.0 (by Fumakill4 / C. Tambayong):** The modern incarnation ("Not Apple. Not Spotify. Just Music."). Fully standardized branding, custom typography, audio output device enumeration, responsive mobile layout, and Android native activity compilation.

#### 1.7.2 Multi-Build Evolution Analysis (Daily Reports & Git History)
- **Build 1 (2026-11-10) [Source: `Daily Report/20261110 - NotMusic 1.0.0 Native Rust Port.md`]:**
  - Forked from BitChord Sample, retaining the native Rust, egui/eframe, and Rodio audio foundation.
  - Rebranded binary to `notmusic` and application identifier to `com.fumakill4.notmusic`.
  - Icon generation from `Glossy Pink Musical Note Icon.png` to multi-resolution Windows ICO and macOS `.icns`.
  - Added Settings › Version & Updates with unauthenticated GitHub Releases checking against `fumakill4/NotMusic`.
  - Initial Apple Silicon macOS DMG packaging (`NotMusic-v1.0.0-macos-arm64.dmg`).
- **Build 2 (2026-11-10) [Source: `Daily Report/20261110 - NotMusic 1.0.0 Native Rust Port.md`, line 46]:**
  - Integrated white NotMusic wordmark into the sidebar navigation rail (`assets/icon/notmusic-wordmark.png`).
  - Set default first-launch geometry to a centered 1100 × 740 pt window rather than defaulting to an unconstrained maximized state.
  - Added centered Settings footer citing `NotMusic v1.0.0 (build 2)` and creator attribution (`C. Tambayong`).
  - Removed macOS MiniPlayer inner rounded background border, allowing native window corners to frame the view.
- **Build 3 (2026-11-10) [Source: `Daily Report/20261110 - Save Point - MiniPlayer Reference Layout.md`]:**
  - Removed rectangular dark gradient band extending behind the floating player capsule (`src/ui/shell.rs`).
  - Re-architected MiniPlayer as a floating square 340 × 340 pt artwork window with an interactive hover-reveal control deck.
  - Switched macOS packaging to use the local stable signing identity (`Chris Tambayong Code Signing`) with ad-hoc fallback.
- **Build 4 & 5 (2026-11-14 / 2026-11-15) [Source: Active Workspace]:**
  - Advanced internal build number to `5` (`BUILD_NUMBER = "5"` in `src/lib.rs` and `src/main.rs`).
  - Exposed hardware audio output device selector in the player bar and settings.
  - Integrated Android native activity support (`src/lib.rs`, `apk_runner.bat`, `release.keystore`, and `Build-Android-APK.bat`).
  - Added three-tier performance and battery profiles (`PerfMode: Low, Medium, High`).
  - Added responsive dynamic mobile layout reflow (`is_mobile()`, `mobile_top_bar()`, `mobile_player_bar()`, `bottom_nav()`).

---

## Chapter 2 — System Architecture & Subsystem Boundaries

### 2.1 Overall Architecture
notMusic is structured around an event-driven, decoupled actor architecture with strict separation between the User Interface (UI), the Network Backend (`Backend`), the Audio Synthesis Engine (`audio`), and external Platform Integrations. Communication between subsystems is mediated exclusively through non-blocking unbounded channels (`crossbeam-channel`) and lock-free atomic state snapshots (`AudioStatus`).

### 2.2 System Architecture Diagram

```mermaid
flowchart TD
    subgraph UI_Layer ["User Interface Layer (Main Thread - egui / eframe)"]
        App["ui::App\nMain Event Loop & View State"]
        Shell["ui::shell\nTitlebar, Sidebar, Nav, PlayerBar"]
        Pages["ui::pages\nHome, Explore, Library, Artist, Album"]
        Karaoke["ui::karaoke\nSyllable-Synced Glowing Lyrics"]
        NowPlaying["ui::nowplaying\nFull-Screen Album Art & Controls"]
        ShaderBG["shader::Background\nFluid Mesh GPU Shader (Glow/WGPU)"]
    end

    subgraph Audio_Subsystem ["Audio Subsystem (Dedicated High-Priority Thread)"]
        AudioThread["audio::run()\nAudio Processing Thread"]
        AudioStatus["audio::AudioStatus\nLock-Free Atomic Status Snapshot"]
        RodioSink["rodio::Sink & cpal Device\nHardware Output"]
        Decoders["TrackDecoder\n(Rodio / Opus / Filmcraft AC-3 PCM)"]
        Mixer["MixFx & Automix\nCrossfade & Equalization"]
    end

    subgraph Backend_Subsystem ["Backend & Network Subsystem (Tokio Multi-Thread)"]
        BackendActor["backend::Backend\nRequest Dispatcher & Coordinator"]
        Api["ytmapi::Api\nInnerTube Web Client & Auth Session"]
        StreamPipeline["stream::Shared\nBlock-Based Concurrent Audio Buffer"]
        JSCSolver["jsc::Solver\nQuickJS Bytecode Engine"]
        HiresClient["hires::Client\nAudiophile Source Scorer & DASH Parser"]
        LyricsClient["lyrics::Client\n16-Provider Lyric Aggregator"]
        TransferEngine["transfer::Transfer\nSpotify Matching & Migration"]
        JamClient["jam::Jam\nWebSocket Sync Protocol"]
    end

    subgraph Platform_Integrations ["OS & External Subsystems"]
        CredStore["OS Credential Manager / Keychain\n(vault.rs via keyring)"]
        ChildWebviews["wry / tao Child Processes\n(--login, --spotify-login, --turnstile)"]
        OSMedia["souvlaki (SMTC / MPRIS / NowPlaying)\nWindows Taskbar Thumbbar"]
        SysTray["tray-icon / GTK\nSystem Tray Menu"]
        DiscordRPC["discord-rich-presence\nIPC Socket"]
        CloudflareRelay["Cloudflare Workers & Durable Objects\n(Jam Listen Together)"]
    end

    %% Communications
    App -->|Req (via channel)| BackendActor
    BackendActor -->|Resp (via channel)| App
    App -->|AudioCmd (via channel)| AudioThread
    AudioThread -->|AudioEvent (via channel)| App
    AudioThread -.->|Atomic Updates| AudioStatus
    App -.->|Polls Atomic State| AudioStatus

    BackendActor --> StreamPipeline
    StreamPipeline --> Decoders
    Decoders --> Mixer
    Mixer --> RodioSink

    BackendActor --> Api
    BackendActor --> JSCSolver
    BackendActor --> HiresClient
    BackendActor --> LyricsClient
    BackendActor --> TransferEngine
    BackendActor --> JamClient

    Api -.-> CredStore
    BackendActor -.-> ChildWebviews
    App -.-> OSMedia
    App -.-> SysTray
    App -.-> DiscordRPC
    JamClient <-->|WSS JSON Protocol| CloudflareRelay
```

### 2.3 Component Responsibilities & Boundaries

| Component | Module Path | Primary Responsibility | Threading / Concurrency Model |
| :--- | :--- | :--- | :--- |
| **Application UI** | `src/ui/` | Renders user views, handles mouse/touch events, drives animations, translates layout for desktop/mobile. | Main GUI Thread (60–144 Hz frame loop). |
| **Backend Actor** | `src/backend.rs` | Dispatches asynchronous data requests (`Req`), manages session rotation, coordinates track prefetching. | Tokio worker pool (`net`, 2 threads). |
| **Audio Engine** | `src/audio.rs` | Consumes decoded audio samples, executes smooth seeking, crossfading, volume scaling, and loudness normalization. | Dedicated OS thread; real-time audio callback. |
| **Stream Buffer** | `src/stream.rs` | Multi-block concurrent HTTP streaming buffer supporting random-access reads, prefetching, and windowing. | Tokio async download tasks + blocking reader mutexes. |
| **InnerTube API** | `src/ytmapi.rs`, `ytm.rs` | Low-level HTTP communication with YouTube Music InnerTube endpoints, parsing protobuf/JSON structures. | Async Tokio tasks. |
| **JS Challenge Solver** | `src/jsc.rs` | Solves YouTube signature deciphering and `n`-parameter throttling challenges using QuickJS. | Dedicated worker thread to avoid blocking Tokio pool. |
| **Hi-Res Resolver** | `src/hires.rs`, `dash.rs` | Scrapes audiophile APIs, scores candidates, parses MPEG-DASH MPDs, and decodes Dolby Atmos streams. | Async HTTP downloads + `spawn_blocking` decode. |
| **Lyric Subsystem** | `src/lyrics.rs` | Queries 16 lyric providers in parallel, parses LRC/QRC/TTML formats, extracts syllable timing. | Asynchronous concurrent tasks (`FuturesUnordered`). |
| **OS Credential Vault**| `src/vault.rs` | Securely stores session cookies across Windows Credential Manager, macOS Keychain, and Linux Secret Service. | Synchronous calls protected by global mutex lock. |
| **Isolated Webviews** | `src/login.rs`, `turnstile.rs` | Executes system web engines (WebView2) in sub-processes for Google OAuth and Cloudflare challenges. | Separate OS processes communicating via IPC stdout/stderr. |

---

## Chapter 3 — Project Directory & File Structure

### 3.1 Workspace Hierarchy

```text
c:\Users\Elang\Documents\hiress projek\
├── Build-Android-APK.bat          # Root build script orchestrating Android aarch64 APK compilation
├── build_check.ps1               # PowerShell environment setup for GCC/Cargo check
├── build_release.ps1             # PowerShell script compiling optimized release binary + DLL staging
├── notMusic.apk                  # Compiled Android release APK package (13.4 MB)
├── Run-notMusic.bat              # Convenience launcher for target/release/notmusic.exe
├── windres_wrapper.c             # Custom C wrapper resolving 8.3 short paths for MinGW windres.exe
├── w64devkit\                    # Embedded x86_64 MinGW-w64 GCC 16.2.0 toolchain
└── NotMusic\                     # Primary Rust project repository root
    ├── .gitignore                # Git ignore configuration
    ├── apk_runner.bat            # Android SDK/NDK path setup and cargo-apk wrapper
    ├── build.rs                  # Build script: PE icon embedding, theme cover embedding, SegmentHeap
    ├── Cargo.lock                # Deterministic dependency resolution lockfile
    ├── Cargo.toml                # Project manifest, dependencies, profiles, and Android permissions
    ├── CODE_SIGNING.md           # Documentation for macOS / Windows signing keys
    ├── LICENSE                   # GNU General Public License v3.0 text
    ├── README.md                 # Project README, screenshots, and build prerequisites
    ├── release.keystore          # Keystore for signing Android release APKs
    ├── assets\                   # Application static runtime assets
    │   ├── branding\             # Official notMusic logotypes and banners
    │   ├── icon\                 # Application icons and runtime selectable variants (.ico, .svg)
    │   ├── quality\              # Hi-res audio badge icons (lossless.png, atmos.png)
    │   └── themes\               # Theme presets JSON and embedded cover thumbnails
    ├── docs\                     # Documentation images and release artifacts
    ├── installer\                # Inno Setup Windows installer script (notmusic.iss)
    ├── linux\                    # Desktop entries and icons for Linux packaging
    ├── macos\                    # macOS Info.plist and DMG creation scripts
    ├── server\                   # Cloudflare Workers Jam relay backend (Rust + workers-rs)
    │   ├── Cargo.toml            # Server crate manifest
    │   ├── wrangler.jsonc        # Cloudflare Wrangler configuration
    │   ├── smoke\                # End-to-end WebSocket test client for Jam relay
    │   └── src\lib.rs            # Jam server implementation (Durable Objects, SQLite, WSS)
    ├── site\                     # Static landing page, webmanifest, and Jam stats dashboard
    ├── src\                      # Primary Rust application source code (43 root files)
    │   ├── lib.rs                # Library root, Android JNI main entry, cross-platform exports
    │   ├── main.rs               # Desktop executable entry point, child process router, eframe init
    │   ├── appicon.rs            # Dynamic window/taskbar icon switcher and variant manager
    │   ├── apple.rs              # Apple Music web scraper: developer tokens, motion art, artist clips
    │   ├── art.rs                # Artwork dominant color palette extraction and mesh blur generator
    │   ├── artist_signature.rs   # Artist signature scraper and whitening texture processor
    │   ├── audio.rs              # Real-time audio engine, Rodio integration, Automix, atomic status
    │   ├── backend.rs            # Core async backend actor, request/response channels, session keepalive
    │   ├── bidi.rs               # Right-to-left (Arabic/Hebrew) bidirectional text layout engine
    │   ├── dash.rs               # MPEG-DASH manifest parser and Dolby Atmos (E-AC-3) stereo decoder
    │   ├── deeplink.rs           # Protocol registration (ytm-rs://) and single-instance IPC named pipe
    │   ├── discord.rs            # Discord Rich Presence IPC client
    │   ├── downloads.rs          # Offline track downloader, disk caching, and MP4/ID3 metadata tagger
    │   ├── fullscreen.rs         # Win32 borderless fullscreen, monitor work area, DWM corner control
    │   ├── hires.rs              # Audiophile addon client, candidate ranker, and format selector
    │   ├── images.rs             # Egui BytesLoader disk-cached image loader with LRU trimming
    │   ├── innertube.rs          # Unciphered visionOS InnerTube player and Android VR album queue
    │   ├── jam.rs                # Client-side WebSocket synchronization engine for Jam rooms
    │   ├── jsc.rs                # Embedded QuickJS solver for YouTube signature / n-param challenges
    │   ├── lastfm.rs             # Last.fm scrobbler, Now Playing updater, offline scrobble queue
    │   ├── logging.rs            # Multi-output logger (stderr + app.log) and custom panic hook
    │   ├── login.rs              # WebView2 Google & Spotify OAuth session capture supervisor
    │   ├── lyrics.rs             # Multi-source lyrics engine: LRC, QRC, TTML parsers, 16 providers
    │   ├── media.rs              # OS media integration (SMTC / MPRIS) & Windows taskbar thumbbar
    │   ├── model.rs              # Core data models: Track, Thumb, Card, Shelf, Target, Link, Chip
    │   ├── motion.rs             # Video motion cover abstraction
    │   ├── opus.rs               # Symphonia-based Opus audio decoder for WebM streams
    │   ├── preset.rs             # 20+ Theme presets: Apple Music, Spotify, Tidal, styling parameters
    │   ├── proxy.rs              # HTTP/HTTPS/SOCKS5 proxy manager and in-process SOCKS5 relay
    │   ├── renderer.rs           # Graphics backend switcher: OpenGL (Glow) vs Vulkan/Metal (WGPU)
    │   ├── shader.rs             # Fluid GPU mesh gradient background shader (GLSL & WGSL)
    │   ├── sponsorblock.rs       # SponsorBlock API client for skipping non-music segments
    │   ├── stream.rs             # Block-based streaming buffer, random access reader, TrackDecoder
    │   ├── theme.rs              # Theme tokens, font loader (zero-copy mmap), system accent reader
    │   ├── transfer.rs (submod)  # Spotify-to-YouTube Music migration coordinator
    │   ├── translate.rs          # Lyric romanization and multi-language translation client
    │   ├── tray.rs               # System tray icon with context menu (Play, Pause, Skip, Quit)
    │   ├── turnstile.rs          # Cloudflare Turnstile token acquisition runner
    │   ├── update.rs             # GitHub release checker, portable binary swapper, update extractor
    │   ├── vault.rs              # Secure credential store wrapper (Windows Credential Manager)
    │   ├── webmusic.rs           # Signed-in YouTube Music web client player for Premium 256 kbps
    │   ├── ytdlp.rs              # Fallback audio stream resolver using external yt-dlp binary
    │   ├── ytm.rs                # High-level YouTube Music JSON parser (home, shelves, watchtime)
    │   ├── ytmapi.rs             # Low-level YouTube Music InnerTube HTTP client with cookie rotation
    │   ├── media/                # Media submodules
    │   │   └── thumbbar.rs       # Windows Win32 ITaskbarList3 thumbnail button controller
    │   ├── transfer/             # Transfer submodules
    │   │   ├── mod.rs            # Spotify migration algorithm, fuzzy title/artist matching
    │   │   └── spotify.rs        # Spotify Web API client (OAuth token, playlists, saved tracks)
    │   └── ui/                   # User Interface implementation (23 files)
    │       ├── mod.rs            # Main App struct, state machine, event routing, dialog stack
    │       ├── account.rs        # Account switcher dialog and profile popover
    │       ├── actions.rs        # Context menu action handlers (AddToPlaylist, Share, Like)
    │       ├── collections.rs    # Album and playlist grid/list rendering
    │       ├── dev.rs            # In-app developer tools, debug telemetry, benchmark hooks
    │       ├── dialogs.rs        # Modal dialogs (CreatePlaylist, DeleteConfirmation, Shortcuts)
    │       ├── glyphs.rs         # Icon glyph rasterizer and custom texture font rendering
    │       ├── integrations.rs   # Settings panels for Discord RPC, Last.fm, and Listen Together
    │       ├── jam.rs            # Jam room lobby, member list, host controls, chat/sync UI
    │       ├── karaoke.rs        # Word-by-word syllable karaoke renderer with Gaussian glow
    │       ├── lists.rs          # Virtualized track list widgets with drag-drop reordering
    │       ├── lyric_prefs.rs    # Lyric configuration panel (provider ordering, Romanization)
    │       ├── mini.rs           # Floating, resizable picture-in-picture mini-player
    │       ├── notes.rs          # Audio release notes and changelog presentation modal
    │       ├── nowplaying.rs     # Full-window Now Playing screen, cover art, track credits
    │       ├── pages.rs          # Page renderers: Home, Explore, Library, Artist, Search, Settings
    │       ├── playback.rs       # Volume slider, EQ controls, audio output device selector
    │       ├── queue.rs          # Upcoming track queue drawer, history, and autoplay toggle
    │       ├── responses.rs      # Backend response handler converting `Resp` into UI mutations
    │       ├── shell.rs          # App shell: custom title bar, sidebar, top bar, player footer
    │       ├── titlebar.rs       # Win32 custom frameless window controls and resize hitboxes
    │       ├── transfer.rs       # Spotify transfer wizard, progress visualizer, match review
    │       └── widgets.rs        # Reusable buttons, sliders, badges, and animated cards
    └── target/                   # Build artifacts directory (release binaries, APKs, objects)
```

### 3.2 Key Supporting Scripts & Build Files
- **`Build-Android-APK.bat`:** Batch script invoking `apk_runner.bat` to compile `notMusic` targeting `aarch64-linux-android`, producing an optimized APK signed with `release.keystore`, copying it to the workspace root as `notMusic.apk`.
- **`build_release.ps1`:** Release build automation for Windows x86_64 using `w64devkit` MinGW GCC 16.2.0. Compiles release binary with 4 parallel jobs, automatically detects and copies `WebView2Loader.dll` from the `webview2-com-sys` build directory adjacent to `notmusic.exe`.
- **`windres_wrapper.c`:** Custom C bridge executable addressing MinGW `windres` bugs where command-line include paths containing spaces fail to parse. Resolves Windows 8.3 short names (`GetShortPathNameW`) before forwarding to the true GNU resource compiler.
- **`NotMusic/build.rs`:** Rust build script. Compiles `assets/icon/icon.ico` and embeds the `SegmentHeap` manifest into the Windows PE binary using `winresource`. Also reads `assets/themes/covers/*.jpg` and generates an embedded Rust array lookup table in `$OUT_DIR/theme_covers.rs`.

---


---

## Chapter 4 — Code Architecture & Module Organization

### 4.1 Crates, Targets and Modularity
The codebase is organized as a unified workspace crate named `notmusic` [Source: `NotMusic/Cargo.toml`, line 2]. It defines both a library target (`src/lib.rs`) and an executable binary target (`src/main.rs`). The library target allows compilation as a C-dynamic library (`cdylib`) and Rust static library (`rlib`) for Android Native Activity deployment, while the binary target produces the desktop executable.

The root module tree encompasses 43 distinct modules, maintaining strong encapsulation and strict separation of concerns.

```mermaid
graph TD
    Main["main.rs / lib.rs (App Entry)"]
    Model["model.rs (Core Domain Entities)"]
    BackendMod["backend.rs (Async Actor & Dispatcher)"]
    AudioMod["audio.rs (Audio Engine & Mixer)"]
    StreamMod["stream.rs (Buffer & Decoders)"]
    UIMod["ui::* (GUI & Presentation)"]
    
    APIMod["ytmapi.rs & ytm.rs (InnerTube Client)"]
    HiresMod["hires.rs & dash.rs (Lossless & Atmos)"]
    LyricsMod["lyrics.rs & translate.rs (Lyric Engine)"]
    JamMod["jam.rs (WebSocket Sync)"]
    TransferMod["transfer::* (Spotify Migrator)"]
    PlatformMod["vault.rs, login.rs, media.rs, tray.rs, discord.rs"]

    Main --> BackendMod
    Main --> AudioMod
    Main --> UIMod
    Main --> PlatformMod

    BackendMod --> Model
    BackendMod --> APIMod
    BackendMod --> StreamMod
    BackendMod --> HiresMod
    BackendMod --> LyricsMod
    BackendMod --> JamMod
    BackendMod --> TransferMod

    StreamMod --> AudioMod
    UIMod --> Model
    UIMod --> AudioMod
    UIMod --> BackendMod
```

### 4.2 Core Structs, Enums, and Domain Entities

#### 4.2.1 Data Models (`src/model.rs`)
- **`Thumb` [Source: `src/model.rs`, lines 4–8]:**
  Represents an image asset with `url: String`, `width: u32`, and `height: u32`.
  - `square_uv(&self) -> egui::Rect` [Source: lines 13–26]: Calculates UV texture mapping coordinates to crop 16:9 or 4:3 video thumbnails into centered square album art, eliminating letterboxing.
- **`Link` [Source: `src/model.rs`, lines 30–34]:**
  Represents clickable navigational text with `name: String` and optional browse identifier `id: Option<String>` (artist channel or album browse id).
- **`Track` [Source: `src/model.rs`, lines 37–52]:**
  Core audio entity containing `id: String`, `title: String`, `artists: Vec<Link>`, `album: Option<Link>`, `duration: Option<u32>`, `thumbs: Vec<Thumb>`, `track_nr: Option<u16>`, `plays: Option<u64>`, and `music_video: bool`.
  - `artist_line(&self) -> String` [Source: lines 55–57]: Formats multiple artist links into a comma-separated string.
- **`Target` [Source: `src/model.rs`, lines 115–120]:**
  Navigation target enum specifying what an interactive UI element opens: `Song(Track)`, `Album(String)`, `Playlist(String)`, or `Artist(String)`.
- **`Card` [Source: `src/model.rs`, lines 123–132]:**
  Visual tile entity for grid rendering, holding `title`, `subtitle`, `thumbs`, `target`, `round` (boolean for artist circles), and subtitle artist links.
- **`Shelf` and `ShelfKind` [Source: `src/model.rs`, lines 135–149]:**
  Represents a horizontal catalog section (e.g., "Quick picks" or "Listen again"), displaying either `Cards(Vec<Card>)` or a matrix of `Songs { tracks: Vec<Track>, rows: usize }`.

#### 4.2.2 Backend Messaging Entities (`src/backend.rs`)
- **`Req` (Request Enum) [Source: `src/backend.rs`, lines 21–100]:**
  Encompasses 38 distinct asynchronous commands dispatched from UI to Backend, including:
  - `Home(Option<String>)`: Request home recommendation feed filtered by mood chip.
  - `Explore(Vec<String>)`: Request charts, trends, and new releases.
  - `Search(String)` / `Suggest { query, round }`: Catalog search and autocomplete.
  - `Play { video_id, generation, at, report, song_of, song, track }`: Resolve and stream an audio track.
  - `Prefetch { video_id, song_of, track }`: Asynchronously pre-buffer an upcoming queue item.
  - `Lyrics(Track)` / `LyricsExtras`: Fetch synchronized lyrics, romanization, and translations.
  - `Segments { video_id }`: Retrieve SponsorBlock non-music segment timestamps.
  - `Download { track, for_video }`: Save audio locally with embedded metadata tags.
  - `Like` / `LikeMany` / `Dislike`: Account library interactions.
  - `CreatePlaylist` / `EditPlaylist` / `AddToPlaylist` / `RemoveFromPlaylist` / `DeletePlaylist`: Playlist CRUD.
  - `SwitchChannel { page_id, epoch }`: Switch between Google account brand channels.
- **`Resp` (Response Enum) [Source: `src/backend.rs`, lines 246–303]:**
  Encompasses 35 response messages emitted from Backend to UI over unbounded crossbeam channels, including `Home`, `Explore`, `Search`, `Collection`, `Artist`, `Library`, `Lyrics`, `Segments`, `AudioInfo`, `PlayingAs`, and `PlayError`.

#### 4.2.3 Audio Subsystem Entities (`src/audio.rs`)
- **`AudioCmd` [Source: `src/audio.rs`, lines 19–42]:**
  Commands sent from UI/Backend to the dedicated audio thread: `Start`, `Replace`, `Pause`, `Resume`, `Stop`, `Handoff`, `Seek(Duration)`, `SeekLive { pos, at }`, `Volume(f32)`, `DeviceLost`, `SetDevice(Option<String>)`.
- **`AudioEvent` [Source: `src/audio.rs`, lines 44–52]:**
  Events emitted by the audio thread back to the UI: `Finished { generation }`, `Ending { generation }` (notifying that the track is near its end for crossfading), `Interrupted { generation, at, reason }`, and `Error(String)`.
- **`AudioStatus` [Source: `src/audio.rs`, lines 61–91]:**
  Lock-free, atomic state structure shared between the audio engine and UI:
  - `position_ms: AtomicU64` and `sampled_at: AtomicU64`: Current sample position and epoch timestamp used for sub-millisecond smooth interpolation (`position_smooth()`).
  - `duration_ms: AtomicU64`: Track total length in milliseconds.
  - `playing: AtomicBool`: Binary playback state.
  - `wanted_gen: AtomicU64`: Active generation ID to discard stale audio decoders.
  - `volume: AtomicU32`: Volume float bits.
  - `normalize: AtomicBool`: Toggle for YouTube loudness target normalization (-14 LUFS).
  - `level: AtomicU32`: Smoothed output loudness (0.0..1.0) feeding the GPU shader.
  - `bpm: AtomicU32`: Real-time tempo estimate calculated by `Tempo` analyzer.
  - `mix_active: AtomicBool`: Flag indicating active Automix / crossfade handoff.

#### 4.2.4 Streaming & Decoder Entities (`src/stream.rs`)
- **`Format` [Source: `src/stream.rs`, lines 46–55]:**
  Audio container format enum: `Aac` (MP4 container), `Opus` (WebM container), `File { hint, mime }` (FLAC, ALAC, WAV, MP3, Vorbis), and `Pcm { rate, channels }` (interleaved signed 16-bit little-endian raw samples).
- **`Shared` [Source: `src/stream.rs`, lines 106–123]:**
  Central thread-safe, block-based downloading buffer. Contains a `Mutex<Inner>` managing a vector of optional byte blocks (`Vec<Option<Bytes>>`), a `Condvar` notifying waiting reader threads, `loudness_db: Option<f32>`, `total: u64` byte count, and watch channels for task completion.
- **`TrackDecoder` [Source: `src/stream.rs`, lines 608–613]:**
  Unified audio decoding enum implementing `rodio::Source` and `Iterator<Item = rodio::Sample>`:
  - `Rodio(rodio::Decoder<StreamReader>)`: Native Symphonia/Rodio decoders.
  - `Opus(Box<crate::opus::OpusSource>)`: Direct Opus decoder for WebM streams.
  - `Pcm(PcmSource)`: Raw PCM source streaming decoded Dolby Atmos audio.

---

## Chapter 5 — Core Application Logic & Functional Workflows

### 5.1 Anonymous & Authenticated Audio Streaming Pipeline

#### 5.1.1 Purpose
Resolves a playable, high-bitrate audio stream for any YouTube Music track ID, bypassing YouTube's anti-scraping cipher deobfuscation challenges and IP rate-limiting without requiring users to sign in, while granting signed-in Premium users 256 kbps high-fidelity streams.

#### 5.1.2 Execution Sequence
1. **Triggering:** Triggered by user selecting a track or by autoplay/queue progression emitting `Req::Play` [Source: `src/backend.rs`, lines 81, 740].
2. **Music Video Detection:** If the track is an official music video (`t.music_video == true`), the backend immediately dispatches an asynchronous lookup for its studio album song version [Source: `src/backend.rs`, lines 770–810].
3. **Hi-Res Addon Race:** Simultaneously, if configured hi-res addon sources exist, the backend races them with a 12-second timeout (`HIRES_WAIT`) against YouTube [Source: `src/backend.rs`, line 448].
4. **YouTube Client Selection:**
   - **Signed-In Premium Account:** Invokes `webmusic::audio_stream()` as the YouTube Music Web client (`web_music`), requesting 256 kbps AAC (itag 141) or 160 kbps Opus (itag 251) [Source: `src/webmusic.rs`, line 150]. Challenges in the stream URL are passed to `jsc::Solver`.
   - **Anonymous / Free Account:** Invokes `innertube::audio_stream()` masquerading as Apple `VISIONOS` client (`clientName: "VISIONOS"`, `clientVersion: "1.02"`) [Source: `src/innertube.rs`, lines 71–88]. The visionOS client returns completely unciphered URLs directly playable from `googlevideo.com` without signature deobfuscation or Proof-of-Origin (PO) tokens.
5. **Fallback:** If native InnerTube calls fail with HTTP 403 Forbidden, the backend attempts local `ytdlp::run()` if installed on the host [Source: `src/ytdlp.rs`, lines 77–100].
6. **Buffering & Decoding:** Constructs `stream::Shared`, spawning background Tokio tasks fetching blocks in 128 KiB chunks. The audio thread receives an `AudioCmd::Start` with a `TrackDecoder` reading from `StreamReader` [Source: `src/audio.rs`, line 22].

```mermaid
sequenceDiagram
    autonumber
    actor User
    participant UI as ui::App
    participant BE as backend::Backend
    participant IT as innertube::audio_stream
    participant WM as webmusic::audio_stream
    participant JSC as jsc::Solver (QuickJS)
    participant Str as stream::Shared
    participant Audio as audio::run()

    User->>UI: Clicks Track
    UI->>BE: Req::Play { video_id, generation }
    alt Account is Signed-In Premium
        BE->>WM: audio_stream(video_id, cookie)
        WM->>JSC: solve(n, sig)
        JSC-->>WM: (solved_n, solved_sig)
        WM-->>BE: Stream URL (256 kbps AAC)
    else Anonymous or Standard Account
        BE->>IT: audio_stream(video_id, visitor_data)
        Note over IT: Uses Apple VISIONOS client<br/>Returns plain unciphered URL
        IT-->>BE: Stream URL (Opus / AAC)
    end
    BE->>Str: Shared::new(total, duration, loudness)
    BE-->>UI: Resp::AudioInfo { generation, info }
    BE->>Audio: AudioCmd::Start { generation, decoder, at: 0 }
    Audio->>Audio: Replaces active sink, begins playback
```

### 5.2 Lossless & Spatial Dolby Atmos Audio Pipeline

#### 5.2.1 Purpose
Discovers and decodes external high-fidelity audio renditions (24-bit FLAC, ALAC, WAV, and Dolby Atmos E-AC-3 JOC) from configured addon providers, prioritizing lossless quality over standard YouTube audio.

#### 5.2.2 Processing Logic
1. **Candidate Scraping & Ranking:** `hires::Client::find()` queries external provider search endpoints with normalized track title and artist name [Source: `src/hires.rs`, line 110].
2. **Fuzzy Scoring Algorithm:** Candidates are evaluated via `hires::score()` [Source: `src/hires.rs`, lines 558–590]:
   - Match points awarded for exact title matches, primary artist token equality (`same_artist()`), and track duration within ±4 seconds of YouTube's metadata.
   - Heavy penalties applied for duration discrepancies > 8 seconds or mismatched live/acoustic/remix qualifiers.
   - Bonus points awarded if Dolby Atmos is preferred and candidate has `is_atmos == true`.
3. **MPEG-DASH & Atmos Decode:**
   - When candidate URL is an MPEG-DASH manifest (`.mpd`), `dash::fetch()` downloads the MPD XML [Source: `src/dash.rs`, lines 25–48].
   - Identifies E-AC-3 JOC audio representations; downloads the initialization segment and audio media fragments concurrently across 6 parallel connections (`futures_util::stream::buffered(6)`).
   - In `tokio::task::spawn_blocking()`, invokes `filmcraft_ac3::Decoder` via `dash::decode()` [Source: `src/dash.rs`, line 183], parsing frame headers, de-interleaving surround channels, and applying a fold-down matrix to downmix multi-channel Atmos to 16-bit signed stereo PCM.
4. **Buffer Wrapping:** The resulting PCM bytes are wrapped in `Format::Pcm { rate, channels: 2 }`, generating a `TrackDecoder::Pcm(PcmSource)` fed directly to Rodio without touching disk [Source: `src/stream.rs`, line 612].

### 5.3 Real-Time Audio Playback, Seeking, Crossfade & Automix

#### 5.3.1 Purpose
Manages hardware output via `cpal`/`rodio`, providing seamless track transitions, crossfading, DJ-style Automix tempo adjustments, and sub-millisecond smooth UI progress tracking.

#### 5.3.2 Implementation Mechanics
1. **Atomic Timing Extrapolation:** The audio thread updates `position_ms` every ~100 ms. The UI calculates render-time progress via `AudioStatus::position_smooth()` [Source: `src/audio.rs`, lines 100–107]:
   $$\text{position} = \text{position\_ms} + \min(\text{now\_ms}() - \text{sampled\_at}, 250)$$
2. **Loudness Normalization:** If `normalize` is enabled, track gain is calculated using YouTube's `loudness_db` metadata relative to the -14 LUFS target [Source: `src/audio.rs`, line 685]:
   $$\text{gain} = 10^{-\frac{\text{loudness\_db}}{20}}$$
   Applied before final volume scaling, ensuring equal perceived volume across disparate tracks.
3. **Automix & Crossfade:** When an incoming track starts while an outgoing track is playing, the mixer activates `MixFx` [Source: `src/audio.rs`, line 199]. It applies a smooth-step polynomial ramp ($3x^2 - 2x^3$) or exponential DJ handoff (`mix_handoff()`) fading the outgoing song over 2–8 seconds while fading the incoming song in, preventing abrupt volume dips.
4. **Seeking via Generation Guards:** When seeking, the UI assigns an incremented `generation` counter. The audio thread drops any stale decoder whose generation does not match `wanted_gen`, preventing race conditions during rapid slider scrubbing [Source: `src/audio.rs`, lines 20–24, 68].

### 5.4 Syllable-by-Syllable Karaoke Engine & Shader Glow

#### 5.4.1 Purpose
Parses synchronized lyrics across multiple formats (LRC, QRC, TTML) and renders word-by-word, syllable-by-syllable glowing animations with right-to-left language support and instrumental countdowns.

#### 5.4.2 Implementation Mechanics
1. **Multi-Source Aggregation:** `lyrics::Client` queries 16 providers in priority order [Source: `src/lyrics.rs`, line 28]:
   - Better Lyrics Rich (TTML syllable-synced)
   - Unison Rich / Word
   - BiniLyrics Rich
   - Musixmatch RichSync
   - LRCLib Synced / Plain
2. **Parser Dispatch:**
   - **TTML (`parse_ttml`):** Extracts XML nodes `<tt:span begin="..." end="...">`, calculating exact millisecond boundaries for each syllable [Source: `src/lyrics.rs`, lines 1358–1440].
   - **QRC (`parse_qrc`):** Parses QQ Music format syllables `[offset,duration](word)` and assigns multi-singer identities [Source: `src/lyrics.rs`, lines 1160–1205].
   - **LRC (`parse_lrc`):** Parses standard `[mm:ss.xx]` line timestamps and interstitial `[offset]` tags [Source: `src/lyrics.rs`, lines 760–870].
3. **Layout & Easing:**
   - In `ui::karaoke::flow()`, text words are shaped into line blocks with bidirectional reordering via `bidi::visual_pieces()` [Source: `src/ui/karaoke.rs`, line 440].
   - Character lighting progress is driven by cubic Bézier curves (`Bezier(0.42, 0.0, 0.58, 1.0)`).
   - Glow layers are computed by `rasterize_glow()`, applying separable 1D Gaussian blur kernel convolutions (`gaussian()`, `convolve()`) over font coverage masks to paint radiant neon glows behind the active singing voice [Source: `src/ui/karaoke.rs`, lines 2063–2175].
4. **Instrumental Breaks:** Gaps between vocal lines greater than 4 seconds automatically render an animated instrumental progress pill with countdown dots pulsing to estimated track BPM [Source: `src/ui/karaoke.rs`, line 2265].

### 5.5 Real-Time "Jam" (Listen Together) Sessions

#### 5.5.1 Purpose
Synchronizes music playback among up to 16 remote users in real time using a lightweight Cloudflare Workers relay without proxying proprietary audio streams.

#### 5.5.2 Functional Sequence
1. **Room Creation / Join:** Client establishes a WebSocket connection to `wss://jam.notmusic.app/jam/{CODE}` [Source: `src/jam.rs`, lines 33–50].
2. **Cloudflare Worker Durable Object:** The server instantiates a SQLite-backed `Room` Durable Object [Source: `server/src/lib.rs`, line 72]. The host maintains authority over room state (`RoomState` containing active `video_id`, playback position, queue, and `tick`).
3. **State Broadcasting:** Every 500 ms while playing, the host emits a `Tick { at: position_ms, playing: true }`. The relay broadcasts this tick stamped with server time `ts` to all guest sockets [Source: `server/src/lib.rs`, line 210].
4. **Clock Sync & Latency Compensation:** Guests calculate network round-trip time (RTT) via periodic `ping`/`pong` exchanges. When the host position drifts by > 250 ms, the guest executes `AudioCmd::SeekLive { pos, at }`, adjusting position based on elapsed flight time [Source: `src/audio.rs`, line 34; `src/ui/jam.rs`, lines 461–525].

### 5.6 Spotify Library Migration Wizard

#### 5.6.1 Purpose
Extracts a user's Spotify playlists, saved albums, and Liked Songs, searches YouTube Music for corresponding tracks, resolves ambiguities through user review, and writes new playlists to YouTube Music.

#### 5.6.2 Processing Pipeline
1. **Authentication:** Spawns an isolated WebView2 window (`--spotify-login`) loading Spotify Accounts, intercepting the `sp_dc` session cookie [Source: `src/login.rs`, line 70].
2. **Catalog Scraping:** `transfer::spotify::Client` extracts Spotify track IDs, titles, primary artists, and album names via Spotify's internal Web API [Source: `src/transfer/spotify.rs`, line 120].
3. **Fuzzy Search & Scoring:** For each Spotify track, queries YouTube Music InnerTube search. Evaluates candidates using `transfer::score()` [Source: `src/transfer/mod.rs`, lines 1203–1240]:
   - Evaluates base title similarity, artist name containment, and track duration delta.
   - Tracks with score $\ge 70$ and duration delta $\le 3\text{s}$ are classified as automatic matches (`Search::Found`).
   - Tracks with scores between $40$ and $69$ or duration differences $> 5\text{s}$ are classified as `Search::Doubt` [Source: `src/transfer/mod.rs`, line 89].
4. **Human-in-the-Loop Review:** The user inspects ambiguous matches in the Review UI tab, auditioning candidates with one-click preview playback and manually selecting the correct target [Source: `src/ui/transfer.rs`, lines 875–1140].
5. **Batch Insertion:** Batches accepted tracks into chunks of 50, dispatching `Req::AddToPlaylist` or `Req::LikeMany` to YouTube Music [Source: `src/transfer/mod.rs`, line 600].

### 5.7 Session Persistence, Secret Vault & Token Rotation

#### 5.7.1 Purpose
Protects sensitive Google authentication cookies (`SAPISID`, `__Secure-3PSID`, `LOGIN_INFO`) against filesystem exfiltration by persisting them exclusively in the native operating system credential vault.

#### 5.7.2 Storage & Rotation Workflow
1. **OS Credential Manager Storage:** `vault::set()` targets Windows Credential Manager via `keyring` [Source: `src/vault.rs`, lines 65–76]. Because Credential Manager limits individual credentials to 2,560 bytes, large Google session blobs are automatically split into sequentially numbered chunks (`google session`, `google session #2`, etc.).
2. **Periodic Cookie Rotation:** YouTube invalidates sessions if client cookies are not refreshed. `backend::keep_signed_in()` runs a loop every 10 minutes [Source: `src/backend.rs`, lines 516–531], calling `api.rotate()` to fetch fresh session cookies from YouTube's web endpoints.
3. **Revocation Detection:** If rotation fails with `webmusic::Revoked`, `backend::check_session()` verifies whether Google issued a remote sign-out. Upon confirmation, the backend deletes vault entries and alerts the user via UI toast [Source: `src/backend.rs`, lines 536–550].

---


---

## Chapter 6 — Application Lifecycle & Execution Flow

### 6.1 Application Startup Sequence

The entry point of notMusic differs between desktop operating systems (`src/main.rs`) and Android (`src/lib.rs`).

#### 6.1.1 Desktop Startup Flow (`src/main.rs`)
1. **Windows Subsystem Configuration:** `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]` suppresses the console window on release Windows builds [Source: `src/main.rs`, line 1].
2. **Child Process Dispatching:**
   Before initializing graphic subsystems or logging, `main()` inspects command-line arguments. If an isolated helper flag is detected, execution diverts into specialized headless/webview modes:
   - `login::FLAG` (`--login`): Initializes `logging::init_child("login")` and enters `login::child_main(Site::Google, dir)` [Source: `src/main.rs`, lines 64–67].
   - `login::SPOTIFY_FLAG` (`--spotify-login`): Enters `login::child_main(Site::Spotify, dir)` [Source: `src/main.rs`, lines 69–73].
   - `turnstile::FLAG` (`--turnstile`): Enters `turnstile::child_main(dir)` [Source: `src/main.rs`, lines 74–78].
   Each child process runs its own Tao/Wry event loop and terminates independently upon token capture or window closure.
3. **Deep Link & Single-Instance IPC:**
   - Evaluates arguments for custom protocol URLs (`ytm-rs://jam/CODE` or `--show`).
   - If a running instance exists, `deeplink::forward_to_running(&code)` connects to the local named pipe (`\\.\pipe\ytm-rs-jam-{hash}` on Windows or Unix domain socket), hands off the command to the primary instance, and exits immediately (`code 0`) [Source: `src/main.rs`, lines 84–91; `src/deeplink.rs`, line 127].
4. **Environment & Logging Initialization:**
   - Invokes `logging::init(&data_dir())` to configure log redirection to `notmusic.log` with teeing to stderr [Source: `src/main.rs`, line 95].
   - Cleans old update staging directories via `update::clean_portable()` [Source: `src/main.rs`, line 99].
   - Initializes proxy settings (`proxy::init`) and developer hooks (`stream::init_dev_hooks()`) [Source: `src/main.rs`, lines 100–101].
5. **Window Viewport & Native Options Construction:**
   - Builds `egui::ViewportBuilder` with `DEFAULT_SIZE = [1100.0, 740.0]` and `MIN_SIZE = [760.0, 480.0]` [Source: `src/main.rs`, lines 52–53, 106–114].
   - Configures `.with_decorations(!ui::custom_titlebar())` (enabling frameless custom title bar on Windows).
   - Initializes renderer: OpenGL (`glow`) or Vulkan/Metal (`wgpu`) based on `renderer::init(&data_dir())` [Source: `src/main.rs`, lines 118–124].
   - Configures `persistence_path: Some(data_dir().join("app.ron"))` for session state persistence.
6. **Engine Construction (`Box::new(|cc| ...)`):**
   - Applies styling and typography: `theme::install_style(&ctx)` and `theme::install_fonts(&ctx, "inter")` [Source: `src/main.rs`, lines 144–145].
   - Initializes deep link listener thread: `deeplink::listen(wake)` [Source: `src/main.rs`, line 157].
   - Spawns dedicated audio engine thread: `audio::spawn(...)` [Source: `src/main.rs`, line 180].
   - Instantiates `backend::Backend::new(...)` with Tokio multi-thread runtime (`worker_threads: 2`) [Source: `src/main.rs`, line 184].
   - Installs custom `HttpImages` disk-cached bytes loader into `egui::Context` [Source: `src/main.rs`, lines 186–187].
   - Installs OS media flyout (`souvlaki`) and Windows Taskbar thumbnail toolbar (`thumbbar`) [Source: `src/main.rs`, lines 190–198].
   - Compiles GPU background shader (`shader::Background`) [Source: `src/main.rs`, lines 214–218].
   - Returns initialized `ui::App` struct [Source: `src/main.rs`, lines 220–230].

#### 6.1.2 Android Startup Flow (`src/lib.rs`)
1. In `android_main(app: AndroidApp)`, initializes `android_logger` with log level `Info` and tag `notMusic` [Source: `src/lib.rs`, lines 84–92].
2. Sets static `ANDROID_APP` cell for native asset access.
3. Sets `data_dir` to `/data/data/com.notmusic.app/files` [Source: `src/lib.rs`, line 71].
4. Configures `eframe::NativeOptions` with `android_app: Some(app)` and OpenGL ES (`Renderer::Glow`) [Source: `src/lib.rs`, lines 106–115].
5. Disables tray icon and desktop-specific OS media handles, launching `ui::App` with mobile viewport flags [Source: `src/lib.rs`, line 167].

### 6.2 Application Lifecycle Sequence Diagram

```mermaid
sequenceDiagram
    autonumber
    participant OS as Operating System / Shell
    participant Main as main.rs
    participant Pipe as deeplink IPC Pipe
    participant Log as logging::init
    participant Audio as audio::spawn()
    participant BE as backend::Backend (Tokio)
    participant Eframe as eframe::run_native
    participant App as ui::App

    OS->>Main: Process Launch (args)
    alt CLI Flag is --login / --spotify-login / --turnstile
        Main->>Main: Enter child_main() Webview Loop
        Main-->>OS: Exit code 0
    else Normal App Launch
        Main->>Pipe: Check for running instance
        alt Another instance running
            Pipe->>Pipe: Send code / show command to existing instance
            Main-->>OS: Exit code 0
        else First instance
            Main->>Log: Initialize file logger (notmusic.log)
            Main->>Audio: Spawn real-time audio thread
            Main->>BE: Instantiate Tokio runtime & Backend actor
            Main->>Eframe: Initialize window & renderer (Glow/WGPU)
            Eframe->>App: ui::App::new()
            loop Every Frame (60-144 Hz)
                Eframe->>App: update(ctx, frame)
                App->>BE: Drain & process incoming Resp channel
                App->>Audio: Drain AudioEvent & poll AudioStatus atomics
                App->>App: Render UI (Shell, Pages, Karaoke, Shader)
            end
            OS->>App: Window Close Requested
            App->>App: Serialize app.ron (queue, volume, layout)
            App->>Audio: AudioCmd::Stop
            App->>BE: Shutdown channels & background tasks
            Main-->>OS: Exit Process
        end
    end
```

### 6.3 Main Event Loop & Reactive Wakeups
The GUI runs an immediate-mode event loop driven by `egui::Context::request_repaint()`. To conserve energy, the app does not constantly spin at 100% CPU:
1. When audio is playing, playback progress requests repaints timed to screen refresh rate (or paces to 60 FPS).
2. When idle, the GUI thread sleeps until an OS window event occurs (mouse movement, keystroke, window resize) or a background thread calls the `wake()` callback (`ctx.request_repaint()`).
3. Background Tokio tasks and the audio thread invoke `wake()` whenever:
   - A `Resp` packet arrives from YouTube/lyrics/scrobbler.
   - An audio track finishes or enters crossfade threshold (`AudioEvent::Ending`).
   - A new song begins streaming.

### 6.4 Shutdown Sequence & Resource Cleanup
When a close event is received (`egui::ViewportCommand::Close`):
1. **Tray Interception:** If "Close to tray" is enabled and `--no-tray` was not passed, the window minimizes and hides rather than terminating [Source: `src/ui/mod.rs`, lines 670–690].
2. **State Persistence:** `ui::App::save()` serializes user preferences, playback volume, window dimensions, active theme preset, and current queue state to `app.ron` via RON (Rusty Object Notation) [Source: `src/ui/mod.rs`, line 695].
3. **Audio Termination:** Dispatches `AudioCmd::Stop`, releasing hardware audio output device handles.
4. **Credential Safety:** Session cookies remain secured in the OS credential vault; no secrets are dumped to disk during shutdown.

---

## Chapter 7 — Data Architecture, Storage & Data Flow

### 7.1 Data Storage Architecture

```mermaid
flowchart TD
    subgraph Volatile_RAM ["In-Memory Data Structures (RAM)"]
        TrackModel["model::Track & model::Collection"]
        StreamBuffer["stream::Shared\n(128 KiB Block Cache)"]
        AudioAtomics["audio::AudioStatus\n(Lock-Free Atomics)"]
        QueueState["ui::App::queue\n(Active Playlist & History)"]
        LyricsMemory["lyrics::LyricsSet\n(Syllable Timings)"]
    end

    subgraph Persistent_Disk ["Persistent Filesystem (data_dir)"]
        AppRon["app.ron\n(UI State, Preferences, Volume)"]
        ImageCache["cache/images/\n(Disk Cached Album Art - LRU)"]
        OfflineMusic["downloads/\n(Tagged .m4a Audio Files)"]
        AppLogs["notmusic.log & notmusic.prev.log\n(Diagnostic Logs)"]
    end

    subgraph OS_Vault ["Native OS Credential Store (keyring)"]
        WinCred["Windows Credential Manager\n('google session', 'spotify session')"]
        MacKey["macOS Keychain\n(Chunked Secrets <= 2560 bytes)"]
        LinuxSS["Linux Secret Service / KWallet"]
    end

    TrackModel --> QueueState
    StreamBuffer --> AudioAtomics
    QueueState -.->|Shutdown Serialize| AppRon
    AppRon -.->|Startup Deserialize| QueueState
    ImageCache <-->|Read / Write| TrackModel
    StreamBuffer -->|Save Command| OfflineMusic
    WinCred <-->|vault::get / vault::set| TrackModel
    MacKey <-->|vault::get / vault::set| TrackModel
    LinuxSS <-->|vault::get / vault::set| TrackModel
```

### 7.2 Detailed Storage Locations & Formats

| Storage Entity | File / Location Path | Format | Lifecycle & Persistence Policy |
| :--- | :--- | :--- | :--- |
| **Application State** | `%APPDATA%\NotMusic\data\app.ron` (Windows)<br>`~/Library/Application Support/NotMusic/data/app.ron` (macOS) | RON (Rusty Object Notation) | Persisted on exit. Contains window coordinates, theme ID, volume, equalizer curves, sidebar state, active queue. |
| **Credential Vault** | Windows Credential Manager (`ytm-rs` target)<br>macOS Login Keychain<br>Linux Secret Service | Chunked Binary / JSON | Persisted indefinitely until manual logout or server session revocation. Secrets chunked into 2,560-byte segments. |
| **Image Disk Cache** | `<data_dir>/cache/images/<hash>` | Raw JPEG / WebP / PNG bytes | Cached on first download. `images::trim()` automatically enforces size caps, purging least-recently accessed images. |
| **Offline Audio** | `<data_dir>/downloads/<artist> - <title>.m4a` | MP4 AAC / ALAC with ID3 metadata | Persisted permanently until deleted by user. Contains embedded cover art and metadata written via `mp4ameta`. |
| **Diagnostic Logs** | `<data_dir>/notmusic.log`<br>`<data_dir>/notmusic.prev.log` | Plain UTF-8 Text | Rotated on every application launch. Sub-process webview logs stored as `notmusic-login.log`, `notmusic-turnstile.log`. |

### 7.3 Data Flow & Transformation Pipeline
1. **Network Ingestion:** InnerTube responses arrive as raw Gzip-compressed JSON.
2. **Schema Parsing (`ytm.rs`):** Raw `serde_json::Value` trees are parsed into strongly typed domain models (`HomePage`, `Collection`, `ArtistPage`, `Track`). Thumbnail URLs are transformed via `model::sized()` to append Google image CDN dimension parameters (`=w544-h544-l90-rj`), avoiding downloading multi-megabyte unscaled images [Source: `src/model.rs`, lines 75–86].
3. **Audio Stream Transformation:**
   - Raw HTTP chunk bytes $\rightarrow$ `stream::Shared` block array $\rightarrow$ `StreamReader` $\rightarrow$ Symphonia/Rodio decoder $\rightarrow$ 32-bit floating point audio samples.
   - For Atmos: Raw MPD XML $\rightarrow$ DASH audio fragments $\rightarrow$ `filmcraft_ac3::Decoder` $\rightarrow$ Interleaved 16-bit signed stereo PCM samples.
4. **Lyric Transformation:**
   - Provider HTTP text $\rightarrow$ TTML XML or QRC regex $\rightarrow$ `Vec<Line>` $\rightarrow$ Word layout tokens $\rightarrow$ Bidirectional text reordering (`bidi::visual_pieces`) $\rightarrow$ Egui `LayoutJob` $\rightarrow$ GPU mesh vertices.

---

## Chapter 8 — User Interface & Interaction Architecture

### 8.1 UI Framework & Rendering Architecture
notMusic uses **`egui 0.37.0`**, an immediate-mode GUI library for Rust, hosted inside **`eframe 0.37.0`**. 
- **Immediate-Mode Paradigm:** The entire interface is declared each frame as a function of the current application state. There is no retained widget DOM. UI elements are drawn directly into render batches, eliminating state synchronization bugs.
- **Hardware Acceleration:** Supports two distinct graphics backends switchable via settings [Source: `src/renderer.rs`, lines 11–18]:
  - **OpenGL ES / Desktop OpenGL (`glow`):** Default backend; highly compatible across legacy GPUs and virtualized environments.
  - **Vulkan / Metal / Direct3D 12 (`wgpu`):** Modern high-performance backend supporting native compute pipelines and low VRAM overhead.
  - **Auto-Recovery:** If the application crashes on startup using `wgpu`, `main()` detects the failure and resets `renderer::save(..., Renderer::OpenGl)`, ensuring the application never enters an unrecoverable launch loop [Source: `src/main.rs`, lines 235–238].

### 8.2 Layout Hierarchy & Responsive Design
The shell layout automatically adapts based on viewport width and target OS:
- **Desktop Layout ($\ge 640\text{ pt}$):**
  - **Custom Titlebar (`ui/titlebar.rs`):** Borderless window title bar with integrated drag area, window minimize/maximize/close buttons, and invisible window edge resize hitboxes [Source: `src/ui/titlebar.rs`, lines 110–188].
  - **Sidebar (`ui/shell.rs`):** Expandable/collapsible navigation rail (expanded: 236 pt, collapsed: 76 pt) with animated label fading [Source: `src/ui/shell.rs`, lines 160–205]. Houses Navigation (Home, Explore, Library, History), Playlists, and Transfer status.
  - **Top Bar (`ui/shell.rs`):** Search input with instant autocomplete suggestions popover, account profile button, and window control margins.
  - **Central Viewport:** Scrollable pages (Home feed, Collection view, Artist view, Settings).
  - **Bottom Player Bar (`ui/shell.rs`):** Persistent playback bar with album thumbnail, track title, artist links, playback controls (shuffle, prev, play/pause, next, repeat), seek bar, volume slider, output selector, and Now Playing toggle [Source: `src/ui/shell.rs`, lines 909–1240].
- **Mobile / Android Layout ($< 640\text{ pt}$ or Android OS) [Source: `src/ui/shell.rs`, lines 165–175]:**
  - Collapses desktop sidebar entirely into a bottom navigation tab bar (`bottom_nav()`) [Source: `src/ui/shell.rs`, line 864].
  - Mobile top bar with compact search toggle and account icon [Source: `src/ui/shell.rs`, line 444].
  - Floating compact player strip docked above the bottom navigation bar [Source: `src/ui/shell.rs`, line 805].

### 8.3 Now Playing & Synchronized Lyrics Presentation
When the user clicks the album art or Now Playing button, the app opens `ui/nowplaying.rs`:
- **Dual-Pane View:** Displays large-scale album cover art (with motion sleeve video if available via Apple Music) on the left, and real-time synchronized karaoke lyrics on the right [Source: `src/ui/nowplaying.rs`, lines 83–280].
- **Audio Quality Badges:** Renders genuine hi-res badges ("LOSSLESS", "HI-RES", or "DOLBY ATMOS") [Source: `src/ui/nowplaying.rs`, lines 891–930]. Clicking the badge opens `audio_info_menu()`, detailing container format, sample rate (e.g., 96 kHz), bit depth (24-bit), and stream bitrate [Source: `src/ui/nowplaying.rs`, line 995].
- **Syllable-Synced Glow:** Driven by `ui/karaoke.rs`. Lines are centered or left-aligned according to preset, actively highlighted words glow with custom Gaussian blur textures, and past lines fade to semi-transparent gray [Source: `src/ui/karaoke.rs`, lines 1475–1550].

### 8.4 Dynamic GPU Mesh Gradient Shader (`src/shader.rs`)
Behind the UI sits a dynamic, animated fluid mesh gradient background:
1. `art::process()` extracts a 5-color dominant palette and an 8x8 downscaled, blurred texture from the current album cover art [Source: `src/art.rs`, lines 19–40].
2. The GPU shader (`shader.rs`) executes a 2-pass Simplex noise algorithm (`snoise()` and `hash()`) modulating color coordinates across time [Source: `src/shader.rs`, lines 134–160].
3. The displacement amplitude is modulated by `AudioStatus::level` (real-time RMS audio loudness), causing the visual background to pulsate subtly to the rhythm of the music.

### 8.5 Mini-Player Overlay (`src/ui/mini.rs`)
Supports a dedicated picture-in-picture mode:
- Can dock to screen corners or float centered (`Place`: `Corner`, `Centered`, `Strip`) [Source: `src/ui/mini.rs`, lines 104–120].
- Displays compact album artwork, progress bar, play/pause controls, and next/prev buttons while occupying minimal screen real estate.
- Configurable window pinning ("Always on top") via platform window handle manipulation.

### 8.6 Mobile UI Architecture & Responsive Dynamic Reflow

To provide a native touch experience on Android and compact desktop windows, notMusic implements a dedicated responsive mobile presentation subsystem [Source: `src/ui/shell.rs`, lines 165–175, 441–523, 805–905]:

```mermaid
flowchart TD
    subgraph Mobile_Screen ["Mobile Viewport (< 640 pt or Android)"]
        TopBar["mobile_top_bar()\nBack, Forward, Spinner, Account Avatar"]
        ScrollContent["Central Scroll Area\nfeed_columns: 2 square / 1 wide\nBottom padding: 136 pt"]
        PlayerCapsule["mobile_player_bar()\nFloating 54 pt Capsule: Artwork, Title, Play/Pause, Next"]
        BottomTabs["bottom_nav()\n4 Tabs: Home, Explore, Library, Search"]
    end

    TopBar --> ScrollContent
    ScrollContent --> PlayerCapsule
    PlayerCapsule --> BottomTabs
```

1. **Breakpoint & Platform Detection:**
   `shell::is_mobile(ctx: &egui::Context) -> bool` evaluates whether mobile layout rules apply [Source: `src/ui/shell.rs`, lines 165–175]:
   - On Android (`#[cfg(target_os = "android")]`), always evaluates to `true`.
   - On desktop, evaluates to `true` whenever `ctx.content_rect().width() < 640.0`.
2. **Mobile Navigation Bar (`bottom_nav`):**
   Replaces the desktop left sidebar with an ergonomic bottom navigation bar containing 4 primary destinations [Source: `src/ui/shell.rs`, lines 864–905]:
   - **Home:** `Page::Home` with `glyphs::HOME`.
   - **Explore:** `Page::New` with `glyphs::EXPLORE`.
   - **Library:** `Page::Library(LibTab::Playlists)` with `glyphs::LIBRARY`.
   - **Search:** `Page::Search(String::new())` with `glyphs::SEARCH`.
   Active tabs are highlighted with the active theme's accent color (`app.accent_color()`).
3. **Mobile Floating Player Capsule (`mobile_player_bar`):**
   Renders a 54 pt tall floating capsule docked immediately above the bottom navigation bar [Source: `src/ui/shell.rs`, lines 805–863]:
   - **Cover Artwork:** 38 × 38 pt album thumbnail with 6.0 pt corner radius.
   - **Track Metadata:** Vertically centered song title (`theme::semibold(13.0)`) and comma-separated artist line (`theme::regular(11.0)`).
   - **Interactive Transport:** Inline Play/Pause (`glyphs::PLAY` / `glyphs::PAUSE`) and Next track (`glyphs::NEXT`) buttons.
   - **Now Playing Transition:** Tapping the cover art or title area dispatches `Action::OpenNowPlaying(true)` with a slide-up animation.
4. **Adaptive Catalog Columns & Scroll Padding:**
   - In `pages.rs`, `feed_columns()` restricts catalog grids on narrow viewports to 2 columns for square cards or 1 column for wide shelf banners [Source: `src/ui/pages.rs`, lines 17–25].
   - `feed_tile()` calculates responsive item widths dynamically: `((width - 14.0) / 2.0).clamp(130.0, 180.0)`.
   - Central page bottom padding is expanded from 96.0 pt to 136.0 pt (`let pad = if super::shell::is_mobile(ui.ctx()) { 136.0 } else { 96.0 }; ui.add_space(pad);`), guaranteeing that the final rows of playlists and albums are never occluded by the dual mobile bars [Source: `src/ui/pages.rs`, line 85].
5. **Window Frame Controls Suppression:**
   When `is_mobile()` is active, desktop frameless titlebar minimize/maximize/close hitboxes (`titlebar::window_buttons`) and invisible window edge resize margins (`titlebar::resize_edges`) are suppressed [Source: `src/ui/mod.rs`, lines 1481–1484].

---


---

## Chapter 9 — Dependencies & External Integrations

### 9.1 Rust Crates Inventory

The application depends on 38 core crates and multiple target-specific platform crates declared in `Cargo.toml` [Source: `NotMusic/Cargo.toml`, lines 44–115]:

| Crate Name | Version | Primary Purpose | Source Location / Usage |
| :--- | :--- | :--- | :--- |
| **`egui`** | `0.37.0` | Immediate-mode GUI layout, widgets, text rasterization | `src/ui/*`, `src/theme.rs` |
| **`eframe`** | `0.37` | Platform windowing, graphics loop, persistence | `src/main.rs`, `src/lib.rs` |
| **`rodio`** | `0.22.2` | Audio output stream management, CPAL abstraction, sinks | `src/audio.rs` |
| **`symphonia`** | `0.5.5` | Multi-format audio decoding (AAC, MP4, FLAC, ALAC, Vorbis) | `src/stream.rs`, `src/opus.rs` |
| **`filmcraft-ac3`**| `0.9.0` | Software decoding of Dolby Atmos E-AC-3 JOC streams | `src/dash.rs` |
| **`rusty-opus`** | `1.0.2` | Low-level Opus sample decoding for WebM containers | `src/opus.rs` |
| **`tokio`** | `1.53.2` | Asynchronous runtime, timers, concurrency primitives | `src/backend.rs`, `src/stream.rs` |
| **`reqwest`** | `0.12` | HTTP/1.1 and HTTP/2 client with SOCKS5 and TLS support | `src/ytmapi.rs`, `src/hires.rs`, `src/lyrics.rs` |
| **`rquickjs`** | `0.14.0` | Embedded QuickJS engine for evaluating YouTube challenges | `src/jsc.rs` |
| **`wgpu`** | `30.0.1` | Modern Vulkan/Metal graphics renderer for UI and shaders | `src/renderer.rs`, `src/shader.rs` |
| **`keyring`** | `3.6.3` | Native operating system credential store interface | `src/vault.rs` |
| **`windows`** | `0.62.2` | Win32 API bindings (DWM, GDI, COM, Shell, Registry) | `src/media/thumbbar.rs`, `src/fullscreen.rs` |
| **`souvlaki`** | `0.8.3` | Cross-platform OS media controls (Windows SMTC, MPRIS) | `src/media.rs` |
| **`tray-icon`** | `0.26.1` | Native system tray icon and context menu management | `src/tray.rs` |
| **`wry` / `tao`** | `0.57` / `0.37` | WebView2 browser engine integration for OAuth login | `src/login.rs`, `src/turnstile.rs` |
| **`memmap2`** | `0.9.11` | Zero-copy memory mapping for local font files | `src/theme.rs` |
| **`mp4ameta`** | `0.13.0` | Parsing and embedding metadata/artwork into MP4 files | `src/downloads.rs` |
| **`roxmltree`** | `0.21.1` | High-performance read-only XML parser for TTML lyrics | `src/lyrics.rs` |
| **`crossbeam-channel`**| `0.5.17` | Multi-producer multi-consumer lock-free messaging | `src/backend.rs`, `src/audio.rs` |
| **`directories`**| `6.0.0` | Standard platform configuration and data directory resolution | `src/main.rs`, `src/lib.rs` |
| **`discord-rich-presence`**| `1.1.0` | Discord IPC client for rich presence activity status | `src/discord.rs` |
| **`unicode-bidi`**| `0.3` | Bidirectional text reordering for RTL Arabic/Hebrew | `src/bidi.rs` |
| **`sha1` / `sha2` / `md-5`**| Various | Cryptographic hashing for Last.fm signatures and caches | `src/lastfm.rs`, `src/images.rs` |

### 9.2 External Services & Web APIs

```mermaid
flowchart LR
    App["notMusic Native Client"]
    
    subgraph Google_YouTube ["Google & YouTube Music Services"]
        YTPlayer["InnerTube /player\n(visionOS & web_music)"]
        YTNext["InnerTube /next\n(Android VR queue)"]
        YTBrowse["InnerTube /browse\n(Home, Explore, Library)"]
        YTWatchtime["InnerTube /playback/stats/watchtime"]
    end

    subgraph Audio_Lyrics ["Audio & Metadata Providers"]
        HiresAddons["Audiophile Lossless Addons\n(FLAC / DASH Atmos)"]
        BetterLyrics["Better Lyrics API\n(TTML Syllables)"]
        LRCLib["LRCLib API\n(LRC Synced)"]
        Musixmatch["Musixmatch / Unison APIs"]
        AppleMusic["Apple Music Web Player\n(Motion Covers & Logos)"]
    end

    subgraph Social_Sync ["Integrations & Sync"]
        Discord["Discord Local RPC Client"]
        LastFM["Last.fm Web API 2.0\n(Scrobbles & Now Playing)"]
        Spotify["Spotify Web API\n(Migration Extraction)"]
        JamServer["Cloudflare Workers Jam Relay\n(WebSocket Protocol)"]
    end

    App <--> Google_YouTube
    App <--> Audio_Lyrics
    App <--> Social_Sync
```

1. **YouTube Music InnerTube Endpoints:**
   - Base URL: `https://music.youtube.com/youtubei/v1/` and `https://www.youtube.com/youtubei/v1/`
   - Endpoints: `/player` (stream resolution), `/browse` (navigation), `/search` (catalog querying), `/next` (up next radio), and `/feedback` (likes/dislikes).
2. **Apple Music Web Endpoints:**
   - Scrapes `https://music.apple.com` to extract developer JWT tokens, motion sleeve video URLs (`.m3u8` / `.mp4`), and high-resolution SVG artist signatures.
3. **Multi-Source Lyric Network:**
   - Better Lyrics API: `https://lyrics.api.dacubeking.com` (requires Cloudflare Turnstile token for rich syllable sync).
   - LRCLib API: `https://lrclib.net/api/get` (open line-synced database).
   - lrc.red and Musixmatch endpoints.
4. **Cloudflare Workers Jam Relay:**
   - URL: `wss://jam.notmusic.app/jam/{CODE}` (or self-hosted worker address).
   - Custom WebSocket JSON protocol synchronizing playback timestamps and queue operations.
5. **Last.fm & Spotify APIs:**
   - Last.fm: `https://ws.audioscrobbler.com/2.0/` via MD5 parameter-signed REST calls.
   - Spotify: `https://api.spotify.com/v1/` using intercepted `sp_dc` session bearer tokens.

---

## Chapter 10 — Error Handling, Reliability & Diagnostic Architecture

### 10.1 Error-Handling Strategy & Idioms
notMusic avoids panics in runtime paths, using idiomatically structured `Result<T, anyhow::Error>` and `Option<T>` returns across all networking, decoding, and parsing modules:
- **`anyhow::Context`:** Provides context-rich errors in file I/O and network operations without verbose custom boilerplates.
- **Specialized Sentinel Error Types:**
  - `webmusic::Revoked`: Indicates that Google explicitly revoked the current session [Source: `src/webmusic.rs`, line 53].
  - `ytmapi::ApiError`: Carries YouTube API error codes, distinguishing between temporary throttling (HTTP 429) and terminal access rejection [Source: `src/ytmapi.rs`, line 526].
  - `ytmapi::NotSignedIn`: Thrown when a signed-in operation is attempted without valid credentials [Source: `src/ytmapi.rs`, line 501].

### 10.2 Panic Hook & Crash Telemetry (`src/logging.rs`)
The application installs a custom panic hook on startup in `logging::setup()` [Source: `src/logging.rs`, lines 41–105]:
```rust
std::panic::set_hook(Box::new(move |info| {
    let thread = std::thread::current();
    let name = thread.name().unwrap_or("unknown");
    log::error!("thread '{name}' panicked: {info}");
    // Captures complete backtrace and flushes to notmusic.log
}));
```
This guarantees that unhandled worker thread panics write clean stack traces into `notmusic.log` before terminating, allowing deterministic post-mortem diagnosis.

### 10.3 Failure Recovery & Fault-Tolerance Mechanisms
- **Stream Interruption Self-Healing:** If an audio stream drops due to a broken TCP connection or expired googlevideo URL, `audio.rs` emits `AudioEvent::Interrupted { generation, at, reason }` [Source: `src/audio.rs`, line 50]. The UI captures this event and automatically triggers `Req::Play` resuming from the interrupted offset (`at`), minting a fresh URL without user intervention.
- **Graphics Driver Auto-Recovery:** If `wgpu` fails to initialize a graphics surface (e.g., outdated Vulkan drivers), the app catches the error, resets the config to OpenGL (`Renderer::OpenGl`), and advises the user to restart [Source: `src/main.rs`, lines 235–238].
- **Network Resilience & Proxy Relay:** An in-process SOCKS5 HTTP relay (`proxy::start_relay()`) bridges libraries lacking native SOCKS5 support [Source: `src/proxy.rs`, lines 228–280].
- **SponsorBlock Graceful Degradation:** If SponsorBlock is unreachable, segment skipping is silently ignored; song playback continues without interruption.

---

## Chapter 11 — Security Architecture & Credential Protection

### 11.1 Threat Model & Attack Surface Analysis
notMusic interacts with untrusted external web services, downloads remote audio and image assets, and executes YouTube JavaScript challenges. The architecture implements defenses against the following potential threat vectors:

```mermaid
flowchart TD
    subgraph External_Risks ["External Input Vectors"]
        WebJS["Untrusted YouTube base.js"]
        AudioBytes["Untrusted Media Streams (MPEG-DASH / MP4)"]
        AuthCookies["Google / Spotify Auth Tokens"]
        Images["Remote Image Downloads"]
    end

    subgraph Defenses ["Architectural Defenses"]
        SandboxJS["QuickJS Isolation\nNo OS / File / Net Bindings"]
        SafeDecoders["Memory-Safe Symphonia Decoders\nMAX_BYTES Cap (96 MB)"]
        Vault["OS Credential Manager\n(DPAPI Encrypted)"]
        ImageBounds["Safe Image Crate Decoders\nDimension Pre-Validation"]
    end

    WebJS --> SandboxJS
    AudioBytes --> SafeDecoders
    AuthCookies --> Vault
    Images --> ImageBounds
```

### 11.2 Credential Protection via Native OS Vault (`src/vault.rs`)
- **No Plaintext Session Storage:** Google session cookies and Spotify credentials are never written to disk in plain text. Earlier versions that used `account.json` automatically migrate credentials to the OS vault on first boot and securely delete the plaintext file [Source: `src/webmusic.rs`, lines 88–100].
- **Platform Implementations:**
  - **Windows:** Uses Windows Credential Manager (`CredWriteW` / `CredReadW`) via `keyring`. Data is encrypted with Windows DPAPI tied to the user's login account [Source: `src/vault.rs`, lines 27–94].
  - **macOS:** Uses Apple Keychain Services (`SecItemAdd` / `SecItemCopyMatching`).
  - **Linux:** Uses Secret Service API (GNOME Keyring / KWallet) over DBus.
- **Chunking Mechanism:** Because Windows Credential Manager imposes a 2,560-byte limit per credential (`CHUNK`), large cookie strings are chunked across numbered entries (`key #2`, `key #3`) and reassembled on read [Source: `src/vault.rs`, lines 30, 48–60].

### 11.3 Process Isolation for Web Engines
The application uses Microsoft Edge WebView2 (`wry`) for interactive login and Cloudflare challenges. To prevent vulnerabilities in browser engines from compromising the core application:
- Webviews are executed exclusively in spawned child processes (`--login`, `--spotify-login`, `--turnstile`) [Source: `src/main.rs`, lines 64–78].
- The main audio process communicates with child webview processes exclusively through standard I/O pipes, receiving only the final extracted authentication cookie or Turnstile token.
- Webview user profile directories are scoped under `<data_dir>/webview_login` and `<data_dir>/webview_turnstile`.

### 11.4 In-Process QuickJS Sandboxing (`src/jsc.rs`)
To deobfuscate YouTube's cipher signatures, notMusic compiles YouTube's `base.js` into QuickJS bytecode.
- **Sandbox Boundary:** The `rquickjs::Runtime` and `Context` are initialized without system modules, file I/O capabilities, network sockets, or `eval()` access [Source: `src/jsc.rs`, lines 192–210].
- The script is treated strictly as pure computational bytecode transforming an input string (`sig` / `n`) into an output string.

---

## Chapter 12 — Performance, Concurrency & Resource Management

### 12.1 Memory Management & Heap Optimization
1. **Windows SegmentHeap Activation:**
   `build.rs` embeds an application manifest activating `SegmentHeap` on Windows 10/11 [Source: `NotMusic/build.rs`, lines 20–28]:
   ```xml
   <windowsSettings>
     <heapType xmlns="http://schemas.microsoft.com/SMI/2020/WindowsSettings">SegmentHeap</heapType>
   </windowsSettings>
   ```
   SegmentHeap reduces heap fragmentation and returns deallocated virtual pages to the OS far more aggressively than the legacy NT heap, curbing memory growth after parsing large JSON payloads or decoding high-resolution album covers.
2. **Zero-Copy Memory-Mapped Fonts:**
   Font files are not loaded entirely into heap buffers. `theme::map()` uses `memmap2` to map TrueType/OpenType files from disk directly into process virtual memory [Source: `src/theme.rs`, lines 840–855].
3. **Block-Based Sliding Window Audio Buffering:**
   `stream::Shared` allocates audio streams in 128 KiB blocks (`BLOCK = 128 * 1024`). Windowed streaming keeps only a fixed window of blocks (`BEHIND` and `AHEAD`) in RAM, discarding historical blocks for long tracks [Source: `src/stream.rs`, lines 85, 93–96].
4. **Bounded Image Cache with LRU Pruning:**
   `images::trim()` scans the disk image cache and removes files beyond the maximum cache quota, maintaining disk footprints under 100 MB [Source: `src/images.rs`, line 57].

### 12.2 Threading & Concurrency Architecture

| Thread / Pool | Technology | Primary Function | Synchronization Primitives |
| :--- | :--- | :--- | :--- |
| **Main Thread** | OS Thread (`eframe`) | Immediate-mode UI layout, input events, window rendering | Channel receivers, Atomics (`AudioStatus`) |
| **Audio Thread** | Dedicated OS Thread (`std::thread::Builder`) | Real-time CPAL audio loop, Rodio sink, Automix | Lock-free Atomics, unbounded channel |
| **Network Runtime**| Tokio Multi-Thread (`worker_threads: 2`) | Async HTTP requests, DASH chunking, API calls | `tokio::sync::Mutex`, `watch::Sender` |
| **QuickJS Worker**| Dedicated OS Thread | Evaluates CPU-intensive JS challenge bytecodes | Crossbeam channels |
| **Deep Link IPC** | Background Thread | Listens on local named pipe / Unix domain socket | `std::sync::OnceLock`, OS pipe blocking |

### 12.3 Binary Size Optimization
Release compilation in `Cargo.toml` is tuned for minimal binary size and maximum runtime efficiency [Source: `NotMusic/Cargo.toml`, lines 117–122]:
- `opt-level = "s"`: Optimizes for binary size while maintaining execution speed.
- `lto = true`: Link-Time Optimization eliminates unused cross-crate code and inlines hot paths.
- `codegen-units = 1`: Maximizes LTO optimization scope across the entire binary.
- `strip = true`: Strips all debug symbols, symbol tables, and section headers.
- `panic = "abort"`: Eliminates panic unwinding tables, significantly shrinking the compiled PE/ELF/Mach-O binary.

### 12.4 Performance Profiles & Battery Modes (PerfMode)

To prevent mobile devices and laptops from excessive battery drain, notMusic integrates an explicit, user-configurable three-tier performance and battery management system [Source: `src/ui/mod.rs`, lines 134–188; `src/ui/pages.rs`, lines 1220–1250]:

| Performance Mode | Identifier / Badge | Framerate Target | Graphical Workload & Shaders | Audio Quality Guarantee |
| :--- | :--- | :--- | :--- | :--- |
| **Ringan (Hemat Baterai)** | `PerfMode::Low`<br>`⚡ Lite` | Capped to **10–15 FPS** (`Duration::from_millis(66–100)`) | Animated background disabled (`still = true`); GPU mesh shader simplified; motion sprite video decoders disabled (`motion_sprite` returns `None`); audio-reactive visual pulse zeroed. | **100% Bit-Perfect Lossless** (Runs on high-priority audio thread; never compromised). |
| **Sedang (Seimbang)** | `PerfMode::Medium`<br>`⚡ Med` | Capped to **~30 FPS** (`Duration::from_millis(33)`) | Balanced transitions and animations; moderate energy consumption for desktop and tablet listening. | **100% Bit-Perfect Lossless** |
| **Tinggi (Visual Penuh)** | `PerfMode::High`<br>`⚡ High` | Full **60–144 FPS** (`Duration::from_millis(16)` or vsync) | Full dynamic fluid GPU mesh gradient shader; real-time audio-reactive pulse driven by `audio.status.level()`; animated motion album covers. | **100% Bit-Perfect Lossless** |

- **Audio Thread Immunity:** The user settings explicitly codify the *Audio Quality Guarantee*: decoding of high-resolution audio (FLAC 24-bit/192kHz, ALAC, AAC, Opus, and Dolby Atmos) executes on a dedicated operating system thread completely detached from the GUI frame loop, guaranteeing that low-power frame throttling introduces zero audio stutter or bit depth reduction [Source: `src/ui/pages.rs`, lines 1238–1248].
- **State Persistence:** The selected profile is serialized to `app.ron` via `storage.set_string("perf_mode", self.perf_mode.as_str())` [Source: `src/ui/mod.rs`, line 1603].

---


---

## Chapter 13 — Build, Compilation & Deployment Pipelines

### 13.1 Build Systems & Toolchain Configurations
notMusic supports cross-platform compilation across Windows, Android, macOS, and Linux:

```mermaid
flowchart TD
    subgraph Host_Environment ["Build Host (Windows x86_64)"]
        Rustc["rustc 1.100.0 / Cargo\n(Edition 2024)"]
        MinGW["w64devkit\nMinGW-w64 GCC 16.2.0"]
        JavaJDK["Microsoft OpenJDK 17\n(JAVA_HOME)"]
        AndroidSDK["Android SDK & NDK r26d\n(ANDROID_HOME)"]
        InnoSetup["Inno Setup 6\n(iscc.exe)"]
    end

    subgraph Targets ["Compilation Targets"]
        WinTarget["x86_64-pc-windows-gnu / msvc\n(target/release/notmusic.exe)"]
        AndroidTarget["aarch64-linux-android\n(target/release/apk/notMusic.apk)"]
        MacTarget["aarch64-apple-darwin / x86_64\n(notMusic.app / .dmg)"]
        WorkerTarget["wasm32-unknown-unknown\n(Jam Cloudflare Worker)"]
    end

    Rustc --> WinTarget
    MinGW --> WinTarget
    InnoSetup -->|Packages| WinInstaller["notmusic-setup-1.0.0.exe"]

    Rustc --> AndroidTarget
    JavaJDK --> AndroidTarget
    AndroidSDK --> AndroidTarget
    AndroidTarget -->|Copies to Root| RootAPK["notMusic.apk"]

    Rustc --> WorkerTarget
```

### 13.2 Windows Release Compilation (`build_release.ps1`)
On Windows using MinGW-w64 (`w64devkit`), the build environment is initialized via `build_release.ps1`:
1. Sets up PATH and toolchain variables:
   - `CC = w64devkit\bin\gcc.exe`
   - `CXX = w64devkit\bin\g++.exe`
   - `AR = w64devkit\bin\ar.exe`
   - `WINDRES = w64devkit\bin\windres_wrap.exe` (pointing to compiled `windres_wrapper.c`)
   - `LIBRARY_PATH = w64devkit\lib\gcc\x86_64-w64-mingw32\16.2.0;w64devkit\lib`
2. Invokes Cargo build: `cargo build --release -j 4` [Source: `build_release.ps1`, line 14].
3. Staging `WebView2Loader.dll`: Automatically locates `WebView2Loader.dll` from `target\release\build\webview2-com-sys-*\out\x64\` and copies it directly alongside `notmusic.exe` [Source: `build_release.ps1`, lines 16–20].
4. Special Path Handling (`windres_wrapper.c`): MinGW's GNU `windres` resource compiler fails when command-line include arguments (`-I`) contain whitespace (such as `hiress projek`). `windres_wrapper.c` intercepts arguments, converts long Windows paths into short 8.3 filenames using `GetShortPathNameW`, and forwards them to `windres.exe` [Source: `windres_wrapper.c`, lines 7–36].

### 13.3 Windows Installer Packaging (`installer/notmusic.iss`)
The standalone Windows setup wizard is compiled using Inno Setup 6 [Source: `installer/notmusic.iss`, lines 1–77]:
- **App ID:** `{{6E0B7C4A-2D1F-4C8E-9B3A-7F5D1E2A9C40}`
- **Privilege Model:** `PrivilegesRequired=lowest` allows non-administrative standard user installation into `%LOCALAPPDATA%\Programs\NotMusic` without requiring UAC escalation. An "all-users" override is selectable.
- **Bundled Files:** `notmusic.exe`, `WebView2Loader.dll`, `README.md`, `LICENSE`.
- **Protocol Registration:** Registers the `ytm-rs://` URL protocol handler under `HKA\Software\Classes\ytm-rs` so browser Jam invite links launch the application directly [Source: lines 66–69].

### 13.4 Android Release Packaging (`Build-Android-APK.bat`)
Android compilation is fully automated via `Build-Android-APK.bat` and `apk_runner.bat`:
1. Configures environment: `JAVA_HOME` pointing to Microsoft OpenJDK 17, `ANDROID_HOME = C:\android-sdk`, and `ANDROID_NDK_ROOT = C:\android-sdk\android-ndk-r26d` [Source: `NotMusic/apk_runner.bat`, lines 2–4].
2. Calls `cargo apk build --release --target aarch64-linux-android --lib` [Source: `Build-Android-APK.bat`, line 6].
3. `Cargo.toml` metadata specifies Android properties [Source: `NotMusic/Cargo.toml`, lines 17–43]:
   - Package: `com.notmusic.app`, Application label: `notMusic`
   - Target SDK: 33 (Android 13), Minimum SDK: 26 (Android 8.0 Oreo)
   - Signing: Signed with `release.keystore` (alias: `notmusic`)
   - Permissions: `INTERNET`, `ACCESS_NETWORK_STATE`, `WAKE_LOCK`, `FOREGROUND_SERVICE`
4. The output APK (`target/release/apk/notMusic.apk`) is copied to the project workspace root as `notMusic.apk` (13.4 MB).

### 13.5 Cloudflare Workers Jam Relay Deployment (`server/`)
The relay server in `server/` is deployed to Cloudflare's edge network using Wrangler:
- `wrangler.jsonc` specifies the `ROOMS` Durable Object class backed by SQLite storage.
- Compiled to WebAssembly using target `wasm32-unknown-unknown` and `worker-build`.
- Deploys via `npx wrangler deploy` to `https://ytm-rs-jam.<subdomain>.workers.dev` [Source: `server/README.md`, line 17].

### 13.6 Workspace Build Toolchain & Workarounds Architecture

The workspace root (`c:\Users\Elang\Documents\hiress projek\`) contains tailored tooling scripts and native toolchains designed to overcome Windows path limitations and automate multi-target packaging:

```mermaid
flowchart TD
    subgraph Windows_Build_Pipeline ["Windows Build Automation"]
        ScriptRel["build_release.ps1"]
        WrapperC["windres_wrapper.c\n(8.3 Short-Path Bridge)"]
        W64Devkit["w64devkit/bin/\n(GCC 16.2.0, AR, Windres)"]
        CargoWin["cargo build --release -j 4"]
        DLLStage["WebView2Loader.dll Copy"]
        ExeOut["target/release/notmusic.exe"]

        ScriptRel --> WrapperC
        ScriptRel --> W64Devkit
        ScriptRel --> CargoWin
        CargoWin --> DLLStage
        DLLStage --> ExeOut
    end

    subgraph Android_Build_Pipeline ["Android Build Automation"]
        BatchRoot["Build-Android-APK.bat"]
        BatchRun["apk_runner.bat\n(JAVA_HOME, ANDROID_HOME, NDK r26d)"]
        CargoAPK["cargo apk build --release\n--target aarch64-linux-android --lib"]
        KeyStore["release.keystore\n(Key Alias: notmusic)"]
        APKOut["target/release/apk/notMusic.apk"]
        RootCopy["../notMusic.apk (13.4 MB)"]

        BatchRoot --> BatchRun
        BatchRun --> CargoAPK
        KeyStore --> CargoAPK
        CargoAPK --> APKOut
        APKOut --> RootCopy
    end
```

1. **MinGW-w64 Embedded Toolchain (`w64devkit`):**
   - The project vendor-bundles an isolated distribution of `w64devkit` containing GCC 16.2.0, G++, AR, and GNU binutils, eliminating host-dependent MinGW configurations.
2. **MinGW Windres Path Bug Workaround (`windres_wrapper.c`):**
   - *Problem:* GNU `windres.exe` in MinGW contains a legacy path-tokenization bug: when an include path (`-I`) or resource path contains spaces (such as `C:\Users\Elang\Documents\hiress projek`), `windres` splits the path and fails with `Could not compile resource file`.
   - *Solution:* `windres_wrapper.c` is compiled into `windres_wrap.exe`. It intercepts the argument array, calls Windows API `GetShortPathNameW()` to convert paths with spaces into 8.3 short paths (e.g. `C:\Users\Elang\DOCUME~1\HIRESS~1`), and forwards the sanitized arguments to the true `windres.exe` using `_wspawnv()` [Source: `windres_wrapper.c`, lines 7–36].
3. **Automated Windows Build Scripts:**
   - **`build_check.ps1`:** Configures environment variables (`PATH`, `CC`, `CXX`, `AR`, `WINDRES`, `LIBRARY_PATH`) and executes `cargo check` [Source: `build_check.ps1`, lines 1–14].
   - **`build_release.ps1`:** Runs `cargo build --release -j 4`, searches `target/release/build/webview2-com-sys-*/out/x64/` for `WebView2Loader.dll`, and copies it adjacent to `notmusic.exe` [Source: `build_release.ps1`, lines 14–20].
   - **`Run-notMusic.bat`:** Launches `target\release\notmusic.exe` passing through CLI flags (`%*`).
4. **Automated Android APK Pipeline:**
   - **`Build-Android-APK.bat`:** Two-step batch automation compiling a release APK for ARM64 (`aarch64-linux-android`) and copying the final signed artifact to the workspace root as `notMusic.apk` [Source: `Build-Android-APK.bat`, lines 5–15].
   - **`apk_runner.bat`:** Sets up Microsoft OpenJDK 17 (`JAVA_HOME`) and Android NDK r26d (`ANDROID_NDK_ROOT`), invoking `cargo apk %*` [Source: `apk_runner.bat`, lines 2–7].
   - **`release.keystore`:** Pre-generated keystore signing Android release packages with password `notmusic`.

---

## Chapter 14 — Technical Limitations & Improvement Opportunities

### 14.1 Verified Technical Limitations

1. **Android Turnstile Limitation:**
   - *Verified In Code:* In `src/turnstile.rs`, the Android implementation is stubbed:
     ```rust
     #[cfg(target_os = "android")]
     pub fn obtain(_profile_dir: PathBuf) -> anyhow::Result<String> {
         anyhow::bail!("Turnstile web challenge unavailable on native Android APK")
     }
     ```
     [Source: `src/turnstile.rs`, lines 123–125].
   - *Impact:* Better Lyrics providers that enforce Cloudflare Turnstile verification cannot be resolved on native Android APK builds. The Android app gracefully falls back to LRCLib and unverified providers.
2. **Dolby Atmos Decoding Constraints:**
   - *Verified In Code:* E-AC-3 JOC streams from MPEG-DASH manifests are software-decoded and folded down to 16-bit stereo PCM via `filmcraft-ac3` and `dash::downmix()` [Source: `src/dash.rs`, lines 183, 247].
   - *Impact:* True multi-channel spatialization (5.1.2 or 7.1.4 discrete speaker output or binaural HRTF headphone spatialization) is not implemented; Atmos tracks are rendered as high-fidelity downmixed stereo.
3. **Session Revocation Fragility:**
   - *Verified In Code:* Google rotates session tokens and enforces IP locality. If a user switches VPNs or mobile networks while playing signed-in Premium streams, YouTube may invalidate the session, requiring re-authentication [Source: `src/backend.rs`, lines 536–550].
4. **Android Native Activity Lifecycle:**
   - *Verified In Code:* `android_main()` in `src/lib.rs` executes within `winit`'s native activity loop. While `FOREGROUND_SERVICE` and `WAKE_LOCK` permissions are declared in `Cargo.toml`, a Java-level `MediaBrowserServiceCompat` notification channel is not bound, meaning aggressive Android battery managers can pause the process when screen display sleeps for extended durations.

### 14.2 Code Cleanliness & Refactoring Opportunities

1. **Deprecated Egui API Usage:**
   - During `cargo check --tests`, the compiler reports several deprecated `egui` API warnings:
     - `egui::Id::new` is deprecated; should be replaced with `egui::Id::unique()` or `IdSalt::new()` [Source: `src/ui/glyphs.rs`, line 54; `src/ui/nowplaying.rs`, line 911; `src/ui/shell.rs`, line 334].
     - `egui::TextEdit::vertical_align` should be upgraded to `align` [Source: `src/ui/pages.rs`, line 753].
     - `egui::Ui::id()` should be upgraded to `Ui::scope_id()` [Source: `src/ui/shell.rs`, line 918].
2. **Dead Code Elimination:**
   - Unused helper functions detected during compilation: `mvod` in `src/apple.rs` (line 472), `wav` in `src/dash.rs` (line 269), `SEARCH_LIMIT` in `src/hires.rs` (line 20), and `pause_bars` in `src/ui/widgets.rs` (line 703).
3. **Unused Imports:**
   - Unused import `std::path::PathBuf` in `src/turnstile.rs` (line 5).

---

## Chapter 15 — Complete Feature & Component Reference Catalog

| Feature / Subsystem | Primary Modules | Key Structs & Enums | Primary Functions & Entry Points | Chapter Reference |
| :--- | :--- | :--- | :--- | :--- |
| **YouTube Streaming**| `innertube.rs`, `webmusic.rs` | `Stream`, `Session`, `Revoked` | `innertube::audio_stream()`, `webmusic::audio_stream()` | Chapter 5, §5.1 |
| **JS Challenge Solver**| `jsc.rs` | `Solver`, `Player` | `Solver::solve()`, `Solver::compile()` | Chapter 4, §4.1; Chapter 5, §5.1 |
| **Lossless & Atmos** | `hires.rs`, `dash.rs` | `Info`, `Client`, `Candidate`, `dash::Audio` | `hires::Client::find()`, `hires::score()`, `dash::fetch()` | Chapter 5, §5.2 |
| **Audio Synthesis** | `audio.rs`, `opus.rs` | `AudioCmd`, `AudioEvent`, `AudioStatus`, `MixFx` | `audio::spawn()`, `AudioStatus::position_smooth()` | Chapter 4, §4.2.3; Chapter 5, §5.3 |
| **Stream Buffering** | `stream.rs` | `Format`, `Shared`, `TrackDecoder`, `StreamReader` | `Shared::new()`, `stream::decoder()` | Chapter 4, §4.2.4 |
| **Karaoke Lyrics** | `lyrics.rs`, `ui/karaoke.rs` | `Provider`, `SyncKind`, `LyricsSet`, `Line`, `Ttml` | `lyrics::Client::get()`, `ui::karaoke::flow()`, `rasterize_glow()` | Chapter 5, §5.4 |
| **Listen Together** | `jam.rs`, `server/src/lib.rs` | `RoomState`, `Member`, `Tick`, `Cmd`, `Event` | `jam::Jam::connect()`, `ui::jam::tick()` | Chapter 5, §5.5 |
| **Spotify Transfer**| `transfer/*` | `Job`, `Transfer`, `Search`, `Doubt`, `Decision` | `transfer::Transfer::start()`, `transfer::score()` | Chapter 5, §5.6 |
| **OS Secret Vault** | `vault.rs` | `keyring::Entry` | `vault::get()`, `vault::set()`, `vault::delete()` | Chapter 5, §5.7; Chapter 11, §11.2 |
| **Isolated Webviews**| `login.rs`, `turnstile.rs`| `Site`, `Outcome` | `login::spawn()`, `turnstile::obtain()` | Chapter 6, §6.1; Chapter 11, §11.3 |
| **GPU Background** | `shader.rs`, `art.rs` | `Background`, `Art`, `Params` | `shader::Background::paint()`, `art::process()` | Chapter 8, §8.4 |
| **Theming & Presets**| `preset.rs`, `theme.rs` | `Preset`, `AppStyle`, `LyricStyle`, `BgMode` | `preset::all()`, `theme::install_style()` | Chapter 8, §8.1 |
| **Offline Download** | `downloads.rs` | `State`, `Entry` | `downloads::save()`, `downloads::open()`, `downloads::tag()` | Chapter 7, §7.2 |
| **OS Media Controls**| `media.rs`, `media/thumbbar.rs`| `Media`, `MediaControlEvent`, `ThumbBar` | `Media::set_track()`, `ThumbBar::install()` | Chapter 8, §8.2 |
| **Auto-Updater** | `update.rs` | `Updater`, `State` | `Updater::check()`, `update::swap_exe()` | Chapter 12, §12.3 |
| **Deep Link IPC** | `deeplink.rs` | Protocol strings (`ytm-rs://`) | `deeplink::listen()`, `deeplink::forward_to_running()` | Chapter 6, §6.1 |
| **Performance Profiles** | `ui/mod.rs`, `ui/pages.rs` | `PerfMode` (Low, Medium, High) | `settings_performance()`, `PerfMode::desc()` | Chapter 12, §12.4 |
| **Responsive Mobile UI** | `ui/shell.rs`, `ui/mod.rs` | Layout enums | `is_mobile()`, `mobile_player_bar()`, `bottom_nav()` | Chapter 8, §8.6 |
| **Android Native Engine**| `lib.rs`, build scripts | `AndroidApp` | `android_main()`, `apk_runner.bat` | Chapter 13, §13.4 & §13.6 |

---


---

## Chapter 16 — AI-Assisted Codebase Analysis & Diagnostic Reference

This chapter serves as the authoritative, machine-readable engineering specification for future AI coding agents inspecting, auditing, debugging, or extending notMusic.

### 16.1 AI-Oriented Documentation Framework
When evaluating any component in this codebase, autonomous agents must parse entities through this eleven-point attribute schema:
1. **Identifier:** Canonical Rust path (e.g., `crate::backend::Backend`).
2. **Location:** File path and verified line boundaries.
3. **Primary Purpose:** What specific real-world requirement the component solves.
4. **Input Signature:** Data types, lifetime parameters, and preconditions.
5. **Output Signature:** Return values, Option/Result variants, error types.
6. **Internal State Mutations:** Fields modified in `self`, atomics updated, or locks acquired.
7. **Direct Callers:** Functions invoking this component.
8. **Direct Callees:** Functions invoked by this component.
9. **Side Effects:** Disk writes, network packets sent, IPC messages, thread spawning.
10. **Failure Modes:** Explicit error returns, timeout conditions, network failures.
11. **Verification Routine:** Associated unit tests or diagnostic commands.

---

### 16.2 Function-Level Technical Reference

#### 1. `innertube::audio_stream`
- **Signature:** `pub async fn audio_stream(http: &reqwest::Client, video_id: &str, visitor_data: &str, opus: bool) -> anyhow::Result<Stream>`
- **Source Location:** `src/innertube.rs`, lines 71–128
- **Purpose:** Fetches a playable, unciphered audio stream URL directly from YouTube's InnerTube `/player` endpoint using the Apple `VISIONOS` client profile.
- **Parameters:**
  - `http: &reqwest::Client`: Reusable HTTP client with proxy and compression settings.
  - `video_id: &str`: 11-character YouTube video identifier.
  - `visitor_data: &str`: Context visitor string (`X-Goog-Visitor-Id`).
  - `opus: bool`: If true, selects Opus in WebM (itag 251); otherwise prefers AAC in MP4 (itag 140).
- **Return Type:** `anyhow::Result<Stream>` containing `url`, `size`, `duration_ms`, `loudness_db`, and `opus`.
- **Internal Processing:** Constructs JSON payload with client context `VISIONOS 1.02`. Issues POST request to `https://www.youtube.com/youtubei/v1/player`. Parses `streamingData.adaptiveFormats`, selects highest-bitrate matching audio format, extracts loudness metadata from `playerConfig.audioConfig`.
- **Functions Called:** `innertube::loudness()`, `reqwest::Client::post()`.
- **Callers:** `backend::Backend::resolve_stream()` [Source: `src/backend.rs`, line 840].
- **State Modifications:** None (pure async request).
- **Possible Errors:** HTTP network error, YouTube IP rate limiting (HTTP 429), video region-blocked or age-restricted (falls back to `webmusic` or `ytdlp`).

#### 2. `jsc::Solver::solve`
- **Signature:** `pub fn solve(&self, n: Option<String>, sig: Option<String>) -> anyhow::Result<(Option<String>, Option<String>)>`
- **Source Location:** `src/jsc.rs`, lines 135–165, 255–266
- **Purpose:** Deobfuscates signature challenges and throttling `n`-parameters by running YouTube's `base.js` bytecode inside an embedded QuickJS context.
- **Parameters:**
  - `n: Option<String>`: Throttling challenge string from YouTube stream URL.
  - `sig: Option<String>`: Cipher signature challenge string.
- **Return Type:** `anyhow::Result<(Option<String>, Option<String>)>` returning resolved strings.
- **Internal Processing:** Dispatches task over channel to dedicated QuickJS worker thread. Worker invokes compiled JavaScript transformation functions inside `rquickjs::Context`, capturing returned strings.
- **Callers:** `webmusic::Session::solve_challenges()` [Source: `src/webmusic.rs`, line 210].
- **State Modifications:** Worker executes JS script in sandboxed QuickJS heap.
- **Possible Errors:** JavaScript evaluation timeout, malformed bytecode, QuickJS memory exhaustion.

#### 3. `dash::fetch`
- **Signature:** `pub async fn fetch(http: &reqwest::Client, mpd_url: &str) -> anyhow::Result<Audio>`
- **Source Location:** `src/dash.rs`, lines 25–48
- **Purpose:** Downloads an MPEG-DASH MPD manifest, retrieves E-AC-3 JOC Dolby Atmos audio fragments in parallel, and decodes them to stereo PCM.
- **Parameters:**
  - `http: &reqwest::Client`: Reusable HTTP client.
  - `mpd_url: &str`: URL pointing to the MPEG-DASH `.mpd` XML document.
- **Return Type:** `anyhow::Result<Audio>` holding `pcm: Vec<u8>`, `sample_rate: u32`, `duration_ms: u64`, and `bitrate_kbps: u32`.
- **Internal Processing:** Parses XML via `dash::Plan::parse()`, extracting initialization segment and audio fragment URLs. Fetches chunks over 6 concurrent connections (`buffered(6)`). Dispatches concatenation to `tokio::task::spawn_blocking()` to run `filmcraft_ac3::Decoder`, downmixing 5.1/7.1 channels to interleaved 16-bit little-endian stereo PCM.
- **Callers:** `hires::Client::stream()` [Source: `src/hires.rs`, line 180].
- **Possible Errors:** XML parse failure, missing audio representation, download exceeding `MAX_BYTES` (96 MB), AC-3 frame decode error.

#### 4. `audio::spawn`
- **Signature:** `pub fn spawn(volume: f32, log_volume: bool, device: Option<String>, events: Sender<AudioEvent>, wake: impl Fn() + Send + Sync + 'static) -> AudioHandle`
- **Source Location:** `src/audio.rs`, lines 872–887
- **Purpose:** Initializes and spawns the dedicated high-priority audio synthesis thread.
- **Parameters:**
  - `volume: f32`: Initial volume scalar.
  - `log_volume: bool`: Enables cubic loudness curve.
  - `device: Option<String>`: CPAL audio output device name (or None for default).
  - `events: Sender<AudioEvent>`: Channel returning engine notifications to the UI.
  - `wake: impl Fn()`: UI thread wake-up callback (`ctx.request_repaint()`).
- **Return Type:** `AudioHandle` containing the command channel `Sender<AudioCmd>` and reference-counted `Arc<AudioStatus>`.
- **Internal Processing:** Builds `std::thread::Builder::new().name("audio")`. In thread loop, initializes CPAL output stream, instantiates Rodio `MixFx` and `Tempo` analyzers, enters non-blocking command receiver loop with 10 ms sleep tick.
- **Callers:** `src/main.rs` (line 180) and `src/lib.rs` (line 145).
- **State Modifications:** Creates operating system thread, opens audio device output stream.

#### 5. `vault::set`
- **Signature:** `pub fn set(key: &str, data_dir: &Path, secret: &[u8]) -> anyhow::Result<()>`
- **Source Location:** `src/vault.rs`, lines 65–76
- **Purpose:** Stores an encrypted secret in the operating system credential store, transparently splitting secrets $> 2,560$ bytes into numbered chunks.
- **Parameters:**
  - `key: &str`: Base credential identifier (`google session` or `spotify session`).
  - `data_dir: &Path`: App data directory path (used for non-default test profile scoping).
  - `secret: &[u8]`: Raw binary payload to encrypt and store.
- **Return Type:** `anyhow::Result<()>`
- **Internal Processing:** Acquires global `store::LOCK` mutex. Slices `secret` into 2,560-byte chunks. Iterates through chunks, writing each to `keyring::Entry::new("ytm-rs", user)`. Deletes any trailing orphan chunks from previously larger secrets via `delete_from()`.
- **Callers:** `webmusic::Session::save()` [Source: `src/webmusic.rs`, line 114].
- **Possible Errors:** Windows Credential Manager error, Keychain access denied, DBus Secret Service unavailable.

#### 6. `shell::is_mobile`
- **Signature:** `pub fn is_mobile(ctx: &egui::Context) -> bool`
- **Source Location:** `src/ui/shell.rs`, lines 165–175
- **Purpose:** Determines whether the mobile/touch responsive layout rules must be applied instead of the desktop sidebar and window controls.
- **Parameters:** `ctx: &egui::Context`: Active Egui rendering context.
- **Return Type:** `bool`: `true` if compiling for Android or if viewport content width is less than 640 pt.
- **Callers:** `ui::mod::App::update()` [Source: `src/ui/mod.rs`, lines 1358, 1481], `ui::shell::player_bar()` [Source: `src/ui/shell.rs`, line 910], `ui::pages::page()` [Source: `src/ui/pages.rs`, line 84].

#### 7. `ui::shell::mobile_player_bar`
- **Signature:** `fn mobile_player_bar(app: &mut App, ui: &mut Ui, _now: f64)`
- **Source Location:** `src/ui/shell.rs`, lines 805–863
- **Purpose:** Renders the compact 54 pt floating player capsule docked above the bottom navigation bar on mobile/Android devices.
- **Parameters:**
  - `app: &mut App`: Mutable application state.
  - `ui: &mut Ui`: Egui UI region builder.
  - `_now: f64`: Current frame time in seconds.
- **Internal Processing:** Allocates a 54 pt capsule with 14 pt corner radius; paints album artwork (38x38 pt, radius 6 pt); renders vertically centered song title and artist line; renders inline Play/Pause and Next buttons; binds touch hit area to trigger `Action::OpenNowPlaying(true)`.
- **Callers:** `ui::shell::player_bar()` [Source: `src/ui/shell.rs`, line 911].

#### 8. `ui::pages::settings_performance`
- **Signature:** `fn settings_performance(app: &mut App, ui: &mut Ui)`
- **Source Location:** `src/ui/pages.rs`, lines 1220–1250
- **Purpose:** Renders the "Performance & Battery" configuration card in Settings, allowing listeners to switch between Low (10-15 FPS), Medium (30 FPS), and High (60 FPS) profiles while affirming the Audio Quality Guarantee.
- **Parameters:**
  - `app: &mut App`: Mutable application state modifying `perf_mode`.
  - `ui: &mut Ui`: Egui UI builder.
- **Callers:** `ui::pages::settings_body()` [Source: `src/ui/pages.rs`, line 1145].

#### 9. `lib::android_main`
- **Signature:** `fn android_main(app: winit::platform::android::activity::AndroidApp)`
- **Source Location:** `src/lib.rs`, lines 84–175
- **Purpose:** Native activity entry point for Android APK deployment under `winit`'s `android-native-activity`.
- **Parameters:** `app: AndroidApp`: Native Android activity handle.
- **Internal Processing:** Initializes `android_logger`; stores static reference in `ANDROID_APP`; sets up internal data directory (`/data/data/com.notmusic.app/files`); configures `eframe::NativeOptions` with `android_app: Some(app)` and OpenGL ES (`Renderer::Glow`); builds the audio and backend actor pipelines; spawns `eframe::run_native()`.

---

### 16.3 System Invariants & Structural Constraints

1. **Thread Separation Invariant:** The audio synthesis thread (`audio.rs`) must NEVER perform blocking network I/O or disk operations. All audio data must be delivered via memory buffers (`stream::Shared` or `StreamReader`). Violating this causes audible playback stuttering and buffer underruns.
2. **Generation Monotonicity:** Every new track playback or manual seek must increment the `generation` counter (`wanted_gen`). The audio thread and backend must discard any packet or decoder matching an obsolete generation, preventing race conditions where slow network queries overwrite newer user actions.
3. **Secret Isolation Invariant:** Authentication tokens (`SAPISID`, `__Secure-3PSID`, `sp_dc`) must NEVER be written into `app.ron`, plain JSON files, or diagnostic log files (`notmusic.log`). All secret persistence must pass through `vault.rs`.
4. **Android Native Activity Boundary:** When compiling for Android (`target_os = "android"`), all code relying on desktop Tao/Wry webviews (`tao`, `wry`), Windows API bindings (`windows`), Discord IPC, or GTK tray icons must be conditionally disabled via `#[cfg(not(target_os = "android"))]`.
5. **QuickJS Sandboxing Constraint:** The QuickJS runtime must never be initialized with operating system bindings or file system access, preserving complete process isolation against untrusted JavaScript executed during cipher solving.

---

### 16.4 Dependency & Impact Analysis Matrix

| Changing Component | Downstream Modules Impacted | Potential Regression Risks | Verification Strategy |
| :--- | :--- | :--- | :--- |
| **`src/model.rs` (`Track`)** | `backend.rs`, `ytm.rs`, `ui/*`, `downloads.rs`, `transfer/*` | Serialization breakage in `app.ron`; metadata tagging failure in offline downloads. | Run unit tests in `model.rs` and verify `app.ron` round-trip. |
| **`src/stream.rs` (`Shared`)** | `audio.rs`, `backend.rs`, `downloads.rs` | Playback stalls; deadlocks in `Condvar`; buffer underruns during seeking. | Inspect block locking; test seeking under artificial latency. |
| **`src/innertube.rs`** | `backend.rs`, `stream.rs` | Complete failure to resolve audio streams if visionOS user-agent or client version is deprecated by YouTube. | Verify HTTP 200 responses and valid format arrays from `/player`. |
| **`src/vault.rs`** | `webmusic.rs`, `transfer/spotify.rs`, `login.rs` | User unexpectedly signed out on restart; credential store corruption. | Test chunked writing ($> 5\text{ KB}$) and retrieval across restarts. |
| **`src/ui/shell.rs`** | `ui/mod.rs`, `ui/pages.rs`, `ui/nowplaying.rs` | Layout reflow breakage; desktop titlebar hitbox misalignments; mobile navigation disappearance. | Test window resizing across the 640 pt boundary. |
| **`src/shader.rs`** | `main.rs`, `lib.rs`, `ui/shell.rs` | Application launch crash on older GPUs; VRAM leak during long sessions. | Verify OpenGL fallback when `wgpu` initialization is forced to fail. |

---

### 16.5 Comprehensive Diagnostic & Troubleshooting Reference

| Observed Symptom | Responsible Subsystems | Execution Path to Trace | Diagnostic Evidence to Collect | Verified Remediation Steps |
| :--- | :--- | :--- | :--- | :--- |
| **Song fails to start; spinner spins indefinitely** | `backend.rs`, `innertube.rs`, `stream.rs` | `Req::Play` $\rightarrow$ `innertube::audio_stream` $\rightarrow$ `StreamReader::read` | Check `notmusic.log` for HTTP 403/429 or "all adaptiveFormats filtered out". | Verify YouTube did not deprecate the visionOS client version; check internet connectivity; verify proxy settings. |
| **Atmos track plays as silence or distorted buzz** | `dash.rs`, `hires.rs`, `audio.rs` | `dash::fetch` $\rightarrow$ `dash::decode` $\rightarrow$ `filmcraft-ac3` $\rightarrow$ `PcmSource` | Check `notmusic.log` for "the Atmos rendition is too large" or AC-3 decode warnings. | Inspect MPD manifest bandwidth; verify `filmcraft-ac3` sample rate match; fallback to stereo YouTube stream. |
| **User signed out after restarting app** | `vault.rs`, `webmusic.rs` | `webmusic::Session::load` $\rightarrow$ `vault::get` | Check if Windows Credential Manager has entries for `ytm-rs` / `google session`. | Verify chunking boundary logic in `vault.rs`; check whether Windows DPAPI rejected decryption due to domain changes. |
| **Audio stutters during window drag or resizing** | `audio.rs`, `ui/mod.rs` | `audio::run` $\rightarrow$ Rodio `Sink` $\rightarrow$ CPAL stream | Inspect CPU usage and thread priorities; check if `wake()` is called excessively. | Ensure audio thread is running on independent OS thread; increase output buffer latency via `latency_ms`. |
| **Lyrics out of sync by several seconds** | `lyrics.rs`, `ui/karaoke.rs` | `lyrics::Client::get` $\rightarrow$ `parse_lrc` / `parse_ttml` | Check active lyric provider in Now Playing options; inspect `[offset:...]` tag. | Use lyric timing adjustment slider in UI; switch provider priority from Better Lyrics to LRCLib or Unison. |
| **Windows app fails to launch; exits immediately** | `main.rs`, `renderer.rs`, `deeplink.rs` | `main` $\rightarrow$ `deeplink::forward_show` $\rightarrow$ `renderer::init` | Check `notmusic.log` for WGPU adapter panic or named pipe write error. | Check if an existing orphan `notmusic.exe` is running in Task Manager; delete `renderer.ron` to force OpenGL fallback. |

---

### 16.6 Code Verification & Automated Testing Map

#### 16.6.1 Automated Test Execution Command
To execute the comprehensive automated unit test suite using the bundled MinGW/w64devkit toolchain on Windows:
```powershell
$devkit = "C:\Users\Elang\Documents\hiress projek\w64devkit\bin"
$devkitLib = "C:\Users\Elang\Documents\hiress projek\w64devkit\lib"
$gccLib = "C:\Users\Elang\Documents\hiress projek\w64devkit\lib\gcc\x86_64-w64-mingw32\16.2.0"
$env:PATH = "$devkit;$env:PATH"
$env:CC = "$devkit\gcc.exe"
$env:CXX = "$devkit\g++.exe"
$env:AR = "$devkit\ar.exe"
$env:WINDRES = "$devkit\windres_wrap.exe"
$env:LIBRARY_PATH = "$gccLib;$devkitLib;$env:LIBRARY_PATH"

Set-Location "C:\Users\Elang\Documents\hiress projek\NotMusic"
cargo test --lib
```

#### 16.6.2 Unit Test Distribution by Module
Automated tests (`#[test]`) are distributed across the following verified source files:
- **`src/bidi.rs` [lines 125–150]:** Tests Arabic/Hebrew character range detection, paragraph level analysis, and visual word reordering.
- **`src/model.rs` [lines 98–111]:** `sized_tests` verifying Google image CDN dimension suffix transformations (`=w544-h544-p-l90-rj`) and aspect ratio preservation.
- **`src/dash.rs` [lines 294–360]:** Verifies MPEG-DASH XML manifest parsing, segment template calculation, and downmixing matrix formulas.
- **`src/hires.rs` [lines 771–860]:** Tests audiophile candidate fuzzy scoring (`score()`), title qualifier stripping (`title_parts()`), and artist token matching.
- **`src/deeplink.rs` [lines 295–350]:** Verifies URL protocol parameter extraction (`ytm-rs://jam/CODE`), case normalization, and flag handling.
- **`src/audio.rs` [lines 1218–1470]:** Tests smoothstep interpolation ramps, Automix crossfade curves, cubic volume calculations, and atomic status updates.
- **`src/transfer/mod.rs` [lines 1253–1360]:** Tests Spotify-to-YouTube Music fuzzy title scoring and duration tolerance thresholds.
- **`src/ui/karaoke.rs` [lines 2335–2615]:** Tests cubic Bézier curve evaluation, dynamic line flow wrapping, and Gaussian blur convolution buffers.

---

### 16.7 AI Autonomous Modification Guidelines

When an AI coding agent is tasked with extending, fixing, or refactoring notMusic, the agent MUST strictly follow these principles:

1. **Mandatory Documentation Verification:** Prior to proposing any architectural change, read the corresponding chapter of this technical paper. Inspect the actual source code file and verified line numbers to ensure implementation reality matches the documentation.
2. **Preserve Decoupled Boundaries:** Do not introduce synchronous dependencies between the UI layer (`src/ui/`) and the network runtime (`backend.rs`). All communication must remain strictly message-based via `Req` and `Resp` channels.
3. **Guard Real-Time Audio Guarantees:** Never insert operations that allocate arbitrarily, block on locks, or make network calls inside `src/audio.rs` or inside `TrackDecoder` iterator methods.
4. **Credential Isolation Enforcement:** Never store authentication tokens, cookies, or secrets in configuration files, plaintext caches, or logs. Always route through `src/vault.rs`.
5. **Cross-Platform Compilation Awareness:** Any change that introduces platform-specific APIs (Win32, macOS Keychain, Linux DBus, Android NDK) must be guarded with appropriate `#[cfg(...)]` attributes to avoid breaking Android (`cargo-apk`) or macOS builds.
6. **Documentation Synchronization:** If code modifications change data structures, module hierarchies, function signatures, or CLI flags, the agent MUST update this `TECHNICAL_PAPER.md` to reflect the new implementation state.

---

## Chapter 17 — Glossary of Technical Terms

- **InnerTube:** Google's internal API architecture powering YouTube, YouTube Music, and Android/TV client applications.
- **visionOS Client:** The Apple Vision Pro client identity within YouTube's InnerTube API. Uniquely returns unencrypted, unthrottled streaming URLs that require neither signature deciphering nor Proof-of-Origin (PO) tokens.
- **PO Token (Proof of Origin):** A cryptographic attestation token generated by Google's BotGuard/WebAssembly challenges, required by YouTube's web player to stream media without being throttled or cut off after 1 MiB.
- **SegmentHeap:** Modern Windows 10/11 user-mode memory allocator designed to reduce virtual memory footprint and prevent heap fragmentation in long-running processes.
- **QuickJS:** A lightweight, embeddable JavaScript engine written in C. Embedded in notMusic via `rquickjs` to evaluate YouTube's challenge bytecodes in-process.
- **E-AC-3 JOC (Enhanced AC-3 with Joint Object Coding):** The multi-channel spatial audio bitstream used to distribute Dolby Atmos over commercial streaming platforms.
- **LUFS (Loudness Units relative to Full Scale):** Industry standard loudness measurement (ITU-R BS.1770). YouTube Music targets -14 LUFS; notMusic normalizes tracks relative to this baseline using track `loudness_db`.
- **Automix:** An intelligent transition engine that analyzes track BPM, volume envelopes, and lengths to dynamically blend outgoing and incoming audio tracks using smooth polynomial crossfades.
- **TTML (Timed Text Markup Language):** W3C standard XML format used for precision word-by-word and syllable-by-syllable synchronized subtitles and lyrics.
- **QRC:** Syllable-timed lyric format originally created by QQ Music, containing millisecond timestamps per syllable and multi-singer metadata tags.
- **Durable Object:** Cloudflare Workers stateful compute primitive backed by embedded SQLite, used by the Jam server to provide synchronized WebSocket rooms.

---

## Chapter 18 — Final Architecture Summary

**notMusic** represents a masterclass in native client systems engineering. By combining:
1. **Rust's Fearless Concurrency:** Decoupling a Tokio async network runtime (2 worker threads), an immediate-mode UI thread (running `egui` at 60–144 Hz), and a high-priority hardware audio thread.
2. **Bypassing Web Player Bloat:** Replacing multi-hundred-megabyte Electron containers with an ~80 MB native executable utilizing `SegmentHeap` and zero-copy memory-mapped fonts.
3. **Advanced Audio Synthesis:** Combining native InnerTube visionOS stream extraction, QuickJS in-process challenge solving, audiophile lossless addon racing, and software decoding of Dolby Atmos E-AC-3 JOC to stereo PCM.
4. **Deep OS Subsystem Integration:** Windows Credential Manager DPAPI encryption, Windows Taskbar thumbnail controls (`ITaskbarList3`), DWM custom frameless titlebar rendering, and single-instance named pipe IPC.
5. **Rich Interactive Features:** Word-by-word GPU-glowing karaoke, multi-participant WebSocket Jam synchronization, and Spotify-to-YouTube Music migration.

This application provides an exceptionally responsive, high-fidelity, and privacy-respecting audio streaming experience across desktop and mobile platforms.
