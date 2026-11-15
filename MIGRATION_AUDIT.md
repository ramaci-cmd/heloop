# MIGRATION AUDIT: notMusic to Spotify-Powered Android-First Architecture
**Date:** 15 November 2026  
**Document Status:** Complete Initial Deliverable (Phase 0)  
**Target Specification:** `notMusic_Spotify_PRD_v2.md`  

---

## 1. Executive Summary

Proyek **notMusic** sedang dimigrasikan dari arsitektur multi-provider berbasis YouTube Music, Hi-Res addon, dan internal audio decoder menuju arsitektur **Spotify sebagai satu-satunya penyedia musik (sole music provider)** dengan prioritas **Android-first**.

Audit ini mendokumentasikan kondisi aktual dari seluruh source code, dependency, model data, UI, dan subsistem platform yang ada di repository sebelum modifikasi dimulai.

---

## 2. Inventory of Existing Codebase Modules

### 2.1 Rust Application Core (`NotMusic/src/`)

| File / Modul | Baris Kode / Ukuran | Tanggung Jawab Saat Ini | Nasib dalam Migrasi Spotify |
| :--- | :--- | :--- | :--- |
| **`src/main.rs`** | ~350 baris / 10.8 KB | Entry point desktop (Windows/Linux/macOS), window setup | **Dipertahankan**; diadaptasi untuk flow login Spotify dan inisialisasi state baru. |
| **`src/lib.rs`** | ~175 baris / 5.0 KB | Library root, Android `android_main()`, path configuration | **Dipertahankan**; titik masuk `android_main` NativeActivity tetap menjadi inti mobile. |
| **`src/model.rs`** | ~157 baris / 6.0 KB | Domain structs: `Track`, `Thumb`, `Link`, `Card`, `Target`, `Shelf` | **Dipertahankan & Diadaptasi**; `Track.id` memetakan Spotify Track ID/URI, `Target::Album/Artist/Playlist` memetakan Spotify IDs. |
| **`src/backend.rs`** | ~1778 baris / 87.4 KB | Tokio worker runtime, request dispatcher (`Req`/`Resp`) | **Direfaktor**; mengganti pemanggilan YouTube/InnerTube dengan klien resmi Spotify Web API. |
| **`src/audio.rs`** | ~1500 baris / 65.0 KB | CPAL output, Rodio sink, atomic `AudioStatus`, mixer | **Dipertahankan sebagai playback controller interface**; di Android, kontrol didelegasikan ke Spotify App Remote / Web API Player. |
| **`src/stream.rs`** | ~750 baris / 31.5 KB | Sliding-window ring buffer, HTTP chunk progressive download | **Diisolasi / Ditransisikan**; tidak digunakan untuk stream Spotify (karena Spotify melarang raw audio streaming via custom player). |
| **`src/media.rs`** | ~320 baris / 12.1 KB | JNI bridge ke Android `NativeBridge`, Windows SMTC, OS controls | **Dipertahankan & Diperluas**; menjadi bridge dua arah utama untuk Spotify App Remote state dan kontrol media. |
| **`src/innertube.rs`** | ~140 baris / 5.6 KB | YouTube Music visionOS API client | **Dihapus / Dinonaktifkan**; tidak ada lagi pemanggilan ke endpoint Google InnerTube. |
| **`src/ytm.rs` & `src/ytmapi.rs`** | ~2800 baris / 143 KB | Parser response YouTube Music JSON | **Digantikan** oleh typed parser Spotify Web API (`src/provider/spotify/`). |
| **`src/webmusic.rs`** | ~550 baris / 22.5 KB | YouTube Music signed-in Google account client | **Digantikan** oleh Spotify OAuth & Web API user library client. |
| **`src/jsc.rs`** | ~350 baris / 13.4 KB | Embedded QuickJS engine untuk deciphering YouTube cipher & parameter `n` | **Dihapus / Dinonaktifkan**; QuickJS dan crate `rquickjs` dihapus untuk memangkas waktu kompilasi dan binary size. |
| **`src/hires.rs` & `src/dash.rs`** | ~1200 baris / 57.2 KB | Hi-Res addon matcher dan DASH MPD Dolby Atmos decoder | **Dihapus dari alur utama** sesuai scope PRD (Spotify is sole provider). |
| **`src/lyrics.rs` & `src/ui/karaoke.rs`** | ~3200 baris / 180 KB | 16-provider syllable karaoke lyrics engine | **Ditransisikan ke Phase Pasca-MVP**; UI disederhanakan agar tidak melanggar ketentuan konten Spotify. |
| **`src/sponsorblock.rs`** | ~100 baris / 2.7 KB | Segment skipping YouTube | **Dihapus**; tidak relevan untuk Spotify. |
| **`src/vault.rs`** | ~280 baris / 10.8 KB | Penyimpanan kredensial terenkripsi (Keyring / Android storage) | **Dipertahankan & Digunakan** untuk menyimpan Spotify OAuth Access Token & Refresh Token. |
| **`src/transfer/`** | ~2000 baris / 114 KB | Spotify-to-YTM playlist migration | **Dikonversi** menjadi Spotify Playlist Manager & Import helper. |
| **`src/ui/`** | ~8000 baris / 450 KB | Egui views (`shell.rs`, `pages.rs`, `nowplaying.rs`, `widgets.rs`, dll.) | **Dipertahankan**; desain visual *Content-First Immersion* tetap hidup dengan data yang terhubung ke Spotify. |

