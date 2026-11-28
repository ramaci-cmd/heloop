//! Songs saved to disk: the audio as YouTube serves it (AAC in an .m4a, at the best
//! quality the account gets), tagged with title, artists, album and cover, in the
//! downloads folder. A downloaded song plays from its file, so it works offline.
//!
//! `downloads.json` in the data dir maps video ids to their files; a file that was
//! moved or deleted just stops counting as downloaded.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, RwLock};

use serde::{Deserialize, Serialize};

use crate::model::Track;
use crate::stream::Shared;

#[derive(Clone, Serialize, Deserialize)]
struct Entry {
    path: PathBuf,
    duration_ms: u64,
    loudness_db: Option<f32>,
    /// A song version: the music video it was downloaded for, and the song, so that
    /// video plays it from this file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    stands_for: Option<String>,
    /// The song as it was downloaded, for the Downloads page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    song: Option<Track>,
}

struct State {
    index: HashMap<String, Entry>,
    /// Where the index is saved (the data dir's downloads.json).
    file: PathBuf,
    folder: PathBuf,
}

static STATE: LazyLock<RwLock<State>> =
    LazyLock::new(|| RwLock::new(State { index: HashMap::new(), file: PathBuf::new(), folder: default_folder() }));

/// Music\notMusic on desktop, or `<data_dir>/downloads` on Android (writable app storage).
pub fn default_folder() -> PathBuf {
    #[cfg(target_os = "android")]
    {
        crate::data_dir().join("downloads")
    }
    #[cfg(not(target_os = "android"))]
    {
        let base = directories::UserDirs::new()
            .and_then(|u| u.audio_dir().map(Path::to_path_buf).or_else(|| Some(u.home_dir().join("Music"))))
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("notMusic")
    }
}

/// Load the index; `folder` is the saved setting (empty for the default).
pub fn init(data_dir: &Path, folder: &str) {
    let file = data_dir.join("downloads.json");
    let index = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let mut st = STATE.write().unwrap();
    st.index = index;
    st.file = file;
    st.folder = if folder.is_empty() { default_folder() } else { PathBuf::from(folder) };
}

pub fn folder() -> PathBuf {
    STATE.read().unwrap().folder.clone()
}

pub fn set_folder(folder: PathBuf) {
    STATE.write().unwrap().folder = folder;
}

/// Ask for a new folder (the system picker, on its own thread).
pub fn pick_folder(ctx: &egui::Context) {
    #[cfg(not(target_os = "android"))]
    {
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            if let Some(dir) = rfd::FileDialog::new().set_title("Download folder").set_directory(folder()).pick_folder() {
                set_folder(dir);
                ctx.request_repaint();
            }
        });
    }
    #[cfg(target_os = "android")]
    let _ = ctx;
}

pub fn open_folder() {
    let dir = folder();
    let _ = std::fs::create_dir_all(&dir);
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer").arg(dir).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(dir).spawn();
    #[cfg(all(unix, not(any(target_os = "macos", target_os = "android"))))]
    let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
}

/// Open the song's folder in Explorer with the file selected.
pub fn show_file(path: &Path) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("explorer").raw_arg(format!("/select,\"{}\"", path.display())).spawn();
    }
    // macOS: Finder reveals it.
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg("-R").arg(path).spawn();
    // Linux: the file manager's ShowItems selects it (Nautilus, Dolphin, Nemo, …);
    // without one, just open the folder.
    #[cfg(all(unix, not(any(target_os = "macos", target_os = "android"))))]
    {
        let uri = url::Url::from_file_path(path).map(|u| u.to_string()).unwrap_or_default();
        let shown = std::process::Command::new("dbus-send")
            .args(["--session", "--print-reply", "--dest=org.freedesktop.FileManager1", "/org/freedesktop/FileManager1", "org.freedesktop.FileManager1.ShowItems"])
            .arg(format!("array:string:{uri}"))
            .arg("string:")
            .output()
            .is_ok_and(|o| o.status.success());
        if !shown && let Some(dir) = path.parent() {
            let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
        }
    }
}

/// The song's file, if it's downloaded and still there.
pub fn path(video_id: &str) -> Option<PathBuf> {
    STATE.read().unwrap().index.get(video_id).map(|e| e.path.clone()).filter(|p| p.is_file())
}

