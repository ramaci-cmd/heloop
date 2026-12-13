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

pub fn page(app: &mut App, ui: &mut Ui, now: f64) {
    let t = theme::ease_out(((now - app.page_changed) / 0.32) as f32);
    if t < 1.0 {
        // The fade-in finishes even when nothing else is drawing frames.
        ui.ctx().request_repaint();
    }
    ui.set_opacity(0.15 + 0.85 * t);
    let page = app.page.clone();
    if page == Page::Settings {
        super::settings::page(app, ui, now);
        return;
    }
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
    let scroll_in = widgets::capture_scroll_input(ui);
    let mut first_shape = egui::layers::ShapeIdx(0);
    let mut last_shape = egui::layers::ShapeIdx(0);
    let out = area.show(ui, |ui| {
        first_shape = widgets::next_shape_idx(ui);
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
            Page::Settings => unreachable!("handled before outer ScrollArea"),
            Page::Transfer => super::transfer::page(app, ui, now),
            Page::Jam => super::jam::page(app, ui),
        }
        // Room to scroll the last rows clear of the player bar / bottom nav.
        let pad = if super::shell::is_mobile(ui.ctx()) { 136.0 } else { app.bar_height() + 30.0 };
        ui.add_space(pad);
        last_shape = widgets::next_shape_idx(ui);
    });
    widgets::rubber_band_y(ui, &out, scroll_in, first_shape, last_shape);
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
        let t = super::motion::popup_in(ui, ("load-failed", &app.page));
        ui.scope(|ui| {
            ui.multiply_opacity(t);
            ui.add_space(40.0);
            ui.label(RichText::new("Couldn't load this page").color(theme::text_dim()));
            ui.add_space(12.0);
            if pill(ui, "Try again", None, false).clicked() {
                app.refresh();
            }
        });
    } else {
        widgets::skeleton(ui, now, rows, card);
    }
}

