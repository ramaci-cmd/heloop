//! Typed Spotify domain models and Web API response structures.
//!
//! Provides clean mapping between Spotify JSON payloads and internal
//! heloop UI representations (`crate::model::{Track, Card, Link, Thumb, Target}`).

use std::collections::HashMap;
use serde::{Deserialize, Serialize};
use crate::model::{self, Card, Link, Target, Thumb, Track};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpotifyImage {
    pub url: String,
    pub height: Option<u32>,
    pub width: Option<u32>,
}

impl SpotifyImage {
    pub fn to_thumb(&self) -> Thumb {
        Thumb {
            url: self.url.clone(),
            width: self.width.unwrap_or(300),
            height: self.height.unwrap_or(300),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpotifyArtistSimple {
    pub id: String,
    pub uri: String,
    pub name: String,
    #[serde(default)]
    pub external_urls: HashMap<String, String>,
}

impl SpotifyArtistSimple {
    pub fn to_link(&self) -> Link {
        Link {
            name: self.name.clone(),
            id: Some(self.id.clone()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpotifyArtist {
    pub id: String,
    pub uri: String,
    pub name: String,
    #[serde(default)]
    pub images: Vec<SpotifyImage>,
    #[serde(default)]
    pub genres: Vec<String>,
    pub followers: Option<Followers>,
    #[serde(default)]
    pub external_urls: HashMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Followers {
    pub total: u64,
}

impl SpotifyArtist {
    pub fn to_card(&self) -> Card {
        let thumbs: Vec<Thumb> = self.images.iter().map(|img| img.to_thumb()).collect();
        let subtitle = if let Some(f) = &self.followers {
            format!("{} followers", format_number(f.total))
        } else {
            "Artist".to_string()
        };
        Card {
            title: self.name.clone(),
            subtitle,
            thumbs,
            target: Target::Artist(self.id.clone()),
            round: true,
            links: vec![Link {
                name: self.name.clone(),
                id: Some(self.id.clone()),
            }],
        }
    }

    pub fn to_artist_page(&self, top_tracks: Vec<SpotifyTrack>, albums: Paging<SpotifyAlbumSimple>) -> crate::backend::ArtistPage {
        let banner: Vec<Thumb> = self.images.iter().map(|img| img.to_thumb()).collect();
        let top = top_tracks.into_iter().map(|t| t.to_track()).collect();
        let album_cards = albums.items.into_iter().map(|a| a.to_card()).collect();

        crate::backend::ArtistPage {
            id: self.id.clone(),
            name: self.name.clone(),
            banner,
            subscribers: self.followers.as_ref().map(|f| f.total),
            description: None,
            top,
            top_playlist: None,
            albums: album_cards,
            playlists: Vec::new(),
            similar: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpotifyAlbumSimple {
    pub id: String,
    pub uri: String,
    pub name: String,
    #[serde(default)]
    pub album_type: Option<String>,
    #[serde(default)]
    pub artists: Vec<SpotifyArtistSimple>,
    #[serde(default)]
    pub images: Vec<SpotifyImage>,
    #[serde(default)]
    pub release_date: Option<String>,
    #[serde(default)]
    pub total_tracks: Option<u32>,
    #[serde(default)]
    pub external_urls: HashMap<String, String>,
}

impl SpotifyAlbumSimple {
    pub fn to_card(&self) -> Card {
        let thumbs: Vec<Thumb> = self.images.iter().map(|img| img.to_thumb()).collect();
        let artist_names = self.artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ");
        let subtitle = if let Some(year) = self.release_date.as_deref().and_then(|d| d.split('-').next()) {
            if artist_names.is_empty() {
                year.to_string()
            } else {
                format!("{artist_names} • {year}")
            }
        } else {
            artist_names.clone()
        };
        let links: Vec<Link> = self.artists.iter().map(|a| a.to_link()).collect();

        Card {
            title: self.name.clone(),
            subtitle,
            thumbs,
            target: Target::Album(self.id.clone()),
            round: false,
            links,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpotifyAlbum {
    pub id: String,
    pub uri: String,
    pub name: String,
    #[serde(default)]
    pub album_type: Option<String>,
    #[serde(default)]
    pub artists: Vec<SpotifyArtistSimple>,
    #[serde(default)]
    pub images: Vec<SpotifyImage>,
    #[serde(default)]
    pub release_date: Option<String>,
    #[serde(default)]
    pub total_tracks: Option<u32>,
    #[serde(default)]
    pub tracks: Option<Paging<SpotifyTrackSimple>>,
    #[serde(default)]
    pub external_urls: HashMap<String, String>,
}

impl SpotifyAlbum {
    pub fn to_collection(&self) -> crate::backend::Collection {
        let thumbs: Vec<Thumb> = self.images.iter().map(|img| img.to_thumb()).collect();
        let artist_links: Vec<Link> = self.artists.iter().map(|a| a.to_link()).collect();
        let subtitle = self.artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ");
        let album_link = Some(Link { name: self.name.clone(), id: Some(self.id.clone()) });

        let tracks = match &self.tracks {
            Some(p) => p.items.iter().map(|t| t.to_track(album_link.clone(), thumbs.clone())).collect(),
            None => Vec::new(),
        };

        crate::backend::Collection {
            id: self.id.clone(),
            is_album: true,
            save_id: None,
            title: self.name.clone(),
            subtitle,
            artists: artist_links,
            description: None,
            thumbs,
            tracks,
            set_ids: Vec::new(),
            count: self.total_tracks.map(|n| n as u64),
            owned: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpotifyTrackSimple {
    pub id: String,
    pub uri: String,
    pub name: String,
    #[serde(default)]
    pub artists: Vec<SpotifyArtistSimple>,
    #[serde(default)]
    pub duration_ms: u64,
    #[serde(default)]
    pub track_number: Option<u16>,
    #[serde(default)]
    pub is_playable: Option<bool>,
    #[serde(default)]
    pub external_urls: HashMap<String, String>,
}

impl SpotifyTrackSimple {
    pub fn to_track(&self, album_link: Option<Link>, album_thumbs: Vec<Thumb>) -> Track {
        Track {
            id: self.id.clone(),
            title: self.name.clone(),
            artists: self.artists.iter().map(|a| a.to_link()).collect(),
            album: album_link,
            duration: Some((self.duration_ms / 1000) as u32),
            thumbs: album_thumbs,
            track_nr: self.track_number,
            plays: None,
            music_video: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpotifyTrack {
    pub id: String,
    pub uri: String,
    pub name: String,
    #[serde(default)]
    pub artists: Vec<SpotifyArtistSimple>,
    pub album: Option<SpotifyAlbumSimple>,
    #[serde(default)]
    pub duration_ms: u64,
    #[serde(default)]
    pub track_number: Option<u16>,
    #[serde(default)]
    pub popularity: Option<u32>,
    #[serde(default)]
    pub is_playable: Option<bool>,
    #[serde(default)]
    pub external_urls: HashMap<String, String>,
}

impl SpotifyTrack {
    pub fn to_track(&self) -> Track {
        let (album_link, album_thumbs) = if let Some(alb) = &self.album {
            (
                Some(Link {
                    name: alb.name.clone(),
                    id: Some(alb.id.clone()),
                }),
                alb.images.iter().map(|img| img.to_thumb()).collect(),
            )
        } else {
            (None, Vec::new())
        };

        Track {
            id: self.id.clone(),
            title: self.name.clone(),
            artists: self.artists.iter().map(|a| a.to_link()).collect(),
            album: album_link,
            duration: Some((self.duration_ms / 1000) as u32),
            thumbs: album_thumbs,
            track_nr: self.track_number,
            plays: None,
            music_video: false,
        }
    }

    pub fn to_card(&self) -> Card {
        let t = self.to_track();
        Card {
            title: t.title.clone(),
            subtitle: t.artist_line(),
            thumbs: t.thumbs.clone(),
            target: Target::Song(t),
            round: false,
            links: self.artists.iter().map(|a| a.to_link()).collect(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpotifyUserPublic {
    pub id: String,
    pub display_name: Option<String>,
    #[serde(default)]
    pub external_urls: HashMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpotifyPlaylistSimple {
    pub id: String,
    pub uri: String,
    pub name: String,
    pub description: Option<String>,
    #[serde(default)]
    pub images: Vec<SpotifyImage>,
    pub owner: SpotifyUserPublic,
    pub tracks: Option<PlaylistTracksRef>,
    #[serde(default)]
    pub external_urls: HashMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlaylistTracksRef {
    pub total: u64,
}

impl SpotifyPlaylistSimple {
    pub fn to_card(&self) -> Card {
        let thumbs: Vec<Thumb> = self.images.iter().map(|img| img.to_thumb()).collect();
        let owner_name = self.owner.display_name.as_deref().unwrap_or(self.owner.id.as_str());
        let subtitle = if let Some(t) = &self.tracks {
            format!("By {owner_name} • {} songs", t.total)
        } else {
            format!("By {owner_name}")
        };

        Card {
            title: self.name.clone(),
            subtitle,
            thumbs,
            target: Target::Playlist(self.id.clone()),
            round: false,
            links: vec![Link {
                name: owner_name.to_string(),
                id: Some(self.owner.id.clone()),
            }],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpotifyPlaylist {
    pub id: String,
    pub uri: String,
    pub name: String,
    pub description: Option<String>,
    #[serde(default)]
    pub images: Vec<SpotifyImage>,
    pub owner: SpotifyUserPublic,
    pub tracks: Paging<PlaylistTrackItem>,
    #[serde(default)]
    pub external_urls: HashMap<String, String>,
}

impl SpotifyPlaylist {
    pub fn to_collection(&self) -> crate::backend::Collection {
        let thumbs: Vec<Thumb> = self.images.iter().map(|img| img.to_thumb()).collect();
        let owner_name = self.owner.display_name.as_deref().unwrap_or(self.owner.id.as_str());
        let owner_links = vec![Link { name: owner_name.to_string(), id: Some(self.owner.id.clone()) }];
        
        let tracks: Vec<Track> = self.tracks.items.iter().filter_map(|item| {
            item.track.as_ref().map(|t| t.to_track())
        }).collect();

        crate::backend::Collection {
            id: self.id.clone(),
            is_album: false,
            save_id: None,
            title: self.name.clone(),
            subtitle: format!("By {owner_name}"),
            artists: owner_links,
            description: self.description.clone(),
            thumbs,
            tracks,
            set_ids: Vec::new(),
            count: Some(self.tracks.total),
            owned: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlaylistTrackItem {
    pub track: Option<SpotifyTrack>,
    pub added_at: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UserProfile {
    pub id: String,
    pub display_name: Option<String>,
    pub email: Option<String>,
    pub country: Option<String>,
    pub product: Option<String>,
    #[serde(default)]
    pub images: Vec<SpotifyImage>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpotifyDevice {
    pub id: Option<String>,
    pub is_active: bool,
    pub is_restricted: bool,
    pub name: String,
    #[serde(rename = "type")]
    pub device_type: String,
    pub volume_percent: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpotifyPlaybackState {
    pub device: Option<SpotifyDevice>,
    pub repeat_state: Option<String>,
    pub shuffle_state: Option<bool>,
    pub is_playing: bool,
    pub item: Option<SpotifyTrack>,
    pub progress_ms: Option<u64>,
    pub timestamp: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Paging<T> {
    pub items: Vec<T>,
    pub total: u64,
    pub limit: u32,
    pub offset: u32,
    pub next: Option<String>,
    pub previous: Option<String>,
}

impl<T> Default for Paging<T> {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            total: 0,
            limit: 20,
            offset: 0,
            next: None,
            previous: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SearchResultsResponse {
    pub tracks: Option<Paging<SpotifyTrack>>,
    pub albums: Option<Paging<SpotifyAlbumSimple>>,
    pub artists: Option<Paging<SpotifyArtist>>,
    pub playlists: Option<Paging<SpotifyPlaylistSimple>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedTrackItem {
    pub added_at: String,
    pub track: SpotifyTrack,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlayHistoryItem {
    pub track: SpotifyTrack,
    pub played_at: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RecentlyPlayedResponse {
    pub items: Vec<PlayHistoryItem>,
    #[serde(default)]
    pub next: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedAlbumItem {
    pub added_at: String,
    pub album: SpotifyAlbumSimple,
}

fn format_number(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}K", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}
