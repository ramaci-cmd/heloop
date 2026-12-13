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
    refreshed: bool,
    rate_limited_until: Option<std::time::Instant>,
    base_url: String,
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
            refreshed: false,
            rate_limited_until: None,
            base_url: SPOTIFY_API_BASE.to_string(),
        }
    }

    #[cfg(test)]
    pub fn with_base_url(mut self, base_url: String) -> Self {
        self.base_url = base_url;
        self
    }

    pub fn set_tokens(&mut self, tokens: Option<AuthTokens>) {
        self.tokens = tokens;
        self.refreshed = false;
        self.rate_limited_until = None;
    }

    pub fn take_refreshed_tokens(&mut self) -> Option<AuthTokens> {
        if self.refreshed {
            self.refreshed = false;
            self.tokens.clone()
        } else {
            None
        }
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

    pub fn has_scope(&self, scope: &str) -> bool {
        self.tokens.as_ref().is_some_and(|tokens| tokens.has_scope(scope))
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
                    self.refreshed = true;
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
            format!("{}{path}", self.base_url)
        };

        let mut retried = false;
        loop {
            if let Some(until) = self.rate_limited_until {
                let now = std::time::Instant::now();
                if until > now {
                    let rem = (until - now).as_secs().max(1);
                    if !retried && rem <= 6 {
                        retried = true;
                        tokio::time::sleep(until - now).await;
                        self.rate_limited_until = None;
                    } else {
                        return Err(SpotifyApiError::RateLimited { retry_after_secs: rem });
                    }
                } else {
                    self.rate_limited_until = None;
                }
            }

            let mut rb = self.http.request(method.clone(), &url)
                .bearer_auth(&token)
                .header("Accept", "application/json");

            if !query.is_empty() {
                rb = rb.query(query);
            }

            if let Some(ref b) = body {
                rb = rb.json(b);
            }

            let resp = rb.send().await.map_err(|e| SpotifyApiError::Network(e.to_string()))?;
            let status = resp.status();

            if status == StatusCode::TOO_MANY_REQUESTS {
                let retry_after = resp.headers()
                    .get("Retry-After")
                    .and_then(|h| h.to_str().ok())
                    .and_then(|s| s.parse::<u64>().ok())
                    .unwrap_or(2)
                    .max(1);
                self.rate_limited_until = Some(
                    std::time::Instant::now() + std::time::Duration::from_secs(retry_after.min(120)),
                );
                if !retried && retry_after <= 6 {
                    retried = true;
                    tokio::time::sleep(std::time::Duration::from_secs(retry_after)).await;
                    self.rate_limited_until = None;
                    continue;
                }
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

            if !status.is_success() {
                let msg = resp.text().await.unwrap_or_default();
                return Err(SpotifyApiError::ServerError { status: status.as_u16(), message: msg });
            }

            return Ok(resp);
        }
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

    pub async fn get_playlist_tracks(&mut self, playlist_id: &str, limit: u32, offset: u32) -> Result<Paging<PlaylistTrackItem>, SpotifyApiError> {
        let limit_str = limit.to_string();
        let offset_str = offset.to_string();
        self.get_json(
            &format!("/playlists/{playlist_id}/tracks"),
            &[("limit", limit_str.as_str()), ("offset", offset_str.as_str())],
        )
        .await
    }

    pub async fn get_full_playlist(&mut self, playlist_id: &str) -> Result<SpotifyPlaylist, SpotifyApiError> {
        let mut playlist = self.get_playlist(playlist_id).await?;
        let mut offset = playlist.tracks.offset + playlist.tracks.items.len() as u32;
        while playlist.tracks.next.is_some() && offset < playlist.tracks.total as u32 && playlist.tracks.items.len() < 2000 {
            let page = self.get_playlist_tracks(playlist_id, 100, offset).await?;
            if page.items.is_empty() {
                break;
            }
            offset += page.items.len() as u32;
            playlist.tracks.items.extend(page.items);
            playlist.tracks.next = page.next;
        }
        Ok(playlist)
    }

    // --- Library & Playlists ---

    pub async fn get_top_tracks(&mut self, limit: u32) -> Result<Paging<SpotifyTrack>, SpotifyApiError> {
        let limit_str = limit.to_string();
        self.get_json("/me/top/tracks", &[("limit", limit_str.as_str()), ("time_range", "medium_term")]).await
    }

    pub fn has_recently_played_scope(&self) -> bool {
        self.tokens
            .as_ref()
            .is_some_and(|t| t.scope.is_empty() || t.has_scope("user-read-recently-played"))
    }

    /// Always fetches up to 50 most recent plays without relying on `after` cursor alone;
    /// deduplication is handled downstream in `LocalMusicStore::import_remote_records`.
    pub async fn get_recently_played(&mut self) -> Result<RecentlyPlayedResponse, SpotifyApiError> {
        self.get_json("/me/player/recently-played", &[("limit", "50")]).await
    }

    pub async fn get_saved_tracks(&mut self, limit: u32, offset: u32) -> Result<Paging<SavedTrackItem>, SpotifyApiError> {
        let limit_str = limit.to_string();
        let offset_str = offset.to_string();
        self.get_json("/me/tracks", &[("limit", limit_str.as_str()), ("offset", offset_str.as_str())]).await
    }

    pub async fn get_all_saved_tracks(&mut self) -> Result<(Vec<SavedTrackItem>, u64), SpotifyApiError> {
        let mut all = Vec::new();
        let mut offset = 0u32;
        let mut total = 0u64;
        for _ in 0..20 {
            let page = self.get_saved_tracks(50, offset).await?;
            total = page.total;
            let count = page.items.len() as u32;
            all.extend(page.items);
            if page.next.is_none() || count == 0 {
                break;
            }
            offset += count;
        }
        Ok((all, total))
    }

    pub async fn get_saved_albums(&mut self, limit: u32, offset: u32) -> Result<Paging<SavedAlbumItem>, SpotifyApiError> {
        let limit_str = limit.to_string();
        let offset_str = offset.to_string();
        self.get_json("/me/albums", &[("limit", limit_str.as_str()), ("offset", offset_str.as_str())]).await
    }

    pub async fn get_all_saved_albums(&mut self) -> Result<Vec<SavedAlbumItem>, SpotifyApiError> {
        let mut all = Vec::new();
        let mut offset = 0u32;
        for _ in 0..20 {
            let page = self.get_saved_albums(50, offset).await?;
            let count = page.items.len() as u32;
            all.extend(page.items);
            if page.next.is_none() || count == 0 {
                break;
            }
            offset += count;
        }
        Ok(all)
    }

    pub async fn get_user_playlists(&mut self, limit: u32, offset: u32) -> Result<Paging<SpotifyPlaylistSimple>, SpotifyApiError> {
        let limit_str = limit.to_string();
        let offset_str = offset.to_string();
        self.get_json("/me/playlists", &[("limit", limit_str.as_str()), ("offset", offset_str.as_str())]).await
    }

    pub async fn get_all_user_playlists(&mut self) -> Result<Vec<SpotifyPlaylistSimple>, SpotifyApiError> {
        let mut all = Vec::new();
        let mut offset = 0u32;
        for _ in 0..20 {
            let page = self.get_user_playlists(50, offset).await?;
            let count = page.items.len() as u32;
            all.extend(page.items);
            if page.next.is_none() || count == 0 {
                break;
            }
            offset += count;
        }
        Ok(all)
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

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn mock_server(responses: Vec<(&'static str, String)>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            for (status, body) in responses {
                let (mut sock, _) = listener.accept().await.unwrap();
                let mut buf = [0u8; 2048];
                let _ = sock.read(&mut buf).await;
                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        });
        format!("http://{addr}")
    }

    fn test_client(base_url: String) -> SpotifyClient {
        let tokens = AuthTokens {
            access_token: "test-token".into(),
            refresh_token: "refresh".into(),
            expires_at: u64::MAX,
            token_type: "Bearer".into(),
            scope: "user-library-read playlist-read-private".into(),
        };
        SpotifyClient::new("cid".into(), Some(tokens)).with_base_url(base_url)
    }

    #[tokio::test]
    async fn paginates_user_playlists_and_propagates_page_error() {
        let page1 = json!({
            "items": [{
                "id": "1111111111111111111111",
                "uri": "spotify:playlist:1111111111111111111111",
                "name": "P1",
                "description": null,
                "images": [],
                "owner": { "id": "u1", "display_name": "U1", "external_urls": {} },
                "tracks": { "total": 1 },
                "external_urls": {}
            }],
            "total": 2,
            "limit": 50,
            "offset": 0,
            "next": "https://api.spotify.com/v1/me/playlists?offset=1",
            "previous": null
        })
        .to_string();
        let page2 = json!({
            "items": [{
                "id": "2222222222222222222222",
                "uri": "spotify:playlist:2222222222222222222222",
                "name": "P2",
                "description": null,
                "images": [],
                "owner": { "id": "u1", "display_name": "U1", "external_urls": {} },
                "tracks": { "total": 1 },
                "external_urls": {}
            }],
            "total": 2,
            "limit": 50,
            "offset": 1,
            "next": null,
            "previous": null
        })
        .to_string();

        let base = mock_server(vec![("200 OK", page1.clone()), ("200 OK", page2)]).await;
        let mut client = test_client(base);
        let all = client.get_all_user_playlists().await.unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[1].name, "P2");

        let base_err = mock_server(vec![("200 OK", page1), ("500 Internal Server Error", "boom".into())]).await;
        let mut client_err = test_client(base_err);
        assert!(matches!(
            client_err.get_all_user_playlists().await,
            Err(SpotifyApiError::ServerError { status: 500, .. })
        ));
    }

    #[tokio::test]
    async fn maps_bad_request_to_error() {
        let base = mock_server(vec![("400 Bad Request", "bad".into())]).await;
        let mut client = test_client(base);
        assert!(matches!(
            client.get_me().await,
            Err(SpotifyApiError::ServerError { status: 400, .. })
        ));
    }

    #[tokio::test]
    async fn paginates_saved_tracks_and_handles_empty() {
        let track_json = |id: &str, name: &str| {
            json!({
                "added_at": "2026-01-01T00:00:00Z",
                "track": {
                    "id": id,
                    "uri": format!("spotify:track:{id}"),
                    "name": name,
                    "artists": [],
                    "album": null,
                    "duration_ms": 180000,
                    "explicit": false,
                    "track_number": 1,
                    "popularity": 50,
                    "preview_url": null,
                    "external_urls": {},
                    "is_playable": true
                }
            })
        };
        let p1 = json!({
            "items": [track_json("1111111111111111111111", "S1")],
            "total": 2,
            "limit": 50,
            "offset": 0,
            "next": "https://api.spotify.com/v1/me/tracks?offset=1",
            "previous": null
        })
        .to_string();
        let p2 = json!({
            "items": [track_json("2222222222222222222222", "S2")],
            "total": 2,
            "limit": 50,
            "offset": 1,
            "next": null,
            "previous": null
        })
        .to_string();
        let empty = json!({
            "items": [],
            "total": 0,
            "limit": 50,
            "offset": 0,
            "next": null,
            "previous": null
        })
        .to_string();

        let base = mock_server(vec![("200 OK", p1), ("200 OK", p2), ("200 OK", empty)]).await;
        let mut client = test_client(base);
        let (items, total) = client.get_all_saved_tracks().await.unwrap();
        assert_eq!(total, 2);
        assert_eq!(items.len(), 2);
        assert_eq!(items[1].track.name, "S2");

        let (empty_items, empty_total) = client.get_all_saved_tracks().await.unwrap();
        assert_eq!(empty_total, 0);
        assert!(empty_items.is_empty());
    }

    #[tokio::test]
    async fn playlist_mutations_succeed_and_propagate_forbidden() {
        let base = mock_server(vec![
            ("201 Created", json!({"snapshot_id": "snap1"}).to_string()),
            ("200 OK", json!({"snapshot_id": "snap2"}).to_string()),
            ("403 Forbidden", "insufficient scope".into()),
        ])
        .await;
        let mut client = test_client(base);
        let uris = vec!["spotify:track:1111111111111111111111".to_string()];
        client.add_tracks_to_playlist("1111111111111111111111", &uris).await.unwrap();
        client.remove_tracks_from_playlist("1111111111111111111111", &uris).await.unwrap();
        assert!(matches!(
            client.add_tracks_to_playlist("1111111111111111111111", &uris).await,
            Err(SpotifyApiError::Forbidden(_))
        ));
    }
}
