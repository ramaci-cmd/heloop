# notMusic: Spotify Edition — Software Requirements Specification (SRS)

## 1. System Scope & Architecture

### 1.1 Architectural Pattern
The application utilizes an **Event-Driven Asynchronous Micro-Kernel Architecture**:
- **Presentation Layer (Immediate Mode GUI):** Implemented using Rust `egui`/`eframe`. Maintains zero persistent DOM/widget tree, re-evaluating layout on demand for minimal memory overhead and zero garbage collection spikes.
- **Message Dispatching & Channel Infrastructure:** UI communicates with backend subsystems via unbounded non-blocking MPSC channels (`crossbeam_channel::Sender<Req>` and `crossbeam_channel::Receiver<Resp>`).
- **Async Runtime Layer:** Dedicated multi-threaded `tokio` runtime running background HTTP/2 network queries, rate-limit backoffs, and OAuth token exchanges.
- **Platform IPC & Native JNI Bridge:** Android `NativeBridge.java` interfacing with Rust native libraries via `extern "C"` JNI exports.

```mermaid
graph TD
    UI[egui/eframe Immediate Mode UI] <-->|crossbeam Req / Resp| Backend[Backend Async Runtime]
    Backend <-->|HTTP/2 TLS| SpotifyAPI[Spotify Web API]
    Backend <-->|Vault Encrypted Storage| LocalStorage[(Android App Storage / PC Vault)]
    UI <-->|JNI Bridge| NativeBridge[NativeBridge.java]
    NativeBridge <--> MediaService[MediaPlaybackService]
    NativeBridge <--> SpotifyRemote[Spotify App Remote SDK IPC]
    MediaService <--> AndroidMediaSession[Android MediaSession / Lockscreen / Notification]
```

---

## 2. Interface Requirements & System Boundaries

### 2.1 Spotify Web API Endpoints
| Component | Endpoint | Method | Scope Required | Description |
|---|---|---|---|---|
| Identity | `/v1/me` | GET | `user-read-private`, `user-read-email` | Retrieve current user profile, country, display name, avatar |
| Catalog | `/v1/search` | GET | None | Search tracks, albums, artists, playlists |
| Metadata | `/v1/tracks/{id}` | GET | None | Fetch detailed track metadata |
| Metadata | `/v1/albums/{id}` | GET | None | Fetch album details and tracklist |
| Metadata | `/v1/artists/{id}` | GET | None | Fetch artist banner, bio, genres, follower count |
| Metadata | `/v1/artists/{id}/top-tracks` | GET | None | Fetch top 10 tracks by artist |
| Metadata | `/v1/artists/{id}/albums` | GET | None | Fetch artist discography |
| Metadata | `/v1/playlists/{id}` | GET | `playlist-read-private` | Fetch playlist information and items |
| Library | `/v1/me/tracks` | GET | `user-library-read` | Fetch user's saved tracks |
| Library | `/v1/me/tracks` | PUT/DELETE | `user-library-modify` | Save / remove track from user's liked library |
| Library | `/v1/me/playlists` | GET | `playlist-read-private` | List user's created and followed playlists |
| Connect | `/v1/me/player` | GET | `user-read-playback-state` | Get current playback state and active device |
| Connect | `/v1/me/player/play` | PUT | `user-modify-playback-state` | Initiate or resume playback |
| Connect | `/v1/me/player/pause` | PUT | `user-modify-playback-state` | Pause playback |
| Connect | `/v1/me/player/next` | POST | `user-modify-playback-state` | Skip to next track |
| Connect | `/v1/me/player/previous` | POST | `user-modify-playback-state` | Skip to previous track |
| Connect | `/v1/me/player/seek` | PUT | `user-modify-playback-state` | Seek to position in milliseconds |

---

## 3. Data Flow & State Specification

### 3.1 Authentication Sequence
```mermaid
sequenceDiagram
    autonumber
    actor User
    participant App as notMusic UI
    participant Net as Tokio Backend
    participant Browser as Custom Tab / System Browser
    participant SpotifyAuth as accounts.spotify.com
    participant Bridge as Android NativeBridge
    participant Vault as Secure Storage

    User->>App: Tap "Connect Spotify"
    App->>Net: Req::SpotifyStartAuth { redirect_uri }
    Net->>Net: Generate PKCE verifier + SHA256 challenge
    Net->>Browser: Open Spotify Authorization URL
    Browser->>SpotifyAuth: Prompt user login & grant permissions
    SpotifyAuth->>Browser: Redirect to notmusic://callback?code=...&state=...
    Browser->>Bridge: Intercept deep link via AuthCallbackActivity
    Bridge->>App: JNI onAuthCallback(code, state)
    App->>Net: Req::SpotifyExchangeCode { code, state }
    Net->>SpotifyAuth: POST /api/token (code + code_verifier)
    SpotifyAuth-->>Net: Return AccessToken & RefreshToken
    Net->>Vault: Encrypt & persist AuthTokens
    Net->>Net: GET /v1/me (Profile)
    Net-->>App: Resp::SpotifyLoggedIn(UserProfile)
    App-->>User: Display user profile & populate Library
```

---

## 4. Android Lifecycle & Background Playback Specification

### 4.1 Foreground Service & MediaSession Lifecycle
1. **Service Registration:** `MediaPlaybackService` declared as `foregroundServiceType="mediaPlayback"` in `AndroidManifest.xml`.
2. **Audio Focus Compliance:** Requests `AUDIOFOCUS_GAIN` with `AudioAttributes.USAGE_MEDIA`. Handles transient loss by pausing and resumes when focus is regained.
3. **Becoming Noisy Receiver:** Listens for `AudioManager.ACTION_AUDIO_BECOMING_NOISY` to automatically pause playback on Bluetooth or wired headphone disconnection.
4. **Lockscreen & Notification Media Style:** Maintains synchronized `MediaMetadata` (Title, Artist, Album, Cover Art) and `PlaybackState` (Play, Pause, Skip, Seekbar) supporting Android 13+ compact and expanded notification controls.
