//! Page bodies. Every page fades and slides in when navigated to.

use std::collections::HashSet;
use std::sync::atomic::Ordering;

use egui::{Align2, Color32, Rect, RichText, Sense, Ui, Vec2, pos2, vec2};

use super::widgets::{self, RowOpts, card, chip, h_scroll, named, paint_cover, pill, shelf_header, track_row};
use super::{Action, App, LibTab, Page, Selection};
use crate::backend::compact;
use crate::model::{Card, ShelfKind, Target, Track};
use crate::theme::{self, icon};

const CARD: f32 = 180.0;

/// How many tiles Apple fits across a feed row at this content width. The site
/// measures from its own viewport, which includes the navigation column this page
/// already sits past.
fn feed_columns(width: f32, square: bool) -> usize {
    if width < 640.0 {
        return if square { 2 } else { 1 };
    }
    let viewport = width + 260.0;
    match square {
        true if viewport < 1260.0 => 4,
        true if viewport < 1580.0 => 5,
        true => 6,
        false if viewport < 1260.0 => 2,
        false if viewport < 1580.0 => 3,
        false => 4,
    }
}

/// One tile of an Apple feed row: a share of the content on wide windows, the site's
/// own narrow width below its breakpoint.
fn feed_tile(ui: &Ui, square: bool) -> f32 {
    let width = ui.available_width();
    if width < 640.0 {
        if square {
            return ((width - 14.0) / 2.0).clamp(130.0, 180.0);
        } else {
            return (width - 24.0).clamp(240.0, 320.0);
        }
    }
    let min = if square { 144.0 } else { 270.0 };
    if width < 1024.0 {
        let cols = if square {
            if width < 820.0 { 3 } else { 4 }
        } else if width < 860.0 {
            2
        } else {
            3
        };
        let max_tile = if square { 200.0 } else { 340.0 };
        return ((width - 20.0 * (cols - 1) as f32) / cols as f32).clamp(min, max_tile);
    }
    let cols = feed_columns(width, square);
    ((width - 20.0 * (cols - 1) as f32) / cols as f32).max(min)
}

/// Rubber-band / elastic overscroll visual (iOS HIG §Scroll Views).
/// Paints a gradient "stretch" strip at the bottom edge when the user drags past
/// the content end. Springs back in ~300 ms ease-out when released.
/// Purely visual; the scroll position itself never moves past the edge.
fn rubber_band(ui: &mut Ui, out: &egui::scroll_area::ScrollAreaOutput<()>, now: f64) {
    let id_rb = out.id.with("rb");
    let scroll_y = out.state.clamped_offset().y;
    let max_y = (out.content_size.y - out.inner_rect.height()).max(0.0);
    let at_bottom = scroll_y >= max_y - 1.0;
    let drag_delta = ui.input(|i| i.pointer.delta().y);
    let is_dragging = ui.input(|i| i.pointer.is_decidedly_dragging());

    let (mut peak, mut release_t): (f32, f64) =
        ui.ctx().data(|d| d.get_temp(id_rb).unwrap_or((0.0_f32, f64::NEG_INFINITY)));

    if is_dragging && at_bottom && drag_delta < 0.0 {
        // shortcut: sqrt compression coefficient 0.45, capped at 80 px; tune if too strong
        peak = (peak + (-drag_delta) * 0.45).min(80.0);
        release_t = f64::NEG_INFINITY;
    } else if !is_dragging && peak > 0.5 {
        if release_t == f64::NEG_INFINITY {
            release_t = now;
        }
        let remaining = peak * (1.0 - theme::ease_out(((now - release_t) / 0.3) as f32));
        if remaining < 0.5 {
            peak = 0.0;
            release_t = f64::NEG_INFINITY;
        } else {
            peak = remaining;
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(16));
        }
    } else if !is_dragging {
        peak = 0.0;
        release_t = f64::NEG_INFINITY;
    }
    ui.ctx().data_mut(|d| d.insert_temp(id_rb, (peak, release_t)));

    if peak > 0.5 {
        let rect = out.inner_rect;
        let strip = Rect::from_min_max(
            pos2(rect.left(), rect.bottom() - peak),
            pos2(rect.right(), rect.bottom()),
        );
        let painter = ui.painter().with_clip_rect(rect);
        let base = ui.visuals().selection.bg_fill;
        let alpha = peak / 80.0 * 0.22; // max ~22% opacity at full stretch
        super::shell::vgradient(&painter, strip, theme::with_alpha(base, 0.0), theme::with_alpha(base, alpha));
        ui.ctx().request_repaint();
    }
}

pub fn page(app: &mut App, ui: &mut Ui, now: f64) {
    let t = theme::ease_out(((now - app.page_changed) / 0.32) as f32);
    if t < 1.0 {
        // The fade-in finishes even when nothing else is drawing frames.
        ui.ctx().request_repaint();
    }
    ui.set_opacity(0.15 + 0.85 * t);
    let page = app.page.clone();
    let page_id = ui.make_persistent_id(egui::IdSalt::new(("page", &page)));
    let kinetic_id = egui::Id::unique("page_kinetic_y");
    let is_coasting = ui.ctx().data(|d| d.get_temp::<f32>(kinetic_id)).is_some()
        || egui::scroll_area::State::load(ui.ctx(), page_id).map_or(false, |s| s.velocity().length() > 20.0);
    let mut tap_stop = false;

    if ui.input(|i| i.pointer.any_pressed()) {
        ui.ctx().data_mut(|d| d.remove::<f32>(kinetic_id));
        if is_coasting {
            tap_stop = true;
        }
    } else if let Some(v) = ui.ctx().data(|d| d.get_temp::<f32>(kinetic_id)) {
        let dt = ui.input(|i| i.stable_dt).min(0.05);
        let decay = 0.38;
        let new_v = v * (-dt / decay).exp();
        if new_v.abs() > 4.0 {
            ui.input_mut(|i| {
                i.smooth_scroll_delta.y += new_v * dt;
            });
            ui.ctx().data_mut(|d| d.insert_temp(kinetic_id, new_v));
            ui.ctx().request_repaint();
        } else {
            ui.ctx().data_mut(|d| d.remove::<f32>(kinetic_id));
        }
    }

    // Each page (each album, each search) keeps its own scroll position.
    let mut area = egui::ScrollArea::vertical().id_salt(("page", &page)).auto_shrink(false).animated(true);
    if tap_stop {
        let current_y = egui::scroll_area::State::load(ui.ctx(), page_id).map_or(0.0, |s| s.clamped_offset().y);
        area = area.vertical_scroll_offset(current_y);
    }
    // At the window's right edge: clear of where it resizes the window.
    ui.spacing_mut().scroll.bar_outer_margin += super::titlebar::edge_inset();
    // Dev hook: YTM_SCROLL=<px> pins the page scroll, for screenshots of lower sections.
    if let Some(y) = super::dev_var("YTM_SCROLL").and_then(|v| v.parse::<f32>().ok()) {
        area = area.vertical_scroll_offset(y);
    }
    let out = area.show(ui, |ui| {
        let max_w = if super::shell::is_mobile(ui.ctx()) {
            ui.available_width()
        } else {
            (ui.available_width() - 20.0).max(0.0)
        };
        ui.set_max_width(max_w);
        ui.add_space(18.0 * (1.0 - t));
        match &page {
            Page::Home => home(app, ui, now),
            Page::New => new(app, ui, now),
            Page::Search(q) => search(app, ui, q, now),
            Page::Album(id) | Page::Playlist(id) => collection(app, ui, id, now),
            Page::Artist(id) => artist(app, ui, id, now),
            Page::Library(tab) => library(app, ui, *tab, now),
            Page::Downloads => downloads(app, ui, now),
            Page::Settings => settings(app, ui),
            Page::Transfer => super::transfer::page(app, ui, now),
            Page::Jam => super::jam::page(app, ui),
        }
        // Room to scroll the last rows clear of the player bar / bottom nav.
        let pad = if super::shell::is_mobile(ui.ctx()) { 136.0 } else { app.bar_height() + 30.0 };
        ui.add_space(pad);
    });
    // Rubber-band overscroll: elastic stretch visual when dragging past the bottom/right edge.
    // iOS HIG coefficient ~0.4, spring-back ease-out 300 ms.
    rubber_band(ui, &out, now);
    selection_bar(app, ui.ctx(), &page, out.inner_rect);
    // Infinite scroll on home: fetch the next shelves when nearing the bottom.
    if page == Page::Home {
        let remaining = out.content_size.y - (out.state.clamped_offset().y + out.inner_rect.height());
        if let Some(h) = &mut app.home {
            // A failed fetch reports nothing (it's a quiet request): allow a retry later.
            if h.loading_more.is_some_and(|t| now - t > 20.0) {
                h.loading_more = None;
            }
            if remaining < 700.0 && h.loading_more.is_none()
                && let Some(token) = h.continuation.clone()
            {
                h.loading_more = Some(now);
                app.backend.request(crate::backend::Req::HomeMore(token));
            }
        }
    }
}

/// What every song row needs from the app, gathered once per frame.
pub(super) struct Rows {
    current: Option<String>,
    playing: bool,
    accent: Color32,
    now: f64,
}

impl Rows {
    pub(super) fn new(app: &App, now: f64) -> Self {
        Self {
            current: app.current_id().map(str::to_owned),
            playing: app.audio.status.playing.load(Ordering::Relaxed),
            accent: app.accent_color(),
            now,
        }
    }

    pub(super) fn opts(&self, liked: &HashSet<String>, t: &Track, number: Option<usize>, show_album: bool) -> RowOpts {
        RowOpts {
            number,
            show_album,
            current: self.current.as_deref() == Some(t.id.as_str()),
            playing: self.playing,
            accent: self.accent,
            time: self.now,
            liked: liked.contains(&t.id),
            added_by: None,
            pick: false,
            selected: None,
            remove: None,
        }
    }
}

/// A page's data hasn't arrived: shimmering placeholders while it loads, a retry if the
/// request failed.
fn placeholder(app: &mut App, ui: &mut Ui, now: f64, rows: usize, card: f32) {
    if app.load_failed {
        ui.add_space(40.0);
        ui.label(RichText::new("Couldn't load this page").color(theme::text_dim()));
        ui.add_space(12.0);
        if pill(ui, "Try again", None, false).clicked() {
            app.refresh();
        }
    } else {
        widgets::skeleton(ui, now, rows, card);
    }
}

/// A Nuvia empty-state card with an optional recovery pill button.
fn empty_state(ui: &mut Ui, title: &str, desc: &str, action: Option<(&str, Option<char>)>) -> bool {
    let w = ui.available_width().min(500.0);
    let inner_w = (w - 36.0).max(160.0);
    let title_g = widgets::galley(ui, title, theme::bold(17.0), theme::text(), inner_w);
    let desc_g = widgets::galley_wrapped(ui, desc, theme::regular(13.5), theme::text_dim(), inner_w, 3);
    let mut act = false;
    let h = 36.0 + title_g.size().y + 6.0 + desc_g.size().y + if action.is_some() { 50.0 } else { 0.0 };
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    theme::nuvia::paint_card(ui.painter(), rect, theme::nuvia::RADIUS_CARD, theme::surface_fill(), theme::nuvia::INK, theme::nuvia::BORDER_CARD, theme::nuvia::SHADOW_CARD, theme::nuvia::INK);
    let x = rect.left() + 18.0;
    let y = rect.top() + 18.0;
    ui.painter().galley(pos2(x, y), title_g.clone(), theme::text());
    ui.painter().galley(pos2(x, y + title_g.size().y + 6.0), desc_g.clone(), theme::text_dim());
    if let Some((label, glyph)) = action {
        let btn_rect = Rect::from_min_max(pos2(x, y + title_g.size().y + 6.0 + desc_g.size().y + 12.0), pos2(rect.right() - 18.0, rect.bottom() - 14.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(btn_rect));
        act = pill(&mut child, label, glyph, false).clicked();
    }
    act
}

/// What a collection header's round buttons draw: a font glyph, or the three dots.
enum CircleGlyph {
    Char(char),
    More,
}

/// A round action button on a collection header (shuffle, search, more).
fn circle_action(ui: &mut Ui, glyph: CircleGlyph, name: &str, active: bool) -> egui::Response {
    // Same 38 px height as the Play pill beside it, so the row shares one centre line.
    let enabled = ui.is_enabled();
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(38.0), if enabled { Sense::click() } else { Sense::hover() });
    let resp = named(resp, name).on_hover_text(name);
    let resp = if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp.on_hover_cursor(egui::CursorIcon::NotAllowed)
    };
    let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&resp));
    let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), enabled && (resp.hovered() || open), 0.15);
    let pressed = enabled && resp.is_pointer_button_down_on();
    let bg = if active {
        theme::nuvia::DREAM_LILAC
    } else if h > 0.05 {
        theme::lerp_color(theme::surface_fill(), theme::nuvia::DREAM_LILAC, 0.25 * h)
    } else {
        theme::surface_fill()
    };
    let fade = if enabled { 1.0 } else { 0.42 };
    let off = if pressed { vec2(0.5, 0.5) } else { vec2(1.8, 1.8) };
    let p_off = if pressed { vec2(0.8, 0.8) } else { Vec2::ZERO };
    theme::nuvia::paint_circle(ui.painter(), rect.center() + p_off, 18.0, theme::with_alpha(bg, fade), theme::with_alpha(theme::nuvia::INK, fade), 1.5, off, theme::with_alpha(theme::nuvia::INK, fade));
    if resp.has_focus() {
        theme::focus_ring(ui.painter(), rect, 19.0);
    }
    let color = theme::with_alpha(if active { theme::nuvia::INK } else { theme::text() }, fade);
    match glyph {
        CircleGlyph::Char(g) => widgets::icon_at(ui, rect.center() + p_off, g, 16.0, color),
        CircleGlyph::More => {
            for i in -1..=1 {
                ui.painter().circle_filled(rect.center() + p_off + vec2(i as f32 * 5.2, 0.0), 1.8, color);
            }
        }
    }
    resp
}

/// A page's main Play button. Shows Pause while this page's album / playlist / artist
/// is playing, and toggles instead of restarting when it's already loaded.
fn play_pill(ui: &mut Ui, acts: &mut Vec<Action>, target: &Target, tracks: &[Track]) {
    let active = widgets::active_state(ui, target);
    let (label, glyph) = if active == Some(true) { ("Pause", icon::PAUSE) } else { ("Play", icon::PLAY) };
    let can_play = active.is_some() || !tracks.is_empty();
    if ui.add_enabled_ui(can_play, |ui| pill(ui, label, Some(glyph), true)).inner.clicked() {
        if active.is_some() {
            acts.push(Action::TogglePlay);
        } else if !tracks.is_empty() {
            acts.push(Action::Play(tracks.to_vec(), 0));
        }
    }
}

fn card_row(ui: &mut Ui, id: &str, title: &str, cards: &[Card], acts: &mut Vec<Action>) {
    if cards.is_empty() {
        return;
    }
    let (l, r) = shelf_header(ui, title, None, None, true);
    let nudge = r as i32 - l as i32;
    let tile = feed_tile(ui, true);
    h_scroll(ui, id, nudge, cards.len(), tile, 20.0, |ui| {
        ui.spacing_mut().item_spacing.x = 20.0;
        for c in cards {
            card(ui, c, tile, false, acts);
        }
    });
}

/// Songs laid out in columns of `rows`, scrolling sideways (Quick picks). Clicking a
/// song starts its radio. Returns whether the arrows reached the end.
#[allow(clippy::too_many_arguments)]
fn song_grid(ui: &mut Ui, rows_ctx: &Rows, liked: &HashSet<String>, acts: &mut Vec<Action>, id: &str, title: &str, strap: Option<&str>, tracks: &[Track], rows: usize) -> bool {
    let (l, r) = shelf_header(ui, title, strap, None, true);
    let nudge = r as i32 - l as i32;
    let col_w = feed_tile(ui, false);
    let mut picked = None;
    let (_, reached_end) = h_scroll(ui, id, nudge, tracks.len().div_ceil(rows.max(1)), col_w, 20.0, |ui| {
        ui.spacing_mut().item_spacing.x = 20.0;
        for (c, col) in tracks.chunks(rows.max(1)).enumerate() {
            ui.allocate_ui(vec2(col_w, rows as f32 * 60.0), |ui| {
                ui.set_width(col_w);
                ui.vertical(|ui| {
                    for (i, t) in col.iter().enumerate() {
                        let o = rows_ctx.opts(liked, t, None, false);
                        if track_row(ui, t, &o, acts).clicked() {
                            picked = Some(c * rows + i);
                        }
                    }
                });
            });
        }
    });
    if let Some(i) = picked {
        acts.push(Action::Radio(tracks[i].clone()));
    }
    reached_end
}

