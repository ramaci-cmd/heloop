# notMusic — Android Device Test Report

## Status Ringkasan

| Parameter | Keterangan |
|---|---|
| **Fitur** | Android Background Audio Playback & MediaSession |
| **Arsitektur** | Arsitektur B (Custom MediaPlaybackService + Platform MediaSession + Rust JNI Bridge) |
| **Status Produksi** | **BLOCKED (Menunggu Pengujian Perangkat Fisik)** |
| **Build Artifact** | [`notMusic-release.apk`](file:///c:/Users/Elang/Documents/hiress%20projek/notMusic-release.apk) (27.4 MB) |
| **Pemeriksaan Kompiler & DEX** | ✅ **LULUS PENUH (0 Error)** |
| **Suite Unit Test Rust** | ✅ **158 passed; 0 failed; 25 ignored** |

> **Catatan Integritas Sesuai Ketentuan:**  
> Sesuai instruksi dan aturan *Definition of Done*, keberhasilan kompilasi dan pemeriksaan DEX saja **TIDAK CUKUP** untuk menyatakan Android Background Playback siap rilis. Status fitur ini secara resmi tetap ditandai **BLOCKED** sampai seluruh 10 skenario di bawah ini diuji langsung pada perangkat Android fisik nyata.

---

## 1. Status Verifikasi Perangkat Saat Ini

- **Pemeriksaan ADB Daemon:** `C:\android-sdk\platform-tools\adb.exe devices`
- **Perangkat Terdeteksi saat Audit:** `List of devices attached: (kosong)`
- **Kondisi:** Tidak ada perangkat Android fisik yang sedang terhubung ke komputer via USB debugging.

---

## 2. Protokol & 10 Skenario Pengujian Perangkat Fisik (Wajib Dilakukan)

Pengujian harus dijalankan pada perangkat Android fisik (disarankan menguji minimal pada satu perangkat dengan Android 13/14 seperti Samsung OneUI, Google Pixel, atau Xiaomi MIUI/HyperOS).

| No | Skenario Pengujian | Prosedur | Kriteria Keberhasilan (Pass) | Status Pengujian |
|:---:|:---|:---|:---|:---:|
| **1** | **Screen-Off Playback (30–60 Menit)** | Mulai pemutaran album FLAC/Opus, lalu matikan layar ponsel. Biarkan perangkat diam selama minimal 30 menit. | Audio terus berputar tanpa henti, tidak terlelap atau dimatikan oleh OS. | ⏳ PENDING |
| **2** | **App Minimization & RAM Pressure** | Tekan tombol Home saat lagu berputar, lalu buka aplikasi berat (kamera, game 3D, atau browsing 10+ tab Chrome). | Audio tidak terputus dan proses tidak di-kill oleh Low Memory Killer (LMK). | ⏳ PENDING |
| **3** | **Lock Screen Controls** | Saat layar terkunci, tekan tombol Next / Previous pada widget pemutar media lock screen. | Lagu berganti seketika, metadata judul/artis di lock screen langsung terbarui. | ⏳ PENDING |
| **4** | **Notification Shade Controls** | Tarik notification shade, tekan tombol Pause lalu Play. | Audio terjeda dan berlanjut secara instan; icon tombol berubah sinkron. | ⏳ PENDING |
| **5** | **Bluetooth Headset Integration** | Sambungkan headset Bluetooth (TWS), kendalikan pemutaran via tombol fisik / sentuh headset. | Perintah Play, Pause, Next, Prev dari Bluetooth dieksekusi dengan benar. | ⏳ PENDING |
| **6** | **Audio Becoming Noisy (Cabut Headphone)** | Putar musik melalui earphone/headphone kabel atau Bluetooth, lalu cabut kabel earphone atau matikan Bluetooth. | Audio seketika berhenti (pause otomatis), tidak bocor berputar keras di speaker HP. | ⏳ PENDING |
| **7** | **Audio Focus Interruption (Panggilan Telepon)** | Lakukan panggilan telepon ke perangkat saat musik sedang berputar. | Musik otomatis pause saat nada dering masuk, dan resume setelah panggilan selesai. | ⏳ PENDING |
| **8** | **Network Interruption & Stream Cancellation** | Saat memutar stream, aktifkan Airplane Mode atau putus WiFi, lalu skip beberapa track secara cepat. | Generation guard mencegah crash, worker unduhan lama dibatalkan tanpa ANR. | ⏳ PENDING |
| **9** | **Service Teardown & Clean Exit** | Tekan tombol Stop pada notifikasi atau geser tutup notifikasi saat paused. | Service berhenti bersih (`stopSelf`), wake lock dilepas, tidak ada stuck notification. | ⏳ PENDING |
| **10** | **Zero Duplicate Engine Verification** | Dengarkan kualitas audio dan periksa logcat `notMusic`. | Tidak ada audio ganda, tidak ada gema, output decoding sepenuhnya murni dari Rust CPAL. | ⏳ PENDING |

---

## 3. Panduan Pemasangan & Pengujian Mandiri oleh Pengguna

Untuk menguji langsung pada perangkat fisik Anda:

1. **Pasang APK ke Smartphone:**
   - Sambungkan smartphone Android Anda via kabel USB dengan opsi **USB Debugging** aktif, lalu jalankan:
     ```cmd
     "C:\android-sdk\platform-tools\adb.exe" install -r "c:\Users\Elang\Documents\hiress projek\notMusic-release.apk"
     ```
   - *Atau*, salin file `notMusic-release.apk` ke penyimpanan ponsel Anda dan pasang melalui file manager perangkat.
2. **Jalankan Pemantauan Logcat:**
   ```cmd
   "C:\android-sdk\platform-tools\adb.exe" logcat -s notMusic notMusic:Service notMusic:Bridge
   ```
3. **Catat Hasil Pengujian:**
   Setelah menyelesaikan 10 skenario di atas, catat:
   - Model Perangkat: `...`
   - Versi Android: `...`
   - Durasi Pengujian: `... menit`
   - Hasil Skenario 1–10: `...`
