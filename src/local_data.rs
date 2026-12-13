use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use serde::{Deserialize, Serialize};

const SCHEMA_VERSION: u32 = 1;
const FILE_NAME: &str = "local_music_data.json";
const MAX_HISTORY: usize = 10_000;
const MAX_IMPORTED_HISTORY: usize = 10_000;
const MIN_VALID_LISTEN_SECONDS: f64 = 3.0;

pub fn is_yt_video_id(id: &str) -> bool {
    id.len() == 11 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub fn is_legacy_thumb_url(url: &str) -> bool {
    url.trim().is_empty()
        || url.contains("i.ytimg.com/vi/")
        || ((url.contains("googleusercontent.com") || url.contains("ggpht.com"))
            && url.rfind('=').is_some_and(|i| !url[i + 1..].contains("rw")))
}

fn is_unresolved_title(title: Option<&str>, track_id: &str) -> bool {
    title.is_none_or(|t| t.trim().is_empty() || t.trim() == track_id)
}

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
    #[serde(default)]
    pub completed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumb_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_secs: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_position_secs: Option<u32>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub after_transition: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub imported: bool,
}

impl ListeningRecord {
    pub fn simple(
        provider: impl Into<String>,
        track_id: impl Into<String>,
        played_at_unix: i64,
        listened_seconds: u32,
        completed: bool,
    ) -> Self {
        Self {
            provider: provider.into(),
            track_id: track_id.into(),
            played_at_unix,
            listened_seconds,
            completed,
            title: None,
            artist: None,
            album: None,
            thumb_url: None,
            duration_secs: None,
            last_position_secs: None,
            after_transition: false,
            imported: false,
        }
    }
}

/// Exact local playback records only (excludes remote-imported records so they never
/// distort recommendations, skip-rate penalties, True Favorites, or resume positions).
pub fn exact_history(history: &[ListeningRecord]) -> impl Iterator<Item = &ListeningRecord> {
    history.iter().filter(|r| !r.imported)
}

pub fn trim_history_quotas(history: &mut Vec<ListeningRecord>) {
    let mut local_count = history.iter().filter(|r| !r.imported).count();
    let mut imported_count = history.len() - local_count;
    if local_count <= MAX_HISTORY && imported_count <= MAX_IMPORTED_HISTORY {
        return;
    }
    history.retain(|r| {
        if r.imported {
            if imported_count > MAX_IMPORTED_HISTORY {
                imported_count -= 1;
                false
            } else {
                true
            }
        } else if local_count > MAX_HISTORY {
            local_count -= 1;
            false
        } else {
            true
        }
    });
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

impl LocalMusicData {
    pub fn normalize_legacy_records(&mut self) -> bool {
        let mut changed = false;
        for rec in &mut self.history {
            if rec.title.as_deref().is_some_and(|t| t.trim().is_empty()) {
                rec.title = None;
                changed = true;
            }
            if rec.artist.as_deref().is_some_and(|a| a.trim().is_empty()) {
                rec.artist = None;
                changed = true;
            }
            if let Some(u) = rec.thumb_url.as_deref() {
                if is_legacy_thumb_url(u) {
                    let trimmed = u.trim();
                    if trimmed.is_empty() {
                        if rec.provider == "ytmusic" && is_yt_video_id(&rec.track_id) {
                            rec.thumb_url = Some(format!(
                                "https://i.ytimg.com/vi_webp/{}/mqdefault.webp",
                                rec.track_id
                            ));
                        } else {
                            rec.thumb_url = None;
                        }
                        changed = true;
                    } else {
                        let upgraded = crate::model::sized(trimmed, 120);
                        if upgraded != u {
                            rec.thumb_url = Some(upgraded);
                            changed = true;
                        }
                    }
                }
            } else if rec.provider == "ytmusic" && is_yt_video_id(&rec.track_id) {
                rec.thumb_url = Some(format!(
                    "https://i.ytimg.com/vi_webp/{}/mqdefault.webp",
                    rec.track_id
                ));
                changed = true;
            }
        }
        changed
    }
}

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

    pub fn refresh_legacy_records(&self) -> Result<LocalMusicData, StoreError> {
        let lock = store_lock(&self.path);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut data = self.load_unlocked()?;
        if data.normalize_legacy_records() && self.path.exists() {
            self.save_unlocked(&data)?;
        }
        Ok(data)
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
            trim_history_quotas(&mut data.history);
            Ok(())
        })
    }

    pub fn import_remote_records(
        &self,
        incoming: Vec<ListeningRecord>,
    ) -> Result<ImportOutcome, StoreError> {
        let mut outcome = ImportOutcome::default();
        let incoming_len = incoming.len();
        self.update(|data| {
            for mut inc in incoming {
                inc.imported = true;
                if validate_provider(&inc.provider).is_err()
                    || validate_key(&inc.track_id, "track id").is_err()
                    || inc.played_at_unix < 0
                    || inc.listened_seconds == 0
                {
                    continue;
                }

                // Layer 1: exact match against existing imported records (prevents re-sync duplicates).
                let dup_imported = data.history.iter().any(|r| {
                    r.imported
                        && r.provider == inc.provider
                        && r.track_id == inc.track_id
                        && r.played_at_unix == inc.played_at_unix
                });
                if dup_imported {
                    outcome.overlap_count += 1;
                    continue;
                }

                // Layer 2: interval overlap against exact local records [start - margin, end + margin].
                let margin = inc.duration_secs.unwrap_or(inc.listened_seconds).max(60) as i64;
                let dup_local = exact_history(&data.history).any(|loc| {
                    let same_track = loc.track_id == inc.track_id
                        || (loc.title.is_some()
                            && inc.title.is_some()
                            && loc.title.as_deref().map(str::trim).map(str::to_lowercase)
                                == inc.title.as_deref().map(str::trim).map(str::to_lowercase)
                            && loc.artist.as_deref().map(str::trim).map(str::to_lowercase)
                                == inc.artist.as_deref().map(str::trim).map(str::to_lowercase));
                    if !same_track {
                        return false;
                    }
                    let loc_end = loc.played_at_unix;
                    let loc_start = loc.played_at_unix - loc.listened_seconds as i64;
                    inc.played_at_unix >= loc_start - margin
                        && inc.played_at_unix <= loc_end + margin
                });
                if dup_local {
                    outcome.overlap_count += 1;
                    continue;
                }

                data.history.push(inc);
                outcome.added += 1;
            }

            if outcome.added > 0 {
                data.history.sort_by_key(|r| r.played_at_unix);
                trim_history_quotas(&mut data.history);
            }
            outcome.possible_gap = incoming_len >= 50 && outcome.overlap_count == 0 && outcome.added > 0;
            outcome.history = data.history.clone();
            Ok(())
        })?;
        Ok(outcome)
    }

    pub fn patch_history_metadata(
        &self,
        resolved: &[(String, TrackMeta)],
    ) -> Result<Vec<ListeningRecord>, StoreError> {
        let lock = store_lock(&self.path);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut data = self.load_unlocked()?;
        let mut changed = false;
        for rec in &mut data.history {
            if let Some((_, meta)) = resolved.iter().find(|(id, _)| id == &rec.track_id) {
                if is_unresolved_title(rec.title.as_deref(), &rec.track_id)
                    && let Some(t) = meta.title.as_deref().map(str::trim)
                    && !t.is_empty()
                    && t != rec.track_id
                {
                    rec.title = Some(t.to_owned());
                    changed = true;
                }
                if rec.artist.as_deref().is_none_or(|a| a.trim().is_empty())
                    && let Some(a) = meta.artist.as_deref().map(str::trim)
                    && !a.is_empty()
                {
                    rec.artist = Some(a.to_owned());
                    changed = true;
                }
                if rec.album.is_none()
                    && let Some(album) = meta.album.as_deref().map(str::trim)
                    && !album.is_empty()
                {
                    rec.album = Some(album.to_owned());
                    changed = true;
                }
                if rec.thumb_url.as_deref().is_none_or(is_legacy_thumb_url)
                    && let Some(u) = meta.thumb_url.as_deref().map(str::trim)
                    && !u.is_empty()
                {
                    let normalized = crate::model::sized(u, 120);
                    if rec.thumb_url.as_deref() != Some(normalized.as_str()) {
                        rec.thumb_url = Some(normalized);
                        changed = true;
                    }
                }
                if rec.duration_secs.is_none() && meta.duration_secs.is_some() {
                    rec.duration_secs = meta.duration_secs;
                    changed = true;
                }
            }
        }
        changed |= data.normalize_legacy_records();
        if changed && self.path.exists() {
            self.save_unlocked(&data)?;
        }
        Ok(data.history)
    }
}