/// Where a song list lives: the page its selection belongs to, and whether it's your own
/// playlist (so songs can be taken out of it).
struct ListCtx<'a> {
    sel: &'a mut Selection,
    page: &'a Page,
    own: bool,
}

/// A long song list; only the rows on screen are built. Clicking one plays `tracks` from it,
/// or picks it while selecting: Ctrl-click picks one song, Shift-click a run of them.
#[allow(clippy::too_many_arguments)]
fn list(ui: &mut Ui, rows: &Rows, liked: &HashSet<String>, tracks: &[Track], show_album: bool, number: impl Fn(usize, &Track) -> Option<usize>, cx: ListCtx, acts: &mut Vec<Action>) {
    let ListCtx { sel, page, own } = cx;
    let selecting = sel.on(page);
    let mods = ui.input(|i| i.modifiers);
    widgets::visible_rows(ui, tracks.len(), |ui, i| {
        let t = &tracks[i];
        let o = RowOpts {
            selected: selecting.then(|| sel.rows.contains(&i)),
            remove: own.then_some(i),
            ..rows.opts(liked, t, number(i, t), show_album)
        };
        if track_row(ui, t, &o, acts).clicked() {
            if selecting || mods.command || mods.shift {
                sel.pick(page, i, mods.shift);
            } else {
                acts.push(Action::Play(tracks.to_vec(), i));
            }
        }
    });
}

/// A list page's "Select" button: turns select mode on and off.
fn select_pill(ui: &mut Ui, sel: &mut Selection, page: &Page) {
    let on = sel.on(page);
    if pill(ui, if on { "Done" } else { "Select" }, Some(icon::LIST_CHECKS), false).clicked() {
        if on { sel.clear() } else { sel.start(page) }
    }
}

/// The songs a page lists, and whether they're your own playlist's.
fn selectable<'a>(app: &'a App, page: &Page) -> Option<(&'a [Track], bool)> {
    match page {
        Page::Album(id) | Page::Playlist(id) => {
            app.opened(id).map(|o| &o.c).map(|c| (c.tracks.as_slice(), app.logged_in && c.owned && !c.is_album))
        }
        Page::Library(LibTab::Songs) => app.opened(super::LIKED_MUSIC).map(|o| (o.c.tracks.as_slice(), false)),
        Page::Library(LibTab::History) => app.history.as_deref().map(|h| (h, false)),
        Page::Library(LibTab::Uploads) => app.uploads.as_deref().map(|u| (u, false)),
        _ => None,
    }
}

/// While selecting: a bar floating over the bottom of the page with what to do with the picks.
fn selection_bar(app: &mut App, ctx: &egui::Context, page: &Page, area: Rect) {
    if !app.selection.on(page) {
        return;
    }
    let Some((tracks, own)) = selectable(app, page) else { return };
    let n = tracks.len();
    let picked: Vec<Track> = app.selection.rows.iter().filter_map(|&i| tracks.get(i).cloned()).collect();
    let all = !picked.is_empty() && picked.len() == n;
    let all_liked = !picked.is_empty() && picked.iter().all(|t| app.liked.contains(&t.id));
    // Labelled buttons when there's room, icons with tooltips when the window is narrow.
    let wide = area.width() > 820.0;
    let button = |ui: &mut Ui, label: &str, glyph: char, primary: bool| {
        if wide { pill(ui, label, Some(glyph), primary) } else { widgets::icon_button(ui, glyph, 18.0, label, false) }
    };
    let mut acts = Vec::new();
    let mut toggle_all = false;
    let mut done = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    let is_mob = super::shell::is_mobile(ctx);
    let has_player = app.current().is_some() || app.shown().is_some();
    let bottom_offset = if is_mob {
        if has_player { 134.0 } else { 76.0 }
    } else if has_player {
        app.bar_height() + 14.0
    } else {
        18.0
    };
    egui::Area::new(egui::Id::unique("selection-bar"))
        .order(egui::Order::Foreground)
        .pivot(Align2::CENTER_BOTTOM)
        .fixed_pos(pos2(area.center().x, area.bottom() - bottom_offset))
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(theme::surface_fill())
                .stroke(egui::Stroke::new(theme::nuvia::BORDER_PANEL, theme::nuvia::INK))
                .corner_radius(theme::nuvia::RADIUS_MODAL)
                .inner_margin(egui::Margin { left: 20, right: 10, top: 8, bottom: 8 })
                .shadow(egui::epaint::Shadow { offset: [4, 4], blur: 0, spread: 0, color: theme::nuvia::INK })
                .show(ui, |ui| {
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let count = if picked.is_empty() { "Select songs".to_owned() } else { format!("{} selected", picked.len()) };
                        ui.label(RichText::new(count).font(theme::semibold(14.0)).color(theme::text()));
                        ui.add_space(10.0);
                        if !picked.is_empty() {
                            if button(ui, "Add to playlist", icon::LIST_PLUS, true).clicked() {
                                acts.push(Action::AddToPlaylist(picked.clone()));
                            }
                            if own && button(ui, "Remove from playlist", icon::LIST_MINUS, false).clicked() {
                                acts.push(Action::RemoveFromPlaylist(app.selection.rows.iter().copied().collect()));
                            }
                            if button(ui, if all_liked { "Remove like" } else { "Like" }, icon::HEART, false).clicked() {
                                acts.push(Action::LikeMany(picked.clone(), !all_liked));
                            }
                            if button(ui, "Add to queue", icon::LIST_MUSIC, false).clicked() {
                                acts.extend(picked.iter().cloned().map(Action::Enqueue));
                            }
                        }
                        toggle_all = button(ui, if all { "Select none" } else { "Select all" }, icon::LIST_CHECKS, false).clicked();
                        done |= widgets::icon_button(ui, icon::X, 18.0, "Done selecting", false).clicked();
                    });
                });
        });
    if toggle_all {
        let page = page.clone();
        app.selection.start(&page);
        if !all {
            app.selection.rows = (0..n).collect();
        }
    }
    if done || !acts.is_empty() {
        app.selection.clear();
    }
    app.actions.extend(acts);
}

// ------------------------------------------------------------------ home

fn home(app: &mut App, ui: &mut Ui, now: f64) {
    page_title(ui, "Home");
    // A refresh keeps showing the current feed; the skeleton is only for an empty one.
    if app.home.as_ref().is_none_or(|h| app.home_loading && h.shelves.is_empty()) {
        placeholder(app, ui, now, 3, CARD);
        return;
    }
    let rows = Rows::new(app, now);
    let Some(h) = &app.home else { return };
    let empty_home = h.shelves.is_empty();
    let mut do_refresh = false;
    let mut more_picks = None;
    for (i, s) in h.shelves.iter().enumerate() {
        let id = format!("home-{i}-{}", s.title);
        match &s.kind {
            ShelfKind::Cards(cards) => {
                let (strap, thumb) = if s.title == "Listen again" { (None, None) } else { (s.strapline.as_deref(), s.strap_thumb.as_deref()) };
                let (l, r) = shelf_header(ui, &s.title, strap, thumb, true);
                let nudge = r as i32 - l as i32;
                let tile = feed_tile(ui, true);
                let acts = &mut app.actions;
                let liked = &app.liked;
                h_scroll(ui, &id, nudge, cards.len(), tile, 20.0, |ui| {
                    ui.spacing_mut().item_spacing.x = 20.0;
                    for c in cards {
                        let is_liked = matches!(&c.target, Target::Song(t) if liked.contains(&t.id));
                        card(ui, c, tile, is_liked, acts);
                    }
                });
            }
            ShelfKind::Songs { tracks, rows: n } => {
                let reached_end = song_grid(ui, &rows, &app.liked, &mut app.actions, &id, &s.title, s.strapline.as_deref(), tracks, *n);
                if s.title == "Quick picks" && reached_end && !h.picks_loading && !h.picks_expanded {
                    more_picks = tracks.last().map(|t| t.id.clone());
                }
            }
        }
    }
    let loading_more = h.loading_more.is_some();
    if let Some(seed) = more_picks
        && let Some(h) = &mut app.home
    {
        h.picks_loading = true;
        app.backend.request(crate::backend::Req::MoreQuickPicks(seed));
    }
    if empty_home {
        ui.add_space(24.0);
        if empty_state(ui, "Nothing here yet", "Check your connection or refresh to load recommendations.", Some(("Refresh", None))) {
            do_refresh = true;
        }
    }
    if do_refresh {
        app.refresh();
    }
    if loading_more {
        widgets::skeleton(ui, now, 1, CARD);
    }
}

// ------------------------------------------------------------------ new

fn new(app: &mut App, ui: &mut Ui, now: f64) {
    page_title(ui, "New");
    if app.explore.is_none() {
        placeholder(app, ui, now, 2, CARD);
        return;
    }
    let rows = Rows::new(app, now);
    let mut do_refresh = false;
    {
        let Some(e) = &app.explore else { return };
        if e.new_albums.is_empty() && e.top.is_empty() && e.charts.is_empty() {
            ui.add_space(24.0);
            do_refresh = empty_state(ui, "Nothing new right now", "Refresh to check for new releases and charts.", Some(("Refresh", None)));
        } else {
            card_row(ui, "ex-new", if app.logged_in { "New releases for you" } else { "Popular new releases" }, &e.new_albums, &mut app.actions);
            if !e.top.is_empty() {
                song_grid(ui, &rows, &app.liked, &mut app.actions, "ex-top", "Top songs", None, &e.top, 4);
            }
            card_row(ui, "ex-charts", "Charts", &e.charts, &mut app.actions);
        }
    }
    if do_refresh {
        app.refresh();
    }
}

pub(super) fn page_title(ui: &mut Ui, title: &str) {
    let is_mob = super::shell::is_mobile(ui.ctx());
    ui.add_space(if is_mob { 10.0 } else { 6.0 });
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), if is_mob { 34.0 } else { 42.0 }), Sense::hover());
    let font_sz = if is_mob { 26.0 } else { 34.0 };
    ui.painter().text(pos2(rect.left(), rect.center().y), Align2::LEFT_CENTER, title, theme::bold(font_sz), theme::text());
}

// ------------------------------------------------------------------ search

fn search(app: &mut App, ui: &mut Ui, q: &str, now: f64) {
    let pick = super::transfer::pick_banner(app, ui);
    page_title(ui, "Search");
    ui.add_space(10.0);
    // Coming from a suggestion, the sidebar or a link, the field says what's shown.
    // Only when the route changed: clearing the box leaves the route alone until Enter.
    if app.search_synced != q {
        app.search_synced = q.to_owned();
        app.search_text = q.trim().to_owned();
    }
    super::shell::search_field(app, ui, ui.available_width().min(560.0));
    if q.trim().is_empty() {
        ui.add_space(26.0);
        recent_searches(ui, app);
        return;
    }
    if app.search.as_ref().is_none_or(|r| r.query != q) {
        ui.add_space(14.0);
        placeholder(app, ui, now, 2, CARD);
        return;
    }
    let rows = Rows::new(app, now);
    let Some(r) = &app.search else { return };
    let acts = &mut app.actions;
    let liked = &app.liked;
    if r.tracks.is_empty() && r.artists.is_empty() && r.albums.is_empty() && r.playlists.is_empty() {
        ui.add_space(20.0);
        let w = ui.available_width().min(520.0);
        let (rect, _) = ui.allocate_exact_size(vec2(w, 100.0), Sense::hover());
        let bg = if theme::is_dark() { theme::nuvia::SURFACE_DARK } else { theme::nuvia::SURFACE };
        theme::nuvia::paint_card(ui.painter(), rect, 18.0, bg, theme::nuvia::INK, 1.8, vec2(3.0, 3.0), theme::nuvia::INK);
        let text_w = rect.width() - 36.0;
        let heading = format!("No results for \"{}\"", q.trim());
        widgets::text_at(ui, pos2(rect.left() + 18.0, rect.top() + 20.0), &heading, theme::bold(18.0), theme::text(), text_w);
        widgets::text_at(ui, pos2(rect.left() + 18.0, rect.top() + 52.0), "Check the spelling or try searching for another artist, song, album, or playlist.", theme::regular(13.5), theme::text_dim(), text_w);
        return;
    }
    ui.add_space(14.0);
    // Top result: the first artist when the query names one, otherwise the first song.
    let show_top = |ui: &mut Ui, acts: &mut Vec<Action>| {
        if let Some(top) = r.artists.first().filter(|a| a.title.eq_ignore_ascii_case(q.trim())) {
            top_result(ui, top, false, acts);
        } else if let Some(t) = r.tracks.first() {
            let c = Card {
                title: t.title.clone(),
                subtitle: format!("Song • {}", t.artist_line()),
                thumbs: t.thumbs.clone(),
                target: Target::Song(t.clone()),
                round: false,
                links: t.artists.clone(),
            };
            top_result(ui, &c, pick, acts);
        }
    };
    let show_songs = |ui: &mut Ui, acts: &mut Vec<Action>| {
        ui.vertical(|ui| {
            ui.label(RichText::new("Songs").font(theme::bold(24.0)));
            ui.add_space(8.0);
            for (i, t) in r.tracks.iter().take(4).enumerate() {
                let o = RowOpts { pick, ..rows.opts(liked, t, None, false) };
                if track_row(ui, t, &o, acts).clicked() {
                    acts.push(if pick { Action::TransferPick(t.clone()) } else { Action::Play(r.tracks.clone(), i) });
                }
            }
        });
    };
    if super::shell::is_mobile(ui.ctx()) || ui.available_width() < 800.0 {
        show_top(ui, acts);
        ui.add_space(16.0);
        show_songs(ui, acts);
    } else {
        ui.horizontal_top(|ui| {
            show_top(ui, acts);
            ui.add_space(24.0);
            show_songs(ui, acts);
        });
    }
    card_row(ui, "s-artists", "Artists", &r.artists, acts);
    card_row(ui, "s-albums", "Albums", &r.albums, acts);
    if r.tracks.len() > 4 {
        ui.add_space(26.0);
        ui.label(RichText::new("More songs").font(theme::bold(24.0)));
        ui.add_space(10.0);
        for (i, t) in r.tracks.iter().enumerate().skip(4) {
            let o = RowOpts { pick, ..rows.opts(liked, t, None, true) };
            if track_row(ui, t, &o, acts).clicked() {
                acts.push(if pick { Action::TransferPick(t.clone()) } else { Action::Play(r.tracks.clone(), i) });
            }
        }
    }
    card_row(ui, "s-pl", "Playlists", &r.playlists, acts);
}

