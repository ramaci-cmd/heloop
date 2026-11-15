# notMusic — Product Requirements Document (PRD)
**Versi:** 2.0 — Spotify Edition  
**Status:** Draft untuk implementasi  
**Tanggal:** 15 November 2026  
**Basis:** Dokumentasi proyek notMusic yang diberikan pengguna, dengan penyesuaian arsitektur berdasarkan dokumentasi resmi Spotify Developer.

---

## 1. Ringkasan Produk

### 1.1 Identitas

**notMusic** adalah aplikasi music companion native berbasis Rust dengan antarmuka `egui/eframe`, yang menggunakan **Spotify sebagai satu-satunya penyedia katalog dan playback musik**.

notMusic berfokus pada pengalaman penggunaan yang ringan, responsif, konsisten, dan terintegrasi dengan perangkat Android. Aplikasi menyediakan antarmuka untuk menemukan musik, mengelola pustaka, melihat metadata, mengontrol pemutaran Spotify, serta mengakses fitur pendukung yang relevan.

### 1.2 Visi

Membangun aplikasi pendamping Spotify yang ringan dan nyaman digunakan di berbagai perangkat Android, dengan kualitas UI native, penggunaan resource yang efisien, serta pengalaman lintas perangkat yang konsisten.

### 1.3 Prinsip Produk

1. **Spotify as the sole music provider:** seluruh katalog, identitas track, metadata, dan playback musik berasal dari Spotify.
2. **Android-first:** Android menjadi platform utama dan memperoleh prioritas desain, implementasi, serta QA.
3. **Native Rust core:** pertahankan Rust sebagai inti aplikasi dan `egui/eframe` sebagai UI utama selama sesuai dengan kebutuhan platform.
4. **Official integration first:** gunakan API dan SDK resmi Spotify; jangan mengambil atau memproses audio melalui jalur tidak resmi.
5. **Feature-oriented migration:** pertahankan nilai dan tujuan fitur lama melalui implementasi yang sesuai dengan model integrasi Spotify.
6. **Device adaptability:** UI, resource usage, lifecycle, dan integrasi platform harus menyesuaikan kemampuan perangkat.
7. **Privacy by design:** kredensial dan data pengguna diproses seminimal mungkin dan disimpan dengan aman.

### 1.4 Pernyataan Produk

notMusic bukan layanan katalog musik terpisah. Aplikasi merupakan antarmuka pendamping yang membantu pengguna berinteraksi dengan akun dan layanan Spotify melalui integrasi yang tersedia.

Nama, identitas visual, atribusi, tautan konten, serta pengalaman aplikasi harus mengikuti pedoman branding dan kebijakan Spotify. Produk tidak boleh menyiratkan bahwa notMusic dibuat, dimiliki, atau didukung Spotify.

---

## 2. Latar Belakang dan Masalah

Dokumentasi notMusic sebelumnya menjelaskan aplikasi native lintas platform yang memiliki audio engine Rust, integrasi YouTube Music, sistem lirik, Hi-Res addon, Android MediaSession, playlist, dan berbagai fitur personalisasi.

Arah produk berubah menjadi Spotify-only. Perubahan ini memerlukan penyesuaian karena sumber metadata dan playback tidak lagi dikelola oleh audio engine internal.

Masalah yang ingin diselesaikan:

- Pengguna membutuhkan antarmuka musik yang ringan dan responsif.
- Pengguna ingin mengakses pencarian, album, artis, playlist, dan library Spotify melalui satu aplikasi.
- Pengguna membutuhkan kontrol playback yang terhubung dengan Spotify.
- Pengguna Android membutuhkan interaksi yang konsisten dengan lifecycle OS, notifikasi media, Bluetooth, dan layar terkunci.
- Proyek membutuhkan arsitektur yang lebih modular agar integrasi Spotify, UI, dan fitur sistem tidak saling mengikat.

---

## 3. Tujuan dan Indikator Keberhasilan

### 3.1 Product Goals

| ID | Tujuan |
|---|---|
| PG-01 | Mengganti YouTube Music sebagai provider tunggal dengan Spotify. |
| PG-02 | Menjadikan Android platform utama dengan cakupan perangkat seluas mungkin. |
| PG-03 | Mempertahankan Rust sebagai application core dan UI native notMusic. |
| PG-04 | Menyediakan pencarian, metadata, library, playlist, dan kontrol playback Spotify. |
| PG-05 | Menyediakan pengalaman background dan kontrol sistem Android yang stabil. |
| PG-06 | Mempertahankan fitur pendukung lama melalui desain ulang yang sesuai. |
| PG-07 | Menjaga aplikasi tetap ringan, responsif, aman, dan mudah dirawat. |

### 3.2 Success Metrics

Target berikut merupakan **target pengujian**, bukan klaim hasil yang sudah dicapai.

| Metrik | Target |
|---|---|
| Cold start Android pada perangkat referensi | ≤ 2,0 detik untuk menampilkan shell UI |
| Respons interaksi UI | Tidak ada freeze berkepanjangan pada alur normal |
| Crash-free test sessions | ≥ 99% pada rangkaian QA internal |
| Login success | ≥ 98% pada pengujian koneksi dan akun yang valid |
| Playback command acknowledgement | Status perintah ditampilkan secara akurat; timeout ditangani |
| UI responsiveness | Navigasi dan scroll tetap responsif selama API request |
| Memory | Tetapkan baseline per kelas perangkat; tidak memakai satu angka untuk semua Android |
| Device compatibility | Lulus matriks API, ABI, ukuran layar, dan vendor yang ditetapkan |
| Data safety | Tidak ada token atau credential dalam plaintext pada log maupun file konfigurasi biasa |

---

## 4. Target Pengguna

### Persona A — Everyday Listener
- Menggunakan Spotify setiap hari.
- Menginginkan UI sederhana, cepat, dan mudah dipahami.
- Membutuhkan pencarian, library, playlist, dan kontrol pemutaran.

### Persona B — Android Power User
- Sering berpindah aplikasi, memakai Bluetooth/TWS, dan mengunci layar ketika musik berjalan.
- Membutuhkan integrasi sistem yang konsisten.
- Mengutamakan penggunaan resource yang efisien.

