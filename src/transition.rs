//! Smart track-to-track transition analysis, profile cache, and pure planner.
//!
//! Computes vocal boundaries, leading/trailing silence, and loudness from synced lyrics
//! or bounded 50 ms audio windows, then plans an overlap, clean handoff, or anti-click
//! seam so vocals never collide and incoming openings are never masked.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, RwLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::lyrics::{Line, LyricsSet, Sync};
use crate::model::Track;
use crate::stream::{self, Shared};

pub const PROFILE_ALGO_VERSION: u32 = 2;
pub const DEFAULT_D_MAX: u32 = 8;
pub const MIN_D_MAX: u32 = 2;
pub const MAX_D_MAX: u32 = 12;

pub const MARGIN_SECS: f32 = 0.3;
pub const D_MIN_SECS: f32 = 1.5;
pub const T_CAP_SECS: f32 = 6.0;
pub const CLEAN_FADE_SECS: f32 = 0.4;
pub const MICRO_FADE_SECS: f32 = 0.15;
pub const MIN_TRACK_SECS: f32 = 20.0;
pub const MANUAL_FADE_MS: u32 = 300;

const SILENCE_RMS: f32 = 0.003;
const QUIET_ABS_RMS: f32 = 0.008;
const HEAD_ANALYZE_SECS: f32 = 40.0;
const TAIL_ANALYZE_SECS: f32 = 50.0;
const MAX_LEAD_SKIP_SECS: f32 = 8.0;
const MAX_CACHED_PROFILES: usize = 2000;

/// Centralized constants for all transition layers (L0-L7).
#[derive(Clone, Debug, PartialEq)]
pub struct TransitionTuning {
    pub margin_secs: f32,
    pub d_min_secs: f32,
    pub t_cap_secs: f32,
    pub clean_fade_secs: f32,
    pub micro_fade_secs: f32,
    pub min_track_secs: f32,
    pub max_lead_skip_secs: f32,
    pub min_confidence: f32,
    // L3 compatibility weights
    pub w_loudness: f32,
    pub w_energy: f32,
    pub w_tempo: f32,
    pub w_centroid: f32,
    /// Reserved weight for future chroma/key matching; 0.0 (not implemented yet).
    pub key_match: f32,
    // L4 candidate cost weights
    pub cost_vocal_collision: f32,
    pub cost_vocal_cut: f32,
    pub cost_bar_misalignment: f32,
    pub cost_excess_gap_or_overlap: f32,
    pub cost_ab_contrast: f32,
    pub cost_natural_tail_bonus: f32,
    pub cost_short_overlap_penalty: f32,
    pub cost_handoff_base: f32,
    pub cost_gapless_base: f32,
    // L7 gain limits
    pub gain_min: f32,
    pub gain_max: f32,
}

impl TransitionTuning {
    pub const fn default_const() -> Self {
        Self {
            margin_secs: MARGIN_SECS,
            d_min_secs: D_MIN_SECS,
            t_cap_secs: T_CAP_SECS,
            clean_fade_secs: CLEAN_FADE_SECS,
            micro_fade_secs: MICRO_FADE_SECS,
            min_track_secs: MIN_TRACK_SECS,
            max_lead_skip_secs: MAX_LEAD_SKIP_SECS,
            min_confidence: 0.5,
            w_loudness: 0.35,
            w_energy: 0.25,
            w_tempo: 0.25,
            w_centroid: 0.15,
            key_match: 0.0,
            cost_vocal_collision: 1000.0,
            cost_vocal_cut: 850.0,
            cost_bar_misalignment: 6.0,
            cost_excess_gap_or_overlap: 2.5,
            cost_ab_contrast: 5.0,
            cost_natural_tail_bonus: -1.5,
            cost_short_overlap_penalty: 1.8,
            cost_handoff_base: 8.5,
            cost_gapless_base: 14.0,
            gain_min: 0.5,
            gain_max: 1.42,
        }
    }
}

impl Default for TransitionTuning {
    fn default() -> Self {
        Self::default_const()
    }
}

pub static DEFAULT_TUNING: TransitionTuning = TransitionTuning::default_const();

/// Per-signal reliability vector (L2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ConfidenceVec {
    pub lyrics: f32,
    pub audio: f32,
    pub bpm: f32,
    pub structure: f32,
}

fn default_true() -> bool {
    true
}

/// Compact L0 signal summary for an edge window (~40 s head or ~50 s tail).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EdgeSignals {
    pub rms: f32,
    pub centroid_hz: f32,
    pub onset_density: f32,
    pub low_ratio: f32,
}

/// Coarse L1 structural landmarks (seconds).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StructureSummary {
    pub intro_end: f32,
    pub outro_start: f32,
    pub climax_pos: Option<f32>,
}

/// L6 user preference shifting L4 cost weights.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransitionIntensity {
    Gentle,
    #[default]
    Normal,
    Bold,
}

impl TransitionIntensity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Gentle => "gentle",
            Self::Normal => "normal",
            Self::Bold => "bold",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "gentle" | "halus" => Self::Gentle,
            "bold" | "berani" => Self::Bold,
            _ => Self::Normal,
        }
    }
}

/// Local-only L6 feedback state tracking skips/seeks near transition windows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransitionFeedback {
    pub skips_near_transition: u32,
    pub stable_transitions: u32,
}

impl TransitionFeedback {
    pub fn record_skip_or_seek(&mut self) {
        self.skips_near_transition = self.skips_near_transition.saturating_add(1).min(12);
        self.stable_transitions = 0;
    }

    pub fn record_stable(&mut self) {
        self.stable_transitions = self.stable_transitions.saturating_add(1);
        if self.stable_transitions >= 4 && self.skips_near_transition > 0 {
            self.skips_near_transition -= 1;
            self.stable_transitions = 0;
        }
    }

    pub fn reset(&mut self) {
        self.skips_near_transition = 0;
        self.stable_transitions = 0;
    }

    /// Scales maximum overlap duration downward when the listener often skips around transitions.
    pub fn aggressiveness_scale(self) -> f32 {
        if self.skips_near_transition >= 4 {
            0.55
        } else if self.skips_near_transition >= 2 {
            0.75
        } else {
            1.0
        }
    }

    pub fn to_storage_str(self) -> String {
        format!("{},{}", self.skips_near_transition, self.stable_transitions)
    }

