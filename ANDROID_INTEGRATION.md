# notMusic: Spotify Edition — Android Integration & Technical Specifications

## 1. Android Architecture & Platform Compliance

notMusic is engineered to meet Google Play Android app standards, targeting **API Level 34 (Android 14)** with minimum compatibility reaching **API Level 26 (Android 8.0 Oreo)**.

### 1.1 Process & Threading Topology
1. **Main Process (`com.notmusic.app`):** Runs the Android `NativeActivity` which hosts the native shared library `libnotmusic.so`.
2. **Audio/Media Foreground Service (`MediaPlaybackService`):** Runs within the main application process with elevated priority, holding foreground service notification privileges under `ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK`.
3. **Rust Multi-Threaded Tokio Worker Pool:** Runs independently in native POSIX threads, completely decoupled from Android's main UI Looper, preventing any frame jank or Application Not Responding (ANR) errors.

---

## 2. JNI Interface Specification (`src/media.rs` $\leftrightarrow$ `NativeBridge.java`)

### 2.1 Native C Exports (Rust $\to$ Java Calls)
| Function Signature | Source File | Description |
|---|---|---|
| `Java_com_notmusic_app_NativeBridge_onMediaCommand` | `src/media.rs` | Dispatches hardware key and notification transport commands into the UI channel. |
| `Java_com_notmusic_app_NativeBridge_onAuthCallback` | `src/media.rs` | Receives authorization deep link parameters (`code`, `state`) from `AuthCallbackActivity`. |

### 2.2 Java Native Bridge Invocations (Java $\to$ Rust Calls)
| Method | Target | Description |
|---|---|---|
| `startPlaybackService(Context)` | `NativeBridge.java` | Starts the foreground media service. |
| `updatePlaybackState(boolean isPlaying, long positionMs)` | `NativeBridge.java` | Synchronizes playback state with Android `MediaSession`. |
| `updateMetadata(String title, String artist, String album, String coverUrl, int durationSecs)` | `NativeBridge.java` | Updates system lockscreen and notification media metadata. |
| `startSpotifyAuth(String authUrl)` | `NativeBridge.java` | Launches Chrome Custom Tabs or device default browser for OAuth login. |
| `isSpotifyInstalled()` | `NativeBridge.java` | Queries `PackageManager` to check if `com.spotify.music` is installed. |

---

## 3. Deep Link & Intent Configuration

To capture the OAuth 2.0 PKCE redirection without relaunching or interrupting the running OpenGL/Vulkan `NativeActivity`, a dedicated trampoline activity `AuthCallbackActivity` is configured:

```xml
<activity
    android:name=".AuthCallbackActivity"
    android:exported="true"
    android:noHistory="true"
    android:excludeFromRecents="true"
    android:theme="@android:style/Theme.Translucent.NoTitleBar">
    <intent-filter>
        <action android:name="android.intent.action.VIEW" />
        <category android:name="android.intent.category.DEFAULT" />
        <category android:name="android.intent.category.BROWSABLE" />
        <data
            android:scheme="notmusic"
            android:host="callback" />
    </intent-filter>
</activity>
```

When `notmusic://callback?code=...&state=...` fires:
1. `AuthCallbackActivity.onCreate()` captures URI parameters.
2. Calls `NativeBridge.onAuthCallback(code, state, error)`.
3. Immediately calls `finish()` to return focus cleanly to the user's running session.
