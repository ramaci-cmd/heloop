# notMusic — Android Background Playback Architecture Document
**Fase 1: Build Pipeline Audit & Packaging Architecture Design**

---

## 1. Executive Summary & Objective

Tujuan dari dokumen arsitektur ini adalah merancang solusi definitif untuk mengaktifkan **Android Background Audio Playback** pada aplikasi notMusic menggunakan **Arsitektur B (Custom Android MediaPlaybackService + Bidirectional Rust JNI Bridge)**.

### Prinsip Utama & Batasan Non-Negotiable:
1. **Rust Otoritas Tunggal Audio:** Engine audio yang ada (`rodio`, `cpal`, `symphonia`, sliding-window buffer, streaming downloader, dan generation guard) **100% tetap berada di Rust**. Tidak boleh ada audio pipeline kedua (seperti ExoPlayer atau MediaPlayer Android).
2. **NativeActivity Dipertahankan:** UI grafis tetap dijalankan melalui `android.app.NativeActivity` (`eframe`/`egui`). Tidak ada migrasi atau perombakan UI Rust ke Java/Kotlin.
3. **Java/Kotlin Service Mengelola Lifecycle OS:** Komponen Android Service bertanggung jawab atas Foreground Service lifecycle, MediaSession token, integrasi notification shade, lock screen controls, dan penanganan interupsi hardware (Bluetooth / Audio Focus).
4. **JNI Bridge Non-Blocking:** Komunikasi antara Android dan Rust dilakukan secara asinkron tanpa memblokir Android Main Looper maupun dedicated audio thread Rust.

---

## 2. Audit Mendalam Build Pipeline & Lingkungan Eksisting

Audit statis dan dinamis terhadap pipeline build notMusic saat ini menghasilkan temuan-temuan konkret sebagai berikut:

### A. Konfigurasi `Cargo.toml` & Crate Type
- `NotMusic/Cargo.toml` mendeklarasikan:
  ```toml
  [lib]
  crate-type = ["cdylib", "rlib"]
  ```
  Ini menghasilkan file library ELF shared object: `target/aarch64-linux-android/release/libnotmusic.so` (ukuran ~26 MB).
- Pada target Android:
  ```toml
  [target.'cfg(target_os = "android")'.dependencies]
  eframe = { version = "0.37", features = ["android-native-activity", ...] }
  winit = { version = "0.30.13", features = ["android-native-activity"] }
  ```
- **Temuan Kritis:** Dependensi Rust saat ini belum menyertakan crate `jni` (misalnya `jni = "0.21"`). Crate ini harus ditambahkan agar Rust dapat berinteraksi dengan JavaVM, JNIEnv, dan memanggil/menerima sinyal dari Java.

