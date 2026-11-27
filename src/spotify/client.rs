//! High-level asynchronous Spotify Web API Client.
//!
//! Provides strongly-typed interactions with Spotify's REST endpoints,
//! proactive PKCE token refresh, rate-limit backoff handling, and error mapping.

use reqwest::{Client, Method, Response, StatusCode};
use serde::{Deserialize, Serialize};
use serde::de::DeserializeOwned;
use serde_json::json;

use super::auth::{AuthTokens, refresh_access_token};
use super::model::*;

const SPOTIFY_API_BASE: &str = "https://api.spotify.com/v1";

#[derive(Debug)]
pub enum SpotifyApiError {
    NotAuthenticated,
    Unauthorized,
    Forbidden(String),
    NotFound(String),
    RateLimited { retry_after_secs: u64 },
    Network(String),
    ServerError { status: u16, message: String },
    Decode(String),
}

impl std::fmt::Display for SpotifyApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotAuthenticated => write!(f, "Authentication required: no active Spotify tokens"),
            Self::Unauthorized => write!(f, "Token expired or unauthorized (HTTP 401)"),
            Self::Forbidden(msg) => write!(f, "Forbidden (HTTP 403): {msg}"),
            Self::NotFound(msg) => write!(f, "Item not found (HTTP 404): {msg}"),
            Self::RateLimited { retry_after_secs } => write!(f, "Spotify API Rate Limited (HTTP 429). Retry after {retry_after_secs}s"),
            Self::Network(msg) => write!(f, "Network error: {msg}"),
            Self::ServerError { status, message } => write!(f, "Spotify server error (HTTP {status}): {message}"),
            Self::Decode(msg) => write!(f, "JSON decode error: {msg}"),
        }
    }
}

impl std::error::Error for SpotifyApiError {}

#[derive(Clone)]
pub struct SpotifyClient {
    http: Client,
    client_id: String,
    tokens: Option<AuthTokens>,
}

impl SpotifyClient {
    pub fn new(client_id: String, tokens: Option<AuthTokens>) -> Self {
        Self {
            http: Client::builder()
                .gzip(true)
                .build()
                .unwrap_or_default(),
            client_id,
            tokens,
        }
    }

    pub fn set_tokens(&mut self, tokens: Option<AuthTokens>) {
        self.tokens = tokens;
    }

    pub fn set_client_id(&mut self, client_id: String) {
        self.client_id = client_id;
    }

    pub fn tokens(&self) -> Option<&AuthTokens> {
        self.tokens.as_ref()
    }

    pub fn is_logged_in(&self) -> bool {
        self.tokens.is_some()
    }

    /// Ensures a valid access token exists, refreshing automatically if expired.
    pub async fn ensure_valid_token(&mut self) -> Result<String, SpotifyApiError> {
        let tokens = self.tokens.as_mut().ok_or(SpotifyApiError::NotAuthenticated)?;

        if tokens.is_expired() {
            log::info!("Spotify access token expired or expiring soon; refreshing via PKCE...");
            match refresh_access_token(&self.http, &self.client_id, tokens).await {
                Ok(new_tokens) => {
                    log::info!("Spotify access token refreshed successfully");
                    *tokens = new_tokens;
                }
                Err(e) => {
                    log::error!("Failed to refresh Spotify access token: {e}");
                    return Err(SpotifyApiError::Unauthorized);
                }
            }
        }

        Ok(tokens.access_token.clone())
    }

    async fn send_request(&mut self, method: Method, path: &str, query: &[(&str, &str)], body: Option<serde_json::Value>) -> Result<Response, SpotifyApiError> {
        let token = self.ensure_valid_token().await?;
        let url = if path.starts_with("http") {
            path.to_string()
        } else {
            format!("{SPOTIFY_API_BASE}{path}")
        };

        let mut rb = self.http.request(method, &url)
            .bearer_auth(token)
            .header("Accept", "application/json");

        if !query.is_empty() {
            rb = rb.query(query);
        }

        if let Some(b) = body {
            rb = rb.json(&b);
        }

        let resp = rb.send().await.map_err(|e| SpotifyApiError::Network(e.to_string()))?;
        let status = resp.status();

        if status == StatusCode::TOO_MANY_REQUESTS {
            let retry_after = resp.headers()
                .get("Retry-After")
                .and_then(|h| h.to_str().ok())
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(2);
            return Err(SpotifyApiError::RateLimited { retry_after_secs: retry_after });
        }

        if status == StatusCode::UNAUTHORIZED {
            return Err(SpotifyApiError::Unauthorized);
        }

        if status == StatusCode::NOT_FOUND {
            let msg = resp.text().await.unwrap_or_default();
            return Err(SpotifyApiError::NotFound(msg));
        }

        if status == StatusCode::FORBIDDEN {
            let msg = resp.text().await.unwrap_or_default();
            return Err(SpotifyApiError::Forbidden(msg));
        }

        if status.is_server_error() {
            let msg = resp.text().await.unwrap_or_default();
            return Err(SpotifyApiError::ServerError { status: status.as_u16(), message: msg });
        }

        Ok(resp)
    }