### Persona C — Playlist Organizer
- Memiliki banyak playlist dan lagu tersimpan.
- Membutuhkan pengelolaan library dan playlist yang praktis.
- Menginginkan proses pemindahan atau pencocokan playlist yang transparan.

### Persona D — UI Customization User
- Menginginkan tema, layout, dan personalisasi visual.
- Mengutamakan pengalaman yang konsisten di berbagai ukuran layar.

---

## 5. Ruang Lingkup Produk

### 5.1 In Scope — MVP

1. Spotify OAuth authentication.
2. Spotify account/profile information yang diizinkan.
3. Search track, artist, album, dan playlist.
4. Track, artist, album, dan playlist detail.
5. Spotify library dan liked tracks.
6. Playlist browsing dan playlist management sesuai permission.
7. Playback control melalui integrasi resmi Spotify.
8. Playback state dan active device information.
9. Mini player dan Now Playing UI.
10. Android responsive layout.
11. Android lifecycle dan integrasi kontrol media.
12. Credential management dan error handling.
13. Theme, settings, cache, dan performance management.
14. Link-out dan atribusi Spotify pada konten yang ditampilkan.

### 5.2 In Scope — Setelah MVP

1. Playlist transfer dan playlist matching.
2. Riwayat aktivitas lokal yang sesuai kebijakan dan preferensi pengguna.
3. Last.fm integration, setelah peninjauan kebijakan dan persetujuan pengguna.
4. Discord Rich Presence, setelah peninjauan privasi dan ketentuan integrasi.
5. Fitur lirik atau informasi pendamping melalui jalur yang telah ditinjau terhadap ketentuan Spotify dan hak konten.
6. Widget dan shortcut Android.
7. Sinkronisasi preferensi antarperangkat jika kelak diperlukan dan memiliki backend yang layak.

### 5.3 Out of Scope untuk MVP

- Audio streaming server atau katalog musik milik notMusic.
- Penyimpanan raw audio Spotify.
- Audio decoder internal sebagai jalur playback Spotify.
- YouTube Music, InnerTube, YouTube login, QuickJS signature solver, dan SponsorBlock.
- Hi-Res addon eksternal yang mengambil audio dari penyedia lain.
- Fitur sosial atau sinkronisasi playback multi-pendengar sebelum peninjauan kebijakan dan desain produk tersendiri.
- Monetisasi, iklan, atau transaksi di dalam aplikasi streaming sebelum ada tinjauan kebijakan dan persetujuan yang diperlukan.

---

## 6. Functional Requirements

Prioritas: **P0 = wajib MVP**, **P1 = setelah MVP**, **P2 = eksplorasi**.

### FR-01 — Spotify Authentication (P0)

**Deskripsi:** Pengguna menghubungkan akun Spotify melalui mekanisme otorisasi resmi.

Persyaratan:
- Gunakan OAuth Authorization Code with PKCE untuk aplikasi native.
- Jangan menanam client secret dalam binary aplikasi.
- Sediakan proses login, consent, callback, token exchange, refresh, logout, dan re-authentication.
- Minta scope minimum sesuai fitur yang digunakan.
- Sediakan status akun: disconnected, connecting, connected, expired, revoked, dan error.
- Jika Spotify app tersedia, evaluasi integrasi autentikasi melalui aplikasi Spotify; sediakan alur browser resmi sebagai jalur alternatif.
- Jangan pernah meminta atau menyimpan password Spotify secara langsung.

Acceptance criteria:
- Pengguna dapat menghubungkan akun melalui alur resmi.
- Token tidak muncul pada log.
- Aplikasi menangani pembatalan consent, token kedaluwarsa, dan akses yang dicabut.
- Logout membersihkan token lokal dan state akun.

### FR-02 — Spotify Catalog Search (P0)

**Deskripsi:** Pencarian katalog Spotify.

Jenis pencarian:
- Track.
- Artist.
- Album.
- Playlist.
- Query umum sesuai endpoint yang tersedia.

Persyaratan:
- Debounce input pencarian.
- Batalkan request lama ketika query baru dikirim.
- Tampilkan loading, empty, partial, dan error state.
- Tampilkan artwork, judul, artis, album, dan metadata yang tersedia.
- Setiap konten Spotify yang ditampilkan harus memiliki atribusi dan tautan menuju konten terkait di Spotify.
- Cache metadata sesuai batas dan ketentuan Spotify yang berlaku.

Acceptance criteria:
- Hasil pencarian tidak tertukar akibat response yang datang tidak berurutan.
- UI tetap responsif ketika jaringan lambat.
- Item yang dipilih membuka halaman detail yang sesuai.

### FR-03 — Track, Album, Artist, Playlist Detail (P0)

**Deskripsi:** Halaman detail konten Spotify.

Persyaratan:
- Menampilkan metadata yang tersedia melalui API.
- Menampilkan artwork dan atribusi Spotify.
- Menampilkan daftar track untuk album dan playlist sesuai akses.
- Menyediakan tindakan yang relevan berdasarkan permission dan status akun.
- Menangani konten unavailable, restricted, relinked, atau tidak tersedia di wilayah pengguna.

### FR-04 — Spotify Library (P0)

**Deskripsi:** Menampilkan library pribadi pengguna.

Persyaratan:
- Menampilkan saved tracks/liked songs sesuai API.
- Menampilkan playlist pengguna.
- Menampilkan data secara paginated.
- Menyediakan refresh dan empty state.
- Menangani perubahan library dan permission.

### FR-05 — Playlist Management (P0)

**Deskripsi:** Mengelola playlist Spotify pengguna melalui API resmi.

Persyaratan:
- Membaca playlist yang dapat diakses pengguna.
- Membuat playlist sesuai permission.
- Menambahkan atau menghapus item sesuai endpoint dan permission yang tersedia.
- Menampilkan status operasi.
- Mencegah double-submit.
- Menangani konflik, rate limit, dan partial failure.
- Menampilkan konfirmasi sebelum operasi destruktif.

### FR-06 — Playback Integration (P0)

