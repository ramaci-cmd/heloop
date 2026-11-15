# notMusic — Comprehensive Performance Audit Report

## Executive Summary

Audit performa mendalam telah dilakukan terhadap source code aktual **notMusic** (native Rust music player menggunakan `egui`, `eframe`, `rodio`, `cpal`, `symphonia`). Fokus utama audit ini adalah mengidentifikasi bottleneck CPU, GPU, RAM, baterai, dan stabilitas frame rate pada platform Android (dari entry-level RAM 3–4GB hingga flagship RAM 12GB+), tanpa mengorbankan kualitas decoding audio dan stabilitas playback.

---

## 1. Bottleneck GPU & Rendering

### [B-01] Evaluasi Simplex Noise Unconditionally pada Shader Kawarp
- **Lokasi:** `src/shader.rs` (`FRAGMENT` di GLSL dan `WGSL` di WGPU)
- **Kondisi Awal:**
  Shader latar belakang album art menjalankan 4 octaves 2D simplex noise (`snoise`) dan kalkulasi domain warping pada *setiap fragment (pixel)* layar penuh (1080×2400 hingga 1440×3200) bahkan saat `u_intensity` bernilai `0.0` (kondisi cover statis atau mode hemat daya).
- **Dampak Performa:**
  Konsumsi ALU GPU sangat tinggi pada GPU mobile kelas bawah/menengah (Mali-G52/G57, Adreno 506/610), menyebabkan peningkatan suhu GPU, thermal throttling, dan pemborosan baterai saat layar menyala.
- **Tingkat Prioritas:** **P0 (Kritis)**
- **Mitigasi Terverifikasi:**
  Menambahkan branch guard berbasis uniform: `if (u_intensity > 0.001) { ... }` pada GLSL dan WGSL. Karena uniform bernilai seragam untuk seluruh fragment per frame, GPU mobile dapat melewati seluruh 4 kalkulasi `snoise` tanpa branch divergence penalty.

---

### [B-02] Eksekusi Double-Pass Shader pada Halaman Now Playing
- **Lokasi:** `src/ui/shell.rs` (`background()`) & `src/ui/nowplaying.rs`
- **Kondisi Awal:**
  Saat panel Now Playing terbuka (`np >= 1.0` atau transisi geser), `shell.rs` mengeksekusi shader pass penuh/strip bawah, dan kemudian `nowplaying.rs` memanggil `bg.paint()` kembali untuk menggambar background Now Playing. Terjadi overdraw dua pass shader berat pada frame yang sama.
- **Dampak Performa:**
  Beban GPU meningkat 2× lipat saat membuka Now Playing dan memicu frame drops pada perangkat entry-level.
- **Tingkat Prioritas:** **P1 (Tinggi)**
- **Mitigasi Terverifikasi:**
  - `shell.rs`: Menonaktifkan eksekusi shader pass jika `only.is_some()` (area bar tertutup oleh Now Playing) atau jika profil performa adalah `Low` (Battery Saver) atau shader dimatikan.
  - `nowplaying.rs`: Mengganti pemanggilan shader dengan flat solid color / clean accent gradient saat profil performa berada pada `Low` atau `anim_bg` nonaktif.

---

### [B-03] Background & Screen-Off Repaint Thrashing pada Android
- **Lokasi:** `src/ui/mod.rs` (`fn logic()`)
- **Kondisi Awal:**
  Pengecekan `self.window_hidden` hanya mengevaluasi `i.viewport().minimized == Some(true)` dan tray desktop. Pada Android (`NativeActivity`), sistem operasi tidak pernah melaporkan status `minimized == true`. Akibatnya, saat layar HP mati atau aplikasi masuk ke background, `window_hidden` tetap `false` dan aplikasi terus meminta repaint pada interval 16ms/33ms/66ms.
- **Dampak Performa:**
  GPU dan CPU terus aktif merender UI di background saat pengguna mendengarkan musik dengan layar terkunci, menguras baterai dan memanaskan perangkat di dalam saku.
- **Tingkat Prioritas:** **P0 (Kritis)**
- **Mitigasi Terverifikasi:**
  Mengintegrasikan deteksi fokus Android: `let android_background = cfg!(target_os = "android") && ctx.input(|i| !i.focused);`. Saat `android_background` atau `window_hidden` aktif, interval repaint diturunkan ke deep idle (1.000ms saat playback untuk update kontrol media, dan 4.000ms saat pause).

---

## 2. Bottleneck RAM & Texture Management

### [B-04] Texture Cache Budget Terlalu Besar untuk Mobile RAM
- **Lokasi:** `src/images.rs` (`TEXTURE_BUDGET`)
- **Kondisi Awal:**
  Konstanta `TEXTURE_BUDGET` ditetapkan hardcoded sebesar `96 * 1024 * 1024` (96 MB) GPU memory tanpa membedakan lingkungan desktop dan mobile Android.
- **Dampak Performa:**
  Pada perangkat Android dengan RAM 3GB–4GB (di mana GPU VRAM berbagi alokasi memori fisik dengan sistem), cache 96 MB meningkatkan risiko Android Low Memory Killer (LMK) membunuh proses aplikasi secara mendadak saat multitasking.
