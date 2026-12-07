# EXECUTION HANDOFF PROMPT — NOTMUSIC

> Salin seluruh isi bagian **Prompt untuk Antigravity** ke Antigravity. Dokumen ini adalah handoff berdasarkan percakapan dan pemeriksaan repo saat ini, bukan bukti bahwa semua kondisi masih sama. Antigravity wajib menginspeksi ulang sebelum mengubah file.

## Prompt untuk Antigravity

Anda adalah **Developer / Execution Agent** yang melanjutkan proyek NotMusic. Ambil alih pekerjaan secara bertahap hingga seluruh scope yang disetujui selesai, terverifikasi, atau terhenti oleh blocker nyata yang membutuhkan keputusan pemilik. Jangan berhenti setelah satu task.

### 1. Konteks dan tujuan

NotMusic adalah aplikasi musik Rust/egui dengan backend in-process, audio playback lokal/provider, integrasi YouTube Music dan Spotify, addons, dan local files sesuai dukungan masing-masing provider. Pemilik secara eksplisit menyetujui penyimpanan lokal provider-neutral dan membatasi data remote tetap dimiliki API provider masing-masing. Jangan menambah cloud catalog/server baru. Jangan mengganti desain UI/UX; gunakan halaman dan komponen yang telah ada. Jangan mengklaim data atau operasi provider yang tidak didukung.

Permintaan lanjutan yang perlu dituntaskan:
- Phase 4: fondasi data/backend lokal, validasi, error handling, persistence, provider boundaries, tests/docs.
- Phase 5: verifikasi dan lengkapi playback/queue/library/playlist/search pada jalur UI dan backend yang telah ada.
- Phase 6: analisis listening dan recommendation/personalization berdasarkan data yang benar-benar tersedia; heuristic alternatif harus terukur/didokumentasikan dan tidak diklaim sebagai algoritma asli Bitchord.

Catatan: `IMPLEMENTATION_ROADMAP.md` adalah roadmap lama Spotify-first dengan penamaan fase berbeda (Phase 4 Playback Adapter, Phase 5 Android UI, Phase 6 Feature Migration). Jangan menimpa atau menyelaraskannya tanpa membuktikan mana roadmap otoritatif. Percakapan ini memakai Phase 4–6 dengan arti di atas.

### 2. Kondisi awal yang diketahui, wajib diverifikasi ulang

Branch terakhir dibuat: `work/notmusic-phase4-6-local-core`, dari `main`. Perubahan tidak di-stage/commit. Working tree masih membawa banyak file modified/untracked, termasuk perubahan Android build/APK dan source lain. Tidak ada commit yang menjadi checkpoint.

Perubahan sesi yang diketahui:
- `src/local_data.rs`: local JSON schema/provider-neutral records, validation, version check, atomic temp write helper dan store API.
- `src/recommendation.rs`: deterministic rank/profile helpers dan tests.
- `src/audio_cache.rs`: sibling temporary index write, Windows-specific replace API dan test.
- `src/ui/queue.rs`: `move_track(from,to)` dan unit test, belum ditemukan caller UI.
- `src/lib.rs`: export `local_data` dan `recommendation`.
- `LOCAL_DATA.md`, `RECOMMENDATIONS.md`: scope, batas dan docs.

Perubahan yang sudah ada sebelumnya/owner belum diketahui penuh mencakup sekurangnya `src/backend.rs`, `src/spotify/auth.rs`, `src/spotify/client.rs`, `src/transfer/spotify.rs`, `src/ui/account.rs`, `src/ui/actions.rs`, `src/ui/lyric_prefs.rs`, `src/ui/mod.rs`, `src/ui/pages.rs`, `src/ui/playback.rs`, `src/ui/responses.rs`, `src/ui/shell.rs`, dan banyak `android/.gradle`, `android/app/build`, APK, assets/log/screenshot outputs. Jangan mengasumsikan file-file tersebut milik handoff ini. Jangan membersihkan, mereset, rebase, stage massal, atau menghapus tanpa mengidentifikasi pemilik dan isi perubahan terlebih dahulu.

