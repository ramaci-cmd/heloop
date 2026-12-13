//! Redesigned Settings page: Nuvia neobrutalist controls, 7 categories, static search,
//! and responsive desktop layout (> 900 two-column Queue/Sound, 600-900 single-column).

use std::ops::RangeInclusive;
use std::sync::atomic::Ordering;

use egui::{Align2, Color32, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2, pos2, vec2};

use crate::theme::{self, icon, nuvia};

use super::pages::{option_row, thousands};
use super::widgets::{self, icon_at, named};
use super::{Action, App, Dialog, Page, PerfMode};

// ------------------------------------------------------------------ layout constants

const PAGE_PAD: f32 = 24.0;
const SIDEBAR_W: f32 = 232.0;
const SIDEBAR_NARROW_W: f32 = 184.0;
const SIDEBAR_GAP: f32 = 24.0;
const SIDEBAR_ITEM_H: f32 = 56.0;
const CARD_GAP: f32 = 20.0;
const CARD_PAD: f32 = 20.0;
const SEARCH_H: f32 = 52.0;
const BUTTON_MIN_H: f32 = 44.0;
const ROW_MIN_H: f32 = 68.0;

const BIT_PERFECT_REASON: &str = "Turned off by Bit-Perfect";
const SYSTEM_DEFAULT: &str = "System default";
const HIGHLIGHT_SECS: f64 = 1.5;

// ------------------------------------------------------------------ state

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Category {
    #[default]
    Playback,
    Audio,
    Appearance,
    Lyrics,
    Accounts,
    App,
    About,
}

impl Category {
    pub const ALL: [Self; 7] = [
        Self::Playback,
        Self::Audio,
        Self::Appearance,
        Self::Lyrics,
        Self::Accounts,
        Self::App,
        Self::About,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Playback => "Playback",
            Self::Audio => "Audio",
            Self::Appearance => "Appearance",
            Self::Lyrics => "Lyrics",
            Self::Accounts => "Accounts",
            Self::App => "App",
            Self::About => "About",
        }
    }

    pub fn glyph(self) -> char {
        match self {
            Self::Playback => icon::PLAY,
            Self::Audio => icon::HEADPHONES,
            Self::Appearance => icon::SPARKLES,
            Self::Lyrics => icon::MUSIC,
            Self::Accounts => icon::USERS,
            Self::App => icon::SETTINGS,
            Self::About => icon::DISC_3,
        }
    }
}

#[derive(Default)]
pub struct State {
    pub category: Category,
    pub search: String,
    pub search_focus_req: bool,
    pub search_sel: Option<usize>,
    pub adv_playback: bool,
    pub adv_appearance: bool,
    pub adv_lyrics: bool,
    pub adv_accounts: bool,
    /// Target option id to scroll to on the next render after picking a search result.
    pub jump_id: Option<&'static str>,
    pub highlight_id: Option<&'static str>,
    pub highlight_until: f64,
    /// Pending confirmation before clearing the audio cache.
    pub confirm_clear_cache: bool,
    /// Loaded once when Audio opens or dropdown is clicked (no per-frame cpal scan).
    pub devices_loaded: bool,
    /// Cached system proxy readout (avoids per-frame Windows Registry read).
    pub sys_proxy_cached: Option<(f64, Option<String>)>,
}

// ------------------------------------------------------------------ static search index

#[derive(Clone, Copy)]
struct SearchEntry {
    id: &'static str,
    category: Category,
    advanced: bool,
    name: &'static str,
    desc: &'static str,
    aliases: &'static [&'static str],
}

static SEARCH_INDEX: &[SearchEntry] = &[
    // Playback
    SearchEntry {
        id: "pb_transition",
        category: Category::Playback,
        advanced: false,
        name: "Song transition",
        desc: "Off, Crossfade, Automix, and Smart vocal-aware blending",
        aliases: &[
            "fade",
            "crossfade",
            "automix",
            "dj",
            "jeda",
            "nyambung",
            "transisi",
            "transisi pintar",
            "pintar",
            "smart",
            "vokal",
            "vocal",
            "dmax",
            "gapless",
            "blend",
            "intensity",
            "intensitas",
            "feedback",
        ],
    },
    SearchEntry {
        id: "pb_autoplay",
        category: Category::Playback,
        advanced: false,
        name: "Autoplay",
        desc: "Keep playing similar songs when the queue ends",
        aliases: &["queue", "radio", "otomatis", "antrean"],
    },
    SearchEntry {
        id: "pb_play_songs",
        category: Category::Playback,
        advanced: false,
        name: "Play songs, not music videos",
        desc: "Play album recording instead of official music video",
        aliases: &["video", "mv", "album", "lagu"],
    },
    SearchEntry {
        id: "pb_normalize",
        category: Category::Playback,
        advanced: false,
        name: "Volume normalization",
        desc: "Balance loudness across tracks automatically",
        aliases: &["loudness", "volume", "suara", "normalisasi", "gain"],
    },
    SearchEntry {
        id: "pb_sponsorblock",
        category: Category::Playback,
        advanced: false,
        name: "Skip non-music parts",
        desc: "Skip talking, skits, and sponsor breaks via SponsorBlock",
        aliases: &["sponsorblock", "skip", "intro", "outro", "iklan"],
    },
    SearchEntry {
        id: "pb_log_volume",
        category: Category::Playback,
        advanced: true,
        name: "Logarithmic volume",
        desc: "Perceptual loudness curve for the volume slider",
        aliases: &["volume", "slider", "suara", "log"],
    },
    SearchEntry {
        id: "pb_transition_bench",
        category: Category::Playback,
        advanced: true,
        name: "Smart transition benchmark",
        desc: "Test transition plans on 20 random locally cached pairs without playing audio",
        aliases: &["benchmark", "test", "debug", "transisi", "pasangan", "cache"],
    },
    // Audio
    SearchEntry {
        id: "au_bit_perfect",
        category: Category::Audio,
        advanced: false,
        name: "Bit-Perfect audio",
        desc: "Native sample rate, 32-bit float, bypasses normalization and transitions",
        aliases: &["bitperfect", "wasapi", "exclusive", "lossless", "hires", "audiophile", "dac"],
    },
    SearchEntry {
        id: "au_output_device",
        category: Category::Audio,
        advanced: false,
        name: "Output device",
        desc: "Choose speaker, headphones, or DAC output",
        aliases: &["suara", "speaker", "headphone", "dac", "perangkat", "output", "device", "audio"],
    },
    SearchEntry {
        id: "au_hires_sources",
        category: Category::Audio,
        advanced: false,
        name: "Hi-Res sources",
        desc: "Addon server URLs for lossless hi-res streams",
        aliases: &["hires", "flac", "lossless", "addon", "server", "url", "sumber"],
    },
    SearchEntry {
        id: "au_prefer_atmos",
        category: Category::Audio,
        advanced: false,
        name: "Prefer Dolby Atmos",
        desc: "Request Dolby Atmos streams from hi-res sources",
        aliases: &["atmos", "dolby", "spatial", "surround"],
    },
    SearchEntry {
        id: "au_engine_protection",
        category: Category::Audio,
        advanced: false,
        name: "Audio Engine Protection",
        desc: "Dedicated high-priority audio thread status",
        aliases: &["engine", "thread", "protection", "lossless"],
    },
    // Appearance
    SearchEntry {
        id: "ap_mode",
        category: Category::Appearance,
        advanced: false,
        name: "Theme mode",
        desc: "System, Light, or Dark appearance",
        aliases: &["tema", "theme", "gelap", "terang", "dark", "light", "system", "mode"],
    },
    SearchEntry {
        id: "ap_font",
        category: Category::Appearance,
        advanced: false,
        name: "Font",
        desc: "Interface and lyrics typeface",
        aliases: &["huruf", "typeface", "typography", "text", "inter"],
    },
    SearchEntry {
        id: "ap_anim_bg",
        category: Category::Appearance,
        advanced: false,
        name: "Animated background",
        desc: "Fluid warped album art backdrop shader",
        aliases: &["shader", "fluid", "background", "latar", "animasi", "backdrop"],
    },
    SearchEntry {
        id: "ap_reactive_bg",
        category: Category::Appearance,
        advanced: false,
        name: "Pulse with the music",
        desc: "Backdrop reacts to the audio beat",
        aliases: &["pulse", "beat", "reactive", "latar", "animasi"],
    },
    SearchEntry {
        id: "ap_reduce_motion",
        category: Category::Appearance,
        advanced: false,
        name: "Reduce motion",
        desc: "Minimize transitions, slide effects, and highlights",
        aliases: &["motion", "animasi", "gerak", "accessibility", "aksesibilitas"],
    },
    SearchEntry {
        id: "ap_sidebar",
        category: Category::Appearance,
        advanced: false,
        name: "Collapse sidebar",
        desc: "Show only icons in the navigation sidebar",
        aliases: &["sidebar", "rail", "navigasi", "ciutkan"],
    },
    SearchEntry {
        id: "ap_hidden_playlists",
        category: Category::Appearance,
        advanced: false,
        name: "Hidden playlists",
        desc: "Restore playlists hidden from the sidebar",
        aliases: &["playlist", "hidden", "sembunyi", "sidebar"],
    },
    SearchEntry {
        id: "ap_renderer",
        category: Category::Appearance,
        advanced: true,
        name: "Graphics renderer (wgpu / OpenGL)",
        desc: "Switch between Vulkan/Metal (wgpu) and OpenGL",
        aliases: &["wgpu", "vulkan", "metal", "opengl", "gpu", "renderer", "grafis"],
    },
    SearchEntry {
        id: "ap_signature",
        category: Category::Appearance,
        advanced: true,
        name: "Signature service URL",
        desc: "Custom endpoint for handwritten artist signatures",
        aliases: &["signature", "artist", "tanda tangan", "url"],
    },
    // Lyrics
    SearchEntry {
        id: "ly_translation",
        category: Category::Lyrics,
        advanced: false,
        name: "Translation",
        desc: "Show translated lyrics lines",
        aliases: &["lirik", "lyrics", "terjemahan", "translate"],
    },
    SearchEntry {
        id: "ly_translate_into",
        category: Category::Lyrics,
        advanced: false,
        name: "Translate into",
        desc: "Target language for lyrics translation",
        aliases: &["lirik", "bahasa", "language", "terjemahan", "translate"],
    },
    SearchEntry {
        id: "ly_romanization",
        category: Category::Lyrics,
        advanced: false,
        name: "Romanization",
        desc: "Show Japanese, Korean, Chinese, and Cyrillic scripts in Latin letters",
        aliases: &["lirik", "romanji", "romaji", "pinyin", "latin"],
    },
    SearchEntry {
        id: "ly_text_size",
        category: Category::Lyrics,
        advanced: false,
        name: "Text size",
        desc: "Scale lyrics font size",
        aliases: &["lirik", "ukuran", "font", "size", "scale"],
    },
    SearchEntry {
        id: "ly_offset",
        category: Category::Lyrics,
        advanced: true,
        name: "Timing offset",
        desc: "Shift all lyrics timing earlier or later",
        aliases: &["lirik", "timing", "sync", "offset", "delay"],
    },
    SearchEntry {
        id: "ly_word_trim",
        category: Category::Lyrics,
        advanced: true,
        name: "Word-synced trim",
        desc: "Extra timing shift for syllable and word-synced lyrics",
        aliases: &["lirik", "word", "syllable", "karaoke", "trim"],
    },
    SearchEntry {
        id: "ly_line_trim",
        category: Category::Lyrics,
        advanced: true,
        name: "Line-synced trim",
        desc: "Extra timing shift for line-synced lyrics",
        aliases: &["lirik", "line", "trim", "sync"],
    },
    SearchEntry {
        id: "ly_sources",
        category: Category::Lyrics,
        advanced: true,
        name: "Lyrics sources",
        desc: "Enable, disable, and reorder lyrics providers",
        aliases: &["lirik", "provider", "lrclib", "musixmatch", "sumber"],
    },
    // Accounts
    SearchEntry {
        id: "ac_spotify",
        category: Category::Accounts,
        advanced: false,
        name: "Spotify",
        desc: "Sign in or out of your Spotify account",
        aliases: &["akun", "account", "login", "spotify", "oauth"],
    },
    SearchEntry {
        id: "ac_ytm",
        category: Category::Accounts,
        advanced: false,
        name: "YouTube Music",
        desc: "Sign in or out with Google for YouTube Music",
        aliases: &["akun", "account", "youtube", "ytm", "google", "login"],
    },
    SearchEntry {
        id: "ac_transfer",
        category: Category::Accounts,
        advanced: false,
        name: "Transfer from Spotify",
        desc: "Copy Spotify Liked Songs and playlists to YouTube Music",
        aliases: &["transfer", "import", "migrasi", "playlist", "spotify"],
    },
    SearchEntry {
        id: "ac_discord",
        category: Category::Accounts,
        advanced: false,
        name: "Discord",
        desc: "Show what you play on your Discord profile",
        aliases: &["discord", "rpc", "presence", "status", "social"],
    },
    SearchEntry {
        id: "ac_discord_account",
        category: Category::Accounts,
        advanced: false,
        name: "Discord account",
        desc: "Connect, paste token, reconnect, or disconnect Discord",
        aliases: &["discord", "token", "connect", "akun"],
    },
    SearchEntry {
        id: "ac_lastfm",
        category: Category::Accounts,
        advanced: false,
        name: "Last.fm",
        desc: "Scrobble played tracks to Last.fm",
        aliases: &["lastfm", "scrobble", "social"],
    },
    SearchEntry {
        id: "ac_spotify_client_id",
        category: Category::Accounts,
        advanced: true,
        name: "Spotify Client ID",
        desc: "Optional custom Spotify OAuth client ID",
        aliases: &["spotify", "client", "oauth", "id"],
    },
    SearchEntry {
        id: "ac_proxy",
        category: Category::Accounts,
        advanced: true,
        name: "Proxy & Test connection",
        desc: "System, Off, or Custom HTTP/SOCKS proxy",
        aliases: &["proxy", "network", "jaringan", "socks", "vpn", "test", "connection"],
    },
    // App
    SearchEntry {
        id: "app_perf",
        category: Category::App,
        advanced: false,
        name: "Smart Performance Profile",
        desc: "Adaptive, Low, Medium, or High frame pacing profile",
        aliases: &["fps", "performance", "performa", "battery", "baterai", "hemat"],
    },
    SearchEntry {
        id: "app_bg_saver",
        category: Category::App,
        advanced: false,
        name: "Background Power Saver",
        desc: "Throttle visuals when minimized or unfocused",
        aliases: &["battery", "baterai", "power", "hemat", "background"],
    },
    SearchEntry {
        id: "app_tray",
        category: Category::App,
        advanced: false,
        name: "Close to tray",
        desc: "Hide window to system tray instead of quitting",
        aliases: &["tray", "window", "jendela", "tutup", "minimize"],
    },
    SearchEntry {
        id: "app_download_folder",
        category: Category::App,
        advanced: false,
        name: "Download folder",
        desc: "Where offline downloaded songs are saved",
        aliases: &["download", "unduh", "folder", "storage", "penyimpanan", "offline"],
    },
    SearchEntry {
        id: "app_audio_cache",
        category: Category::App,
        advanced: false,
        name: "Audio cache",
        desc: "Disk cache size limit and clear cache",
        aliases: &["cache", "storage", "penyimpanan", "disk", "clear", "hapus"],
    },
    // About
    SearchEntry {
        id: "ab_updates",
        category: Category::About,
        advanced: false,
        name: "Version & Updates",
        desc: "Current version, build number, and update checker",
        aliases: &["version", "versi", "update", "pembaruan", "github", "about", "tentang"],
    },
    SearchEntry {
        id: "ab_shortcuts",
        category: Category::About,
        advanced: false,
        name: "Keyboard shortcuts",
        desc: "Desktop keyboard shortcut reference",
        aliases: &["shortcut", "keyboard", "hotkey", "pintasan", "tombol"],
    },
];

fn search_matches(query: &str) -> Vec<&'static SearchEntry> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let tokens: Vec<&str> = q.split_whitespace().collect();
    SEARCH_INDEX
        .iter()
        .filter(|e| {
            tokens.iter().all(|tok| {
                e.name.to_lowercase().contains(tok)
                    || e.desc.to_lowercase().contains(tok)
                    || e.category.label().to_lowercase().contains(tok)
                    || e.aliases.iter().any(|a| a.contains(tok))
            })
        })
        .collect()
}

// ------------------------------------------------------------------ transition mode mapping

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TransitionMode {
    Off,
    Crossfade,
    Automix,
}

fn current_transition_mode(automix: bool, crossfade: bool, crossfade_secs: u32) -> TransitionMode {
    if automix {
        TransitionMode::Automix
    } else if crossfade && crossfade_secs > 0 {
        TransitionMode::Crossfade
    } else {
        TransitionMode::Off
    }
}

