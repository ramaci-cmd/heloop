//! App chrome: background, sidebar, top bar, player bar, queue drawer, toasts.

use egui::{Align2, Color32, Pos2, Rect, Sense, Ui, Vec2, pos2, vec2};

use super::widgets::{self, icon_at, icon_button, named, paint_cover, text_at};
use super::{Action, App, LibTab, NpTab, Page, Repeat, fmt_time, glyphs};
use crate::model::Target;
use crate::shader::Params;
use crate::theme::{self, icon};

// ------------------------------------------------------------------ background

/// Vertical gradient (top colour → bottom colour) over `rect`.
pub fn vgradient(painter: &egui::Painter, rect: Rect, top: Color32, bottom: Color32) {
    gradient(painter, rect, [top, top, bottom, bottom]);
}

/// Horizontal gradient (left colour → right colour) over `rect`.
pub fn hgradient(painter: &egui::Painter, rect: Rect, left: Color32, right: Color32) {
    gradient(painter, rect, [left, right, left, right]);
}

/// Corner colours: left top, right top, left bottom, right bottom.
fn gradient(painter: &egui::Painter, rect: Rect, c: [Color32; 4]) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), c[0]);
    mesh.colored_vertex(rect.right_top(), c[1]);
    mesh.colored_vertex(rect.left_bottom(), c[2]);
    mesh.colored_vertex(rect.right_bottom(), c[3]);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 3, 2);
    painter.add(egui::Shape::mesh(mesh));
}

/// The background mode browse pages use: the theme's own choice, else whatever now
/// playing uses.
fn page_mode(look: &crate::preset::Preset) -> crate::preset::BgMode {
    use crate::preset::{BgMode, PageBg};
    match look.app.page_bg {
        PageBg::Same => look.background.mode,
        PageBg::Static => BgMode::CoverStatic,
        PageBg::Accent => BgMode::AccentGradient,
        PageBg::Solid => BgMode::Solid,
    }
}

/// Whether the pages' background moves while music plays (static themes need no frames).
pub fn pages_bg_moves(look: &crate::preset::Preset) -> bool {
    use crate::preset::BgMode;
    let b = &look.background;
    matches!(page_mode(look), BgMode::Kawarp | BgMode::CoverFullbleed) && b.speed > 0.0 && b.intensity > 0.0
}

/// `only`: paint just this part (the rest is covered by now playing).
/// The background's flat colour, under its art and gradients.
pub fn base_color(app: &App) -> Color32 {
    app.look().solid()
}

pub fn background(app: &mut App, ui: &mut Ui, screen: Rect, now: f64, only: Option<Rect>) {
    use crate::preset::BgMode;
    let dt = (now - app.last_frame).clamp(0.0, 0.1);
    app.last_frame = now;
    let look = app.look();
    let b = &look.background;
    let mode = page_mode(look);
    // Light pages are the art at full strength under a white wash, a pale tint of the cover.
    let light = theme::light();
    let dim = if light { 1.0 } else { look.app.page_dim.unwrap_or(b.page_dim).clamp(0.02, 1.0) };
    // Now playing animates the shader itself, so keep the clock running for it too.
    let eff_mode = app.effective_perf_mode();
    let animated = matches!(b.mode, BgMode::Kawarp | BgMode::CoverFullbleed) && b.speed > 0.0;
    let moving = !app.bg_throttled && eff_mode == super::PerfMode::High && app.anim_bg && animated && app.playing();
    if moving {
        app.bg_time += dt * b.speed as f64;
    }
    let painter = match only {
        Some(r) => ui.painter().with_clip_rect(r),
        None => ui.painter().clone(),
    };
    painter.rect_filled(screen, 0.0, base_color(app));
    let art = matches!(mode, BgMode::Kawarp | BgMode::CoverStatic | BgMode::CoverFullbleed);
    // In Low (Battery Saver) or when shader is disabled or covered, avoid heavy shader passes.
    let enable_shader = !app.bg_throttled && app.anim_bg && eff_mode != super::PerfMode::Low && only.is_none();
    if let Some(bg) = app.bg.as_ref().filter(|_| art && enable_shader) {
        let blend = theme::ease_in_out(((now - app.art_changed) / 1.4) as f32);
        if blend < 1.0 && !app.bg_throttled {
            // The crossfade to new art finishes even while paused.
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
        }
        let level = if !app.bg_throttled && eff_mode == super::PerfMode::High && app.reactive_bg && app.playing() {
            app.audio.status.level() * b.reactive
        } else {
            0.0
        };
        let still = mode == BgMode::CoverStatic;
        bg.paint(
            &painter,
            screen,
            Params {
                time: app.bg_time as f32,
                blend,
                intensity: if still { 0.0 } else { b.intensity * 0.9 },
                saturation: b.saturation * 0.9,
                dim,
                scale: (b.scale - 0.08).max(1.0) + if still { 0.0 } else { level.min(0.5) * 0.08 },
            },
        );
    } else if mode == BgMode::Solid {
        // Plain colour: nothing over it.
    } else {
        vgradient(&painter, screen, theme::with_alpha(app.accent_color(), 0.18 * dim / 0.5), look.solid());
    }
    if light {
        painter.rect_filled(screen, 0.0, Color32::from_white_alpha(225));
    } else if mode != BgMode::Solid {
        // Keep text readable: darken toward the bottom and under the sidebar.
        vgradient(&painter, screen, theme::shade(0.12), theme::shade(0.55));
    }
    // Apple HIG: fade-in (~300 ms ease-out) when window is restored from minimise/tray.
    // This prevents the black frame that egui paints before the first full repaint.
    let restore_secs = app.secs_since_restore(now);
    if restore_secs < 0.3 {
        let alpha = 1.0 - theme::ease_in_out((restore_secs / 0.3) as f32);
        painter.rect_filled(screen, 0.0, Color32::from_black_alpha((alpha * 255.0) as u8));
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(16));
    }
    // Signature Nuvia graph-paper grid pattern rendered over the canvas washes
    let grid_color = if light { theme::nuvia::BG_GRID } else { theme::nuvia::BG_GRID_DARK };
    theme::nuvia::paint_grid(&painter, screen, 30.0, grid_color);
}

// ------------------------------------------------------------------ sidebar

/// How the theme draws nav items.
#[derive(Clone, Copy)]
struct NavLook {
    style: crate::preset::NavStyle,
    radius: f32,
    accent: Color32,
}

impl NavLook {
    fn of(app: &App) -> Self {
        Self { style: app.look().app.nav, radius: (app.look().chrome.radius * 0.6).clamp(4.0, 16.0), accent: app.accent_color() }
    }
}

/// A nav item's background in the theme's nav style; returns its icon colour.
/// `h` and `s` are the hover and selected animations (0..1).
fn nav_bg(ui: &Ui, look: NavLook, rect: Rect, h: f32, s: f32) -> Color32 {
    let nav_r = look.radius;
    let painter = ui.painter();
    if s > 0.05 {
        let fill = theme::lerp_color(theme::glass(0.05 * h), theme::nuvia::DREAM_LILAC, s);
        theme::nuvia::paint_card(
            painter,
            rect,
            nav_r,
            fill,
            theme::nuvia::INK,
            1.8,
            vec2(2.0 * s, 2.0 * s),
            theme::nuvia::INK,
        );
        theme::nuvia::INK
    } else if h > 0.05 {
        let fill = if theme::is_dark() { Color32::from_rgba_unmultiplied(45, 42, 60, (180.0 * h) as u8) } else { Color32::from_rgba_unmultiplied(225, 220, 245, (200.0 * h) as u8) };
        theme::nuvia::paint_card(
            painter,
            rect,
            nav_r,
            fill,
            theme::nuvia::INK,
            1.2,
            vec2(1.5 * h, 1.5 * h),
            theme::nuvia::INK,
        );
        theme::text()
    } else {
        theme::text_dim()
    }
}

/// Sidebar width expanded and collapsed to an icon rail (points).
pub const SIDEBAR_W: f32 = 236.0;
pub const RAIL_W: f32 = 76.0;

/// Whether mobile layout is active (always true on Android, or when viewport width < 640).
pub fn is_mobile(ctx: &egui::Context) -> bool {
    if std::env::var_os("YTM_MOBILE").is_some() {
        return true;
    }
    #[cfg(target_os = "android")]
    {
        let _ = ctx;
        true
    }
    #[cfg(not(target_os = "android"))]
    {
        ctx.content_rect().width() < 640.0
    }
}

/// How collapsed the sidebar is, 0 (full) to 1 (icon rail), eased over the toggle.
pub fn sidebar_collapse(app: &App, ctx: &egui::Context) -> f32 {
    if theme::reduced_motion() {
        return if app.sidebar_collapsed { 1.0 } else { 0.0 };
    }
    let t = ctx.animate_bool_with_time(egui::Id::unique("sidebar-collapse"), app.sidebar_collapsed, 0.28 * theme::SPEED);
    // Ease in-out: starts and lands gently in both directions.
    t * t * (3.0 - 2.0 * t)
}

/// The small chevron pair that walks the page history, on the logo's line at the rail's
/// top right.
pub fn history_button(ui: &mut Ui, glyph: char, name: &str) -> bool {
    let enabled = ui.is_enabled();
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(26.0), if enabled { Sense::click() } else { Sense::hover() });
    let resp = named(resp, name)
        .on_hover_text(name)
        .on_hover_cursor(if enabled { egui::CursorIcon::PointingHand } else { egui::CursorIcon::NotAllowed });
    let h = if enabled { theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), super::motion::DUR_MICRO) } else { 0.0 };
    let p = enabled && resp.is_pointer_button_down_on();
    let (p_off, s_off) = super::motion::press_offset(ui.ctx(), resp.id, p, vec2(1.2, 1.2), vec2(0.8, 0.8));
    let dark = theme::is_dark();
    let bg = if dark { theme::nuvia::SURFACE_DARK } else { theme::nuvia::SURFACE };
    let hover_bg = if dark { Color32::from_rgb(52, 48, 68) } else { Color32::from_rgb(235, 230, 255) };
    let fill = theme::lerp_color(bg, hover_bg, h);
    let fade = if enabled { 1.0 } else { 0.4 };
    theme::nuvia::paint_circle(
        ui.painter(),
        rect.center() + p_off,
        11.5,
        theme::with_alpha(fill, fade),
        theme::with_alpha(theme::nuvia::INK, fade),
        1.3,
        s_off,
        theme::with_alpha(theme::nuvia::INK, fade),
    );
    super::motion::focus_ring_fade(
        ui.ctx(),
        resp.id,
        ui.painter(),
        Rect::from_center_size(rect.center() + p_off, Vec2::splat(23.0)),
        11.5,
        resp.has_focus(),
        false,
    );
    icon_at(ui, rect.center() + p_off, glyph, 14.0, theme::with_alpha(theme::text(), fade));
    resp.clicked()
}

