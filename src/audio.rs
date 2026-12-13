//! Audio engine: one thread owns the output device and a rodio `Player`.
//!
//! The UI talks to it through `AudioHandle`; status flows back through `AudioStatus`
//! (lock-free reads for the progress bar) plus a `Finished` event for auto-advance.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, OnceLock};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, unbounded};
use rodio::cpal::traits::{DeviceTrait, HostTrait};
use rodio::mixer::{Mixer, MixerSource};
use rodio::{DeviceSinkBuilder, MixerDeviceSink, Player};

use crate::stream::{self, Shared};

pub use crate::stream::TrackDecoder;

/// How the engine should move from the current song into a prepared next song.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NextMode {
    /// Equal-power crossfade with silence skip and outro protection.
    Crossfade,
    /// Consecutive album track: sample-accurate gapless handoff on the same Player.
    Gapless,
    /// Pre-analyzed smart transition (overlap, clean handoff, or anti-click seam).
    Smart(crate::transition::SmartExec),
    /// Plain stop-and-start (Bit-Perfect, Atmos, or crossfade = 0).
    Plain,
}

pub struct OutroLoopData {
    pub samples: Vec<f32>,
    pub channels: usize,
    pub sample_rate: u32,
    pub trigger_frame: u64,
    pub max_repeats: u8,
}

type OutroLoopSlot = Arc<std::sync::Mutex<Option<OutroLoopData>>>;

struct ActiveOutroLoop {
    data: OutroLoopData,
    pos: usize,
    repeats_left: u8,
    xfade_samples: usize,
}

pub enum AudioCmd {
    /// A decoder is ready for playback generation `generation`; stale generations are dropped.
    /// A decoder started mid-song (`at` > 0) is the seekable kind.
    Start { generation: u64, decoder: TrackDecoder, shared: Arc<Shared>, at: Duration },
    /// Pre-decoded next song ready for sample-aligned crossfade or gapless handoff.
    PrepareNext { for_generation: u64, video_id: String, decoder: TrackDecoder, shared: Arc<Shared>, mode: NextMode },
    /// Drop any prepared or unstarted gapless next song (queue changed, skipped, etc.).
    ClearPrepared,
    /// Attach a pre-decoded outro loop buffer for `for_generation` (dropped on skip/transition).
    SetOutroLoop { for_generation: u64, loop_data: OutroLoopData },
    /// A decoder positioned at `at`, replacing the current one; only the latest seek's lands.
    Replace { generation: u64, seek: u64, decoder: TrackDecoder, at: Duration, seekable: bool },
    Pause,
    Resume,
    Stop,
    /// Manual track skip when smart transition is active: 0.3 s outgoing fade-out.
    ManualSkip,
    /// Another song is on its way: with crossfade on, fade this one out instead of
    /// stopping it, and fade the next one in when it starts.
    Handoff,
    Seek(Duration),
    /// Seek to where `pos` will have moved on to by the time the seek lands (`pos` was
    /// current at `at`): following someone else's playback (listen together).
    SeekLive { pos: Duration, at: std::time::Instant },
    Volume(f32),
    /// The output device failed (unplugged, headphones disconnected): sent by the
    /// device's error callback so the audio thread reopens one.
    DeviceLost,
    /// Play through this device (cpal's id) whenever it's connected; None follows the
    /// system default.
    SetDevice(Option<String>),
    /// Match the track's native sample rate, use float32 when supported, and bypass DSP.
    SetBitPerfect(bool),
}

pub enum AudioEvent {
    Finished { generation: u64 },
    /// Close enough to the end that the next song should start, to crossfade into it.
    Ending { generation: u64 },
    /// The audio thread transitioned directly into the prepared next song (crossfade or gapless).
    Transitioned { from_generation: u64, to_generation: u64, video_id: String, mode: NextMode, fade_ms: u32 },
    /// The song's download failed, so playback stopped at `at` (or a seek to `at`
    /// couldn't be served). Reopening the song there resolves a fresh stream.
    Interrupted { generation: u64, at: Duration, reason: String },
    Error(String),
}

static EPOCH: LazyLock<Instant> = LazyLock::new(Instant::now);

fn now_ms() -> u64 {
    EPOCH.elapsed().as_millis() as u64
}

#[derive(Default)]
pub struct AudioStatus {
    pub position_ms: AtomicU64,
    /// When `position_ms` was sampled (ms since EPOCH), for smooth extrapolation.
    sampled_at: AtomicU64,
    pub duration_ms: AtomicU64,
    pub playing: AtomicBool,
    /// Generation the UI most recently asked for; the engine ignores older decoders.
    pub wanted_gen: AtomicU64,
    /// f32 bits
    volume: AtomicU32,
    /// Turn loud tracks down to YouTube's loudness target.
    pub normalize: AtomicBool,
    /// The volume slider follows loudness (cubic) rather than amplitude.
    log_volume: AtomicBool,
    /// Smoothed output loudness 0..1 (f32 bits), for audio-reactive visuals.
    level: AtomicU32,
    /// How far the output device runs behind the position (its buffer), in ms.
    latency_ms: AtomicU32,
    /// Crossfade length in ms; 0 = off.
    crossfade_ms: AtomicU32,
    /// DJ-style handoff rather than a straight-line crossfade (see `Ramp`).
    automix: AtomicBool,
    /// True when smart transition is enabled under Crossfade or Automix.
    smart_transition: AtomicBool,
    /// True when Smart Outro Loop is enabled (default off).
    smart_outro: AtomicBool,
    /// Running body RMS of the active track from `Meter` (f32 bits).
    current_body_rms: AtomicU32,
    /// True when the next track in the queue may trigger `AudioEvent::Ending`
    /// (false when Off, Bit-Perfect, Repeat::One, jam guest, no next track, or consecutive album gapless).
    allow_ending_handoff: AtomicBool,
    /// Tempo estimate of the playing song in BPM (f32 bits); 0 until one is heard.
    bpm: AtomicU32,
    mix_generation: AtomicU64,
    mix_duration_ms: AtomicU32,
    mix_active: AtomicBool,
    outgoing_position_ms: AtomicU64,
    outgoing_sampled_at: AtomicU64,
    outgoing_playing: AtomicBool,
    pub bit_perfect: AtomicBool,
    pub output_rate: AtomicU32,
    pub output_bits: AtomicU32,
    pub output_float: AtomicBool,
    pub output_exclusive: AtomicBool,
}

impl AudioStatus {
    pub fn position(&self) -> Duration {
        Duration::from_millis(self.position_ms.load(Ordering::Relaxed))
    }

    /// Position extrapolated to now while playing, so progress moves smoothly between
    /// the engine's 100 ms updates.
    pub fn position_smooth(&self) -> Duration {
        let pos = self.position_ms.load(Ordering::Relaxed);
        if !self.playing.load(Ordering::Relaxed) {
            return Duration::from_millis(pos);
        }
        let age = now_ms().saturating_sub(self.sampled_at.load(Ordering::Relaxed)).min(250);
        Duration::from_millis(pos + age)
    }

    pub fn outgoing_position(&self) -> Duration {
        let pos = self.outgoing_position_ms.load(Ordering::Relaxed);
        let age = if self.outgoing_playing() { now_ms().saturating_sub(self.outgoing_sampled_at.load(Ordering::Relaxed)).min(250) } else { 0 };
        Duration::from_millis(pos + age)
    }

    pub fn outgoing_playing(&self) -> bool {
        self.outgoing_playing.load(Ordering::Relaxed)
    }

    fn sample_outgoing(&self, pos: Duration, playing: bool) {
        self.outgoing_position_ms.store(pos.as_millis() as u64, Ordering::Relaxed);
        self.outgoing_sampled_at.store(now_ms(), Ordering::Relaxed);
        self.outgoing_playing.store(playing, Ordering::Relaxed);
    }

    pub fn duration(&self) -> Option<Duration> {
        let d = self.duration_ms.load(Ordering::Relaxed);
        (d > 0).then(|| Duration::from_millis(d))
    }

    /// Automix's handoff window for a song of this length, in seconds: how much of the
    /// end is given to the next song coming in. 0 when Automix is off.
    pub fn mix_secs(&self, length: Option<Duration>) -> f32 {
        if !self.automix.load(Ordering::Relaxed) {
            return 0.0;
        }
        mix_ms(self, length) as f32 / 1000.0
    }

    pub fn mix_duration(&self, generation: u64) -> Option<f32> {
        (self.mix_generation.load(Ordering::Acquire) == generation)
            .then(|| self.mix_duration_ms.load(Ordering::Relaxed) as f32 / 1000.0)
    }

    pub fn mixing(&self) -> bool {
        self.mix_active.load(Ordering::Relaxed)
    }

    pub fn latency(&self) -> Duration {
        Duration::from_millis(self.latency_ms.load(Ordering::Relaxed) as u64)
    }

    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Relaxed))
    }

    fn set_position(&self, ms: u64) {
        self.position_ms.store(ms, Ordering::Relaxed);
        self.sampled_at.store(now_ms(), Ordering::Relaxed);
    }

    pub fn bit_perfect(&self) -> bool {
        self.bit_perfect.load(Ordering::Relaxed)
    }

    pub fn output_rate(&self) -> u32 {
        self.output_rate.load(Ordering::Relaxed)
    }

    pub fn output_bits(&self) -> u32 {
        self.output_bits.load(Ordering::Relaxed)
    }

    pub fn output_float(&self) -> bool {
        self.output_float.load(Ordering::Relaxed)
    }

    pub fn output_exclusive(&self) -> bool {
        self.output_exclusive.load(Ordering::Relaxed)
    }

    pub fn bpm(&self) -> Option<f32> {
        let b = f32::from_bits(self.bpm.load(Ordering::Relaxed));
        (40.0..=240.0).contains(&b).then_some(b)
    }

    pub fn current_body_rms(&self) -> Option<f32> {
        let r = f32::from_bits(self.current_body_rms.load(Ordering::Relaxed));
        (r > SILENCE_RMS && r.is_finite()).then_some(r)
    }

    pub fn smart_transition(&self) -> bool {
        self.smart_transition.load(Ordering::Relaxed) && !self.bit_perfect.load(Ordering::Relaxed)
    }

    pub fn smart_outro(&self) -> bool {
        self.smart_outro.load(Ordering::Relaxed) && !self.bit_perfect.load(Ordering::Relaxed)
    }
}

/// Sample-counted envelopes; Automix exchanges the lead at 65% of the blend.
#[derive(Clone, Copy)]
enum Ramp {
    In { at: u32, len: u32 },
    /// Down from `from` (a fade-in may have been cut short) to silence, then the source ends.
    Out { from: f32, at: u32, len: u32 },
    /// Holds level while a natural studio fade-out plays, then eases the final tail to zero.
    NaturalOut { from: f32, at: u32, hold: u32, tail: u32 },
    MixIn { at: u32, len: u32 },
    /// Same `from` as `Out`: the song may still be easing in when it's mixed out.
    MixOut { from: f32, at: u32, len: u32 },
}

