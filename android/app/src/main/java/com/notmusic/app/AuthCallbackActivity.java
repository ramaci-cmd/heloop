package com.notmusic.app;

import android.app.Activity;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.util.Log;

public class AuthCallbackActivity extends Activity {
    private static final String TAG = "notMusic:AuthCallback";

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        handleIntent(getIntent());
        finish();
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        handleIntent(intent);
        finish();
    }

    private void handleIntent(Intent intent) {
        if (intent == null) return;
        Uri uri = intent.getData();
        if (uri == null) return;

        Log.i(TAG, "OAuth callback received: " + uri.getScheme() + "://" + uri.getHost() + uri.getPath());
        String code = uri.getQueryParameter("code");
        String state = uri.getQueryParameter("state");
        String error = uri.getQueryParameter("error");

        if (code != null) {
            Log.i(TAG, "Spotify authorization code received successfully");
            NativeBridge.onAuthCallback(code, state != null ? state : "", "");
        } else if (error != null) {
            Log.w(TAG, "Spotify authorization returned error: " + error);
            NativeBridge.onAuthCallback("", state != null ? state : "", error);
        } else {
            Log.w(TAG, "Spotify authorization callback missing code and error");
            NativeBridge.onAuthCallback("", "", "Unknown callback format");
        }
    }
}
