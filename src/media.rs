//! OS media integration (Windows SMTC / MPRIS / macOS Now Playing) via souvlaki,
//! plus the previous / play-pause / next buttons on the Windows taskbar thumbnail.
//! On Android, integrates with Java/Kotlin MediaPlaybackService and Android MediaSession via JNI.

#[cfg(windows)]
mod thumbbar;

#[cfg(not(target_os = "android"))]
use std::sync::Arc;

#[cfg(not(target_os = "android"))]
use crossbeam_channel::Sender;
#[cfg(not(target_os = "android"))]
use souvlaki::{MediaControls, MediaMetadata, MediaPlayback, PlatformConfig};

#[cfg(not(target_os = "android"))]
pub use souvlaki::MediaControlEvent;

#[cfg(target_os = "android")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaControlEvent {
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
    Stop,
}

#[cfg(target_os = "android")]
struct AndroidMediaSender {
    tx: crossbeam_channel::Sender<MediaControlEvent>,
    wake: std::sync::Arc<dyn Fn() + Send + Sync>,
}

#[cfg(target_os = "android")]
static ANDROID_MEDIA: std::sync::OnceLock<AndroidMediaSender> = std::sync::OnceLock::new();
#[cfg(target_os = "android")]
static BRIDGE_CLASS: std::sync::OnceLock<jni::objects::GlobalRef> = std::sync::OnceLock::new();

#[cfg(target_os = "android")]
fn with_jni_env<F, R>(f: F) -> Option<R>
where
    F: FnOnce(&mut jni::JNIEnv) -> Result<R, jni::errors::Error>,
{
    let app = crate::android_app()?;
    let vm_ptr = app.vm_as_ptr() as *mut jni::sys::JavaVM;
    if vm_ptr.is_null() {
        return None;
    }
    let jvm = unsafe { jni::JavaVM::from_raw(vm_ptr).ok()? };
    let mut env = jvm.attach_current_thread().ok()?;
    let res = match f(&mut env) {
        Ok(val) => Some(val),
        Err(err) => {
            log::warn!("JNI operation failed: {err:?}");
            None
        }
    };
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
    }
    res
}

#[cfg(target_os = "android")]
pub(crate) fn get_bridge_class(env: &mut jni::JNIEnv) -> Result<&'static jni::objects::GlobalRef, jni::errors::Error> {
    if let Some(gref) = BRIDGE_CLASS.get() {
        return Ok(gref);
    }

    let gref: jni::objects::GlobalRef = (|| -> Result<jni::objects::GlobalRef, jni::errors::Error> {
        // 1. Direct class lookup (succeeds if context ClassLoader is app loader)
        if let Ok(cls) = env.find_class("com/notmusic/app/NativeBridge") {
            return env.new_global_ref(cls);
        }
        if env.exception_check().unwrap_or(false) {
            let _ = env.exception_clear();
        }

        // 2. ClassLoader lookup via NativeActivity
        let app = crate::android_app().ok_or(jni::errors::Error::JavaException)?;
        let activity_ptr = app.activity_as_ptr() as jni::sys::jobject;
        if activity_ptr.is_null() {
            return Err(jni::errors::Error::JavaException);
        }
        let activity = unsafe { jni::objects::JObject::from_raw(activity_ptr) };
        let class_loader = env.call_method(
            &activity,
            "getClassLoader",
            "()Ljava/lang/ClassLoader;",
            &[],
        )?.l()?;

        let class_name = env.new_string("com.notmusic.app.NativeBridge")?;
        let cls_obj = env.call_method(
            &class_loader,
            "loadClass",
            "(Ljava/lang/String;)Ljava/lang/Class;",
            &[jni::objects::JValue::Object(&class_name)],
        )?.l()?;

        env.new_global_ref(cls_obj)
    })()?;

    let _ = BRIDGE_CLASS.set(gref);
    BRIDGE_CLASS.get().ok_or(jni::errors::Error::JavaException)
}

#[cfg(target_os = "android")]
fn start_android_service() {
    with_jni_env(|env| {
        let app = match crate::android_app() {
            Some(a) => a,
            None => return Ok(()),
        };
        let activity_ptr = app.activity_as_ptr() as jni::sys::jobject;
        if activity_ptr.is_null() {
            return Ok(());
        }
        let activity = unsafe { jni::objects::JObject::from_raw(activity_ptr) };
        let bridge_class = get_bridge_class(env)?;
        env.call_static_method(
            bridge_class,
            "startMediaService",
            "(Landroid/content/Context;)V",
            &[jni::objects::JValue::Object(&activity)],
        )?;
        Ok(())
    });
}