/// Apple's search landing: what was opened from the last few searches, with its artwork.
fn recent_searches(ui: &mut Ui, app: &mut App) {
    if app.recent_searches.is_empty() {
        ui.label(RichText::new("Search for artists, songs, albums and playlists.").font(theme::regular(15.0)).color(theme::text_dim()));
        return;
    }
    ui.label(RichText::new("Recently Searched").font(theme::bold(22.0)).color(theme::text()));
    ui.add_space(12.0);
    let w = ui.available_width().min(620.0);
    // The rows are cloned so a removal can be applied after the list is drawn.
    let recents = app.recent_searches.clone();
    let mut remove = None;
    for (i, r) in recents.iter().enumerate() {
        let (rect, resp) = ui.allocate_exact_size(vec2(w, 64.0), Sense::click());
        let resp = named(resp, &r.title).on_hover_cursor(egui::CursorIcon::PointingHand);
        let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.contains_pointer(), 0.12);
        let bg = if theme::is_dark() { theme::nuvia::SURFACE_DARK } else { theme::nuvia::SURFACE };
        let shadow = if h > 0.05 { vec2(2.8, 2.8) } else { vec2(1.8, 1.8) };
        theme::nuvia::paint_card(ui.painter(), rect, 14.0, bg, theme::nuvia::INK, 1.5, shadow, theme::nuvia::INK);
        let art = Rect::from_min_size(rect.left_top() + vec2(8.0, 8.0), Vec2::splat(48.0));
        let radius = if r.round { 24.0 } else { 8.0 };
        match r.thumb.as_deref().filter(|u| !u.is_empty()) {
            Some(url) => {
                let thumbs = [crate::model::Thumb { url: url.to_owned(), width: 300, height: 300 }];
                paint_cover(ui, art, &thumbs, radius, 1.0);
                if !r.round {
                    ui.painter().rect_stroke(art, radius, egui::Stroke::new(1.2, theme::nuvia::INK), egui::StrokeKind::Inside);
                }
            }
            None => {
                ui.painter().rect_filled(art, radius, theme::glass(0.1));
            }
        }
        let x = art.right() + 14.0;
        widgets::text_at(ui, pos2(x, rect.center().y - 17.0), &r.title, theme::semibold(15.0), theme::text(), rect.right() - x - 12.0);
        widgets::text_at(ui, pos2(x, rect.center().y + 4.0), &r.subtitle, theme::regular(13.0), theme::text_dim(), rect.right() - x - 12.0);
        egui::Popup::context_menu(&resp).show(|ui| {
            ui.set_min_width(200.0);
            if ui.button("Remove from Recently Searched").clicked() {
                remove = Some(i);
                ui.close();
            }
        });
        if resp.clicked() {
            app.actions.push(match &r.target {
                Some(t) => Action::Open(t.clone()),
                // An entry from an earlier version kept only the search.
                None => Action::Go(Page::Search(r.query.clone())),
            });
        }
        ui.add_space(6.0);
    }
    if let Some(i) = remove {
        app.recent_searches.remove(i);
    }
}

/// `pick`: choosing a transfer match, so clicking a song picks it.
fn top_result(ui: &mut Ui, c: &Card, pick: bool, acts: &mut Vec<Action>) {
    ui.vertical(|ui| {
        ui.label(RichText::new("Top result").font(theme::bold(24.0)));
        ui.add_space(8.0);
        let card_w = if super::shell::is_mobile(ui.ctx()) || ui.available_width() < 520.0 {
            ui.available_width()
        } else {
            ui.available_width().min(420.0)
        };
        let (rect, resp) = ui.allocate_exact_size(vec2(card_w, 236.0), Sense::click());
        let resp = named(resp, &c.title).on_hover_cursor(egui::CursorIcon::PointingHand);
        let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.contains_pointer(), 0.2);
        let bg = if theme::is_dark() { theme::nuvia::SURFACE_DARK } else { theme::nuvia::SURFACE };
        let shadow = if h > 0.05 { vec2(4.5, 4.5) } else { theme::nuvia::SHADOW_CARD };
        theme::nuvia::paint_card(ui.painter(), rect, theme::nuvia::RADIUS_CARD, bg, theme::nuvia::INK, theme::nuvia::BORDER_CARD, shadow, theme::nuvia::INK);
        if resp.has_focus() {
            theme::focus_ring(ui.painter(), rect, theme::nuvia::RADIUS_CARD);
        }
        let img = Rect::from_min_size(rect.min + vec2(20.0, 20.0), Vec2::splat(110.0));
        paint_cover(ui, img, &c.thumbs, if c.round { 55.0 } else { theme::nuvia::RADIUS_THUMB }, 1.0);
        if !c.round {
            ui.painter().rect_stroke(img, theme::nuvia::RADIUS_THUMB, egui::Stroke::new(1.4, theme::nuvia::INK), egui::StrokeKind::Inside);
        }
        let x = rect.left() + 20.0;
        let text_w = if super::shell::is_mobile(ui.ctx()) { rect.width() - 84.0 } else { rect.width() - 40.0 };
        widgets::text_at(ui, pos2(x, img.bottom() + 16.0), &c.title, theme::bold(26.0), theme::text(), text_w);
        widgets::linked_text(ui, pos2(x, img.bottom() + 52.0), &c.subtitle, &c.links, theme::regular(14.0), theme::text_dim(), text_w, acts);
        // Floating play button with Nuvia Lime Bloom circle
        let pc = rect.right_bottom() + vec2(-44.0, -44.0 + 6.0 * (1.0 - h));
        let pr = Rect::from_center_size(pc, Vec2::splat(52.0));
        let active = widgets::active_state(ui, &c.target);
        let playing = active == Some(true);
        let label = format!("{} {}", if playing { "Pause" } else { "Play" }, c.title);
        let p = named(ui.interact(pr, resp.id.with("play"), Sense::click()), &label).on_hover_cursor(egui::CursorIcon::PointingHand);
        theme::nuvia::paint_circle(ui.painter(), pc, 24.0, theme::nuvia::LIME_BLOOM, theme::nuvia::INK, 1.8, vec2(2.5, 2.5), theme::nuvia::INK);
        if p.has_focus() {
            theme::focus_ring(ui.painter(), Rect::from_center_size(pc, Vec2::splat(48.0)), 24.0);
        }
        let nudge = if playing { 0.0 } else { 1.5 };
        widgets::play_pause_glyph(ui, pc + vec2(nudge, 0.0), 10.0, theme::nuvia::INK, playing);
        if p.clicked() {
            acts.push(match &c.target {
                _ if active.is_some() => Action::TogglePlay,
                Target::Song(t) => Action::Radio(t.clone()),
                t => Action::PlayCollection(t.clone(), false),
            });
        } else if resp.clicked() {
            acts.push(match &c.target {
                Target::Song(t) if pick => Action::TransferPick(t.clone()),
                t => Action::Open(t.clone()),
            });
        }
    });
}

// ------------------------------------------------------------------ album / playlist

fn collection(app: &mut App, ui: &mut Ui, id: &str, now: f64) {
    if app.opened(id).is_none() {
        placeholder(app, ui, now, 1, 232.0);
        return;
    }
    let rows = Rows::new(app, now);
    // The header's motion sleeve, asked for before the release is borrowed below.
    let (release, artist) = match app.opened(id) {
        Some(o) => (o.c.title.clone(), o.c.artists.first().map(|a| a.name.clone()).unwrap_or_else(|| o.c.byline())),
        None => (String::new(), String::new()),
    };
    app.apple_cover(&release, &artist, None);
    let px = (232.0 * ui.ctx().pixels_per_point()).round().max(256.0) as u32;
    let sprite = app.apple_sprite(ui.ctx(), &release, &artist, px);
    let Some(o) = app.lists.get(id) else { return };
    let (c, more) = (&o.c, app.receiving(id));
    let acts = &mut app.actions;
    let tracks = &c.tracks;
    let is_album = c.is_album;
    let filter_on = app.coll_search.as_ref().is_some_and(|(fid, _)| fid == id);
    let selecting = app.selection.on(&app.page);
    let mut toggle_search = false;
    let mut start_select = false;
    let mut stop_select = false;
    ui.add_space(if super::shell::is_mobile(ui.ctx()) { 18.0 } else { 6.0 });
    let target = if is_album { Target::Album(id.to_owned()) } else { Target::Playlist(id.to_owned()) };
    // Liked Music and Episodes for later are the account's own lists: they can't be
    // saved, removed, edited or deleted.
    let auto = matches!(id, "LM" | "SE");
    let saved = app.library.as_ref().is_some_and(|l| {
        let cards = if is_album { &l.albums } else { &l.playlists };
        cards.iter().any(|card| card.target == target)
    });
    // Saving only applies to someone else's playlist or an album.
    let save_id = if is_album { c.save_id.clone() } else { (!c.owned).then(|| id.to_owned()) };
    let owned = !is_album && c.owned;

    let render_actions = |ui: &mut Ui, acts: &mut Vec<Action>, toggle_search: &mut bool, start_select: &mut bool, stop_select: &mut bool| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = vec2(10.0, 0.0);
            play_pill(ui, acts, &target, tracks);
            if ui.add_enabled_ui(!tracks.is_empty(), |ui| circle_action(ui, CircleGlyph::Char(icon::SHUFFLE), "Shuffle", false)).inner.clicked() && !tracks.is_empty() {
                let mut t = tracks.clone();
                super::shuffle(&mut t);
                acts.push(Action::Play(t, 0));
            }
            if circle_action(ui, CircleGlyph::Char(icon::SEARCH), "Search in this list", filter_on).clicked() {
                *toggle_search = true;
            }
            let more = circle_action(ui, CircleGlyph::More, "More", false);
            egui::Popup::menu(&more).show(|ui| {
                ui.set_width(226.0);
                ui.add_space(3.0);
                if let Some(first) = tracks.first()
                    && widgets::menu_action(ui, Some(icon::RADIO), "Start radio")
                {
                    acts.push(Action::Radio(first.clone()));
                }
                if let Some(save_id) = save_id.clone()
                    && widgets::menu_action(ui, Some(icon::LIBRARY), if saved { "Remove from library" } else { "Save to library" })
                {
                    acts.push(Action::SaveCollection(save_id, !saved));
                }
                if app.logged_in && !auto && !tracks.is_empty() {
                    if widgets::menu_action(ui, Some(icon::LIST_CHECKS), if selecting { "Done selecting" } else { "Select" }) {
                        if selecting { *stop_select = true } else { *start_select = true }
                    }
                }
                if app.logged_in && !auto && (save_id.is_some() || owned) {
                    ui.separator();
                }
                if owned {
                    if widgets::menu_action(ui, Some(icon::MUSIC), "Edit playlist") {
                        acts.push(Action::EditPlaylist);
                    }
                    if widgets::menu_action(ui, Some(icon::USERS), "Collaborate") {
                        acts.push(Action::Collaborate);
                    }
                    if widgets::menu_action(ui, Some(icon::TRASH_2), "Delete playlist") {
                        acts.push(Action::DeletePlaylist);
                    }
                }
                if app.logged_in && !auto && !owned && save_id.is_none() {
                    ui.separator();
                }
                if widgets::menu_action(ui, Some(icon::LINK), "Share") {
                    acts.push(Action::Share(target.clone()));
                }
                ui.add_space(3.0);
            });
        });
    };

    if super::shell::is_mobile(ui.ctx()) {
        let cover_sz = ((ui.available_width() * 0.52).clamp(160.0, 200.0)).round();
        ui.vertical_centered(|ui| {
            let (img, _) = ui.allocate_exact_size(Vec2::splat(cover_sz), Sense::hover());
            widgets::soft_shadow(ui, img, 10.0, 36.0, 0.45);
            paint_cover(ui, img, &c.thumbs, theme::card_radius() + 2.0, 1.0);
            if let Some(s) = &sprite {
                widgets::paint_motion(ui, img, theme::card_radius() + 2.0, s);
            }
        });
        ui.add_space(14.0);
        ui.label(RichText::new(if is_album { "ALBUM" } else { "PLAYLIST" }).font(theme::semibold(11.5)).color(theme::text_dim()));
        let g = widgets::galley_wrapped(ui, &c.title, theme::bold(24.0), theme::text(), ui.available_width(), 3);
        ui.label(g);
        ui.add_space(2.0);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
        widgets::linked_text(ui, r.min, &c.byline(), &c.artists, theme::regular(14.0), theme::text_dim(), r.width(), acts);
        let total: u32 = tracks.iter().filter_map(|t| t.duration).sum();
        if total > 0 {
            ui.label(RichText::new(format!("{} songs • {} min", tracks.len(), total / 60)).font(theme::regular(13.0)).color(theme::text_faint()));
        }
        if let Some(d) = c.description.as_deref().filter(|d| !d.trim().is_empty()) {
            ui.add_space(4.0);
            let g = widgets::galley_wrapped(ui, d.trim(), theme::regular(13.0), theme::text_dim(), ui.available_width(), 2);
            ui.label(g);
        }
        ui.add_space(14.0);
        render_actions(ui, acts, &mut toggle_search, &mut start_select, &mut stop_select);
    } else {
        ui.horizontal_top(|ui| {
            let (img, _) = ui.allocate_exact_size(Vec2::splat(232.0), Sense::hover());
            widgets::soft_shadow(ui, img, 10.0, 40.0, 0.5);
            paint_cover(ui, img, &c.thumbs, theme::card_radius() + 2.0, 1.0);
            if let Some(s) = &sprite {
                widgets::paint_motion(ui, img, theme::card_radius() + 2.0, s);
            }
            ui.add_space(26.0);
            ui.vertical(|ui| {
                ui.set_max_width(ui.available_width().min(760.0));
                ui.add_space(24.0);
                ui.label(RichText::new(if is_album { "ALBUM" } else { "PLAYLIST" }).font(theme::semibold(12.0)).color(theme::text_dim()));
                ui.label(RichText::new(&c.title).font(theme::bold(40.0)).color(theme::text()));
                ui.add_space(2.0);
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
                widgets::linked_text(ui, r.min, &c.byline(), &c.artists, theme::regular(15.0), theme::text_dim(), r.width(), acts);
                let total: u32 = tracks.iter().filter_map(|t| t.duration).sum();
                if total > 0 {
                    ui.label(
                        RichText::new(format!("{} songs • {} min", tracks.len(), total / 60)).font(theme::regular(13.5)).color(theme::text_faint()),
                    );
                }
                if let Some(d) = c.description.as_deref().filter(|d| !d.trim().is_empty()) {
                    ui.add_space(6.0);
                    let g = widgets::galley_wrapped(ui, d.trim(), theme::regular(13.5), theme::text_dim(), ui.available_width(), 2);
                    ui.label(g);
                }
                ui.add_space(16.0);
                render_actions(ui, acts, &mut toggle_search, &mut start_select, &mut stop_select);
            });
        });
    }
    if toggle_search {
        let closing = app.coll_search.as_ref().is_some_and(|(fid, _)| fid == id);
        app.coll_search = (!closing).then(|| (id.to_owned(), String::new()));
    }
    if start_select {
        app.selection.start(&app.page);
    }
    if stop_select {
        app.selection.clear();
    }
    let mut dismiss_search = false;
    if let Some((fid, query)) = &mut app.coll_search
        && fid == id
    {
        ui.add_space(14.0);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().min(420.0), 40.0), Sense::hover());
        theme::nuvia::paint_pill(ui.painter(), rect, theme::surface_fill(), theme::nuvia::INK, 1.6, vec2(2.0, 2.0), theme::nuvia::INK);
        widgets::icon_at(ui, pos2(rect.left() + 20.0, rect.center().y), icon::SEARCH, 16.0, theme::text());
        let clearable = !query.is_empty();
        let inner = Rect::from_min_max(pos2(rect.left() + 40.0, rect.top() + 4.0), pos2(rect.right() - if clearable { 40.0 } else { 16.0 }, rect.bottom() - 4.0));
        let edit = ui.put(
            inner,
            egui::TextEdit::singleline(query)
                .hint_text(egui::RichText::new("Search in this list").color(theme::text_faint()))
                .font(theme::regular(14.0))
                .align(egui::Align2::LEFT_CENTER)
                .frame(egui::Frame::NONE)
                .desired_width(inner.width()),
        );
        if edit.has_focus() {
            theme::focus_ring(ui.painter(), rect, 20.0);
        }
        let mut clear_clicked = false;
        if clearable {
            let x = Rect::from_center_size(pos2(rect.right() - 20.0, rect.center().y), Vec2::splat(30.0));
            let resp = named(ui.interact(x, ui.scope_id().with("coll-clear"), Sense::click()), "Clear search").on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Clear filter");
            let x_col = if resp.hovered() { theme::text() } else { theme::text_dim() };
            widgets::icon_at(ui, x.center(), icon::X, 14.0, x_col);
            if resp.has_focus() {
                theme::focus_ring(ui.painter(), x, 15.0);
            }
            if resp.clicked() {
                query.clear();
                edit.request_focus();
                clear_clicked = true;
            }
        }
        if toggle_search {
            edit.request_focus();
        } else if !clear_clicked && !edit.has_focus() && query.is_empty() {
            // Left alone empty, the field goes away instead of sitting over the list.
            dismiss_search = true;
        }
        ui.add_space(18.0);
    } else {
        ui.add_space(26.0);
    }
    if dismiss_search {
        app.coll_search = None;
    }
    let needle = app.coll_search.as_ref().filter(|(fid, _)| fid == id).map(|(_, q)| q.trim().to_lowercase()).unwrap_or_default();
    let filtered: Vec<Track> = if needle.is_empty() {
        Vec::new()
    } else {
        c.tracks
            .iter()
            .filter(|t| {
                t.title.to_lowercase().contains(&needle)
                    || t.artist_line().to_lowercase().contains(&needle)
                    || t.album.as_ref().is_some_and(|a| a.name.to_lowercase().contains(&needle))
            })
            .cloned()
            .collect()
    };
    let shown: &[Track] = if needle.is_empty() { tracks } else { &filtered };
    let number = |i: usize, t: &Track| is_album.then(|| t.track_nr.map_or(i + 1, |n| n as usize));
    let own = app.logged_in && c.owned && !is_album;
    if shown.is_empty() && !more {
        if !needle.is_empty() {
            if empty_state(ui, "No matching songs", "No tracks match your filter in this list.", Some(("Clear filter", Some(icon::X)))) {
                if let Some((_, q)) = &mut app.coll_search {
                    q.clear();
                }
            }
        } else {
            empty_state(ui, "This list is empty", "Songs added to this collection will appear here.", None);
        }
    } else {
        list(ui, &rows, &app.liked, shown, !is_album, number, ListCtx { sel: &mut app.selection, page: &app.page, own }, acts);
    }
    if more {
        widgets::skeleton_rows(ui, now, 3);
    }
}