/// A smoothstep from 0 to 1, slow at both ends.
fn smoothstep(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

impl Ramp {
    fn gain(self) -> f32 {
        match self {
            // Equal-power curves (sin / cos) keep combined loudness flat at the midpoint.
            Ramp::In { at, len } => {
                let t = (at as f32 / len as f32).clamp(0.0, 1.0);
                (t * std::f32::consts::FRAC_PI_2).sin()
            }
            Ramp::Out { from, at, len } => {
                let t = (at as f32 / len as f32).clamp(0.0, 1.0);
                from * (t * std::f32::consts::FRAC_PI_2).cos()
            }
            Ramp::NaturalOut { from, at, hold, tail } => {
                if at < hold {
                    from
                } else {
                    let t = ((at - hold) as f32 / tail.max(1) as f32).clamp(0.0, 1.0);
                    from * (t * std::f32::consts::FRAC_PI_2).cos()
                }
            }
            Ramp::MixIn { at, len } => mix_handoff(at as f32 / len as f32),
            Ramp::MixOut { from, at, len } => from * (1.0 - mix_handoff(at as f32 / len as f32)),
        }
    }
}

/// How far through an Automix handoff the songs are: nothing for its first 30% (the
/// outgoing song keeps the floor), then a smooth swap over the rest.
fn mix_handoff(x: f32) -> f32 {
    smoothstep((x - 0.3) / 0.7)
}

const AUTOMIX_FADE: u32 = 1 << 31;
const NATURAL_TAIL_FADE: u32 = 1 << 30;
const SMART_HP_FADE: u32 = 1 << 29;
const FADE_LEN_MASK: u32 = !(AUTOMIX_FADE | NATURAL_TAIL_FADE | SMART_HP_FADE);
const FX_MAX_FRAMES: usize = 48_000;

/// Soft-limits samples above 0.92 so overlap summation or gain boosts never clip past 1.0.
#[inline]
fn soft_limit(s: f32) -> f32 {
    let a = s.abs();
    if a <= 0.92 {
        return s;
    }
    let excess = (a - 0.92) / 0.08;
    s.signum() * (0.92 + 0.08 * (excess / (1.0 + excess)))
}

struct MixFx {
    ring: Vec<f32>,
    channels: usize,
    frame: usize,
    channel: usize,
    rate: f32,
    low: [f32; 8],
    body: [f32; 8],
    low_k: f32,
    body_k: f32,
    beat: f32,
    rhythmic: bool,
    bass: f32,
    treble: f32,
    wet: f32,
    flange: f32,
    tail: Option<(f32, bool)>,
    ticks: u64,
}

impl MixFx {
    fn new(rate: u32, channels: u16) -> Option<Self> {
        if channels > 8 {
            return None;
        }
        let frames = ((rate as usize * 3) / 4).clamp(2, FX_MAX_FRAMES);
        Some(Self {
            ring: vec![0.0; frames * channels as usize],
            channels: channels as usize,
            frame: 0,
            channel: 0,
            rate: rate as f32,
            low: [0.0; 8],
            body: [0.0; 8],
            low_k: 1.0 - (-std::f32::consts::TAU * 180.0 / rate as f32).exp(),
            body_k: 1.0 - (-std::f32::consts::TAU * 4000.0 / rate as f32).exp(),
            beat: 0.5 * rate as f32,
            rhythmic: false,
            bass: 1.0,
            treble: 1.0,
            wet: 0.0,
            flange: 0.0,
            tail: None,
            ticks: 0,
        })
    }

    fn begin(&mut self, bpm: f32) {
        self.rhythmic = (70.0..=180.0).contains(&bpm);
        self.beat = self.rate * if self.rhythmic { 60.0 / bpm } else { 0.5 };
        while self.beat > (self.ring.len() / self.channels - 1) as f32 {
            self.beat *= 0.5;
        }
        self.beat = self.beat.max(1.0);
        self.ticks = 0;
    }

    fn tap(&self, delay: f32) -> f32 {
        let frames = self.ring.len() / self.channels;
        let delay = delay.clamp(1.0, (frames - 1) as f32);
        let whole = delay as usize;
        let frac = delay - whole as f32;
        let a = (self.frame + frames - whole) % frames;
        let b = (a + frames - 1) % frames;
        self.ring[a * self.channels + self.channel] * (1.0 - frac) + self.ring[b * self.channels + self.channel] * frac
    }

    fn process(&mut self, input: f32, ramp: Option<Ramp>) -> f32 {
        let c = self.channel;
        self.low[c] += self.low_k * (input - self.low[c]);
        self.body[c] += self.body_k * (input - self.body[c]);
        let blend = match ramp {
            Some(Ramp::MixIn { at, len }) => Some((at as f32 / len as f32, false)),
            Some(Ramp::MixOut { at, len, .. }) => Some((at as f32 / len as f32, true)),
            Some(Ramp::Out { .. }) => self.tail,
            _ => None,
        };
        self.tail = blend;
        let mut result = input;
        let mut history = input;
        if let Some((x, outgoing)) = blend {
            if c == 0 && self.ticks % 32 == 0 {
                let handoff = mix_handoff(x);
                self.bass = if outgoing { 1.0 - 0.85 * smoothstep((x - 0.35) / 0.3) } else { 0.15 + 0.85 * smoothstep((x - 0.58) / 0.25) };
                self.treble = if outgoing { 1.0 - 0.5 * handoff } else { 0.7 + 0.3 * handoff };
                self.wet = if outgoing { 0.4 * smoothstep((x - 0.3) / 0.35) } else { 0.0 };
                // The comb sweeps over two beats, fast enough to hear as a flanger.
                let phase = self.ticks as f32 / (self.beat * 2.0) * std::f32::consts::TAU;
                self.flange = self.rate * (0.0006 + 0.0026 * (0.5 + 0.5 * phase.sin()));
            }
            result = input + (self.bass - 1.0) * self.low[c] + (self.treble - 1.0) * (input - self.body[c]);
            if outgoing {
                // Dry plus its own delayed copy: the swept comb is the flanger.
                let flanged = 0.5 * (input + self.tap(self.flange));
                let tail = if self.rhythmic {
                    // A half-beat repeat stutters the last bar under the flanged comb.
                    0.45 * self.tap(self.beat * 0.5) + 0.55 * flanged
                } else {
                    let reverb = (self.tap(self.rate * 0.071) + self.tap(self.rate * 0.113) + self.tap(self.rate * 0.173)) / 3.0;
                    0.4 * reverb + 0.6 * flanged
                };
                history = input * 0.7 + tail * 0.3;
                result = result * (1.0 - self.wet) + tail * self.wet;
            }
        }
        self.ring[self.frame * self.channels + c] = history;
        self.channel += 1;
        if self.channel == self.channels {
            self.channel = 0;
            self.frame = (self.frame + 1) % (self.ring.len() / self.channels);
            self.ticks += 1;
        }
        result
    }

    fn reset(&mut self) {
        self.ring.fill(0.0);
        self.low.fill(0.0);
        self.body.fill(0.0);
        self.frame = 0;
        self.channel = 0;
        self.tail = None;
        self.ticks = 0;
    }
}

/// Below this RMS (~-50 dB) a window counts as true silence.
const SILENCE_RMS: f32 = 0.003;
/// Absolute floor for a very quiet outro (~-42 dB).
const QUIET_ABS_RMS: f32 = 0.008;
/// Relative quiet threshold (~-22 dB below the song's running body loudness).
const QUIET_REL_RATIO: f32 = 0.08;
/// Skip at most this much leading silence when crossfading into the next track.
const MAX_LEADING_SILENCE_SECS: u64 = 4;

/// Lock-free loudness and silence telemetry reported by `Meter` to the audio thread.
#[derive(Default)]
struct TrackTelemetry {
    silent_ms: AtomicU32,
    quiet_ms: AtomicU32,
    recent_rms: AtomicU32,
    body_rms: AtomicU32,
}

impl TrackTelemetry {
    fn silent_ms(&self) -> u32 {
        self.silent_ms.load(Ordering::Relaxed)
    }
    fn quiet_ms(&self) -> u32 {
        self.quiet_ms.load(Ordering::Relaxed)
    }
    fn recent_rms(&self) -> f32 {
        f32::from_bits(self.recent_rms.load(Ordering::Relaxed))
    }
    fn body_rms(&self) -> f32 {
        f32::from_bits(self.body_rms.load(Ordering::Relaxed))
    }
    fn reset_silence(&self) {
        self.silent_ms.store(0, Ordering::Relaxed);
        self.quiet_ms.store(0, Ordering::Relaxed);
    }
}

/// Pass-through source that tracks loudness (RMS over ~23 ms windows, smoothed),
/// detects silence/quiet outros, skips leading silence on crossfade entry, and
/// applies crossfade ramps. `fade_out` is set by the audio thread to the fade-out
/// length in ms (0 = keep playing); a new value restarts it from the current gain.
struct Meter<S> {
    inner: S,
    status: Arc<AudioStatus>,
    fade_out: Arc<AtomicU32>,
    seen_out: u32,
    ramp: Option<Ramp>,
    /// Automix's handoff curves rather than the equal-power crossfade.
    mix: bool,
    acc: f32,
    pre_acc: f32,
    n: u32,
    smooth: f32,
    hop_ms: f32,
    telemetry: Arc<TrackTelemetry>,
    silent_ms_acc: f32,
    quiet_ms_acc: f32,
    recent_rms: f32,
    body_rms: f32,
    skip_leading: bool,
    leading_buf: Vec<f32>,
    leading_pos: usize,
    tempo: Tempo,
    analysis: Arc<OnceLock<Option<f32>>>,
    analysis_acc: f32,
    fx: Option<MixFx>,
    // L5 zero-alloc high-pass sweep on outgoing track when both tracks have high low-end energy.
    smart_hp: bool,
    hp_low: [f32; 8],
    hp_k: f32,
    hp_ch: usize,
    hp_channels: usize,
    hp_rate: f32,
    samples_pulled: u64,
    outro_ready: Arc<AtomicBool>,
    outro_trigger_sample: Arc<AtomicU64>,
    outro_slot: OutroLoopSlot,
    active_loop: Option<ActiveOutroLoop>,
}

/// Rough tempo tracking for Automix's phrase length: the spacing that repeats most in
/// the music's loudness impulses over the last few seconds.
struct Tempo {
    prev: f32,
    hist: [f32; 300],
    count: usize,
    /// The song's tempo is settled; nothing more to analyse in it.
    done: bool,
    /// How many ms one loudness reading covers.
    hop_ms: f32,
}

impl Tempo {
    fn new(hop_ms: f32) -> Self {
        Self { prev: 0.0, hist: [0.0; 300], count: 0, done: false, hop_ms }
    }

    // One bounded analysis pass, including when no reliable beat is found.
    fn push(&mut self, e: f32) -> Option<f32> {
        if self.done {
            return None;
        }
        let flux = (e - self.prev).max(0.0);
        self.prev = e;
        self.hist[self.count] = flux;
        self.count += 1;
        if self.count < self.hist.len() {
            return None;
        }
        self.done = true;
        self.estimate()
    }

    fn estimate(&self) -> Option<f32> {
        let n = self.hist.len();
        let mean = self.hist.iter().sum::<f32>() / n as f32;
        let power = self.hist.iter().map(|e| (e - mean).powi(2)).sum::<f32>() / n as f32;
        if power <= 1e-12 {
            return None;
        }
        // Beats of 0.30–1.20 s, with the middle of that range preferred so half- and
        // double-time patterns land on the tempo people would tap.
        let lo = ((0.30 * 1000.0 / self.hop_ms) as usize).max(4);
        let hi = ((1.20 * 1000.0 / self.hop_ms) as usize).min(n / 2);
        let mut best = (0.0f32, 0usize);
        for lag in lo..=hi {
            let c: f32 = (lag..n).map(|i| (self.hist[i] - mean) * (self.hist[i - lag] - mean)).sum::<f32>() / (n - lag) as f32;
            let secs = lag as f32 * self.hop_ms / 1000.0;
            let prior = (-(secs / 0.5).ln().powi(2) / (2.0 * 0.4 * 0.4)).exp();
            let score = c / power * prior;
            if score > best.0 {
                best = (score, lag);
            }
        }
        if best.0 < 0.08 {
            return None;
        }
        let mut bpm = 60_000.0 / (best.1 as f32 * self.hop_ms);
        while bpm < 70.0 {
            bpm *= 2.0;
        }
        while bpm > 180.0 {
            bpm /= 2.0;
        }
        Some(bpm)
    }
}

impl<S: rodio::Source> Meter<S> {
    #[cfg(test)]
    fn new(inner: S, status: Arc<AudioStatus>, fade_in_ms: u32, fade_out: Arc<AtomicU32>, mix: bool, analysis: Arc<OnceLock<Option<f32>>>) -> Self {
        Self::with_options(inner, status, fade_in_ms, fade_out, mix, analysis, Arc::new(TrackTelemetry::default()), false)
    }

    #[allow(clippy::too_many_arguments)]
    fn with_options(
        inner: S,
        status: Arc<AudioStatus>,
        fade_in_ms: u32,
        fade_out: Arc<AtomicU32>,
        mix: bool,
        analysis: Arc<OnceLock<Option<f32>>>,
        telemetry: Arc<TrackTelemetry>,
        skip_leading: bool,
    ) -> Self {
        let channels = inner.channels().get() as usize;
        let rate = inner.sample_rate().get() as f32;
        let hop_ms = 2048.0 / (rate * channels as f32) * 1000.0;
        let mut tempo = Tempo::new(hop_ms);
        tempo.done = analysis.get().is_some();
        let mut fx = if status.automix.load(Ordering::Relaxed) { MixFx::new(inner.sample_rate().get(), inner.channels().get()) } else { None };
        if let Some(fx) = &mut fx {
            fx.begin(analysis.get().copied().flatten().unwrap_or(0.0));
        }
        let mut m = Self {
            inner,
            status,
            fade_out,
            seen_out: 0,
            ramp: None,
            mix,
            acc: 0.0,
            pre_acc: 0.0,
            n: 0,
            smooth: 0.0,
            hop_ms,
            telemetry,
            silent_ms_acc: 0.0,
            quiet_ms_acc: 0.0,
            recent_rms: 0.0,
            body_rms: 0.0,
            skip_leading,
            leading_buf: Vec::new(),
            leading_pos: 0,
            tempo,
            analysis,
            analysis_acc: 0.0,
            fx,
            smart_hp: false,
            hp_low: [0.0; 8],
            hp_k: 0.0,
            hp_ch: 0,
            hp_channels: channels,
            hp_rate: rate.max(1.0),
            samples_pulled: 0,
            outro_ready: Arc::new(AtomicBool::new(false)),
            outro_trigger_sample: Arc::new(AtomicU64::new(u64::MAX)),
            outro_slot: Default::default(),
            active_loop: None,
        };
        if fade_in_ms > 0 {
            m.ramp = Some(if mix { Ramp::MixIn { at: 0, len: m.samples(fade_in_ms) } } else { Ramp::In { at: 0, len: m.samples(fade_in_ms) } });
        }
        m
    }

    fn with_outro(
        mut self,
        outro_ready: Arc<AtomicBool>,
        outro_trigger_sample: Arc<AtomicU64>,
        outro_slot: OutroLoopSlot,
    ) -> Self {
        self.outro_ready = outro_ready;
        self.outro_trigger_sample = outro_trigger_sample;
        self.outro_slot = outro_slot;
        self
    }

    /// Skip leading silent frames (channel-aligned) up to `MAX_LEADING_SILENCE_SECS`,
    /// buffering the first audible frame so its attack is preserved.
    fn pull_next_sample(&mut self) -> Option<rodio::Sample> {
        if let Some(lp) = self.active_loop.as_mut() {
            let len = lp.data.samples.len();
            if len == 0 || lp.repeats_left == 0 {
                self.active_loop = None;
                return self.inner.next();
            }
            let Some(&s) = lp.data.samples.get(lp.pos) else {
                self.active_loop = None;
                return self.inner.next();
            };
            // 15ms linear splice crossfade at the end of each loop iteration (panic-free)
            let out = if lp.xfade_samples > 0 && lp.pos >= len.saturating_sub(lp.xfade_samples) {
                let rem = len - lp.pos;
                let idx_in = lp.xfade_samples.saturating_sub(rem);
                let t = (idx_in as f32 / lp.xfade_samples.max(1) as f32).clamp(0.0, 1.0);
                let next_s = lp.data.samples.get(idx_in).copied().unwrap_or(0.0);
                s * (1.0 - t) + next_s * t
            } else {
                s
            };
            lp.pos += 1;
            if lp.pos >= len {
                lp.pos = lp.xfade_samples.min(len.saturating_sub(1));
                lp.repeats_left = lp.repeats_left.saturating_sub(1);
                if lp.repeats_left == 0 {
                    self.active_loop = None;
                }
            }
            return Some(out);
        }
        if self.outro_ready.load(Ordering::Relaxed)
            && self.samples_pulled >= self.outro_trigger_sample.load(Ordering::Relaxed)
        {
            self.outro_ready.store(false, Ordering::Release);
            let taken = self.outro_slot.try_lock().ok().and_then(|mut s| s.take());
            if let Some(data) = taken
                && !data.samples.is_empty()
                && data.max_repeats > 0
            {
                let ch = data.channels.max(1);
                let xfade_frames = (data.sample_rate as usize * 15 / 1000).min(data.samples.len() / (4 * ch));
                let xfade_samples = xfade_frames * ch;
                let repeats_left = data.max_repeats;
                self.active_loop = Some(ActiveOutroLoop {
                    data,
                    pos: 0,
                    repeats_left,
                    xfade_samples,
                });
                return self.pull_next_sample();
            }
        }
        if self.leading_pos < self.leading_buf.len() {
            let s = self.leading_buf[self.leading_pos];
            self.leading_pos += 1;
            if self.leading_pos == self.leading_buf.len() {
                self.leading_buf.clear();
                self.leading_pos = 0;
            }
            return Some(s);
        }
        if !self.skip_leading {
            return self.inner.next();
        }
        self.skip_leading = false;
        let ch = self.inner.channels().get().max(1) as usize;
        let max_frames = self.inner.sample_rate().get() as u64 * MAX_LEADING_SILENCE_SECS;
        let mut frame = Vec::with_capacity(ch);
        for _ in 0..max_frames {
            frame.clear();
            let mut loud = false;
            for _ in 0..ch {
                match self.inner.next() {
                    Some(s) => {
                        if s.abs() >= SILENCE_RMS {
                            loud = true;
                        }
                        frame.push(s);
                    }
                    None => {
                        if !frame.is_empty() {
                            self.leading_buf = frame;
                            self.leading_pos = 1;
                            return Some(self.leading_buf[0]);
                        }
                        return None;
                    }
                }
            }
            if loud {
                self.leading_buf = frame;
                self.leading_pos = 1;
                return Some(self.leading_buf[0]);
            }
        }
        let s = self.inner.next()?;
        self.samples_pulled += 1;
        Some(s)
    }

    fn samples(&self, ms: u32) -> u32 {
        let per_sec = self.inner.sample_rate().get() as u64 * self.inner.channels().get() as u64;
        (per_sec * ms as u64 / 1000).max(1) as u32
    }
}

impl<S: rodio::Source> Iterator for Meter<S> {
    type Item = rodio::Sample;
    fn next(&mut self) -> Option<Self::Item> {
        let out = self.fade_out.load(Ordering::Relaxed);
        if out != self.seen_out {
            self.seen_out = out;
            let from = self.ramp.map_or(1.0, Ramp::gain);
            let len = self.samples(out & FADE_LEN_MASK);
            self.mix = out & AUTOMIX_FADE != 0;
            self.smart_hp = (out & SMART_HP_FADE != 0)
                && self.hp_channels > 0
                && self.hp_channels <= 8
                && !self.status.bit_perfect.load(Ordering::Relaxed);
            self.hp_low = [0.0; 8];
            self.hp_ch = 0;
            self.hp_k = 1.0 - (-std::f32::consts::TAU * 30.0 / self.hp_rate).exp();
            let natural_tail = out & NATURAL_TAIL_FADE != 0;
            if self.mix && let Some(fx) = &mut self.fx {
                fx.begin(self.analysis.get().copied().flatten().unwrap_or(0.0));
            }
            self.ramp = Some(if self.mix {
                Ramp::MixOut { from, at: 0, len }
            } else if natural_tail {
                let tail = self.samples(400).min(len);
                Ramp::NaturalOut { from, at: 0, hold: len.saturating_sub(tail), tail }
            } else {
                Ramp::Out { from, at: 0, len }
            });
        }
        match self.ramp {
            Some(Ramp::Out { at, len, .. } | Ramp::MixOut { at, len, .. }) if at >= len => return None,
            Some(Ramp::NaturalOut { at, hold, tail, .. }) if at >= hold.saturating_add(tail) => return None,
            _ => {}
        }
        let mut s = self.pull_next_sample()?;
        self.pre_acc += s * s;
        if !self.tempo.done {
            self.analysis_acc += s * s;
        }
        if let Some(fx) = &mut self.fx {
            s = fx.process(s, self.ramp);
        }
        if self.smart_hp {
            if self.n & 63 == 0 {
                let progress = match self.ramp {
                    Some(Ramp::Out { at, len, .. }) => at as f32 / len.max(1) as f32,
                    Some(Ramp::NaturalOut { at, hold, tail, .. }) => {
                        at as f32 / hold.saturating_add(tail).max(1) as f32
                    }
                    _ => 0.0,
                }
                .clamp(0.0, 1.0);
                let fc = 30.0 + 250.0 * progress;
                self.hp_k = 1.0 - (-std::f32::consts::TAU * fc / self.hp_rate).exp();
            }
            let c = self.hp_ch;
            self.hp_low[c] += self.hp_k * (s - self.hp_low[c]);
            s -= self.hp_low[c];
            self.hp_ch = (c + 1) % self.hp_channels;
        }
        if let Some(ramp) = &mut self.ramp {
            s *= ramp.gain();
            match ramp {
                Ramp::In { at, len } | Ramp::MixIn { at, len } => {
                    *at += 1;
                    if *at >= *len {
                        self.ramp = None;
                    }
                }
                Ramp::Out { at, .. } | Ramp::NaturalOut { at, .. } | Ramp::MixOut { at, .. } => *at += 1,
            }
        }
        if !self.status.bit_perfect.load(Ordering::Relaxed) {
            s = soft_limit(s);
        }
        self.acc += s * s;
        self.n += 1;
        if self.n == 2048 {
            let rms = (self.acc / 2048.0).sqrt();
            let pre_rms = (self.pre_acc / 2048.0).sqrt();
            // Fast attack, slow release, like a VU meter.
            let k = if rms > self.smooth { 0.6 } else { 0.08 };
            self.smooth += (rms - self.smooth) * k;
            // Track pre-ramp loudness and silence/quiet streaks for transition timing.
            self.recent_rms += (pre_rms - self.recent_rms) * 0.25;
            if pre_rms >= SILENCE_RMS {
                if self.body_rms == 0.0 {
                    self.body_rms = pre_rms;
                } else {
                    self.body_rms += (pre_rms - self.body_rms) * 0.015;
                }
                self.silent_ms_acc = 0.0;
            } else {
                self.silent_ms_acc = (self.silent_ms_acc + self.hop_ms).min(60_000.0);
            }
            let quiet_thresh = (self.body_rms * QUIET_REL_RATIO).max(QUIET_ABS_RMS);
            if pre_rms < quiet_thresh {
                self.quiet_ms_acc = (self.quiet_ms_acc + self.hop_ms).min(60_000.0);
            } else {
                self.quiet_ms_acc = 0.0;
            }
            self.telemetry.silent_ms.store(self.silent_ms_acc as u32, Ordering::Relaxed);
            self.telemetry.quiet_ms.store(self.quiet_ms_acc as u32, Ordering::Relaxed);
            self.telemetry.recent_rms.store(self.recent_rms.to_bits(), Ordering::Relaxed);
            self.telemetry.body_rms.store(self.body_rms.to_bits(), Ordering::Relaxed);
            // A song fading out is no longer the one the visuals follow.
            if self.seen_out == 0 {
                self.status.level.store(self.smooth.min(1.0).to_bits(), Ordering::Relaxed);
                self.status.current_body_rms.store(self.body_rms.to_bits(), Ordering::Relaxed);
                if self.status.automix.load(Ordering::Relaxed) && !self.tempo.done {
                    let bpm = self.tempo.push((self.analysis_acc / 2048.0).sqrt());
                    if self.tempo.done {
                        let _ = self.analysis.set(bpm);
                        self.status.bpm.store(bpm.unwrap_or(0.0).to_bits(), Ordering::Relaxed);
                        log::debug!("audio: tempo analysis complete: {bpm:?}");
                    }
                }
            }
            self.acc = 0.0;
            self.pre_acc = 0.0;
            self.analysis_acc = 0.0;
            self.n = 0;
        }
        Some(s)
    }
}

impl<S: rodio::Source> rodio::Source for Meter<S> {
    fn current_span_len(&self) -> Option<usize> {
        self.inner.current_span_len()
    }
    fn channels(&self) -> rodio::ChannelCount {
        self.inner.channels()
    }
    fn sample_rate(&self) -> rodio::SampleRate {
        self.inner.sample_rate()
    }
    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }
    fn try_seek(&mut self, pos: Duration) -> Result<(), rodio::source::SeekError> {
        self.inner.try_seek(pos)?;
        self.ramp = None;
        self.skip_leading = false;
        self.leading_buf.clear();
        self.leading_pos = 0;
        self.acc = 0.0;
        self.pre_acc = 0.0;
        self.analysis_acc = 0.0;
        self.n = 0;
        self.silent_ms_acc = 0.0;
        self.quiet_ms_acc = 0.0;
        self.telemetry.reset_silence();
        if let Some(fx) = &mut self.fx {
            fx.reset();
        }
        self.smart_hp = false;
        self.hp_low = [0.0; 8];
        self.hp_ch = 0;
        Ok(())
    }
}

