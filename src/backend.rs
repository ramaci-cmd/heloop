//! Network side: a small tokio runtime talking to YouTube Music (`ytmapi`/`ytm`).
//!
//! The UI sends `Req`s and drains `Resp`s once per frame; every response wakes the UI.
//! Playback resolution also lives here: resolve stream → start progressive download →
//! build the decoder on a blocking thread → hand it to the audio engine.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use crossbeam_channel::Sender;
use tokio::runtime::Runtime;

use crate::art::Art;
use crate::audio::{AudioCmd, AudioHandle};
use crate::lyrics::{self, LyricsSet};
use crate::model::{self, Card, Target, Thumb, Track, sized};
use crate::stream::{self, Shared};
use crate::{hires, innertube, jsc, webmusic, ytdlp, ytm, ytmapi};

pub enum Req {
    /// Home feed, optionally filtered by a mood chip's params.
    Home(Option<String>),
    HomeMore(String),
    MoreQuickPicks(String),
    Explore(Vec<String>),
    Search(String),
    /// Suggestions for a query; `round` comes back with them, so stale ones can be dropped.
    Suggest { query: String, round: u64 },
    /// Remove a past search (its token) from the account's history.
    ForgetSearch(String),
    /// `load` comes back with the album, so an older answer can't replace a newer one.
    Album { id: String, load: u64 },
    Artist(String),
    /// `stream`: send the first page as soon as it's in and the rest as they come,
    /// rather than all of it at the end.
    Playlist { id: String, load: u64, stream: bool },
    Library,
    History,
    /// Songs the account uploaded to YouTube Music.
    Uploads,
    /// The signed-in account's name and photo.
    Account,
    /// The channels the signed-in Google account can act as.
    Channels,
    /// Act as another of them from now on: a brand channel's page id, or `None` for the
    /// account's own channel. `epoch`: the list's, picked from.
    SwitchChannel { page_id: Option<String>, epoch: u64 },
    /// The queue another device left off with (YouTube Music's own cross-device queue).
    ServerQueue,
    /// Upload audio files to the account's library.
    Upload(Vec<PathBuf>),
    /// Save a song's audio to the downloads folder. `for_video`: the music video it's the
    /// song version of, which then plays it from the file (offline too).
    Download { track: Track, for_video: Option<String> },
    Lyrics(Track),
    /// SponsorBlock's parts of a video to skip.
    Segments { video_id: String },
    /// Romanization and translation for the lyric lines of one source.
    LyricsExtras { video_id: String, source: String, lines: Vec<String>, lang: Option<String>, target: String },
    /// Process cover art for the background; `key` is echoed back.
    Art { key: String, url: String },
    /// Apple's artist page (display name and hero clips) for the artist `id`.
    AppleArtist { id: String, name: String },
    /// Apple's motion sleeve for a release; `key` is what the UI asked for.
    AppleCover { key: String, album: String, artist: String, title: Option<String> },
    /// A handwritten signature for `name` from the service at `endpoint`; `key` is
    /// what the UI asked for.
    ArtistSignature { key: String, endpoint: String, name: String },
    /// Radio seeded from a track (`seed`, its id); appended to the queue. `song_of`: the
    /// track, when it's a music video to play as its song: the song's radio is asked for.
    Radio { seed: String, song_of: Option<Track> },
    /// Fetch an album/playlist and play it from the start.
    PlayCollection { target: Target },
    /// `at`: start position (non-zero when resuming last session's song). `report`: tell
    /// YouTube about the play (not when picking up a song already counted). `song_of`:
    /// the track, when it's a music video to play as its song version if one is found.
    /// `song`: the song version already playing for the music video `video_id` (picked up
    /// mid-song): played without a lookup, and the video if it won't. `track`: the song as
    /// the UI lists it, for a hi-res source's search.
    Play { video_id: String, generation: u64, at: std::time::Duration, report: bool, song_of: Option<Track>, song: Option<Track>, track: Option<Track> },
    /// Resolve and download a track ahead of time so transitions and skips are instant.
    Prefetch {
        video_id: String,
        song_of: Option<Track>,
        track: Option<Track>,
        current_track: Option<Track>,
        mode: crate::audio::NextMode,
        smart: Option<crate::transition::TransitionSettings>,
        smart_outro: bool,
    },
    /// Drop any prefetched / prepared next track (queue changed).
    CancelPrefetch,
    /// Commit metadata & watchtime after the audio thread transitioned directly into a prepared track.
    CommitTransition { generation: u64, video_id: String, listed: String, report: bool },
    /// Warm up only the stream URL for a lookahead track (`i + 2`) without downloading bytes.
    WarmUrl { video_id: String, song_of: Option<Track> },
    Like { video_id: String, like: bool },
    /// Several likes (or unlikes) one after another, for a selection.
    LikeMany { video_ids: Vec<String>, like: bool },
    Dislike(String),
    CreatePlaylist { title: String, video_ids: Vec<String> },
    EditPlaylist { id: String, title: String, description: String, privacy: Option<String> },
    AddToPlaylist { playlist_id: String, video_ids: Vec<String> },
    /// `(videoId, setVideoId)` entries to take out of the playlist.
    RemoveFromPlaylist { playlist_id: String, items: Vec<(String, String)> },
    DeletePlaylist(String),
    /// A playlist's collaboration settings and invite link.
    Collaboration(String),
    SetCollaboration { info: ytm::Collaboration, change: ytm::CollabChange },
    SaveCollection { id: String, save: bool },
    SetCookie(String),
    Logout,
    // Spotify Auth & Playback
    SpotifyStartAuth { redirect_uri: String },
    SpotifyExchangeCode { code: String, state: String },
    SpotifyLoginCookie(String),
    SpotifyCancelAuth,
    SpotifyLogout,
    SpotifyPlay { uri: String, position_ms: Option<u64> },
    SpotifyPause,
    SpotifyNext,
    SpotifyPrevious,
    SpotifySeek { position_ms: u64 },
    SpotifyPollState,
    /// Fetch up to 50 recent Spotify plays (always limit=50, deduplicated locally).
    SyncSpotifyHistory,
    /// Resolve missing title/artist/thumb metadata for ID-only local history records.
    ResolveHistoryMeta(Vec<String>),
    /// Fetch real public artist genre & related-artist signals (iTunes/Deezer) for ranking.
    EnrichArtists(Vec<String>),
}

impl Req {
    fn name(&self) -> &'static str {
        match self {
            Req::SpotifyStartAuth { .. } => "Spotify authorization",
            Req::SpotifyExchangeCode { .. } | Req::SpotifyLoginCookie(_) => "Signing in to Spotify",
            Req::SpotifyCancelAuth => "Spotify authorization",
            Req::SpotifyLogout => "Signing out of Spotify",
            Req::SpotifyPlay { .. } | Req::SpotifyPause | Req::SpotifyNext | Req::SpotifyPrevious | Req::SpotifySeek { .. } | Req::SpotifyPollState => "Spotify playback",
            Req::SyncSpotifyHistory => "Syncing Spotify history",
            Req::ResolveHistoryMeta(_) => "Loading track details",
            Req::EnrichArtists(_) => "Artist metadata",
            Req::Home(_) | Req::HomeMore(_) => "Loading home",
            Req::MoreQuickPicks(_) => "Loading more picks",
            Req::Explore(_) => "Loading new",
            Req::Search(_) => "Search",
            Req::Suggest { .. } => "Suggest",
            Req::ForgetSearch(_) => "Removing the search",
            Req::Album { .. } => "Loading album",
            Req::Artist(_) => "Loading artist",
            Req::Playlist { .. } => "Loading playlist",
            Req::Library => "Loading library",
            Req::History => "Loading history",
            Req::Uploads => "Loading uploads",
            Req::Account => "Account",
            Req::Channels => "Channels",
            Req::SwitchChannel { .. } => "Switching channel",
            Req::ServerQueue => "Queue from other devices",
            Req::Upload(_) => "Upload",
            Req::Download { .. } => "Download",
            Req::Lyrics(_) => "Lyrics",
            Req::Segments { .. } => "SponsorBlock",
            Req::LyricsExtras { .. } => "Translation",
            Req::Art { .. } => "Art",
            Req::AppleArtist { .. } => "Apple artist",
            Req::AppleCover { .. } => "Apple artwork",
            Req::ArtistSignature { .. } => "Artist signature",
            Req::Radio { .. } => "Loading radio",
            Req::PlayCollection { .. } => "Playback",
            Req::Play { .. } => "Playback",
            Req::Prefetch { .. } => "Prefetch",
            Req::CancelPrefetch => "Cancel prefetch",
            Req::CommitTransition { .. } => "Commit transition",
            Req::WarmUrl { .. } => "Warm URL",
            Req::Like { .. } | Req::LikeMany { .. } => "Like",
            Req::Dislike(_) => "Dislike",
            Req::CreatePlaylist { .. } => "Create playlist",
            Req::EditPlaylist { .. } => "Edit playlist",
            Req::AddToPlaylist { .. } => "Add to playlist",
            Req::RemoveFromPlaylist { .. } => "Remove from playlist",
            Req::DeletePlaylist(_) => "Delete playlist",
            Req::Collaboration(_) => "Loading collaboration",
            Req::SetCollaboration { .. } => "Collaboration",
            Req::SaveCollection { .. } => "Save to library",
            Req::SetCookie(_) => "Sign in",
            Req::Logout => "Sign out",
        }
    }

    /// Background requests fail quietly (logged, no toast).
    fn quiet(&self) -> bool {
        matches!(self, Req::Suggest { .. } | Req::Account | Req::Channels | Req::ServerQueue | Req::Art { .. } | Req::AppleArtist { .. } | Req::AppleCover { .. } | Req::ArtistSignature { .. } | Req::Prefetch { .. } | Req::CancelPrefetch | Req::CommitTransition { .. } | Req::WarmUrl { .. } | Req::HomeMore(_) | Req::Lyrics(_) | Req::Segments { .. } | Req::LyricsExtras { .. } | Req::SpotifyPollState | Req::EnrichArtists(_))
    }
}

pub struct Explore {
    pub new_albums: Vec<Card>,
    pub charts: Vec<Card>,
    pub top: Vec<Track>,
}

pub struct SearchResults {
    pub query: String,
    pub tracks: Vec<Track>,
    pub albums: Vec<Card>,
    pub artists: Vec<Card>,
    pub playlists: Vec<Card>,
}

/// An album or playlist page.
pub struct Collection {
    pub id: String,
    pub is_album: bool,
    /// Album's playlist ID for saving it to the account library.
    pub save_id: Option<String>,
    pub title: String,
    pub subtitle: String,
    /// Album artists / playlist owner named in the subtitle, clickable.
    pub artists: Vec<model::Link>,
    pub description: Option<String>,
    pub thumbs: Vec<Thumb>,
    pub tracks: Vec<Track>,
    /// Each track's playlist entry id (`setVideoId`), for removing it; empty for albums.
    pub set_ids: Vec<Option<String>>,
    /// How many songs the playlist's header counts (unplayable ones too, so it can be more
    /// than `tracks`); kept in step with removals and unlikes made here.
    pub count: Option<u64>,
    /// The account's own playlist (editable), not one saved from someone else.
    pub owned: bool,
}

impl Collection {
    /// The subtitle, with the song count for a playlist.
    pub fn byline(&self) -> String {
        match self.count {
            Some(n) if self.subtitle.is_empty() => format!("{n} songs"),
            Some(n) => format!("{} • {n} songs", self.subtitle),
            None => self.subtitle.clone(),
        }
    }

    /// Take rows out (sorted indices), and out of the count.
    pub fn remove_rows(&mut self, rows: &[usize]) {
        for &i in rows.iter().rev() {
            if i < self.tracks.len() {
                self.tracks.remove(i);
                if i < self.set_ids.len() {
                    self.set_ids.remove(i);
                }
                self.count = self.count.map(|n| n.saturating_sub(1));
            }
        }
    }
}

pub struct ArtistPage {
    pub id: String,
    pub name: String,
    pub banner: Vec<Thumb>,
    pub subscribers: Option<u64>,
    pub description: Option<String>,
    pub top: Vec<Track>,
    /// "Top songs" playlist behind the shelf's Show all button.
    pub top_playlist: Option<String>,
    pub albums: Vec<Card>,
    pub playlists: Vec<Card>,
    pub similar: Vec<Card>,
}

pub struct Library {
    pub playlists: Vec<Card>,
    pub albums: Vec<Card>,
    /// That half didn't load (YouTube Music refused it, say): the one shown stays.
    pub playlists_failed: bool,
    pub albums_failed: bool,
}

/// The signed-in account's channels.
pub struct Channels {
    pub list: Vec<ytm::Channel>,
    /// The page id of the one requests go as (`None`: the account's own).
    pub current: Option<String>,
    /// [`ytmapi::Api::epoch`] when listed: a switch picked from here applies only then.
    pub epoch: u64,
}

pub enum Resp {
    Home(ytm::HomePage),
    HomeMore(ytm::HomePage),
    QuickPicksMore { seed: String, tracks: Vec<Track> },
    Explore(Explore),
    Search(SearchResults),
    Suggest { query: String, round: u64, terms: Vec<ytm::Suggestion> },
    /// An album or playlist; `more`: the rest of its songs follow in `CollectionMore`.
    Collection { load: u64, c: Collection, more: bool },
    /// The next page of a playlist sent as `Collection` with the same `load`.
    CollectionMore { id: String, load: u64, tracks: Vec<Track>, set_ids: Vec<Option<String>>, more: bool },
    Artist(ArtistPage),
    Library(Library),
    History(Vec<Track>),
    Uploads(Vec<Track>),
    Account { name: Option<String>, photo: Option<String> },
    Channels(Channels),
    /// A `Req::SwitchChannel` is done (requests go as `epoch` now), or `error` says why it isn't.
    SwitchedChannel { page_id: Option<String>, epoch: u64, error: Option<String> },
    ServerQueue(ytm::ServerQueue),
    /// Upload finished: how many files went up, and which failed.
    Uploaded { done: usize, failed: Vec<String> },
    Downloaded { title: String, path: PathBuf },
    /// Every source's lyrics for a song (empty when nobody has them).
    Lyrics { video_id: String, lyrics: LyricsSet },
    Segments { video_id: String, segments: Vec<crate::sponsorblock::Segment> },
    /// Romanization/translation for one source's lines, arriving after them.
    LyricsExtras { video_id: String, source: String, target: String, extras: crate::translate::Extras },
    Art { key: String, art: Art },
    /// Apple's page for an artist, when there is one (`None`: no match, or no token).
    AppleArtist { id: String, info: Option<crate::apple::Artwork> },
    /// Apple's motion sleeve for a release; `key` is what the UI asked it for.
    AppleCover { key: String, motion: Option<crate::apple::Motion> },
    /// A signature for an artist, already whitened for the header.
    ArtistSignature { key: String, signature: Option<crate::artist_signature::Signature> },
    Radio { seed: String, tracks: Vec<Track> },
    /// What was asked to play (a `Req::PlayCollection`), and its songs.
    PlayQueue { target: Target, tracks: Vec<Track> },
    Liked { video_id: String, like: bool },
    /// A run of likes or unlikes: `taken` just went through, `done` of `total` tried.
    LikeProgress { taken: Vec<String>, done: usize, total: usize, like: bool },
    /// The songs YouTube Music took, and the ones it refused.
    LikedMany { video_ids: Vec<String>, failed: Vec<String>, like: bool },
    PlaylistCreated { id: String, songs: usize },
    PlaylistChanged { id: String, message: &'static str },
    Collaboration(ytm::Collaboration),
    /// Playback for `generation` failed before reaching the audio engine.
    PlayError { generation: u64, msg: String },
    /// What `generation` is playing from a hi-res source (codec, rate, depth, size).
    AudioInfo { generation: u64, info: crate::hires::Info },
    /// Play `generation` is the song version of the music video that was asked for
    /// (`None`: that song wouldn't start, and the music video plays after all).
    PlayingAs { generation: u64, listed: String, song: Option<Track> },
    LoggedIn(bool),
    /// A past search left the account's history; the list already shows it gone.
    SearchForgotten,
    SpotifyAuthStarted,
    SpotifyAuthCancelled,
    SpotifyLoggedIn(crate::spotify::UserProfile),
    SpotifyLoggedOut,
    SpotifyState(Option<crate::spotify::model::SpotifyPlaybackState>),
    ArtistSignals {
        genres: Vec<(String, Vec<String>)>,
        related: Vec<(String, Vec<String>)>,
    },
    PlaybackAcknowledged,
    SyncedSpotifyHistory {
        records: Vec<crate::local_data::ListeningRecord>,
        needs_reauth: bool,
        error: Option<String>,
    },
    ResolvedHistoryMeta(Vec<(String, crate::local_data::TrackMeta)>),
    Error(String),
}

impl Resp {
    /// An answer that belongs to the signed-in account and channel it was asked as.
    fn is_account_scoped(&self) -> bool {
        matches!(
            self,
            Resp::Home(_)
                | Resp::HomeMore(_)
                | Resp::QuickPicksMore { .. }
                | Resp::Suggest { .. }
                | Resp::Library(_)
                | Resp::History(_)
                | Resp::Uploads(_)
                | Resp::Account { .. }
                | Resp::Channels(_)
                | Resp::ServerQueue(_)
                | Resp::Liked { .. }
                | Resp::LikeProgress { .. }
                | Resp::LikedMany { .. }
        )
    }