// ------------------------------------------------------------------ artist

/// Apple's wordmark for the artist, bottom-left at `base`, no wider than `max_w`.
/// False until the image is ready, so the caller can draw the name instead.
fn wordmark(ui: &Ui, base: egui::Pos2, logo: &crate::apple::LogoSrc, max_w: f32) -> bool {
    let aspect = logo.w.max(1) as f32 / logo.h.max(1) as f32;
    let mut size = vec2(72.0 * aspect, 72.0);
    if size.x > max_w {
        size = vec2(max_w, max_w / aspect);
    }
    let url = logo.at_height((size.y * 2.0) as u32);
    let ready = matches!(egui::Image::new(url.as_str()).load_for_size(ui.ctx(), size), Ok(egui::load::TexturePoll::Ready { .. }));
    if ready {
        let rect = Rect::from_min_size(pos2(base.x, base.y - 40.0 - size.y), size);
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        widgets::paint_remote(ui, &url, rect, 0.0, uv, Color32::WHITE);
    }
    ready
}

fn artist(app: &mut App, ui: &mut Ui, id: &str, now: f64) {
    if app.artist.as_ref().is_none_or(|a| a.id != id) {
        placeholder(app, ui, now, 2, CARD);
        return;
    }
    let rows = Rows::new(app, now);
    let accent = app.accent_color();
    // Apple's own page for this artist: their display name and the hero clip. Artists
    // Apple has no clip for (Charli xcx) keep the still banner.
    let apple = app.apple_artists.get(id).and_then(|o| o.clone());
    let name = apple.as_ref().map(|x| x.name.clone()).unwrap_or_else(|| app.artist.as_ref().map(|a| a.name.clone()).unwrap_or_default());
    // Apple's search misses once now and then. While the page is open, ask again after
    // the cooldown rather than waiting for the listener to come back to it.
    if apple.is_none() {
        let key = format!("artist:{id}");
        let cooling = app.apple_missed.get(&key).is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(120));
        if !cooling && app.apple_waiting.insert(key) {
            app.backend.request(crate::backend::Req::AppleArtist { id: id.to_owned(), name: name.clone() });
        }
    }
    // Apple's wordmark wins the hero; failing one, the listener's signature service;
    // failing that, the name in type. A lettered artist still has their signature
    // asked for, because it signs the About section below instead of the hero.
    let signature = app.signature_texture(ui.ctx(), &name);
    let Some(a) = &app.artist else { return };
    let acts = &mut app.actions;
    let top = &a.top;
    // Hero banner fading into the page.
    let w = ui.available_width();
    let hero_h = (w * 0.34).clamp(240.0, 380.0);
    let (hero, _) = ui.allocate_exact_size(vec2(w, hero_h), Sense::hover());
    if let Some(t) = a.banner.iter().max_by_key(|t| t.width) {
        let img_ratio = if t.height > 0 { t.width as f32 / t.height as f32 } else { 16.0 / 9.0 };
        // Cover-fit: crop the image's top band to the hero's aspect.
        let vis_h = (img_ratio / (w / hero_h)).min(1.0);
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, vis_h));
        ui.painter().rect_filled(hero, 14.0, theme::glass(0.07));
        widgets::paint_remote(ui, &t.url, hero, 14.0, uv, Color32::WHITE);
    } else {
        ui.painter().rect_filled(hero, 14.0, theme::with_alpha(accent, 0.25));
    }
    super::shell::vgradient(ui.painter(), Rect::from_min_max(pos2(hero.left(), hero.center().y - 40.0), hero.max), Color32::TRANSPARENT, theme::shade(0.85));
    let base = hero.left_bottom() + vec2(28.0, -30.0);
    // Apple letters some artists a wordmark image instead of setting their name in type.
    // Until it downloads (or when there's none) the typed name stands in.
    let drawn = apple.as_ref().and_then(|x| x.logo.as_ref()).is_some_and(|logo| wordmark(ui, base, logo, w * 0.62));
    if !drawn {
        match &signature {
            // The artist's own hand, credited above it the way a page signs itself off.
            Some(tex) => {
                let tex_size = tex.size_vec2();
                let aspect = tex_size.x / tex_size.y.max(1.0);
                let mut size = vec2(96.0 * aspect, 96.0);
                let max_w = (w * 0.42).min(340.0);
                if size.x > max_w {
                    size = vec2(max_w, max_w / aspect);
                }
                let rect = Rect::from_min_size(pos2(base.x, base.y - 40.0 - size.y), size);
                ui.painter().text(pos2(base.x, rect.top() - 8.0), Align2::LEFT_BOTTOM, format!("Signed by {name}"), theme::regular(12.0), Color32::from_white_alpha(199));
                let tex = egui::load::SizedTexture::from_handle(tex);
                egui::Image::from_texture(tex).uv(Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))).paint_at(ui, rect);
            }
            None => {
                let name_sz = if super::shell::is_mobile(ui.ctx()) { 32.0 } else { 58.0 };
                ui.painter().text(base - vec2(0.0, 44.0), Align2::LEFT_BOTTOM, &name, theme::bold(name_sz), Color32::WHITE);
            }
        }
    }
    if let Some(s) = a.subscribers {
        ui.painter().text(base - vec2(0.0, 18.0), Align2::LEFT_BOTTOM, format!("{} subscribers", compact(s)), theme::regular(14.0), theme::text_dim());
    }
    ui.add_space(18.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        play_pill(ui, acts, &Target::Artist(id.to_owned()), top);
        if ui.add_enabled_ui(!top.is_empty(), |ui| pill(ui, "Shuffle", Some(icon::SHUFFLE), false)).inner.clicked() && !top.is_empty() {
            let mut t = top.clone();
            super::shuffle(&mut t);
            acts.push(Action::Play(t, 0));
        }
        if let Some(first) = top.first()
            && pill(ui, "Radio", Some(icon::RADIO), false).clicked() {
                acts.push(Action::Radio(first.clone()));
            }
    });
    if !top.is_empty() {
        ui.add_space(26.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Top songs").font(theme::bold(24.0)).color(theme::text()));
            if let Some(pl) = &a.top_playlist {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if pill(ui, "Show all", None, false).clicked() {
                        acts.push(Action::Open(Target::Playlist(pl.clone())));
                    }
                });
            }
        });
        ui.add_space(12.0);
        for (i, t) in top.iter().enumerate().take(5) {
            let o = rows.opts(&app.liked, t, None, true);
            if track_row(ui, t, &o, acts).clicked() {
                acts.push(Action::Play(top.clone(), i));
            }
        }
    }
    card_row(ui, "a-albums", "Albums & singles", &a.albums, acts);
    card_row(ui, "a-pl", "Featured on", &a.playlists, acts);
    card_row(ui, "a-sim", "Fans might also like", &a.similar, acts);
    if let Some(d) = a.description.as_deref().filter(|d| !d.trim().is_empty()) {
        shelf_header(ui, "About", None, None, false);
        let full = ui.available_width().min(820.0);
        // A lettered artist's signature can't be the hero, so it signs the About
        // section beside the prose the way a page signs itself off.
        let beside = drawn.then_some(signature.as_ref()).flatten();
        if let Some(tex) = beside {
            if super::shell::is_mobile(ui.ctx()) {
                let g = widgets::galley_wrapped(ui, d.trim(), theme::regular(14.5), theme::text_dim(), full, 8);
                ui.label(g);
                ui.add_space(14.0);
                let tex_size = tex.size_vec2();
                let aspect = tex_size.x / tex_size.y.max(1.0);
                let mut size = vec2(140.0 * aspect, 140.0);
                if size.x > full {
                    size = vec2(full, full / aspect);
                }
                let (rect, _) = ui.allocate_exact_size(vec2(size.x, size.y + 22.0), Sense::hover());
                ui.painter().text(rect.left_top(), Align2::LEFT_TOP, format!("Signed by {name}"), theme::regular(12.0), Color32::from_white_alpha(199));
                let img = Rect::from_min_size(pos2(rect.left(), rect.top() + 22.0), size);
                let tex = egui::load::SizedTexture::from_handle(tex);
                egui::Image::from_texture(tex).uv(Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))).paint_at(ui, img);
            } else {
                ui.horizontal_top(|ui| {
                    let sig_w = (full * 0.28).clamp(120.0, 210.0);
                    let text_w = (full - sig_w - 32.0).max(220.0);
                    let g = widgets::galley_wrapped(ui, d.trim(), theme::regular(14.5), theme::text_dim(), text_w, 8);
                    ui.label(g);
                    ui.add_space(32.0);
                    let tex_size = tex.size_vec2();
                    let aspect = tex_size.x / tex_size.y.max(1.0);
                    let mut size = vec2(sig_w, sig_w / aspect);
                    if size.y > 140.0 {
                        size = vec2(140.0 * aspect, 140.0);
                    }
                    let (rect, _) = ui.allocate_exact_size(vec2(size.x, size.y + 22.0), Sense::hover());
                    ui.painter().text(rect.left_top(), Align2::LEFT_TOP, format!("Signed by {name}"), theme::regular(12.0), Color32::from_white_alpha(199));
                    let img = Rect::from_min_size(pos2(rect.left(), rect.top() + 22.0), size);
                    let tex = egui::load::SizedTexture::from_handle(tex);
                    egui::Image::from_texture(tex).uv(Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))).paint_at(ui, img);
                });
            }
        } else {
            let g = widgets::galley_wrapped(ui, d.trim(), theme::regular(14.5), theme::text_dim(), full, 8);
            ui.label(g);
        }
    }
}

// ------------------------------------------------------------------ library

fn library(app: &mut App, ui: &mut Ui, tab: LibTab, now: f64) {
    page_title(ui, "Library");
    if !app.logged_in {
        ui.add_space(10.0);
        ui.label(RichText::new("Sign in to see your playlists, liked songs and history.").color(theme::text_dim()));
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            let label = if app.spotify_signing_in { "Connecting to Spotify…" } else { "Sign in with Spotify" };
            if ui.add_enabled_ui(!app.spotify_signing_in, |ui| pill(ui, label, Some(icon::CIRCLE_USER), true)).inner.clicked() {
                app.start_sign_in(ui.ctx());
            }
            if app.spotify_signing_in && pill(ui, "Cancel", None, false).clicked() {
                app.cancel_spotify_sign_in();
            }
        });
        return;
    }
    ui.add_space(12.0);
    let chip_step_id = egui::Id::unique("lib-chips-step");
    let mut chip_area = egui::ScrollArea::horizontal().id_salt("lib-chips").scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
    if let Some(x) = ui.ctx().data_mut(|d| d.remove_temp::<f32>(chip_step_id)) {
        chip_area = chip_area.horizontal_scroll_offset(x);
    }
    let chip_out = chip_area.show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            for (t, label) in [(LibTab::Playlists, "Playlists"), (LibTab::Songs, "Liked songs"), (LibTab::Albums, "Albums"), (LibTab::History, "History"), (LibTab::Uploads, "Uploads")] {
                if chip(ui, label, tab == t).clicked() {
                    // Tabs swap in place (no history entry); the current one refreshes.
                    if tab == t {
                        app.refresh();
                    } else {
                        app.page = Page::Library(t);
                        app.page_loaded();
                    }
                }
            }
        });
    });
    let chip_cur = egui::scroll_area::State::load(ui.ctx(), chip_out.id).map_or(0.0, |s| s.clamped_offset().x);
    widgets::disambiguate_h_scroll(ui, egui::Id::unique("lib-chips-disambig"), chip_out.id, chip_cur);
    let max_chip_scroll = (chip_out.content_size.x - chip_out.inner_rect.width()).max(0.0);
    if max_chip_scroll > 2.0 {
        let cy = chip_out.inner_rect.center().y;
        for (can, x_pos, glyph, delta, tip) in [
            (chip_cur > 2.0, chip_out.inner_rect.left() + 12.0, icon::CHEVRON_LEFT, -120.0_f32, "Scroll tabs left"),
            (chip_cur < max_chip_scroll - 2.0, chip_out.inner_rect.right() - 12.0, icon::CHEVRON_RIGHT, 120.0_f32, "Scroll tabs right"),
        ] {
            if !can { continue; }
            let r = Rect::from_center_size(pos2(x_pos, cy), Vec2::splat(24.0));
            let resp = named(ui.interact(r, ui.scope_id().with(tip), Sense::click()), tip).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip);
            theme::nuvia::paint_circle(ui.painter(), r.center(), 11.0, theme::surface_fill(), theme::nuvia::INK, 1.4, vec2(1.2, 1.2), theme::nuvia::INK);
            widgets::icon_at(ui, r.center(), glyph, 12.0, theme::text());
            if resp.has_focus() {
                theme::focus_ring(ui.painter(), r, 12.0);
            }
            if resp.clicked() {
                ui.ctx().data_mut(|d| d.insert_temp(chip_step_id, (chip_cur + delta).clamp(0.0, max_chip_scroll)));
            }
        }
    }
    ui.add_space(12.0);
    let card_w = feed_tile(ui, true);
    let grid = move |ui: &mut Ui, cards: &[Card], acts: &mut Vec<Action>| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(14.0, 18.0);
            for c in cards {
                card(ui, c, card_w, false, acts);
            }
        });
    };
    let rows = Rows::new(app, now);
    let plain = |_: usize, _: &Track| None;
    match tab {
        LibTab::History => {
            if app.history.is_none() {
                placeholder(app, ui, now, 1, 48.0);
                return;
            }
            let Some(h) = &app.history else { return };
            if h.is_empty() {
                if empty_state(ui, "No listening history yet", "Songs you play will show up here so you can jump back in.", Some(("Browse Home", Some(icon::HOUSE)))) {
                    app.actions.push(Action::Go(Page::Home));
                }
            } else {
                list(ui, &rows, &app.liked, h, true, plain, ListCtx { sel: &mut app.selection, page: &app.page, own: false }, &mut app.actions);
            }
        }
        LibTab::Uploads => {
            let has_uploads = app.uploads.as_ref().is_some_and(|u| !u.is_empty());
            ui.horizontal(|ui| {
                if pill(ui, "Upload music", Some(icon::UPLOAD), true).clicked() {
                    app.pick_uploads(ui.ctx());
                }
                if ui.add_enabled_ui(has_uploads, |ui| pill(ui, "Shuffle", Some(icon::SHUFFLE), false)).inner.clicked() && has_uploads {
                    let mut t = app.uploads.clone().unwrap_or_default();
                    super::shuffle(&mut t);
                    app.actions.push(Action::Play(t, 0));
                }
            });
            ui.add_space(6.0);
            ui.label(RichText::new("Or drop audio files anywhere on the window. MP3, M4A, FLAC, OGG and WMA.").font(theme::regular(13.0)).color(theme::text_dim()));
            ui.add_space(12.0);
            if app.uploads.is_none() {
                placeholder(app, ui, now, 1, 48.0);
                return;
            }
            let Some(up) = &app.uploads else { return };
            if up.is_empty() {
                ui.add_space(12.0);
                empty_state(ui, "No uploads yet", "Upload audio files from this device or drag and drop them onto the window.", None);
            } else {
                list(ui, &rows, &app.liked, up, true, plain, ListCtx { sel: &mut app.selection, page: &app.page, own: false }, &mut app.actions);
            }
        }
        // Liked Music, kept like any playlist.
        LibTab::Songs => {
            if app.opened(super::LIKED_MUSIC).is_none() {
                placeholder(app, ui, now, 1, 48.0);
                return;
            }
            let more = app.receiving(super::LIKED_MUSIC);
            let Some(o) = app.lists.get(super::LIKED_MUSIC) else { return };
            let liked = &o.c.tracks;
            if liked.is_empty() && !more {
                if empty_state(ui, "No liked songs yet", "Tap the star on any song to save it to your liked list.", Some(("Browse Home", Some(icon::HOUSE)))) {
                    app.actions.push(Action::Go(Page::Home));
                }
                return;
            }
            ui.horizontal(|ui| {
                if pill(ui, "Play", Some(icon::PLAY), true).clicked() {
                    app.actions.push(Action::Play(liked.clone(), 0));
                }
                if pill(ui, "Shuffle", Some(icon::SHUFFLE), false).clicked() {
                    let mut t = liked.clone();
                    super::shuffle(&mut t);
                    app.actions.push(Action::Play(t, 0));
                }
                select_pill(ui, &mut app.selection, &app.page);
            });
            ui.add_space(10.0);
            list(ui, &rows, &app.liked, liked, true, plain, ListCtx { sel: &mut app.selection, page: &app.page, own: false }, &mut app.actions);
            if more {
                widgets::skeleton_rows(ui, now, 3);
            }
        }
        _ => {
            if app.library.is_none() {
                placeholder(app, ui, now, 2, CARD);
                return;
            }
            let Some(lib) = &app.library else { return };
            match tab {
                LibTab::Playlists => {
                    if pill(ui, "New playlist", None, false).clicked() {
                        app.actions.push(Action::NewPlaylist(Vec::new()));
                    }
                    ui.add_space(14.0);
                    if lib.playlists.is_empty() {
                        empty_state(ui, "No playlists yet", "Create your first playlist to organize songs your way.", None);
                    } else {
                        grid(ui, &lib.playlists, &mut app.actions);
                    }
                }
                LibTab::Albums => {
                    if lib.albums.is_empty() {
                        if empty_state(ui, "No saved albums yet", "Save albums from search or artist pages to find them here.", Some(("Explore New", Some(icon::COMPASS)))) {
                            app.actions.push(Action::Go(Page::New));
                        }
                    } else {
                        grid(ui, &lib.albums, &mut app.actions);
                    }
                }
                LibTab::Songs | LibTab::History | LibTab::Uploads => unreachable!(),
            }
        }
    }
}