/// Removable slot for a gapless next track queued on the same `Player`.
/// Until the audio thread pulls its first sample, it can be cancelled atomically
/// without touching the currently playing song.
struct GaplessSlot<S> {
    source: Option<S>,
    started: bool,
}

impl<S> GaplessSlot<S> {
    fn cancel(&mut self) -> bool {
        if !self.started {
            self.source = None;
            true
        } else {
            false
        }
    }
}

struct GaplessSource<S> {
    slot: Arc<std::sync::Mutex<GaplessSlot<S>>>,
    inner: Option<S>,
    channels: rodio::ChannelCount,
    rate: rodio::SampleRate,
    duration: Option<Duration>,
}

impl<S: rodio::Source> GaplessSource<S> {
    fn new(source: S) -> (Self, Arc<std::sync::Mutex<GaplessSlot<S>>>) {
        let channels = source.channels();
        let rate = source.sample_rate();
        let duration = source.total_duration();
        let slot = Arc::new(std::sync::Mutex::new(GaplessSlot { source: Some(source), started: false }));
        (Self { slot: slot.clone(), inner: None, channels, rate, duration }, slot)
    }
}

impl<S: rodio::Source> Iterator for GaplessSource<S> {
    type Item = rodio::Sample;
    fn next(&mut self) -> Option<Self::Item> {
        if self.inner.is_none() {
            let mut g = self.slot.lock().unwrap();
            let src = g.source.take()?;
            g.started = true;
            self.inner = Some(src);
        }
        self.inner.as_mut()?.next()
    }
}

impl<S: rodio::Source> rodio::Source for GaplessSource<S> {
    fn current_span_len(&self) -> Option<usize> {
        self.inner.as_ref().and_then(rodio::Source::current_span_len)
    }
    fn channels(&self) -> rodio::ChannelCount {
        self.channels
    }
    fn sample_rate(&self) -> rodio::SampleRate {
        self.rate
    }
    fn total_duration(&self) -> Option<Duration> {
        self.duration
    }
    fn try_seek(&mut self, pos: Duration) -> Result<(), rodio::source::SeekError> {
        if let Some(inner) = &mut self.inner {
            inner.try_seek(pos)
        } else {
            Ok(())
        }
    }
}

#[derive(Clone)]
pub struct AudioHandle {
    tx: Sender<AudioCmd>,
    pub status: Arc<AudioStatus>,
}

impl AudioHandle {
    pub fn send(&self, cmd: AudioCmd) {
        let _ = self.tx.send(cmd);
    }

    pub fn volume(&self) -> f32 {
        f32::from_bits(self.status.volume.load(Ordering::Relaxed))
    }

    pub fn set_normalize(&self, on: bool) {
        self.status.normalize.store(on, Ordering::Relaxed);
        self.send(AudioCmd::Volume(self.volume()));
    }

    /// Switches the slider's curve, moving it so the music stays as loud as it was.
    pub fn set_log_volume(&self, on: bool) {
        if self.status.log_volume.swap(on, Ordering::Relaxed) != on {
            let v = self.volume();
            self.status.volume.store(if on { v.cbrt() } else { v.powi(3) }.to_bits(), Ordering::Relaxed);
        }
        self.send(AudioCmd::Volume(self.volume()));
    }

    pub fn set_crossfade(&self, secs: u32) {
        self.status.crossfade_ms.store(secs * 1000, Ordering::Relaxed);
    }

    /// Automix's handoff shape for the crossfade (see `Ramp::MixIn`).
    pub fn set_automix(&self, on: bool) {
        self.status.automix.store(on, Ordering::Relaxed);
    }

    pub fn set_smart_transition(&self, on: bool) {
        self.status.smart_transition.store(on, Ordering::Relaxed);
    }

    pub fn set_smart_outro(&self, on: bool) {
        self.status.smart_outro.store(on, Ordering::Relaxed);
    }

    /// Whether the upcoming track may use `AudioEvent::Ending` fallback handoff.
    pub fn set_allow_ending_handoff(&self, on: bool) {
        self.status.allow_ending_handoff.store(on, Ordering::Relaxed);
    }

    pub fn set_volume(&self, v: f32) {
        self.status.volume.store(v.to_bits(), Ordering::Relaxed);
        self.send(AudioCmd::Volume(v));
    }

    pub fn set_bit_perfect(&self, on: bool) {
        self.status.bit_perfect.store(on, Ordering::Relaxed);
        self.send(AudioCmd::SetBitPerfect(on));
    }
}

/// Volume normalization the way YouTube Music does it: tracks mastered louder than
/// the -14 LUFS target are turned down by the difference; quieter ones are left alone
/// (boosting would clip).
/// A seek that needs a new decoder built over the stream buffer (off the audio thread).
struct SeekJob {
    shared: Arc<Shared>,
    pos: Duration,
    /// For a live seek (a jam): the host position and when it was, to catch up after the build.
    live: Option<(Duration, std::time::Instant)>,
    generation: u64,
    seek: u64,
}

/// Build a decoder for `j` (it may wait for the download) and hand it to the audio thread.
fn build_seek(j: SeekJob, tx: &Sender<AudioCmd>, events: &Sender<AudioEvent>) {
    let SeekJob { shared, pos, live, generation, seek } = j;
    let seekable = !pos.is_zero();
    let res = stream::decoder(shared.clone(), seekable).map_err(|e| e.to_string()).and_then(|mut d| {
        // Building it may have waited for the download: catch up.
        let pos = live.map_or(pos, |(p, at)| p + at.elapsed());
        if seekable {
            rodio::Source::try_seek(&mut d, pos).map_err(|e| e.to_string())?;
        }
        Ok((d, pos))
    });
    match res {
        Ok((decoder, pos)) => {
            let _ = tx.send(AudioCmd::Replace { generation, seek, decoder, at: pos, seekable });
        }
        Err(e) => match shared.error() {
            Some(reason) => {
                let _ = events.send(AudioEvent::Interrupted { generation, at: pos, reason });
            }
            None => {
                let _ = events.send(AudioEvent::Error(format!("Seek failed: {e}")));
            }
        },
    }
}

/// A song fading out under the next one, kept until it's silent.
struct Fading {
    player: Player,
    offset: Duration,
    pos_base: Duration,
    total: Option<Duration>,
    shared: Option<Arc<Shared>>,
    gain: f32,
    out: Arc<AtomicU32>,
    /// Still at full volume, waiting for the next song to start (as Morphe does): when
    /// that was asked for, and how much of this song was left then.
    waiting: Option<(Instant, Option<Duration>)>,
    /// The song ended on its own rather than being skipped: this handoff gets the whole
    /// musical phrase.
    natural: bool,
}

impl Fading {
    /// Remaining playback duration from the player's own clock (does not advance while paused).
    fn remaining(&self) -> Option<Duration> {
        let total = self.total?;
        let pos = self.offset + self.player.get_pos().saturating_sub(self.pos_base);
        Some(total.saturating_sub(pos))
    }

    /// Start the fade-out, over what's left of the song if that's shorter. Returns its length.
    fn start(&mut self, crossfade: u32, automix: bool) -> u32 {
        let rem = self.remaining();
        let left = rem.or_else(|| self.waiting.and_then(|(at, left)| Some(left?.saturating_sub(at.elapsed()))));
        self.waiting = None;
        let len = crossfade.min(left.map_or(u32::MAX, |l| l.as_millis() as u32)).max(QUICK_FADE_MS);
        self.out.store(len | if automix { AUTOMIX_FADE } else { 0 }, Ordering::Relaxed);
        len
    }
}

impl Drop for Fading {
    fn drop(&mut self) {
        if let Some(s) = &self.shared {
            s.cancel();
        }
    }
}

/// Fade-outs shorter than this would click: a crossfade cut short by another skip, or
/// one too close to the end of the song.
const QUICK_FADE_MS: u32 = 40;

/// Smooth fade-out length when pausing or stopping playback.
const PAUSE_FADE_MS: u32 = 350;
const PAUSE_FADE: Duration = Duration::from_millis(PAUSE_FADE_MS as u64);
const PAUSE_FADE_POLL: Duration = Duration::from_millis(12);

fn pause_fade_gain(elapsed: Duration) -> f32 {
    if elapsed >= PAUSE_FADE {
        0.0
    } else {
        1.0 - smoothstep(elapsed.as_secs_f32() / PAUSE_FADE.as_secs_f32())
    }
}

/// How long a song keeps playing at full volume for the next one to load before it
/// fades out anyway (manual skip handoff only).
const HANDOFF_WAIT: Duration = Duration::from_secs(3);

/// When a natural ending handoff is still waiting with this much song left, fade out
/// smoothly over the tail and fade the incoming song in once ready.
const TAIL_FADE_WINDOW: Duration = Duration::from_secs(2);

/// Automix counts its mix in bars of four beats: eight bars normally, sixteen on a song
/// long enough to hold them, and never more than 32 — nor longer than this, or than a
/// third of the song.
const AUTOMIX_BARS: f32 = 8.0;
const AUTOMIX_BARS_LONG: f32 = 16.0;
const AUTOMIX_MAX_BARS: f32 = 32.0;
const AUTOMIX_MAX_MS: u32 = 45_000;
const AUTOMIX_MIN_MS: u32 = 4_000;

/// How long the mix runs, in ms. Automix works it out from the bars and the tempo it
/// hears in the outgoing song; a plain crossfade uses its setting.
fn mix_ms(status: &AudioStatus, length: Option<Duration>) -> u32 {
    if status.bit_perfect.load(Ordering::Relaxed) {
        return 0;
    }
    let crossfade = status.crossfade_ms.load(Ordering::Relaxed);
    if !status.automix.load(Ordering::Relaxed) {
        return crossfade;
    }
    let bpm = f32::from_bits(status.bpm.load(Ordering::Relaxed));
    if !(40.0..=240.0).contains(&bpm) {
        // Nothing to count bars with yet: the crossfade length stands in.
        return crossfade;
    }
    let bars = if length.is_some_and(|d| d >= Duration::from_secs(240)) { AUTOMIX_BARS_LONG } else { AUTOMIX_BARS };
    let ms = (bars.min(AUTOMIX_MAX_BARS) * 4.0 * 60_000.0 / bpm) as u32;
    let ms = ms.clamp(AUTOMIX_MIN_MS, AUTOMIX_MAX_MS);
    // A short song saves room for its own mix: a third of it at most.
    length.map_or(ms, |d| ms.min((d.as_millis() as u32 / 3).max(QUICK_FADE_MS)))
}

/// Gain for a volume slider position. Ears hear amplitude roughly logarithmically,
/// so on a linear slider nearly all the change is in its bottom few pixels; the cubic
/// curve (PulseAudio's) spreads it out: half way is -18 dB.
fn slider_gain(status: &AudioStatus, v: f32) -> f32 {
    if status.log_volume.load(Ordering::Relaxed) { v.powi(3) } else { v }
}

fn norm_gain(status: &AudioStatus, shared: Option<&Shared>) -> f32 {
    if status.bit_perfect.load(Ordering::Relaxed) && shared.is_some_and(Shared::is_lossless) {
        return 1.0;
    }
    match shared.and_then(|s| s.loudness_db) {
        Some(db) if db > 0.0 && status.normalize.load(Ordering::Relaxed) => 10f32.powf(-db / 20.0),
        _ => 1.0,
    }
}

