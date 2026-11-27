//! Discord Rich Presence: "Listening to <song>" with cover art and a progress bar.
//!
//! Supports two transport modes automatically:
//! - Discord Gateway WebSocket when signed in with a Discord account (works on both
//!   Desktop and Android, even when the Discord desktop client is closed).
//! - Local Discord desktop IPC when not signed in on Desktop.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[cfg(not(target_os = "android"))]
use discord_rich_presence::activity::{Activity, ActivityType, Assets, Button, StatusDisplayType, Timestamps};
#[cfg(not(target_os = "android"))]
use discord_rich_presence::{DiscordIpc, DiscordIpcClient};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

/// Application ID from the Discord Developer Portal.
const CLIENT_ID: &str = "1521756469433991299";

/// The name the profile card shows, in place of the Discord app's registered name.
const APP_NAME: &str = "notMusic";

const GATEWAY_URL: &str = "wss://gateway.discord.gg/?v=10&encoding=json";
const VAULT: &str = "discord";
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
    GatewayConnecting(String),
    GatewayConnected(String),
    NeedsAuth,
    AuthError(String),
}

enum Cmd {
    Presence(Option<Presence>),
    Auth(Option<(String, String)>),
}

pub struct Discord {
    tx: mpsc::UnboundedSender<Cmd>,
    state: Arc<Mutex<ConnectionState>>,
}

impl Discord {
    pub fn spawn(http: reqwest::Client, data_dir: PathBuf, wake: Arc<dyn Fn() + Send + Sync>) -> Option<Self> {
        let id = std::env::var("YTM_DISCORD_ID").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| CLIENT_ID.to_owned());
        let initial_auth = saved_auth(&data_dir);
        let initial_state = match &initial_auth {
            Some((name, _)) => ConnectionState::GatewayConnecting(name.clone()),
            None if cfg!(target_os = "android") => ConnectionState::NeedsAuth,
            None => ConnectionState::LocalWaiting,
        };
        let state = Arc::new(Mutex::new(initial_state));
        let state_bg = state.clone();
        let (tx, rx) = mpsc::unbounded_channel();
        std::thread::Builder::new()
            .name("discord".into())
            .spawn(move || run_worker(&id, http, initial_auth, rx, state_bg, wake))
            .ok()?;
        Some(Self { tx, state })
    }

    /// `None` clears the status (paused / stopped).
    pub fn set(&self, p: Option<Presence>) {
        let _ = self.tx.send(Cmd::Presence(p));
    }

    /// Reload saved Discord auth (after signing in or signing out).
    pub fn refresh_auth(&self, data_dir: &Path) {
        let _ = self.tx.send(Cmd::Auth(saved_auth(data_dir)));
    }

    pub fn state(&self) -> ConnectionState {
        self.state.lock().unwrap().clone()
    }
}

pub fn clean_token(raw: &str) -> String {
    raw.trim().trim_matches('"').trim().to_owned()
}

fn parse_auth(bytes: &[u8]) -> Option<(String, String)> {
    let s = std::str::from_utf8(bytes).ok()?;
    let (name, token) = s.split_once('\n')?;
    let name = name.trim();
    let token = clean_token(token);
    if name.is_empty() || token.is_empty() {
        return None;
    }
    Some((name.to_owned(), token))
}

pub fn saved_auth(data_dir: &Path) -> Option<(String, String)> {
    crate::vault::get(VAULT, data_dir).and_then(|b| parse_auth(&b))
}

pub fn saved_user(data_dir: &Path) -> Option<String> {
    saved_auth(data_dir).map(|(name, _)| name)
}

pub fn sign_out(data_dir: &Path) {
    crate::vault::delete(VAULT, data_dir);
}