// ------------------------------------------------------------------ downloads

fn downloads(app: &mut App, ui: &mut Ui, now: f64) {
    page_title(ui, "Downloads");
    let songs = crate::downloads::list();
    ui.add_space(4.0);
    let folder_str = format!("{} songs \u{2022} {}", songs.len(), crate::downloads::folder().display());
    let g = widgets::galley_wrapped(ui, &folder_str, theme::regular(13.0), theme::text_dim(), ui.available_width(), 2);
    ui.label(g);
    ui.add_space(12.0);
    if songs.is_empty() {
        ui.label(RichText::new("No downloads yet").font(theme::semibold(16.0)).color(theme::text()));
        ui.add_space(4.0);
        ui.label(
            RichText::new("Right-click a song and choose Download to keep it on this computer, playable offline.")
                .font(theme::regular(13.0))
                .color(theme::text_dim()),
        );
        ui.add_space(10.0);
        if pill(ui, "Open folder", Some(icon::FOLDER_OPEN), false).clicked() {
            crate::downloads::open_folder();
        }
        return;
    }
    ui.horizontal(|ui| {
        if pill(ui, "Play", Some(icon::PLAY), true).clicked() {
            app.actions.push(Action::Play(songs.clone(), 0));
        }
        if pill(ui, "Shuffle", Some(icon::SHUFFLE), false).clicked() {
            let mut t = songs.clone();
            super::shuffle(&mut t);
            app.actions.push(Action::Play(t, 0));
        }
        if pill(ui, "Open folder", Some(icon::FOLDER_OPEN), false).clicked() {
            crate::downloads::open_folder();
        }
    });
    ui.add_space(12.0);
    let rows = Rows::new(app, now);
    list(ui, &rows, &app.liked, &songs, true, |_, _| None, ListCtx { sel: &mut app.selection, page: &app.page, own: false }, &mut app.actions);
}

// ------------------------------------------------------------------ settings

fn settings(app: &mut App, ui: &mut Ui) {
    // One centred column; every section shares its width.
    let avail = ui.available_width();
    let w = avail.min(920.0);
    ui.horizontal(|ui| {
        ui.add_space(((avail - w) / 2.0).max(0.0));
        ui.vertical(|ui| {
            ui.set_width(w);
            settings_body(app, ui);
            ui.add_space(40.0);
        });
    });
}

fn settings_body(app: &mut App, ui: &mut Ui) {
    page_title(ui, "Settings");
    settings_account(app, ui);
    settings_updates(app, ui);
    settings_performance(app, ui);
    settings_playback(app, ui);
    settings_downloads(app, ui);
    settings_lyrics(app, ui);
    settings_artists(app, ui);
    settings_appearance(app, ui);
    settings_window(app, ui);
    settings_connections(app, ui);
    section_label(ui, "Network", None);
    settings_card(ui, |ui| network(app, ui));
    super::transfer::settings_section(app, ui);
    if !super::shell::is_mobile(ui.ctx()) {
        settings_shortcuts(ui);
    }
    ui.add_space(30.0);
    let footer_width = ui.available_width();
    ui.allocate_ui_with_layout(vec2(footer_width, 0.0), egui::Layout::top_down(egui::Align::Center), |ui| {
        if footer_width >= 340.0 {
            ui.allocate_ui_with_layout(
                vec2(footer_width, 20.0),
                egui::Layout::left_to_right(egui::Align::Center).with_main_align(egui::Align::Center),
                |ui| {
                    ui.label(egui::RichText::new(format!("notMusic v{} (build {})", crate::update::current_version(), crate::BUILD_NUMBER)).color(theme::text_dim()).size(12.0));
                    ui.add_space(12.0);
                    ui.hyperlink_to("GitHub", "https://github.com/fumakill4/notMusic");
                    ui.add_space(8.0);
                    ui.hyperlink_to("Developer", "https://github.com/fumakill4");
                },
            );
        } else {
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new(format!("notMusic v{} (build {})", crate::update::current_version(), crate::BUILD_NUMBER)).color(theme::text_dim()).size(12.0));
                ui.hyperlink_to("GitHub", "https://github.com/fumakill4/notMusic");
                ui.hyperlink_to("Developer", "https://github.com/fumakill4");
            });
        }
        ui.add_space(8.0);
        ui.add(
            egui::Label::new(
                egui::RichText::new("Created by C.Tambayong - notMusic is an independent, cross-platform music experience for macOS, iOS, and Windows.")
                    .color(theme::text_faint())
                    .size(11.0),
            )
            .wrap()
            .halign(egui::Align::Center),
        );
    });
}

/// Settings › Version & Updates. Update feeds stay dormant while the repo is private.
fn settings_updates(app: &mut App, ui: &mut Ui) {
    use crate::update::{State, Updater, RELEASES, current_version};
    section_label(ui, "Version & Updates", None);
    if app.updater.is_none() {
        let wake = ui.ctx().clone();
        app.updater = Some(Updater::new(app.backend.data_dir(), move || wake.request_repaint()));
    }
    let updater = app.updater.clone();
    let state = updater.as_ref().map(Updater::state).unwrap_or(State::Idle);
    let detail = match &state {
        State::Idle => "Update checks use the public notMusic release feed.".to_owned(),
        State::Checking => "Checking for updates…".to_owned(),
        State::UpToDate => "You’re using the latest version.".to_owned(),
        State::Unavailable => "The release feed could not be reached. Try again later.".to_owned(),
        State::Downloading { version, percent } => format!("Downloading version {version} · {percent}%"),
        State::Ready { version, .. } => format!("Version {version} is ready to install. Restart notMusic to finish."),
        State::Failed(error) => format!("Couldn’t check for updates: {error}"),
    };
    let mut check = false;
    settings_card(ui, |ui| {
        setting_row(ui, &format!("notMusic {}", current_version()), Some(&detail), |ui| {
            if matches!(&state, State::Checking | State::Downloading { .. }) {
                ui.spinner();
            } else if matches!(&state, State::Idle | State::Unavailable) {
                ui.horizontal(|ui| {
                    ui.hyperlink_to("GitHub", RELEASES);
                    if pill(ui, "Check now", None, false).clicked() {
                        check = true;
                    }
                });
            } else if pill(ui, "Check again", None, false).clicked() {
                check = true;
            }
        });
    });
    if check {
        if let Some(updater) = updater {
            updater.check();
        }
    }
}

/// Settings › Performance & Battery.
fn settings_performance(app: &mut App, ui: &mut Ui) {
    section_label(ui, "Performance & Battery", None);
    settings_card(ui, |ui| {
        let current_mode = app.perf_mode;
        setting_row_inner(ui, "Smart Performance Profile", Some(current_mode.desc()), true, |ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            for &mode in &super::PerfMode::ALL {
                let active = mode == app.perf_mode;
                let label = mode.short_label();
                if pill(ui, label, None, active).clicked() {
                    app.perf_mode = mode;
                }
            }
        });
        divider(ui);
        let eff = app.effective_perf_mode();
        setting_row(
            ui,
            "Target Frame Rate",
            Some(match (app.perf_mode, eff) {
                (super::PerfMode::Adaptive, super::PerfMode::Low) => "Adaptive mode is running in Power Saver tier (15 FPS max) under load.",
                (super::PerfMode::Adaptive, super::PerfMode::Medium) => "Adaptive mode is running in Balanced tier (~30 FPS).",
                (super::PerfMode::Adaptive, super::PerfMode::High) => "Adaptive mode is running in Performance tier (60 FPS).",
                (super::PerfMode::Low, _) => "Capped at 10-15 FPS while playing to minimize CPU and battery use.",
                (super::PerfMode::Medium, _) => "Targets ~30 FPS for smooth UI animations and transitions.",
                (super::PerfMode::High, _) => "Targets up to 60 FPS for full visual fluidity.",
                _ => "Managed automatically based on device frame stability.",
            }),
            |ui| {
                let badge = match (app.perf_mode, eff) {
                    (super::PerfMode::Adaptive, super::PerfMode::Low) => "15 FPS (Auto/Saver)",
                    (super::PerfMode::Adaptive, super::PerfMode::Medium) => "30 FPS (Auto/Bal)",
                    (super::PerfMode::Adaptive, super::PerfMode::High) => "60 FPS (Auto/Max)",
                    (super::PerfMode::Low, _) => "15 FPS",
                    (super::PerfMode::Medium, _) => "30 FPS",
                    (super::PerfMode::High, _) => "60 FPS",
                    _ => "Auto",
                };
                ui.label(RichText::new(badge).font(theme::semibold(13.0)).color(theme::text_dim()));
            },
        );
        divider(ui);
        setting_row(
            ui,
            "Background Power Saver",
            Some("Drops FPS to minimum and pauses animations, shaders, and motion video when minimized or switched to another app, while keeping audio lossless."),
            |ui| {
                toggle(ui, &mut app.bg_power_saver, "Background Power Saver");
            },
        );
        divider(ui);
        setting_row(
            ui,
            "Fluid Background Shader",
            Some("Domain-warped album art backdrop. Automatically paused in Power Saver mode to save GPU."),
            |ui| {
                toggle(ui, &mut app.anim_bg, "Fluid Background Shader");
            },
        );
        divider(ui);
        setting_row(
            ui,
            "Pulse With The Music",
            Some("Subtly animates the backdrop brightness with the audio beat during playback."),
            |ui| {
                toggle(ui, &mut app.reactive_bg, "Pulse With The Music");
            },
        );
        divider(ui);
        setting_row(
            ui,
            "Audio Engine Protection",
            Some("Audio runs on a dedicated high-priority thread so playback never degrades for UI frame rate."),
            |ui| {
                ui.label(RichText::new("Lossless Bit-Perfect").font(theme::semibold(13.0)).color(theme::success_ink()));
            },
        );
    });
}

/// Settings › Account: signing in and out.
fn settings_account(app: &mut App, ui: &mut Ui) {
    section_label(ui, "Account", None);
    let yt_busy = app.signing_in.load(Ordering::Relaxed);
    let sp_busy = app.spotify_signing_in;
    let ytm_signed_in = app.backend.api().account().is_some();
    let (mut sp_sign_in, mut sp_cancel, mut sp_sign_out) = (false, false, false);
    let (mut yt_sign_in, mut yt_sign_out) = (false, false);
    settings_card(ui, |ui| {
        if app.spotify_logged_in {
            let name = app.spotify_user.as_ref().and_then(|u| u.display_name.clone()).or_else(|| app.account_name.clone()).unwrap_or_else(|| "Spotify".to_owned());
            setting_row(ui, &name, Some("Signed in with Spotify. Home and Search combine Spotify and YouTube Music."), |ui| {
                sp_sign_out = pill(ui, "Sign out", Some(icon::LOG_OUT), false).clicked();
            });
        } else {
            let desc = if sp_busy {
                "Waiting for Spotify login in your browser. Complete sign-in there to connect."
            } else {
                "1-click browser sign-in to access your Spotify library, playlists, and search."
            };
            setting_row(ui, "Spotify", Some(desc), |ui| {
                ui.horizontal(|ui| {
                    let (logo, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
                    super::transfer::spotify_logo(ui, logo);
                    if sp_busy {
                        ui.spinner();
                        sp_cancel = pill(ui, "Cancel", None, false).clicked();
                    } else {
                        sp_sign_in = pill(ui, "Sign in with Spotify", None, true).clicked();
                    }
                });
            });
            divider(ui);
            let show_id = app.show_spotify_client_id || !app.spotify_client_id.trim().is_empty();
            if show_id {
                setting_row_inner(ui, "Spotify Client ID", Some("Optional override if the built-in Spotify login says invalid client."), true, |ui| {
                    let hide_w = if app.spotify_client_id.trim().is_empty() { 76.0 } else { 0.0 };
                    let field_w = (ui.available_width() - hide_w).clamp(160.0, 340.0);
                    ui.allocate_ui_with_layout(vec2(field_w, 42.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.set_width(field_w);
                        if super::text_field(ui, "", &mut app.spotify_client_id, false, "Paste Client ID (optional)").changed() {
                            app.backend.set_spotify_client_id(&app.spotify_client_id);
                        }
                    });
                    if app.spotify_client_id.trim().is_empty() && pill(ui, "Hide", None, false).clicked() {
                        app.show_spotify_client_id = false;
                    }
                });
            } else {
                setting_row(ui, "Custom Client ID", Some("Optional. Leave default unless Spotify says invalid client."), |ui| {
                    if pill(ui, "Configure", None, false).clicked() {
                        app.show_spotify_client_id = true;
                    }
                });
            }
        }
        divider(ui);
        if ytm_signed_in {
            setting_row(ui, "YouTube Music", Some("Signed in with Google."), |ui| {
                yt_sign_out = pill(ui, "Sign out", Some(icon::LOG_OUT), false).clicked();
            });
        } else {
            setting_row(ui, "YouTube Music", Some("1-click Google sign-in (no setup needed)."), |ui| {
                ui.horizontal(|ui| {
                    let (logo, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
                    super::transfer::yt_music_logo(ui, logo);
                    if yt_busy {
                        ui.spinner();
                    } else {
                        yt_sign_in = pill(ui, "Sign in with YouTube Music", None, !app.spotify_logged_in).clicked();
                    }
                });
            });
        }
    });
    if yt_busy {
        ui.add_space(6.0);
        ui.label(RichText::new("Finish signing in in the browser window that opened.").font(theme::regular(12.5)).color(theme::text_dim()));
    }
    if yt_sign_in {
        app.start_google_sign_in(ui.ctx());
    }
    if yt_sign_out {
        app.backend.request(crate::backend::Req::Logout);
    }
    if sp_sign_in {
        app.start_sign_in(ui.ctx());
    }
    if sp_cancel {
        app.cancel_spotify_sign_in();
    }
    if sp_sign_out {
        app.backend.request(crate::backend::Req::SpotifyLogout);
    }
}

fn channel_picker(app: &mut App, ui: &mut Ui) {
    let Some(crate::backend::Channels { list, current, epoch }) = &app.channels else { return };
    // A brand channel often has the account's name: the handle, or "No channel" (as
    // YouTube's switcher says), tells them apart.
    let label = |c: &crate::ytm::Channel| match (&c.handle, c.has_channel) {
        (Some(h), _) => format!("{} ({h})", c.name),
        (None, false) => format!("{} (No channel)", c.name),
        (None, true) => c.name.clone(),
    };
    // The button is narrower: a handle alone is enough there.
    let shown = match list.iter().find(|c| c.page_id == *current) {
        Some(c) => c.handle.clone().unwrap_or_else(|| label(c)),
        None => "Another channel".to_owned(),
    };
    // A transfer would go on as the new channel.
    if app.transfer.running() {
        ui.label(RichText::new("Not while a transfer runs").font(theme::regular(13.0)).color(theme::text_dim()));
        return;
    }
    let switching = app.switching_to.is_some();
    let btn = dropdown_button(ui, if switching { "Switching…" } else { &shown }, 220.0, "Channel");
    let mut pick = None;
    egui::Popup::menu(&btn).show(|ui| {
        ui.set_width(300.0);
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            ui.add_space(4.0);
            for c in list {
                if option_row(ui, &label(c), c.page_id == *current).clicked() {
                    pick = Some(c.clone());
                    ui.close();
                }
            }
            ui.add_space(4.0);
        });
    });
    if let Some(c) = pick.filter(|c| c.page_id != *current && !switching) {
        app.switching_to = Some(label(&c));
        app.backend.request(crate::backend::Req::SwitchChannel { page_id: c.page_id, epoch: *epoch });
    }
}