/// One layout for both states, so collapsing animates: the panel narrows while icons
/// and covers keep their column (24 pt from the left) and the labels fade and clip.
pub fn sidebar(app: &mut App, ui: &mut Ui) {
    const ICON_X: f32 = 24.0;
    let t = sidebar_collapse(app, ui.ctx());
    let collapsed = app.sidebar_collapsed;
    // Labels fade out over the first two thirds of collapsing (and back in late).
    let a = ((1.0 - t) * 1.5 - 0.5).clamp(0.0, 1.0);
    // Content width when expanded: text keeps its truncation while the panel narrows.
    let full_w = ui.available_width() + (SIDEBAR_W - RAIL_W) * t;

    // Logo, with the page history right-aligned on the same line.
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(8.0);
        let logo_size = 48.0 * (1.0 - t) + 34.0 * t;
        let (r, resp) = ui.allocate_exact_size(vec2(logo_size + 4.0, 52.0), Sense::click());
        let lh = if collapsed { 0.0 } else { theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), super::motion::DUR_MICRO) };
        let (lp_off, _) = super::motion::press_offset(ui.ctx(), resp.id, !collapsed && resp.is_pointer_button_down_on(), Vec2::ZERO, vec2(0.8, 0.8));
        sidebar_wordmark(ui, r.translate(lp_off), logo_size * (1.0 + 0.04 * lh));
        let resp = named(resp, "Home");
        let resp = if collapsed { resp } else { resp.on_hover_cursor(egui::CursorIcon::PointingHand) };
        super::motion::focus_ring_fade(ui.ctx(), resp.id, ui.painter(), r, 10.0, !collapsed && resp.has_focus(), false);
        if resp.clicked() && !collapsed {
            app.actions.push(Action::Go(Page::Home));
        }
        // Drifts to the rail's edge as it collapses.
        ui.add_space(((ui.available_width() - 52.0) * (1.0 - t)).max(0.0));
        ui.spacing_mut().item_spacing.x = 4.0;
        if ui.add_enabled_ui(!app.back.is_empty(), |ui| history_button(ui, icon::CHEVRON_LEFT, "Back")).inner {
            app.nav_back();
        }
        if ui.add_enabled_ui(!app.forward.is_empty(), |ui| history_button(ui, icon::CHEVRON_RIGHT, "Forward")).inner {
            app.nav_forward();
        }
    });
    ui.add_space(14.0);

    let mut go_to: Option<Page> = None;
    let look = NavLook::of(app);
    let nav = |ui: &mut Ui, glyph: &'static [u8], size: f32, label: &str, page: Page, selected: bool, go_to: &mut Option<Page>| {
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
        let mut resp = named(resp, label).on_hover_cursor(egui::CursorIcon::PointingHand);
        if collapsed {
            resp = resp.on_hover_text(label);
        }
        let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.15);
        let s = theme::anim_bool(ui.ctx(), resp.id.with("s"), selected, 0.2);
        let pressed = resp.is_pointer_button_down_on();
        let base_shadow = vec2(1.2 + 0.6 * s, 1.2 + 0.6 * s);
        let (p_off, s_off) = super::motion::press_offset(ui.ctx(), resp.id, pressed, base_shadow, vec2(1.0, 1.0));

        // Highlight the row softly on hover or select
        let row_fg = nav_bg(ui, look, rect, h, s);

        // Dedicated Nuvia squircle badge for the icon
        let icon_center = pos2(rect.left() + ICON_X, rect.center().y);
        let badge_rect = Rect::from_center_size(icon_center + p_off, Vec2::splat(30.0));
        let dark = theme::is_dark();
        let bg = if dark { theme::nuvia::SURFACE_DARK } else { theme::nuvia::SURFACE };
        let hover_bg = if dark { Color32::from_rgb(52, 48, 68) } else { Color32::from_rgb(235, 230, 255) };
        let badge_fill = theme::lerp_color(theme::lerp_color(bg, hover_bg, h), theme::nuvia::DREAM_LILAC, s);
        theme::nuvia::paint_card(ui.painter(), badge_rect, 8.0, badge_fill, theme::nuvia::INK, 1.5, s_off, theme::nuvia::INK);

        let icon_fg = theme::lerp_color(theme::text(), theme::nuvia::INK, s);
        glyphs::draw(ui, icon_center + p_off, size * 0.9, glyph, icon_fg);
        if a > 0.0 {
            let fg = theme::lerp_color(row_fg, theme::nuvia::INK, s);
            let font = if selected { theme::bold(14.5) } else { theme::semibold(14.5) };
            ui.painter().text(pos2(rect.left() + 48.0, rect.center().y), Align2::LEFT_CENTER, label, font, theme::with_alpha(fg, a));
        }
        super::motion::focus_ring_fade(ui.ctx(), resp.id, ui.painter(), rect, look.radius, resp.has_focus(), false);
        if resp.clicked() {
            *go_to = Some(page);
        }
    };
    let p = app.page.clone();
    const APPLE: f32 = glyphs::APPLE_GLYPH;
    const LUCIDE: f32 = glyphs::LUCIDE_GLYPH;
    nav(ui, glyphs::SEARCH, APPLE, "Search", Page::Search(String::new()), matches!(p, Page::Search(_)), &mut go_to);
    nav(ui, glyphs::HOME, APPLE, "Home", Page::Home, p == Page::Home, &mut go_to);
    nav(ui, glyphs::EXPLORE, APPLE, "New", Page::New, p == Page::New, &mut go_to);
    nav(ui, glyphs::LIBRARY, APPLE, "Library", Page::Library(LibTab::Playlists), matches!(p, Page::Library(_)), &mut go_to);
    nav(ui, glyphs::DOWNLOAD, APPLE, "Downloads", Page::Downloads, p == Page::Downloads, &mut go_to);

    ui.add_space(14.0);
    let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(line, 0.0, theme::glass(0.08));
    ui.add_space(14.0 - 4.0 * t);

    // Playlists that appeared since the order was last changed join it at the end, so a
    // drag can place any of them.
    if let Some(l) = &app.library {
        for c in &l.playlists {
            if let Target::Playlist(id) = &c.target
                && !app.playlist_order.contains(id)
            {
                app.playlist_order.push(id.clone());
            }
        }
    }
    // Drag-to-reorder and right-click-to-hide results, applied once the rows are done.
    let mut reorder: Option<(String, String)> = None;
    let mut hide: Option<String> = None;

    let transferring = super::transfer::sidebar_visible(app, ui.input(|i| i.time));
    // Room under the list: Settings, the app's sign-off, and the transfer card.
    let bottom_h = if transferring { 112.0 } else { 48.0 };
    let list_h = (ui.available_height() - bottom_h).max(0.0);
    ui.allocate_ui(vec2(ui.available_width(), list_h), |ui| {
        if !app.logged_in {
            // Too wide to squeeze: cross-fade the message and the rail's icon.
            if t < 0.5 {
                ui.multiply_opacity(1.0 - 2.0 * t);
                ui.label(egui::RichText::new("Sign in to see your playlists").color(theme::text_dim()));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let (logo, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
                    super::transfer::spotify_logo(ui, logo);
                    let label = if app.spotify_signing_in { "Connecting…" } else { "Spotify" };
                    if ui.add_enabled_ui(!app.spotify_signing_in, |ui| widgets::pill(ui, label, None, true)).inner.clicked() {
                        app.start_sign_in(ui.ctx());
                    }
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let (logo, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
                    super::transfer::yt_music_logo(ui, logo);
                    if widgets::pill(ui, "YT Music", None, false).clicked() {
                        app.start_google_sign_in(ui.ctx());
                    }
                });
            } else {
                ui.multiply_opacity(2.0 * t - 1.0);
                nav(ui, glyphs::PERSON_CIRCLE, LUCIDE, "Sign in", Page::Settings, false, &mut go_to);
            }
            return;
        }
        // The heading folds away with the labels.
        let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0 * (1.0 - t)), Sense::hover());
        if a > 0.0 {
            ui.painter().text(head.left_top() + vec2(8.0, 0.0), Align2::LEFT_TOP, "PLAYLISTS", theme::semibold(11.0), theme::with_alpha(theme::text_faint(), a));
        }
        let bars = if t > 0.0 { egui::scroll_area::ScrollBarVisibility::AlwaysHidden } else { egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded };
        egui::ScrollArea::vertical().id_salt("sidebar-pl").auto_shrink(false).animated(true).scroll_bar_visibility(bars).show(ui, |ui| {
            // Last launch's list until the library arrives.
            let Some(playlists) = app.library.as_ref().map(|l| &l.playlists).or(app.sidebar_cache.as_ref()) else {
                // The spinner animates every frame: give up on a request that never answered.
                if app.library_requested.elapsed() < std::time::Duration::from_secs(20) {
                    ui.horizontal(|ui| {
                        ui.add_space(ICON_X - 8.0);
                        ui.spinner();
                    });
                } else if t < 0.5 {
                    ui.multiply_opacity(1.0 - 2.0 * t);
                    ui.label(egui::RichText::new("Couldn't load your playlists").color(theme::text_dim()));
                    ui.add_space(8.0);
                    if widgets::pill(ui, "Try again", None, false).clicked() {
                        app.request_library();
                    }
                }
                return;
            };
            let mut visible: Vec<&crate::model::Card> = playlists
                .iter()
                .filter(|c| !matches!(&c.target, Target::Playlist(id) if app.hidden_playlists.contains(id)))
                .collect();
            visible.sort_by_key(|c| match &c.target {
                Target::Playlist(id) => app.playlist_order.iter().position(|x| x == id).unwrap_or(usize::MAX),
                _ => usize::MAX,
            });
            let drag_key = egui::Id::unique("sidebar-pl-drag");
            let dragging: Option<String> = ui.data(|d| d.get_temp(drag_key));
            let down = ui.input(|i| i.pointer.any_down());
            let pointer = ui.input(|i| i.pointer.interact_pos());
            let seq = app.ui_frame_seq;
            let mut row_y_map = std::mem::take(&mut app.sidebar_row_y);
            let visible_len = visible.len();
            for c in &visible {
                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::click_and_drag());
                let id = match &c.target {
                    Target::Playlist(id) => id.clone(),
                    _ => continue,
                };
                if !ui.is_rect_visible(rect) {
                    continue;
                }
                let dy = super::motion::row_y_offset(ui.ctx(), &mut row_y_map, &id, str::to_owned, rect.top(), seq, visible_len);
                let draw_rect = rect.translate(vec2(0.0, dy));
                let is_dragged = dragging.as_deref() == Some(id.as_str());
                let mut resp = named(resp, &c.title).on_hover_cursor(if is_dragged { egui::CursorIcon::Grabbing } else { egui::CursorIcon::PointingHand });
                if collapsed {
                    resp = resp.on_hover_text(&c.title);
                }
                if resp.drag_started() {
                    ui.data_mut(|d| d.insert_temp(drag_key, id.clone()));
                }
                if let Some(did) = &dragging
                    && did != &id
                    && down
                    && pointer.is_some_and(|p| rect.contains(p))
                {
                    reorder = Some((did.clone(), id.clone()));
                }
                let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.15);
                let selected = matches!(&c.target, Target::Playlist(id) if app.page == Page::Playlist(id.clone()));
                let sel_t = theme::anim_bool(ui.ctx(), resp.id.with("sel"), selected, super::motion::DUR_MICRO);
                let drag_t = theme::anim_bool(ui.ctx(), resp.id.with("drag"), is_dragged, super::motion::DUR_MICRO);
                ui.painter().rect_filled(draw_rect, 8.0, theme::glass(0.05 * h + 0.08 * sel_t + 0.10 * drag_t));
                let img = Rect::from_center_size(pos2(draw_rect.left() + ICON_X, draw_rect.center().y), Vec2::splat(36.0));
                paint_cover(ui, img, &c.thumbs, theme::thumb_radius(), 1.0);
                if a > 0.0 {
                    let w = full_w - 58.0;
                    text_at(ui, pos2(img.right() + 10.0, draw_rect.top() + 7.0), &c.title, theme::semibold(13.5), theme::with_alpha(theme::text(), a), w);
                    text_at(ui, pos2(img.right() + 10.0, draw_rect.top() + 26.0), &c.subtitle, theme::regular(12.0), theme::with_alpha(theme::text_dim(), a), w);
                }
                egui::Popup::context_menu(&resp).show(|ui| {
                    ui.multiply_opacity(super::motion::popup_in(ui, resp.id.with("ctx")));
                    ui.set_min_width(190.0);
                    if widgets::menu_action(ui, Some(icon::X), "Hide from sidebar") {
                        hide = Some(id.clone());
                    }
                });
                if resp.clicked() && !is_dragged {
                    app.actions.push(Action::Open(c.target.clone()));
                }
            }
            app.sidebar_row_y = row_y_map;
            if ui.input(|i| i.pointer.any_released()) {
                ui.data_mut(|d| d.remove_temp::<String>(drag_key));
            }
        });
    });
    if let Some(id) = hide {
        app.hidden_playlists.insert(id);
    }
    if let Some((dragged, target)) = reorder {
        if let (Some(from), Some(to)) = (app.playlist_order.iter().position(|x| x == &dragged), app.playlist_order.iter().position(|x| x == &target)) {
            let id = app.playlist_order.remove(from);
            app.playlist_order.insert(to.min(app.playlist_order.len()), id);
        }
    }
    let ready = app.updater.as_ref().and_then(|u| match u.state() {
        crate::update::State::Ready { version, .. } => Some(version),
        _ => None,
    });
    let mut restart = false;
    ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
        nav(ui, glyphs::SETTINGS, LUCIDE, "Settings", Page::Settings, p == Page::Settings, &mut go_to);
        if transferring {
            super::transfer::sidebar_card(app, ui, collapsed, a, ICON_X);
        }
        if let Some(v) = &ready {
            ui.add_space(6.0);
            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::click());
            let mut resp = named(resp, "Restart to update").on_hover_cursor(egui::CursorIcon::PointingHand);
            if collapsed {
                resp = resp.on_hover_text(format!("Restart to update to heloop {v}"));
            }
            let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.15);
            ui.painter().rect_filled(rect, 12.0, theme::with_alpha(look.accent, 0.22 + 0.12 * h));
            glyphs::draw(ui, pos2(rect.left() + ICON_X, rect.center().y), LUCIDE, glyphs::SPARKLES, theme::text());
            if a > 0.0 {
                ui.painter().text(pos2(rect.left() + 46.0, rect.top() + 17.0), Align2::LEFT_CENTER, "Restart to update", theme::semibold(13.5), theme::with_alpha(theme::text(), a));
                ui.painter().text(pos2(rect.left() + 46.0, rect.top() + 35.0), Align2::LEFT_CENTER, format!("heloop {v}"), theme::regular(12.0), theme::with_alpha(theme::text(), 0.75 * a));
            }
            restart = resp.clicked();
        }
    });
    if restart {
        app.restart_to_update(ui.ctx());
    }
    if let Some(page) = go_to {
        if matches!(page, Page::Search(_)) {
            // Search lands on the search page with the caret in the box; already there,
            // it just brings the box back.
            app.search_refocus = true;
            if !matches!(app.page, Page::Search(_)) {
                app.actions.push(Action::Go(Page::Search(String::new())));
            }
        } else {
            app.actions.push(Action::Go(page));
        }
    }
}

