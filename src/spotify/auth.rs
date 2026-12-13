//! Spotify OAuth 2.0 Authorization Code with PKCE (RFC 7636).
//!
//! Provides secure client-side authentication for native desktop and Android apps
//! without embedding or requiring a Client Secret.

use std::time::{SystemTime, UNIX_EPOCH};
use anyhow::{Context, Result, anyhow, bail};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const DEFAULT_SPOTIFY_CLIENT_ID: &str = "0e8696d5a1fd46c9a35e406085aefce6";
pub const DEFAULT_REDIRECT_URI: &str = "heloop://callback";
pub const DESKTOP_REDIRECT_URI: &str = "http://127.0.0.1:8989/callback";
pub const WEB_PLAYER_REFRESH_PREFIX: &str = "sp_dc:";

pub const SCOPES: &[&str] = &[
    "user-read-private",
    "user-read-email",
    "user-read-playback-state",
    "user-modify-playback-state",
    "user-read-currently-playing",
    "user-read-recently-played",
    "user-library-read",
    "user-top-read",
    "user-library-modify",
    "playlist-read-private",
    "playlist-read-collaborative",
    "playlist-modify-public",
    "playlist-modify-private",
];

static AUTH_CALLBACK_CHANNEL: std::sync::OnceLock<(crossbeam_channel::Sender<(String, String, String)>, crossbeam_channel::Receiver<(String, String, String)>)> = std::sync::OnceLock::new();

pub fn auth_callback_sender() -> &'static crossbeam_channel::Sender<(String, String, String)> {
    &AUTH_CALLBACK_CHANNEL.get_or_init(crossbeam_channel::unbounded).0
}

pub fn auth_callback_receiver() -> &'static crossbeam_channel::Receiver<(String, String, String)> {
    &AUTH_CALLBACK_CHANNEL.get_or_init(crossbeam_channel::unbounded).1
}

pub fn on_auth_callback(code: String, state: String, error: String) {
    let _ = auth_callback_sender().send((code, state, error));
}

pub fn parse_callback_url(url: &str) -> Option<(String, String)> {
    let query_str = if let Some(idx) = url.find('?') {
        &url[idx + 1..]
    } else {
        url
    };

    let mut code = None;
    let mut state = None;

    for pair in query_str.split('&') {
        let mut parts = pair.splitn(2, '=');
        if let (Some(k), Some(v)) = (parts.next(), parts.next()) {
            if k == "code" {
                code = Some(v.to_string());
            } else if k == "state" {
                state = Some(v.to_string());
            }
        }
    }

    if let (Some(c), Some(s)) = (code, state) {
        Some((c, s))
    } else {
        None
    }
}

/// Spawns a background TCP listener on 127.0.0.1:<port> to capture the OAuth loopback redirect.
pub fn listen_loopback_callback(port: u16) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static ACTIVE: AtomicBool = AtomicBool::new(false);
    if ACTIVE.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        struct Guard;
        impl Drop for Guard {
            fn drop(&mut self) {
                ACTIVE.store(false, Ordering::SeqCst);
            }
        }
        let _guard = Guard;

        let listener = match std::net::TcpListener::bind(("127.0.0.1", port)) {
            Ok(l) => l,
            Err(e) => {
                log::warn!("Could not bind loopback OAuth listener on port {port}: {e}");
                return;
            }
        };
        for stream in listener.incoming().flatten() {
            use std::io::{Read, Write};
            let mut stream = stream;
            let mut buf = [0u8; 2048];
            let Ok(n) = stream.read(&mut buf) else { continue };
            let req_str = String::from_utf8_lossy(&buf[..n]);
            let target = req_str
                .lines()
                .next()
                .and_then(|l| l.split_whitespace().nth(1))
                .unwrap_or("");
            if !target.starts_with("/callback") {
                let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                continue;
            }
            if let Some((code, state)) = parse_callback_url(target) {
                on_auth_callback(code, state, String::new());
            } else if let Some(err) = parse_callback_error(target) {
                on_auth_callback(String::new(), String::new(), err);
            }
            let body = "<!DOCTYPE html><html><body style='font-family:sans-serif;background:#121212;color:#fff;text-align:center;padding:60px;'><h2>Signed in to heloop!</h2><p style='color:#a7a7a7;'>You can close this tab and return to the app.</p></body></html>";
            let response = format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
            let _ = stream.write_all(response.as_bytes());
            break;
        }
    });
}

fn parse_callback_error(url: &str) -> Option<String> {
    let query = url.split_once('?')?.1;
    query.split('&').find_map(|pair| {
        let (k, v) = pair.split_once('=')?;
        (k == "error").then(|| v.to_owned())
    })
}

pub fn generate_pkce_session(redirect_uri: String) -> PkceSession {
    PkceSession::new(redirect_uri)
}

