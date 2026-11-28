package com.notmusic.app;

import android.content.Context;
import android.content.Intent;
import android.os.Build;
import android.util.Log;

public final class NativeBridge {
    private static final String TAG = "notMusic:Bridge";

    static {
        try {
            System.loadLibrary("notmusic");
        } catch (Throwable t) {
            Log.w(TAG, "libnotmusic.so load deferred or already loaded: " + t.getMessage());
        }
    }

    private NativeBridge() {}

    // Command IDs matching Rust MediaControlEvent
    public static final int CMD_PLAY = 1;
    public static final int CMD_PAUSE = 2;
    public static final int CMD_TOGGLE = 3;
    public static final int CMD_NEXT = 4;
    public static final int CMD_PREV = 5;
    public static final int CMD_STOP = 6;

    // Native callbacks into Rust JNI
    public static native void onMediaCommand(int commandId);
    public static native void onSeekTo(long positionMs);
    public static native void onSignInResult(boolean success, String cookieOrError);
    public static native void onAuthCallback(String code, String state, String error);

    public static void startSpotifyAuth(Context context, String authUrl) {
        if (context == null || authUrl == null || authUrl.isEmpty()) return;
        try {
            android.net.Uri uri = android.net.Uri.parse(authUrl);
            Intent intent = new Intent(Intent.ACTION_VIEW, uri);
            intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            context.startActivity(intent);
            Log.i(TAG, "Spotify OAuth browser launched");
        } catch (Exception e) {
            Log.e(TAG, "Failed to launch browser for Spotify auth: " + e.getMessage(), e);
            onAuthCallback("", "", "Browser unavailable: " + e.getMessage());
        }
    }

    public static boolean isSpotifyInstalled(Context context) {
        if (context == null) return false;
        try {
            context.getPackageManager().getPackageInfo("com.spotify.music", 0);
            return true;
        } catch (Exception e) {
            return false;
        }
    }

    public static void startSignIn(Context context, String startUrl, String finishUrlPrefix) {
        if (context == null) return;
        try {
            Intent intent = new Intent(context, LoginActivity.class);
            intent.putExtra("startUrl", startUrl);
            intent.putExtra("finishUrlPrefix", finishUrlPrefix);
            intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            context.startActivity(intent);
            Log.i(TAG, "LoginActivity launched");
        } catch (Exception e) {
            Log.e(TAG, "Failed to launch LoginActivity: " + e.getMessage(), e);
            onSignInResult(false, "Failed to start sign-in: " + e.getMessage());
        }
    }

    // Callbacks from Rust JNI into Java MediaPlaybackService
    public static void updateMetadata(String title, String artist, String album, String coverUrl, long durationSecs) {
        MediaPlaybackService service = MediaPlaybackService.getInstance();
        if (service != null) {
            service.setMetadata(title, artist, album, coverUrl, durationSecs);
        } else {
            Log.d(TAG, "updateMetadata called but MediaPlaybackService is not active yet");
        }
    }

    public static void updatePlaybackState(boolean isPlaying, long positionSecs) {
        MediaPlaybackService service = MediaPlaybackService.getInstance();
        if (service != null) {
            service.setPlaybackState(isPlaying, positionSecs);
        } else {
            Log.d(TAG, "updatePlaybackState called but MediaPlaybackService is not active yet");
        }
    }

    public static void startMediaService(Context context) {
        if (context == null) return;
        try {
            if (Build.VERSION.SDK_INT >= 33) {
                int perm = context.checkSelfPermission("android.permission.POST_NOTIFICATIONS");
                if (perm != android.content.pm.PackageManager.PERMISSION_GRANTED) {
                    Log.w(TAG, "POST_NOTIFICATIONS permission denied; media notification may be hidden");
                    if (context instanceof android.app.Activity) {
                        ((android.app.Activity) context).requestPermissions(
                            new String[]{"android.permission.POST_NOTIFICATIONS"},
                            1001
                        );
                    }
                }
            }
            Intent intent = new Intent(context, MediaPlaybackService.class);
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                context.startForegroundService(intent);
            } else {
                context.startService(intent);
            }
            Log.i(TAG, "startForegroundService requested successfully");
        } catch (SecurityException se) {
            Log.e(TAG, "MediaPlaybackService blocked by missing permission: " + se.getMessage(), se);
        } catch (Exception e) {
            Log.e(TAG, "Failed to start MediaPlaybackService: " + e.getMessage(), e);
        }
    }

    public static void stopMediaService(Context context) {
        if (context == null) return;
        try {
            Intent intent = new Intent(context, MediaPlaybackService.class);
            context.stopService(intent);
            Log.i(TAG, "stopMediaService requested successfully");
        } catch (Exception e) {
            Log.e(TAG, "Failed to stop MediaPlaybackService: " + e.getMessage(), e);
        }
    }
}
