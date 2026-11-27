//! "Sign in with Google", "Sign in to Spotify", and "Sign in to Discord" windows.
//!
//! Opens the service's normal sign-in page in the system webview (WebView2 on Windows,
//! WKWebView on macOS, WebKitGTK on Linux), waits until the flow lands on the app's
//! site, then hands the session cookies (HttpOnly ones included) to the app.
//!
//! The window runs in a child process (`ytm-rs --login <dir>`): tao and winit crash
//! when both pump windows in one process (STATUS_FATAL_USER_CALLBACK_EXCEPTION), and a
//! separate process also returns all webview memory to the OS once sign-in ends.

use std::path::PathBuf;

#[cfg(not(target_os = "android"))]
use tao::event::{Event, WindowEvent};
#[cfg(not(target_os = "android"))]
use tao::event_loop::{ControlFlow, EventLoopBuilder};
#[cfg(not(target_os = "android"))]
use tao::platform::run_return::EventLoopExtRunReturn;
#[cfg(not(target_os = "android"))]
use tao::window::WindowBuilder;
#[cfg(not(target_os = "android"))]
use wry::{PageLoadEvent, WebContext, WebViewBuilder};

/// Which sign-in.
#[derive(Clone, Copy)]
pub enum Site {
    /// youtube.com, for YouTube Music.
    Google,
    /// open.spotify.com, for the Spotify transfer.
    Spotify,
    /// discord.com, for Rich Presence without needing the local desktop IPC pipe.
    Discord,
}

impl Site {
    fn flag(self) -> &'static str {
        match self {
            Site::Google => FLAG,
            Site::Spotify => SPOTIFY_FLAG,
            Site::Discord => DISCORD_FLAG,
        }
    }

    fn title(self) -> &'static str {
        match self {
            Site::Google => "Sign in to YouTube Music",
            Site::Spotify => "Sign in to Spotify",
            Site::Discord => "Sign in to Discord",
        }
    }

    fn start(self) -> &'static str {
        match self {
            Site::Google => "https://accounts.google.com/ServiceLogin?service=youtube&continue=https%3A%2F%2Fmusic.youtube.com%2F",
            Site::Spotify => "https://accounts.spotify.com/en/login?continue=https%3A%2F%2Fopen.spotify.com%2F",
            Site::Discord => "https://discord.com/login",
        }
    }

    /// Where the flow lands once signed in.
    fn home(self) -> &'static str {
        match self {
            Site::Google => "https://music.youtube.com/",
            Site::Spotify => "https://open.spotify.com/",
            Site::Discord => "https://discord.com/channels/",
        }
    }

    /// The cookie that only a signed-in session has.
    fn session_cookie(self) -> &'static str {
        match self {
            Site::Google => "SAPISID",
            Site::Spotify => "sp_dc",
            Site::Discord => "",
        }
    }
}

pub enum Outcome {
    /// Google: the `Cookie` header value for youtube.com. Spotify: the `sp_dc` cookie's value.
    Cookie(String),
    Cancelled,
    Failed(String),
}

/// Safari's user agent (macOS always reports 10_15_7 here, whatever the version).
#[cfg(target_os = "macos")]
const SAFARI_UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15";

/// Command-line flags that make the binary run only a sign-in window.
pub const FLAG: &str = "--login";
pub const SPOTIFY_FLAG: &str = "--login-spotify";
pub const DISCORD_FLAG: &str = "--login-discord";

#[cfg(target_os = "android")]
static PENDING_LOGIN: std::sync::Mutex<Option<Box<dyn FnOnce(Outcome) + Send>>> = std::sync::Mutex::new(None);

#[cfg(target_os = "android")]
pub fn on_android_sign_in_result(success: bool, cookie_or_error: String) {
    if let Some(done) = PENDING_LOGIN.lock().unwrap_or_else(|e| e.into_inner()).take() {
        if success {
            done(Outcome::Cookie(cookie_or_error));
        } else if !cookie_or_error.is_empty() {
            done(Outcome::Failed(cookie_or_error));
        } else {
            done(Outcome::Cancelled);
        }
    }
}

