//! Discord Rich Presence: "Listening to <song>" with cover art and a progress bar
//! using the official local Discord desktop IPC (no user tokens or self-bot gateway).

use std::sync::{Arc, Mutex};
use std::time::Duration;

#[cfg(not(target_os = "android"))]
use discord_rich_presence::activity::{Activity, ActivityType, Assets, Button, StatusDisplayType, Timestamps};
#[cfg(not(target_os = "android"))]
use discord_rich_presence::{DiscordIpc, DiscordIpcClient};
use tokio::sync::mpsc;

/// Application ID from the Discord Developer Portal.
const CLIENT_ID: &str = "1521756469433991299";

/// The name the profile card shows, in place of the Discord app's registered name.
const APP_NAME: &str = "heloop";

const RETRY: Duration = Duration::from_secs(15);

#[derive(Clone, Debug, PartialEq)]
pub struct Presence {
    pub video_id: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub art: Option<String>,
    /// Unix ms when the song (virtually) started, so Discord draws elapsed time.
    pub start_ms: i64,
    pub end_ms: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConnectionState {
    Disabled,
    LocalConnected,
    LocalWaiting,
    Unsupported,
}

pub struct Discord {
    tx: mpsc::UnboundedSender<Option<Presence>>,
    state: Arc<Mutex<ConnectionState>>,
}

impl Discord {
    pub fn spawn(wake: Arc<dyn Fn() + Send + Sync>) -> Option<Self> {
        let id = std::env::var("YTM_DISCORD_ID")
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| CLIENT_ID.to_owned());
        let initial_state = if cfg!(target_os = "android") {
            ConnectionState::Unsupported
        } else {
            ConnectionState::LocalWaiting
        };
        let state = Arc::new(Mutex::new(initial_state));
        let state_bg = state.clone();
        let (tx, rx) = mpsc::unbounded_channel();
        std::thread::Builder::new()
            .name("discord".into())
            .spawn(move || run_worker(&id, rx, state_bg, wake))
            .ok()?;
        Some(Self { tx, state })
    }

    pub fn set(&self, p: Option<Presence>) {
        let _ = self.tx.send(p);
    }

    pub fn state(&self) -> ConnectionState {
        self.state.lock().unwrap().clone()
    }
}

fn set_state(state: &Mutex<ConnectionState>, wake: &Arc<dyn Fn() + Send + Sync>, next: ConnectionState) {
    let mut g = state.lock().unwrap();
    if *g != next {
        *g = next;
        drop(g);
        wake();
    }
}

#[cfg(target_os = "android")]
fn run_worker(
    _id: &str,
    mut rx: mpsc::UnboundedReceiver<Option<Presence>>,
    state: Arc<Mutex<ConnectionState>>,
    wake: Arc<dyn Fn() + Send + Sync>,
) {
    set_state(&state, &wake, ConnectionState::Unsupported);
    let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else {
        return;
    };
    rt.block_on(async move {
        while rx.recv().await.is_some() {}
    });
}

#[cfg(not(target_os = "android"))]
fn run_worker(
    id: &str,
    mut rx: mpsc::UnboundedReceiver<Option<Presence>>,
    state: Arc<Mutex<ConnectionState>>,
    wake: Arc<dyn Fn() + Send + Sync>,
) {
    let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else {
        log::warn!("discord: could not start worker runtime");
        return;
    };
    rt.block_on(async move {
        run_local_ipc(id, &mut rx, &state, &wake).await;
    });
}

#[cfg(not(target_os = "android"))]
fn drain_latest(want: &mut Option<Presence>, rx: &mut mpsc::UnboundedReceiver<Option<Presence>>, first: Option<Presence>) {
    *want = first;
    while let Ok(next) = rx.try_recv() {
        *want = next;
    }
}

