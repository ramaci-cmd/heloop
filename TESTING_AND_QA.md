# notMusic: Spotify Edition — Testing, Verification & QA Specification

## 1. Automated Test Suites & Baseline Coverage

All tests are verified under standard Rust unit test suites via:
```bash
cargo test --lib --manifest-path NotMusic/Cargo.toml
```

### 1.1 Verification Results (Latest Execution)
- **Total Tests Passed:** 161 passed
- **Failures:** 0 failed
- **Ignored:** 25 ignored (heavy network integration live suites requiring active user tokens)
- **Build Warnings Resolved:** Zero compiler errors; all deprecation warnings identified and isolated.

---

## 2. Test Matrix by Subsystem

| Subsystem | Test Scope | Verification Mechanism | Status |
|---|---|---|---|
| Spotify Domain Models | Serde deserialization of Track, Album, Artist, Playlist, Paging | Unit test with fixture payloads | PASS |
| OAuth 2.0 PKCE | Verifier generation, SHA-256 challenge matching RFC 7636, callback URL parsing | Cryptographic assertion tests | PASS |
| Playback State Monitor | Lock-free atomic synchronization across UI render thread | Concurrency stress test | PASS |
| UI State & Virtual Scrolling | Grid layout measurements and memory retention | Shelf scroll unit tests | PASS |
| Audio Engine Buffers | Ring buffer boundaries, crossfade ramps, and memory stability | Audio unit tests | PASS |

---

## 3. Manual Device Validation Protocol (Android)

1. **Authentication Flow:**
   - Launch app -> Settings -> Account -> Connect Spotify.
   - Verify Custom Tabs launch accounts.spotify.com.
   - Authorize -> Verify redirect to `notmusic://callback` -> Verify token capture and UI toast "Signed in to Spotify".
2. **Audio Focus & Headphone Disconnect:**
   - Play music -> Unplug headphones -> Verify instant pause via `ACTION_AUDIO_BECOMING_NOISY`.
   - Initiate phone call -> Verify playback pauses -> End call -> Verify playback resumes cleanly.
3. **Background Survival:**
   - Start playback -> Lock screen -> Verify lockscreen controls present with active seekbar.
   - Leave phone locked for 30 minutes -> Verify no Doze mode process termination.
