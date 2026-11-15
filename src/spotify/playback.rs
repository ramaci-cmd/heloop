//! Spotify Playback Controller & State Synchronization Subsystem.
//!
//! Bridges user transport actions (Play, Pause, Next, Prev, Seek, Volume)
//! to either the Android App Remote IPC bridge or the Web API Connect endpoint.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use serde::{Deserialize, Serialize};
use super::model::{SpotifyDevice, SpotifyTrack};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlaybackBackend {
    AndroidAppRemote,
    WebApiConnect,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct UnifiedPlaybackState {
    pub is_playing: bool,
    pub is_connected: bool,
    pub track: Option<SpotifyTrack>,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub device_name: Option<String>,
    pub backend: Option<PlaybackBackend>,
}

/// Thread-safe lock-free playback monitor for the UI render loop.
pub struct PlaybackStatusMonitor {
    pub is_playing: AtomicBool,
    pub is_connected: AtomicBool,
    pub position_ms: AtomicU64,
    pub duration_ms: AtomicU64,
}

impl Default for PlaybackStatusMonitor {
    fn default() -> Self {
        Self {
            is_playing: AtomicBool::new(false),
            is_connected: AtomicBool::new(false),
            position_ms: AtomicU64::new(0),
            duration_ms: AtomicU64::new(0),
        }
    }
}

impl PlaybackStatusMonitor {
    pub fn update(&self, is_playing: bool, is_connected: bool, pos_ms: u64, dur_ms: u64) {
        self.is_playing.store(is_playing, Ordering::Release);
        self.is_connected.store(is_connected, Ordering::Release);
        self.position_ms.store(pos_ms, Ordering::Release);
        self.duration_ms.store(dur_ms, Ordering::Release);
    }

    pub fn snapshot(&self) -> (bool, bool, u64, u64) {
        (
            self.is_playing.load(Ordering::Acquire),
            self.is_connected.load(Ordering::Acquire),
            self.position_ms.load(Ordering::Acquire),
            self.duration_ms.load(Ordering::Acquire),
        )
    }
}