    async fn get_json<T: DeserializeOwned>(&mut self, path: &str, query: &[(&str, &str)]) -> Result<T, SpotifyApiError> {
        let resp = self.send_request(Method::GET, path, query, None).await?;
        resp.json::<T>().await.map_err(|e| SpotifyApiError::Decode(e.to_string()))
    }

    // --- User Profile & Account ---

    pub async fn get_me(&mut self) -> Result<UserProfile, SpotifyApiError> {
        self.get_json("/me", &[]).await
    }

    // --- Search Catalog ---

    pub async fn search(&mut self, query: &str, types: &[&str], limit: u32, offset: u32) -> Result<SearchResultsResponse, SpotifyApiError> {
        let type_param = types.join(",");
        let limit_str = limit.to_string();
        let offset_str = offset.to_string();
        let params = [
            ("q", query),
            ("type", type_param.as_str()),
            ("limit", limit_str.as_str()),
            ("offset", offset_str.as_str()),
        ];
        self.get_json("/search", &params).await
    }

    // --- Content Details ---

    pub async fn get_track(&mut self, track_id: &str) -> Result<SpotifyTrack, SpotifyApiError> {
        self.get_json(&format!("/tracks/{track_id}"), &[]).await
    }

    pub async fn get_album(&mut self, album_id: &str) -> Result<SpotifyAlbum, SpotifyApiError> {
        self.get_json(&format!("/albums/{album_id}"), &[]).await
    }

    pub async fn get_artist(&mut self, artist_id: &str) -> Result<SpotifyArtist, SpotifyApiError> {
        self.get_json(&format!("/artists/{artist_id}"), &[]).await
    }

    pub async fn get_artist_top_tracks(&mut self, artist_id: &str, market: Option<&str>) -> Result<Vec<SpotifyTrack>, SpotifyApiError> {
        let m = market.unwrap_or("from_token");
        let path = format!("/artists/{artist_id}/top-tracks");
        #[derive(Deserialize)]
        struct TopTracks {
            tracks: Vec<SpotifyTrack>,
        }
        let res: TopTracks = self.get_json(&path, &[("market", m)]).await?;
        Ok(res.tracks)
    }

    pub async fn get_artist_albums(&mut self, artist_id: &str, limit: u32, offset: u32) -> Result<Paging<SpotifyAlbumSimple>, SpotifyApiError> {
        let limit_str = limit.to_string();
        let offset_str = offset.to_string();
        let params = [
            ("include_groups", "album,single"),
            ("limit", limit_str.as_str()),
            ("offset", offset_str.as_str()),
        ];
        self.get_json(&format!("/artists/{artist_id}/albums"), &params).await
    }

    pub async fn get_playlist(&mut self, playlist_id: &str) -> Result<SpotifyPlaylist, SpotifyApiError> {
        self.get_json(&format!("/playlists/{playlist_id}"), &[]).await
    }

    // --- Library & Playlists ---

    pub async fn get_saved_tracks(&mut self, limit: u32, offset: u32) -> Result<Paging<SavedTrackItem>, SpotifyApiError> {
        let limit_str = limit.to_string();
        let offset_str = offset.to_string();
        self.get_json("/me/tracks", &[("limit", limit_str.as_str()), ("offset", offset_str.as_str())]).await
    }

    pub async fn get_user_playlists(&mut self, limit: u32, offset: u32) -> Result<Paging<SpotifyPlaylistSimple>, SpotifyApiError> {
        let limit_str = limit.to_string();
        let offset_str = offset.to_string();
        self.get_json("/me/playlists", &[("limit", limit_str.as_str()), ("offset", offset_str.as_str())]).await
    }