fn apply_transition_mode(app: &mut App, mode: TransitionMode) {
    match mode {
        TransitionMode::Off => {
            app.automix = false;
            app.crossfade = false;
        }
        TransitionMode::Crossfade => {
            app.automix = false;
            app.crossfade = true;
            if app.crossfade_secs == 0 {
                app.crossfade_secs = 5;
            }
        }
        TransitionMode::Automix => {
            app.automix = true;
        }
    }
    app.set_crossfade();
}

// ------------------------------------------------------------------ page entry point

pub fn page(app: &mut App, ui: &mut Ui, now: f64) {
    let avail = ui.available_rect_before_wrap();
    let total_w = avail.width();
    let wide = total_w > 900.0;
    let sidebar_w = if wide { SIDEBAR_W } else { SIDEBAR_NARROW_W };

    // Highlight decay (respects Reduce motion: no animated fade or extra repaints when reduced).
    if let Some(until) = app.settings.highlight_id.map(|_| app.settings.highlight_until) {
        if now >= until || theme::reduced_motion() {
            if now >= until {
                app.settings.highlight_id = None;
            }
        } else {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
        }
    }

    egui::Frame::new()
        .inner_margin(egui::Margin {
            left: PAGE_PAD as i8,
            right: PAGE_PAD as i8,
            top: 8,
            bottom: 0,
        })
        .show(ui, |ui| {
            let content_w = ui.available_width();
            let header_narrow = content_w < 720.0;

            // Header: page title (32 bold) + search box (height 52, radius 22)
            if header_narrow {
                ui.label(RichText::new("Settings").font(theme::bold(32.0)).color(theme::text()));
                ui.add_space(12.0);
                search_box(app, ui, content_w, now);
            } else {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Settings").font(theme::bold(32.0)).color(theme::text()));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let sw = (content_w - 220.0).clamp(260.0, 420.0);
                        search_box(app, ui, sw, now);
                    });
                });
            }

            // Search results dropdown inline below header when query is non-empty
            super::motion::fade_block(ui, "settings-search-results", !app.settings.search.trim().is_empty(), |ui| {
                ui.add_space(12.0);
                search_results_panel(app, ui, now);
            });

            ui.add_space(20.0);

            let body_h = ui.available_height().max(240.0);
            let pane_w = (ui.available_width() - sidebar_w - SIDEBAR_GAP).max(260.0);

            ui.horizontal_top(|ui| {
                // Left category sidebar (sticky while right content scrolls)
                ui.allocate_ui_with_layout(vec2(sidebar_w, body_h), egui::Layout::top_down(egui::Align::Min), |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("settings-sidebar")
                        .auto_shrink([false, false])
                        .animated(!theme::reduced_motion())
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
                        .show(ui, |ui| {
                            category_sidebar(app, ui, sidebar_w);
                            ui.add_space(app.bar_height() + 30.0);
                        });
                });

                ui.add_space(SIDEBAR_GAP);

                // Right category content
                ui.allocate_ui_with_layout(vec2(pane_w, body_h), egui::Layout::top_down(egui::Align::Min), |ui| {
                    let cat = app.settings.category;
                    let cat_t = super::motion::popup_in(ui, ("settings-cat", cat));
                    egui::ScrollArea::vertical()
                        .id_salt(("settings-pane", cat))
                        .auto_shrink([false, false])
                        .animated(!theme::reduced_motion())
                        .show(ui, |ui| {
                            ui.multiply_opacity(0.2 + 0.8 * cat_t);
                            ui.set_max_width(pane_w.min(920.0));
                            match cat {
                                Category::Playback => cat_playback(app, ui, now, wide),
                                Category::Audio => cat_audio(app, ui, now),
                                Category::Appearance => cat_appearance(app, ui, now),
                                Category::Lyrics => cat_lyrics(app, ui, now),
                                Category::Accounts => cat_accounts(app, ui, now),
                                Category::App => cat_app(app, ui, now),
                                Category::About => cat_about(app, ui, now),
                            }
                            ui.add_space(app.bar_height() + 36.0);
                        });
                });
            });
        });
}

// ------------------------------------------------------------------ search UI

fn search_box(app: &mut App, ui: &mut Ui, width: f32, now: f64) {
    let matches = search_matches(&app.settings.search);
    let n = matches.len();

    // Handle arrow keys & Enter before TextEdit consumes them.
    let mut activate_idx: Option<usize> = None;
    if !app.settings.search.trim().is_empty() {
        ui.input_mut(|i| {
            if n > 0 && i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) {
                app.settings.search_sel = Some(match app.settings.search_sel {
                    None => 0,
                    Some(k) => (k + 1) % n,
                });
            }
            if n > 0 && i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
                app.settings.search_sel = Some(match app.settings.search_sel {
                    None => n - 1,
                    Some(0) => n - 1,
                    Some(k) => k - 1,
                });
            }
            if n > 0 && i.consume_key(egui::Modifiers::NONE, egui::Key::Enter) {
                activate_idx = Some(app.settings.search_sel.unwrap_or(0).min(n - 1));
            }
        });
    }

    let (rect, field_resp) = ui.allocate_exact_size(vec2(width, SEARCH_H), Sense::click());
    let field_resp = field_resp.on_hover_cursor(egui::CursorIcon::Text);

    let bg_slot = ui.painter().add(egui::Shape::Noop);
    icon_at(ui, pos2(rect.left() + 22.0, rect.center().y), icon::SEARCH, 18.0, theme::text());

    let clearable = !app.settings.search.is_empty();
    let inner = Rect::from_min_max(
        pos2(rect.left() + 44.0, rect.top() + 6.0),
        pos2(rect.right() - if clearable { 48.0 } else { 72.0 }, rect.bottom() - 6.0),
    );
    let edit = ui.put(
        inner,
        egui::TextEdit::singleline(&mut app.settings.search)
            .id_salt("settings-search-input")
            .hint_text(RichText::new("Search settings...").color(theme::text_dim()))
            .font(theme::regular(15.0))
            .frame(egui::Frame::NONE)
            .align(Align2::LEFT_CENTER)
            .desired_width(inner.width()),
    );
    if edit.changed() {
        app.settings.search_sel = if app.settings.search.trim().is_empty() { None } else { Some(0) };
    }
    if field_resp.clicked() || std::mem::take(&mut app.settings.search_focus_req) {
        edit.request_focus();
    }

    let focused = edit.has_focus();
    let ht = theme::anim_bool(ui.ctx(), "settings-search-h", focused || field_resp.hovered(), super::motion::DUR_MICRO);
    let shadow = nuvia::SHADOW_BUTTON + (nuvia::SHADOW_HOVER - nuvia::SHADOW_BUTTON) * ht;
    ui.painter().set(
        bg_slot,
        egui::Shape::Vec(vec![
            egui::Shape::rect_filled(rect.translate(shadow), nuvia::RADIUS_SEARCH, nuvia::INK),
            egui::Shape::rect_filled(rect, nuvia::RADIUS_SEARCH, theme::surface_fill()),
            egui::Shape::rect_stroke(rect, nuvia::RADIUS_SEARCH, Stroke::new(nuvia::BORDER_BUTTON, nuvia::INK), egui::StrokeKind::Inside),
        ]),
    );
    super::motion::focus_ring_fade(ui.ctx(), "settings-search", ui.painter(), rect, nuvia::RADIUS_SEARCH, focused, true);

    if clearable {
        let xr = Rect::from_center_size(pos2(rect.right() - 24.0, rect.center().y), Vec2::splat(32.0));
        let xresp = named(ui.interact(xr, ui.scope_id().with("settings-search-clear"), Sense::click()), "Clear search")
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Clear search (Esc)");
        let xh = theme::anim_bool(ui.ctx(), xresp.id.with("h"), xresp.hovered(), super::motion::DUR_MICRO);
        if xh > 0.01 {
            ui.painter().circle_filled(xr.center(), 15.0, theme::with_alpha(theme::surface_muted(), xh));
        }
        icon_at(ui, xr.center(), icon::X, 15.0, theme::text());
        super::motion::focus_ring_fade(ui.ctx(), xresp.id, ui.painter(), xr, 16.0, xresp.has_focus(), true);
        if xresp.clicked() {
            app.settings.search.clear();
            app.settings.search_sel = None;
            edit.request_focus();
        }
    } else {
        keycap(ui, pos2(rect.right() - 14.0, rect.center().y), "Ctrl+F");
    }

    if let Some(idx) = activate_idx
        && let Some(entry) = matches.get(idx)
    {
        jump_to_entry(app, entry, now);
    }
}

fn search_results_panel(app: &mut App, ui: &mut Ui, now: f64) {
    let matches = search_matches(&app.settings.search);
    settings_card(ui, None, |ui| {
        if matches.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(12.0, 8.0);
                ui.label(
                    RichText::new(format!("No settings match \"{}\".", app.settings.search.trim()))
                        .font(theme::semibold(14.0))
                        .color(theme::text_dim()),
                );
                if action_pill(ui, "Clear search", PillStyle::Secondary, false).clicked() {
                    app.settings.search.clear();
                    app.settings.search_sel = None;
                }
            });
            return;
        }
        let max_show = matches.len().min(8);
        for (idx, entry) in matches.iter().take(max_show).enumerate() {
            let selected = app.settings.search_sel == Some(idx);
            let w = ui.available_width();
            let (rect, resp) = ui.allocate_exact_size(vec2(w, 50.0), Sense::click());
            let label = format!("{} > {}", entry.category.label(), entry.name);
            let resp = named(resp, &label).on_hover_cursor(egui::CursorIcon::PointingHand);
            let hovered = resp.hovered();
            let ht = theme::anim_bool(ui.ctx(), resp.id.with("h"), hovered, super::motion::DUR_MICRO);
            let st = theme::anim_bool(ui.ctx(), resp.id.with("s"), selected, super::motion::DUR_MICRO);
            if st > 0.01 {
                let fill = theme::lerp_color(theme::surface_muted(), nuvia::DREAM_LILAC, st);
                nuvia::paint_card(ui.painter(), rect, 12.0, fill, theme::with_alpha(nuvia::INK, st), 1.5, vec2(2.0 * st, 2.0 * st), theme::with_alpha(nuvia::INK, st));
            } else if ht > 0.01 {
                ui.painter().rect_filled(rect, 12.0, theme::with_alpha(theme::surface_muted(), ht));
            }
            super::motion::focus_ring_fade(ui.ctx(), resp.id, ui.painter(), rect, 12.0, resp.has_focus(), true);
            let title_col = theme::lerp_color(theme::text(), nuvia::INK, st);
            let desc_col = theme::lerp_color(theme::text_dim(), nuvia::INK, st);
            let tw = (rect.width() - 28.0).max(80.0);
            widgets::text_at(ui, pos2(rect.left() + 14.0, rect.top() + 7.0), &label, theme::bold(14.0), title_col, tw);
            widgets::text_at(ui, pos2(rect.left() + 14.0, rect.top() + 27.0), entry.desc, theme::regular(12.0), desc_col, tw);
            if resp.clicked() {
                jump_to_entry(app, entry, now);
            }
            if idx + 1 < max_show {
                ui.add_space(4.0);
            }
        }
    });
}

fn jump_to_entry(app: &mut App, entry: &'static SearchEntry, now: f64) {
    app.settings.category = entry.category;
    if entry.advanced {
        match entry.category {
            Category::Playback => app.settings.adv_playback = true,
            Category::Appearance => app.settings.adv_appearance = true,
            Category::Lyrics => app.settings.adv_lyrics = true,
            Category::Accounts => app.settings.adv_accounts = true,
            _ => {}
        }
    }
    app.settings.jump_id = Some(entry.id);
    if !theme::reduced_motion() {
        app.settings.highlight_id = Some(entry.id);
        app.settings.highlight_until = now + HIGHLIGHT_SECS;
    } else {
        app.settings.highlight_id = None;
    }
    app.settings.search.clear();
    app.settings.search_sel = None;
}

/// Computes highlight intensity (0..1) for `id` and scrolls to `rect` if jumped from search.
fn row_highlight(app: &mut App, id: &'static str, now: f64) -> f32 {
    if theme::reduced_motion() || app.settings.highlight_id != Some(id) {
        return 0.0;
    }
    let rem = (app.settings.highlight_until - now) as f32;
    if rem <= 0.0 { 0.0 } else { (rem / HIGHLIGHT_SECS as f32).clamp(0.0, 1.0) }
}

fn maybe_scroll_to(app: &mut App, ui: &mut Ui, id: &'static str, rect: Rect) {
    if app.settings.jump_id == Some(id) {
        app.settings.jump_id = None;
        ui.scroll_to_rect(rect.expand(16.0), Some(egui::Align::Center));
    }
}

// ------------------------------------------------------------------ sidebar

fn category_summary(app: &App, cat: Category) -> String {
    match cat {
        Category::Playback => {
            if app.bit_perfect {
                "Off (Bit-Perfect)".to_owned()
            } else {
                match current_transition_mode(app.automix, app.crossfade, app.crossfade_secs) {
                    TransitionMode::Off => "Transition off".to_owned(),
                    TransitionMode::Crossfade if app.smart_transition => {
                        format!("Crossfade · Smart ({} s max)", app.smart_d_max)
                    }
                    TransitionMode::Crossfade => format!("Crossfade · {} s", app.crossfade_secs),
                    TransitionMode::Automix if app.smart_transition => {
                        format!("Automix · Smart ({} s max)", app.smart_d_max)
                    }
                    TransitionMode::Automix => "Automix".to_owned(),
                }
            }
        }
        Category::Audio => {
            if app.bit_perfect {
                "Bit-Perfect".to_owned()
            } else {
                app.output_device
                    .as_ref()
                    .map(|(_, name)| name.clone())
                    .unwrap_or_else(|| SYSTEM_DEFAULT.to_owned())
            }
        }
        Category::Appearance => app.appearance.label().to_owned(),
        Category::Lyrics => match (app.show_trans, app.show_roman) {
            (true, true) => "Translation, Romanization".to_owned(),
            (true, false) => "Translation".to_owned(),
            (false, true) => "Romanization".to_owned(),
            (false, false) => "Original only".to_owned(),
        },
        Category::Accounts => {
            let mut parts = Vec::new();
            if app.spotify_logged_in {
                parts.push("Spotify");
            }
            if app.backend.api().account().is_some() {
                parts.push("YT Music");
            }
            if parts.is_empty() { "Not signed in".to_owned() } else { parts.join(", ") }
        }
        Category::App => app.perf_mode.short_label().to_owned(),
        Category::About => format!("v{}", crate::update::current_version()),
    }
}

fn category_sidebar(app: &mut App, ui: &mut Ui, width: f32) {
    for cat in Category::ALL {
        let active = app.settings.category == cat;
        let summary = category_summary(app, cat);
        let (rect, resp) = ui.allocate_exact_size(vec2(width, SIDEBAR_ITEM_H), Sense::click());
        let resp = named(resp, cat.label()).on_hover_cursor(egui::CursorIcon::PointingHand);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, active, cat.label()));

        let hovered = resp.hovered();
        let pressed = resp.is_pointer_button_down_on();
        let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), hovered, super::motion::DUR_MICRO);
        let a = theme::anim_bool(ui.ctx(), resp.id.with("a"), active, super::motion::DUR_COMPONENT);
        let vis = h.max(a);
        let base_s = nuvia::SHADOW_BUTTON * vis;
        let (p_off, s_off) = super::motion::press_offset(ui.ctx(), resp.id, pressed, base_s, nuvia::PRESS_OFFSET);
        let draw_rect = rect.translate(p_off);

        let hover_fill = theme::surface_fill();
        let fill = theme::lerp_color(hover_fill.gamma_multiply(h), nuvia::DREAM_LILAC, a);
        if vis > 0.01 {
            nuvia::paint_card(
                ui.painter(),
                draw_rect,
                nuvia::RADIUS_SIDEBAR_ITEM,
                fill,
                theme::with_alpha(nuvia::INK, vis),
                nuvia::BORDER_BUTTON,
                s_off,
                theme::with_alpha(nuvia::INK, vis),
            );
        }
        super::motion::focus_ring_fade(ui.ctx(), resp.id, ui.painter(), draw_rect, nuvia::RADIUS_SIDEBAR_ITEM, resp.has_focus(), true);

        let icon_fg = theme::lerp_color(theme::text(), nuvia::INK, a);
        let title_fg = theme::lerp_color(theme::text(), nuvia::INK, a);
        let sub_fg = theme::lerp_color(theme::text_dim(), nuvia::INK, a);

        let icon_box = Rect::from_center_size(pos2(draw_rect.left() + 26.0, draw_rect.center().y), Vec2::splat(30.0));
        let icon_bg = theme::lerp_color(theme::surface_fill(), nuvia::SURFACE, a);
        nuvia::paint_card(ui.painter(), icon_box, 9.0, icon_bg, nuvia::INK, 1.4, vec2(1.4, 1.4), nuvia::INK);
        icon_at(ui, icon_box.center(), cat.glyph(), 15.0, icon_fg);

        let tx = icon_box.right() + 12.0;
        let tw = (draw_rect.right() - tx - 12.0).max(40.0);
        widgets::text_at(ui, pos2(tx, draw_rect.top() + 10.0), cat.label(), theme::bold(14.5), title_fg, tw);
        widgets::text_at(ui, pos2(tx, draw_rect.top() + 31.0), &summary, theme::regular(12.0), sub_fg, tw);

        if resp.clicked() {
            app.settings.category = cat;
        }
        ui.add_space(8.0);
    }
}

