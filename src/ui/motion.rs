//! Centralized UI motion tokens and reusable animation helpers aligned with `docs/DESIGN.md`.

use std::hash::Hash;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

use egui::{Color32, Context, Id, Painter, Rect, Stroke, StrokeKind, Ui, Vec2};

use super::karaoke::Bezier;
use crate::theme;

// ------------------------------------------------------------------ motion tokens (DESIGN.md 7.1, 3.2, 4.3)

/// Micro-interactions: hover, press, focus ring, small icon state (150 ms).
pub const DUR_MICRO: f32 = 0.15;
/// Component transitions: expand/collapse, modals, sliding tabs (200 ms).
pub const DUR_COMPONENT: f32 = 0.20;
/// Major / sheet transitions (250 ms).
#[allow(dead_code)]
pub const DUR_PAGE: f32 = 0.25;
/// Delay step between staggered list/card items (40 ms).
pub const STAGGER_STEP: f64 = 0.04;
/// Cap stagger index so long lists never lag behind.
pub const STAGGER_MAX_ITEMS: usize = 8;

/// Default Nuvia easing curve: `cubic-bezier(0.2, 0.0, 0.0, 1.0)` (DESIGN.md 7.1).
pub const DEFAULT_EASE: Bezier = Bezier(0.2, 0.0, 0.0, 1.0);

/// Focus ring geometry (DESIGN.md 4.3): 2px stroke, 2px offset.
pub const FOCUS_RING_WIDTH: f32 = 2.0;
pub const FOCUS_RING_OFFSET: f32 = 2.0;
pub const SETTINGS_FOCUS_RING_OFFSET: f32 = 3.0;

/// Motion amplitude & opacity tokens (no magic numbers in callers).
pub const POP_PEAK: f32 = 0.18;
pub const STAGGER_RISE_PX: f32 = 12.0;
pub const MIN_FADE_ALPHA: f32 = 0.20;
pub const MODAL_BACKDROP_ALPHA: f32 = 0.55;
pub const SLIDE_RISE_PX: f32 = 14.0;
pub const DISABLED_ALPHA: f32 = 0.40;

static LOW_POWER_MODE: AtomicBool = AtomicBool::new(false);
static FRAME_INTERVAL_MS: AtomicU32 = AtomicU32::new(0);

/// Sync whether decorative motion (stagger, pop, scale) should be skipped for battery saver.
pub fn set_low_power(on: bool) {
    LOW_POWER_MODE.store(on, Ordering::Relaxed);
}

/// Sync target animation repaint interval (0 = 60 FPS immediate, 33 = 30 FPS, 66 = 15 FPS, 4000 = 0.25 FPS).
pub fn set_frame_interval_ms(ms: u32) {
    FRAME_INTERVAL_MS.store(ms, Ordering::Relaxed);
}

/// Request next animation frame without exceeding the active power profile cap (DESIGN.md 5.4).
#[inline]
pub fn request_anim_repaint(ctx: &Context) {
    let ms = FRAME_INTERVAL_MS.load(Ordering::Relaxed);
    if ms == 0 {
        ctx.request_repaint();
    } else {
        ctx.request_repaint_after(Duration::from_millis(ms as u64));
    }
}

#[inline]
pub fn decorative_enabled() -> bool {
    !theme::reduced_motion() && !LOW_POWER_MODE.load(Ordering::Relaxed)
}

#[inline]
pub fn ease_out(t: f32) -> f32 {
    DEFAULT_EASE.at(t.clamp(0.0, 1.0))
}

#[allow(dead_code)]
#[inline]
pub fn ease_in_out(t: f32) -> f32 {
    theme::ease_in_out(t)
}

/// Fade opacity helper that still animates gently even when reduced motion removes spatial movement.
fn fade_bool(ctx: &Context, id: impl Hash + std::fmt::Debug, on: bool, secs: f32) -> f32 {
    let dur = if theme::reduced_motion() {
        (secs * 0.5).min(0.08)
    } else {
        secs * theme::SPEED
    };
    ease_out(ctx.animate_bool_with_time(Id::unique(id), on, dur))
}

// ------------------------------------------------------------------ 9 reusable helpers

/// 1. Alpha-faded keyboard focus ring (`DESIGN.md` 4.3: 2px, accent, 2px offset).
pub fn focus_ring_fade(
    ctx: &Context,
    id: impl Hash + std::fmt::Debug,
    painter: &Painter,
    rect: Rect,
    radius: f32,
    focused: bool,
    settings_style: bool,
) {
    let t = fade_bool(ctx, (id, "focus-ring"), focused, DUR_MICRO);
    if t <= 0.01 {
        return;
    }
    let (expand, color) = if settings_style {
        (SETTINGS_FOCUS_RING_OFFSET, theme::text())
    } else {
        let c = if theme::light() {
            Color32::from_rgb(90, 60, 210)
        } else {
            theme::nuvia::LIME_BLOOM
        };
        (FOCUS_RING_OFFSET, c)
    };
    painter.rect_stroke(
        rect.expand(expand),
        radius + expand,
        Stroke::new(FOCUS_RING_WIDTH, color.gamma_multiply(t)),
        StrokeKind::Outside,
    );
}