/// A Nuvia empty-state card with an optional recovery pill button.
fn empty_state(ui: &mut Ui, title: &str, desc: &str, action: Option<(&str, Option<char>)>) -> bool {
    let t = super::motion::popup_in(ui, ("empty-state", title));
    let w = ui.available_width().min(500.0);
    let inner_w = (w - 36.0).max(160.0);
    let title_g = widgets::galley(ui, title, theme::bold(17.0), theme::text(), inner_w);
    let desc_g = widgets::galley_wrapped(ui, desc, theme::regular(13.5), theme::text_dim(), inner_w, 3);
    let mut act = false;
    let h = 36.0 + title_g.size().y + 6.0 + desc_g.size().y + if action.is_some() { 50.0 } else { 0.0 };
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let draw = rect.translate(vec2(0.0, if super::motion::decorative_enabled() { 8.0 * (1.0 - t) } else { 0.0 }));
    theme::nuvia::paint_card(
        ui.painter(),
        draw,
        theme::nuvia::RADIUS_CARD,
        theme::with_alpha(theme::surface_fill(), t),
        theme::with_alpha(theme::nuvia::INK, t),
        theme::nuvia::BORDER_CARD,
        theme::nuvia::SHADOW_CARD,
        theme::with_alpha(theme::nuvia::INK, t),
    );
    let x = draw.left() + 18.0;
    let y = draw.top() + 18.0;
    ui.painter().galley(pos2(x, y), title_g.clone(), theme::with_alpha(theme::text(), t));
    ui.painter().galley(pos2(x, y + title_g.size().y + 6.0), desc_g.clone(), theme::with_alpha(theme::text_dim(), t));
    if let Some((label, glyph)) = action {
        let btn_rect = Rect::from_min_max(pos2(x, y + title_g.size().y + 6.0 + desc_g.size().y + 12.0), pos2(draw.right() - 18.0, draw.bottom() - 14.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(btn_rect));
        child.multiply_opacity(t);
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
    let base_bg = theme::lerp_color(theme::surface_fill(), theme::nuvia::DREAM_LILAC, 0.25 * h);
    let bg = super::motion::hover_tint(ui.ctx(), resp.id.with("act"), active, base_bg, theme::nuvia::DREAM_LILAC, super::motion::DUR_MICRO);
    let fade = if enabled { 1.0 } else { 0.42 };
    let (p_off, off) = super::motion::press_offset(ui.ctx(), resp.id, pressed, vec2(1.8 + 0.4 * h, 1.8 + 0.4 * h), vec2(0.8, 0.8));
    theme::nuvia::paint_circle(ui.painter(), rect.center() + p_off, 18.0, theme::with_alpha(bg, fade), theme::with_alpha(theme::nuvia::INK, fade), 1.5, off, theme::with_alpha(theme::nuvia::INK, fade));
    super::motion::focus_ring_fade(ui.ctx(), resp.id, ui.painter(), rect, 19.0, resp.has_focus(), false);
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
    let playing = active == Some(true);
    let can_play = active.is_some() || !tracks.is_empty();
    let morph = theme::anim_bool(ui.ctx(), ui.scope_id().with("play-pill-morph"), playing, super::motion::DUR_MICRO);
    let enabled = ui.is_enabled() && can_play;
    let text_play = ui.painter().layout_no_wrap("Play".to_owned(), theme::semibold(14.0), Color32::PLACEHOLDER);
    let text_pause = ui.painter().layout_no_wrap("Pause".to_owned(), theme::semibold(14.0), Color32::PLACEHOLDER);
    let fixed_w = text_play.size().x.max(text_pause.size().x) + 24.0 + 36.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(fixed_w, 38.0), if enabled { Sense::click() } else { Sense::hover() });
    let resp = widgets::named(resp, if playing { "Pause" } else { "Play" })
        .on_hover_cursor(if enabled { egui::CursorIcon::PointingHand } else { egui::CursorIcon::NotAllowed });
    let h = if enabled { theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), super::motion::DUR_MICRO) } else { 0.0 };
    let (p_off, s_off) = super::motion::press_offset(
        ui.ctx(),
        resp.id,
        enabled && resp.is_pointer_button_down_on(),
        theme::nuvia::SHADOW_BUTTON + (theme::nuvia::SHADOW_HOVER - theme::nuvia::SHADOW_BUTTON) * h,
        theme::nuvia::PRESS_OFFSET,
    );
    let draw = rect.translate(p_off);
    let fade = if enabled { 1.0 } else { super::motion::DISABLED_ALPHA };
    let fill = theme::lerp_color(theme::nuvia::LIME_BLOOM, theme::nuvia::DREAM_LILAC, h * 0.35);
    let fg = theme::with_alpha(theme::contrast_ink(fill), fade);
    theme::nuvia::paint_pill(ui.painter(), draw, theme::with_alpha(fill, fade), theme::with_alpha(theme::nuvia::INK, fade), theme::nuvia::BORDER_BUTTON, s_off, theme::with_alpha(theme::nuvia::INK, fade));
    super::motion::focus_ring_fade(ui.ctx(), resp.id, ui.painter(), draw, draw.height() / 2.0, resp.has_focus(), false);
    if morph < 0.99 {
        let a = 1.0 - morph;
        widgets::icon_at(ui, pos2(draw.left() + 26.0, draw.center().y), icon::PLAY, 17.0, theme::with_alpha(fg, a));
        ui.painter().galley(pos2(draw.left() + 42.0, draw.center().y - text_play.size().y / 2.0), text_play, theme::with_alpha(fg, a));
    }
    if morph > 0.01 {
        widgets::icon_at(ui, pos2(draw.left() + 26.0, draw.center().y), icon::PAUSE, 17.0, theme::with_alpha(fg, morph));
        ui.painter().galley(pos2(draw.left() + 42.0, draw.center().y - text_pause.size().y / 2.0), text_pause, theme::with_alpha(fg, morph));
    }
    let clicked = enabled && resp.clicked();
    if clicked {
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
    let t = theme::anim_bool(ui.ctx(), ("select-pill", page), on, super::motion::DUR_MICRO);
    let text_sel = ui.painter().layout_no_wrap("Select".to_owned(), theme::semibold(14.0), Color32::PLACEHOLDER);
    let text_done = ui.painter().layout_no_wrap("Done".to_owned(), theme::semibold(14.0), Color32::PLACEHOLDER);
    let fixed_w = text_sel.size().x.max(text_done.size().x) + 24.0 + 36.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(fixed_w, 38.0), Sense::click());
    let resp = widgets::named(resp, if on { "Done" } else { "Select" }).on_hover_cursor(egui::CursorIcon::PointingHand);
    let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), super::motion::DUR_MICRO);
    let (p_off, s_off) = super::motion::press_offset(
        ui.ctx(),
        resp.id,
        resp.is_pointer_button_down_on(),
        theme::nuvia::SHADOW_BUTTON + (theme::nuvia::SHADOW_HOVER - theme::nuvia::SHADOW_BUTTON) * h,
        theme::nuvia::PRESS_OFFSET,
    );
    let draw = rect.translate(p_off);
    let hover_bg = if theme::light() { theme::nuvia::SURFACE_MUTED } else { Color32::from_rgb(48, 44, 64) };
    let base_fill = theme::lerp_color(theme::surface_fill(), hover_bg, h);
    let fill = theme::lerp_color(base_fill, theme::nuvia::DREAM_LILAC, t);
    let fg = theme::lerp_color(theme::text(), theme::nuvia::INK, t);
    theme::nuvia::paint_pill(ui.painter(), draw, fill, theme::nuvia::INK, theme::nuvia::BORDER_BUTTON, s_off, theme::nuvia::INK);
    super::motion::focus_ring_fade(ui.ctx(), resp.id, ui.painter(), draw, draw.height() / 2.0, resp.has_focus(), false);
    widgets::icon_at(ui, pos2(draw.left() + 26.0, draw.center().y), icon::LIST_CHECKS, 17.0, fg);
    if t < 0.99 {
        ui.painter().galley(pos2(draw.left() + 42.0, draw.center().y - text_sel.size().y / 2.0), text_sel, theme::with_alpha(fg, 1.0 - t));
    }
    if t > 0.01 {
        ui.painter().galley(pos2(draw.left() + 42.0, draw.center().y - text_done.size().y / 2.0), text_done, theme::with_alpha(fg, t));
    }
    if resp.clicked() {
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
        let _ = super::motion::modal_in_out(ctx, "selection-bar", false);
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
    let sbt = super::motion::modal_in_out(ctx, "selection-bar", true);
    let has_player = app.current().is_some() || app.shown().is_some();
    let bottom_offset = if is_mob {
        if has_player { 134.0 } else { 76.0 }
    } else if has_player {
        app.bar_height() + 14.0
    } else {
        18.0
    };
    let y_slide = if super::motion::decorative_enabled() { super::motion::SLIDE_RISE_PX * (1.0 - sbt) } else { 0.0 };
    egui::Area::new(egui::Id::unique("selection-bar"))
        .order(egui::Order::Foreground)
        .pivot(Align2::CENTER_BOTTOM)
        .fixed_pos(pos2(area.center().x, area.bottom() - bottom_offset + y_slide))
        .show(ctx, |ui| {
            ui.multiply_opacity(sbt);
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
    let mut chip_act = None;
    if let Some(h) = &app.home
        && !h.chips.is_empty()
    {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            for c in &h.chips {
                if widgets::chip(ui, &c.title, c.selected).clicked() {
                    chip_act = Some(if c.selected { None } else { c.params.clone() });
                }
            }
        });
        ui.add_space(14.0);
    }
    if let Some(params) = chip_act {
        app.actions.push(Action::HomeChip(params));
    }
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
            ui.multiply_opacity(super::motion::popup_in(ui, resp.id.with("ctx")));
            ui.set_min_width(200.0);
            if widgets::menu_action(ui, Some(icon::TRASH_2), "Remove from Recently Searched") {
                remove = Some(i);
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
        let ph = theme::anim_bool(ui.ctx(), p.id.with("h"), p.hovered(), super::motion::DUR_MICRO);
        let (p_off, p_shadow) = super::motion::press_offset(ui.ctx(), p.id, p.is_pointer_button_down_on(), vec2(2.5, 2.5), vec2(1.4, 1.4));
        let draw_pc = pc + p_off;
        let pr_r = 24.0 + if super::motion::decorative_enabled() { 1.5 * ph } else { 0.0 };
        theme::nuvia::paint_circle(ui.painter(), draw_pc, pr_r, theme::nuvia::LIME_BLOOM, theme::nuvia::INK, 1.8, p_shadow, theme::nuvia::INK);
        super::motion::focus_ring_fade(ui.ctx(), p.id, ui.painter(), Rect::from_center_size(draw_pc, Vec2::splat(pr_r * 2.0)), pr_r, p.has_focus(), false);
        let morph = theme::anim_bool(ui.ctx(), p.id.with("morph"), playing, super::motion::DUR_MICRO);
        if morph < 0.99 {
            widgets::play_triangle(ui, draw_pc + vec2(1.5, 0.0), 10.0, theme::with_alpha(theme::nuvia::INK, 1.0 - morph));
        }
        if morph > 0.01 {
            widgets::pause_bars(ui, draw_pc, 10.0, theme::with_alpha(theme::nuvia::INK, morph));
        }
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
                ui.multiply_opacity(super::motion::popup_in(ui, more.id));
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
    let coll_search_open = app.coll_search.as_ref().is_some_and(|(fid, _)| fid == id);
    let mut dismiss_search = false;
    if coll_search_open {
        let (_, query) = app.coll_search.as_mut().unwrap();
        let st = super::motion::popup_in(ui, ("coll-search", id));
        ui.scope(|ui| {
            ui.multiply_opacity(st);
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
            super::motion::focus_ring_fade(ui.ctx(), edit.id, ui.painter(), rect, 20.0, edit.has_focus(), false);
            let mut clear_clicked = false;
            if clearable {
                let x = Rect::from_center_size(pos2(rect.right() - 20.0, rect.center().y), Vec2::splat(30.0));
                let resp = named(ui.interact(x, ui.scope_id().with("coll-clear"), Sense::click()), "Clear search").on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Clear filter");
                let x_col = super::motion::hover_tint(ui.ctx(), resp.id, resp.hovered(), theme::text_dim(), theme::text(), super::motion::DUR_MICRO);
                widgets::icon_at(ui, x.center(), icon::X, 14.0, x_col);
                super::motion::focus_ring_fade(ui.ctx(), resp.id, ui.painter(), x, 15.0, resp.has_focus(), false);
                if resp.clicked() {
                    query.clear();
                    edit.request_focus();
                    clear_clicked = true;
                }
            }
            if toggle_search {
                edit.request_focus();
            } else if !clear_clicked && !edit.has_focus() && query.is_empty() {
                dismiss_search = true;
            }
            ui.add_space(18.0);
        });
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
                let sig_t = super::motion::popup_in(ui, ("artist-sig", id));
                let tex_size = tex.size_vec2();
                let aspect = tex_size.x / tex_size.y.max(1.0);
                let mut size = vec2(96.0 * aspect, 96.0);
                let max_w = (w * 0.42).min(340.0);
                if size.x > max_w {
                    size = vec2(max_w, max_w / aspect);
                }
                let rect = Rect::from_min_size(pos2(base.x, base.y - 40.0 - size.y), size);
                ui.painter().text(pos2(base.x, rect.top() - 8.0), Align2::LEFT_BOTTOM, format!("Signed by {name}"), theme::regular(12.0), Color32::from_white_alpha((199.0 * sig_t) as u8));
                let tex = egui::load::SizedTexture::from_handle(tex);
                egui::Image::from_texture(tex).tint(Color32::from_white_alpha((255.0 * sig_t) as u8)).uv(Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))).paint_at(ui, rect);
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
    ui.add_space(12.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(10.0, 8.0);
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
    ui.add_space(12.0);
    if !app.logged_in && tab != LibTab::History {
        ui.label(RichText::new("Sign in to see your playlists, liked songs and uploads. Your local listening history is always available in History.").color(theme::text_dim()));
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            let label = if app.spotify_signing_in { "Connecting to Spotify…" } else { "Sign in with Spotify" };
            if ui.add_enabled_ui(!app.spotify_signing_in, |ui| pill(ui, label, Some(icon::CIRCLE_USER), true)).inner.clicked() {
                app.start_sign_in(ui.ctx());
            }
            if app.spotify_signing_in && pill(ui, "Cancel", None, false).clicked() {
                app.cancel_spotify_sign_in();
            }
            if pill(ui, "Open History", Some(icon::HISTORY), false).clicked() {
                app.page = Page::Library(LibTab::History);
                app.page_loaded();
            }
        });
        return;
    }
    let card_w = feed_tile(ui, true);
    let page_t = app.page_changed;
    let avail_w = ui.available_width();
    let gap = 14.0;
    let cols = ((avail_w + gap) / (card_w + gap)).floor().max(1.0) as usize;
    let grid = move |ui: &mut Ui, cards: &[Card], acts: &mut Vec<Action>| {
        for (row_idx, row) in cards.chunks(cols).enumerate() {
            if row_idx > 0 {
                ui.add_space(18.0);
            }
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (col_idx, c) in row.iter().enumerate() {
                    let idx = row_idx * cols + col_idx;
                    let (alpha, _) = super::motion::stagger_in(ui.ctx(), page_t, now, idx);
                    ui.scope(|ui| {
                        ui.multiply_opacity(alpha);
                        card(ui, c, card_w, false, acts);
                    });
                }
            });
        }
    };
    let rows = Rows::new(app, now);
    let plain = |_: usize, _: &Track| None;
    match tab {
        LibTab::History => {
            history_tab(app, ui, now, &rows, &plain);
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

fn fmt_duration_human(total_secs: u64) -> String {
    let h = total_secs / 3600;
    let m = (total_secs % 3600) / 60;
    let s = total_secs % 60;
    if h > 0 {
        format!("{h}h {m}m")
    } else if m > 0 {
        format!("{m}m {s}s")
    } else {
        format!("{s}s")
    }
}

fn fmt_clock_u32(secs: u32) -> String {
    let m = secs / 60;
    let s = secs % 60;
    format!("{m}:{s:02}")
}

fn month_label(year: i32, month: u8) -> String {
    const NAMES: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun",
        "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let name = NAMES.get(month.saturating_sub(1) as usize).copied().unwrap_or("?");
    format!("{name} {year}")
}

fn history_thumbs(provider: &str, track_id: &str, thumb_url: Option<&str>) -> Vec<crate::model::Thumb> {
    let url = thumb_url
        .map(str::trim)
        .filter(|u| !u.is_empty())
        .map(|u| crate::model::sized(u, 120))
        .or_else(|| {
            (provider == "ytmusic" && crate::local_data::is_yt_video_id(track_id))
                .then(|| format!("https://i.ytimg.com/vi_webp/{track_id}/mqdefault.webp"))
        });
    url.map(|u| vec![crate::model::Thumb::from_history_url(u)])
        .unwrap_or_default()
}

fn record_to_track(rec: &crate::local_data::ListeningRecord) -> Track {
    let thumbs = history_thumbs(&rec.provider, &rec.track_id, rec.thumb_url.as_deref());
    let artists = rec
        .artist
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|name| vec![crate::model::Link { name: name.to_owned(), id: None }])
        .unwrap_or_default();
    let album = rec
        .album
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|name| crate::model::Link { name: name.to_owned(), id: None });
    Track {
        id: rec.track_id.clone(),
        title: rec
            .title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&rec.track_id)
            .to_owned(),
        artists,
        album,
        duration: rec.duration_secs,
        thumbs,
        track_nr: None,
        plays: None,
        music_video: false,
    }
}

