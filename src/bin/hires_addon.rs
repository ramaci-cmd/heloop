//! Standalone Hi-Res Addon Gateway for notMusic (Confih-style architecture).
//!
//! Endpoints:
//!   - `GET /`                   Live Health & Stats Dashboard (zero 3rd-party scripts)
//!   - `GET /about`              Gateway overview & privacy shield details
//!   - `GET /plays`              Live Plays Feed & Lossless Ledger UI
//!   - `GET /api/public-stats`   Real-time provider latency, node counts, quality share, incidents
//!   - `GET /api/plays`          Minute-rounded anonymous live plays feed & top tracks
//!   - `GET /art/{hash}`         SSRF-safe bounded artwork caching proxy
//!   - `GET /manifest.json`      Addon capability manifest
//!   - `GET /search`             Multi-source search with ISRC/fuzzy metadata
//!   - `GET /stream/{trackId}`   Zero-transcoding signed CDN URL resolver
//!
//! Environment variables:
//!   - `HIRES_ADDON_ADDR`        Bind address (default `127.0.0.1:8788`)
//!   - `QOBUZ_APP_ID`, `QOBUZ_APP_SECRET`, `QOBUZ_USER_TOKEN` (or `QOBUZ_USER_TOKENS` comma-separated)
//!   - `TIDAL_TOKEN` (or `TIDAL_TOKENS` comma-separated), `TIDAL_COUNTRY` (default `US`)
//!   - `HIRES_UPSTREAM_ADDONS`   Comma-separated compatible addon base URLs

#[cfg(target_os = "android")]
fn main() {
    eprintln!("hires-addon is a desktop/server binary");
}

#[cfg(not(target_os = "android"))]
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let addr = std::env::var("HIRES_ADDON_ADDR").unwrap_or_else(|_| "127.0.0.1:8788".into());
    let state = std::sync::Arc::new(server::State::from_env());
    println!("notMusic Hi-Res Gateway listening on http://{addr}");
    println!(
        "Pools: qobuz_nodes={}, tidal_nodes={}, upstream_addons={}",
        state.qobuz.as_ref().map_or(0, |q| q.tokens.len()),
        state.tidal.as_ref().map_or(0, |t| t.tokens.len()),
        state.upstreams.len()
    );
    server::spawn_health_daemon(state.clone());
    server::serve(&addr, state).await
}

#[cfg(not(target_os = "android"))]
mod server {
    use std::collections::{HashMap, HashSet, VecDeque};
    use std::net::SocketAddr;
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    use base64::Engine;
    use md5::{Digest as _, Md5};
    use serde_json::{json, Value};
    use sha2::Sha256;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::{TcpListener, TcpStream};

    const UA: &str = concat!("notMusic/v", env!("CARGO_PKG_VERSION"));
    const MAX_PLAY_EVENTS: usize = 100;
    const MAX_INCIDENTS: usize = 30;
    const MAX_ART_ITEMS: usize = 256;

    pub struct State {
        pub http: reqwest::Client,
        pub qobuz: Option<QobuzPool>,
        pub tidal: Option<TidalPool>,
        pub upstreams: Vec<String>,
        pub health: Mutex<HealthStats>,
        pub ledger: Mutex<Ledger>,
        pub privacy: PrivacyShield,
        pub art: Mutex<ArtCache>,
        pub started_at: u64,
    }

    pub struct QobuzPool {
        pub app_id: String,
        pub app_secret: String,
        pub tokens: Vec<String>,
        pub cursor: AtomicUsize,
    }

    impl QobuzPool {
        fn next_token(&self) -> Option<&str> {
            if self.tokens.is_empty() {
                return None;
            }
            let idx = self.cursor.fetch_add(1, Ordering::Relaxed) % self.tokens.len();
            Some(&self.tokens[idx])
        }
    }

    pub struct TidalPool {
        pub tokens: Vec<String>,
        pub country: String,
        pub cursor: AtomicUsize,
    }

    impl TidalPool {
        fn next_token(&self) -> Option<&str> {
            if self.tokens.is_empty() {
                return None;
            }
            let idx = self.cursor.fetch_add(1, Ordering::Relaxed) % self.tokens.len();
            Some(&self.tokens[idx])
        }
    }

    #[derive(Default)]
    pub struct HealthStats {
        pub qobuz_latency_ms: Option<u64>,
        pub qobuz_ok: bool,
        pub tidal_latency_ms: Option<u64>,
        pub tidal_ok: bool,
        pub last_probe_ts: u64,
        pub incidents: VecDeque<Value>,
    }