/// Validate a Discord token via `/users/@me` and store it in the credential vault.
pub async fn sign_in_with_token(http: &reqwest::Client, data_dir: &Path, raw_token: &str) -> anyhow::Result<String> {
    let token = clean_token(raw_token);
    anyhow::ensure!(!token.is_empty(), "Please paste a Discord token.");
    let resp = http
        .get("https://discord.com/api/v10/users/@me")
        .header("Authorization", &token)
        .timeout(Duration::from_secs(10))
        .send()
        .await?;
    if resp.status().as_u16() == 401 || resp.status().as_u16() == 403 {
        anyhow::bail!("Discord rejected that token. Try signing in again.");
    }
    let v: Value = resp.error_for_status()?.json().await?;
    let name = v["global_name"]
        .as_str()
        .filter(|s| !s.is_empty())
        .or_else(|| v["username"].as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow::anyhow!("Could not read Discord account name"))?
        .to_owned();
    crate::vault::set(VAULT, data_dir, format!("{name}\n{token}").as_bytes())?;
    log::info!("discord: signed in as {name}");
    Ok(name)
}

fn set_state(state: &Mutex<ConnectionState>, wake: &Arc<dyn Fn() + Send + Sync>, next: ConnectionState) {
    let mut g = state.lock().unwrap();
    if *g != next {
        *g = next;
        drop(g);
        wake();
    }
}

fn run_worker(
    id: &str,
    http: reqwest::Client,
    mut auth: Option<(String, String)>,
    mut rx: mpsc::UnboundedReceiver<Cmd>,
    state: Arc<Mutex<ConnectionState>>,
    wake: Arc<dyn Fn() + Send + Sync>,
) {
    let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else {
        log::warn!("discord: could not start worker runtime");
        return;
    };
    rt.block_on(async move {
        let mut want: Option<Presence> = None;
        loop {
            match auth.clone() {
                Some((name, token)) => {
                    set_state(&state, &wake, ConnectionState::GatewayConnecting(name.clone()));
                    match run_gateway(id, &http, &name, &token, &mut want, &mut rx, &state, &wake).await {
                        GatewayExit::ClosedChannel => break,
                        GatewayExit::AuthChanged(next) => auth = next,
                        GatewayExit::AuthFailed => {
                            set_state(&state, &wake, ConnectionState::AuthError("Discord session expired. Please reconnect.".to_owned()));
                            auth = None;
                            // Wait until the user reconnects or disconnects.
                            while let Some(cmd) = rx.recv().await {
                                match cmd {
                                    Cmd::Presence(p) => want = p,
                                    Cmd::Auth(next) => {
                                        auth = next;
                                        break;
                                    }
                                }
                            }
                            if rx.is_closed() && auth.is_none() {
                                break;
                            }
                        }
                        GatewayExit::Disconnected => {
                            if !wait_or_cmd(RETRY, &mut want, &mut auth, &mut rx).await {
                                break;
                            }
                        }
                    }
                }
                None => {
                    #[cfg(not(target_os = "android"))]
                    {
                        match run_local_ipc(id, &mut want, &mut rx, &state, &wake).await {
                            IpcExit::ClosedChannel => break,
                            IpcExit::AuthChanged(next) => auth = next,
                        }
                    }
                    #[cfg(target_os = "android")]
                    {
                        set_state(&state, &wake, ConnectionState::NeedsAuth);
                        match rx.recv().await {
                            Some(Cmd::Presence(p)) => want = p,
                            Some(Cmd::Auth(next)) => auth = next,
                            None => break,
                        }
                    }
                }
            }
        }
    });
}

enum GatewayExit {
    ClosedChannel,
    AuthChanged(Option<(String, String)>),
    AuthFailed,
    Disconnected,
}

async fn wait_or_cmd(
    dur: Duration,
    want: &mut Option<Presence>,
    auth: &mut Option<(String, String)>,
    rx: &mut mpsc::UnboundedReceiver<Cmd>,
) -> bool {
    let deadline = tokio::time::sleep(dur);
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            _ = &mut deadline => return true,
            cmd = rx.recv() => match cmd {
                Some(Cmd::Presence(p)) => *want = p,
                Some(Cmd::Auth(next)) => {
                    *auth = next;
                    return true;
                }
                None => return false,
            }
        }
    }
}