#[cfg(target_os = "android")]
fn jni_update_metadata(title: &str, artist: &str, album: Option<&str>, cover: Option<&str>, secs: Option<u32>) {
    with_jni_env(|env| {
        let bridge_class = get_bridge_class(env)?;
        let j_title = env.new_string(title)?;
        let j_artist = env.new_string(artist)?;
        let j_album = match album {
            Some(a) => env.new_string(a)?.into(),
            None => jni::objects::JObject::null(),
        };
        let j_cover = match cover {
            Some(c) => env.new_string(c)?.into(),
            None => jni::objects::JObject::null(),
        };
        let duration = secs.unwrap_or(0) as i64;
        env.call_static_method(
            bridge_class,
            "updateMetadata",
            "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;J)V",
            &[
                jni::objects::JValue::Object(&j_title),
                jni::objects::JValue::Object(&j_artist),
                jni::objects::JValue::Object(&j_album),
                jni::objects::JValue::Object(&j_cover),
                jni::objects::JValue::Long(duration),
            ],
        )?;
        Ok(())
    });
}

#[cfg(target_os = "android")]
fn jni_update_playback_state(playing: bool, position_secs: i64) {
    with_jni_env(|env| {
        let bridge_class = get_bridge_class(env)?;
        env.call_static_method(
            bridge_class,
            "updatePlaybackState",
            "(ZJ)V",
            &[
                jni::objects::JValue::Bool(if playing { 1 } else { 0 }),
                jni::objects::JValue::Long(position_secs),
            ],
        )?;
        Ok(())
    });
}

