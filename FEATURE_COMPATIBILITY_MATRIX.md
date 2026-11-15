# FEATURE COMPATIBILITY MATRIX: notMusic Spotify Edition
**Date:** 15 November 2026  
**Document Status:** Baseline Document (Phase 0)  
**Target Specification:** `notMusic_Spotify_PRD_v2.md`  

---

## 1. Matrix Format & Legend

- **`[IMPLEMENTED]`** — Fitur telah diimplementasikan penuh sesuai spesifikasi Spotify dan telah diverifikasi.
- **`[IN PROGRESS]`** — Fitur sedang aktif dibangun pada fase saat ini.
- **`[RECONSTRUCTED]`** — Fitur lama didesain ulang dengan pendekatan baru yang kompatibel dengan integrasi resmi Spotify.
- **`[POST-MVP]`** — Fitur masuk dalam roadmap setelah rilis MVP (P1/P2).
- **`[REPLACED/DEPRECATED]`** — Fitur lama tidak lagi relevan atau dilarang oleh Developer Policy Spotify (misal: custom raw audio decoding, deciphering bypass).

---

## 2. Core Functional Requirements Matrix (FR-01 s/d FR-14)

| Feature ID | Feature Name | Priority | Original notMusic Implementation | New Spotify-First Implementation | Status |
| :---: | :--- | :---: | :--- | :--- | :---: |
| **FR-01** | **Spotify OAuth Authentication** | **P0** | Google OAuth WebView (`src/login.rs` & `LoginActivity.java`) | OAuth 2.0 Authorization Code with PKCE via browser/Custom Tabs. Zero client secret in binary. Secure token refresh. | `[IN PROGRESS]` |
| **FR-02** | **Spotify Catalog Search** | **P0** | YouTube Music InnerTube search (`src/innertube.rs`, `src/ytm.rs`) | Spotify Web API Search (`/v1/search`) untuk tracks, artists, albums, playlists dengan debounce input & atribusi resmi. | `[IN PROGRESS]` |
| **FR-03** | **Track, Album, Artist, Playlist Detail** | **P0** | InnerTube browse payload (`browseId`) | Spotify Web API `/v1/albums/{id}`, `/v1/artists/{id}`, `/v1/playlists/{id}` dengan metadata typed Rust models. | `[IN PROGRESS]` |
| **FR-04** | **Spotify Library** | **P0** | YouTube Music Liked Songs & uploads via WebMusic cookie | Spotify Web API `/v1/me/tracks` (Liked Songs) & `/v1/me/playlists` dengan cursor/offset pagination. | `[IN PROGRESS]` |
| **FR-05** | **Playlist Management** | **P0** | InnerTube `/edit_playlist`, `/create_playlist` | Spotify Web API `/v1/users/{user_id}/playlists` (create) & `/v1/playlists/{id}/tracks` (add/remove) dengan konfirmasi destruktif. | `[IN PROGRESS]` |
| **FR-06** | **Playback Integration** | **P0** | Rodio/CPAL internal software audio decoding | Dual-Adapter Playback: Spotify Android App Remote SDK IPC di Android + Spotify Web API Connect `/v1/me/player` fallback. | `[IN PROGRESS]` |
| **FR-07** | **Android Background & Media Integration** | **P0** | `MediaPlaybackService.java` Foreground Service + Rodio loop | Spotify App Remote lifecycle synchronization; System MediaSession terhubung ke Spotify state; zero duplicate audio stream. | `[IN PROGRESS]` |
| **FR-08** | **Now Playing & Mini Player** | **P0** | `src/ui/nowplaying.rs` & `src/ui/mini.rs` | Now Playing adaptif menyajikan metadata Spotify terkini, progress, active device status, dan kontrol transportasi nyata. | `[IN PROGRESS]` |
| **FR-09** | **Android Responsive UI** | **P0** | Desktop-centric layout dengan breakpoint sederhana | Adaptive mobile UI: compact phone (<600pt: bottom nav), medium phone, foldable, tablet landscape (>840pt: nav rail), touch targets $\ge 48\text{ dp}$. | `[IN PROGRESS]` |
| **FR-10** | **Theme & Personalization** | **P1** | 20+ preset tema visual (`src/theme.rs`) | Dipertahankan; Light/Dark/System + dynamic accent palette yang mematuhi Spotify Branding Guidelines. | `[RECONSTRUCTED]` |
| **FR-11** | **Playlist Transfer & Matching** | **P1** | `src/transfer/` (Spotify scrape -> YTM fuzzy search) | Pemindahan metadata playlist dengan autentikasi resmi, peninjauan manual lagu `Unsure`, dan ekspor/impor transparan. | `[RECONSTRUCTED]` |
| **FR-12** | **Local History & Preferences** | **P1** | `history.json` & `settings.json` | Penyimpanan lokal terisolasi; penandaan jelas bahwa riwayat lokal terpisah dari Spotify Listening History. | `[RECONSTRUCTED]` |
| **FR-13** | **Error, Offline & Recovery** | **P0** | Basic toast notification | Klasifikasi error komprehensif, exponential backoff pada HTTP 429 rate limit, dan reconnect flow yang ramah pengguna. | `[IN PROGRESS]` |
| **FR-14** | **Accessibility & Localization** | **P1** | Hardcoded text | Dukungan Bahasa Indonesia & English, font scaling adaptif, kontras tinggi, dan label semantik kontrol audio. | `[POST-MVP]` |

---

## 3. Detailed Fate of Existing notMusic Features

| Legacy Feature | Original Mechanism | Decision & Technical Rationale |
| :--- | :--- | :--- |
| **YouTube Music Streaming** | InnerTube visionOS client (`src/innertube.rs`) | `[REPLACED]` Digantikan sepenuhnya oleh Spotify Web API dan Spotify Playback. |
| **QuickJS YouTube Cipher Solver** | QuickJS C-engine runtime (`src/jsc.rs`) | `[DEPRECATED]` Dihapus dari codebase. Menghemat resource RAM dan memangkas waktu kompilasi. |
| **Hi-Res Addon (FLAC/Atmos)** | External addon server & `filmcraft-ac3` decoder | `[DEPRECATED]` Ditiadakan pada core product sesuai prinsip PRD: Spotify adalah satu-satunya provider. |
| **16-Provider Syllable Lyrics** | Web scraping TTML/QRC/Musixmatch | `[POST-MVP]` Ditunda ke evaluasi pasca-MVP sesuai ketentuan Spotify Developer Policy mengenai hak cipta konten lirik. |
| **SponsorBlock** | Ajay.app skip segment API | `[DEPRECATED]` Tidak relevan untuk Spotify streaming. |
| **Listen Together (Jam)** | Cloudflare WebSocket relay | `[POST-MVP]` Fitur kolaboratif akan ditinjau kembali pasca-MVP untuk disesuaikan dengan Spotify Group Session API. |
| **Discord Rich Presence** | `discord-rich-presence` crate | `[POST-MVP]` Diaktifkan kembali di desktop setelah rilis MVP Android stabil. |
| **Last.fm Scrobbler** | Last.fm 2.0 API client | `[POST-MVP]` Diaktifkan kembali setelah verifikasi kebijakan privasi pengguna. |