// ------------------------------------------------------------------ Category 1: Playback

fn cat_playback(app: &mut App, ui: &mut Ui, now: f64, wide: bool) {
    let bp_reason = app.bit_perfect.then_some(BIT_PERFECT_REASON);

    // Card 1: Song transition
    let hl_tr = row_highlight(app, "pb_transition", now);
    let tr_start = ui.cursor().top();
    settings_card(ui, Some("Song transition"), |ui| {
        let mut mode = current_transition_mode(app.automix, app.crossfade, app.crossfade_secs);
        let desc = match mode {
            TransitionMode::Off => "Songs play back to back with no overlap.",
            TransitionMode::Crossfade => "Equal-power blend with silence skip and outro protection. Consecutive album tracks stay gapless.",
            TransitionMode::Automix => "DJ-style handoff following the beat in 8- or 16-bar phrases.",
        };
        let row_r = setting_row(
            ui,
            "Transition mode",
            Some(desc),
            RowOpts { disabled_reason: bp_reason, highlight: hl_tr, ..Default::default() },
            |ui| {
                if segmented(
                    ui,
                    &mut mode,
                    &[
                        (TransitionMode::Off, "Off"),
                        (TransitionMode::Crossfade, "Crossfade"),
                        (TransitionMode::Automix, "Automix"),
                    ],
                    "Transition mode",
                ) {
                    apply_transition_mode(app, mode);
                }
            },
        );
        maybe_scroll_to(app, ui, "pb_transition", row_r);

        ui.add_space(12.0);
        let effective_mode = if app.bit_perfect { TransitionMode::Off } else { mode };
        transition_curve_preview(ui, effective_mode, app.crossfade_secs, app.bit_perfect);

        if mode != TransitionMode::Off {
            ui.add_space(14.0);
            divider(ui);
            ui.add_space(12.0);
            setting_row(
                ui,
                "Smart transition",
                Some("Analyze vocal timing and track edges before blending so vocals do not overlap. Uses the selected mode as fallback when timing data is uncertain."),
                RowOpts { disabled_reason: bp_reason, highlight: hl_tr, ..Default::default() },
                |ui| {
                    if toggle_pill(ui, &mut app.smart_transition, "Smart transition").changed() {
                        app.set_crossfade();
                    }
                },
            );

            ui.add_space(10.0);
            setting_row(
                ui,
                "Smart outro loop",
                Some("Extends instrumental outros by looping 4 or 8 beats during transitions when beat and vocal checks pass. Off by default; skipped in Power Saver."),
                RowOpts { disabled_reason: bp_reason, highlight: hl_tr, ..Default::default() },
                |ui| {
                    if toggle_pill(ui, &mut app.smart_outro, "Smart outro loop").changed() {
                        app.set_crossfade();
                    }
                },
            );

            if app.smart_transition {
                ui.add_space(12.0);
                ui.add_enabled_ui(!app.bit_perfect, |ui| {
                    let mut d_max = app
                        .smart_d_max
                        .clamp(crate::transition::MIN_D_MAX, crate::transition::MAX_D_MAX);
                    if slider_row(
                        ui,
                        "Max smart overlap (Dmax)",
                        &mut d_max,
                        crate::transition::MIN_D_MAX..=crate::transition::MAX_D_MAX,
                        " s",
                    )
                    .changed()
                    {
                        app.smart_d_max = d_max;
                        app.set_crossfade();
                    }

                    ui.add_space(12.0);
                    setting_row(
                        ui,
                        "Transition intensity",
                        Some("Shifts overlap vs clean-handoff preference."),
                        RowOpts { disabled_reason: bp_reason, highlight: hl_tr, ..Default::default() },
                        |ui| {
                            use crate::transition::TransitionIntensity;
                            if segmented(
                                ui,
                                &mut app.transition_intensity,
                                &[
                                    (TransitionIntensity::Gentle, "Gentle"),
                                    (TransitionIntensity::Normal, "Normal"),
                                    (TransitionIntensity::Bold, "Bold"),
                                ],
                                "Transition intensity",
                            ) {
                                app.set_crossfade();
                            }
                        },
                    );

                    ui.add_space(12.0);
                    let fb_desc = format!(
                        "Locally adapts overlap length from skips/seeks near transitions (scale {:.0}%, {} skips, {} stable).",
                        app.transition_feedback.aggressiveness_scale() * 100.0,
                        app.transition_feedback.skips_near_transition,
                        app.transition_feedback.stable_transitions
                    );
                    setting_row(
                        ui,
                        "Reset transition feedback",
                        Some(&fb_desc),
                        RowOpts { disabled_reason: bp_reason, highlight: hl_tr, ..Default::default() },
                        |ui| {
                            let is_default = app.transition_feedback.skips_near_transition == 0
                                && app.transition_feedback.stable_transitions == 0;
                            if action_pill(ui, "Reset", PillStyle::Neutral, is_default).clicked() {
                                app.transition_feedback.reset();
                                app.set_crossfade();
                            }
                        },
                    );
                });
            }
        }

        if mode == TransitionMode::Crossfade {
            ui.add_space(14.0);
            divider(ui);
            ui.add_space(12.0);
            ui.add_enabled_ui(!app.bit_perfect, |ui| {
                let mut secs = app.crossfade_secs.clamp(1, super::CROSSFADE_MAX);
                if slider_row(ui, "Crossfade duration", &mut secs, 1..=super::CROSSFADE_MAX, " s").changed() {
                    app.crossfade_secs = secs;
                    app.crossfade = true;
                    app.automix = false;
                    app.set_crossfade();
                }
            });
        }
    });
    let _ = tr_start;

    ui.add_space(CARD_GAP);

    // Cards 2 & 3: Queue and Sound (2 columns when > 900, 1 column when <= 900)
    let draw_queue = |app: &mut App, ui: &mut Ui| {
        settings_card(ui, Some("Queue"), |ui| {
            let hl = row_highlight(app, "pb_autoplay", now);
            let r = setting_row(
                ui,
                "Autoplay",
                Some("Keep playing similar songs when the queue ends."),
                RowOpts { highlight: hl, ..Default::default() },
                |ui| {
                    toggle_pill(ui, &mut app.autoplay, "Autoplay");
                },
            );
            maybe_scroll_to(app, ui, "pb_autoplay", r);

            divider(ui);

            let hl = row_highlight(app, "pb_play_songs", now);
            let r = setting_row(
                ui,
                "Play songs, not music videos",
                Some("Use the album recording instead of official music videos when available."),
                RowOpts { highlight: hl, ..Default::default() },
                |ui| {
                    toggle_pill(ui, &mut app.play_songs, "Play songs, not music videos");
                },
            );
            maybe_scroll_to(app, ui, "pb_play_songs", r);
        });
    };

    let draw_sound = |app: &mut App, ui: &mut Ui| {
        settings_card(ui, Some("Sound"), |ui| {
            let hl = row_highlight(app, "pb_normalize", now);
            let r = setting_row(
                ui,
                "Volume normalization",
                Some("Balance loudness across tracks automatically."),
                RowOpts { disabled_reason: bp_reason, highlight: hl, ..Default::default() },
                |ui| {
                    if toggle_pill(ui, &mut app.normalize, "Volume normalization").changed() {
                        app.audio.set_normalize(app.normalize);
                    }
                },
            );
            maybe_scroll_to(app, ui, "pb_normalize", r);

            divider(ui);

            let hl = row_highlight(app, "pb_sponsorblock", now);
            let r = setting_row(
                ui,
                "Skip non-music parts",
                Some("Jump over talking, skits, and sponsor breaks in music videos via SponsorBlock."),
                RowOpts { highlight: hl, ..Default::default() },
                |ui| {
                    if toggle_pill(ui, &mut app.sponsorblock, "Skip non-music parts").changed() {
                        app.request_segments();
                    }
                },
            );
            maybe_scroll_to(app, ui, "pb_sponsorblock", r);
        });
    };

    if wide && ui.available_width() >= 680.0 {
        let col_w = (ui.available_width() - CARD_GAP) / 2.0;
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(col_w);
                draw_queue(app, ui);
            });
            ui.add_space(CARD_GAP);
            ui.vertical(|ui| {
                ui.set_width(col_w);
                draw_sound(app, ui);
            });
        });
    } else {
        draw_queue(app, ui);
        ui.add_space(CARD_GAP);
        draw_sound(app, ui);
    }

    ui.add_space(CARD_GAP);

    // Advanced: Logarithmic volume
    let mut adv_open = app.settings.adv_playback;
    advanced_section(ui, "adv-playback", "Advanced", &mut adv_open, |ui| {
        let hl = row_highlight(app, "pb_log_volume", now);
        let r = setting_row(
            ui,
            "Logarithmic volume",
            Some("Space the volume slider perceptually so quiet levels have fine control."),
            RowOpts { highlight: hl, ..Default::default() },
            |ui| {
                if toggle_pill(ui, &mut app.log_volume, "Logarithmic volume").changed() {
                    app.audio.set_log_volume(app.log_volume);
                }
            },
        );
        maybe_scroll_to(app, ui, "pb_log_volume", r);

        divider(ui);

        let hl_bench = row_highlight(app, "pb_transition_bench", now);
        let r_bench = setting_row(
            ui,
            "Smart transition benchmark",
            Some("Generate plans for 20 random locally cached track pairs without playing audio or touching the network."),
            RowOpts { highlight: hl_bench, ..Default::default() },
            |ui| {
                if action_pill(ui, "Run 20 pairs", PillStyle::Neutral, false).clicked() {
                    let cfg = crate::transition::TransitionSettings {
                        smart_enabled: app.smart_transition,
                        d_max: app.smart_d_max as f32,
                        consecutive_album: false,
                        automix: app.automix,
                        bpm_a: None,
                        bpm_b: None,
                        battery_saver: app.effective_perf_mode() == super::PerfMode::Low,
                        intensity: app.transition_intensity,
                        playlist_mood_context: false,
                        feedback_scale: app.transition_feedback.aggressiveness_scale(),
                    };
                    let summary = crate::transition::run_local_benchmark(20, &crate::data_dir(), &cfg);
                    app.transition_bench_summary = Some(summary.summary_line());
                }
            },
        );
        maybe_scroll_to(app, ui, "pb_transition_bench", r_bench);
        if let Some(summary) = &app.transition_bench_summary {
            ui.add_space(6.0);
            ui.label(
                RichText::new(summary)
                    .font(theme::regular(12.0))
                    .color(theme::text_dim()),
            );
        }
    });
    app.settings.adv_playback = adv_open;
}

/// Deterministic curve preview (repaints only when values change, never continuously).
fn transition_curve_preview(ui: &mut Ui, mode: TransitionMode, secs: u32, bit_perfect: bool) {
    let w = ui.available_width();
    let h = 112.0;
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let bg = theme::surface_muted();
    let ink = nuvia::INK;
    nuvia::paint_card(ui.painter(), rect, 14.0, bg, ink, 1.5, Vec2::ZERO, ink);

    let plot = rect.shrink2(vec2(18.0, 26.0));
    let samples = 48usize;
    let mut out_pts = Vec::with_capacity(samples + 1);
    let mut in_pts = Vec::with_capacity(samples + 1);

    for i in 0..=samples {
        let t = i as f32 / samples as f32;
        let x = egui::lerp(plot.left()..=plot.right(), t);
        let (y_out, y_in) = match mode {
            TransitionMode::Off => (if t < 0.5 { 1.0 } else { 0.0 }, if t < 0.5 { 0.0 } else { 1.0 }),
            TransitionMode::Crossfade => {
                // Equal-power blend across the middle 60% of the canvas.
                let u = ((t - 0.2) / 0.6).clamp(0.0, 1.0);
                let angle = u * std::f32::consts::FRAC_PI_2;
                (angle.cos(), angle.sin())
            }
            TransitionMode::Automix => {
                // Outgoing holds level for first 30% of mix, swaps lead at 65%.
                let u = ((t - 0.12) / 0.76).clamp(0.0, 1.0);
                let out_v = if u < 0.30 {
                    1.0
                } else {
                    let k = ((u - 0.30) / 0.70).clamp(0.0, 1.0);
                    0.5 * (1.0 + (k * std::f32::consts::PI).cos())
                };
                let in_v = if u < 0.15 {
                    0.0
                } else {
                    let k = ((u - 0.15) / 0.70).clamp(0.0, 1.0);
                    0.5 * (1.0 - (k * std::f32::consts::PI).cos())
                };
                (out_v, in_v)
            }
        };
        out_pts.push(pos2(x, egui::lerp(plot.bottom()..=plot.top(), y_out)));
        in_pts.push(pos2(x, egui::lerp(plot.bottom()..=plot.top(), y_in)));
    }

    let fade = if bit_perfect { 0.4 } else { 1.0 };
    let out_col = theme::with_alpha(nuvia::DREAM_LILAC, fade);
    let in_col = theme::with_alpha(nuvia::SKY_DRIFT, fade);

    ui.painter().add(egui::Shape::line(out_pts, Stroke::new(3.0, out_col)));
    ui.painter().add(egui::Shape::line(in_pts, Stroke::new(3.0, in_col)));

    // Legend & mode badge
    let legend_y = rect.top() + 13.0;
    ui.painter().circle_filled(pos2(rect.left() + 18.0, legend_y), 4.5, out_col);
    ui.painter().text(pos2(rect.left() + 28.0, legend_y), Align2::LEFT_CENTER, "Current song", theme::semibold(11.5), theme::text_dim());
    ui.painter().circle_filled(pos2(rect.left() + 120.0, legend_y), 4.5, in_col);
    ui.painter().text(pos2(rect.left() + 130.0, legend_y), Align2::LEFT_CENTER, "Next song", theme::semibold(11.5), theme::text_dim());

    let badge_text = if bit_perfect {
        "Bypassed".to_owned()
    } else {
        match mode {
            TransitionMode::Off => "Gapless / cut".to_owned(),
            TransitionMode::Crossfade => format!("{secs} s blend"),
            TransitionMode::Automix => "8-16 bar phrase".to_owned(),
        }
    };
    let g = ui.painter().layout_no_wrap(badge_text, theme::bold(11.0), nuvia::INK);
    let br = Rect::from_min_size(pos2(rect.right() - g.size().x - 24.0, rect.top() + 5.0), vec2(g.size().x + 14.0, 18.0));
    let badge_fill = if bit_perfect { nuvia::GOLDEN_BLUSH } else { nuvia::SKY_DRIFT };
    nuvia::paint_pill(ui.painter(), br, badge_fill, ink, 1.2, Vec2::ZERO, ink);
    ui.painter().galley(br.center() - g.size() / 2.0, g, nuvia::INK);
}

// ------------------------------------------------------------------ Category 2: Audio