/// 2. Eased tactile press offset + shadow compression toward `theme::nuvia::SHADOW_PRESSED`.
pub fn press_offset(
    ctx: &Context,
    id: impl Hash + std::fmt::Debug,
    pressed: bool,
    base_shadow: Vec2,
    press_shift: Vec2,
) -> (Vec2, Vec2) {
    let p = theme::anim_bool(ctx, (id, "press"), pressed, DUR_MICRO);
    let offset = press_shift * p;
    let shadow = base_shadow + (theme::nuvia::SHADOW_PRESSED - base_shadow) * p;
    (offset, shadow)
}

/// Standard Nuvia button physics from `theme::nuvia` tokens (DESIGN.md 3.2):
/// resting `+2.5px`, hover `+3.5px`, pressed translate `+2.0px` + shadow `+0.5px`.
#[allow(dead_code)]
pub fn button_physics(
    ctx: &Context,
    id: impl Hash + std::fmt::Debug + Copy,
    hovered: bool,
    pressed: bool,
) -> (Vec2, Vec2) {
    let h = theme::anim_bool(ctx, (id, "hover"), hovered, DUR_MICRO);
    let hover_shadow = theme::nuvia::SHADOW_BUTTON + (theme::nuvia::SHADOW_HOVER - theme::nuvia::SHADOW_BUTTON) * h;
    press_offset(ctx, id, pressed, hover_shadow, theme::nuvia::PRESS_OFFSET)
}

/// 3. Smooth color interpolation for hover / active states.
pub fn hover_tint(
    ctx: &Context,
    id: impl Hash + std::fmt::Debug,
    on: bool,
    from: Color32,
    to: Color32,
    secs: f32,
) -> Color32 {
    let t = theme::anim_bool(ctx, (id, "tint"), on, secs);
    theme::lerp_color(from, to, t)
}

/// 4. Fade-in progress (`0.0..=1.0`) for `Popup::menu`.
pub fn popup_in(ui: &Ui, id: impl Hash + std::fmt::Debug) -> f32 {
    let ctx = ui.ctx();
    let uid = Id::unique((id, "popup-open"));
    let first = ctx.data(|d| !d.get_temp::<bool>(uid).unwrap_or(false));
    if first {
        ctx.data_mut(|d| d.insert_temp(uid, true));
        let _ = ctx.animate_bool_with_time(uid.with("v"), false, 0.0);
    }
    fade_bool(ctx, uid.with("v"), true, DUR_MICRO)
}

/// 5. Smooth height + opacity reveal for conditional blocks.
pub fn expand_collapse(
    ui: &mut Ui,
    id: impl Hash + std::fmt::Debug,
    open: bool,
    add_contents: impl FnOnce(&mut Ui),
) {
    let t = fade_bool(ui.ctx(), (id, "expand"), open, DUR_COMPONENT);
    if t <= 0.01 {
        return;
    }
    if t >= 0.999 || theme::reduced_motion() {
        ui.scope(|ui| {
            ui.multiply_opacity(t);
            add_contents(ui);
        });
        return;
    }
    let resp = ui.scope(|ui| {
        ui.multiply_opacity(t);
        add_contents(ui);
    });
    let full_h = resp.response.rect.height().max(0.0);
    let visible_h = full_h * t;
    if full_h > visible_h + 0.5 {
        ui.add_space(-(full_h - visible_h));
    }
}

/// Fade-only conditional block (avoids clipping `TextEdit` / complex form rows during transition).
pub fn fade_block(
    ui: &mut Ui,
    id: impl Hash + std::fmt::Debug,
    open: bool,
    add_contents: impl FnOnce(&mut Ui),
) {
    let t = fade_bool(ui.ctx(), (id, "fade-block"), open, DUR_COMPONENT);
    if t <= 0.01 {
        return;
    }
    ui.scope(|ui| {
        ui.multiply_opacity(t);
        add_contents(ui);
    });
}

/// 6. Modal backdrop & card entrance/exit (`0.0..=1.0`).
pub fn modal_in_out(ctx: &Context, id: impl Hash + std::fmt::Debug, open: bool) -> f32 {
    fade_bool(ctx, (id, "modal"), open, DUR_COMPONENT)
}