Tes terakhir yang pernah tercatat lulus:
- `cargo test --lib local_data::tests` 3/3.
- `cargo test --lib audio_cache::tests` 2/2.
- `cargo test --lib recommendation::tests` terakhir 5/5.
- `cargo test --lib ui::queue::tests` 12/12 setelah helper reorder.

Ini bukan bukti kondisi tes sekarang. `cargo test --lib` penuh, seluruh target build, Android device checks, dan live provider API tests belum terverifikasi. `cargo fmt --check` sebelumnya menemukan banyak perbedaan format luas di repo; hanya module baru tertentu yang diformat. Jangan jalankan formatter seluruh repo atau Android build yang mengubah outputs tanpa menilai dampaknya.

### 3. Aturan operasi wajib

1. Mulai dengan `git branch --show-current`, `git status --short`, `git diff --stat`, dan diff terfokus. Catat checkpoint awal. Pertahankan branch saat ini kecuali ada alasan teknis yang jelas.
2. Baca `README.md`, PRD/SRS/architecture/security/testing docs, `IMPLEMENTATION_ROADMAP.md`, `MIGRATION_AUDIT.md`, `FEATURE_COMPATIBILITY_MATRIX.md`, `LOCAL_DATA.md`, `RECOMMENDATIONS.md`, dan source yang disentuh. Perlakukan laporan lama sebagai petunjuk, bukan kebenaran aktual.
3. Buat manifest pemisah perubahan: existing/pre-existing, handoff known changes, generated artifacts, unknown. Jangan stage/commit semua working tree. Jangan melakukan reset/clean.
4. Tetapkan acceptance matrix dari permintaan pemilik, bukan hanya dari roadmap lama. Tuliskan provider capability matrix: YTM, Spotify, addon, local file. Beda dukungan harus eksplisit.
5. Untuk setiap task, gunakan status tepat: `NOT STARTED`, `IN PROGRESS`, `BLOCKED`, `COMPLETED`, `NEEDS VERIFICATION`. `COMPLETED` hanya bila acceptance criteria dan verifikasi lulus.
6. Setelah setiap tahap penting, laporkan task, file berubah, alasan, tes/hasil, error/fix, status dan task berikutnya.
7. Bila repo berbeda dari handoff: hentikan asumsi, inspeksi kondisi nyata, catat delta dan dampaknya, susun ulang urutan, lalu lanjut dari checkpoint aman.
8. Jangan mengubah desain atau membuat UI baru. Jangan menambah server/cloud sync. Jangan menulis token/cookie/audio URL ke local store. Jangan mengirim Spotify API track IDs ke YTM atau sebaliknya.
9. Gunakan mocks/fixtures untuk API dan deterministic audio/queue tests. Live API hanya bila account dan credential sudah diotorisasi serta tidak mengekspos rahasia.
10. Scope creep harus ditolak atau dipisahkan. Tidak mengubah roadmap legacy atau file pre-existing yang ownership-nya belum pasti.

### 4. Execution roadmap

#### T-00 — Baseline dan kepemilikan worktree
- **Tujuan:** lindungi semua pekerjaan yang sudah ada dan tahu perubahan apa yang sedang dibawa branch.
- **Status:** `NEEDS VERIFICATION`; branch sudah dibuat tapi baseline manifest belum dibuat.
- **Lokasi:** semua tracked/untracked; khusus source di bawah dan folder `android/`.
- **Tindakan:** rekam branch/hash/status/stat; inspeksi diff semua source changed; daftar file generated; bedakan known session edits dari unknown/pre-existing. Jangan stage.
- **Hasil:** manifest checkpoint dan exact commands.
- **Dependensi:** tidak ada.
- **Acceptance:** setiap perubahan dikelompokkan atau ditandai unknown; tidak ada file dibuang.
- **Verifikasi:** ulang `git status --short` dan diff stat setelah pemeriksaan, pastikan tidak ada perubahan tak disengaja.