// ------------------------------------------------------------------ top bar

fn account_button(app: &mut App, ui: &mut Ui, id_key: &str, r: Rect, radius: f32) {
    let resp = ui.interact(r, ui.scope_id().with(id_key), Sense::click());
    let tip = app.account_name.as_deref().unwrap_or("Account & Sign in");
    let resp = named(resp, "Account").on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip);
    let ah = theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), super::motion::DUR_MICRO);
    let (ap_off, as_off) = super::motion::press_offset(ui.ctx(), resp.id, resp.is_pointer_button_down_on(), vec2(1.4 * ah, 1.4 * ah), vec2(0.8, 0.8));
    let draw_r = r.translate(ap_off);
    let initial = app.account_name.as_deref().and_then(|n| n.chars().next()).unwrap_or('?');
    if app.logged_in {
        let bg = theme::lerp_color(app.accent_color(), Color32::BLACK, 0.35);
        if as_off != Vec2::ZERO {
            ui.painter().circle_filled(draw_r.center() + as_off, radius, theme::nuvia::INK);
        }
        ui.painter().circle_filled(draw_r.center(), radius, bg);
        if let Some(avatar) = &app.account_avatar {
            widgets::paint_remote(ui, avatar, draw_r, radius, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        } else {
            ui.painter().text(draw_r.center(), Align2::CENTER_CENTER, initial, theme::bold(radius * 0.9), theme::contrast_ink(bg));
        }
        ui.painter().circle_stroke(draw_r.center(), radius, egui::Stroke::new(1.4 + 0.4 * ah, theme::nuvia::INK));
    } else {
        let fill = theme::lerp_color(theme::surface_fill(), theme::nuvia::DREAM_LILAC, ah * 0.35);
        theme::nuvia::paint_circle(ui.painter(), draw_r.center(), radius, fill, theme::nuvia::INK, 1.4, as_off, theme::nuvia::INK);
        icon_at(ui, draw_r.center(), icon::USER, radius, theme::text());
    }
    super::motion::focus_ring_fade(ui.ctx(), resp.id, ui.painter(), draw_r, radius, resp.has_focus(), false);
    let mut start_spotify = false;
    let mut logout_spotify = false;
    let mut go_settings = false;
    let menu_item = |ui: &mut Ui, label: &str, glyph: Option<char>, primary: bool| -> egui::Response {
        let (row_r, row_resp) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
        let row_resp = named(row_resp, label).on_hover_cursor(egui::CursorIcon::PointingHand);
        let h = theme::anim_bool(ui.ctx(), row_resp.id.with("h"), row_resp.hovered(), 0.12);
        let bg = if primary {
            Some(theme::lerp_color(theme::nuvia::LIME_BLOOM, theme::nuvia::DREAM_LILAC, 0.25 * h))
        } else if h > 0.01 {
            Some(theme::with_alpha(theme::nuvia::DREAM_LILAC, 0.25 * h))
        } else {
            None
        };
        if let Some(fill) = bg {
            ui.painter().rect_filled(row_r, 8.0, fill);
            if primary {
                ui.painter().rect_stroke(row_r, 8.0, egui::Stroke::new(1.4, theme::nuvia::INK), egui::StrokeKind::Inside);
            }
        }
        if row_resp.has_focus() {
            theme::focus_ring(ui.painter(), row_r, 8.0);
        }
        let fg = if primary { theme::contrast_ink(theme::nuvia::LIME_BLOOM) } else { theme::text() };
        let mut x = row_r.left() + 12.0;
        if let Some(g) = glyph {
            icon_at(ui, pos2(x + 7.0, row_r.center().y), g, 15.0, fg);
            x += 24.0;
        }
        text_at(ui, pos2(x, row_r.center().y - 8.5), label, if primary { theme::semibold(13.5) } else { theme::regular(13.5) }, fg, row_r.right() - x - 10.0);
        row_resp
    };
    egui::Popup::menu(&resp).show(|ui| {
        ui.set_width(220.0);
        ui.spacing_mut().item_spacing = vec2(0.0, 4.0);
        ui.add_space(2.0);
        if app.spotify_logged_in {
            let name = app.spotify_user.as_ref().and_then(|u| u.display_name.clone()).or_else(|| app.account_name.clone()).unwrap_or_else(|| "Spotify".to_owned());
            ui.horizontal(|ui| {
                ui.add_space(10.0);
                let (logo, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                super::transfer::spotify_logo(ui, logo);
                ui.add_space(4.0);
                ui.label(egui::RichText::new(name).font(theme::semibold(13.5)).color(theme::text()));
            });
            ui.add_space(2.0);
            if menu_item(ui, "Sign out of Spotify", Some(icon::LOG_OUT), false).clicked() {
                logout_spotify = true;
                ui.close();
            }
        } else if app.spotify_signing_in {
            if menu_item(ui, "Connecting to Spotify…", None, false).clicked() {
                app.cancel_spotify_sign_in();
                ui.close();
            }
        } else if menu_item(ui, "Sign in with Spotify", Some(icon::CIRCLE_USER), true).clicked() {
            start_spotify = true;
            ui.close();
        }
        if menu_item(ui, "Account & Settings", Some(icon::SETTINGS), false).clicked() {
            go_settings = true;
            ui.close();
        }
        ui.add_space(2.0);
    });
    if start_spotify {
        app.start_sign_in(ui.ctx());
    }
    if logout_spotify {
        app.backend.request(crate::backend::Req::SpotifyLogout);
    }
    if go_settings {
        app.actions.push(Action::Go(Page::Settings));
    }
}

fn spotify_top_pill(app: &mut App, ui: &mut Ui, id_key: &str, right_x: f32, top_y: f32) -> f32 {
    if app.spotify_logged_in {
        return right_x;
    }
    let label = if app.spotify_signing_in { "Connecting…" } else { "Sign in with Spotify" };
    let text = ui.painter().layout_no_wrap(label.to_owned(), theme::bold(12.0), Color32::PLACEHOLDER);
    let logo_w = 16.0;
    let pad_x = 12.0;
    let w = (pad_x * 2.0 + logo_w + 6.0 + text.size().x).ceil();
    let p_rect = Rect::from_min_max(pos2(right_x - w, top_y), pos2(right_x, top_y + 28.0));
    let enabled = !app.spotify_signing_in;
    let resp = ui.interact(p_rect, ui.scope_id().with(id_key), if enabled { Sense::click() } else { Sense::hover() });
    let resp = named(resp, label)
        .on_hover_cursor(if enabled { egui::CursorIcon::PointingHand } else { egui::CursorIcon::Wait })
        .on_hover_text(if enabled { "Sign in with Spotify in your browser" } else { "Waiting for Spotify sign-in in browser" });
    let h = if enabled { theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.12) } else { 0.0 };
    let pressed = enabled && resp.is_pointer_button_down_on();
    let base_col = theme::nuvia::LIME_BLOOM;
    let fill = theme::lerp_color(base_col, theme::nuvia::DREAM_LILAC, 0.25 * h);
    let fade = if enabled { 1.0 } else { 0.72 };
    let (p_off, off) = super::motion::press_offset(ui.ctx(), resp.id, pressed, vec2(1.8 + 0.4 * h, 1.8 + 0.4 * h), vec2(1.0, 1.0));
    let draw_rect = p_rect.translate(p_off);
    theme::nuvia::paint_pill(ui.painter(), draw_rect, theme::with_alpha(fill, fade), theme::with_alpha(theme::nuvia::INK, fade), 1.5, off, theme::with_alpha(theme::nuvia::INK, fade));
    let logo_r = Rect::from_center_size(pos2(draw_rect.left() + pad_x + logo_w * 0.5, draw_rect.center().y), Vec2::splat(logo_w));
    super::transfer::spotify_logo(ui, logo_r);
    ui.painter().galley(pos2(logo_r.right() + 6.0, draw_rect.center().y - text.size().y * 0.5), text, theme::with_alpha(theme::contrast_ink(fill), fade));
    super::motion::focus_ring_fade(ui.ctx(), resp.id, ui.painter(), draw_rect, draw_rect.height() * 0.5, resp.has_focus(), false);
    if resp.clicked() && enabled {
        app.start_sign_in(ui.ctx());
    }
    p_rect.left() - 8.0
}

fn perf_pill(app: &mut App, ui: &mut Ui, id_key: &str, p_rect: Rect, font_size: f32) {
    let presp = ui.interact(p_rect, ui.scope_id().with(id_key), Sense::click());
    let presp = named(presp, "Performance mode")
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(format!("Performance: {} (click to switch)", app.perf_mode.label()));
    let ph = theme::anim_bool(ui.ctx(), presp.id.with("ph"), presp.hovered(), 0.12);
    let (base_col, perf_badge) = match app.perf_mode {
        super::PerfMode::Adaptive => (theme::nuvia::DREAM_LILAC, "Auto"),
        super::PerfMode::Low => (theme::nuvia::LIME_BLOOM, "Saver"),
        super::PerfMode::Medium => (theme::nuvia::SKY_DRIFT, "Bal"),
        super::PerfMode::High => (theme::nuvia::GOLDEN_BLUSH, "Max"),
    };
    let fill = theme::lerp_color(base_col, Color32::WHITE, 0.18 * ph);
    let (p_off, off) = super::motion::press_offset(ui.ctx(), presp.id, presp.is_pointer_button_down_on(), vec2(1.8 + 0.4 * ph, 1.8 + 0.4 * ph), vec2(0.8, 0.8));
    let draw_p = p_rect.translate(p_off);
    theme::nuvia::paint_pill(ui.painter(), draw_p, fill, theme::nuvia::INK, 1.5, off, theme::nuvia::INK);
    ui.painter().text(draw_p.center(), Align2::CENTER_CENTER, perf_badge, theme::bold(font_size), theme::contrast_ink(fill));
    super::motion::focus_ring_fade(ui.ctx(), presp.id, ui.painter(), draw_p, draw_p.height() * 0.5, presp.has_focus(), false);
    if presp.clicked() {
        app.perf_mode = match app.perf_mode {
            super::PerfMode::Adaptive => super::PerfMode::Low,
            super::PerfMode::Low => super::PerfMode::Medium,
            super::PerfMode::Medium => super::PerfMode::High,
            super::PerfMode::High => super::PerfMode::Adaptive,
        };
    }
}

fn mobile_top_bar(app: &mut App, ui: &mut Ui) {
    let (panel, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());

    // Left: Back and Forward history buttons
    let mut left_ui = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(pos2(panel.left(), panel.top() + 2.0), vec2(64.0, 36.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
    left_ui.spacing_mut().item_spacing.x = 4.0;
    if left_ui.add_enabled_ui(!app.back.is_empty(), |ui| history_button(ui, icon::CHEVRON_LEFT, "Back")).inner {
        app.nav_back();
    }
    if left_ui.add_enabled_ui(!app.forward.is_empty(), |ui| history_button(ui, icon::CHEVRON_RIGHT, "Forward")).inner {
        app.nav_forward();
    }

    // Right: Account avatar and loading spinner
    let right = panel.right() - 2.0;
    let r = Rect::from_min_max(pos2(right - 34.0, panel.top() + 3.0), pos2(right, panel.top() + 37.0));
    account_button(app, ui, "m-account", r, 16.0);
    if app.loading {
        let spin = Rect::from_min_size(pos2(r.left() - 26.0, r.top() + 8.0), Vec2::splat(18.0));
        let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(spin));
        cui.spinner();
    }

    // Performance mode pill: tap to cycle Adaptive -> Power Saver -> Balanced -> Performance
    let perf_w = 58.0;
    let perf_r = if app.loading { r.left() - 32.0 } else { r.left() - 8.0 };
    let p_rect = Rect::from_min_max(pos2(perf_r - perf_w, panel.top() + 6.0), pos2(perf_r, panel.top() + 34.0));
    perf_pill(app, ui, "m-perf-pill", p_rect, 11.5);

    // Center: Search trigger pill if not already on Search page
    let center_l = panel.left() + 64.0;
    let center_r = p_rect.left() - 6.0;
    if center_r > center_l + 40.0 && !matches!(app.page, Page::Search(_)) {
        let center_rect = Rect::from_min_max(pos2(center_l, panel.top() + 4.0), pos2(center_r, panel.top() + 36.0));
        let resp = ui.interact(center_rect, ui.scope_id().with("m-search-pill"), Sense::click());
        let resp = named(resp, "Search").on_hover_cursor(egui::CursorIcon::PointingHand);
        let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.12);
        let (p_off, s_off) = super::motion::press_offset(ui.ctx(), resp.id, resp.is_pointer_button_down_on(), vec2(1.8, 1.8), vec2(0.8, 0.8));
        let draw_c = center_rect.translate(p_off);
        let base_bg = theme::surface_fill();
        let bg = theme::lerp_color(base_bg, theme::nuvia::DREAM_LILAC, 0.15 * h);
        theme::nuvia::paint_pill(ui.painter(), draw_c, bg, theme::nuvia::INK, 1.6, s_off, theme::nuvia::INK);
        icon_at(ui, pos2(draw_c.left() + 14.0, draw_c.center().y), icon::SEARCH, 14.0, theme::text());
        let placeholder_col = if theme::is_dark() { theme::text_dim() } else { theme::nuvia::INK_DIM };
        ui.painter().text(pos2(draw_c.left() + 28.0, draw_c.center().y), Align2::LEFT_CENTER, "Search music...", theme::semibold(12.5), placeholder_col);
        super::motion::focus_ring_fade(ui.ctx(), resp.id, ui.painter(), draw_c, draw_c.height() * 0.5, resp.has_focus(), false);
        if resp.clicked() {
            app.actions.push(Action::Go(Page::Search(String::new())));
        }
    }
}

