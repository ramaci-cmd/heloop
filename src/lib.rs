pub mod appicon;
pub mod apple;
pub mod artist_signature;
pub mod fullscreen;
pub mod proxy;
pub mod renderer;
pub mod art;
pub mod audio;
pub mod audio_cache;
pub mod backend;
pub mod bidi;
pub mod deeplink;
pub mod discord;
pub mod dash;
pub mod downloads;
pub mod hires;
pub mod images;
pub mod jam;
pub mod innertube;
pub mod jsc;
pub mod lastfm;
pub mod logging;
pub mod login;
pub mod local_data;
pub mod lyrics;
pub mod media;
pub mod model;
pub mod motion;
pub mod opus;
pub mod preset;
pub mod recommendation;
pub mod shader;
pub mod sponsorblock;
pub mod spotify;
pub mod stream;
pub mod theme;
pub mod transfer;
pub mod transition;
pub mod translate;
pub mod tray;
pub mod turnstile;
pub mod ui;
pub mod update;
pub mod webmusic;
pub mod ytdlp;
pub mod ytm;
pub mod vault;
#[cfg(windows)]
pub mod wasapi_exclusive;
pub mod ytmapi;

pub const DEFAULT_SIZE: [f32; 2] = [1100.0, 740.0];
pub const MIN_SIZE: [f32; 2] = [760.0, 480.0];
pub const BUILD_NUMBER: &str = "5";

#[cfg(target_os = "android")]
static ANDROID_APP: std::sync::OnceLock<winit::platform::android::activity::AndroidApp> = std::sync::OnceLock::new();

#[cfg(target_os = "android")]
pub fn android_app() -> Option<&'static winit::platform::android::activity::AndroidApp> {
    ANDROID_APP.get()
}

pub fn data_dir() -> std::path::PathBuf {
    if let Some(d) = std::env::var_os("YTM_DATA_DIR") {
        return d.into();
    }
    #[cfg(target_os = "android")]
    {
        if let Some(app) = android_app() {
            if let Some(p) = app.internal_data_path() {
                return p;
            }
        }
        if let Ok(p) = std::env::var("ANDROID_DATA_DIR") {
            return std::path::PathBuf::from(p);
        }
        std::path::PathBuf::from("/data/data/com.heloop.app/files")
    }
    #[cfg(not(target_os = "android"))]
    {
        if let Some(dir) = update::portable_dir() {
            return dir.join("data");
        }
        directories::ProjectDirs::from("", "", "Heloop").expect("no home directory").data_dir().to_path_buf()
    }
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: winit::platform::android::activity::AndroidApp) {
    use std::sync::Arc;
    use crossbeam_channel::unbounded;

    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("heloop"),
    );
    log::info!("heloop android_main starting");

    let _ = ANDROID_APP.set(app.clone());

    let data_dir = data_dir();
    let _ = std::fs::create_dir_all(&data_dir);
    proxy::init(&data_dir);
    stream::init_dev_hooks();

    let viewport = egui::ViewportBuilder::default()
        .with_title("heloop")
        .with_app_id("heloop");

    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Glow,
        android_app: Some(app),
        multisampling: 0,
        depth_buffer: 0,
        stencil_buffer: 0,
        persistence_path: Some(data_dir.join("app.ron")),
        ..Default::default()
    };

    let run = eframe::run_native(
        "heloop",
        options,
        Box::new(move |cc| {
            let ctx = cc.egui_ctx.clone();
            theme::install_style(&ctx);
            theme::install_fonts(&ctx, "inter");

            static CTX: std::sync::OnceLock<egui::Context> = std::sync::OnceLock::new();
            let _ = CTX.set(ctx.clone());
            let wake = || {
                if let Some(c) = CTX.get() {
                    c.request_repaint();
                }
            };

            let volume = cc
                .storage
                .and_then(|s| s.get_string("volume"))
                .and_then(|v| v.parse().ok())
                .unwrap_or(0.8f32);
            let log_setting = cc.storage.and_then(|s| s.get_string("log_volume"));
            let log_volume = log_setting.as_deref().is_none_or(|v| v == "1");
            let volume = if log_setting.is_none() { volume.cbrt() } else { volume };

            let device = None;

            let (audio_tx, audio_rx) = unbounded();
            let audio = audio::spawn(volume, log_volume, device, audio_tx, wake);

            let (resp_tx, resp_rx) = unbounded();
            let backend = backend::Backend::new(data_dir.clone(), resp_tx, audio.clone(), Arc::new(wake))?;

            egui_extras::install_image_loaders(&ctx);
            ctx.add_bytes_loader(Arc::new(images::HttpImages::new(backend.clone())));

            let (media_tx, media_rx) = unbounded();
            let media = media::Media::new(None, media_tx, wake);

            let bg = match &cc.gl {
                Some(gl) => shader::Background::new(gl).map_err(|e| log::warn!("background shader unavailable: {e:#}")).ok(),
                _ => None,
            };

            Ok(Box::new(ui::App::new(
                backend,
                audio,
                ui::Channels { resp_rx, audio_rx, media_rx },
                media,
                bg,
                true, // no tray on android
                cc.storage,
            )))
        }),
    );
    if let Err(e) = run {
        log::error!("eframe run_native error: {e:?}");
    }
}
