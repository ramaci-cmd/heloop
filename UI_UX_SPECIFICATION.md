# notMusic: Spotify Edition — UI/UX & Responsive Interaction Specification

## 1. Design Philosophy: Content-First Immersion

The user interface of notMusic is designed around three foundational principles:
1. **The Artwork is the Hero:** Surfaces are dominated by album artwork palettes with dynamic color extraction, soft blur backdrops, and crisp typographic hierarchy.
2. **Zero Distraction:** Unnecessary navigation chrome, banners, algorithm carousels, and social feeds are removed in favor of direct music access.
3. **Fluid Microinteractions:** Every click, tap, seekbar drag, and panel transition responds with immediate kinetic feedback.

---

## 2. Adaptive Layouts & Screen Classes

The UI dynamically adapts to the runtime screen bounds:

| Screen Class | Viewport Width | Layout Adaptations |
|---|---|---|
| Compact Mobile (Phones) | $< 600\text{ dp}$ | Bottom navigation bar ($62\text{ px}$ height), full-screen modal now-playing sheet, punch-hole safe insets. |
| Medium (Foldables & Small Tablets) | $600\text{ dp} - 900\text{ dp}$ | Dual-pane navigation, split Now Playing and Queue sidebars. |
| Expanded (Desktop & Large Tablets) | $> 900\text{ dp}$ | Persistent collapsable left sidebar, bottom horizontal persistent player bar, multi-column search/library grids. |

---

## 3. Power-Aware Frame Pacing (Battery Preservation)

To ensure Android devices maintain optimal battery life while preserving smooth interaction:
- **Low (Battery Saver):** $15\text{ FPS}$ when music is playing, slowing to $0.25\text{ FPS}$ (4-second repaint) when idle or minimized in background.
- **Medium (Balanced Default):** $30\text{ FPS}$ active now-playing animations, $66\text{ ms}$ on standard browsing pages.
- **High (Performance):** Fluid $60\text{ FPS}$ rendering for synchronized karaoke lyrics and real-time spectrum equalizers.