pub fn top_bar(app: &mut App, ui: &mut Ui) {
    if is_mobile(ui.ctx()) {
        mobile_top_bar(app, ui);
        return;
    }
    // The search field lives on the Search page: nothing here to anchor suggestions to.
    // Its focus flag is left alone here: the page still has to see it before the box
    // is drawn, or it would keep overwriting what's being typed with the page's query.
    app.search_rect = None;
    // Reserve the top bar strip so scrolled page content clips cleanly beneath it
    // instead of overlapping the performance pill and account button.
    let (panel, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
    let row = Rect::from_min_size(panel.min, vec2(panel.width(), 38.0));
    let right = panel.right() - super::titlebar::right_gap(ui.ctx(), row, 0.0);
    let r = Rect::from_min_max(pos2(right - 36.0, panel.top() + 1.0), pos2(right, panel.top() + 37.0));
    account_button(app, ui, "account", r, 18.0);
    if app.loading {
        let spin = Rect::from_min_size(pos2(r.left() - 34.0, r.top() + 8.0), Vec2::splat(20.0));
        let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(spin));
        cui.spinner();
    }

    // Performance mode pill on desktop top bar
    let perf_w = 64.0;
    let perf_r = if app.loading { r.left() - 40.0 } else { r.left() - 10.0 };
    let p_rect = Rect::from_min_max(pos2(perf_r - perf_w, panel.top() + 5.0), pos2(perf_r, panel.top() + 33.0));
    perf_pill(app, ui, "perf-pill", p_rect, 12.0);
    spotify_top_pill(app, ui, "spotify-top-pill", p_rect.left() - 8.0, panel.top() + 5.0);
}

/// The search pill: typeahead, suggestions and Enter to search. The Search page draws
/// it; `app.search_rect` anchors the suggestions under it.
pub fn search_field(app: &mut App, ui: &mut Ui, width: f32) {
    // Anywhere on the pill focuses the box, not just on the text area inside it.
    let (rect, field) = ui.allocate_exact_size(vec2(width, 42.0), Sense::click());
    let field = field.on_hover_cursor(egui::CursorIcon::Text);
    let focus = theme::anim_bool(ui.ctx(), "search-focus", app.search_focused, 0.2);
    let bg = if theme::is_dark() { theme::nuvia::SURFACE_DARK } else { theme::nuvia::SURFACE };
    let border_w = 1.6 + 0.4 * focus;
    let shadow_off = vec2(2.2 + 1.3 * focus, 2.2 + 1.3 * focus);
    theme::nuvia::paint_pill(ui.painter(), rect, bg, theme::nuvia::INK, border_w, shadow_off, theme::nuvia::INK);
    icon_at(ui, pos2(rect.left() + 22.0, rect.center().y), icon::SEARCH, 17.0, theme::text());
    let clearable = !app.search_text.is_empty();
    let inner = Rect::from_min_max(pos2(rect.left() + 42.0, rect.top() + 4.0), pos2(rect.right() - if clearable { 46.0 } else { 16.0 }, rect.bottom() - 4.0));
    // Up and Down walk the suggestions (past either end back to what was typed). Taken
    // before the box sees them, where they'd move the caret. Only bare arrows (Shift
    // selects text), and only suggestions for what's typed now, not ones still being replaced.
    let fresh = app.suggestions.0 == app.search_text.trim();
    let n = if fresh { app.suggestions.1.len() } else { 0 };
    if app.search_focused && n > 0 && ui.input(|i| i.modifiers.is_none()) {
        ui.input_mut(|i| {
            if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) {
                app.suggest_sel = match app.suggest_sel {
                    None => Some(0),
                    Some(s) if s + 1 < n => Some(s + 1),
                    Some(_) => None,
                };
            }
            if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
                app.suggest_sel = match app.suggest_sel {
                    None => Some(n - 1),
                    Some(0) => None,
                    Some(s) => Some(s - 1),
                };
            }
        });
    }
    let edit = ui.put(
        inner,
        egui::TextEdit::singleline(&mut app.search_text)
            .hint_text(egui::RichText::new("Search songs, albums, artists, podcasts").color(theme::text_faint()))
            .font(theme::regular(15.0))
            .frame(egui::Frame::NONE)
            .align(egui::Align2::LEFT_CENTER)
            .desired_width(inner.width()),
    );
    app.search_rect = Some(rect);
    if std::mem::take(&mut app.search_refocus) {
        edit.request_focus();
    }
    app.search_focused = edit.has_focus();
    let mut cleared = false;
    if clearable {
        let x = Rect::from_center_size(pos2(rect.right() - 25.0, rect.center().y), Vec2::splat(30.0));
        let resp = named(ui.interact(x, ui.scope_id().with("search-clear"), Sense::click()), "Clear search").on_hover_cursor(egui::CursorIcon::PointingHand);
        let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.15);
        if h > 0.0 {
            ui.painter().circle_filled(x.center(), 15.0, theme::glass(0.10 * h));
        }
        icon_at(ui, x.center(), icon::X, 16.0, theme::lerp_color(theme::text_dim(), theme::text(), h));
        if resp.clicked() {
            // Back to the empty search page: the old results go with the text.
            app.search_text.clear();
            app.search_synced = String::new();
            app.suggestions = Default::default();
            app.suggest_sel = None;
            cleared = true;
            app.actions.push(Action::Go(Page::Search(String::new())));
            edit.request_focus();
        }
    }
    if field.clicked() || ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::F)) {
        edit.request_focus();
    }
    if edit.changed() || edit.gained_focus() || cleared {
        app.suggest_sel = None;
        if edit.changed() {
            // New query text: invalidate in-flight suggestions from previous queries
            app.suggest_round = app.suggest_round.wrapping_add(1);
        }
        let now = ui.input(|i| i.time);
        // Show cached results immediately, then refresh after a typing debounce pause.
        let first = app.suggestions.1.is_empty();
        let query = app.search_text.trim();
        app.suggestions = app.suggest_cache.iter()
            .find(|(q, _)| q == query)
            .cloned()
            .unwrap_or_default();
        let delay = if first || cleared || edit.gained_focus() { 0.0 } else { 0.25 };
        app.suggest_due = Some(now + delay);
    }
    // The event loop can otherwise sleep past the debounce deadline.
    if let Some(due) = app.suggest_due {
        let now = ui.input(|i| i.time);
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64((due - now).max(0.0)));
    }
    if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
        let picked = app.suggest_sel.filter(|_| fresh).and_then(|s| app.suggestions.1.get(s)).map(|s| s.text.clone());
        let q = picked.unwrap_or_else(|| app.search_text.trim().to_owned());
        if !q.is_empty() {
            app.suggestions = Default::default();
            app.actions.push(Action::Go(Page::Search(q)));
        }
    }
}

/// Search suggestions dropdown under the search box.
pub fn suggestions(app: &mut App, ctx: &egui::Context) {
    let Some(rect) = app.search_rect else { return };
    // Through a press on a remove button too: its release briefly takes the box's focus.
    let show = (app.search_focused || app.forget_held) && !app.suggestions.1.is_empty() && !app.np_open;
    let t = theme::anim_bool(ctx, "suggest-open", show, 0.15);
    if t <= 0.0 {
        return;
    }
    egui::Area::new(egui::Id::unique("suggestions"))
        .order(egui::Order::Foreground)
        .fixed_pos(rect.left_bottom() + vec2(0.0, 6.0 - 6.0 * (1.0 - t)))
        .show(ctx, |ui| {
            ui.set_opacity(t);
            egui::Frame::new()
                .fill(theme::surface_fill())
                .stroke(egui::Stroke::new(theme::nuvia::BORDER_CARD, theme::nuvia::INK))
                .corner_radius(theme::nuvia::RADIUS_INPUT as u8)
                .inner_margin(6)
                .shadow(egui::epaint::Shadow { offset: [3, 4], blur: 0, spread: 0, color: theme::nuvia::INK })
                .show(ui, |ui| {
                    ui.set_width(rect.width() - 12.0);
                    if !ui.input(|i| i.pointer.any_down() || i.pointer.any_released()) {
                        app.forget_held = false;
                    }
                    // Releasing that press is a click outside the box, which takes its focus
                    // (and this list) away: give it back until the press is over.
                    if app.forget_held {
                        app.search_refocus = true;
                    }
                    let now = ui.input(|i| i.time);
                    for (i, s) in app.suggestions.1.clone().into_iter().enumerate() {
                        let term = s.text;
                        // The removed one folds away, and the rows below slide up into its place.
                        if let Some((_, at)) = app.forgetting.as_ref().filter(|(t, _)| s.forget.as_deref() == Some(t.as_str())) {
                            let p = ((now - at) / 0.18).clamp(0.0, 1.0) as f32;
                            let e = 1.0 - (1.0 - p).powi(3);
                            let gap = ui.spacing().item_spacing.y;
                            // Its spacing folds away with it, so nothing jumps at the end.
                            ui.spacing_mut().item_spacing.y = 0.0;
                            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), (40.0 + gap) * (1.0 - e)), Sense::hover());
                            ui.spacing_mut().item_spacing.y = gap;
                            ui.scope(|ui| {
                                ui.set_clip_rect(r.intersect(ui.clip_rect()));
                                ui.set_opacity(1.0 - e);
                                let cy = r.top() + 20.0;
                                icon_at(ui, pos2(r.left() + 20.0, cy), icon::HISTORY, 15.0, theme::text_dim());
                                suggestion_text(ui, pos2(r.left() + 42.0, cy - 9.0), &term, &app.suggestions.0, r.width() - 88.0);
                            });
                            ui.ctx().request_repaint();
                            continue;
                        }
                        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
                        let resp = named(resp, &term).on_hover_cursor(egui::CursorIcon::PointingHand);
                        let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.contains_pointer() || app.suggest_sel == Some(i), 0.1);
                        ui.painter().rect_filled(r, 8.0, theme::glass(0.08 * h));
                        if resp.has_focus() {
                            theme::focus_ring(ui.painter(), r, 8.0);
                        }
                        let glyph = if s.forget.is_some() { icon::HISTORY } else { icon::SEARCH };
                        icon_at(ui, pos2(r.left() + 20.0, r.center().y), glyph, 15.0, theme::text_dim());
                        let room = if s.forget.is_some() { 88.0 } else { 52.0 };
                        suggestion_text(ui, pos2(r.left() + 42.0, r.center().y - 9.0), &term, &app.suggestions.0, r.width() - room);
                        // A past search can be removed from the account's history.
                        if let Some(token) = s.forget {
                            let x = Rect::from_center_size(pos2(r.right() - 22.0, r.center().y), Vec2::splat(30.0));
                            let xr = named(ui.interact(x, resp.id.with("forget"), Sense::click()), "Remove from recent searches")
                                .on_hover_text("Remove")
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            let xh = theme::anim_bool(ui.ctx(), xr.id.with("h"), xr.hovered(), 0.1);
                            if xh > 0.0 {
                                ui.painter().circle_filled(x.center(), 15.0, theme::glass(0.12 * xh));
                            }
                            icon_at(ui, x.center(), icon::TRASH_2, 15.0, theme::lerp_color(theme::text_dim(), theme::text(), xh));
                            // On the press, and one per press: the next row's button slides
                            // under the held pointer.
                            if (xr.is_pointer_button_down_on() || xr.clicked()) && !app.forget_held {
                                app.forget_held = true;
                                // One still folding away is done.
                                if let Some((t, _)) = app.forgetting.take() {
                                    app.suggestions.1.retain(|s| s.forget.as_deref() != Some(t.as_str()));
                                }
                                app.forgetting = Some((token.clone(), now));
                                app.suggest_sel = None;
                                app.suggest_round += 1;
                                app.suggest_cache.clear();
                                app.forgets_pending += 1;
                                app.search_refocus = true;
                                app.backend.request(crate::backend::Req::ForgetSearch(token));
                            }
                        }
                        // Pointer-down, not click: the text box loses focus (hiding this) first.
                        if resp.is_pointer_button_down_on() || resp.clicked() {
                            app.suggestions = Default::default();
                            app.search_focused = false;
                            app.actions.push(Action::Go(Page::Search(term)));
                            break;
                        }
                    }
                    if let Some((t, _)) = app.forgetting.take_if(|(_, at)| now - *at >= 0.18) {
                        app.suggestions.1.retain(|s| s.forget.as_deref() != Some(t.as_str()));
                    }
                });
        });
}