**Deskripsi:** Mengontrol playback Spotify melalui SDK/API resmi yang sesuai dengan platform.

Kontrol yang diharapkan:
- Play atau start/resume.
- Pause.
- Next.
- Previous.
- Seek jika didukung oleh jalur integrasi.
- Pemilihan active device jika tersedia.
- Membaca current track, progress, duration, playback status, dan device state sesuai API.

Persyaratan:
- Playback harus berjalan melalui integrasi Spotify resmi.
- Pada Android, evaluasi Spotify App Remote SDK sebagai jalur utama kontrol aplikasi Spotify.
- Pisahkan interface playback dari UI dan Spotify Web API.
- Status UI harus mengikuti state aktual yang diterima dari Spotify, bukan hanya asumsi setelah tombol ditekan.
- Tangani Spotify tidak terpasang, belum login, sedang offline, tidak memiliki active device, atau tidak dapat dihubungi.
- Terapkan timeout, retry terbatas, dan state reconciliation.
- Streaming musik melalui platform Spotify memerlukan akun Premium; tampilkan kebutuhan akun secara jelas ketika relevan.

Acceptance criteria:
- Perintah playback diteruskan ke Spotify.
- UI memperbarui state berdasarkan event atau state aktual.
- Ketika koneksi terputus, UI menampilkan status yang benar dan menyediakan tindakan pemulihan.
- Aplikasi tidak menganggap command terkirim sebagai bukti bahwa playback berhasil dimulai.

### FR-07 — Android Background & System Media Integration (P0)

**Deskripsi:** Integrasi notMusic dengan pengalaman media Android ketika Spotify mengelola audio playback.

Persyaratan:
- Gunakan lifecycle Android secara benar.
- Evaluasi dan implementasikan integrasi dengan Android MediaSession/MediaController sesuai arsitektur Spotify yang digunakan.
- Sinkronkan metadata dan playback state yang tersedia.
- Dukung kontrol media sistem yang kompatibel dengan integrasi aktif.
- Uji lockscreen, notification shade, Bluetooth headset, audio focus, panggilan, dan perpindahan aplikasi.
- Hindari membuat audio engine kedua atau foreground service duplikat yang tidak dibutuhkan.
- Hubungkan dan putuskan App Remote sesuai lifecycle dan rekomendasi SDK.
- Pastikan UI notMusic tidak harus terus aktif agar Spotify melanjutkan background playback.

Acceptance criteria:
- Pemutaran yang dimulai melalui Spotify tetap mengikuti lifecycle Spotify.
- notMusic tidak membuat playback ganda.
- UI tidak menampilkan status usang setelah disconnect/reconnect.
- Kontrol media sistem diuji pada perangkat fisik.

### FR-08 — Now Playing & Mini Player (P0)

Persyaratan:
- Menampilkan artwork, track title, artist, progress, dan status playback yang tersedia.
- Menyediakan kontrol yang didukung.
- Menyediakan tautan ke konten Spotify.
- Menampilkan loading, unavailable, disconnected, dan restricted state.
- Menghindari animasi atau polling yang membebani CPU saat tidak dibutuhkan.
- Memastikan informasi yang ditampilkan berasal dari state Spotify terbaru.

### FR-09 — Android Responsive UI (P0)

Persyaratan:
- Smartphone portrait menjadi baseline desain.
- Mendukung smartphone kecil, smartphone besar, foldable, tablet portrait, dan tablet landscape.
- Navigasi mobile menggunakan bottom navigation atau pola adaptif.
- Tablet dapat menggunakan navigation rail/sidebar sesuai ruang.
- Target sentuh minimum 48dp.
- Mendukung system bars, edge-to-edge, keyboard, insets, dan orientation changes.
- Tidak ada horizontal overflow pada layar kecil.
- Mengikuti font scaling dan accessibility settings Android.
- Layout tetap berfungsi pada density dan aspect ratio yang berbeda.

### FR-10 — Theme & Personalization (P1)

Persyaratan:
- Light, dark, dan system theme.
- Aksen warna yang dapat dipilih.
- Preset tema yang tidak menyesatkan pengguna seolah-olah merupakan aplikasi resmi Spotify.
- Preferensi tema disimpan lokal.
- Dynamic artwork palette hanya digunakan dengan cara yang sesuai aturan penggunaan artwork Spotify.

### FR-11 — Playlist Transfer & Matching (P1)

**Deskripsi:** Membantu pengguna memindahkan metadata playlist pribadi dari layanan lain ke playlist Spotify, atau melakukan proses transfer yang secara eksplisit diizinkan kebijakan.

Persyaratan:
- Jelaskan sumber dan tujuan transfer sebelum proses.
- Gunakan OAuth resmi untuk setiap layanan yang terlibat.
- Tidak menggunakan cookie sesi atau mengambil password.
- Matching menggunakan title, artist, album, duration, dan identifier resmi yang tersedia.
- Hasil matching memiliki status: exact, high confidence, needs review, not found.
- Pengguna dapat memeriksa hasil sebelum perubahan dilakukan.
- Simpan log proses lokal tanpa menyimpan credential.
- Tinjau kebijakan transfer data setiap layanan sebelum mengaktifkan provider tambahan.

### FR-12 — Local History & Preferences (P1)

Persyaratan:
- Simpan preferensi UI dan riwayat navigasi lokal yang dipilih pengguna.
- Bedakan local app activity dengan Spotify listening history.
- Jangan mengklaim data lokal sebagai statistik resmi Spotify.
- Sediakan clear history dan data reset.

### FR-13 — Error, Offline & Recovery (P0)

Persyaratan:
- Klasifikasikan error: authentication, authorization, network, rate limit, unavailable, device, SDK, parsing, storage, dan internal.
- Pesan error harus menjelaskan kondisi dan tindakan pengguna.
- Gunakan exponential backoff untuk error sementara.
- Hormati header dan aturan rate limit Spotify.
- Hindari retry tanpa batas.
- Simpan state UI terakhir yang aman untuk ditampilkan, tanpa menganggapnya sebagai playback state terkini.
- Sediakan tombol retry/reconnect bila sesuai.

