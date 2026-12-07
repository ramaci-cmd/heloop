use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use serde::{Deserialize, Serialize};

const SCHEMA_VERSION: u32 = 1;
const FILE_NAME: &str = "local_music_data.json";
const MAX_HISTORY: usize = 10_000;
const MIN_LISTEN_SECONDS: f64 = 30.0;
const SHORT_TRACK_MIN_SECONDS: f64 = 10.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LocalMusicData {
    pub schema_version: u32,
    #[serde(default)]
    pub artists: BTreeMap<String, ArtistRecord>,
    #[serde(default)]
    pub albums: BTreeMap<String, AlbumRecord>,
    #[serde(default)]
    pub playlists: BTreeMap<String, PlaylistRecord>,
    #[serde(default)]
    pub users: BTreeMap<String, UserRecord>,
    #[serde(default)]
    pub history: Vec<ListeningRecord>,
    #[serde(default)]
    pub favorites: BTreeSet<String>,
    #[serde(default)]
    pub preferences: BTreeMap<String, serde_json::Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ArtistRecord {
    pub provider: String,
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AlbumRecord {
    pub provider: String,
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub artist_ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlaylistRecord {
    pub provider: String,
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub track_ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UserRecord {
    pub provider: String,
    pub id: String,
    pub display_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ListeningRecord {
    pub provider: String,
    pub track_id: String,
    pub played_at_unix: i64,
    pub listened_seconds: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoreError {
    Invalid(String),
    UnsupportedVersion(u32),
    Io(String),
    Decode(String),
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid(message) => write!(f, "invalid local music data: {message}"),
            Self::UnsupportedVersion(version) => {
                write!(f, "unsupported local music data version: {version}")
            }
            Self::Io(message) => write!(f, "local music data I/O error: {message}"),
            Self::Decode(message) => write!(f, "local music data decode error: {message}"),
        }
    }
}

impl std::error::Error for StoreError {}

impl Default for LocalMusicData {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            artists: BTreeMap::new(),
            albums: BTreeMap::new(),
            playlists: BTreeMap::new(),
            users: BTreeMap::new(),
            history: Vec::new(),
            favorites: BTreeSet::new(),
            preferences: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct LocalMusicStore {
    path: PathBuf,
}

impl LocalMusicStore {
    pub fn new(data_dir: impl AsRef<Path>) -> Self {
        Self {
            path: data_dir.as_ref().join(FILE_NAME),
        }
    }

    pub fn load(&self) -> Result<LocalMusicData, StoreError> {
        let lock = store_lock(&self.path);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        self.load_unlocked()
    }

    pub fn save(&self, data: &LocalMusicData) -> Result<(), StoreError> {
        let lock = store_lock(&self.path);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        self.save_unlocked(data)
    }

    /// Atomically load, mutate, and save under the store's per-path lock.
    pub fn update<F>(&self, mutate: F) -> Result<(), StoreError>
    where
        F: FnOnce(&mut LocalMusicData) -> Result<(), StoreError>,
    {
        let lock = store_lock(&self.path);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut data = self.load_unlocked()?;
        mutate(&mut data)?;
        self.save_unlocked(&data)
    }

    fn load_unlocked(&self) -> Result<LocalMusicData, StoreError> {
        let bytes = match fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(LocalMusicData {
                    schema_version: SCHEMA_VERSION,
                    ..Default::default()
                });
            }
            Err(error) => return Err(StoreError::Io(error.to_string())),
        };
        let mut data: LocalMusicData = serde_json::from_slice(&bytes)
            .map_err(|error| StoreError::Decode(error.to_string()))?;
        if data.schema_version > SCHEMA_VERSION {
            return Err(StoreError::UnsupportedVersion(data.schema_version));
        }
        if data.schema_version == 0 {
            data.schema_version = SCHEMA_VERSION;
        }
        validate(&data)?;
        Ok(data)
    }

    fn save_unlocked(&self, data: &LocalMusicData) -> Result<(), StoreError> {
        validate(data)?;
        if data.schema_version != SCHEMA_VERSION {
            return Err(StoreError::UnsupportedVersion(data.schema_version));
        }
        let parent = self
            .path
            .parent()
            .ok_or_else(|| StoreError::Invalid("data path has no parent".into()))?;
        fs::create_dir_all(parent).map_err(|error| StoreError::Io(error.to_string()))?;
        let bytes =
            serde_json::to_vec(data).map_err(|error| StoreError::Decode(error.to_string()))?;
        let temp = self.path.with_extension("json.tmp");
        let write_res = (|| -> std::io::Result<()> {
            {
                let mut file = File::create(&temp)?;
                file.write_all(&bytes)?;
                file.sync_all()?;
            }
            // Close the temp handle before ReplaceFileW, which requires exclusive access on Windows.
            replace_store_file(&temp, &self.path)
        })();
        if let Err(error) = write_res {
            let _ = fs::remove_file(&temp);
            return Err(StoreError::Io(error.to_string()));
        }
        Ok(())
    }

    pub fn set_favorite(
        &self,
        provider: &str,
        track_id: &str,
        favorite: bool,
    ) -> Result<(), StoreError> {
        self.set_favorites_batch(&[(provider, track_id)], favorite)
    }

    pub fn set_favorites_batch(
        &self,
        items: &[(&str, &str)],
        favorite: bool,
    ) -> Result<(), StoreError> {
        if items.is_empty() {
            return Ok(());
        }
        let mut keys = Vec::with_capacity(items.len());
        for (provider, track_id) in items {
            validate_provider(provider)?;
            validate_key(track_id, "track id")?;
            keys.push(item_key(provider, track_id));
        }
        self.update(|data| {
            for key in keys {
                if favorite {
                    data.favorites.insert(key);
                } else {
                    data.favorites.remove(&key);
                }
            }
            Ok(())
        })
    }

    pub fn record_listen(&self, record: ListeningRecord) -> Result<(), StoreError> {
        validate_provider(&record.provider)?;
        validate_key(&record.track_id, "track id")?;
        if record.played_at_unix < 0 || record.listened_seconds == 0 {
            return Err(StoreError::Invalid(
                "listening record must have a nonnegative timestamp and positive duration".into(),
            ));
        }
        self.update(|data| {
            data.history.push(record);
            if data.history.len() > MAX_HISTORY {
                data.history.drain(..data.history.len() - MAX_HISTORY);
            }
            Ok(())
        })
    }
}

#[derive(Clone, Debug, Default)]
pub struct ListenTracker {
    active: Option<ActiveListen>,
}

#[derive(Clone, Debug)]
struct ActiveListen {
    generation: u64,
    provider: String,
    track_id: String,
    duration_secs: Option<u32>,
    last_tick_secs: f64,
    active_secs: f64,
    last_unix: i64,
    recorded: bool,
}

impl ListenTracker {
    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }

    pub fn threshold_seconds(duration_secs: Option<u32>) -> f64 {
        match duration_secs {
            Some(d) if d > 0 && d < 60 => (d as f64 * 0.5).max(SHORT_TRACK_MIN_SECONDS),
            _ => MIN_LISTEN_SECONDS,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn tick(
        &mut self,
        generation: u64,
        provider: &str,
        track_id: &str,
        playing: bool,
        duration_secs: Option<u32>,
        now_secs: f64,
        now_unix: i64,
    ) -> Option<ListeningRecord> {
        if generation == 0 || provider.trim().is_empty() || track_id.trim().is_empty() {
            return self.flush();
        }

        let mut finished = None;
        if self.active.as_ref().is_some_and(|a| a.generation != generation) {
            finished = self.flush();
        }

        let session = self.active.get_or_insert_with(|| ActiveListen {
            generation,
            provider: provider.to_owned(),
            track_id: track_id.to_owned(),
            duration_secs,
            last_tick_secs: now_secs,
            active_secs: 0.0,
            last_unix: now_unix.max(0),
            recorded: false,
        });

        if session.duration_secs.is_none() {
            session.duration_secs = duration_secs;
        }
        if playing {
            let dt = (now_secs - session.last_tick_secs).clamp(0.0, 2.0);
            session.active_secs += dt;
        }
        session.last_tick_secs = now_secs;
        session.last_unix = now_unix.max(0);

        if !session.recorded && session.active_secs >= Self::threshold_seconds(session.duration_secs) {
            session.recorded = true;
            return Some(ListeningRecord {
                provider: session.provider.clone(),
                track_id: session.track_id.clone(),
                played_at_unix: session.last_unix,
                listened_seconds: session.active_secs.round().max(1.0) as u32,
            });
        }
        finished
    }

    pub fn flush(&mut self) -> Option<ListeningRecord> {
        let session = self.active.take()?;
        if !session.recorded && session.active_secs >= Self::threshold_seconds(session.duration_secs) {
            return Some(ListeningRecord {
                provider: session.provider,
                track_id: session.track_id,
                played_at_unix: session.last_unix,
                listened_seconds: session.active_secs.round().max(1.0) as u32,
            });
        }
        None
    }
}

fn store_lock(path: &Path) -> Arc<Mutex<()>> {
    static LOCKS: OnceLock<Mutex<BTreeMap<PathBuf, Arc<Mutex<()>>>>> = OnceLock::new();
    // Canonicalize the parent dir (not the file itself) so threads racing on initial
    // file creation still hash to the exact same mutex key on Windows.
    let key = match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => fs::canonicalize(parent)
            .map(|p| p.join(name))
            .unwrap_or_else(|_| path.to_path_buf()),
        _ => path.to_path_buf(),
    };
    let map = LOCKS.get_or_init(|| Mutex::new(BTreeMap::new()));
    let mut guard = map.lock().unwrap_or_else(|e| e.into_inner());
    guard
        .entry(key)
        .or_insert_with(|| Arc::new(Mutex::new(())))
        .clone()
}

fn replace_store_file(tmp: &Path, target: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::{
            MoveFileExW, ReplaceFileW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
            REPLACE_FILE_FLAGS,
        };

        let tmp_wide: Vec<u16> = tmp.as_os_str().encode_wide().chain(Some(0)).collect();
        let target_wide: Vec<u16> = target.as_os_str().encode_wide().chain(Some(0)).collect();
        if target.exists() {
            unsafe {
                ReplaceFileW(
                    PCWSTR(target_wide.as_ptr()),
                    PCWSTR(tmp_wide.as_ptr()),
                    PCWSTR::null(),
                    REPLACE_FILE_FLAGS(0),
                    None,
                    None,
                )
            }
            .map_err(std::io::Error::other)
        } else {
            unsafe {
                MoveFileExW(
                    PCWSTR(tmp_wide.as_ptr()),
                    PCWSTR(target_wide.as_ptr()),
                    MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
                )
            }
            .map_err(std::io::Error::other)
        }
    }
    #[cfg(not(windows))]
    {
        fs::rename(tmp, target)
    }
}

fn item_key(provider: &str, id: &str) -> String {
    format!("{provider}:{id}")
}

fn validate_provider(value: &str) -> Result<(), StoreError> {
    validate_key(value, "provider")?;
    if value.contains(':') {
        return Err(StoreError::Invalid(
            "provider must not contain ':'".into(),
        ));
    }
    Ok(())
}

fn validate_key(value: &str, label: &str) -> Result<(), StoreError> {
    let value = value.trim();
    if value.is_empty() || value.len() > 512 || value.chars().any(char::is_control) {
        return Err(StoreError::Invalid(format!(
            "{label} is empty, too long, or contains control characters"
        )));
    }
    Ok(())
}

fn validate(data: &LocalMusicData) -> Result<(), StoreError> {
    if data.history.len() > MAX_HISTORY {
        return Err(StoreError::Invalid(
            "listening history exceeds the retention limit".into(),
        ));
    }
    for key in &data.favorites {
        let Some((provider, id)) = key.split_once(':') else {
            return Err(StoreError::Invalid(
                "favorite key must be in provider:id form".into(),
            ));
        };
        validate_provider(provider)?;
        validate_key(id, "favorite id")?;
    }
    for record in &data.history {
        validate_provider(&record.provider)?;
        validate_key(&record.track_id, "track id")?;
        if record.played_at_unix < 0 || record.listened_seconds == 0 {
            return Err(StoreError::Invalid("invalid listening record".into()));
        }
    }
    for artist in data.artists.values() {
        validate_provider(&artist.provider)?;
        validate_key(&artist.id, "artist id")?;
        validate_key(&artist.name, "artist name")?;
    }
    for album in data.albums.values() {
        validate_provider(&album.provider)?;
        validate_key(&album.id, "album id")?;
        validate_key(&album.title, "album title")?;
    }
    for playlist in data.playlists.values() {
        validate_provider(&playlist.provider)?;
        validate_key(&playlist.id, "playlist id")?;
        validate_key(&playlist.title, "playlist title")?;
        for id in &playlist.track_ids {
            validate_key(id, "playlist track id")?;
        }
    }
    for user in data.users.values() {
        validate_provider(&user.provider)?;
        validate_key(&user.id, "user id")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let path = std::env::current_dir().unwrap().join(format!(
                ".heloop-local-store-test-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn round_trip_and_provider_scoped_favorites() {
        let dir = TempDir::new();
        let store = LocalMusicStore::new(dir.path());
        store.set_favorite("ytmusic", "track-a", true).unwrap();
        store.set_favorite("spotify", "spotify:track:track-a", true).unwrap();
        store
            .record_listen(ListeningRecord {
                provider: "ytmusic".into(),
                track_id: "track-a".into(),
                played_at_unix: 1,
                listened_seconds: 45,
            })
            .unwrap();
        let data = store.load().unwrap();
        assert_eq!(data.schema_version, SCHEMA_VERSION);
        assert_eq!(data.favorites.len(), 2);
        assert!(data.favorites.contains("spotify:spotify:track:track-a"));
        assert_eq!(data.history.len(), 1);
    }

    #[test]
    fn rejects_invalid_and_future_schema_without_rewriting_file() {
        let dir = TempDir::new();
        let store = LocalMusicStore::new(dir.path());
        assert!(
            store
                .record_listen(ListeningRecord {
                    provider: "".into(),
                    track_id: "x".into(),
                    played_at_unix: 1,
                    listened_seconds: 10
                })
                .is_err()
        );
        assert!(store.set_favorite("bad:provider", "track", true).is_err());
        let mut bad_fav = LocalMusicData::default();
        bad_fav.favorites.insert("no-colon".into());
        assert!(store.save(&bad_fav).is_err());

        fs::write(dir.path().join(FILE_NAME), br#"{"schema_version":99}"#).unwrap();
        assert_eq!(store.load(), Err(StoreError::UnsupportedVersion(99)));
        assert_eq!(
            fs::read(dir.path().join(FILE_NAME)).unwrap(),
            br#"{"schema_version":99}"#
        );
    }

    #[test]
    fn replaces_existing_target_and_preserves_old_on_temp_failure() {
        let dir = TempDir::new();
        let store = LocalMusicStore::new(dir.path());
        store.set_favorite("ytmusic", "first", true).unwrap();
        store.set_favorite("ytmusic", "second", true).unwrap();
        let saved = fs::read(dir.path().join(FILE_NAME)).unwrap();
        assert!(!dir.path().join("local_music_data.json.tmp").exists());

        // Block temp file creation with a directory of the same name.
        fs::create_dir(dir.path().join("local_music_data.json.tmp")).unwrap();
        assert!(store.set_favorite("ytmusic", "third", true).is_err());
        assert_eq!(fs::read(dir.path().join(FILE_NAME)).unwrap(), saved);
    }

    #[test]
    fn concurrent_updates_do_not_lose_writes() {
        let dir = TempDir::new();
        std::thread::scope(|scope| {
            for i in 0..8 {
                let path = dir.path().to_path_buf();
                scope.spawn(move || {
                    let store = LocalMusicStore::new(path);
                    store
                        .set_favorite("spotify", &format!("track-{i}"), true)
                        .unwrap();
                    store
                        .record_listen(ListeningRecord {
                            provider: "spotify".into(),
                            track_id: format!("track-{i}"),
                            played_at_unix: 100 + i as i64,
                            listened_seconds: 30,
                        })
                        .unwrap();
                });
            }
        });
        let data = LocalMusicStore::new(dir.path()).load().unwrap();
        assert_eq!(data.favorites.len(), 8);
        assert_eq!(data.history.len(), 8);
    }

    #[test]
    fn malformed_store_is_reported_not_silently_discarded() {
        let dir = TempDir::new();
        fs::write(dir.path().join(FILE_NAME), b"not json").unwrap();
        assert!(matches!(
            LocalMusicStore::new(dir.path()).load(),
            Err(StoreError::Decode(_))
        ));
    }

    #[test]
    fn listen_tracker_enforces_threshold_pause_and_dedup() {
        let mut tracker = ListenTracker::default();
        // Short 5s play followed by track switch: not recorded.
        for s in 0..5 {
            assert!(tracker.tick(1, "ytmusic", "short", true, Some(180), s as f64, 1000 + s).is_none());
        }
        // Switch to generation 2: short play did not meet 30s threshold.
        assert!(tracker.tick(2, "spotify", "song-b", true, Some(180), 5.0, 1005).is_none());

        // Pause for 40s: active_secs does not advance.
        assert!(tracker.tick(2, "spotify", "song-b", false, Some(180), 45.0, 1045).is_none());
        // Resume and play 30s in 1s ticks.
        let mut emitted = Vec::new();
        for s in 46..=76 {
            if let Some(rec) = tracker.tick(2, "spotify", "song-b", true, Some(180), s as f64, 1000 + s) {
                emitted.push(rec);
            }
        }
        assert_eq!(emitted.len(), 1);
        assert_eq!(emitted[0].provider, "spotify");
        assert_eq!(emitted[0].track_id, "song-b");
        assert!(emitted[0].listened_seconds >= 30);

        // Further ticks in same generation do not duplicate.
        assert!(tracker.tick(2, "spotify", "song-b", true, Some(180), 77.0, 1077).is_none());
        assert!(tracker.flush().is_none());
    }

    #[test]
    fn listen_tracker_handles_short_tracks_seeks_and_restarts() {
        let mut tracker = ListenTracker::default();
        // Short 24s track -> threshold is max(12.0, 10.0) = 12s.
        assert_eq!(ListenTracker::threshold_seconds(Some(24)), 12.0);
        // Very short 10s track -> floor is 10s.
        assert_eq!(ListenTracker::threshold_seconds(Some(10)), 10.0);

        // Large time jump (e.g. seek/sleep) is clamped to 2.0s per tick so seeks cannot spoof 30s.
        assert!(tracker.tick(1, "ytmusic", "short-24", true, Some(24), 0.0, 2000).is_none());
        assert!(tracker.tick(1, "ytmusic", "short-24", true, Some(24), 50.0, 2050).is_none());
        // Advance 10 more 1s ticks (total 12s active).
        let mut got = None;
        for step in 1..=10 {
            if let Some(rec) = tracker.tick(1, "ytmusic", "short-24", true, Some(24), 50.0 + step as f64, 2050 + step) {
                got = Some(rec);
            }
        }
        let rec = got.expect("short track should record after 12s active play");
        assert_eq!(rec.track_id, "short-24");

        // Restarting the same track in a new generation records a fresh listen once threshold is met.
        assert!(tracker.tick(2, "ytmusic", "short-24", true, Some(24), 70.0, 2070).is_none());
        let mut second = None;
        for step in 1..=12 {
            if let Some(rec) = tracker.tick(2, "ytmusic", "short-24", true, Some(24), 70.0 + step as f64, 2070 + step) {
                second = Some(rec);
            }
        }
        assert!(second.is_some());
    }

    #[test]
    fn history_is_capped_at_retention_limit() {
        let dir = TempDir::new();
        let store = LocalMusicStore::new(dir.path());
        let mut data = LocalMusicData::default();
        data.history = (0..MAX_HISTORY)
            .map(|i| ListeningRecord {
                provider: "ytmusic".into(),
                track_id: format!("t-{i}"),
                played_at_unix: i as i64,
                listened_seconds: 30,
            })
            .collect();
        store.save(&data).unwrap();
        store
            .record_listen(ListeningRecord {
                provider: "ytmusic".into(),
                track_id: "newest".into(),
                played_at_unix: 999_999,
                listened_seconds: 40,
            })
            .unwrap();
        let loaded = store.load().unwrap();
        assert_eq!(loaded.history.len(), MAX_HISTORY);
        assert_eq!(loaded.history.first().unwrap().track_id, "t-1");
        assert_eq!(loaded.history.last().unwrap().track_id, "newest");
    }

    #[test]
    fn batch_favorites_updates_atomically_and_rejects_invalid_input() {
        let dir = TempDir::new();
        let store = LocalMusicStore::new(dir.path());
        store
            .set_favorites_batch(&[("ytmusic", "a"), ("spotify", "b")], true)
            .unwrap();
        assert_eq!(store.load().unwrap().favorites.len(), 2);
        // Invalid item rejects the whole batch without mutating existing data.
        assert!(store.set_favorites_batch(&[("ytmusic", "c"), ("bad:p", "d")], true).is_err());
        assert_eq!(store.load().unwrap().favorites.len(), 2);
        store.set_favorites_batch(&[("ytmusic", "a")], false).unwrap();
        assert_eq!(store.load().unwrap().favorites.len(), 1);
    }
}