/// A suggestion with what's typed in bold and the rest dimmed, as on music.youtube.com.
fn suggestion_text(ui: &Ui, pos: Pos2, text: &str, typed: &str, width: f32) {
    let n = text.chars().zip(typed.chars()).take_while(|(a, b)| a.to_lowercase().eq(b.to_lowercase())).count();
    let split = if n == typed.chars().count() { text.char_indices().nth(n).map_or(text.len(), |(i, _)| i) } else { 0 };
    let (bold, rest) = text.split_at(split);
    let mut job = egui::text::LayoutJob::default();
    job.append(bold, 0.0, egui::TextFormat { font_id: theme::semibold(15.0), color: theme::text(), ..Default::default() });
    job.append(rest, 0.0, egui::TextFormat { font_id: theme::regular(15.0), color: theme::text_dim(), ..Default::default() });
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(10.0));
    let g = ui.fonts_mut(|f| f.layout_job(job));
    ui.painter().galley(pos, g, theme::text());
}

// ------------------------------------------------------------------ player bar

fn mobile_player_bar(app: &mut App, ui: &mut Ui, _now: f64) {
    let full = ui.max_rect();
    let track = app.shown().or_else(|| app.current()).cloned();
    let Some(t) = track else { return };

    let h: f32 = 54.0;
    let cap = Rect::from_min_max(pos2(full.left() + 8.0, full.top() + 3.0), pos2(full.right() - 8.0, full.top() + 3.0 + h));

    // Background capsule with Nuvia neobrutalist card styling
    let bg = if theme::is_dark() { theme::nuvia::SURFACE_DARK } else { theme::nuvia::SURFACE };
    theme::nuvia::paint_card(ui.painter(), cap, 16.0, bg, theme::nuvia::INK, 1.8, vec2(2.5, 2.5), theme::nuvia::INK);

    let cy = cap.center().y;

    // Left: album artwork with black outline
    let cover = Rect::from_center_size(pos2(cap.left() + 27.0, cy), Vec2::splat(38.0));
    paint_cover(ui, cover, &t.thumbs, 8.0, 1.0);
    ui.painter().rect_stroke(cover, 8.0, egui::Stroke::new(1.4, theme::nuvia::INK), egui::StrokeKind::Inside);

    // Right buttons: Next and Play/Pause (>= 44x44 touch hit areas)
    let btn_next_r = Rect::from_center_size(pos2(cap.right() - 26.0, cy), Vec2::splat(44.0));
    let next_resp = ui.interact(btn_next_r, ui.scope_id().with("m-bar-next"), Sense::click());
    let next_resp = named(next_resp, "Next").on_hover_text("Next").on_hover_cursor(egui::CursorIcon::PointingHand);
    let nh = theme::anim_bool(ui.ctx(), next_resp.id.with("h"), next_resp.hovered(), 0.12);
    let hover_bg = if theme::is_dark() { Color32::from_rgb(52, 48, 68) } else { Color32::from_rgb(235, 230, 255) };
    let next_fill = if nh > 0.05 { theme::lerp_color(bg, hover_bg, nh) } else { bg };
    theme::nuvia::paint_circle(ui.painter(), btn_next_r.center(), 16.0, next_fill, theme::nuvia::INK, 1.4, vec2(1.5, 1.5), theme::nuvia::INK);
    if next_resp.has_focus() {
        theme::focus_ring(ui.painter(), Rect::from_center_size(btn_next_r.center(), Vec2::splat(32.0)), 16.0);
    }
    glyphs::draw(ui, btn_next_r.center(), 20.0, glyphs::NEXT, theme::text());
    if next_resp.clicked() {
        app.next();
    }

    let playing = app.playing();
    let btn_play_r = Rect::from_center_size(pos2(btn_next_r.left() - 24.0, cy), Vec2::splat(44.0));
    let play_resp = ui.interact(btn_play_r, ui.scope_id().with("m-bar-play"), Sense::click());
    let play_label = if playing { "Pause" } else { "Play" };
    let play_resp = named(play_resp, play_label).on_hover_text(play_label).on_hover_cursor(egui::CursorIcon::PointingHand);
    let ph = theme::anim_bool(ui.ctx(), play_resp.id.with("h"), play_resp.hovered(), super::motion::DUR_MICRO);
    let (pp_off, ps_off) = super::motion::press_offset(ui.ctx(), play_resp.id, play_resp.is_pointer_button_down_on(), vec2(2.0 + 0.4 * ph, 2.0 + 0.4 * ph), vec2(1.0, 1.0));
    let draw_pc = btn_play_r.center() + pp_off;
    let play_fill = theme::lerp_color(theme::nuvia::LIME_BLOOM, theme::nuvia::DREAM_LILAC, ph * 0.2);
    theme::nuvia::paint_circle(ui.painter(), draw_pc, 17.0, play_fill, theme::nuvia::INK, 1.6, ps_off, theme::nuvia::INK);
    super::motion::focus_ring_fade(ui.ctx(), play_resp.id, ui.painter(), Rect::from_center_size(draw_pc, Vec2::splat(34.0)), 17.0, play_resp.has_focus(), false);
    let morph = theme::anim_bool(ui.ctx(), "m-bar-play-morph", playing, super::motion::DUR_MICRO);
    if morph < 0.99 {
        glyphs::draw(ui, draw_pc, 22.0, glyphs::PLAY, theme::with_alpha(theme::nuvia::INK, 1.0 - morph));
    }
    if morph > 0.01 {
        glyphs::draw(ui, draw_pc, 22.0, glyphs::PAUSE, theme::with_alpha(theme::nuvia::INK, morph));
    }
    if play_resp.clicked() {
        app.toggle();
    }

    // Middle area: clicking title/cover opens Now Playing
    let text_l = cover.right() + 10.0;
    let text_r = btn_play_r.left() - 4.0;
    let text_w = (text_r - text_l).max(20.0);

    text_at(ui, pos2(text_l, cy - 14.0), &t.title, theme::semibold(13.0), theme::text(), text_w);

    let artist_str = t.artist_line();
    text_at(ui, pos2(text_l, cy + 1.0), &artist_str, theme::regular(11.0), theme::text_dim(), text_w);

    // Hit area for opening Now Playing (cover and title/artist area)
    let open_area = Rect::from_min_max(cap.left_top(), pos2(btn_play_r.left() - 2.0, cap.bottom()));
    let open_resp = ui.interact(open_area, ui.scope_id().with("m-bar-open-np"), Sense::click());
    let open_resp = named(open_resp, "Open player").on_hover_text("Open Now Playing").on_hover_cursor(egui::CursorIcon::PointingHand);
    let oh = theme::anim_bool(ui.ctx(), open_resp.id.with("h"), open_resp.hovered(), super::motion::DUR_MICRO);
    let op = theme::anim_bool(ui.ctx(), open_resp.id.with("p"), open_resp.is_pointer_button_down_on(), super::motion::DUR_MICRO);
    if oh > 0.01 || op > 0.01 {
        ui.painter().rect_filled(open_area.shrink(4.0), 12.0, theme::glass(0.05 * oh + 0.06 * op));
    }
    super::motion::focus_ring_fade(ui.ctx(), open_resp.id, ui.painter(), open_area.shrink(2.0), 12.0, open_resp.has_focus(), false);
    if open_resp.has_focus() {
        theme::focus_ring(ui.painter(), open_area.shrink(2.0), 14.0);
    }
    if open_resp.clicked() {
        app.actions.push(Action::OpenNowPlaying(true));
    }
}

pub fn bottom_nav(app: &mut App, ui: &mut Ui) {
    let rect = ui.max_rect();
    let p = app.page.clone();
    let mut go_to: Option<Page> = None;

    let dark = theme::is_dark();
    let bg = if dark { theme::nuvia::SURFACE_DARK } else { theme::nuvia::SURFACE };
    let hover_bg = if dark { Color32::from_rgb(52, 48, 68) } else { Color32::from_rgb(235, 230, 255) };
    theme::nuvia::paint_card(ui.painter(), rect, 0.0, bg, theme::nuvia::INK, 1.8, Vec2::ZERO, Color32::TRANSPARENT);
    ui.painter().line_segment([rect.left_top(), rect.right_top()], egui::Stroke::new(1.8, theme::nuvia::INK));

    let items = [
        ("Home", glyphs::HOME, Page::Home, p == Page::Home),
        ("New", glyphs::EXPLORE, Page::New, p == Page::New),
        ("Library", glyphs::LIBRARY, Page::Library(LibTab::Playlists), matches!(p, Page::Library(_))),
        ("Downloads", glyphs::DOWNLOAD, Page::Downloads, p == Page::Downloads),
        ("Search", glyphs::SEARCH, Page::Search(String::new()), matches!(p, Page::Search(_))),
    ];

    let w = rect.width() / items.len() as f32;
    for (i, (label, glyph, page, selected)) in items.into_iter().enumerate() {
        let item_rect = Rect::from_min_size(pos2(rect.left() + i as f32 * w, rect.top()), vec2(w, rect.height()));
        let resp = ui.interact(item_rect, ui.scope_id().with(("bottom-tab", label)), Sense::click());
        let resp = named(resp, label).on_hover_cursor(egui::CursorIcon::PointingHand);
        let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.15);

        let pressed = resp.is_pointer_button_down_on();
        let p_off = if pressed { vec2(0.8, 0.8) } else { Vec2::ZERO };
        let icon_box = Rect::from_center_size(pos2(item_rect.center().x, item_rect.top() + 18.0) + p_off, vec2(40.0, 26.0));
        let fill = if selected {
            theme::nuvia::DREAM_LILAC
        } else if h > 0.05 {
            theme::lerp_color(bg, hover_bg, h)
        } else {
            bg
        };
        let shadow_off = if pressed { vec2(0.6, 0.6) } else if selected { vec2(1.8, 1.8) } else { vec2(1.2, 1.2) };
        theme::nuvia::paint_card(ui.painter(), icon_box, 7.0, fill, theme::nuvia::INK, 1.4, shadow_off, theme::nuvia::INK);
        if resp.has_focus() {
            theme::focus_ring(ui.painter(), icon_box, 7.0);
        }

        let icon_fg = if selected { theme::nuvia::INK } else { theme::text() };
        glyphs::draw(ui, icon_box.center(), 17.0, glyph, icon_fg);

        let label_fg = if selected { theme::text() } else { theme::text_dim() };
        let font = if selected { theme::bold(10.5) } else { theme::semibold(10.5) };
        ui.painter().text(pos2(item_rect.center().x, item_rect.bottom() - 6.0), Align2::CENTER_BOTTOM, label, font, label_fg);

        if resp.clicked() {
            go_to = Some(page);
        }
    }

    if let Some(p) = go_to {
        app.actions.push(Action::Go(p));
    }
}

