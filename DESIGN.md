# DESIGN.md
# UI, UX & Design System Guidelines — notMusic (Spotify Edition)

> This document defines the comprehensive visual identity, user experience,
> design system tokens, component specifications, user flows, and implementation standards.
>
> It serves as the single source of truth for designers, developers, and AI coding agents.

---

# 1. DESIGN OVERVIEW

## 1.1 Purpose
This document establishes unified, comprehensive design standards across the entire application (Desktop and Mobile/Android). All UI development, redesigns, and modifications must strictly adhere to the principles and specifications defined here.

## 1.2 Design Objectives
The application provides an audio playback and library experience that is:
- **Clear**: Information hierarchy is immediate; music content is never obscured by visual clutter.
- **Intuitive**: Users navigate and control playback with zero friction across touch and mouse/keyboard.
- **Consistent**: Components, behaviors, and visual language are identical across views and platforms.
- **Efficient**: Primary actions (search, play, queue, favorite) require minimal steps.
- **Accessible**: Complies with WCAG 2.2 AA standards (contrast, keyboard navigation, touch targets).
- **Maintainable**: Design decisions map directly to centralized design tokens and reusable components.

## 1.3 Core Design Principle
**Simplify the interface, not the functionality.**
Visual simplification must never compromise existing features, audio playback capabilities, or essential metadata. Every UI enhancement must preserve functional completeness while reducing cognitive overhead.

## 1.4 Design Priorities
1. Functional correctness (audio playback, state persistence, streaming fidelity).
2. Information clarity (track info, artist attribution, playback status).
3. User experience (fluid microinteractions, low input latency).
4. Visual consistency (strict design token reuse).
5. Aesthetic refinement (album art immersion, subtle depth).

---

# 2. DESIGN PHILOSOPHY

## 2.1 Design Personality: Content-First Immersion
The visual identity of notMusic is centered around the music:
1. **The Artwork is the Hero**: Surfaces adapt to album artwork palettes using dynamic color extraction, soft blur backdrops, and crisp typographic hierarchy.
2. **Zero Distraction**: Unnecessary banner ads, algorithmic clutter, and social feeds are eliminated in favor of instant audio access.
3. **Fluid Microinteractions**: Every tap, seekbar scrub, and transition responds with immediate, kinetic feedback.

## 2.2 Core Tenets
- **Clarity Over Decoration**: Avoid arbitrary gradients, non-semantic shadows, and gratuitous visual noise.
- **Consistency Over Novelty**: Prefer established OS and media player conventions over idiosyncratic patterns.
- **Hierarchy Over Density**: Use spacing, scale, and contrast to differentiate primary actions from secondary metadata.
- **Functionality Over Minimalism**: Never hide or delete controls just to make an interface look "clean". Employ grouping, progressive disclosure, or contextual menus instead.
- **Predictability Over Surprise**: Transport and navigation controls must produce expected system behavior without exception.

---

# 3. VISUAL DESIGN SYSTEM & DESIGN TOKENS (NUVIA VISUAL IDENTITY)

All visual attributes must reference centralized tokens rather than hardcoded RGB/HEX or arbitrary pixel dimensions.
The visual identity follows the **Full Nuvia Neobrutalism System**: clean pastel surfaces, crisp pitch-black borders, and hard-offset 0-blur drop shadows.

## 3.1 Color System

### Primary Nuvia Palette Tokens
| Token | HEX | RGB | Description & Semantic Role |
|---|---|---|---|
| `color.nuvia.bg` | `#EDEAFB` | `237, 234, 251` | Primary application canvas background (Dreamy Soft Lavender) |
| `color.nuvia.bg.grid` | `#DDD7F5` | `221, 215, 245` | Subtle graph-paper grid lines (30px grid spacing) |
| `color.nuvia.surface` | `#FFFFFF` | `255, 255, 255` | Crisp pure white container, card, and panel surfaces |
| `color.nuvia.surface.muted` | `#F6F4FD` | `246, 244, 253` | Secondary elevated surface, alternate list rows |
| `color.nuvia.ink` | `#121217` | `18, 18, 23` | High-contrast pitch-black text, outlines, borders, and shadows |
| `color.nuvia.ink.dim` | `#545266` | `84, 82, 102` | Secondary text, artists, metadata, timestamps (WCAG AA) |
| `color.nuvia.ink.faint`| `#827D99` | `130, 125, 153`| Muted placeholders, inactive controls, auxiliary labels |

