# notMusic: Spotify Edition — Spotify API Mapping & Technical Reference

## 1. Domain Object & Endpoint Mapping

| Domain Entity | Spotify API Path | Rust Typed Model | Target Presentation Model |
|---|---|---|---|
| Track | `/v1/tracks/{id}` | `SpotifyTrack` | `crate::model::Track` |
| Track (Simple) | `/v1/albums/{id}/tracks` | `SpotifyTrackSimple` | `crate::model::Track` |
| Album | `/v1/albums/{id}` | `SpotifyAlbum` | `crate::backend::Collection` |
| Album (Simple) | `/v1/artists/{id}/albums` | `SpotifyAlbumSimple` | `crate::model::Card` |
| Artist | `/v1/artists/{id}` | `SpotifyArtist` | `crate::model::Card` & `crate::backend::ArtistPage` |
| Playlist | `/v1/playlists/{id}` | `SpotifyPlaylist` | `crate::backend::Collection` |
| Playlist (Simple)| `/v1/me/playlists` | `SpotifyPlaylistSimple` | `crate::model::Card` |
| User Profile | `/v1/me` | `UserProfile` | UI Account Avatar & Display Name |
| Playback State | `/v1/me/player` | `SpotifyPlaybackState` | `UnifiedPlaybackState` |

---

## 2. Rate Limiting & Resilience Architecture

### 2.1 HTTP 429 Backoff Strategy
The `SpotifyClient` implements dedicated rate-limit detection:
```rust
if status == StatusCode::TOO_MANY_REQUESTS {
    let retry_after = resp.headers()
        .get("Retry-After")
        .and_then(|h| h.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(2);
    return Err(SpotifyApiError::RateLimited { retry_after_secs: retry_after });
}
```
When encountering a `RateLimited` error, the backend sleeps for the duration requested by Spotify's infrastructure before retrying the call.

---

## 3. Playback State Synchronization Matrix

| Transport Action | Web API Connect Endpoint | App Remote SDK Call | UI Optimistic Response |
|---|---|---|---|
| Play Track | `PUT /v1/me/player/play {"uris": [uri]}` | `playerApi.play(uri)` | Immediate playback indicator update |
| Pause | `PUT /v1/me/player/pause` | `playerApi.pause()` | Immediate pause button state toggle |
| Next | `POST /v1/me/player/next` | `playerApi.skipNext()` | Advances now-playing row preview |
| Previous | `POST /v1/me/player/previous` | `playerApi.skipPrevious()` | Reverts now-playing row preview |
| Seek | `PUT /v1/me/player/seek?position_ms={pos}` | `playerApi.seekTo(pos)` | Updates scrubber thumb without jumping |