#[cfg(target_os = "android")]
pub fn start_android_spotify_auth(auth_url: &str) {
    with_jni_env(|env| {
        let bridge_ref = get_bridge_class(env)?;
        let url_jstr = env.new_string(auth_url)?;
        let app = crate::android_app().ok_or(jni::errors::Error::JavaException)?;
        let activity_ptr = app.activity_as_ptr() as jni::sys::jobject;
        if activity_ptr.is_null() {
            return Err(jni::errors::Error::JavaException);
        }
        let activity = unsafe { jni::objects::JObject::from_raw(activity_ptr) };
        env.call_static_method(
            bridge_ref,
            "startSpotifyAuth",
            "(Landroid/content/Context;Ljava/lang/String;)V",
            &[
                jni::objects::JValue::Object(&activity),
                jni::objects::JValue::Object(&url_jstr),
            ],
        )?;
        Ok(())
    });
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_notmusic_app_NativeBridge_onMediaCommand(
    _env: jni::JNIEnv,
    _class: jni::objects::JClass,
    command_id: jni::sys::jint,
) {
    let event = match command_id {
        1 => MediaControlEvent::Play,
        2 => MediaControlEvent::Pause,
        3 => MediaControlEvent::Toggle,
        4 => MediaControlEvent::Next,
        5 => MediaControlEvent::Previous,
        6 => MediaControlEvent::Stop,
        _ => return,
    };
    if let Some(bridge) = ANDROID_MEDIA.get() {
        let _ = bridge.tx.send(event);
        (bridge.wake)();
    }
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_notmusic_app_NativeBridge_onSeekTo(
    _env: jni::JNIEnv,
    _class: jni::objects::JClass,
    _pos_ms: jni::sys::jlong,
) {
    // Reserved for seek synchronization
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_notmusic_app_NativeBridge_onSignInResult(
    mut env: jni::JNIEnv,
    _class: jni::objects::JClass,
    success: jni::sys::jboolean,
    cookie_or_error: jni::objects::JString,
) {
    let is_success = success != 0;
    let text = match env.get_string(&cookie_or_error) {
        Ok(s) => s.into(),
        Err(_) => String::new(),
    };
    crate::login::on_android_sign_in_result(is_success, text);
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_notmusic_app_NativeBridge_onAuthCallback(
    mut env: jni::JNIEnv,
    _class: jni::objects::JClass,
    code: jni::objects::JString,
    state: jni::objects::JString,
    error: jni::objects::JString,
) {
    let code_str = match env.get_string(&code) {
        Ok(s) => s.into(),
        Err(_) => String::new(),
    };
    let state_str = match env.get_string(&state) {
        Ok(s) => s.into(),
        Err(_) => String::new(),
    };
    let error_str = match env.get_string(&error) {
        Ok(s) => s.into(),
        Err(_) => String::new(),
    };
    crate::spotify::auth::on_auth_callback(code_str, state_str, error_str);
}

#[cfg(not(target_os = "android"))]
pub struct Media {
    controls: MediaControls,
    /// The play state last sent, so the per-frame sync only reports changes.
    playing: Option<bool>,
    #[cfg(windows)]
    thumbbar: Option<Box<std::cell::RefCell<Option<thumbbar::ThumbBar>>>>,
}

#[cfg(target_os = "android")]
pub struct Media {
    playing: Option<bool>,
    service_started: bool,
    current_title: Option<String>,
    current_artist: Option<String>,
    current_album: Option<String>,
    current_cover: Option<String>,
    current_duration: Option<u32>,
}

impl Media {
    #[cfg(not(target_os = "android"))]
    pub fn new(
        hwnd: Option<*mut std::ffi::c_void>,
        tx: Sender<MediaControlEvent>,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Option<Self> {
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
        let config = PlatformConfig { display_name: "notMusic", dbus_name: "notmusic", hwnd };
        let mut controls = MediaControls::new(config)
            .map_err(|e| log::warn!("media controls unavailable: {e:?}"))
            .ok()?;
        let (smtc_tx, smtc_wake) = (tx.clone(), wake.clone());
        controls
            .attach(move |ev| {
                let _ = smtc_tx.send(ev);
                smtc_wake();
            })
            .map_err(|e| log::warn!("media controls attach failed: {e:?}"))
            .ok()?;
        #[cfg(windows)]
        let thumbbar = hwnd.and_then(|h| thumbbar::ThumbBar::install(h, tx, wake));
        #[cfg(not(windows))]
        let _ = (tx, wake);
        Some(Self {
            controls,
            playing: None,
            #[cfg(windows)]
            thumbbar,
        })
    }

    #[cfg(target_os = "android")]
    pub fn new(
        _hwnd: Option<*mut std::ffi::c_void>,
        tx: crossbeam_channel::Sender<MediaControlEvent>,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Option<Self> {
        let wake = std::sync::Arc::new(wake);
        let _ = ANDROID_MEDIA.set(AndroidMediaSender { tx, wake });
        Some(Self {
            playing: None,
            service_started: false,
            current_title: None,
            current_artist: None,
            current_album: None,
            current_cover: None,
            current_duration: None,
        })
    }

    #[cfg(not(target_os = "android"))]
    pub fn set_track(&mut self, title: &str, artist: &str, album: Option<&str>, cover: Option<&str>, secs: Option<u32>) {
        let _ = self.controls.set_metadata(MediaMetadata {
            title: Some(title),
            artist: Some(artist),
            album,
            cover_url: cover,
            duration: secs.map(|s| std::time::Duration::from_secs(s as u64)),
        });
    }

    #[cfg(target_os = "android")]
    pub fn set_track(&mut self, title: &str, artist: &str, album: Option<&str>, cover: Option<&str>, secs: Option<u32>) {
        self.current_title = Some(title.to_owned());
        self.current_artist = Some(artist.to_owned());
        self.current_album = album.map(str::to_owned);
        self.current_cover = cover.map(str::to_owned);
        self.current_duration = secs;
        if self.service_started {
            jni_update_metadata(title, artist, album, cover, secs);
        }
    }

    #[cfg(not(target_os = "android"))]
    pub fn set_playing(&mut self, playing: bool) {
        if self.playing == Some(playing) {
            return;
        }
        self.playing = Some(playing);
        let _ = self.controls.set_playback(if playing {
            MediaPlayback::Playing { progress: None }
        } else {
            MediaPlayback::Paused { progress: None }
        });
        #[cfg(windows)]
        if let Some(bar) = self.thumbbar.as_ref().and_then(|c| c.try_borrow_mut().ok()).as_mut().and_then(|b| b.as_mut()) {
            bar.set_playing(playing);
        }
    }

    #[cfg(target_os = "android")]
    pub fn set_playing(&mut self, playing: bool) {
        if self.playing == Some(playing) {
            return;
        }
        self.playing = Some(playing);
        if playing {
            if !self.service_started {
                self.service_started = true;
                start_android_service();
                if let (Some(title), Some(artist)) = (&self.current_title, &self.current_artist) {
                    jni_update_metadata(
                        title,
                        artist,
                        self.current_album.as_deref(),
                        self.current_cover.as_deref(),
                        self.current_duration,
                    );
                }
            }
            jni_update_playback_state(true, 0);
        } else if self.service_started {
            jni_update_playback_state(false, 0);
        }
    }
}