    /// An album or playlist load that ends without more songs: also sent when it fails,
    /// so the page stops waiting for it.
    fn ended(id: String, load: u64) -> Self {
        Resp::CollectionMore { id, load, tracks: Vec::new(), set_ids: Vec::new(), more: false }
    }
}

/// Likes and unlikes go one after another, this far apart. YouTube Music answers faster
/// ones as taken and then drops many: on a test account 9 of 20 unlikes sent back to back
/// stayed liked, against 1 of 20 sent 400 ms apart; on a limited account 576 of 1,296
/// likes sent back to back were dropped, and liking those again took as long as pacing.
pub const LIKE_GAP: std::time::Duration = std::time::Duration::from_millis(400);

/// One run of many likes at a time (a selection here, or a Spotify transfer): run side by
/// side, one undoes the other (a transfer skips songs as liked that an unlike run then
/// takes out).
pub static LIKES: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// How long one like or unlike may take. Taken ones answer in about a quarter second;
/// ones YouTube Music refuses while it limits the account are held 8–9 s before the 403
/// (two of ten unlikes cost 17 of 27 s; in a transfer one like in six or so hangs).
/// Sending it again is harmless (liking a liked song changes nothing) and usually goes
/// straight through.
pub const LIKE_WAIT: std::time::Duration = std::time::Duration::from_millis(1500);

/// Like or unlike one song; whether YouTube Music took it. Refusals are retried by the
/// API (after its shared pause while the account is limited); one that hangs or fails is
/// sent again, up to three times in all.
async fn like_one(api: &ytmapi::Api, id: &str, like: bool) -> bool {
    for tries in 0..3 {
        match tokio::time::timeout(LIKE_WAIT, ytm::set_like(api, id, like)).await {
            Ok(Ok(())) => return true,
            Ok(Err(e)) => log::debug!("like={like} {id}: {e:#}"),
            // Not refused yet: again right away.
            Err(_) => {
                log::debug!("like={like} {id}: no answer in {LIKE_WAIT:?}; sending it again");
                continue;
            }
        }
        if tries < 2 {
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        }
    }
    false
}

/// Like or unlike a selection, one at a time (paced, see `LIKE_GAP`), then check
/// Liked Music and try again what didn't take. `progress(taken, tried)` after each song.
/// Returns the ones taken and the ones refused; unlikes still listed once checking stops
/// getting anywhere count as refused, likes don't (songs that can't be played are liked but not listed).
/// One run at a time, transfers included (`LIKES`); `progress(None, 0)` while waiting its turn.
pub async fn like_many(api: &ytmapi::Api, ids: Vec<String>, like: bool, mut progress: impl FnMut(Option<&str>, usize)) -> (Vec<String>, Vec<String>) {
    let epoch = api.epoch();
    let _turn = match LIKES.try_lock() {
        Ok(turn) => turn,
        Err(_) => {
            progress(None, 0);
            LIKES.lock().await
        }
    };
    // A channel switch went first: these were picked in the other channel's lists.
    if api.epoch() != epoch {
        log::info!("likes: {} not sent, the account or channel changed while they waited", ids.len());
        return (Vec::new(), ids);
    }
    let total = ids.len();
    let mut failed = Vec::new();
    for (i, id) in ids.iter().enumerate() {
        let taken = like_one(api, id, like).await;
        if !taken {
            failed.push(id.clone());
        }
        progress(taken.then_some(id.as_str()), i + 1);
        tokio::time::sleep(LIKE_GAP).await;
    }
    // Check and try again while it gets anywhere: a throttled account takes a few rounds.
    let (mut before, mut stuck) = (usize::MAX, 0);
    for round in 0..10 {
        if total < 2 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        let listed: std::collections::HashSet<String> = match ytm::playlist(api, "LM", true, None).await {
            Ok(lm) => lm.tracks.into_iter().map(|t| t.id).collect(),
            Err(e) => {
                log::warn!("checking likes: {e:#}");
                break;
            }
        };
        let left: Vec<String> = ids.iter().filter(|id| listed.contains(*id) != like && !failed.contains(*id)).cloned().collect();
        log::debug!("like={like} check {round}: Liked Music lists {}, {} of {total} not taken yet", listed.len(), left.len());
        if left.is_empty() {
            break;
        }
        stuck = if left.len() < before { 0 } else { stuck + 1 };
        before = left.len();
        if stuck == 2 || round == 9 {
            if !like {
                failed.extend(left);
            }
            break;
        }
        // The second go is paced either way.
        for id in &left {
            like_one(api, id, like).await;
            tokio::time::sleep(LIKE_GAP).await;
        }
    }
    let done: Vec<String> = ids.into_iter().filter(|id| !failed.contains(id)).collect();
    (done, failed)
}

/// A video id and its stream buffer.
type StreamSlot = Arc<std::sync::Mutex<Option<(String, Arc<Shared>)>>>;
type StandbySlot = Arc<std::sync::Mutex<Option<(String, Arc<Shared>, crate::audio::TrackDecoder)>>>;
type PreparedMetaSlot = Arc<std::sync::Mutex<Option<(String, Arc<Shared>, Option<Track>, Option<hires::Info>)>>>;
type WarmUrls = Arc<std::sync::Mutex<std::collections::HashMap<String, (std::time::Instant, (Source, ResolvedStream))>>>;
type SongCell = Arc<tokio::sync::OnceCell<Option<Track>>>;

/// How long a play waits for a music video's song version before playing the video.
const PLAY_SONG_WAIT: std::time::Duration = std::time::Duration::from_millis(2500);
/// A prefetch has until the song before it ends.
const PREFETCH_SONG_WAIT: std::time::Duration = std::time::Duration::from_secs(20);
/// How long playback waits for the hi-res sources before falling back to YouTube. A cold
/// addon mints a lossless URL in a few seconds, and every source is asked at once.
const HIRES_WAIT: std::time::Duration = std::time::Duration::from_secs(12);
/// DirectSourceGate lookup budget inside the 25-second prefetch window, leaving 10 s for
/// YouTube fallback + 1 MB preload before track end.
const HIRES_PREFETCH_WAIT: std::time::Duration = std::time::Duration::from_secs(15);
/// Grace window for parallel `t = 0` race between Hi-Res addons and YouTube on direct skip.
const HIRES_GRACE_WAIT: std::time::Duration = std::time::Duration::from_millis(800);
/// Warm-up URL cache lifetime for `i + 2` lookahead entries.
const WARM_URL_TTL: std::time::Duration = std::time::Duration::from_secs(2 * 3600);

#[derive(Clone)]
pub struct Backend {
    rt: Arc<Runtime>,
    api: Arc<ytmapi::Api>,
    tx: Sender<Resp>,
    audio: AudioHandle,
    wake: Arc<dyn Fn() + Send + Sync>,
    data_dir: PathBuf,
    lyrics: Arc<lyrics::Client>,
    translate: Arc<crate::translate::Client>,
    /// The upcoming track, resolved and downloading ahead of time.
    prefetched: StreamSlot,
    /// Pre-decoded standby stream ready for instant `AudioCmd::Start`.
    standby: StandbySlot,
    /// Metadata for the stream currently held by the audio thread via `AudioCmd::PrepareNext`.
    prepared_meta: PreparedMetaSlot,
    /// Monotonic counter invalidated whenever prefetch is replaced or cancelled.
    prefetch_seq: Arc<std::sync::atomic::AtomicU64>,
    /// Recent lyrics sets keyed by `video_id`, shared between lyrics prefetch and transition analysis.
    recent_lyrics: Arc<std::sync::Mutex<std::collections::HashMap<String, LyricsSet>>>,
    /// Warmed-up YouTube stream URLs for `i + 2` lookahead tracks (no audio bytes downloaded).
    warm_urls: WarmUrls,
    /// True when the current play was dispatched to an external Spotify Connect device.
    spotify_remote: Arc<std::sync::atomic::AtomicBool>,
    /// Cached Spotify track ID -> resolved YouTube Music track, shared by `Req::Play` and `prefetch`.
    spotify_matches: Arc<std::sync::Mutex<std::collections::HashMap<String, Track>>>,
    /// The stream most recently started, kept so a replay of a fully downloaded song
    /// (repeat one, restart) doesn't download it again.
    current: StreamSlot,
    jsc: Arc<jsc::Solver>,
    /// Whether the signed-in account has Premium; checked once per sign-in. A failed
    /// check is retried no sooner than `PREMIUM_RETRY` later.
    premium: Arc<tokio::sync::Mutex<Result<bool, Option<std::time::Instant>>>>,
    /// High quality: with Premium, every song goes through the signed-in web player
    /// for its 256 kbps stream instead of the anonymous 128 kbps one.
    hq: Arc<std::sync::atomic::AtomicBool>,
    /// The listener's hi-res addons, in the order their links were given.
    hires: Arc<std::sync::RwLock<Vec<Arc<hires::Client>>>>,
    /// Ask the addons for Dolby Atmos renditions when they offer one.
    atmos: Arc<std::sync::atomic::AtomicBool>,
    /// Songs the listener sent back to YouTube audio: no addon copy until they leave.
    reverted: Arc<std::sync::Mutex<std::collections::HashSet<String>>>,
    /// Song versions of music videos looked up this session (`None`: there's none), by
    /// video and whether the account has Premium (which gets YouTube's own pairs). One
    /// cell each, so a prefetch and the play of the same video share a lookup.
    songs: Arc<std::sync::Mutex<std::collections::HashMap<String, SongCell>>>,
    pub spotify: Arc<tokio::sync::RwLock<crate::spotify::SpotifyClient>>,
    pub pkce_session: Arc<tokio::sync::RwLock<Option<crate::spotify::auth::PkceSession>>>,
    spotify_client_id: Arc<std::sync::RwLock<String>>,
    pathfinder: Arc<tokio::sync::Mutex<Option<(String, std::time::Instant, Arc<crate::transfer::spotify::Client>)>>>,
}

fn map_plan_to_next_mode(
    plan: &crate::transition::TransitionPlan,
    fallback_mode: crate::audio::NextMode,
    automix: bool,
    low_end_clash: bool,
) -> crate::audio::NextMode {
    use crate::audio::NextMode;
    use crate::transition::TransitionType;
    match plan.tipe {
        TransitionType::PureGapless => NextMode::Gapless,
        TransitionType::Overlap | TransitionType::CleanHandoff | TransitionType::Gapless => {
            plan.to_exec_with(low_end_clash).map_or(fallback_mode, NextMode::Smart)
        }
        TransitionType::Fallback => {
            if automix {
                NextMode::Plain
            } else {
                fallback_mode
            }
        }
    }
}

/// Advance an already-buffered standby decoder past leading silence off the audio thread.
fn skip_decoder_samples(decoder: &mut stream::TrackDecoder, secs: f32) {
    let rate = rodio::Source::sample_rate(decoder).get() as f64;
    let ch = rodio::Source::channels(decoder).get().max(1) as u64;
    let frames = (secs.clamp(0.0, 8.0) as f64 * rate).round() as u64;
    for _ in 0..frames.saturating_mul(ch) {
        if decoder.next().is_none() {
            break;
        }
    }
}

impl Backend {
    pub fn new(
        storage: PathBuf,
        tx: Sender<Resp>,
        audio: AudioHandle,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> anyhow::Result<Self> {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("net")
            .enable_all()
            .build()?;
        std::fs::create_dir_all(&storage)?;
        let data_dir = storage;
        crate::transition::init_cache(&data_dir);
        let http = crate::proxy::http();
        let lyrics = Arc::new(lyrics::Client::new(http.clone(), &data_dir));
        let translate = Arc::new(crate::translate::Client::new(http, &data_dir));
        let jsc = Arc::new(jsc::Solver::new(&data_dir));
        let api = Arc::new(ytmapi::Api::new(&data_dir));
        if crate::proxy::needs_relay()
            && let Err(e) = rt.block_on(crate::proxy::start_relay())
        {
            log::warn!("proxy relay: {e:#}");
        }

        // Initialize Spotify client from saved vault tokens if available
        let saved_tokens: Option<crate::spotify::auth::AuthTokens> = crate::vault::get("spotify_tokens", &data_dir)
            .and_then(|bytes: Vec<u8>| serde_json::from_slice(&bytes).ok());
        let has_spotify_tokens = saved_tokens.is_some();
        let initial_client_id = std::env::var("SPOTIFY_CLIENT_ID")
            .ok()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| crate::spotify::auth::DEFAULT_SPOTIFY_CLIENT_ID.to_owned());
        let spotify_client = Arc::new(tokio::sync::RwLock::new(
            crate::spotify::SpotifyClient::new(
                initial_client_id.clone(),
                saved_tokens,
            )
        ));
        let pkce_session = Arc::new(tokio::sync::RwLock::new(None));
        let spotify_client_id = Arc::new(std::sync::RwLock::new(initial_client_id));

        let backend = Self {
            rt: Arc::new(rt),
            api,
            tx,
            audio,
            wake,
            prefetched: Default::default(),
            standby: Default::default(),
            prepared_meta: Default::default(),
            prefetch_seq: Default::default(),
            recent_lyrics: Default::default(),
            warm_urls: Default::default(),
            spotify_remote: Default::default(),
            spotify_matches: Default::default(),
            current: Default::default(),
            data_dir,
            lyrics,
            translate,
            jsc,
            premium: Arc::new(tokio::sync::Mutex::new(Err(None))),
            hq: Default::default(),
            hires: Default::default(),
            atmos: Default::default(),
            reverted: Default::default(),
            songs: Default::default(),
            spotify: spotify_client,
            pkce_session,
            spotify_client_id,
            pathfinder: Default::default(),
        };
        let has_sp_dc = crate::vault::get("spotify sp_dc", &backend.data_dir).is_some();
        if has_spotify_tokens || has_sp_dc {
            let this = backend.clone();
            backend.rt.spawn(async move {
                if let Some(pf) = this.spotify_pathfinder().await
                    && let Ok(acc) = pf.account().await
                {
                    let display = (!acc.name.trim().is_empty()).then_some(acc.name);
                    let user = crate::spotify::UserProfile {
                        id: "spotify".to_string(),
                        display_name: display.or_else(|| Some("Spotify".to_string())),
                        email: None,
                        country: None,
                        product: None,
                        images: Vec::new(),
                    };
                    let _ = this.tx.send(Resp::SpotifyLoggedIn(user));
                    (this.wake)();
                    this.request(Req::Home(None));
                    this.request(Req::Library);
                    return;
                }
                let (res, retry_secs) = {
                    let mut client = this.spotify.write().await;
                    let me_res = client.get_me().await;
                    if let Some(tokens) = client.take_refreshed_tokens()
                        && let Ok(bytes) = serde_json::to_vec(&tokens)
                    {
                        let _ = crate::vault::set("spotify_tokens", &this.data_dir, &bytes);
                    }
                    match me_res {
                        Ok(user) => (Ok(user), None),
                        Err(crate::spotify::SpotifyApiError::RateLimited { retry_after_secs }) => {
                            log::warn!("Spotify /v1/me rate-limited ({retry_after_secs}s); scheduling background reload after cooldown");
                            (
                                Ok(crate::spotify::UserProfile {
                                    id: "spotify".to_string(),
                                    display_name: Some("Spotify User".to_string()),
                                    email: None,
                                    country: None,
                                    product: None,
                                    images: Vec::new(),
                                }),
                                Some(retry_after_secs),
                            )
                        }
                        Err(e) => (Err(e), None),
                    }
                };
                if let Ok(user) = res {
                    let _ = this.tx.send(Resp::SpotifyLoggedIn(user));
                    (this.wake)();
                    this.request(Req::Home(None));
                }
                if let Some(wait_secs) = retry_secs {
                    tokio::time::sleep(std::time::Duration::from_secs(wait_secs.min(120) + 1)).await;
                    let maybe_user = {
                        let mut client = this.spotify.write().await;
                        client.get_me().await.ok()
                    };
                    if let Some(user) = maybe_user {
                        log::info!("Spotify rate-limit cooldown ended; syncing profile, home, and library");
                        let _ = this.tx.send(Resp::SpotifyLoggedIn(user));
                        (this.wake)();
                    }
                    this.request(Req::Home(None));
                    this.request(Req::Library);
                }
            });
        }
        backend.keep_signed_in();
        Ok(backend)
    }
}

/// Fetches the current Spotify profile, falling back to a minimal placeholder
/// if `/v1/me` is rate-limited (HTTP 429) so already-issued tokens still log in.
async fn get_me_or_fallback(
    client: &mut crate::spotify::SpotifyClient,
) -> Result<crate::spotify::UserProfile, crate::spotify::SpotifyApiError> {
    match client.get_me().await {
        Ok(user) => Ok(user),
        Err(crate::spotify::SpotifyApiError::RateLimited { retry_after_secs }) => {
            log::warn!("Spotify /v1/me rate-limited ({retry_after_secs}s); proceeding with fallback profile");
            Ok(crate::spotify::UserProfile {
                id: "spotify".to_string(),
                display_name: Some("Spotify User".to_string()),
                email: None,
                country: None,
                product: None,
                images: Vec::new(),
            })
        }
        Err(e) => Err(e),
    }
}

impl Backend {
    async fn persist_refreshed_spotify_tokens(&self) {
        if let Ok(mut client) = self.spotify.try_write()
            && let Some(tokens) = client.take_refreshed_tokens()
            && let Ok(bytes) = serde_json::to_vec(&tokens)
        {
            let _ = crate::vault::set("spotify_tokens", &self.data_dir, &bytes);
        }
    }

    async fn has_spotify_session(&self) -> bool {
        self.spotify.read().await.is_logged_in()
            || crate::vault::get("spotify sp_dc", &self.data_dir).is_some()
    }

    async fn spotify_sp_dc(&self) -> Option<String> {
        if let Some(sp_dc) = self
            .spotify
            .read()
            .await
            .tokens()
            .and_then(|t| t.refresh_token.strip_prefix(crate::spotify::auth::WEB_PLAYER_REFRESH_PREFIX))
            .map(str::to_owned)
            .filter(|s| !s.trim().is_empty())
        {
            return Some(sp_dc);
        }
        crate::vault::get("spotify sp_dc", &self.data_dir)
            .and_then(|b| String::from_utf8(b).ok())
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
    }

    async fn spotify_pathfinder(&self) -> Option<Arc<crate::transfer::spotify::Client>> {
        let sp_dc = self.spotify_sp_dc().await?;
        let mut slot = self.pathfinder.lock().await;
        if let Some((cached_dc, created, client)) = slot.as_ref()
            && *cached_dc == sp_dc
            && created.elapsed() < std::time::Duration::from_secs(2700)
        {
            return Some(client.clone());
        }
        match crate::transfer::spotify::Client::connect(Some(&sp_dc), &self.data_dir).await {
            Ok(client) => {
                let arc = Arc::new(client);
                *slot = Some((sp_dc, std::time::Instant::now(), arc.clone()));
                Some(arc)
            }
            Err(e) => {
                log::warn!("Spotify Pathfinder connect failed: {e:#}");
                None
            }
        }
    }

    async fn spotify_home_shelves(&self, me: bool) -> Vec<crate::model::Shelf> {
        let mut shelves = Vec::new();
        let mut pf_home_shelves = Vec::new();
        let mut liked_tracks: Vec<Track> = Vec::new();
        let mut playlist_cards: Vec<Card> = Vec::new();
        let mut first_playlist_id: Option<String> = None;

        // 1. Prefer Pathfinder GraphQL when `sp_dc` is present (never hits /v1/me 429 rate-limits).
        if let Some(pf) = self.spotify_pathfinder().await {
            let (home_res, liked_res, acc_res) = tokio::join!(pf.home(), pf.liked_page(16), pf.account());
            if let Ok(home_shelves) = home_res {
                pf_home_shelves = home_shelves;
            }
            if let Ok((tracks, _)) = liked_res {
                liked_tracks = tracks.iter().filter_map(|t| t.to_model_track()).collect();
            }
            if let Ok(acc) = acc_res {
                for entry in acc.library {
                    if let crate::transfer::spotify::Source::Playlist(id) = entry.source {
                        if first_playlist_id.is_none() {
                            first_playlist_id = Some(id.clone());
                        }
                        playlist_cards.push(Card {
                            title: entry.name,
                            subtitle: if entry.owner.is_empty() {
                                "Spotify Playlist".to_owned()
                            } else {
                                format!("Playlist • {}", entry.owner)
                            },
                            links: Vec::new(),
                            thumbs: entry
                                .art
                                .into_iter()
                                .map(|url| crate::model::Thumb { url, width: 640, height: 640 })
                                .collect(),
                            round: false,
                            target: Target::Playlist(id),
                        });
                        if playlist_cards.len() >= 12 {
                            break;
                        }
                    }
                }
            }
            if liked_tracks.is_empty() {
                let fallback_id = first_playlist_id
                    .as_deref()
                    .unwrap_or("37i9dQZF1DXcBWIGoYBM5M");
                if let Ok(pl) = pf.playlist(fallback_id, |_, _| {}).await {
                    liked_tracks = pl
                        .tracks
                        .iter()
                        .filter_map(|t| t.to_model_track())
                        .take(12)
                        .collect();
                }
            }
        } else {
            let mut client = self.spotify.write().await;
            if client.has_scope("user-top-read")
                && let Ok(top) = client.get_top_tracks(12).await
            {
                liked_tracks = top.items.into_iter().map(|t| t.to_track()).collect();
            }
            if liked_tracks.is_empty()
                && let Ok(saved) = client.get_saved_tracks(12, 0).await
            {
                liked_tracks = saved.items.into_iter().map(|i| i.track.to_track()).collect();
            }
            if let Ok(playlists) = client.get_user_playlists(12, 0).await {
                playlist_cards = playlists.items.into_iter().map(|pl| pl.to_card()).collect();
            }
            drop(client);
            // Fall back to anonymous Spotify Pathfinder so real Spotify cards/shelves still show
            // even while the shared PKCE Client ID is rate-limited (HTTP 429).
            if let Ok(anon_pf) = crate::transfer::spotify::Client::connect(None, &self.data_dir).await {
                if let Ok(home_shelves) = anon_pf.home().await {
                    pf_home_shelves = home_shelves;
                }
                if liked_tracks.is_empty()
                    && let Ok(pl) = anon_pf.playlist("37i9dQZF1DXcBWIGoYBM5M", |_, _| {}).await
                {
                    liked_tracks = pl
                        .tracks
                        .iter()
                        .filter_map(|t| t.to_model_track())
                        .take(12)
                        .collect();
                }
            }
        }

        // 2. Build a fresh "Recommended from your Spotify" shelf seeded from the user's top Spotify song.
        if let Some(seed) = liked_tracks.first() {
            let query = format!("{} {}", seed.title, seed.artist_line());
            if let Ok(hits) = ytm::search_songs(&self.api, query.trim(), me).await
                && let Some(ytm_seed) = hits.into_iter().next()
                && let Ok(mut recs) = ytm::radio(&self.api, &ytm_seed.id, false, 16).await
            {
                recs.retain(|t| t.id != ytm_seed.id);
                recs.truncate(12);
                if !recs.is_empty() {
                    let rows = recs.len().clamp(1, 4);
                    shelves.push(crate::model::Shelf {
                        title: "Recommended from your Spotify".to_string(),
                        strapline: Some(format!("BECAUSE YOU LISTEN TO {}", seed.title.to_uppercase())),
                        strap_thumb: seed.thumbs.first().map(|t| t.url.clone()),
                        kind: crate::model::ShelfKind::Songs { tracks: recs, rows },
                    });
                }
            }
        }

        // 3. Include Spotify's own Home card/song shelves (Made For You, Popular radio, Albums, Charts, etc.).
        shelves.extend(pf_home_shelves.into_iter().take(6));

        // 4. Add the user's own Spotify Liked / Top Songs shelf.
        if !liked_tracks.is_empty() {
            liked_tracks.truncate(12);
            let rows = liked_tracks.len().clamp(1, 4);
            shelves.push(crate::model::Shelf {
                title: "Your Spotify Songs".to_string(),
                strapline: Some("FROM YOUR SPOTIFY LIBRARY".to_string()),
                strap_thumb: None,
                kind: crate::model::ShelfKind::Songs { tracks: liked_tracks, rows },
            });
        }

        // 5. Add the user's Spotify Playlists shelf.
        if !playlist_cards.is_empty() {
            shelves.push(crate::model::Shelf {
                title: "Your Spotify Playlists".to_string(),
                strapline: Some("SPOTIFY LIBRARY".to_string()),
                strap_thumb: None,
                kind: crate::model::ShelfKind::Cards(playlist_cards),
            });
        }
        shelves
    }

    pub fn set_spotify_client_id(&self, raw: &str) {
        let id = raw.trim();
        let effective = if !id.is_empty() {
            id.to_owned()
        } else {
            std::env::var("SPOTIFY_CLIENT_ID")
                .ok()
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| crate::spotify::auth::DEFAULT_SPOTIFY_CLIENT_ID.to_owned())
        };
        *self.spotify_client_id.write().unwrap() = effective.clone();
        let sp = self.spotify.clone();
        self.rt.spawn(async move {
            sp.write().await.set_client_id(effective);
        });
    }

    /// Refresh the session's cookies every few minutes, as an open YouTube tab does:
    /// Google signs out a copy that stops taking new ones.
    fn keep_signed_in(&self) {
        const EVERY: std::time::Duration = std::time::Duration::from_secs(10 * 60);
        let this = self.clone();
        self.rt.spawn(async move {
            loop {
                if this.api.account().is_some() {
                    this.api.ensure_visitor().await;
                    match this.api.rotate().await {
                        Ok(()) => log::debug!("session cookies refreshed"),
                        Err(e) if e.is::<webmusic::Revoked>() => this.check_session().await,
                        Err(e) => log::info!("refreshing session cookies failed: {e:#}"),
                    }
                }
                tokio::time::sleep(EVERY).await;
            }
        });
    }

