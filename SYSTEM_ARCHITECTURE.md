# notMusic: Spotify Edition — System Architecture Specification

## 1. High-Level Architectural Topology

notMusic is engineered as a layered, decoupled system with clean boundaries between presentation, business logic, asynchronous networking, and platform-specific native drivers.

```mermaid
graph TB
    subgraph UI_Layer [Presentation Layer (Rust egui/eframe)]
        UI_Shell[App Shell & Nav]
        NP_View[Now Playing & Lyrics]
        Pages[Home, Search, Library, Settings]
        Widgets[Responsive Cards & Virtual Scroll]
    end

    subgraph Core_Runtime [Asynchronous Engine (Tokio)]
        BackendHandler[Backend Message Loop]
        AuthMgr[PKCE Auth Manager]
        SpotifyClient[Spotify Web API Client]
        PlaybackAdapter[Unified Playback Adapter]
    end

    subgraph Storage_Security [Security & Persistence]
        Vault[Encrypted Vault]
        DiskCache[Image & Metadata Cache]
    end

    subgraph Native_Platform [Android OS & Native Bridge]
        JNI[JNI Export Layer (media.rs)]
        NB[NativeBridge.java]
        MPS[MediaPlaybackService]
        MS[Android MediaSession]
        AppRemote[Spotify App Remote IPC]
    end

    UI_Layer <-->|MPSC crossbeam channels| BackendHandler
    BackendHandler <--> AuthMgr
    BackendHandler <--> SpotifyClient
    BackendHandler <--> PlaybackAdapter
    AuthMgr <--> Vault
    SpotifyClient <--> DiskCache
    
    PlaybackAdapter <-->|JNI Commands| JNI
    JNI <--> NB
    NB <--> MPS
    NB <--> AppRemote
    MPS <--> MS
```

---

## 2. Component Design & Responsibility Mapping

### 2.1 Domain Model Mapping (`src/spotify/model.rs`)
To prevent codebase disruption and minimize UI churn, official Spotify Web API JSON structures are cleanly mapped to notMusic's existing visual presentation entities:
- `SpotifyTrack` $\to$ `crate::model::Track`: Extracts track ID, title, artist link arrays, album metadata, album art thumbnails, and track number.
- `SpotifyAlbumSimple` / `SpotifyAlbum` $\to$ `crate::model::Card` / `crate::backend::Collection`: Supplies high-resolution thumbnails, artist bylines, and complete tracklists.
- `SpotifyArtist` $\to$ `crate::model::Card` / `crate::backend::ArtistPage`: Maps follower counters, banner art, discography, and top tracks.
- `SpotifyPlaylistSimple` / `SpotifyPlaylist` $\to$ `crate::model::Card` / `crate::backend::Collection`: Translates owner metadata, track counts, and collaborative flags.

### 2.2 Security & Credential Protection (`src/spotify/auth.rs`)
- Zero Client Secret Footprint: Implements RFC 7636 Authorization Code with PKCE.
- PKCE Generation: 64-character URL-safe random string (`code_verifier`) hashed via SHA-256 and base64url-encoded without padding (`code_challenge`).
- CSRF State Verification: Cryptographically random `state` parameter validated upon callback receipt.
- Proactive Token Rotation: Tokens inspect expiration timestamp on every outbound API call. If within 60 seconds of expiration, `refresh_access_token` executes transparently before dispatching the request.

---

## 3. Playback Synchronization State Machine

```mermaid
stateDiagram-v2
    [*] --> Idle: Application Start
    Idle --> Authenticating: Connect Spotify Tapped
    Authenticating --> Idle: User Aborted / Auth Error
    Authenticating --> Ready: OAuth PKCE Success

    Ready --> ConnectingRemote: Spotify App Installed on Device
    Ready --> ConnectingWebConnect: Spotify App Not Present

    ConnectingRemote --> RemoteConnected: IPC Service Bound
    ConnectingRemote --> ConnectingWebConnect: IPC Timeout / Service Unavailable

    ConnectingWebConnect --> WebConnectActive: Active Connect Device Found
    ConnectingWebConnect --> NoDeviceFound: No Active Device

    NoDeviceFound --> WebConnectActive: Device Selected / Spotify Opened

    RemoteConnected --> Playing: Play / Resume
    WebConnectActive --> Playing: Play / Resume

    Playing --> Paused: Pause Command / Audio Focus Loss / Becoming Noisy
    Paused --> Playing: Resume Command / Audio Focus Regained

    Playing --> Seeking: Seekbar Scrubbed
    Seeking --> Playing: Seek Acknowledged

    Playing --> TrackChanged: Next / Prev / Queue Advance
    TrackChanged --> Playing: Metadata & State Synced
```