    impl HealthStats {
        fn record_incident(&mut self, provider: &str, reason: &str) {
            if self.incidents.len() >= MAX_INCIDENTS {
                self.incidents.pop_front();
            }
            self.incidents.push_back(json!({
                "ts": round_minute(unix_now()),
                "provider": provider,
                "reason": reason,
            }));
        }
    }

    /// In-memory salted hash & minute-rounded timestamp shield (wiped on restart).
    pub struct PrivacyShield {
        salt: String,
        unique_listeners: Mutex<HashSet<String>>,
        total_requests: AtomicU64,
    }

    impl PrivacyShield {
        pub fn new(salt: String) -> Self {
            Self {
                salt,
                unique_listeners: Mutex::new(HashSet::new()),
                total_requests: AtomicU64::new(0),
            }
        }

        pub fn listener_hash(&self, ip: &str, ua: &str) -> String {
            let mut h = Sha256::new();
            h.update(ip.as_bytes());
            h.update(b"|");
            h.update(ua.as_bytes());
            h.update(b"|");
            h.update(self.salt.as_bytes());
            let digest = h.finalize();
            digest.iter().take(12).map(|b| format!("{b:02x}")).collect()
        }

        pub fn record_request(&self, ip: &str, ua: &str) -> String {
            self.total_requests.fetch_add(1, Ordering::Relaxed);
            let hash = self.listener_hash(ip, ua);
            let mut set = self.unique_listeners.lock().unwrap();
            if set.len() > 10_000 {
                set.clear();
            }
            set.insert(hash.clone());
            hash
        }
    }

    pub fn round_minute(ts: u64) -> u64 {
        ts - (ts % 60)
    }

    fn unix_now() -> u64 {
        SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
    }

    #[derive(Default)]
    pub struct Ledger {
        pub recent: VecDeque<Value>,
        pub track_counts: HashMap<String, (u64, HashSet<String>)>,
        pub quality_counts: HashMap<String, u64>,
        pub hourly: HashMap<u64, u64>,
    }

    impl Ledger {
        pub fn record_play(&mut self, track_id: &str, quality: &str, codec: &str, listener_hash: &str, provider: &str) {
            let now = unix_now();
            let rounded = round_minute(now);
            let hour_bucket = now - (now % 3600);
            *self.hourly.entry(hour_bucket).or_insert(0) += 1;
            if self.hourly.len() > 48 {
                if let Some(&oldest) = self.hourly.keys().min() {
                    self.hourly.remove(&oldest);
                }
            }
            let tier = classify_quality(quality, codec);
            *self.quality_counts.entry(tier.to_owned()).or_insert(0) += 1;
            let entry = self.track_counts.entry(track_id.to_owned()).or_default();
            entry.0 += 1;
            entry.1.insert(listener_hash.to_owned());

            if self.recent.len() >= MAX_PLAY_EVENTS {
                self.recent.pop_front();
            }
            self.recent.push_back(json!({
                "ts": rounded,
                "trackId": track_id,
                "provider": provider,
                "quality": tier,
                "codec": codec,
                "plays": entry.0,
                "listeners": entry.1.len(),
            }));
        }
    }