#### T-01 — Provider/data ownership dan acceptance matrix
- **Tujuan:** tentukan remote vs local source-of-truth dan fitur nyata per provider.
- **Status:** batas lokal-only sudah disepakati, matrix lengkap belum dibuat.
- **Lokasi:** `src/backend.rs`, `src/spotify/client.rs`, `src/spotify/model.rs`, `src/ytm.rs`, `src/local_data.rs`, UI pages, security/privacy docs.
- **Tindakan:** map playback/catalog/library/search/playlist/recommendation API per provider; catat scopes, pagination, errors, IDs/URIs; tulis acceptance matrix.
- **Hasil:** capability matrix yang tidak mengarang parity.
- **Dependensi:** T-00.
- **Acceptance:** tiap requested operation memiliki provider support, unsupported reason atau NEEDS VERIFICATION; data owner ditetapkan.
- **Verifikasi:** trace request UI → backend → provider → response per operasi.

#### T-02 — Benahi local store correctness lintas platform/concurrency
- **Tujuan:** storage aman sebelum dihubungkan pada app lifecycle.
- **Status:** store/helper dibuat; Windows replacement/concurrency masih perlu verifikasi.
- **Lokasi:** `src/local_data.rs`, `src/audio_cache.rs`, `LOCAL_DATA.md`, Cargo dependencies bila sudah tersedia Windows API crate.
- **Tindakan:** verifikasi Windows atomic replacement di local store (jangan anggap `fs::rename` replace target); pastikan error tidak menghancurkan file lama dan temp cleanup; evaluasi concurrent read-modify-write set_favorite/record_listen; pilih single-owner/lock atau update API sesuai arsitektur. Periksa favorite key encoding/colon IDs.
- **Hasil:** behavior write atomic dan no lost updates sesuai concurrency contract.
- **Dependensi:** T-00/T-01.
- **Acceptance:** test old-target replace, simulated failure preservation, malformed/future version preservation, concurrent update behavior, workspace cleanup. Docs sesuai real behavior.
- **Verifikasi:** `cargo test --lib local_data::tests`, `cargo test --lib audio_cache::tests`; Windows host test; compile non-Windows target bila tersedia.

#### T-03 — Explicit provider identity dalam recommendation
- **Tujuan:** hilangkan tebakan provider berdasar bentuk ID.
- **Status:** helper `provider_of` menggunakan heuristic ID; risiko collision diketahui.
- **Lokasi:** `src/recommendation.rs`, pemanggil kelak, `src/local_data.rs`, `RECOMMENDATIONS.md`.
- **Tindakan:** pilih typed provider ID atau argumen provider yang mengikuti model existing; data/history/favorite/candidate matching selalu gunakan `(provider,id)`; migrasi aman bila format stored keys berubah (jangan buang data).
- **Hasil:** profile dan ranking provider-safe.
- **Dependensi:** T-01/T-02.
- **Acceptance:** tes ID sama dua provider tidak tercampur; Spotify URI/ID dan YTM ID yang nyata dipetakan eksplisit; backward compatibility store dicatat.
- **Verifikasi:** unit tests same-ID cross-provider, malformed key, provider prefixes/URIs, plus recommendation suite.

#### T-04 — Audit dan verifikasi playback state machine
- **Tujuan:** bukti play/pause/resume/stop/next/previous/seek/duration/state nyata.
- **Status:** app memiliki engine/audio control; seluruh acceptance belum diverifikasi pada sesi ini.
- **Lokasi:** `src/audio.rs`, `src/backend.rs`, `src/ui/playback.rs`, `src/ui/responses.rs`, Spotify playback branch bila nyata.
- **Tindakan:** tulis transition matrix command → engine/provider → response → state; telusuri generations, stale responses, errors, end-of-track, seek bounds, duration, pause clock; tambah mock/unit tests pada seam existing. Jangan stream raw Spotify audio atau bypass provider policy.
- **Hasil:** control contract jelas, stale commands tidak mengganti playback state.
- **Dependensi:** T-00/T-01.
- **Acceptance:** setiap operasi punya test deterministic, termasuk failures/end-of-track/stale generation; provider-specific constraints dilaporkan.
- **Verifikasi:** focused tests + playback integration tests mocks; manual provider test hanya bila authorised.