/// 7. Staggered fade + rise for list/card items based on `base_time` (seconds).
pub fn stagger_in(ctx: &Context, base_time: f64, now: f64, index: usize) -> (f32, f32) {
    if !decorative_enabled() {
        return (1.0, 0.0);
    }
    let delay = (index.min(STAGGER_MAX_ITEMS) as f64) * STAGGER_STEP;
    let dur = (DUR_COMPONENT * theme::SPEED) as f64;
    let raw = ((now - base_time - delay) / dur).clamp(0.0, 1.0) as f32;
    if raw < 1.0 {
        request_anim_repaint(ctx);
    }
    let t = ease_out(raw);
    (MIN_FADE_ALPHA + (1.0 - MIN_FADE_ALPHA) * t, STAGGER_RISE_PX * (1.0 - t))
}

/// 8. Brief scale pulse (`1.0 -> 1.18 -> 1.0`) when `active` flips `false -> true`.
pub fn pop(ctx: &Context, id: impl Hash + std::fmt::Debug, active: bool) -> f32 {
    if !decorative_enabled() {
        return 1.0;
    }
    let uid = Id::unique((id, "pop"));
    let now = ctx.input(|i| i.time);
    let (prev, started) = ctx.data(|d| {
        d.get_temp::<(bool, f64)>(uid)
            .unwrap_or((active, f64::NEG_INFINITY))
    });
    let started = if active && !prev {
        ctx.data_mut(|d| d.insert_temp(uid, (true, now)));
        now
    } else if active != prev {
        ctx.data_mut(|d| d.insert_temp(uid, (active, started)));
        started
    } else {
        started
    };
    let dur = (DUR_COMPONENT * theme::SPEED) as f64;
    let elapsed = now - started;
    if elapsed < 0.0 || elapsed >= dur {
        return 1.0;
    }
    request_anim_repaint(ctx);
    let p = (elapsed / dur) as f32;
    let wave = (p * std::f32::consts::PI).sin();
    1.0 + POP_PEAK * wave
}

/// 9. Smoothly slides an active indicator `(pos, len)` across tabs or segments.
pub fn sliding_indicator(
    ctx: &Context,
    id: impl Hash + std::fmt::Debug,
    target_pos: f32,
    target_len: f32,
) -> (f32, f32) {
    let base = Id::unique((id, "slide"));
    let pos = theme::anim(ctx, base.with("p"), target_pos, DUR_COMPONENT);
    let len = theme::anim(ctx, base.with("l"), target_len, DUR_COMPONENT);
    (pos, len)
}

/// 10. Smooth Y-position offset for reordered list rows using a caller-owned map.
// Zero allocations per frame during steady state; prunes removed IDs when `len > active_len + 8`.
#[allow(clippy::too_many_arguments)]
pub fn row_y_offset<K>(
    ctx: &Context,
    map: &mut std::collections::HashMap<K, (f32, u64)>,
    key: &str,
    from_str: impl FnOnce(&str) -> K,
    target_y: f32,
    frame_seq: u64,
    active_len: usize,
) -> f32
where
    K: Eq + std::hash::Hash + std::borrow::Borrow<str>,
{
    if theme::reduced_motion() {
        return 0.0;
    }
    if map.len() > active_len.saturating_add(8) {
        map.retain(|_, (_, f)| *f == frame_seq || *f + 1 == frame_seq);
    }
    if let Some((cur, last_f)) = map.get_mut(key) {
        if *last_f + 2 < frame_seq {
            *cur = target_y;
        }
        *last_f = frame_seq;
        let diff = target_y - *cur;
        if diff.abs() <= 0.5 {
            *cur = target_y;
            return 0.0;
        }
        let dt = ctx.input(|i| i.stable_dt).clamp(0.001, 0.05);
        let tau = (DUR_COMPONENT * theme::SPEED * 0.45).max(0.03);
        let alpha = 1.0 - (-dt / tau).exp();
        *cur += diff * alpha;
        request_anim_repaint(ctx);
        *cur - target_y
    } else {
        map.insert(from_str(key), (target_y, frame_seq));
        0.0
    }
}

/// Translate already-recorded painter shapes in `[first, last)` by `delta`.
pub fn translate_shape_range(
    ui: &Ui,
    first: egui::layers::ShapeIdx,
    last: egui::layers::ShapeIdx,
    delta: Vec2,
) {
    let layer = ui.layer_id();
    ui.ctx().graphics_mut(|g| {
        let list = g.entry(layer);
        let end = last.0.min(list.next_idx().0);
        for idx in first.0..end {
            list.mutate_shape(egui::layers::ShapeIdx(idx), |c| c.shape.translate(delta));
        }
    });
}
