//! Core Spotify subsystem: Authentication, Web API Client, Domain Models, and Playback.

pub mod auth;
pub mod client;
pub mod model;
pub mod playback;

pub use auth::{AuthTokens, PkceSession, DEFAULT_SPOTIFY_CLIENT_ID, DEFAULT_REDIRECT_URI};
pub use client::{SpotifyClient, SpotifyApiError};
pub use model::*;
pub use playback::{PlaybackBackend, PlaybackStatusMonitor, UnifiedPlaybackState};