/// The downloaded songs still on disk, newest first.
pub fn list() -> Vec<Track> {
    let st = STATE.read().unwrap();
    let mut out: Vec<(std::time::SystemTime, Track)> = st
        .index
        .values()
        .filter(|e| e.path.is_file())
        .filter_map(|e| {
            let modified = std::fs::metadata(&e.path).and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
            e.song.clone().map(|t| (modified, t))
        })
        .collect();
    out.sort_by(|a, b| b.0.cmp(&a.0));
    out.into_iter().map(|(_, t)| t).collect()
}

/// The downloaded song version of the music video `video_id`, if its file is still there.
pub fn song_for(video_id: &str) -> Option<Track> {
    let st = STATE.read().unwrap();
    st.index.values().find(|e| e.stands_for.as_deref() == Some(video_id) && e.path.is_file()).and_then(|e| e.song.clone())
}

/// A downloaded song's audio, as a complete stream buffer for playback.
pub fn open(video_id: &str) -> Option<Arc<Shared>> {
    let entry = STATE.read().unwrap().index.get(video_id).cloned()?;
    let data = std::fs::read(&entry.path).ok()?;
    log::info!("{video_id}: playing the downloaded file");
    Some(Shared::from_bytes(data, entry.duration_ms, entry.loudness_db))
}

/// Write a downloaded song into the folder and remember it. Returns the file.
/// `stands_for`: the music video `t` is the song version of.
pub fn save(t: &Track, audio: &[u8], duration_ms: u64, loudness_db: Option<f32>, cover: Option<Vec<u8>>, stands_for: Option<String>) -> anyhow::Result<PathBuf> {
    let folder = folder();
    std::fs::create_dir_all(&folder)?;
    let ext = if audio.get(4..8) == Some(b"ftyp") { "m4a" } else { "webm" };
    // A file already there for this song is replaced; another song's isn't.
    let mine = STATE.read().unwrap().index.get(&t.id).map(|e| e.path.clone());
    let stem = file_stem(t);
    let mut path = folder.join(format!("{stem}.{ext}"));
    let mut n = 2;
    while path.exists() && Some(&path) != mine.as_ref() {
        path = folder.join(format!("{stem} ({n}).{ext}"));
        n += 1;
    }
    let part = path.with_extension(format!("{ext}.part"));
    // YouTube's files say they're DASH segments ("dash" brand); as a file of its own,
    // call it audio, which some players and Explorer go by.
    let mut audio = audio.to_vec();
    if audio.get(8..12) == Some(b"dash") {
        audio[8..12].copy_from_slice(b"M4A ");
    }
    std::fs::write(&part, &audio)?;
    if ext == "m4a"
        && let Err(e) = tag(&part, t, cover)
    {
        // Untagged audio still plays; keep it.
        log::warn!("couldn't tag {}: {e:#}", path.display());
    }
    std::fs::rename(&part, &path)?;
    let mut st = STATE.write().unwrap();
    // Every entry keeps its song, so the Downloads page can list it later.
    let song = Some(t.clone());
    st.index.insert(t.id.clone(), Entry { path: path.clone(), duration_ms, loudness_db, stands_for, song });
    if let Ok(json) = serde_json::to_vec(&st.index) {
        let _ = std::fs::write(&st.file, json);
    }
    Ok(path)
}

/// "Artists - Title", safe as a Windows file name.
fn file_stem(t: &Track) -> String {
    let artists = t.artist_line();
    let name = if artists.is_empty() { t.title.clone() } else { format!("{artists} - {}", t.title) };
    let clean: String = name.chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '_' } else { c }).collect();
    let clean = clean.trim().trim_end_matches('.').trim();
    let clean: String = clean.chars().take(150).collect();
    if clean.is_empty() { t.id.clone() } else { clean }
}