/// Coalesce rapid skip/seek bursts into the latest presence, surfacing any auth change immediately.
enum Coalesce {
    Closed,
    Auth(Option<(String, String)>),
    Presence,
}

async fn coalesce(want: &mut Option<Presence>, rx: &mut mpsc::UnboundedReceiver<Cmd>, first: Cmd) -> Coalesce {
    match first {
        Cmd::Auth(next) => return Coalesce::Auth(next),
        Cmd::Presence(p) => *want = p,
    }
    let settle = tokio::time::sleep(Duration::from_millis(400));
    tokio::pin!(settle);
    loop {
        tokio::select! {
            _ = &mut settle => return Coalesce::Presence,
            cmd = rx.recv() => match cmd {
                Some(Cmd::Auth(next)) => return Coalesce::Auth(next),
                Some(Cmd::Presence(p)) => *want = p,
                None => return Coalesce::Closed,
            }
        }
    }
}

async fn run_gateway(
    app_id: &str,
    http: &reqwest::Client,
    account_name: &str,
    token: &str,
    want: &mut Option<Presence>,
    rx: &mut mpsc::UnboundedReceiver<Cmd>,
    state: &Mutex<ConnectionState>,
    wake: &Arc<dyn Fn() + Send + Sync>,
) -> GatewayExit {
    let connect = async {
        let tcp = crate::proxy::connect("gateway.discord.gg", 443).await?;
        anyhow::Ok(tokio_tungstenite::client_async_tls(GATEWAY_URL, tcp).await?)
    };
    let (ws, _) = match tokio::time::timeout(Duration::from_secs(12), connect).await {
        Ok(Ok(ok)) => ok,
        Ok(Err(e)) => {
            log::warn!("discord gateway connect: {e:#}");
            return GatewayExit::Disconnected;
        }
        Err(_) => {
            log::warn!("discord gateway connect timed out");
            return GatewayExit::Disconnected;
        }
    };
    let (mut ws_tx, mut ws_rx) = ws.split();

    // First frame must be Hello (op 10) carrying heartbeat_interval.
    let heartbeat_ms = match tokio::time::timeout(Duration::from_secs(10), ws_rx.next()).await {
        Ok(Some(Ok(Message::Text(txt)))) => serde_json::from_str::<Value>(&txt)
            .ok()
            .filter(|v| v["op"] == 10)
            .and_then(|v| v["d"]["heartbeat_interval"].as_u64())
            .unwrap_or(41_250)
            .max(5_000),
        _ => return GatewayExit::Disconnected,
    };

    let os = if cfg!(target_os = "android") {
        "Android"
    } else if cfg!(target_os = "macos") {
        "Mac OS X"
    } else if cfg!(target_os = "linux") {
        "Linux"
    } else {
        "Windows"
    };
    let browser = if cfg!(target_os = "android") { "Discord Android" } else { "Discord Client" };
    let identify = json!({
        "op": 2,
        "d": {
            "token": token,
            "capabilities": 65,
            "properties": {
                "os": os,
                "browser": browser,
                "device": APP_NAME,
            },
            "presence": {
                "status": "online",
                "since": 0,
                "activities": [],
                "afk": false,
            },
            "compress": false,
        }
    });
    if ws_tx.send(Message::text(identify.to_string())).await.is_err() {
        return GatewayExit::Disconnected;
    }

    let mut heartbeat = tokio::time::interval(Duration::from_millis(heartbeat_ms));
    heartbeat.tick().await;
    let mut seq: Option<u64> = None;
    let mut ready = false;
    let mut dirty = want.is_some();
    let mut user_status = "online".to_owned();
    let mut art_cache: HashMap<String, Option<String>> = HashMap::new();

    loop {
        if ready && dirty {
            let payload = match want {
                Some(p) => {
                    let large_image = match &p.art {
                        Some(url) => {
                            if let Some(cached) = art_cache.get(url) {
                                cached.clone()
                            } else {
                                let resolved = resolve_external_asset(http, app_id, token, url).await;
                                if art_cache.len() >= 128 {
                                    art_cache.clear();
                                }
                                art_cache.insert(url.clone(), resolved.clone());
                                resolved
                            }
                        }
                        None => None,
                    };
                    gateway_presence_payload(app_id, p, large_image.as_deref(), &user_status)
                }
                None => json!({
                    "op": 3,
                    "d": {
                        "since": 0,
                        "activities": [],
                        "status": user_status,
                        "afk": false,
                    }
                }),
            };
            if ws_tx.send(Message::text(payload.to_string())).await.is_err() {
                return GatewayExit::Disconnected;
            }
            dirty = false;
        }

        tokio::select! {
            _ = heartbeat.tick() => {
                let hb = json!({ "op": 1, "d": seq });
                if ws_tx.send(Message::text(hb.to_string())).await.is_err() {
                    return GatewayExit::Disconnected;
                }
            }
            cmd = rx.recv() => match cmd {
                None => {
                    let _ = ws_tx.close().await;
                    return GatewayExit::ClosedChannel;
                }
                Some(first) => match coalesce(want, rx, first).await {
                    Coalesce::Closed => {
                        let _ = ws_tx.close().await;
                        return GatewayExit::ClosedChannel;
                    }
                    Coalesce::Auth(next) => {
                        let _ = ws_tx.close().await;
                        return GatewayExit::AuthChanged(next);
                    }
                    Coalesce::Presence => dirty = true,
                }
            },
            frame = ws_rx.next() => match frame {
                Some(Ok(Message::Text(txt))) => {
                    let Ok(v) = serde_json::from_str::<Value>(&txt) else { continue };
                    if let Some(s) = v["s"].as_u64() {
                        seq = Some(s);
                    }
                    match v["op"].as_u64() {
                        Some(0) if v["t"] == "READY" => {
                            let name = v["d"]["user"]["global_name"]
                                .as_str()
                                .filter(|s| !s.is_empty())
                                .or_else(|| v["d"]["user"]["username"].as_str())
                                .unwrap_or(account_name)
                                .to_owned();
                            if let Some(st) = v["d"]["user_settings"]["status"]
                                .as_str()
                                .or_else(|| v["d"]["sessions"][0]["status"].as_str())
                                && matches!(st, "online" | "idle" | "dnd" | "invisible")
                            {
                                user_status = st.to_owned();
                            }
                            ready = true;
                            log::info!("discord gateway: connected as {name}");
                            set_state(state, wake, ConnectionState::GatewayConnected(name));
                        }
                        Some(1) => {
                            let hb = json!({ "op": 1, "d": seq });
                            if ws_tx.send(Message::text(hb.to_string())).await.is_err() {
                                return GatewayExit::Disconnected;
                            }
                        }
                        Some(7) | Some(9) => return GatewayExit::Disconnected,
                        _ => {}
                    }
                }
                Some(Ok(Message::Close(frame))) => {
                    let code = frame.map(|f| u16::from(f.code));
                    log::warn!("discord gateway closed: {code:?}");
                    if code == Some(4004) {
                        return GatewayExit::AuthFailed;
                    }
                    return GatewayExit::Disconnected;
                }
                Some(Err(e)) => {
                    log::warn!("discord gateway: {e}");
                    return GatewayExit::Disconnected;
                }
                None => return GatewayExit::Disconnected,
                _ => {}
            }
        }
    }
}

