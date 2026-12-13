//! Spotify reader for playlist transfer, backed by the official Spotify Web API
//! (OAuth 2.0 PKCE via `crate::spotify::SpotifyClient`) without web-player scraping
//! or third-party TOTP secrets.

use std::path::Path;

use anyhow::{Result, bail, ensure};

use crate::spotify::{AuthTokens, DEFAULT_SPOTIFY_CLIENT_ID, SpotifyClient, SpotifyTrack};

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Track {
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
    pub artists: Vec<String>,
    /// A file from someone's computer, not a Spotify song: just a title and an artist.
    #[serde(default)]
    pub local: bool,
    /// Album art, about 64 px.
    #[serde(default)]
    pub art: Option<String>,
    /// Length in seconds, when Spotify gives one.
    #[serde(default)]
    pub duration: Option<u32>,
}

impl Track {
    pub fn artist_line(&self) -> String {
        self.artists.join(", ")
    }

    pub fn to_model_track(&self) -> Option<crate::model::Track> {
        if self.local {
            return None;
        }
        let id = self.id.clone()?;
        Some(crate::model::Track {
            id,
            title: self.name.clone(),
            artists: self
                .artists
                .iter()
                .map(|name| crate::model::Link {
                    name: name.clone(),
                    id: None,
                })
                .collect(),
            album: None,
            duration: self.duration,
            thumbs: self
                .art
                .clone()
                .map(|url| vec![crate::model::Thumb { url, width: 300, height: 300 }])
                .unwrap_or_default(),
            track_nr: None,
            plays: None,
            music_video: false,
        })
    }
}

pub struct Playlist {
    pub name: String,
    pub tracks: Vec<Track>,
    /// Removed songs, podcast episodes and other items with no title or artist.
    pub skipped: usize,
}

/// What to transfer.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Source {
    Playlist(String),
    /// The signed-in user's Liked Songs.
    Liked,
}

impl Source {
    /// An open.spotify.com playlist link, a `spotify:playlist:` URI, or a bare id.
    pub fn parse(link: &str) -> Result<Self> {
        let link = link.trim();
        if link.ends_with("/collection/tracks") {
            return Ok(Self::Liked);
        }
        let id = if let Some(rest) = link.strip_prefix("spotify:playlist:") {
            rest
        } else if let Some((_, rest)) = link.split_once("://") {
            let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
            ensure!(matches!(host, "open.spotify.com" | "www.open.spotify.com"), "That isn't an open.spotify.com link");
            let path = path.split(['?', '#']).next().unwrap_or("");
            let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty() && !p.starts_with("intl-")).collect();
            match parts[..] {
                ["playlist", id] => id,
                _ => bail!("That isn't a playlist link"),
            }
        } else {
            link
        };
        ensure!(id.len() == 22 && id.bytes().all(|b| b.is_ascii_alphanumeric()), "That isn't a Spotify playlist link");
        Ok(Self::Playlist(id.to_owned()))
    }

    /// The key saved progress is filed under.
    pub fn key(&self) -> &str {
        match self {
            Self::Playlist(id) => id,
            Self::Liked => "liked",
        }
    }
}

/// A playlist in the user's library, as the source list shows it.
#[derive(Clone, Debug)]
pub struct Entry {
    pub source: Source,
    pub name: String,
    pub owner: String,
    pub count: Option<usize>,
    pub art: Option<String>,
}

/// The signed-in user: their name and library.
pub struct Account {
    pub name: String,
    pub library: Vec<Entry>,
}

pub struct Client {
    api: tokio::sync::Mutex<Option<SpotifyClient>>,
}

