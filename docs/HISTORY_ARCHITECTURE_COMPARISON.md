# Listening History Architecture Comparison & Technical Review

> **Document Type:** Neutral Architecture Comparison & Technical Specification  
> **Project:** `heloop` (Native Rust Music Player)  
> **Scope:** Listening history tracking, full-vs-partial play classification, accidental-skip filtering (`<= 3s`), monthly listening reports, cross-platform API analysis (YouTube Music & Spotify), and Hybrid synchronization.

---

## Table of Contents

1. [Context & Functional Requirements](#1-context--functional-requirements)
2. [Current Codebase Inventory](#2-current-codebase-inventory)
3. [Comprehensive Comparison Matrix](#3-comprehensive-comparison-matrix)
4. [Option A: Full Local Tracking (`heloop` Only)](#4-option-a-full-local-tracking-heloop-only)
5. [Option B: Remote Platform APIs Only (YouTube Music & Spotify)](#5-option-b-remote-platform-apis-only-youtube-music--spotify)
6. [Option C: Hybrid Architecture (Local Primary + Optional Remote Sync)](#6-option-c-hybrid-architecture-local-primary--optional-remote-sync)
7. [Exploratory Features Compatibility](#7-exploratory-features-compatibility)
8. [Edge Cases, Failure Modes & Mitigations](#8-edge-cases-failure-modes--mitigations)
9. [Privacy, Security & Storage Footprint](#9-privacy-security--storage-footprint)
10. [Verification & QA Checklist for Reviewers](#10-verification--qa-checklist-for-reviewers)
11. [Neutral Decision Framework](#11-neutral-decision-framework)

---

## 1. Context & Functional Requirements

A music player's listening history can serve two very different purposes:
1. **Simple Recall ("What did I play recently?")** — a flat list of recent tracks.
2. **Accurate Listening Analytics ("How did I listen?")** — distinguishing completed listens from skips, measuring exact listening time, and producing monthly reports.

This document evaluates architectural options against the following concrete requirements:

| ID | Requirement | Description |
| :--- | :--- | :--- |
| **REQ-1** | **Full Play Counting (`1`)** | A track that finishes playing naturally counts as `1` full play (`completed = true`). Seeking straight to the end without listening to the bulk of the track must **not** count as a full play. |
| **REQ-2** | **Partial Play & 3s Grace Period** | Switching/stopping within the first **3 seconds** (`<= 3.0s`) is treated as an accidental tap or instant skip and **ignored** (not recorded, not added to listening time). Listening **> 3 seconds** without finishing records a **partial play** (`completed = false`) with exact minutes/seconds listened. |
| **REQ-3** | **Monthly Listening Report** | Monthly aggregation (local timezone) showing total listening time, full-play count, partial-play count, active days, and top tracks/artists. |
| **REQ-4** | **Advanced Insights & Utility** | Skip-rate/boredom detection for recommendations, completion-rate rankings (*True Favorites*), long-track resume (`>= 8 min`), daily streaks, peak listening hours, Top-20 playlist generation, and CSV/JSON export. |

---

## 2. Current Codebase Inventory

The following modules in `heloop` are directly involved in playback, persistence, recommendations, and history UI:

| File | Key Symbols & Role |
| :--- | :--- |
| [local_data.rs](file:///c:/Users/Elang/Documents/kumpulan%20projek/heloop/src/local_data.rs) | `LocalMusicStore`, `LocalMusicData`, `ListeningRecord`, `ListenTracker`, `TrackMeta`, `MonthlyReport`, `monthly_report()`, `available_months()`, `track_skip_penalties()`, `export_history_json()`, `export_history_csv()`. |
| [ytm.rs](file:///c:/Users/Elang/Documents/kumpulan%20projek/heloop/src/ytm.rs) | `ytm::history(api)` — calls YouTube Music `browse` (`FEmusic_history`) and returns deduplicated `Vec<Track>`. |
| [client.rs](file:///c:/Users/Elang/Documents/kumpulan%20projek/heloop/src/spotify/client.rs) | Spotify Web API client (`SpotifyTrack`, playback/library endpoints; does **not** currently implement `recently-played`). |
| [auth.rs](file:///c:/Users/Elang/Documents/kumpulan%20projek/heloop/src/spotify/auth.rs) | Spotify PKCE OAuth flow and scopes. |
| [recommendation.rs](file:///c:/Users/Elang/Documents/kumpulan%20projek/heloop/src/recommendation.rs) | `analyze_listening_with_signals()` — consumes `LocalMusicData.history` and applies `track_skip_penalties()`. |
| [integrations.rs](file:///c:/Users/Elang/Documents/kumpulan%20projek/heloop/src/ui/integrations.rs) | `sync_local_listen()`, `finish_local_listen()`, `flush_local_listen()`, `record_history_entry()`. |
| [responses.rs](file:///c:/Users/Elang/Documents/kumpulan%20projek/heloop/src/ui/responses.rs) | Handles `AudioEvent::Finished`, `AudioEvent::Ending` (automix), and `AudioEvent::Transitioned` (crossfade/gapless). |
| [playback.rs](file:///c:/Users/Elang/Documents/kumpulan%20projek/heloop/src/ui/playback.rs) | `play_current_at()`, `next()`, `prev()`, `seek_to()`. |
| [actions.rs](file:///c:/Users/Elang/Documents/kumpulan%20projek/heloop/src/ui/actions.rs) | `Action::Play`, `Action::PlayAt(Track, u32)`, `Action::NewPlaylist(Vec<Track>)`. |
| [mod.rs](file:///c:/Users/Elang/Documents/kumpulan%20projek/heloop/src/ui/mod.rs) | `App` state (`local_store`, `local_data`, `listen_tracker`, `history_filter`, `history_source`, `history_month`), `on_exit()` flush. |
| [pages.rs](file:///c:/Users/Elang/Documents/kumpulan%20projek/heloop/src/ui/pages.rs) | `library()`, `history_tab()` — Monthly Report card, Insights drawer, filter chips, virtualized history rows. |

---

## 3. Comprehensive Comparison Matrix

| Criterion | Option A: Full Local (`heloop`) | Option B: Remote APIs Only (YTM + Spotify) | Option C: Hybrid (Local + Remote Sync) |
| :--- | :--- | :--- | :--- |
| **REQ-1: Full Play (`1`)** | ✅ Exact via audio engine events + `>= 50%` active duration check | ❌ Impossible (no completion flag in YTM or Spotify APIs) | ✅ Exact locally; ⚠️ imported plays marked `imported: true` |
| **REQ-2: `<= 3s` Filter & Partial Time** | ✅ Exact (`<= 3.0s` discarded, `> 3.0s` records exact seconds) | ❌ Impossible (YTM logs 1s plays; Spotify drops `< 30s` plays) | ✅ Exact locally; ⚠️ remote `< 30s` partials still invisible on Spotify |
| **REQ-3: Monthly Listening Report** | ✅ Full multi-month local timezone aggregation | ❌ Impossible (YTM has no timestamps; Spotify capped at 50 items) | ✅ Full local report + optional cross-device play count |
| **REQ-4: Skip-Rate / Boredom Detector** | ✅ Full signal (`completed: false` frequency) | ❌ No skip signal available | ✅ Powered by local data |
| **REQ-4: Long-Track Resume** | ✅ Exact `last_position_secs` saved locally | ❌ No playback stop position in history APIs | ✅ Exact for local plays |
| **Cross-Device History (Mobile/Web)** | ❌ `heloop` desktop/app only | ✅ Native to YTM/Spotify cloud accounts | ✅ Available via on-demand or periodic sync |
| **Offline Playback & Local Uploads** | ✅ Works 100% offline & signed out | ❌ Fails offline and ignores local audio files | ✅ Works 100% offline locally |
| **API Rate Limits & Breaking Changes** | ✅ None (zero external calls) | ❌ High exposure (YTM internal browse JSON; Spotify 429s & scopes) | ⚠️ Isolated to optional sync path; core unaffected |
| **Auth / OAuth Scope Burden** | ✅ None | ❌ Requires YTM cookies + Spotify `user-read-recently-played` | ⚠️ Extra scope needed only if user enables Spotify sync |
| **Implementation Complexity** | Low–Medium (self-contained) | Low (for flat list), Impossible (for REQ-1..3) | Medium–High (requires deduplication & dual-accounting UI) |

---

## 4. Option A: Full Local Tracking (`heloop` Only)

### 4.1 Playback Session State Machine

```mermaid
stateDiagram-v2
    [*] --> Idle
    Idle --> Active: "tick(gen > 0, playing=true)"
    Active --> Paused: "playing=false or buffering=true"
    Paused --> Active: "playing=true & !buffering"
    Active --> NaturalEnd: "AudioEvent::Finished / Ending / Transitioned"
    Paused --> ManualFlush: "Skip / Track Switch / prev(>3s) / on_exit"
    Active --> ManualFlush: "Skip / Track Switch / prev(>3s) / on_exit"

    NaturalEnd --> Discarded: "active_secs <= 3.0"
    NaturalEnd --> PartialRecord: "active_secs > 3.0 AND < 50% duration"
    NaturalEnd --> FullRecord: "active_secs > 3.0 AND >= 50% duration"

    ManualFlush --> Discarded: "active_secs <= 3.0"
    ManualFlush --> PartialRecord: "active_secs > 3.0"

    Discarded --> [*]
    PartialRecord --> [*]
    FullRecord --> [*]
```

### 4.2 Data Model & Persistence

Records are stored in `local_music_data.json` under `LocalMusicData.history: Vec<ListeningRecord>` with atomic writes (`LocalMusicStore::save_unlocked` writes to `.json.tmp`, calls `sync_all()`, and atomically swaps via `ReplaceFileW` on Windows or `fs::rename` on Unix):

```rust
pub struct ListeningRecord {
    pub provider: String,           // "ytmusic", "spotify", "local"
    pub track_id: String,
    pub played_at_unix: i64,
    pub listened_seconds: u32,      // exact active listening seconds
    pub completed: bool,            // true = Full (1), false = Partial
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub thumb_url: Option<String>,
    pub duration_secs: Option<u32>,
    pub last_position_secs: Option<u32>, // for Resume on long tracks
    pub after_transition: bool,     // linked to smart crossfade/automix
}
```

### 4.3 Pros & Cons

- **Pros:**
  - Complete ownership of rules (`3.0s` threshold, `50%` anti-seek-spoofing rule, pause/buffering exclusion).
  - Works offline, without login, and across all sources (YouTube Music, Spotify, local uploaded files).
  - Enables rich derived analytics (streaks, peak hours, completion rate, skip penalties, CSV/JSON export).
- **Cons:**
  - Does not capture plays made outside `heloop` (e.g., Spotify iOS/Android app or YouTube Music web).
  - History list is bounded by `MAX_HISTORY = 10_000` (oldest entries are drained when exceeded unless archived).

---

## 5. Option B: Remote Platform APIs Only (YouTube Music & Spotify)

### 5.1 Platform API Realities

#### YouTube Music (`FEmusic_history`)
In `src/ytm.rs`, `ytm::history(api)` queries `browse` with `browseId: "FEmusic_history"`:
- **What it returns:** A list of `Track` structs, deduplicated by video ID (`seen.insert(t.id.clone())`).
- **What it lacks:**
  1. **No timestamps (`played_at`):** Cannot group plays into months (`Jan`, `Feb`, `Nov`, `Dec`).
  2. **No play counts:** Playing a song 25 times in a month still yields 1 entry.
  3. **No duration listened:** Cannot distinguish a 2-second accidental click from a 4-minute full listen.
  4. **No skip filtering:** Every video/track touched enters YTM history immediately.

#### Spotify (`GET /v1/me/player/recently-played`)
Spotify's Web API provides a `recently-played` endpoint (not currently wired in `src/spotify/client.rs`):
- **What it returns:** Up to **50 most recent** `PlayHistoryObject` items containing `track` and `played_at` (ISO-8601 timestamp).
- **What it lacks:**
  1. **Hard 50-item cap:** You cannot paginate back beyond the last 50 tracks. Heavy listeners exceed 50 tracks in 1–2 days, making monthly reporting impossible without continuous background polling.
  2. **30-second black box:** Spotify only records a play after ~30 seconds. Partial plays between `4s` and `29s` are completely lost, so skip-rate detection is blind to quick skips.
  3. **No completion or listened-seconds field:** A track skipped at `0:32` looks identical to a track played until `3:45`.

### 5.2 Why Option B Fails Core Requirements

```mermaid
sequenceDiagram
    participant U as User
    participant P as YTM / Spotify Cloud
    participant H as heloop UI

    U->>P: Plays Track A for 2s (accidental tap)
    Note over P: YTM logs Track A; Spotify ignores (<30s)
    U->>P: Plays Track B for 45s then skips
    Note over P: YTM logs Track B; Spotify logs Track B (no duration)
    H->>P: Fetch history
    P-->>H: [Track B, Track A] (no listened_seconds, no completed flag)
    Note over H: Cannot filter 3s taps, cannot count Full (1) vs Partial, cannot compute monthly listening time
```

### 5.3 Pros & Cons

- **Pros:**
  - Captures plays made on mobile/web outside `heloop`.
  - Requires no local session tracking.
- **Cons:**
  - **Cannot fulfill REQ-1, REQ-2, or REQ-3.**
  - Requires active sign-in and internet connection.
  - Breaks on local file uploads and is vulnerable to upstream API/cookie changes.

---

## 6. Option C: Hybrid Architecture (Local Primary + Optional Remote Sync)

Option C treats **Option A (Local `ListenTracker`) as the primary source of truth** and adds an **optional, non-destructive Remote Sync** layer for users who also listen on mobile/web.

### 6.1 Architecture & Data Separation

```mermaid
flowchart TD
    subgraph LocalEngine["Local Engine (Source of Truth)"]
        LT[ListenTracker] -->|Verified Local Record| Store[(local_music_data.json)]
    end

    subgraph RemoteSync["Optional Remote Sync (Online + Signed In)"]
        YTM[YTM FEmusic_history] --> Dedup[Deduplicator ±60s window]
        SP[Spotify recently-played max 50] --> Dedup
        Dedup -->|"imported: true"| Store
    end

    Store --> Report[Monthly Report]
    Report --> Verified["Verified heloop Time (Exact)"]
    Report --> Imported["Cross-Device Imported Plays (Count Only / Optional)"]
```

### 6.2 Key Design Rules for Hybrid

1. **`imported: bool` flag on `ListeningRecord`:**
   - Local records have `imported: false` -> full precision for `listened_seconds`, `completed`, and `last_position_secs`.
   - Remote-synced records have `imported: true` -> marked clearly in the UI (e.g., `Synced · YTM` or `Synced · Spotify`) so they do not falsely inflate exact listening-time statistics unless the user opts in to estimated durations.
2. **Deduplication:**
   - Before inserting an imported record, check if `(provider, track_id)` already exists within `|local.played_at_unix - remote.played_at_unix| <= 60` seconds.
   - For YTM (which lacks timestamps), only import tracks not already present in recent local history, or keep `YTM Account` as a separate browseable tab (as `heloop` currently does).
3. **OAuth Scope Impact:**
   - Spotify sync requires adding `user-read-recently-played` to `src/spotify/auth.rs` (existing users may need to re-authorize once).

### 6.3 Pros & Cons

- **Pros:**
  - Preserves 100% accuracy of Option A while solving Option A's single-device blind spot.
  - Graceful fallback: if Spotify/YTM APIs fail or user is offline, local history and monthly reports keep working seamlessly.
- **Cons:**
  - Higher engineering and UI complexity (must explain "Verified Local" vs "Imported" to users).
  - Imported plays still cannot distinguish full vs. partial plays or exact seconds listened.

---

## 7. Exploratory Features Compatibility

| Exploratory Feature | Option A (Local) | Option B (Remote Only) | Option C (Hybrid) |
| :--- | :--- | :--- | :--- |
| **Skip-Rate / Boredom Detector** (`recommendation.rs` penalty for `< 35%` completion) | ✅ Full support | ❌ No skip data | ✅ Powered by local plays |
| **True Favorites** (ranked by completion rate %) | ✅ Full support | ❌ No completion data | ✅ Powered by local plays |
| **Resume Long Tracks** (`>= 8m` at `last_position_secs`) | ✅ Full support | ❌ No stop position | ✅ Powered by local plays |
| **Listening Streaks & Peak Hours Persona** | ✅ Full support | ❌ YTM has no timestamps; Spotify capped at 50 | ✅ Full support (local + timestamped Spotify imports) |
| **Monthly Top-20 Playlist Generator** | ✅ Full support | ❌ No play-count ranking | ✅ Full support |
| **Smart Crossfade Feedback** (`after_transition` skip tracking) | ✅ Full support | ❌ No transition context | ✅ Full support |
| **CSV / JSON Export** | ✅ Full support | ⚠️ Limited to last 50 on Spotify | ✅ Full support |

---

## 8. Edge Cases, Failure Modes & Mitigations

| Edge Case | Option A / C Handling | Option B Behavior |
| :--- | :--- | :--- |
| **Accidental tap (`<= 3.0s`)** | Discarded in `ListenTracker::finalize()` — never written to disk. | Logged by YTM; ignored by Spotify (`< 30s`). |
| **Seek straight to last 2s of a song** | `active_secs <= 3.0` -> discarded; if `> 3.0s` but `< 50%` of duration -> recorded as **Partial**, never **Full (`1`)**. | Counted as a normal play if Spotify total session `>= 30s` or YTM triggers play. |
| **Paused / Buffering time** | `active_secs` only increments when `playing && !buffering`; `dt` clamped to `[0.0, 2.0]` per frame so system sleep doesn't spoof listening time. | N/A |
| **App closed mid-song** | `App::on_exit()` calls `listen_tracker.flush()` synchronously before shutdown. | N/A |
| **Crossfade / Automix overlap** | `AudioEvent::Ending` and `AudioEvent::Transitioned` call `finish_local_listen(outgoing_gen)` before advancing `self.generation`. | N/A |
| **`MAX_HISTORY` (10,000) limit** | Oldest records are drained FIFO. *(Future mitigation: persist compact `MonthlySummary` rollups before draining).* | N/A (Spotify hard-caps at 50). |

---

## 9. Privacy, Security & Storage Footprint

- **Option A (Full Local):**
  - All listening data stays on-device (`%APPDATA%\Heloop\local_music_data.json` on Windows).
  - Zero telemetry or external analytics calls.
  - Storage size: ~250–350 bytes per `ListeningRecord` in JSON -> 10,000 records ≈ **2.5–3.5 MB** on disk.
- **Option B / C (Remote APIs):**
  - Requires storing and refreshing OAuth tokens/cookies (`vault.rs` / OS Credential Manager).
  - Subject to third-party platform privacy policies and token revocation.

---

## 10. Verification & QA Checklist for Reviewers

When reviewing or testing the history system, verify:

1. **<= 3s Filter:** Play any track for 2 seconds and click Next -> confirm **0** new entries in `Library → History` and **0s** added to Monthly Report.
2. **Partial Play (> 3s):** Play a track for 15 seconds and click Next -> confirm **1** `Partial` entry (`0:15 / X:XX`) and `+15s` in Monthly Report.
3. **Full Play (`1`):** Let a track finish naturally (both normal end and crossfade/automix) -> confirm **1** `Full (1)` entry.
4. **Seek-to-End Guard:** Start a 3-minute track, seek immediately to `2:50`, let it finish -> confirm it is **not** counted as `Full (1)`.
5. **Signed-Out / Offline Mode:** Sign out and open `Library → History` -> confirm Monthly Report, Insights, Filters, and Export remain functional.
6. **Backward Compatibility:** Load a legacy `local_music_data.json` containing records without `completed` / `title` / `artist` fields -> confirm clean deserialization with `#[serde(default)]`.

---

## 11. Neutral Decision Framework

| If your priority is... | Recommended Option | Rationale |
| :--- | :--- | :--- |
| **Exact analytics, simplicity, offline-first, & privacy** | **Option A (Full Local)** | Meets 100% of REQ-1 through REQ-4 with minimal surface area and zero external API fragility. |
| **Quick "what did I play on my phone" list only** | **Option B (Remote Only)** | Only viable if you abandon full-vs-partial, 3s filtering, listening duration, and monthly reports. |
| **Exact `heloop` analytics + cross-device mobile visibility** | **Option C (Hybrid)** | Keeps Option A's exact engine while optionally syncing Spotify/YTM recent plays with clear `imported` separation. |
