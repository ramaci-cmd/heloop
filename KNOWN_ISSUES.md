# notMusic: Spotify Edition — Known Issues, Technical Limitations & Migration Roadmap

## 1. Known Technical Limitations

1. **Spotify Free vs. Premium Web API Connect Limitations:**
   - Spotify's Web API Connect endpoints (`/v1/me/player/*`) officially require an active Spotify Premium subscription when controlling arbitrary Connect devices.
   - On Android devices with the official Spotify client installed, the Android Spotify App Remote SDK IPC bridge operates for all users regardless of Premium tier.
2. **Offline Audio Playback Restriction:**
   - In accordance with Spotify Developer Terms and DRM requirements, downloading raw encrypted Spotify bitstreams for arbitrary offline playback outside the official Spotify client is strictly prohibited and unsupported.
3. **Desktop Deep Link Handling:**
   - Desktop platforms (Windows, macOS, Linux) require an ephemeral local HTTP loopback server (e.g. `http://127.0.0.1:8989/callback`) or custom protocol registration to capture OAuth redirections automatically.

---

## 2. Deprecation & Cleanup Ledger

| Component | Previous Purpose | Spotify Edition Fate | Reason |
|---|---|---|---|
| `jsc::Solver` / `rquickjs-sys` | YouTube cipher signature deobfuscation | Deprecated | Spotify uses standardized OAuth Bearer tokens; no JS evaluation needed. |
| `innertube.rs` / `ytm.rs` | YouTube Music API scrapers | Subsumed | Replaced by `crate::spotify::client::SpotifyClient`. |
| `hires.rs` / Addons | Lossless FLAC extraction from Qobuz/Tidal | Retained as secondary option | Kept decoupled for local file hi-res matching if desired. |

---

## 3. Future Roadmap

- [x] **Phase 0:** Codebase discovery, architecture audit, dependency mapping, and migration plan.
- [x] **Phase 1:** Typed Spotify domain models and presentation adapters.
- [x] **Phase 2:** OAuth 2.0 PKCE authentication flow and Android deep link callback activity.
- [x] **Phase 3:** High-performance asynchronous Spotify Web API client.
- [x] **Phase 4:** Backend request/response routing and UI state wiring.
- [x] **Phase 5:** Android lifecycle media session integration & foreground service compliance.
- [x] **Phase 6:** Automated test verification (161 unit tests passing cleanly).
- [x] **Phase 7:** Comprehensive documentation suite (`PRD.md`, `SRS.md`, `SYSTEM_ARCHITECTURE.md`, `ANDROID_INTEGRATION.md`, `SPOTIFY_API_MAP.md`, `SECURITY_AND_PRIVACY.md`, `UI_UX_SPECIFICATION.md`, `TESTING_AND_QA.md`, `KNOWN_ISSUES.md`).
- [ ] **Phase 8:** Optional Spotify SDK embedded AAR linking for standalone Android offline cache synchronization.