#### T-05 — Lengkapi queue operations dan wire reorder
- **Tujuan:** add/remove/reorder/clear/advance/repeat/shuffle/persist bekerja end-to-end.
- **Status:** core queue behavior memiliki tests; method `Queue::move_track` baru tanpa UI caller.
- **Lokasi:** `src/ui/queue.rs`, `src/ui/actions.rs`, queue menu/list in `src/ui/shell.rs`/`src/ui/pages.rs`, persistence in `src/ui/playback.rs`/`src/ui/mod.rs`.
- **Tindakan:** cari existing UI action slot untuk reorder; wire tanpa visual redesign; bila tak ada kontrol existing, jangan menambah UI tanpa keputusan, biarkan status BLOCKED dan dokumentasikan. Tambah action-to-state tests. Audit playlist fill, active index identity, session restore malformed/out-of-range.
- **Hasil:** queued reorder memengaruhi upcoming playback dan persistence tetap konsisten.
- **Dependensi:** T-04 untuk playback interaction.
- **Acceptance:** reorder callable dari existing surface; current track tetap sama; index boundary tests; restore/backward compatibility tests; no dead controls.
- **Verifikasi:** `cargo test --lib ui::queue::tests` ditambah tests caller/actions/session.

#### T-06 — Library, playlist, search per provider
- **Tujuan:** penuhi fitur yang API benar-benar sediakan, tangani page/error dengan jujur.
- **Status:** pencarian dasar dan beberapa library/playlist flows telah ada; belum diverifikasi keseluruhan. Audit awal menemukan kemungkinan Spotify pagination/truncation dan mutation routing terpisah; cek lagi source aktual.
- **Lokasi:** `src/backend.rs`, `src/spotify/client.rs`, `src/spotify/model.rs`, `src/ui/pages.rs`, `src/ui/responses.rs`, provider tests.
- **Tindakan:** audit songs/artists/albums/genres/recent/likes/saved; playlist create/edit/delete/add/remove/reorder; suggestions/history/ranking. Perbaiki pagination dan `more`/failed flags; route mutations hanya ke provider/resource ownership yang benar. Jangan menjanjikan genre/search API bila unavailable.
- **Hasil:** API/UI results match pagination and actual provider capability; errors tidak disamarkan sebagai empty success.
- **Dependensi:** T-01, auth/scopes, T-00.
- **Acceptance:** mocked page sequences cover total/next/last/empty/error; mutations URI/provider-specific; no truncation marked complete; no cross-provider IDs.
- **Verifikasi:** API mock tests, backend dispatch tests, UI response state tests.

#### T-07 — Definisikan local listening events dan implement capture
- **Tujuan:** hanya menyimpan listening event valid berdasarkan kebijakan yang jelas.
- **Status:** schema menerima event; playback belum menulis event.
- **Lokasi:** `src/ui/playback.rs`, `src/audio.rs`, event response path, `src/local_data.rs`, privacy docs.
- **Tindakan:** definisikan ambang event (mis. waktu listen bukan sekadar play-start), timestamp, paused/seek semantics, duplicate session behavior, retention/export/delete. Persist per provider identity; jangan menganggap provider history sebagai local event. Pastikan thread ownership dan errors terlihat/logged tanpa rahasia.
- **Hasil:** local records reflect actual listened duration exactly under event policy.
- **Dependensi:** T-02/T-03/T-04 dan retention/privacy decision.
- **Acceptance:** tests short play, threshold, pause, seek, track change/end, restart, failed persistence; 10k cap; no credential storage.
- **Verifikasi:** deterministic playback event tests + store roundtrip tests.

#### T-08 — Wire profile refresh dan recommendation ranking
- **Tujuan:** likes/history/library changes mengubah profile dan candidate ranking secara nyata.
- **Status:** analyze/rank pure functions ada; no caller/feed.
- **Lokasi:** `src/recommendation.rs`, existing Explore/home/discovery seam in `src/backend.rs`/`src/ui/pages.rs`, likes/history owners, `RECOMMENDATIONS.md`.
- **Tindakan:** profile dibuat dari explicit provider-qualified local events/favorites serta metadata berotoritas; batasi/cache invalidation; kandidat berasal dari provider-returned data. Pasang hanya ke existing page/feed without visual changes. Error/empty/offline handling jangan fabricate candidates.
- **Hasil:** perubahan like/history mengubah rank yang disajikan pada existing surface.
- **Dependensi:** T-03, T-06 candidate acquisition, T-07 event capture.
- **Acceptance:** fixture profile test with preference change, stable ranking, candidate dedup, no leakage across providers, no zero-signal noise, deterministic recency; existing feed calls engine and refreshes after mutations.
- **Verifikasi:** unit relevance tests + backend integration mock + UI state test.