async fn resolve_external_asset(http: &reqwest::Client, app_id: &str, token: &str, url: &str) -> Option<String> {
    if url.len() > 256 {
        return None;
    }
    let endpoint = format!("https://discord.com/api/v9/applications/{app_id}/external-assets");
    let resp = http
        .post(&endpoint)
        .header("Authorization", token)
        .json(&json!({ "urls": [url] }))
        .timeout(Duration::from_secs(5))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let arr: Value = resp.json().await.ok()?;
    let path = arr.as_array()?.first()?["external_asset_path"].as_str()?;
    Some(if path.starts_with("mp:") { path.to_owned() } else { format!("mp:{path}") })
}

fn gateway_presence_payload(app_id: &str, p: &Presence, large_image: Option<&str>, status: &str) -> Value {
    let (btn_label, track_url) = track_link(&p.video_id);
    let mut timestamps = json!({ "start": p.start_ms });
    if let Some(end) = p.end_ms {
        timestamps["end"] = json!(end);
    }
    let mut assets = serde_json::Map::new();
    if let Some(img) = large_image {
        assets.insert("large_image".into(), json!(img));
    }
    if let Some(album) = &p.album {
        assets.insert("large_text".into(), json!(field(album)));
    }
    let mut activity = json!({
        "name": APP_NAME,
        "type": 2,
        "application_id": app_id,
        "status_display_type": 2,
        "details": field(&p.title),
        "details_url": track_url,
        "state": field(&p.artist),
        "timestamps": timestamps,
        "buttons": [btn_label],
        "metadata": { "button_urls": [track_url] },
    });
    if !assets.is_empty() {
        activity["assets"] = Value::Object(assets);
    }
    json!({
        "op": 3,
        "d": {
            "since": 0,
            "activities": [activity],
            "status": status,
            "afk": false,
        }
    })
}