fn stat_to_track(st: &crate::local_data::TrackStat) -> Track {
    let thumbs = history_thumbs(&st.provider, &st.track_id, st.thumb_url.as_deref());
    let artists = (!st.artist.trim().is_empty())
        .then(|| vec![crate::model::Link { name: st.artist.trim().to_owned(), id: None }])
        .unwrap_or_default();
    let album = st
        .album
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|name| crate::model::Link { name: name.to_owned(), id: None });
    Track {
        id: st.track_id.clone(),
        title: st.title.clone(),
        artists,
        album,
        duration: st.duration_secs,
        thumbs,
        track_nr: None,
        plays: None,
        music_video: false,
    }
}

fn draw_nuvia_badge(
    ui: &mut Ui,
    text: &str,
    fill: Color32,
    fg: Color32,
) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(text.to_owned(), theme::semibold(11.5), fg);
    let size = vec2(galley.size().x + 16.0, 24.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    theme::nuvia::paint_pill(
        ui.painter(),
        rect,
        fill,
        theme::nuvia::INK,
        theme::nuvia::BORDER_BADGE,
        theme::nuvia::SHADOW_BADGE,
        theme::nuvia::INK,
    );
    ui.painter().galley(
        pos2(rect.left() + 8.0, rect.center().y - galley.size().y / 2.0),
        galley,
        fg,
    );
    resp
}