fn cat_audio(app: &mut App, ui: &mut Ui, now: f64) {
    // Load output devices once on entering Audio (never per-frame).
    if !app.settings.devices_loaded {
        app.output_devices = crate::audio::output_devices();
        app.settings.devices_loaded = true;
    }

    settings_card(ui, Some("Output & Fidelity"), |ui| {
        let hl = row_highlight(app, "au_bit_perfect", now);
        let r = setting_row(
            ui,
            "Bit-Perfect audio",
            Some("Match the track's native sample rate, use 32-bit float precision, and bypass volume normalization and song transitions."),
            RowOpts { highlight: hl, ..Default::default() },
            |ui| {
                if toggle_pill(ui, &mut app.bit_perfect, "Bit-Perfect audio").changed() {
                    app.audio.set_bit_perfect(app.bit_perfect);
                    app.prefetch_next();
                }
            },
        );
        maybe_scroll_to(app, ui, "au_bit_perfect", r);

        divider(ui);

        let dev_desc = if cfg!(windows) {
            "Where music plays. A picked device that is not connected falls back to Windows' default until it returns."
        } else {
            "Where music plays. A picked device that is not connected falls back to the system default until it returns."
        };
        let hl = row_highlight(app, "au_output_device", now);
        let r = setting_row(
            ui,
            "Output device",
            Some(dev_desc),
            RowOpts { highlight: hl, ..Default::default() },
            |ui| {
                audio_device_picker(app, ui);
            },
        );
        maybe_scroll_to(app, ui, "au_output_device", r);

        divider(ui);

        let hl = row_highlight(app, "au_prefer_atmos", now);
        let r = setting_row(
            ui,
            "Prefer Dolby Atmos",
            Some("Request Dolby Atmos from hi-res sources when offered. Falls back to stereo if the codec cannot be decoded."),
            RowOpts { highlight: hl, ..Default::default() },
            |ui| {
                if toggle_pill(ui, &mut app.prefer_atmos, "Prefer Dolby Atmos").changed() {
                    app.backend.set_prefer_atmos(app.prefer_atmos);
                }
            },
        );
        maybe_scroll_to(app, ui, "au_prefer_atmos", r);
    });

    ui.add_space(CARD_GAP);

    // Hi-Res sources card
    settings_card(ui, Some("Hi-Res sources"), |ui| {
        let hl = row_highlight(app, "au_hires_sources", now);
        let desc = "Addon servers that serve hi-res copies of songs. When one has the track, its copy plays instead of YouTube's.";
        let r = setting_row(
            ui,
            "Addon URLs",
            Some(desc),
            RowOpts { highlight: hl, ..Default::default() },
            |ui| {
                if !app.hires_adding && action_pill(ui, "+ Add a source", PillStyle::Secondary, false).clicked() {
                    app.hires_adding = true;
                    app.hires_focus = true;
                    app.hires_draft.clear();
                }
            },
        );
        maybe_scroll_to(app, ui, "au_hires_sources", r);

        ui.add_space(8.0);
        hires_sources_editor(app, ui);
    });

    ui.add_space(CARD_GAP);

    // Audio Engine Protection status block (not a setting row)
    let hl = row_highlight(app, "au_engine_protection", now);
    let r = ui.scope(|ui| {
        if hl > 0.01 {
            let tint = theme::with_alpha(nuvia::DREAM_LILAC, 0.22 * hl);
            ui.painter().rect_filled(ui.available_rect_before_wrap().with_max_y(ui.cursor().top() + 72.0), 14.0, tint);
        }
        status_text(
            ui,
            "Audio Engine Protection",
            Some("Audio runs on a dedicated high-priority thread so playback never degrades for UI frame rate."),
            "Lossless Bit-Perfect",
            StatusTone::Success,
        );
    }).response.rect;
    maybe_scroll_to(app, ui, "au_engine_protection", r);
}

fn audio_device_picker(app: &mut App, ui: &mut Ui) {
    let current = match &app.output_device {
        None => SYSTEM_DEFAULT.to_owned(),
        Some((id, name)) => match app.output_devices.iter().find(|d| d.id == *id) {
            Some(d) => d.name.clone(),
            None if app.output_devices.is_empty() => name.clone(),
            None => format!("{name} (not connected)"),
        },
    };
    let btn = dropdown_button(ui, &current, 230.0, "Output device");
    if btn.clicked() {
        app.output_devices = crate::audio::output_devices();
        app.settings.devices_loaded = true;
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

fn hires_sources_editor(app: &mut App, ui: &mut Ui) {
    let mut edited = false;
    let mut remove = None;

    if app.hires_sources.is_empty() && !app.hires_adding {
        egui::Frame::new()
            .fill(theme::surface_muted())
            .stroke(Stroke::new(1.4, nuvia::INK))
            .corner_radius(12)
            .inner_margin(egui::Margin::symmetric(14, 12))
            .show(ui, |ui| {
                ui.set_width((ui.available_width() - 28.0).max(120.0));
                ui.label(
                    RichText::new("No Hi-Res sources added yet. Click \"+ Add a source\" to add an addon URL.")
                        .font(theme::regular(13.0))
                        .color(theme::text_dim()),
                );
            });
    }

    for i in 0..app.hires_sources.len() {
        ui.horizontal(|ui| {
            let field_w = (ui.available_width() - 96.0).max(140.0);
            ui.allocate_ui_with_layout(vec2(field_w, BUTTON_MIN_H), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(field_w);
                if super::text_field(ui, "", &mut app.hires_sources[i], false, "https://your-addon.example").changed() {
                    edited = true;
                }
            });
            if action_pill(ui, "Remove", PillStyle::Neutral, false).clicked() {
                remove = Some(i);
            }
        });
        ui.add_space(8.0);
    }

    if let Some(i) = remove {
        app.hires_sources.remove(i);
        edited = true;
    }
    if edited {
        let joined = app
            .hires_sources
            .iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        app.backend.set_hires_source(&joined);
    }

    if app.hires_adding {
        ui.horizontal(|ui| {
            let field_w = (ui.available_width() - 180.0).max(160.0);
            let mut commit = false;
            let mut cancel = false;
            ui.allocate_ui_with_layout(vec2(field_w, BUTTON_MIN_H), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(field_w);
                let resp = super::text_field(ui, "", &mut app.hires_draft, false, "https://your-addon.example");
                if app.hires_focus {
                    resp.request_focus();
                    app.hires_focus = false;
                }
                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    commit = true;
                }
            });
            if action_pill(ui, "Add", PillStyle::Primary, false).clicked() {
                commit = true;
            }
            if action_pill(ui, "Cancel", PillStyle::Neutral, false).clicked() {
                cancel = true;
            }
            if commit {
                let link = app.hires_draft.trim().to_owned();
                if !link.is_empty() && !app.hires_sources.iter().any(|s| s.trim() == link) {
                    app.hires_sources.push(link);
                    let joined = app
                        .hires_sources
                        .iter()
                        .map(|s| s.trim())
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join("\n");
                    app.backend.set_hires_source(&joined);
                }
                app.hires_draft.clear();
                app.hires_adding = false;
            } else if cancel {
                app.hires_draft.clear();
                app.hires_adding = false;
            }
        });
    }
}

// ------------------------------------------------------------------ Category 3: Appearance

fn cat_appearance(app: &mut App, ui: &mut Ui, now: f64) {
    // Theme card
    settings_card(ui, Some("Theme"), |ui| {
        let hl = row_highlight(app, "ap_mode", now);
        let desc = if cfg!(windows) {
            "Light or dark pages. System follows Windows' app mode. Now playing stays dark over album art."
        } else {
            "Light or dark pages. System follows your OS setting. Now playing stays dark over album art."
        };
        let r = ui.scope(|ui| {
            if hl > 0.01 {
                let tint = theme::with_alpha(nuvia::DREAM_LILAC, 0.22 * hl);
                ui.painter().rect_filled(ui.available_rect_before_wrap().with_max_y(ui.cursor().top() + 148.0), 12.0, tint);
            }
            ui.label(RichText::new("Mode").font(theme::bold(15.0)).color(theme::text()));
            ui.add_space(2.0);
            ui.label(RichText::new(desc).font(theme::regular(12.5)).color(theme::text_dim()));
            ui.add_space(12.0);
            theme_preview_cards(app, ui);
        }).response.rect;
        maybe_scroll_to(app, ui, "ap_mode", r);

        ui.add_space(14.0);
        divider(ui);

        let hl = row_highlight(app, "ap_font", now);
        let r = setting_row(
            ui,
            "Font",
            Some("Used across the app and lyrics. Any bundled or installed system font works."),
            RowOpts { highlight: hl, ..Default::default() },
            |ui| {
                if let Some(name) = font_picker(ui) {
                    theme::set_font_choice(&name);
                    app.chrome_applied = None;
                }
            },
        );
        maybe_scroll_to(app, ui, "ap_font", r);
    });

    ui.add_space(CARD_GAP);

    // Motion card (deduped: anim_bg and reactive_bg shown ONCE here)
    settings_card(ui, Some("Motion"), |ui| {
        let hl = row_highlight(app, "ap_anim_bg", now);
        let r = setting_row(
            ui,
            "Animated background",
            Some("Fluid domain-warped album art shader behind pages. Automatically paused in Power Saver mode."),
            RowOpts { highlight: hl, ..Default::default() },
            |ui| {
                toggle_pill(ui, &mut app.anim_bg, "Animated background");
            },
        );
        maybe_scroll_to(app, ui, "ap_anim_bg", r);

        divider(ui);

        let hl = row_highlight(app, "ap_reactive_bg", now);
        let r = setting_row(
            ui,
            "Pulse with the music",
            Some("Subtly animates the backdrop brightness with the audio beat during playback."),
            RowOpts { highlight: hl, ..Default::default() },
            |ui| {
                toggle_pill(ui, &mut app.reactive_bg, "Pulse with the music");
            },
        );
        maybe_scroll_to(app, ui, "ap_reactive_bg", r);

        divider(ui);

        let hl = row_highlight(app, "ap_reduce_motion", now);
        let r = setting_row(
            ui,
            "Reduce motion",
            Some("Disable transitions, slide effects, search highlight animation, and spinning record motion."),
            RowOpts { highlight: hl, ..Default::default() },
            |ui| {
                if toggle_pill(ui, &mut app.reduced_motion, "Reduce motion").changed() {
                    theme::set_reduced_motion(ui.ctx(), app.reduced_motion);
                }
            },
        );
        maybe_scroll_to(app, ui, "ap_reduce_motion", r);
    });

    ui.add_space(CARD_GAP);

    // Sidebar card
    settings_card(ui, Some("Sidebar"), |ui| {
        let hl = row_highlight(app, "ap_sidebar", now);
        let r = setting_row(
            ui,
            "Collapse sidebar",
            Some("Show only icons in the left navigation rail for narrow windows."),
            RowOpts { highlight: hl, ..Default::default() },
            |ui| {
                toggle_pill(ui, &mut app.sidebar_collapsed, "Collapse sidebar");
            },
        );
        maybe_scroll_to(app, ui, "ap_sidebar", r);

        divider(ui);

        let hidden = app.hidden_playlists.len();
        let desc = match hidden {
            0 => "No playlists hidden. Right-click a playlist in the sidebar to hide it.".to_owned(),
            1 => "1 playlist hidden from the sidebar.".to_owned(),
            n => format!("{} playlists hidden from the sidebar.", thousands(n as u64)),
        };
        let hl = row_highlight(app, "ap_hidden_playlists", now);
        let r = setting_row(
            ui,
            "Hidden playlists",
            Some(&desc),
            RowOpts { highlight: hl, ..Default::default() },
            |ui| {
                if hidden > 0 && action_pill(ui, "Show all", PillStyle::Secondary, false).clicked() {
                    app.hidden_playlists.clear();
                }
            },
        );
        maybe_scroll_to(app, ui, "ap_hidden_playlists", r);
    });

    ui.add_space(CARD_GAP);

    // Advanced: Renderer + Signature service URL
    let mut adv_open = app.settings.adv_appearance;
    advanced_section(ui, "adv-appearance", "Advanced", &mut adv_open, |ui| {
        let api = crate::renderer::api_name();
        let title = format!("Draw with {api} (wgpu)");
        let desc = format!(
            "Use {api} (wgpu) instead of OpenGL. Try this if OpenGL draws incorrectly on your GPU. Falls back to OpenGL if {api} fails to start."
        );
        let hl = row_highlight(app, "ap_renderer", now);
        let r = setting_row(
            ui,
            &title,
            Some(&desc),
            RowOpts { highlight: hl, ..Default::default() },
            |ui| {
                if toggle_pill(ui, &mut app.wgpu_renderer, &title).changed() {
                    use crate::renderer::Renderer;
                    let r = if app.wgpu_renderer { Renderer::Wgpu } else { Renderer::OpenGl };
                    if let Err(e) = crate::renderer::save(app.backend.data_dir(), r) {
                        log::warn!("renderer: couldn't save the setting: {e}");
                    }
                }
            },
        );
        maybe_scroll_to(app, ui, "ap_renderer", r);

        if app.wgpu_renderer != (crate::renderer::active() == crate::renderer::Renderer::Wgpu) {
            divider(ui);
            let mut restart = false;
            setting_row(
                ui,
                "Restart to apply",
                Some("The new renderer takes effect on the next launch."),
                RowOpts::default(),
                |ui| {
                    restart = action_pill(ui, "Restart now", PillStyle::Primary, false).clicked();
                },
            );
            if restart {
                app.restart(ui.ctx());
            }
        }

        divider(ui);

        let hl = row_highlight(app, "ap_signature", now);
        let r = setting_row(
            ui,
            "Signature service URL",
            Some("Optional endpoint for handwritten artist signatures shown on artist pages."),
            RowOpts { highlight: hl, ..Default::default() },
            |_| {},
        );
        maybe_scroll_to(app, ui, "ap_signature", r);
        if super::text_field(ui, "", &mut app.signature_api, false, "https://your-signature-service.example").changed() {
            app.signature_reset();
        }
    });
    app.settings.adv_appearance = adv_open;
}

fn theme_preview_cards(app: &mut App, ui: &mut Ui) {
    let gap = 12.0;
    let card_w = ((ui.available_width() - gap * 2.0) / 3.0).clamp(110.0, 220.0);
    let card_h = 98.0;

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(gap, gap);
        for mode in theme::Appearance::ALL {
            let active = app.appearance == mode;
            let (rect, resp) = ui.allocate_exact_size(vec2(card_w, card_h), Sense::click());
            let resp = named(resp, mode.label()).on_hover_cursor(egui::CursorIcon::PointingHand);
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, active, mode.label()));

            let hovered = resp.hovered();
            let pressed = resp.is_pointer_button_down_on();
            let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), hovered, super::motion::DUR_MICRO);
            let a = theme::anim_bool(ui.ctx(), resp.id.with("a"), active, super::motion::DUR_COMPONENT);
            let (p_off, s_off) = super::motion::press_offset(ui.ctx(), resp.id, pressed, nuvia::SHADOW_BUTTON + (nuvia::SHADOW_HOVER - nuvia::SHADOW_BUTTON) * h.max(a), nuvia::PRESS_OFFSET);
            let draw = rect.translate(p_off);

            let card_bg = theme::lerp_color(theme::surface_muted(), nuvia::LIME_BLOOM, a);
            nuvia::paint_card(ui.painter(), draw, 14.0, card_bg, nuvia::INK, nuvia::BORDER_BUTTON, s_off, nuvia::INK);
            super::motion::focus_ring_fade(ui.ctx(), resp.id, ui.painter(), draw, 14.0, resp.has_focus(), true);

            // Mini preview swatch
            let sw = Rect::from_min_max(pos2(draw.left() + 10.0, draw.top() + 10.0), pos2(draw.right() - 10.0, draw.bottom() - 34.0));
            match mode {
                theme::Appearance::Light => {
                    ui.painter().rect_filled(sw, 8.0, nuvia::BG);
                    ui.painter().rect_filled(sw.shrink(7.0), 5.0, nuvia::SURFACE);
                    ui.painter().rect_filled(Rect::from_min_size(sw.min + vec2(12.0, 12.0), vec2(28.0, 8.0)), 4.0, nuvia::DREAM_LILAC);
                }
                theme::Appearance::Dark => {
                    ui.painter().rect_filled(sw, 8.0, nuvia::BG_DARK);
                    ui.painter().rect_filled(sw.shrink(7.0), 5.0, nuvia::SURFACE_DARK);
                    ui.painter().rect_filled(Rect::from_min_size(sw.min + vec2(12.0, 12.0), vec2(28.0, 8.0)), 4.0, nuvia::DREAM_LILAC);
                }
                theme::Appearance::System => {
                    let mid = sw.center().x;
                    ui.painter().rect_filled(Rect::from_min_max(sw.min, pos2(mid, sw.max.y)), 8.0, nuvia::BG);
                    ui.painter().rect_filled(Rect::from_min_max(pos2(mid, sw.min.y), sw.max), 8.0, nuvia::BG_DARK);
                    ui.painter().rect_filled(Rect::from_center_size(sw.center(), vec2(sw.width() * 0.56, 18.0)), 5.0, nuvia::DREAM_LILAC);
                }
            }
            ui.painter().rect_stroke(sw, 8.0, Stroke::new(1.2, nuvia::INK), egui::StrokeKind::Inside);

            let fg = theme::lerp_color(theme::text(), nuvia::INK, a);
            ui.painter().text(pos2(draw.left() + 12.0, draw.bottom() - 16.0), Align2::LEFT_CENTER, mode.label(), theme::bold(13.5), fg);
            if a > 0.01 {
                let pop_s = super::motion::pop(ui.ctx(), resp.id, active);
                icon_at(ui, pos2(draw.right() - 16.0, draw.bottom() - 16.0), icon::CHECK, 14.0 * pop_s, theme::with_alpha(nuvia::INK, a));
            }
            if resp.clicked() {
                app.appearance = mode;
            }
        }
    });
}

fn font_picker(ui: &mut Ui) -> Option<String> {
    let current = theme::font_choice();
    let btn = dropdown_button(ui, if current.is_empty() { "Theme's font" } else { &current }, 220.0, "Font");
    let just_opened = btn.clicked();
    let mut picked = None;
    egui::Popup::menu(&btn).show(|ui| {
        ui.multiply_opacity(super::motion::popup_in(ui, btn.id));
        ui.set_width(240.0);
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        egui::ScrollArea::vertical().max_height(360.0).animated(!theme::reduced_motion()).show(ui, |ui| {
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
                ui.label(RichText::new("Installed on this PC").font(theme::semibold(12.0)).color(theme::text_dim()));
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
                        ui.label(RichText::new("Looking for fonts...").font(theme::regular(13.0)).color(theme::text_dim()));
                    });
                }
            }
            ui.add_space(4.0);
        });
    });
    picked.filter(|p| *p != current)
}