#[cfg(not(target_os = "android"))]
async fn run_local_ipc(
    id: &str,
    rx: &mut mpsc::UnboundedReceiver<Option<Presence>>,
    state: &Mutex<ConnectionState>,
    wake: &Arc<dyn Fn() + Send + Sync>,
) {
    let mut client: Option<DiscordIpcClient> = None;
    let mut want: Option<Presence> = None;
    let mut dirty = false;
    let mut next_try = tokio::time::Instant::now();
    set_state(state, wake, ConnectionState::LocalWaiting);

    loop {
        if !dirty {
            match rx.recv().await {
                None => {
                    if let Some(mut c) = client {
                        let _ = c.close();
                    }
                    return;
                }
                Some(first) => {
                    drain_latest(&mut want, rx, first);
                    dirty = true;
                }
            }
        }

        if client.is_none() {
            let now = tokio::time::Instant::now();
            if now < next_try {
                let sleep = tokio::time::sleep_until(next_try);
                tokio::pin!(sleep);
                tokio::select! {
                    _ = &mut sleep => {}
                    cmd = rx.recv() => match cmd {
                        None => return,
                        Some(first) => {
                            drain_latest(&mut want, rx, first);
                            dirty = true;
                        }
                    }
                }
                continue;
            }
            let mut c = DiscordIpcClient::new(id);
            match c.connect() {
                Ok(()) => {
                    log::info!("discord ipc: connected");
                    client = Some(c);
                    set_state(state, wake, ConnectionState::LocalConnected);
                }
                Err(_) => {
                    next_try = tokio::time::Instant::now() + RETRY;
                    set_state(state, wake, ConnectionState::LocalWaiting);
                    continue;
                }
            }
        }

        let c = client.as_mut().expect("connected above");
        let res = match &want {
            Some(p) => c.set_activity(ipc_activity(p)),
            None => c.clear_activity(),
        };
        // Read Discord's reply so rejected payloads are logged and the pipe never fills.
        let res = res.and_then(|()| c.recv());
        match res {
            Ok((_, reply)) => {
                if reply["evt"] == "ERROR" {
                    log::warn!("discord rejected activity: {}", reply["data"]);
                } else {
                    log::debug!("discord ipc: activity set");
                }
                dirty = false;
            }
            Err(e) => {
                log::warn!("discord ipc: {e}; reconnecting");
                let _ = c.close();
                client = None;
                next_try = tokio::time::Instant::now() + RETRY;
                set_state(state, wake, ConnectionState::LocalWaiting);
            }
        }
    }
}

#[cfg(not(target_os = "android"))]
fn ipc_activity(p: &Presence) -> Activity<'_> {
    let mut ts = Timestamps::new().start(p.start_ms);
    if let Some(end) = p.end_ms {
        ts = ts.end(end);
    }
    let mut assets = Assets::new();
    if let Some(art) = p.art.as_deref().filter(|u| u.len() <= 256) {
        assets = assets.large_image(art);
        if let Some(album) = &p.album {
            assets = assets.large_text(field(album));
        }
    }
    let (btn_label, url) = track_link(&p.video_id);
    Activity::new()
        .name(APP_NAME)
        .activity_type(ActivityType::Listening)
        .status_display_type(StatusDisplayType::Details)
        .details(field(&p.title))
        .details_url(url.clone())
        .state(field(&p.artist))
        .timestamps(ts)
        .assets(assets)
        .buttons(vec![Button::new(btn_label, url)])
}

/// Choose the right link and button label for either Spotify (22-char base62 ID) or YouTube Music.
pub fn track_link(video_id: &str) -> (&'static str, String) {
    if video_id.len() == 22 && video_id.bytes().all(|b| b.is_ascii_alphanumeric()) {
        ("Listen on Spotify", format!("https://open.spotify.com/track/{video_id}"))
    } else {
        ("Listen on YouTube Music", format!("https://music.youtube.com/watch?v={video_id}"))
    }
}

/// Discord rejects text fields shorter than 2 or longer than 128 characters.
fn field(s: &str) -> String {
    let mut out: String = s.chars().take(128).collect();
    while out.chars().count() < 2 {
        out.push('\u{2800}');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn track_link_distinguishes_spotify_and_ytm() {
        assert_eq!(
            track_link("4cOdK2wGLETKBW3PvgPWqT"),
            ("Listen on Spotify", "https://open.spotify.com/track/4cOdK2wGLETKBW3PvgPWqT".to_owned())
        );
        assert_eq!(
            track_link("dQw4w9WgXcQ"),
            ("Listen on YouTube Music", "https://music.youtube.com/watch?v=dQw4w9WgXcQ".to_owned())
        );
    }

    #[test]
    fn field_pads_short_and_truncates_long() {
        assert_eq!(field("A").chars().count(), 2);
        assert_eq!(field("").chars().count(), 2);
        assert_eq!(field(&"x".repeat(200)).chars().count(), 128);
    }
}