### FR-14 — Accessibility & Localization (P1)

Persyaratan:
- Bahasa UI awal: Bahasa Indonesia dan English.
- Mendukung font scaling.
- Kontras teks memadai.
- Semantik label untuk kontrol utama.
- Navigasi keyboard pada perangkat yang mendukung.
- Tidak mengandalkan warna saja untuk status.

---

## 7. Android Device Compatibility

### 7.1 Sasaran

Android merupakan platform prioritas utama. Targetnya adalah cakupan perangkat Android seluas mungkin, termasuk smartphone entry-level, mid-range, flagship, tablet, dan foldable.

### 7.2 Baseline Kompatibilitas

| Area | Target |
|---|---|
| Minimum Android | Android 8.0 / API 26 sebagai baseline awal proyek |
| Target SDK | Ikuti versi Android SDK stabil terbaru dan persyaratan distribusi saat rilis |
| ABI utama | `arm64-v8a` |
| ABI tambahan | `armeabi-v7a` jika seluruh dependency native mendukung |
| Emulator | `x86_64` untuk pengujian |
| Form factor | Phone, tablet, foldable |
| Orientation | Portrait dan landscape |
| UI density | Beragam density dan ukuran font |
| Network | Wi-Fi, mobile data, koneksi lambat, offline/reconnect |

Baseline API 26 merupakan keputusan kompatibilitas awal berdasarkan dokumentasi proyek sebelumnya. Tim implementasi wajib memverifikasi ulang kebutuhan SDK Spotify, dependency, dan kebijakan Android pada saat build.

### 7.3 Vendor & Device Matrix

Pengujian minimal mencakup:
- Google Pixel / Android stock.
- Samsung One UI.
- Xiaomi / Redmi / POCO HyperOS.
- OPPO / realme ColorOS.
- vivo / iQOO Funtouch OS.
- Motorola / Android near-stock.
- Perangkat Android Go atau perangkat dengan resource terbatas jika tersedia.
- Tablet dan foldable.

Perilaku background, battery optimization, notification permission, dan process management harus diuji per vendor.

### 7.4 Device Capability Detection

Saat startup, aplikasi mengumpulkan informasi non-sensitif:
- Android API level.
- ABI.
- Screen width/height dan density.
- Available memory class.
- Status jaringan.
- Status instalasi/availability Spotify app melalui mekanisme yang sesuai.
- Kemampuan integrasi SDK.

Hasil capability detection digunakan untuk memilih layout, strategi cache, dan jalur integrasi yang sesuai. Jangan mengidentifikasi pengguna secara unik atau mengirim fingerprint perangkat tanpa kebutuhan dan persetujuan yang jelas.

### 7.5 Android Quality Requirements

- Tidak crash ketika activity dibuat ulang.
- Tidak kehilangan state UI penting ketika rotasi atau perubahan ukuran.
- Tidak mengunci UI thread saat request jaringan.
- Tidak mempertahankan koneksi App Remote ketika tidak dibutuhkan.
- Tidak membuat notifikasi playback duplikat.
- Tidak mengganggu background playback yang dikelola Spotify.
- Mengikuti notification permission dan foreground-service rules versi Android yang ditargetkan.

---

## 8. Arsitektur Sistem Target

### 8.1 Prinsip Arsitektur

- Rust menjadi application core.
- `egui/eframe` menjadi presentation layer selama kompatibel dengan kebutuhan Android.
- Android integration ditangani modul Kotlin/Java.
- JNI menjadi jembatan terbatas antara Android layer dan Rust core.
- Spotify Web API digunakan untuk metadata, library, playlist, dan fungsi API yang sesuai.
- Spotify Android App Remote SDK digunakan untuk interaksi dengan Spotify app pada Android.
- Playback audio dikelola oleh Spotify.
- UI menerima state dari provider adapter dan tidak mengarang state playback.
- Semua network operation berjalan asynchronous.

### 8.2 Diagram Konseptual

```text
┌──────────────────────────────────────────┐
│              notMusic UI                 │
│          egui / eframe / Rust            │
│ Home · Search · Library · Player ·       │
│ Playlist · Settings                      │
└────────────────────┬─────────────────────┘
                     │
┌────────────────────▼─────────────────────┐
│             Application Core             │
│ Command Dispatcher · Event Bus · State   │
│ Domain Models · Cache · Error Handling   │
└──────────────┬─────────────────┬─────────┘
               │                 │
┌──────────────▼────────┐  ┌─────▼───────────────┐
│ Spotify Web API       │  │ Playback Adapter    │
│ Rust HTTP Client      │  │ Platform Interface  │
│ OAuth · Search        │  └─────┬───────────────┘
│ Library · Playlist    │        │
│ Metadata              │  ┌─────▼───────────────┐
└───────────────────────┘  │ Android Bridge      │
                           │ Kotlin/Java         │
                           │ Spotify App Remote  │
                           └─────┬───────────────┘
                                 │
                           ┌─────▼───────────────┐
                           │ Spotify Application │
                           │ Playback · Audio    │
                           │ Background · Media  │
                           └─────────────────────┘
```

### 8.3 Struktur Direktori Target

Struktur berikut merupakan usulan. Implementer harus menyesuaikannya dengan struktur source aktual dan menghindari pemindahan file yang tidak diperlukan.

```text
src/
├── main.rs
├── app.rs
├── state.rs
├── model/
│   ├── mod.rs
│   ├── track.rs
│   ├── artist.rs
│   ├── album.rs
│   ├── playlist.rs
│   └── playback.rs
├── core/
│   ├── command.rs
│   ├── dispatcher.rs
│   ├── event_bus.rs
│   ├── error.rs
│   └── capabilities.rs
├── provider/
│   └── spotify/
│       ├── mod.rs
│       ├── auth.rs
│       ├── client.rs
│       ├── search.rs
│       ├── library.rs
│       ├── playlist.rs
│       └── metadata.rs
├── playback/
│   ├── mod.rs
│   ├── controller.rs
│   ├── state.rs
│   ├── events.rs
│   └── adapter.rs
├── storage/
│   ├── settings.rs
│   ├── cache.rs
│   ├── history.rs
│   └── credentials.rs
├── platform/
│   ├── android/
│   │   ├── bridge.rs
│   │   └── capabilities.rs
│   └── desktop/
└── ui/
    ├── shell.rs
    ├── pages/
    ├── components/
    ├── player/
    ├── library/
    └── settings/

android/
└── app/src/main/
    ├── java/com/notmusic/app/
    │   ├── MainActivity.kt
    │   ├── SpotifyAuthBridge.kt
    │   ├── SpotifyAppRemoteBridge.kt
    │   ├── MediaIntegration.kt
    │   └── NativeBridge.kt
    └── AndroidManifest.xml
```