// ------------------------------------------------------------------ Category 4: Lyrics

fn cat_lyrics(app: &mut App, ui: &mut Ui, now: f64) {
    settings_card(ui, Some("Text"), |ui| {
        let hl = row_highlight(app, "ly_translation", now);
        let r = setting_row(
            ui,
            "Translation",
            Some("Translated by Unison or Google when lyrics do not ship their own translation."),
            RowOpts { highlight: hl, ..Default::default() },
            |ui| {
                toggle_pill(ui, &mut app.show_trans, "Translation");
            },
        );
        maybe_scroll_to(app, ui, "ly_translation", r);

        divider(ui);

        let trans_disabled = (!app.show_trans).then_some("Turn on Translation to choose a target language.");
        let hl = row_highlight(app, "ly_translate_into", now);
        let r = setting_row(
            ui,
            "Translate into",
            Some("Target language for translated lyrics."),
            RowOpts { disabled_reason: trans_disabled, highlight: hl, ..Default::default() },
            |ui| {
                let current = super::lyric_prefs::LANGUAGES
                    .iter()
                    .find(|(c, _)| *c == app.lyric_prefs.target)
                    .map_or(app.lyric_prefs.target.as_str(), |(_, n)| n);
                let btn = dropdown_button(ui, current, 200.0, "Translate into");
                let just_opened = btn.clicked();
                if ui.is_enabled() {
                    egui::Popup::menu(&btn).show(|ui| {
                        ui.set_width(210.0);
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
                }
            },
        );
        maybe_scroll_to(app, ui, "ly_translate_into", r);

        divider(ui);

        let hl = row_highlight(app, "ly_romanization", now);
        let r = setting_row(
            ui,
            "Romanization",
            Some("Japanese, Korean, Chinese, Cyrillic, and other scripts in Latin letters."),
            RowOpts { highlight: hl, ..Default::default() },
            |ui| {
                toggle_pill(ui, &mut app.show_roman, "Romanization");
            },
        );
        maybe_scroll_to(app, ui, "ly_romanization", r);

        divider(ui);

        let hl = row_highlight(app, "ly_text_size", now);
        let r = setting_row(
            ui,
            "Text size",
            Some("Make lyrics larger or smaller on top of the theme's own size."),
            RowOpts { highlight: hl, ..Default::default() },
            |ui| {
                let (min, max, step) = super::lyric_prefs::TEXT_SCALE;
                let v = &mut app.lyric_prefs.text_scale;
                let txt = format!("{:.0}%", *v * 100.0);
                let d = stepper(ui, &txt, *v > min + 0.01, *v < max - 0.01, "Smaller", "Larger");
                if d != 0 {
                    *v = ((*v + step * d as f32) * 10.0).round() / 10.0;
                    *v = v.clamp(min, max);
                }
            },
        );
        maybe_scroll_to(app, ui, "ly_text_size", r);
    });

    ui.add_space(CARD_GAP);

    let mut adv_open = app.settings.adv_lyrics;
    advanced_section(ui, "adv-lyrics", "Advanced", &mut adv_open, |ui| {
        for (id, title, desc, which) in [
            ("ly_offset", "Timing offset", "Shift all lyrics later (+) or earlier (-).", 0),
            ("ly_word_trim", "Word-synced trim", "Extra shift for syllable and word-synced lyrics.", 1),
            ("ly_line_trim", "Line-synced trim", "Extra shift for line-synced lyrics.", 2),
        ] {
            let hl = row_highlight(app, id, now);
            let r = setting_row(
                ui,
                title,
                Some(desc),
                RowOpts { highlight: hl, ..Default::default() },
                |ui| {
                    let v = match which {
                        0 => &mut app.lyric_prefs.global_offset,
                        1 => &mut app.lyric_prefs.word_trim,
                        _ => &mut app.lyric_prefs.line_trim,
                    };
                    let txt = format!("{:+.1} s", *v).replace("+0.0", "0.0");
                    let d = stepper(ui, &txt, true, true, "Earlier", "Later");
                    if d != 0 {
                        *v = ((*v + 0.1 * d as f32) * 10.0).round() / 10.0;
                    }
                },
            );
            maybe_scroll_to(app, ui, id, r);
            divider(ui);
        }

        let hl = row_highlight(app, "ly_sources", now);
        let r = setting_row(
            ui,
            "Lyrics sources",
            Some("Tried in this order. Switch a source off to skip it."),
            RowOpts { highlight: hl, ..Default::default() },
            |_| {},
        );
        maybe_scroll_to(app, ui, "ly_sources", r);

        let n = app.lyric_prefs.order.len();
        let mut swap: Option<(usize, usize)> = None;
        let seq = app.ui_frame_seq;
        let mut row_y_map = std::mem::take(&mut app.lyric_row_y);
        for i in 0..n {
            let (p, on) = app.lyric_prefs.order[i];
            let kind = match p.sync() {
                crate::lyrics::SyncKind::Syllable => "syllable",
                crate::lyrics::SyncKind::Word => "word",
                crate::lyrics::SyncKind::Line => "line",
                crate::lyrics::SyncKind::Unsynced => "plain",
            };
            ui.add_space(6.0);
            let target_y = ui.cursor().top();
            let dy = super::motion::row_y_offset(ui.ctx(), &mut row_y_map, p.key(), str::to_owned, target_y, seq, n);
            let row_start = widgets::next_shape_idx(ui);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let mut enabled = on;
                if toggle_pill(ui, &mut enabled, p.name()).changed() {
                    app.lyric_prefs.order[i].1 = enabled;
                }
                ui.label(RichText::new(p.name()).font(theme::bold(14.0)).color(if on { theme::text() } else { theme::text_dim() }));
                // Sync kind badge in Sky Drift
                let bg_g = ui.painter().layout_no_wrap(kind.to_owned(), theme::bold(11.0), nuvia::INK);
                let (br, _) = ui.allocate_exact_size(vec2(bg_g.size().x + 16.0, 24.0), Sense::hover());
                nuvia::paint_pill(ui.painter(), br, nuvia::SKY_DRIFT, nuvia::INK, 1.2, Vec2::ZERO, nuvia::INK);
                ui.painter().galley(br.center() - bg_g.size() / 2.0, bg_g, nuvia::INK);

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if small_order_btn(ui, icon::CHEVRON_DOWN, "Move down", i + 1 < n) {
                        swap = Some((i, i + 1));
                    }
                    if small_order_btn(ui, icon::CHEVRON_UP, "Move up", i > 0) {
                        swap = Some((i, i - 1));
                    }
                });
            });
            let row_end = widgets::next_shape_idx(ui);
            if dy.abs() > 0.5 {
                super::motion::translate_shape_range(ui, row_start, row_end, vec2(0.0, dy));
            }
        }
        app.lyric_row_y = row_y_map;
        if let Some((a, b)) = swap {
            app.lyric_prefs.order.swap(a, b);
        }
    });
    app.settings.adv_lyrics = adv_open;
}

fn small_order_btn(ui: &mut Ui, glyph: char, tip: &str, enabled: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(BUTTON_MIN_H), if enabled { Sense::click() } else { Sense::hover() });
    let resp = named(resp, tip).on_hover_text(tip).on_hover_cursor(if enabled {
        egui::CursorIcon::PointingHand
    } else {
        egui::CursorIcon::NotAllowed
    });
    let hovered = enabled && resp.hovered();
    let pressed = enabled && resp.is_pointer_button_down_on();
    let ht = if enabled { theme::anim_bool(ui.ctx(), resp.id.with("h"), hovered, super::motion::DUR_MICRO) } else { 0.0 };
    let (p_off, s_off) = super::motion::press_offset(
        ui.ctx(),
        resp.id,
        pressed,
        if enabled { nuvia::SHADOW_BUTTON + (nuvia::SHADOW_HOVER - nuvia::SHADOW_BUTTON) * ht } else { Vec2::ZERO },
        nuvia::PRESS_OFFSET,
    );
    let draw = rect.translate(p_off);
    let fade = if enabled { 1.0 } else { 0.4 };
    let fill = theme::lerp_color(theme::surface_muted(), nuvia::DREAM_LILAC, ht);
    let fg = theme::lerp_color(theme::text(), nuvia::INK, ht);
    nuvia::paint_pill(ui.painter(), draw, theme::with_alpha(fill, fade), theme::with_alpha(nuvia::INK, fade), 1.6, s_off, theme::with_alpha(nuvia::INK, fade));
    super::motion::focus_ring_fade(ui.ctx(), resp.id, ui.painter(), draw, draw.height() / 2.0, resp.has_focus(), true);
    icon_at(ui, draw.center(), glyph, 16.0, theme::with_alpha(fg, fade));
    enabled && resp.clicked()
}

// ------------------------------------------------------------------ Category 5: Accounts

fn cat_accounts(app: &mut App, ui: &mut Ui, now: f64) {
    let yt_busy = app.signing_in.load(Ordering::Relaxed);
    let sp_busy = app.spotify_signing_in;
    let ytm_signed_in = app.backend.api().account().is_some();
    let (mut sp_sign_in, mut sp_cancel, mut sp_sign_out) = (false, false, false);
    let (mut yt_sign_in, mut yt_sign_out) = (false, false);
    let mut open_transfer = false;

    let xfer = app.transfer.clone();
    xfer.ensure_account(&app.backend);
    let xfer_account = xfer.account.lock().unwrap().clone();
    let xfer_busy = xfer.signing_in.load(Ordering::Relaxed);
    let (mut xfer_sign_in, mut xfer_sign_out) = (false, false);

    // Music card
    settings_card(ui, Some("Music"), |ui| {
        let hl = row_highlight(app, "ac_spotify", now);
        let r = if app.spotify_logged_in {
            let name = app
                .spotify_user
                .as_ref()
                .and_then(|u| u.display_name.clone())
                .or_else(|| app.account_name.clone())
                .unwrap_or_else(|| "Spotify".to_owned());
            setting_row(
                ui,
                &name,
                Some("Signed in with Spotify. Home and Search combine Spotify and YouTube Music."),
                RowOpts { highlight: hl, ..Default::default() },
                |ui| {
                    sp_sign_out = action_pill(ui, "Sign out", PillStyle::Neutral, false).clicked();
                },
            )
        } else {
            let desc = if sp_busy {
                "Waiting for Spotify login in your browser. Complete sign-in there to connect."
            } else {
                "1-click browser sign-in to access your Spotify library, playlists, and search."
            };
            setting_row(
                ui,
                "Spotify",
                Some(desc),
                RowOpts { highlight: hl, ..Default::default() },
                |ui| {
                    if sp_busy {
                        sp_cancel = action_pill(ui, "Cancel", PillStyle::Neutral, false).clicked();
                        let _ = action_pill(ui, "Connecting", PillStyle::Primary, true);
                    } else {
                        sp_sign_in = action_pill(ui, "Sign in with Spotify", PillStyle::Primary, false).clicked();
                    }
                },
            )
        };
        maybe_scroll_to(app, ui, "ac_spotify", r);

        divider(ui);

        let hl = row_highlight(app, "ac_ytm", now);
        let r = if ytm_signed_in {
            setting_row(
                ui,
                "YouTube Music",
                Some("Signed in with Google."),
                RowOpts { highlight: hl, ..Default::default() },
                |ui| {
                    yt_sign_out = action_pill(ui, "Sign out", PillStyle::Neutral, false).clicked();
                },
            )
        } else {
            let desc = if yt_busy {
                "Finish signing in in the browser window that opened."
            } else {
                "1-click Google sign-in for YouTube Music."
            };
            setting_row(
                ui,
                "YouTube Music",
                Some(desc),
                RowOpts { highlight: hl, ..Default::default() },
                |ui| {
                    if yt_busy {
                        let _ = action_pill(ui, "Signing in", PillStyle::Secondary, true);
                    } else {
                        yt_sign_in = action_pill(
                            ui,
                            "Sign in with YouTube Music",
                            if app.spotify_logged_in { PillStyle::Secondary } else { PillStyle::Primary },
                            false,
                        )
                        .clicked();
                    }
                },
            )
        };
        maybe_scroll_to(app, ui, "ac_ytm", r);

        divider(ui);

        let xfer_status = super::transfer::status_summary(app);
        let hl = row_highlight(app, "ac_transfer", now);
        let r = setting_row(
            ui,
            "Transfer from Spotify",
            Some(&xfer_status),
            RowOpts { highlight: hl, ..Default::default() },
            |ui| {
                open_transfer = action_pill(ui, "Open", PillStyle::Secondary, false).clicked();
            },
        );
        maybe_scroll_to(app, ui, "ac_transfer", r);

        divider(ui);

        // Preserve Spotify Transfer web-cookie account row so Liked Songs & private playlist transfer stays intact.
        use crate::transfer::Account as XferAccount;
        let (xfer_title, xfer_desc, xfer_signed_in) = match &xfer_account {
            XferAccount::SignedIn { name, .. } => {
                let who = if name.is_empty() { "Signed in".to_owned() } else { format!("Signed in as {name}") };
                ("Spotify transfer account", format!("{who}. Saved encrypted in system credential store."), true)
            }
            XferAccount::Unknown | XferAccount::Loading => ("Spotify transfer account", "Checking your transfer sign-in...".to_owned(), true),
            XferAccount::SignedOut => (
                "Spotify transfer account",
                "Needed for Liked Songs and private playlists in Transfer. Public playlists work without signing in.".to_owned(),
                false,
            ),
            XferAccount::Failed(e) => ("Spotify transfer account", e.clone(), false),
        };
        setting_row(ui, xfer_title, Some(&xfer_desc), RowOpts::default(), |ui| {
            if xfer_busy {
                let _ = action_pill(ui, "Signing in", PillStyle::Secondary, true);
            } else if xfer_signed_in {
                xfer_sign_out = action_pill(ui, "Sign out", PillStyle::Neutral, false).clicked();
            } else {
                xfer_sign_in = action_pill(ui, "Sign in for transfer", PillStyle::Secondary, false).clicked();
            }
        });
    });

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
    if open_transfer {
        app.actions.push(Action::Go(Page::Transfer));
    }
    if xfer_sign_out {
        xfer.set_cookie(None, &app.backend);
        app.xfer.picked = None;
    }
    if xfer_sign_in {
        app.start_spotify_sign_in(ui.ctx());
    }

    ui.add_space(CARD_GAP);

    // Social card: Discord + Last.fm
    use crate::discord::ConnectionState;
    let mut discord_enabled = app.discord_enabled;
    let discord_busy = app.discord_busy.load(Ordering::Relaxed);
    let discord_state = match &app.discord {
        Some(d) => d.state(),
        None => ConnectionState::Disabled,
    };
    let discord_auth_err = match &discord_state {
        ConnectionState::AuthError(err) => Some(err.clone()),
        _ => None,
    };
    let discord_desc = if discord_busy {
        "Sign in or scan the QR code in the Discord window that opened.".to_owned()
    } else if let Some(user) = &app.discord_user {
        match &discord_state {
            ConnectionState::GatewayConnected(name) => format!("Connected as {name}. What you play shows on your Discord profile."),
            ConnectionState::GatewayConnecting(name) => format!("Connecting to Discord as {name}..."),
            ConnectionState::AuthError(_) => format!("Signed in as {user}, but Discord authentication expired."),
            ConnectionState::Disabled => format!("Signed in as {user}. Turn Discord on above to show what you play."),
            _ => format!("Signed in as {user}."),
        }
    } else {
        match &discord_state {
            ConnectionState::LocalConnected => "Connected to the Discord app on this PC. Sign in to also sync when it is closed.".to_owned(),
            ConnectionState::LocalWaiting => "Sign in with Discord or open the Discord desktop app.".to_owned(),
            _ => "Sign in with Discord to show what you play on your Discord profile.".to_owned(),
        }
    };

    let (mut dc_connect, mut dc_paste, mut dc_disconnect) = (false, false, false);
    let lfm_busy = app.lastfm_busy.load(Ordering::Relaxed);
    let (mut lfm_connect, mut lfm_disconnect) = (false, false);

    settings_card(ui, Some("Social"), |ui| {
        let hl = row_highlight(app, "ac_discord", now);
        let r = setting_row(
            ui,
            "Discord",
            Some("Show what you play on your Discord profile."),
            RowOpts { highlight: hl, ..Default::default() },
            |ui| {
                toggle_pill(ui, &mut discord_enabled, "Discord");
            },
        );
        maybe_scroll_to(app, ui, "ac_discord", r);

        divider(ui);

        let hl = row_highlight(app, "ac_discord_account", now);
        let r = setting_row(
            ui,
            "Discord account",
            Some(&discord_desc),
            RowOpts { highlight: hl, ..Default::default() },
            |ui| {
                if discord_busy {
                    let _ = action_pill(ui, "Connecting", PillStyle::Primary, true);
                } else if app.discord_user.is_some() {
                    dc_disconnect = action_pill(ui, "Disconnect", PillStyle::Neutral, false).clicked();
                    if discord_auth_err.is_some() {
                        dc_connect = action_pill(ui, "Reconnect", PillStyle::Primary, false).clicked();
                    }
                } else {
                    dc_paste = action_pill(ui, "Paste token", PillStyle::Secondary, false).clicked();
                    dc_connect = action_pill(ui, "Connect", PillStyle::Primary, false).clicked();
                }
            },
        );
        maybe_scroll_to(app, ui, "ac_discord_account", r);
        if let Some(err) = &discord_auth_err {
            if row_error(ui, err, Some("Reconnect")) {
                dc_connect = true;
            }
        }

        divider(ui);

        let lfm_desc = match &app.lastfm_user {
            Some(name) => format!("Scrobbling what you play to {name}'s profile."),
            None if lfm_busy => "Allow heloop on the Last.fm page that opened in your browser.".to_owned(),
            None => "Scrobble what you play to your Last.fm profile.".to_owned(),
        };
        let hl = row_highlight(app, "ac_lastfm", now);
        let r = setting_row(
            ui,
            "Last.fm",
            Some(&lfm_desc),
            RowOpts { highlight: hl, ..Default::default() },
            |ui| {
                if app.lastfm_user.is_some() {
                    lfm_disconnect = action_pill(ui, "Disconnect", PillStyle::Neutral, false).clicked();
                } else if lfm_busy {
                    let _ = action_pill(ui, "Connecting", PillStyle::Secondary, true);
                } else {
                    lfm_connect = action_pill(ui, "Connect", PillStyle::Secondary, false).clicked();
                }
            },
        );
        maybe_scroll_to(app, ui, "ac_lastfm", r);
    });

    if discord_enabled != app.discord_enabled {
        app.set_discord_enabled(discord_enabled);
    }
    if dc_connect {
        app.discord_sign_in(ui.ctx());
    }
    if dc_paste {
        app.dialog = Some(Dialog::DiscordToken { text: String::new() });
    }
    if dc_disconnect {
        app.discord_sign_out();
    }
    if lfm_connect {
        app.lastfm_sign_in();
    }
    if lfm_disconnect {
        app.lastfm_sign_out();
    }

    ui.add_space(CARD_GAP);

    // Advanced: Spotify Client ID + Proxy
    let mut adv_open = app.settings.adv_accounts;
    advanced_section(ui, "adv-accounts", "Advanced", &mut adv_open, |ui| {
        let hl = row_highlight(app, "ac_spotify_client_id", now);
        let r = setting_row(
            ui,
            "Spotify Client ID",
            Some("Optional override if the built-in Spotify login reports invalid client."),
            RowOpts { highlight: hl, ..Default::default() },
            |_| {},
        );
        maybe_scroll_to(app, ui, "ac_spotify_client_id", r);
        if super::text_field(ui, "", &mut app.spotify_client_id, false, "Paste Client ID (optional)").changed() {
            app.backend.set_spotify_client_id(&app.spotify_client_id);
        }

        ui.add_space(12.0);
        divider(ui);

        proxy_section(app, ui, now);
    });
    app.settings.adv_accounts = adv_open;
}