### B. Audit `cargo-apk 0.10.0` & `ndk-build 0.10.0`
Pemeriksaan langsung pada source code crate `cargo-apk` dan `ndk-build` di registry lokal (`C:\Users\Elang\.cargo\registry\src\index.crates.io-*\cargo-apk-0.10.0\` dan `ndk-build-0.10.0\`) mengungkap batasan arsitektural yang fundamental:
1. **Skema AndroidManifest Kaku:** Di `ndk-build-0.10.0/src/manifest.rs`, struct `Application` didefinisikan sebagai:
   ```rust
   pub struct Application {
       pub debuggable: Option<bool>,
       pub theme: Option<String>,
       pub has_code: bool,
       pub icon: Option<String>,
       pub label: String,
       pub extract_native_libs: Option<bool>,
       pub uses_cleartext_traffic: Option<bool>,
       pub meta_data: Vec<MetaData>,
       pub activity: Activity, // HANYA SATU ACTIVITY, TANPA SERVICE
   }
   ```
   `ndk-build` **tidak memiliki representasi untuk `<service>`, `<receiver>`, atau `<provider>`**. Jika `[[package.metadata.android.application.service]]` ditambahkan ke `Cargo.toml`, build akan gagal karena *unknown field deserialization error*.
2. **Hardcoded `android:hasCode="false"`:** Secara default, `cargo-apk` menyetel `has_code = false` karena didesain murni untuk aplikasi C/Rust tanpa virtual machine (DEX).
3. **Nol Integrasi Java/Kotlin & DEX:** `cargo-apk` hanya memanggil `aapt package` untuk mengemas manifest dan asset, lalu menambahkan `libnotmusic.so` via `aapt add`. `cargo-apk` tidak pernah memanggil `javac`, `kotlinc`, maupun `d8.bat`.
4. **Nol Resolusi Dependensi AAR/Maven:** `cargo-apk` tidak memiliki dependency manager untuk mengunduh atau mengekstrak pustaka AndroidX (seperti `androidx.media3:media3-session`).
5. **Inspeksi APK Eksisting (`notMusic.apk`):**
   Pemeriksaan isi ZIP `notMusic.apk` saat ini mengonfirmasi:
   ```
   AndroidManifest.xml
   lib/arm64-v8a/libnotmusic.so
   META-INF/...
   ```
   **Sama sekali tidak ada file `classes.dex`**.

---

## 3. Evaluasi Pilihan Arsitektur Packaging (Packaging Alternatives)

Untuk menyertakan Java/Kotlin Service dan JNI Bridge bersama `libnotmusic.so`, dievaluasi dua rute implementasi:

```mermaid
flowchart TD
    subgraph OptionA ["Opsi A: Gradle Android Wrapper (Disarankan)"]
        A1["Rust Cargo: Build libnotmusic.so"] --> A2["Salin ke android/app/src/main/jniLibs/arm64-v8a/"]
        A3["Java/Kotlin: MediaPlaybackService.java"] --> A4["Gradle 9.3.1 + AGP 9.1.1"]
        A2 --> A4
        A5["AndroidManifest.xml (NativeActivity + Service)"] --> A4
        A6["AndroidX Media3 / Platform MediaSession"] --> A4
        A4 --> A7["notMusic.apk Lengkap (DEX + SO + Resources)"]
    end

    subgraph OptionB ["Opsi B: Standalone SDK CLI Pipeline (Zero-Gradle)"]
        B1["Rust Cargo: Build libnotmusic.so"] --> B5["aapt2 link / zip add"]
        B2["javac + android.jar: Kompilasi Service"] --> B3["d8.bat: Hasilkan classes.dex"]
        B3 --> B5
        B4["AndroidManifest.xml Kustom"] --> B5
        B5 --> B6["zipalign + apksigner"]
        B6 --> B7["notMusic.apk CLI"]
    end
```

### Tabel Komparasi Pilihan Packaging:

| Kriteria Evaluasi | Opsi A: Gradle Android Wrapper | Opsi B: Standalone SDK CLI Pipeline |
|---|---|---|
| **Dukungan Media3 / AndroidX** | **Penuh & Otomatis** (dikelola via Maven/Gradle) | **Sangat Sulit** (harus unzip puluhan AAR & satukan classpath manual) |
| **Kepatuhan Android Modern (API 33/34)** | Standar resmi Google, manifest merger otomatis | Rentan kesalahan konfigurasi manifest manual |
| **Ketersediaan Toolchain di Mesin** | Gradle 9.3.1 & AGP 9.1.1 sudah ter-cache di `.gradle` | `javac`, `d8`, `aapt2`, `apksigner` tersedia di SDK |
| **Preservasi NativeActivity** | **100% Terjaga** (NativeActivity dideklarasikan di manifest) | **100% Terjaga** |
| **Maintenance & Portabilitas** | Sangat tinggi, kompatibel dengan Android Studio | Rentan jika ada update Android SDK build-tools |

### Keputusan Arsitektur Packaging:
Dipilih **Opsi A (Gradle Android Wrapper)** sebagai arsitektur packaging utama, dengan skenario dependensi:
- **Opsi A1 (Media3 MediaSessionService):** Menggunakan `androidx.media3:media3-session` jika sinkronisasi repository Gradle online berjalan lancar.
- **Opsi A2 (Platform Framework MediaSessionService):** Menggunakan native Android SDK `android.media.session.MediaSession` dan `android.app.Notification.MediaStyle` (sudah ada di dalam `android.jar`) yang dibungkus oleh Gradle tanpa dependensi eksternal yang membengkak.

Struktur direktori yang disiapkan:
```
c:\Users\Elang\Documents\hiress projek\
├── NotMusic/                     # Repositori Rust asli (tetap utuh)
│   ├── Cargo.toml                # Ditambahkan jni crate
│   ├── src/
│   │   ├── lib.rs                # NativeActivity & android_main
│   │   ├── media.rs              # Implementasi JNI Media bridge
│   │   └── ...
└── android/                      # Wrapper Gradle Android Project
    ├── build.gradle              # Root build script
    ├── settings.gradle           # Project settings
    └── app/
        ├── build.gradle          # App build script, SDK 33/34, signing
        └── src/main/
            ├── AndroidManifest.xml # NativeActivity + MediaPlaybackService
            ├── java/com/notmusic/app/
            │   ├── MediaPlaybackService.java
            │   └── MediaReceiver.java
            ├── jniLibs/arm64-v8a/
            │   └── libnotmusic.so (disalin dari build target Rust)
            └── res/              # Icon notifikasi & resources
```

---

## 4. Desain Komponen: MediaPlaybackService & Android Lifecycle

```mermaid
sequenceDiagram
    autonumber
    participant OS as Android OS / Notification Shade
    participant Svc as MediaPlaybackService (Java)
    participant JNI as Rust JNI Bridge (media.rs)
    participant Core as Rust Playback Engine (responses.rs)
    participant Audio as Rodio Audio Thread (audio.rs)

    Note over Svc: Service dimulai saat lagu pertama diputar
    Svc->>Svc: startForeground(ID, Notification)
    Note over Svc: foregroundServiceType="mediaPlayback"

    rect rgb(230, 245, 255)
    Note over OS,Core: Alur Kontrol dari OS ke Rust (Android -> Rust)
    OS->>Svc: User tekan [Pause] di Lock Screen / Notifikasi
    Svc->>JNI: nativeOnMediaCommand(CMD_PAUSE)
    JNI->>Core: ch.media_rx.send(MediaControlEvent::Pause) + wake()
    Core->>Audio: audio.send(AudioCmd::Pause)
    Audio-->>Core: State: Paused
    end

    rect rgb(240, 255, 240)
    Note over Core,OS: Alur Sinkronisasi State dari Rust ke OS (Rust -> Android)
    Core->>JNI: media.set_playing(false)
    JNI->>Svc: onPlaybackStateChanged(STATE_PAUSED, position)
    Svc->>OS: MediaSession.setPlaybackState(...)
    Svc->>OS: NotificationManager.notify(...) [Update UI tombol Play]
    end
```

### A. Lifecycle & Foreground Service Isolation
1. **Mencegah Eksekusi Terhenti di Background:**
   Saat layar mati atau pengguna membuka aplikasi berat lain (Instagram/Game), Android `ActivityManager` akan memanggil `onStop()` pada `NativeActivity`. Tanpa Foreground Service, proses notMusic akan masuk ke prioritas *Cached / Background Low Priority* dan di-kill oleh *Low Memory Killer (LMK)* dalam hitungan detik hingga menit.
2. **Elevasi Prioritas Proses:**
   Dengan memanggil `startForeground(NOTIFICATION_ID, notification)` bertipe `mediaPlayback`, proses notMusic mendapatkan level prioritas `FOREGROUND_SERVICE` (OOM score 200–300), setara dengan aplikasi aktif di latar depan, sehingga thread audio CPAL/Rodio dijamin terus menerima siklus CPU.
3. **Pembersihan Bersih (Clean Teardown):**
   Saat pemutaran dihentikan secara permanen (`Stop`) atau aplikasi ditutup penuh oleh pengguna:
   - Service memanggil `stopForeground(STOP_FOREGROUND_REMOVE)`.
   - `MediaSession` di-release.
   - Service memanggil `stopSelf()`, melepaskan wake lock dan status foreground agar tidak ada notifikasi yang macet (*stuck notification*).

---

## 5. Spesifikasi JNI Bridge Bidirectional

### A. Android ke Rust (`nativeOnMediaCommand`)
Java memanggil method native berikut saat menerima input dari MediaSession, notifikasi, atau Bluetooth:
```java
package com.notmusic.app;

public class NativeBridge {
    public static native void onMediaCommand(int commandId);
    public static native void onSeekTo(long positionMs);
    public static native void onSetVolume(float volume);
}
```

Mapping Konstanta Perintah:
| Command ID | Java Constant | Rust Event | Tindakan Audio Rust |
|---|---|---|---|
| `1` | `CMD_PLAY` | `MediaControlEvent::Play` | `audio.send(AudioCmd::Resume)` |
| `2` | `CMD_PAUSE` | `MediaControlEvent::Pause` | `audio.send(AudioCmd::Pause)` |
| `3` | `CMD_TOGGLE` | `MediaControlEvent::Toggle` | Toggle playback state |
| `4` | `CMD_NEXT` | `MediaControlEvent::Next` | Ganti ke lagu berikutnya |
| `5` | `CMD_PREV` | `MediaControlEvent::Previous` | Kembali ke lagu sebelumnya |
| `6` | `CMD_STOP` | `MediaControlEvent::Stop` | Hentikan pemutaran & reset state |

Pada sisi Rust (`src/media.rs`):
Fungsi eksternal JNI menerima command ID, memetakannya ke `MediaControlEvent`, lalu memasukkannya ke channel pengontrol yang sudah ada (`self.ch.media_rx.send(ev)`) dan memicu `wake()`. Karena hanya memasukkan pesan ke ring buffer lock-free, operasi ini membutuhkan waktu $<0{,}01\text{ ms}$ dan aman dipanggil dari thread mana pun.

### B. Rust ke Android (`media.rs` -> Java Service)
Saat Rust mengganti track atau mengubah state, `media.rs` memanggil Java static method melalui pointer `JavaVM` yang disimpan saat inisialisasi:
```rust
pub fn set_track(&mut self, title: &str, artist: &str, album: Option<&str>, cover: Option<&str>, secs: Option<u32>) {
    // Panggil Java: MediaPlaybackService.updateMetadata(title, artist, album, cover, durationMs)
}

pub fn set_playing(&mut self, playing: bool) {
    // Panggil Java: MediaPlaybackService.updatePlaybackState(playing, currentPosMs)
}
```

---

## 6. Identifikasi Risiko & Mitigasi Teknis

| No | Risiko Teknis | Dampak | Strategi Mitigasi |
|:---:|:---|:---|:---|
| **R-01** | **Target SDK 34 Foreground Permissions** | Service langsung crash saat `startForeground` dipanggil jika permission `FOREGROUND_SERVICE_MEDIA_PLAYBACK` tidak lengkap atau target SDK dinaikkan tanpa service type yang cocok. | Tambahkan deklarasi eksplisit `android:foregroundServiceType="mediaPlayback"` dan izin `android.permission.FOREGROUND_SERVICE_MEDIA_PLAYBACK` serta runtime permission `POST_NOTIFICATIONS` untuk Android 13+. |
| **R-02** | **Interupsi Audio Focus (Panggilan Masuk / Notifikasi)** | Suara musik tabrakan dengan nada dering atau panduan suara GPS. | Daftarkan `AudioManager.OnAudioFocusChangeListener` di Java Service. Saat `AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK` -> kecilkan volume via JNI; saat `AUDIOFOCUS_LOSS` -> panggil `onMediaCommand(CMD_PAUSE)`. |
| **R-03** | **Headset Disconnect (Becoming Noisy)** | Suara musik tiba-tiba keluar keras melalui speaker ponsel saat earphone dicabut di tempat umum. | Daftarkan broadcast receiver untuk intent `android.media.AUDIO_BECOMING_NOISY` yang secara otomatis mengirimkan perintah `CMD_PAUSE` ke Rust. |
| **R-04** | **Reentrancy & Deadlock pada JNI Callbacks** | JNI memanggil Rust, lalu Rust memanggil JNI kembali di thread yang sama, menyebabkan deadlock atau thread starvation. | JNI callback dari Java hanya mem-push ke `crossbeam_channel` (asinkron), tidak memanggil audio engine secara sinkron. Callback dari Rust ke Java hanya memposting update UI metadata tanpa menunggu respon balik. |
| **R-05** | **Aggressive OEM Battery Optimization (Xiaomi / Samsung)** | OEM mematikan proses setelah 15–30 menit layar mati meskipun ada foreground service. | Sertakan `WAKE_LOCK` parsial (`PowerManager.PARTIAL_WAKE_LOCK`) selama status pemutaran `PLAYING`, dan lepaskan segera saat `PAUSED` atau `STOPPED`. |

---

## 7. Rencana Kerja Bertahap (Next Steps)

- **Fase 1 (Selesai):** Audit pipeline build, analisis `cargo-apk`, penetapan arsitektur wrapper Gradle, dan penerbitan dokumen ini.
- **Fase 2:** Pembuatan wrapper project `android/`, konfigurasi Gradle, penulisan `MediaPlaybackService.java` & `AndroidManifest.xml`.
- **Fase 3:** Implementasi JNI Bridge di Rust (`src/media.rs`) dan integrasi crate `jni`.
- **Fase 4:** Integrasi MediaSession, audio focus, becoming noisy receiver, dan pengujian sinkronisasi UI notification shade.
- **Fase 5:** Kompilasi penuh APK, suite pengujian integrasi Rust, dan validasi skenario pada perangkat Android fisik.