fn draw_metric_tile(
    ui: &mut Ui,
    width: f32,
    height: f32,
    label: &str,
    value: &str,
    sub: Option<&str>,
    accent_fill: Color32,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    theme::nuvia::paint_card(
        ui.painter(),
        rect,
        14.0,
        accent_fill,
        theme::nuvia::INK,
        theme::nuvia::BORDER_BADGE,
        theme::nuvia::SHADOW_BUTTON,
        theme::nuvia::INK,
    );
    let fg = theme::nuvia::INK;
    let fg_dim = Color32::from_rgb(48, 46, 62);
    let lbl_g = ui.painter().layout_no_wrap(label.to_owned(), theme::semibold(11.5), fg_dim);
    ui.painter().galley(pos2(rect.left() + 14.0, rect.top() + 12.0), lbl_g, fg_dim);

    let val_g = ui.painter().layout(value.to_owned(), theme::semibold(21.0), fg, (width - 28.0).max(60.0));
    ui.painter().galley(pos2(rect.left() + 14.0, rect.top() + 30.0), val_g, fg);

    if let Some(sub_txt) = sub {
        let sub_g = ui.painter().layout(sub_txt.to_owned(), theme::regular(11.5), fg_dim, (width - 28.0).max(60.0));
        ui.painter().galley(pos2(rect.left() + 14.0, rect.bottom() - 24.0), sub_g, fg_dim);
    }
}