fn proxy_section(app: &mut App, ui: &mut Ui, now: f64) {
    use crate::proxy::{self, Setting};

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum ProxyKind {
        System,
        Off,
        Custom,
    }

    let mut kind = match &app.proxy_mode {
        Setting::System => ProxyKind::System,
        Setting::Off => ProxyKind::Off,
        Setting::Custom(_) => ProxyKind::Custom,
    };

    let hl = row_highlight(app, "ac_proxy", now);
    let r = setting_row(
        ui,
        "Proxy",
        Some("Route all heloop requests through a proxy: songs, lyrics, sign-in, and Listen together."),
        RowOpts { highlight: hl, ..Default::default() },
        |ui| {
            if segmented(
                ui,
                &mut kind,
                &[(ProxyKind::System, "System"), (ProxyKind::Off, "Off"), (ProxyKind::Custom, "Custom")],
                "Proxy",
            ) {
                let next = match kind {
                    ProxyKind::System => Setting::System,
                    ProxyKind::Off => Setting::Off,
                    ProxyKind::Custom => Setting::Custom(app.proxy_url.trim().to_owned()),
                };
                app.proxy_error = None;
                *app.proxy_test.lock().unwrap() = None;
                app.proxy_mode = next.clone();
                if !matches!(next, Setting::Custom(_)) {
                    match proxy::save(app.backend.data_dir(), &next) {
                        Ok(()) => app.proxy_saved = next,
                        Err(e) => app.proxy_error = Some(format!("{e:#}")),
                    }
                }
            }
        },
    );
    maybe_scroll_to(app, ui, "ac_proxy", r);

    match &app.proxy_mode {
        Setting::System => {
            // Cache Windows registry proxy lookup for 3 s so render does not hit registry every frame.
            let fresh = app.settings.sys_proxy_cached.as_ref().is_some_and(|(t, _)| now - *t < 3.0);
            if !fresh {
                let val = proxy::system().map(|p| proxy::redact(&p));
                app.settings.sys_proxy_cached = Some((now, val));
            }
            let sys_name = if cfg!(windows) { "Windows" } else { "System" };
            let desc = match app.settings.sys_proxy_cached.as_ref().and_then(|(_, v)| v.as_deref()) {
                Some(p) => format!("{sys_name} is set to use {p}."),
                None => format!("{sys_name} is not set to use a proxy, so heloop connects directly."),
            };
            ui.add_space(6.0);
            status_text(ui, &format!("{sys_name} proxy"), Some(&desc), "System", StatusTone::Info);
        }
        Setting::Custom(_) => {
            ui.add_space(10.0);
            super::text_field(ui, "Address", &mut app.proxy_url, false, "http://127.0.0.1:8080 or socks5://user:pass@host:1080");
            ui.add_space(10.0);
            let custom = Setting::Custom(app.proxy_url.trim().to_owned());
            let saved = app.proxy_saved == custom;
            let mut do_save = false;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(12.0, 8.0);
                ui.add_enabled_ui(!saved, |ui| {
                    if action_pill(ui, if saved { "Saved" } else { "Save" }, PillStyle::Primary, false).clicked() {
                        do_save = true;
                    }
                });
                let hint = if cfg!(windows) {
                    "Any password in the address is stored in Windows Credential Manager."
                } else {
                    "Any password in the address is stored in the system credential store."
                };
                ui.label(RichText::new(hint).font(theme::regular(12.5)).color(theme::text_dim()));
            });
            if do_save {
                match proxy::save(app.backend.data_dir(), &custom) {
                    Ok(()) => {
                        app.proxy_saved = custom;
                        app.proxy_error = None;
                    }
                    Err(e) => app.proxy_error = Some(format!("{e:#}")),
                }
            }
            ui.add_space(6.0);
        }
        Setting::Off => {}
    }

    if let Some(err) = app.proxy_error.clone() {
        let _ = row_error(ui, &err, None);
    }

    ui.add_space(8.0);
    divider(ui);

    let result = app.proxy_test.lock().unwrap().clone();
    let testing = matches!(result, Some(None));
    let mut run_test = false;
    let (test_desc, test_ok, test_err) = match &result {
        Some(Some((true, msg))) => ("Checks that the music catalog responds through this setting.".to_owned(), Some(msg.clone()), None),
        Some(Some((false, msg))) => ("Checks that the music catalog responds through this setting.".to_owned(), None, Some(msg.clone())),
        Some(None) => ("Checking connection...".to_owned(), None, None),
        None => ("Checks that the music catalog responds through this setting.".to_owned(), None, None),
    };
    setting_row(
        ui,
        "Test connection",
        Some(&test_desc),
        RowOpts { success: test_ok.as_deref(), ..Default::default() },
        |ui| {
            if action_pill(ui, if testing { "Testing" } else { "Test" }, PillStyle::Secondary, testing).clicked() {
                run_test = true;
            }
        },
    );
    if let Some(err) = &test_err {
        if row_error(ui, err, Some("Try again")) {
            run_test = true;
        }
    }
    if run_test && !testing {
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

    if app.proxy_saved != *proxy::active() {
        divider(ui);
        let mut restart = false;
        setting_row(
            ui,
            "Restart to apply",
            Some("The new proxy setting is used from the next start."),
            RowOpts::default(),
            |ui| {
                restart = action_pill(ui, "Restart now", PillStyle::Primary, false).clicked();
            },
        );
        if restart {
            app.restart(ui.ctx());
        }
    }
}

// ------------------------------------------------------------------ Category 6: App

fn cat_app(app: &mut App, ui: &mut Ui, now: f64) {
    // Performance card
    settings_card(ui, Some("Performance"), |ui| {
        let hl = row_highlight(app, "app_perf", now);
        let r = setting_row(
            ui,
            "Performance profile",
            Some(app.perf_mode.desc()),
            RowOpts { highlight: hl, ..Default::default() },
            |ui| {
                segmented(
                    ui,
                    &mut app.perf_mode,
                    &[
                        (PerfMode::Adaptive, "Auto"),
                        (PerfMode::Low, "Low"),
                        (PerfMode::Medium, "Medium"),
                        (PerfMode::High, "High"),
                    ],
                    "Performance profile",
                );
            },
        );
        maybe_scroll_to(app, ui, "app_perf", r);

        ui.add_space(10.0);
        let eff = app.effective_perf_mode();
        let (fps_desc, fps_badge) = match (app.perf_mode, eff) {
            (PerfMode::Adaptive, PerfMode::Low) => ("Adaptive mode is running in Power Saver tier (15 FPS max) under load.", "15 FPS (Auto)"),
            (PerfMode::Adaptive, PerfMode::Medium) => ("Adaptive mode is running in Balanced tier (~30 FPS).", "30 FPS (Auto)"),
            (PerfMode::Adaptive, PerfMode::High) => ("Adaptive mode is running in Performance tier (60 FPS).", "60 FPS (Auto)"),
            (PerfMode::Low, _) => ("Capped at 10-15 FPS while playing to minimize CPU and battery use.", "15 FPS"),
            (PerfMode::Medium, _) => ("Targets ~30 FPS for smooth UI transitions.", "30 FPS"),
            (PerfMode::High, _) => ("Targets up to 60 FPS for full visual fluidity.", "60 FPS"),
            _ => ("Managed automatically based on frame stability.", "Auto"),
        };
        status_text(ui, "Target Frame Rate", Some(fps_desc), fps_badge, StatusTone::Info);

        ui.add_space(10.0);
        divider(ui);

        let hl = row_highlight(app, "app_bg_saver", now);
        let r = setting_row(
            ui,
            "Background Power Saver",
            Some("Drops FPS and pauses shaders when minimized or unfocused while keeping audio lossless."),
            RowOpts { highlight: hl, ..Default::default() },
            |ui| {
                toggle_pill(ui, &mut app.bg_power_saver, "Background Power Saver");
            },
        );
        maybe_scroll_to(app, ui, "app_bg_saver", r);
    });

    ui.add_space(CARD_GAP);

    // Window card
    settings_card(ui, Some("Window"), |ui| {
        let hl = row_highlight(app, "app_tray", now);
        let r = setting_row(
            ui,
            "Close to tray",
            Some("Clicking X hides the window and keeps music playing. Click the tray icon to restore, or launch with --no-tray to quit on X."),
            RowOpts { highlight: hl, ..Default::default() },
            |ui| {
                toggle_pill(ui, &mut app.close_to_tray, "Close to tray");
            },
        );
        maybe_scroll_to(app, ui, "app_tray", r);
    });

    ui.add_space(CARD_GAP);

    // Storage card
    settings_card(ui, Some("Storage"), |ui| {
        let folder = crate::downloads::folder().display().to_string();
        let hl = row_highlight(app, "app_download_folder", now);
        let r = setting_row(
            ui,
            "Download folder",
            Some(&folder),
            RowOpts { highlight: hl, ..Default::default() },
            |ui| {
                if action_pill(ui, "Open", PillStyle::Neutral, false).clicked() {
                    crate::downloads::open_folder();
                }
                if action_pill(ui, "Change", PillStyle::Secondary, false).clicked() {
                    crate::downloads::pick_folder(ui.ctx());
                }
            },
        );
        maybe_scroll_to(app, ui, "app_download_folder", r);

        divider(ui);

        // `audio_cache::used_bytes()` reads the in-memory RwLock index (no disk access).
        let used_mb = crate::audio_cache::used_bytes() as f64 / (1024.0 * 1024.0);
        let cache_desc = format!(
            "Automatic disk cache for streamed songs ({used_mb:.1} MB used). Hi-Res tracks are cached once fully played (up to 150 MB each)."
        );
        let hl = row_highlight(app, "app_audio_cache", now);
        let r = setting_row(
            ui,
            "Audio cache",
            Some(&cache_desc),
            RowOpts { highlight: hl, ..Default::default() },
            |ui| {
                let mut mb = app.audio_cache_mb;
                if segmented(
                    ui,
                    &mut mb,
                    &[(0, "Off"), (256, "256 MB"), (512, "512 MB"), (1024, "1 GB"), (2048, "2 GB")],
                    "Audio cache",
                ) {
                    app.audio_cache_mb = mb;
                    crate::audio_cache::set_max_bytes(mb.saturating_mul(1024 * 1024));
                }
            },
        );
        maybe_scroll_to(app, ui, "app_audio_cache", r);

        if used_mb > 0.0 || app.settings.confirm_clear_cache {
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(10.0, 8.0);
                if app.settings.confirm_clear_cache {
                    ui.label(
                        RichText::new(format!("Clear {used_mb:.1} MB of cached audio?"))
                            .font(theme::bold(13.5))
                            .color(theme::text()),
                    );
                    if action_pill(ui, "Confirm clear", PillStyle::Danger, false).clicked() {
                        crate::audio_cache::clear();
                        app.settings.confirm_clear_cache = false;
                        app.toast("Audio cache cleared");
                    }
                    if action_pill(ui, "Cancel", PillStyle::Neutral, false).clicked() {
                        app.settings.confirm_clear_cache = false;
                    }
                } else if action_pill(ui, "Clear cache", PillStyle::Danger, false).clicked() {
                    app.settings.confirm_clear_cache = true;
                }
            });
        }
    });
}

// ------------------------------------------------------------------ Category 7: About