### The 5 Iconic Nuvia Pastel Accent Tokens
Extracted directly from Nuvia design specification:
| Token | Swatch Name | HEX | RGB | Applied Elements |
|---|---|---|---|---|
| `color.nuvia.dream_lilac` | **Dream Lilac** | `#C0B2F7` | `192, 178, 247` | Active navigation tabs, hero badges, secondary action pills |
| `color.nuvia.golden_blush`| **Golden Blush**| `#FFB884` | `255, 184, 132` | Category tiles, warning notices, energetic playlists |
| `color.nuvia.sky_drift` | **Sky Drift** | `#99E2F8` | `153, 226, 248` | Seekbar progress, volume fill, streaming badges, links |
| `color.nuvia.cotton_candy`| **Cotton Candy**| `#FFA4D5` | `255, 164, 213` | Liked songs, favorite hearts, artist tags, sticker accents |
| `color.nuvia.lime_bloom` | **Lime Bloom** | `#D2FF75` | `210, 255, 117` | Primary Play buttons, active toggle highlights, success cues |

### Dark Mode Neobrutalism Counterparts
| Token | HEX | Description |
|---|---|---|
| `color.nuvia.dark.bg` | `#13121A` | Deep midnight canvas |
| `color.nuvia.dark.grid` | `#252233` | Subtle dark violet grid graph lines |
| `color.nuvia.dark.surface`| `#1D1B26` | Dark plum elevated container surface |
| `color.nuvia.dark.text` | `#FAF8FF` | Crisp off-white text |
| `color.nuvia.dark.dim` | `#B3AECC` | Muted lilac secondary text |
| `color.nuvia.dark.border` | `#121217` | Pitch-black brutalist boundary |

## 3.2 Neobrutalist Borders & Hard Shadows

A core signature of Nuvia is structural separation using thick outlines and zero-blur directional drop shadows.

| Level | Border Width | Border Color | Shadow Offset | Shadow Blur | Shadow Color | Applied Components |
|---|---|---|---|---|---|---|
| **Small / Badges** | `1.4px` | `#121217` | `+1.8px, +1.8px` | `0.0px` | `#121217` | Filter chips, sticker tags, status badges |
| **Buttons / Inputs**| `1.8px` | `#121217` | `+2.5px, +2.5px` | `0.0px` | `#121217` | Action pills, search input, transport controls |
| **Media Cards** | `1.8px` | `#121217` | `+3.5px, +3.5px` | `0.0px` | `#121217` | Album cards, playlist cards, genre tiles |
| **Floating Bars** | `2.0px` | `#121217` | `+0.0px, -3.5px` | `0.0px` | `#121217` | Persistent bottom player, mobile bottom dock |
| **Modals / Sheets** | `2.2px` | `#121217` | `+6.0px, +6.0px` | `0.0px` | `#121217` | Confirmation dialogs, playlist picker popups |

### Interaction Physics (Tactile Press-Down)
- **Resting**: Shadow offset is full (`+2.5px, +2.5px`).
- **Hover**: Subtle lift — shadow offset expands to `+3.5px, +3.5px`.
- **Pressed**: Tactile depression — element translates `+2.0px, +2.0px` down-right while shadow offset compresses to `+0.5px, +0.5px`, mimicking a physical mechanical button.

## 3.3 Border Radius Scale (Friendly Neobrutalism)
Nuvia balances bold geometric brutality with soft rounded corners:
| Token | Radius Value | Applied Components |
|---|---|---|
| `radius.card` | `18px` | Album cards, category containers, settings panels |
| `radius.thumb` | `12px` | Track row album thumbnails, queue list items |
| `radius.input` | `14px` - `22px` | Search bar, text entry fields |
| `radius.pill` | `999px` (full) | Primary & secondary action pills, filter chips, transport circles |
| `radius.modal` | `20px` | Confirmation dialogs, context menus, popup sheets |

## 3.6 Responsive Breakpoints & Screen Classes
| Class | Viewport Width | Target Platform | Layout Adaptations |
|---|---|---|---|
| **Compact** | `< 600 dp` | Mobile phones (Android) | Bottom nav bar (62px), full-screen Now Playing modal sheet, single-column lists, minimum 48x48dp touch targets |
| **Medium** | `600 dp - 900 dp` | Tablets, Foldables | Dual-pane navigation, split Now Playing and Queue sidebars |
| **Expanded**| `> 900 dp` | Desktop (Windows, macOS, Linux) | Persistent collapsible left sidebar, bottom horizontal player bar, multi-column media grids |

---

# 4. COMPONENT DESIGN SYSTEM

