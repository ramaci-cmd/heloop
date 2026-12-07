# Local data and provider boundaries

NotMusic uses provider-owned APIs for remote catalog, account profile, library, playlists and personalized feeds. It does not create a cloud music database. Spotify catalog/control operations remain separate from audio streaming; a Spotify API track is not treated as a locally playable stream.

## Local provider-neutral store

`src/local_data.rs` defines a versioned JSON store (`local_music_data.json`) under the application data directory. It can hold provider-qualified artist/album/playlist/user metadata, local listening records, provider-scoped favorite references and user preference values. Active playback populates listening records via `ListenTracker` (30s active listening threshold, or 50% with a 10s floor for tracks under 60s), and confirmed like/unlike responses update provider-scoped favorites. Existing account likes/history remain provider-owned; no new UI surface was added.

`LocalMusicStore::save` validates records, writes a sibling temporary file and replaces the store using `ReplaceFileW` / `MoveFileExW` on Windows (`rename` on other targets), removing the temporary file on failure. `LocalMusicStore::update`, `set_favorite`, and `record_listen` serialize read-modify-write per store path via an in-process mutex so concurrent callers do not lose updates. A newer schema is rejected without rewriting the file. The store is bounded to 10,000 listening records. Favorites use `provider:id` keys (where `provider` cannot contain `:`). It does not store access tokens, cookies, or audio URLs.

## Audio cache index durability

The audio cache writes its JSON index through a temporary sibling file and replaces the existing index only after the new bytes are written. Windows uses the filesystem replace API because `std::fs::rename` does not replace an existing destination there. Replacement failure leaves the prior index intact and removes the temporary file where possible. Cache audio files and cache metadata remain disposable and are not the source of truth for provider catalog data.

## Not implemented

- No remote REST service or server database was added. The existing backend is an in-process request/response dispatcher.
- No automatic syncing of user/account records between devices was added.
- Local store entities (artists/albums/playlists/users) are not yet populated from remote data or exposed in a dedicated local library UI.
- Provider API coverage depends on the configured service, account scopes and service availability; unsupported operations return provider errors rather than fake data.

Verification: `cargo test --lib local_data::tests` and `cargo test --lib audio_cache::tests`. Tests create their temporary files under the workspace because this Windows runner denies access to its system temporary directory.

Rollback: remove `src/local_data.rs` and its module declaration if no data file is created; the cache-index change reads the existing `index.json` format and requires no migration. Existing `index.json` remains readable.

Data written to `local_music_data.json` should not be deleted during rollback.

## Privacy and platform notes

The local store contains user activity and favorites. It should remain inside the application data directory and must not be logged. Before wiring account-linked data, confirm whether provider IDs can be treated as personal data, how export/retention should work, and whether Android/iOS backup should include it. Credential material remains the responsibility of `src/vault.rs`.

The atomic index replacement uses platform-appropriate replace semantics on Windows and rename on other targets. Filesystem durability still depends on the OS and storage device.