#### T-09 — Genre/similarity signals (opsional sesuai data tersedia)
- **Tujuan:** tambahkan similar artists/albums/genre only when real metadata exists.
- **Status:** belum diimplementasikan; shared Track tidak membawa genre/acoustic features.
- **Lokasi:** provider model/client, `src/recommendation.rs`, docs.
- **Tindakan:** gunakan provider response genre/related data bila supported; jangan infer genre atau similarity dari judul. Document each signal and weights. Kalau tidak ada API/data authorized, mark BLOCKED/unsupported, jangan fabricating.
- **Hasil:** traceable recommendation signals.
- **Dependensi:** T-01/T-06/T-08.
- **Acceptance:** fixture source field proves signal, tests ranking impact, docs state tradeoffs and no Bitchord claim.
- **Verifikasi:** model deserialization tests, ranking tests, provider mock tests.

#### T-10 — Full QA, docs sync, final status
- **Tujuan:** close acceptance and release readiness without damaging unknown work.
- **Status:** targeted tests passed historically; full QA not verified; docs roadmap legacy mismatch.
- **Lokasi:** Cargo targets, Android build scripts/device matrix, all docs, git status.
- **Tindakan:** run full `cargo test --lib`, relevant integration tests, desktop build and Android build only after identifying generated-file effects; test device matrix if release scope requires. Update PRD/SRS/roadmap/testing/known issues/change log only after roadmap owner clarified. Review final diff scoped and unknown existing changes untouched. Do not claim live providers tested unless done with authorised account.
- **Hasil:** reproducible final test/build report and accurate docs.
- **Dependensi:** T-02 through T-08 done; T-09 only if supported.
- **Acceptance:** required commands pass or exact blockers listed; acceptance matrix all COMPLETED or clearly BLOCKED with owner decision; no unexplained files altered; warnings/risks recorded; final git branch/status/diff report.
- **Verifikasi:** full test/build outputs captured; final branch/status and focused diff reviewed.

### 5. Error/stop history to account for

- A test invocation using PowerShell `&&` failed at command parsing; reruns using explicit `$LASTEXITCODE` checks succeeded.
- An early Windows test used system temp path and got access denied; tests were moved to workspace-local temp dirs and focused suites then passed. Confirm helpers clean up directories.
- Initial Windows `ReplaceFileW` compile failed due typed flag mismatch; corrected to `REPLACE_FILE_FLAGS(0)` and the focused suite compiled/passed.
- `cargo fmt --check` failed because broad repository formatting diffs existed. Do not format all dirty repo files; format touched modules only and record baseline.
- Full suite/build did not run.
- Goal-state tool had stale-reference failures, so previous goal may remain active; this is tracking metadata, not proof the code is incomplete or complete.

### 6. Required checkpoint reporting

At each T-task boundary report:

```text
Task ID / status:
What inspected:
Files changed:
Implementation:
Tests/commands and exact results:
Errors and resolution:
Remaining acceptance criteria:
Next task and dependency:
```

If blocked, report exact unmet condition, evidence, and smallest owner decision needed. Continue with unrelated independent tasks only if safe.

### 7. Final report requirements

Do not stop after one task. Continue in dependency order. Final report must include:
- Completed task IDs and acceptance evidence.
- Changed files/components and what changed.
- Exact test/build commands and pass/fail/unavailable status.
- Remaining tasks and blockers, if any.
- Final branch and git status; identify staged/unstaged/untracked items, do not claim clean if not.
- Confirmation that unrelated/pre-existing files were preserved.
- Live-provider and device testing limits.

**Stop condition:** project work is finished only when all applicable acceptance criteria pass and remaining unsupported/provider-dependent items are explicitly classified with evidence. Otherwise leave those tasks NOT STARTED, IN PROGRESS, NEEDS VERIFICATION, or BLOCKED rather than marking them COMPLETED.