/// Settings › Playback.
fn settings_playback(app: &mut App, ui: &mut Ui) {
    section_label(ui, "Playback", None);
    settings_card(ui, |ui| {
        setting_row(ui, "Autoplay", Some("Keep playing similar songs when the queue ends."), |ui| {
            toggle(ui, &mut app.autoplay, "Autoplay");
        });
        divider(ui);
        setting_row(ui, "Volume normalization", Some("Balance loudness across tracks automatically."), |ui| {
            if toggle(ui, &mut app.normalize, "Volume normalization").changed() {
                app.audio.set_normalize(app.normalize);
            }
        });
        divider(ui);
        setting_row(ui, "Logarithmic volume", Some("Space the volume slider out the way ears hear loudness, so quiet levels aren't squeezed into its first few pixels."), |ui| {
            if toggle(ui, &mut app.log_volume, "Logarithmic volume").changed() {
                app.audio.set_log_volume(app.log_volume);
            }
        });
        divider(ui);
        setting_row(ui, "Play songs, not music videos", Some("An official music video plays as its album recording when available: no intros, skits or video-only edits. Lists still show what they hold."), |ui| {
            toggle(ui, &mut app.play_songs, "Play songs, not music videos");
        });
        divider(ui);
        let dev_desc = if cfg!(windows) {
            "Where the music plays. A picked device that isn't connected leaves it to Windows' default until it's back."
        } else {
            "Where the music plays. A picked device that isn't connected leaves it to the system default until it's back."
        };
        setting_row(ui, "Output device", Some(dev_desc), |ui| {
            output_device_picker(app, ui);
        });
        divider(ui);
        setting_row(ui, "Bit-Perfect audio", Some("Match the track's native sample rate on your output device, use 32-bit float precision, and bypass volume normalization and crossfade."), |ui| {
            if toggle(ui, &mut app.bit_perfect, "Bit-Perfect audio").changed() {
                app.audio.set_bit_perfect(app.bit_perfect);
            }
        });
        divider(ui);
        setting_row(ui, "Automix", Some("Slide from one song into the next the way a DJ would: both hold their level for a moment, then swap in one smooth move, instead of a straight fade. The mix picks its own length, in phrases of 8 or 16 bars (16 on long songs), following the beat it hears."), |ui| {
            if toggle(ui, &mut app.automix, "Automix").changed() {
                app.set_crossfade();
            }
        });
        if !app.automix {
            divider(ui);
            setting_row(ui, "Crossfade songs", Some("Blend the end of each song into the start of the next."), |ui| {
                if toggle(ui, &mut app.crossfade, "Crossfade songs").changed() {
                    app.set_crossfade();
                }
            });
            if app.crossfade {
                divider(ui);
                setting_row(ui, "Crossfade length", None, |ui| {
                    if seconds_slider(ui, &mut app.crossfade_secs, 1..=super::CROSSFADE_MAX, "Crossfade length").changed() {
                        app.set_crossfade();
                    }
                });
            }
        }
        divider(ui);
        setting_row(ui, "Skip non-music parts", Some("Jump over talking, skits and sponsor breaks in music videos, as marked by the SponsorBlock community. Album songs don't have any."), |ui| {
            if toggle(ui, &mut app.sponsorblock, "Skip non-music parts").changed() {
                app.request_segments();
            }
        });
        divider(ui);
        setting_row(ui, "Hi-Res audio", Some("Addon servers that serve hi-res copies of songs. When one has the song, its copy plays instead of YouTube's, and its quality shows in the player."), |_| {});
        divider(ui);
        ui.add_space(12.0);
        hires_sources_editor(app, ui);
        ui.add_space(10.0);
        divider(ui);
        setting_row(ui, "Prefer Dolby Atmos", Some("Ask the hi-res sources for a Dolby Atmos copy when they offer one. Falls back to the best stereo copy when the stream's codec can't be decoded."), |ui| {
            if toggle(ui, &mut app.prefer_atmos, "Prefer Dolby Atmos").changed() {
                app.backend.set_prefer_atmos(app.prefer_atmos);
            }
        });
    });
}

/// The hi-res source list: one line per addon, and "+ Add a source" below it that
/// opens a fresh line for the next one.
fn hires_sources_editor(app: &mut App, ui: &mut Ui) {
    let mut edited = false;
    let mut remove = None;
    for i in 0..app.hires_sources.len() {
        ui.horizontal(|ui| {
            let btn_d = (14.0_f32 + 18.0).max(if super::shell::is_mobile(ui.ctx()) { 40.0 } else { 28.0 });
            let field_w = (ui.available_width() - btn_d - ui.spacing().item_spacing.x).max(120.0);
            ui.allocate_ui_with_layout(vec2(field_w, 42.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(field_w);
                if super::text_field(ui, "", &mut app.hires_sources[i], false, "https://your-addon.example").changed() {
                    edited = true;
                }
            });
            if widgets::icon_button(ui, icon::X, 14.0, "Remove source", false).clicked() {
                remove = Some(i);
            }
        });
        ui.add_space(6.0);
    }
    if let Some(i) = remove {
        app.hires_sources.remove(i);
        edited = true;
    }
    if edited {
        app.backend.set_hires_source(&live_sources(app));
    }
    if app.hires_adding {
        let resp = super::text_field(ui, "", &mut app.hires_draft, false, "https://your-addon.example");
        if app.hires_focus {
            resp.request_focus();
            app.hires_focus = false;
        }
        if resp.lost_focus() {
            let link = app.hires_draft.trim().to_owned();
            if !link.is_empty() && !app.hires_sources.iter().any(|s| s.trim() == link) {
                app.hires_sources.push(link);
                app.backend.set_hires_source(&live_sources(app));
            }
            app.hires_draft.clear();
            app.hires_adding = false;
        }
        ui.add_space(6.0);
    } else if pill(ui, "+  Add a source", None, false).clicked() {
        app.hires_adding = true;
        app.hires_focus = true;
        app.hires_draft.clear();
    }
}

/// The non-empty links as one newline-separated list, the way the backend reads them.
fn live_sources(app: &App) -> String {
    app.hires_sources.iter().map(|s| s.trim()).filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n")
}

/// Settings › Downloads.
fn settings_downloads(app: &mut App, ui: &mut Ui) {
    section_label(ui, "Downloads", None);
    ui.label(
        RichText::new("Download songs from their menu. They're saved at the best quality your account gets, tagged with their cover art, and play from the file, even offline.")
            .font(theme::regular(13.0))
            .color(theme::text_dim()),
    );
    ui.add_space(12.0);
    settings_card(ui, |ui| {
        let folder = crate::downloads::folder().display().to_string();
        setting_row(ui, "Download folder", Some(&folder), |ui| {
            if pill(ui, "Change", None, false).clicked() {
                crate::downloads::pick_folder(ui.ctx());
            }
            ui.add_space(6.0);
            if pill(ui, "Open", Some(icon::FOLDER_OPEN), false).clicked() {
                crate::downloads::open_folder();
            }
        });
        divider(ui);
        let used_mb = crate::audio_cache::used_bytes() as f64 / (1024.0 * 1024.0);
        let cache_desc = format!("Automatic disk cache for streamed songs ({used_mb:.1} MB used). Hi-Res tracks are cached once fully played (up to 150 MB each).");
        setting_row_inner(ui, "Audio cache", Some(&cache_desc), true, |ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            for (mb, label) in [(0, "Off"), (256, "256 MB"), (512, "512 MB"), (1024, "1 GB"), (2048, "2 GB")] {
                if pill(ui, label, None, app.audio_cache_mb == mb).clicked() && app.audio_cache_mb != mb {
                    app.audio_cache_mb = mb;
                    crate::audio_cache::set_max_bytes(mb.saturating_mul(1024 * 1024));
                }
            }
            if used_mb > 0.0 && pill(ui, "Clear", None, false).clicked() {
                crate::audio_cache::clear();
            }
        });
    });
}

/// Settings › Lyrics: the better-lyrics extension's options.
fn settings_lyrics(app: &mut App, ui: &mut Ui) {
    section_label(ui, "Lyrics", None);
    settings_card(ui, |ui| {
        setting_row(ui, "Romanization", Some("Japanese, Korean, Chinese, Cyrillic and other scripts in Latin letters. Timed with the lyrics when the source has it."), |ui| {
            toggle(ui, &mut app.show_roman, "Romanization");
        });
        divider(ui);
        setting_row(ui, "Translation", Some("Translated by Unison, or Google when it can't. Lyrics that ship their own translation use it."), |ui| {
            toggle(ui, &mut app.show_trans, "Translation");
        });
        divider(ui);
        setting_row(ui, "Translate into", None, |ui| {
            let current = super::lyric_prefs::LANGUAGES.iter().find(|(c, _)| *c == app.lyric_prefs.target).map_or(app.lyric_prefs.target.as_str(), |(_, n)| n);
            let btn = dropdown_button(ui, current, 200.0, "Translate into");
            let just_opened = btn.clicked();
            egui::Popup::menu(&btn).show(|ui| {
                ui.set_width(200.0);
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    ui.add_space(4.0);
                    for (code, name) in super::lyric_prefs::LANGUAGES {
                        let on = app.lyric_prefs.target == *code;
                        let row = option_row(ui, name, on);
                        if on && just_opened {
                            row.scroll_to_me(Some(egui::Align::Center));
                        }
                        if row.clicked() {
                            app.lyric_prefs.target = (*code).to_owned();
                            ui.close();
                        }
                    }
                    ui.add_space(4.0);
                });
            });
        });
        divider(ui);
        setting_row(ui, "Text size", Some("Make the lyrics larger or smaller. Works on top of the theme's own size."), |ui| {
            let (min, max, step) = super::lyric_prefs::TEXT_SCALE;
            let v = &mut app.lyric_prefs.text_scale;
            if stepper_button(ui, "+", "Larger", *v < max - 0.01).clicked() {
                *v = ((*v + step) * 10.0).round() / 10.0;
            }
            ui.label(egui::RichText::new(format!("{:.0}%", *v * 100.0)).font(theme::semibold(13.0)));
            if stepper_button(ui, "−", "Smaller", *v > min + 0.01).clicked() {
                *v = ((*v - step) * 10.0).round() / 10.0;
            }
        });
        divider(ui);
        // Offsets: seconds taken off the lyrics clock, as the extension's dock sets them.
        for (title, desc, which) in [
            ("Timing offset", "Shift all lyrics later (+) or earlier (−).", 0),
            ("Word-synced trim", "Extra shift for syllable and word-synced lyrics.", 1),
            ("Line-synced trim", "Extra shift for line-synced lyrics.", 2),
        ] {
            setting_row(ui, title, Some(desc), |ui| {
                let v = match which {
                    0 => &mut app.lyric_prefs.global_offset,
                    1 => &mut app.lyric_prefs.word_trim,
                    _ => &mut app.lyric_prefs.line_trim,
                };
                if stepper_button(ui, "+", "Later", true).clicked() {
                    *v = ((*v + 0.1) * 10.0).round() / 10.0;
                }
                ui.label(egui::RichText::new(format!("{:+.1} s", *v).replace("+0.0", "0.0")).font(theme::semibold(13.0)));
                if stepper_button(ui, "−", "Earlier", true).clicked() {
                    *v = ((*v - 0.1) * 10.0).round() / 10.0;
                }
            });
            divider(ui);
        }
        // Source order: the first enabled source with lyrics for a song is shown; the
        // lyrics toolbar can pick another for that song.
        setting_row(ui, "Lyrics sources", Some("Tried in this order. Switch one off to skip it; the toolbar under the lyrics picks a different one for a single song."), |_| {});
        let n = app.lyric_prefs.order.len();
        let mut swap: Option<(usize, usize)> = None;
        for i in 0..n {
            let (p, on) = app.lyric_prefs.order[i];
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
            let mut row = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
            let mut enabled = on;
            if toggle(&mut row, &mut enabled, p.name()).changed() {
                app.lyric_prefs.order[i].1 = enabled;
            }
            row.add_space(10.0);
            let kind = match p.sync() {
                crate::lyrics::SyncKind::Syllable => "syllable",
                crate::lyrics::SyncKind::Word => "word",
                crate::lyrics::SyncKind::Line => "line",
                crate::lyrics::SyncKind::Unsynced => "plain",
            };
            // Reserve room for the ↑ / ↓ buttons on the right so provider text truncates instead of overlapping them.
            let text_avail = (row.available_width() - 72.0).max(40.0);
            let name_g = widgets::galley(&row, p.name(), theme::semibold(13.5), if on { theme::text() } else { theme::text_dim() }, text_avail);
            let name_w = name_g.size().x;
            row.label(name_g);
            let kind_avail = (text_avail - name_w - 8.0).max(0.0);
            if kind_avail > 20.0 {
                row.label(widgets::galley(&row, kind, theme::regular(12.0), theme::text_dim(), kind_avail));
            }
            row.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if stepper_button(ui, "↓", "Lower", i + 1 < n).clicked() {
                    swap = Some((i, i + 1));
                }
                if stepper_button(ui, "↑", "Higher", i > 0).clicked() {
                    swap = Some((i, i - 1));
                }
            });
        }
        if let Some((a, b)) = swap {
            app.lyric_prefs.order.swap(a, b);
        }
        ui.add_space(6.0);
    });
}