impl Client {
    /// Connect using official Spotify OAuth tokens saved in the vault.
    pub async fn connect(_sp_dc: Option<&str>, data_dir: &Path) -> Result<Self> {
        let saved: Option<AuthTokens> = crate::vault::get("spotify_tokens", data_dir)
            .and_then(|bytes: Vec<u8>| serde_json::from_slice(&bytes).ok());
        let client_id = std::env::var("SPOTIFY_CLIENT_ID")
            .ok()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| DEFAULT_SPOTIFY_CLIENT_ID.to_owned());
        let api = saved.map(|tokens| SpotifyClient::new(client_id, Some(tokens)));
        Ok(Self {
            api: tokio::sync::Mutex::new(api),
        })
    }

    async fn api_guard(&self) -> Result<tokio::sync::MutexGuard<'_, Option<SpotifyClient>>> {
        let guard = self.api.lock().await;
        if guard.is_none() {
            return Err(SignedOut.into());
        }
        Ok(guard)
    }

    pub async fn account(&self) -> Result<Account> {
        let mut guard = self.api_guard().await?;
        let api = guard.as_mut().unwrap();
        let me = api.get_me().await.map_err(|e| anyhow::anyhow!("{e}"))?;
        let playlists = api.get_all_user_playlists().await.map_err(|e| anyhow::anyhow!("{e}"))?;
        let library = playlists
            .into_iter()
            .map(|p| Entry {
                source: Source::Playlist(p.id),
                name: p.name,
                owner: p.owner.display_name.unwrap_or(p.owner.id),
                count: p.tracks.map(|t| t.total as usize),
                art: p.images.into_iter().next().map(|img| img.url),
            })
            .collect();
        Ok(Account {
            name: me.display_name.unwrap_or(me.id),
            library,
        })
    }

    pub async fn playlist_info(&self, id: &str) -> Result<Entry> {
        let mut guard = self.api_guard().await?;
        let api = guard.as_mut().unwrap();
        let p = api.get_playlist(id).await.map_err(|e| anyhow::anyhow!("{e}"))?;
        Ok(Entry {
            source: Source::Playlist(p.id),
            name: p.name,
            owner: p.owner.display_name.unwrap_or(p.owner.id),
            count: Some(p.tracks.total as usize),
            art: p.images.into_iter().next().map(|img| img.url),
        })
    }

    pub async fn liked_page(&self, limit: usize) -> Result<(Vec<Track>, u64)> {
        let mut guard = self.api_guard().await?;
        let api = guard.as_mut().unwrap();
        let page = api.get_saved_tracks(limit.clamp(1, 50) as u32, 0).await.map_err(|e| anyhow::anyhow!("{e}"))?;
        let tracks = page.items.into_iter().map(|i| from_spotify_track(i.track)).collect();
        Ok((tracks, page.total))
    }

    pub async fn liked(&self, on_progress: impl Fn(usize, usize)) -> Result<Playlist> {
        let mut guard = self.api_guard().await?;
        let api = guard.as_mut().unwrap();
        let (items, total) = api.get_all_saved_tracks().await.map_err(|e| anyhow::anyhow!("{e}"))?;
        let tracks: Vec<Track> = items.into_iter().map(|i| from_spotify_track(i.track)).collect();
        on_progress(tracks.len(), total as usize);
        Ok(Playlist {
            name: "Liked Songs".into(),
            tracks,
            skipped: 0,
        })
    }

    pub async fn home(&self) -> Result<Vec<crate::model::Shelf>> {
        Ok(Vec::new())
    }

    pub async fn playlist(&self, id: &str, on_progress: impl Fn(usize, usize)) -> Result<Playlist> {
        let mut guard = self.api_guard().await?;
        let api = guard.as_mut().unwrap();
        let p = api.get_full_playlist(id).await.map_err(|e| anyhow::anyhow!("{e}"))?;
        let total = p.tracks.total as usize;
        let mut tracks = Vec::new();
        let mut skipped = 0;
        for item in p.tracks.items {
            match item.track {
                Some(t) if !t.name.trim().is_empty() => tracks.push(from_spotify_track(t)),
                _ => skipped += 1,
            }
        }
        on_progress(tracks.len(), total);
        Ok(Playlist {
            name: p.name,
            tracks,
            skipped,
        })
    }

    pub async fn album(&self, id: &str) -> Result<crate::backend::Collection> {
        let mut guard = self.api_guard().await?;
        let api = guard.as_mut().unwrap();
        let alb = api.get_album(id).await.map_err(|e| anyhow::anyhow!("{e}"))?;
        Ok(alb.to_collection())
    }
}

fn from_spotify_track(t: SpotifyTrack) -> Track {
    Track {
        id: (!t.id.is_empty()).then_some(t.id),
        name: t.name,
        artists: t.artists.into_iter().map(|a| a.name).collect(),
        local: false,
        art: t.album.and_then(|a| a.images.into_iter().next().map(|img| img.url)),
        duration: Some((t.duration_ms / 1000) as u32),
    }
}

/// The Spotify session expired or isn't signed in with official OAuth.
#[derive(Debug)]
pub struct SignedOut;

impl std::fmt::Display for SignedOut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Sign in with Spotify (OAuth) in Settings to transfer or load playlists")
    }
}

impl std::error::Error for SignedOut {}