#[derive(Clone, Serialize, Deserialize)]
pub struct AuthTokens {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_at: u64,
    #[serde(default)]
    pub token_type: String,
    #[serde(default)]
    pub scope: String,
}

impl std::fmt::Debug for AuthTokens {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AuthTokens")
            .field("access_token", &"[REDACTED]")
            .field("refresh_token", &"[REDACTED]")
            .field("expires_at", &self.expires_at)
            .field("scope", &self.scope)
            .finish()
    }
}

impl AuthTokens {
    pub fn has_scope(&self, scope: &str) -> bool {
        self.scope.split_ascii_whitespace().any(|granted| granted == scope)
    }

    /// True if token has expired or will expire within the next 60 seconds.
    pub fn is_expired(&self) -> bool {
        let now = now_secs();
        self.expires_at <= now.saturating_add(60)
    }
}

#[derive(Clone, Debug)]
pub struct PkceSession {
    pub code_verifier: String,
    pub code_challenge: String,
    pub state: String,
    pub redirect_uri: String,
}

impl PkceSession {
    pub fn new(redirect_uri: String) -> Self {
        let verifier = generate_random_string(64);
        let mut hasher = Sha256::new();
        hasher.update(verifier.as_bytes());
        let challenge = URL_SAFE_NO_PAD.encode(hasher.finalize());
        let state = generate_random_string(16);

        Self {
            code_verifier: verifier,
            code_challenge: challenge,
            state,
            redirect_uri,
        }
    }

    pub fn authorize_url(&self, client_id: &str) -> String {
        let scope_str = SCOPES.join(" ");
        let encoded_scope = urlencoding_simple(&scope_str);
        let encoded_redirect = urlencoding_simple(&self.redirect_uri);

        format!(
            "https://accounts.spotify.com/authorize?client_id={}&response_type=code&redirect_uri={}&code_challenge_method=S256&code_challenge={}&state={}&scope={}",
            client_id, encoded_redirect, self.code_challenge, self.state, encoded_scope
        )
    }

    pub fn launch_auth(&self, client_id: &str) -> Result<()> {
        let url = self.authorize_url(client_id);
        open_browser(&url)
    }
}

pub fn open_browser(url: &str) -> Result<()> {
    #[cfg(target_os = "android")]
    {
        crate::media::start_android_spotify_auth(url);
        Ok(())
    }
    #[cfg(not(target_os = "android"))]
    {
        #[cfg(windows)]
        unsafe {
            // ShellExecuteW passes '&' query parameters intact; `cmd /c start` splits on '&'.
            use windows::Win32::UI::Shell::ShellExecuteW;
            use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
            use windows::core::{HSTRING, w};
            ShellExecuteW(None, w!("open"), &HSTRING::from(url), None, None, SW_SHOWNORMAL);
        }
        #[cfg(target_os = "macos")]
        {
            let _ = std::process::Command::new("open").arg(url).spawn();
        }
        #[cfg(target_os = "linux")]
        {
            let _ = std::process::Command::new("xdg-open").arg(url).spawn();
        }
        Ok(())
    }
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    token_type: Option<String>,
    scope: Option<String>,
    expires_in: u64,
    refresh_token: Option<String>,
}

/// Exchanges an authorization code for Spotify access & refresh tokens via PKCE.
pub async fn exchange_code(
    http: &reqwest::Client,
    client_id: &str,
    session: &PkceSession,
    code: &str,
) -> Result<AuthTokens> {
    let params = [
        ("grant_type", "authorization_code"),
        ("client_id", client_id),
        ("code", code),
        ("redirect_uri", session.redirect_uri.as_str()),
        ("code_verifier", session.code_verifier.as_str()),
    ];

    let resp = http
        .post("https://accounts.spotify.com/api/token")
        .form(&params)
        .send()
        .await
        .context("Failed to connect to Spotify token endpoint")?;

    let status = resp.status();
    if !status.is_success() {
        let err_text = resp.text().await.unwrap_or_default();
        bail!("Spotify token exchange failed ({status}): {err_text}");
    }

    let body: TokenResponse = resp.json().await.context("Failed to parse Spotify token response")?;
    let refresh_token = body.refresh_token.ok_or_else(|| anyhow!("No refresh_token returned by Spotify"))?;

    Ok(AuthTokens {
        access_token: body.access_token,
        refresh_token,
        expires_at: now_secs() + body.expires_in,
        token_type: body.token_type.unwrap_or_else(|| "Bearer".to_string()),
        scope: body.scope.unwrap_or_default(),
    })
}