#[cfg(not(target_os = "android"))]
enum IpcExit {
    ClosedChannel,
    AuthChanged(Option<(String, String)>),
}

#[cfg(not(target_os = "android"))]
async fn run_local_ipc(
    id: &str,
    want: &mut Option<Presence>,
    rx: &mut mpsc::UnboundedReceiver<Cmd>,
    state: &Mutex<ConnectionState>,
    wake: &Arc<dyn Fn() + Send + Sync>,
) -> IpcExit {
    let mut client: Option<DiscordIpcClient> = None;
    let mut dirty = want.is_some();
    let mut next_try = tokio::time::Instant::now();
    set_state(state, wake, ConnectionState::LocalWaiting);

    loop {
        if !dirty {
            match rx.recv().await {
                None => {
                    if let Some(mut c) = client {
                        let _ = c.close();
                    }
                    return IpcExit::ClosedChannel;
                }
                Some(first) => match coalesce(want, rx, first).await {
                    Coalesce::Closed => {
                        if let Some(mut c) = client {
                            let _ = c.close();
                        }
                        return IpcExit::ClosedChannel;
                    }
                    Coalesce::Auth(next) => {
                        if let Some(mut c) = client {
                            let _ = c.close();
                        }
                        return IpcExit::AuthChanged(next);
                    }
                    Coalesce::Presence => dirty = true,
                },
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
                        None => return IpcExit::ClosedChannel,
                        Some(Cmd::Auth(next)) => return IpcExit::AuthChanged(next),
                        Some(Cmd::Presence(p)) => {
                            *want = p;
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
        let res = match want {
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
    fn clean_token_strips_quotes_and_whitespace() {
        assert_eq!(clean_token("  \"abc.def.ghi\" \n"), "abc.def.ghi");
        assert_eq!(clean_token("abc.def.ghi"), "abc.def.ghi");
        assert_eq!(clean_token("  \"\" "), "");
    }

    #[test]
    fn parse_auth_round_trip() {
        assert_eq!(parse_auth(b"Elang\n\"tok123\""), Some(("Elang".into(), "tok123".into())));
        assert_eq!(parse_auth(b"\ntok123"), None);
        assert_eq!(parse_auth(b"Elang\n"), None);
        assert_eq!(parse_auth(b"no-newline"), None);
    }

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