    pub fn from_storage_str(s: &str) -> Option<Self> {
        let (a, b) = s.trim().split_once(',')?;
        Some(Self {
            skips_near_transition: a.parse().ok()?,
            stable_transitions: b.parse().ok()?,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProfileSource {
    Lyrics,
    Audio,
    None,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrackProfile {
    pub duration: f32,
    pub lead_silence: f32,
    pub tail_silence: f32,
    pub first_vocal_start: f32,
    pub last_vocal_end: f32,
    pub loudness: Option<f32>,
    pub confidence: f32,
    pub source: ProfileSource,
    #[serde(default)]
    pub is_instrumental: bool,
    #[serde(default)]
    pub natural_fade_out: bool,
    /// False when only the buffered head of an incoming track was analyzed so far.
    #[serde(default = "default_true")]
    pub has_tail: bool,
    #[serde(default)]
    pub head_signals: EdgeSignals,
    #[serde(default)]
    pub tail_signals: EdgeSignals,
    #[serde(default)]
    pub confidence_vec: ConfidenceVec,
    #[serde(default)]
    pub structure: StructureSummary,
}

impl TrackProfile {
    pub fn empty(duration: f32) -> Self {
        let d = duration.max(0.0);
        Self {
            duration: d,
            lead_silence: 0.0,
            tail_silence: 0.0,
            first_vocal_start: 0.0,
            last_vocal_end: d,
            loudness: None,
            confidence: 0.0,
            source: ProfileSource::None,
            is_instrumental: false,
            natural_fade_out: false,
            has_tail: false,
            head_signals: EdgeSignals::default(),
            tail_signals: EdgeSignals::default(),
            confidence_vec: ConfidenceVec::default(),
            structure: StructureSummary { intro_end: 0.0, outro_start: d, climax_pos: None },
        }
    }

    pub fn confidence_vec(&self) -> ConfidenceVec {
        if self.confidence_vec != ConfidenceVec::default() {
            return self.confidence_vec;
        }
        match self.source {
            ProfileSource::Lyrics => ConfidenceVec {
                lyrics: self.confidence.clamp(0.0, 1.0),
                audio: if self.loudness.is_some() { 0.55 } else { 0.0 },
                bpm: 0.0,
                structure: (self.confidence * 0.85).clamp(0.0, 1.0),
            },
            ProfileSource::Audio => ConfidenceVec {
                lyrics: 0.0,
                audio: self.confidence.clamp(0.0, 1.0),
                bpm: 0.0,
                structure: (self.confidence * 0.75).clamp(0.0, 1.0),
            },
            ProfileSource::None => ConfidenceVec::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransitionType {
    Overlap,
    CleanHandoff,
    Gapless,
    PureGapless,
    Fallback,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransitionCurve {
    EqualPower,
    LinearOut,
    NaturalTail,
    MicroAntiClick,
    None,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TransitionSettings {
    pub smart_enabled: bool,
    pub d_max: f32,
    pub consecutive_album: bool,
    pub automix: bool,
    pub bpm_a: Option<f32>,
    pub bpm_b: Option<f32>,
    pub battery_saver: bool,
    pub intensity: TransitionIntensity,
    pub playlist_mood_context: bool,
    pub feedback_scale: f32,
}

impl Default for TransitionSettings {
    fn default() -> Self {
        Self {
            smart_enabled: true,
            d_max: DEFAULT_D_MAX as f32,
            consecutive_album: false,
            automix: false,
            bpm_a: None,
            bpm_b: None,
            battery_saver: false,
            intensity: TransitionIntensity::Normal,
            playlist_mood_context: false,
            feedback_scale: 1.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RunnerUpInfo {
    pub tipe: TransitionType,
    pub durasi: f32,
    pub total_cost: f32,
    pub alasan: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TransitionPlan {
    pub tipe: TransitionType,
    /// Position in track A (seconds) where B begins playing.
    pub a_trigger_pos: f32,
    /// Position in track A (seconds) where A stops completely.
    pub a_cut: f32,
    /// Offset into track B (seconds) where playback of B begins.
    pub b_start_offset: f32,
    /// Transition blend or fade-out duration in seconds.
    pub durasi: f32,
    pub kurva: TransitionCurve,
    pub gain_b: f32,
    pub alasan: String,
    pub compat_score: f32,
    pub chosen_cost: f32,
    pub runner_up: Option<Box<RunnerUpInfo>>,
    pub confidence_a: ConfidenceVec,
    pub confidence_b: ConfidenceVec,
}

/// Compact execution parameters sent to the real-time audio thread inside `NextMode`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SmartExec {
    pub tipe: TransitionType,
    pub a_trigger_ms: u64,
    pub a_cut_ms: u64,
    pub b_start_ms: u64,
    pub fade_ms: u32,
    pub kurva: TransitionCurve,
    pub gain_b: f32,
    /// Activate gradual high-pass EQ on A during overlap when both tracks have heavy low-end.
    pub low_end_clash: bool,
}

impl TransitionPlan {
    pub fn to_exec_with(&self, low_end_clash: bool) -> Option<SmartExec> {
        if self.tipe == TransitionType::Fallback {
            return None;
        }
        Some(SmartExec {
            tipe: self.tipe,
            a_trigger_ms: (self.a_trigger_pos.max(0.0) * 1000.0).round() as u64,
            a_cut_ms: (self.a_cut.max(0.0) * 1000.0).round() as u64,
            b_start_ms: (self.b_start_offset.max(0.0) * 1000.0).round() as u64,
            fade_ms: (self.durasi.max(0.0) * 1000.0).round() as u32,
            kurva: self.kurva,
            gain_b: self.gain_b,
            low_end_clash: low_end_clash && self.tipe == TransitionType::Overlap,
        })
    }
}

/// L1: Find the nearest 4-beat bar downbeat to `target_secs`, only when BPM is reliable.
pub fn nearest_downbeat(target_secs: f32, bpm: f32, bpm_conf: f32, min_conf: f32) -> Option<f32> {
    if bpm_conf < min_conf || !(40.0..=240.0).contains(&bpm) || !target_secs.is_finite() || target_secs < 0.0 {
        return None;
    }
    let bar_secs = 240.0 / bpm;
    let bar_idx = (target_secs / bar_secs).round();
    Some((bar_idx * bar_secs).max(0.0))
}

/// L3: Compatibility score in `0.0..=1.0` between A and B using 4 core signals
/// (loudness, energy, tempo 0.5x/2x, spectral centroid).
pub fn compatibility_score(
    a: &TrackProfile,
    b: &TrackProfile,
    bpm_a: Option<f32>,
    bpm_b: Option<f32>,
    tuning: &TransitionTuning,
) -> f32 {
    let mut w_sum = 0.0f32;
    let mut acc = 0.0f32;

    let loud_a = (a.tail_signals.rms > SILENCE_RMS).then_some(a.tail_signals.rms).or(a.loudness);
    let loud_b = (b.head_signals.rms > SILENCE_RMS).then_some(b.head_signals.rms).or(b.loudness);
    if let (Some(la), Some(lb)) = (loud_a, loud_b)
        && la > SILENCE_RMS
        && lb > SILENCE_RMS
    {
        let db = (20.0 * (la / lb).log10()).abs();
        let s = (1.0 - db / 12.0).clamp(0.0, 1.0);
        acc += tuning.w_loudness * s;
        w_sum += tuning.w_loudness;
    }

    if a.tail_signals.rms > SILENCE_RMS && b.head_signals.rms > SILENCE_RMS {
        let rms_diff = (a.tail_signals.rms - b.head_signals.rms).abs() / a.tail_signals.rms.max(b.head_signals.rms);
        let onset_diff = if a.tail_signals.onset_density > 0.0 || b.head_signals.onset_density > 0.0 {
            let max_o = a.tail_signals.onset_density.max(b.head_signals.onset_density).max(1.0);
            (a.tail_signals.onset_density - b.head_signals.onset_density).abs() / max_o
        } else {
            0.0
        };
        let s = (1.0 - 0.65 * rms_diff - 0.35 * onset_diff).clamp(0.0, 1.0);
        acc += tuning.w_energy * s;
        w_sum += tuning.w_energy;
    }

    if let (Some(ba), Some(bb)) = (bpm_a, bpm_b)
        && (40.0..=240.0).contains(&ba)
        && (40.0..=240.0).contains(&bb)
    {
        let mut best_ratio = (ba / bb).max(bb / ba);
        for mult in [0.5f32, 2.0] {
            let r = (ba / (bb * mult)).max((bb * mult) / ba);
            best_ratio = best_ratio.min(r);
        }
        let s = (1.0 - (best_ratio - 1.0) / 0.25).clamp(0.0, 1.0);
        acc += tuning.w_tempo * s;
        w_sum += tuning.w_tempo;
    }

    if a.tail_signals.centroid_hz > 50.0 && b.head_signals.centroid_hz > 50.0 {
        let oct_diff = (a.tail_signals.centroid_hz / b.head_signals.centroid_hz).ln().abs() / 4.0f32.ln();
        let s = (1.0 - oct_diff).clamp(0.0, 1.0);
        acc += tuning.w_centroid * s;
        w_sum += tuning.w_centroid;
    }

    // `tuning.key_match` (0.0) stays unused until chroma matching is implemented.
    let _ = tuning.key_match;

    if w_sum > 0.0 { (acc / w_sum).clamp(0.0, 1.0) } else { 0.65 }
}

/// Pure layered planner (L4 candidate generation + cost scoring + L7 validation).
pub fn plan_transition(a: &TrackProfile, b: &TrackProfile, settings: &TransitionSettings) -> TransitionPlan {
    plan_transition_with_tuning(a, b, settings, &DEFAULT_TUNING)
}

pub fn plan_transition_with_tuning(
    a: &TrackProfile,
    b: &TrackProfile,
    settings: &TransitionSettings,
    tuning: &TransitionTuning,
) -> TransitionPlan {
    let dur_a = if a.duration.is_finite() { a.duration.max(0.0) } else { 0.0 };
    let dur_b = if b.duration.is_finite() { b.duration.max(0.0) } else { 0.0 };
    let conf_a = a.confidence_vec();
    let conf_b = b.confidence_vec();
    let gain_b = compute_loudness_gain(a.loudness, b.loudness);
    let compat = compatibility_score(a, b, settings.bpm_a, settings.bpm_b, tuning);

    // Consecutive album tracks with a continuous seam stay pure sample-accurate gapless.
    if settings.consecutive_album {
        let seam_continuous = !settings.smart_enabled
            || a.confidence < tuning.min_confidence
            || b.confidence < tuning.min_confidence
            || !a.has_tail
            || (a.tail_silence <= 0.20 && b.lead_silence <= 0.20);
        if seam_continuous {
            return TransitionPlan {
                tipe: TransitionType::PureGapless,
                a_trigger_pos: dur_a,
                a_cut: dur_a,
                b_start_offset: 0.0,
                durasi: 0.0,
                kurva: TransitionCurve::None,
                gain_b: 1.0,
                alasan: "consecutive album track with continuous seam".to_owned(),
                compat_score: compat,
                chosen_cost: 0.0,
                runner_up: None,
                confidence_a: conf_a,
                confidence_b: conf_b,
            };
        }
    }

    if !settings.smart_enabled {
        return fallback_plan(dur_a, "smart transition disabled", compat, conf_a, conf_b);
    }

    if dur_a < tuning.min_track_secs || dur_b < tuning.min_track_secs {
        return fallback_plan(
            dur_a,
            format!("short track (A={dur_a:.1}s, B={dur_b:.1}s)"),
            compat,
            conf_a,
            conf_b,
        );
    }

    if a.source == ProfileSource::None
        || b.source == ProfileSource::None
        || !a.has_tail
        || a.confidence < tuning.min_confidence
        || b.confidence < tuning.min_confidence
    {
        return fallback_plan(
            dur_a,
            format!(
                "insufficient confidence (A={:.2}/{:?}/tail={}, B={:.2}/{:?})",
                a.confidence, a.source, a.has_tail, b.confidence, b.source
            ),
            compat,
            conf_a,
            conf_b,
        );
    }

    let lead_a = sanitize_secs(a.lead_silence, dur_a);
    let tail_a = sanitize_secs(a.tail_silence, (dur_a - lead_a).max(0.0));
    let end_a = (dur_a - tail_a).max(0.0);

    let (last_vocal_a, oa, a_cut_capped) = if a.is_instrumental {
        let oa = (end_a - lead_a).max(0.0);
        (lead_a, oa, end_a)
    } else {
        let lv = sanitize_secs(a.last_vocal_end, dur_a).min(end_a);
        let oa = (end_a - lv).max(0.0);
        let cut = end_a.min(lv + tuning.t_cap_secs);
        (lv, oa, cut)
    };

    let lead_b = sanitize_secs(b.lead_silence, (dur_b * 0.5).min(tuning.max_lead_skip_secs));
    let tail_b = sanitize_secs(b.tail_silence, (dur_b - lead_b).max(0.0));
    let end_b = (dur_b - tail_b).max(lead_b);
    let first_vocal_b = if b.is_instrumental {
        end_b
    } else {
        sanitize_secs(b.first_vocal_start, dur_b)
    };
    let ib = (first_vocal_b - lead_b).max(0.0);

    let mut d_max = if settings.d_max.is_finite() {
        settings.d_max.clamp(tuning.d_min_secs, MAX_D_MAX as f32)
    } else {
        DEFAULT_D_MAX as f32
    };
    if settings.playlist_mood_context && compat >= 0.72 && settings.intensity != TransitionIntensity::Gentle {
        d_max = (d_max + 2.0).min(MAX_D_MAX as f32);
    }
    let intensity_scale = match settings.intensity {
        TransitionIntensity::Gentle => 0.75,
        TransitionIntensity::Normal => 1.0,
        TransitionIntensity::Bold => 1.15,
    };
    let fb_scale = if settings.feedback_scale.is_finite() {
        settings.feedback_scale.clamp(0.4, 1.0)
    } else {
        1.0
    };
    d_max = (d_max * intensity_scale * fb_scale).clamp(tuning.d_min_secs, MAX_D_MAX as f32);

    let avail_a = oa.min(tuning.t_cap_secs) - tuning.margin_secs;
    let avail_b = ib - tuning.margin_secs;

    // L4: generate 3-6 candidate plans.
    let mut raw: Vec<TransitionPlan> = Vec::with_capacity(6);
    let make_plan = |tipe, a_trigger_pos, a_cut, b_start_offset, durasi, kurva, alasan: String| TransitionPlan {
        tipe,
        a_trigger_pos,
        a_cut,
        b_start_offset,
        durasi,
        kurva,
        gain_b,
        alasan,
        compat_score: compat,
        chosen_cost: 0.0,
        runner_up: None,
        confidence_a: conf_a,
        confidence_b: conf_b,
    };

    if avail_a >= tuning.d_min_secs && avail_b >= tuning.d_min_secs {
        let d_full = avail_a.min(avail_b).min(d_max).min(a_cut_capped);
        if d_full >= tuning.d_min_secs {
            let kurva = if a.natural_fade_out && (end_a - a_cut_capped) <= 1.5 {
                TransitionCurve::NaturalTail
            } else {
                TransitionCurve::EqualPower
            };
            raw.push(make_plan(
                TransitionType::Overlap,
                (a_cut_capped - d_full).max(0.0),
                a_cut_capped,
                lead_b,
                d_full,
                kurva,
                format!("overlap: Oa={oa:.2}s, Ib={ib:.2}s, D={d_full:.2}s, A_cut={a_cut_capped:.2}s, curve={kurva:?}"),
            ));

            // Variant 2: BPM-aligned overlap when Automix + valid BPM (skipped in Battery Saver).
            let bpm_conf = conf_a.bpm.max(if settings.bpm_a.is_some() { 0.7 } else { 0.0 });
            if !settings.battery_saver
                && settings.automix
                && let Some(bpm) = settings.bpm_a
                && bpm_conf >= tuning.min_confidence
                && (40.0..=240.0).contains(&bpm)
            {
                let d_bpm = snap_duration_to_tempo(d_full, tuning.d_min_secs, bpm);
                // L1: align B's entry offset to nearest downbeat when BPM is confident.
                let b_entry = nearest_downbeat(lead_b, bpm, bpm_conf, tuning.min_confidence)
                    .filter(|&db| db >= lead_b && db + tuning.d_min_secs < first_vocal_b)
                    .unwrap_or(lead_b);
                if d_bpm >= tuning.d_min_secs && ((d_bpm - d_full).abs() > 0.05 || (b_entry - lead_b).abs() > 0.05) {
                    raw.push(make_plan(
                        TransitionType::Overlap,
                        (a_cut_capped - d_bpm).max(0.0),
                        a_cut_capped,
                        b_entry,
                        d_bpm,
                        kurva,
                        format!("overlap (L1 BPM-snapped {bpm:.0}): D={d_bpm:.2}s, b_entry={b_entry:.2}s, A_cut={a_cut_capped:.2}s"),
                    ));
                }
            }

            // Variant 3: Tight overlap preserving more of A's outro before blending.
            if !settings.battery_saver && d_full > tuning.d_min_secs + 0.8 {
                let d_short = (d_full * 0.6).max(tuning.d_min_secs);
                raw.push(make_plan(
                    TransitionType::Overlap,
                    (a_cut_capped - d_short).max(0.0),
                    a_cut_capped,
                    lead_b,
                    d_short,
                    kurva,
                    format!("tight overlap: D={d_short:.2}s, A_cut={a_cut_capped:.2}s"),
                ));
            }
        }
    }

    // Candidate 4: Clean handoff (fade out A just before A_cut; B starts full at A_cut).
    if oa >= tuning.d_min_secs {
        let natural = a.natural_fade_out && (end_a - a_cut_capped) <= 1.0;
        let fade_dur = (if natural { tuning.micro_fade_secs } else { tuning.clean_fade_secs }).min(a_cut_capped);
        let kurva = if natural { TransitionCurve::NaturalTail } else { TransitionCurve::LinearOut };
        raw.push(make_plan(
            TransitionType::CleanHandoff,
            a_cut_capped,
            a_cut_capped,
            lead_b,
            fade_dur,
            kurva,
            format!("clean handoff: Oa={oa:.2}s, Ib={ib:.2}s, A_cut={a_cut_capped:.2}s"),
        ));
    }

    // Candidate 5: Natural-end handoff if A has a natural fade-out tail past t_cap.
    if !settings.battery_saver && a.natural_fade_out && end_a > a_cut_capped + 0.25 {
        let fade_dur = tuning.micro_fade_secs.min(end_a);
        raw.push(make_plan(
            TransitionType::CleanHandoff,
            end_a,
            end_a,
            lead_b,
            fade_dur,
            TransitionCurve::NaturalTail,
            format!("natural tail handoff at {end_a:.2}s"),
        ));
    }

    // Candidate 6: Micro anti-click gapless seam at end_a.
    let gap_d = tuning.micro_fade_secs.min(end_a);
    raw.push(make_plan(
        TransitionType::Gapless,
        (end_a - gap_d).max(0.0),
        end_a,
        lead_b,
        gap_d,
        TransitionCurve::MicroAntiClick,
        format!("vocal/edge seam: Oa={oa:.2}s, 0.15s anti-click at {end_a:.2}s"),
    ));

    // Score every candidate with L4 cost function and sort ascending by cost.
    let mut scored: Vec<PlanCandidate> = raw
        .into_iter()
        .map(|p| score_candidate(p, a, b, last_vocal_a, first_vocal_b, end_a, d_max, settings, tuning))
        .collect();
    scored.sort_by(|x, y| x.total_cost.total_cmp(&y.total_cost));

    // L7: validate candidates in cost order; fall back down the list, then to Fallback.
    let mut valid_iter = scored.into_iter().filter(|c| validate_candidate(&c.plan, dur_a, dur_b, last_vocal_a, first_vocal_b, a.is_instrumental, b.is_instrumental, tuning).is_ok());
    let Some(mut best) = valid_iter.next() else {
        return fallback_plan(dur_a, "all candidates failed L7 validation", compat, conf_a, conf_b);
    };
    let runner_up = valid_iter.next().map(|ru| {
        Box::new(RunnerUpInfo {
            tipe: ru.plan.tipe,
            durasi: ru.plan.durasi,
            total_cost: ru.total_cost,
            alasan: ru.plan.alasan,
        })
    });
    best.plan.chosen_cost = best.total_cost;
    best.plan.runner_up = runner_up;
    if !best.breakdown.is_empty() {
        best.plan.alasan = format!("{} [cost={:.2}: {}]", best.plan.alasan, best.total_cost, best.breakdown);
    }
    best.plan
}

struct PlanCandidate {
    plan: TransitionPlan,
    total_cost: f32,
    breakdown: String,
}

#[allow(clippy::too_many_arguments)]
fn score_candidate(
    plan: TransitionPlan,
    a: &TrackProfile,
    b: &TrackProfile,
    last_vocal_a: f32,
    first_vocal_b: f32,
    end_a: f32,
    d_max: f32,
    settings: &TransitionSettings,
    tuning: &TransitionTuning,
) -> PlanCandidate {
    let mut cost = 0.0f32;
    let mut notes = Vec::new();

    match plan.tipe {
        TransitionType::Overlap => {
            if !a.is_instrumental && plan.a_trigger_pos < last_vocal_a + tuning.margin_secs - 1e-3 {
                cost += tuning.cost_vocal_cut;
                notes.push("vocal_cut_a");
            }
            if !b.is_instrumental {
                let b_vocal_on_a = plan.a_trigger_pos + (first_vocal_b - plan.b_start_offset);
                if b_vocal_on_a < plan.a_cut + tuning.margin_secs - 1e-3 {
                    cost += tuning.cost_vocal_collision;
                    notes.push("vocal_collision_b");
                }
            }
            if let Some(bpm) = settings.bpm_a
                && settings.automix
                && (40.0..=240.0).contains(&bpm)
            {
                let beat = 60.0 / bpm;
                let rem = (plan.durasi / beat).fract();
                let dev = rem.min(1.0 - rem);
                cost += dev * tuning.cost_bar_misalignment;
            }
            let unblended_outro = (end_a - plan.a_cut).max(0.0);
            if unblended_outro > 0.5 {
                cost += unblended_outro * 0.15 * tuning.cost_excess_gap_or_overlap;
            }
            let mut contrast_w = tuning.cost_ab_contrast;
            let mut short_w = tuning.cost_short_overlap_penalty;
            match settings.intensity {
                TransitionIntensity::Gentle => {
                    contrast_w *= 1.5;
                    short_w *= 0.6;
                }
                TransitionIntensity::Normal => {}
                TransitionIntensity::Bold => {
                    contrast_w *= 0.7;
                    short_w *= 1.6;
                }
            }
            if plan.durasi < d_max * 0.8 {
                cost += ((d_max - plan.durasi) / d_max) * short_w;
            }
            cost += (1.0 - plan.compat_score) * contrast_w * (plan.durasi / d_max.max(1.0));
        }
        TransitionType::CleanHandoff => {
            if !a.is_instrumental && plan.a_cut < last_vocal_a {
                cost += tuning.cost_vocal_cut;
                notes.push("vocal_cut_a");
            }
            let handoff_base = match settings.intensity {
                TransitionIntensity::Gentle => tuning.cost_handoff_base * 0.75,
                TransitionIntensity::Normal => tuning.cost_handoff_base,
                TransitionIntensity::Bold => tuning.cost_handoff_base * 1.3,
            };
            cost += handoff_base;
            let unblended = (end_a - plan.a_cut).max(0.0);
            cost += unblended * 0.25 * tuning.cost_excess_gap_or_overlap;
        }
        TransitionType::Gapless => {
            cost += tuning.cost_gapless_base;
        }
        TransitionType::PureGapless | TransitionType::Fallback => {}
    }

    if plan.kurva == TransitionCurve::NaturalTail && a.natural_fade_out {
        cost += tuning.cost_natural_tail_bonus;
        notes.push("natural_tail");
    }
    let _ = b;

    PlanCandidate {
        plan,
        total_cost: cost,
        breakdown: if notes.is_empty() { "ok".to_owned() } else { notes.join(",") },
    }
}

/// L7: Final safety validation before handing a plan to the audio thread.
#[allow(clippy::too_many_arguments)]
fn validate_candidate(
    plan: &TransitionPlan,
    dur_a: f32,
    dur_b: f32,
    last_vocal_a: f32,
    first_vocal_b: f32,
    inst_a: bool,
    inst_b: bool,
    tuning: &TransitionTuning,
) -> Result<(), &'static str> {
    if !plan.a_trigger_pos.is_finite()
        || !plan.a_cut.is_finite()
        || !plan.b_start_offset.is_finite()
        || !plan.durasi.is_finite()
        || !plan.gain_b.is_finite()
    {
        return Err("non-finite plan field");
    }
    if plan.a_trigger_pos < 0.0 || plan.a_cut > dur_a + 0.05 || plan.a_trigger_pos > plan.a_cut + 1e-3 {
        return Err("a_trigger_pos / a_cut out of bounds");
    }
    if plan.b_start_offset < 0.0 || plan.b_start_offset >= dur_b.max(0.01) {
        return Err("b_start_offset out of bounds");
    }
    if plan.durasi < 0.0 {
        return Err("negative duration");
    }
    if plan.gain_b < tuning.gain_min || plan.gain_b > tuning.gain_max {
        return Err("gain_b outside anti-clipping bounds");
    }
    if plan.tipe == TransitionType::Overlap {
        if !inst_a && plan.a_trigger_pos < last_vocal_a + tuning.margin_secs - 1e-3 {
            return Err("overlap starts before A vocal finishes");
        }
        if !inst_b {
            let b_vocal_on_a = plan.a_trigger_pos + (first_vocal_b - plan.b_start_offset);
            if b_vocal_on_a < plan.a_cut + tuning.margin_secs - 1e-3 {
                return Err("B vocal enters before A_cut");
            }
        }
    }
    Ok(())
}

fn fallback_plan(
    dur_a: f32,
    reason: impl Into<String>,
    compat_score: f32,
    confidence_a: ConfidenceVec,
    confidence_b: ConfidenceVec,
) -> TransitionPlan {
    TransitionPlan {
        tipe: TransitionType::Fallback,
        a_trigger_pos: dur_a,
        a_cut: dur_a,
        b_start_offset: 0.0,
        durasi: 0.0,
        kurva: TransitionCurve::None,
        gain_b: 1.0,
        alasan: reason.into(),
        compat_score,
        chosen_cost: 0.0,
        runner_up: None,
        confidence_a,
        confidence_b,
    }
}

fn sanitize_secs(v: f32, max_val: f32) -> f32 {
    if v.is_finite() { v.clamp(0.0, max_val.max(0.0)) } else { 0.0 }
}

/// Snap overlap duration downward into `[min_d, max_d]` on a bar, half-bar, or beat grid
/// so Automix stays phrase-aligned without ever violating vocal safety margins.
fn snap_duration_to_tempo(max_d: f32, min_d: f32, bpm: f32) -> f32 {
    let beat = 60.0 / bpm;
    for mult in [4.0, 2.0, 1.0] {
        let unit = beat * mult;
        if unit <= 0.0 {
            continue;
        }
        let snapped = (max_d / unit).floor() * unit;
        if snapped >= min_d && (max_d - snapped) <= unit.min(1.5) {
            return snapped;
        }
    }
    max_d
}

/// Bounded relative loudness matching from A to B without digital clipping.
pub fn compute_loudness_gain(loudness_a: Option<f32>, loudness_b: Option<f32>) -> f32 {
    let (Some(a), Some(b)) = (loudness_a, loudness_b) else {
        return 1.0;
    };
    if !a.is_finite() || !b.is_finite() || a <= SILENCE_RMS || b <= SILENCE_RMS {
        return 1.0;
    }
    let db_diff = (20.0 * (a / b).log10()).clamp(-6.0, 3.0);
    let mut gain = 10.0f32.powf(db_diff / 20.0);
    // Keep typical crest-factor peaks (~10 dB above RMS) safely below 0 dBFS.
    if gain > 1.0 {
        let ceiling = (0.32 / b).max(1.0);
        gain = gain.min(ceiling);
    }
    gain.clamp(0.5, 1.42)
}

/// Convert YouTube's loudness_db (dB relative to -14 LUFS) into an approximate linear RMS
/// when PCM loudness has not been measured directly yet.
pub fn loudness_db_to_rms(loudness_db: Option<f32>) -> Option<f32> {
    let db = loudness_db?;
    if !db.is_finite() {
        return None;
    }
    // -14 LUFS corresponds roughly to ~0.18 linear RMS on full-scale stereo music.
    Some((0.18 * 10.0f32.powf(db / 20.0)).clamp(SILENCE_RMS, 0.9))
}

/// Resolve track duration in seconds, prioritizing decoded/stream `Shared.duration_ms`
/// over `Track.duration` metadata.
pub fn resolve_duration_secs(shared: Option<&Shared>, track: Option<&Track>) -> Option<f32> {
    if let Some(ms) = shared.map(|s| s.duration_ms).filter(|&ms| ms > 0) {
        return Some(ms as f32 / 1000.0);
    }
    track.and_then(|t| t.duration).filter(|&s| s > 0).map(|s| s as f32)
}

// ------------------------------------------------------------------- Profile Cache

struct CacheState {
    file: PathBuf,
    map: HashMap<String, TrackProfile>,
}

static CACHE: LazyLock<RwLock<CacheState>> = LazyLock::new(|| {
    RwLock::new(CacheState {
        file: PathBuf::new(),
        map: HashMap::new(),
    })
});

pub fn cache_key(track_id: &str) -> String {
    format!("{track_id}@v{PROFILE_ALGO_VERSION}")
}

pub fn init_cache(data_dir: &Path) {
    let dir = data_dir.join("cache");
    let file = dir.join("track_profiles.json");
    let loaded: HashMap<String, TrackProfile> = std::fs::read(&file)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let suffix = format!("@v{PROFILE_ALGO_VERSION}");
    let map: HashMap<String, TrackProfile> = loaded
        .into_iter()
        .filter(|(k, v)| k.ends_with(&suffix) && v.duration > 0.0)
        .collect();
    let mut st = CACHE.write().unwrap();
    st.file = file;
    st.map = map;
}

pub fn get_cached_profile(track_id: &str) -> Option<TrackProfile> {
    let key = cache_key(track_id);
    CACHE.read().unwrap().map.get(&key).cloned()
}

pub fn put_cached_profile(track_id: &str, profile: TrackProfile) {
    if track_id.is_empty() || profile.source == ProfileSource::None || profile.confidence <= 0.0 {
        return;
    }
    let key = cache_key(track_id);
    let persist_data = {
        let mut st = CACHE.write().unwrap();
        if let Some(prev) = st.map.get(&key) {
            // Do not overwrite a full lyrics profile or a complete tail profile with a partial one.
            if prev.source == ProfileSource::Lyrics && profile.source != ProfileSource::Lyrics {
                return;
            }
            if prev.has_tail && !profile.has_tail && prev.confidence >= profile.confidence {
                return;
            }
        }
        if st.map.len() >= MAX_CACHED_PROFILES && !st.map.contains_key(&key) {
            if let Some(drop_k) = st.map.keys().next().cloned() {
                st.map.remove(&drop_k);
            }
        }
        st.map.insert(key, profile.clone());
        if profile.has_tail && !st.file.as_os_str().is_empty() {
            let snapshot: HashMap<&String, &TrackProfile> =
                st.map.iter().filter(|(_, p)| p.has_tail && p.confidence >= 0.5).collect();
            serde_json::to_vec(&snapshot).ok().map(|bytes| (st.file.clone(), bytes))
        } else {
            None
        }
    };
    if let Some((file, bytes)) = persist_data {
        if let Some(parent) = file.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let tmp = file.with_extension("json.tmp");
        if std::fs::write(&tmp, &bytes).is_ok() && std::fs::rename(&tmp, &file).is_err() {
            let _ = std::fs::remove_file(&tmp);
            let _ = std::fs::write(&file, &bytes);
        }
    }
}

// ------------------------------------------------------------------- Lyrics Extraction

fn is_vocal_text(raw: &str) -> bool {
    let t = raw.trim();
    if t.is_empty() {
        return false;
    }
    // Strip music-note placeholders often used for instrumental bars.
    let stripped: String = t
        .chars()
        .filter(|c| !matches!(c, '♪' | '♫' | '♬' | '♩' | '~' | '-' | '–' | '—' | '.' | '…') && !c.is_whitespace())
        .collect();
    if stripped.is_empty() {
        return false;
    }
    let lower = t.to_ascii_lowercase();
    for (open, close) in [('[', ']'), ('(', ')')] {
        if lower.starts_with(open) && lower.ends_with(close) {
            let inner = lower[1..lower.len() - 1].trim();
            if matches!(
                inner,
                "instrumental" | "music" | "intro" | "outro" | "interlude" | "solo" | "guitar solo" | "break"
            ) {
                return false;
            }
        }
    }
    true
}

fn line_vocal_bounds_ms(line: &Line) -> Option<(i32, i32)> {
    if line.instrumental || !is_vocal_text(&line.text) {
        return None;
    }
    let mut start = line.start;
    let mut end = line.end().max(line.start);
    let vocal_parts: Vec<_> = line.parts.iter().filter(|p| is_vocal_text(&p.text)).collect();
    if !vocal_parts.is_empty() {
        if let Some(first_p) = vocal_parts.iter().map(|p| p.start).min() {
            start = first_p;
        }
        if let Some(last_p) = vocal_parts.iter().map(|p| p.start + p.dur.max(0)).max() {
            end = end.max(last_p);
        }
    }
    Some((start, end))
}

/// Extract vocal boundaries from the highest-priority valid synced lyrics source.
pub fn profile_from_lyrics(set: &LyricsSet, duration_secs: f32) -> Option<TrackProfile> {
    if duration_secs <= 0.0 || !duration_secs.is_finite() {
        return None;
    }
    let dur_ms = (duration_secs * 1000.0).round() as i32;

    for lyrics in &set.sources {
        if !matches!(lyrics.sync, Sync::Line | Sync::Word) || lyrics.lines.is_empty() {
            continue;
        }
        let mut bounds = Vec::new();
        let mut inversions = 0usize;
        let mut out_of_bounds = 0usize;
        let mut prev_start: Option<i32> = None;

        for line in &lyrics.lines {
            let Some((s, e)) = line_vocal_bounds_ms(line) else {
                continue;
            };
            if s < -1500 || s > dur_ms + 4000 {
                out_of_bounds += 1;
                continue;
            }
            if let Some(prev) = prev_start
                && s < prev - 500
            {
                inversions += 1;
            }
            prev_start = Some(prev_start.map_or(s, |p| p.max(s)));
            bounds.push((s.max(0), e.max(s.max(0))));
        }

        // Explicit instrumental-only synced lyrics (every line marked instrumental).
        if bounds.is_empty() {
            if out_of_bounds == 0 && lyrics.lines.iter().all(|l| l.instrumental || !is_vocal_text(&l.text)) {
                return Some(TrackProfile {
                    duration: duration_secs,
                    lead_silence: 0.0,
                    tail_silence: 0.0,
                    first_vocal_start: duration_secs,
                    last_vocal_end: 0.0,
                    loudness: None,
                    confidence: 0.85,
                    source: ProfileSource::Lyrics,
                    is_instrumental: true,
                    natural_fade_out: false,
                    has_tail: true,
                    head_signals: EdgeSignals::default(),
                    tail_signals: EdgeSignals::default(),
                    confidence_vec: ConfidenceVec {
                        lyrics: 0.85,
                        audio: 0.0,
                        bpm: 0.0,
                        structure: 0.5,
                    },
                    structure: StructureSummary {
                        intro_end: duration_secs,
                        outro_start: 0.0,
                        climax_pos: None,
                    },
                });
            }
            continue;
        }

        let total_checked = bounds.len() + out_of_bounds;
        // Reject severely disordered or mismatched-duration lyrics files.
        if inversions * 4 > bounds.len() || out_of_bounds * 4 > total_checked {
            continue;
        }

        let first_ms = bounds.first().map(|(s, _)| *s).unwrap_or(0);
        let last_ms = bounds.iter().map(|(_, e)| *e).max().unwrap_or(dur_ms);
        if first_ms > dur_ms + 1000 {
            continue;
        }

        let mut confidence: f32 = match lyrics.sync {
            Sync::Word => 0.92,
            Sync::Line => 0.84,
            Sync::None => 0.0,
        };
        if inversions > 0 || out_of_bounds > 0 || last_ms > dur_ms + 2500 {
            confidence -= 0.22;
        }
        if last_ms > dur_ms + 8000 {
            confidence = 0.35;
        }

        let first_vocal_start = (first_ms as f32 / 1000.0).clamp(0.0, duration_secs);
        let last_vocal_end = (last_ms as f32 / 1000.0).clamp(first_vocal_start, duration_secs);

        return Some(TrackProfile {
            duration: duration_secs,
            lead_silence: 0.0,
            tail_silence: 0.0,
            first_vocal_start,
            last_vocal_end,
            loudness: None,
            confidence: confidence.clamp(0.0, 1.0),
            source: ProfileSource::Lyrics,
            is_instrumental: false,
            natural_fade_out: false,
            has_tail: true,
            head_signals: EdgeSignals::default(),
            tail_signals: EdgeSignals::default(),
            confidence_vec: ConfidenceVec {
                lyrics: confidence.clamp(0.0, 1.0),
                audio: 0.0,
                bpm: 0.0,
                structure: 0.5,
            },
            structure: StructureSummary {
                intro_end: first_vocal_start,
                outro_start: last_vocal_end,
                climax_pos: None,
            },
        });
    }
    None
}

// ------------------------------------------------------------------- Audio Heuristic DSP

#[derive(Clone, Copy, Default)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Biquad {
    fn lowpass(rate: f32, cutoff: f32) -> Self {
        let f = (cutoff / rate).clamp(0.001, 0.48);
        let w0 = 2.0 * std::f32::consts::PI * f;
        let cos_w = w0.cos();
        let alpha = w0.sin() / std::f32::consts::SQRT_2;
        let a0 = 1.0 + alpha;
        Self {
            b0: ((1.0 - cos_w) * 0.5) / a0,
            b1: (1.0 - cos_w) / a0,
            b2: ((1.0 - cos_w) * 0.5) / a0,
            a1: (-2.0 * cos_w) / a0,
            a2: (1.0 - alpha) / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn highpass(rate: f32, cutoff: f32) -> Self {
        let f = (cutoff / rate).clamp(0.001, 0.48);
        let w0 = 2.0 * std::f32::consts::PI * f;
        let cos_w = w0.cos();
        let alpha = w0.sin() / std::f32::consts::SQRT_2;
        let a0 = 1.0 + alpha;
        Self {
            b0: ((1.0 + cos_w) * 0.5) / a0,
            b1: -(1.0 + cos_w) / a0,
            b2: ((1.0 + cos_w) * 0.5) / a0,
            a1: (-2.0 * cos_w) / a0,
            a2: (1.0 - alpha) / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn bandpass(rate: f32, center: f32, q: f32) -> Self {
        let f = (center / rate).clamp(0.001, 0.48);
        let w0 = 2.0 * std::f32::consts::PI * f;
        let cos_w = w0.cos();
        let alpha = w0.sin() / (2.0 * q.max(0.2));
        let a0 = 1.0 + alpha;
        Self {
            b0: alpha / a0,
            b1: 0.0,
            b2: -alpha / a0,
            a1: (-2.0 * cos_w) / a0,
            a2: (1.0 - alpha) / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    #[inline]
    fn step(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

#[derive(Clone, Copy)]
struct WinFeat {
    rms: f32,
    vocal_score: f32,
    centroid_hz: f32,
    low_ratio: f32,
    onset: bool,
}

struct WindowScanner {
    rate: f32,
    channels: usize,
    win_frames: usize,
    lightweight: bool,
    hp300: Biquad,
    lp3400: Biquad,
    lp250: Biquad,
    sub_bands: [Biquad; 4],
    prev_sub_log: [f32; 4],
}

impl WindowScanner {
    fn new(rate: u32, channels: u16, lightweight: bool) -> Self {
        let r = rate.max(8000) as f32;
        let win_frames = ((r * 0.050).round() as usize).max(64);
        Self {
            rate: r,
            channels: channels.max(1) as usize,
            win_frames,
            lightweight,
            hp300: Biquad::highpass(r, 300.0),
            lp3400: Biquad::lowpass(r, 3400.0),
            lp250: Biquad::lowpass(r, 250.0),
            sub_bands: [
                Biquad::bandpass(r, 450.0, 1.4),
                Biquad::bandpass(r, 950.0, 1.4),
                Biquad::bandpass(r, 1750.0, 1.4),
                Biquad::bandpass(r, 2800.0, 1.4),
            ],
            prev_sub_log: [-20.0; 4],
        }
    }

    fn scan<S: Iterator<Item = f32>>(&mut self, src: &mut S, max_secs: f32) -> Vec<WinFeat> {
        let max_windows = ((max_secs / 0.050).ceil() as usize).max(1);
        let mut out = Vec::with_capacity(max_windows.min(1024));
        let mut frame = [0.0f32; 8];

        for _ in 0..max_windows {
            let mut total_sq = 0.0f32;
            let mut mid_sq = 0.0f32;
            let mut side_sq = 0.0f32;
            let mut band_sq = 0.0f32;
            let mut low_sq = 0.0f32;
            let mut sub_sq = [0.0f32; 4];
            let mut count = 0usize;

            for _ in 0..self.win_frames {
                let mut eof = false;
                for c in 0..self.channels {
                    match src.next() {
                        Some(s) => {
                            if c < frame.len() {
                                frame[c] = s;
                            }
                            total_sq += s * s;
                        }
                        None => {
                            eof = true;
                            break;
                        }
                    }
                }
                if eof {
                    break;
                }
                count += 1;
                if self.lightweight {
                    continue;
                }
                let (mid, side) = if self.channels >= 2 {
                    (0.5 * (frame[0] + frame[1]), 0.5 * (frame[0] - frame[1]))
                } else {
                    (frame[0], 0.0)
                };
                mid_sq += mid * mid;
                side_sq += side * side;
                let v = self.lp3400.step(self.hp300.step(mid));
                band_sq += v * v;
                let lo = self.lp250.step(mid);
                low_sq += lo * lo;
                for (k, filt) in self.sub_bands.iter_mut().enumerate() {
                    let sb = filt.step(mid);
                    sub_sq[k] += sb * sb;
                }
            }

            if count == 0 {
                break;
            }

            let rms = (total_sq / (count * self.channels) as f32).sqrt();
            if self.lightweight {
                out.push(WinFeat {
                    rms,
                    vocal_score: 0.0,
                    centroid_hz: 0.0,
                    low_ratio: 0.0,
                    onset: false,
                });
                if count < self.win_frames {
                    break;
                }
                continue;
            }

            let total_mid_side = mid_sq + side_sq + 1e-12;
            let band_ratio = (band_sq / total_mid_side).clamp(0.0, 1.0);
            let low_ratio = (low_sq / total_mid_side).clamp(0.0, 1.0);
            let mid_ratio = if self.channels >= 2 {
                (mid_sq / total_mid_side).clamp(0.0, 1.0)
            } else {
                0.78
            };

            let mut flux = 0.0f32;
            for (k, &sq) in sub_sq.iter().enumerate() {
                let log_e = ((sq / count as f32) + 1e-10).ln();
                flux += (log_e - self.prev_sub_log[k]).max(0.0);
                self.prev_sub_log[k] = log_e;
            }
            // Estimate spectral centroid cheaply from low (<250 Hz), 4 vocal sub-bands, and high residue.
            let sub_sum = sub_sq.iter().sum::<f32>();
            let high_sq = (mid_sq - low_sq - sub_sum).max(0.0);
            let w_sum = low_sq + sub_sum + high_sq + 1e-12;
            let centroid_hz = (low_sq * 140.0
                + sub_sq[0] * 450.0
                + sub_sq[1] * 950.0
                + sub_sq[2] * 1750.0
                + sub_sq[3] * 2800.0
                + high_sq * 5000.0)
                / w_sum;

            // Syllabic formant flux peaks around 0.4..3.5; steady drones sit near 0.
            let flux_norm = (flux / 2.2).clamp(0.0, 1.0);
            let vocal_score = 0.52 * band_ratio + 0.30 * mid_ratio + 0.18 * flux_norm;
            let onset = rms >= QUIET_ABS_RMS && flux >= 0.75;
            out.push(WinFeat { rms, vocal_score, centroid_hz, low_ratio, onset });

            if count < self.win_frames {
                break;
            }
        }
        let _ = self.rate;
        out
    }
}

fn summarize_edge(windows: &[WinFeat]) -> EdgeSignals {
    let mut rms_sum = 0.0f32;
    let mut cent_sum = 0.0f32;
    let mut low_sum = 0.0f32;
    let mut onsets = 0usize;
    let mut n = 0usize;
    for w in windows {
        if w.rms >= SILENCE_RMS {
            rms_sum += w.rms;
            cent_sum += w.centroid_hz;
            low_sum += w.low_ratio;
            if w.onset {
                onsets += 1;
            }
            n += 1;
        }
    }
    if n == 0 {
        return EdgeSignals::default();
    }
    let secs = (n as f32 * 0.050).max(0.05);
    EdgeSignals {
        rms: rms_sum / n as f32,
        centroid_hz: cent_sum / n as f32,
        onset_density: onsets as f32 / secs,
        low_ratio: low_sum / n as f32,
    }
}

/// Apply dual-threshold Schmitt hysteresis across 50 ms windows to locate vocal intervals.
fn detect_vocal_mask(windows: &[WinFeat], body_rms: f32) -> Vec<bool> {
    const ON_THRESH: f32 = 0.54;
    const OFF_THRESH: f32 = 0.41;
    const ON_HOLD: usize = 5;  // 250 ms minimum onset
    const OFF_HOLD: usize = 11; // 550 ms minimum release

    let floor = (body_rms * 0.10).max(QUIET_ABS_RMS);
    let mut mask = vec![false; windows.len()];
    let mut active = false;
    let mut run = 0usize;

    for (i, w) in windows.iter().enumerate() {
        let audible = w.rms >= floor;
        if !active {
            if audible && w.vocal_score >= ON_THRESH {
                run += 1;
                if run >= ON_HOLD {
                    active = true;
                    let start = i + 1 - run;
                    for m in &mut mask[start..=i] {
                        *m = true;
                    }
                    run = 0;
                }
            } else {
                run = 0;
            }
        } else {
            mask[i] = true;
            if !audible || w.vocal_score < OFF_THRESH {
                run += 1;
                if run >= OFF_HOLD {
                    active = false;
                    let clear_from = i + 1 - run;
                    for m in &mut mask[clear_from..=i] {
                        *m = false;
                    }
                    run = 0;
                }
            } else {
                run = 0;
            }
        }
    }
    mask
}

fn detect_natural_fade_out(tail: &[WinFeat], body_rms: f32, tail_silent_wins: usize) -> bool {
    let end = tail.len().saturating_sub(tail_silent_wins);
    if end < 50 || body_rms < QUIET_ABS_RMS * 2.5 {
        return false;
    }
    // Compare the final ~2.5 s before silence against the ~3.5 s preceding it.
    let final_slice = &tail[end - 50..end];
    let prior_start = end.saturating_sub(120);
    let prior_slice = &tail[prior_start..end - 50];
    if prior_slice.len() < 30 {
        return false;
    }
    let avg = |s: &[WinFeat]| s.iter().map(|w| w.rms).sum::<f32>() / s.len() as f32;
    let prior_rms = avg(prior_slice);
    let final_rms = avg(final_slice);
    let last_sec_rms = avg(&tail[end - 20..end]);

    // Also verify a steady downward RMS slope across the final ~5 s (100 windows).
    let slope_win = &tail[end.saturating_sub(100)..end];
    let mut neg_steps = 0usize;
    let mut step_count = 0usize;
    for chunk in slope_win.windows(20).step_by(10) {
        let a = avg(&chunk[..10]);
        let b = avg(&chunk[10..]);
        if b < a {
            neg_steps += 1;
        }
        step_count += 1;
    }
    let steady_down = step_count == 0 || neg_steps * 10 >= step_count * 7;

    steady_down && prior_rms > final_rms * 1.6 && last_sec_rms < (body_rms * 0.20).max(QUIET_ABS_RMS * 1.5)
}

/// L2: Cross-check lyrics vocal timings against scanned audio vocal mask.
fn cross_check_lyrics_and_audio(
    prof: &mut TrackProfile,
    head: &[WinFeat],
    head_mask: &[bool],
    tail: &[WinFeat],
    tail_start: f32,
    tail_mask: &[bool],
) {
    let mut penalty = 0.0f32;
    if !head_mask.is_empty() && prof.first_vocal_start < (head.len() as f32 * 0.050) - 4.0 {
        let idx = ((prof.first_vocal_start / 0.050).round() as usize).min(head_mask.len());
        let span_end = (idx + 120).min(head_mask.len()); // 6 s window after lyrics start
        if span_end > idx + 20 {
            let vocal_hits = head_mask[idx..span_end].iter().filter(|&&v| v).count();
            let audible_hits = head[idx..span_end].iter().filter(|w| w.rms >= SILENCE_RMS).count();
            if audible_hits == 0 || (prof.is_instrumental && vocal_hits * 3 > head_mask.len()) {
                penalty += 0.25;
            }
        }
    }
    if !tail_mask.is_empty() && prof.last_vocal_end > tail_start + 3.0 {
        let rel = ((prof.last_vocal_end - tail_start) / 0.050).round() as usize;
        let start = rel.saturating_sub(80).min(tail_mask.len());
        let end = rel.min(tail_mask.len());
        if end > start + 20 {
            let audible_hits = tail[start..end].iter().filter(|w| w.rms >= SILENCE_RMS).count();
            if audible_hits == 0 {
                penalty += 0.25;
            }
        }
    }
    if penalty > 0.0 {
        prof.confidence = (prof.confidence - penalty).clamp(0.1, 1.0);
        prof.confidence_vec.lyrics = prof.confidence;
    }
}

pub fn low_end_clash_detected(a: &TrackProfile, b: &TrackProfile, battery_saver: bool) -> bool {
    !battery_saver && a.tail_signals.low_ratio >= 0.35 && b.head_signals.low_ratio >= 0.35
}

/// Build or refine a `TrackProfile` from synced lyrics and/or non-blocking RAM audio buffers.
/// Never blocks on network downloads and never promotes `head_only` streams.
pub fn analyze_track(
    track_id: &str,
    duration_secs: f32,
    lyrics: Option<&LyricsSet>,
    shared: Option<&Arc<Shared>>,
) -> TrackProfile {
    analyze_track_with_opts(track_id, duration_secs, lyrics, shared, false)
}

pub fn analyze_track_with_opts(
    track_id: &str,
    duration_secs: f32,
    lyrics: Option<&LyricsSet>,
    shared: Option<&Arc<Shared>>,
    battery_saver: bool,
) -> TrackProfile {
    if duration_secs <= 0.0 || !duration_secs.is_finite() {
        return TrackProfile::empty(0.0);
    }

    if let Some(cached) = get_cached_profile(track_id) {
        let want_tail_upgrade = !cached.has_tail && shared.is_some_and(|s| s.is_complete());
        let want_lyrics_upgrade = cached.source != ProfileSource::Lyrics
            && lyrics.is_some_and(|l| l.sources.iter().any(|s| matches!(s.sync, Sync::Line | Sync::Word)));
        if !want_tail_upgrade && !want_lyrics_upgrade {
            return cached;
        }
    }

    let fallback_loudness = shared.and_then(|s| loudness_db_to_rms(s.loudness_db));

    // Priority 1: Synced lyrics (Sync::Line or Sync::Word), enriched with non-blocking edge signals.
    if let Some(set) = lyrics
        && let Some(mut prof) = profile_from_lyrics(set, duration_secs)
    {
        prof.loudness = fallback_loudness;
        prof.structure = StructureSummary {
            intro_end: prof.first_vocal_start,
            outro_start: prof.last_vocal_end,
            climax_pos: None,
        };
        prof.confidence_vec = ConfidenceVec {
            lyrics: prof.confidence,
            audio: if fallback_loudness.is_some() { 0.45 } else { 0.0 },
            bpm: 0.0,
            structure: (prof.confidence * 0.85).clamp(0.0, 1.0),
        };
        if let Some(s) = shared {
            enrich_edges_from_ram(s, duration_secs, &mut prof, battery_saver);
        }
        put_cached_profile(track_id, prof.clone());
        return prof;
    }

    // Priority 2: Bounded 50 ms audio heuristic on RAM-buffered head (~40 s) and tail (~50 s).
    if let Some(s) = shared
        && let Some(mut prof) = profile_from_audio_ram(s, duration_secs, battery_saver)
    {
        if prof.loudness.is_none() {
            prof.loudness = fallback_loudness;
        }
        put_cached_profile(track_id, prof.clone());
        return prof;
    }

    // Priority 3: No data ready yet.
    let mut empty = TrackProfile::empty(duration_secs);
    empty.loudness = fallback_loudness;
    empty
}

/// Fast non-blocking scan of leading/trailing silence and edge features when vocals came from lyrics.
fn enrich_edges_from_ram(shared: &Arc<Shared>, duration_secs: f32, prof: &mut TrackProfile, battery_saver: bool) {
    let mut head_feats = Vec::new();
    let mut head_mask = Vec::new();
    let mut tail_feats = Vec::new();
    let mut tail_mask = Vec::new();
    let mut tail_start = 0.0f32;

    if let Ok(mut dec) = stream::decoder_cached(shared.clone(), false) {
        let rate = rodio::Source::sample_rate(&dec).get();
        let ch = rodio::Source::channels(&dec).get();
        let mut scanner = WindowScanner::new(rate, ch, battery_saver);
        let scan_secs = (if battery_saver { 6.0f32 } else { 20.0 }).min(duration_secs);
        head_feats = scanner.scan(&mut dec, scan_secs);
        let lead_wins = head_feats.iter().take_while(|w| w.rms < SILENCE_RMS).count();
        prof.lead_silence = ((lead_wins as f32 * 0.050).min(prof.first_vocal_start)).min(MAX_LEAD_SKIP_SECS);
        prof.head_signals = summarize_edge(&head_feats);
        if prof.head_signals.rms > SILENCE_RMS {
            prof.loudness = Some(prof.loudness.map_or(prof.head_signals.rms, |l| 0.5 * (l + prof.head_signals.rms)));
            prof.confidence_vec.audio = 0.70;
        }
        if !battery_saver {
            let body = prof.loudness.unwrap_or(0.05);
            head_mask = detect_vocal_mask(&head_feats, body);
        }
    }
    if shared.is_complete()
        && duration_secs > 8.0
        && let Ok(mut dec) = stream::decoder_cached(shared.clone(), true)
    {
        tail_start = (duration_secs - if battery_saver { 12.0 } else { 24.0 }).max(0.0);
        if rodio::Source::try_seek(&mut dec, Duration::from_secs_f32(tail_start)).is_ok() {
            let rate = rodio::Source::sample_rate(&dec).get();
            let ch = rodio::Source::channels(&dec).get();
            let mut scanner = WindowScanner::new(rate, ch, battery_saver);
            tail_feats = scanner.scan(&mut dec, (duration_secs - tail_start) + 1.0);
            if !tail_feats.is_empty() {
                let tail_wins = tail_feats.iter().rev().take_while(|w| w.rms < SILENCE_RMS).count();
                let max_tail = (duration_secs - prof.last_vocal_end).max(0.0);
                prof.tail_silence = (tail_wins as f32 * 0.050).min(max_tail);
                prof.tail_signals = summarize_edge(&tail_feats);
                let body = prof.loudness.or(Some(prof.tail_signals.rms)).unwrap_or(0.05);
                prof.natural_fade_out = detect_natural_fade_out(&tail_feats, body, tail_wins);
                if !battery_saver {
                    tail_mask = detect_vocal_mask(&tail_feats, body);
                }
            }
        }
    }
    if !battery_saver {
        cross_check_lyrics_and_audio(prof, &head_feats, &head_mask, &tail_feats, tail_start, &tail_mask);
    }
}

fn profile_from_audio_ram(shared: &Arc<Shared>, duration_secs: f32, battery_saver: bool) -> Option<TrackProfile> {
    let mut dec = stream::decoder_cached(shared.clone(), false).ok()?;
    let rate = rodio::Source::sample_rate(&dec).get();
    let ch = rodio::Source::channels(&dec).get();
    let mut scanner = WindowScanner::new(rate, ch, battery_saver);
    let head_target = if battery_saver { 12.0 } else { HEAD_ANALYZE_SECS }.min(duration_secs);
    let head = scanner.scan(&mut dec, head_target);
    let head_secs = head.len() as f32 * 0.050;
    // Need at least 8 s of buffered head audio (or the whole short song) to form a reliable head profile.
    if head_secs < 8.0f32.min(duration_secs * 0.8) {
        return None;
    }

    let head_signals = summarize_edge(&head);
    let head_rms = (head_signals.rms > SILENCE_RMS).then_some(head_signals.rms);
    let body_rms = head_rms.or_else(|| loudness_db_to_rms(shared.loudness_db)).unwrap_or(0.05);
    let lead_wins = head.iter().take_while(|w| w.rms < SILENCE_RMS).count();
    let lead_silence = (lead_wins as f32 * 0.050).min(MAX_LEAD_SKIP_SECS);
    let head_mask = if battery_saver { vec![false; head.len()] } else { detect_vocal_mask(&head, body_rms) };
    let head_first_vocal = head_mask.iter().position(|&v| v).map(|i| i as f32 * 0.050);

    // Tail analysis runs only when the full file is already in RAM (no network wait).
    let mut has_tail = false;
    let mut tail_silence = 0.0f32;
    let mut tail_last_vocal: Option<f32> = None;
    let mut natural_fade_out = false;
    let mut combined_rms = head_rms;
    let mut tail_signals = EdgeSignals::default();
    let mut climax_pos: Option<f32> = None;

    if head_secs >= duration_secs - 0.25 {
        has_tail = true;
        let tail_wins = head.iter().rev().take_while(|w| w.rms < SILENCE_RMS).count();
        tail_silence = tail_wins as f32 * 0.050;
        tail_last_vocal = head_mask.iter().rposition(|&v| v).map(|i| ((i + 1) as f32 * 0.050).min(duration_secs));
        natural_fade_out = detect_natural_fade_out(&head, body_rms, tail_wins);
        tail_signals = head_signals;
    } else if shared.is_complete()
        && let Ok(mut tail_dec) = stream::decoder_cached(shared.clone(), true)
    {
        let tail_win_secs = if battery_saver { 15.0 } else { TAIL_ANALYZE_SECS };
        let tail_start = (duration_secs - tail_win_secs).max(0.0);
        if rodio::Source::try_seek(&mut tail_dec, Duration::from_secs_f32(tail_start)).is_ok() {
            let mut tail_scanner = WindowScanner::new(rate, ch, battery_saver);
            let tail = tail_scanner.scan(&mut tail_dec, tail_win_secs + 2.0);
            let tail_secs = tail.len() as f32 * 0.050;
            if tail_secs >= 8.0f32.min(duration_secs - tail_start - 0.5) {
                has_tail = true;
                tail_signals = summarize_edge(&tail);
                let tail_rms = (tail_signals.rms > SILENCE_RMS).then_some(tail_signals.rms);
                if let (Some(h), Some(t)) = (head_rms, tail_rms) {
                    combined_rms = Some(0.5 * (h + t));
                } else {
                    combined_rms = head_rms.or(tail_rms);
                }
                let eff_body = combined_rms.unwrap_or(body_rms);
                let tail_wins = tail.iter().rev().take_while(|w| w.rms < SILENCE_RMS).count();
                tail_silence = (tail_wins as f32 * 0.050).min(duration_secs);
                let tail_mask = if battery_saver { vec![false; tail.len()] } else { detect_vocal_mask(&tail, eff_body) };
                tail_last_vocal = tail_mask
                    .iter()
                    .rposition(|&v| v)
                    .map(|i| (tail_start + (i + 1) as f32 * 0.050).min(duration_secs - tail_silence));
                natural_fade_out = detect_natural_fade_out(&tail, eff_body, tail_wins);
                if let Some((peak_idx, _)) = tail.iter().enumerate().max_by(|a, b| a.1.rms.total_cmp(&b.1.rms)) {
                    climax_pos = Some((tail_start + peak_idx as f32 * 0.050).min(duration_secs));
                }
            }
        }
    }

    let audible_music = body_rms >= QUIET_ABS_RMS * 1.5;
    let (first_vocal_start, last_vocal_end, is_instrumental, confidence) = match (has_tail, head_first_vocal, tail_last_vocal) {
        // Both head and tail scanned with zero vocal detections on an audible track -> full instrumental.
        (true, None, None) if audible_music && duration_secs >= 15.0 => {
            if battery_saver {
                // Battery Saver skips multi-band vocal detection, so do not mark as instrumental.
                (lead_silence, (duration_secs - tail_silence).max(lead_silence), false, 0.45)
            } else {
                (duration_secs - tail_silence, lead_silence, true, 0.58)
            }
        }
        (true, first, last) => {
            let fv = first.unwrap_or(head_secs).clamp(lead_silence, duration_secs);
            let tail_floor = (duration_secs - TAIL_ANALYZE_SECS).max(fv);
            let lv = last.unwrap_or(tail_floor).clamp(fv.min(duration_secs - tail_silence), (duration_secs - tail_silence).max(0.0));
            let conf = if battery_saver {
                0.45
            } else if first.is_some() || last.is_some() {
                0.62
            } else {
                0.54
            };
            (fv, lv, false, conf)
        }
        // Head-only scan (incoming track B during prefetch): enough to determine B's intro `Ib`.
        (false, first, _) => {
            let fv = first.unwrap_or(head_secs).clamp(lead_silence, duration_secs);
            let conf = if battery_saver {
                0.45
            } else if audible_music && head_secs >= 12.0 {
                0.58
            } else {
                0.52
            };
            (fv, duration_secs, false, conf)
        }
    };

    let bpm_est = shared.tempo.get().copied().flatten();
    let confidence_vec = ConfidenceVec {
        lyrics: 0.0,
        audio: confidence,
        bpm: if bpm_est.is_some() { 0.72 } else { 0.0 },
        structure: (confidence * 0.78).clamp(0.0, 1.0),
    };
    let structure = StructureSummary {
        intro_end: first_vocal_start,
        outro_start: last_vocal_end,
        climax_pos,
    };

    Some(TrackProfile {
        duration: duration_secs,
        lead_silence,
        tail_silence,
        first_vocal_start,
        last_vocal_end,
        loudness: combined_rms,
        confidence,
        source: ProfileSource::Audio,
        is_instrumental,
        natural_fade_out,
        has_tail,
        head_signals,
        tail_signals,
        confidence_vec,
        structure,
    })
}

pub struct OutroLoopOutcome {
    pub loop_data: Option<crate::audio::OutroLoopData>,
    pub decision: &'static str,
    pub reason: String,
    pub analyze_ms: f64,
    pub peak_bytes: usize,
}

/// Analyze only the last 35 s of `shared` to find a beat-aligned 4/8-beat instrumental loop.
/// Runs cheap gates first and checks `cancel` during decode so timeouts/skips abort promptly.
pub fn analyze_outro_loop(
    shared: &Arc<Shared>,
    dur_a: f32,
    lyrics: Option<&LyricsSet>,
    cancel: &std::sync::atomic::AtomicBool,
) -> OutroLoopOutcome {
    use std::sync::atomic::Ordering;
    let started = std::time::Instant::now();

    if dur_a < 30.0 || !dur_a.is_finite() {
        return OutroLoopOutcome {
            loop_data: None,
            decision: "SKIP_GATE",
            reason: "duration < 30s".into(),
            analyze_ms: 0.0,
            peak_bytes: 0,
        };
    }
    if !shared.is_complete() {
        return OutroLoopOutcome {
            loop_data: None,
            decision: "SKIP_GATE",
            reason: "stream not complete in RAM".into(),
            analyze_ms: 0.0,
            peak_bytes: 0,
        };
    }

    let Some(vocal_end) = lyrics.and_then(|set| profile_from_lyrics(set, dur_a)).map(|p| p.last_vocal_end) else {
        return OutroLoopOutcome {
            loop_data: None,
            decision: "SKIP_GATE",
            reason: "no synced lyrics".into(),
            analyze_ms: started.elapsed().as_secs_f64() * 1000.0,
            peak_bytes: 0,
        };
    };
    if (dur_a - vocal_end) < 6.0 {
        return OutroLoopOutcome {
            loop_data: None,
            decision: "SKIP_GATE",
            reason: format!("instrumental tail {:.1}s < 6s (lyrics)", (dur_a - vocal_end).max(0.0)),
            analyze_ms: started.elapsed().as_secs_f64() * 1000.0,
            peak_bytes: 0,
        };
    }

    let mut dec = match stream::decoder_cached(shared.clone(), true) {
        Ok(d) => d,
        Err(e) => {
            return OutroLoopOutcome {
                loop_data: None,
                decision: "CROSSFADE",
                reason: format!("decoder_cached failed: {e}"),
                analyze_ms: started.elapsed().as_secs_f64() * 1000.0,
                peak_bytes: 0,
            };
        }
    };

    let rate = rodio::Source::sample_rate(&dec).get().max(1);
    let ch = rodio::Source::channels(&dec).get().max(1) as usize;
    let tail_start = (dur_a - 35.0).max(0.0);
    if rodio::Source::try_seek(&mut dec, std::time::Duration::from_secs_f32(tail_start)).is_err() {
        return OutroLoopOutcome {
            loop_data: None,
            decision: "CROSSFADE",
            reason: "tail seek failed".into(),
            analyze_ms: started.elapsed().as_secs_f64() * 1000.0,
            peak_bytes: 0,
        };
    }

    let max_frames = (36.0 * rate as f32) as usize;
    let mut interleaved: Vec<f32> = Vec::with_capacity(max_frames.min(rate as usize * 36) * ch);
    let mut mono: Vec<f32> = Vec::with_capacity(max_frames.min(rate as usize * 36));
    let mut frames_decoded = 0usize;

    'decode: while frames_decoded < max_frames {
        if (frames_decoded & 2047) == 0 && cancel.load(Ordering::Relaxed) {
            return OutroLoopOutcome {
                loop_data: None,
                decision: "CANCELLED",
                reason: "timeout or track changed".into(),
                analyze_ms: started.elapsed().as_secs_f64() * 1000.0,
                peak_bytes: (interleaved.capacity() + mono.capacity()) * 4,
            };
        }
        let mut sum = 0.0f32;
        for _ in 0..ch {
            let Some(raw) = dec.next() else {
                break 'decode;
            };
            let s = if raw.is_finite() { raw.clamp(-1.0, 1.0) } else { 0.0 };
            interleaved.push(s);
            sum += s;
        }
        mono.push(sum / ch as f32);
        frames_decoded += 1;
    }

    let peak_bytes = (interleaved.capacity() + mono.capacity()) * std::mem::size_of::<f32>();
    select_outro_loop_from_pcm(&interleaved, &mono, rate, ch, tail_start, vocal_end, cancel, started, peak_bytes)
}

#[allow(clippy::too_many_arguments)]
fn select_outro_loop_from_pcm(
    interleaved: &[f32],
    mono: &[f32],
    rate: u32,
    ch: usize,
    tail_start: f32,
    vocal_end: f32,
    cancel: &std::sync::atomic::AtomicBool,
    started: std::time::Instant,
    peak_bytes: usize,
) -> OutroLoopOutcome {
    use std::sync::atomic::Ordering;

    if rate == 0 || ch == 0 || mono.len() < rate as usize * 8 || interleaved.len() < mono.len().saturating_mul(ch) {
        return OutroLoopOutcome {
            loop_data: None,
            decision: "CROSSFADE",
            reason: "decoded tail < 8s or invalid format".into(),
            analyze_ms: started.elapsed().as_secs_f64() * 1000.0,
            peak_bytes,
        };
    }
    if cancel.load(Ordering::Relaxed) {
        return OutroLoopOutcome {
            loop_data: None,
            decision: "CANCELLED",
            reason: "timeout before DSP".into(),
            analyze_ms: started.elapsed().as_secs_f64() * 1000.0,
            peak_bytes,
        };
    }

    let clean_mono: Vec<f32> = mono.iter().map(|&s| if s.is_finite() { s.clamp(-1.0, 1.0) } else { 0.0 }).collect();
    if clean_mono.iter().fold(0.0f32, |m, &s| m.max(s.abs())) <= 1e-4 {
        return OutroLoopOutcome {
            loop_data: None,
            decision: "CROSSFADE",
            reason: "silent audio tail".into(),
            analyze_ms: started.elapsed().as_secs_f64() * 1000.0,
            peak_bytes,
        };
    }

    let tempo = match stratum_dsp::analyze_bpm(&clean_mono, rate, &stratum_dsp::AnalysisConfig::default()) {
        Ok(t) => t,
        Err(e) => {
            return OutroLoopOutcome {
                loop_data: None,
                decision: "CROSSFADE",
                reason: format!("stratum-dsp error: {e}"),
                analyze_ms: started.elapsed().as_secs_f64() * 1000.0,
                peak_bytes,
            };
        }
    };

    if tempo.bpm <= 0.0 || tempo.bpm_confidence < 0.50 || tempo.grid_stability < 0.40 {
        return OutroLoopOutcome {
            loop_data: None,
            decision: "CROSSFADE",
            reason: format!(
                "unstable beat (bpm={:.1}, conf={:.2}, grid={:.2})",
                tempo.bpm, tempo.bpm_confidence, tempo.grid_stability
            ),
            analyze_ms: started.elapsed().as_secs_f64() * 1000.0,
            peak_bytes,
        };
    }

    let total_tail_s = clean_mono.len() as f32 / rate as f32;
    let win = (rate as usize / 2).max(1);
    let Some(end_idx) = tempo
        .beat_grid
        .beats
        .iter()
        .enumerate()
        .rev()
        .find(|(_, b)| {
            if !b.is_finite() || **b > total_tail_s - 0.1 || **b < 2.0 {
                return false;
            }
            let center = (**b * rate as f32) as usize;
            let lo = center.saturating_sub(win);
            let hi = center.min(clean_mono.len());
            let Some(slice) = clean_mono.get(lo..hi) else {
                return false;
            };
            if slice.is_empty() {
                return false;
            }
            let rms = (slice.iter().map(|s| s * s).sum::<f32>() / slice.len() as f32).sqrt();
            rms >= 0.01
        })
        .map(|(i, _)| i)
    else {
        return OutroLoopOutcome {
            loop_data: None,
            decision: "CROSSFADE",
            reason: "no audible end beat".into(),
            analyze_ms: started.elapsed().as_secs_f64() * 1000.0,
            peak_bytes,
        };
    };

    let mut best: Option<(usize, f32, f32, f32)> = None;
    for &n_beats in &[8usize, 4] {
        let Some(start_idx) = end_idx.checked_sub(n_beats) else {
            continue;
        };
        let (Some(&t_start), Some(&t_end)) = (tempo.beat_grid.beats.get(start_idx), tempo.beat_grid.beats.get(end_idx)) else {
            continue;
        };
        if (tail_start + t_start) < vocal_end + 0.5 {
            continue;
        }
        let s0 = (t_start * rate as f32) as usize;
        let e0 = ((t_end * rate as f32) as usize).min(clean_mono.len());
        if e0 <= s0 + win {
            continue;
        }
        let mid = s0 + (e0 - s0) / 2;
        let (Some(sl1), Some(sl2)) = (clean_mono.get(s0..mid), clean_mono.get(mid..e0)) else {
            continue;
        };
        let rms = |sl: &[f32]| (sl.iter().map(|x| x * x).sum::<f32>() / sl.len().max(1) as f32).sqrt();
        let drop_db = 20.0 * rms(sl1).max(1e-6).log10() - 20.0 * rms(sl2).max(1e-6).log10();
        if drop_db >= 6.0 {
            continue;
        }
        let sub = (rate as usize / 50).max(1);
        let (Some(w_a), Some(w_b)) = (clean_mono.get(s0..s0 + win), clean_mono.get(e0..e0 + win)) else {
            continue;
        };
        let env = |w: &[f32]| -> Vec<f32> {
            w.chunks(sub)
                .map(|c| (c.iter().map(|x| x * x).sum::<f32>() / c.len().max(1) as f32).sqrt())
                .collect()
        };
        let a = env(w_a);
        let b = env(w_b);
        let n = a.len().min(b.len());
        let (Some(sa), Some(sb)) = (a.get(..n), b.get(..n)) else {
            continue;
        };
        let dot: f32 = sa.iter().zip(sb).map(|(x, y)| x * y).sum();
        let na: f32 = sa.iter().map(|x| x * x).sum::<f32>().sqrt();
        let nb: f32 = sb.iter().map(|x| x * x).sum::<f32>().sqrt();
        let sim = if na > 1e-6 && nb > 1e-6 { (dot / (na * nb)).clamp(0.0, 1.0) } else { 0.0 };
        if sim >= 0.70 && best.is_none_or(|(_, _, _, ps)| sim > ps) {
            best = Some((n_beats, t_start, t_end, sim));
        }
    }

    let Some((n_beats, t_start, t_end, sim)) = best else {
        return OutroLoopOutcome {
            loop_data: None,
            decision: "CROSSFADE",
            reason: "no loop candidate passed fade/vocal/similarity gates".into(),
            analyze_ms: started.elapsed().as_secs_f64() * 1000.0,
            peak_bytes,
        };
    };

    let s_frame = (t_start * rate as f32) as usize;
    let e_frame = ((t_end * rate as f32) as usize).min(clean_mono.len());
    let Some(slice) = interleaved.get(s_frame.saturating_mul(ch)..e_frame.saturating_mul(ch)) else {
        return OutroLoopOutcome {
            loop_data: None,
            decision: "CROSSFADE",
            reason: "invalid loop frame bounds".into(),
            analyze_ms: started.elapsed().as_secs_f64() * 1000.0,
            peak_bytes,
        };
    };
    let samples: Vec<f32> = slice.iter().map(|&s| if s.is_finite() { s.clamp(-1.0, 1.0) } else { 0.0 }).collect();
    let trigger_frame = ((tail_start + t_end) * rate as f32) as u64;

    OutroLoopOutcome {
        loop_data: Some(crate::audio::OutroLoopData {
            samples,
            channels: ch,
            sample_rate: rate,
            trigger_frame,
            max_repeats: 2,
        }),
        decision: "LOOP",
        reason: format!("{n_beats} beats @ {:.1} BPM (conf={:.2}, sim={sim:.2})", tempo.bpm, tempo.bpm_confidence),
        analyze_ms: started.elapsed().as_secs_f64() * 1000.0,
        peak_bytes,
    }
}

// ------------------------------------------------------------------- Unit Tests

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics::{Lyrics, Part, Provider};

    fn mk_profile(
        dur: f32,
        lead: f32,
        first_v: f32,
        last_v: f32,
        tail: f32,
        conf: f32,
        src: ProfileSource,
    ) -> TrackProfile {
        TrackProfile {
            duration: dur,
            lead_silence: lead,
            tail_silence: tail,
            first_vocal_start: first_v,
            last_vocal_end: last_v,
            loudness: Some(0.15),
            confidence: conf,
            source: src,
            is_instrumental: false,
            natural_fade_out: false,
            has_tail: src != ProfileSource::None,
            head_signals: EdgeSignals::default(),
            tail_signals: EdgeSignals::default(),
            confidence_vec: ConfidenceVec {
                lyrics: if src == ProfileSource::Lyrics { conf } else { 0.0 },
                audio: if src == ProfileSource::Audio { conf } else { 0.0 },
                bpm: 0.0,
                structure: 0.5,
            },
            structure: StructureSummary {
                intro_end: first_v,
                outro_start: last_v,
                climax_pos: None,
            },
        }
    }

    #[test]
    fn plan_transition_table_cases_and_vocal_invariants() {
        let cfg = TransitionSettings {
            smart_enabled: true,
            d_max: 8.0,
            consecutive_album: false,
            automix: false,
            bpm_a: None,
            battery_saver: false,
            ..Default::default()
        };

        // 1. Instrumental outro (Oa = 10 s, capped to Tcap = 6 s) + instrumental intro (Ib = 7 s) -> OVERLAP
        let a_inst_outro = mk_profile(200.0, 0.2, 10.0, 189.0, 1.0, 0.90, ProfileSource::Lyrics);
        let b_inst_intro = mk_profile(210.0, 0.5, 7.5, 200.0, 1.0, 0.90, ProfileSource::Lyrics);
        let p1 = plan_transition(&a_inst_outro, &b_inst_intro, &cfg);
        assert_eq!(p1.tipe, TransitionType::Overlap);
        assert!((p1.a_cut - 195.0).abs() < 1e-4, "A_cut should cap outro to last_vocal_end + 6s");
        assert!((p1.durasi - 5.7).abs() < 1e-4, "D = min(6 - 0.3, 7 - 0.3, 8) = 5.7");
        assert_eq!(p1.b_start_offset, 0.5);
        // Check vocal invariants:
        // (a) A's vocals ended before overlap begins at a_trigger_pos
        assert!(p1.a_trigger_pos >= a_inst_outro.last_vocal_end + MARGIN_SECS - 1e-4);
        // (b) B's vocals occur strictly AFTER A_cut!
        let b_vocal_on_a_timeline = p1.a_trigger_pos + (b_inst_intro.first_vocal_start - p1.b_start_offset);
        assert!(
            b_vocal_on_a_timeline >= p1.a_cut + MARGIN_SECS - 1e-4,
            "B vocal ({b_vocal_on_a_timeline}) must never land before A_cut ({})",
            p1.a_cut
        );

        // 2. Instrumental outro (Oa = 5 s) + immediate vocals on B (Ib = 0.4 s) -> CLEAN HANDOFF
        let b_immediate = mk_profile(180.0, 0.2, 0.6, 175.0, 0.5, 0.88, ProfileSource::Lyrics);
        let p2 = plan_transition(&a_inst_outro, &b_immediate, &cfg);
        assert_eq!(p2.tipe, TransitionType::CleanHandoff);
        assert!((p2.durasi - 0.4).abs() < 1e-4);
        assert_eq!(p2.a_trigger_pos, p2.a_cut, "B starts right at A_cut so fade-out never masks B");

        // 3. A sings until the end (Oa = 0.5 s < Dmin) -> GAPLESS (0.15 s micro-crossfade)
        let a_vocal_to_end = mk_profile(190.0, 0.0, 4.0, 189.0, 0.5, 0.90, ProfileSource::Lyrics);
        let p3 = plan_transition(&a_vocal_to_end, &b_inst_intro, &cfg);
        assert_eq!(p3.tipe, TransitionType::Gapless);
        assert!((p3.durasi - 0.15).abs() < 1e-4);
        assert_eq!(p3.kurva, TransitionCurve::MicroAntiClick);

        // 4. Low confidence (< 0.5) -> FALLBACK
        let b_low_conf = mk_profile(200.0, 0.0, 8.0, 190.0, 0.0, 0.42, ProfileSource::Audio);
        let p4 = plan_transition(&a_inst_outro, &b_low_conf, &cfg);
        assert_eq!(p4.tipe, TransitionType::Fallback);

        // 5. Consecutive album tracks with continuous boundary -> PURE GAPLESS
        let a_album = mk_profile(200.0, 0.0, 5.0, 199.8, 0.02, 0.92, ProfileSource::Lyrics);
        let b_album = mk_profile(210.0, 0.01, 0.2, 205.0, 0.0, 0.92, ProfileSource::Lyrics);
        let mut album_cfg = cfg.clone();
        album_cfg.consecutive_album = true;
        let p5 = plan_transition(&a_album, &b_album, &album_cfg);
        assert_eq!(p5.tipe, TransitionType::PureGapless);
        assert_eq!(p5.durasi, 0.0);

        // 6. Full instrumental tracks -> treated as instrumental (not "no data") and must NOT chop A at 6s!
        let mut a_full_inst = mk_profile(180.0, 0.0, 180.0, 0.0, 0.5, 0.85, ProfileSource::Lyrics);
        a_full_inst.is_instrumental = true;
        let mut b_full_inst = mk_profile(195.0, 0.4, 195.0, 0.4, 0.0, 0.60, ProfileSource::Audio);
        b_full_inst.is_instrumental = true;
        let p6 = plan_transition(&a_full_inst, &b_full_inst, &cfg);
        assert_eq!(p6.tipe, TransitionType::Overlap);
        assert!((p6.a_cut - 179.5).abs() < 1e-4, "Full instrumental A must play to its real end");

        // 7. Extreme / edge values: short track < 20s, negative raw Oa/Ib, natural fade-out
        let a_short = mk_profile(15.0, 0.0, 1.0, 10.0, 0.0, 0.95, ProfileSource::Lyrics);
        assert_eq!(plan_transition(&a_short, &b_inst_intro, &cfg).tipe, TransitionType::Fallback);

        // Negative raw Oa (last_vocal_end slightly past duration - tail_silence) and negative raw Ib
        let a_neg_oa = mk_profile(180.0, 0.0, 5.0, 179.5, 2.0, 0.85, ProfileSource::Lyrics);
        let b_neg_ib = mk_profile(180.0, 2.0, 1.0, 170.0, 0.0, 0.85, ProfileSource::Lyrics);
        let p_neg = plan_transition(&a_neg_oa, &b_neg_ib, &cfg);
        assert_eq!(p_neg.tipe, TransitionType::Gapless);
        assert!(p_neg.durasi >= 0.0 && p_neg.a_trigger_pos <= p_neg.a_cut);

        // Natural fade-out on A does not stack an equal-power fade-out
        let mut a_nat = a_inst_outro.clone();
        a_nat.last_vocal_end = 194.0;
        a_nat.natural_fade_out = true;
        let p_nat = plan_transition(&a_nat, &b_inst_intro, &cfg);
        assert_eq!(p_nat.tipe, TransitionType::Overlap);
        assert_eq!(p_nat.kurva, TransitionCurve::NaturalTail);
    }

    #[test]
    fn overlap_never_places_b_vocal_before_a_cut_across_grid() {
        for oa in [1.8f32, 2.5, 4.0, 6.0, 12.0] {
            for ib in [1.8f32, 2.2, 5.0, 9.0] {
                for lead_b in [0.0f32, 0.4, 1.5] {
                    for d_max in [2.0f32, 5.0, 8.0, 12.0] {
                        for bpm in [None, Some(95.0), Some(128.0), Some(172.0)] {
                            let a = mk_profile(200.0, 0.0, 8.0, 199.0 - oa, 1.0, 0.9, ProfileSource::Lyrics);
                            let b = mk_profile(200.0, lead_b, lead_b + ib, 190.0, 0.0, 0.9, ProfileSource::Lyrics);
                            let cfg = TransitionSettings {
                                smart_enabled: true,
                                d_max,
                                consecutive_album: false,
                                automix: bpm.is_some(),
                                bpm_a: bpm,
                                battery_saver: false,
                                ..Default::default()
                            };
                            let plan = plan_transition(&a, &b, &cfg);
                            if plan.tipe == TransitionType::Overlap {
                                assert!(plan.a_trigger_pos >= a.last_vocal_end + MARGIN_SECS - 1e-3);
                                let b_vocal_at = plan.a_trigger_pos + (b.first_vocal_start - plan.b_start_offset);
                                assert!(
                                    b_vocal_at >= plan.a_cut + MARGIN_SECS - 1e-3,
                                    "B vocal at {b_vocal_at} < A_cut {} (oa={oa}, ib={ib}, d_max={d_max}, bpm={bpm:?})",
                                    plan.a_cut
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn lyrics_extraction_handles_bg_vocals_mid_song_gaps_and_disordered_lrc() {
        // Long instrumental gap in the middle + background vocal Part at the end must NOT end vocals early.
        let lines = vec![
            Line {
                start: 6_200,
                dur: 3_000,
                text: "First verse".into(),
                parts: vec![Part { start: 6_100, dur: 1_000, text: "First".into(), bg: false }],
                ..Default::default()
            },
            Line {
                start: 9_200,
                dur: 45_000,
                text: String::new(),
                instrumental: true,
                ..Default::default()
            },
            Line {
                start: 150_000,
                dur: 4_000,
                text: "Final chorus (yeah)".into(),
                parts: vec![
                    Part { start: 150_000, dur: 2_500, text: "Final chorus".into(), bg: false },
                    Part { start: 153_000, dur: 2_500, text: "(yeah)".into(), bg: true },
                ],
                ..Default::default()
            },
        ];
        let set = LyricsSet {
            sources: vec![Lyrics {
                lines,
                sync: Sync::Word,
                provider: Provider::BLyricsRich,
                language: None,
                songwriters: Vec::new(),
            }],
        };
        let prof = profile_from_lyrics(&set, 170.0).expect("valid profile");
        assert!((prof.first_vocal_start - 6.1).abs() < 1e-3);
        assert!((prof.last_vocal_end - 155.5).abs() < 1e-3, "bg vocal part extends last_vocal_end");
        assert!(prof.confidence >= 0.85);

        // Heavily disordered timestamps are rejected.
        let bad_lines = vec![
            Line { start: 120_000, dur: 2_000, text: "Line A".into(), ..Default::default() },
            Line { start: 30_000, dur: 2_000, text: "Line B".into(), ..Default::default() },
            Line { start: 90_000, dur: 2_000, text: "Line C".into(), ..Default::default() },
            Line { start: 10_000, dur: 2_000, text: "Line D".into(), ..Default::default() },
        ];
        let bad_set = LyricsSet {
            sources: vec![Lyrics {
                lines: bad_lines,
                sync: Sync::Line,
                provider: Provider::LrclibSynced,
                language: None,
                songwriters: Vec::new(),
            }],
        };
        assert!(profile_from_lyrics(&bad_set, 180.0).is_none());
    }

    #[test]
    fn loudness_gain_is_bounded_and_never_clips() {
        // Quiet B boosted moderately when A is louder, capped at +3 dB (~1.413).
        let boost = compute_loudness_gain(Some(0.18), Some(0.08));
        assert!(boost > 1.35 && boost <= 1.42);
        // Already-loud B (0.30 RMS) is limited by anti-clipping ceiling (0.32 / 0.30 = 1.066).
        let safe = compute_loudness_gain(Some(0.45), Some(0.30));
        assert!(safe * 0.30 <= 0.321);
        // Very loud B attenuated by at most -6 dB (0.5).
        let cut = compute_loudness_gain(Some(0.05), Some(0.35));
        assert!((cut - 0.5).abs() < 0.01);
    }

    #[test]
    fn l4_selects_lowest_cost_and_records_runner_up() {
        let a = mk_profile(200.0, 0.2, 10.0, 189.0, 1.0, 0.90, ProfileSource::Lyrics);
        let b = mk_profile(210.0, 0.5, 7.5, 200.0, 1.0, 0.90, ProfileSource::Lyrics);
        let cfg = TransitionSettings {
            smart_enabled: true,
            d_max: 8.0,
            consecutive_album: false,
            automix: true,
            bpm_a: Some(120.0),
            battery_saver: false,
            ..Default::default()
        };
        let plan = plan_transition(&a, &b, &cfg);
        assert_eq!(plan.tipe, TransitionType::Overlap);
        let ru = plan.runner_up.as_ref().expect("runner-up recorded");
        assert!(ru.total_cost >= plan.chosen_cost);
    }

    #[test]
    fn l7_validation_rejects_invalid_and_falls_back() {
        let valid_p = TransitionPlan {
            tipe: TransitionType::Overlap,
            a_trigger_pos: 185.0,
            a_cut: 190.0,
            b_start_offset: 0.5,
            durasi: 5.0,
            kurva: TransitionCurve::EqualPower,
            gain_b: 1.0,
            alasan: "ok".into(),
            compat_score: 0.8,
            chosen_cost: 1.0,
            runner_up: None,
            confidence_a: ConfidenceVec::default(),
            confidence_b: ConfidenceVec::default(),
        };
        assert!(validate_candidate(&valid_p, 200.0, 200.0, 180.0, 7.0, false, false, &DEFAULT_TUNING).is_ok());

        // B vocal collides before A_cut -> rejected by L7
        let mut bad_b = valid_p.clone();
        assert!(validate_candidate(&bad_b, 200.0, 200.0, 180.0, 2.0, false, false, &DEFAULT_TUNING).is_err());

        // Gain exceeding anti-clipping ceiling -> rejected by L7
        bad_b.gain_b = 2.5;
        assert!(validate_candidate(&bad_b, 200.0, 200.0, 180.0, 7.0, false, false, &DEFAULT_TUNING).is_err());
    }

    #[test]
    fn local_benchmark_evaluates_cached_pairs_and_skips_incomplete() {
        let tracks = vec![
            ("t1".to_owned(), mk_profile(200.0, 0.2, 8.0, 190.0, 1.0, 0.9, ProfileSource::Lyrics)),
            ("t2".to_owned(), mk_profile(210.0, 0.4, 7.0, 200.0, 1.0, 0.9, ProfileSource::Lyrics)),
            ("t3".to_owned(), mk_profile(195.0, 0.0, 4.0, 194.0, 0.5, 0.9, ProfileSource::Lyrics)),
            ("t_low".to_owned(), mk_profile(190.0, 0.0, 5.0, 180.0, 0.0, 0.2, ProfileSource::Audio)),
        ];

        let summary = run_benchmark_from_profiles(6, &tracks, &TransitionSettings::default());
        assert_eq!(summary.requested, 6);
        assert_eq!(summary.evaluated + summary.skipped, 6);
        assert!(summary.evaluated > 0);
    }

    #[test]
    fn l1_downbeat_snaps_to_nearest_bar_within_range() {
        // 120 BPM -> 1 bar (4 beats) = 2.0 s.
        let snapped = nearest_downbeat(185.3, 120.0, 0.8, 0.5).expect("confident BPM snaps to 186.0");
        assert!((snapped - 186.0).abs() < 1e-4);
        assert!(nearest_downbeat(185.3, 120.0, 0.2, 0.5).is_none(), "low BPM confidence must not snap");
        assert!(nearest_downbeat(185.0, 20.0, 0.9, 0.5).is_none(), "out-of-range BPM must not snap");
    }

    #[test]
    fn l2_cross_check_adjusts_confidence_for_agreement_and_mismatch() {
        let mut prof = mk_profile(200.0, 0.0, 1.0, 189.0, 1.0, 0.85, ProfileSource::Lyrics);
        let silent = WinFeat {
            rms: 0.0,
            vocal_score: 0.0,
            centroid_hz: 0.0,
            low_ratio: 0.0,
            onset: false,
        };
        let audible = WinFeat {
            rms: 0.15,
            vocal_score: 0.10,
            centroid_hz: 1200.0,
            low_ratio: 0.30,
            onset: true,
        };
        // 160 windows = 8 s head; vocals start at 1.0 s (idx 20).
        let head_agree = vec![audible; 160];
        let head_mask_agree = vec![true; 160];
        cross_check_lyrics_and_audio(&mut prof, &head_agree, &head_mask_agree, &[], 150.0, &[]);
        assert!((prof.confidence - 0.85).abs() < 1e-4);

        // Mismatch: lyrics say vocals at 1.0 s, but audio head is completely silent.
        let head_silent = vec![silent; 160];
        let head_mask_silent = vec![false; 160];
        cross_check_lyrics_and_audio(&mut prof, &head_silent, &head_mask_silent, &[], 150.0, &[]);
        assert!(prof.confidence < 0.85);
        assert!((prof.confidence_vec.lyrics - prof.confidence).abs() < 1e-4);
    }

    #[test]
    fn l3_compatibility_score_rewards_matching_tracks_and_half_double_tempo() {
        let mut a = mk_profile(200.0, 0.0, 8.0, 190.0, 1.0, 0.90, ProfileSource::Lyrics);
        a.tail_signals = EdgeSignals {
            rms: 0.14,
            centroid_hz: 1100.0,
            onset_density: 1.5,
            low_ratio: 0.35,
        };
        let mut b_match = mk_profile(210.0, 0.0, 8.0, 200.0, 1.0, 0.90, ProfileSource::Lyrics);
        b_match.head_signals = EdgeSignals {
            rms: 0.14,
            centroid_hz: 1150.0,
            onset_density: 1.5,
            low_ratio: 0.35,
        };
        let mut b_clash = mk_profile(210.0, 0.0, 8.0, 200.0, 1.0, 0.90, ProfileSource::Lyrics);
        b_clash.loudness = Some(0.02);
        b_clash.head_signals = EdgeSignals {
            rms: 0.02,
            centroid_hz: 3200.0,
            onset_density: 4.0,
            low_ratio: 0.10,
        };

        let score_match = compatibility_score(&a, &b_match, Some(128.0), Some(64.0), &DEFAULT_TUNING);
        let score_clash = compatibility_score(&a, &b_clash, Some(128.0), Some(95.0), &DEFAULT_TUNING);
        assert!(score_match > score_clash + 0.25);
        assert!(low_end_clash_detected(&a, &b_match, false));
        assert!(!low_end_clash_detected(&a, &b_match, true));
    }

    #[test]
    fn l6_intensity_mood_and_feedback_adjust_aggressiveness() {
        let a = mk_profile(200.0, 0.2, 10.0, 189.0, 1.0, 0.90, ProfileSource::Lyrics);
        let b = mk_profile(210.0, 0.5, 7.5, 200.0, 1.0, 0.90, ProfileSource::Lyrics);
        let gentle = plan_transition(
            &a,
            &b,
            &TransitionSettings {
                intensity: TransitionIntensity::Gentle,
                ..Default::default()
            },
        );
        let bold = plan_transition(
            &a,
            &b,
            &TransitionSettings {
                intensity: TransitionIntensity::Bold,
                playlist_mood_context: true,
                ..Default::default()
            },
        );
        assert_eq!(gentle.tipe, TransitionType::Overlap);
        assert_eq!(bold.tipe, TransitionType::Overlap);
        assert!(bold.durasi >= gentle.durasi);

        let mut fb = TransitionFeedback::default();
        assert!((fb.aggressiveness_scale() - 1.0).abs() < 1e-4);
        fb.record_skip_or_seek();
        fb.record_skip_or_seek();
        assert!(fb.aggressiveness_scale() < 1.0);
        for _ in 0..8 {
            fb.record_stable();
        }
        assert!(fb.aggressiveness_scale() >= 0.95);
        fb.reset();
        assert_eq!(fb.skips_near_transition, 0);
        assert!((fb.aggressiveness_scale() - 1.0).abs() < 1e-4);
    }

    #[test]
    fn outro_loop_handles_silent_short_mono_nan_and_corrupt() {
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let now = std::time::Instant::now();
        let rate = 48_000u32;

        let silent_mono = vec![0.0f32; rate as usize * 10];
        let silent_st = vec![0.0f32; rate as usize * 10 * 2];
        let r1 = select_outro_loop_from_pcm(&silent_st, &silent_mono, rate, 2, 100.0, 90.0, &cancel, now, 0);
        assert!(r1.loop_data.is_none());
        assert_eq!(r1.decision, "CROSSFADE");

        let short_mono = vec![0.2f32; rate as usize * 2];
        let short_st = vec![0.2f32; rate as usize * 2 * 2];
        let r2 = select_outro_loop_from_pcm(&short_st, &short_mono, rate, 2, 10.0, 0.0, &cancel, now, 0);
        assert!(r2.loop_data.is_none());
        assert_eq!(r2.decision, "CROSSFADE");

        let mono_10s: Vec<f32> = (0..rate as usize * 10)
            .map(|i| if i % 24_000 < 500 { 0.8 } else { 0.0 })
            .collect();
        let r3 = select_outro_loop_from_pcm(&mono_10s, &mono_10s, rate, 1, 100.0, 90.0, &cancel, now, 0);
        assert!(r3.decision == "LOOP" || r3.decision == "CROSSFADE");

        let nan_mono = vec![f32::NAN; rate as usize * 10];
        let nan_st = vec![f32::INFINITY; rate as usize * 10 * 2];
        let r4 = select_outro_loop_from_pcm(&nan_st, &nan_mono, rate, 2, 100.0, 90.0, &cancel, now, 0);
        assert!(r4.loop_data.is_none());
        assert_eq!(r4.decision, "CROSSFADE");

        let corrupt = Shared::from_bytes_with_format(vec![0xff, 0x00, 0x13, 0x37], 60_000, None, crate::stream::Format::Aac, None);
        let lyr = LyricsSet {
            sources: vec![Lyrics {
                lines: vec![Line { start: 1000, dur: 2000, ..Default::default() }],
                sync: Sync::Line,
                provider: Provider::LrclibSynced,
                language: None,
                songwriters: vec![],
            }],
        };
        let r5 = analyze_outro_loop(&corrupt, 60.0, Some(&lyr), &cancel);
        assert!(r5.loop_data.is_none());
        assert_eq!(r5.decision, "CROSSFADE");
    }
}

// ------------------------------------------------------------------- Local Benchmark (L7)

#[derive(Clone, Debug, Default)]
pub struct BenchSummary {
    pub requested: usize,
    pub evaluated: usize,
    pub skipped: usize,
    pub overlap: usize,
    pub clean_handoff: usize,
    pub gapless: usize,
    pub fallback: usize,
    pub avg_cost: f32,
}

impl BenchSummary {
    pub fn summary_line(&self) -> String {
        format!(
            "Evaluated {}/{} pairs ({} skipped): {} overlap, {} handoff, {} gapless, {} fallback (avg cost {:.2})",
            self.evaluated,
            self.requested,
            self.skipped,
            self.overlap,
            self.clean_handoff,
            self.gapless,
            self.fallback,
            self.avg_cost
        )
    }
}

/// Evaluate `n` random pairs from locally cached profiles only (never triggers network or audio).
pub fn run_local_benchmark(n: usize, data_dir: &Path, settings: &TransitionSettings) -> BenchSummary {
    if n == 0 {
        return BenchSummary::default();
    }
    let cache_file = data_dir.join("cache").join("track_profiles.json");
    let loaded: HashMap<String, TrackProfile> = std::fs::read(&cache_file)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let suffix = format!("@v{PROFILE_ALGO_VERSION}");
    let mut tracks: Vec<(String, TrackProfile)> = loaded
        .into_iter()
        .filter_map(|(k, v)| k.strip_suffix(&suffix).map(|id| (id.to_owned(), v)))
        .collect();
    tracks.sort_by(|a, b| a.0.cmp(&b.0));

    if tracks.len() < 2 {
        log::info!(
            "transition bench: only {} cached track(s) in {}; {} skipped",
            tracks.len(),
            cache_file.display(),
            n
        );
        return BenchSummary { requested: n, skipped: n, ..Default::default() };
    }
    run_benchmark_from_profiles(n, &tracks, settings)
}

pub fn run_benchmark_from_profiles(
    n: usize,
    tracks: &[(String, TrackProfile)],
    settings: &TransitionSettings,
) -> BenchSummary {
    let mut summary = BenchSummary { requested: n, ..Default::default() };
    if n == 0 || tracks.len() < 2 {
        summary.skipped = n;
        return summary;
    }

    let mut state = (n as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (tracks.len() as u64).wrapping_add(1);
    let mut next_rand = || -> usize {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state as usize
    };

    let mut total_cost = 0.0f32;
    log::info!("transition bench: testing {n} random pairs from {} locally cached tracks", tracks.len());
    log::info!("{:<26} | {:<12} | {:>6} | {:>6} | {:>8} | {}", "pair", "type", "dur", "score", "ru_cost", "reason");

    for _ in 0..n {
        let ia = next_rand() % tracks.len();
        let mut ib = next_rand() % tracks.len();
        if ib == ia {
            ib = (ia + 1) % tracks.len();
        }
        let (id_a, prof_a) = &tracks[ia];
        let (id_b, prof_b) = &tracks[ib];

        if prof_a.source == ProfileSource::None
            || prof_b.source == ProfileSource::None
            || !prof_a.has_tail
            || prof_a.confidence < DEFAULT_TUNING.min_confidence
            || prof_b.confidence < DEFAULT_TUNING.min_confidence
            || prof_a.duration < DEFAULT_TUNING.min_track_secs
            || prof_b.duration < DEFAULT_TUNING.min_track_secs
        {
            summary.skipped += 1;
            continue;
        }

        let plan = plan_transition(prof_a, prof_b, settings);
        summary.evaluated += 1;
        total_cost += plan.chosen_cost;
        match plan.tipe {
            TransitionType::Overlap => summary.overlap += 1,
            TransitionType::CleanHandoff => summary.clean_handoff += 1,
            TransitionType::Gapless | TransitionType::PureGapless => summary.gapless += 1,
            TransitionType::Fallback => summary.fallback += 1,
        }
        let ru_cost = plan
            .runner_up
            .as_ref()
            .map_or_else(|| "-".to_owned(), |r| format!("{:.2}", r.total_cost));
        let pair_label = format!("{}->{}", short_id(id_a), short_id(id_b));
        log::info!(
            "{:<26} | {:<12?} | {:>5.2}s | {:>6.2} | {:>8} | {}",
            pair_label,
            plan.tipe,
            plan.durasi,
            plan.compat_score,
            ru_cost,
            plan.alasan
        );
    }

    if summary.evaluated > 0 {
        summary.avg_cost = total_cost / summary.evaluated as f32;
    }
    log::info!("transition bench summary: {}", summary.summary_line());
    summary
}

fn short_id(id: &str) -> &str {
    let n = id.len().min(11);
    &id[..n]
}