fn cat_about(app: &mut App, ui: &mut Ui, now: f64) {
    use crate::update::{RELEASES, State as UpdState, Updater, current_version};

    if app.updater.is_none() {
        let wake = ui.ctx().clone();
        app.updater = Some(Updater::new(app.backend.data_dir(), move || wake.request_repaint()));
    }
    let updater = app.updater.clone();
    let state = updater.as_ref().map(Updater::state).unwrap_or(UpdState::Idle);
    let busy = matches!(&state, UpdState::Checking | UpdState::Downloading { .. });
    let (detail, ok_cue, err_msg) = match &state {
        UpdState::Idle => ("Update checks use the public heloop release feed.".to_owned(), None, None),
        UpdState::Checking => ("Checking for updates...".to_owned(), None, None),
        UpdState::UpToDate => ("Update checks use the public heloop release feed.".to_owned(), Some("You are on the latest version."), None),
        UpdState::Unavailable => ("Update checks use the public heloop release feed.".to_owned(), None, Some("The release feed could not be reached. Try again later.".to_owned())),
        UpdState::Downloading { version, percent } => (format!("Downloading version {version} ({percent}%)"), None, None),
        UpdState::Ready { version, .. } => (format!("Version {version} is ready to install. Restart heloop to finish."), Some("Update ready"), None),
        UpdState::Failed(error) => ("Update checks use the public heloop release feed.".to_owned(), None, Some(format!("Couldn't check for updates: {error}"))),
    };

    let mut check = false;
    settings_card(ui, Some("About heloop"), |ui| {
        let version_title = format!("heloop v{} (build {})", current_version(), crate::BUILD_NUMBER);
        let hl = row_highlight(app, "ab_updates", now);
        let r = setting_row(
            ui,
            &version_title,
            Some(&detail),
            RowOpts { highlight: hl, success: ok_cue, ..Default::default() },
            |ui| {
                let lbl = if busy {
                    "Checking"
                } else if matches!(&state, UpdState::Idle | UpdState::Unavailable) {
                    "Check now"
                } else {
                    "Check again"
                };
                if action_pill(ui, lbl, PillStyle::Secondary, busy).clicked() {
                    check = true;
                }
            },
        );
        maybe_scroll_to(app, ui, "ab_updates", r);
        if let UpdState::Downloading { percent, .. } = &state {
            ui.add_space(10.0);
            let frac = (*percent as f32 / 100.0).clamp(0.0, 1.0);
            let anim_frac = theme::anim(ui.ctx(), "upd-dl-bar", frac, super::motion::DUR_COMPONENT);
            let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
            ui.painter().rect_filled(bar, 4.0, theme::surface_muted());
            let fill_w = (bar.width() * anim_frac).max(if anim_frac > 0.01 { 8.0 } else { 0.0 });
            if fill_w > 0.0 {
                ui.painter().rect_filled(Rect::from_min_size(bar.min, vec2(fill_w, bar.height())), 4.0, nuvia::LIME_BLOOM);
            }
            ui.painter().rect_stroke(bar, 4.0, Stroke::new(1.2, nuvia::INK), egui::StrokeKind::Inside);
        }

        if let Some(err) = &err_msg {
            if row_error(ui, err, Some("Try again")) {
                check = true;
            }
        }

        divider(ui);
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(12.0, 8.0);
            if action_pill(ui, "GitHub", PillStyle::Neutral, false).clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(RELEASES));
            }
            if action_pill(ui, "Developer", PillStyle::Neutral, false).clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab("https://github.com/ramaci-cmd"));
            }
        });
        ui.add_space(12.0);
        ui.label(
            RichText::new("Created by ramaci-cmd. heloop is an independent, cross-platform music experience.")
                .font(theme::regular(12.5))
                .color(theme::text_dim()),
        );
    });

    if check
        && let Some(u) = updater
    {
        u.check();
    }

    if !super::shell::is_mobile(ui.ctx()) {
        ui.add_space(CARD_GAP);
        let hl = row_highlight(app, "ab_shortcuts", now);
        let r = ui.scope(|ui| {
            settings_card(ui, Some("Keyboard shortcuts"), |ui| {
                if hl > 0.01 {
                    let tint = theme::with_alpha(nuvia::DREAM_LILAC, 0.22 * hl);
                    ui.painter().rect_filled(ui.available_rect_before_wrap().with_max_y(ui.cursor().top() + 48.0), 10.0, tint);
                }
                let keys: &[(&str, &[&str])] = &[
                    ("Play / pause", &["Space"]),
                    ("Next / previous song", &["Ctrl", "→ / ←"]),
                    ("Volume up / down", &["Ctrl", "↑ / ↓"]),
                    ("Search / Search in Settings", &["Ctrl", "F"]),
                    ("Lyrics", &["L"]),
                    ("Queue", &["Q"]),
                    ("Mini player", &["Ctrl", "M"]),
                    ("Full-screen lyrics (in now playing)", &["F"]),
                    ("Back / forward", &["Alt", "← / →"]),
                    ("Close overlay / clear search", &["Esc"]),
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
        }).response.rect;
        maybe_scroll_to(app, ui, "ab_shortcuts", r);
    }
}

// ------------------------------------------------------------------ reusable components

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PillStyle {
    Primary,
    Secondary,
    Neutral,
    Danger,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StatusTone {
    Info,
    Success,
}

#[derive(Default)]
pub struct RowOpts<'a> {
    pub disabled_reason: Option<&'a str>,
    pub highlight: f32,
    pub success: Option<&'a str>,
}

fn tactile_offsets(enabled: bool, hovered: bool, pressed: bool) -> (Vec2, Vec2) {
    if !enabled {
        return (Vec2::ZERO, Vec2::ZERO);
    }
    if pressed {
        (nuvia::PRESS_OFFSET, nuvia::SHADOW_PRESSED)
    } else if hovered {
        (Vec2::ZERO, nuvia::SHADOW_HOVER)
    } else {
        (Vec2::ZERO, nuvia::SHADOW_BUTTON)
    }
}

/// Nuvia settings card: radius 18, border 1.8, hard shadow 3.5, padding 20.
pub fn settings_card(ui: &mut Ui, title: Option<&str>, body: impl FnOnce(&mut Ui)) {
    let border = nuvia::INK;
    egui::Frame::new()
        .fill(theme::surface_fill())
        .stroke(Stroke::new(nuvia::BORDER_CARD, border))
        .corner_radius(nuvia::RADIUS_CARD as u8)
        .shadow(egui::epaint::Shadow {
            offset: [nuvia::SHADOW_CARD.x.round() as i8, nuvia::SHADOW_CARD.y.round() as i8],
            blur: 0,
            spread: 0,
            color: border,
        })
        .inner_margin(egui::Margin::same(CARD_PAD as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if let Some(heading) = title {
                ui.label(RichText::new(heading).font(theme::bold(19.0)).color(theme::text()));
                ui.add_space(10.0);
            }
            body(ui);
        });
}

pub fn divider(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    let col = theme::with_alpha(nuvia::INK, if theme::is_dark() { 0.4 } else { 0.14 });
    ui.painter().rect_filled(rect, 0.0, col);
}

/// Standard settings row: min height 68, title (15 bold) + description (12.5 dim) on left,
/// control right-aligned. Disabled reason text stays clearly readable.
pub fn setting_row(
    ui: &mut Ui,
    title: &str,
    desc: Option<&str>,
    opts: RowOpts<'_>,
    control: impl FnOnce(&mut Ui),
) -> Rect {
    let disabled = opts.disabled_reason.is_some();
    let w = ui.available_width();
    let stacked = w < 520.0;
    let fade = if disabled { 0.5 } else { 1.0 };

    let bg_slot = ui.painter().add(egui::Shape::Noop);
    let start_y = ui.cursor().top();

    let row_rect = if stacked {
        ui.add_space(6.0);
        let title_g = widgets::galley(ui, title, theme::bold(15.0), theme::with_alpha(theme::text(), fade), w);
        ui.label(title_g);
        if let Some(reason) = opts.disabled_reason {
            ui.add_space(3.0);
            let g = widgets::galley_wrapped(ui, reason, theme::semibold(12.5), theme::text(), w, 4);
            ui.label(g);
        } else if let Some(d) = desc {
            ui.add_space(3.0);
            let g = widgets::galley_wrapped(ui, d, theme::regular(12.5), theme::text_dim(), w, 5);
            ui.label(g);
        }
        ui.add_space(8.0);
        ui.add_enabled_ui(!disabled, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                control(ui);
            });
        });
        ui.add_space(8.0);
        Rect::from_min_max(pos2(ui.min_rect().left(), start_y), pos2(ui.min_rect().left() + w, ui.cursor().top()))
    } else {
        let ctl_reserve = (w * 0.46).clamp(180.0, 360.0);
        let text_w = (w - ctl_reserve - 20.0).max(160.0);
        let title_g = widgets::galley(ui, title, theme::bold(15.0), theme::with_alpha(theme::text(), fade), text_w);
        let reason_g = opts.disabled_reason.map(|r| widgets::galley_wrapped(ui, r, theme::semibold(12.5), theme::text(), text_w, 4));
        let desc_g = if reason_g.is_none() {
            desc.map(|d| widgets::galley_wrapped(ui, d, theme::regular(12.5), theme::text_dim(), text_w, 5))
        } else {
            None
        };
        let sub_h = reason_g.as_ref().or(desc_g.as_ref()).map_or(0.0, |g| g.size().y + 4.0);
        let text_h = title_g.size().y + sub_h;
        let h = (text_h + 24.0).max(ROW_MIN_H);
        let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
        let top = rect.center().y - text_h / 2.0;
        ui.painter().galley(pos2(rect.left(), top), title_g.clone(), theme::with_alpha(theme::text(), fade));
        if let Some(g) = reason_g {
            ui.painter().galley(pos2(rect.left(), top + title_g.size().y + 4.0), g, theme::text());
        } else if let Some(g) = desc_g {
            ui.painter().galley(pos2(rect.left(), top + title_g.size().y + 4.0), g, theme::text_dim());
        }
        let ctl_rect = Rect::from_min_max(pos2(rect.left() + text_w + 20.0, rect.top()), rect.right_bottom());
        let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(ctl_rect).layout(egui::Layout::right_to_left(egui::Align::Center)));
        cui.add_enabled_ui(!disabled, |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            control(ui);
        });
        let overflow = (cui.min_rect().bottom() - rect.bottom()).max(0.0);
        if overflow.is_finite() && overflow > 0.0 {
            ui.add_space(overflow + 4.0);
        }
        Rect::from_min_max(rect.min, pos2(rect.right(), rect.bottom() + overflow))
    };

    if let Some(ok_msg) = opts.success {
        ui.add_space(4.0);
        row_success(ui, ok_msg);
        ui.add_space(4.0);
    }

    if opts.highlight > 0.01 {
        let tint = theme::with_alpha(nuvia::DREAM_LILAC, 0.24 * opts.highlight);
        ui.painter().set(bg_slot, egui::Shape::rect_filled(row_rect.expand2(vec2(8.0, 2.0)), 12.0, tint));
    }

    row_rect
}

pub fn row_error(ui: &mut Ui, message: &str, retry_label: Option<&str>) -> bool {
    let mut retry = false;
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(10.0, 6.0);
        egui::Frame::new()
            .fill(nuvia::GOLDEN_BLUSH)
            .stroke(Stroke::new(1.4, nuvia::INK))
            .corner_radius(8)
            .inner_margin(egui::Margin::symmetric(8, 3))
            .show(ui, |ui| {
                ui.label(RichText::new("Error").font(theme::bold(11.5)).color(nuvia::INK));
            });
        ui.label(RichText::new(message).font(theme::regular(12.5)).color(theme::error_ink()));
        if let Some(lbl) = retry_label
            && action_pill(ui, lbl, PillStyle::Secondary, false).clicked()
        {
            retry = true;
        }
    });
    ui.add_space(4.0);
    retry
}

pub fn row_success(ui: &mut Ui, message: &str) {
    let pop_s = super::motion::pop(ui.ctx(), ("row-ok", message), true);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
        nuvia::paint_circle(ui.painter(), r.center(), 8.5 * pop_s, nuvia::LIME_BLOOM, nuvia::INK, 1.4, Vec2::ZERO, nuvia::INK);
        icon_at(ui, r.center(), icon::CHECK, 11.0 * pop_s, nuvia::INK);
        ui.label(RichText::new(message).font(theme::semibold(12.5)).color(theme::text()));
    });
}

pub fn action_pill(ui: &mut Ui, label: &str, style: PillStyle, busy: bool) -> egui::Response {
    let enabled = ui.is_enabled() && !busy;
    let text = ui.painter().layout_no_wrap(label.to_owned(), theme::bold(13.5), Color32::PLACEHOLDER);
    let spin_w = if busy { 22.0 } else { 0.0 };
    let w = (text.size().x + spin_w + 36.0).max(76.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, BUTTON_MIN_H), if enabled { Sense::click() } else { Sense::hover() });
    let resp = named(resp, label).on_hover_cursor(if enabled {
        egui::CursorIcon::PointingHand
    } else if busy {
        egui::CursorIcon::Progress
    } else {
        egui::CursorIcon::NotAllowed
    });

    let hovered = enabled && resp.hovered();
    let pressed = enabled && resp.is_pointer_button_down_on();
    let h = if enabled { theme::anim_bool(ui.ctx(), resp.id.with("h"), hovered, super::motion::DUR_MICRO) } else { 0.0 };
    let (p_off, s_off) = super::motion::press_offset(
        ui.ctx(),
        resp.id,
        pressed,
        if enabled || busy { nuvia::SHADOW_BUTTON + (nuvia::SHADOW_HOVER - nuvia::SHADOW_BUTTON) * h } else { Vec2::ZERO },
        nuvia::PRESS_OFFSET,
    );
    let draw_rect = rect.translate(p_off);
    let fade = if ui.is_enabled() { 1.0 } else { 0.45 };

    let (fill, fg) = match style {
        PillStyle::Primary => (nuvia::LIME_BLOOM, nuvia::INK),
        PillStyle::Secondary => (nuvia::DREAM_LILAC, nuvia::INK),
        PillStyle::Neutral => (theme::surface_muted(), theme::text()),
        PillStyle::Danger => (nuvia::GOLDEN_BLUSH, nuvia::INK),
    };

    nuvia::paint_pill(
        ui.painter(),
        draw_rect,
        theme::with_alpha(fill, fade),
        theme::with_alpha(nuvia::INK, fade),
        nuvia::BORDER_BUTTON,
        s_off,
        theme::with_alpha(nuvia::INK, fade),
    );
    super::motion::focus_ring_fade(ui.ctx(), resp.id, ui.painter(), draw_rect, draw_rect.height() / 2.0, resp.has_focus(), true);

    let fg = theme::with_alpha(fg, fade);
    if busy {
        let total_w = 16.0 + 8.0 + text.size().x;
        let x0 = draw_rect.center().x - total_w / 2.0;
        let spin_rect = Rect::from_center_size(pos2(x0 + 8.0, draw_rect.center().y), Vec2::splat(16.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(spin_rect));
        child.add(egui::Spinner::new().size(15.0).color(fg));
        ui.painter().galley(pos2(x0 + 24.0, draw_rect.center().y - text.size().y / 2.0), text, fg);
    } else {
        ui.painter().galley(draw_rect.center() - text.size() / 2.0, text, fg);
    }
    resp
}

/// On/Off toggle pill: always displays "On" or "Off" text alongside the knob.
pub fn toggle_pill(ui: &mut Ui, on: &mut bool, name: &str) -> egui::Response {
    let enabled = ui.is_enabled();
    let (rect, mut resp) = ui.allocate_exact_size(vec2(86.0, BUTTON_MIN_H), if enabled { Sense::click() } else { Sense::hover() });
    if enabled && resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let value = *on;
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, value, name));
    let resp = resp.on_hover_cursor(if enabled { egui::CursorIcon::PointingHand } else { egui::CursorIcon::NotAllowed });

    let hovered = enabled && resp.hovered();
    let pressed = enabled && resp.is_pointer_button_down_on();
    let h = if enabled { theme::anim_bool(ui.ctx(), resp.id.with("h"), hovered, super::motion::DUR_MICRO) } else { 0.0 };
    let (p_off, s_off) = super::motion::press_offset(
        ui.ctx(),
        resp.id,
        pressed,
        if enabled { nuvia::SHADOW_BUTTON + (nuvia::SHADOW_HOVER - nuvia::SHADOW_BUTTON) * h } else { Vec2::ZERO },
        nuvia::PRESS_OFFSET,
    );
    let draw_rect = rect.translate(p_off);
    let fade = if enabled { 1.0 } else { 0.45 };

    let t = theme::anim_bool(ui.ctx(), resp.id.with("t"), value, 0.16);
    let bg = theme::lerp_color(theme::surface_muted(), nuvia::LIME_BLOOM, t);
    let ink = theme::with_alpha(nuvia::INK, fade);

    nuvia::paint_pill(ui.painter(), draw_rect, theme::with_alpha(bg, fade), ink, nuvia::BORDER_BUTTON, s_off, ink);
    super::motion::focus_ring_fade(ui.ctx(), resp.id, ui.painter(), draw_rect, draw_rect.height() / 2.0, resp.has_focus(), true);

    let knob_r = 13.0;
    let knob_x = egui::lerp((draw_rect.left() + 20.0)..=(draw_rect.right() - 20.0), t);
    let knob = pos2(knob_x, draw_rect.center().y);
    let knob_fill = if value { nuvia::SURFACE } else { theme::surface_fill() };
    ui.painter().circle_filled(knob, knob_r, theme::with_alpha(knob_fill, fade));
    ui.painter().circle_stroke(knob, knob_r, Stroke::new(1.6, ink));

    let (txt, txt_x, txt_col) = if value {
        ("On", draw_rect.left() + 28.0, nuvia::INK)
    } else {
        ("Off", draw_rect.right() - 27.0, theme::text())
    };
    ui.painter().text(pos2(txt_x, draw_rect.center().y), Align2::CENTER_CENTER, txt, theme::bold(13.0), theme::with_alpha(txt_col, fade));
    resp
}