    pub async fn save_track(&mut self, track_id: &str) -> Result<(), SpotifyApiError> {
        self.send_request(Method::PUT, "/me/tracks", &[], Some(json!({ "ids": [track_id] }))).await?;
        Ok(())
    }

    pub async fn remove_saved_track(&mut self, track_id: &str) -> Result<(), SpotifyApiError> {
        self.send_request(Method::DELETE, "/me/tracks", &[], Some(json!({ "ids": [track_id] }))).await?;
        Ok(())
    }

    pub async fn create_playlist(&mut self, user_id: &str, name: &str, description: Option<&str>, is_public: bool) -> Result<SpotifyPlaylist, SpotifyApiError> {
        let body = json!({
            "name": name,
            "description": description.unwrap_or(""),
            "public": is_public
        });
        let resp = self.send_request(Method::POST, &format!("/users/{user_id}/playlists"), &[], Some(body)).await?;
        resp.json::<SpotifyPlaylist>().await.map_err(|e| SpotifyApiError::Decode(e.to_string()))
    }

    pub async fn add_tracks_to_playlist(&mut self, playlist_id: &str, uris: &[String]) -> Result<(), SpotifyApiError> {
        let body = json!({ "uris": uris });
        self.send_request(Method::POST, &format!("/playlists/{playlist_id}/tracks"), &[], Some(body)).await?;
        Ok(())
    }

    pub async fn remove_tracks_from_playlist(&mut self, playlist_id: &str, uris: &[String]) -> Result<(), SpotifyApiError> {
        let items: Vec<_> = uris.iter().map(|u| json!({ "uri": u })).collect();
        let body = json!({ "tracks": items });
        self.send_request(Method::DELETE, &format!("/playlists/{playlist_id}/tracks"), &[], Some(body)).await?;
        Ok(())
    }

    // --- Web API Playback Controls (Universal Connect Fallback) ---

    pub async fn get_playback_state(&mut self) -> Result<Option<SpotifyPlaybackState>, SpotifyApiError> {
        let resp = self.send_request(Method::GET, "/me/player", &[], None).await?;
        if resp.status() == StatusCode::NO_CONTENT {
            return Ok(None);
        }
        let state: SpotifyPlaybackState = resp.json().await.map_err(|e| SpotifyApiError::Decode(e.to_string()))?;
        Ok(Some(state))
    }

    pub async fn get_devices(&mut self) -> Result<Vec<SpotifyDevice>, SpotifyApiError> {
        #[derive(Deserialize)]
        struct DeviceList {
            devices: Vec<SpotifyDevice>,
        }
        let list: DeviceList = self.get_json("/me/player/devices", &[]).await?;
        Ok(list.devices)
    }

    pub async fn play(&mut self, context_uri: Option<&str>, uris: Option<&[String]>, position_ms: Option<u64>) -> Result<(), SpotifyApiError> {
        let mut body = serde_json::Map::new();
        if let Some(ctx) = context_uri {
            body.insert("context_uri".to_string(), json!(ctx));
        }
        if let Some(u) = uris {
            body.insert("uris".to_string(), json!(u));
        }
        if let Some(pos) = position_ms {
            body.insert("position_ms".to_string(), json!(pos));
        }
        self.send_request(Method::PUT, "/me/player/play", &[], Some(serde_json::Value::Object(body))).await?;
        Ok(())
    }

    pub async fn pause(&mut self) -> Result<(), SpotifyApiError> {
        self.send_request(Method::PUT, "/me/player/pause", &[], None).await?;
        Ok(())
    }

    pub async fn next(&mut self) -> Result<(), SpotifyApiError> {
        self.send_request(Method::POST, "/me/player/next", &[], None).await?;
        Ok(())
    }

    pub async fn previous(&mut self) -> Result<(), SpotifyApiError> {
        self.send_request(Method::POST, "/me/player/previous", &[], None).await?;
        Ok(())
    }

    pub async fn seek(&mut self, position_ms: u64) -> Result<(), SpotifyApiError> {
        let pos_str = position_ms.to_string();
        self.send_request(Method::PUT, "/me/player/seek", &[("position_ms", &pos_str)], None).await?;
        Ok(())
    }

    pub async fn set_volume(&mut self, volume_percent: u32) -> Result<(), SpotifyApiError> {
        let vol_str = volume_percent.to_string();
        self.send_request(Method::PUT, "/me/player/volume", &[("volume_percent", &vol_str)], None).await?;
        Ok(())
    }
}