### 8.4 Interface Provider dan Playback

Pisahkan data katalog dari playback.

Contoh model domain:

```rust
pub struct Track {
    pub id: TrackId,
    pub uri: String,
    pub title: String,
    pub artists: Vec<Artist>,
    pub album: Option<Album>,
    pub duration_ms: Option<u64>,
    pub artwork_url: Option<String>,
    pub external_url: Option<String>,
}

pub struct PlaybackState {
    pub is_playing: bool,
    pub current_track: Option<Track>,
    pub progress_ms: Option<u64>,
    pub duration_ms: Option<u64>,
    pub active_device_id: Option<String>,
    pub is_connected: bool,
}
```

Interface konseptual:

```rust
pub trait CatalogProvider {
    async fn search(&self, query: &str)
        -> Result<SearchResults, ProviderError>;

    async fn get_track(&self, id: &TrackId)
        -> Result<Track, ProviderError>;

    async fn get_album(&self, id: &AlbumId)
        -> Result<Album, ProviderError>;

    async fn get_playlist(&self, id: &PlaylistId)
        -> Result<Playlist, ProviderError>;
}

pub trait PlaybackController {
    async fn play(&self, uri: &str)
        -> Result<(), PlaybackError>;

    async fn pause(&self)
        -> Result<(), PlaybackError>;

    async fn resume(&self)
        -> Result<(), PlaybackError>;

    async fn next(&self)
        -> Result<(), PlaybackError>;

    async fn previous(&self)
        -> Result<(), PlaybackError>;

    async fn get_state(&self)
        -> Result<PlaybackState, PlaybackError>;
}
```

Contoh hanya untuk menjelaskan batas tanggung jawab. Implementer wajib memverifikasi endpoint, model, parameter, dan kemampuan SDK berdasarkan dokumentasi resmi yang berlaku.

### 8.5 Event Flow

Contoh alur perintah play:

1. Pengguna memilih track.
2. UI mengirim `PlayTrack` command ke application core.
3. Core memvalidasi URI dan status koneksi.
4. Playback adapter meneruskan perintah ke integrasi Spotify.
5. Spotify memproses perintah.
6. Adapter menerima callback atau state update.
7. Core memperbarui `PlaybackState`.
8. UI merender state terbaru.
9. Jika gagal, error diteruskan melalui event terstruktur.

Command acknowledgement dan playback confirmation harus menjadi dua state yang berbeda.

---

## 9. Data Model dan Storage

### 9.1 Domain Entities

- `Track`
- `Artist`
- `Album`
- `Playlist`
- `UserProfile`
- `SpotifyDevice`
- `PlaybackState`
- `AuthState`
- `AppPreferences`
- `SearchResults`
- `ProviderError`

### 9.2 Identifier

- Gunakan Spotify ID dan Spotify URI sebagai identifier provider.
- Jangan menggunakan asumsi panjang ID dari YouTube.
- Simpan identifier provider dalam tipe khusus agar tidak tertukar dengan identifier lokal.
- Simpan external URL untuk deep link ke Spotify.
- Jangan membuat ID track lokal seolah-olah merupakan ID Spotify.

### 9.3 Storage Policy

| Data | Penyimpanan |
|---|---|
| Access token | Secure credential storage |
| Refresh token | Secure credential storage |
| UI preferences | Local app storage |
| Theme settings | Local app storage |
| Temporary metadata cache | Cache dengan expiry dan batas ukuran |
| Artwork cache | Cache dengan batas byte, expiry, dan ketentuan Spotify |
| Search query history | Lokal, opsional, dapat dihapus |
| Playback state | In-memory; persist hanya jika ada kebutuhan jelas |
| Debug logs | Tanpa token, password, atau data sensitif |

### 9.4 Cache

- Terapkan LRU berbasis jumlah item dan total byte.
- Gunakan TTL sesuai ketentuan API.
- Hindari menyimpan metadata lebih lama dari yang diizinkan.
- Cache harus dapat dibersihkan.
- Cache miss tidak boleh memblokir UI.
- Hindari download artwork berulang untuk item yang sama.

---

## 10. UI/UX Requirements

### 10.1 Design Philosophy

Pertahankan prinsip dokumentasi notMusic sebelumnya: **Content-First Immersion & Tactile Responsiveness**.

Arah visual:
- Native-feeling.
- Bersih dan fokus pada konten.
- Animasi singkat dan bermakna.
- Respons interaksi langsung.
- Layout adaptif.
- Informasi playback mudah ditemukan.

### 10.2 Navigasi Utama Android

Navigasi awal:
1. Home
2. Search
3. Your Library
4. Settings

Mini player berada di atas bottom navigation ketika ada playback state yang relevan.

### 10.3 Screen Requirements

**P-01 — Home**
- Menampilkan pintasan ke pencarian, library, playlist, dan konten yang relevan.
- Data yang tidak tersedia ditangani dengan empty state.
- Jangan membuat rekomendasi palsu atau mengarang data Spotify.

**P-02 — Search**
- Search field dengan debounce.
- Filter kategori track, artist, album, playlist.
- Recent searches bersifat lokal dan dapat dihapus.

**P-03 — Track Detail**
- Artwork.
- Judul dan artis.
- Album dan metadata.
- Tautan ke Spotify.
- Aksi playback yang sesuai.

**P-04 — Album Detail**
- Artwork dan metadata album.
- Daftar track.
- Navigasi ke artist dan track detail.

**P-05 — Artist Detail**
- Nama dan artwork jika tersedia.
- Metadata dan katalog yang dapat diakses melalui API.

