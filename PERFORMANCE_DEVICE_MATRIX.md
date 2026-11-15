# notMusic — Performance Device Matrix

Dokumen ini mendefinisikan pemetaan target perangkat keras Android terhadap konfigurasi Smart Performance System pada notMusic, perilaku runtime, serta dukungan fitur.

---

## 1. Klasifikasi Kategori Perangkat

### Kategori A: Entry-Level (Low-End)
- **Karakteristik Spesifikasi:**
  - **RAM:** 3 GB – 4 GB (LPDDR4X)
  - **Chipset:** MediaTek Helio G35/G85, Unisoc T606/T616, Qualcomm Snapdragon 400/662/680
  - **GPU:** Mali-G52 MP2, Mali-G57 MC1, Adreno 506 / 610
  - **OS:** Android 10 – 13 (Go Edition / Standard)
- **Profil Rekomendasi:** **Battery Saver (`Low`)** atau **Adaptive** (otomatis memilih `Low`)
- **Konfigurasi Runtime:**
  - **Framerate Target:** 10–15 FPS (hanya saat Now Playing terbuka dan memutar audio)
  - **Background Shader:** **Disabled** (flat solid theme + accent gradient)
  - **Texture Cache Budget:** 32 MB
  - **Image Backdrop Clamping:** 720px
  - **Image Decode Concurrency:** 3 task
  - **Motion Sprites (Apple Motion Video):** **Disabled** (fallback cover statis)
  - **Status Performa:** Responsif, bebas stuttering scroll, konsumsi RAM < 120 MB.

---

### Kategori B: Mid-Range
- **Karakteristik Spesifikasi:**
  - **RAM:** 6 GB – 8 GB (LPDDR4X / LPDDR5)
  - **Chipset:** Qualcomm Snapdragon 778G / 7s Gen 2 / 7+ Gen 2, MediaTek Dimensity 7050 / 8100 / 8200
  - **GPU:** Adreno 642L / 710, Mali-G68 / Mali-G610
  - **OS:** Android 12 – 15
- **Profil Rekomendasi:** **Balanced (`Medium`)** atau **Adaptive** (default)
- **Konfigurasi Runtime:**
  - **Framerate Target:** ~30 FPS pada Now Playing dan equalizer visualizer, 66ms pada browse pages
  - **Background Shader:** **Enabled** (simplex noise aktif, intensity normal)
  - **Audio-Reactive Pulse:** Opsional / default mati untuk menghemat daya
  - **Texture Cache Budget:** 32 MB (Android)
  - **Image Backdrop Clamping:** 720px
  - **Motion Sprites:** Enabled (maksimal 8 decoder aktif)
  - **Status Performa:** Animasi transisi halus, suhu baterai stabil pada sesi mendengarkan panjang.

---

### Kategori C: Flagship
- **Karakteristik Spesifikasi:**
  - **RAM:** 12 GB – 16 GB+ (LPDDR5X)
  - **Chipset:** Qualcomm Snapdragon 8 Gen 2 / Gen 3 / 8 Elite, MediaTek Dimensity 9200 / 9300 / 9400, Google Tensor G3/G4
  - **GPU:** Adreno 740 / 750 / 830, Immortalis-G720 / G925
  - **OS:** Android 13 – 15
- **Profil Rekomendasi:** **Performance (`High`)** atau **Adaptive**
- **Konfigurasi Runtime:**
  - **Framerate Target:** 60 FPS full fluid
  - **Background Shader:** **Full Enabled** (continuous domain warping)
  - **Audio-Reactive Pulse:** Enabled (latar belakang berdenyut mengikuti spektrum suara dan beat musik)
  - **Texture Cache Budget:** 32 MB (Android) / 64 MB (Desktop)
  - **Image Backdrop Clamping:** 720px–1200px
  - **Motion Sprites:** Full resolution
  - **Status Performa:** Pengalaman visual paling mewah tanpa lag, frame pacing stabil 60 FPS.

---

## 2. Matriks Kompatibilitas Fitur

| Fitur / Komponen | Entry-Level (Saver) | Mid-Range (Balanced) | Flagship (Performance) | Keterangan & Proteksi |
|---|---|---|---|---|
| **Audio Playback (FLAC/ALAC 24-bit/192kHz)** | **AKTIF (100%)** | **AKTIF (100%)** | **AKTIF (100%)** | Berjalan di audio thread terpisah, 0 kompromi |
| **Dolby Atmos Decoding (E-AC-3 JOC)** | **AKTIF** | **AKTIF** | **AKTIF** | Decode via `filmcraft-ac3` ke stereo |
| **Sliding Window Buffer (256 KiB blocks)** | **AKTIF** | **AKTIF** | **AKTIF** | Prioritas playback streaming teratas |
| **Synchronized Lyrics (Karaoke sweep)** | **AKTIF** | **AKTIF** | **AKTIF** | Request repaint per-frame saat sweep lirik |
| **Kawarp Fluid Mesh Background** | Nonaktif | Aktif (~30 FPS) | Aktif (60 FPS + Beat Pulse) | Di-bypass otomatis di profil Saver |
| **Animated Motion Album Art** | Nonaktif | Aktif (Max 8) | Aktif (Max 8) | Di-bypass otomatis di profil Saver |
| **Concurrent Thumbnail Downloads** | 3 Permit | 3 Permit | 3 Permit | Menggunakan `tokio::sync::Semaphore` |
| **Search Suggestions Debounce** | 250ms | 250ms | 250ms | Invalidation round otomatis |
| **Screen-off Battery Conservation** | Deep Idle (1–4s) | Deep Idle (1–4s) | Deep Idle (1–4s) | Repaint berhenti saat HP di kantong |

---

## 3. Perilaku Adaptive Engine pada Kondisi Ekstrem

```
+-------------------------------------------------------------+
|                     ADAPTIVE CONTROLLER                     |
+-------------------------------------------------------------+
                               |
            Frame Time Evaluation (> 48ms / < 20 FPS)
                               |
                +--------------+--------------+
                |                             |
       Jank Count >= 4 (1s)           Jank Count == 0 (6s)
                |                             |
          [ STEP DOWN ]                  [ STEP UP ]
    Performance -> Balanced         BatterySaver -> Balanced
    Balanced -> BatterySaver        Balanced -> Performance
                |                             |
        Reset Stable Clock             Reset Stable Clock
```

- **Thermal Throttling Protection:**
  Saat perangkat mengalami thermal pressure dan GPU/CPU clock diturunkan oleh kernel Android, frame time akan melonjak (>48ms). Adaptive engine mendeteksi lonjakan ini (>=4 jank frames dalam 1 detik) dan langsung menurunkan profil visual ke tingkat bawahnya.
- **Flapping Prevention (Hysteresis):**
  Untuk mencegah pergantian profil yang berulang-ulang (flapping/flicker), pemulihan ke profil yang lebih tinggi membutuhkan kestabilan mutlak tanpa dropped frame selama minimal **6,0 detik berturut-turut**.
- **User Override:**
  Jika pengguna secara manual memilih profil spesifik di **Settings › Performance & Battery**, Adaptive engine secara otomatis di-pause dan pilihan manual dipertahankan sepenuhnya.