/// Settings › Artist pages: the listener's own signature service.
fn settings_artists(app: &mut App, ui: &mut Ui) {
    section_label(ui, "Artist pages", None);
    settings_card(ui, |ui| {
        setting_row(ui, "Signature service", Some("A link to your own signature API. Artists get their handwritten signature, with “Signed by …” above it — beside About when Apple also letters them a wordmark; without a signature, their name is set in type."), |_| {});
        divider(ui);
        ui.add_space(12.0);
        if super::text_field(ui, "Link", &mut app.signature_api, false, "https://your-signature-service.example").changed() {
            app.signature_reset();
        }
        ui.add_space(12.0);
    });
}

/// Settings › Appearance.
fn settings_appearance(app: &mut App, ui: &mut Ui) {
    section_label(ui, "Appearance", None);
    settings_card(ui, |ui| {
        let desc = if cfg!(windows) {
            "Light or dark pages. System follows Windows' app mode. Now playing stays dark, over the album art."
        } else {
            "Light or dark pages. System follows your system's setting. Now playing stays dark, over the album art."
        };
        let mut pick = None;
        setting_row(ui, "Mode", Some(desc), |ui| {
            let btn = dropdown_button(ui, app.appearance.label(), 160.0, "Mode");
            egui::Popup::menu(&btn).show(|ui| {
                ui.set_width(160.0);
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                ui.add_space(4.0);
                for a in theme::Appearance::ALL {
                    if option_row(ui, a.label(), a == app.appearance).clicked() {
                        pick = Some(a);
                        ui.close();
                    }
                }
                ui.add_space(4.0);
            });
        });
        if let Some(a) = pick {
            app.appearance = a;
        }
        divider(ui);
        setting_row(ui, "Animated background", Some("The album art slowly drifts behind everything."), |ui| {
            toggle(ui, &mut app.anim_bg, "Animated background");
        });
        divider(ui);
        setting_row(ui, "Pulse with the music", Some("The background swells with the beat."), |ui| {
            toggle(ui, &mut app.reactive_bg, "Pulse with the music");
        });
        divider(ui);
        setting_row(ui, "Reduce motion", Some("Minimize transitions, slide effects, and spinning record animation."), |ui| {
            if toggle(ui, &mut app.reduced_motion, "Reduce motion").changed() {
                theme::set_reduced_motion(ui.ctx(), app.reduced_motion);
            }
        });
        divider(ui);
        setting_row(ui, "Font", Some("For the whole app and the lyrics. Any font installed on this PC works, e.g. one made for your language."), |ui| {
            if let Some(name) = font_picker(ui) {
                theme::set_font_choice(&name);
                app.chrome_applied = None;
            }
        });
        divider(ui);
        let hidden = app.hidden_playlists.len();
        let desc = match hidden {
            0 => "Nothing hidden. Right-click a playlist in the sidebar to hide it from there.".to_owned(),
            1 => "1 playlist is hidden from the sidebar. Right-click a playlist there to hide or show it.".to_owned(),
            n => format!("{} playlists are hidden from the sidebar. Right-click a playlist there to hide or show it.", thousands(n as u64)),
        };
        setting_row(ui, "Hidden playlists", Some(&desc), |ui| {
            if hidden > 0 && pill(ui, "Show all", None, false).clicked() {
                app.hidden_playlists.clear();
            }
        });
    });
}

/// Settings › Window.
fn settings_window(app: &mut App, ui: &mut Ui) {
    section_label(ui, "Window", None);
    settings_card(ui, |ui| {
        setting_row(ui, "Close to tray", Some("Clicking × hides the window and keeps the music playing. Click the tray icon to bring it back, or right-click it to quit. If the icon never shows up, launching notMusic again brings the window back; --no-tray starts a session where × quits for real."), |ui| {
            toggle(ui, &mut app.close_to_tray, "Close to tray");
        });
        divider(ui);
        setting_row(ui, "Collapse sidebar", Some("Show only icons in the sidebar, for narrow windows. The menu button at its top does the same."), |ui| {
            toggle(ui, &mut app.sidebar_collapsed, "Collapse sidebar");
        });
        divider(ui);
        let api = crate::renderer::api_name();
        let title = format!("Draw with {api}");
        let desc = format!(
            "Use {api} (wgpu) instead of OpenGL. It isn't faster for this app and takes about three times the memory; try it if OpenGL draws wrong on this PC. If {api} won't start, the app goes back to OpenGL."
        );
        setting_row(ui, &title, Some(&desc), |ui| {
            if toggle(ui, &mut app.wgpu_renderer, &title).changed() {
                use crate::renderer::Renderer;
                let r = if app.wgpu_renderer { Renderer::Wgpu } else { Renderer::OpenGl };
                if let Err(e) = crate::renderer::save(app.backend.data_dir(), r) {
                    log::warn!("renderer: couldn't save the setting: {e}");
                }
            }
        });
        if app.wgpu_renderer != (crate::renderer::active() == crate::renderer::Renderer::Wgpu) {
            divider(ui);
            let mut restart = false;
            setting_row(ui, "Restart to apply", Some("The app draws with the new renderer from the next start."), |ui| {
                restart = pill(ui, "Restart now", None, true).clicked();
            });
            if restart {
                app.restart(ui.ctx());
            }
        }
    });
}

/// Settings › Connections.
fn settings_connections(app: &mut App, ui: &mut Ui) {
    use crate::discord::ConnectionState;

    let mut discord_enabled = app.discord_enabled;
    let discord_busy = app.discord_busy.load(Ordering::Relaxed);
    let discord_state = match &app.discord {
        Some(d) => d.state(),
        None => ConnectionState::Disabled,
    };
    let discord_desc = if discord_busy {
        "Sign in or scan the QR code in the Discord window that opened.".to_owned()
    } else if let Some(user) = &app.discord_user {
        match &discord_state {
            ConnectionState::GatewayConnected(name) => format!("Connected as {name}. What you play shows on your Discord profile."),
            ConnectionState::GatewayConnecting(name) => format!("Connecting to Discord as {name}…"),
            ConnectionState::AuthError(err) => err.clone(),
            ConnectionState::Disabled => format!("Signed in as {user}. Turn Discord on above to show what you play."),
            _ => format!("Signed in as {user}."),
        }
    } else {
        match &discord_state {
            ConnectionState::LocalConnected => "Connected to the Discord app on this PC. Sign in to also sync when it is closed.".to_owned(),
            ConnectionState::LocalWaiting => "Sign in with Discord (email or QR code) to sync on any device, or open the Discord desktop app.".to_owned(),
            _ if cfg!(target_os = "android") => "Sign in with Discord (email or QR code) to show what you play on your Discord profile.".to_owned(),
            _ => "Sign in with Discord to show what you play on your Discord profile.".to_owned(),
        }
    };

    let (mut dc_connect, mut dc_paste, mut dc_disconnect) = (false, false, false);
    section_label(ui, "Connections", None);
    settings_card(ui, |ui| {
        setting_row(ui, "Discord", Some("Show what you play on your Discord profile."), |ui| {
            toggle(ui, &mut discord_enabled, "Discord");
        });
        divider(ui);
        setting_row(ui, "Discord account", Some(&discord_desc), |ui| {
            if discord_busy {
                ui.spinner();
            } else if app.discord_user.is_some() {
                dc_disconnect = pill(ui, "Disconnect", None, false).clicked();
                if matches!(discord_state, ConnectionState::AuthError(_)) {
                    ui.add_space(6.0);
                    dc_connect = pill(ui, "Reconnect", None, true).clicked();
                }
            } else {
                dc_connect = pill(ui, "Connect", None, true).clicked();
                ui.add_space(6.0);
                dc_paste = pill(ui, "Paste token", None, false).clicked();
            }
        });
        divider(ui);
        let busy = app.lastfm_busy.load(Ordering::Relaxed);
        let desc = match &app.lastfm_user {
            Some(name) => format!("Scrobbling what you play to {name}'s profile."),
            None if busy => "Allow notMusic on the Last.fm page that opened in your browser.".to_owned(),
            None => "Scrobble what you play to your Last.fm profile.".to_owned(),
        };
        let (mut connect, mut disconnect) = (false, false);
        setting_row(ui, "Last.fm", Some(&desc), |ui| {
            if app.lastfm_user.is_some() {
                disconnect = pill(ui, "Disconnect", None, false).clicked();
            } else if busy {
                ui.spinner();
            } else {
                connect = pill(ui, "Connect", None, false).clicked();
            }
        });
        if connect {
            app.lastfm_sign_in();
        }
        if disconnect {
            app.lastfm_sign_out();
        }
    });
    if discord_enabled != app.discord_enabled {
        app.set_discord_enabled(discord_enabled);
    }
    if dc_connect {
        app.discord_sign_in(ui.ctx());
    }
    if dc_paste {
        app.dialog = Some(super::Dialog::DiscordToken { text: String::new() });
    }
    if dc_disconnect {
        app.discord_sign_out();
    }
}

/// Settings › Keyboard shortcuts.
fn settings_shortcuts(ui: &mut Ui) {
    section_label(ui, "Keyboard shortcuts", None);
    settings_card(ui, |ui| {
        let keys: &[(&str, &[&str])] = &[
            ("Play / pause", &["Space"]),
            ("Next / previous song", &["Ctrl", "→ / ←"]),
            ("Volume up / down", &["Ctrl", "↑ / ↓"]),
            ("Search", &["Ctrl", "F"]),
            ("Lyrics", &["L"]),
            ("Queue", &["Q"]),
            ("Mini player", &["Ctrl", "M"]),
            ("Full-screen lyrics (in now playing)", &["F"]),
            ("Back / forward", &["Alt", "← / →"]),
            ("Close now playing", &["Esc"]),
        ];
        for (i, (what, combo)) in keys.iter().enumerate() {
            if i > 0 {
                divider(ui);
            }
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
            let mut x = rect.right();
            for (j, k) in combo.iter().enumerate().rev() {
                x = keycap(ui, pos2(x, rect.center().y), k) - 6.0;
                if j > 0 {
                    let plus = ui.painter().text(pos2(x, rect.center().y), Align2::RIGHT_CENTER, "+", theme::regular(13.0), theme::text_dim());
                    x = plus.left() - 6.0;
                }
            }
            let label_w = (x - rect.left() - 10.0).max(40.0);
            let g = widgets::galley(ui, what, theme::regular(14.0), theme::text(), label_w);
            ui.painter().galley(pos2(rect.left(), rect.center().y - g.size().y / 2.0), g, theme::text());
        }
    });
}

/// Settings › Network: the proxy everything goes through, a connection test, and a
/// restart when the setting changed.
fn network(app: &mut App, ui: &mut Ui) {
    use crate::proxy::{self, Setting};
    let same = |a: &Setting, b: &Setting| std::mem::discriminant(a) == std::mem::discriminant(b);
    let mut pick = None;
    setting_row(ui, "Proxy", Some("Send everything notMusic fetches through a proxy: songs, lyrics, sign-in and Listen together."), |ui| {
        let btn = dropdown_button(ui, app.proxy_mode.label(), 220.0, "Proxy");
        egui::Popup::menu(&btn).show(|ui| {
            ui.set_width(220.0);
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            ui.add_space(4.0);
            for s in [Setting::System, Setting::Off, Setting::Custom(String::new())] {
                if option_row(ui, s.label(), same(&s, &app.proxy_mode)).clicked() {
                    pick = Some(s);
                    ui.close();
                }
            }
            ui.add_space(4.0);
        });
    });
    if let Some(s) = pick {
        app.proxy_error = None;
        *app.proxy_test.lock().unwrap() = None;
        app.proxy_mode = s.clone();
        // System and Off take effect as picked; a custom address once it's saved.
        if !matches!(s, Setting::Custom(_)) {
            match proxy::save(app.backend.data_dir(), &s) {
                Ok(()) => app.proxy_saved = s,
                Err(e) => app.proxy_error = Some(format!("{e:#}")),
            }
        }
    }
    match &app.proxy_mode {
        Setting::System => {
            divider(ui);
            let sys_name = if cfg!(windows) { "Windows" } else { "System" };
            let desc = match proxy::system() {
                Some(p) => format!("{sys_name} is set to use {}.", proxy::redact(&p)),
                None => format!("{sys_name} isn't set to use a proxy, so notMusic connects directly."),
            };
            setting_row(ui, &format!("{sys_name} proxy"), Some(&desc), |_| {});
        }
        Setting::Custom(_) => {
            divider(ui);
            ui.add_space(12.0);
            super::text_field(ui, "Address", &mut app.proxy_url, false, "http://127.0.0.1:8080 or socks5://user:pass@host:1080");
            ui.add_space(10.0);
            let custom = Setting::Custom(app.proxy_url.trim().to_owned());
            let saved = app.proxy_saved == custom;
            let mut save = false;
            ui.horizontal_wrapped(|ui| {
                save = ui.add_enabled_ui(!saved, |ui| pill(ui, if saved { "Saved" } else { "Save" }, None, !saved)).inner.clicked() && !saved;
                let cred_hint = if cfg!(windows) {
                    "A password in the address is kept in Windows Credential Manager."
                } else {
                    "A password in the address is kept in the system credential store."
                };
                ui.label(RichText::new(cred_hint).font(theme::regular(12.5)).color(theme::text_dim()));
            });
            if save {
                match proxy::save(app.backend.data_dir(), &custom) {
                    Ok(()) => {
                        app.proxy_saved = custom;
                        app.proxy_error = None;
                    }
                    Err(e) => app.proxy_error = Some(format!("{e:#}")),
                }
            }
            ui.add_space(12.0);
        }
        Setting::Off => {}
    }
    if let Some(e) = &app.proxy_error {
        ui.label(RichText::new(e).font(theme::regular(12.5)).color(theme::error_ink()));
        ui.add_space(8.0);
    }
    divider(ui);
    let result = app.proxy_test.lock().unwrap().clone();
    let desc = match &result {
        Some(Some((_, msg))) => msg.clone(),
        Some(None) => "Checking…".to_owned(),
        None => "Checks that the music catalog responds through this setting.".to_owned(),
    };
    setting_row(ui, "Test connection", Some(&desc), |ui| {
        if matches!(result, Some(None)) {
            ui.spinner();
        } else if pill(ui, "Test", None, false).clicked() {
            let s = match &app.proxy_mode {
                Setting::Custom(_) => Setting::Custom(app.proxy_url.trim().to_owned()),
                other => other.clone(),
            };
            let (slot, b) = (app.proxy_test.clone(), app.backend.clone());
            *slot.lock().unwrap() = Some(None);
            app.backend.spawn(async move {
                let out = match proxy::test(&s).await {
                    Ok(t) => (true, format!("Working: answered in {} ms.", t.as_millis())),
                    Err(e) => (false, format!("Didn't connect: {e:#}")),
                };
                *slot.lock().unwrap() = Some(Some(out));
                b.wake();
            });
        }
    });
    if app.proxy_saved != *proxy::active() {
        divider(ui);
        let mut restart = false;
        setting_row(ui, "Restart to apply", Some("The new proxy setting is used from the next start."), |ui| {
            restart = pill(ui, "Restart now", None, true).clicked();
        });
        if restart {
            app.restart(ui.ctx());
        }
    }
}

/// Paint `v` into `rect`, from the ICO entry that fits its size in physical pixels.
pub(super) fn paint_app_icon(ui: &Ui, v: &crate::appicon::Variant, rect: Rect) {
    let px = (rect.width() * ui.ctx().pixels_per_point()).ceil() as u32;
    let png = v.png(px);
    egui::Image::from_bytes(format!("bytes://app-icon/{}-{}.png", v.id, png.len()), png).paint_at(ui, rect);
}