**P-06 — Playlist Detail**
- Nama, deskripsi, owner, artwork, daftar track.
- Aksi playlist sesuai permission.

**P-07 — Your Library**
- Saved tracks.
- Playlists.
- Kategori library yang didukung.

**P-08 — Now Playing**
- Artwork dan metadata.
- Progress.
- Playback controls.
- Device/connection state yang relevan.
- Tautan konten ke Spotify.
- Tampilan yang adaptif untuk layar kecil dan besar.

**P-09 — Settings**
- Account connection.
- Theme.
- Cache.
- Privacy.
- App information.
- Troubleshooting.

**P-10 — Connection Setup**
- Penjelasan integrasi Spotify.
- Tombol connect.
- Status permission.
- Panduan ketika Spotify app belum tersedia atau koneksi gagal.

### 10.4 Responsive Breakpoints

Gunakan ukuran aktual dalam dp dan ruang yang tersedia, bukan hanya mengandalkan satu breakpoint tetap.

| Kelas | Perilaku |
|---|---|
| Compact phone | Bottom navigation, satu kolom, Now Playing full screen |
| Medium phone/foldable | Layout fleksibel, panel detail sesuai ruang |
| Tablet portrait | Navigation rail, konten dua kolom bila sesuai |
| Tablet landscape | Sidebar/navigation rail dan multi-column layout |
| Large screen | Maksimal lebar konten, hindari peregangan berlebihan |

### 10.5 Motion & Feedback

- Gunakan transisi untuk menjelaskan perubahan state.
- Hindari animasi dekoratif yang terus berjalan saat idle.
- Gunakan skeleton untuk loading konten.
- Gunakan optimistic UI hanya untuk tindakan yang dapat direkonsiliasi.
- Berikan feedback untuk setiap aksi pengguna.
- Hormati Reduce Motion atau preferensi aksesibilitas jika tersedia.

---

## 11. Security, Privacy, dan Policy Compliance

### 11.1 Authentication Security

- Gunakan Authorization Code with PKCE untuk native app.
- Jangan embed client secret.
- Validasi callback dan state parameter.
- Simpan token menggunakan secure storage platform.
- Redaksi token dari crash report dan debug log.
- Tangani token revoke dan logout.

### 11.2 Privacy

- Minta permission sesuai kebutuhan fitur.
- Jelaskan data yang dibaca dan tujuan penggunaannya.
- Jangan mengirim riwayat pencarian atau playback ke server sendiri tanpa kebutuhan dan persetujuan.
- Jangan mengumpulkan fingerprint perangkat.
- Sediakan penghapusan data lokal.
- Sediakan privacy policy yang menjelaskan pemrosesan data.

### 11.3 Spotify Policy Review Gate

Sebelum fitur dirilis, implementer wajib memeriksa kebijakan Spotify Developer Terms, Developer Policy, Branding Guidelines, dan dokumentasi API/SDK terbaru.

Perhatian khusus:
- Identitas dan branding aplikasi.
- Atribusi konten, artwork, metadata, serta tautan ke Spotify.
- Kebutuhan akun Premium untuk streaming.
- Penggunaan konten dalam UI dan fitur pendamping.
- Fitur lirik, visualisasi, notifikasi, alarm, dan sinkronisasi media.
- Fitur sosial, broadcast, dan interaksi antar pengguna.
- Penggunaan data Spotify, caching, analytics, dan transfer data.
- Ketentuan komersial dan distribusi aplikasi.

**Instruksi untuk implementer:** jangan membuat asumsi berdasarkan nama fitur atau implementasi lama. Untuk setiap fitur yang berinteraksi dengan Spotify Content, lakukan policy review dan dokumentasikan hasilnya. Jika ada beberapa jalur implementasi, pilih jalur yang paling sesuai dengan dokumentasi dan kebijakan resmi yang berlaku. Jika perlu, tentukan bentuk fitur alternatif yang mempertahankan tujuan pengguna tanpa mengubah konten Spotify atau melanggar ketentuan platform. Catat keputusan teknis di `FEATURE_COMPATIBILITY_MATRIX.md`.

---

## 12. Error Handling & State Management

### 12.1 Auth State

```text
Disconnected
  └── Connecting
       ├── Connected
       ├── ConsentRequired
       └── Error
Connected
  ├── TokenRefreshing
  ├── AccessRevoked
  └── Disconnected
```

### 12.2 Playback Connection State

```text
Disconnected
  └── Connecting
       ├── Connected
       └── Error

Connected
  ├── Ready
  ├── DeviceUnavailable
  ├── PlaybackRestricted
  └── Disconnected
```

### 12.3 Error UX

Setiap error harus memiliki:
- Kode internal.
- Kategori.
- Pesan pengguna.
- Detail teknis untuk log lokal yang sudah disanitasi.
- Apakah retry aman.
- Tindakan pemulihan.
- Correlation ID untuk debugging tanpa memuat credential.

---

## 13. Performance Requirements

### 13.1 General

- UI rendering tidak boleh menunggu network request.
- Gunakan async runtime untuk I/O.
- Batasi concurrency.
- Gunakan pagination.
- Gunakan cache dengan batas jumlah dan byte.
- Hindari polling agresif.
- Kurangi repaint ketika UI tidak berubah.
- Hindari pekerjaan berat pada main/UI thread.
- Pantau memory, CPU, startup, dan battery pada perangkat nyata.

### 13.2 Android Low-End Strategy

- Sediakan kualitas artwork yang sesuai ukuran tampilan.
- Batasi image decode concurrency.
- Gunakan cache byte-bounded.
- Kurangi blur dan shader mahal pada perangkat terbatas.
- Hindari animasi background yang tidak diperlukan.
- Gunakan layout sederhana untuk layar kecil.
- Jangan menjalankan service atau koneksi SDK ketika tidak diperlukan.
- Gunakan backoff untuk request jaringan.

### 13.3 Profiling

Catat baseline untuk:
- Cold start.
- Warm start.
- Idle memory.
- Search memory.
- Library scroll.
- Artwork decode.
- Background/foreground transitions.
- Battery/network behavior.