pub fn web_player_tokens(access_token: String, sp_dc: &str) -> AuthTokens {
    AuthTokens {
        access_token,
        refresh_token: format!("{WEB_PLAYER_REFRESH_PREFIX}{sp_dc}"),
        expires_at: now_secs() + 3300,
        token_type: "Bearer".to_string(),
        scope: String::new(),
    }
}

/// Refreshes an expired access token using the stored refresh token or `sp_dc` cookie.
pub async fn refresh_access_token(
    http: &reqwest::Client,
    client_id: &str,
    current_tokens: &AuthTokens,
) -> Result<AuthTokens> {
    if let Some(sp_dc) = current_tokens.refresh_token.strip_prefix(WEB_PLAYER_REFRESH_PREFIX) {
        let access_token = crate::transfer::spotify::web_player_access_token(sp_dc).await?;
        return Ok(web_player_tokens(access_token, sp_dc));
    }

    let params = [
        ("grant_type", "refresh_token"),
        ("refresh_token", current_tokens.refresh_token.as_str()),
        ("client_id", client_id),
    ];

    let resp = http
        .post("https://accounts.spotify.com/api/token")
        .form(&params)
        .send()
        .await
        .context("Failed to connect to Spotify token refresh endpoint")?;

    let status = resp.status();
    if !status.is_success() {
        let err_text = resp.text().await.unwrap_or_default();
        bail!("Spotify token refresh failed ({status}): {err_text}");
    }

    let body: TokenResponse = resp.json().await.context("Failed to parse Spotify refresh response")?;
    let refresh_token = body.refresh_token.unwrap_or_else(|| current_tokens.refresh_token.clone());

    Ok(AuthTokens {
        access_token: body.access_token,
        refresh_token,
        expires_at: now_secs() + body.expires_in,
        token_type: body.token_type.unwrap_or_else(|| current_tokens.token_type.clone()),
        scope: body.scope.unwrap_or_else(|| current_tokens.scope.clone()),
    })
}

fn generate_random_string(len: usize) -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let seed = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let mut state = (seed ^ 0x5DEECE66D) as u64;

    let chars = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-._~";
    let mut res = String::with_capacity(len);
    for _ in 0..len {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
        let idx = (state >> 32) as usize % chars.len();
        res.push(chars[idx] as char);
    }
    res
}

fn urlencoding_simple(s: &str) -> String {
    let mut res = String::new();
    for b in s.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                res.push(b as char);
            }
            b' ' => res.push_str("%20"),
            _ => {
                res.push_str(&format!("%{:02X}", b));
            }
        }
    }
    res
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pkce_generation() {
        let session = PkceSession::new("heloop://callback".to_string());
        assert_eq!(session.code_verifier.len(), 64);
        assert!(!session.code_challenge.is_empty());
        assert!(!session.state.is_empty());
        assert!(session.code_challenge.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));

        let url = session.authorize_url("test_client_id");
        assert!(url.starts_with("https://accounts.spotify.com/authorize?"));
        assert!(url.contains("client_id=test_client_id"));
        assert!(url.contains("&response_type=code"));
        assert!(url.contains("&redirect_uri="));
        assert!(url.contains("&code_challenge_method=S256"));
        assert_eq!(parse_callback_url("/callback?code=abc&state=xyz"), Some(("abc".into(), "xyz".into())));
        assert_eq!(parse_callback_error("/callback?error=access_denied&state=xyz"), Some("access_denied".into()));
    }

    #[test]
    fn test_token_expiry() {
        let token = AuthTokens {
            access_token: "abc".into(),
            refresh_token: "def".into(),
            expires_at: now_secs() + 30, // less than 60s
            token_type: "Bearer".into(),
            scope: "".into(),
        };
        assert!(token.is_expired());

        let fresh_token = AuthTokens {
            access_token: "abc".into(),
            refresh_token: "def".into(),
            expires_at: now_secs() + 3600,
            token_type: "Bearer".into(),
            scope: "".into(),
        };
        assert!(!fresh_token.is_expired());
    }

    #[test]
    fn test_tokens_redacted_in_debug() {
        let token = AuthTokens {
            access_token: "secret_access".into(),
            refresh_token: "secret_refresh".into(),
            expires_at: 12345,
            token_type: "Bearer".into(),
            scope: "user-read".into(),
        };
        let formatted = format!("{:?}", token);
        assert!(!formatted.contains("secret_access"));
        assert!(!formatted.contains("secret_refresh"));
        assert!(formatted.contains("[REDACTED]"));
    }

    #[test]
    fn test_web_player_tokens() {
        let tokens = web_player_tokens("tok_123".into(), "cookie_xyz");
        assert_eq!(tokens.access_token, "tok_123");
        assert_eq!(tokens.refresh_token.strip_prefix(WEB_PLAYER_REFRESH_PREFIX), Some("cookie_xyz"));
        assert!(!tokens.is_expired());
    }
}