## 4.1 Component Principles
- **Self-Contained**: Components encapsulate visual presentation and state behaviors.
- **Predictable**: Adheres to standard audio player conventions.
- **Accessible**: Built-in keyboard focus rings, semantic roles, screen-reader compatibility.
- **Resilient States**: Gracefully handles missing artwork, long titles (ellipsis truncation), offline state.

## 4.2 Standard Component Catalog

### Buttons
- **Primary Action Button**: High-emphasis solid fill (`color.primary`). Used for main actions ("Play All", "Shuffle", "Save").
- **Secondary / Outline Button**: Subtle outline (`color.border`) on transparent surface. Used for non-destructive secondary choices.
- **Ghost / Transport Icon Button**: Transparent surface, icon centered. Hover reveals subtle background disc. Used for transport controls (Play/Pause, Skip, Repeat, Shuffle, Like).
- **Destructive Button**: Highlighted with `color.status.danger`. Always paired with a confirmation dialog.

### Text Inputs & Search
- **Search Bar**: Debounced input (300ms), leading search icon, trailing clear ("x") button when non-empty, auto-focus shortcut (`Ctrl+K` / `Cmd+K`).
- **Form Input**: Visible label (`typography.label`), hint placeholder (`color.text.muted`), inline error alert container below input.

### Track & Media Cards
- **Track List Row**:
  - Left: Track index or animated playing indicator / play trigger on hover.
  - Middle: Album thumbnail (36x36 or 48x48), track title (`typography.body-large`), artist name (`typography.body-default`).
  - Right: Album title, date added, duration timestamp (`typography.body-small`), context menu button (`...`).
- **Album / Playlist Card**:
  - Square artwork container with `radius.md` and blur-hash placeholder.
  - Floating circular play button appears on card hover.
  - Two-line title and subtitle with ellipsis truncation.

### Navigation Components
- **Desktop Sidebar**:
  - Fixed left rail, collapsible to compact icon-only mode.
  - Section 1: Main (Home, Search, Your Library).
  - Section 2: Playlists & Liked Songs.
  - Section 3: Settings & Account status.
- **Mobile Bottom Navigation Bar**:
  - Fixed 62px height at bottom of screen.
  - 3–4 items: Home, Search, Library, Settings.
  - Safe area inset padding applied automatically for Android navigation bar / gesture pill.

### Playback Controls & Progress Bar
- **Persistent Player Bar (Desktop)**:
  - Left Pane: Current track artwork, title, artist, heart/favorite toggle.
  - Center Pane: Transport controls (Shuffle, Previous, Play/Pause, Next, Repeat) and smooth seekbar with elapsed and total duration.
  - Right Pane: Volume slider with mute toggle, lyrics toggle, queue drawer button.
- **Seekbar**:
  - Rail height: 4px default, expanding to 6px on hover/scrub.
  - Two progress layers: buffered progress and active playback fill.

### Overlays, Modals & Sheets
- **Center Dialog**: Destructive action confirmation (e.g. "Delete Playlist"). Focus trapped within modal; `Escape` key cancels.
- **Now Playing Fullscreen Sheet (Mobile)**: Expands upward on mini-player tap; includes high-resolution artwork, synced lyrics, full scrubbing controls, and audio route selector.
- **Dropdown & Context Menu**: Positioned relative to trigger element. Closes automatically on outside click or menu item selection.

### Feedback & State Indicators
- **Toast Notifications**: Non-blocking alerts anchored to bottom-right (desktop) or top-center (mobile). Automatically dismiss after 4 seconds; includes optional "Undo" action.
- **Skeleton Loaders**: Dimension-matched pulsating boxes representing text lines and album art during data fetch.
- **Empty States**: Centered friendly icon, descriptive explanation, and a direct call-to-action button (e.g. "Your library is empty — Discover music").

## 4.3 Component State Matrix
All interactive components must explicitly support:
1. `Default`: Resting visual state.
2. `Hover`: Cursor over element (+8% surface lightness or subtle scale).
3. `Focus`: Visible 2px outline with `color.accent` and 2px offset.
4. `Active / Pressed`: Element depressed (-2% scale or darker surface).
5. `Disabled`: 40% opacity, pointer events disabled.
6. `Loading`: Integrated spinner or skeleton placeholder.
7. `Error`: Red highlight border and assistive alert text.
8. `Success`: Confirmation cue (e.g. checkmark icon or green highlight).

---

# 5. UX GUIDELINES & USER FLOWS