#[derive(Clone, Debug, Default)]
pub struct ImportOutcome {
    pub added: usize,
    pub overlap_count: usize,
    pub possible_gap: bool,
    pub history: Vec<ListeningRecord>,
}

#[derive(Clone, Debug, Default)]
pub struct TrackMeta {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub thumb_url: Option<String>,
    pub duration_secs: Option<u32>,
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
    meta: TrackMeta,
    last_tick_secs: f64,
    active_secs: f64,
    last_unix: i64,
    last_position_secs: Option<u32>,
    after_transition: bool,
}

impl ListenTracker {
    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }

    pub fn completion_threshold_seconds(duration_secs: Option<u32>) -> f64 {
        match duration_secs {
            Some(d) if d > 0 => (d as f64 * 0.5).max(MIN_VALID_LISTEN_SECONDS + 0.1),
            _ => MIN_VALID_LISTEN_SECONDS + 0.1,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn tick(
        &mut self,
        generation: u64,
        provider: &str,
        track_id: &str,
        playing: bool,
        meta: TrackMeta,
        position_secs: Option<u32>,
        after_transition: bool,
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
            meta: meta.clone(),
            last_tick_secs: now_secs,
            active_secs: 0.0,
            last_unix: now_unix.max(0),
            last_position_secs: position_secs,
            after_transition,
        });

        if session.meta.duration_secs.is_none() {
            session.meta.duration_secs = meta.duration_secs;
        }
        if (session.meta.title.is_none()
            || session.meta.title.as_deref() == Some(track_id))
            && meta.title.is_some()
        {
            session.meta.title = meta.title;
        }
        if session.meta.artist.as_deref().is_none_or(|a| a.trim().is_empty()) && meta.artist.is_some() {
            session.meta.artist = meta.artist;
        }
        if session.meta.album.is_none() {
            session.meta.album = meta.album;
        }
        if session.meta.thumb_url.is_none() {
            session.meta.thumb_url = meta.thumb_url;
        }
        if playing {
            let dt_wall = (now_secs - session.last_tick_secs).max(0.0);
            // When minimized or in tray, UI repaints drop to ~0.25 FPS (4s+ per tick).
            // Allow the full wall delta when audio position advanced in lockstep, while
            // still clamping seeks (dp >> dt_wall) and system sleep (dt_wall >> dp).
            let dt = match (position_secs, session.last_position_secs) {
                (Some(pos), Some(prev)) if pos > prev => {
                    let dp = (pos - prev) as f64;
                    if (dt_wall - dp).abs() <= 2.5 {
                        dt_wall
                    } else {
                        dt_wall.clamp(0.0, 2.0)
                    }
                }
                _ => dt_wall.clamp(0.0, 2.0),
            };
            session.active_secs += dt;
            if let Some(pos) = position_secs {
                session.last_position_secs = Some(pos);
            }
        }
        session.last_tick_secs = now_secs;
        session.last_unix = now_unix.max(0);
        finished
    }

    /// Natural end of track (`Finished` / `Ending` / `Transitioned`).
    /// Counts as `completed = true` only if `active_secs > 3.0` AND at least 50% of known duration
    /// was actually listened to (prevents seeking to the last 2 seconds from counting as a full play).
    pub fn finish_current(&mut self, generation: u64) -> Option<ListeningRecord> {
        if self.active.as_ref().is_some_and(|a| a.generation == generation) {
            let session = self.active.take()?;
            return Self::finalize(session, true);
        }
        None
    }

    /// Manual skip, track switch, or app exit.
    pub fn flush(&mut self) -> Option<ListeningRecord> {
        let session = self.active.take()?;
        Self::finalize(session, false)
    }

    fn finalize(session: ActiveListen, natural_end: bool) -> Option<ListeningRecord> {
        // Ignore accidental taps / instant skips within the first 3 seconds.
        if session.active_secs <= MIN_VALID_LISTEN_SECONDS {
            return None;
        }
        let completed = natural_end
            && session.active_secs >= Self::completion_threshold_seconds(session.meta.duration_secs);
        let listened_seconds = session.active_secs.round().max(1.0) as u32;
        let last_position_secs = if completed {
            None
        } else {
            session.last_position_secs.filter(|&p| p > 0)
        };
        Some(ListeningRecord {
            provider: session.provider,
            track_id: session.track_id,
            played_at_unix: session.last_unix,
            listened_seconds,
            completed,
            title: session.meta.title,
            artist: session.meta.artist,
            album: session.meta.album,
            thumb_url: session.meta.thumb_url,
            duration_secs: session.meta.duration_secs,
            last_position_secs,
            after_transition: session.after_transition,
            imported: false,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TrackStat {
    pub provider: String,
    pub track_id: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub thumb_url: Option<String>,
    pub duration_secs: Option<u32>,
    pub full_plays: u32,
    pub partial_plays: u32,
    pub total_seconds: u64,
}

impl TrackStat {
    pub fn completion_rate(&self) -> f32 {
        let total = self.full_plays + self.partial_plays;
        if total == 0 {
            0.0
        } else {
            self.full_plays as f32 / total as f32
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ArtistStat {
    pub name: String,
    pub full_plays: u32,
    pub partial_plays: u32,
    pub total_seconds: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum HistoryScope {
    #[default]
    HeloopOnly,
    Combined,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MonthlyReport {
    pub year: i32,
    pub month: u8,
    pub total_seconds: u64,
    pub heloop_seconds: u64,
    pub external_seconds: u64,
    pub heloop_plays: u32,
    pub external_plays: u32,
    pub prev_month_seconds: u64,
    pub full_plays: u32,
    pub partial_plays: u32,
    pub active_days: u32,
    pub longest_streak_days: u32,
    pub peak_hour: Option<u8>,
    pub hour_buckets: [u64; 24],
    pub top_tracks: Vec<TrackStat>,
    pub true_favorites: Vec<TrackStat>,
    pub frequently_skipped: Vec<TrackStat>,
    pub top_artists: Vec<ArtistStat>,
}

impl MonthlyReport {
    pub fn listening_persona(&self) -> &'static str {
        let Some(hour) = self.peak_hour else {
            return "Listener";
        };
        match hour {
            5..=11 => "Morning Listener",
            12..=16 => "Afternoon Listener",
            17..=20 => "Evening Listener",
            _ => "Night Owl",
        }
    }
}

/// Local timezone offset in seconds (positive = east of UTC).
pub fn local_utc_offset_secs() -> i64 {
    #[cfg(windows)]
    {
        #[repr(C)]
        struct Tm {
            tm_sec: i32,
            tm_min: i32,
            tm_hour: i32,
            tm_mday: i32,
            tm_mon: i32,
            tm_year: i32,
            tm_wday: i32,
            tm_yday: i32,
            tm_isdst: i32,
        }
        unsafe extern "C" {
            fn _localtime64_s(tm: *mut Tm, time: *const i64) -> i32;
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        let mut tm = std::mem::MaybeUninit::<Tm>::uninit();
        let rc = unsafe { _localtime64_s(tm.as_mut_ptr(), &now) };
        if rc == 0 {
            let tm = unsafe { tm.assume_init() };
            let local_days = days_from_civil(tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday);
            let local_secs = local_days * 86_400
                + tm.tm_hour as i64 * 3600
                + tm.tm_min as i64 * 60
                + tm.tm_sec as i64;
            return local_secs - now;
        }
    }
    0
}

fn days_from_civil(y: i32, m: i32, d: i32) -> i64 {
    let y = y as i64 - if m <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (m as i64 + if m > 2 { -3 } else { 9 }) + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Howard Hinnant civil-from-days: converts Unix seconds + offset to `(year, month, day, hour, minute)`.
pub fn unix_to_ymdh(unix_secs: i64, offset_secs: i64) -> (i32, u8, u8, u8, u8) {
    let adjusted = unix_secs.saturating_add(offset_secs);
    let days = adjusted.div_euclid(86_400);
    let rem = adjusted.rem_euclid(86_400);
    let hour = (rem / 3600) as u8;
    let minute = ((rem % 3600) / 60) as u8;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = (y + if m <= 2 { 1 } else { 0 }) as i32;
    (year, m as u8, d as u8, hour, minute)
}

pub fn available_months(history: &[ListeningRecord], offset_secs: i64, now_unix: i64) -> Vec<(i32, u8)> {
    let mut set = BTreeSet::new();
    let (cur_y, cur_m, _, _, _) = unix_to_ymdh(now_unix, offset_secs);
    set.insert((cur_y, cur_m));
    for rec in history {
        if rec.played_at_unix >= 0 {
            let (y, m, _, _, _) = unix_to_ymdh(rec.played_at_unix, offset_secs);
            set.insert((y, m));
        }
    }
    set.into_iter().rev().collect()
}

pub fn parse_iso8601_unix(ts: &str) -> Option<i64> {
    // Parses RFC3339 / ISO-8601 UTC timestamps like "2026-12-11T15:30:00.123Z"
    let s = ts.trim().strip_suffix('Z')?;
    let (date, time_raw) = s.split_once('T')?;
    let mut dp = date.split('-');
    let y: i32 = dp.next()?.parse().ok()?;
    let m: i32 = dp.next()?.parse().ok()?;
    let d: i32 = dp.next()?.parse().ok()?;
    let time = time_raw.split('.').next().unwrap_or(time_raw);
    let mut tp = time.split(':');
    let hh: i64 = tp.next()?.parse().ok()?;
    let mm: i64 = tp.next()?.parse().ok()?;
    let ss: i64 = tp.next()?.parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || hh > 23 || mm > 59 || ss > 59 {
        return None;
    }
    Some(days_from_civil(y, m, d) * 86_400 + hh * 3600 + mm * 60 + ss)
}

fn new_track_stat(rec: &ListeningRecord) -> TrackStat {
    TrackStat {
        provider: rec.provider.clone(),
        track_id: rec.track_id.clone(),
        title: rec.track_id.clone(),
        artist: String::new(),
        album: None,
        thumb_url: None,
        duration_secs: None,
        full_plays: 0,
        partial_plays: 0,
        total_seconds: 0,
    }
}

fn merge_track_stat(stat: &mut TrackStat, rec: &ListeningRecord) {
    if is_unresolved_title(Some(&stat.title), &stat.track_id)
        && !is_unresolved_title(rec.title.as_deref(), &rec.track_id)
        && let Some(t) = rec.title.as_deref().map(str::trim)
    {
        stat.title = t.to_owned();
    }
    if stat.artist.trim().is_empty()
        && let Some(a) = rec.artist.as_deref().map(str::trim).filter(|s| !s.is_empty())
    {
        stat.artist = a.to_owned();
    }
    if stat.album.is_none()
        && let Some(album) = rec.album.as_deref().map(str::trim).filter(|s| !s.is_empty())
    {
        stat.album = Some(album.to_owned());
    }
    if stat.thumb_url.as_deref().is_none_or(is_legacy_thumb_url)
        && let Some(u) = rec.thumb_url.as_deref().map(str::trim).filter(|s| !s.is_empty())
    {
        let normalized = if is_legacy_thumb_url(u) {
            crate::model::sized(u, 120)
        } else {
            u.to_owned()
        };
        stat.thumb_url = Some(normalized);
    }
    if stat.duration_secs.is_none() {
        stat.duration_secs = rec.duration_secs;
    }
    if rec.completed {
        stat.full_plays += 1;
    } else {
        stat.partial_plays += 1;
    }
    stat.total_seconds += rec.listened_seconds as u64;
}

pub fn monthly_report(
    history: &[ListeningRecord],
    year: i32,
    month: u8,
    offset_secs: i64,
) -> MonthlyReport {
    monthly_report_scoped(history, year, month, offset_secs, HistoryScope::HeloopOnly)
}

pub fn monthly_report_scoped(
    history: &[ListeningRecord],
    year: i32,
    month: u8,
    offset_secs: i64,
    scope: HistoryScope,
) -> MonthlyReport {
    let (prev_y, prev_m) = if month == 1 { (year - 1, 12) } else { (year, month - 1) };
    let mut report = MonthlyReport {
        year,
        month,
        ..Default::default()
    };
    let mut active_day_set: BTreeSet<(i32, u8, u8)> = BTreeSet::new();
    let mut tracks: BTreeMap<(String, String), TrackStat> = BTreeMap::new();
    let mut exact_tracks: BTreeMap<(String, String), TrackStat> = BTreeMap::new();
    let mut artists: BTreeMap<String, ArtistStat> = BTreeMap::new();

    for rec in history {
        if rec.played_at_unix < 0 || rec.listened_seconds == 0 {
            continue;
        }
        let (y, m, d, h, _) = unix_to_ymdh(rec.played_at_unix, offset_secs);
        let in_scope = match scope {
            HistoryScope::HeloopOnly => !rec.imported,
            HistoryScope::Combined => true,
        };
        if !in_scope {
            continue;
        }
        if y == prev_y && m == prev_m {
            report.prev_month_seconds += rec.listened_seconds as u64;
            continue;
        }
        if y != year || m != month {
            continue;
        }
        let secs = rec.listened_seconds as u64;
        report.total_seconds += secs;
        if rec.imported {
            report.external_seconds += secs;
            report.external_plays += 1;
        } else {
            report.heloop_seconds += secs;
            report.heloop_plays += 1;
        }
        if rec.completed {
            report.full_plays += 1;
        } else {
            report.partial_plays += 1;
        }
        active_day_set.insert((y, m, d));
        report.hour_buckets[h as usize] += secs;

        let key = (rec.provider.clone(), rec.track_id.clone());
        let entry = tracks.entry(key).or_insert_with(|| new_track_stat(rec));
        merge_track_stat(entry, rec);

        // Track exact local stats separately so True Favorites & Frequently Skipped never use imported data.
        if !rec.imported {
            let ex = exact_tracks
                .entry((rec.provider.clone(), rec.track_id.clone()))
                .or_insert_with(|| new_track_stat(rec));
            merge_track_stat(ex, rec);
        }

        if let Some(artist_name) = rec.artist.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            let a = artists.entry(artist_name.to_owned()).or_insert_with(|| ArtistStat {
                name: artist_name.to_owned(),
                full_plays: 0,
                partial_plays: 0,
                total_seconds: 0,
            });
            if rec.completed {
                a.full_plays += 1;
            } else {
                a.partial_plays += 1;
            }
            a.total_seconds += secs;
        }
    }

    report.active_days = active_day_set.len() as u32;
    let day_nums: Vec<i64> = active_day_set
        .iter()
        .map(|&(y, m, d)| days_from_civil(y, m as i32, d as i32))
        .collect();
    let (mut best_streak, mut cur_streak) = (0u32, 0u32);
    for w in day_nums.windows(2) {
        if w[1] == w[0] + 1 {
            cur_streak += 1;
        } else {
            best_streak = best_streak.max(cur_streak + 1);
            cur_streak = 0;
        }
    }
    if !day_nums.is_empty() {
        best_streak = best_streak.max(cur_streak + 1);
    }
    report.longest_streak_days = best_streak;

    report.peak_hour = report
        .hour_buckets
        .iter()
        .enumerate()
        .filter(|&(_, &s)| s > 0)
        .max_by_key(|&(_, &s)| s)
        .map(|(h, _)| h as u8);

    let all_tracks: Vec<TrackStat> = tracks.into_values().collect();
    let mut top = all_tracks;
    top.sort_by(|a, b| {
        b.full_plays
            .cmp(&a.full_plays)
            .then_with(|| b.total_seconds.cmp(&a.total_seconds))
    });
    top.truncate(20);
    report.top_tracks = top;

    let all_exact_tracks: Vec<TrackStat> = exact_tracks.into_values().collect();
    let mut favs: Vec<TrackStat> = all_exact_tracks
        .iter()
        .filter(|t| t.full_plays >= 2)
        .cloned()
        .collect();
    favs.sort_by(|a, b| {
        b.completion_rate()
            .total_cmp(&a.completion_rate())
            .then_with(|| b.full_plays.cmp(&a.full_plays))
    });
    favs.truncate(10);
    report.true_favorites = favs;

    let mut skipped: Vec<TrackStat> = all_exact_tracks
        .into_iter()
        .filter(|t| t.partial_plays >= 2 && t.completion_rate() < 0.35)
        .collect();
    skipped.sort_by(|a, b| {
        b.partial_plays
            .cmp(&a.partial_plays)
            .then_with(|| a.completion_rate().total_cmp(&b.completion_rate()))
    });
    skipped.truncate(10);
    report.frequently_skipped = skipped;

    let mut artist_list: Vec<ArtistStat> = artists.into_values().collect();
    artist_list.sort_by(|a, b| {
        b.total_seconds
            .cmp(&a.total_seconds)
            .then_with(|| b.full_plays.cmp(&a.full_plays))
    });
    artist_list.truncate(10);
    report.top_artists = artist_list;

    report
}

/// Returns a penalty factor in `(0.25..=1.0]` for tracks with >= 2 skips and low completion rate.
/// Uses `exact_history` only so imported plays never distort skip-rate penalties.
pub fn track_skip_penalties(history: &[ListeningRecord]) -> std::collections::HashMap<(String, String), f32> {
    let mut counts: std::collections::HashMap<(String, String), (u32, u32)> = std::collections::HashMap::new();
    for rec in exact_history(history) {
        let entry = counts.entry((rec.provider.clone(), rec.track_id.clone())).or_default();
        if rec.completed {
            entry.0 += 1;
        } else {
            entry.1 += 1;
        }
    }
    let mut out = std::collections::HashMap::new();
    for (key, (full, partial)) in counts {
        let total = full + partial;
        if partial >= 2 && total >= 3 {
            let rate = full as f32 / total as f32;
            if rate < 0.35 {
                out.insert(key, (0.25 + rate).clamp(0.25, 0.75));
            }
        }
    }
    out
}

pub fn export_history_json(records: &[ListeningRecord]) -> Result<String, StoreError> {
    serde_json::to_string_pretty(records).map_err(|e| StoreError::Decode(e.to_string()))
}

pub fn export_history_csv(records: &[ListeningRecord]) -> String {
    let mut out = String::from("played_at_unix,provider,track_id,title,artist,album,completed,listened_seconds,duration_secs,last_position_secs,after_transition\n");
    for r in records {
        let esc = |s: Option<&str>| -> String {
            let v = s.unwrap_or("");
            if v.contains(',') || v.contains('"') || v.contains('\n') {
                format!("\"{}\"", v.replace('"', "\"\""))
            } else {
                v.to_owned()
            }
        };
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{},{}\n",
            r.played_at_unix,
            esc(Some(&r.provider)),
            esc(Some(&r.track_id)),
            esc(r.title.as_deref()),
            esc(r.artist.as_deref()),
            esc(r.album.as_deref()),
            r.completed,
            r.listened_seconds,
            r.duration_secs.map_or(String::new(), |d| d.to_string()),
            r.last_position_secs.map_or(String::new(), |p| p.to_string()),
            r.after_transition,
        ));
    }
    out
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
    let local_count = data.history.iter().filter(|r| !r.imported).count();
    let imported_count = data.history.len() - local_count;
    if local_count > MAX_HISTORY || imported_count > MAX_IMPORTED_HISTORY {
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
            .record_listen(ListeningRecord::simple(
                "ytmusic",
                "track-a",
                1,
                45,
                false,
            ))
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
                .record_listen(ListeningRecord::simple("", "x", 1, 10, false))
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
                        .record_listen(ListeningRecord::simple(
                            "spotify",
                            format!("track-{i}"),
                            100 + i as i64,
                            30,
                            true,
                        ))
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
    fn listen_tracker_ignores_3s_skips_and_distinguishes_full_vs_partial() {
        let mut tracker = ListenTracker::default();
        let meta = TrackMeta {
            title: Some("Song A".into()),
            artist: Some("Artist A".into()),
            album: None,
            thumb_url: None,
            duration_secs: Some(120),
        };

        // <= 3s accidental tap / instant skip: discarded on flush or generation switch.
        for s in 0..=3 {
            assert!(tracker.tick(1, "ytmusic", "accidental", true, meta.clone(), Some(s), false, s as f64, 1000 + s as i64).is_none());
        }
        assert!(tracker.tick(2, "ytmusic", "partial", true, meta.clone(), Some(0), false, 3.0, 1003).is_none());

        // > 3s (15s) then manual switch -> recorded as partial (completed = false).
        for s in 1..=15 {
            assert!(tracker.tick(2, "ytmusic", "partial", true, meta.clone(), Some(s), false, 3.0 + s as f64, 1003 + s as i64).is_none());
        }
        let partial = tracker.tick(3, "ytmusic", "full", true, meta.clone(), Some(0), false, 18.0, 1018).expect("partial >3s should emit on switch");
        assert_eq!(partial.track_id, "partial");
        assert!(!partial.completed);
        assert_eq!(partial.listened_seconds, 15);
        assert_eq!(partial.last_position_secs, Some(15));

        // Seek straight to end (only 2s listened) and natural finish -> ignored (<= 3s).
        assert!(tracker.tick(3, "ytmusic", "seeked", true, meta.clone(), Some(118), false, 19.0, 1019).is_none());
        assert!(tracker.tick(3, "ytmusic", "seeked", true, meta.clone(), Some(120), false, 21.0, 1021).is_none());
        assert!(tracker.finish_current(3).is_none());

        // Seek near end (10s listened on 120s song, < 50%) and natural finish -> partial, NOT full.
        for s in 0..=10 {
            tracker.tick(4, "ytmusic", "seeked-10s", true, meta.clone(), Some(110 + s), false, 22.0 + s as f64, 1022 + s as i64);
        }
        let not_full = tracker.finish_current(4).expect("10s should record");
        assert!(!not_full.completed);
        assert_eq!(not_full.listened_seconds, 10);

        // Full play (>= 50% active listening + natural finish) -> completed = true.
        for s in 0..=80 {
            tracker.tick(5, "ytmusic", "full-song", true, meta.clone(), Some(s), false, 35.0 + s as f64, 1035 + s as i64);
        }
        let full = tracker.finish_current(5).expect("full play should record");
        assert!(full.completed);
        assert_eq!(full.listened_seconds, 80);
        assert_eq!(full.last_position_secs, None);
    }

    #[test]
    fn listen_tracker_handles_minimized_4s_ticks_without_undercount() {
        let mut tracker = ListenTracker::default();
        let meta = TrackMeta {
            title: Some("Minimized Song".into()),
            artist: Some("Artist M".into()),
            album: None,
            thumb_url: None,
            duration_secs: Some(120),
        };
        // Simulate minimized window at 0.25 FPS (4s per tick) for 80s:
        // wall time and audio position both advance by 4s each tick.
        for step in 0..=20 {
            let secs = step * 4;
            tracker.tick(1, "ytmusic", "min-song", true, meta.clone(), Some(secs), false, secs as f64, 2000 + secs as i64);
        }
        let rec = tracker.finish_current(1).expect("minimized full play should record");
        assert!(rec.completed);
        assert_eq!(rec.listened_seconds, 80);
    }

    #[test]
    fn monthly_report_aggregates_time_streaks_and_legacy_json() {
        let legacy = br#"{"schema_version":1,"history":[{"provider":"ytmusic","track_id":"old-1","played_at_unix":1700000000,"listened_seconds":45}]}"#;
        let parsed: LocalMusicData = serde_json::from_slice(legacy).unwrap();
        assert_eq!(parsed.history.len(), 1);
        assert!(!parsed.history[0].completed);

        // Dec 2026: 2026-12-01 22:00 UTC = 1796162400, 2026-12-02 22:00 UTC = 1796248800
        let mut r1 = ListeningRecord::simple("ytmusic", "t1", 1796162400, 180, true);
        r1.title = Some("Night Song".into());
        r1.artist = Some("Artist X".into());
        let mut r2 = ListeningRecord::simple("ytmusic", "t1", 1796248800, 180, true);
        r2.title = Some("Night Song".into());
        r2.artist = Some("Artist X".into());
        let mut r3 = ListeningRecord::simple("ytmusic", "t2", 1796249000, 25, false);
        r3.title = Some("Skip Song".into());
        r3.artist = Some("Artist Y".into());

        let rep = monthly_report(&[r1, r2, r3], 2026, 12, 0);
        assert_eq!(rep.total_seconds, 385);
        assert_eq!(rep.full_plays, 2);
        assert_eq!(rep.partial_plays, 1);
        assert_eq!(rep.active_days, 2);
        assert_eq!(rep.longest_streak_days, 2);
        assert_eq!(rep.peak_hour, Some(22));
        assert_eq!(rep.listening_persona(), "Night Owl");
        assert_eq!(rep.top_tracks[0].track_id, "t1");
        assert_eq!(rep.true_favorites.len(), 1);
    }

    #[test]
    fn history_is_capped_at_retention_limit() {
        let dir = TempDir::new();
        let store = LocalMusicStore::new(dir.path());
        let mut data = LocalMusicData::default();
        data.history = (0..MAX_HISTORY)
            .map(|i| ListeningRecord::simple("ytmusic", format!("t-{i}"), i as i64, 30, false))
            .collect();
        store.save(&data).unwrap();
        store
            .record_listen(ListeningRecord::simple("ytmusic", "newest", 999_999, 40, true))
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

    #[test]
    fn import_remote_records_dedups_two_layers_and_preserves_local_quota() {
        let dir = TempDir::new();
        let store = LocalMusicStore::new(dir.path());

        // Local record from heloop: played 180s ending at t=10_000 (interval [9_820, 10_000]).
        let mut local = ListeningRecord::simple("spotify", "sp-1", 10_000, 180, true);
        local.duration_secs = Some(180);
        store.record_listen(local).unwrap();

        // Incoming Spotify sync: same track played at t=9_900 (inside local interval) + a new track at t=11_000.
        let mut dup_local = ListeningRecord::simple("spotify", "sp-1", 9_900, 180, true);
        dup_local.duration_secs = Some(180);
        let mut new_track = ListeningRecord::simple("spotify", "sp-2", 11_000, 200, true);
        new_track.duration_secs = Some(200);

        let first = store.import_remote_records(vec![dup_local, new_track.clone()]).unwrap();
        assert_eq!(first.added, 1);
        assert_eq!(first.overlap_count, 1);
        assert!(!first.possible_gap);

        // Layer 1 re-sync: importing exact same sp-2 at t=11_000 does not duplicate.
        let second = store.import_remote_records(vec![new_track]).unwrap();
        assert_eq!(second.added, 0);
        assert_eq!(second.overlap_count, 1);

        // exact_history excludes imported records.
        let data = store.load().unwrap();
        assert_eq!(data.history.len(), 2);
        assert_eq!(exact_history(&data.history).count(), 1);
    }

    #[test]
    fn parse_iso8601_unix_parses_spotify_played_at() {
        assert_eq!(parse_iso8601_unix("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_iso8601_unix("2026-12-11T15:30:00.123Z"), Some(1797003000));
        assert_eq!(parse_iso8601_unix("invalid"), None);
    }

    #[test]
    fn refresh_legacy_records_upgrades_missing_and_legacy_thumbs_only_when_needed() {
        let dir = TempDir::new();
        let store = LocalMusicStore::new(dir.path());

        // Missing store file should not be created by refresh_legacy_records.
        let empty = store.refresh_legacy_records().unwrap();
        assert!(empty.history.is_empty());
        assert!(!dir.path().join(FILE_NAME).exists());

        let mut missing_thumb = ListeningRecord::simple("ytmusic", "cIXvbbhSFiA", 1_700_000_000, 120, true);
        missing_thumb.title = Some("   ".into());
        missing_thumb.artist = Some("".into());
        let mut legacy_vi = ListeningRecord::simple("ytmusic", "dQw4w9WgXcQ", 1_700_000_100, 120, true);
        legacy_vi.thumb_url = Some("https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg".into());
        let mut legacy_cdn = ListeningRecord::simple("spotify", "sp-track-1", 1_700_000_200, 120, true);
        legacy_cdn.thumb_url = Some("https://lh3.googleusercontent.com/art=w544-h544-l90-rj".into());

        let data = LocalMusicData {
            history: vec![missing_thumb, legacy_vi, legacy_cdn],
            ..Default::default()
        };
        store.save(&data).unwrap();

        let upgraded = store.refresh_legacy_records().unwrap();
        assert_eq!(upgraded.history[0].title, None);
        assert_eq!(upgraded.history[0].artist, None);
        assert_eq!(
            upgraded.history[0].thumb_url.as_deref(),
            Some("https://i.ytimg.com/vi_webp/cIXvbbhSFiA/mqdefault.webp")
        );
        assert_eq!(
            upgraded.history[1].thumb_url.as_deref(),
            Some("https://i.ytimg.com/vi_webp/dQw4w9WgXcQ/mqdefault.webp")
        );
        assert_eq!(
            upgraded.history[2].thumb_url.as_deref(),
            Some("https://lh3.googleusercontent.com/art=w120-h120-l75-rw")
        );
        assert!(!store.load().unwrap().normalize_legacy_records());
    }

    #[test]
    fn patch_history_metadata_rejects_raw_id_titles_and_upgrades_legacy_thumbs() {
        let dir = TempDir::new();
        let store = LocalMusicStore::new(dir.path());
        let mut rec = ListeningRecord::simple("ytmusic", "cIXvbbhSFiA", 1_700_000_000, 100, true);
        rec.title = Some("cIXvbbhSFiA".into());
        rec.thumb_url = Some("https://i.ytimg.com/vi/cIXvbbhSFiA/hqdefault.jpg".into());
        store.record_listen(rec).unwrap();

        // Raw ID or whitespace title must not be accepted as a resolved title.
        let after_bad = store
            .patch_history_metadata(&[(
                "cIXvbbhSFiA".into(),
                TrackMeta {
                    title: Some("cIXvbbhSFiA".into()),
                    artist: Some("   ".into()),
                    album: None,
                    thumb_url: None,
                    duration_secs: None,
                },
            )])
            .unwrap();
        assert_eq!(after_bad[0].title.as_deref(), Some("cIXvbbhSFiA"));
        assert_eq!(after_bad[0].artist, None);
        assert_eq!(
            after_bad[0].thumb_url.as_deref(),
            Some("https://i.ytimg.com/vi_webp/cIXvbbhSFiA/mqdefault.webp")
        );

        let after_good = store
            .patch_history_metadata(&[(
                "cIXvbbhSFiA".into(),
                TrackMeta {
                    title: Some("Everything Goes On".into()),
                    artist: Some("Porter Robinson".into()),
                    album: Some("Single".into()),
                    thumb_url: Some("https://lh3.googleusercontent.com/x=w544-h544-l90-rj".into()),
                    duration_secs: Some(200),
                },
            )])
            .unwrap();
        assert_eq!(after_good[0].title.as_deref(), Some("Everything Goes On"));
        assert_eq!(after_good[0].artist.as_deref(), Some("Porter Robinson"));
        assert_eq!(after_good[0].album.as_deref(), Some("Single"));
        // Already upgraded to valid WebP vi_webp URL, so keep existing non-legacy thumb.
        assert_eq!(
            after_good[0].thumb_url.as_deref(),
            Some("https://i.ytimg.com/vi_webp/cIXvbbhSFiA/mqdefault.webp")
        );
        assert_eq!(after_good[0].duration_secs, Some(200));
    }

    #[test]
    fn monthly_report_preserves_resolved_metadata_across_top_favs_and_skipped() {
        // Dec 2026: 1796162400
        let mut fav_unresolved = ListeningRecord::simple("ytmusic", "cIXvbbhSFiA", 1796162400, 180, true);
        fav_unresolved.title = Some("cIXvbbhSFiA".into());
        fav_unresolved.thumb_url = Some("https://i.ytimg.com/vi/cIXvbbhSFiA/hqdefault.jpg".into());

        let mut fav_resolved = ListeningRecord::simple("ytmusic", "cIXvbbhSFiA", 1796162700, 180, true);
        fav_resolved.title = Some("Everything Goes On".into());
        fav_resolved.artist = Some("Porter Robinson".into());

        // Later stale record must NOT overwrite resolved title.
        let mut fav_stale_later = ListeningRecord::simple("ytmusic", "cIXvbbhSFiA", 1796163000, 180, true);
        fav_stale_later.title = Some("cIXvbbhSFiA".into());

        let mut skip_1 = ListeningRecord::simple("ytmusic", "skipTrack11", 1796163300, 20, false);
        skip_1.title = None;
        let mut skip_2 = ListeningRecord::simple("ytmusic", "skipTrack11", 1796163600, 25, false);
        skip_2.title = Some("Skipped Real Title".into());
        skip_2.artist = Some("Skip Artist".into());
        skip_2.thumb_url = Some("https://i.ytimg.com/vi/skipTrack11/hqdefault.jpg".into());

        let rep = monthly_report_scoped(
            &[fav_unresolved, fav_resolved, fav_stale_later, skip_1, skip_2],
            2026,
            12,
            0,
            HistoryScope::HeloopOnly,
        );

        assert_eq!(rep.top_tracks[0].title, "Everything Goes On");
        assert_eq!(rep.top_tracks[0].artist, "Porter Robinson");
        assert_eq!(
            rep.top_tracks[0].thumb_url.as_deref(),
            Some("https://i.ytimg.com/vi_webp/cIXvbbhSFiA/mqdefault.webp")
        );

        assert_eq!(rep.true_favorites.len(), 1);
        assert_eq!(rep.true_favorites[0].title, "Everything Goes On");
        assert_eq!(rep.true_favorites[0].artist, "Porter Robinson");
        assert_eq!(
            rep.true_favorites[0].thumb_url.as_deref(),
            Some("https://i.ytimg.com/vi_webp/cIXvbbhSFiA/mqdefault.webp")
        );

        assert_eq!(rep.frequently_skipped.len(), 1);
        assert_eq!(rep.frequently_skipped[0].title, "Skipped Real Title");
        assert_eq!(rep.frequently_skipped[0].artist, "Skip Artist");
        assert_eq!(
            rep.frequently_skipped[0].thumb_url.as_deref(),
            Some("https://i.ytimg.com/vi_webp/skipTrack11/mqdefault.webp")
        );
    }
}