fn history_tab(
    app: &mut App,
    ui: &mut Ui,
    now: f64,
    rows: &Rows,
    plain: &impl Fn(usize, &Track) -> Option<usize>,
) {
    use super::{HistoryFilter, HistorySource};
    use crate::local_data::HistoryScope;

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        if chip(
            ui,
            "heloop Only",
            app.history_source == HistorySource::Local && app.history_scope == HistoryScope::HeloopOnly,
        )
        .clicked()
        {
            app.history_source = HistorySource::Local;
            app.history_scope = HistoryScope::HeloopOnly;
        }
        if chip(
            ui,
            "Combined (heloop + Spotify)",
            app.history_source == HistorySource::Local && app.history_scope == HistoryScope::Combined,
        )
        .clicked()
        {
            app.history_source = HistorySource::Local;
            app.history_scope = HistoryScope::Combined;
        }
        if app.logged_in
            && chip(ui, "YTM Account", app.history_source == HistorySource::Account).clicked()
        {
            app.history_source = HistorySource::Account;
            app.page_loaded();
        }
        if app.spotify_logged_in || app.logged_in {
            let sync_label = if app.spotify_sync.busy { "Syncing…" } else { "Sync Now" };
            let sync_tip = if app.spotify_sync.busy {
                "Syncing listening history…"
            } else if let Some(err) = &app.spotify_sync.error {
                err.as_str()
            } else if app.spotify_sync.needs_reauth {
                "Spotify needs re-authorization in Settings to sync recently played tracks."
            } else if !app.spotify_logged_in && app.logged_in {
                "Refresh YouTube Music account history (sign in to Spotify in Settings to sync Spotify plays)."
            } else {
                "Sync recently played tracks from Spotify"
            };
            if ui
                .add_enabled_ui(!app.spotify_sync.busy, |ui| pill(ui, sync_label, None, false))
                .inner
                .on_hover_text(sync_tip)
                .clicked()
            {
                app.trigger_manual_remote_sync(now);
            }
        }
    });
    if app.spotify_sync.needs_reauth || app.spotify_sync.error.is_some() {
        ui.add_space(8.0);
        let banner_msg = app
            .spotify_sync
            .error
            .as_deref()
            .unwrap_or("Spotify needs re-authorization in Settings to grant 'user-read-recently-played' for sync.");
        let mut retry_sync = false;
        egui::Frame::NONE
            .fill(theme::nuvia::GOLDEN_BLUSH)
            .corner_radius(12.0)
            .stroke(egui::Stroke::new(theme::nuvia::BORDER_BADGE, theme::nuvia::INK))
            .shadow(egui::Shadow {
                offset: [2, 2],
                blur: 0,
                spread: 0,
                color: theme::nuvia::INK,
            })
            .inner_margin(egui::Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(10.0, 6.0);
                    ui.label(
                        RichText::new(banner_msg)
                            .font(theme::semibold(12.5))
                            .color(theme::nuvia::INK),
                    );
                    if app.spotify_sync.needs_reauth {
                        if pill(ui, "Open Settings", None, false).clicked() {
                            app.actions.push(Action::Go(Page::Settings));
                        }
                    } else if !app.spotify_sync.busy && pill(ui, "Retry", None, false).clicked() {
                        retry_sync = true;
                    }
                });
            });
        if retry_sync {
            app.trigger_manual_remote_sync(now);
        }
    } else if app.spotify_sync.possible_gap {
        ui.add_space(6.0);
        ui.label(
            RichText::new("50 latest Spotify plays synced with no overlap: older plays between sessions may have been missed.")
                .font(theme::regular(12.0))
                .color(theme::text_dim()),
        );
    }
    ui.add_space(12.0);

    if app.history_source == HistorySource::Account {
        if app.history.is_none() {
            placeholder(app, ui, now, 1, 48.0);
            return;
        }
        let Some(h) = &app.history else { return };
        if h.is_empty() {
            if empty_state(ui, "No account history yet", "Songs you play while signed in will show up here.", Some(("Browse Home", Some(icon::HOUSE)))) {
                app.actions.push(Action::Go(Page::Home));
            }
        } else {
            list(ui, rows, &app.liked, h, true, plain, ListCtx { sel: &mut app.selection, page: &app.page, own: false }, &mut app.actions);
        }
        return;
    }

    let now_unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    let offset = app.history_offset_secs;
    // Backfill title/artist/thumbnail for any legacy or ID-only YouTube Music records.
    if !app.history_meta_busy {
        let missing_ids = super::collect_missing_history_meta(&app.local_data.history, &mut app.history_meta_requested);
        if !missing_ids.is_empty() {
            app.history_meta_busy = true;
            app.backend.request(crate::backend::Req::ResolveHistoryMeta(missing_ids));
        }
    }
    let months = crate::local_data::available_months(&app.local_data.history, offset, now_unix);
    let selected_month = app
        .history_month
        .filter(|m| months.contains(m))
        .or_else(|| months.first().copied())
        .unwrap_or((2026, 12));
    app.history_month = Some(selected_month);
    let month_idx = months.iter().position(|&m| m == selected_month).unwrap_or(0);
    let report = crate::local_data::monthly_report_scoped(
        &app.local_data.history,
        selected_month.0,
        selected_month.1,
        offset,
        app.history_scope,
    );

    // Monthly Report Hero Card (Nuvia Neobrutalism: surface + thick INK border + 3.5px hard shadow)
    let avail_w = ui.available_width();
    let pad = 18.0;
    let card_surface = theme::surface_fill();
    let muted_surface = if theme::light() {
        theme::nuvia::SURFACE_MUTED
    } else {
        theme::nuvia::SURFACE_MUTED_DARK
    };
    let resp_card = egui::Frame::NONE
        .fill(card_surface)
        .corner_radius(theme::nuvia::RADIUS_CARD)
        .stroke(egui::Stroke::new(theme::nuvia::BORDER_CARD, theme::nuvia::INK))
        .shadow(egui::Shadow {
            offset: [3, 4],
            blur: 0,
            spread: 0,
            color: theme::nuvia::INK,
        })
        .inner_margin(egui::Margin::same(pad as i8))
        .show(ui, |ui| {
            ui.set_width((avail_w - pad * 2.0 - 6.0).max(220.0));
            ui.horizontal(|ui| {
                if ui.add_enabled_ui(month_idx + 1 < months.len(), |ui| {
                    pill(ui, "<", None, false)
                }).inner.clicked() {
                    app.history_month = Some(months[month_idx + 1]);
                }
                ui.label(
                    RichText::new(month_label(selected_month.0, selected_month.1))
                        .font(theme::semibold(18.0))
                        .color(theme::text()),
                );
                if ui.add_enabled_ui(month_idx > 0, |ui| {
                    pill(ui, ">", None, false)
                }).inner.clicked() {
                    app.history_month = Some(months[month_idx - 1]);
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    #[cfg(not(target_os = "android"))]
                    {
                        if !app.local_data.history.is_empty() && pill(ui, "CSV", None, false).clicked() {
                            if let Some(path) = rfd::FileDialog::new()
                                .set_file_name("heloop_history.csv")
                                .add_filter("CSV", &["csv"])
                                .save_file()
                            {
                                let csv = crate::local_data::export_history_csv(&app.local_data.history);
                                match std::fs::write(&path, csv) {
                                    Ok(()) => app.toast("Exported history to CSV"),
                                    Err(e) => app.toast(format!("Export failed: {e}")),
                                }
                            }
                        }
                        if !app.local_data.history.is_empty() && pill(ui, "JSON", None, false).clicked() {
                            if let Some(path) = rfd::FileDialog::new()
                                .set_file_name("heloop_history.json")
                                .add_filter("JSON", &["json"])
                                .save_file()
                            {
                                match crate::local_data::export_history_json(&app.local_data.history)
                                    .and_then(|j| std::fs::write(&path, j).map_err(|e| crate::local_data::StoreError::Io(e.to_string())))
                                {
                                    Ok(()) => app.toast("Exported history to JSON"),
                                    Err(e) => app.toast(format!("Export failed: {e}")),
                                }
                            }
                        }
                    }
                    if !report.top_tracks.is_empty() {
                        let label = if app.logged_in { "Save Top 20" } else { "Play Top 20" };
                        if pill(ui, label, Some(icon::PLAY), true).clicked() {
                            let tracks: Vec<Track> = report.top_tracks.iter().map(stat_to_track).collect();
                            if app.logged_in {
                                app.actions.push(Action::NewPlaylist(tracks));
                            } else {
                                app.actions.push(Action::Play(tracks, 0));
                            }
                        }
                    }
                    let ins_label = if app.history_insights_open { "Hide Insights" } else { "Insights" };
                    if chip(ui, ins_label, app.history_insights_open).clicked() {
                        app.history_insights_open = !app.history_insights_open;
                    }
                });
            });

            ui.add_space(14.0);

            // 4 Nuvia Pastel Bento Tiles
            let inner_w = ui.available_width();
            let cols = if inner_w >= 680.0 { 4 } else if inner_w >= 380.0 { 2 } else { 1 };
            let gap = 12.0;
            let tile_w = ((inner_w - gap * (cols as f32 - 1.0)) / cols as f32).max(140.0);
            let tile_h = 84.0;

            let is_est = app.history_scope == HistoryScope::Combined && report.external_seconds > 0;
            let time_label = if is_est {
                format!("≈ {}", fmt_duration_human(report.total_seconds))
            } else {
                fmt_duration_human(report.total_seconds)
            };
            let delta_sub = if report.prev_month_seconds > 0 {
                let diff = report.total_seconds as i64 - report.prev_month_seconds as i64;
                let sign = if diff >= 0 { "+" } else { "-" };
                Some(format!("{sign}{} vs prev month", fmt_duration_human(diff.unsigned_abs())))
            } else {
                Some(if is_est { "Estimated mix".into() } else { "Verified local".into() })
            };
            let persona_sub = report
                .peak_hour
                .map(|h| format!("{} · {h:02}:00", report.listening_persona()))
                .unwrap_or_else(|| format!("{} active days", report.active_days));

            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(gap, gap);
                draw_metric_tile(
                    ui,
                    tile_w,
                    tile_h,
                    "LISTENING TIME",
                    &time_label,
                    delta_sub.as_deref(),
                    theme::nuvia::DREAM_LILAC,
                );
                draw_metric_tile(
                    ui,
                    tile_w,
                    tile_h,
                    "FULL PLAYS (1)",
                    &report.full_plays.to_string(),
                    Some("Completed >= 50%"),
                    theme::nuvia::LIME_BLOOM,
                );
                draw_metric_tile(
                    ui,
                    tile_w,
                    tile_h,
                    "PARTIAL (>3s)",
                    &report.partial_plays.to_string(),
                    Some("Skips <= 3s ignored"),
                    theme::nuvia::GOLDEN_BLUSH,
                );
                draw_metric_tile(
                    ui,
                    tile_w,
                    tile_h,
                    "STREAK & PERSONA",
                    &format!("{}d streak", report.longest_streak_days),
                    Some(&persona_sub),
                    theme::nuvia::COTTON_CANDY,
                );
            });

            // Combined Mix Ratio Bar (when Combined mode has external plays or YTM info)
            if app.history_scope == HistoryScope::Combined && (report.external_seconds > 0 || app.history.is_some()) {
                ui.add_space(14.0);
                let total = report.total_seconds.max(1);
                let heloop_pct = (report.heloop_seconds * 100) / total;
                let ext_pct = 100 - heloop_pct;

                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "Mix: heloop {} ({heloop_pct}%)  ·  ≈ Spotify {} ({ext_pct}% External)",
                            fmt_duration_human(report.heloop_seconds),
                            fmt_duration_human(report.external_seconds),
                        ))
                        .font(theme::semibold(12.5))
                        .color(theme::text()),
                    );
                });
                ui.add_space(6.0);
                let (bar_rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 12.0), Sense::hover());
                let split_x = bar_rect.left() + bar_rect.width() * (heloop_pct as f32 / 100.0);
                ui.painter().rect_filled(bar_rect, 6.0, theme::nuvia::SKY_DRIFT);
                if heloop_pct > 0 {
                    let left_r = Rect::from_min_max(bar_rect.min, pos2(split_x, bar_rect.bottom()));
                    ui.painter().rect_filled(left_r, 6.0, theme::nuvia::DREAM_LILAC);
                }
                ui.painter().rect_stroke(bar_rect, 6.0, egui::Stroke::new(1.4, theme::nuvia::INK), egui::StrokeKind::Inside);

                if let Some(ytm_list) = &app.history {
                    let ytm_n = ytm_list.len();
                    let total_items = report.heloop_plays + report.external_plays + ytm_n as u32;
                    if total_items > 0 {
                        let h_p = (report.heloop_plays * 100) / total_items;
                        let s_p = (report.external_plays * 100) / total_items;
                        let y_p = 100u32.saturating_sub(h_p + s_p);
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(format!(
                                "Play count share: heloop {} ({h_p}%) · ≈ Spotify {} ({s_p}%) · YTM {} ({y_p}%)",
                                report.heloop_plays, report.external_plays, ytm_n
                            ))
                            .font(theme::regular(11.5))
                            .color(theme::text_dim()),
                        );
                    }
                }
            }

            // Collapsible Insights Grid
            if app.history_insights_open
                && (!report.top_tracks.is_empty()
                    || !report.top_artists.is_empty()
                    || !report.true_favorites.is_empty()
                    || !report.frequently_skipped.is_empty())
            {
                ui.add_space(14.0);
                let ins_w = ui.available_width();
                let ins_cols = if ins_w >= 620.0 { 2 } else { 1 };
                let box_w = ((ins_w - 12.0 * (ins_cols as f32 - 1.0)) / ins_cols as f32).max(200.0);

                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
                    let mut draw_box = |title: &str, badge_col: Color32, items: Vec<(String, Option<Track>)>| {
                        if items.is_empty() {
                            return;
                        }
                        egui::Frame::NONE
                            .fill(muted_surface)
                            .corner_radius(12.0)
                            .stroke(egui::Stroke::new(theme::nuvia::BORDER_BADGE, theme::nuvia::INK))
                            .inner_margin(egui::Margin::same(12))
                            .show(ui, |ui| {
                                ui.set_width((box_w - 26.0).max(160.0));
                                draw_nuvia_badge(ui, title, badge_col, theme::nuvia::INK);
                                ui.add_space(6.0);
                                for (line, maybe_track) in items {
                                    if let Some(tr) = maybe_track {
                                        let row_w = ui.available_width().max(120.0);
                                        let (row_rect, resp) = ui.allocate_exact_size(vec2(row_w, 28.0), Sense::click());
                                        let resp = widgets::named(resp, &line)
                                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                                        if resp.hovered() {
                                            ui.painter().rect_filled(row_rect, 6.0, theme::glass(0.08));
                                        }
                                        let img_rect = Rect::from_min_size(
                                            pos2(row_rect.left() + 2.0, row_rect.center().y - 12.0),
                                            Vec2::splat(24.0),
                                        );
                                        paint_cover(ui, img_rect, &tr.thumbs, 6.0, 1.0);
                                        ui.painter().rect_stroke(
                                            img_rect,
                                            6.0,
                                            egui::Stroke::new(1.2, theme::nuvia::INK),
                                            egui::StrokeKind::Inside,
                                        );
                                        let text_x = img_rect.right() + 8.0;
                                        let text_w = (row_rect.right() - text_x - 4.0).max(40.0);
                                        let g = widgets::galley(ui, &line, theme::regular(12.5), theme::text(), text_w);
                                        let elided = g.elided;
                                        let text_y = row_rect.center().y - g.size().y / 2.0;
                                        ui.painter().galley(pos2(text_x, text_y), g, theme::text());
                                        let resp = if elided { resp.on_hover_text(&line) } else { resp };
                                        if resp.clicked() {
                                            app.actions.push(Action::Play(vec![tr], 0));
                                        }
                                    } else {
                                        ui.label(
                                            RichText::new(line)
                                                .font(theme::regular(12.5))
                                                .color(theme::text()),
                                        );
                                    }
                                }
                            });
                    };

                    let top_songs: Vec<(String, Option<Track>)> = report
                        .top_tracks
                        .iter()
                        .take(5)
                        .enumerate()
                        .map(|(i, st)| {
                            let artist = if st.artist.trim().is_empty() { "Unknown" } else { st.artist.trim() };
                            let line = format!(
                                "{}. {} - {} ({} full · {})",
                                i + 1,
                                st.title,
                                artist,
                                st.full_plays,
                                fmt_duration_human(st.total_seconds)
                            );
                            (line, Some(stat_to_track(st)))
                        })
                        .collect();
                    draw_box("TOP SONGS", theme::nuvia::DREAM_LILAC, top_songs);

                    let top_artists: Vec<(String, Option<Track>)> = report
                        .top_artists
                        .iter()
                        .take(5)
                        .enumerate()
                        .map(|(i, a)| {
                            (
                                format!("{}. {} ({} · {} full)", i + 1, a.name, fmt_duration_human(a.total_seconds), a.full_plays),
                                None,
                            )
                        })
                        .collect();
                    draw_box("TOP ARTISTS", theme::nuvia::SKY_DRIFT, top_artists);

                    let true_favs: Vec<(String, Option<Track>)> = report
                        .true_favorites
                        .iter()
                        .take(5)
                        .map(|st| {
                            let pct = (st.completion_rate() * 100.0).round() as u32;
                            let line = if st.artist.trim().is_empty() {
                                format!("{} · {pct}% ({} full)", st.title, st.full_plays)
                            } else {
                                format!("{} - {} · {pct}% ({} full)", st.title, st.artist.trim(), st.full_plays)
                            };
                            (line, Some(stat_to_track(st)))
                        })
                        .collect();
                    draw_box("TRUE FAVORITES", theme::nuvia::LIME_BLOOM, true_favs);

                    let skipped: Vec<(String, Option<Track>)> = report
                        .frequently_skipped
                        .iter()
                        .take(5)
                        .map(|st| {
                            let line = if st.artist.trim().is_empty() {
                                format!("{} ({} skips)", st.title, st.partial_plays)
                            } else {
                                format!("{} - {} ({} skips)", st.title, st.artist.trim(), st.partial_plays)
                            };
                            (line, Some(stat_to_track(st)))
                        })
                        .collect();
                    draw_box("FREQUENTLY SKIPPED", theme::nuvia::GOLDEN_BLUSH, skipped);
                });
            }
        });
    let _ = resp_card;
    ui.add_space(14.0);

    // Filter chips
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        if chip(ui, "All", app.history_filter == HistoryFilter::All).clicked() {
            app.history_filter = HistoryFilter::All;
        }
        if chip(ui, "Full Plays (1)", app.history_filter == HistoryFilter::Full).clicked() {
            app.history_filter = HistoryFilter::Full;
        }
        if chip(ui, "Partial (>3s)", app.history_filter == HistoryFilter::Partial).clicked() {
            app.history_filter = HistoryFilter::Partial;
        }
    });
    ui.add_space(10.0);

    let filtered: Vec<&crate::local_data::ListeningRecord> = app
        .local_data
        .history
        .iter()
        .rev()
        .filter(|r| match app.history_scope {
            HistoryScope::HeloopOnly => !r.imported,
            HistoryScope::Combined => true,
        })
        .filter(|r| match app.history_filter {
            HistoryFilter::All => true,
            HistoryFilter::Full => r.completed,
            HistoryFilter::Partial => !r.completed,
        })
        .collect();

    if filtered.is_empty() {
        if empty_state(
            ui,
            "No local listening history yet",
            "Play a song for more than 3 seconds and it will appear here (full plays count as 1; partial plays record exact time).",
            Some(("Browse Home", Some(icon::HOUSE))),
        ) {
            app.actions.push(Action::Go(Page::Home));
        }
        return;
    }

    widgets::visible_rows(ui, filtered.len(), |ui, i| {
        let rec = filtered[i];
        let track = record_to_track(rec);
        let (rect, base) = ui.allocate_exact_size(vec2(ui.available_width(), 56.0), Sense::hover());
        if !ui.is_rect_visible(rect) {
            return;
        }
        let h = theme::anim_bool(ui.ctx(), base.id.with("h"), base.contains_pointer(), 0.15);
        if h > 0.01 {
            let hover_fill = if theme::light() { theme::nuvia::SURFACE_MUTED } else { Color32::from_rgb(38, 35, 48) };
            theme::nuvia::paint_card(
                ui.painter(),
                rect,
                12.0,
                hover_fill.gamma_multiply(h),
                theme::nuvia::INK,
                1.5,
                vec2(1.5 * h, 1.5 * h),
                theme::with_alpha(theme::nuvia::INK, h),
            );
        }

        let cy = rect.center().y;
        let img = Rect::from_min_size(pos2(rect.left() + 10.0, cy - 20.0), Vec2::splat(40.0));
        let tr = theme::thumb_radius();
        widgets::paint_cover(ui, img, &track.thumbs, tr, 1.0);
        ui.painter().rect_stroke(img, tr, egui::Stroke::new(1.4, theme::nuvia::INK), egui::StrokeKind::Inside);

        let resume_pos = (!rec.imported && !rec.completed && rec.duration_secs.is_some_and(|d| d >= 480))
            .then_some(rec.last_position_secs)
            .flatten()
            .filter(|&p| p >= 120);

        let right_reserve = if resume_pos.is_some() { 230.0 } else { 140.0 };
        let text_left = rect.left() + 64.0;
        let text_w = (rect.right() - right_reserve - text_left).max(80.0);

        let title_g = ui.painter().layout(
            track.title.clone(),
            theme::semibold(14.0),
            theme::text(),
            text_w,
        );
        ui.painter().galley(pos2(text_left, cy - 17.0), title_g, theme::text());

        let (_, m, d, hh, mm) = crate::local_data::unix_to_ymdh(rec.played_at_unix, offset);
        let artist_str = rec
            .artist
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Unknown artist");
        let sub = format!("{artist_str} · {d:02}/{m:02} {hh:02}:{mm:02}");
        let sub_g = ui.painter().layout(sub, theme::regular(12.0), theme::text_dim(), text_w);
        ui.painter().galley(pos2(text_left, cy + 2.0), sub_g, theme::text_dim());

        let (status_text, badge_fill) = if rec.imported {
            (
                format!("≈ Spotify · {}", fmt_duration_human(rec.listened_seconds as u64)),
                theme::nuvia::SKY_DRIFT,
            )
        } else if rec.completed {
            (
                format!("Full (1) · {}", fmt_duration_human(rec.listened_seconds as u64)),
                theme::nuvia::LIME_BLOOM,
            )
        } else if let Some(dur) = rec.duration_secs {
            (
                format!("{} / {}", fmt_clock_u32(rec.listened_seconds), fmt_clock_u32(dur)),
                theme::nuvia::GOLDEN_BLUSH,
            )
        } else {
            (
                format!("Partial · {}", fmt_duration_human(rec.listened_seconds as u64)),
                theme::nuvia::GOLDEN_BLUSH,
            )
        };
        let status_g = ui.painter().layout_no_wrap(status_text, theme::semibold(11.5), theme::nuvia::INK);
        let badge_w = status_g.size().x + 16.0;
        let badge_x = rect.right() - 14.0 - badge_w - if resume_pos.is_some() { 104.0 } else { 0.0 };
        let badge_r = Rect::from_min_size(pos2(badge_x, cy - 12.0), vec2(badge_w, 24.0));
        theme::nuvia::paint_pill(
            ui.painter(),
            badge_r,
            badge_fill,
            theme::nuvia::INK,
            theme::nuvia::BORDER_BADGE,
            theme::nuvia::SHADOW_BADGE,
            theme::nuvia::INK,
        );
        ui.painter().galley(
            pos2(badge_r.left() + 8.0, badge_r.center().y - status_g.size().y / 2.0),
            status_g,
            theme::nuvia::INK,
        );

        let hit_right = if resume_pos.is_some() { rect.right() - 112.0 } else { rect.right() };
        let hit = Rect::from_min_max(rect.min, pos2(hit_right, rect.bottom()));
        let resp = widgets::named(ui.interact(hit, base.id.with("play"), Sense::click()), &track.title)
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if resp.clicked() {
            app.actions.push(Action::Play(vec![track.clone()], 0));
        }

        if let Some(pos) = resume_pos {
            let btn_rect = Rect::from_center_size(pos2(rect.right() - 56.0, cy), vec2(92.0, 28.0));
            let mut btn_ui = ui.new_child(egui::UiBuilder::new().max_rect(btn_rect));
            if pill(&mut btn_ui, &format!("Resume {}", fmt_clock_u32(pos)), None, false).clicked() {
                app.actions.push(Action::PlayAt(track, pos));
            }
        }
    });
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

// ------------------------------------------------------------------ shared settings helpers (used by transfer, jam, dialogs, nowplaying)

pub(super) fn channel_picker(app: &mut App, ui: &mut Ui) {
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
        ui.multiply_opacity(super::motion::popup_in(ui, btn.id));
        ui.set_width(300.0);
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        egui::ScrollArea::vertical().max_height(320.0).animated(!theme::reduced_motion()).show(ui, |ui| {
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

/// Paint `v` into `rect`, from the ICO entry that fits its size in physical pixels.
pub(super) fn paint_app_icon(ui: &Ui, v: &crate::appicon::Variant, rect: Rect) {
    let px = (rect.width() * ui.ctx().pixels_per_point()).ceil() as u32;
    let png = v.png(px);
    egui::Image::from_bytes(format!("bytes://app-icon/{}-{}.png", v.id, png.len()), png).paint_at(ui, rect);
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
pub(super) fn option_row(ui: &mut Ui, label: &str, selected: bool) -> egui::Response {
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