    /// Something suggested Google signed the session out. When YouTube confirms it no
    /// longer knows the session, sign out here too and say so, rather than every
    /// signed-in page failing on its own.
    async fn check_session(&self) {
        // Several requests answered at once ask together; one check is enough.
        static CHECKING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
        let _one = CHECKING.lock().await;
        if self.api.account().is_none() {
            return;
        }
        // Signing out deletes the session, so only once youtube.com shows it signed out
        // twice, a minute apart (each after a rotation, which can bring it back). One
        // signed-out answer can be a hiccup (throttling, a consent or "unusual traffic"
        // page), and a refused rotation alone isn't proof either: the clients whose
        // sessions last never sign out on their own.
        for attempt in 0..2 {
            if let Err(e) = self.api.rotate().await {
                log::info!("rotating cookies while checking the session: {e:#}");
            }
            let Some(account) = self.api.account() else { return };
            match self.api.session_from_cookie(&account.cookie).await {
                Ok(_) => return,
                Err(e) if e.is::<ytmapi::NotSignedIn>() => {
                    log::warn!("signed-in session looks signed out ({}): {e:#}", if attempt == 0 { "checking again in a minute" } else { "twice" });
                    if attempt == 0 {
                        tokio::time::sleep(std::time::Duration::from_secs(60)).await;
                    }
                }
                // Offline, throttled or similar: nothing learned.
                Err(e) => {
                    log::info!("couldn't check the session: {e:#}");
                    return;
                }
            }
        }
        log::warn!("signed-in session no longer valid");
        self.forget_session().await;
        let _ = self.tx.send(Resp::LoggedIn(false));
        let _ = self.tx.send(Resp::Error("Your YouTube sign-in expired. Sign in again to get your library back".into()));
        self.wake();
    }

    /// Act as another of the account's channels. Not while likes of a selection or a
    /// transfer are running: they'd go on as the new channel.
    async fn switch_channel(&self, page_id: Option<String>, epoch: u64) -> anyhow::Result<u64> {
        let _likes = LIKES.try_lock().map_err(|_| anyhow::anyhow!("Wait until the likes going through are done"))?;
        // A Premium check running now is for the old channel: let it finish, then forget it.
        let mut premium = self.premium.lock().await;
        let epoch = self.api.switch_channel(page_id, epoch)?;
        *premium = Err(None);
        drop(premium);
        self.warm_signed_in();
        log::info!("switched channel");
        Ok(epoch)
    }

    async fn forget_session(&self) {
        self.api.sign_out();
        *self.premium.lock().await = Err(None);
        let profile = self.login_profile();
        let _ = tokio::task::spawn_blocking(move || crate::login::forget(&profile)).await;
    }

    pub fn api(&self) -> Arc<ytmapi::Api> {
        self.api.clone()
    }

    /// The shared client (see `proxy::http`).
    pub fn http(&self) -> reqwest::Client {
        crate::proxy::http()
    }