/// The output device. Players play into a mixer of our own that the device pulls
/// from, so when the device goes away (Bluetooth headphones disconnecting) or the
/// default changes (them reconnecting), a new one carries on from the same samples
/// without touching the players or the songs in them.
struct Output {
    mixer: Mixer,
    /// Our mixer's output while no device has it; the device's `Bridge` holds it.
    slot: Arc<std::sync::Mutex<Option<MixerSource>>>,
    sink: Option<MixerDeviceSink>,
    #[cfg(windows)]
    exclusive: Option<crate::wasapi_exclusive::ExclusiveStream>,
    /// The device in use (cpal's id), to notice the default changing.
    device: Option<String>,
    /// The device the user picked; the default stands in while it's not connected.
    preferred: Option<String>,
    /// Current mixer sample rate and channels.
    rate: u32,
    channels: u16,
    /// Set by the device's error callback.
    lost: Arc<AtomicBool>,
    checked: Instant,
}

fn format_rank(fmt: rodio::cpal::SampleFormat) -> (u8, u32, bool) {
    use rodio::cpal::SampleFormat;
    match fmt {
        SampleFormat::F32 => (0, 32, true),
        SampleFormat::I32 => (1, 32, false),
        SampleFormat::I24 => (2, 24, false),
        SampleFormat::F64 => (3, 64, true),
        SampleFormat::I16 => (4, 16, false),
        _ => (5, 16, false),
    }
}

/// Pick the best supported stream config for `want_rate` and `want_channels`,
/// preferring an exact rate match and 32-bit float to avoid 24-bit truncation.
fn best_supported_config(device: &rodio::cpal::Device, want_rate: u32, want_channels: u16) -> Option<rodio::cpal::SupportedStreamConfig> {
    let ranges = device.supported_output_configs().ok()?;
    let mut best: Option<((u8, u32, u8, u8), rodio::cpal::SupportedStreamConfig)> = None;
    for r in ranges {
        let min = r.min_sample_rate();
        let max = r.max_sample_rate();
        let (rate_tier, rate_dist, chosen_rate) = if (min..=max).contains(&want_rate) {
            (0u8, 0u32, want_rate)
        } else if min > want_rate {
            (1u8, min - want_rate, min)
        } else {
            (2u8, want_rate - max, max)
        };
        let ch_penalty = u8::from(r.channels() != want_channels);
        let (fmt_rank, _, _) = format_rank(r.sample_format());
        let score = (rate_tier, rate_dist, ch_penalty, fmt_rank);
        if best.as_ref().is_none_or(|(s, _)| score < *s) {
            best = Some((score, r.with_sample_rate(chosen_rate)));
        }
    }
    best.map(|(_, cfg)| cfg)
}

impl Output {
    fn new(tx: Sender<AudioCmd>, status: &AudioStatus, preferred: Option<String>) -> Self {
        // Mix at the device's own format, so the usual case needs no conversion.
        let config = target(preferred.as_deref()).and_then(|d| d.default_output_config().ok());
        let channels_u16 = config.as_ref().map(|c| c.channels()).unwrap_or(2).max(1);
        let rate_u32 = config.as_ref().map(|c| c.sample_rate()).unwrap_or(48_000).max(1);
        let channels = std::num::NonZero::new(channels_u16).unwrap();
        let rate = std::num::NonZero::new(rate_u32).unwrap();
        let (mixer, source) = rodio::mixer::mixer(channels, rate);
        let lost = Arc::new(AtomicBool::new(false));
        let mut out = Self {
            mixer,
            slot: Arc::new(std::sync::Mutex::new(Some(source))),
            sink: None,
            #[cfg(windows)]
            exclusive: None,
            device: None,
            preferred,
            rate: rate_u32,
            channels: channels_u16,
            lost,
            checked: Instant::now(),
        };
        out.open(tx, status);
        out
    }

    fn is_open(&self) -> bool {
        #[cfg(windows)]
        if self.exclusive.is_some() {
            return true;
        }
        self.sink.is_some()
    }

    fn is_exclusive(&self) -> bool {
        #[cfg(windows)]
        {
            self.exclusive.is_some()
        }
        #[cfg(not(windows))]
        {
            false
        }
    }

    fn close(&mut self) {
        self.sink = None;
        #[cfg(windows)]
        {
            self.exclusive = None;
        }
    }

    /// Opens the picked device, or the default one. False if there's none to open.
    fn open(&mut self, tx: Sender<AudioCmd>, status: &AudioStatus) -> bool {
        self.open_for(None, tx, status).0
    }

