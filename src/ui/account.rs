//! The Google and Spotify sign-in windows, and uploading songs to the account.

use std::sync::atomic::Ordering;

use crate::backend::Req;

use super::App;

impl App {
    /// Open the system file picker for songs to upload; it runs on its own thread.
    pub(super) fn pick_uploads(&self, ctx: &egui::Context) {
        #[cfg(not(target_os = "android"))]
        {
            let (slot, ctx) = (self.picked_uploads.clone(), ctx.clone());
            std::thread::spawn(move || {
                let files = rfd::FileDialog::new().set_title("Upload music").add_filter("Audio", UPLOAD_EXTS).pick_files();
                if let Some(files) = files {
                    *slot.lock().unwrap() = Some(files);
                    ctx.request_repaint();
                }
            });
        }
        #[cfg(target_os = "android")]
        let _ = ctx;
    }

    pub(super) fn upload_files(&mut self, files: Vec<std::path::PathBuf>) {
        let (ok, skipped): (Vec<_>, Vec<_>) = files.into_iter().partition(|f| {
            f.extension().and_then(|e| e.to_str()).is_some_and(|e| UPLOAD_EXTS.contains(&e.to_ascii_lowercase().as_str()))
        });
        if !self.logged_in {
            self.toast("Sign in to upload music");
        } else if ok.is_empty() {
            if !skipped.is_empty() {
                self.toast("notMusic only takes MP3, M4A, FLAC, OGG, and WMA files");
            }
        } else {
            self.toast(if ok.len() == 1 { "Uploading 1 song…".to_owned() } else { format!("Uploading {} songs…", ok.len()) });
            self.backend.request(Req::Upload(ok));
        }
    }

    pub(super) fn start_spotify_sign_in(&self, ctx: &egui::Context) {
        let xfer = self.transfer.clone();
        if xfer.signing_in.swap(true, Ordering::Relaxed) {
            return;
        }
        let (backend, ctx) = (self.backend.clone(), ctx.clone());
        crate::login::spawn(crate::login::Site::Spotify, xfer.spotify_profile(), move |outcome| {
            match outcome {
                crate::login::Outcome::Cookie(c) => xfer.set_cookie(Some(c), &backend),
                crate::login::Outcome::Cancelled => {}
                crate::login::Outcome::Failed(e) => backend.report_error(format!("Spotify sign-in window failed: {e}")),
            }
            xfer.signing_in.store(false, Ordering::Relaxed);
            ctx.request_repaint();
        });
    }

    pub(super) fn start_google_sign_in(&self, ctx: &egui::Context) {
        if self.signing_in.swap(true, Ordering::Relaxed) {
            return;
        }
        let (backend, signing_in, ctx) = (self.backend.clone(), self.signing_in.clone(), ctx.clone());
        let profile = crate::data_dir().join("profile");
        crate::login::spawn(crate::login::Site::Google, profile, move |outcome| {
            match outcome {
                crate::login::Outcome::Cookie(c) => backend.request(Req::SetCookie(c)),
                crate::login::Outcome::Cancelled => {}
                crate::login::Outcome::Failed(e) => backend.report_error(format!("YouTube Music sign-in window failed: {e}")),
            }
            signing_in.store(false, Ordering::Relaxed);
            ctx.request_repaint();
        });
    }

    pub(super) fn start_sign_in(&mut self, ctx: &egui::Context) {
        if self.spotify_signing_in {
            return;
        }
        let has_custom_id = !self.spotify_client_id.trim().is_empty()
            || std::env::var("SPOTIFY_CLIENT_ID").ok().is_some_and(|s| !s.trim().is_empty());
        self.spotify_signing_in = true;

        if has_custom_id {
            #[cfg(target_os = "android")]
            let redirect_uri = crate::spotify::DEFAULT_REDIRECT_URI.to_string();
            #[cfg(not(target_os = "android"))]
            let redirect_uri = crate::spotify::auth::DESKTOP_REDIRECT_URI.to_string();
            self.backend.request(Req::SpotifyStartAuth { redirect_uri });
        } else {
            let (backend, xfer, ctx) = (self.backend.clone(), self.transfer.clone(), ctx.clone());
            crate::login::spawn(crate::login::Site::Spotify, xfer.spotify_profile(), move |outcome| {
                match outcome {
                    crate::login::Outcome::Cookie(sp_dc) => {
                        backend.request(Req::SpotifyLoginCookie(sp_dc.clone()));
                        xfer.set_cookie(Some(sp_dc), &backend);
                    }
                    crate::login::Outcome::Cancelled => {
                        backend.request(Req::SpotifyCancelAuth);
                    }
                    crate::login::Outcome::Failed(e) => {
                        backend.report_error(format!("Spotify sign-in window failed: {e}"));
                    }
                }
                ctx.request_repaint();
            });
        }
        ctx.request_repaint();
    }

    pub(super) fn cancel_spotify_sign_in(&mut self) {
        self.spotify_signing_in = false;
    }
}

/// File types YouTube Music accepts for upload.
const UPLOAD_EXTS: &[&str] = &["mp3", "m4a", "flac", "ogg", "wma"];