pub fn segmented<T: Copy + PartialEq>(
    ui: &mut Ui,
    current: &mut T,
    options: &[(T, &str)],
    name: &str,
) -> bool {
    let enabled = ui.is_enabled();
    let mut changed = false;
    let fade = if enabled { 1.0 } else { 0.45 };
    let ink = theme::with_alpha(nuvia::INK, fade);

    egui::Frame::new()
        .fill(theme::with_alpha(theme::surface_muted(), fade))
        .stroke(Stroke::new(nuvia::BORDER_BUTTON, ink))
        .corner_radius((BUTTON_MIN_H / 2.0) as u8)
        .inner_margin(egui::Margin::same(4))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                for &(val, label) in options {
                    let active = *current == val;
                    let galley = ui.painter().layout_no_wrap(label.to_owned(), theme::bold(13.0), Color32::PLACEHOLDER);
                    let w = (galley.size().x + 24.0).max(56.0);
                    let h = BUTTON_MIN_H - 8.0;
                    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), if enabled { Sense::click() } else { Sense::hover() });
                    let resp = named(resp, &format!("{name}: {label}")).on_hover_cursor(if enabled {
                        egui::CursorIcon::PointingHand
                    } else {
                        egui::CursorIcon::NotAllowed
                    });
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, enabled, active, label));

                    let hovered = enabled && resp.hovered();
                    let pressed = enabled && resp.is_pointer_button_down_on();
                    let ht = if enabled { theme::anim_bool(ui.ctx(), resp.id.with("h"), hovered, super::motion::DUR_MICRO) } else { 0.0 };
                    let at = theme::anim_bool(ui.ctx(), resp.id.with("a"), active, super::motion::DUR_COMPONENT);
                    let (p_off, s_off) = super::motion::press_offset(ui.ctx(), resp.id, pressed, vec2(1.8 * at, 1.8 * at), vec2(1.0, 1.0));
                    let draw_rect = rect.translate(p_off);

                    if ht > 0.01 && at < 0.99 {
                        ui.painter().rect_filled(draw_rect, draw_rect.height() / 2.0, theme::with_alpha(nuvia::DREAM_LILAC, 0.28 * ht * (1.0 - at)));
                    }
                    if at > 0.01 {
                        nuvia::paint_pill(ui.painter(), draw_rect, theme::with_alpha(nuvia::LIME_BLOOM, fade * at), theme::with_alpha(nuvia::INK, fade * at), 1.6, s_off, theme::with_alpha(nuvia::INK, fade * at));
                    }
                    super::motion::focus_ring_fade(ui.ctx(), resp.id, ui.painter(), draw_rect, draw_rect.height() / 2.0, resp.has_focus(), true);
                    let fg = theme::lerp_color(theme::text(), nuvia::INK, at);
                    ui.painter().galley(draw_rect.center() - galley.size() / 2.0, galley, theme::with_alpha(fg, fade));
                    if enabled && resp.clicked() && !active {
                        *current = val;
                        changed = true;
                    }
                }
            });
        });
    changed
}

pub fn stepper(
    ui: &mut Ui,
    value_text: &str,
    can_dec: bool,
    can_inc: bool,
    dec_tip: &str,
    inc_tip: &str,
) -> i8 {
    let mut delta = 0i8;
    let enabled = ui.is_enabled();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let rtl = ui.layout().main_dir() == egui::Direction::RightToLeft;
        let draw_btn = |ui: &mut Ui, glyph: &str, tip: &str, active: bool| -> bool {
            let ok = enabled && active;
            let (rect, resp) = ui.allocate_exact_size(Vec2::splat(BUTTON_MIN_H), if ok { Sense::click() } else { Sense::hover() });
            let resp = named(resp, tip).on_hover_text(tip).on_hover_cursor(if ok {
                egui::CursorIcon::PointingHand
            } else {
                egui::CursorIcon::NotAllowed
            });
            let ht = if ok { theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), super::motion::DUR_MICRO) } else { 0.0 };
            let (p_off, s_off) = super::motion::press_offset(
                ui.ctx(),
                resp.id,
                ok && resp.is_pointer_button_down_on(),
                if ok { nuvia::SHADOW_BUTTON + (nuvia::SHADOW_HOVER - nuvia::SHADOW_BUTTON) * ht } else { Vec2::ZERO },
                nuvia::PRESS_OFFSET,
            );
            let draw_rect = rect.translate(p_off);
            let fade = if ok { 1.0 } else { 0.45 };
            let fill = theme::lerp_color(theme::surface_muted(), nuvia::DREAM_LILAC, ht);
            let fg = theme::lerp_color(theme::text(), nuvia::INK, ht);
            nuvia::paint_pill(
                ui.painter(),
                draw_rect,
                theme::with_alpha(fill, fade),
                theme::with_alpha(nuvia::INK, fade),
                nuvia::BORDER_BUTTON,
                s_off,
                theme::with_alpha(nuvia::INK, fade),
            );
            super::motion::focus_ring_fade(ui.ctx(), resp.id, ui.painter(), draw_rect, draw_rect.height() / 2.0, resp.has_focus(), true);
            ui.painter().text(draw_rect.center(), Align2::CENTER_CENTER, glyph, theme::bold(17.0), theme::with_alpha(fg, fade));
            ok && resp.clicked()
        };

        if rtl {
            if draw_btn(ui, "+", inc_tip, can_inc) {
                delta = 1;
            }
            let (val_rect, _) = ui.allocate_exact_size(vec2(64.0, BUTTON_MIN_H), Sense::hover());
            ui.painter().text(val_rect.center(), Align2::CENTER_CENTER, value_text, theme::bold(14.0), theme::text());
            if draw_btn(ui, "-", dec_tip, can_dec) {
                delta = -1;
            }
        } else {
            if draw_btn(ui, "-", dec_tip, can_dec) {
                delta = -1;
            }
            let (val_rect, _) = ui.allocate_exact_size(vec2(64.0, BUTTON_MIN_H), Sense::hover());
            ui.painter().text(val_rect.center(), Align2::CENTER_CENTER, value_text, theme::bold(14.0), theme::text());
            if draw_btn(ui, "+", inc_tip, can_inc) {
                delta = 1;
            }
        }
    });
    delta
}

pub fn slider_row(
    ui: &mut Ui,
    label: &str,
    value: &mut u32,
    range: RangeInclusive<u32>,
    suffix: &str,
) -> egui::Response {
    let (lo, hi) = (*range.start(), *range.end());
    let enabled = ui.is_enabled();
    let fade = if enabled { 1.0 } else { 0.45 };
    let ink = theme::with_alpha(nuvia::INK, fade);

    ui.vertical(|ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(label).font(theme::bold(14.0)).color(theme::with_alpha(theme::text(), fade)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let badge = format!("{value}{suffix}");
                let g = ui.painter().layout_no_wrap(badge, theme::bold(13.0), nuvia::INK);
                let (r, _) = ui.allocate_exact_size(vec2(g.size().x + 20.0, 28.0), Sense::hover());
                nuvia::paint_pill(ui.painter(), r, theme::with_alpha(nuvia::LIME_BLOOM, fade), ink, 1.5, vec2(1.5, 1.5), ink);
                ui.painter().galley(r.center() - g.size() / 2.0, g, theme::with_alpha(nuvia::INK, fade));
            });
        });
        ui.add_space(6.0);
        let w = ui.available_width();
        let (rect, mut resp) = ui.allocate_exact_size(vec2(w, BUTTON_MIN_H), if enabled { Sense::click_and_drag() } else { Sense::hover() });
        let track = Rect::from_center_size(rect.center(), vec2((rect.width() - 28.0).max(40.0), 10.0));
        let old = *value;

        if enabled {
            if let Some(p) = resp.interact_pointer_pos()
                && (resp.dragged() || resp.clicked())
            {
                let t = ((p.x - track.left()) / track.width()).clamp(0.0, 1.0);
                *value = (lo as f32 + t * (hi - lo) as f32).round() as u32;
            }
            if resp.has_focus() {
                ui.input_mut(|i| {
                    if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight) || i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
                        *value = (*value + 1).min(hi);
                    }
                    if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft) || i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) {
                        *value = value.saturating_sub(1).max(lo);
                    }
                });
            }
        }
        if *value != old {
            resp.mark_changed();
        }
        let val = (*value).clamp(lo, hi);
        resp.widget_info(|| egui::WidgetInfo::slider(enabled, val as f64, label));
        let resp = resp.on_hover_cursor(if enabled { egui::CursorIcon::PointingHand } else { egui::CursorIcon::NotAllowed });

        let span = (hi - lo).max(1) as f32;
        let t = (val - lo) as f32 / span;
        let knob_x = egui::lerp(track.left()..=track.right(), t);
        let knob = pos2(knob_x, track.center().y);

        ui.painter().rect_filled(track, 5.0, theme::with_alpha(theme::surface_muted(), fade));
        ui.painter().rect_filled(Rect::from_min_max(track.min, pos2(knob_x, track.max.y)), 5.0, theme::with_alpha(nuvia::LIME_BLOOM, fade));
        ui.painter().rect_stroke(track, 5.0, Stroke::new(1.5, ink), egui::StrokeKind::Inside);

        let pressed = enabled && resp.is_pointer_button_down_on();
        let hovered = enabled && resp.hovered();
        let kh = if enabled { theme::anim_bool(ui.ctx(), resp.id.with("kh"), hovered || pressed, super::motion::DUR_MICRO) } else { 0.0 };
        let (p_off, s_off) = super::motion::press_offset(
            ui.ctx(),
            resp.id,
            pressed,
            if enabled { nuvia::SHADOW_BUTTON + (nuvia::SHADOW_HOVER - nuvia::SHADOW_BUTTON) * kh } else { Vec2::ZERO },
            nuvia::PRESS_OFFSET,
        );
        let knob_pos = knob + p_off;
        let knob_r = 11.0 + if super::motion::decorative_enabled() { 1.2 * kh } else { 0.0 };
        nuvia::paint_circle(ui.painter(), knob_pos, knob_r, theme::with_alpha(nuvia::SURFACE, fade), ink, 1.8, s_off, ink);
        super::motion::focus_ring_fade(ui.ctx(), resp.id, ui.painter(), rect, 12.0, resp.has_focus(), true);

        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{lo}{suffix}")).font(theme::regular(12.0)).color(theme::text_dim()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(format!("{hi}{suffix}")).font(theme::regular(12.0)).color(theme::text_dim()));
            });
        });
        resp
    }).inner
}

pub fn advanced_section(
    ui: &mut Ui,
    _id: &str,
    title: &str,
    open: &mut bool,
    body: impl FnOnce(&mut Ui),
) {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, BUTTON_MIN_H), Sense::click());
    let resp = named(resp, title).on_hover_cursor(egui::CursorIcon::PointingHand);
    let hovered = resp.hovered();
    let pressed = resp.is_pointer_button_down_on();
    let ht = theme::anim_bool(ui.ctx(), resp.id.with("h"), hovered, super::motion::DUR_MICRO);
    let ot = theme::anim_bool(ui.ctx(), resp.id.with("o"), *open, super::motion::DUR_COMPONENT);
    let (p_off, s_off) = super::motion::press_offset(ui.ctx(), resp.id, pressed, nuvia::SHADOW_BUTTON + (nuvia::SHADOW_HOVER - nuvia::SHADOW_BUTTON) * ht, nuvia::PRESS_OFFSET);
    let draw_rect = rect.translate(p_off);

    let fill = theme::lerp_color(theme::surface_fill(), nuvia::DREAM_LILAC, ot);
    let fg = theme::lerp_color(theme::text(), nuvia::INK, ot);
    nuvia::paint_card(ui.painter(), draw_rect, nuvia::RADIUS_SIDEBAR_ITEM, fill, nuvia::INK, nuvia::BORDER_BUTTON, s_off, nuvia::INK);
    super::motion::focus_ring_fade(ui.ctx(), resp.id, ui.painter(), draw_rect, nuvia::RADIUS_SIDEBAR_ITEM, resp.has_focus(), true);

    ui.painter().text(pos2(draw_rect.left() + 18.0, draw_rect.center().y), Align2::LEFT_CENTER, title, theme::bold(14.5), fg);
    let glyph = if *open { icon::CHEVRON_UP } else { icon::CHEVRON_DOWN };
    icon_at(ui, pos2(draw_rect.right() - 20.0, draw_rect.center().y), glyph, 16.0, fg);

    if resp.clicked() {
        *open = !*open;
    }
    super::motion::fade_block(ui, resp.id.with("body"), *open, |ui| {
        ui.add_space(12.0);
        settings_card(ui, None, body);
    });
}

pub fn status_text(
    ui: &mut Ui,
    label: &str,
    detail: Option<&str>,
    badge: &str,
    tone: StatusTone,
) {
    let w = ui.available_width();
    let (badge_fill, badge_fg) = match tone {
        StatusTone::Info => (nuvia::SKY_DRIFT, nuvia::INK),
        StatusTone::Success => (nuvia::LIME_BLOOM, nuvia::INK),
    };
    let badge_g = ui.painter().layout_no_wrap(badge.to_owned(), theme::bold(12.5), badge_fg);
    let badge_w = badge_g.size().x + 22.0;

    egui::Frame::new()
        .fill(theme::surface_muted())
        .stroke(Stroke::new(1.5, nuvia::INK))
        .corner_radius(14)
        .inner_margin(egui::Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_width((w - 32.0).max(120.0));
            ui.horizontal(|ui| {
                let text_w = (ui.available_width() - badge_w - 16.0).max(120.0);
                ui.vertical(|ui| {
                    ui.set_width(text_w);
                    ui.label(RichText::new(label).font(theme::bold(14.0)).color(theme::text()));
                    if let Some(d) = detail {
                        ui.add_space(2.0);
                        let g = widgets::galley_wrapped(ui, d, theme::regular(12.5), theme::text_dim(), text_w, 4);
                        ui.label(g);
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(badge_w, 28.0), Sense::hover());
                    nuvia::paint_pill(ui.painter(), r, badge_fill, nuvia::INK, 1.4, vec2(1.5, 1.5), nuvia::INK);
                    ui.painter().galley(r.center() - badge_g.size() / 2.0, badge_g, badge_fg);
                });
            });
        });
}

fn dropdown_button(ui: &mut Ui, value: &str, width: f32, name: &str) -> egui::Response {
    let enabled = ui.is_enabled();
    let (rect, resp) = ui.allocate_exact_size(vec2(width, BUTTON_MIN_H), if enabled { Sense::click() } else { Sense::hover() });
    let resp = named(resp, name).on_hover_cursor(if enabled { egui::CursorIcon::PointingHand } else { egui::CursorIcon::NotAllowed });
    let open = enabled && egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&resp));
    let hovered = enabled && (resp.hovered() || open);
    let pressed = enabled && resp.is_pointer_button_down_on();
    let ht = if enabled { theme::anim_bool(ui.ctx(), resp.id.with("h"), hovered, super::motion::DUR_MICRO) } else { 0.0 };
    let (p_off, s_off) = super::motion::press_offset(
        ui.ctx(),
        resp.id,
        pressed,
        if enabled { nuvia::SHADOW_BUTTON + (nuvia::SHADOW_HOVER - nuvia::SHADOW_BUTTON) * ht } else { Vec2::ZERO },
        nuvia::PRESS_OFFSET,
    );
    let draw = rect.translate(p_off);
    let fade = if enabled { 1.0 } else { 0.45 };
    let fill = theme::lerp_color(theme::surface_muted(), nuvia::DREAM_LILAC, ht);
    let fg = theme::lerp_color(theme::text(), nuvia::INK, ht);
    nuvia::paint_pill(ui.painter(), draw, theme::with_alpha(fill, fade), theme::with_alpha(nuvia::INK, fade), nuvia::BORDER_BUTTON, s_off, theme::with_alpha(nuvia::INK, fade));
    super::motion::focus_ring_fade(ui.ctx(), resp.id, ui.painter(), draw, draw.height() / 2.0, resp.has_focus(), true);
    widgets::text_at(ui, pos2(draw.left() + 16.0, draw.center().y - 9.0), value, theme::semibold(14.0), theme::with_alpha(fg, fade), draw.width() - 48.0);
    let glyph = if open { icon::CHEVRON_UP } else { icon::CHEVRON_DOWN };
    icon_at(ui, pos2(draw.right() - 20.0, draw.center().y), glyph, 15.0, theme::with_alpha(fg, fade));
    resp
}

fn keycap(ui: &Ui, right: Pos2, key: &str) -> f32 {
    let g = widgets::galley(ui, key, theme::semibold(12.0), theme::text(), 200.0);
    let size = vec2((g.size().x + 16.0).max(30.0), 26.0);
    let rect = Rect::from_min_size(pos2(right.x - size.x, right.y - size.y / 2.0), size);
    nuvia::paint_card(ui.painter(), rect, 7.0, theme::surface_muted(), nuvia::INK, 1.4, vec2(1.5, 1.5), nuvia::INK);
    ui.painter().galley(rect.center() - g.size() / 2.0, g, theme::text());
    rect.left()
}

// ------------------------------------------------------------------ tests

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_aliases_match_expected_categories() {
        let m = search_matches("nyambung");
        assert!(m.iter().any(|e| e.id == "pb_transition" && e.category == Category::Playback));
        let m = search_matches("transisi pintar");
        assert!(m.iter().any(|e| e.id == "pb_transition" && e.category == Category::Playback));
        let m = search_matches("suara");
        assert!(m.iter().any(|e| e.id == "au_output_device" && e.category == Category::Audio));
        let m = search_matches("lirik");
        assert!(m.iter().any(|e| e.category == Category::Lyrics));
        assert!(search_matches("zzz_nonexistent_xyz").is_empty());
    }

    #[test]
    fn transition_mode_maps_existing_keys_without_new_keys() {
        assert_eq!(current_transition_mode(false, false, 5), TransitionMode::Off);
        assert_eq!(current_transition_mode(false, true, 0), TransitionMode::Off);
        assert_eq!(current_transition_mode(false, true, 5), TransitionMode::Crossfade);
        assert_eq!(current_transition_mode(true, false, 0), TransitionMode::Automix);
        assert_eq!(current_transition_mode(true, true, 5), TransitionMode::Automix);
    }
}
