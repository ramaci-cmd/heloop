//! Cloudflare Turnstile for the Better Lyrics API, completed the same way the browser
//! extension does: the API's own challenge page runs in a real browser engine
//! (WebView2) and its widget reports the token.

use std::path::PathBuf;

pub const FLAG: &str = "--turnstile";

#[cfg(not(target_os = "android"))]
mod desktop {
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    use tao::event::{Event, StartCause, WindowEvent};
    use tao::event_loop::{ControlFlow, EventLoopBuilder};
    use tao::platform::run_return::EventLoopExtRunReturn;
    use tao::window::WindowBuilder;
    use wry::{WebContext, WebViewBuilder};

    use crate::login::BuildIn;
    use super::FLAG;

    const CHALLENGE: &str = "https://lyrics.api.dacubeking.com/challenge";
    const SHOW_AFTER: Duration = Duration::from_secs(5);
    const GIVE_UP_AFTER: Duration = Duration::from_secs(120);

    const BRIDGE: &str = r#"
window.addEventListener('message', function (e) {
  if (e.data && typeof e.data.type === 'string' && e.data.type.indexOf('turnstile-') === 0) {
    window.ipc.postMessage(JSON.stringify(e.data));
  }
});
"#;

    pub fn obtain(profile_dir: PathBuf) -> anyhow::Result<String> {
        let exe = std::env::current_exe()?;
        let mut cmd = std::process::Command::new(exe);
        crate::proxy::pass_to(&mut cmd);
        let out = cmd
            .arg(FLAG)
            .arg(&profile_dir)
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()?;
        let text = String::from_utf8_lossy(&out.stdout);
        let line = text.lines().last().unwrap_or_default();
        if let Some(t) = line.strip_prefix("token ") {
            Ok(t.to_owned())
        } else if let Some(e) = line.strip_prefix("failed ") {
            anyhow::bail!("lyrics verification failed: {e}")
        } else {
            anyhow::bail!("lyrics verification window exited ({})", out.status)
        }
    }

    pub fn child_main(profile_dir: PathBuf) {
        match run(profile_dir) {
            Ok(token) => println!("token {token}"),
            Err(e) => println!("failed {e:#}"),
        }
    }

    fn run(profile_dir: PathBuf) -> anyhow::Result<String> {
        let mut event_loop = EventLoopBuilder::<String>::with_user_event().build();
        #[cfg(target_os = "macos")]
        {
            use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
            event_loop.set_activation_policy(ActivationPolicy::Accessory);
        }
        let window = WindowBuilder::new()
            .with_title("Lyrics verification")
            .with_inner_size(tao::dpi::LogicalSize::new(360.0, 120.0))
            .with_resizable(false)
            .with_visible(false)
            .build(&event_loop)?;

        let mut context = WebContext::new(Some(profile_dir));
        let proxy = event_loop.create_proxy();
        let builder = WebViewBuilder::new_with_web_context(&mut context)
            .with_initialization_script(BRIDGE)
            .with_ipc_handler(move |req: wry::http::Request<String>| {
                let msg = req.body();
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(msg)
                    && let Some(token) = v.get("token").and_then(|t| t.as_str())
                {
                    let _ = proxy.send_event(token.to_owned());
                }
            })
            .with_url(CHALLENGE);
        let _webview = crate::proxy::webview(builder, false).build_in(&window)?;

        let (mut visible, mut result) = (false, None);
        let started = Instant::now();
        event_loop.run_return(|event, _, control_flow| {
            *control_flow = ControlFlow::WaitUntil(started + SHOW_AFTER);
            match event {
                Event::NewEvents(StartCause::ResumeTimeReached { .. }) if !visible => {
                    visible = true;
                    window.set_visible(true);
                    *control_flow = ControlFlow::WaitUntil(started + GIVE_UP_AFTER);
                }
                Event::NewEvents(StartCause::ResumeTimeReached { .. }) => {
                    *control_flow = ControlFlow::Exit;
                }
                Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                    *control_flow = ControlFlow::Exit;
                }
                Event::UserEvent(token) => {
                    result = Some(token);
                    *control_flow = ControlFlow::Exit;
                }
                _ => {}
            }
        });
        result.ok_or_else(|| anyhow::anyhow!("challenge cancelled or timed out"))
    }
}

#[cfg(not(target_os = "android"))]
pub use desktop::{child_main, obtain};

#[cfg(target_os = "android")]
pub fn obtain(_profile_dir: PathBuf) -> anyhow::Result<String> {
    anyhow::bail!("Turnstile web challenge unavailable on native Android APK")
}

#[cfg(target_os = "android")]
pub fn child_main(_profile_dir: PathBuf) {}