#[cfg(target_os = "android")]
fn start_android_login(site: Site) -> anyhow::Result<()> {
    let app = crate::android_app().ok_or_else(|| anyhow::anyhow!("no android_app context"))?;
    let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr() as *mut jni::sys::JavaVM)? };
    let mut env = vm.attach_current_thread()?;
    let activity_ptr = app.activity_as_ptr() as jni::sys::jobject;
    anyhow::ensure!(!activity_ptr.is_null(), "activity is null");
    let activity = unsafe { jni::objects::JObject::from_raw(activity_ptr) };

    let start_url = env.new_string(site.start())?;
    let home_url = env.new_string(site.home())?;

    let bridge_cls = crate::media::get_bridge_class(&mut env)?;
    env.call_static_method(
        bridge_cls,
        "startSignIn",
        "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;)V",
        &[
            jni::objects::JValue::Object(&activity),
            jni::objects::JValue::Object(&start_url),
            jni::objects::JValue::Object(&home_url),
        ],
    )?;
    Ok(())
}

/// Show the sign-in window in a child process; `done` is called exactly once.
pub fn spawn(site: Site, profile_dir: PathBuf, done: impl FnOnce(Outcome) + Send + 'static) {
    #[cfg(target_os = "android")]
    {
        let _ = profile_dir;
        let mut slot = PENDING_LOGIN.lock().unwrap_or_else(|e| e.into_inner());
        *slot = Some(Box::new(done));
        drop(slot);

        if let Err(e) = start_android_login(site) {
            on_android_sign_in_result(false, format!("could not start Android sign-in: {e}"));
        }
    }
    #[cfg(not(target_os = "android"))]
    {
        std::thread::Builder::new()
            .name("login".into())
            .spawn(move || {
                let res = std::env::current_exe().and_then(|exe| {
                    let mut cmd = std::process::Command::new(exe);
                    crate::proxy::pass_to(&mut cmd);
                    cmd.arg(site.flag())
                        .arg(&profile_dir)
                        .stdin(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .output()
                });
                done(match res {
                    Err(e) => Outcome::Failed(format!("could not start sign-in window: {e}")),
                    Ok(out) => {
                        let text = String::from_utf8_lossy(&out.stdout);
                        let line = text.lines().last().unwrap_or_default();
                        if let Some(c) = line.strip_prefix("cookie ") {
                            Outcome::Cookie(c.to_owned())
                        } else if let Some(e) = line.strip_prefix("failed ") {
                            Outcome::Failed(e.to_owned())
                        } else if line == "cancelled" {
                            Outcome::Cancelled
                        } else {
                            Outcome::Failed(format!("sign-in window exited unexpectedly ({})", out.status))
                        }
                    }
                })
            })
            .expect("spawn login thread");
    }
}

/// Entry point of the child process: run the window and report on stdout.
#[cfg(not(target_os = "android"))]
pub fn child_main(site: Site, profile_dir: PathBuf) {
    match run(site, profile_dir) {
        Ok(Outcome::Cookie(c)) => println!("cookie {c}"),
        Ok(Outcome::Cancelled) => println!("cancelled"),
        Ok(Outcome::Failed(e)) => println!("failed {e}"),
        Err(e) => println!("failed {e:#}"),
    }
}

#[cfg(target_os = "android")]
pub fn child_main(_site: Site, _profile_dir: PathBuf) {}

/// Put the webview in its window. On Linux it goes in the GTK box tao made for it:
/// wry's plain `build` only works with an X11 window that already exists, and these
/// start hidden (and Wayland has no such window at all).
#[cfg(not(target_os = "android"))]
pub trait BuildIn<'a> {
    fn build_in(self, window: &'a tao::window::Window) -> wry::Result<wry::WebView>;
}

#[cfg(not(target_os = "android"))]
impl<'a> BuildIn<'a> for WebViewBuilder<'a> {
    fn build_in(self, window: &'a tao::window::Window) -> wry::Result<wry::WebView> {
        #[cfg(target_os = "linux")]
        {
            use tao::platform::unix::WindowExtUnix;
            use wry::WebViewBuilderExtUnix;
            self.build_gtk(window.default_vbox().expect("tao makes a vbox by default"))
        }
        #[cfg(not(target_os = "linux"))]
        self.build(window)
    }
}