/// The player: one frosted capsule floating over the bottom of the window, as in the
/// heloop desktop app. Transport on the left, the sleeve with its titles and seek
/// line in the middle, favourites / lyrics / queue / volume on the right.
pub fn player_bar(app: &mut App, ui: &mut Ui, now: f64, frosted: bool) {
    if is_mobile(ui.ctx()) {
        mobile_player_bar(app, ui, now);
        return;
    }
    let full = ui.max_rect();
    if frosted {
        // Keep the floating capsule as the only painted player surface. A full-width
        // fade here reads as a second, rectangular panel behind the capsule.
        ui.interact(full, ui.scope_id().with("player-strip"), Sense::hover());
    }
    const H: f32 = 58.0;
    let w = (full.width() - 24.0).min(680.0);
    let cap = Rect::from_min_size(pos2(full.center().x - w / 2.0, full.bottom() - 16.0 - H), vec2(w, H));
    let ctx = ui.ctx().clone();
    let bg = if theme::is_dark() { theme::nuvia::SURFACE_DARK } else { theme::nuvia::SURFACE };
    theme::nuvia::paint_card(ui.painter(), cap, 22.0, bg, theme::nuvia::INK, 2.0, vec2(3.5, 3.5), theme::nuvia::INK);

    let status = app.audio.status.clone();
    // An Automix handoff keeps the outgoing song on this strip until the next one is
    // the louder of the two.
    let hold = app.mix_hold().map(|h| (h.total, h.mix, app.mix_hold_pos(h)));
    let track = match &hold {
        Some(_) => app.shown().cloned(),
        None => app.current().cloned(),
    };
    let enabled = track.is_some();
    let playing = app.playing();
    let accent = app.accent_color();
    let cy = cap.center().y;
    let narrow = cap.width() < 550.0;
    let pad = 16.0;
    let run_w = if narrow { 112.0 } else { 184.0 };
    let right_w = 132.0;
    let run_l = cap.left() + pad;
    let right_l = cap.right() - pad - right_w;
    let lcd_l = run_l + run_w + 8.0;
    let cover = Rect::from_center_size(pos2(lcd_l + 17.0, cy), Vec2::splat(34.0));
    let text_l = cover.right() + 8.0;
    let text_r = right_l - 6.0;
    let text_w = (text_r - text_l).max(20.0);

    // Transport: shuffle | previous · play · next | repeat in Nuvia squircle cards
    let tbtn = |ui: &mut Ui, x: f32, key: &str, name: &str, active: bool, btn_enabled: bool| -> (egui::Response, f32, bool) {
        let r = Rect::from_center_size(pos2(x, cy), Vec2::splat(30.0));
        let resp = ui.interact(r, ui.scope_id().with(("bar-t", key)), if btn_enabled { Sense::click() } else { Sense::hover() });
        let resp = named(resp, name)
            .on_hover_text(name)
            .on_hover_cursor(if btn_enabled { egui::CursorIcon::PointingHand } else { egui::CursorIcon::NotAllowed });
        let h = if btn_enabled { theme::anim_bool(&ctx, resp.id.with("h"), resp.hovered(), super::motion::DUR_MICRO) } else { 0.0 };
        let pressed = btn_enabled && resp.is_pointer_button_down_on();

        let dark = theme::is_dark();
        let bg = if dark { theme::nuvia::SURFACE_DARK } else { theme::nuvia::SURFACE };
        let hover_bg = if dark { Color32::from_rgb(52, 48, 68) } else { Color32::from_rgb(235, 230, 255) };
        let base_fill = theme::lerp_color(bg, hover_bg, h);
        let fill = super::motion::hover_tint(&ctx, resp.id.with("act"), active, base_fill, theme::nuvia::DREAM_LILAC, super::motion::DUR_MICRO);
        let fade = if btn_enabled { 1.0 } else { 0.45 };
        let (p_off, s_off) = super::motion::press_offset(&ctx, resp.id, pressed, vec2(1.5 + 0.4 * h, 1.5 + 0.4 * h), vec2(0.8, 0.8));
        let badge_rect = Rect::from_center_size(r.center() + p_off, Vec2::splat(27.0));
        theme::nuvia::paint_card(
            ui.painter(),
            badge_rect,
            7.0,
            theme::with_alpha(fill, fade),
            theme::with_alpha(theme::nuvia::INK, fade),
            1.4,
            s_off,
            theme::with_alpha(theme::nuvia::INK, fade),
        );
        super::motion::focus_ring_fade(&ctx, resp.id, ui.painter(), badge_rect, 7.0, resp.has_focus(), false);

        (resp, h, pressed)
    };
    let mid = run_l + (run_w - 8.0) / 2.0;
    if !narrow {
        let (r, _h, p) = tbtn(ui, run_l + 16.0, "shuffle", "Shuffle up next", false, true);
        let p_off = if p { vec2(0.8, 0.8) } else { Vec2::ZERO };
        glyphs::draw(ui, r.rect.center() + p_off, 20.0, glyphs::SHUFFLE, theme::text());
        if r.clicked() {
            app.shuffle_upcoming();
        }
    }
    let (r, _h, p) = tbtn(ui, mid - 34.0, "prev", "Previous", false, enabled);
    let p_off = if p { vec2(0.8, 0.8) } else { Vec2::ZERO };
    glyphs::draw(ui, r.rect.center() + p_off, 20.0, glyphs::PREVIOUS, theme::with_alpha(theme::text(), if enabled { 1.0 } else { 0.45 }));
    if r.clicked() && enabled {
        app.prev();
    }
    let r = ui.interact(Rect::from_center_size(pos2(mid, cy), Vec2::splat(38.0)), ui.scope_id().with(("bar-t", "play")), if enabled { Sense::click() } else { Sense::hover() });
    let play_label = if playing { "Pause" } else { "Play" };
    let r = named(r, play_label)
        .on_hover_text(play_label)
        .on_hover_cursor(if enabled { egui::CursorIcon::PointingHand } else { egui::CursorIcon::NotAllowed });
    let c = r.rect.center();
    let morph = theme::anim_bool(&ctx, "bar-play-morph", playing || app.buffering, 0.18);
    let ph = if enabled { theme::anim_bool(&ctx, r.id.with("h"), r.hovered(), super::motion::DUR_MICRO) } else { 0.0 };
    let (press_off, shadow_off) = super::motion::press_offset(
        &ctx,
        r.id,
        enabled && r.is_pointer_button_down_on(),
        vec2(2.2 + 0.5 * ph, 2.2 + 0.5 * ph),
        vec2(1.0, 1.0),
    );
    let play_fade = if enabled { 1.0 } else { 0.45 };
    let play_r = 18.0 + if super::motion::decorative_enabled() { 1.0 * ph } else { 0.0 };
    let play_fill = theme::lerp_color(theme::nuvia::LIME_BLOOM, theme::nuvia::DREAM_LILAC, ph * 0.22);
    theme::nuvia::paint_circle(
        ui.painter(),
        c + press_off,
        play_r,
        theme::with_alpha(play_fill, play_fade),
        theme::with_alpha(theme::nuvia::INK, play_fade),
        1.8,
        shadow_off,
        theme::with_alpha(theme::nuvia::INK, play_fade),
    );
    super::motion::focus_ring_fade(
        &ctx,
        r.id,
        ui.painter(),
        Rect::from_center_size(c + press_off, Vec2::splat(play_r * 2.0)),
        play_r,
        r.has_focus(),
        false,
    );
    let fg = theme::with_alpha(theme::nuvia::INK, play_fade);
    if app.buffering {
        let a = now as f32 * 6.0;
        let pts: Vec<Pos2> = (0..16).map(|i| c + press_off + vec2((a + i as f32 * 0.24).cos(), (a + i as f32 * 0.24).sin()) * 8.0).collect();
        ui.painter().add(egui::Shape::Path(egui::epaint::PathShape::line(pts, egui::epaint::PathStroke::new(2.2, fg))));
        if !app.bg_throttled {
            ctx.request_repaint_after(std::time::Duration::from_millis(33));
        }
    } else {
        // The glyphs cross-fade rather than swap: the site keeps its pause mark up
        // through a buffer, and a hard cut between the two weights flickers.
        if morph < 1.0 {
            glyphs::draw(ui, c + press_off, 24.0, glyphs::PLAY, theme::with_alpha(fg, 1.0 - morph));
        }
        if morph > 0.0 {
            glyphs::draw(ui, c + press_off, 24.0, glyphs::PAUSE, theme::with_alpha(fg, morph));
        }
    }
    if r.clicked() && enabled {
        app.toggle();
    }
    let (r, _h, p) = tbtn(ui, mid + 34.0, "next", "Next", false, enabled);
    let p_off = if p { vec2(0.8, 0.8) } else { Vec2::ZERO };
    glyphs::draw(ui, r.rect.center() + p_off, 20.0, glyphs::NEXT, theme::with_alpha(theme::text(), if enabled { 1.0 } else { 0.45 }));
    if r.clicked() && enabled {
        app.next();
    }
    if !narrow {
        let (glyph, on) = match app.queue.repeat {
            Repeat::Off => (glyphs::REPEAT, false),
            Repeat::All => (glyphs::REPEAT, true),
            Repeat::One => (glyphs::REPEAT_ONE, true),
        };
        let (r, _h, p) = tbtn(ui, run_l + run_w - 8.0 - 16.0, "repeat", "Repeat", on, true);
        let p_off = if p { vec2(0.8, 0.8) } else { Vec2::ZERO };
        glyphs::draw(ui, r.rect.center() + p_off, 20.0, glyph, if on { theme::nuvia::INK } else { theme::text() });
        if r.clicked() {
            app.queue.repeat = match app.queue.repeat {
                Repeat::Off => Repeat::All,
                Repeat::All => Repeat::One,
                Repeat::One => Repeat::Off,
            };
        }
    }

    // Seek: a thin line under the sleeve and titles, thicker while it has the pointer.
    let held = hold.is_some();
    let (total, mix) = match &hold {
        Some((total, mix, _)) => (*total, *mix),
        None => {
            let total = status
                .duration()
                .map(|d| d.as_secs_f32())
                .or(track.as_ref().and_then(|t| t.duration).map(|d| d as f32))
                .unwrap_or(0.0);
            let next = app.queue.upcoming().is_some() || app.autoplay;
            let mix = match (total > 0.0, next, app.queue.repeat) {
                (true, true, repeat) if repeat != Repeat::One => {
                    status.mix_secs(status.duration().or_else(|| track.as_ref().and_then(|t| t.duration).map(|s| std::time::Duration::from_secs(s as u64)))).min(total * 0.5)
                }
                _ => 0.0,
            };
            (total, mix)
        }
    };
    let smooth = match &hold {
        Some((_, _, pos)) => *pos,
        None => status.position_smooth().as_secs_f32(),
    };
    let pos = app.seek_drag.unwrap_or(smooth).min(total.max(0.0));
    let seek_hit = Rect::from_min_max(pos2(text_l, cap.bottom() - 20.0), pos2(text_r, cap.bottom() + 4.0));
    let sresp = ui.interact(seek_hit, ui.scope_id().with("bar-seek"), if held || total <= 0.0 { Sense::hover() } else { Sense::click_and_drag() });
    let sresp = if total > 0.0 && !held { sresp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { sresp };
    sresp.widget_info(|| egui::WidgetInfo::slider(total > 0.0 && !held, pos as f64, "Seek"));
    let focus = theme::anim_bool(&ctx, "bar-seek-h", total > 0.0 && !held && (sresp.hovered() || sresp.dragged() || sresp.has_focus()), 0.15);
    let (sx0, sx1) = (text_l, text_r);
    let sy = cap.bottom() - 7.0;
    let thick = 4.0 + 2.0 * focus;
    let line_r = Rect::from_min_max(pos2(sx0, sy - thick / 2.0), pos2(sx1, sy + thick / 2.0));
    if sresp.has_focus() {
        theme::focus_ring(ui.painter(), line_r.expand2(vec2(2.0, 4.0)), 4.0);
    }
    let track_bg = if theme::is_dark() { Color32::from_rgb(45, 42, 60) } else { Color32::from_rgb(222, 218, 240) };
    ui.painter().rect_filled(line_r, thick / 2.0, track_bg);
    ui.painter().rect_stroke(line_r, thick / 2.0, egui::Stroke::new(1.0, theme::nuvia::INK), egui::StrokeKind::Inside);
    // Automix's handoff window, tinted on the part still to play.
    if mix > 0.5 {
        let edge = sx0 + (sx1 - sx0) * ((total - mix) / total);
        let band = Rect::from_min_max(pos2(edge, line_r.top()), line_r.max);
        ui.painter().rect_filled(band, thick / 2.0, theme::with_alpha(accent, 0.30));
        let tick = Rect::from_min_size(pos2(edge - 0.75, line_r.top()), vec2(1.5, thick));
        ui.painter().rect_filled(tick, 0.75, theme::with_alpha(accent, 0.9));
    }
    let frac = if total > 0.0 { (pos / total).clamp(0.0, 1.0) } else { 0.0 };
    if frac > 0.0 {
        let played_r = Rect::from_min_size(line_r.min, vec2(line_r.width() * frac, thick));
        ui.painter().rect_filled(played_r, thick / 2.0, theme::nuvia::LIME_BLOOM);
        if focus > 0.1 {
            ui.painter().circle_filled(pos2(played_r.right(), sy), thick * 1.1, theme::nuvia::INK);
        }
    }
    let at = |p: Pos2| (((p.x - sx0) / (sx1 - sx0)).clamp(0.0, 1.0) * total).max(0.0);

    // Sleeve: the mark when nothing is playing; a click goes up into the player.
    match &track {
        Some(t) => {
            widgets::paint_cover_xfade(ui, egui::Id::unique("player-bar-art"), cover, &t.thumbs, 8.0, 1.0);
            ui.painter().rect_stroke(cover, 8.0, egui::Stroke::new(1.4, theme::nuvia::INK), egui::StrokeKind::Inside);
            let ar = ui.interact(cover, ui.scope_id().with("bar-art"), Sense::click());
            let ar = named(ar, "Open now playing").on_hover_cursor(egui::CursorIcon::PointingHand);
            let ah = theme::anim_bool(&ctx, ar.id.with("h"), ar.hovered(), 0.15);
            if ah > 0.0 {
                // egui has no blur of what's already drawn: frost the sleeve with a milky
                // pane and a scrim, so the art reads soft under the expand mark.
                ui.painter().rect_filled(cover, 6.0, theme::glass(0.16 * ah));
                ui.painter().rect_filled(cover, 6.0, theme::shade(0.3 * ah));
                glyphs::draw(ui, cover.center(), 14.0, glyphs::MAXIMIZE_2, theme::with_alpha(Color32::WHITE, ah));
            }
            if ar.clicked() {
                app.actions.push(Action::OpenNowPlaying(true));
            }
        }
        None => {
            ui.painter().rect_filled(cover, 6.0, theme::glass(0.08));
            paint_mark(ui, cover.shrink(8.0));
        }
    }

    // Titles, dimmed while the seek line has the pointer; the artist line gives way to
    // the times, which take the same row so nothing overlaps.
    let (title, _) = match &track {
        Some(t) => (t.title.clone(), ()),
        None => ("heloop".to_owned(), ()),
    };
    let fade = 1.0 - 0.7 * focus;
    let afade = 1.0 - focus;
    let tr = text_at(ui, pos2(text_l, cy - 15.0), &title, theme::semibold(13.0), theme::with_alpha(theme::text(), fade), text_w);
    if let Some(t) = &track {
        let tre = ui.interact(tr, ui.scope_id().with("bar-title"), Sense::click());
        if named(tre, &t.title).on_hover_text(&t.title).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            app.actions.push(Action::OpenNowPlaying(true));
        }
    }
    let mut ax = text_l;
    if afade > 0.01 && let Some(t) = &track {
        for (i, a) in t.artists.iter().enumerate() {
            let s = if i + 1 < t.artists.len() { format!("{}, ", a.name) } else { a.name.clone() };
            let r = text_at(ui, pos2(ax, cy + 2.0), &s, theme::regular(11.5), theme::with_alpha(theme::text_dim(), afade), (text_l + text_w - ax).max(10.0));
            if let Some(id) = &a.id {
                let resp = ui.interact(r, ui.scope_id().with(("bar-artist", i)), Sense::click());
                let resp = named(resp, &a.name).on_hover_cursor(egui::CursorIcon::PointingHand);
                let ah = theme::anim_bool(&ctx, resp.id.with("h"), resp.hovered(), super::motion::DUR_MICRO);
                if ah > 0.01 {
                    ui.painter().hline(r.x_range(), r.bottom(), egui::Stroke::new(1.0, theme::with_alpha(theme::text_dim(), ah * afade)));
                }
                if resp.clicked() {
                    app.actions.push(Action::Open(Target::Artist(id.clone())));
                }
            }
            ax = r.right();
            if ax > text_l + text_w {
                break;
            }
        }
    }
    if focus > 0.0 && total > 0.0 {
        let col = theme::with_alpha(theme::text(), focus);
        let g = widgets::galley(ui, &fmt_time(pos as u32), theme::semibold(11.5), theme::text(), 80.0);
        ui.painter().galley(pos2(text_l, cy + 2.0), g, col);
        let left = fmt_time((total - pos).max(0.0) as u32);
        let g = widgets::galley(ui, &format!("-{left}"), theme::semibold(11.5), theme::text(), 80.0);
        ui.painter().galley(pos2(text_r - g.size().x, cy + 2.0), g, col);
    }

    // Right: favourite, lyrics, up next, volume. Volume opens a floating pill above its
    // button on hover/focus so sibling buttons never disappear for keyboard or touch users.
    let vol = app.audio.volume();
    let rslot = |i: usize| right_l + 21.0 + i as f32 * 33.0;
    let vol_r = Rect::from_center_size(pos2(rslot(3), cy), Vec2::splat(28.0));
    let open_id = ui.scope_id().with("bar-vol");
    let was = ui.data(|d| d.get_temp::<bool>(open_id).unwrap_or(false));
    let hover = |r: Rect| ctx.input(|i| i.pointer.hover_pos()).is_some_and(|p| r.contains(p));
    let vol_pop = Rect::from_min_max(pos2(vol_r.right() - 122.0, cap.top() - 38.0), pos2(vol_r.right() + 4.0, cap.top() + 2.0));
    let rbtn = |ui: &mut Ui, i: usize, key: &str, name: &str, active: bool, fill_color: Option<Color32>| -> (egui::Response, f32, bool) {
        let r = Rect::from_center_size(pos2(rslot(i), cy), Vec2::splat(28.0));
        let resp = ui.interact(r, ui.scope_id().with(("bar-r", key)), Sense::click());
        let resp = named(resp, name).on_hover_text(name).on_hover_cursor(egui::CursorIcon::PointingHand);
        let h = theme::anim_bool(&ctx, resp.id.with("h"), resp.hovered(), super::motion::DUR_MICRO);
        let pressed = resp.is_pointer_button_down_on();

        let dark = theme::is_dark();
        let bg = if dark { theme::nuvia::SURFACE_DARK } else { theme::nuvia::SURFACE };
        let hover_bg = if dark { Color32::from_rgb(52, 48, 68) } else { Color32::from_rgb(235, 230, 255) };
        let base_fill = theme::lerp_color(bg, hover_bg, h);
        let target_fill = fill_color.unwrap_or(theme::nuvia::DREAM_LILAC);
        let fill = super::motion::hover_tint(&ctx, resp.id.with("act"), active || fill_color.is_some(), base_fill, target_fill, super::motion::DUR_MICRO);
        let (p_off, s_off) = super::motion::press_offset(&ctx, resp.id, pressed, vec2(1.5 + 0.4 * h, 1.5 + 0.4 * h), vec2(0.8, 0.8));
        let badge_rect = Rect::from_center_size(r.center() + p_off, Vec2::splat(26.0));
        theme::nuvia::paint_card(ui.painter(), badge_rect, 7.0, fill, theme::nuvia::INK, 1.4, s_off, theme::nuvia::INK);
        super::motion::focus_ring_fade(&ctx, resp.id, ui.painter(), badge_rect, 7.0, resp.has_focus(), false);

        (resp, h, pressed)
    };
    {
        // What's heard, like Now playing's menu: a song version standing in for the video.
        let heard = if held { track.clone() } else { app.playing_track().cloned().or_else(|| track.clone()) };
        let liked = heard.as_ref().is_some_and(|t| app.liked.contains(&t.id));
        let like_bg = if liked { Some(theme::nuvia::COTTON_CANDY) } else { None };
        let (r, _h, p) = rbtn(ui, 0, "like", if liked { "Remove from favourites" } else { "Add to favourites" }, liked, like_bg);
        let p_off = if p { vec2(0.8, 0.8) } else { Vec2::ZERO };
        let star_glyph = if liked { glyphs::STAR_FILLED } else { glyphs::STAR };
        glyphs::draw(ui, r.rect.center() + p_off, 15.0, star_glyph, if liked { theme::nuvia::INK } else { theme::text() });
        if r.clicked()
            && let Some(t) = heard
        {
            app.actions.push(Action::Like(t, !liked));
        }
        let lyrics_on = app.np_open && app.np_tab == NpTab::Lyrics && !app.no_lyrics();
        let (r, _h, p) = rbtn(ui, 1, "lyrics", "Lyrics", lyrics_on, None);
        let p_off = if p { vec2(0.8, 0.8) } else { Vec2::ZERO };
        glyphs::draw(ui, r.rect.center() + p_off, 15.0, if lyrics_on { glyphs::LYRICS } else { glyphs::LYRICS_OFF }, if lyrics_on { theme::nuvia::INK } else { theme::text() });
        if r.clicked() {
            if lyrics_on {
                app.np_open = false;
            } else {
                app.np_tab = NpTab::Lyrics;
                app.actions.push(Action::OpenNowPlaying(true));
            }
        }
        let queue_open = if app.np_open { app.np_tab == NpTab::UpNext } else { app.queue_open };
        let queue_bg = if queue_open { Some(theme::nuvia::SKY_DRIFT) } else { None };
        let (r, _h, p) = rbtn(ui, 2, "queue", "Up next", queue_open, queue_bg);
        let p_off = if p { vec2(0.8, 0.8) } else { Vec2::ZERO };
        glyphs::draw(ui, r.rect.center() + p_off, 15.0, glyphs::QUEUE, if queue_open { theme::nuvia::INK } else { theme::text() });
        if r.clicked() {
            if app.np_open {
                app.np_tab = if queue_open { NpTab::Art } else { NpTab::UpNext };
            } else {
                app.queue_open = !app.queue_open;
            }
        }
    }
    let (r, _h, p) = rbtn(ui, 3, "vol", "Volume / Mute", vol == 0.0, None);
    let open = hover(vol_r) || r.has_focus() || (was && (hover(vol_pop) || ui.input(|i| i.pointer.any_down())));
    ui.data_mut(|d| d.insert_temp(open_id, open));
    let reveal = theme::anim_bool(&ctx, "bar-vol-reveal", open, 0.15);
    if reveal > 0.05 {
        egui::Area::new(egui::Id::unique("bar-vol-pop"))
            .order(egui::Order::Foreground)
            .fixed_pos(vol_pop.min)
            .show(&ctx, |ui| {
                ui.set_opacity(reveal);
                let pop_r = Rect::from_min_size(vol_pop.min, vec2(vol_pop.width(), 34.0));
                theme::nuvia::paint_pill(ui.painter(), pop_r, bg, theme::nuvia::INK, 1.5, vec2(2.0, 2.0), theme::nuvia::INK);
                let slider_r = Rect::from_center_size(pop_r.center(), vec2(pop_r.width() - 24.0, 22.0));
                volume_slider(app, ui, slider_r, "bar");
            });
    }
    let p_off = if p { vec2(0.8, 0.8) } else { Vec2::ZERO };
    // Three arcs, not two: the desktop app lights them a third at a time.
    let step = glyphs::volume_step(vol);
    glyphs::draw(ui, r.rect.center() + p_off, 15.0, glyphs::VOLUME[step], if vol == 0.0 { theme::nuvia::INK } else { theme::text() });
    if r.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll != 0.0 {
            app.audio.set_volume((vol + scroll / 600.0).clamp(0.0, 1.0));
        }
    }
    if r.clicked() {
        let stash = unmute_id();
        if vol > 0.0 {
            ui.data_mut(|d| d.insert_temp(stash, vol));
            app.audio.set_volume(0.0);
        } else {
            app.audio.set_volume(ui.data(|d| d.get_temp::<f32>(stash)).unwrap_or(0.6));
        }
    }

    if total > 0.0
        && let Some(p) = sresp.interact_pointer_pos()
    {
        if sresp.dragged() {
            app.seek_drag = Some(at(p));
        }
        if sresp.drag_stopped() || sresp.clicked() {
            app.seek_drag = None;
            app.actions.push(Action::Seek(at(p)));
        }
    }
}