    /// Opens the device, optionally matching `(want_rate, want_channels)`.
    /// Returns `(opened, mixer_rebuilt)`.
    fn open_for(&mut self, want: Option<(u32, u16)>, tx: Sender<AudioCmd>, status: &AudioStatus) -> (bool, bool) {
        // The old device's stream gives our mixer back when it's dropped.
        self.close();
        self.device = None;
        self.checked = Instant::now();
        let Some(device) = target(self.preferred.as_deref()) else {
            return (false, false);
        };
        let id = device.id().map(|i| i.to_string()).ok();
        let dev_name = device.description().ok().and_then(|d| {
            d.extended().first().cloned().or_else(|| Some(d.name().to_owned()))
        });
        let lost = self.lost.clone();
        lost.store(false, Ordering::Relaxed);
        let tx_err = tx.clone();
        let lost_err = lost.clone();
        let on_error = move |e: rodio::cpal::StreamError| {
            log::warn!("audio: output device error: {e}");
            if !lost_err.swap(true, Ordering::Relaxed) {
                let _ = tx_err.send(AudioCmd::DeviceLost);
            }
        };
        let mut mixer_rebuilt = false;

        #[cfg(windows)]
        if let Some((want_rate, want_channels)) = want {
            let new_rate = want_rate.max(1);
            let new_channels = want_channels.max(1);
            if new_rate != self.rate || new_channels != self.channels {
                let (mixer, source) = rodio::mixer::mixer(
                    std::num::NonZero::new(new_channels).unwrap(),
                    std::num::NonZero::new(new_rate).unwrap(),
                );
                self.mixer = mixer;
                *self.slot.lock().unwrap() = Some(source);
                self.rate = new_rate;
                self.channels = new_channels;
                mixer_rebuilt = true;
            }
            let tx_ex = tx.clone();
            let lost_ex = lost.clone();
            match crate::wasapi_exclusive::ExclusiveStream::open(
                dev_name,
                new_rate,
                new_channels,
                self.slot.clone(),
                move || {
                    log::warn!("audio: WASAPI exclusive device lost");
                    if !lost_ex.swap(true, Ordering::Relaxed) {
                        let _ = tx_ex.send(AudioCmd::DeviceLost);
                    }
                },
            ) {
                Ok(ex) => {
                    status.output_rate.store(ex.rate, Ordering::Relaxed);
                    status.output_bits.store(ex.bits, Ordering::Relaxed);
                    status.output_float.store(ex.is_float, Ordering::Relaxed);
                    status.output_exclusive.store(true, Ordering::Relaxed);
                    status.latency_ms.store(ex.latency_ms, Ordering::Relaxed);
                    log::info!(
                        "audio: WASAPI exclusive {:?} at {} Hz ({}-bit{})",
                        id,
                        ex.rate,
                        ex.bits,
                        if ex.is_float { " float" } else { "" }
                    );
                    self.exclusive = Some(ex);
                    self.device = id;
                    return (true, mixer_rebuilt);
                }
                Err(e) => {
                    log::info!("audio: WASAPI exclusive unavailable ({e}), using shared mode");
                }
            }
        }

        let picked_cfg = want.and_then(|(r, c)| best_supported_config(&device, r, c));
        let sink_res = if let Some(cfg) = &picked_cfg {
            let new_rate = cfg.sample_rate().max(1);
            let new_channels = cfg.channels().max(1);
            if new_rate != self.rate || new_channels != self.channels {
                let (mixer, source) = rodio::mixer::mixer(
                    std::num::NonZero::new(new_channels).unwrap(),
                    std::num::NonZero::new(new_rate).unwrap(),
                );
                self.mixer = mixer;
                *self.slot.lock().unwrap() = Some(source);
                self.rate = new_rate;
                self.channels = new_channels;
                mixer_rebuilt = true;
            }
            DeviceSinkBuilder::from_device(device)
                .map(|b| b.with_supported_config(cfg).with_error_callback(on_error))
                .and_then(|b| b.open_sink_or_fallback())
        } else {
            DeviceSinkBuilder::from_device(device).and_then(|b| b.with_error_callback(on_error).open_sink_or_fallback())
        };
        let sink = match sink_res {
            Ok(s) => s,
            Err(e) => {
                log::warn!("audio: couldn't open the output device: {e}");
                return (false, mixer_rebuilt);
            }
        };
        // A stream that failed on its own hands the mixer back as its thread exits,
        // which can be just after it reported the error.
        let waited = Instant::now();
        let source = loop {
            if let Some(source) = self.slot.lock().unwrap().take() {
                break source;
            }
            if waited.elapsed() > Duration::from_secs(1) {
                log::warn!("audio: mixer still held by the old device");
                return (false, mixer_rebuilt);
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        let mut sink = sink;
        sink.log_on_drop(false);
        let channels = rodio::Source::channels(&source).get();
        sink.mixer().add(Bridge { inner: Some(source), slot: self.slot.clone(), channels, n: 0 });
        // The position counts samples handed to the device; it plays them a buffer later
        // (rodio asks for ~50 ms), plus the shared-mode device period (~10 ms).
        let rate = sink.config().sample_rate().get().max(1);
        let fmt = sink.config().sample_format();
        let (_, bits, is_float) = format_rank(fmt);
        status.output_rate.store(rate, Ordering::Relaxed);
        status.output_bits.store(bits, Ordering::Relaxed);
        status.output_float.store(is_float, Ordering::Relaxed);
        status.output_exclusive.store(false, Ordering::Relaxed);
        let buffer_ms = match sink.config().buffer_size() {
            rodio::cpal::BufferSize::Fixed(n) => *n as u64 * 1000 / rate as u64,
            rodio::cpal::BufferSize::Default => 0,
        };
        status.latency_ms.store((buffer_ms + 10) as u32, Ordering::Relaxed);
        log::info!("audio: output device {:?} at {} Hz ({:?})", id, rate, fmt);
        self.sink = Some(sink);
        self.device = id;
        (true, mixer_rebuilt)
    }

    /// Whether the device to play through (the picked one if it's connected, else the
    /// default) differs from the one in use.
    fn default_changed(&mut self) -> bool {
        self.checked = Instant::now();
        let want = target(self.preferred.as_deref()).and_then(|d| d.id().ok()).map(|i| i.to_string());
        want.is_some() && want != self.device
    }
}

/// The picked device if it's connected, else the system default.
fn target(preferred: Option<&str>) -> Option<rodio::cpal::Device> {
    let host = rodio::cpal::default_host();
    if let Some(want) = preferred
        && let Some(d) = host.output_devices().ok().and_then(|mut all| all.find(|d| d.id().is_ok_and(|i| i.to_string() == want)))
    {
        return Some(d);
    }
    host.default_output_device()
}

/// An output device to offer in settings.
#[derive(Clone, PartialEq)]
pub struct OutputDevice {
    /// cpal's id: stable across reconnects.
    pub id: String,
    pub name: String,
}

/// The connected output devices, by the names Windows' sound settings show.
pub fn output_devices() -> Vec<OutputDevice> {
    let Ok(all) = rodio::cpal::default_host().output_devices() else { return Vec::new() };
    let mut out: Vec<OutputDevice> = all
        .filter_map(|d| {
            let id = d.id().ok()?.to_string();
            let desc = d.description().ok()?;
            // "Speakers (Realtek(R) Audio)" rather than just "Speakers".
            let name = desc.extended().first().cloned().unwrap_or_else(|| desc.name().to_owned());
            Some(OutputDevice { id, name })
        })
        .collect();
    out.sort_by_key(|a| a.name.to_lowercase());
    out
}

/// Our mixer's output, as a source in the device's mixer. Never ends, so the device
/// keeps it; gives the mixer back when the device's stream drops it.
struct Bridge {
    inner: Option<MixerSource>,
    slot: Arc<std::sync::Mutex<Option<MixerSource>>>,
    channels: u16,
    /// Samples handed out, to give the mixer back on a frame boundary (else the next
    /// device would get the channels swapped).
    n: u64,
}

impl Iterator for Bridge {
    type Item = rodio::Sample;
    fn next(&mut self) -> Option<Self::Item> {
        self.n += 1;
        Some(self.inner.as_mut().and_then(Iterator::next).unwrap_or(0.0))
    }
}

impl rodio::Source for Bridge {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> rodio::ChannelCount {
        self.inner.as_ref().map_or(std::num::NonZero::new(self.channels.max(1)).unwrap(), |s| s.channels())
    }
    fn sample_rate(&self) -> rodio::SampleRate {
        self.inner.as_ref().map_or(std::num::NonZero::new(48_000).unwrap(), |s| s.sample_rate())
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        if let Some(mut source) = self.inner.take() {
            while !self.n.is_multiple_of(self.channels.max(1) as u64) {
                source.next();
                self.n += 1;
            }
            *self.slot.lock().unwrap() = Some(source);
        }
    }
}

/// How often to look for a new default device while playing.
const DEVICE_CHECK: Duration = Duration::from_secs(1);

pub fn spawn(volume: f32, log_volume: bool, device: Option<String>, events: Sender<AudioEvent>, wake: impl Fn() + Send + 'static) -> AudioHandle {
    let (tx, rx) = unbounded();
    let status = Arc::new(AudioStatus::default());
    status.volume.store(volume.to_bits(), Ordering::Relaxed);
    status.log_volume.store(log_volume, Ordering::Relaxed);
    let st = status.clone();
    std::thread::Builder::new()
        .name("audio".into())
        .spawn({
            let tx = tx.clone();
            move || run(rx, tx, st, volume, device, events, wake)
        })
        .expect("spawn audio thread");
    AudioHandle { tx, status }
}

/// Pre-decoded next track held by the audio thread for instant crossfade or gapless handoff.
struct PreparedNext {
    for_generation: u64,
    video_id: String,
    decoder: TrackDecoder,
    shared: Arc<Shared>,
    mode: NextMode,
}

fn drop_prepared(slot: &mut Option<PreparedNext>) {
    if let Some(p) = slot.take() {
        p.shared.cancel();
    }
}

/// A gapless next track already appended to `player`, removable until its first sample is read.
struct QueuedGapless {
    for_generation: u64,
    video_id: String,
    shared: Arc<Shared>,
    fade_out: Arc<AtomicU32>,
    telemetry: Arc<TrackTelemetry>,
    slot: Arc<std::sync::Mutex<GaplessSlot<Meter<TrackDecoder>>>>,
    offset: Duration,
    gain: f32,
    mode: NextMode,
}

impl QueuedGapless {
    fn cancel_if_unstarted(&self) -> bool {
        let cancelled = self.slot.lock().unwrap().cancel();
        if cancelled {
            self.shared.cancel();
        }
        cancelled
    }

    fn started(&self) -> bool {
        self.slot.lock().unwrap().started
    }
}

/// Decide the actual transition mode, enforcing Bit-Perfect and Dolby Atmos exclusions.
fn effective_transition_mode(status: &AudioStatus, current: Option<&Shared>, next: &Shared, requested: NextMode) -> NextMode {
    if status.bit_perfect.load(Ordering::Relaxed) {
        return NextMode::Plain;
    }
    if current.is_some_and(Shared::is_atmos) || next.is_atmos() {
        return NextMode::Plain;
    }
    match requested {
        NextMode::Gapless => NextMode::Gapless,
        NextMode::Crossfade if status.crossfade_ms.load(Ordering::Relaxed) > 0 && !status.automix.load(Ordering::Relaxed) => NextMode::Crossfade,
        NextMode::Smart(exec)
            if status.smart_transition.load(Ordering::Relaxed)
                && (status.automix.load(Ordering::Relaxed) || status.crossfade_ms.load(Ordering::Relaxed) > 0) =>
        {
            NextMode::Smart(exec)
        }
        _ => NextMode::Plain,
    }
}

fn effective_smart_gain(status: &AudioStatus, shared: &Shared, planned_gain: f32) -> f32 {
    if status.bit_perfect.load(Ordering::Relaxed) && shared.is_lossless() {
        return 1.0;
    }
    // Avoid double loudness correction when stream-level LUFS normalization is already active.
    if status.normalize.load(Ordering::Relaxed) && shared.loudness_db.is_some() {
        1.0
    } else if planned_gain.is_finite() {
        planned_gain.clamp(0.5, 1.42)
    } else {
        1.0
    }
}

/// Decide if a prepared `Crossfade` should start right now and over what duration.
/// - Advances early if the outgoing track has entered true silence or a sustained quiet outro
///   (e.g., vocals ended while duration remains).
/// - Protects loud/active outros from being cut more than 5 s early even on a 12 s slider.
fn compute_crossfade_trigger(pos: Duration, dur: Duration, base_fade: Duration, telemetry: &TrackTelemetry) -> Option<Duration> {
    if base_fade.is_zero() || dur < Duration::from_secs(20) || dur <= base_fade * 2 {
        return None;
    }
    let remaining = dur.saturating_sub(pos);
    if pos > Duration::from_secs(20) {
        // 1. True trailing silence (>= 1.0 s below -50 dB in the final 25 s): advance right away.
        if remaining <= Duration::from_secs(25) && telemetry.silent_ms() >= 1000 {
            let fade = base_fade.min(Duration::from_millis(3000)).max(Duration::from_millis(500));
            return Some(fade);
        }
        // 2. Sustained quiet outro / singer stopped (>= 1.5 s well below song body in the final 20 s).
        if remaining <= Duration::from_secs(20) && telemetry.quiet_ms() >= 1500 {
            let fade = base_fade.min(remaining).max(Duration::from_millis(500));
            return Some(fade);
        }
    }
    // 3. Normal end-of-track overlap with outro protection: if the outro is still full-volume,
    //    cap the overlap at 5 s so audible vocals/instruments aren't chopped 10-12 s early.
    let body = telemetry.body_rms();
    let recent = telemetry.recent_rms();
    let effective = if body > SILENCE_RMS && recent >= body * 0.45 {
        base_fade.min(Duration::from_secs(5))
    } else {
        base_fade
    };
    if remaining <= effective {
        Some(effective.min(remaining).max(Duration::from_millis(QUICK_FADE_MS as u64)))
    } else {
        None
    }
}

/// Queue a gapless next track on the same `Player` this far before EOF.
const GAPLESS_QUEUE_AHEAD: Duration = Duration::from_secs(2);

fn run(
    rx: Receiver<AudioCmd>,
    tx: Sender<AudioCmd>,
    status: Arc<AudioStatus>,
    volume: f32,
    device: Option<String>,
    events: Sender<AudioEvent>,
    wake: impl Fn(),
) {
    let mut output = Output::new(tx.clone(), &status, device);
    if !output.is_open() {
        let _ = events.send(AudioEvent::Error("No audio output device".into()));
        wake();
    }
    let mut player = Player::connect_new(&output.mixer);
    player.set_volume(slider_gain(&status, volume));
    // The playing source's fade-out control and loudness/silence telemetry (see `Meter`).
    let mut fade_out = Arc::new(AtomicU32::new(0));
    let mut telemetry = Arc::new(TrackTelemetry::default());
    let mut outro_ready = Arc::new(AtomicBool::new(false));
    let mut outro_trigger_sample = Arc::new(AtomicU64::new(u64::MAX));
    let mut outro_slot: OutroLoopSlot = Default::default();
    // Pre-decoded next song ready for crossfade or gapless handoff.
    let mut prepared: Option<PreparedNext> = None;
    let mut queued_gapless: Option<QueuedGapless> = None;
    // Songs fading out under the current one (more than one only for a moment).
    let mut fading: Vec<Fading> = Vec::new();
    // Fade-in length carried over when a natural outgoing track faded out over its last ~2 s
    // while waiting for the next track to become ready.
    let mut pending_tail_fade_in: Option<u32> = None;
    // Whether `Ending` went out for this generation.
    let mut ending_sent = false;
    // The playing song's length. Not `status.duration()` at a handoff: the UI has
    // already put the next song's there.
    let mut length: Option<Duration> = None;

    // Generation of the source currently in the player (0 = nothing loaded).
    let mut current: u64 = 0;
    let mut shared: Option<Arc<Shared>> = None;
    let mut current_gain: f32 = 1.0;
    // The player counts position from when a source was appended; a swapped-in
    // seeked decoder starts at `offset`, and a gapless handoff subtracts `pos_base`.
    let mut offset = Duration::ZERO;
    let mut pos_base = Duration::ZERO;
    // Whether the playing decoder can seek in place (it indexed the whole file).
    let mut seekable = false;
    // Latest seek; a slower, older seek's decoder must not land after a newer one.
    let mut seek_seq: u64 = 0;
    let mut seek_fade_out = false;
    let seek_job: Arc<std::sync::Mutex<Option<SeekJob>>> = Default::default();
    let seek_busy = Arc::new(std::sync::atomic::AtomicBool::new(false));
    // Dev hook: YTM_DEVICE_LOST=<secs> acts as if the output device disconnected that
    // long into the first song (the error callback firing for a device that's gone).
    let mut dev_lost = std::env::var("YTM_DEVICE_LOST").ok().and_then(|v| v.parse::<f32>().ok()).map(Duration::from_secs_f32);
    // When `Pause` was requested and we're still fading out before calling `player.pause()`.
    let mut pausing: Option<Instant> = None;
    let apply_volumes = |player: &Player, shared: Option<&Arc<Shared>>, gain: f32, fading: &[Fading], fade: f32| {
        let v = slider_gain(&status, f32::from_bits(status.volume.load(Ordering::Relaxed))) * fade;
        player.set_volume(v * norm_gain(&status, shared.map(|s| s.as_ref())) * gain);
        for f in fading {
            f.player.set_volume(v * norm_gain(&status, f.shared.as_deref()) * f.gain);
        }
    };
    loop {
        // Poll while playing so the position stays fresh and the end is noticed; idle otherwise.
        let timeout = if pausing.is_some() {
            PAUSE_FADE_POLL
        } else if (current != 0 || !fading.is_empty()) && !player.is_paused() {
            Duration::from_millis(100)
        } else {
            Duration::from_secs(3600)
        };
        match rx.recv_timeout(timeout) {
            Ok(AudioCmd::Start { generation, decoder, shared: s, at }) => {
                if generation != status.wanted_gen.load(Ordering::Relaxed) {
                    log::debug!("audio: dropping stale generation {generation}");
                    continue;
                }
                if let Some(p) = prepared.take() && !Arc::ptr_eq(&p.shared, &s) {
                    p.shared.cancel();
                }
                if let Some(q) = queued_gapless.take() {
                    q.cancel_if_unstarted();
                }
                if pausing.take().is_some() {
                    apply_volumes(&player, shared.as_ref(), current_gain, &fading, 1.0);
                }
                log::debug!("audio: start generation {generation}");
                let track_rate = rodio::Source::sample_rate(&decoder).get();
                let track_channels = rodio::Source::channels(&decoder).get();
                let want_exclusive = status.bit_perfect.load(Ordering::Relaxed) && s.is_lossless();
                if want_exclusive {
                    if !output.is_open() || !output.is_exclusive() || output.default_changed() || output.rate != track_rate || output.channels != track_channels {
                        player.clear();
                        fading.clear();
                        let (_, rebuilt) = output.open_for(Some((track_rate, track_channels)), tx.clone(), &status);
                        if rebuilt {
                            player = Player::connect_new(&output.mixer);
                        }
                    }
                } else if !output.is_open() || output.is_exclusive() || output.default_changed() {
                    if output.is_exclusive() {
                        player.clear();
                        fading.clear();
                    }
                    output.open(tx.clone(), &status);
                }
                player.clear();
                current_gain = 1.0;
                let gain = norm_gain(&status, Some(&s)) * current_gain;
                log::info!("audio: loudness {:?} dB, normalization gain {gain:.3}", s.loudness_db);
                player.set_volume(slider_gain(&status, f32::from_bits(status.volume.load(Ordering::Relaxed))) * gain);
                // Fade in only over a song still playing, both over the same length.
                fading.retain(|f| !f.player.empty());
                let smart_active = status.smart_transition();
                let skip_len = if smart_active {
                    crate::transition::MANUAL_FADE_MS
                } else {
                    status.crossfade_ms.load(Ordering::Relaxed)
                };
                let natural_len = mix_ms(&status, length);
                let mut fade_in = 0;
                for f in fading.iter_mut().filter(|f| f.waiting.is_some()) {
                    let is_natural = f.natural;
                    let len = f.start(
                        if is_natural { natural_len } else { skip_len },
                        is_natural && status.automix.load(Ordering::Relaxed),
                    );
                    if is_natural || !smart_active {
                        fade_in = len;
                    }
                    log::info!("audio: crossfade into generation {generation} over {len} ms");
                }
                if fade_in > 0 {
                    pending_tail_fade_in = None;
                } else if let Some(tail_in) = pending_tail_fade_in.take()
                    && !status.bit_perfect.load(Ordering::Relaxed)
                {
                    fade_in = tail_in;
                    log::info!("audio: tail fade-in for generation {generation} over {fade_in} ms");
                }
                fade_out = Arc::new(AtomicU32::new(0));
                telemetry = Arc::new(TrackTelemetry::default());
                let mix = fade_in > 0 && status.automix.load(Ordering::Relaxed);
                status.bpm.store(s.tempo.get().copied().flatten().unwrap_or(0.0).to_bits(), Ordering::Relaxed);
                status.current_body_rms.store(0.0f32.to_bits(), Ordering::Relaxed);
                status.mix_duration_ms.store(fade_in, Ordering::Relaxed);
                status.mix_active.store(mix, Ordering::Relaxed);
                status.mix_generation.store(generation, Ordering::Release);
                outro_ready = Arc::new(AtomicBool::new(false));
                outro_trigger_sample = Arc::new(AtomicU64::new(u64::MAX));
                outro_slot = Default::default();
                player.append(
                    Meter::with_options(decoder, status.clone(), fade_in, fade_out.clone(), mix, s.tempo.clone(), telemetry.clone(), false)
                        .with_outro(outro_ready.clone(), outro_trigger_sample.clone(), outro_slot.clone()),
                );
                player.play();
                // 0 means the stream didn't say; keep the length the UI already knows.
                if s.duration_ms > 0 {
                    status.duration_ms.store(s.duration_ms, Ordering::Relaxed);
                }
                length = status.duration();
                if let Some(old) = shared.replace(s.clone())
                    && !Arc::ptr_eq(&old, &s)
                {
                    old.cancel();
                }
                current = generation;
                offset = at;
                pos_base = Duration::ZERO;
                seekable = !at.is_zero();
                ending_sent = false;
                status.playing.store(true, Ordering::Relaxed);
            }
            Ok(AudioCmd::PrepareNext { for_generation, video_id, decoder, shared: s, mode }) => {
                if for_generation != current || current == 0 {
                    log::debug!("audio: dropping stale PrepareNext for gen {for_generation} (current {current})");
                    if shared.as_ref().is_none_or(|cur| !Arc::ptr_eq(cur, &s)) {
                        s.cancel();
                    }
                    continue;
                }
                if let Some(p) = prepared.take() && !Arc::ptr_eq(&p.shared, &s) {
                    p.shared.cancel();
                }
                if let Some(q) = queued_gapless.take() {
                    if !Arc::ptr_eq(&q.shared, &s) {
                        q.cancel_if_unstarted();
                    } else {
                        let _ = q.slot.lock().unwrap().cancel();
                    }
                }
                log::debug!("audio: prepared next {video_id} for gen {for_generation} ({mode:?})");
                prepared = Some(PreparedNext { for_generation, video_id, decoder, shared: s, mode });
            }
            Ok(AudioCmd::ClearPrepared) => {
                drop_prepared(&mut prepared);
                if let Some(q) = queued_gapless.take() {
                    q.cancel_if_unstarted();
                }
            }
            Ok(AudioCmd::SetOutroLoop { for_generation, loop_data }) => {
                if for_generation == current && current != 0 && status.smart_outro() && !seekable
                    && let Ok(mut slot) = outro_slot.lock()
                {
                    let trigger_samples = loop_data.trigger_frame.saturating_mul(loop_data.channels.max(1) as u64);
                    *slot = Some(loop_data);
                    outro_trigger_sample.store(trigger_samples, Ordering::Release);
                    outro_ready.store(true, Ordering::Release);
                } else {
                    drop(loop_data);
                }
            }
            Ok(AudioCmd::Replace { generation, seek, decoder, at, seekable: s }) => {
                if generation != current || seek != seek_seq {
                    continue;
                }
                if let Some(q) = queued_gapless.take() {
                    q.cancel_if_unstarted();
                }
                if pausing.take().is_some() {
                    apply_volumes(&player, shared.as_ref(), current_gain, &fading, 0.0);
                    player.pause();
                    fading.iter().for_each(|f| f.player.pause());
                }
                log::debug!("audio: seek to {at:?} via new decoder (seekable: {s})");
                seekable = s;
                let paused = player.is_paused();
                if std::mem::take(&mut seek_fade_out) && !paused && !player.empty() {
                    fade_out.store(crate::transition::MANUAL_FADE_MS, Ordering::Relaxed);
                    let old = std::mem::replace(&mut player, Player::connect_new(&output.mixer));
                    let gain = norm_gain(&status, shared.as_deref()) * current_gain;
                    player.set_volume(slider_gain(&status, f32::from_bits(status.volume.load(Ordering::Relaxed))) * gain);
                    // Keep `shared: None` on the outgoing seek tail so dropping it never cancels the active stream.
                    fading.push(Fading {
                        player: old,
                        offset,
                        pos_base,
                        total: length,
                        shared: None,
                        gain: current_gain,
                        out: fade_out.clone(),
                        waiting: None,
                        natural: false,
                    });
                } else {
                    player.clear();
                }
                fade_out = Arc::new(AtomicU32::new(0));
                telemetry = Arc::new(TrackTelemetry::default());
                let analysis = shared.as_ref().expect("a current generation has a stream").tempo.clone();
                player.append(Meter::with_options(decoder, status.clone(), 0, fade_out.clone(), false, analysis, telemetry.clone(), false));
                if !paused {
                    player.play();
                }
                offset = at;
                pos_base = Duration::ZERO;
                ending_sent = false;
            }
            Ok(AudioCmd::Pause) => {
                log::debug!("audio: pause at {:?}", offset + player.get_pos());
                if pausing.is_none() {
                    if !player.is_paused() && (current != 0 || !fading.is_empty()) {
                        pausing = Some(Instant::now());
                    } else {
                        player.pause();
                        fading.iter().for_each(|f| f.player.pause());
                    }
                }
                status.playing.store(false, Ordering::Relaxed);
                // So the UI (and the system media controls it syncs) see it even when idle.
                wake();
            }
            Ok(AudioCmd::Resume) => {
                log::debug!("audio: resume (generation {current})");
                if pausing.take().is_some() {
                    apply_volumes(&player, shared.as_ref(), current_gain, &fading, 1.0);
                    status.playing.store(true, Ordering::Relaxed);
                    wake();
                } else if current != 0 || !fading.is_empty() {
                    // Headphones may have come back (or gone) while paused.
                    if !output.is_open() || output.default_changed() {
                        output.open(tx.clone(), &status);
                    }
                    apply_volumes(&player, shared.as_ref(), current_gain, &fading, 1.0);
                    if current != 0 {
                        player.play();
                    }
                    fading.iter().for_each(|f| f.player.play());
                    status.playing.store(current != 0, Ordering::Relaxed);
                    wake();
                }
            }
            // One crossfade at a time: skipping again mid-fade cuts over (below) instead
            // of piling a third song on.
            Ok(AudioCmd::Handoff)
                if pausing.is_none()
                    && mix_ms(&status, length) > 0
                    && current != 0
                    && !player.is_paused()
                    && !player.empty()
                    && fading.iter().all(|f| f.player.empty()) =>
            {
                // Release prepared decoder without cancelling `shared` so `start_playback` can reuse it if matching.
                prepared = None;
                if let Some(q) = queued_gapless.take() {
                    q.cancel_if_unstarted();
                }
                // Keeps playing at full volume until the next song starts (see `Start`).
                let pos = offset + player.get_pos().saturating_sub(pos_base);
                let left = length.map(|d| d.saturating_sub(pos));
                log::debug!("audio: handing off from generation {current}, {left:?} left");
                let old = std::mem::replace(&mut player, Player::connect_new(&output.mixer));
                fading.push(Fading {
                    player: old,
                    offset,
                    pos_base,
                    total: length,
                    shared: shared.take(),
                    gain: current_gain,
                    out: fade_out.clone(),
                    waiting: Some((Instant::now(), left)),
                    natural: ending_sent,
                });
                current = 0;
                current_gain = 1.0;
                status.playing.store(false, Ordering::Relaxed);
                status.set_position(0);
            }
            Ok(cmd @ (AudioCmd::Stop | AudioCmd::ManualSkip | AudioCmd::Handoff)) => {
                outro_ready.store(false, Ordering::Release);
                if let Ok(mut slot) = outro_slot.lock() {
                    slot.take();
                }
                pausing = None;
                pending_tail_fade_in = None;
                seek_fade_out = false;
                // Release prepared decoder without cancelling `shared` so manual skip to the next track
                // can still reuse its buffered stream via `prepared_meta` (non-matching streams are
                // cancelled in `start_playback`, and explicit `ClearPrepared` cancels immediately).
                prepared = None;
                if let Some(q) = queued_gapless.take() {
                    q.cancel_if_unstarted();
                }
                let fade_ms = match cmd {
                    AudioCmd::Handoff => QUICK_FADE_MS,
                    AudioCmd::ManualSkip => crate::transition::MANUAL_FADE_MS,
                    AudioCmd::Stop => PAUSE_FADE_MS,
                    _ => unreachable!(),
                };
                for f in fading.iter_mut() {
                    f.waiting = None;
                    f.natural = false;
                    if !f.player.is_paused() && !f.player.empty() {
                        f.out.store(fade_ms, Ordering::Relaxed);
                    }
                }
                fading.retain(|f| !f.player.is_paused() && !f.player.empty());
                if matches!(cmd, AudioCmd::Handoff) {
                    log::debug!("audio: skipped mid-crossfade, cutting over");
                }
                if current != 0 && !player.is_paused() && !player.empty() {
                    fade_out.store(fade_ms, Ordering::Relaxed);
                    let old = std::mem::replace(&mut player, Player::connect_new(&output.mixer));
                    fading.push(Fading {
                        player: old,
                        offset,
                        pos_base,
                        total: length,
                        shared: shared.take(),
                        gain: current_gain,
                        out: fade_out.clone(),
                        waiting: None,
                        natural: false,
                    });
                } else {
                    player.clear();
                }
                current = 0;
                current_gain = 1.0;
                status.mix_active.store(false, Ordering::Relaxed);
                status.mix_generation.store(0, Ordering::Release);
                // Also stops a seek still waiting on this download.
                if let Some(old) = shared.take() {
                    old.cancel();
                }
                status.playing.store(false, Ordering::Relaxed);
                status.set_position(0);
            }
            Ok(cmd @ (AudioCmd::Seek(_) | AudioCmd::SeekLive { .. })) => {
                let (pos, live) = match cmd {
                    AudioCmd::SeekLive { pos, at } => (pos + at.elapsed(), Some((pos, at))),
                    AudioCmd::Seek(pos) => (pos, None),
                    _ => unreachable!(),
                };
                seek_seq += 1;
                if current == 0 {
                    continue;
                }
                if pausing.take().is_some() {
                    apply_volumes(&player, shared.as_ref(), current_gain, &fading, 0.0);
                    player.pause();
                    fading.iter().for_each(|f| f.player.pause());
                }
                let smart_seek = live.is_none() && status.smart_transition();
                let clear_fade_ms = if smart_seek { crate::transition::MANUAL_FADE_MS } else { QUICK_FADE_MS };
                // Seeking ends a crossfade: the new song alone from here.
                for f in &fading {
                    f.out.store(clear_fade_ms, Ordering::Relaxed);
                }
                if let Some(q) = queued_gapless.take() {
                    q.cancel_if_unstarted();
                }
                pending_tail_fade_in = None;
                ending_sent = false;
                telemetry.reset_silence();
                let want_outgoing_fade = smart_seek && !player.is_paused() && !player.empty();
                seek_fade_out = want_outgoing_fade;
                // A seekable decoder already indexed the (fully downloaded) file.
                if !want_outgoing_fade && seekable && player.try_seek(pos).is_ok() {
                    log::debug!("audio: seek to {pos:?} in place");
                    offset = Duration::ZERO;
                    pos_base = Duration::ZERO;
                    status.set_position(pos.as_millis() as u64);
                    continue;
                }
                // The playing decoder was opened non-seekable for a fast start. Build a
                // seekable one over the same buffer off-thread (it needs every fragment
                // header, so it may wait for the download) and swap it in. Back to the
                // start, a fresh non-seekable decoder is enough and opens at once.
                if let Some(s) = shared.clone() {
                    // One builder at a time, always for the latest seek: a burst of seeks
                    // (a jam catching up) mustn't pile up threads waiting on the download.
                    *seek_job.lock().unwrap() = Some(SeekJob { shared: s, pos, live, generation: current, seek: seek_seq });
                    if !seek_busy.swap(true, Ordering::AcqRel) {
                        let (job, busy, tx, events) = (seek_job.clone(), seek_busy.clone(), tx.clone(), events.clone());
                        std::thread::spawn(move || {
                            loop {
                                let next = job.lock().unwrap().take();
                                match next {
                                    Some(j) => build_seek(j, &tx, &events),
                                    None => {
                                        busy.store(false, Ordering::Release);
                                        // A seek that came in just now finds `busy` already false, or is taken here.
                                        if job.lock().unwrap().is_none() || busy.swap(true, Ordering::AcqRel) {
                                            break;
                                        }
                                    }
                                }
                            }
                        });
                    }
                }
            }
            Ok(AudioCmd::DeviceLost) => {
                let was = output.device.clone();
                output.open(tx.clone(), &status);
                // The device itself went away, not a hiccup on the same one: pause, as
                // unplugging headphones does, rather than carry on out of the speakers.
                if output.device != was && !player.is_paused() && (current != 0 || !fading.is_empty()) {
                    log::info!("audio: output device gone, pausing");
                    pausing = None;
                    player.pause();
                    fading.iter().for_each(|f| f.player.pause());
                    status.playing.store(false, Ordering::Relaxed);
                    wake();
                }
            }
            Ok(AudioCmd::SetDevice(id)) => {
                log::info!("audio: output device set to {id:?}");
                output.preferred = id;
                if output.default_changed() || !output.is_open() {
                    output.open(tx.clone(), &status);
                }
            }
            Ok(AudioCmd::SetBitPerfect(on)) => {
                log::info!("audio: bit-perfect mode {}", if on { "enabled" } else { "disabled" });
                if on {
                    current_gain = 1.0;
                }
                let fade = pausing.map_or(1.0, |at| pause_fade_gain(at.elapsed()));
                apply_volumes(&player, shared.as_ref(), current_gain, &fading, fade);
                if !on && output.is_exclusive() && current == 0 {
                    output.open(tx.clone(), &status);
                }
            }
            Ok(AudioCmd::Volume(_)) => {
                let fade = pausing.map_or(1.0, |at| pause_fade_gain(at.elapsed()));
                apply_volumes(&player, shared.as_ref(), current_gain, &fading, fade);
            }
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => return,
        }

        if let Some(started) = pausing {
            let gain = pause_fade_gain(started.elapsed());
            apply_volumes(&player, shared.as_ref(), current_gain, &fading, gain);
            if gain == 0.0 {
                player.pause();
                fading.iter().for_each(|f| f.player.pause());
                pausing = None;
            }
        }

        if current != 0 && dev_lost.is_some_and(|at| offset + player.get_pos() >= at) {
            dev_lost = None;
            log::info!("audio: dev hook: output device lost");
            output.close();
            output.device = Some("dev-hook-gone".into());
            output.lost.store(true, Ordering::Relaxed);
            let _ = tx.send(AudioCmd::DeviceLost);
        }
        // Follow the default device while playing (headphones connecting take over).
        // A failed device is `DeviceLost`'s to handle (it decides whether to pause).
        if (current != 0 || !fading.is_empty())
            && !player.is_paused()
            && output.checked.elapsed() >= DEVICE_CHECK
            && !output.lost.load(Ordering::Relaxed)
            && (!output.is_open() || output.default_changed())
        {
            output.open(tx.clone(), &status);
        }
        if !fading.is_empty() {
            if let Some(f) = fading.iter().find(|f| f.natural) {
                status.sample_outgoing(f.offset + f.player.get_pos().saturating_sub(f.pos_base), !f.player.is_paused() && !f.player.empty());
            }
            if pausing.is_none() {
                let automix = status.automix.load(Ordering::Relaxed);
                for f in fading.iter_mut().filter(|f| f.waiting.is_some() && !f.player.is_paused()) {
                    if !f.natural {
                        // Manual skip handoff: don't hold the outgoing song past HANDOFF_WAIT.
                        if !automix && f.waiting.is_some_and(|(at, _)| at.elapsed() > HANDOFF_WAIT) {
                            let len = f.start(status.crossfade_ms.load(Ordering::Relaxed), false);
                            log::debug!("audio: manual handoff timed out, fading out over {len} ms");
                        }
                    } else if let Some(rem) = f.remaining() && rem <= TAIL_FADE_WINDOW {
                        // Natural ending handoff: keep full volume until the last ~2 s, then fade
                        // out smoothly over the tail and fade the next song in once it arrives.
                        let len = f.start(rem.as_millis() as u32, automix);
                        let tail_in = mix_ms(&status, f.total).min(TAIL_FADE_WINDOW.as_millis() as u32).max(QUICK_FADE_MS);
                        pending_tail_fade_in = Some(tail_in);
                        log::info!("audio: next song not ready near end, tail fade-out over {len} ms");
                    }
                }
            }
            fading.retain(|f| !f.player.empty());
            if fading.is_empty() {
                status.mix_active.store(false, Ordering::Relaxed);
                wake();
                log::debug!("audio: crossfade done");
            }
        }
        if current != 0 {
            // Notice if a queued gapless track has started pulling samples on the same Player.
            if queued_gapless.as_ref().is_some_and(QueuedGapless::started) {
                let q = queued_gapless.take().unwrap();
                if q.for_generation == current
                    && status.wanted_gen.compare_exchange(current, current + 1, Ordering::AcqRel, Ordering::Acquire).is_ok()
                {
                    let from_gen = current;
                    let to_gen = current + 1;
                    pos_base = player.get_pos();
                    offset = q.offset;
                    current_gain = q.gain;
                    let gain = norm_gain(&status, Some(&q.shared)) * current_gain;
                    player.set_volume(slider_gain(&status, f32::from_bits(status.volume.load(Ordering::Relaxed))) * gain);
                    if q.shared.duration_ms > 0 {
                        status.duration_ms.store(q.shared.duration_ms, Ordering::Relaxed);
                    }
                    length = (q.shared.duration_ms > 0).then(|| Duration::from_millis(q.shared.duration_ms));
                    if let Some(old) = shared.replace(q.shared.clone())
                        && !Arc::ptr_eq(&old, &q.shared)
                    {
                        old.cancel();
                    }
                    fade_out = q.fade_out;
                    telemetry = q.telemetry;
                    current = to_gen;
                    seekable = false;
                    ending_sent = false;
                    status.bpm.store(q.shared.tempo.get().copied().flatten().unwrap_or(0.0).to_bits(), Ordering::Relaxed);
                    status.current_body_rms.store(0.0f32.to_bits(), Ordering::Relaxed);
                    status.set_position(offset.as_millis() as u64);
                    status.playing.store(true, Ordering::Relaxed);
                    log::info!("audio: seamless transition ({:?}) gen {from_gen} -> {to_gen} ({})", q.mode, q.video_id);
                    let _ = events.send(AudioEvent::Transitioned {
                        from_generation: from_gen,
                        to_generation: to_gen,
                        video_id: q.video_id,
                        mode: q.mode,
                        fade_ms: 0,
                    });
                    wake();
                }
            }

            let pos = offset + player.get_pos().saturating_sub(pos_base);
            status.set_position(pos.as_millis() as u64);

            // Handle prepared next song directly on the audio thread (0 ms UI roundtrip).
            if pausing.is_none()
                && !player.is_paused()
                && queued_gapless.is_none()
                && shared.as_ref().is_some_and(|s| s.error().is_none())
                && let Some(d) = length
                && let Some(prep_mode) = prepared.as_ref().filter(|p| p.for_generation == current).map(|p| {
                    effective_transition_mode(&status, shared.as_deref(), &p.shared, p.mode)
                })
            {
                let remaining = d.saturating_sub(pos);
                match prep_mode {
                    NextMode::Gapless if remaining <= GAPLESS_QUEUE_AHEAD => {
                        let p = prepared.take().unwrap();
                        p.shared.promote();
                        let next_fade_out = Arc::new(AtomicU32::new(0));
                        let next_tel = Arc::new(TrackTelemetry::default());
                        let meter = Meter::with_options(
                            p.decoder,
                            status.clone(),
                            0,
                            next_fade_out.clone(),
                            false,
                            p.shared.tempo.clone(),
                            next_tel.clone(),
                            false,
                        );
                        let (src, slot) = GaplessSource::new(meter);
                        player.append(src);
                        log::debug!("audio: queued gapless {} ({remaining:?} left)", p.video_id);
                        queued_gapless = Some(QueuedGapless {
                            for_generation: p.for_generation,
                            video_id: p.video_id,
                            shared: p.shared,
                            fade_out: next_fade_out,
                            telemetry: next_tel,
                            slot,
                            offset: Duration::ZERO,
                            gain: 1.0,
                            mode: NextMode::Gapless,
                        });
                    }
                    NextMode::Crossfade => {
                        let base_fade = Duration::from_millis(status.crossfade_ms.load(Ordering::Relaxed) as u64);
                        if let Some(fade_dur) = compute_crossfade_trigger(pos, d, base_fade, &telemetry)
                            && status.wanted_gen.compare_exchange(current, current + 1, Ordering::AcqRel, Ordering::Acquire).is_ok()
                        {
                            let p = prepared.take().unwrap();
                            p.shared.promote();
                            let from_gen = current;
                            let to_gen = current + 1;
                            let fade_ms = fade_dur.as_millis() as u32;
                            // Fade out current song on its existing Player.
                            pending_tail_fade_in = None;
                            fade_out.store(fade_ms, Ordering::Relaxed);
                            status.sample_outgoing(pos, true);
                            let old_player = std::mem::replace(&mut player, Player::connect_new(&output.mixer));
                            fading.push(Fading {
                                player: old_player,
                                offset,
                                pos_base,
                                total: length,
                                shared: shared.take(),
                                gain: current_gain,
                                out: fade_out.clone(),
                                waiting: None,
                                natural: true,
                            });
                            // Start incoming song on fresh Player with equal-power fade-in & leading silence skip.
                            current_gain = 1.0;
                            let gain = norm_gain(&status, Some(&p.shared)) * current_gain;
                            player.set_volume(slider_gain(&status, f32::from_bits(status.volume.load(Ordering::Relaxed))) * gain);
                            fade_out = Arc::new(AtomicU32::new(0));
                            telemetry = Arc::new(TrackTelemetry::default());
                            status.bpm.store(p.shared.tempo.get().copied().flatten().unwrap_or(0.0).to_bits(), Ordering::Relaxed);
                            status.current_body_rms.store(0.0f32.to_bits(), Ordering::Relaxed);
                            status.mix_duration_ms.store(fade_ms, Ordering::Relaxed);
                            status.mix_active.store(fade_ms >= 1000, Ordering::Relaxed);
                            status.mix_generation.store(to_gen, Ordering::Release);
                            player.append(Meter::with_options(
                                p.decoder,
                                status.clone(),
                                fade_ms,
                                fade_out.clone(),
                                false,
                                p.shared.tempo.clone(),
                                telemetry.clone(),
                                true,
                            ));
                            player.play();
                            if p.shared.duration_ms > 0 {
                                status.duration_ms.store(p.shared.duration_ms, Ordering::Relaxed);
                            }
                            length = (p.shared.duration_ms > 0).then(|| Duration::from_millis(p.shared.duration_ms));
                            shared = Some(p.shared.clone());
                            current = to_gen;
                            offset = Duration::ZERO;
                            pos_base = Duration::ZERO;
                            seekable = false;
                            ending_sent = false;
                            status.set_position(0);
                            status.playing.store(true, Ordering::Relaxed);
                            log::info!("audio: crossfade gen {from_gen} -> {to_gen} ({}) over {fade_ms} ms ({remaining:?} left)", p.video_id);
                            let _ = events.send(AudioEvent::Transitioned {
                                from_generation: from_gen,
                                to_generation: to_gen,
                                video_id: p.video_id,
                                mode: NextMode::Crossfade,
                                fade_ms,
                            });
                            wake();
                        }
                    }
                    NextMode::Smart(exec) => {
                        use crate::transition::{TransitionCurve, TransitionType};
                        match exec.tipe {
                            TransitionType::PureGapless if remaining <= GAPLESS_QUEUE_AHEAD => {
                                let p = prepared.take().unwrap();
                                p.shared.promote();
                                let next_fade_out = Arc::new(AtomicU32::new(0));
                                let next_tel = Arc::new(TrackTelemetry::default());
                                let meter = Meter::with_options(
                                    p.decoder,
                                    status.clone(),
                                    0,
                                    next_fade_out.clone(),
                                    false,
                                    p.shared.tempo.clone(),
                                    next_tel.clone(),
                                    false,
                                );
                                let (src, slot) = GaplessSource::new(meter);
                                player.append(src);
                                log::info!("audio: queued smart pure-gapless {} ({remaining:?} left)", p.video_id);
                                queued_gapless = Some(QueuedGapless {
                                    for_generation: p.for_generation,
                                    video_id: p.video_id,
                                    shared: p.shared,
                                    fade_out: next_fade_out,
                                    telemetry: next_tel,
                                    slot,
                                    offset: Duration::ZERO,
                                    gain: 1.0,
                                    mode: NextMode::Smart(exec),
                                });
                            }
                            TransitionType::CleanHandoff => {
                                let a_cut = Duration::from_millis(exec.a_cut_ms).min(d);
                                let fade_dur = Duration::from_millis(exec.fade_ms.max(QUICK_FADE_MS) as u64);
                                let fade_start = a_cut.saturating_sub(fade_dur);
                                if pos >= fade_start || remaining <= fade_dur {
                                    let p = prepared.take().unwrap();
                                    p.shared.promote();
                                    let actual_ms = a_cut
                                        .saturating_sub(pos)
                                        .as_millis()
                                        .clamp(QUICK_FADE_MS as u128, exec.fade_ms.max(QUICK_FADE_MS) as u128)
                                        as u32;
                                    let mut out_word = actual_ms;
                                    if exec.kurva == TransitionCurve::NaturalTail {
                                        out_word |= NATURAL_TAIL_FADE;
                                    }
                                    if exec.low_end_clash && !status.bit_perfect.load(Ordering::Relaxed) {
                                        out_word |= SMART_HP_FADE;
                                    }
                                    // Fade A completely to zero at `a_cut`, then pull sample 0 of B at full volume on the same Player.
                                    fade_out.store(out_word, Ordering::Relaxed);
                                    let next_fade_out = Arc::new(AtomicU32::new(0));
                                    let next_tel = Arc::new(TrackTelemetry::default());
                                    let gain_b = effective_smart_gain(&status, &p.shared, exec.gain_b);
                                    let meter = Meter::with_options(
                                        p.decoder,
                                        status.clone(),
                                        0,
                                        next_fade_out.clone(),
                                        false,
                                        p.shared.tempo.clone(),
                                        next_tel.clone(),
                                        false,
                                    );
                                    let (src, slot) = GaplessSource::new(meter);
                                    player.append(src);
                                    log::info!(
                                        "audio: smart clean-handoff {} queued (A fade-out {actual_ms} ms to A_cut {a_cut:?}, b_offset {} ms, gain_b {gain_b:.3})",
                                        p.video_id,
                                        exec.b_start_ms
                                    );
                                    queued_gapless = Some(QueuedGapless {
                                        for_generation: p.for_generation,
                                        video_id: p.video_id,
                                        shared: p.shared,
                                        fade_out: next_fade_out,
                                        telemetry: next_tel,
                                        slot,
                                        offset: Duration::from_millis(exec.b_start_ms),
                                        gain: gain_b,
                                        mode: NextMode::Smart(exec),
                                    });
                                }
                            }
                            TransitionType::Overlap | TransitionType::Gapless => {
                                let min_tail = Duration::from_millis(QUICK_FADE_MS as u64);
                                let a_cut = Duration::from_millis(exec.a_cut_ms).min(d);
                                let a_trigger = Duration::from_millis(exec.a_trigger_ms)
                                    .min(d.saturating_sub(min_tail));
                                let early_silence = exec.tipe == TransitionType::Overlap
                                    && pos > Duration::from_secs(20)
                                    && remaining <= Duration::from_secs(25)
                                    && telemetry.silent_ms() >= 1200;
                                if (pos >= a_trigger || early_silence)
                                    && status.wanted_gen.compare_exchange(current, current + 1, Ordering::AcqRel, Ordering::Acquire).is_ok()
                                {
                                    let p = prepared.take().unwrap();
                                    p.shared.promote();
                                    let from_gen = current;
                                    let to_gen = current + 1;
                                    let planned_ms = exec.fade_ms.max(QUICK_FADE_MS);
                                    let fade_ms = if early_silence {
                                        planned_ms.min(3000).max(500)
                                    } else {
                                        a_cut
                                            .saturating_sub(pos)
                                            .as_millis()
                                            .clamp(QUICK_FADE_MS as u128, planned_ms as u128)
                                            as u32
                                    };
                                    let mut out_word = fade_ms;
                                    if exec.kurva == TransitionCurve::NaturalTail {
                                        out_word |= NATURAL_TAIL_FADE;
                                    }
                                    if exec.tipe == TransitionType::Overlap
                                        && exec.low_end_clash
                                        && !status.bit_perfect.load(Ordering::Relaxed)
                                    {
                                        out_word |= SMART_HP_FADE;
                                    }
                                    pending_tail_fade_in = None;
                                    fade_out.store(out_word, Ordering::Relaxed);
                                    status.sample_outgoing(pos, true);
                                    let old_player = std::mem::replace(&mut player, Player::connect_new(&output.mixer));
                                    fading.push(Fading {
                                        player: old_player,
                                        offset,
                                        pos_base,
                                        total: length,
                                        shared: shared.take(),
                                        gain: current_gain,
                                        out: fade_out.clone(),
                                        waiting: None,
                                        natural: true,
                                    });
                                    current_gain = effective_smart_gain(&status, &p.shared, exec.gain_b);
                                    let gain = norm_gain(&status, Some(&p.shared)) * current_gain;
                                    player.set_volume(slider_gain(&status, f32::from_bits(status.volume.load(Ordering::Relaxed))) * gain);
                                    fade_out = Arc::new(AtomicU32::new(0));
                                    telemetry = Arc::new(TrackTelemetry::default());
                                    status.bpm.store(p.shared.tempo.get().copied().flatten().unwrap_or(0.0).to_bits(), Ordering::Relaxed);
                                    status.current_body_rms.store(0.0f32.to_bits(), Ordering::Relaxed);
                                    status.mix_duration_ms.store(fade_ms, Ordering::Relaxed);
                                    status.mix_active.store(fade_ms >= 1000, Ordering::Relaxed);
                                    status.mix_generation.store(to_gen, Ordering::Release);
                                    player.append(Meter::with_options(
                                        p.decoder,
                                        status.clone(),
                                        fade_ms,
                                        fade_out.clone(),
                                        false,
                                        p.shared.tempo.clone(),
                                        telemetry.clone(),
                                        false,
                                    ));
                                    player.play();
                                    if p.shared.duration_ms > 0 {
                                        status.duration_ms.store(p.shared.duration_ms, Ordering::Relaxed);
                                    }
                                    length = (p.shared.duration_ms > 0).then(|| Duration::from_millis(p.shared.duration_ms));
                                    shared = Some(p.shared.clone());
                                    current = to_gen;
                                    offset = Duration::from_millis(exec.b_start_ms);
                                    pos_base = Duration::ZERO;
                                    seekable = false;
                                    ending_sent = false;
                                    status.set_position(exec.b_start_ms);
                                    status.playing.store(true, Ordering::Relaxed);
                                    log::info!(
                                        "audio: smart {:?} gen {from_gen} -> {to_gen} ({}) over {fade_ms} ms (b_offset={} ms, gain_b={current_gain:.3}, curve={:?})",
                                        exec.tipe,
                                        p.video_id,
                                        exec.b_start_ms,
                                        exec.kurva
                                    );
                                    let _ = events.send(AudioEvent::Transitioned {
                                        from_generation: from_gen,
                                        to_generation: to_gen,
                                        video_id: p.video_id,
                                        mode: NextMode::Smart(exec),
                                        fade_ms,
                                    });
                                    wake();
                                }
                            }
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }

            // Fallback `AudioEvent::Ending` path: active when no prepared/gapless next track
            // is held on the audio thread (including legacy Automix or smart Automix fallback).
            let crossfade = Duration::from_millis(mix_ms(&status, length) as u64);
            let automix = status.automix.load(Ordering::Relaxed);
            if prepared.is_none()
                && queued_gapless.is_none()
                && status.allow_ending_handoff.load(Ordering::Relaxed)
                && !ending_sent
                && pausing.is_none()
                && !player.is_paused()
                && !crossfade.is_zero()
                && let Some(d) = length
                && d > crossfade * 2
                && pos + crossfade >= d
                && shared.as_ref().is_some_and(|s| s.error().is_none() && !s.is_atmos())
            {
                ending_sent = true;
                status.sample_outgoing(pos, true);
                log::info!(
                    "audio: ending fallback triggered for gen {current} ({:?} left, automix={automix})",
                    d.saturating_sub(pos)
                );
                let _ = events.send(AudioEvent::Ending { generation: current });
                wake();
            }
            if player.empty() {
                pausing = None;
                drop_prepared(&mut prepared);
                if let Some(q) = queued_gapless.take() {
                    q.cancel_if_unstarted();
                }
                // A failed download ends the decoder early: that's not the song ending.
                let event = match shared.as_ref().and_then(|s| s.error()) {
                    Some(reason) => AudioEvent::Interrupted { generation: current, at: offset + player.get_pos().saturating_sub(pos_base), reason },
                    None => AudioEvent::Finished { generation: current },
                };
                let _ = events.send(event);
                current = 0;
                shared = None;
                status.playing.store(false, Ordering::Relaxed);
                wake();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outgoing_clock_survives_incoming_position_reset() {
        let status = AudioStatus::default();
        status.sample_outgoing(Duration::from_secs(180), false);
        status.set_position(0);
        assert_eq!(status.outgoing_position(), Duration::from_secs(180));
        status.set_position(2500);
        assert_eq!(status.outgoing_position(), Duration::from_secs(180));
    }

    #[test]
    fn paused_outgoing_clock_does_not_extrapolate() {
        let status = AudioStatus::default();
        status.sample_outgoing(Duration::from_secs(42), false);
        status.outgoing_sampled_at.store(0, Ordering::Relaxed);
        assert!(!status.outgoing_playing());
        assert_eq!(status.outgoing_position(), Duration::from_secs(42));
    }

    #[test]
    fn crossfade_ramps_mirror_each_other_and_end_the_fading_song() {
        use std::num::NonZero;
        // 1 kHz mono of full-scale samples: 1 ms = 1 sample.
        let ones = || rodio::buffer::SamplesBuffer::new(NonZero::new(1).unwrap(), NonZero::new(1000).unwrap(), vec![1.0; 1000]);
        let status = Arc::new(AudioStatus::default());
        let out = Arc::new(AtomicU32::new(0));
        let mut incoming = Meter::new(ones(), status.clone(), 100, Arc::new(AtomicU32::new(0)), false, Default::default());
        let mut outgoing = Meter::new(ones(), status, 0, out.clone(), false, Default::default());
        assert_eq!(outgoing.next(), Some(1.0));
        out.store(100, Ordering::Relaxed);
        let (a, b): (Vec<f32>, Vec<f32>) = (0..100).map(|_| (incoming.next().unwrap(), outgoing.next().unwrap())).unzip();
        assert_eq!(a[0], 0.0);
        assert_eq!(b[0], 1.0);
        // Equal-power curve: sin² + cos² = 1 throughout the overlap, ~0.707 at midpoint.
        for (x, y) in a.iter().zip(&b) {
            assert!((x * x + y * y - 1.0).abs() < 1e-4);
        }
        assert!((b[50] - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-3);
        assert_eq!(incoming.next(), Some(1.0));
        assert_eq!(outgoing.next(), None);
    }

    #[test]
    fn automix_envelopes_hold_then_exchange_at_sixty_five_percent() {
        use std::num::NonZero;
        let ones = || rodio::buffer::SamplesBuffer::new(NonZero::new(1).unwrap(), NonZero::new(1000).unwrap(), vec![1.0; 1000]);
        let status = Arc::new(AudioStatus::default());
        let out = Arc::new(AtomicU32::new(0));
        let mut incoming = Meter::new(ones(), status.clone(), 100, Arc::new(AtomicU32::new(0)), true, Default::default());
        let mut outgoing = Meter::new(ones(), status, 0, out.clone(), false, Default::default());
        assert_eq!(outgoing.next(), Some(1.0));
        out.store(100 | AUTOMIX_FADE, Ordering::Relaxed);
        let (a, b): (Vec<f32>, Vec<f32>) = (0..100).map(|_| (incoming.next().unwrap(), outgoing.next().unwrap())).unzip();
        // The outgoing song keeps the floor through the first third of the overlap.
        assert_eq!(a[25], 0.0);
        assert_eq!(b[25], 1.0);
        // Then one mirrored swap, with no gap and no step at either end.
        for (x, y) in a.iter().zip(&b) {
            assert!((x + y - 1.0).abs() < 1e-4);
        }
        assert!((a[65] - 0.5).abs() < 1e-4);
        assert_eq!(incoming.next(), Some(1.0));
        assert_eq!(outgoing.next(), None);
    }

    #[test]
    fn transition_fx_are_dry_outside_the_blend_and_keep_channels_separate() {
        let mut fx = MixFx::new(48_000, 2).unwrap();
        for i in 0..48_000 {
            let input = (i as f32 * 0.03).sin() * 0.5;
            assert_eq!(fx.process(input, None), input);
            assert_eq!(fx.process(0.0, None), 0.0);
        }
        fx.begin(120.0);
        let mut difference = 0.0;
        for frame in 0..48_000 {
            let input = (frame as f32 * 0.03).sin() * 0.5;
            let ramp = Some(Ramp::MixOut { from: 1.0, at: frame * 2, len: 96_000 });
            let left = fx.process(input, ramp);
            let right = fx.process(0.0, ramp);
            assert!(left.is_finite() && left.abs() < 1.0);
            assert_eq!(right, 0.0);
            difference += (left - input).abs();
        }
        assert!(difference > 10.0);
        assert_eq!(fx.process(0.25, None), 0.25);
        assert_eq!(fx.process(-0.25, None), -0.25);
    }

    #[test]
    fn automix_repeat_and_flanger_are_audible() {
        let mut fx = MixFx::new(48_000, 1).unwrap();
        fx.begin(120.0);
        // Two thirds through the blend: the wet path is up.
        let ramp = Some(Ramp::MixOut { from: 1.0, at: 60_000, len: 100_000 });
        let out: Vec<f32> = (0..30_000).map(|i| fx.process(if i == 0 { 1.0 } else { 0.0 }, ramp)).collect();
        // The flanger's short comb copy sits a few dozen frames behind the impulse.
        let comb: f32 = out[20..200].iter().map(|x| x.abs()).sum();
        assert!(comb > 0.01, "no flanged comb after the impulse: {comb}");
        // The beat repeat brings the impulse back a half beat later (12,000 frames).
        let echo: f32 = out[11_950..12_060].iter().map(|x| x.abs()).sum();
        assert!(echo > 0.01, "no half-beat repeat: {echo}");
    }

    #[test]
    fn enabled_effects_finish_without_changing_the_incoming_position() {
        use std::num::NonZero;
        let rate = 48_000;
        let source = |step: f32| rodio::buffer::SamplesBuffer::new(
            NonZero::new(1).unwrap(),
            NonZero::new(rate).unwrap(),
            (0..rate * 2).map(|i| (i as f32 * step).sin() * 0.3).collect::<Vec<_>>(),
        );
        let status = Arc::new(AudioStatus::default());
        status.automix.store(true, Ordering::Relaxed);
        let out = Arc::new(AtomicU32::new(0));
        let mut incoming = Meter::new(source(0.04), status.clone(), 1000, Default::default(), true, Default::default());
        let mut outgoing = Meter::new(source(0.03), status, 0, out.clone(), false, Arc::new(OnceLock::from(Some(120.0))));
        assert!(incoming.fx.is_some() && outgoing.fx.is_some());
        assert_eq!(outgoing.by_ref().take(12_000).count(), 12_000);
        out.store(1000 | AUTOMIX_FADE, Ordering::Relaxed);
        for _ in 0..rate {
            let mixed = incoming.next().unwrap() + outgoing.next().unwrap();
            assert!(mixed.is_finite() && mixed.abs() < 1.0);
        }
        assert_eq!(outgoing.next(), None);
        assert_eq!(incoming.next(), Some((rate as f32 * 0.04).sin() * 0.3));
        assert!(incoming.ramp.is_none());
    }

    #[test]
    fn a_quick_fade_retains_the_effect_instead_of_jumping_to_dry() {
        let mut fx = MixFx::new(48_000, 1).unwrap();
        fx.begin(120.0);
        let mut before = 0.0;
        for at in 0..36_000 {
            before = fx.process(0.4, Some(Ramp::MixOut { from: 1.0, at, len: 48_000 }));
        }
        let after = fx.process(0.4, Some(Ramp::Out { from: 0.3, at: 0, len: 1920 }));
        assert!((after - before).abs() < 0.01);
        assert!((after - 0.4).abs() > 0.05);
    }

    #[test]
    fn transition_buffers_are_bounded_and_do_not_grow() {
        for rate in [8_000, 44_100, 48_000, 96_000, 192_000] {
            let mut fx = MixFx::new(rate, 2).unwrap();
            let bytes = fx.ring.capacity() * std::mem::size_of::<f32>();
            assert!(bytes <= FX_MAX_FRAMES * 2 * 4);
            let address = fx.ring.as_ptr();
            fx.begin(70.0);
            assert!(fx.beat <= (fx.ring.len() / fx.channels - 1) as f32);
            for at in 0..rate * 2 {
                fx.process(0.1, Some(Ramp::MixOut { from: 1.0, at, len: rate * 2 }));
            }
            assert_eq!(fx.ring.as_ptr(), address);
            assert_eq!(fx.ring.capacity() * 4, bytes);
        }
        assert!(MixFx::new(48_000, 9).is_none());
    }

    #[test]
    fn unknown_tempo_uses_a_finite_tail_and_seek_clears_history() {
        let mut fx = MixFx::new(48_000, 1).unwrap();
        fx.begin(0.0);
        assert!(!fx.rhythmic);
        let mut tail = 0.0;
        for at in 0..48_000 {
            let input = if at == 24_000 { 0.5 } else { 0.0 };
            let sample = fx.process(input, Some(Ramp::MixOut { from: 1.0, at, len: 48_000 }));
            assert!(sample.is_finite() && sample.abs() <= 0.5);
            if at > 24_001 {
                tail += sample.abs();
            }
        }
        assert!(tail > 0.001);
        fx.reset();
        assert!(fx.ring.iter().all(|v| *v == 0.0));
        assert_eq!(fx.process(0.0, None), 0.0);
    }

    #[test]
    fn tempo_analysis_finishes_once_even_for_silence() {
        for silence in [false, true] {
            let mut tempo = Tempo::new(20.0);
            let mut result = None;
            for i in 0..300 {
                result = tempo.push(if !silence && i % 25 == 0 { 1.0 } else { 0.0 });
            }
            assert!(tempo.done);
            if silence {
                assert!(result.is_none());
            } else {
                assert!((result.unwrap() - 120.0).abs() < 1.0);
            }
            let history = tempo.hist;
            for _ in 0..1000 {
                assert!(tempo.push(0.8).is_none());
            }
            assert_eq!(tempo.hist, history);
            assert_eq!(tempo.count, 300);
        }
    }

    #[test]
    fn replacing_a_decoder_reuses_its_completed_analysis() {
        use std::num::NonZero;
        for result in [Some(120.0), None] {
            let analysis = Arc::new(OnceLock::from(result));
            let source = rodio::buffer::SamplesBuffer::new(NonZero::new(2).unwrap(), NonZero::new(48_000).unwrap(), vec![0.0; 4096]);
            let status = Arc::new(AudioStatus::default());
            status.automix.store(true, Ordering::Relaxed);
            let mut meter = Meter::new(source, status, 0, Default::default(), false, analysis.clone());
            assert!(meter.tempo.done);
            assert_eq!(meter.by_ref().count(), 4096);
            assert_eq!(meter.tempo.count, 0);
            assert_eq!(analysis.get(), Some(&result));
        }
    }

    #[test]
    fn mix_status_is_bound_to_the_started_generation() {
        let status = AudioStatus::default();
        status.mix_duration_ms.store(12_345, Ordering::Relaxed);
        status.mix_active.store(true, Ordering::Relaxed);
        status.mix_generation.store(7, Ordering::Release);
        assert_eq!(status.mix_duration(6), None);
        assert_eq!(status.mix_duration(7), Some(12.345));
        assert!(status.mixing());
        status.mix_active.store(false, Ordering::Relaxed);
        assert!(!status.mixing());
    }

    #[test]
    fn normalization_only_turns_loud_tracks_down() {
        let status = AudioStatus::default();
        let loud = Shared::new(1, 0, Some(7.29), crate::stream::Format::Aac, None, false);
        let quiet = Shared::new(1, 0, Some(-4.0), crate::stream::Format::Aac, None, false);
        let unknown = Shared::new(1, 0, None, crate::stream::Format::Aac, None, false);
        status.normalize.store(true, Ordering::Relaxed);
        assert!((norm_gain(&status, Some(&loud)) - 0.432).abs() < 0.001);
        assert_eq!(norm_gain(&status, Some(&quiet)), 1.0);
        assert_eq!(norm_gain(&status, Some(&unknown)), 1.0);
        assert_eq!(norm_gain(&status, None), 1.0);
        status.normalize.store(false, Ordering::Relaxed);
        assert_eq!(norm_gain(&status, Some(&loud)), 1.0);
    }

    #[test]
    fn log_volume_keeps_loudness_when_switched() {
        let (tx, _rx) = crossbeam_channel::unbounded();
        let audio = AudioHandle { tx, status: Arc::new(AudioStatus::default()) };
        audio.set_volume(0.125);
        audio.set_log_volume(true);
        assert!((audio.volume() - 0.5).abs() < 1e-6);
        assert!((slider_gain(&audio.status, audio.volume()) - 0.125).abs() < 1e-6);
        audio.set_log_volume(true);
        assert!((audio.volume() - 0.5).abs() < 1e-6);
        audio.set_log_volume(false);
        assert!((audio.volume() - 0.125).abs() < 1e-6);
    }

    #[test]
    fn bit_perfect_bypasses_norm_and_crossfade() {
        let status = AudioStatus::default();
        let lossy = Shared::new(1, 0, Some(7.29), crate::stream::Format::Aac, None, false);
        let lossless = Shared::new(
            1,
            0,
            Some(7.29),
            crate::stream::Format::File { hint: "flac", mime: None },
            None,
            false,
        );
        status.normalize.store(true, Ordering::Relaxed);
        status.crossfade_ms.store(5_000, Ordering::Relaxed);
        status.bit_perfect.store(true, Ordering::Relaxed);
        assert_eq!(norm_gain(&status, Some(&lossless)), 1.0);
        assert!((norm_gain(&status, Some(&lossy)) - 0.432).abs() < 0.001);
        assert_eq!(mix_ms(&status, Some(Duration::from_secs(180))), 0);
    }

    #[test]
    fn position_smooth_stops_extrapolating_when_paused_and_duration_tracks_nonzero() {
        let status = AudioStatus::default();
        assert_eq!(status.duration(), None);
        status.duration_ms.store(120_000, Ordering::Relaxed);
        assert_eq!(status.duration(), Some(Duration::from_secs(120)));

        status.position_ms.store(15_000, Ordering::Relaxed);
        status.sampled_at.store(0, Ordering::Relaxed);
        status.playing.store(false, Ordering::Relaxed);
        assert_eq!(status.position_smooth(), Duration::from_secs(15));

        status.playing.store(true, Ordering::Relaxed);
        assert_eq!(status.position_smooth(), Duration::from_millis(15_250));

        status.wanted_gen.store(7, Ordering::Relaxed);
        assert_eq!(status.wanted_gen.load(Ordering::Relaxed), 7);
    }

    #[test]
    fn pause_fade_gain_ramps_smoothly_to_silence() {
        assert_eq!(pause_fade_gain(Duration::ZERO), 1.0);
        let mid = pause_fade_gain(PAUSE_FADE / 2);
        assert!((mid - 0.5).abs() < 1e-4);
        let mut prev = 1.0;
        for ms in (25..=PAUSE_FADE_MS).step_by(25) {
            let g = pause_fade_gain(Duration::from_millis(ms as u64));
            assert!(g <= prev && g >= 0.0);
            prev = g;
        }
        assert_eq!(pause_fade_gain(PAUSE_FADE), 0.0);
        assert_eq!(pause_fade_gain(PAUSE_FADE + Duration::from_millis(50)), 0.0);
    }

    #[test]
    fn stop_fade_ramps_source_to_silence_and_ends() {
        use std::num::NonZero;
        let ones = rodio::buffer::SamplesBuffer::new(NonZero::new(1).unwrap(), NonZero::new(1000).unwrap(), vec![1.0; 1000]);
        let out = Arc::new(AtomicU32::new(0));
        let mut meter = Meter::new(ones, Arc::new(AudioStatus::default()), 0, out.clone(), false, Default::default());
        assert_eq!(meter.next(), Some(1.0));
        out.store(PAUSE_FADE_MS, Ordering::Relaxed);
        let samples: Vec<f32> = (0..PAUSE_FADE_MS).map(|_| meter.next().unwrap()).collect();
        assert_eq!(samples[0], 1.0);
        assert!((samples[(PAUSE_FADE_MS / 2) as usize] - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-2);
        assert!(samples.last().unwrap() < &0.02);
        assert_eq!(meter.next(), None);
    }

    #[test]
    fn leading_silence_is_skipped_preserving_channels_and_attack() {
        use std::num::NonZero;
        // 1 kHz stereo: 500 silent frames (0.5 s), then (0.5, -0.5) attack.
        let mut data = vec![0.0f32; 500 * 2];
        data.extend_from_slice(&[0.5, -0.5, 0.25, -0.25]);
        let src = rodio::buffer::SamplesBuffer::new(NonZero::new(2).unwrap(), NonZero::new(1000).unwrap(), data);
        let mut meter = Meter::with_options(
            src,
            Arc::new(AudioStatus::default()),
            0,
            Arc::new(AtomicU32::new(0)),
            false,
            Default::default(),
            Arc::new(TrackTelemetry::default()),
            true,
        );
        assert_eq!(meter.next(), Some(0.5));
        assert_eq!(meter.next(), Some(-0.5));
        assert_eq!(meter.next(), Some(0.25));
        assert_eq!(meter.next(), Some(-0.25));
    }

    #[test]
    fn crossfade_trigger_advances_on_silence_and_protects_loud_outro() {
        let tel = TrackTelemetry::default();
        let dur = Duration::from_secs(180);
        let base = Duration::from_secs(10);

        // Loud outro at T-8s: capped to 5s so it does NOT trigger at T-8s.
        tel.body_rms.store(0.2f32.to_bits(), Ordering::Relaxed);
        tel.recent_rms.store(0.18f32.to_bits(), Ordering::Relaxed);
        assert_eq!(compute_crossfade_trigger(Duration::from_secs(172), dur, base, &tel), None);
        // At T-5s, triggers with 5s fade.
        assert_eq!(compute_crossfade_trigger(Duration::from_secs(175), dur, base, &tel), Some(Duration::from_secs(5)));

        // Decaying outro at T-9s: allowed up to full 10s slider.
        tel.recent_rms.store(0.04f32.to_bits(), Ordering::Relaxed);
        assert_eq!(compute_crossfade_trigger(Duration::from_secs(171), dur, base, &tel), Some(Duration::from_secs(9)));

        // Sustained trailing silence at T-18s: advances early!
        tel.silent_ms.store(1200, Ordering::Relaxed);
        assert!(compute_crossfade_trigger(Duration::from_secs(162), dur, base, &tel).is_some());

        // Sustained quiet outro (vocals ended) at T-15s: advances early!
        tel.silent_ms.store(0, Ordering::Relaxed);
        tel.quiet_ms.store(1600, Ordering::Relaxed);
        assert!(compute_crossfade_trigger(Duration::from_secs(165), dur, base, &tel).is_some());
    }

    #[test]
    fn gapless_slot_can_be_cancelled_before_start() {
        use std::num::NonZero;
        let src = rodio::buffer::SamplesBuffer::new(NonZero::new(1).unwrap(), NonZero::new(1000).unwrap(), vec![0.5; 10]);
        let (mut gapless, slot) = GaplessSource::new(src);
        assert!(slot.lock().unwrap().cancel());
        assert_eq!(gapless.next(), None);
    }

    #[test]
    fn bit_perfect_and_atmos_are_excluded_from_mixing() {
        let status = AudioStatus::default();
        status.crossfade_ms.store(5_000, Ordering::Relaxed);
        status.smart_transition.store(true, Ordering::Relaxed);
        let stereo = Shared::new(1, 0, None, crate::stream::Format::Opus, None, false);
        let atmos = Shared::new(1, 0, None, crate::stream::Format::Pcm { rate: 48_000, channels: 6 }, None, false);
        let smart = NextMode::Smart(crate::transition::SmartExec {
            tipe: crate::transition::TransitionType::Overlap,
            a_trigger_ms: 170_000,
            a_cut_ms: 175_000,
            b_start_ms: 0,
            fade_ms: 5_000,
            kurva: crate::transition::TransitionCurve::EqualPower,
            gain_b: 1.0,
            low_end_clash: false,
        });

        assert_eq!(effective_transition_mode(&status, Some(&stereo), &stereo, NextMode::Crossfade), NextMode::Crossfade);
        assert_eq!(effective_transition_mode(&status, Some(&stereo), &stereo, smart), smart);
        assert_eq!(effective_transition_mode(&status, Some(&stereo), &atmos, NextMode::Crossfade), NextMode::Plain);
        assert_eq!(effective_transition_mode(&status, Some(&stereo), &atmos, smart), NextMode::Plain);
        assert_eq!(effective_transition_mode(&status, Some(&atmos), &stereo, NextMode::Gapless), NextMode::Plain);

        status.bit_perfect.store(true, Ordering::Relaxed);
        assert_eq!(effective_transition_mode(&status, Some(&stereo), &stereo, NextMode::Crossfade), NextMode::Plain);
        assert_eq!(effective_transition_mode(&status, Some(&stereo), &stereo, smart), NextMode::Plain);
        assert_eq!(effective_transition_mode(&status, Some(&stereo), &stereo, NextMode::Gapless), NextMode::Plain);
    }
}
