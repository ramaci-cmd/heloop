# notMusic: Spotify Edition — Single Source of Truth Product Requirements Document (PRD)

## 1. Product Overview & Strategic Vision

### 1.1 Product Name & Description
**notMusic (Spotify Edition)** is a native, ultra-responsive, privacy-respecting client for Spotify, developed primarily for Android (API 26–34+, ARM64-v8a) with cross-platform desktop operational parity (Windows, Linux, macOS). It combines a high-performance native Rust core running on `eframe`/`egui` with official Spotify platform integration (OAuth 2.0 PKCE + Spotify Web API + Android Spotify App Remote SDK IPC / Connect Web API fallback).

### 1.2 Problem Statement & Motivation
Existing music players frequently suffer from:
1. **Bloated Webview / Electron shells:** High RAM footprint (>500MB), sluggish framerates, high battery drain, and slow cold-startup times (>4s).
2. **Fragile Unofficial Reverse-Engineering:** Legacy clients rely on unofficial YouTube Music innerTube endpoints, YouTube cipher unscrambling (QuickJS engines), and brittle HTML scraping, resulting in frequent breakage, captchas, and IP throttling.
3. **Loss of Native Aesthetics:** Modern streaming clients clutter UI with intrusive advertisements, podcasts, algorithmic short-form video hooks, and bloated animations that distract from the pure musical experience.
4. **Poor Android Resource Management:** Generic cross-platform ports lack deep Android lifecycle integration, failing under Android OEM background battery optimization (Doze mode, low memory killer) and losing media session focus.

### 1.3 Value Proposition & Core Differentiators
- **Content-First Immersion:** A minimal, fluid UI that puts album art, typography, and pure playback controls front and center without feed clutter.
- **Official Spotify Ecosystem Compliance:** Employs official Spotify OAuth 2.0 PKCE and Spotify Web API endpoints with strictly typed Rust domain models, ensuring zero reliance on reverse-engineered ciphers or scraping.
- **Ultra-Lean Resource Footprint:** Sub-80MB RAM operational footprint, instantaneous sub-500ms launch times, and multi-tier adaptive battery rendering.
- **Android System Media Fidelity:** Deep integration with Android `MediaSession`, `NotificationManager`, foreground `MediaPlaybackService`, lockscreen controls, and `ACTION_AUDIO_BECOMING_NOISY` broadcast receivers.

---

## 2. Functional Requirements

### FR-01: Spotify OAuth 2.0 PKCE Authentication
- **ID:** FR-01
- **Description:** Cryptographically secure client authentication via RFC 7636 Authorization Code with Proof Key for Code Exchange (PKCE).
- **Security:** Zero hardcoded client secrets; PKCE code verifier (high-entropy cryptographic random string) and SHA-256 code challenge generated per session.
- **Flow:**
  1. User triggers login in `Settings -> Account`.
  2. Native Android Custom Tabs / system browser opens `https://accounts.spotify.com/authorize`.
  3. User approves requested scopes (`user-read-private`, `user-read-playback-state`, `user-modify-playback-state`, `user-library-read`, `user-library-modify`, `playlist-read-private`, etc.).
  4. Redirection to `notmusic://callback` deep link.
  5. `AuthCallbackActivity` intercepts intent, delivers parameters across JNI to Rust `crate::spotify::auth::on_auth_callback`.
  6. Backend exchanges authorization code for `access_token` and `refresh_token`, persisting encrypted credentials into OS secure vault (`crate::vault`). Proactive token refresh occurs automatically before token expiration.

### FR-02: Catalog Search & Navigation
- **ID:** FR-02
- **Description:** Real-time multi-entity search across Spotify's global catalog.
- **Supported Entities:** Tracks, Albums, Artists, and Playlists.
- **UI Presentation:** Unified `SearchResults` data model mapping directly into native `Card` and `Track` UI widgets.

### FR-03: Detailed Metadata Exploration
- **ID:** FR-03
- **Description:** Comprehensive inspection of albums, playlists, and artists.
- **Capabilities:**
  - Album view: Cover art carousel, tracklist with track numbering, artist credits, release year, duration, and one-click playback.
  - Playlist view: Owner details, collaborative status, track count, total playback time, and track listings.
  - Artist view: High-resolution header banner, monthly listener/follower stats, top 10 popular tracks, and categorized discography (Albums, Singles, EPs).

### FR-04: User Library & Liked Songs
- **ID:** FR-04
- **Description:** Seamless access to the authenticated user's personal Spotify music collection.
- **Capabilities:**
  - Liked Songs: Fetch and cache `/me/tracks` with optimistic instant like/unlike toggles.
  - User Playlists: List public, private, and followed playlists from `/me/playlists`.
  - Offline local metadata caching in `~/.notmusic` / Android app private internal storage.

### FR-05: Playback Control & State Synchronization
- **ID:** FR-05
- **Description:** Dual-backend hybrid playback architecture.
  - **Tier 1 (Android Spotify App Remote):** On Android devices with Spotify installed, connects via IPC AIDL service bridge for zero-latency gapless local playback control.
  - **Tier 2 (Spotify Web API Connect):** Universal fallback communicating with `/v1/me/player` to command active Spotify Connect devices (Chromecast, smart speakers, desktop apps, consoles).
- **Transport Actions:** Play, Pause, Next Track, Previous Track, Seek (`position_ms`), Volume Adjustment, and Shuffle/Repeat state toggling.

---

## 3. Non-Functional Requirements

### 3.1 Performance & Memory
- **RAM Consumption:** Idle < 45 MB; Active playback < 85 MB.
- **CPU Utilization:** < 3% during active playback on modern multi-core ARM64 processors.
- **Frame Pacing:** Multi-tier adaptive UI loop (`Low` @ 15fps, `Medium` @ 30fps, `High` @ 60fps) adapting to battery state and interaction states.

### 3.2 Reliability & Fault Tolerance
- **Automatic Token Refresh:** Token lifecycle managed proactively without user interruption.
- **Rate-Limit Handling:** Intelligent exponential backoff respecting HTTP 429 `Retry-After` headers.
- **Graceful Network Degradation:** Cached metadata and playlists remain accessible during intermittent connectivity drops.

### 3.3 Security & Privacy
- **Zero Secret Exposure:** Absolute prohibition of client secrets embedded in compiled binaries.
- **Token Protection:** Storage via OS DPAPI (Windows), Keychain (macOS), or Android Keystore encrypted private app directories.
- **Telemetry & Privacy:** Zero third-party behavioral analytics, telemetry tracking, or user surveillance.