## 5.1 Track Search & Instant Playback Flow
```mermaid
flowchart LR
    A[Start: Search Input] --> B[Type Query]
    B --> C[Debounced Instant Results - 300ms]
    C --> D{Select Result}
    D -->|Single Track| E[Immediate Playback + Queue Track]
    D -->|Album / Playlist| F[Open Details Page]
    F --> G[Click Play / Shuffle All]
    G --> E
```
- Query input debounces at 300ms to eliminate redundant network roundtrips.
- Selecting a track immediately begins audio streaming and swaps the player bar into the playing state.

## 5.2 Spotify Account Authentication & Session Recovery
```mermaid
flowchart TD
    A[User clicks 'Connect Spotify'] --> B[Launch Secure OAuth Browser / Custom Tab]
    B --> C{Authorization Result}
    C -->|Success: Auth Code| D[Exchange for Access & Refresh Tokens]
    D --> E[Encrypt & Persist Tokens in Local Secure Vault]
    E --> F[Fetch User Profile & Sync Library]
    F --> G[Display Success Notification + Render Library]
    C -->|User Cancel / Error| H[Display Friendly Error with 'Try Again' Option]
```
- In case of network interruption or token expiration, the client silently attempts refresh token renewal.
- If credentials become invalid, the app preserves cached local metadata and displays an unobtrusive "Reconnect Account" notice.

## 5.3 Queue Management Interaction
- **Desktop**: Queue drawer slides in from the right without covering the main browsing grid. Users can drag-and-drop tracks to reorder, right-click to remove, or click "Clear Queue".
- **Mobile**: Queue is accessed from a tab inside the Now Playing sheet with swipe-to-dismiss track gestures.

## 5.4 Power-Aware Dynamic Frame Pacing
To optimize device battery performance, the rendering loop dynamically paces its framerate:

| Power Profile | Target Framerate | Visual Engine Behavior |
|---|---|---|
| **Battery Saver** | 15 FPS active / 0.25 FPS background | Disables blur backdrop filters and dynamic equalizers; idles redraws when minimized. |
| **Balanced (Default)** | 30 FPS active | Smooth seekbar updates and standard page transitions. |
| **Performance** | 60 FPS fluid | Full-framerate synced karaoke lyrics, real-time spectrum visualizers, fluid drag physics. |

## 5.5 Error Handling & Recovery Rules
1. **Human-Readable Copy**: Replace raw error strings with clear explanations (e.g. *"Unable to stream track — please check your network connection"* instead of *"SocketError 10054"*).
2. **Actionable Next Steps**: Always provide a clear recovery button ("Retry", "Play Next", or "Work Offline").
3. **Form & Search State Preservation**: Never wipe input text upon an error response.

---

# 6. PAGE-SPECIFIC SPECIFICATIONS

## 6.1 Home & Discovery View
- **Header**: Dynamic greeting ("Good evening"), Quick Access chips (Recent playlists).
- **Body**: Horizontally scrollable carousels: "Recently Played", "Made for You", "Jump Back In".
- **Empty State**: Prompt user to search or connect their Spotify library.

## 6.2 Search View
- **Header**: Persistent high-visibility search field with clear action.
- **Top Categories**: Grid of colorful genre/mood tiles when search field is empty.
- **Active Search**: Two-column layout on desktop: Top Result card on left, Songs list on right, followed by Albums and Artists rows below.

## 6.3 Library & Playlist View
- **Header**: Cover collage, playlist title, owner attribution, track count, total duration, action buttons (Play, Shuffle, Edit, Share, Delete).
- **Filter Rail**: Quick search filter for playlist tracks, sort dropdown (Date Added, Title, Artist, Custom).
- **Track Table**: Multi-column list with column headers (Title, Album, Date Added, Duration).

## 6.4 Now Playing Screen (Mobile Modal Sheet)
- **Hero Artwork**: Large square album artwork with rounded corners and drop shadow.
- **Metadata**: Scrolling marquee for long track titles; clickable artist name linking to artist view.
- **Scrubber**: High-precision seekbar with elapsed and remaining timestamps.
- **Controls**: Large circular play/pause button flanked by previous/next, shuffle, and repeat toggles.
- **Bottom Bar**: Lyrics drawer toggle, queue button, output device selector (Bluetooth / Cast).

---

# 7. INTERACTION, MOTION & ACCESSIBILITY

## 7.1 Motion Principles
- **Purposeful**: Motion guides attention (e.g. drawer slide shows spatial context).
- **Snappy**: Standard transition duration: **150ms – 250ms**. Cubic-bezier easing `(0.2, 0.0, 0.0, 1.0)`.
- **Respect Preferences**: Automatically disable non-essential motion when the system `prefers-reduced-motion` flag is set.

