# DEPENDENCY MAP: notMusic Spotify Architecture
**Date:** 15 November 2026  
**Status:** Baseline Document (Phase 0)  
**Target Specification:** `notMusic_Spotify_PRD_v2.md`  

---

## 1. System Dependency Topology

```mermaid
graph TD
    subgraph Presentation_Layer ["Presentation Layer (egui / eframe)"]
        UI_Shell["ui::shell (Viewport, Navigation Rail, Bottom Bar)"]
        UI_Pages["ui::pages (Home, Search, Library, Settings, Detail)"]
        UI_Player["ui::nowplaying & ui::mini (Player & Progress)"]
        UI_Widgets["ui::widgets (Card, Slider, Badges, Spinner)"]
    end

    subgraph Core_Layer ["Application Core & State"]
        AppState["App State (ui::mod)"]
        Dispatch["Action Dispatcher (ui::actions)"]
        Domain["Domain Models (model::Track, Card, Shelf)"]
        EventBus["crossbeam_channel (Req / Resp Pipeline)"]
    end

    subgraph Provider_Layer ["Spotify Provider Subsystem (src/provider/spotify/)"]
        OAuth["Spotify OAuth PKCE (auth.rs)"]
        WebAPI["Spotify Web API Client (client.rs)"]
        Catalog["Search & Catalog Resolver (catalog.rs)"]
        UserLib["Library & Playlist Operations (library.rs)"]
    end

    subgraph Playback_Layer ["Playback Subsystem (src/playback/)"]
        PlaybackCtrl["Playback Controller (controller.rs)"]
        PlaybackState["Playback State Machine (state.rs)"]
        AppRemoteAdapter["Android App Remote Adapter (adapter.rs)"]
        WebApiPlayerAdapter["Web API Connect Fallback"]
    end

    subgraph Platform_Android ["Android Platform Bridge (android/)"]
        JniBridge["NativeBridge (JNI / C-ABI)"]
        AndroidMediaSession["MediaPlaybackService (Foreground Service)"]
        SpotifyApp["Spotify Android Application (com.spotify.music)"]
    end

    subgraph Storage_Layer ["Secure Storage & Persistence"]
        Vault["Secure Vault (vault.rs: Keyring / Encrypted FBE)"]
        LocalPrefs["JSON Local Settings (settings.json, history.json)"]
        ImageCache["Disk / RAM LRU Image Cache (images.rs)"]
    end

    UI_Shell --> AppState
    UI_Pages --> AppState
    UI_Player --> AppState
    AppState --> Dispatch
    Dispatch --> EventBus
    EventBus --> Provider_Layer
    EventBus --> Playback_Layer

    Provider_Layer --> Storage_Layer
    Provider_Layer --> Domain
    Playback_Layer --> Platform_Android
    Platform_Android --> SpotifyApp
    Platform_Android --> JniBridge
    JniBridge --> EventBus
```

---

## 2. Module Dependency & Impact Analysis

| Modul Baru / Direfaktor | Bergantung Pada | Digunakan Oleh | Dampak jika Terjadi Perubahan |
| :--- | :--- | :--- | :--- |
| **`src/provider/spotify/auth.rs`** | `reqwest`, `sha2`, `base64`, `src/vault.rs` | `src/backend.rs`, `src/ui/mod.rs` | **Tinggi:** Perubahan token format atau lifecycle akan memutus sesi pengguna ke Spotify. |
| **`src/provider/spotify/client.rs`** | `reqwest`, `serde`, `serde_json`, `auth.rs` | `catalog.rs`, `library.rs` | **Tinggi:** Error handling rate limit (HTTP 429) dan token refresh otomatis berpusat di sini. |
| **`src/provider/spotify/catalog.rs`** | `client.rs`, `src/model.rs` | `src/backend.rs`, `src/ui/pages.rs` | **Sedang:** Mengonversi JSON response Spotify (`tracks`, `artists`, `albums`) ke model `Track` dan `Card`. |
| **`src/playback/controller.rs`** | `src/media.rs`, `src/audio.rs` | `src/ui/nowplaying.rs`, `src/ui/mini.rs` | **Tinggi:** Menghubungkan input tombol pengguna ke perintah Spotify App Remote atau Web API. |
| **`src/media.rs` (JNI Bridge)** | `jni`, `android_app` | `NativeBridge.java`, `MediaPlaybackService.java` | **Kritis:** Jembatan C-ABI Java-Rust. Signature function dan integer command ID wajib identik. |
| **`src/model.rs`** | `serde` | Seluruh modul UI dan Backend | **Kritis:** Struktur data sentral (`Track`, `Card`, `Target`, `Shelf`). |

---

## 3. External Dependencies & Libraries

### 3.1 Dependencies yang Dipertahankan & Ditingkatkan
- **`egui` & `eframe` (v0.37):** Immediate-mode UI, rendering native di Android via `android-native-activity`.
- **`tokio` (v1.53):** Async multi-thread runtime untuk HTTP request non-blocking.
- **`reqwest` (v0.12):** HTTP client dengan TLS rustls di Android dan gzip support.
- **`crossbeam-channel` (v0.5):** Thread communication channel bebas deadlock.
- **`serde` & `serde_json` (v1.0):** JSON serialization/deserialization untuk Spotify Web API.
- **`sha2` & `base64`:** Digunakan untuk komputasi PKCE code_challenge SHA-256 dan code_verifier.
- **`keyring` & OS Storage:** Penyimpanan token Spotify terenkripsi di OS Credential Vault.

### 3.2 Dependencies yang Dieliminasi dari Build Utama
- **`rquickjs` & `rquickjs-sys`:** Tidak lagi digunakan (YouTube deciphering dihapus). Menghilangkan ketergantungan kompilasi C MinGW yang lambat.
- **`filmcraft-ac3` & `roxmltree`:** Tidak lagi digunakan (Dolby Atmos E-AC-3 DASH MPD dari addon dihapus).
- **`rusty-opus`:** Tidak lagi digunakan (YouTube Opus WebM decoding dihapus).
- **`ytdlp` & `webmusic`:** Dihapus dari active pipeline.