/// The cookies the browser would send to `url`.
#[cfg(all(not(target_os = "macos"), not(target_os = "android")))]
fn cookies_for(webview: &wry::WebView, url: &str) -> wry::Result<Vec<wry::cookie::Cookie<'static>>> {
    webview.cookies_for_url(url)
}

/// On macOS wry's `cookies_for_url` keeps only cookies set for exactly the page's host, so
/// Google's, set for `.youtube.com`, never came back and signing in never finished.
#[cfg(target_os = "macos")]
fn cookies_for(webview: &wry::WebView, url: &str) -> wry::Result<Vec<wry::cookie::Cookie<'static>>> {
    let host = url::Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_default();
    Ok(webview.cookies()?.into_iter().filter(|c| c.domain().is_some_and(|d| domain_matches(&host, d))).collect())
}

/// Whether a cookie for `domain` (".youtube.com", "youtube.com", "music.youtube.com")
/// goes to `host`.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn domain_matches(host: &str, domain: &str) -> bool {
    let domain = domain.trim_start_matches('.').to_ascii_lowercase();
    let host = host.to_ascii_lowercase();
    !domain.is_empty() && (host == domain || host.ends_with(&format!(".{domain}")))
}

/// Delete the webview profile so the next sign-in starts fresh (on sign-out, and after
/// signing in). The browser processes can hold its files for a moment after the
/// window closes, so it tries again for a few seconds; blocks meanwhile.
pub fn forget(profile_dir: &std::path::Path) {
    for tries in 1..=10 {
        match std::fs::remove_dir_all(profile_dir) {
            Ok(()) => return,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
            Err(e) if tries == 10 => log::warn!("couldn't delete the sign-in window's profile {}: {e}", profile_dir.display()),
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(500)),
        }
    }
}

/// WKWebView has no profile folder (wry ignores the context's on macOS), so each
/// profile gets a data store of its own (macOS 14+; older ones share the default),
/// named by an id kept in the folder. `forget` deletes the folder, so the next sign-in
/// starts from a fresh store.
#[cfg(target_os = "macos")]
fn store_id(profile_dir: &std::path::Path) -> [u8; 16] {
    use sha1::Digest;
    let file = profile_dir.join("store-id");
    if let Ok(saved) = std::fs::read(&file)
        && let Ok(id) = <[u8; 16]>::try_from(saved.as_slice())
    {
        return id;
    }
    let seed = format!("{} {:?} {}", profile_dir.display(), std::time::SystemTime::now(), std::process::id());
    let mut id = [0u8; 16];
    id.copy_from_slice(&sha1::Sha1::digest(seed)[..16]);
    let _ = std::fs::create_dir_all(profile_dir);
    let _ = std::fs::write(&file, id);
    id
}

#[cfg(not(target_os = "android"))]
const DISCORD_TOKEN_JS: &str = r#"(function() {
    try { window.__nm_ls = window.localStorage; } catch (e) {}
    var sent = false;
    function send(raw) {
        if (sent || !raw || typeof raw !== 'string') return;
        var t = raw.trim().replace(/^"+|"+$/g, '');
        if (t.length >= 20 && t.indexOf('Bot ') !== 0 && window.ipc) {
            sent = true;
            window.ipc.postMessage('token:' + t);
        }
    }
    try {
        var origOpen = XMLHttpRequest.prototype.open;
        XMLHttpRequest.prototype.open = function(m, url) {
            this._nm_url = String(url || '');
            return origOpen.apply(this, arguments);
        };
        var origSet = XMLHttpRequest.prototype.setRequestHeader;
        XMLHttpRequest.prototype.setRequestHeader = function(name, value) {
            if (String(name).toLowerCase() === 'authorization' && this._nm_url && this._nm_url.indexOf('/api/') !== -1) {
                send(value);
            }
            return origSet.apply(this, arguments);
        };
    } catch (e) {}
    setInterval(function() {
        if (sent || !location.hostname.endsWith('discord.com') || location.pathname.indexOf('/login') === 0) return;
        try {
            var r = window.__nm_ls && window.__nm_ls.getItem('token');
            if (r) { send(r); return; }
        } catch (e) {}
        try {
            var f = document.createElement('iframe');
            f.style.display = 'none';
            (document.body || document.documentElement).appendChild(f);
            var r2 = f.contentWindow && f.contentWindow.localStorage && f.contentWindow.localStorage.getItem('token');
            f.remove();
            if (r2) send(r2);
        } catch (e) {}
    }, 400);
})();"#;