## 7.2 Accessibility Standards (WCAG 2.2 AA)
- **Touch Targets**: Minimum **48x48 dp** for all interactive targets on touch screens.
- **Contrast Ratios**: Minimum **4.5:1** for body text and **3:1** for UI components and large text against their backgrounds.
- **Keyboard Navigation**: Full application operable via `Tab`, `Shift+Tab`, `Space`, `Enter`, and Arrow keys. Focus indicator is always visible.
- **Screen Reader Support**: All icon-only buttons carry descriptive labels (e.g. `aria-label="Play"` / accessible tooltip).

---

# 8. IMPLEMENTATION & CODEBASE ARCHITECTURE

## 8.1 Styling & Token Consumption
- All UI colors, spacings, and font sizes must derive from centralized configuration constants (e.g. `src/ui/theme.rs` or token modules).
- Never inline magic numbers or arbitrary hex codes in UI component render functions.

## 8.2 Separation of Concerns
- **UI Presentation Layer (`src/ui/`)**: Pure immediate-mode rendering and event capture.
- **State & Channel Architecture**: UI interacts with the audio engine and Spotify API exclusively via message channels (`crossbeam_channel`).
- **Background Tasks**: Heavy network requests, audio decoding, and caching run asynchronously on Tokio background worker pools.

---

# 9. AI CODING AGENT RULES

This section is **strictly mandatory** for all AI coding agents working on this repository:

## 9.1 Mandatory Pre-Flight Checklist
Before modifying any UI code:
1. Inspect the existing project structure and identify the UI framework (`egui` immediate-mode Rust framework).
2. Trace the component call hierarchy and identify existing state management channels.
3. Review relevant design tokens in this document.
4. Verify the exact scope of the requested change.

## 9.2 Zero Feature Regression (Strict Constraint)
**NEVER remove, disable, or alter existing functionality during visual redesigns.**
- Retain all buttons, shortcuts, callbacks, and context actions.
- If an element looks cluttered, improve its spacing, group it logically, or place it inside a contextual menu — **never delete it**.
- Audio playback, seeking, queue ordering, and cache actions must remain completely intact.

## 9.3 Scope Discipline
- Only modify files directly related to the user's specific request.
- Do not refactor unrelated backend services, audio pipeline decoders, or build scripts during UI tasks.
- Report any architectural dependencies clearly before proceeding.

## 9.4 Post-Change Verification
After implementing UI changes:
- Confirm that the project compiles with no warnings (`cargo check`).
- Verify keyboard focus, component hover/press states, and responsive layout scaling.
- Confirm that no unintended controls or metadata displays were removed.

---

# 10. DESIGN DECISION LOG

| Date | Decision | Rationale | Impact & Affected Modules |
|---|---|---|---|
| 2026-11-15 | Consolidated Master Design Specification | Unified fragmented design notes into a single authoritative `DESIGN.md` covering tokens, components, UX flows, and agent rules. | Entire project UI, documentation, and agent guidelines. |
| 2026-11-15 | Power-Aware Dynamic Frame Pacing | Introduced 15 FPS / 30 FPS / 60 FPS pacing based on device battery state and active playback screen. | Reduces battery usage by up to 45% on mobile while preserving 60 FPS lyrics animations. |
| 2026-11-15 | Content-First Dynamic Palette Immersion | Surfaces are colored dynamically based on album artwork extraction with soft blur backdrops. | UI themes, player bar, now-playing sheet. |
| 2026-11-15 | Standardized 4px Base Spacing Scale | Replaced arbitrary layout offsets with a strict 4px spacing scale (`space.1` through `space.16`). | Grid layouts, list views, modal containers. |

---

# 11. DESIGN DO'S & DON'TS

### DO:
- Rely on established design tokens for all colors, typography, and spacing.
- Preserve 100% of functional capabilities during visual cleanups.
- Ensure all interactive controls have accessible hover, focus, and disabled states.
- Maintain smooth 60 FPS scrolling and frame pacing.
- Test responsive layouts across Compact (<600dp) and Expanded (>900dp) viewports.

### DON'T:
- Hardcode arbitrary hex color codes or magic layout dimensions in component functions.
- Strip out metadata or controls for the sake of artificial "minimalism".
- Introduce complex animations that degrade performance on low-power devices.
- Alter background audio streaming or playback business logic during UI styling passes.

---

# FINAL RULE

**A good design eliminates unnecessary visual clutter, never meaningful functionality.**
The interface must remain understandable, consistent, responsive, and completely functional across all platforms.