- **Tingkat Prioritas:** **P1 (Tinggi)**
- **Mitigasi Terverifikasi:**
  Membuat `TEXTURE_BUDGET` adaptif platform: `32 MB` pada `target_os = "android"` dan `64 MB` pada desktop. Eviction LRU otomatis memangkas texture tertua ketika melebihi batas.

---

### [B-05] Unbounded In-Memory Byte Cache & Uncontrolled Concurrent Image Decoding
- **Lokasi:** `src/images.rs` (`HttpImages::load()`)
- **Kondisi Awal:**
  `HttpImages.cache` (`HashMap<String, Entry>`) menyimpan raw byte gambar tanpa batas kapasitas. Setiap request gambar juga langsung men-spawn async task baru ke thread pool tanpa batas konkurensi (semaphore).
- **Dampak Performa:**
  Saat scrolling cepat pada playlist panjang (100–500 lagu), puluhan hingga ratusan task download dan disk I/O berjalan bersamaan, menyebabkan memory spike instan dan stuttering pada UI thread.
- **Tingkat Prioritas:** **P1 (Tinggi)**
- **Mitigasi Terverifikasi:**
  - Membatasi entri byte di RAM (`MEMORY_ENTRIES_MAX = 96`) dengan mekanisme purge LRU.
  - Membatasi konkurensi download/decode menggunakan `tokio::sync::Semaphore` (3 permit di Android, 5 di desktop).

---

### [B-06] Alokasi Resolusi Artwork Berlebih pada Backdrop
- **Lokasi:** `src/ui/widgets.rs` (`paint_cover_fill()`)
- **Kondisi Awal:**
  Backdrop cover full-bleed meminta resolusi hingga `1200px` (`1200×1200×4 = 5.76 MB` uncompressed RGBA) meskipun backdrop tersebut di-blur atau di-tint gelap di belakang teks.
- **Dampak Performa:**
  Memboroskan VRAM dan bandwidth transfer GPU pada layar ponsel.
- **Tingkat Prioritas:** **P2 (Sedang)**
- **Mitigasi Terverifikasi:**
  Membatasi `paint_cover_fill` maksimal `720px` pada Android (`720×720×4 = 2.07 MB`, hemat ~64% VRAM per backdrop), sementara artwork Now Playing tetap mempertahankan kualitas tajam.

---

## 3. Bottleneck CPU & Background Work

### [B-07] Debounce Search Suggestion Terlalu Agresif (60ms)
- **Lokasi:** `src/ui/shell.rs` (`search_field()`)
- **Kondisi Awal:**
  Debounce input query suggestions hanya berdurasi `0.06s` (60ms). Mengetik kata biasa memicu request network ke YouTube Music API hampir di setiap 2–3 karakter.
- **Dampak Performa:**
  Beban CPU dan network berlebih, serta kemungkinan penumpukan request HTTP yang tidak lagi relevan.
- **Tingkat Prioritas:** **P2 (Sedang)**
- **Mitigasi Terverifikasi:**
  Menaikkan typing debounce ke `0.25s` (250ms). Jika hasil sudah ada di cache lokal, hasil ditampilkan instan (0.0s delay).

---

### [B-08] In-Flight Suggestion & Search Outdated Response Overwrite
- **Lokasi:** `src/ui/shell.rs` & `src/ui/responses.rs`
- **Kondisi Awal:**
  `suggest_round` hanya bertambah saat riwayat pencarian dihapus atau akun berganti, bukan saat user mengetik karakter baru. Jika request lama selesai lebih lambat daripada request baru, response lama dapat menimpa suggestions aktif.
- **Dampak Performa:**
  Alokasi string dan parsing JSON yang sia-sia di UI thread, serta ketidaksesuaian visual hasil pencarian.
- **Tingkat Prioritas:** **P2 (Sedang)**
- **Mitigasi Terverifikasi:**
  - Menambahkan `app.suggest_round = app.suggest_round.wrapping_add(1)` saat `edit.changed()`.
  - Memvalidasi relevansi `Resp::Search` terhadap query halaman aktif sebelum memproses payload pencarian.

---

## 4. Ringkasan Prioritas Audit

| ID | Komponen | Masalah | Tingkat | Status |
|---|---|---|---|---|
| B-01 | `src/shader.rs` | Evaluasi 4 octaves simplex noise saat intensity 0.0 | P0 | **TERATASI (Patch 1)** |
| B-03 | `src/ui/mod.rs` | Android background/screen-off repaint loop | P0 | **TERATASI (Patch 1)** |
| B-02 | `src/ui/nowplaying.rs` | Double-pass shader overdraw di Now Playing | P1 | **TERATASI (Patch 1)** |
| B-04 | `src/images.rs` | Texture budget 96MB berisiko LMK di Android | P1 | **TERATASI (Patch 2)** |
| B-05 | `src/images.rs` | Unbounded image byte cache & burst download spikes | P1 | **TERATASI (Patch 2)** |
| B-06 | `src/ui/widgets.rs` | Oversized backdrop texture (1200px) di Android | P2 | **TERATASI (Patch 2)** |
| B-07 | `src/ui/shell.rs` | Debounce 60ms terlalu rapat saat mengetik | P2 | **TERATASI (Patch 3)** |
| B-08 | `src/ui/responses.rs` | Stale response overwrite pada Search/Suggest | P2 | **TERATASI (Patch 3)** |