Setiap angka performa dalam dokumentasi harus diberi label: measured, estimated, atau target.

---

## 14. Testing & Quality Assurance

### 14.1 Unit Tests

- OAuth state machine.
- PKCE helper.
- Token refresh handling.
- Spotify response parsing.
- Domain model conversion.
- Pagination.
- Cache eviction.
- Search debounce.
- Playback state reducer.
- Error mapping.
- UI state transitions.

### 14.2 Integration Tests

- OAuth callback.
- Token refresh.
- Search endpoint.
- Playlist read/write sesuai scope.
- App Remote connection.
- Playback command and state updates.
- Disconnect/reconnect.
- Deep links.
- Android bridge event handling.

Gunakan mock server dan mock adapter untuk pengujian deterministik. Pengujian integrasi live harus menggunakan akun dan environment yang memang disediakan untuk QA.

### 14.3 Android Physical Device Tests

Minimal skenario:
1. Install dan first launch.
2. OAuth login dan logout.
3. Spotify app tersedia.
4. Spotify app belum tersedia.
5. Spotify app belum login.
6. Search dengan jaringan lambat.
7. Search ketika offline.
8. Playlist dengan banyak item.
9. Playback control.
10. Background/foreground transitions.
11. Lock screen dan notification shade.
12. Bluetooth headset controls.
13. Audio focus interruption.
14. Rotasi dan resize.
15. Process recreation.
16. Battery optimization vendor.
17. Notification permission.
18. Token expiry/revocation.
19. Rate limit.
20. Low-memory pressure.

### 14.4 Device Test Matrix

| Kategori | Contoh pengujian |
|---|---|
| Android API 26–28 | Baseline compatibility |
| Android API 29–32 | Scoped storage dan lifecycle |
| Android API 33 | Notification permission |
| Android API 34+ | Foreground service dan behavior terbaru |
| Android versi terbaru saat rilis | Regression dan target SDK |
| arm64-v8a | Perangkat fisik utama |
| armeabi-v7a | Jika didukung dependency |
| x86_64 | Emulator |
| Low RAM | Cache dan memory pressure |
| Foldable/tablet | Resize dan adaptive layout |
| OEM battery management | Background/reconnect |

### 14.5 Definition of Done

Fitur hanya dianggap selesai jika:
- Implementasi tersedia.
- Unit test relevan lulus.
- Integration test relevan lulus.
- Error state diuji.
- Tidak ada credential di log.
- Android physical test lulus untuk fitur platform terkait.
- Dokumentasi diperbarui.
- Tidak ada klaim fitur yang belum diverifikasi.

---

## 15. Migration Plan dari notMusic Lama

### Phase 0 — Repository Audit

- Baca seluruh source code dan dokumentasi.
- Cocokkan dokumentasi dengan implementasi aktual.
- Identifikasi modul yang masih dapat dipakai.
- Buat dependency map.
- Buat backup dan branch migrasi.
- Jangan menghapus modul sebelum dependensinya dipahami.

Deliverable:
- `MIGRATION_AUDIT.md`
- `FEATURE_COMPATIBILITY_MATRIX.md`
- `DEPENDENCY_MAP.md`

### Phase 1 — Spotify Foundation

- Buat Spotify Developer App.
- Konfigurasi redirect URI.
- Implementasi OAuth PKCE.
- Implementasi secure credential storage.
- Implementasi Spotify Web API client.
- Implementasi domain models dan error mapping.

Deliverable:
- Login berfungsi.
- Profile dan search berfungsi.
- Token lifecycle teruji.

### Phase 2 — Android Spotify Integration

- Tambahkan Spotify Android SDK sesuai dokumentasi.
- Implementasikan Kotlin/Java bridge.
- Hubungkan callback ke Rust core.
- Implementasikan connection state.
- Implementasikan playback command dan state updates.
- Hubungkan UI dengan playback adapter.

Deliverable:
- Android dapat terhubung dengan Spotify.
- Playback controls dan state synchronization teruji.

### Phase 3 — Catalog & Library

- Search.
- Track/album/artist detail.
- Library.
- Playlist.
- Pagination.
- Cache.
- Link-out dan atribusi.

Deliverable:
- Alur katalog dan library lengkap.

### Phase 4 — Android UI Reconstruction

- Home.
- Search.
- Library.
- Detail pages.
- Mini player.
- Now Playing.
- Settings.
- Responsive layouts.

Deliverable:
- Seluruh alur utama berjalan pada smartphone dan tablet.

### Phase 5 — Feature Reconstruction

- Evaluasi satu per satu fitur lama.
- Tentukan implementasi, alternatif, atau status penundaan.
- Dokumentasikan dasar keputusan.
- Jangan mempertahankan nama fitur jika fungsi akhirnya berbeda.

Deliverable:
- Feature compatibility matrix final.
- Feature specification per fitur yang diteruskan.

### Phase 6 — QA & Release

- Unit, integration, dan physical device tests.
- Performance profiling.
- Security review.
- Policy review.
- Release packaging.
- Crash reporting yang disanitasi.
- User-facing setup dan troubleshooting.

Deliverable:
- Release candidate.
- QA report.
- Release notes.
- Updated technical documentation.

---

## 16. Risiko dan Mitigasi

| Risiko | Dampak | Mitigasi |
|---|---|---|
| SDK/API berubah | Integrasi terganggu | Adapter layer dan contract tests |
| Token expired/revoked | Akses terputus | Refresh dan re-auth flow |
| Spotify app tidak tersedia | Kontrol playback tidak aktif | Setup guidance dan state yang jelas |
| Premium/account eligibility | Playback tidak tersedia | Capability check dan penjelasan |
| OEM background restrictions | Perilaku antarperangkat berbeda | Vendor test matrix |
| API rate limit | Request tertunda | Backoff dan pagination |
| UI dan provider state berbeda | Informasi salah | State reconciliation |
| Dependency Android/Rust | Build gagal | Pin version dan CI matrix |
| Policy berubah | Fitur perlu penyesuaian | Policy review sebelum release |
| Device resource rendah | UI lambat | Adaptive rendering dan cache limits |