    pub fn classify_quality(quality: &str, codec: &str) -> &'static str {
        let q = quality.to_ascii_uppercase();
        let c = codec.to_ascii_uppercase();
        if q.contains("ATMOS") || c.contains("EAC3") {
            "Atmos"
        } else if q.contains("HI_RES") || q.contains("HIRES") {
            "Hi-Res"
        } else if q.contains("LOSSLESS") || c == "FLAC" || c == "ALAC" {
            "Lossless"
        } else {
            "High"
        }
    }

    #[derive(Default)]
    pub struct ArtCache {
        urls: HashMap<String, String>,
        bytes: HashMap<String, (String, Vec<u8>)>,
        order: VecDeque<String>,
    }

    impl ArtCache {
        pub fn register(&mut self, url: &str) -> String {
            let mut h = Sha256::new();
            h.update(url.as_bytes());
            let key: String = h.finalize().iter().take(16).map(|b| format!("{b:02x}")).collect();
            if !self.urls.contains_key(&key) {
                if self.order.len() >= MAX_ART_ITEMS {
                    if let Some(old) = self.order.pop_front() {
                        self.urls.remove(&old);
                        self.bytes.remove(&old);
                    }
                }
                self.urls.insert(key.clone(), url.to_owned());
                self.order.push_back(key.clone());
            }
            key
        }
    }

    impl State {
        pub fn from_env() -> Self {
            let env = |k: &str| std::env::var(k).ok().map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
            let split_list = |s: String| -> Vec<String> {
                s.split(',').map(|x| x.trim().to_owned()).filter(|x| !x.is_empty()).collect()
            };
            let qobuz_tokens = env("QOBUZ_USER_TOKENS")
                .map(split_list)
                .or_else(|| env("QOBUZ_USER_TOKEN").map(|t| vec![t]))
                .unwrap_or_default();
            let qobuz = match (env("QOBUZ_APP_ID"), env("QOBUZ_APP_SECRET")) {
                (Some(app_id), Some(app_secret)) if !qobuz_tokens.is_empty() => Some(QobuzPool {
                    app_id,
                    app_secret,
                    tokens: qobuz_tokens,
                    cursor: AtomicUsize::new(0),
                }),
                _ => None,
            };
            let tidal_tokens = env("TIDAL_TOKENS")
                .map(split_list)
                .or_else(|| env("TIDAL_TOKEN").map(|t| vec![t]))
                .unwrap_or_default();
            let tidal = (!tidal_tokens.is_empty()).then(|| TidalPool {
                tokens: tidal_tokens,
                country: env("TIDAL_COUNTRY").unwrap_or_else(|| "US".into()),
                cursor: AtomicUsize::new(0),
            });
            let upstreams = env("HIRES_UPSTREAM_ADDONS")
                .map(|v| v.split(',').map(|s| s.trim().trim_end_matches('/').to_owned()).filter(|s| !s.is_empty()).collect())
                .unwrap_or_default();
            let http = reqwest::Client::builder().timeout(Duration::from_secs(10)).build().expect("http client");
            let salt = format!("{}-{}", unix_now(), std::process::id());
            Self {
                http,
                qobuz,
                tidal,
                upstreams,
                health: Mutex::new(HealthStats::default()),
                ledger: Mutex::new(Ledger::default()),
                privacy: PrivacyShield::new(salt),
                art: Mutex::new(ArtCache::default()),
                started_at: unix_now(),
            }
        }
    }

    pub fn spawn_health_daemon(state: Arc<State>) {
        tokio::spawn(async move {
            loop {
                if let Some(q) = &state.qobuz {
                    let t0 = Instant::now();
                    let ok = state
                        .http
                        .get("https://www.qobuz.com/api.json/0.2/track/search")
                        .query(&[("query", "test"), ("limit", "1"), ("app_id", q.app_id.as_str())])
                        .send()
                        .await
                        .is_ok_and(|r| r.status().is_success());
                    let ms = t0.elapsed().as_millis() as u64;
                    let mut h = state.health.lock().unwrap();
                    h.qobuz_latency_ms = Some(ms);
                    h.qobuz_ok = ok;
                    h.last_probe_ts = unix_now();
                }
                if let Some(t) = &state.tidal
                    && let Some(tok) = t.tokens.first()
                {
                    let t0 = Instant::now();
                    let ok = state
                        .http
                        .get("https://api.tidal.com/v1/search/tracks")
                        .query(&[("query", "test"), ("limit", "1"), ("countryCode", t.country.as_str())])
                        .bearer_auth(tok)
                        .send()
                        .await
                        .is_ok_and(|r| r.status().is_success());
                    let ms = t0.elapsed().as_millis() as u64;
                    let mut h = state.health.lock().unwrap();
                    h.tidal_latency_ms = Some(ms);
                    h.tidal_ok = ok;
                    h.last_probe_ts = unix_now();
                }
                tokio::time::sleep(Duration::from_secs(30)).await;
            }
        });
    }

    pub async fn serve(addr: &str, state: Arc<State>) -> anyhow::Result<()> {
        let listener = TcpListener::bind(addr).await?;
        loop {
            let (stream, peer) = listener.accept().await?;
            let state = state.clone();
            tokio::spawn(async move {
                let _ = handle_conn(stream, peer, state).await;
            });
        }
    }

    async fn handle_conn(mut stream: TcpStream, peer: SocketAddr, state: Arc<State>) -> anyhow::Result<()> {
        let (reader, mut writer) = stream.split();
        let mut lines = BufReader::new(reader).lines();
        let Some(request_line) = lines.next_line().await? else {
            return Ok(());
        };
        let mut ua = String::new();
        while let Some(line) = lines.next_line().await? {
            if line.is_empty() {
                break;
            }
            if let Some((k, v)) = line.split_once(':')
                && k.eq_ignore_ascii_case("user-agent")
            {
                ua = v.trim().to_owned();
            }
        }
        let mut parts = request_line.split_whitespace();
        let method = parts.next().unwrap_or("");
        let target = parts.next().unwrap_or("/");
        if method != "GET" {
            return write_response(&mut writer, 405, "application/json", &serde_json::to_vec(&json!({ "error": "METHOD_NOT_ALLOWED" }))?).await;
        }
        let listener_hash = state.privacy.record_request(&peer.ip().to_string(), &ua);
        let parsed = url::Url::parse(&format!("http://localhost{target}"))?;
        let path = parsed.path();
        let query: HashMap<String, String> = parsed.query_pairs().into_owned().collect();

        match path {
            "/" | "/about" => {
                let html = render_dashboard(&state, path == "/about");
                write_response(&mut writer, 200, "text/html; charset=utf-8", html.as_bytes()).await
            }
            "/plays" => {
                let html = render_plays(&state);
                write_response(&mut writer, 200, "text/html; charset=utf-8", html.as_bytes()).await
            }
            "/api/public-stats" => {
                let body = serde_json::to_vec(&public_stats_json(&state))?;
                write_response(&mut writer, 200, "application/json", &body).await
            }
            "/api/plays" => {
                let body = serde_json::to_vec(&plays_json(&state))?;
                write_response(&mut writer, 200, "application/json", &body).await
            }
            "/manifest.json" => {
                let body = serde_json::to_vec(&manifest_json())?;
                write_response(&mut writer, 200, "application/json", &body).await
            }
            "/search" => {
                let q = query.get("q").map(String::as_str).unwrap_or("").trim();
                if q.is_empty() {
                    let body = serde_json::to_vec(&json!({ "error": "MISSING_QUERY", "tracks": [] }))?;
                    return write_response(&mut writer, 400, "application/json", &body).await;
                }
                let atmos = query.get("atmos").is_some_and(|v| v.eq_ignore_ascii_case("auto"));
                let isrc = query.get("isrc").map(String::as_str);
                let tracks = search_failover(&state, q, isrc, atmos).await;
                let body = serde_json::to_vec(&json!({ "tracks": tracks }))?;
                write_response(&mut writer, 200, "application/json", &body).await
            }
            _ if path.starts_with("/stream/") => {
                let track_id = path.strip_prefix("/stream/").unwrap_or("");
                let quality = query.get("quality").map(String::as_str).unwrap_or("lossless");
                let atmos = query.get("atmos").is_some_and(|v| v.eq_ignore_ascii_case("auto"));
                match resolve_stream(&state, track_id, quality, atmos).await {
                    Ok(Some((provider, v))) => {
                        let q = v.get("quality").and_then(Value::as_str).unwrap_or(quality);
                        let c = v.get("codec").and_then(Value::as_str).unwrap_or("FLAC");
                        state.ledger.lock().unwrap().record_play(track_id, q, c, &listener_hash, provider);
                        let body = serde_json::to_vec(&v)?;
                        write_response(&mut writer, 200, "application/json", &body).await
                    }
                    Ok(None) => {
                        let body = serde_json::to_vec(&json!({ "error": "NOT_FOUND" }))?;
                        write_response(&mut writer, 404, "application/json", &body).await
                    }
                    Err(e) => {
                        let body = serde_json::to_vec(&json!({ "error": e.to_string() }))?;
                        write_response(&mut writer, 502, "application/json", &body).await
                    }
                }
            }
            _ if path.starts_with("/art/") => {
                let hash = path.strip_prefix("/art/").unwrap_or("");
                match fetch_cached_art(&state, hash).await {
                    Some((ctype, bytes)) => write_response(&mut writer, 200, &ctype, &bytes).await,
                    None => write_response(&mut writer, 404, "application/json", br#"{"error":"NOT_FOUND"}"#).await,
                }
            }
            _ => write_response(&mut writer, 404, "application/json", br#"{"error":"NOT_FOUND"}"#).await,
        }
    }

    async fn write_response<W: AsyncWriteExt + Unpin>(w: &mut W, status: u16, content_type: &str, body: &[u8]) -> anyhow::Result<()> {
        let reason = match status {
            200 => "OK",
            400 => "Bad Request",
            404 => "Not Found",
            405 => "Method Not Allowed",
            _ => "Bad Gateway",
        };
        let header = format!(
            "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        w.write_all(header.as_bytes()).await?;
        w.write_all(body).await?;
        w.flush().await?;
        Ok(())
    }

    pub fn manifest_json() -> Value {
        json!({
            "id": "dev.notmusic.hires-gateway",
            "name": "notMusic Hi-Res Gateway",
            "version": env!("CARGO_PKG_VERSION"),
            "resources": ["search", "stream"],
            "settings": [
                { "key": "quality", "options": ["lossless", "high", "low"] },
                { "key": "atmos", "options": ["stereo", "auto"] }
            ]
        })
    }

    fn public_stats_json(state: &State) -> Value {
        let h = state.health.lock().unwrap();
        let l = state.ledger.lock().unwrap();
        let listeners = state.privacy.unique_listeners.lock().unwrap().len();
        json!({
            "uptime_secs": unix_now().saturating_sub(state.started_at),
            "requests": state.privacy.total_requests.load(Ordering::Relaxed),
            "unique_listeners": listeners,
            "providers": {
                "qobuz": { "nodes": state.qobuz.as_ref().map_or(0, |q| q.tokens.len()), "ok": h.qobuz_ok, "latency_ms": h.qobuz_latency_ms },
                "tidal": { "nodes": state.tidal.as_ref().map_or(0, |t| t.tokens.len()), "ok": h.tidal_ok, "latency_ms": h.tidal_latency_ms },
                "upstreams": state.upstreams.len(),
            },
            "quality_distribution": l.quality_counts,
            "hourly_timeline": l.hourly,
            "incidents": h.incidents,
        })
    }

    fn plays_json(state: &State) -> Value {
        let l = state.ledger.lock().unwrap();
        let recent: Vec<&Value> = l.recent.iter().rev().collect();
        json!({ "plays": recent })
    }

    fn render_dashboard(state: &State, about: bool) -> String {
        let stats = serde_json::to_string_pretty(&public_stats_json(state)).unwrap_or_default();
        let title = if about { "About — notMusic Hi-Res Gateway" } else { "notMusic Hi-Res Gateway" };
        format!(
            "<!doctype html><html><head><meta charset=\"utf-8\"><title>{title}</title>\
            <style>body{{font-family:system-ui,sans-serif;background:#111;color:#eee;max-width:780px;margin:40px auto;padding:0 16px}}\
            pre{{background:#1c1c1e;padding:16px;border-radius:8px;overflow:auto}}a{{color:#ff4d79}}</style></head>\
            <body><h1>{title}</h1><p>Direct zero-transcoding pass-through gateway. No third-party scripts, in-memory salted hashes, minute-rounded timestamps.</p>\
            <p><a href=\"/\">Health</a> · <a href=\"/plays\">Live Plays</a> · <a href=\"/about\">About</a> · <a href=\"/api/public-stats\">JSON Stats</a></p>\
            <pre>{stats}</pre></body></html>"
        )
    }

    fn render_plays(state: &State) -> String {
        let plays = serde_json::to_string_pretty(&plays_json(state)).unwrap_or_default();
        format!(
            "<!doctype html><html><head><meta charset=\"utf-8\"><title>Live Plays — notMusic Gateway</title>\
            <style>body{{font-family:system-ui,sans-serif;background:#111;color:#eee;max-width:780px;margin:40px auto;padding:0 16px}}\
            pre{{background:#1c1c1e;padding:16px;border-radius:8px;overflow:auto}}a{{color:#ff4d79}}</style></head>\
            <body><h1>Live Plays Feed (Minute-Rounded)</h1><p><a href=\"/\">Health</a> · <a href=\"/api/plays\">JSON</a></p>\
            <pre>{plays}</pre></body></html>"
        )
    }

    async fn fetch_cached_art(state: &State, hash: &str) -> Option<(String, Vec<u8>)> {
        if let Some(hit) = state.art.lock().unwrap().bytes.get(hash).cloned() {
            return Some(hit);
        }
        let url = state.art.lock().unwrap().urls.get(hash)?.clone();
        let resp = state.http.get(&url).send().await.ok()?.error_for_status().ok()?;
        let ctype = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("image/jpeg")
            .to_owned();
        let bytes = resp.bytes().await.ok()?.to_vec();
        state.art.lock().unwrap().bytes.insert(hash.to_owned(), (ctype.clone(), bytes.clone()));
        Some((ctype, bytes))
    }

    async fn search_failover(state: &State, q: &str, isrc: Option<&str>, atmos: bool) -> Vec<Value> {
        if let Some(cfg) = &state.qobuz {
            match qobuz_search(&state.http, cfg, q, isrc, &state.art).await {
                Ok(tracks) if !tracks.is_empty() => return tracks,
                Ok(_) => state.health.lock().unwrap().record_incident("qobuz", "Not in Qobuz catalogue"),
                Err(e) => state.health.lock().unwrap().record_incident("qobuz", &e.to_string()),
            }
        }
        if let Some(cfg) = &state.tidal {
            match tidal_search(&state.http, cfg, q, isrc, atmos, &state.art).await {
                Ok(tracks) if !tracks.is_empty() => return tracks,
                Ok(_) => state.health.lock().unwrap().record_incident("tidal", "Not in Tidal catalogue"),
                Err(e) => state.health.lock().unwrap().record_incident("tidal", &e.to_string()),
            }
        }
        for (idx, base) in state.upstreams.iter().enumerate() {
            if let Ok(tracks) = upstream_search(&state.http, base, idx, q, atmos).await
                && !tracks.is_empty()
            {
                return tracks;
            }
        }
        Vec::new()
    }

    async fn resolve_stream(state: &State, id: &str, quality: &str, atmos: bool) -> anyhow::Result<Option<(&'static str, Value)>> {
        if let Some(raw_id) = id.strip_prefix("qobuz:") {
            let Some(cfg) = &state.qobuz else { return Ok(None) };
            return Ok(qobuz_stream(&state.http, cfg, raw_id, quality).await?.map(|v| ("qobuz", v)));
        }
        if let Some(raw_id) = id.strip_prefix("tidal:") {
            let Some(cfg) = &state.tidal else { return Ok(None) };
            return Ok(tidal_stream(&state.http, cfg, raw_id, quality, atmos).await?.map(|v| ("tidal", v)));
        }
        if let Some(rest) = id.strip_prefix("addon:")
            && let Some((idx_s, raw_id)) = rest.split_once(':')
            && let Ok(idx) = idx_s.parse::<usize>()
            && let Some(base) = state.upstreams.get(idx)
        {
            return Ok(upstream_stream(&state.http, base, raw_id, quality, atmos).await?.map(|v| ("upstream", v)));
        }
        Ok(None)
    }

    pub fn qobuz_sign(track_id: &str, format_id: u32, ts: u64, secret: &str) -> String {
        let payload = format!("trackgetFileUrlformat_id{format_id}intentstreamtrack_id{track_id}{ts}{secret}");
        format!("{:x}", Md5::digest(payload.as_bytes()))
    }

    async fn qobuz_search(
        http: &reqwest::Client,
        cfg: &QobuzPool,
        q: &str,
        isrc: Option<&str>,
        art: &Mutex<ArtCache>,
    ) -> anyhow::Result<Vec<Value>> {
        let url = reqwest::Url::parse_with_params(
            "https://www.qobuz.com/api.json/0.2/track/search",
            &[("query", q), ("limit", "15"), ("app_id", &cfg.app_id)],
        )?;
        let v: Value = http.get(url).send().await?.error_for_status()?.json().await?;
        let items = v.pointer("/tracks/items").and_then(Value::as_array).cloned().unwrap_or_default();
        let mut out: Vec<Value> = items
            .into_iter()
            .filter_map(|t| {
                let id = t.get("id")?.as_u64()?;
                let title = t.get("title")?.as_str()?;
                let artist = t.pointer("/performer/name").and_then(Value::as_str).unwrap_or("");
                let duration = t.get("duration").and_then(Value::as_u64);
                let hires = t.get("hires_streamable").and_then(Value::as_bool).unwrap_or(false);
                let track_isrc = t.get("isrc").and_then(Value::as_str).unwrap_or("");
                let cover = t.pointer("/album/image/large").and_then(Value::as_str).map(|u| {
                    let h = art.lock().unwrap().register(u);
                    format!("/art/{h}")
                });
                Some(json!({
                    "id": format!("qobuz:{id}"),
                    "title": title,
                    "artist": artist,
                    "duration": duration,
                    "isrc": track_isrc,
                    "art": cover,
                    "quality": if hires { "HI_RES_LOSSLESS" } else { "LOSSLESS" },
                    "format": "FLAC"
                }))
            })
            .collect();
        if let Some(want_isrc) = isrc.filter(|s| !s.is_empty()) {
            out.sort_by_key(|t| u8::from(t.get("isrc").and_then(Value::as_str) != Some(want_isrc)));
        }
        Ok(out)
    }

    async fn qobuz_stream(http: &reqwest::Client, cfg: &QobuzPool, track_id: &str, quality: &str) -> anyhow::Result<Option<Value>> {
        let fmt_id = if quality.eq_ignore_ascii_case("low") { 5 } else { 27 };
        let tries = cfg.tokens.len().max(1);
        for _ in 0..tries {
            let Some(token) = cfg.next_token() else { break };
            let ts = unix_now();
            let sig = qobuz_sign(track_id, fmt_id, ts, &cfg.app_secret);
            let url = reqwest::Url::parse_with_params(
                "https://www.qobuz.com/api.json/0.2/track/getFileUrl",
                &[
                    ("app_id", cfg.app_id.as_str()),
                    ("user_auth_token", token),
                    ("track_id", track_id),
                    ("format_id", &fmt_id.to_string()),
                    ("intent", "stream"),
                    ("request_ts", &ts.to_string()),
                    ("request_sig", &sig),
                ],
            )?;
            let resp = http.get(url).send().await?;
            if resp.status().as_u16() == 401 || resp.status().as_u16() == 429 {
                continue;
            }
            let v: Value = resp.error_for_status()?.json().await?;
            if let Some(stream_url) = v.get("url").and_then(Value::as_str) {
                return Ok(Some(json!({
                    "url": stream_url,
                    "codec": "FLAC",
                    "quality": if fmt_id == 27 { "HI_RES_LOSSLESS" } else { "LOSSLESS" },
                    "sampleRate": v.get("sampling_rate").and_then(Value::as_f64).map(|r| (r * 1000.0) as u32),
                    "bitDepth": v.get("bit_depth").and_then(Value::as_u64),
                })));
            }
        }
        Ok(None)
    }

    async fn tidal_search(
        http: &reqwest::Client,
        cfg: &TidalPool,
        q: &str,
        isrc: Option<&str>,
        atmos: bool,
        art: &Mutex<ArtCache>,
    ) -> anyhow::Result<Vec<Value>> {
        let Some(token) = cfg.next_token() else { return Ok(Vec::new()) };
        let url = reqwest::Url::parse_with_params(
            "https://api.tidal.com/v1/search/tracks",
            &[("query", q), ("limit", "15"), ("countryCode", &cfg.country)],
        )?;
        let v: Value = http.get(url).bearer_auth(token).send().await?.error_for_status()?.json().await?;
        let items = v.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
        let mut out: Vec<Value> = items
            .into_iter()
            .filter_map(|t| {
                let id = t.get("id")?.as_u64()?;
                let title = t.get("title")?.as_str()?;
                let artist = t.pointer("/artist/name").and_then(Value::as_str).unwrap_or("");
                let duration = t.get("duration").and_then(Value::as_u64);
                let track_isrc = t.get("isrc").and_then(Value::as_str).unwrap_or("");
                let cover = t.pointer("/album/cover").and_then(Value::as_str).map(|c| {
                    let u = format!("https://resources.tidal.com/images/{}/640x640.jpg", c.replace('-', "/"));
                    let h = art.lock().unwrap().register(&u);
                    format!("/art/{h}")
                });
                let tags = t.pointer("/mediaMetadata/tags").and_then(Value::as_array);
                let is_atmos = atmos && tags.is_some_and(|a| a.iter().any(|x| x.as_str() == Some("DOLBY_ATMOS")));
                let is_hires = tags.is_some_and(|a| a.iter().any(|x| x.as_str() == Some("HIRES_LOSSLESS")));
                Some(json!({
                    "id": format!("tidal:{id}"),
                    "title": title,
                    "artist": artist,
                    "duration": duration,
                    "isrc": track_isrc,
                    "art": cover,
                    "quality": if is_atmos { "DOLBY_ATMOS" } else if is_hires { "HI_RES_LOSSLESS" } else { "LOSSLESS" },
                    "format": if is_atmos { "EAC3" } else { "FLAC" },
                    "atmos": is_atmos,
                }))
            })
            .collect();
        if let Some(want_isrc) = isrc.filter(|s| !s.is_empty()) {
            out.sort_by_key(|t| u8::from(t.get("isrc").and_then(Value::as_str) != Some(want_isrc)));
        }
        Ok(out)
    }

    async fn tidal_stream(http: &reqwest::Client, cfg: &TidalPool, track_id: &str, _quality: &str, atmos: bool) -> anyhow::Result<Option<Value>> {
        let audio_quality = if atmos { "DOLBY_ATMOS" } else { "HI_RES_LOSSLESS" };
        let tries = cfg.tokens.len().max(1);
        for _ in 0..tries {
            let Some(token) = cfg.next_token() else { break };
            let url = format!(
                "https://api.tidal.com/v1/tracks/{track_id}/playbackinfopostpaywall?countryCode={}&audioquality={audio_quality}&playbackmode=STREAM&assetpresentation=FULL",
                cfg.country
            );
            let resp = http.get(url).bearer_auth(token).send().await?;
            if resp.status().as_u16() == 401 || resp.status().as_u16() == 429 {
                continue;
            }
            let v: Value = resp.error_for_status()?.json().await?;
            if let Some(manifest_b64) = v.get("manifest").and_then(Value::as_str) {
                let raw = base64::engine::general_purpose::STANDARD.decode(manifest_b64)?;
                let m: Value = serde_json::from_slice(&raw)?;
                if let Some(stream_url) = m.pointer("/urls/0").and_then(Value::as_str) {
                    return Ok(Some(json!({
                        "url": stream_url,
                        "codec": m.get("codecs").and_then(Value::as_str).unwrap_or("FLAC"),
                        "quality": audio_quality,
                        "sampleRate": v.get("sampleRate").and_then(Value::as_u64),
                        "bitDepth": v.get("bitDepth").and_then(Value::as_u64),
                    })));
                }
            }
        }
        Ok(None)
    }

    async fn upstream_search(http: &reqwest::Client, base: &str, idx: usize, q: &str, atmos: bool) -> anyhow::Result<Vec<Value>> {
        let mut params = vec![("q", q), ("quality", "LOSSLESS")];
        if atmos {
            params.push(("atmos", "auto"));
        }
        let url = reqwest::Url::parse_with_params(&format!("{base}/search"), &params)?;
        let v: Value = http.get(url).header(reqwest::header::USER_AGENT, UA).send().await?.error_for_status()?.json().await?;
        let tracks = v.get("tracks").and_then(Value::as_array).cloned().unwrap_or_default();
        Ok(tracks
            .into_iter()
            .filter_map(|mut t| {
                let id = t.get("id").and_then(|x| x.as_str().map(str::to_owned).or_else(|| x.as_u64().map(|n| n.to_string())))?;
                t["id"] = json!(format!("addon:{idx}:{id}"));
                Some(t)
            })
            .collect())
    }

    async fn upstream_stream(http: &reqwest::Client, base: &str, id: &str, quality: &str, atmos: bool) -> anyhow::Result<Option<Value>> {
        let mut params = vec![("quality", quality)];
        if atmos {
            params.push(("atmos", "auto"));
        }
        let url = reqwest::Url::parse_with_params(&format!("{base}/stream/{id}"), &params)?;
        let resp = http.get(url).header(reqwest::header::USER_AGENT, UA).send().await?;
        if resp.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        Ok(Some(resp.error_for_status()?.json().await?))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn manifest_matches_client_contract() {
            let m = manifest_json();
            assert_eq!(m["id"], "dev.notmusic.hires-gateway");
            assert_eq!(m["resources"], json!(["search", "stream"]));
        }

        #[test]
        fn qobuz_signature_is_deterministic_md5() {
            let sig = qobuz_sign("12345", 27, 1_700_000_000, "secret");
            assert_eq!(sig.len(), 32);
            assert_eq!(sig, qobuz_sign("12345", 27, 1_700_000_000, "secret"));
        }

        #[test]
        fn privacy_shield_rounds_timestamps_and_hashes_salted() {
            assert_eq!(round_minute(1_700_000_042), 1_700_000_040);
            let p1 = PrivacyShield::new("salt-a".into());
            let p2 = PrivacyShield::new("salt-b".into());
            assert_ne!(p1.listener_hash("1.2.3.4", "UA"), p2.listener_hash("1.2.3.4", "UA"));
            assert_eq!(p1.record_request("1.2.3.4", "UA"), p1.listener_hash("1.2.3.4", "UA"));
        }

        #[test]
        fn ledger_tracks_quality_and_unique_listeners() {
            let mut l = Ledger::default();
            l.record_play("qobuz:1", "HI_RES_LOSSLESS", "FLAC", "h1", "qobuz");
            l.record_play("qobuz:1", "HI_RES_LOSSLESS", "FLAC", "h1", "qobuz");
            l.record_play("qobuz:1", "LOSSLESS", "FLAC", "h2", "qobuz");
            assert_eq!(l.track_counts["qobuz:1"].0, 3);
            assert_eq!(l.track_counts["qobuz:1"].1.len(), 2);
            assert_eq!(l.quality_counts["Hi-Res"], 2);
            assert_eq!(l.quality_counts["Lossless"], 1);
        }
    }
}
