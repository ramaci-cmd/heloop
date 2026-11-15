# IMPLEMENTATION ROADMAP: notMusic Spotify Migration
**Date:** 15 November 2026  
**Document Status:** Approved Roadmap (Phase 0)  
**Target Specification:** `notMusic_Spotify_PRD_v2.md`  

---

## 1. Phased Sequential Execution Strategy

Proses transformasi notMusic dikerjakan secara bertahap dan terukur tanpa melakukan rewrite gegabah:

```mermaid
flowchart LR
    P0["Phase 0: Audit & Mapping"] --> P1["Phase 1: Architecture & Models"]
    P1 --> P2["Phase 2: Spotify Auth (PKCE)"]
    P2 --> P3["Phase 3: Spotify Web API"]
    P3 --> P4["Phase 4: Playback Adapter"]
    P4 --> P5["Phase 5: Android Responsive UI"]
    P5 --> P6["Phase 6: Feature Migration"]
    P6 --> P7["Phase 7: QA & Testing"]
    P7 --> P8["Phase 8: Release Build"]
```

---

## 2. Phase-by-Phase Deliverables & Verification Checklist

### Phase 0 — Repository Audit & Planning `[CURRENT PHASE - DONE]`
- [x] Inspeksi mendalam seluruh berkas source code Rust dan Java.
- [x] Sinkronisasi pemahaman dengan `notMusic_Spotify_PRD_v2.md`.
- [x] Pembuatan dokumen deliverable:
  - `MIGRATION_AUDIT.md`
  - `DEPENDENCY_MAP.md`
  - `FEATURE_COMPATIBILITY_MATRIX.md`
  - `IMPLEMENTATION_ROADMAP.md`

### Phase 1 — Architecture Foundation & Spotify Domain Models
- [ ] Buat modul baru `src/provider/spotify/` dan `src/playback/`.
- [ ] Definisikan domain models typed Rust: `SpotifyTrack`, `SpotifyAlbum`, `SpotifyArtist`, `SpotifyPlaylist`, `UserProfile`, `PlaybackState`.
- [ ] Adaptasi `src/model.rs` agar kompatibel penuh dengan Spotify IDs dan URIs.
- [ ] Unit testing domain model deserialization.

### Phase 2 — Spotify OAuth 2.0 PKCE Authentication
- [ ] Implementasikan helper PKCE (`code_verifier` 128 karakter & `code_challenge` SHA-256 base64url).
- [ ] Implementasikan URL generator otorisasi Spotify dengan scope minimal yang dibutuhkan:
  `user-read-private`, `user-read-email`, `user-read-playback-state`, `user-modify-playback-state`, `user-library-read`, `user-library-modify`, `playlist-read-private`, `playlist-modify-public`, `playlist-modify-private`.
- [ ] Implementasikan callback listener & HTTP token exchange (`/api/token`).
- [ ] Implementasikan automatic refresh token flow & penyimpanannya di `src/vault.rs`.
- [ ] Android Custom Tabs / Intent handler untuk redirect URI `notmusic://callback`.

### Phase 3 — Spotify Web API Catalog & Library Client
- [ ] Klien HTTP asynchronous `SpotifyClient` dengan autentikasi otomatis.
- [ ] Search endpoint (`/v1/search`) untuk track, artist, album, playlist dengan debounce.
- [ ] Detail endpoints: `/v1/tracks/{id}`, `/v1/albums/{id}`, `/v1/artists/{id}`, `/v1/playlists/{id}`.
- [ ] User Library endpoints: `/v1/me/tracks`, `/v1/me/playlists`, `/v1/me`.
- [ ] Penanganan rate limit (HTTP 429) dengan header `Retry-After` dan exponential backoff.

### Phase 4 — Playback Integration & Android Bridge
- [ ] Buat abstraction trait `PlaybackController` di Rust.
- [ ] Implementasikan Android App Remote IPC bridge di `NativeBridge.java` & `src/media.rs`.
- [ ] Implementasikan Spotify Web API Player (`/v1/me/player/play`, `/pause`, `/next`, `/previous`, `/seek`) sebagai universal fallback.
- [ ] Sinkronisasi dua arah playback state antara Spotify dan notMusic UI.
- [ ] Integrasi Android MediaSession tanpa audio decoding duplikat.

### Phase 5 — Android Responsive UI Reconstruction
- [ ] Rekonstruksi halaman `Home` menampilkan pintasan Spotify yang bersih dan konten relevan.
- [ ] Rekonstruksi halaman `Search` dengan filter kategori dan recent searches lokal.
- [ ] Rekonstruksi halaman `Library` menampilkan Saved Tracks dan Playlists pengguna.
- [ ] Adaptasi Mini Player & Now Playing modal: kontrol responsif, artwork, progress bar nyata.
- [ ] Pastikan navigasi adaptif: Bottom Navigation di smartphone portrait (<600pt) dan Sidebar/Nav Rail di tablet/landscape (>840pt).
- [ ] Verifikasi touch target minimum $48\times 48\text{ dp}$ pada seluruh tombol interaktif.

### Phase 6 — Feature Migration & Policy Compliance
- [ ] Tinjau kembali integrasi tema, personalisasi warna, dan artwork extraction.
- [ ] Rekonstruksi Spotify Playlist Management (buat playlist, tambah/hapus lagu).
- [ ] Atribusi branding Spotify sesuai Developer Policy (atribusi logo, link-out ke Spotify).
- [ ] Hapus dependensi mati (`rquickjs`, `filmcraft-ac3`, `rusty-opus`) dari `Cargo.toml`.

### Phase 7 — Testing, Quality Assurance & Verification
- [ ] Eksekusi unit test suite Rust baru (`cargo test --lib`).
- [ ] Pengujian integrasi OAuth, API, dan Playback Controller.
- [ ] Pembuatan mock adapter untuk pengujian deterministik CI.
- [ ] Verifikasi matriks perangkat Android (orientasi layar, screen density, lifecycle).

### Phase 8 — Release Build & Final Documentation
- [ ] Kompilasi binary rilis desktop Windows dan Android release APK.
- [ ] Pembaruan menyeluruh dokumentasi wajib:
  - `PRD.md`, `SRS.md`, `SYSTEM_ARCHITECTURE.md`, `ANDROID_INTEGRATION.md`
  - `SPOTIFY_API_MAP.md`, `PLAYBACK_STATE_MACHINE.md`, `SECURITY_AND_PRIVACY.md`
  - `UI_UX_SPECIFICATION.md`, `TESTING_AND_QA.md`, `KNOWN_ISSUES.md`, `CHANGELOG.md`
- [ ] Final Acceptance Criteria check dan pelaporan kepada pengguna.