/// The font setting: the theme's own, a bundled face, or one installed on this PC.
/// Returns the new choice ("" for the theme's).
fn font_picker(ui: &mut Ui) -> Option<String> {
    let current = theme::font_choice();
    let btn = dropdown_button(ui, if current.is_empty() { "Theme's font" } else { &current }, 220.0, "Font");
    let just_opened = btn.clicked();
    let mut picked = None;
    egui::Popup::menu(&btn).show(|ui| {
        ui.set_width(220.0);
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
            ui.add_space(4.0);
            let mut row = |ui: &mut Ui, label: &str, value: &str| {
                let on = current.eq_ignore_ascii_case(value);
                let r = option_row(ui, label, on);
                if on && just_opened {
                    r.scroll_to_me(Some(egui::Align::Center));
                }
                if r.clicked() {
                    picked = Some(value.to_owned());
                    ui.close();
                }
            };
            row(ui, "Theme's font", "");
            for name in theme::BUNDLED_FONTS {
                row(ui, name, name);
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                ui.label(RichText::new("Installed on this PC").font(theme::semibold(12.0)).color(theme::text_faint()));
            });
            ui.add_space(4.0);
            let ctx = ui.ctx().clone();
            match theme::installed_fonts(move || ctx.request_repaint()) {
                Some(fonts) => {
                    for f in fonts {
                        row(ui, &f.name, &f.name);
                    }
                }
                None => {
                    ui.horizontal(|ui| {
                        ui.add_space(12.0);
                        ui.label(RichText::new("Looking for fonts…").font(theme::regular(13.0)).color(theme::text_dim()));
                    });
                }
            }
            ui.add_space(4.0);
        });
    });
    picked.filter(|p| *p != current)
}

const SYSTEM_DEFAULT: &str = "System default";

pub(super) fn output_device_picker(app: &mut App, ui: &mut Ui) {
    let current = match &app.output_device {
        None => SYSTEM_DEFAULT.to_owned(),
        Some((id, name)) => match app.output_devices.iter().find(|d| d.id == *id) {
            Some(d) => d.name.clone(),
            None if app.output_devices.is_empty() => name.clone(),
            None => format!("{name} (not connected)"),
        },
    };
    let btn = dropdown_button(ui, &current, 210.0, "Output device");
    // Listed when opened, so a device that just connected shows up.
    if btn.clicked() || app.output_devices.is_empty() {
        app.output_devices = crate::audio::output_devices();
    }
    let mut pick: Option<Option<(String, String)>> = None;
    egui::Popup::menu(&btn).show(|ui| {
        ui.set_width(340.0);
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            ui.add_space(4.0);
            if option_row(ui, SYSTEM_DEFAULT, app.output_device.is_none()).clicked() {
                pick = Some(None);
                ui.close();
            }
            for d in &app.output_devices {
                if option_row(ui, &d.name, app.output_device.as_ref().is_some_and(|(id, _)| *id == d.id)).clicked() {
                    pick = Some(Some((d.id.clone(), d.name.clone())));
                    ui.close();
                }
            }
            ui.add_space(4.0);
        });
    });
    if let Some(pick) = pick {
        app.audio.send(crate::audio::AudioCmd::SetDevice(pick.as_ref().map(|(id, _)| id.clone())));
        app.output_device = pick;
    }
}

/// A small Nuvia stepper button (+ / − / ↑ / ↓) with focus ring and disabled feedback.
fn stepper_button(ui: &mut Ui, label: &str, tip: &str, enabled: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(28.0), if enabled { Sense::click() } else { Sense::hover() });
    let resp = named(resp, tip).on_hover_text(tip);
    let resp = if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp.on_hover_cursor(egui::CursorIcon::NotAllowed)
    };
    let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), enabled && resp.hovered(), 0.12);
    let fade = if enabled { 1.0 } else { 0.4 };
    let fill = if h > 0.05 {
        theme::lerp_color(theme::surface_fill(), theme::nuvia::DREAM_LILAC, 0.25 * h)
    } else {
        theme::surface_fill()
    };
    let off = if enabled && resp.is_pointer_button_down_on() { vec2(0.5, 0.5) } else { vec2(1.5, 1.5) };
    theme::nuvia::paint_card(ui.painter(), rect, 8.0, theme::with_alpha(fill, fade), theme::with_alpha(theme::nuvia::INK, fade), 1.4, off, theme::with_alpha(theme::nuvia::INK, fade));
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, theme::bold(14.0), theme::with_alpha(theme::text(), fade));
    if resp.has_focus() {
        theme::focus_ring(ui.painter(), rect, 8.0);
    }
    resp
}

/// A dropdown's closed state: the chosen value and a chevron on a Nuvia pill.
fn dropdown_button(ui: &mut Ui, value: &str, width: f32, name: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 36.0), Sense::click());
    let resp = widgets::named(resp, name).on_hover_cursor(egui::CursorIcon::PointingHand);
    let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&resp));
    let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered() || open, 0.12);
    let fill = if h > 0.05 {
        theme::lerp_color(theme::surface_fill(), theme::nuvia::DREAM_LILAC, 0.18 * h)
    } else {
        theme::surface_fill()
    };
    theme::nuvia::paint_card(ui.painter(), rect, 12.0, fill, theme::nuvia::INK, 1.5, vec2(2.0, 2.0), theme::nuvia::INK);
    if resp.has_focus() {
        theme::focus_ring(ui.painter(), rect, 12.0);
    }
    widgets::text_at(ui, pos2(rect.left() + 14.0, rect.center().y - 9.0), value, theme::semibold(14.0), theme::text(), rect.width() - 44.0);
    let glyph = if open { theme::icon::CHEVRON_UP } else { theme::icon::CHEVRON_DOWN };
    widgets::icon_at(ui, pos2(rect.right() - 18.0, rect.center().y), glyph, 15.0, theme::text());
    resp
}

/// A dropdown option: Nuvia lilac active state and keyboard focus ring.
fn option_row(ui: &mut Ui, label: &str, selected: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
    let resp = widgets::named(resp, label).on_hover_cursor(egui::CursorIcon::PointingHand);
    let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.12);
    let bg = if selected {
        Some(theme::nuvia::DREAM_LILAC)
    } else if h > 0.01 {
        Some(theme::with_alpha(theme::nuvia::DREAM_LILAC, 0.25 * h))
    } else {
        None
    };
    if let Some(fill) = bg {
        ui.painter().rect_filled(rect, 8.0, fill);
    }
    if resp.has_focus() {
        theme::focus_ring(ui.painter(), rect, 8.0);
    }
    let font = if selected { theme::semibold(14.0) } else { theme::regular(14.0) };
    let fg = if selected { theme::nuvia::INK } else { theme::text() };
    widgets::text_at(ui, pos2(rect.left() + 12.0, rect.center().y - 9.0), label, font, fg, rect.width() - 44.0);
    if selected {
        widgets::icon_at(ui, pos2(rect.right() - 16.0, rect.center().y), theme::icon::CHECK, 15.0, theme::nuvia::INK);
    }
    resp
}

/// 12345 -> "12,345".
pub(super) fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Small heading above a settings card, with an optional value on the right.
pub(super) fn section_label(ui: &mut Ui, title: &str, value: Option<&str>) {
    ui.add_space(30.0);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
    ui.painter().text(pos2(rect.left() + 2.0, rect.center().y), Align2::LEFT_CENTER, title, theme::bold(17.0), theme::text());
    if let Some(v) = value {
        ui.painter().text(pos2(rect.right() - 2.0, rect.center().y), Align2::RIGHT_CENTER, v, theme::semibold(13.0), theme::text_dim());
    }
    ui.add_space(10.0);
}

pub(super) fn settings_card(ui: &mut Ui, body: impl FnOnce(&mut Ui)) {
    let margin_x = if super::shell::is_mobile(ui.ctx()) { 12 } else { 20 };
    egui::Frame::new()
        .fill(theme::surface_fill())
        .stroke(egui::Stroke::new(theme::nuvia::BORDER_CARD, theme::nuvia::INK))
        .corner_radius(theme::panel_radius())
        .shadow(egui::epaint::Shadow { offset: [3, 3], blur: 0, spread: 0, color: theme::nuvia::INK })
        .inner_margin(egui::Margin::symmetric(margin_x, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            body(ui);
        });
}

/// A settings row: title and description on the left, the control on the right.
pub(super) fn setting_row(ui: &mut Ui, title: &str, desc: Option<&str>, control: impl FnOnce(&mut Ui)) {
    let stacked = ui.available_width() < 560.0 || super::shell::is_mobile(ui.ctx());
    setting_row_inner(ui, title, desc, stacked, control);
}

fn setting_row_inner(ui: &mut Ui, title: &str, desc: Option<&str>, stacked: bool, control: impl FnOnce(&mut Ui)) {
    let w = ui.available_width();
    if stacked {
        ui.add_space(6.0);
        let title_g = widgets::galley(ui, title, theme::semibold(14.5), theme::text(), w);
        let desc_g = desc.map(|d| widgets::galley_wrapped(ui, d, theme::regular(12.5), theme::text_dim(), w, 6));
        let text_h = title_g.size().y + desc_g.as_ref().map_or(0.0, |g| g.size().y + 4.0);
        let (rect, _) = ui.allocate_exact_size(vec2(w, text_h + 6.0), Sense::hover());
        let fade = if ui.is_enabled() { 1.0 } else { 0.45 };
        ui.painter().galley(pos2(rect.left(), rect.top() + 3.0), title_g.clone(), theme::with_alpha(theme::text(), fade));
        if let Some(g) = desc_g {
            ui.painter().galley(pos2(rect.left(), rect.top() + title_g.size().y + 5.0), g, theme::with_alpha(theme::text_dim(), fade));
        }
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            control(ui);
        });
        ui.add_space(10.0);
    } else {
        let text_w = (w - 284.0).max(200.0);
        let title_g = widgets::galley(ui, title, theme::semibold(14.5), theme::text(), text_w);
        let desc_g = desc.map(|d| widgets::galley_wrapped(ui, d, theme::regular(12.5), theme::text_dim(), text_w, 6));
        let text_h = title_g.size().y + desc_g.as_ref().map_or(0.0, |g| g.size().y + 3.0);
        let h = (text_h + 26.0).max(58.0);
        let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
        let fade = if ui.is_enabled() { 1.0 } else { 0.45 };
        let top = rect.center().y - text_h / 2.0;
        ui.painter().galley(pos2(rect.left(), top), title_g.clone(), theme::with_alpha(theme::text(), fade));
        if let Some(g) = desc_g {
            ui.painter().galley(pos2(rect.left(), top + title_g.size().y + 3.0), g, theme::with_alpha(theme::text_dim(), fade));
        }
        let ctl = Rect::from_min_max(pos2(rect.left() + text_w + 20.0, rect.top()), rect.max);
        let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(ctl).layout(egui::Layout::right_to_left(egui::Align::Center)));
        control(&mut cui);
    }
}

pub(super) fn divider(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    let col = theme::with_alpha(theme::nuvia::INK, if theme::is_dark() { 0.35 } else { 0.14 });
    ui.painter().rect_filled(rect, 0.0, col);
}

/// On/off switch tinted with the accent and crisp Nuvia border/focus states.
pub(super) fn toggle(ui: &mut Ui, on: &mut bool, name: &str) -> egui::Response {
    let enabled = ui.is_enabled();
    let (rect, mut resp) = ui.allocate_exact_size(vec2(44.0, 26.0), if enabled { Sense::click() } else { Sense::hover() });
    if enabled && resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let value = *on;
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, value, name));
    let resp = if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp.on_hover_cursor(egui::CursorIcon::NotAllowed)
    };
    let t = theme::anim_bool(ui.ctx(), resp.id.with("t"), value, 0.16);
    let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), enabled && resp.hovered(), 0.12);
    let accent = ui.ctx().data(|d| d.get_temp::<Color32>(egui::Id::unique("accent"))).unwrap_or(theme::RED);
    let fade = if enabled { 1.0 } else { 0.45 };
    let off_base = if theme::is_dark() { Color32::from_rgb(56, 52, 74) } else { theme::nuvia::BG_GRID };
    let off = if h > 0.01 { theme::lerp_color(off_base, theme::nuvia::DREAM_LILAC, 0.2 * h) } else { off_base };
    let ink = theme::with_alpha(theme::nuvia::INK, fade);
    ui.painter().rect_filled(rect, 13.0, theme::with_alpha(theme::lerp_color(off, accent, t), fade));
    ui.painter().rect_stroke(rect, 13.0, egui::Stroke::new(1.5, ink), egui::StrokeKind::Inside);
    let knob = pos2(egui::lerp(rect.left() + 13.0..=rect.right() - 13.0, t), rect.center().y);
    ui.painter().circle_filled(knob, 9.5, theme::with_alpha(Color32::WHITE, fade));
    ui.painter().circle_stroke(knob, 9.5, egui::Stroke::new(1.4, ink));
    if resp.has_focus() {
        theme::focus_ring(ui.painter(), rect, 13.0);
    }
    resp
}

/// Whole seconds on a track like the volume slider's, with the ends labelled and the
/// value beside it: click or drag to set (scrolling over it scrolls the page).
fn seconds_slider(ui: &mut Ui, v: &mut u32, range: std::ops::RangeInclusive<u32>, name: &str) -> egui::Response {
    let (lo, hi) = (*range.start(), *range.end());
    let label = |ui: &mut Ui, text: String, w: f32, font: egui::FontId, color: Color32| {
        let (rect, _) = ui.allocate_exact_size(vec2(w, 26.0), Sense::hover());
        let g = widgets::galley(ui, &text, font, color, w);
        ui.painter().galley(pos2(rect.right() - g.size().x, rect.center().y - g.size().y / 2.0), g, color);
    };
    let rtl = ui.layout().main_dir() == egui::Direction::RightToLeft;
    label(ui, format!("{v} s"), 34.0, theme::semibold(13.0), theme::text());
    ui.add_space(6.0);
    label(ui, format!("{} s", if rtl { hi } else { lo }), 26.0, theme::regular(12.0), theme::text_dim());
    let slider_w = (ui.available_width() - 120.0).clamp(80.0, 170.0);
    let (rect, mut resp) = ui.allocate_exact_size(vec2(slider_w, 26.0), Sense::click_and_drag());
    label(ui, format!("{} s", if rtl { lo } else { hi }), 26.0, theme::regular(12.0), theme::text_dim());
    let track = Rect::from_center_size(rect.center(), vec2(rect.width() - 16.0, 4.0));
    let old = *v;
    if let Some(p) = resp.interact_pointer_pos()
        && (resp.dragged() || resp.clicked())
    {
        let t = ((p.x - track.left()) / track.width()).clamp(0.0, 1.0);
        *v = (lo as f32 + t * (hi - lo) as f32).round() as u32;
    }
    if *v != old {
        resp.mark_changed();
    }
    let value = *v;
    resp.widget_info(|| egui::WidgetInfo::slider(ui.is_enabled(), value as f64, name));
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered() || resp.dragged(), 0.12);
    let accent = ui.ctx().data(|d| d.get_temp::<Color32>(egui::Id::unique("accent"))).unwrap_or(theme::RED);
    let t = (value - lo) as f32 / (hi - lo) as f32;
    let knob = pos2(egui::lerp(track.left()..=track.right(), t), track.center().y);
    let track_bg = if theme::is_dark() { Color32::from_rgb(56, 52, 74) } else { theme::nuvia::BG_GRID };
    ui.painter().rect_filled(track, 2.0, track_bg);
    ui.painter().rect_filled(Rect::from_min_max(track.min, pos2(knob.x, track.max.y)), 2.0, accent);
    ui.painter().circle_filled(knob, 7.0 + h, Color32::WHITE);
    ui.painter().circle_stroke(knob, 7.0 + h, egui::Stroke::new(1.4, theme::nuvia::INK));
    if resp.has_focus() {
        theme::focus_ring(ui.painter(), rect, 8.0);
    }
    resp
}

/// Draw a key cap whose right edge is at `right`; returns its left edge.
fn keycap(ui: &Ui, right: egui::Pos2, key: &str) -> f32 {
    let g = widgets::galley(ui, key, theme::semibold(12.5), theme::text(), 200.0);
    let size = vec2((g.size().x + 18.0).max(30.0), 26.0);
    let rect = Rect::from_min_size(pos2(right.x - size.x, right.y - size.y / 2.0), size);
    theme::nuvia::paint_card(ui.painter(), rect, 7.0, theme::surface_fill(), theme::nuvia::INK, 1.4, vec2(1.5, 1.5), theme::nuvia::INK);
    ui.painter().galley(rect.center() - g.size() / 2.0, g, theme::text());
    rect.left()
}

