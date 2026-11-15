# notMusic — MASTER PROJECT DOCUMENTATION & SSOT
**Comprehensive Reverse-Engineered Architecture, Product Requirements & System Specification**

---

## 📌 Document Metadata & Governance

- **Application Identifier:** notMusic (Internal Crate: `notmusic`, Legacy/Protocol: `ytm-rs`)
- **Version:** `1.0.0` (Internal Build `5`)
- **Repository:** `https://github.com/fumakill4/notMusic`
- **License:** GNU General Public License v3.0 (`GPL-3.0-only`)
- **Primary Toolchain:** Rust Edition 2024 (`rustc 1.100.0`, `cargo 1.100.0`), Android Gradle Plugin 9.1.1 + Gradle 9.3.1, MinGW-w64 GCC 16.2.0
- **Document Role:** **Single Source of Truth (SSOT)** for Human Engineers & Autonomous AI Agents
- **Target Environments:**
  - **Desktop:** Windows 10/11 x86_64 (DirectX/OpenGL/Vulkan), Linux (X11/Wayland), macOS (Metal)
  - **Mobile:** Android 8.0+ (API 26 s/d API 34+), Target Architecture `aarch64-linux-android` (ARM64-v8a)
- **Primary Build Artifacts:**
  - Windows: `notmusic.exe` (PE64 GUI Binary)
  - Android: [`notMusic-release.apk`](file:///c:/Users/Elang/Documents/hiress%20projek/notMusic-release.apk) (27.4 MB, Package `com.notmusic.app`)

---

## 🧭 Master Documentation Suite Navigation

Dokumentasi lengkap proyek ini disusun secara modular dan terperinci ke dalam 11 dokumen spesialisasi di folder [`documentation/`](file:///c:/Users/Elang/Documents/hiress%20projek/documentation/):

```
documentation/
├── 00_PROJECT_OVERVIEW.md            # [Part I] Visi, Latar Belakang, Problem Statement & Personas
├── 01_PRD.md                         # [Part I] Katalog Fitur (FR-01 - FR-10), NFR, User Stories & Scope
├── 02_SRS.md                         # [Part II] System Overview, Tech Stack, External APIs & Security
├── 03_SYSTEM_ARCHITECTURE.md         # [Part II] Pola Arsitektur, Android Hybrid System & Data Storage
├── 04_UI_UX_SPECIFICATION.md         # [Part III] Design System, Halaman (P-01 - P-03), Flows & Widgets
├── 05_SOURCE_CODE_DOCUMENTATION.md   # [Part IV] Struktur Direktori, Modul, State & Siklus Hidup Aplikasi
├── 06_BUSINESS_LOGIC.md              # [Part IV] Alur Streaming, Generation Guard & Algoritma Fuzzy
├── 07_DATABASE_AND_API.md            # [Part II/IV] Skema JSON, InnerTube, SponsorBlock & BetterLyrics APIs
├── 08_TESTING_AND_QA.md              # [Part V] Test Suites (158 Unit Tests) & Matriks Pengujian Fisik Android
├── 09_DEPLOYMENT_AND_MAINTENANCE.md  # [Part VI] Toolchains, Build Pipelines, Troubleshooting & Impact Matrix
└── 10_KNOWN_ISSUES_AND_ROADMAP.md    # [Part VII] Matriks Status Fitur, Technical Debt & Strategic Roadmap
```

---

## 1. Executive Summary & Ringkasan Inti Proyek

**notMusic** adalah klien pemutar musik *native* lintas platform yang diciptakan untuk menggantikan aplikasi pemutar musik modern berbasis web/Electron (seperti YouTube Music Desktop Web Wrapper atau Spotify Desktop) yang boros memori RAM dan boros daya baterai.

Aplikasi ini menggabungkan katalog tak terbatas dari **YouTube Music** dengan kemampuan audio kualitas studio:
1. **Audiophile Hi-Res Audio Matching:** Secara otomatis mencari dan mencocokkan lagu YouTube ke stream audio resolusi tinggi (*Lossless 24-bit FLAC/ALAC*) dan *Dolby Atmos (E-AC-3 JOC)* dari server addon eksternal.
2. **Syllable-Level Karaoke Lyrics:** Mengagregasi 16 provider lirik dengan sinkronisasi suku kata per karakter, transliterasi romaji/pinyin, perataan teks kanan-ke-kiri (RTL) untuk bahasa Arab/Ibrani, dan efek pencahayaan teks berbasis kurva Bézier kubik.
3. **Penyelesai Enkripsi In-Memory QuickJS:** Memecahkan tantangan cipher signature dan throttling parameter `n` YouTube menggunakan embedded QuickJS C-engine tanpa dependensi Node.js atau proses `yt-dlp` eksternal.
4. **Spotify Migration Wizard:** Memindahkan seluruh playlist dan Liked Songs dari akun Spotify ke YouTube Music secara lokal dengan algoritma pencocokan fuzzy multi-pass.
5. **Listen Together ("Jam"):** Ruang mendengarkan bersama secara sinkron hingga 16 orang dengan sinkronisasi clock drift berbasis WebSockets pada Cloudflare Workers & Durable Objects.

---

## 2. Arsitektur Unggulan: Android NativeActivity & Java Service Hybrid

Tantangan teknis paling krusial pada proyek ini adalah mengaktifkan **Background Audio Playback** pada perangkat seluler Android dengan tetap mempertahankan prinsip utama: **Rust adalah satu-satunya otoritas decoding audio**.

### 2.1 Arsitektur Solusi B (Platform MediaSession + JNI Bridge)
```mermaid
graph TD
    subgraph Android_OS ["Sistem Operasi Android (Framework & UI)"]
        Notif["Notification Shade (MediaStyle Controls)"]
        Lock["Lockscreen Media Card"]
        BT["Bluetooth AVRCP (TWS Earphone)"]
        AudioInt["Audio Focus & Becoming Noisy Interruption"]
    end

    subgraph Java_Wrapper ["Android Java Service Layer (android/app/)"]
        Service["MediaPlaybackService (Foreground Service: mediaPlayback)"]
        Session["android.media.session.MediaSession"]
        BridgeJava["NativeBridge.java (C-ABI Interface)"]
    end

    subgraph Rust_Core ["Rust Native Audio Core (libnotmusic.so)"]
        BridgeRust["src/media.rs (JNI Entry Points)"]
        UI_Thread["egui UI Thread (Event Loop)"]
        Audio_Thread["Dedicated CPAL Audio Thread (Rodio + Symphonia)"]
        Ring_Buffer["Sliding-Window Ring Buffer"]
    end

    Notif <--> Session
    Lock <--> Session
    BT <--> Session
    AudioInt --> Service
    Session <--> Service
    Service <--> BridgeJava
    BridgeJava <-->|Bidirectional JNI Calls| BridgeRust
    BridgeRust -->|Enqueue crossbeam_channel| UI_Thread
    UI_Thread -->|Send AudioCmd| Audio_Thread
    Audio_Thread --> Ring_Buffer
    Audio_Thread -->|Update AudioStatus Atomics| UI_Thread
    UI_Thread -->|Media::set_track| BridgeRust
```

### 2.2 Rincian Komponen Android
1. **`MediaPlaybackService.java` ([`android/app/.../MediaPlaybackService.java`](file:///c:/Users/Elang/Documents/hiress%20projek/android/app/src/main/java/com/notmusic/app/MediaPlaybackService.java)):**
   - Berjalan sebagai **Android Foreground Service** bertipe `FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK`. Ini mencegah Low Memory Killer (LMK) membunuh aplikasi saat layar mati.
   - Mengelola **Platform MediaSession** bawaan tanpa dependensi AAR eksternal, mengekspos kontrol Play, Pause, Next, Prev, dan SeekTo ke System UI Android.
   - Mendaftarkan listener `AudioFocusChangeListener` untuk menjeda musik otomatis saat panggilan telepon masuk, dan `BecomingNoisyReceiver` untuk menghentikan musik seketika saat earphone dicabut di tempat umum.
2. **`NativeBridge.java` ([`android/app/.../NativeBridge.java`](file:///c:/Users/Elang/Documents/hiress%20projek/android/app/src/main/java/com/notmusic/app/NativeBridge.java)):**
   - Jembatan C-ABI non-blocking. Menyalurkan perintah sentuhan layar/Bluetooth dari Java ke Rust dalam waktu $<0{,}01\text{ ms}$, mencegah ANR (*Application Not Responding*).
3. **Rust JNI Engine ([`NotMusic/src/media.rs`](file:///c:/Users/Elang/Documents/hiress%20projek/NotMusic/src/media.rs)):**
   - Menangkap panggilan JNI Java dan menyalurkannya ke event loop `egui`. Memperbarui metadata lagu (judul, artis, album, durasi, cover art URL) kembali ke Java via `with_jni_env` saat lagu berganti.
4. **Optimasi Baterai & Layar Mati ([`NotMusic/src/ui/mod.rs`](file:///c:/Users/Elang/Documents/hiress%20projek/NotMusic/src/ui/mod.rs)):**
   - Mengintegrasikan deteksi fokus Android: saat layar smartphone mati atau aplikasi berada di latar belakang, interval evaluasi render loop `egui` diturunkan drastis dari 16 ms (60 FPS) ke mode deep idle (1.000 ms saat lagu berputar dan 4.000 ms saat jeda), menghasilkan konsumsi daya GPU mendekati nol.
5. **Texture Budget Adaptif ([`NotMusic/src/images.rs`](file:///c:/Users/Elang/Documents/hiress%20projek/NotMusic/src/images.rs)):**
   - Batas memori VRAM texture cover di Android dibatasi pada 32 MB (dibandingkan 64 MB pada desktop), dengan LRU eviction otomatis dan konkurensi unduhan dibatasi maksimal 3 worker untuk mencegah lonjakan RAM pada perangkat entry-level.

---

## 3. Ground Truth Priority Hierarchy (Aturan bagi AI Lain)

Ketika AI lain di masa depan membaca proyek ini untuk melakukan refactoring, debugging, atau penambahan fitur, **Hierarki Kebenaran** berikut berlaku secara mutlak:

1. **Current Application Source Code:**
   Implementasi Rust aktual di [`NotMusic/src/`](file:///c:/Users/Elang/Documents/hiress%20projek/NotMusic/src/) dan Java di [`android/app/src/main/java/`](file:///c:/Users/Elang/Documents/hiress%20projek/android/app/src/main/java/).
2. **Configuration & Build Pipeline Files:**
   [`NotMusic/Cargo.toml`](file:///c:/Users/Elang/Documents/hiress%20projek/NotMusic/Cargo.toml), [`android/app/src/main/AndroidManifest.xml`](file:///c:/Users/Elang/Documents/hiress%20projek/android/app/src/main/AndroidManifest.xml), dan skrip build.
3. **Automated Unit & Integration Tests:**
   Suite 158 automated tests (`cargo test --lib`).
4. **Dokumentasi Teknis Ini & Suite `documentation/`:**
   Referensi arsitektur dan spesifikasi produk.
5. **Komentar Kode Lama & Changelog:**
   Inline comments dan catatan historis.

---

## 4. Matriks Protokol Verifikasi Perangkat Fisik Android

Meskipun berkas APK rilis [`notMusic-release.apk`](file:///c:/Users/Elang/Documents/hiress%20projek/notMusic-release.apk) (27.4 MB) telah terkompilasi sukses dengan DEX yang tervalidasi penuh (`dexdump`), status kesiapan produksi untuk background audio tetap ditandai **`[NEEDS VERIFICATION]`** hingga diuji pada perangkat Android fisik nyata sesuai protokol berikut:

| No | Skenario Pengujian | Hasil yang Diharapkan | Status Saat Ini |
| :---: | :--- | :--- | :---: |
| 1 | Screen-off playback 30-60 menit | Audio terus berputar tanpa henti saat layar mati | ⏳ Menunggu Uji Fisik |
| 2 | Tekan tombol Home & buka game/kamera | Audio tidak tersendat; proses tidak di-kill oleh LMK | ⏳ Menunggu Uji Fisik |
| 3 | Kontrol Next/Prev pada Layar Kunci | Metadata lagu berganti seketika pada lockscreen | ⏳ Menunggu Uji Fisik |
| 4 | Kontrol Play/Pause pada Panel Notifikasi | Audio terhenti dan lanjut instan; ikon sinkron | ⏳ Menunggu Uji Fisik |
| 5 | Kontrol tombol headset Bluetooth TWS | Perintah AVRCP dieksekusi benar oleh Rust engine | ⏳ Menunggu Uji Fisik |
| 6 | Cabut earphone kabel / matikan Bluetooth | Musik seketika auto-pause (`Becoming Noisy`) | ⏳ Menunggu Uji Fisik |
| 7 | Panggilan telepon masuk saat musik berputar | Musik jeda saat nada dering masuk, resume setelahnya | ⏳ Menunggu Uji Fisik |
| 8 | Mode pesawat & skip cepat berulang kali | Generation guard membatalkan unduhan lama tanpa crash | ⏳ Menunggu Uji Fisik |
| 9 | Geser tutup notifikasi / tekan Stop | Service berhenti bersih (`stopSelf`), notifikasi hilang | ⏳ Menunggu Uji Fisik |
| 10 | Verifikasi ketiadaan audio ganda | Output audio 100% murni didekode oleh Rust CPAL | ⏳ Menunggu Uji Fisik |

---

## 5. Ringkasan Status Proyek & File Map

| Komponen Sistem | Status | Modul Utama | Dokumen Detail |
| :--- | :---: | :--- | :--- |
| **YouTube Music Streaming** | `[IMPLEMENTED]` | `src/innertube.rs`, `src/webmusic.rs` | [`01_PRD.md`](file:///c:/Users/Elang/Documents/hiress%20projek/documentation/01_PRD.md) |
| **Hi-Res & Dolby Atmos** | `[IMPLEMENTED]` | `src/hires.rs`, `filmcraft-ac3` | [`06_BUSINESS_LOGIC.md`](file:///c:/Users/Elang/Documents/hiress%20projek/documentation/06_BUSINESS_LOGIC.md) |
| **Karaoke Lyrics Engine** | `[IMPLEMENTED]` | `src/lyrics.rs`, `src/ui/karaoke.rs` | [`01_PRD.md`](file:///c:/Users/Elang/Documents/hiress%20projek/documentation/01_PRD.md) |
| **Android Foreground Service** | `[IMPLEMENTED]` | `MediaPlaybackService.java` | [`03_SYSTEM_ARCHITECTURE.md`](file:///c:/Users/Elang/Documents/hiress%20projek/documentation/03_SYSTEM_ARCHITECTURE.md) |
| **Android JNI Bridge** | `[IMPLEMENTED]` | `NativeBridge.java`, `src/media.rs` | [`03_SYSTEM_ARCHITECTURE.md`](file:///c:/Users/Elang/Documents/hiress%20projek/documentation/03_SYSTEM_ARCHITECTURE.md) |
| **QuickJS Challenge Solver** | `[IMPLEMENTED]` | `src/jsc.rs`, `rquickjs` | [`02_SRS.md`](file:///c:/Users/Elang/Documents/hiress%20projek/documentation/02_SRS.md) |
| **Jam Collaborative Room** | `[IMPLEMENTED]` | `src/jam.rs`, `server/` | [`02_SRS.md`](file:///c:/Users/Elang/Documents/hiress%20projek/documentation/02_SRS.md) |
| **Spotify Migration Wizard** | `[IMPLEMENTED]` | `src/transfer/mod.rs` | [`06_BUSINESS_LOGIC.md`](file:///c:/Users/Elang/Documents/hiress%20projek/documentation/06_BUSINESS_LOGIC.md) |
| **Automated Unit Tests** | `[IMPLEMENTED]` | 158 test passing (`cargo test --lib`)| [`08_TESTING_AND_QA.md`](file:///c:/Users/Elang/Documents/hiress%20projek/documentation/08_TESTING_AND_QA.md) |
| **Hardware Physical Device QA**| `[NEEDS VERIFICATION]` | Protokol 10 skenario manual | [`08_TESTING_AND_QA.md`](file:///c:/Users/Elang/Documents/hiress%20projek/documentation/08_TESTING_AND_QA.md) |

---
*Dokumentasi ini dibuat dan divalidasi langsung terhadap codebase aktual pada 15 November 2026 sebagai Single Source of Truth definitif.*
