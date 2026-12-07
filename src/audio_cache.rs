//! Automatic LRU disk cache for streamed audio, keyed by `video_id`.
//!
//! Kept separate from user-saved offline downloads (`downloads.rs`):
//! - YouTube streams (Opus/AAC) are cached whole after prefetch/playback.
//! - Hi-Res lossless streams are only persisted once playback completes downloading them
//!   and their total size does not exceed `MAX_FILE_BYTES`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::hires::Info;
use crate::stream::{Format, Shared};

pub const DEFAULT_MAX_BYTES: u64 = 512 * 1024 * 1024;
/// Cap per cached file (150 MB) so one giant 192 kHz FLAC does not evict dozens of tracks.
pub const MAX_FILE_BYTES: u64 = 150 * 1024 * 1024;

#[derive(Clone, Serialize, Deserialize)]
enum CachedFormat {
    Aac,
    Opus,
    File { hint: String, mime: Option<String> },
}

impl CachedFormat {
    fn from_stream(f: &Format) -> Option<Self> {
        match f {
            Format::Aac => Some(Self::Aac),
            Format::Opus => Some(Self::Opus),
            Format::File { hint, mime } => Some(Self::File { hint: (*hint).to_owned(), mime: mime.clone() }),
            Format::Pcm { .. } => None,
        }
    }

    fn to_stream(&self) -> Format {
        match self {
            Self::Aac => Format::Aac,
            Self::Opus => Format::Opus,
            Self::File { hint, mime } => Format::File { hint: static_hint(hint), mime: mime.clone() },
        }
    }

    fn ext(&self) -> &str {
        match self {
            Self::Aac => "m4a",
            Self::Opus => "webm",
            Self::File { hint, .. } if !hint.is_empty() => hint.as_str(),
            Self::File { .. } => "bin",
        }
    }
}