fn tag(path: &Path, t: &Track, cover: Option<Vec<u8>>) -> anyhow::Result<()> {
    let mut tag = mp4ameta::Tag::read_from_path(path)?;
    tag.set_title(&t.title);
    for (i, a) in t.artists.iter().enumerate() {
        if i == 0 {
            tag.set_artist(&a.name);
        } else {
            tag.add_artist(&a.name);
        }
    }
    if let Some(a) = t.artists.first() {
        tag.set_album_artist(&a.name);
    }
    if let Some(album) = &t.album {
        tag.set_album(&album.name);
    }
    if let Some(n) = t.track_nr {
        tag.set_track_number(n);
    }
    let img = cover.and_then(|c| match c.get(..4) {
        Some([0xff, 0xd8, ..]) => Some(mp4ameta::Img::jpeg(c)),
        Some([0x89, b'P', b'N', b'G']) => Some(mp4ameta::Img::png(c)),
        _ => None,
    });
    if let Some(img) = img {
        tag.set_artwork(img);
    }
    tag.write_to_path(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Link;

    #[test]
    fn file_names_are_safe_on_windows() {
        let track = |title: &str, artists: Vec<Link>| Track {
            id: "abc".into(),
            title: title.into(),
            artists,
            album: None,
            duration: None,
            thumbs: Vec::new(),
            track_nr: None,
            plays: None,
            music_video: false,
        };
        let t = track("What? / Why: \"Now\"...", vec![Link { name: "AC/DC".into(), id: None }]);
        assert_eq!(file_stem(&t), "AC_DC - What_ _ Why_ _Now_");
        assert_eq!(file_stem(&track("...", Vec::new())), "abc");
    }

    #[test]
    fn downloads_normal_empty_invalid_and_large() {
        let dir = std::env::temp_dir().join(format!("notmusic_dl_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        // 1. Input salah / corrupt: downloads.json rusak & folder kosong -> fallback aman
        std::fs::write(dir.join("downloads.json"), b"{not valid json").unwrap();
        init(&dir, "");
        assert!(list().is_empty());
        assert_eq!(folder(), default_folder());

        // Set folder ke dir/music agar terisolasi
        let dl_dir = dir.join("music");
        init(&dir, dl_dir.to_str().unwrap());
        assert_eq!(folder(), dl_dir);

        let make_track = |id: &str, title: &str, artist: &str| Track {
            id: id.into(),
            title: title.into(),
            artists: if artist.is_empty() { Vec::new() } else { vec![Link { name: artist.into(), id: None }] },
            album: None,
            duration: Some(180),
            thumbs: Vec::new(),
            track_nr: None,
            plays: None,
            music_video: false,
        };

        // 2. Input normal: simpan audio DASH ftyp+dash -> jadi M4A , terbaca di list/open/song_for
        let mut fake_mp4 = vec![0u8; 32];
        fake_mp4[4..8].copy_from_slice(b"ftyp");
        fake_mp4[8..12].copy_from_slice(b"dash");
        let t1 = make_track("vid1", "Song One", "Artist A");
        let p1 = save(&t1, &fake_mp4, 180_000, Some(-1.5), None, Some("mv1".into())).unwrap();
        assert_eq!(p1.extension().and_then(|e| e.to_str()), Some("m4a"));
        assert_eq!(&std::fs::read(&p1).unwrap()[8..12], b"M4A ");
        assert_eq!(path("vid1").as_deref(), Some(p1.as_path()));
        assert_eq!(song_for("mv1").map(|t| t.id).as_deref(), Some("vid1"));
        assert!(open("vid1").is_some());

        // 3. Input kosong / non-mp4 + duplikat nama file: jatuh ke .webm dan suffix (2)
        let t2 = make_track("vid2", "", "");
        let p2 = save(&t2, b"webm-bytes", 10_000, None, None, None).unwrap();
        assert_eq!(p2.extension().and_then(|e| e.to_str()), Some("webm"));
        let t3 = make_track("vid3", "Song One", "Artist A");
        let p3 = save(&t3, &fake_mp4, 10_000, None, None, None).unwrap();
        assert!(p3.file_name().unwrap().to_string_lossy().contains("(2)"));

        // 4. File terhapus dari disk -> hilang dari list(), path(), song_for()
        std::fs::remove_file(&p1).unwrap();
        assert!(path("vid1").is_none());
        assert!(song_for("mv1").is_none());

        // 5. Data besar: 200 lagu & judul sangat panjang (>150 char)
        let long_title = "A".repeat(220);
        for i in 0..200 {
            let t = make_track(&format!("bulk_{i}"), &long_title, "Bulk");
            let p = save(&t, b"webm", 5_000, None, None, None).unwrap();
            assert!(p.file_stem().unwrap().to_string_lossy().len() <= 160);
        }
        assert_eq!(list().len(), 202); // vid2, vid3 + 200 bulk

        let _ = std::fs::remove_dir_all(&dir);
    }
}
