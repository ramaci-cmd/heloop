//! Stub solver for Spotify Edition (rquickjs deprecated per KNOWN_ISSUES.md).
use std::path::{Path, PathBuf};

#[derive(Clone, Default)]
pub struct Player {
    pub id: String,
    pub sts: u32,
}

pub struct Solver {
    _dir: PathBuf,
}

impl Solver {
    pub fn new(data_dir: &Path) -> Self {
        Self { _dir: data_dir.to_path_buf() }
    }

    pub async fn player(&self, _http: &reqwest::Client) -> anyhow::Result<Player> {
        Ok(Player::default())
    }

    pub fn ready(&self) -> bool {
        true
    }

    pub async fn warm(&self, _http: &reqwest::Client) -> anyhow::Result<()> {
        Ok(())
    }

    pub async fn solve(&self, _player: &Player, n: Option<String>, sig: Option<String>) -> anyhow::Result<(Option<String>, Option<String>)> {
        Ok((n, sig))
    }
}