/// The heloop mark, fitted inside `r` (the sleeve slot when nothing plays).
fn paint_mark(ui: &Ui, r: Rect) {
    mark(ui, r, Color32::from_white_alpha(230));
}

/// The heloop mark, fitted inside `r`, tinted `tint`.
fn mark(ui: &Ui, r: Rect, tint: Color32) {
    const MARK: &[u8] = include_bytes!("../../assets/icon/mark.png");
    const W: f32 = 256.0;
    const H: f32 = 256.0;
    let key = egui::Id::unique("heloop-mark");
    let tex = match ui.ctx().data(|d| d.get_temp::<egui::TextureHandle>(key)) {
        Some(t) => t,
        None => {
            let Ok(img) = image::load_from_memory(MARK) else { return };
            let img = img.into_rgba8();
            let color = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
            let t = ui.ctx().load_texture("heloop-mark", color, egui::TextureOptions::LINEAR);
            ui.ctx().data_mut(|d| d.insert_temp(key, t.clone()));
            t
        }
    };
    let k = (r.width() / W).min(r.height() / H);
    let dst = Rect::from_center_size(r.center(), vec2(W * k, H * k));
    ui.painter().image(tex.id(), dst, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), tint);
}

/// The enlarged heloop emblem in the sidebar (logo only, no text).
fn sidebar_wordmark(ui: &Ui, r: Rect, icon_size: f32) {
    const ICON: &[u8] = include_bytes!("../../assets/icon/icon.png");
    let key = egui::Id::unique("heloop-sidebar-icon");
    let tex = match ui.ctx().data(|d| d.get_temp::<egui::TextureHandle>(key)) {
        Some(t) => t,
        None => {
            let Ok(img) = image::load_from_memory(ICON) else { return };
            let img = img.into_rgba8();
            let color = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
            let t = ui.ctx().load_texture("heloop-sidebar-icon", color, egui::TextureOptions::LINEAR);
            ui.ctx().data_mut(|d| d.insert_temp(key, t.clone()));
            t
        }
    };
    let icon_rect = Rect::from_min_size(pos2(r.left() + 2.0, r.center().y - icon_size / 2.0), Vec2::splat(icon_size));
    ui.painter().image(tex.id(), icon_rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
}

/// Where Mute keeps the volume to go back to (the player bar's and the mini player's).
pub fn unmute_id() -> egui::Id {
    egui::Id::unique("unmute")
}

/// The volume track: click or drag to set, scroll over it to nudge.
pub(super) fn volume_slider(app: &mut App, ui: &mut Ui, slider: Rect, salt: &str) {
    let vol = app.audio.volume();
    let vresp = ui.interact(slider, ui.scope_id().with(salt), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::PointingHand);
    vresp.widget_info(|| egui::WidgetInfo::slider(true, vol as f64, "Volume"));
    let vh = theme::anim_bool(ui.ctx(), ui.scope_id().with((salt, "h")), vresp.hovered() || vresp.dragged(), 0.15);
    let track_r = Rect::from_center_size(slider.center(), vec2(slider.width(), 6.0));
    let track_bg = if theme::is_dark() { Color32::from_rgb(45, 42, 60) } else { Color32::from_rgb(222, 218, 240) };
    ui.painter().rect_filled(track_r, 3.0, track_bg);
    ui.painter().rect_stroke(track_r, 3.0, egui::Stroke::new(1.2, theme::nuvia::INK), egui::StrokeKind::Inside);
    let fill = Rect::from_min_size(track_r.min, vec2(track_r.width() * vol, 6.0));
    ui.painter().rect_filled(fill, 3.0, theme::nuvia::LIME_BLOOM);
    theme::nuvia::paint_circle(ui.painter(), pos2(fill.right(), track_r.center().y), 4.5 + 2.5 * vh, theme::nuvia::LIME_BLOOM, theme::nuvia::INK, 1.4, vec2(1.0, 1.0), theme::nuvia::INK);
    if let Some(p) = vresp.interact_pointer_pos()
        && (vresp.dragged() || vresp.clicked())
    {
        app.audio.set_volume(((p.x - track_r.left()) / track_r.width()).clamp(0.0, 1.0));
    }
    if vresp.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll != 0.0 {
            app.audio.set_volume((vol + scroll / 600.0).clamp(0.0, 1.0));
        }
    }
}