fn static_hint(h: &str) -> &'static str {
    match h {
        "flac" => "flac",
        "m4a" => "m4a",
        "wav" => "wav",
        "mp3" => "mp3",
        "ogg" => "ogg",
        "alac" => "alac",
        "aiff" => "aiff",
        "aac" => "aac",
        _ => "bin",
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct CachedInfo {
    source: String,
    host: String,
    codec: String,
    quality: String,
    bitrate_kbps: Option<u32>,
    sample_rate: Option<u32>,
    bit_depth: Option<u32>,
    channels: Option<u8>,
    atmos: bool,
    size: u64,
    duration_ms: u64,
}

impl From<&Info> for CachedInfo {
    fn from(i: &Info) -> Self {
        Self {
            source: i.source.clone(),
            host: i.host.clone(),
            codec: i.codec.clone(),
            quality: i.quality.clone(),
            bitrate_kbps: i.bitrate_kbps,
            sample_rate: i.sample_rate,
            bit_depth: i.bit_depth,
            channels: i.channels,
            atmos: i.atmos,
            size: i.size,
            duration_ms: i.duration_ms,
        }
    }
}

impl CachedInfo {
    fn into_info(self) -> Info {
        Info {
            source: self.source,
            host: self.host,
            codec: self.codec,
            quality: self.quality,
            bitrate_kbps: self.bitrate_kbps,
            sample_rate: self.sample_rate,
            bit_depth: self.bit_depth,
            channels: self.channels,
            atmos: self.atmos,
            size: self.size,
            duration_ms: self.duration_ms,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Entry {
    file: String,
    size: u64,
    duration_ms: u64,
    loudness_db: Option<f32>,
    format: CachedFormat,
    #[serde(default)]
    info: Option<CachedInfo>,
    last_used: u64,
}

struct State {
    dir: PathBuf,
    index_file: PathBuf,
    max_bytes: u64,
    entries: HashMap<String, Entry>,
    seq: u64,
}

static STATE: LazyLock<RwLock<State>> = LazyLock::new(|| {
    RwLock::new(State {
        dir: PathBuf::new(),
        index_file: PathBuf::new(),
        max_bytes: DEFAULT_MAX_BYTES,
        entries: HashMap::new(),
        seq: 0,
    })
});

fn now_tick(seq: &mut u64) -> u64 {
    *seq = seq.saturating_add(1);
    let unix = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    (unix << 20) | (*seq & 0xF_FFFF)
}

fn safe_name(id: &str, ext: &str) -> String {
    let clean: String = id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    format!("{clean}.{ext}")
}

fn replace_index_file(tmp: &Path, index: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::{MoveFileExW, ReplaceFileW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, REPLACE_FILE_FLAGS};

        let tmp_wide: Vec<u16> = tmp.as_os_str().encode_wide().chain(Some(0)).collect();
        let index_wide: Vec<u16> = index.as_os_str().encode_wide().chain(Some(0)).collect();
        if index.exists() {
            unsafe { ReplaceFileW(PCWSTR(index_wide.as_ptr()), PCWSTR(tmp_wide.as_ptr()), PCWSTR::null(), REPLACE_FILE_FLAGS(0), None, None) }
                .map_err(std::io::Error::other)
        } else {
            unsafe { MoveFileExW(PCWSTR(tmp_wide.as_ptr()), PCWSTR(index_wide.as_ptr()), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH) }
                .map_err(std::io::Error::other)
        }
    }
    #[cfg(not(windows))]
    {
        std::fs::rename(tmp, index)
    }
}

fn save_index(st: &State) {
    if st.index_file.as_os_str().is_empty() {
        return;
    }
    let _ = std::fs::create_dir_all(&st.dir);
    if let Ok(json) = serde_json::to_vec(&st.entries) {
        let tmp = st.index_file.with_extension("json.tmp");
        if std::fs::write(&tmp, json).is_ok() {
            if replace_index_file(&tmp, &st.index_file).is_err() {
                let _ = std::fs::remove_file(&tmp);
            }
        } else {
            let _ = std::fs::remove_file(&tmp);
        }
    }
}

fn evict_locked(st: &mut State) {
    let mut total: u64 = st.entries.values().map(|e| e.size).sum();
    if total <= st.max_bytes {
        return;
    }
    let mut order: Vec<(String, u64, u64, String)> = st
        .entries
        .iter()
        .map(|(k, e)| (k.clone(), e.last_used, e.size, e.file.clone()))
        .collect();
    order.sort_by_key(|(_, used, _, _)| *used);
    for (id, _, size, file) in order {
        if total <= st.max_bytes {
            break;
        }
        st.entries.remove(&id);
        let _ = std::fs::remove_file(st.dir.join(&file));
        total = total.saturating_sub(size);
    }
}

pub fn init(data_dir: &Path, max_bytes: u64) {
    let dir = data_dir.join("cache").join("audio");
    let index_file = dir.join("index.json");
    let mut entries: HashMap<String, Entry> = std::fs::read(&index_file)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    entries.retain(|_, e| dir.join(&e.file).is_file());
    let mut st = STATE.write().unwrap();
    st.dir = dir;
    st.index_file = index_file;
    st.max_bytes = max_bytes;
    st.entries = entries;
    evict_locked(&mut st);
    save_index(&st);
}

pub fn set_max_bytes(max_bytes: u64) {
    let mut st = STATE.write().unwrap();
    st.max_bytes = max_bytes;
    evict_locked(&mut st);
    save_index(&st);
}

pub fn max_bytes() -> u64 {
    STATE.read().unwrap().max_bytes
}

pub fn used_bytes() -> u64 {
    STATE.read().unwrap().entries.values().map(|e| e.size).sum()
}

pub fn contains(video_id: &str) -> bool {
    let st = STATE.read().unwrap();
    st.max_bytes > 0 && st.entries.get(video_id).is_some_and(|e| st.dir.join(&e.file).is_file())
}

pub fn clear() {
    let mut st = STATE.write().unwrap();
    for e in st.entries.values() {
        let _ = std::fs::remove_file(st.dir.join(&e.file));
    }
    st.entries.clear();
    save_index(&st);
}

pub fn open(video_id: &str) -> Option<Arc<Shared>> {
    let (path, duration_ms, loudness_db, format, info) = {
        let mut st = STATE.write().unwrap();
        if st.max_bytes == 0 || st.dir.as_os_str().is_empty() {
            return None;
        }
        let tick = now_tick(&mut st.seq);
        let dir = st.dir.clone();
        let e = st.entries.get_mut(video_id)?;
        e.last_used = tick;
        let path = dir.join(&e.file);
        (
            path,
            e.duration_ms,
            e.loudness_db,
            e.format.to_stream(),
            e.info.clone().map(CachedInfo::into_info),
        )
    };
    let Ok(bytes) = std::fs::read(&path) else {
        let mut st = STATE.write().unwrap();
        st.entries.remove(video_id);
        save_index(&st);
        return None;
    };
    Some(Shared::from_bytes_with_format(bytes, duration_ms, loudness_db, format, info))
}

pub fn put(
    video_id: &str,
    bytes: &[u8],
    duration_ms: u64,
    loudness_db: Option<f32>,
    format: &Format,
    info: Option<&Info>,
) {
    let size = bytes.len() as u64;
    if size == 0 || size > MAX_FILE_BYTES {
        return;
    }
    let Some(cf) = CachedFormat::from_stream(format) else {
        return;
    };
    let (dir, file) = {
        let st = STATE.read().unwrap();
        if st.max_bytes == 0 || size > st.max_bytes || st.dir.as_os_str().is_empty() {
            return;
        }
        (st.dir.clone(), safe_name(video_id, cf.ext()))
    };
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let tmp = dir.join(format!("{file}.tmp"));
    let dst = dir.join(&file);
    if std::fs::write(&tmp, bytes).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return;
    }
    if std::fs::rename(&tmp, &dst).is_err() {
        let _ = std::fs::remove_file(&tmp);
        if std::fs::write(&dst, bytes).is_err() {
            return;
        }
    }
    let mut st = STATE.write().unwrap();
    if st.max_bytes == 0 || size > st.max_bytes {
        let _ = std::fs::remove_file(&dst);
        return;
    }
    if let Some(prev) = st.entries.get(video_id).filter(|e| e.file != file) {
        let _ = std::fs::remove_file(st.dir.join(&prev.file));
    }
    let tick = now_tick(&mut st.seq);
    st.entries.insert(
        video_id.to_owned(),
        Entry {
            file,
            size,
            duration_ms,
            loudness_db,
            format: cf,
            info: info.map(CachedInfo::from),
            last_used: tick,
        },
    );
    evict_locked(&mut st);
    save_index(&st);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let p = std::env::current_dir().unwrap().join(format!(".notmusic_audio_cache_test_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        p
    }

    #[test]
    fn index_save_roundtrips_and_failed_temp_write_preserves_previous_index() {
        let dir = temp_dir("index_atomic");
        std::fs::create_dir_all(dir.join("cache").join("audio")).unwrap();
        let index = dir.join("cache").join("audio").join("index.json");
        let saved = br#"{}"#;
        std::fs::write(&index, saved).unwrap();
        let st = State {
            dir: index.parent().unwrap().to_path_buf(),
            index_file: index.clone(),
            max_bytes: 200,
            entries: HashMap::new(),
            seq: 0,
        };
        assert!(serde_json::from_slice::<HashMap<String, Entry>>(saved).is_ok());
        save_index(&st);
        assert_eq!(std::fs::read(&index).unwrap(), saved);
        assert!(!index.with_extension("json.tmp").exists());

        let tmp = index.with_extension("json.tmp");
        std::fs::create_dir(&tmp).unwrap();
        save_index(&st);
        assert_eq!(std::fs::read(&index).unwrap(), saved);
        std::fs::remove_dir_all(tmp).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn lru_eviction_and_format_roundtrip() {
        let dir = temp_dir("lru");
        init(&dir, 200);

        let info = Info {
            source: "HiRes".into(),
            host: "hires.example".into(),
            codec: "FLAC".into(),
            quality: "Hi-Res Lossless".into(),
            bitrate_kbps: None,
            sample_rate: Some(96_000),
            bit_depth: Some(24),
            channels: Some(2),
            atmos: false,
            size: 100,
            duration_ms: 120_000,
        };
        let flac = Format::File { hint: "flac", mime: Some("audio/flac".into()) };

        put("track1", &[1u8; 100], 10_000, Some(-3.5), &flac, Some(&info));
        put("track2", &[2u8; 100], 20_000, None, &Format::Opus, None);
        assert_eq!(used_bytes(), 200);

        // Touch track1 so track2 becomes the least-recently-used entry.
        let restored = open("track1").expect("track1 cached");
        assert_eq!(restored.total, 100);
        assert_eq!(restored.loudness_db, Some(-3.5));
        assert_eq!(restored.info.as_ref().and_then(|i| i.sample_rate), Some(96_000));
        assert!(restored.is_lossless());

        put("track3", &[3u8; 100], 30_000, None, &Format::Aac, None);
        assert_eq!(used_bytes(), 200);
        assert!(open("track2").is_none(), "LRU track2 should be evicted");
        assert!(open("track1").is_some(), "touched track1 should stay");
        assert!(open("track3").is_some(), "new track3 should stay");

        // Oversized file beyond max_bytes is skipped.
        put("huge", &[4u8; 250], 40_000, None, &Format::Opus, None);
        assert!(open("huge").is_none());

        clear();
        assert_eq!(used_bytes(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