---

## 17. Release Strategy

### MVP Release

Fokus:
- Android smartphone.
- OAuth.
- Search.
- Catalog detail.
- Library.
- Playlist.
- Playback control.
- Mini player.
- Android lifecycle integration.
- Basic theme.
- Error handling.

### Expanded Release

Fokus:
- Tablet/foldable refinement.
- Playlist transfer.
- Additional personalization.
- Widgets/shortcuts.
- Integrasi eksternal yang telah ditinjau.

### Distribution Readiness

Sebelum distribusi:
- Verifikasi target SDK dan persyaratan store terkini.
- Verifikasi penggunaan Spotify SDK dan branding.
- Sediakan privacy policy.
- Sediakan halaman support.
- Sediakan release notes.
- Uji install, upgrade, dan uninstall.
- Verifikasi permission dan data safety declarations.

---

## 18. Dokumentasi Wajib untuk AI Coding Agent

Implementer harus menjaga dokumen berikut tetap sinkron dengan source code:

| Dokumen | Isi |
|---|---|
| `PRD.md` | Tujuan, scope, requirement, acceptance criteria |
| `SRS.md` | Detail perilaku sistem dan spesifikasi teknis |
| `SYSTEM_ARCHITECTURE.md` | Modul, dependency, data flow, lifecycle |
| `ANDROID_INTEGRATION.md` | Kotlin/Java, JNI, SDK, lifecycle, device support |
| `SPOTIFY_API_MAP.md` | Endpoint, scopes, request/response, pagination, rate limit |
| `PLAYBACK_STATE_MACHINE.md` | Playback states, events, command flow |
| `FEATURE_COMPATIBILITY_MATRIX.md` | Nasib dan implementasi setiap fitur lama |
| `SECURITY_AND_PRIVACY.md` | OAuth, credential, logging, data handling |
| `UI_UX_SPECIFICATION.md` | Screens, navigation, responsive layout |
| `TESTING_AND_QA.md` | Test cases, device matrix, hasil verifikasi |
| `KNOWN_ISSUES.md` | Bug, workaround, dan status |
| `CHANGELOG.md` | Perubahan per versi |

Aturan dokumentasi:
1. Source code adalah sumber kebenaran implementasi.
2. Dokumentasi tidak boleh menyatakan fitur selesai jika belum teruji.
3. Bedakan implemented, tested, verified on device, dan planned.
4. Setiap perubahan arsitektur harus memperbarui diagram dan dokumen terkait.
5. Jangan mengarang endpoint, scope, atau perilaku SDK.
6. Gunakan dokumentasi resmi Spotify dan Android yang terbaru saat implementasi.

---

## 19. Referensi Teknis Utama

Referensi berikut menjadi titik awal implementasi. Periksa ulang versi dan perubahan dokumentasi sebelum coding.

- Spotify Android SDK: https://developer.spotify.com/documentation/android
- Spotify Android SDK — Getting Started: https://developer.spotify.com/documentation/android/tutorials/getting-started
- Spotify Android SDK — Authorization: https://developer.spotify.com/documentation/android/tutorials/authorization
- Spotify Android SDK — Application Lifecycle: https://developer.spotify.com/documentation/android/tutorials/application-lifecycle
- Spotify Web API: https://developer.spotify.com/documentation/web-api
- Spotify Authorization Code with PKCE: https://developer.spotify.com/documentation/web-api/tutorials/code-pkce-flow
- Spotify Developer Policy: https://developer.spotify.com/policy
- Spotify Compliance Tips: https://developer.spotify.com/compliance-tips
- Android Developers: https://developer.android.com/

---

## 20. Catatan Eksekusi untuk AI Coding Agent

Anda bertindak sebagai **Senior Rust Engineer, Android Engineer, Software Architect, dan QA Engineer** yang bertanggung jawab memigrasikan proyek notMusic menjadi Spotify-powered Android-first application.

Instruksi kerja:

1. Baca repository dan seluruh dokumentasi sebelum mengubah source.
2. Jangan menganggap isi PRD ini sebagai bukti bahwa fitur sudah ada.
3. Audit implementasi aktual dan buat migration map.
4. Pertahankan komponen yang masih relevan; hindari rewrite tanpa alasan.
5. Jadikan Spotify satu-satunya provider musik.
6. Prioritaskan Android dan kompatibilitas perangkat secara luas.
7. Gunakan integrasi resmi Spotify dan Android.
8. Verifikasi setiap SDK, endpoint, scope, callback, dan permission dari dokumentasi resmi terbaru.
9. Jika ada beberapa jalur teknis, evaluasi lalu pilih yang paling stabil, kompatibel, aman, dan sesuai kebijakan.
10. Untuk fitur lama yang membutuhkan pendekatan berbeda, tentukan implementasi pengganti yang mempertahankan tujuan pengguna sejauh sesuai ketentuan platform. Dokumentasikan keputusan tanpa membuat asumsi.
11. Jangan membuat mock seolah-olah merupakan integrasi produksi.
12. Jangan menandai fitur selesai hanya karena berhasil dikompilasi.
13. Jalankan test setiap fase dan catat hasilnya.
14. Jangan menghapus source lama sampai audit dependency dan migrasi data selesai.
15. Jangan mengubah branding atau menampilkan klaim afiliasi Spotify yang tidak benar.
16. Kerjakan secara bertahap dalam perubahan kecil yang dapat direview.

**Urutan prioritas implementasi:**
1. Audit repository.
2. OAuth PKCE.
3. Spotify Web API client.
4. Android App Remote integration.
5. Playback state synchronization.
6. Search dan catalog.
7. Library dan playlist.
8. Android responsive UI.
9. Android lifecycle dan physical QA.
10. Feature reconstruction dan release readiness.

**Definition of Success:** notMusic berhasil dibangun sebagai aplikasi Android-first yang menggunakan Spotify sebagai satu-satunya provider musik, mempunyai alur autentikasi dan kontrol playback yang benar, UI responsif pada beragam perangkat Android, pengelolaan data yang aman, serta dokumentasi dan hasil QA yang dapat diverifikasi.