#[cfg(not(target_os = "android"))]
fn run(site: Site, profile_dir: PathBuf) -> anyhow::Result<Outcome> {
    let mut event_loop = EventLoopBuilder::<Option<String>>::with_user_event().build();

    let window = WindowBuilder::new()
        .with_title(site.title())
        .with_inner_size(tao::dpi::LogicalSize::new(480.0, 720.0))
        .build(&event_loop)?;

    let proxy = event_loop.create_proxy();
    #[cfg(target_os = "macos")]
    let store = store_id(&profile_dir);
    let mut context = WebContext::new(Some(profile_dir));
    let mut builder = WebViewBuilder::new_with_web_context(&mut context);
    #[cfg(target_os = "macos")]
    {
        use wry::WebViewBuilderExtDarwin;
        // WKWebView's own user agent has no "Version/… Safari/…", so YouTube Music takes it
        // for an unknown browser and shows "not optimized for your browser" instead of the
        // site. Say it's Safari, which is the engine it is.
        builder = builder.with_data_store_identifier(store).with_user_agent(SAFARI_UA);
    }
    if matches!(site, Site::Discord) {
        let ipc_proxy = proxy.clone();
        builder = builder
            .with_initialization_script(DISCORD_TOKEN_JS)
            .with_ipc_handler(move |req: wry::http::Request<String>| {
                if let Some(token) = req.body().strip_prefix("token:") {
                    let _ = ipc_proxy.send_event(Some(token.to_owned()));
                }
            });
    }
    // Google binds a sign-in from a browser that offers device-bound sessions to a key
    // only that browser holds (`__Secure-1PSIDRTS`, renewed every 10 minutes), so the
    // copy the app takes stops working after some hours. Without them Google signs in
    // the way it does Firefox and Safari, and the copy lasts.
    let webview = crate::proxy::webview(builder, matches!(site, Site::Google))
        .with_url(site.start())
        .with_on_page_load_handler(move |ev, url| {
            if !matches!(site, Site::Discord) && matches!(ev, PageLoadEvent::Finished) && url.starts_with(site.home()) {
                let _ = proxy.send_event(None);
            }
        })
        .build_in(&window)?;

    let mut outcome = Outcome::Cancelled;
    event_loop.run_return(|event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(Some(token)) => {
                outcome = Outcome::Cookie(token);
                *flow = ControlFlow::Exit;
            }
            Event::UserEvent(None) => match cookies_for(&webview, site.home()) {
                Ok(cookies) => {
                    // Landing there while signed out also fires this; only a signed-in
                    // session has the session cookie (SAPISID, sp_dc).
                    if let Some(c) = cookies.iter().find(|c| c.name() == site.session_cookie()) {
                        outcome = Outcome::Cookie(match site {
                            Site::Spotify => c.value().to_owned(),
                            Site::Google => cookies.iter().map(|c| format!("{}={}", c.name(), c.value())).collect::<Vec<_>>().join("; "),
                            Site::Discord => unreachable!(),
                        });
                        *flow = ControlFlow::Exit;
                    }
                }
                Err(e) => {
                    outcome = Outcome::Failed(format!("could not read cookies: {e}"));
                    *flow = ControlFlow::Exit;
                }
            },
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => *flow = ControlFlow::Exit,
            _ => {}
        }
    });
    drop(webview);
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::domain_matches;

    #[test]
    fn parent_domain_cookies_go_to_subdomains() {
        assert!(domain_matches("music.youtube.com", ".youtube.com"));
        assert!(domain_matches("music.youtube.com", "youtube.com"));
        assert!(domain_matches("music.youtube.com", "music.youtube.com"));
        assert!(!domain_matches("music.youtube.com", "accounts.google.com"));
        assert!(!domain_matches("music.youtube.com", "tube.com"));
        assert!(!domain_matches("evilyoutube.com", ".youtube.com"));
    }
}