    pub fn spawn<F: Future<Output = ()> + Send + 'static>(&self, f: F) {
        self.rt.spawn(f);
    }

    pub fn wake(&self) {
        (self.wake)()
    }

    pub fn request(&self, req: Req) {
        let (what, quiet) = (req.name(), req.quiet());
        let play_gen = match &req {
            Req::Play { generation, .. } => Some(*generation),
            _ => None,
        };
        let collection = match &req {
            Req::Album { id, load } | Req::Playlist { id, load, .. } => Some((id.clone(), *load)),
            _ => None,
        };
        let this = self.clone();
        let t0 = std::time::Instant::now();
        let epoch = self.api.epoch();
        let task = self.rt.spawn(async move {
            let r = this.handle(req).await;
            log::debug!("{what}: done in {:?}", t0.elapsed());
            r
        });
        let this = self.clone();
        self.rt.spawn(async move {
            // A panic in a handler (or a library it calls) fails just this request,
            // reported like any other error.
            let resp = match task.await {
                Ok(resp) => resp,
                Err(e) if e.is_panic() => {
                    log::error!("{what}: request panicked");
                    match play_gen {
                        Some(generation) => Some(Resp::PlayError { generation, msg: "YouTube didn't respond properly".into() }),
                        None => (!quiet).then(|| Resp::Error(format!("{what} failed: YouTube didn't respond properly"))),
                    }
                }
                Err(_) => None,
            };
            // An album or playlist load that failed ends too, so its page stops waiting.
            if let Some((id, load)) = collection
                && !matches!(resp, Some(Resp::Collection { .. } | Resp::CollectionMore { .. }))
            {
                let _ = this.tx.send(Resp::ended(id, load));
            }
            // Asked as another sign-in or channel than the one now used: it isn't this one's.
            let resp = resp.filter(|r| {
                let stale = this.api.epoch() != epoch && r.is_account_scoped();
                if stale {
                    log::debug!("{what}: answer for the previous account or channel dropped");
                }
                !stale
            });
            if let Some(resp) = resp {
                let _ = this.tx.send(resp);
                this.wake();
            }
            if this.api.take_signed_out() {
                this.check_session().await;
            }
        });
    }

    async fn handle(&self, req: Req) -> Option<Resp> {
        let api = &*self.api;
        // Personalised pages ask as the account when signed in, like music.youtube.com.
        let me = self.is_logged_in();
        let (what, quiet) = (req.name(), req.quiet());
        let res: anyhow::Result<Option<Resp>> = async {
            Ok(Some(match req {
                Req::Home(params) => {
                    let spotify_logged_in = self.has_spotify_session().await;
                    if spotify_logged_in && params.is_none() {
                        let (ytm_res, sp_shelves) = tokio::join!(
                            ytm::home(api, None, me),
                            self.spotify_home_shelves(me)
                        );
                        let mut page = ytm_res.unwrap_or(crate::ytm::HomePage {
                            chips: Vec::new(),
                            shelves: Vec::new(),
                            continuation: None,
                        });
                        // Put Spotify shelves first so Spotify recommendations appear right at the top!
                        page.shelves = interleave_vec(sp_shelves, page.shelves);
                        Resp::Home(page)
                    } else {
                        Resp::Home(ytm::home(api, params.as_deref(), me).await?)
                    }
                }
                Req::HomeMore(token) => {
                    Resp::HomeMore(ytm::home_more(api, &token, me).await?)
                }
                Req::MoreQuickPicks(seed) => {
                    let tracks = ytm::radio(api, &seed, me, 0).await?;
                    Resp::QuickPicksMore { seed, tracks }
                }
                Req::Explore(preferred_artists) => self.explore(&preferred_artists, me).await?,
                Req::Search(query) => {
                    if query.trim().is_empty() {
                        return Ok(Some(Resp::Search(SearchResults {
                            query,
                            tracks: Vec::new(),
                            albums: Vec::new(),
                            artists: Vec::new(),
                            playlists: Vec::new(),
                        })));
                    }
                    let spotify_logged_in = self.spotify.read().await.is_logged_in();
                    if spotify_logged_in {
                        let sp_fut = async {
                            let mut client = self.spotify.write().await;
                            client.search(&query, &["track", "album", "artist", "playlist"], 20, 0).await
                        };
                        let (ytm_res, sp_res) = tokio::join!(self.search(query.clone(), me), sp_fut);
                        let (mut combined, ytm_err) = match ytm_res {
                            Ok(Resp::Search(s)) => (s, None),
                            Ok(other) => return Ok(Some(other)),
                            Err(e) => {
                                log::warn!("YouTube Music search error: {e:#}");
                                (
                                    SearchResults {
                                        query: query.clone(),
                                        tracks: Vec::new(),
                                        albums: Vec::new(),
                                        artists: Vec::new(),
                                        playlists: Vec::new(),
                                    },
                                    Some(e),
                                )
                            }
                        };
                        match sp_res {
                            Ok(res) => {
                                let sp_tracks: Vec<Track> = res.tracks.map(|p| p.items.into_iter().map(|t| t.to_track()).collect()).unwrap_or_default();
                                let sp_albums: Vec<Card> = res.albums.map(|p| p.items.into_iter().map(|a| a.to_card()).collect()).unwrap_or_default();
                                let sp_artists: Vec<Card> = res.artists.map(|p| p.items.into_iter().map(|a| a.to_card()).collect()).unwrap_or_default();
                                let sp_playlists: Vec<Card> = res.playlists.map(|p| p.items.into_iter().map(|pl| pl.to_card()).collect()).unwrap_or_default();
                                combined.tracks = merge_tracks(combined.tracks, sp_tracks);
                                combined.albums = merge_cards(combined.albums, sp_albums);
                                combined.artists = merge_cards(combined.artists, sp_artists);
                                combined.playlists = merge_cards(combined.playlists, sp_playlists);
                            }
                            Err(sp_err) => {
                                log::warn!("Spotify search error: {sp_err}");
                                if let Some(ytm_err) = ytm_err {
                                    return Err(ytm_err.context(format!("Spotify search also failed: {sp_err}")));
                                }
                            }
                        }
                        Resp::Search(combined)
                    } else {
                        self.search(query, me).await?
                    }
                }
                Req::Suggest { query, round } => {
                    let spotify_logged_in = self.spotify.read().await.is_logged_in();
                    let terms = if spotify_logged_in {
                        let mut client = self.spotify.write().await;
                        if let Ok(res) = client.search(&query, &["track", "artist"], 8, 0).await {
                            let mut suggestions = Vec::new();
                            if let Some(tracks) = res.tracks {
                                for t in tracks.items.into_iter().take(5) {
                                    suggestions.push(crate::ytm::Suggestion {
                                        text: format!("{} - {}", t.name, t.artists.first().map(|a| a.name.as_str()).unwrap_or("")),
                                        forget: None,
                                    });
                                }
                            }
                            suggestions
                        } else {
                            Vec::new()
                        }
                    } else {
                        ytm::suggestions(api, &query, me).await?.into_iter().take(8).collect()
                    };
                    Resp::Suggest { query, round, terms }
                }
                Req::ForgetSearch(token) => {
                    ytm::forget_search(api, &token).await?;
                    Resp::SearchForgotten
                }
                Req::Album { id, load } => {
                    let spotify_logged_in = self.has_spotify_session().await;
                    if spotify_logged_in && is_spotify_id(&id) {
                        if let Some(pf) = self.spotify_pathfinder().await {
                            match pf.album(&id).await {
                                Ok(c) => return Ok(Some(Resp::Collection { load, c, more: false })),
                                Err(e) => log::warn!("Spotify Pathfinder album {id} failed: {e:#}; trying Web API"),
                            }
                        }
                        let mut client = self.spotify.write().await;
                        let sp_album = client.get_album(&id).await?;
                        let c = sp_album.to_collection();
                        Resp::Collection { load, c, more: false }
                    } else {
                        Resp::Collection { load, c: ytm::album(api, &id).await?, more: false }
                    }
                }
                Req::Playlist { id, load, stream } => {
                    let spotify_logged_in = self.has_spotify_session().await;
                    if spotify_logged_in && (id == "LM" || id == "liked") {
                        if let Some(pf) = self.spotify_pathfinder().await
                            && let Ok((pf_tracks, total)) = pf.liked_page(50).await
                        {
                            let mut tracks: Vec<Track> = pf_tracks.iter().filter_map(|t| t.to_model_track()).collect();
                            if id == "LM" && me && let Ok(ytm_lm) = ytm::playlist(api, &id, me, None).await {
                                tracks = merge_tracks(tracks, ytm_lm.tracks);
                            }
                            let count = tracks.len();
                            let total = total.max(count as u64);
                            let c = Collection {
                                id: id.clone(),
                                is_album: false,
                                save_id: None,
                                title: "Liked Songs".to_string(),
                                subtitle: format!("{total} songs"),
                                artists: Vec::new(),
                                description: None,
                                thumbs: Vec::new(),
                                tracks,
                                set_ids: vec![None; count],
                                count: Some(total),
                                owned: true,
                            };
                            return Ok(Some(Resp::Collection { load, c, more: false }));
                        }
                        let sp_res = {
                            let mut client = self.spotify.write().await;
                            client.get_saved_tracks(50, 0).await
                        };
                        match sp_res {
                            Ok(page) => {
                                let sp_tracks: Vec<Track> = page.items.into_iter().map(|item| item.track.to_track()).collect();
                                let mut tracks = sp_tracks;
                                if id == "LM" && me && let Ok(ytm_lm) = ytm::playlist(api, &id, me, None).await {
                                    tracks = merge_tracks(tracks, ytm_lm.tracks);
                                }
                                let count = tracks.len();
                                let total = (page.total as usize).max(count) as u64;
                                let c = Collection {
                                    id: id.clone(),
                                    is_album: false,
                                    save_id: None,
                                    title: "Liked Songs".to_string(),
                                    subtitle: format!("{total} songs"),
                                    artists: Vec::new(),
                                    description: None,
                                    thumbs: Vec::new(),
                                    tracks,
                                    set_ids: vec![None; count],
                                    count: Some(total),
                                    owned: true,
                                };
                                Resp::Collection { load, c, more: false }
                            }
                            Err(e) if id == "LM" && me => {
                                log::warn!("Spotify saved tracks failed ({e}); falling back to YTM LM");
                                Resp::Collection { load, c: ytm::playlist(api, &id, me, None).await?, more: false }
                            }
                            Err(e) => return Err(e.into()),
                        }
                    } else if spotify_logged_in && is_spotify_id(&id) {
                        if let Some(pf) = self.spotify_pathfinder().await
                            && let Ok(pl) = pf.playlist(&id, |_, _| {}).await
                        {
                            let tracks: Vec<Track> = pl.tracks.iter().filter_map(|t| t.to_model_track()).collect();
                            let count = tracks.len();
                            let c = Collection {
                                id: id.clone(),
                                is_album: false,
                                save_id: None,
                                title: pl.name,
                                subtitle: format!("{count} songs"),
                                artists: Vec::new(),
                                description: None,
                                thumbs: tracks.first().map(|t| t.thumbs.clone()).unwrap_or_default(),
                                tracks,
                                set_ids: vec![None; count],
                                count: Some(count as u64),
                                owned: false,
                            };
                            return Ok(Some(Resp::Collection { load, c, more: false }));
                        }
                        let mut client = self.spotify.write().await;
                        let sp_playlist = client.get_full_playlist(&id).await?;
                        let c = sp_playlist.to_collection();
                        Resp::Collection { load, c, more: false }
                    } else if stream {
                        self.stream_playlist(id, load, me).await?
                    } else {
                        Resp::Collection { load, c: ytm::playlist(api, &id, me, None).await?, more: false }
                    }
                }
                Req::Artist(id) => {
                    let spotify_logged_in = self.spotify.read().await.is_logged_in();
                    if spotify_logged_in && is_spotify_id(&id) {
                        let mut client = self.spotify.write().await;
                        let sp_artist = client.get_artist(&id).await?;
                        if !sp_artist.genres.is_empty() {
                            let _ = self.tx.send(Resp::ArtistSignals {
                                genres: vec![(sp_artist.name.clone(), sp_artist.genres.clone())],
                                related: Vec::new(),
                            });
                        }
                        let top_tracks = client.get_artist_top_tracks(&id, None).await.unwrap_or_default();
                        let albums = client.get_artist_albums(&id, 20, 0).await.unwrap_or_default();
                        let page = sp_artist.to_artist_page(top_tracks, albums);
                        Resp::Artist(page)
                    } else {
                        Resp::Artist(ytm::artist(api, &id).await?)
                    }
                }
                Req::Library => {
                    let spotify_logged_in = self.has_spotify_session().await;
                    if spotify_logged_in {
                        let pf = self.spotify_pathfinder().await;
                        let sp_fut = async {
                            let mut pf_cards: Option<Result<Vec<Card>, String>> = None;
                            if let Some(pf) = pf {
                                let acc = pf.account().await;
                                let cards: Result<Vec<Card>, String> = acc
                                    .map(|a| {
                                        a.library
                                            .into_iter()
                                            .filter_map(|entry| match entry.source {
                                                crate::transfer::spotify::Source::Playlist(id) => Some(Card {
                                                    title: entry.name,
                                                    subtitle: if entry.owner.is_empty() {
                                                        "Spotify Playlist".to_owned()
                                                    } else {
                                                        format!("Spotify • {}", entry.owner)
                                                    },
                                                    links: Vec::new(),
                                                    thumbs: entry
                                                        .art
                                                        .into_iter()
                                                        .map(|url| crate::model::Thumb { url, width: 640, height: 640 })
                                                        .collect(),
                                                    round: false,
                                                    target: Target::Playlist(id),
                                                }),
                                                _ => None,
                                            })
                                            .collect()
                                    })
                                    .map_err(|e| e.to_string());
                                pf_cards = Some(cards);
                            }
                            let need_web_api_pl = match &pf_cards {
                                Some(Ok(cards)) if !cards.is_empty() => false,
                                _ => true,
                            };
                            if !need_web_api_pl {
                                return (pf_cards.unwrap(), Ok(Vec::new()));
                            }
                            let mut client = self.spotify.write().await;
                            let pl = if client.is_logged_in() {
                                client
                                    .get_user_playlists(50, 0)
                                    .await
                                    .map(|p| p.items.into_iter().map(|pl| pl.to_card()).collect())
                                    .map_err(|e| e.to_string())
                            } else {
                                pf_cards.unwrap_or_else(|| Ok(Vec::new()))
                            };
                            let al = if client.is_logged_in() {
                                client
                                    .get_saved_albums(50, 0)
                                    .await
                                    .map(|p| p.items.into_iter().map(|a| a.album.to_card()).collect())
                                    .map_err(|e| e.to_string())
                            } else {
                                Ok(Vec::new())
                            };
                            (pl, al)
                        };
                        let ytm_fut = async {
                            if me { self.library().await.ok() } else { None }
                        };
                        let ((sp_pl, sp_al), ytm_lib) = tokio::join!(sp_fut, ytm_fut);
                        let (mut playlists, mut playlists_failed) = match sp_pl {
                            Ok(cards) => (cards, false),
                            Err(e) => {
                                log::warn!("Spotify library playlists failed: {e}");
                                (Vec::new(), true)
                            }
                        };
                        let (mut albums, mut albums_failed) = match sp_al {
                            Ok(cards) => (cards, false),
                            Err(e) => {
                                log::warn!("Spotify library albums failed: {e}");
                                (Vec::new(), true)
                            }
                        };
                        if let Some(Resp::Library(ytm)) = ytm_lib {
                            if !ytm.playlists.is_empty() || !ytm.playlists_failed {
                                playlists = merge_cards(playlists, ytm.playlists);
                                playlists_failed &= ytm.playlists_failed;
                            }
                            if !ytm.albums.is_empty() || !ytm.albums_failed {
                                albums = merge_cards(albums, ytm.albums);
                                albums_failed &= ytm.albums_failed;
                            }
                        }
                        Resp::Library(Library {
                            playlists,
                            albums,
                            playlists_failed,
                            albums_failed,
                        })
                    } else {
                        self.library().await?
                    }
                }
                Req::History => Resp::History(ytm::history(api).await?),
                Req::Uploads => Resp::Uploads(ytm::uploads(api).await?),
                Req::Account => {
                    let (name, photo) = ytm::account(api).await?;
                    Resp::Account { name, photo }
                }
                Req::Channels => {
                    let epoch = api.epoch();
                    let list = ytm::channels(api).await?;
                    Resp::Channels(Channels { list, current: api.account().and_then(|a| a.channel().map(str::to_owned)), epoch })
                }
                Req::SwitchChannel { page_id, epoch } => match self.switch_channel(page_id.clone(), epoch).await {
                    Ok(epoch) => Resp::SwitchedChannel { page_id, epoch, error: None },
                    Err(e) => {
                        log::warn!("switching channel failed: {e:#}");
                        Resp::SwitchedChannel { page_id, epoch, error: Some(e.to_string()) }
                    }
                },
                Req::ServerQueue => match ytm::server_queue(api).await? {
                    Some(q) => Resp::ServerQueue(q),
                    None => return Ok(None),
                },
                Req::Upload(files) => self.upload(&files).await?,
                Req::Lyrics(track) => {
                    let video_id = track.id.clone();
                    Resp::Lyrics { lyrics: self.lyrics_for(&track).await, video_id }
                }
                Req::Segments { video_id } => {
                    let segments = crate::sponsorblock::segments(&self.http(), &video_id).await?;
                    Resp::Segments { video_id, segments }
                }
                Req::LyricsExtras { video_id, source, lines, lang, target } => {
                    let key = format!("{video_id}_{source}");
                    let Some(extras) = self.translate.extras(&key, &lines, lang.as_deref(), &target).await else { return Ok(None) };
                    Resp::LyricsExtras { video_id, source, target, extras }
                }
                Req::Art { key, url } => {
                    // The backdrop is a 64 px blur; fetch near that, not the 544 px art.
                    let url = model::sized(&url, 2 * crate::art::SIZE);
                    let bytes = self.http().get(&url).send().await?.error_for_status()?.bytes().await?;
                    let art = tokio::task::spawn_blocking(move || crate::art::process(&bytes)).await??;
                    Resp::Art { key, art }
                }
                Req::AppleArtist { id, name } => {
                    let info = crate::apple::artist(&self.http(), &name).await;
                    log::info!("apple artist '{name}': {}", match &info {
                        Some(a) => match &a.logo {
                            Some(l) => format!("'{}' wordmark {}x{}", a.name, l.w, l.h),
                            None => format!("'{}' in type (no wordmark)", a.name),
                        },
                        None => "no answer".to_owned(),
                    });
                    Resp::AppleArtist { id, info }
                }
                Req::AppleCover { key, album, artist, title } => {
                    let motion = match title.as_deref() {
                        Some(t) => crate::apple::song_motion(&self.http(), t, &artist, Some(&album)).await,
                        None => crate::apple::album_motion(&self.http(), &album, &artist).await,
                    };
                    if motion.is_none() {
                        log::debug!("apple: no motion sleeve for '{album}' by '{artist}'");
                    }
                    Resp::AppleCover { key, motion }
                }
                Req::ArtistSignature { key, endpoint, name } => {
                    let signature = crate::artist_signature::lookup(&self.http(), &endpoint, &name).await;
                    log::info!("artist signature: {}", match &signature {
                        Some(s) => format!("found one for '{name}' ({}x{})", s.width, s.height),
                        None => format!("none for '{name}'"),
                    });
                    Resp::ArtistSignature { key, signature }
                }
                Req::Radio { seed, song_of } => {
                    // A music video's radio is music videos; its song's is songs, as from the
                    // song itself. Spotify tracks resolve to their YouTube Music counterpart first.
                    let ytm_seed = if is_spotify_id(&seed) {
                        self.resolve_spotify_track(&seed, song_of.as_ref()).await.map(|m| m.id)
                    } else {
                        self.song_version(&seed, song_of.as_ref(), PREFETCH_SONG_WAIT).await.map(|s| s.id)
                    };
                    let from = ytm_seed.as_deref().unwrap_or(&seed);
                    let mut tracks = ytm::radio(api, from, false, 50).await?;
                    tracks.retain(|t| t.id != *from && t.id != seed);
                    Resp::Radio { seed, tracks }
                }
                Req::PlayCollection { target } => {
                    let spotify_logged_in = self.has_spotify_session().await;
                    let tracks = match &target {
                        Target::Album(id) => {
                            if spotify_logged_in && is_spotify_id(id) {
                                if let Some(pf) = self.spotify_pathfinder().await
                                    && let Ok(c) = pf.album(id).await
                                {
                                    c.tracks
                                } else {
                                    let mut client = self.spotify.write().await;
                                    client.get_album(id).await?.to_collection().tracks
                                }
                            } else {
                                ytm::album(api, id).await?.tracks
                            }
                        }
                        Target::Playlist(id) => {
                            if spotify_logged_in && is_spotify_id(id) {
                                if let Some(pf) = self.spotify_pathfinder().await
                                    && let Ok(pl) = pf.playlist(id, |_, _| {}).await
                                {
                                    pl.tracks.iter().filter_map(|t| t.to_model_track()).collect()
                                } else {
                                    let mut client = self.spotify.write().await;
                                    client.get_full_playlist(id).await?.to_collection().tracks
                                }
                            } else {
                                ytm::playlist(api, id, me, None).await?.tracks
                            }
                        }
                        Target::Artist(id) => {
                            if spotify_logged_in && is_spotify_id(id) {
                                let mut client = self.spotify.write().await;
                                client.get_artist_top_tracks(id, None).await?.into_iter().map(|t| t.to_track()).collect()
                            } else {
                                ytm::artist(api, id).await?.top
                            }
                        }
                        Target::Song(t) => vec![t.clone()],
                    };
                    Resp::PlayQueue { target, tracks }
                }
                Req::Download { track: t, for_video } => {
                    let path = self.download(&t, for_video).await?;
                    Resp::Downloaded { title: t.title, path }
                }
                Req::Play { video_id, generation, at, report, song_of, song, track } => {
                    if is_spotify_id(&video_id) {
                        if self.spotify.read().await.is_logged_in() {
                            let mut client = self.spotify.write().await;
                            let uri = if video_id.starts_with("spotify:track:") {
                                video_id.clone()
                            } else {
                                format!("spotify:track:{video_id}")
                            };
                            let pos_ms = if at.as_millis() > 0 { Some(at.as_millis() as u64) } else { None };
                            match client.play(None, Some(&[uri]), pos_ms).await {
                                Ok(()) => {
                                    self.spotify_remote.store(true, Ordering::Relaxed);
                                    self.clear_standby();
                                    return Ok(None);
                                }
                                Err(e) => {
                                    log::info!("Spotify Connect unavailable ({e}); matching local audio stream via title/artist");
                                }
                            }
                        }
                        self.spotify_remote.store(false, Ordering::Relaxed);
                        if let Some(ref sp_track) = track
                            && let Some(matched) = self.resolve_spotify_track(&video_id, Some(sp_track)).await
                        {
                            let _ = self.tx.send(Resp::PlayingAs {
                                generation,
                                listed: video_id.clone(),
                                song: Some(matched.clone()),
                            });
                            (self.wake)();
                            return match self
                                .start_playback(&video_id, None, Some(matched), Some(sp_track), generation, at, report)
                                .await
                            {
                                Ok(()) => Ok(None),
                                Err(e) => Ok(Some(Resp::PlayError { generation, msg: format!("{e:#}") })),
                            };
                        }
                        return Ok(Some(Resp::PlayError {
                            generation,
                            msg: "Couldn't find an audio stream or active Spotify Connect device for this track".to_owned(),
                        }));
                    }
                    self.spotify_remote.store(false, Ordering::Relaxed);
                    match self.start_playback(&video_id, song_of.as_ref(), song, track.as_ref(), generation, at, report).await {
                        Ok(()) => return Ok(None),
                        Err(e) => Resp::PlayError { generation, msg: format!("{e:#}") },
                    }
                },
                Req::Prefetch { video_id, song_of, track, current_track, mode, smart, smart_outro } => {
                    self.prefetch(video_id, song_of, track, current_track, mode, smart, smart_outro).await?;
                    return Ok(None);
                }
                Req::CancelPrefetch => {
                    self.prefetch_seq.fetch_add(1, Ordering::AcqRel);
                    self.audio.send(AudioCmd::ClearPrepared);
                    self.prepared_meta.lock().unwrap().take();
                    if let Some((_, s, d)) = self.standby.lock().unwrap().take() {
                        drop(d);
                        s.cancel();
                    }
                    if let Some((_, s)) = self.prefetched.lock().unwrap().take() {
                        s.cancel();
                    }
                    return Ok(None);
                }
                Req::CommitTransition { generation, video_id, listed, report } => {
                    self.commit_transition(generation, video_id, listed, report);
                    return Ok(None);
                }
                Req::WarmUrl { video_id, song_of } => {
                    self.warm_url(video_id, song_of).await?;
                    return Ok(None);
                }
                Req::Like { video_id, like } => {
                    let spotify_logged_in = self.spotify.read().await.is_logged_in();
                    if spotify_logged_in && is_spotify_id(&video_id) {
                        let mut client = self.spotify.write().await;
                        if like {
                            client.save_track(&video_id).await?;
                        } else {
                            client.remove_saved_track(&video_id).await?;
                        }
                    } else {
                        ytm::set_like(api, &video_id, like).await?;
                    }
                    Resp::Liked { video_id, like }
                }
                Req::LikeMany { video_ids, like } => self.like_many(video_ids, like).await?,
                Req::Dislike(video_id) => {
                    if is_spotify_id(&video_id) {
                        anyhow::bail!("Disliking Spotify tracks is not supported");
                    }
                    ytm::dislike(api, &video_id).await?;
                    Resp::Liked { video_id, like: false }
                }
                Req::CreatePlaylist { title, video_ids } => {
                    let spotify_logged_in = self.spotify.read().await.is_logged_in();
                    if spotify_logged_in && (!me || (!video_ids.is_empty() && video_ids.iter().all(|id| is_spotify_id(id)))) {
                        let mut client = self.spotify.write().await;
                        let user = client.get_me().await?;
                        let created = client.create_playlist(&user.id, &title, None, false).await?;
                        if !video_ids.is_empty() {
                            let uris: Vec<String> = video_ids.iter().map(|id| format!("spotify:track:{id}")).collect();
                            client.add_tracks_to_playlist(&created.id, &uris).await?;
                        }
                        Resp::PlaylistCreated { id: created.id, songs: video_ids.len() }
                    } else {
                        let id = match video_ids.as_slice() {
                            [] => ytm::create_playlist(api, &title, None).await?,
                            [one] => ytm::create_playlist(api, &title, Some(one)).await?,
                            many => ytm::create_playlist_with(api, &title, many).await?,
                        };
                        Resp::PlaylistCreated { id, songs: video_ids.len() }
                    }
                }
                Req::EditPlaylist { id, title, description, privacy } => {
                    if is_spotify_id(&id) {
                        anyhow::bail!("Editing Spotify playlist details is not supported");
                    }
                    ytm::edit_playlist(api, &id, &title, &description, privacy.as_deref()).await?;
                    Resp::PlaylistChanged { id, message: "Playlist updated" }
                }
                Req::AddToPlaylist { playlist_id, video_ids } => {
                    if is_spotify_id(&playlist_id) {
                        let mut client = self.spotify.write().await;
                        if !video_ids.iter().all(|id| is_spotify_id(id)) {
                            anyhow::bail!("Cannot add non-Spotify tracks to a Spotify playlist");
                        }
                        let uris: Vec<String> = video_ids.iter().map(|id| format!("spotify:track:{id}")).collect();
                        client.add_tracks_to_playlist(&playlist_id, &uris).await?;
                    } else {
                        ytm::add_videos(api, &playlist_id, &video_ids).await?;
                    }
                    Resp::PlaylistChanged { id: playlist_id, message: "Added to playlist" }
                }
                Req::RemoveFromPlaylist { playlist_id, items } => {
                    if is_spotify_id(&playlist_id) {
                        let mut client = self.spotify.write().await;
                        if !items.iter().all(|(id, _)| is_spotify_id(id)) {
                            anyhow::bail!("Cannot remove non-Spotify tracks from a Spotify playlist");
                        }
                        let uris: Vec<String> = items.iter().map(|(id, _)| format!("spotify:track:{id}")).collect();
                        client.remove_tracks_from_playlist(&playlist_id, &uris).await?;
                    } else {
                        ytm::remove_videos(api, &playlist_id, &items).await?;
                    }
                    Resp::PlaylistChanged { id: playlist_id, message: "Removed from playlist" }
                }
                Req::DeletePlaylist(id) => {
                    if is_spotify_id(&id) {
                        anyhow::bail!("Deleting Spotify playlists is not supported");
                    }
                    ytm::delete_playlist(api, &id).await?;
                    Resp::PlaylistChanged { id, message: "Playlist deleted" }
                }
                Req::Collaboration(id) => Resp::Collaboration(ytm::collaboration(api, &id).await?),
                Req::SetCollaboration { info, change } => {
                    ytm::set_collaboration(api, &info, change).await?;
                    Resp::Collaboration(ytm::collaboration(api, &info.playlist_id).await?)
                }
                Req::SaveCollection { id, save } => {
                    if is_spotify_id(&id) {
                        anyhow::bail!("Saving or removing Spotify collections is not supported here");
                    }
                    ytm::save_collection(api, &id, save).await?;
                    Resp::PlaylistChanged { id, message: if save { "Saved to library" } else { "Removed from library" } }
                }
                Req::SetCookie(input) => {
                    self.set_cookie(&input).await?;
                    *self.premium.lock().await = Err(None);
                    self.warm_signed_in();
                    log::info!("signed in");
                    Resp::LoggedIn(true)
                }
                Req::Logout => {
                    self.forget_session().await;
                    Resp::LoggedIn(false)
                }
                Req::SpotifyStartAuth { redirect_uri } => {
                    let client_id = self.spotify_client_id.read().unwrap().clone();
                    let session = crate::spotify::auth::generate_pkce_session(redirect_uri.clone());
                    let url = session.authorize_url(&client_id);
                    *self.pkce_session.write().await = Some(session);
                    if redirect_uri.contains("127.0.0.1:8989") {
                        crate::spotify::auth::listen_loopback_callback(8989);
                    }
                    crate::spotify::auth::open_browser(&url)?;
                    Resp::SpotifyAuthStarted
                }
                Req::SpotifyExchangeCode { code, state } => {
                    let client_id = self.spotify_client_id.read().unwrap().clone();
                    let mut lock = self.pkce_session.write().await;
                    if let Some(session) = lock.take() {
                        if session.state == state {
                            let http = self.http();
                            let tokens = crate::spotify::auth::exchange_code(
                                &http,
                                &client_id,
                                &session,
                                &code,
                            ).await?;
                            
                            // Save to client and vault
                            if let Ok(serialized) = serde_json::to_vec(&tokens) {
                                let _ = crate::vault::set("spotify_tokens", &self.data_dir, &serialized);
                            }
                            let mut client = self.spotify.write().await;
                            client.set_tokens(Some(tokens));
                            let user = get_me_or_fallback(&mut client).await?;
                            Resp::SpotifyLoggedIn(user)
                        } else {
                            anyhow::bail!("Spotify auth state mismatch (CSRF protection)");
                        }
                    } else {
                        anyhow::bail!("No active Spotify authorization session found");
                    }
                }
                Req::SpotifyLoginCookie(sp_dc) => {
                    let _ = crate::vault::set("spotify sp_dc", &self.data_dir, sp_dc.as_bytes());
                    *self.pathfinder.lock().await = None;
                    let access_token = crate::transfer::spotify::web_player_access_token(&sp_dc).await?;
                    let tokens = crate::spotify::auth::web_player_tokens(access_token, &sp_dc);
                    if let Ok(serialized) = serde_json::to_vec(&tokens) {
                        let _ = crate::vault::set("spotify_tokens", &self.data_dir, &serialized);
                    }
                    let mut client = self.spotify.write().await;
                    client.set_tokens(Some(tokens));
                    drop(client);
                    let user = if let Some(pf) = self.spotify_pathfinder().await
                        && let Ok(acc) = pf.account().await
                    {
                        crate::spotify::UserProfile {
                            id: "spotify".to_string(),
                            display_name: (!acc.name.trim().is_empty()).then_some(acc.name).or_else(|| Some("Spotify".to_string())),
                            email: None,
                            country: None,
                            product: None,
                            images: Vec::new(),
                        }
                    } else {
                        let mut client = self.spotify.write().await;
                        get_me_or_fallback(&mut client).await?
                    };
                    Resp::SpotifyLoggedIn(user)
                }
                Req::SpotifyCancelAuth => Resp::SpotifyAuthCancelled,
                Req::SpotifyLogout => {
                    self.spotify_remote.store(false, Ordering::Relaxed);
                    *self.pathfinder.lock().await = None;
                    let mut client = self.spotify.write().await;
                    client.set_tokens(None);
                    let _ = crate::vault::delete("spotify_tokens", &self.data_dir);
                    let _ = crate::vault::delete("spotify sp_dc", &self.data_dir);
                    crate::login::forget(&self.data_dir.join("webview-spotify"));
                    Resp::SpotifyLoggedOut
                }
                Req::SpotifyPlay { uri, position_ms } => {
                    let mut client = self.spotify.write().await;
                    let uris = [uri];
                    client.play(None, Some(&uris), position_ms).await?;
                    Resp::PlaybackAcknowledged
                }
                Req::SyncSpotifyHistory => {
                    let mut client = self.spotify.write().await;
                    if client.tokens().is_none() {
                        return Ok(Some(Resp::SyncedSpotifyHistory {
                            records: Vec::new(),
                            needs_reauth: true,
                            error: Some("Spotify authorization missing. Sign in to Spotify in Settings to sync history.".into()),
                        }));
                    }
                    if !client.has_recently_played_scope() {
                        return Ok(Some(Resp::SyncedSpotifyHistory {
                            records: Vec::new(),
                            needs_reauth: true,
                            error: Some("Spotify needs re-authorization in Settings to grant 'user-read-recently-played' for sync.".into()),
                        }));
                    }
                    match client.get_recently_played().await {
                        Ok(resp) => {
                            let mut records = Vec::with_capacity(resp.items.len());
                            for item in resp.items {
                                let Some(played_at_unix) = crate::local_data::parse_iso8601_unix(&item.played_at) else {
                                    continue;
                                };
                                let dur_secs = ((item.track.duration_ms / 1000) as u32).max(1);
                                let artist = item
                                    .track
                                    .artists
                                    .iter()
                                    .map(|a| a.name.as_str())
                                    .collect::<Vec<_>>()
                                    .join(", ");
                                let thumb_url = item
                                    .track
                                    .album
                                    .as_ref()
                                    .and_then(|a| a.images.first())
                                    .map(|img| img.url.clone());
                                records.push(crate::local_data::ListeningRecord {
                                    provider: "spotify".into(),
                                    track_id: item.track.id,
                                    played_at_unix,
                                    listened_seconds: dur_secs,
                                    completed: true,
                                    title: Some(item.track.name),
                                    artist: (!artist.is_empty()).then_some(artist),
                                    album: item.track.album.map(|a| a.name),
                                    thumb_url,
                                    duration_secs: Some(dur_secs),
                                    last_position_secs: None,
                                    after_transition: false,
                                    imported: true,
                                });
                            }
                            Resp::SyncedSpotifyHistory {
                                records,
                                needs_reauth: false,
                                error: None,
                            }
                        }
                        Err(e) => {
                            let (needs_reauth, msg) = classify_spotify_sync_error(&e);
                            Resp::SyncedSpotifyHistory {
                                records: Vec::new(),
                                needs_reauth,
                                error: Some(msg),
                            }
                        }
                    }
                }
                Req::ResolveHistoryMeta(ids) => {
                    let mut seen = std::collections::HashSet::new();
                    let batch: Vec<String> = ids
                        .into_iter()
                        .filter(|id| seen.insert(id.clone()))
                        .take(20)
                        .collect();
                    let results = futures_util::future::join_all(batch.into_iter().map(|id| async move {
                        let info = ytm::track_info(api, &id).await;
                        (id, info)
                    }))
                    .await;
                    let mut out = Vec::new();
                    for (id, res) in results {
                        let is_yt = crate::local_data::is_yt_video_id(&id);
                        match res {
                            Ok(Some(t)) => {
                                let line = t.artist_line();
                                let title = (!t.title.trim().is_empty() && t.title.trim() != id).then_some(t.title);
                                let thumb_url = is_yt
                                    .then(|| format!("https://i.ytimg.com/vi_webp/{id}/mqdefault.webp"))
                                    .or_else(|| crate::model::pick(&t.thumbs, 60).map(|u| crate::model::sized(u, 120)));
                                out.push((
                                    id,
                                    crate::local_data::TrackMeta {
                                        title,
                                        artist: (!line.is_empty()).then_some(line),
                                        album: t.album.map(|a| a.name),
                                        thumb_url,
                                        duration_secs: t.duration,
                                    },
                                ));
                            }
                            Ok(None) | Err(_) if is_yt => {
                                out.push((
                                    id.clone(),
                                    crate::local_data::TrackMeta {
                                        thumb_url: Some(format!("https://i.ytimg.com/vi_webp/{id}/mqdefault.webp")),
                                        ..Default::default()
                                    },
                                ));
                            }
                            Ok(None) | Err(_) => {}
                        }
                    }
                    Resp::ResolvedHistoryMeta(out)
                }
                Req::SpotifyPause => {
                    let mut client = self.spotify.write().await;
                    client.pause().await?;
                    Resp::PlaybackAcknowledged
                }
                Req::SpotifyNext => {
                    let mut client = self.spotify.write().await;
                    client.next().await?;
                    Resp::PlaybackAcknowledged
                }
                Req::SpotifyPrevious => {
                    let mut client = self.spotify.write().await;
                    client.previous().await?;
                    Resp::PlaybackAcknowledged
                }
                Req::SpotifySeek { position_ms } => {
                    let mut client = self.spotify.write().await;
                    client.seek(position_ms).await?;
                    Resp::PlaybackAcknowledged
                }
                Req::SpotifyPollState => {
                    let mut client = self.spotify.write().await;
                    let state = client.get_playback_state().await?;
                    Resp::SpotifyState(state)
                }
                Req::EnrichArtists(names) => {
                    let (genres, related) = enrich_artists(&self.http(), names).await;
                    Resp::ArtistSignals { genres, related }
                }
            }))
        }
        .await;
        self.persist_refreshed_spotify_tokens().await;
        res.unwrap_or_else(|e| {
            log::warn!("{what} failed: {e:#}");
            (!quiet).then(|| Resp::Error(format!("{what} failed: {e}")))
        })
    }

    /// Explore: the charts, and new albums by charting artists or the listener's own.
    async fn explore(&self, preferred_artists: &[String], me: bool) -> anyhow::Result<Resp> {
        let api = &*self.api;
        let (charts, new) = tokio::join!(ytm::charts(api), ytm::new_albums(api, me));
        let charts = charts?;
        Ok(Resp::Explore(Explore {
            new_albums: popular_new_albums(&new.unwrap_or_default(), &charts.artists, preferred_artists),
            charts: charts.playlists,
            top: charts.top,
        }))
    }

    /// Songs, albums, artists and playlists for a search, asked at once. Only the songs
    /// must arrive.
    async fn search(&self, query: String, me: bool) -> anyhow::Result<Resp> {
        let api = &*self.api;
        let (t, al, ar, pl) = tokio::join!(
            ytm::search_songs(api, &query, me),
            ytm::search_cards(api, &query, ytm::Filter::Albums, me),
            ytm::search_cards(api, &query, ytm::Filter::Artists, me),
            ytm::search_cards(api, &query, ytm::Filter::Playlists, me),
        );
        Ok(Resp::Search(SearchResults {
            tracks: t?,
            albums: al.unwrap_or_default(),
            artists: ar.unwrap_or_default(),
            playlists: pl.unwrap_or_default(),
            query,
        }))
    }

    /// Saved playlists and albums.
    async fn library(&self) -> anyhow::Result<Resp> {
        let api = &*self.api;
        // Liked songs are Liked Music, loaded like any playlist. Each half shows
        // without the other; it only fails when both do.
        let (pls, albums) = tokio::join!(ytm::saved_playlists(api), ytm::saved_albums(api));
        let pls = match (pls, &albums) {
            (Err(e), Err(_)) => return Err(e),
            (pls, _) => pls,
        };
        if let Err(e) = &pls {
            log::warn!("saved playlists didn't load: {e:#}");
        }
        if let Err(e) = &albums {
            log::warn!("saved albums didn't load: {e:#}");
        }
        Ok(Resp::Library(Library {
            playlists_failed: pls.is_err(),
            albums_failed: albums.is_err(),
            playlists: pls.map(|p| p.into_iter().filter(saved_playlist_visible).collect()).unwrap_or_default(),
            albums: albums.unwrap_or_default(),
        }))
    }

    /// Upload songs, then refresh the uploads while YouTube Music processes them.
    async fn upload(&self, files: &[PathBuf]) -> anyhow::Result<Resp> {
        let api = &*self.api;
        let session = api.account().ok_or_else(|| anyhow::anyhow!("sign in to upload music"))?;
        let (mut done, mut failed) = (0, Vec::new());
        for f in files {
            let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            match session.upload(&self.http(), f).await {
                Ok(()) => done += 1,
                Err(e) => {
                    log::warn!("upload {name}: {e:#}");
                    failed.push(name);
                }
            }
        }
        if done > 0 {
            // YouTube Music needs a little while to process new uploads.
            let this = self.clone();
            self.rt.spawn(async move {
                for wait in [20, 40, 60] {
                    tokio::time::sleep(std::time::Duration::from_secs(wait)).await;
                    if let Ok(t) = ytm::uploads(&this.api).await {
                        let _ = this.tx.send(Resp::Uploads(t));
                        this.wake();
                    }
                }
            });
        }
        Ok(Resp::Uploaded { done, failed })
    }

    /// Resolve a Spotify track to its YouTube Music counterpart using the same search logic
    /// for both `Req::Play` and `prefetch`, caching the match so it isn't searched twice.
    async fn resolve_spotify_track(&self, sp_id: &str, track: Option<&Track>) -> Option<Track> {
        if let Some(cached) = self.spotify_matches.lock().unwrap().get(sp_id).cloned() {
            return Some(cached);
        }
        let sp_track = track?;
        let query = format!("{} {}", sp_track.title, sp_track.artist_line());
        let hits = ytm::search_songs(&self.api, query.trim(), self.is_logged_in()).await.ok()?;
        let matched = hits.into_iter().next()?;
        let mut cache = self.spotify_matches.lock().unwrap();
        if cache.len() >= 256 {
            cache.clear();
        }
        cache.insert(sp_id.to_owned(), matched.clone());
        Some(matched)
    }

    /// Open the next song's stream ahead of time and pre-decode its container headers.
    /// Runs a parallel 4.5 s lyrics prefetch for `lookahead(1)` without delaying audio setup,
    /// and computes a `TransitionPlan` when smart transition is active.
    async fn prefetch(
        &self,
        video_id: String,
        song_of: Option<Track>,
        track: Option<Track>,
        current_track: Option<Track>,
        mode: crate::audio::NextMode,
        smart: Option<crate::transition::TransitionSettings>,
        smart_outro: bool,
    ) -> anyhow::Result<()> {
        const LYRICS_PREFETCH_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(4500);

        if self.is_spotify_remote() {
            return Ok(());
        }
        let seq = self.prefetch_seq.fetch_add(1, Ordering::AcqRel) + 1;
        // For the play it was asked during: a skip in the meantime makes it moot.
        let generation = self.audio.status.wanted_gen.load(Ordering::Relaxed);
        let listed_id = video_id.clone();
        // Looked up now, so the play doesn't wait for it. Spotify fallback tracks resolve via
        // the exact same matcher as `Req::Play`.
        let song = if is_spotify_id(&video_id) {
            let Some(matched) = self.resolve_spotify_track(&video_id, track.as_ref()).await else {
                log::info!("prefetch: no YouTube match for Spotify track {video_id}");
                return Ok(());
            };
            Some(matched)
        } else {
            self.song_version(&video_id, song_of.as_ref(), PREFETCH_SONG_WAIT).await
        };
        let meta = song.clone().or_else(|| song_of.clone()).or_else(|| track);
        let video_id = song.as_ref().map_or(video_id, |s| s.id.clone());

        // Start parallel lyrics prefetch immediately if track duration is already known,
        // so it overlaps network stream setup without delaying `PrepareNext`.
        let mut lyrics_rx = if let Some(mut l_track) = meta.clone().filter(|t| t.duration.is_some()) {
            l_track.id = video_id.clone();
            let (ltx, lrx) = tokio::sync::oneshot::channel();
            let this = self.clone();
            self.rt.spawn(async move {
                let res = tokio::time::timeout(LYRICS_PREFETCH_TIMEOUT, this.lyrics_for_known(&l_track))
                    .await
                    .ok();
                let _ = ltx.send(res);
            });
            Some(lrx)
        } else {
            None
        };

        // Give the playing song up to 5 s of full bandwidth first, without starving the 30 s window.
        let playing_pair = self.current.lock().unwrap().clone();
        if let Some((_, ref s)) = playing_pair {
            let _ = tokio::time::timeout(std::time::Duration::from_secs(5), s.finished()).await;
        }
        if self.is_spotify_remote()
            || self.prefetch_seq.load(Ordering::Acquire) != seq
            || self.audio.status.wanted_gen.load(Ordering::Relaxed) != generation
            || self.prepared_meta.lock().unwrap().as_ref().is_some_and(|(id, _, _, _)| *id == video_id)
            || self.standby.lock().unwrap().as_ref().is_some_and(|(id, _, _)| *id == video_id)
            || self.prefetched.lock().unwrap().as_ref().is_some_and(|(id, _)| *id == video_id)
        {
            return Ok(());
        }
        log::info!("prefetch: start {listed_id} -> {video_id} (mode {mode:?}, smart={})", smart.is_some());
        let shared = self.open_stream(&video_id, true, meta.as_ref(), None).await?;
        if self.audio.status.wanted_gen.load(Ordering::Relaxed) != generation
            || self.prefetch_seq.load(Ordering::Acquire) != seq
            || self.is_spotify_remote()
        {
            shared.cancel();
            return Ok(());
        }

        // If `meta` lacked a listed duration, start the bounded lyrics prefetch now using stream duration.
        if lyrics_rx.is_none()
            && shared.duration_ms > 0
            && let Some(mut l_track) = meta.clone()
        {
            l_track.id = video_id.clone();
            l_track.duration = Some((shared.duration_ms / 1000) as u32);
            let (ltx, lrx) = tokio::sync::oneshot::channel();
            let this = self.clone();
            self.rt.spawn(async move {
                let res = tokio::time::timeout(LYRICS_PREFETCH_TIMEOUT, this.lyrics_for_known(&l_track))
                    .await
                    .ok();
                let _ = ltx.send(res);
            });
            lyrics_rx = Some(lrx);
        }

        let ready_lyrics_b = if let Some(rx) = &mut lyrics_rx {
            match rx.try_recv() {
                Ok(done) => {
                    lyrics_rx = None;
                    done
                }
                Err(tokio::sync::oneshot::error::TryRecvError::Closed) => {
                    lyrics_rx = None;
                    None
                }
                Err(tokio::sync::oneshot::error::TryRecvError::Empty) => None,
            }
        } else {
            None
        }
        .or_else(|| self.cached_lyrics(&video_id));

        let current_pair = self.current.lock().unwrap().clone().or(playing_pair);
        let a_id = current_pair
            .as_ref()
            .map(|(id, _)| id.clone())
            .or_else(|| current_track.as_ref().map(|t| t.id.clone()))
            .unwrap_or_default();
        let a_shared = current_pair.as_ref().map(|(_, s)| s.clone());
        let lyrics_a = self.cached_lyrics(&a_id);
        let live_rms_a = self.audio.status.current_body_rms();
        let live_bpm_a = self.audio.status.bpm();

        let shared_for_decode = shared.clone();
        let vid_for_decode = video_id.clone();
        let vid_for_plan = video_id.clone();
        let meta_for_plan = meta.clone();
        let cur_track_for_plan = current_track.clone();
        let smart_for_plan = smart.clone();
        let a_id_for_plan = a_id.clone();
        let a_shared_for_plan = a_shared.clone();
        let lyrics_a_for_plan = lyrics_a.clone();

        let prep_res = tokio::task::spawn_blocking(move || -> anyhow::Result<(stream::TrackDecoder, crate::audio::NextMode, Option<crate::transition::TransitionPlan>, bool)> {
            let mut decoder = stream::decoder_standby(shared_for_decode.clone())?;
            let Some(mut cfg) = smart_for_plan else {
                return Ok((decoder, mode, None, true));
            };
            cfg.bpm_a = live_bpm_a;
            cfg.bpm_b = shared_for_decode.tempo.get().copied().flatten();
            let dur_a = crate::transition::resolve_duration_secs(a_shared_for_plan.as_deref(), cur_track_for_plan.as_ref()).unwrap_or(0.0);
            let dur_b = crate::transition::resolve_duration_secs(Some(&shared_for_decode), meta_for_plan.as_ref()).unwrap_or(0.0);
            let mut prof_a = crate::transition::analyze_track_with_opts(
                &a_id_for_plan,
                dur_a,
                lyrics_a_for_plan.as_ref(),
                a_shared_for_plan.as_ref(),
                cfg.battery_saver,
            );
            if let Some(rms) = live_rms_a {
                prof_a.loudness = Some(rms);
            }
            let prof_b = crate::transition::analyze_track_with_opts(
                &vid_for_plan,
                dur_b,
                ready_lyrics_b.as_ref(),
                Some(&shared_for_decode),
                cfg.battery_saver,
            );
            let plan = crate::transition::plan_transition(&prof_a, &prof_b, &cfg);
            let low_end_clash = crate::transition::low_end_clash_detected(&prof_a, &prof_b, cfg.battery_saver);
            log::info!(
                "transition plan ({} -> {}): type={:?}, D={:.2}s, b_offset={:.2}s, a_cut={:.2}s, gain_b={:.3}, low_hp={}, cost={:.2}, compat={:.2}, confA=({:.2},{:.2}), confB=({:.2},{:.2}), runner_up={:?}, reason={}",
                a_id_for_plan,
                vid_for_plan,
                plan.tipe,
                plan.durasi,
                plan.b_start_offset,
                plan.a_cut,
                plan.gain_b,
                low_end_clash,
                plan.chosen_cost,
                plan.compat_score,
                plan.confidence_a.lyrics,
                plan.confidence_a.audio,
                plan.confidence_b.lyrics,
                plan.confidence_b.audio,
                plan.runner_up.as_ref().map(|r| (r.tipe, r.durasi, r.total_cost)),
                plan.alasan
            );
            let eff_mode = map_plan_to_next_mode(&plan, mode, cfg.automix, low_end_clash);
            if matches!(eff_mode, crate::audio::NextMode::Smart(_)) && plan.b_start_offset > 0.02 {
                skip_decoder_samples(&mut decoder, plan.b_start_offset);
            }
            Ok((decoder, eff_mode, Some(plan), prof_a.has_tail))
        })
        .await;

        match prep_res {
            Ok(Ok((decoder, eff_mode, initial_plan, a_had_tail))) => {
                if self.audio.status.wanted_gen.load(Ordering::Relaxed) != generation
                    || self.prefetch_seq.load(Ordering::Acquire) != seq
                    || self.is_spotify_remote()
                {
                    drop(decoder);
                    shared.cancel();
                    return Ok(());
                }
                let info = shared.info.clone().map(|mut info| {
                    info.sample_rate = Some(rodio::Source::sample_rate(&decoder).get());
                    info.channels = Some(rodio::Source::channels(&decoder).get() as u8);
                    info
                });
                let send_to_audio = eff_mode != crate::audio::NextMode::Plain
                    && !self.audio.status.bit_perfect()
                    && !shared.is_atmos();
                if send_to_audio {
                    if let Some((_, old, old_dec)) = self.standby.lock().unwrap().take() {
                        drop(old_dec);
                        if !Arc::ptr_eq(&old, &shared) {
                            old.cancel();
                        }
                    }
                    if let Some((_, old)) = self.prefetched.lock().unwrap().take()
                        && !Arc::ptr_eq(&old, &shared)
                    {
                        old.cancel();
                    }
                    *self.prepared_meta.lock().unwrap() = Some((video_id.clone(), shared.clone(), song.clone(), info.clone()));
                    self.audio.send(AudioCmd::PrepareNext {
                        for_generation: generation,
                        video_id: video_id.clone(),
                        decoder,
                        shared: shared.clone(),
                        mode: eff_mode,
                    });
                    log::info!("prefetch: ready {vid_for_decode} (prepared {eff_mode:?})");
                    if smart_outro {
                        self.spawn_outro_analysis(
                            generation,
                            seq,
                            a_id.clone(),
                            a_shared.clone(),
                            current_track.clone(),
                            lyrics_a.clone(),
                            shared.clone(),
                        );
                    }
                } else {
                    self.prepared_meta.lock().unwrap().take();
                    if let Some((_, old, old_dec)) = self.standby.lock().unwrap().replace((video_id.clone(), shared.clone(), decoder)) {
                        drop(old_dec);
                        if !Arc::ptr_eq(&old, &shared) {
                            old.cancel();
                        }
                    }
                    if let Some((_, old)) = self.prefetched.lock().unwrap().take()
                        && !Arc::ptr_eq(&old, &shared)
                    {
                        old.cancel();
                    }
                    log::info!("prefetch: ready {vid_for_decode} (standby)");
                }

                // If parallel lyrics prefetch or A's tail download was still running, refine the plan once ready
                // without ever having delayed the initial `PrepareNext` above.
                let need_refine = smart.is_some()
                    && !self.audio.status.bit_perfect()
                    && !shared.is_atmos()
                    && (lyrics_rx.is_some() || (!a_had_tail && a_shared.is_some()));
                if need_refine {
                    let this = self.clone();
                    let smart_cfg = smart.unwrap();
                    let vid = video_id.clone();
                    self.rt.spawn(async move {
                        let new_lyrics_b = match lyrics_rx {
                            Some(rx) => rx.await.ok().flatten(),
                            None => None,
                        }
                        .or_else(|| this.cached_lyrics(&vid));
                        if !a_had_tail
                            && let Some(ref s_a) = a_shared
                            && !s_a.is_complete()
                        {
                            let _ = tokio::time::timeout(std::time::Duration::from_secs(3), s_a.finished()).await;
                        }
                        if this.prefetch_seq.load(Ordering::Acquire) != seq
                            || this.audio.status.wanted_gen.load(Ordering::Relaxed) != generation
                            || this.is_spotify_remote()
                            || this.audio.status.bit_perfect()
                        {
                            return;
                        }
                        let lyrics_a = this.cached_lyrics(&a_id);
                        let rms_a = this.audio.status.current_body_rms();
                        let bpm_a = this.audio.status.bpm();
                        let shared_b = shared.clone();
                        let vid_b = vid.clone();
                        let a_id_cl = a_id.clone();
                        let refined = tokio::task::spawn_blocking(move || -> Option<(stream::TrackDecoder, crate::audio::NextMode, crate::transition::TransitionPlan)> {
                            let mut cfg = smart_cfg;
                            cfg.bpm_a = bpm_a;
                            cfg.bpm_b = shared_b.tempo.get().copied().flatten();
                            let dur_a = crate::transition::resolve_duration_secs(a_shared.as_deref(), current_track.as_ref())?;
                            let dur_b = crate::transition::resolve_duration_secs(Some(&shared_b), meta.as_ref())?;
                            let mut prof_a = crate::transition::analyze_track_with_opts(
                                &a_id_cl,
                                dur_a,
                                lyrics_a.as_ref(),
                                a_shared.as_ref(),
                                cfg.battery_saver,
                            );
                            if let Some(r) = rms_a {
                                prof_a.loudness = Some(r);
                            }
                            let prof_b = crate::transition::analyze_track_with_opts(
                                &vid_b,
                                dur_b,
                                new_lyrics_b.as_ref(),
                                Some(&shared_b),
                                cfg.battery_saver,
                            );
                            let plan = crate::transition::plan_transition(&prof_a, &prof_b, &cfg);
                            let low_end_clash = crate::transition::low_end_clash_detected(&prof_a, &prof_b, cfg.battery_saver);
                            if plan.tipe == crate::transition::TransitionType::Fallback {
                                return None;
                            }
                            let changed = match &initial_plan {
                                Some(prev) => {
                                    prev.tipe != plan.tipe
                                        || (prev.durasi - plan.durasi).abs() > 0.20
                                        || (prev.a_cut - plan.a_cut).abs() > 0.20
                                        || (prev.b_start_offset - plan.b_start_offset).abs() > 0.10
                                }
                                None => true,
                            };
                            if !changed {
                                return None;
                            }
                            let eff = map_plan_to_next_mode(&plan, mode, cfg.automix, low_end_clash);
                            if eff == crate::audio::NextMode::Plain {
                                return None;
                            }
                            let mut dec = stream::decoder_standby(shared_b).ok()?;
                            if matches!(eff, crate::audio::NextMode::Smart(_)) && plan.b_start_offset > 0.02 {
                                skip_decoder_samples(&mut dec, plan.b_start_offset);
                            }
                            Some((dec, eff, plan))
                        })
                        .await
                        .ok()
                        .flatten();

                        let Some((new_dec, new_mode, new_plan)) = refined else {
                            return;
                        };
                        let pos_s = this.audio.status.position().as_secs_f32();
                        let deadline = new_plan.a_trigger_pos.min(new_plan.a_cut - new_plan.durasi);
                        if pos_s + 1.2 >= deadline
                            || this.prefetch_seq.load(Ordering::Acquire) != seq
                            || this.audio.status.wanted_gen.load(Ordering::Relaxed) != generation
                            || this.is_spotify_remote()
                        {
                            drop(new_dec);
                            return;
                        }
                        log::info!(
                            "transition plan refined ({} -> {}): type={:?}, D={:.2}s, b_offset={:.2}s, a_cut={:.2}s, gain_b={:.3}, cost={:.2}, runner_up={:?}, reason={}",
                            a_id,
                            vid,
                            new_plan.tipe,
                            new_plan.durasi,
                            new_plan.b_start_offset,
                            new_plan.a_cut,
                            new_plan.gain_b,
                            new_plan.chosen_cost,
                            new_plan.runner_up.as_ref().map(|r| (r.tipe, r.durasi, r.total_cost)),
                            new_plan.alasan
                        );
                        // Promote from standby if initial pass fell back under Automix.
                        if let Some((_, old_s, old_d)) = this.standby.lock().unwrap().take() {
                            drop(old_d);
                            if !Arc::ptr_eq(&old_s, &shared) {
                                old_s.cancel();
                            }
                        }
                        *this.prepared_meta.lock().unwrap() = Some((vid.clone(), shared.clone(), song, info));
                        this.audio.send(AudioCmd::PrepareNext {
                            for_generation: generation,
                            video_id: vid,
                            decoder: new_dec,
                            shared,
                            mode: new_mode,
                        });
                    });
                }
            }
            Ok(Err(e)) => {
                log::debug!("standby pre-decode skipped for {vid_for_decode}: {e:#}");
                if let Some((_, old)) = self.prefetched.lock().unwrap().replace((video_id, shared)) {
                    old.cancel();
                }
            }
            Err(e) => {
                log::debug!("standby pre-decode task aborted for {vid_for_decode}: {e}");
                if let Some((_, old)) = self.prefetched.lock().unwrap().replace((video_id, shared)) {
                    old.cancel();
                }
            }
        }
        Ok(())
    }

    /// Synchronize backend state after the audio thread transitioned directly into a prepared track.
    fn commit_transition(&self, generation: u64, video_id: String, listed: String, report: bool) {
        let meta = self.prepared_meta.lock().unwrap().take();
        if let Some((id, shared, song, info)) = meta
            && id == video_id
        {
            if let Some(old) = self.current.lock().unwrap().replace((video_id.clone(), shared.clone()))
                && !Arc::ptr_eq(&old.1, &shared)
            {
                // The outgoing track may still be fading out on its own Player; do not cancel it here.
                let _ = old;
            }
            if let Some(song) = song {
                let _ = self.tx.send(Resp::PlayingAs { generation, listed, song: Some(song) });
                (self.wake)();
            }
            if let Some(info) = info {
                let _ = self.tx.send(Resp::AudioInfo { generation, info });
                (self.wake)();
            }
        }
        if report && self.is_logged_in() && reports_plays() {
            let this = self.clone();
            let id = video_id.clone();
            self.rt.spawn(async move {
                match ytm::report_play(&this.api, &id).await {
                    Ok(w) => {
                        log::debug!("reported play of {id} (transitioned)");
                        this.report_watchtime(&id, generation, w).await;
                    }
                    Err(e) => log::warn!("couldn't report play of {id}: {e:#}"),
                }
            });
        }
    }

    /// Resolve and cache the YouTube stream URL for a lookahead track (`i + 2`) without
    /// downloading audio bytes.
    async fn warm_url(&self, video_id: String, song_of: Option<Track>) -> anyhow::Result<()> {
        if self.is_spotify_remote() {
            return Ok(());
        }
        if crate::downloads::path(&video_id).is_some() {
            return Ok(());
        }
        let song = self.song_version(&video_id, song_of.as_ref(), PREFETCH_SONG_WAIT).await;
        let effective_id = song.map_or(video_id, |s| s.id);
        if crate::downloads::path(&effective_id).is_some() || crate::audio_cache::contains(&effective_id) {
            return Ok(());
        }
        {
            let mut warm = self.warm_urls.lock().unwrap();
            warm.retain(|_, (at, _)| at.elapsed() < WARM_URL_TTL);
            if warm.contains_key(&effective_id) {
                return Ok(());
            }
        }
        let resolved = self.resolve_youtube(&effective_id, false).await?;
        let mut warm = self.warm_urls.lock().unwrap();
        if warm.len() >= 8 {
            if let Some(oldest) = warm.iter().min_by_key(|(_, (at, _))| *at).map(|(k, _)| k.clone()) {
                warm.remove(&oldest);
            }
        }
        warm.insert(effective_id.clone(), (std::time::Instant::now(), resolved));
        log::debug!("warmed lookahead URL for {effective_id}");
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_outro_analysis(
        &self,
        generation: u64,
        seq: u64,
        a_id: String,
        a_shared: Option<Arc<stream::Shared>>,
        current_track: Option<Track>,
        lyrics_a: Option<LyricsSet>,
        b_shared: Arc<stream::Shared>,
    ) {
        if self.audio.status.bit_perfect() || !self.audio.status.smart_outro() || b_shared.is_atmos() {
            return;
        }
        let Some(a_shared) = a_shared else {
            log::info!("smart_outro ({a_id}): decision=SKIP_GATE, reason=\"no active stream\", analyze_ms=0.0, peak_kib=0");
            return;
        };
        if a_shared.is_atmos() {
            log::info!("smart_outro ({a_id}): decision=SKIP_GATE, reason=\"atmos stream\", analyze_ms=0.0, peak_kib=0");
            return;
        }
        let dur_a = crate::transition::resolve_duration_secs(Some(&a_shared), current_track.as_ref()).unwrap_or(0.0);
        if dur_a < 30.0 {
            log::info!("smart_outro ({a_id}): decision=SKIP_GATE, reason=\"duration {dur_a:.1}s < 30s\", analyze_ms=0.0, peak_kib=0");
            return;
        }
        if !a_shared.is_complete() {
            log::info!("smart_outro ({a_id}): decision=SKIP_GATE, reason=\"tail not complete in RAM\", analyze_ms=0.0, peak_kib=0");
            return;
        }
        let Some(ref set) = lyrics_a else {
            log::info!("smart_outro ({a_id}): decision=SKIP_GATE, reason=\"no lyrics\", analyze_ms=0.0, peak_kib=0");
            return;
        };
        let Some(prof) = crate::transition::profile_from_lyrics(set, dur_a) else {
            log::info!("smart_outro ({a_id}): decision=SKIP_GATE, reason=\"no synced lyrics\", analyze_ms=0.0, peak_kib=0");
            return;
        };
        if (dur_a - prof.last_vocal_end) < 6.0 {
            log::info!(
                "smart_outro ({a_id}): decision=SKIP_GATE, reason=\"instrumental tail {:.1}s < 6s (lyrics)\", analyze_ms=0.0, peak_kib=0",
                (dur_a - prof.last_vocal_end).max(0.0)
            );
            return;
        }

        let this = self.clone();
        self.rt.spawn(async move {
            let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let cancel_worker = cancel.clone();
            let (tx, rx) = tokio::sync::oneshot::channel();
            let spawn_res = std::thread::Builder::new()
                .name("outro-analyze".into())
                .spawn(move || {
                    #[cfg(windows)]
                    unsafe {
                        use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
                        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
                    }
                    let out = crate::transition::analyze_outro_loop(
                        &a_shared,
                        dur_a,
                        lyrics_a.as_ref(),
                        &cancel_worker,
                    );
                    let _ = tx.send(out);
                });
            if let Err(e) = spawn_res {
                log::warn!("smart_outro ({a_id}): decision=CROSSFADE, reason=\"thread spawn failed: {e}\", analyze_ms=0.0, peak_kib=0");
                return;
            }

            let res = tokio::time::timeout(std::time::Duration::from_millis(1500), rx).await;
            match res {
                Ok(Ok(mut outcome)) => {
                    let peak_kib = outcome.peak_bytes / 1024;
                    let stale = this.prefetch_seq.load(Ordering::Acquire) != seq
                        || this.audio.status.wanted_gen.load(Ordering::Relaxed) != generation
                        || !this.audio.status.smart_outro();
                    if stale {
                        outcome.loop_data.take();
                        log::info!(
                            "smart_outro ({a_id}): decision=CANCELLED, reason=\"stale generation\", analyze_ms={:.1}, peak_kib={peak_kib}",
                            outcome.analyze_ms
                        );
                        return;
                    }
                    log::info!(
                        "smart_outro ({a_id}): decision={}, reason=\"{}\", analyze_ms={:.1}, peak_kib={peak_kib}",
                        outcome.decision,
                        outcome.reason,
                        outcome.analyze_ms
                    );
                    if let Some(loop_data) = outcome.loop_data {
                        this.audio.send(AudioCmd::SetOutroLoop {
                            for_generation: generation,
                            loop_data,
                        });
                    }
                }
                Ok(Err(_)) => {
                    log::info!("smart_outro ({a_id}): decision=CROSSFADE, reason=\"worker dropped\", analyze_ms=0.0, peak_kib=0");
                }
                Err(_) => {
                    cancel.store(true, Ordering::Relaxed);
                    log::info!("smart_outro ({a_id}): decision=TIMEOUT, reason=\"exceeded 1500 ms\", analyze_ms=1500.0, peak_kib=0");
                }
            }
        });
    }

    fn cached_lyrics(&self, video_id: &str) -> Option<LyricsSet> {
        if video_id.is_empty() {
            return None;
        }
        self.recent_lyrics.lock().unwrap().get(video_id).cloned()
    }

    fn remember_lyrics(&self, t: &Track, set: &LyricsSet) {
        if t.id.is_empty() || set.sources.is_empty() {
            return;
        }
        {
            let mut map = self.recent_lyrics.lock().unwrap();
            if map.len() >= 16 && !map.contains_key(&t.id) {
                if let Some(k) = map.keys().next().cloned() {
                    map.remove(&k);
                }
            }
            map.insert(t.id.clone(), set.clone());
        }
        let cur_shared = self
            .current
            .lock()
            .unwrap()
            .as_ref()
            .filter(|(id, _)| *id == t.id)
            .map(|(_, s)| s.clone());
        if let Some(dur) = crate::transition::resolve_duration_secs(cur_shared.as_deref(), Some(t)) {
            let _ = crate::transition::analyze_track(&t.id, dur, Some(set), cur_shared.as_ref());
        }
    }

    /// Fetch lyrics without waiting on `stream_duration` (safe for lookahead prefetch).
    async fn lyrics_for_known(&self, t: &Track) -> LyricsSet {
        if let Some(hit) = self.cached_lyrics(&t.id) {
            return hit;
        }
        let artist = t.artist_line();
        let query = lyrics::Query {
            video_id: &t.id,
            song: &t.title,
            artist: &artist,
            album: t.album.as_ref().map(|a| a.name.as_str()),
            duration: t.duration,
        };
        let mut set = self.lyrics.fetch(&query).await.unwrap_or_else(|e| {
            log::debug!("lyrics prefetch miss for {}: {e:#}", t.id);
            LyricsSet::default()
        });
        if let Ok(fail) = std::env::var("YTM_LYRICS_FAIL") {
            set.sources.retain(|l| !fail.split(',').any(|k| k.trim() == l.provider.key()));
        }
        self.remember_lyrics(t, &set);
        set
    }

    async fn lyrics_for(&self, t: &Track) -> LyricsSet {
        if let Some(hit) = self.cached_lyrics(&t.id) {
            return hit;
        }
        let artist = t.artist_line();
        let query = lyrics::Query {
            video_id: &t.id,
            song: &t.title,
            artist: &artist,
            album: t.album.as_ref().map(|a| a.name.as_str()),
            duration: match t.duration {
                Some(d) => Some(d),
                None => self.stream_duration(&t.id).await,
            },
        };
        let mut set = self.lyrics.fetch(&query).await.unwrap_or_else(|e| {
            log::warn!("lyrics failed: {e:#}");
            LyricsSet::default()
        });
        // Dev hook: YTM_LYRICS_FAIL=<source key>[,<key>…] makes those sources come back empty.
        if let Ok(fail) = std::env::var("YTM_LYRICS_FAIL") {
            set.sources.retain(|l| !fail.split(',').any(|k| k.trim() == l.provider.key()));
        }
        self.remember_lyrics(t, &set);
        set
    }

    /// The song's length from its stream, for a track listed without one (some home,
    /// radio and queue rows). Without a duration Better Lyrics only finds plain lyrics,
    /// so wait for playback to resolve the stream, up to 15 s. The player's own duration
    /// counts too: starting a song clears it, and a restored session sets it.
    async fn stream_duration(&self, video_id: &str) -> Option<u32> {
        for _ in 0..150 {
            let ms = self.current.lock().unwrap().as_ref().filter(|(id, _)| id == video_id).map(|(_, s)| s.duration_ms);
            let ms = ms.filter(|ms| *ms > 0).or_else(|| self.audio.status.duration().map(|d| d.as_millis() as u64));
            if let Some(ms) = ms.filter(|ms| *ms > 0) {
                return Some((ms / 1000) as u32);
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        log::info!("lyrics: no duration for {video_id}");
        None
    }

    /// Sign in with the youtube.com cookies the Google sign-in window hands over.
    async fn set_cookie(&self, cookie: &str) -> anyhow::Result<()> {
        let cookie = cookie.trim();
        anyhow::ensure!(!cookie.is_empty(), "no youtube.com cookies found");
        let session = self.api.session_from_cookie(cookie).await.inspect_err(|e| {
            // Names only, never values: enough to see whether SAPISID etc. arrived.
            let names: Vec<&str> = cookie.split(';').filter_map(|kv| kv.trim().split('=').next()).take(40).collect();
            log::warn!("cookie sign-in rejected: {e:#}; cookie names: {names:?}");
        })?;
        self.api.sign_in(session);
        // The sign-in window's copy of the session would go stale as the app takes new
        // cookies, and opening it again would show Google the old ones, which it treats
        // as stolen and signs the session out. Keep only the app's copy.
        let profile = self.login_profile();
        let _ = tokio::task::spawn_blocking(move || crate::login::forget(&profile)).await;
        Ok(())
    }

    async fn start_playback(&self, listed: &str, song_of: Option<&Track>, carried: Option<Track>, track: Option<&Track>, generation: u64, at: std::time::Duration, report: bool) -> anyhow::Result<()> {
        let t0 = std::time::Instant::now();
        self.prefetch_seq.fetch_add(1, Ordering::AcqRel);
        // A music video plays as its song when one is found in time (or goes on as the
        // one it was). From here on, everything (prefetch, replay, history) goes by what
        // actually plays.
        let was_carried = carried.is_some();
        let mut song = match carried {
            Some(song) => Some(song),
            None => self.song_version(listed, song_of, PLAY_SONG_WAIT).await,
        };
        // What a hi-res source is asked for: the song that will play, or the video itself.
        let meta = song.clone().or_else(|| song_of.cloned()).or_else(|| track.cloned());
        if self.audio.status.wanted_gen.load(Ordering::Relaxed) != generation {
            return Ok(());
        }
        let mut video_id = song.as_ref().map_or(listed, |s| s.id.as_str()).to_owned();
        let standby = self.standby.lock().unwrap().take();
        let prepared_meta = self.prepared_meta.lock().unwrap().take();
        let prefetched = self.prefetched.lock().unwrap().take();
        // A reverted song must not replay its buffered hi-res copy: it re-resolves to YouTube.
        let reverted = self.reverted.lock().unwrap().contains(&video_id);
        let old_current = self.current.lock().unwrap().take();
        let replay = old_current.as_ref().filter(|(id, s)| !reverted && *id == video_id && s.is_complete()).map(|(_, s)| s.clone());
        if replay.is_none() {
            if let Some((old_id, old_s)) = &old_current {
                if old_id != &video_id {
                    old_s.cancel();
                }
            }
        }
        let standby_hit = match standby {
            Some((id, shared, decoder)) if !reverted && at.is_zero() && id == video_id => Some((shared, decoder)),
            other => {
                if let Some((_, s, d)) = other {
                    drop(d);
                    s.cancel();
                }
                None
            }
        };
        if let Some((shared, decoder)) = standby_hit {
            if let Some((_, s, _, _)) = prepared_meta && !Arc::ptr_eq(&s, &shared) {
                s.cancel();
            }
            if let Some((_, s)) = prefetched {
                s.cancel();
            }
            shared.promote();
            if let Some(song) = song {
                log::info!("play {listed} as its song {video_id} (standby)");
                if !was_carried {
                    let _ = self.tx.send(Resp::PlayingAs { generation, listed: listed.to_owned(), song: Some(song) });
                    (self.wake)();
                }
            }
            *self.current.lock().unwrap() = Some((video_id.clone(), shared.clone()));
            if self.audio.status.wanted_gen.load(Ordering::Relaxed) != generation {
                drop(decoder);
                shared.cancel();
                return Ok(());
            }
            if let Some(mut info) = shared.info.clone() {
                info.sample_rate = Some(rodio::Source::sample_rate(&decoder).get());
                info.channels = Some(rodio::Source::channels(&decoder).get() as u8);
                let _ = self.tx.send(Resp::AudioInfo { generation, info });
                (self.wake)();
            }
            let report_target = (report && self.is_logged_in() && reports_plays()).then(|| (self.clone(), video_id.clone()));
            self.audio.send(AudioCmd::Start { generation, decoder, shared, at: std::time::Duration::ZERO });
            log::debug!("play {video_id} (gen {generation}): standby started in {:?}", t0.elapsed());
            if let Some((this, id)) = report_target.filter(|_| self.audio.status.wanted_gen.load(Ordering::Relaxed) == generation) {
                let rt = this.rt.clone();
                rt.spawn(async move {
                    match ytm::report_play(&this.api, &id).await {
                        Ok(w) => {
                            log::debug!("reported play of {id}");
                            this.report_watchtime(&id, generation, w).await;
                        }
                        Err(e) => log::warn!("couldn't report play of {id}: {e:#}"),
                    }
                });
            }
            return Ok(());
        }
        let prepared_hit = match prepared_meta {
            Some((id, s, _, _)) if !reverted && id == video_id => {
                s.promote();
                Some(s)
            }
            other => {
                if let Some((_, s, _, _)) = other {
                    s.cancel();
                }
                None
            }
        };
        let ready = if let Some(s) = prepared_hit {
            if let Some((_, old)) = prefetched {
                old.cancel();
            }
            Some(s)
        } else {
            match prefetched {
                Some((id, s)) if !reverted && id == video_id => {
                    s.promote();
                    Some(s)
                }
                // Replaying the current song keeps the next one's prefetch.
                other if replay.is_some() => {
                    *self.prefetched.lock().unwrap() = other;
                    replay
                }
                // Playback went elsewhere: that prefetch is moot.
                other => {
                    if let Some((_, s)) = other {
                        s.cancel();
                    }
                    None
                }
            }
        };
        let shared = match ready {
            Some(s) => {
                log::debug!("play {video_id} (gen {generation}): using buffered stream");
                s
            }
            None => {
                if self.audio.status.wanted_gen.load(Ordering::Relaxed) != generation {
                    return Ok(());
                }
                match self.open_stream(&video_id, false, meta.as_ref(), Some(generation)).await {
                    Ok(s) => s,
                    // The song won't play: the music video still does.
                    Err(e) if song.is_some() => {
                        log::warn!("{listed}'s song {video_id} won't play ({e:#}); playing the music video");
                        (song, video_id) = (None, listed.to_owned());
                        // The UI took the song as playing already.
                        if was_carried {
                            let _ = self.tx.send(Resp::PlayingAs { generation, listed: listed.to_owned(), song: None });
                        }
                        self.open_stream(listed, false, None, None).await?
                    }
                    Err(e) => return Err(e),
                }
            }
        };
        // If the song's audio won't start after all, the music video plays instead.
        let fallback = song.is_some().then(|| (self.clone(), listed.to_owned(), report));
        if let Some(song) = song {
            log::info!("play {listed} as its song {video_id}");
            // Carried over, the UI has it already.
            if !was_carried {
                let _ = self.tx.send(Resp::PlayingAs { generation, listed: listed.to_owned(), song: Some(song) });
                (self.wake)();
            }
        }
        let video_id = video_id.as_str();
        *self.current.lock().unwrap() = Some((video_id.to_owned(), shared.clone()));
        log::debug!("play {video_id} (gen {generation}): stream open in {:?}", t0.elapsed());
        if self.audio.status.wanted_gen.load(Ordering::Relaxed) != generation {
            shared.cancel();
            return Ok(());
        }

        let audio = self.audio.clone();
        let tx = self.tx.clone();
        let wake = self.wake.clone();
        // Opening the decoder reads the container header, which blocks on the download.
        // Starting mid-song needs the seekable decoder (it waits for every fragment
        // header); from the top, the non-seekable one starts sooner.
        let seek = !at.is_zero();
        let shared2 = shared.clone();
        let report = (report && self.is_logged_in() && reports_plays()).then(|| (self.clone(), video_id.to_owned()));
        let open = move || -> anyhow::Result<crate::audio::TrackDecoder> {
            let mut d = stream::decoder(shared.clone(), seek)?;
            if seek {
                rodio::Source::try_seek(&mut d, at).map_err(|e| anyhow::anyhow!("seek: {e}"))?;
            }
            Ok(d)
        };
        tokio::task::spawn_blocking(move || match open() {
            Ok(decoder) => {
                log::debug!("play gen {generation}: decoder ready at {at:?} in {:?}", t0.elapsed());
                // What a hi-res stream is, as the decoder actually reads it.
                if let Some(mut info) = shared2.info.clone() {
                    info.sample_rate = Some(rodio::Source::sample_rate(&decoder).get());
                    info.channels = Some(rodio::Source::channels(&decoder).get() as u8);
                    let _ = tx.send(Resp::AudioInfo { generation, info });
                    wake();
                }
                audio.send(AudioCmd::Start { generation, decoder, shared: shared2, at });
                // Skipped past before it started: that one doesn't count.
                if let Some((this, id)) = report.filter(|_| audio.status.wanted_gen.load(Ordering::Relaxed) == generation) {
                    let rt = this.rt.clone();
                    rt.spawn(async move {
                        match ytm::report_play(&this.api, &id).await {
                            Ok(w) => {
                                log::debug!("reported play of {id}");
                                this.report_watchtime(&id, generation, w).await;
                            }
                            Err(e) => log::warn!("couldn't report play of {id}: {e:#}"),
                        }
                    });
                }
            }
            Err(e) => match fallback {
                Some((this, listed, report)) => {
                    log::warn!("{listed}'s song won't start ({e}); playing the music video");
                    let _ = tx.send(Resp::PlayingAs { generation, listed: listed.clone(), song: None });
                    this.request(Req::Play { video_id: listed, generation, at, report, song_of: None, song: None, track: None });
                    wake();
                }
                None => {
                    let _ = tx.send(Resp::PlayError { generation, msg: format!("decode: {e}") });
                    wake();
                }
            },
        });
        Ok(())
    }

    /// Report how much of play `generation` is heard, on the web player's schedule
    /// (10, 20 and 30 s in, then every 40 s), with a last report once it ends or is left.
    /// Each covers the stretch played since the one before; time paused doesn't count.
    async fn report_watchtime(&self, id: &str, generation: u64, w: ytm::Watchtime) {
        // Reported as the sign-in and channel that started it, or not at all.
        let epoch = self.api.epoch();
        let status = &self.audio.status;
        let started = std::time::Instant::now();
        let mut flush = w.flush_at.iter().copied();
        let mut due = flush.next().unwrap_or(w.flush_every);
        // The stretch not yet reported, and where the song was at the last check.
        let pos = || status.position().as_secs_f64();
        let (mut from, mut at) = (pos(), pos());
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            let gone = status.wanted_gen.load(Ordering::Relaxed) != generation;
            if !gone {
                let now = pos();
                // A seek starts a new stretch.
                if now < at || now > at + 5.0 {
                    from = now;
                }
                at = now;
            }
            let elapsed = started.elapsed().as_secs();
            if !gone && elapsed < due {
                continue;
            }
            if self.api.epoch() != epoch {
                log::debug!("stopped reporting listening time of {id}: the account or channel changed");
                return;
            }
            if at > from || gone {
                if let Err(e) = ytm::report_watchtime(&self.api, &w, from, at, started.elapsed().as_secs_f64(), gone).await {
                    log::warn!("couldn't report listening time of {id}: {e:#}");
                }
                from = at;
            }
            if gone {
                log::debug!("reported listening time of {id}");
                return;
            }
            due = flush.next().unwrap_or(due + w.flush_every);
        }
    }

    /// Resolve a stream URL and start downloading it into a new buffer (just its start,
    /// for a prefetch, until playback opens it).
    /// A downloaded song opens from its file.
    /// The song version of the music video `listed`, when `song_of` asks for one: from
    /// this session's lookups, YouTube's own pair (Premium), or a sure signed-out search
    /// match. `None` when there's none, it isn't found within `wait`, or the music video
    /// is downloaded (that file plays, offline too). A failed lookup isn't remembered,
    /// so the next play tries again.
    async fn song_version(&self, listed: &str, song_of: Option<&Track>, wait: std::time::Duration) -> Option<Track> {
        let video = song_of.filter(|t| t.id == listed && t.music_video)?;
        if crate::downloads::path(listed).is_some() {
            return None;
        }
        // Its song version downloaded from Now playing: from the file, no lookup (offline too).
        if let Some(song) = crate::downloads::song_for(listed) {
            return Some(song);
        }
        let start = std::time::Instant::now();
        // Premium gets YouTube's own pair; a search needs the video's length to be sure.
        // The check counts toward the wait (the first one after launch asks YouTube): not
        // back in time, this lookup searches. It finishes anyway, for the next song.
        let premium = match self.api.account() {
            Some(session) => {
                let this = self.clone();
                let check = tokio::spawn(async move { this.is_premium(&session).await });
                tokio::time::timeout(wait, check).await.is_ok_and(|p| p.unwrap_or(false))
            }
            None => false,
        };
        if !premium && (video.duration.is_none() || video.artists.is_empty()) {
            return None;
        }
        let cell = {
            let mut songs = self.songs.lock().unwrap();
            let key = format!("{listed} {premium}");
            match songs.get(&key) {
                Some(cell) => cell.clone(),
                None => {
                    if songs.len() >= 1000 {
                        // Keeps the lookups still running.
                        songs.retain(|_, c| !c.initialized());
                    }
                    songs.entry(key).or_default().clone()
                }
            }
        };
        // Its own task: when the wait runs out the lookup still finishes, so the next play
        // of this video finds the song in the cell.
        let (this, video) = (self.clone(), video.clone());
        let lookup = tokio::spawn(async move {
            cell.get_or_try_init(|| async {
                let found = this.look_up_song(&video, premium).await?;
                match &found {
                    Some(s) => log::info!("song version of {} \"{}\": {} \"{}\"", video.id, video.title, s.id, s.title),
                    None => log::info!("song version of {} \"{}\": none found", video.id, video.title),
                }
                anyhow::Ok(found)
            })
            .await
            .cloned()
        });
        match tokio::time::timeout(wait.saturating_sub(start.elapsed()), lookup).await {
            Ok(Ok(Ok(found))) => found,
            Ok(Ok(Err(e))) => {
                log::debug!("song version of {listed}: {e:#}");
                None
            }
            Ok(Err(e)) => {
                log::debug!("song version of {listed}: lookup stopped: {e}");
                None
            }
            Err(_) => {
                log::debug!("song version of {listed}: not found in {wait:?}, playing the music video");
                None
            }
        }
    }

    async fn look_up_song(&self, video: &Track, premium: bool) -> anyhow::Result<Option<Track>> {
        if premium {
            match ytm::paired_song(&self.api, &video.id).await {
                // YouTube pairs every music video that has a song; trust it when it says none.
                Ok(found) => return Ok(found),
                Err(e) => log::debug!("song pair of {}: {e:#}; searching instead", video.id),
            }
        }
        ytm::searched_song(&self.api, video).await
    }

    fn spawn_cached_download(&self, cache_id: String, s: ResolvedStream, shared: Arc<Shared>, refresher: Option<stream::Refresh>) {
        let http = self.http();
        let url = s.url;
        let ua = s.user_agent;
        let ranging = s.ranging;
        let cache_fmt = s.format;
        let cache_info = s.info;
        self.rt.spawn(async move {
            stream::download(http, url, ua, shared.clone(), refresher, ranging).await;
            if !shared.is_cancelled()
                && shared.error().is_none()
                && shared.total <= crate::audio_cache::MAX_FILE_BYTES
                && shared.is_complete()
                && let Some(bytes) = shared.bytes()
            {
                let duration_ms = shared.duration_ms;
                let loudness_db = shared.loudness_db;
                let _ = tokio::task::spawn_blocking(move || {
                    crate::audio_cache::put(&cache_id, &bytes, duration_ms, loudness_db, &cache_fmt, cache_info.as_ref());
                })
                .await;
            }
        });
    }

    async fn open_stream(&self, video_id: &str, prefetch: bool, track: Option<&Track>, upgrade_gen: Option<u64>) -> anyhow::Result<Arc<Shared>> {
        let id = video_id.to_owned();
        if let Some(shared) = tokio::task::spawn_blocking(move || crate::downloads::open(&id)).await? {
            return Ok(shared);
        }
        let reverted = self.reverted.lock().unwrap().contains(video_id);
        let hires_list = if !reverted && track.is_some() { self.hires.read().unwrap().clone() } else { Vec::new() };
        let id_cache = video_id.to_owned();
        if let Some(shared) = tokio::task::spawn_blocking(move || crate::audio_cache::open(&id_cache)).await?
            && !(reverted && shared.is_lossless())
        {
            if shared.is_lossless() || hires_list.is_empty() {
                log::debug!("audio cache hit for {video_id}");
                return Ok(shared);
            }
            // Cached entry is lossy YouTube audio while Hi-Res addons are configured:
            // - Direct play: start cached audio at 0 ms AND upgrade to Hi-Res in background.
            // - Prefetch (30 s ahead): try Hi-Res first so the song transitions in already Hi-Res.
            if let Some(target_gen) = upgrade_gen {
                let this_hires = self.clone();
                let track_hires = track.unwrap().clone();
                let hires_task = self.rt.spawn(async move { this_hires.from_hires(&hires_list, &track_hires).await });
                self.spawn_hires_upgrade(target_gen, video_id.to_owned(), hires_task, track.unwrap().clone());
                log::debug!("audio cache hit (lossy) for {video_id}; upgrading to hi-res in background");
                return Ok(shared);
            }
            let wait = if prefetch { HIRES_PREFETCH_WAIT } else { HIRES_WAIT };
            if let Ok(Some(s)) = tokio::time::timeout(wait, self.from_hires(&hires_list, track.unwrap())).await {
                if let Some(info) = s.info.as_ref() {
                    log::info!("{video_id}: {} audio from {} (upgraded over cached lossy)", info.badge(), info.source);
                }
                if let Some(data) = s.data {
                    return Ok(Shared::from_bytes_with_format(data, s.duration_ms, s.loudness_db, s.format, s.info));
                }
                let sh = Shared::new(s.size, s.duration_ms, s.loudness_db, s.format.clone(), s.info.clone(), prefetch);
                let refresher = Some(self.refresher(Source::HiRes, video_id, s.format.clone(), track.cloned()));
                self.spawn_cached_download(video_id.to_owned(), s, sh.clone(), refresher);
                return Ok(sh);
            }
            log::debug!("audio cache hit (lossy fallback) for {video_id}");
            return Ok(shared);
        }
        let (source, s) = self.resolve(video_id, false, track, true, upgrade_gen, prefetch).await?;
        // Atmos arrives already decoded: a complete buffer, no download to run.
        if let Some(data) = s.data {
            return Ok(Shared::from_bytes_with_format(data, s.duration_ms, s.loudness_db, s.format, s.info));
        }
        let is_hires = matches!(source, Source::HiRes)
            || matches!(s.format, stream::Format::File { .. } | stream::Format::Pcm { .. })
            || s.size > 25 * 1024 * 1024;
        let head_only = prefetch && is_hires;
        let shared = Shared::new(s.size, s.duration_ms, s.loudness_db, s.format.clone(), s.info.clone(), head_only);
        let refresher = Some(self.refresher(source, video_id, s.format.clone(), track.cloned()));
        self.spawn_cached_download(video_id.to_owned(), s, shared.clone(), refresher);
        Ok(shared)
    }

    fn spawn_hires_upgrade(&self, generation: u64, video_id: String, hires_task: tokio::task::JoinHandle<Option<ResolvedStream>>, track: Track) {
        let this = self.clone();
        self.rt.spawn(async move {
            let Ok(Ok(Some(s))) = tokio::time::timeout(HIRES_WAIT.saturating_sub(HIRES_GRACE_WAIT), hires_task).await else {
                return;
            };
            if this.audio.status.wanted_gen.load(Ordering::Relaxed) != generation {
                return;
            }
            let shared = if let Some(data) = s.data {
                Shared::from_bytes_with_format(data, s.duration_ms, s.loudness_db, s.format, s.info)
            } else {
                let sh = Shared::new(s.size, s.duration_ms, s.loudness_db, s.format.clone(), s.info.clone(), false);
                let refresher = Some(this.refresher(Source::HiRes, &video_id, s.format.clone(), Some(track)));
                this.spawn_cached_download(video_id.clone(), s, sh.clone(), refresher);
                sh
            };
            let audio = this.audio.clone();
            let tx = this.tx.clone();
            let wake = this.wake.clone();
            let current = this.current.clone();
            let vid = video_id.clone();
            let _ = tokio::task::spawn_blocking(move || {
                let mut decoder = match stream::decoder(shared.clone(), true) {
                    Ok(d) => d,
                    Err(e) => {
                        log::debug!("{vid}: background hi-res upgrade decode failed: {e:#}");
                        shared.cancel();
                        return;
                    }
                };
                if audio.status.wanted_gen.load(Ordering::Relaxed) != generation {
                    shared.cancel();
                    return;
                }
                let pos = audio.status.position_smooth();
                if !pos.is_zero()
                    && let Err(e) = rodio::Source::try_seek(&mut decoder, pos)
                {
                    log::debug!("{vid}: background hi-res upgrade seek failed: {e:#}");
                    shared.cancel();
                    return;
                }
                if let Some(mut info) = shared.info.clone() {
                    info.sample_rate = Some(rodio::Source::sample_rate(&decoder).get());
                    info.channels = Some(rodio::Source::channels(&decoder).get() as u8);
                    log::info!("{vid}: upgraded to {} from {} at {pos:?}", info.badge(), info.source);
                    let _ = tx.send(Resp::AudioInfo { generation, info });
                    wake();
                }
                *current.lock().unwrap() = Some((vid, shared.clone()));
                audio.send(AudioCmd::Start { generation, decoder, shared, at: pos });
            })
            .await;
        });
    }

    /// Resolves a fresh URL from the same source and format, for a download that got a 403.
    fn refresher(&self, source: Source, video_id: &str, format: stream::Format, track: Option<Track>) -> stream::Refresh {
        let (this, id) = (self.clone(), video_id.to_owned());
        Arc::new(move || {
            let (this, id, track) = (this.clone(), id.clone(), track.clone());
            let format = format.clone();
            Box::pin(async move {
                let s = this.resolve_from(source, &id, format.clone(), track.as_ref()).await?;
                // The buffer is laid out for the format it started with.
                anyhow::ensure!(s.format == format, "the stream changed format");
                Ok(s.url)
            })
        })
    }

    /// Download a song into the downloads folder, at the best quality the account gets.
    async fn download(&self, t: &Track, for_video: Option<String>) -> anyhow::Result<PathBuf> {
        let (source, s) = self.resolve(&t.id, true, Some(t), false, None, false).await?;
        log::info!("download {}: {} bytes from {source:?}", t.id, s.size);
        let shared = Shared::new(s.size, s.duration_ms, s.loudness_db, s.format.clone(), s.info, false);
        stream::download(self.http(), s.url, s.user_agent, shared.clone(), Some(self.refresher(source, &t.id, s.format, None)), s.ranging).await;
        if let Some(e) = shared.error() {
            anyhow::bail!("{e}");
        }
        let audio = shared.bytes().ok_or_else(|| anyhow::anyhow!("the download stopped early"))?;
        let cover = match model::pick(&t.thumbs, 120).map(|u| sized(u, 1200)) {
            Some(url) => async { self.http().get(url).send().await?.error_for_status()?.bytes().await }.await.ok().map(|b| b.to_vec()),
            None => None,
        };
        let (t, duration_ms, loudness) = (t.clone(), shared.duration_ms, shared.loudness_db);
        tokio::task::spawn_blocking(move || crate::downloads::save(&t, &audio, duration_ms, loudness, cover, for_video)).await?
    }

    /// Find a stream URL, trying the fastest source that can play the song. `best`
    /// (downloads) takes the high quality stream whatever the setting, and waits for
    /// the solver it needs. Playback without Premium takes Opus where there is one;
    /// downloads stay AAC, which saves as a tagged .m4a. `allow_hires`: try the listener's
    /// addon source first (playback only).
    async fn resolve(&self, video_id: &str, best: bool, track: Option<&Track>, allow_hires: bool, upgrade_gen: Option<u64>, prefetch: bool) -> anyhow::Result<(Source, ResolvedStream)> {
        // The listener's addons answer for the songs they have; when they miss, YouTube plays.
        let reverted = self.reverted.lock().unwrap().contains(video_id);
        let hires = if allow_hires && !reverted { self.hires.read().unwrap().clone() } else { Vec::new() };
        if let Some(track) = track
            && !hires.is_empty()
        {
            if let Some(target_gen) = upgrade_gen {
                // Parallel race from t = 0 with a short 800 ms grace window for Hi-Res so a fast
                // addon wins from 0:00 without double-waiting, while YouTube resolves in parallel.
                let this_hires = self.clone();
                let hires_list = hires.clone();
                let track_hires = track.clone();
                let mut hires_task = self.rt.spawn(async move { this_hires.from_hires(&hires_list, &track_hires).await });

                let this_yt = self.clone();
                let vid_yt = video_id.to_owned();
                let yt_task = self.rt.spawn(async move { this_yt.resolve_youtube(&vid_yt, best).await });

                match tokio::time::timeout(HIRES_GRACE_WAIT, &mut hires_task).await {
                    Ok(Ok(Some(s))) => {
                        yt_task.abort();
                        if let Some(info) = s.info.as_ref() {
                            log::info!("{video_id}: {} audio from {}", info.badge(), info.source);
                        }
                        return Ok((Source::HiRes, s));
                    }
                    Ok(Ok(None)) | Ok(Err(_)) => {
                        return yt_task.await.map_err(|e| anyhow::anyhow!("youtube resolve stopped: {e}"))?;
                    }
                    Err(_) => {
                        log::info!("{video_id}: hi-res sources didn't answer in {HIRES_GRACE_WAIT:?}; playing YouTube and upgrading in background");
                        self.spawn_hires_upgrade(target_gen, video_id.to_owned(), hires_task, track.clone());
                        return yt_task.await.map_err(|e| anyhow::anyhow!("youtube resolve stopped: {e}"))?;
                    }
                }
            } else {
                let wait = if prefetch { HIRES_PREFETCH_WAIT } else { HIRES_WAIT };
                let started = std::time::Instant::now();
                match tokio::time::timeout(wait, self.from_hires(&hires, track)).await {
                    Ok(Some(s)) => {
                        if let Some(info) = s.info.as_ref() {
                            log::info!("{video_id}: {} audio from {}", info.badge(), info.source);
                        }
                        return Ok((Source::HiRes, s));
                    }
                    Ok(None) => log::info!("{video_id}: no hi-res source has a copy ({:.1}s)", started.elapsed().as_secs_f32()),
                    Err(_) => log::info!("{video_id}: the hi-res sources gave no answer in {wait:?}; falling back to YouTube"),
                }
            }
        }
        self.resolve_youtube(video_id, best).await
    }

    async fn resolve_youtube(&self, video_id: &str, best: bool) -> anyhow::Result<(Source, ResolvedStream)> {
        if !best {
            let mut warm = self.warm_urls.lock().unwrap();
            if let Some((at, res)) = warm.remove(video_id)
                && at.elapsed() < WARM_URL_TTL
            {
                log::debug!("using warmed URL for {video_id}");
                return Ok(res);
            }
        }
        let hq = best || self.hq.load(Ordering::Relaxed);
        if best
            && !self.jsc.ready()
            && let Some(session) = self.api.account()
            && self.is_premium(&session).await
            && let Err(e) = self.jsc.warm(&self.http()).await
        {
            log::warn!("solver warm-up failed: {e:#}");
        }
        // High quality needs the signed-in player's solver. Until it's prepared (a new
        // install, a new player version: ~5 s or more), play standard quality at once.
        // Without Premium it's never prepared, and standard quality is all there is.
        let solver_ready = self.jsc.ready();
        if hq && !solver_ready && self.api.account().is_some() && !self.known_not_premium() {
            log::info!("{video_id}: solver not ready yet, standard quality for now");
            self.warm_signed_in();
        }
        if hq
            && solver_ready
            && let Some(session) = self.api.account()
            && self.is_premium(&session).await
        {
            match self.resolve_from(Source::WebMusic, video_id, stream::Format::Aac, None).await {
                Ok(s) => return Ok((Source::WebMusic, s)),
                // Not fatal: the usual 128 kbps stream still plays.
                Err(e) => log::warn!("high quality stream failed for {video_id} ({e:#}); using standard quality"),
            }
        }
        let opus = if best { stream::Format::Aac } else { stream::Format::Opus };
        match self.resolve_from(Source::VisionOs, video_id, opus, None).await {
            Ok(s) => Ok((Source::VisionOs, s)),
            // Age-restricted or Premium-only: only signed-in web players get it.
            Err(e) if needs_account(&e) => {
                log::info!("{video_id} needs a signed-in player ({e:#})");
                let session = self.api.account().ok_or_else(|| anyhow::anyhow!("sign in to play this song"))?;
                if self.is_premium(&session).await {
                    match self.resolve_from(Source::WebMusic, video_id, stream::Format::Aac, None).await {
                        Ok(s) => return Ok((Source::WebMusic, s)),
                        Err(e) => log::warn!("web music player failed ({e:#}); using yt-dlp"),
                    }
                }
                Ok((Source::YtDlp, self.resolve_from(Source::YtDlp, video_id, stream::Format::Aac, None).await?))
            }
            Err(e) => Err(e),
        }
    }

    /// `format`: the container the caller needs (the visionOS player picks Opus or AAC
    /// from it). The hi-res source re-resolves by searching for `track` again.
    async fn resolve_from(&self, source: Source, video_id: &str, format: stream::Format, track: Option<&Track>) -> anyhow::Result<ResolvedStream> {
        let plain = |s: innertube::Stream, ua: &str| ResolvedStream {
            url: s.url,
            size: s.size,
            duration_ms: s.duration_ms,
            user_agent: ua.to_owned(),
            loudness_db: s.loudness_db,
            format: stream::Format::from_opus(s.opus),
            info: None,
            ranging: stream::Ranging::Query,
            data: None,
        };
        Ok(match source {
            Source::VisionOs => plain(self.visionos_stream(video_id, format == stream::Format::Opus).await?, innertube::UA),
            Source::WebMusic => {
                let session = self.api.account().ok_or_else(|| anyhow::anyhow!("signed out"))?;
                plain(session.audio_stream(&self.http(), &self.jsc, video_id).await?, webmusic::UA)
            }
            Source::YtDlp => {
                let session = self.api.account().ok_or_else(|| anyhow::anyhow!("sign in to play this song"))?;
                let s = ytdlp::resolve(&self.http(), &self.data_dir, &session.cookie, video_id).await?;
                // Cookies Google replaced while yt-dlp used the session.
                self.api.keep(&session, s.replaced.iter().map(String::as_str));
                // yt-dlp's JSON doesn't carry YouTube's loudness figure.
                ResolvedStream { url: s.url, size: s.size, duration_ms: s.duration_ms, user_agent: s.user_agent, loudness_db: None, format: stream::Format::Aac, info: None, ranging: stream::Ranging::Query, data: None }
            }
            Source::HiRes => {
                let track = track.ok_or_else(|| anyhow::anyhow!("no song to look up"))?;
                let sources = self.hires.read().unwrap().clone();
                anyhow::ensure!(!sources.is_empty(), "no hi-res source is set");
                self.from_hires(&sources, track).await.ok_or_else(|| anyhow::anyhow!("no hi-res source has a copy"))?
            }
        })
    }

    /// The first of the listener's addons that holds `track`. Every source is asked at
    /// once, so the fastest copy wins and a slow one doesn't hold the others up. `None`:
    /// none of them has it, which is a miss rather than a fault.
    async fn from_hires(&self, sources: &[Arc<hires::Client>], track: &Track) -> Option<ResolvedStream> {
        let atmos = self.atmos.load(Ordering::Relaxed);
        let mut tasks = tokio::task::JoinSet::new();
        for client in sources {
            let (http, track, client) = (self.http(), track.clone(), client.clone());
            tasks.spawn(async move {
                let found = client.find(&http, &track, atmos).await;
                (client, found)
            });
        }
        while let Some(joined) = tasks.join_next().await {
            match joined {
                Ok((_, Ok(Some(found)))) => {
                    return Some(ResolvedStream {
                        url: found.url,
                        size: found.size,
                        duration_ms: found.duration_ms,
                        user_agent: hires::USER_AGENT.to_owned(),
                        loudness_db: None,
                        format: found.format,
                        info: Some(found.info),
                        ranging: stream::Ranging::Header,
                        data: found.data,
                    });
                }
                Ok((client, Ok(None))) => log::info!("hi-res {}: no copy of \"{}\"", client.host(), track.title),
                Ok((client, Err(e))) => log::info!("hi-res {}: {e:#}", client.host()),
                Err(e) => log::info!("hi-res: a lookup stopped: {e}"),
            }
        }
        None
    }

    /// Get the signed-in playback path ready in the background, so the first Premium-only
    /// or age-restricted song doesn't wait for the Premium check or the solver setup that
    /// each new YouTube player version needs (~5 s, every few days).
    pub fn warm_signed_in(&self) {
        let this = self.clone();
        self.rt.spawn(async move {
            let Some(session) = this.api.account() else { return };
            if this.is_premium(&session).await
                && let Err(e) = this.jsc.warm(&this.http()).await
            {
                log::warn!("solver warm-up failed: {e:#}");
            }
        });
    }

    /// The Premium check has answered, and the account doesn't have it. Doesn't ask or
    /// wait: while a check is running, it's not known yet.
    fn known_not_premium(&self) -> bool {
        self.premium.try_lock().is_ok_and(|p| matches!(*p, Ok(false)))
    }

    /// Premium accounts can stream signed-in web player URLs without a PO token.
    async fn is_premium(&self, session: &webmusic::Session) -> bool {
        const PREMIUM_RETRY: std::time::Duration = std::time::Duration::from_secs(300);
        let mut premium = self.premium.lock().await;
        match *premium {
            Ok(p) => return p,
            Err(Some(at)) if at.elapsed() < PREMIUM_RETRY => return false,
            Err(_) => {}
        }
        match session.is_premium(&self.http()).await {
            Ok(p) => {
                log::info!("account has Premium: {p}");
                *premium = Ok(p);
                p
            }
            Err(e) => {
                log::warn!("Premium check failed: {e:#}");
                *premium = Err(Some(std::time::Instant::now()));
                false
            }
        }
    }

    async fn visionos_stream(&self, video_id: &str, opus: bool) -> anyhow::Result<innertube::Stream> {
        let vd = self.api.visitor_data(false).await?;
        match innertube::audio_stream(&self.http(), video_id, &vd, opus).await {
            Ok(s) => Ok(s),
            Err(e) if needs_account(&e) => Err(e),
            Err(e) => {
                // A stale/flagged visitor ID is the usual cause; retry once with a fresh one.
                log::info!("visionOS player: {e:#}; retrying with new visitor data");
                let vd = self.api.visitor_data(true).await?;
                innertube::audio_stream(&self.http(), video_id, &vd, opus).await
            }
        }
    }

    /// Webview profile used by the sign-in window.
    pub fn login_profile(&self) -> PathBuf {
        self.data_dir.join("webview")
    }

    /// Report an error from outside the request flow (e.g. the sign-in window).
    pub fn report_error(&self, msg: String) {
        let _ = self.tx.send(Resp::Error(msg));
        self.wake();
    }

    pub fn data_dir(&self) -> &std::path::Path {
        &self.data_dir
    }

    pub fn set_high_quality(&self, on: bool) {
        self.hq.store(on, Ordering::Relaxed);
    }

    /// Prefer a Dolby Atmos rendition from the hi-res sources when they offer one.
    pub fn set_prefer_atmos(&self, on: bool) {
        self.atmos.store(on, Ordering::Relaxed);
    }

    /// Send a song back to YouTube audio: later plays of it skip the hi-res sources.
    pub fn revert_quality(&self, video_id: &str) {
        self.reverted.lock().unwrap().insert(video_id.to_owned());
    }

    /// Allow hi-res sources again for a song that was sent back to YouTube audio.
    pub fn upgrade_quality(&self, video_id: &str) {
        self.reverted.lock().unwrap().remove(video_id);
    }

    /// Point the hi-res sources at the links in `links`, one per line (empty: none). The
    /// links themselves aren't logged: they can carry a token.
    pub fn set_hires_source(&self, links: &str) {
        let mut clients: Vec<Arc<hires::Client>> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut rejected = 0;
        for line in links.lines() {
            let line = line.trim();
            if line.is_empty() || !seen.insert(line.to_owned()) {
                continue;
            }
            match hires::Client::new(line) {
                Some(client) => clients.push(Arc::new(client)),
                None => rejected += 1,
            }
        }
        let hosts: Vec<String> = clients.iter().map(|c| c.host()).collect();
        match clients.len() {
            0 if rejected == 0 => log::info!("hi-res sources: none"),
            0 => log::warn!("hi-res sources: none usable ({rejected} not an http(s) link)"),
            1 => log::info!("hi-res source set: {}", hosts[0]),
            n => log::info!("{n} hi-res sources set: {}", hosts.join(", ")),
        }
        if rejected > 0 && !clients.is_empty() {
            log::warn!("hi-res sources: {rejected} entry(s) aren't http(s) links and were skipped");
        }
        *self.hires.write().unwrap() = clients;
    }

    /// Like or unlike a selection, one at a time, then check Liked Music and try again
    /// what didn't take. Unlikes still listed after that count as refused; likes aren't
    /// counted so (songs that can't be played are liked but not listed).
    async fn like_many(&self, ids: Vec<String>, like: bool) -> anyhow::Result<Resp> {
        let total = ids.len();
        let (sp_ids, ytm_ids): (Vec<String>, Vec<String>) = ids.into_iter().partition(|id| is_spotify_id(id));
        let mut done = Vec::new();
        let mut failed = Vec::new();
        if !sp_ids.is_empty() {
            let spotify_logged_in = self.spotify.read().await.is_logged_in();
            if spotify_logged_in {
                let mut client = self.spotify.write().await;
                for id in sp_ids {
                    let res = if like { client.save_track(&id).await } else { client.remove_saved_track(&id).await };
                    if res.is_ok() {
                        done.push(id);
                    } else {
                        failed.push(id);
                    }
                }
            } else {
                failed.extend(sp_ids);
            }
        }
        if !ytm_ids.is_empty() {
            let offset = done.len() + failed.len();
            let (ytm_done, ytm_failed) = like_many(&self.api, ytm_ids, like, |taken, n| {
                let _ = self.tx.send(Resp::LikeProgress { taken: taken.into_iter().map(str::to_owned).collect(), done: offset + n, total, like });
                self.wake();
            })
            .await;
            done.extend(ytm_done);
            failed.extend(ytm_failed);
        }
        // Even when all were refused: the app stops waiting on them and shows them as they are.
        Ok(Resp::LikedMany { video_ids: done, failed, like })
    }

    /// Send a playlist's first page right away, then each next page as it arrives
    /// (YouTube takes about half a second per page of 100). The last one is returned.
    async fn stream_playlist(&self, id: String, load: u64, me: bool) -> anyhow::Result<Resp> {
        let (c, mut token, limit) = ytm::playlist_start(&self.api, &id, me, None).await?;
        let mut have = c.tracks.len();
        let mut resp = Resp::Collection { load, c, more: token.is_some() && have < limit };
        while let Some(t) = token.take().filter(|_| have < limit) {
            let _ = self.tx.send(resp);
            self.wake();
            // Failing here, the page keeps what came.
            let (mut tracks, mut set_ids, next) = ytm::playlist_more(&self.api, &t, me).await?;
            tracks.truncate(limit - have);
            set_ids.truncate(limit - have);
            have += tracks.len();
            token = next.filter(|_| !tracks.is_empty());
            resp = Resp::CollectionMore { id: id.clone(), load, more: token.is_some() && have < limit, tracks, set_ids };
        }
        Ok(resp)
    }

    pub fn is_spotify_remote(&self) -> bool {
        self.spotify_remote.load(Ordering::Relaxed)
    }

    fn clear_standby(&self) {
        if let Some((_, s, d)) = self.standby.lock().unwrap().take() {
            drop(d);
            s.cancel();
        }
        if let Some((_, s)) = self.prefetched.lock().unwrap().take() {
            s.cancel();
        }
    }

    pub fn is_spotify_logged_in(&self) -> bool {
        self.spotify.try_read().map(|s| s.is_logged_in()).unwrap_or(false)
    }

    pub fn is_logged_in(&self) -> bool {
        self.is_spotify_logged_in() || self.api.account().is_some()
    }
}

/// Test instances (`YTM_BACKGROUND`) keep plays out of the account's history unless
/// `YTM_REPORT_PLAYS` is set.
fn reports_plays() -> bool {
    std::env::var_os("YTM_BACKGROUND").is_none() || std::env::var_os("YTM_REPORT_PLAYS").is_some()
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Source {
    VisionOs,
    WebMusic,
    YtDlp,
    /// The listener's own addon server (see `hires`).
    HiRes,
}

#[derive(Clone)]
struct ResolvedStream {
    url: String,
    size: u64,
    duration_ms: u64,
    user_agent: String,
    loudness_db: Option<f32>,
    format: stream::Format,
    /// What the player can say about a hi-res stream (codec, rate, depth, size).
    info: Option<hires::Info>,
    /// How this source takes byte ranges.
    ranging: stream::Ranging,
    /// Already-decoded audio (Dolby Atmos out of DASH): no download to run.
    data: Option<Vec<u8>>,
}

/// The anonymous visionOS player refused because the song needs an account:
/// age-restricted (LOGIN_REQUIRED) or Music Premium only.
fn needs_account(e: &anyhow::Error) -> bool {
    let msg = e.to_string();
    msg.contains("LOGIN_REQUIRED") || msg.contains("Premium")
}

/// Keep the signed-in release feed's order, using US charts and the user's home artists.
fn popular_new_albums(albums: &[Card], ranked_artists: &[String], preferred_artists: &[String]) -> Vec<Card> {
    let chart_ids: std::collections::HashSet<&str> = ranked_artists.iter().chain(preferred_artists).map(String::as_str).collect();
    let mut seen = std::collections::HashSet::new();
    albums
        .iter()
        .filter(|album| album.links.iter().any(|a| a.id.as_deref().is_some_and(|id| chart_ids.contains(id))))
        .filter(|album| seen.insert(match &album.target {
            Target::Album(id) => id.as_str(),
            _ => album.title.as_str(),
        }))
        .take(16)
        .cloned()
        .collect()
}

/// "Episodes for later" is listed even when empty; hide it then.
fn saved_playlist_visible(card: &Card) -> bool {
    card.target != Target::Playlist("SE".into()) || card.subtitle.split_whitespace().any(|w| w.parse::<u64>().is_ok_and(|n| n > 0))
}

pub fn compact(n: u64) -> String {
    let (v, unit) = match n {
        0..1_000 => return n.to_string(),
        1_000..1_000_000 => (n as f64 / 1e3, "K"),
        1_000_000..1_000_000_000 => (n as f64 / 1e6, "M"),
        _ => (n as f64 / 1e9, "B"),
    };
    // "6M", not "6.0M"; three significant figures and up need no decimal.
    let s = if v >= 100.0 { format!("{v:.0}") } else { format!("{v:.1}") };
    format!("{}{unit}", s.strip_suffix(".0").unwrap_or(&s))
}

// Larger art URL for the background / now-playing view.
pub fn art_url(t: &Track) -> Option<String> {
    model::pick(&t.thumbs, 120).map(|u| sized(u, 544))
}

/// Fetch real public genre (iTunes Search API) and related artists (Deezer Public API)
/// for up to 6 artist names. Both endpoints are public, require no API keys, and fail quietly.
async fn enrich_artists(
    http: &reqwest::Client,
    names: Vec<String>,
) -> (Vec<(String, Vec<String>)>, Vec<(String, Vec<String>)>) {
    let mut genres = Vec::new();
    let mut related = Vec::new();
    let timeout = std::time::Duration::from_secs(4);
    for name in names.into_iter().take(6) {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            continue;
        }
        // 1. iTunes Search API -> primaryGenreName
        if let Ok(resp) = http
            .get("https://itunes.apple.com/search")
            .query(&[("term", trimmed), ("entity", "musicArtist"), ("limit", "1")])
            .timeout(timeout)
            .send()
            .await
            && resp.status().is_success()
            && let Ok(val) = resp.json::<serde_json::Value>().await
            && let Some(genre) = val["results"]
                .as_array()
                .and_then(|a| a.first())
                .and_then(|r| r["primaryGenreName"].as_str())
                .filter(|g| !g.trim().is_empty())
        {
            genres.push((name.clone(), vec![genre.to_owned()]));
        }

        // 2. Deezer Public API -> artist id -> /artist/{id}/related
        if let Ok(resp) = http
            .get("https://api.deezer.com/search/artist")
            .query(&[("q", trimmed), ("limit", "1")])
            .timeout(timeout)
            .send()
            .await
            && resp.status().is_success()
            && let Ok(val) = resp.json::<serde_json::Value>().await
            && let Some(id) = val["data"]
                .as_array()
                .and_then(|a| a.first())
                .and_then(|r| r["id"].as_u64())
            && let Ok(rel_resp) = http
                .get(format!("https://api.deezer.com/artist/{id}/related"))
                .query(&[("limit", "8")])
                .timeout(timeout)
                .send()
                .await
            && rel_resp.status().is_success()
            && let Ok(rel_val) = rel_resp.json::<serde_json::Value>().await
        {
            let rel_names: Vec<String> = rel_val["data"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|item| item["name"].as_str().map(str::to_owned))
                .collect();
            if !rel_names.is_empty() {
                related.push((name, rel_names));
            }
        }
    }
    (genres, related)
}

pub(crate) fn classify_spotify_sync_error(err: &crate::spotify::SpotifyApiError) -> (bool, String) {
    use crate::spotify::SpotifyApiError;
    match err {
        SpotifyApiError::NotAuthenticated => (
            true,
            "Spotify is not authorized. Sign in to Spotify in Settings to sync history.".into(),
        ),
        SpotifyApiError::Unauthorized => (
            true,
            "Spotify session expired. Re-sign in to Spotify in Settings to sync history.".into(),
        ),
        SpotifyApiError::Forbidden(_) => (
            true,
            "Spotify denied access (missing 'user-read-recently-played' scope). Re-authorize Spotify in Settings.".into(),
        ),
        SpotifyApiError::RateLimited { retry_after_secs } => (
            false,
            format!("Spotify rate-limited history sync. Try again in {retry_after_secs}s."),
        ),
        SpotifyApiError::Network(msg) => (
            false,
            format!("Network error while syncing Spotify history: {msg}"),
        ),
        SpotifyApiError::ServerError { status, .. } => (
            false,
            format!("Spotify server error (HTTP {status}) while syncing history."),
        ),
        SpotifyApiError::Decode(msg) => (
            false,
            format!("Invalid Spotify history response: {msg}"),
        ),
        SpotifyApiError::NotFound(msg) => (
            false,
            format!("Spotify history unavailable: {msg}"),
        ),
    }
}

pub fn is_spotify_id(id: &str) -> bool {
    let raw = id
        .strip_prefix("spotify:track:")
        .or_else(|| id.strip_prefix("spotify:album:"))
        .or_else(|| id.strip_prefix("spotify:playlist:"))
        .or_else(|| id.strip_prefix("spotify:artist:"))
        .unwrap_or(id);
    raw.len() == 22 && raw.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn interleave_vec<T>(a: Vec<T>, b: Vec<T>) -> Vec<T> {
    let mut out = Vec::with_capacity(a.len() + b.len());
    let (mut ia, mut ib) = (a.into_iter(), b.into_iter());
    loop {
        match (ia.next(), ib.next()) {
            (Some(x), Some(y)) => {
                out.push(x);
                out.push(y);
            }
            (Some(x), None) => {
                out.push(x);
                out.extend(ia);
                break;
            }
            (None, Some(y)) => {
                out.push(y);
                out.extend(ib);
                break;
            }
            (None, None) => break,
        }
    }
    out
}

fn merge_tracks(ytm: Vec<Track>, spotify: Vec<Track>) -> Vec<Track> {
    let mut seen = std::collections::HashSet::new();
    interleave_vec(ytm, spotify)
        .into_iter()
        .filter(|t| {
            let key = (
                t.title.trim().to_ascii_lowercase(),
                t.artists.first().map(|a| a.name.trim().to_ascii_lowercase()).unwrap_or_default(),
            );
            seen.insert(key)
        })
        .collect()
}

fn merge_cards(ytm: Vec<Card>, spotify: Vec<Card>) -> Vec<Card> {
    let mut seen = std::collections::HashSet::new();
    interleave_vec(ytm, spotify)
        .into_iter()
        .filter(|c| seen.insert((c.title.trim().to_ascii_lowercase(), c.subtitle.trim().to_ascii_lowercase())))
        .collect()
}

#[cfg(test)]
mod explore_tests {
    use super::*;

    #[test]
    fn spotify_id_detection_rejects_ytm_prefixes() {
        assert!(is_spotify_id("4uLU6hMCjMI75M1A2tKUQC"));
        assert!(is_spotify_id("spotify:playlist:37i9dQZF1DXcBWIGoYBM5M"));
        assert!(!is_spotify_id("VLPL123456789012345678"));
        assert!(!is_spotify_id("PL12345678901234567890"));
        assert!(!is_spotify_id("dQw4w9WgXcQ"));
    }

    fn card(title: &str, target: Target, artist_id: Option<&str>, subtitle: &str) -> Card {
        Card {
            title: title.into(),
            subtitle: subtitle.into(),
            thumbs: vec![],
            target,
            round: false,
            links: artist_id.map(|id| model::Link { name: "Artist".into(), id: Some(id.into()) }).into_iter().collect(),
        }
    }

    #[test]
    fn new_releases_only_include_charting_artists_and_deduplicate() {
        let album = |id: &str, artist_id: &str| card(id, Target::Album(id.into()), Some(artist_id), "Album");
        let albums = vec![album("obscure", "other"), album("favorite-release", "favorite"), album("first-release", "popular"), album("second-release", "popular"), album("first-release", "popular")];
        let found = popular_new_albums(&albums, &["popular".into(), "popular".into()], &["favorite".into()]);
        assert_eq!(found.iter().map(|c| c.title.as_str()).collect::<Vec<_>>(), ["favorite-release", "first-release", "second-release"]);
    }

    #[test]
    fn empty_episodes_for_later_is_hidden() {
        let item = |id: &str, subtitle: &str| card("Episodes for later", Target::Playlist(id.into()), None, subtitle);
        assert!(!saved_playlist_visible(&item("SE", "Auto playlist")));
        assert!(!saved_playlist_visible(&item("SE", "Auto playlist • 0 episodes")));
        assert!(saved_playlist_visible(&item("SE", "Auto playlist • 2 episodes")));
        assert!(saved_playlist_visible(&item("PLcustom", "Playlist")));
    }

    #[test]
    fn merge_cards_interleaves_and_deduplicates() {
        let ytm = vec![
            card("Song A", Target::Album("1".into()), None, "Artist 1"),
            card("Song B", Target::Album("2".into()), None, "Artist 2"),
        ];
        let sp = vec![
            card("Song A", Target::Album("sp1".into()), None, "Artist 1"),
            card("Song C", Target::Album("sp2".into()), None, "Artist 3"),
        ];
        let merged = merge_cards(ytm, sp);
        assert_eq!(merged.iter().map(|c| c.title.as_str()).collect::<Vec<_>>(), ["Song A", "Song B", "Song C"]);
    }

    #[test]
    fn spotify_rate_limit_simulation() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            let valid_tokens = || crate::spotify::auth::AuthTokens {
                access_token: "test_access".into(),
                refresh_token: "test_refresh".into(),
                expires_at: u64::MAX / 2,
                token_type: "Bearer".into(),
                scope: String::new(),
            };

            // Simulation 1: Spotify /v1/me returns HTTP 429 with Retry-After: 43
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let srv = tokio::spawn(async move {
                for _ in 0..2 {
                    let (mut sock, _) = listener.accept().await.unwrap();
                    let mut buf = [0u8; 1024];
                    let _ = sock.read(&mut buf).await;
                    let resp = "HTTP/1.1 429 Too Many Requests\r\nRetry-After: 43\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                    sock.write_all(resp.as_bytes()).await.unwrap();
                }
            });

            let mut client = crate::spotify::SpotifyClient::new("cid".into(), Some(valid_tokens()))
                .with_base_url(format!("http://{addr}"));
            let raw_err = client.get_me().await.unwrap_err();
            assert!(matches!(raw_err, crate::spotify::SpotifyApiError::RateLimited { retry_after_secs: 43 }));
            let fallback = get_me_or_fallback(&mut client).await.unwrap();
            assert_eq!(fallback.display_name.as_deref(), Some("Spotify User"));
            srv.await.unwrap();

            // Simulation 2: Short 429 (Retry-After: 1s) retries automatically and succeeds
            let listener2 = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr2 = listener2.local_addr().unwrap();
            let srv2 = tokio::spawn(async move {
                let (mut sock1, _) = listener2.accept().await.unwrap();
                let mut buf = [0u8; 1024];
                let _ = sock1.read(&mut buf).await;
                let r1 = "HTTP/1.1 429 Too Many Requests\r\nRetry-After: 1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                sock1.write_all(r1.as_bytes()).await.unwrap();
                drop(sock1);

                let (mut sock2, _) = listener2.accept().await.unwrap();
                let _ = sock2.read(&mut buf).await;
                let body = r#"{"id":"elang123","display_name":"Elang","images":[]}"#;
                let r2 = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
                sock2.write_all(r2.as_bytes()).await.unwrap();
            });

            let mut client2 = crate::spotify::SpotifyClient::new("cid".into(), Some(valid_tokens()))
                .with_base_url(format!("http://{addr2}"));
            let profile = get_me_or_fallback(&mut client2).await.unwrap();
            assert_eq!(profile.id, "elang123");
            assert_eq!(profile.display_name.as_deref(), Some("Elang"));
            srv2.await.unwrap();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::classify_spotify_sync_error;
    use crate::spotify::SpotifyApiError;

    #[test]
    fn classify_spotify_sync_error_covers_all_variants() {
        let (reauth, msg) = classify_spotify_sync_error(&SpotifyApiError::NotAuthenticated);
        assert!(reauth);
        assert!(msg.contains("not authorized") && msg.contains("Settings"));

        let (reauth, msg) = classify_spotify_sync_error(&SpotifyApiError::Unauthorized);
        assert!(reauth);
        assert!(msg.contains("expired") && msg.contains("Settings"));

        let (reauth, msg) = classify_spotify_sync_error(&SpotifyApiError::Forbidden("bad scope".into()));
        assert!(reauth);
        assert!(msg.contains("user-read-recently-played") && msg.contains("Settings"));

        let (reauth, msg) = classify_spotify_sync_error(&SpotifyApiError::RateLimited { retry_after_secs: 42 });
        assert!(!reauth);
        assert!(msg.contains("42s"));

        let (reauth, msg) = classify_spotify_sync_error(&SpotifyApiError::Network("timed out".into()));
        assert!(!reauth);
        assert!(msg.contains("timed out"));

        let (reauth, msg) = classify_spotify_sync_error(&SpotifyApiError::ServerError {
            status: 503,
            message: "unavailable".into(),
        });
        assert!(!reauth);
        assert!(msg.contains("503"));

        let (reauth, msg) = classify_spotify_sync_error(&SpotifyApiError::Decode("unexpected EOF".into()));
        assert!(!reauth);
        assert!(msg.contains("unexpected EOF"));

        let (reauth, msg) = classify_spotify_sync_error(&SpotifyApiError::NotFound("missing".into()));
        assert!(!reauth);
        assert!(msg.contains("missing"));
    }
}