// ------------------------------------------------------------------ queue drawer

pub fn queue_drawer(app: &mut App, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("Up next").font(theme::bold(20.0)));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            // Left of the window buttons, which sit over the drawer's top right.
            ui.add_space(super::titlebar::right_gap(ui.ctx(), ui.max_rect(), 0.0));
            if icon_button(ui, icon::X, 16.0, "Close queue", false).clicked() {
                app.queue_open = false;
            }
        });
    });
    let upcoming_count = app.queue.tracks.len().saturating_sub(usize::from(app.queue.index.is_some()));
    if upcoming_count > 0 && !app.jam.guest() {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let label = if upcoming_count == 1 { "1 upcoming".to_owned() } else { format!("{upcoming_count} upcoming") };
            ui.label(egui::RichText::new(label).font(theme::regular(12.0)).color(theme::text_dim()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::pill(ui, "Clear", None, false).on_hover_text("Clear upcoming songs").clicked() {
                    app.queue.clear_upcoming();
                    app.prefetch_next();
                    app.toast("Cleared upcoming queue");
                }
            });
        });
    }
    ui.add_space(8.0);
    queue_list(app, ui, "drawer");
}

/// Current track plus everything after it. Shared by the drawer and now playing.
pub fn queue_list(app: &mut App, ui: &mut Ui, salt: &str) {
    let now = ui.input(|i| i.time);
    let rows = super::pages::Rows::new(app, now);
    let scroll_in = widgets::capture_scroll_input(ui);
    let mut first_shape = egui::layers::ShapeIdx(0);
    let mut last_shape = egui::layers::ShapeIdx(0);
    let seq = app.ui_frame_seq;
    let mut row_y_map = std::mem::take(&mut app.queue_row_y);
    let mut removing = app.queue_removing;
    let out = egui::ScrollArea::vertical().id_salt(("queue", salt)).auto_shrink(false).animated(true).show(ui, |ui| {
        first_shape = widgets::next_shape_idx(ui);
        if app.queue.tracks.is_empty() {
            ui.label(egui::RichText::new("Nothing queued yet").color(theme::text_dim()));
            last_shape = widgets::next_shape_idx(ui);
            return;
        }
        let start = app.queue.index.unwrap_or(0);
        ui.checkbox(&mut app.autoplay, egui::RichText::new("Autoplay similar songs").color(theme::text_dim())).on_hover_cursor(egui::CursorIcon::PointingHand);
        ui.add_space(6.0);
        let (queue, liked, acts, has_current, is_guest, by) = (
            &app.queue.tracks,
            &app.liked,
            &mut app.actions,
            app.queue.index.is_some(),
            app.jam.guest(),
            &app.jam.by,
        );
        let queue_len = queue.len();
        widgets::visible_rows(ui, queue_len - start, |ui, k| {
            let i = start + k;
            let t = &queue[i];
            let current = k == 0 && has_current;
            let rem_t = match removing {
                Some((ri, started)) if ri == i => {
                    let dur = (super::motion::DUR_MICRO * theme::SPEED) as f64;
                    let p = ((now - started) / dur).clamp(0.0, 1.0) as f32;
                    if p >= 1.0 || theme::reduced_motion() {
                        acts.push(Action::QueueRemove(i));
                        removing = None;
                        1.0
                    } else {
                        super::motion::request_anim_repaint(ui.ctx());
                        super::motion::ease_out(p)
                    }
                }
                _ => 0.0,
            };
            let target_y = ui.cursor().top();
            let dy = super::motion::row_y_offset(ui.ctx(), &mut row_y_map, &t.id, str::to_owned, target_y, seq, queue_len);
            let row_start = widgets::next_shape_idx(ui);
            let o = widgets::RowOpts { current, added_by: by.get(&t.id).cloned(), ..rows.opts(liked, t, None, false) };
            let resp = ui.scope(|ui| {
                if rem_t > 0.01 {
                    ui.multiply_opacity(1.0 - rem_t);
                }
                widgets::track_row(ui, t, &o, acts)
            }).inner;
            if rem_t > 0.01 {
                let full_h = resp.rect.height();
                ui.add_space(-(full_h * rem_t));
            }
            if resp.clicked() {
                acts.push(if current { Action::TogglePlay } else { Action::QueueJump(i) });
            }
            if !current && !is_guest {
                let first_upcoming = start + usize::from(has_current);
                let can_up = i > first_upcoming;
                let can_down = i + 1 < queue_len;
                let x = Rect::from_center_size(resp.rect.right_center() - vec2(12.0, 0.0), Vec2::splat(26.0));
                let dn = Rect::from_center_size(resp.rect.right_center() - vec2(42.0, 0.0), Vec2::splat(26.0));
                let up = Rect::from_center_size(resp.rect.right_center() - vec2(72.0, 0.0), Vec2::splat(26.0));

                let xr = named(ui.interact(x, resp.id.with("rm"), Sense::click()), "Remove from queue")
                    .on_hover_text("Remove from queue")
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                let dnr = can_down.then(|| {
                    named(ui.interact(dn, resp.id.with("dn"), Sense::click()), "Move down in queue")
                        .on_hover_text("Move down")
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                });
                let upr = can_up.then(|| {
                    named(ui.interact(up, resp.id.with("up"), Sense::click()), "Move up in queue")
                        .on_hover_text("Move up")
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                });

                let show = xr.hovered()
                    || xr.has_focus()
                    || dnr.as_ref().is_some_and(|r| r.hovered() || r.has_focus())
                    || upr.as_ref().is_some_and(|r| r.hovered() || r.has_focus())
                    || resp.has_focus()
                    || ui.rect_contains_pointer(Rect::from_min_max(resp.rect.min, pos2(resp.rect.right() + 42.0, resp.rect.bottom())));

                let show_t = theme::anim_bool(ui.ctx(), resp.id.with("qbtns"), show, super::motion::DUR_MICRO);
                let paint_btn = |ui: &Ui, rect: Rect, r: &egui::Response, glyph: char, alpha: f32| {
                    if alpha <= 0.01 {
                        return;
                    }
                    let bh = theme::anim_bool(ui.ctx(), r.id.with("h"), r.hovered(), super::motion::DUR_MICRO);
                    let (p_off, _) = super::motion::press_offset(ui.ctx(), r.id, r.is_pointer_button_down_on(), Vec2::ZERO, vec2(0.8, 0.8));
                    let c = rect.center() + p_off;
                    let fill = theme::lerp_color(theme::surface_fill(), theme::nuvia::DREAM_LILAC, bh * 0.45);
                    ui.painter().circle_filled(c, 13.0, theme::with_alpha(fill, alpha));
                    ui.painter().circle_stroke(c, 13.0, egui::Stroke::new(1.2, theme::with_alpha(theme::nuvia::INK, alpha)));
                    super::motion::focus_ring_fade(ui.ctx(), r.id, ui.painter(), Rect::from_center_size(c, Vec2::splat(26.0)), 13.0, r.has_focus(), false);
                    let fg = theme::lerp_color(theme::text_dim(), theme::text(), bh);
                    icon_at(ui, c, glyph, 13.0, theme::with_alpha(fg, alpha));
                };

                if let Some(r) = &upr {
                    let a = if r.has_focus() { 1.0 } else { show_t };
                    paint_btn(ui, up, r, icon::CHEVRON_UP, a);
                    if r.clicked() {
                        acts.push(Action::QueueMove(i, i - 1));
                    }
                }
                if let Some(r) = &dnr {
                    let a = if r.has_focus() { 1.0 } else { show_t };
                    paint_btn(ui, dn, r, icon::CHEVRON_DOWN, a);
                    if r.clicked() {
                        acts.push(Action::QueueMove(i, i + 1));
                    }
                }
                let x_a = if xr.has_focus() { 1.0 } else { show_t.max(0.45) };
                paint_btn(ui, x, &xr, icon::X, x_a);
                if xr.clicked() && removing.is_none() {
                    if theme::reduced_motion() {
                        acts.push(Action::QueueRemove(i));
                    } else {
                        removing = Some((i, now));
                    }
                }
            }
            let row_end = widgets::next_shape_idx(ui);
            if dy.abs() > 0.5 {
                super::motion::translate_shape_range(ui, row_start, row_end, vec2(0.0, dy));
            }
        });
        last_shape = widgets::next_shape_idx(ui);
    });
    app.queue_row_y = row_y_map;
    app.queue_removing = removing;
    widgets::rubber_band_y(ui, &out, scroll_in, first_shape, last_shape);
}

// ------------------------------------------------------------------ toast

pub fn toast(app: &mut App, ctx: &egui::Context, now: f64) {
    let Some((msg, shown)) = &app.toast else { return };
    if *shown < 0.0 {
        return;
    }
    let age = (now - shown) as f32;
    let t = theme::ease_out(age / 0.25) * (1.0 - ((age - 3.6) / 0.4).clamp(0.0, 1.0));
    let screen = ctx.content_rect();
    let y_base = if screen.height() < 200.0 {
        screen.center().y + 22.0
    } else if is_mobile(ctx) {
        screen.bottom() - 134.0
    } else {
        screen.bottom() - app.bar_height() - 16.0
    };
    let y_slide = if theme::reduced_motion() { 0.0 } else { super::motion::SLIDE_RISE_PX * (1.0 - t) };
    egui::Area::new(egui::Id::unique("toast"))
        .order(egui::Order::Tooltip)
        .pivot(Align2::CENTER_BOTTOM)
        .fixed_pos(Pos2::new(screen.center().x, y_base + y_slide))
        .show(ctx, |ui| {
            ui.set_opacity(t);
            egui::Frame::new()
                .fill(theme::surface_fill())
                .stroke(egui::Stroke::new(theme::nuvia::BORDER_BUTTON, theme::nuvia::INK))
                .corner_radius(14)
                .inner_margin(egui::Margin::symmetric(18, 12))
                .shadow(egui::epaint::Shadow { offset: [3, 3], blur: 0, spread: 0, color: theme::nuvia::INK })
                .show(ui, |ui| {
                    ui.set_max_width(520.0);
                    ui.label(egui::RichText::new(msg.as_str()).font(theme::semibold(14.0)).color(theme::text()));
                });
        });
    // Frames only while it fades in or out; in between it just waits.
    if (0.25..4.1).contains(&age) {
        ctx.request_repaint_after(std::time::Duration::from_secs_f32(4.1 - age));
    } else {
        ctx.request_repaint();
    }
}