---

### 2.2 Android Layer (`android/`)

| Komponen | Status Saat Ini | Rencana Transformasi Spotify |
| :--- | :--- | :--- |
| **`AndroidManifest.xml`** | Mendaftarkan `NativeActivity`, `LoginActivity`, `MediaPlaybackService` | Tambahkan custom URI scheme untuk OAuth callback (`notmusic://callback`), queries paket `com.spotify.music`. |
| **`MediaPlaybackService.java`** | Mengelola Foreground Service `mediaPlayback` dan `MediaSession` | Hubungkan dengan status pemutaran Spotify; hindari audio ganda jika Spotify memutar di latar belakang. |
| **`NativeBridge.java`** | JNI bridge untuk command Play/Pause/Next/Prev/Seek | Tambahkan method untuk Spotify Auth (PKCE exchange), App Remote connect/disconnect, dan playback state bridge. |
| **`LoginActivity.java`** | WebView untuk login Google/YouTube | Ubah menjadi OAuth PKCE browser / Custom Tabs launcher untuk otorisasi Spotify yang aman tanpa menanam client secret. |
| **`build.gradle`** | AGP 9.1.1, minSdk 26, targetSdk 33, abiFilters `arm64-v8a` | Tambahkan Spotify App Remote SDK AAR dependency atau implementasikan IPC binding resmi. |

---

## 3. What Works, What Partially Works, What Is Broken

### 3.1 What Currently Works
1. **egui Immediate-Mode UI Pipeline:** Frame render loop, adaptasi resolusi layar, scaling DPI, dan sistem layout di Windows dan Android berfungsi dengan performa tinggi.
2. **Crossbeam Message Passing:** Komunikasi asinkron antara UI thread (`App::update`) dan background Tokio runtime bebas deadlock.
3. **Android JNI NativeBridge:** JNI lifecycle callbacks antara Java dan Rust beroperasi tanpa ANR ($<0{,}01\text{ ms}$).
4. **Credential Vault (`src/vault.rs`):** Penyimpanan token aman di Windows Credential Manager dan Android internal encrypted storage.
5. **Theme & Styling Engine (`src/theme.rs`):** Sistem 20+ preset tema visual dan rendering kartu media responsif.

### 3.2 What Partially Works
1. **Spotify Integration (`src/transfer/spotify.rs`):** Saat ini hanya membaca playlist publik atau scraping Liked Songs via cookie sesi `sp_dc`. **Harus diganti total** dengan OAuth 2.0 PKCE resmi dan Spotify Web API.
2. **Android Playback Control:** `MediaPlaybackService.java` mampu menerima input lockscreen, namun sebelumnya mengontrol engine audio Rust internal. Harus dialihkan ke Spotify App Remote SDK.

### 3.3 What Must Be Replaced (Broken Under Spotify-Only Architecture)
1. **Audio Decoding Pipeline:** Pipeline `innertube -> visionOS URL -> ring buffer -> Symphonia -> CPAL` tidak boleh digunakan untuk streaming audio Spotify, karena Spotify melarang reverse engineering audio mentah. Seluruh playback Spotify wajib melalui official playback integration (App Remote / Web API Connect).
2. **YouTube InnerTube & JSC:** Modul `src/innertube.rs`, `src/ytm.rs`, `src/ytmapi.rs`, `src/webmusic.rs`, dan `src/jsc.rs` sepenuhnya tidak terpakai dalam produk Spotify-only.

---

## 4. Key Architectural Decisions for Phase 1-6

1. **Official Spotify Integration:** Menggunakan alur OAuth 2.0 Authorization Code with PKCE. Client ID disediakan via konfigurasi; client secret **tidak pernah** ditanam di dalam binary.
2. **Decoupled Architecture:** Memisahkan secara tegas antara Domain Models, Catalog Provider (`SpotifyWebApiClient`), Playback Controller (`SpotifyPlaybackController`), dan Presentation Layer (UI `egui`).
3. **Adaptive Android UI:** Menyesuaikan UI dari smartphone kompak ($<600\text{ pt}$), tablet portrait ($600-840\text{ pt}$), hingga tablet landscape ($>840\text{ pt}$) dengan touch target $\ge 48\text{ dp}$.
4. **Honest Playback State Synchronization:** State playback Now Playing di-drive secara reaktif dari state aktual Spotify, bukan asumsi optimistik belaka.
