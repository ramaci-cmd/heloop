package com.notmusic.app;

import android.annotation.SuppressLint;
import android.app.Activity;
import android.graphics.Bitmap;
import android.graphics.Color;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.webkit.CookieManager;
import android.webkit.JavascriptInterface;
import android.webkit.WebChromeClient;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.ProgressBar;
import android.widget.TextView;

import java.util.HashMap;
import java.util.Map;

public class LoginActivity extends Activity {
    private static final String TAG = "notMusic:Login";
    private WebView webView;
    private ProgressBar progressBar;
    private boolean completed = false;
    private boolean isDiscord = false;
    private final Handler handler = new Handler(Looper.getMainLooper());
    private Runnable discordPoller;

    @Override
    @SuppressLint("SetJavaScriptEnabled")
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);

        String startUrl = getIntent().getStringExtra("startUrl");
        if (startUrl == null || startUrl.isEmpty()) {
            startUrl = "https://accounts.spotify.com/en/login";
        }
        isDiscord = startUrl.contains("discord.com");
        final String finishPrefix = getIntent().getStringExtra("finishUrlPrefix");

        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackgroundColor(Color.BLACK);

        // Top bar
        LinearLayout topBar = new LinearLayout(this);
        topBar.setOrientation(LinearLayout.HORIZONTAL);
        topBar.setBackgroundColor(Color.parseColor("#121212"));
        topBar.setGravity(Gravity.CENTER_VERTICAL);
        int pad = (int) (12 * getResources().getDisplayMetrics().density);
        topBar.setPadding(pad, pad, pad, pad);

        TextView title = new TextView(this);
        if (startUrl.contains("discord.com")) {
            title.setText("Sign in to Discord");
        } else if (startUrl.contains("google.com") || startUrl.contains("youtube.com")) {
            title.setText("Sign in to YouTube Music");
        } else {
            title.setText("Sign in to Spotify");
        }
        title.setTextColor(Color.WHITE);
        title.setTextSize(16);
        title.setLayoutParams(new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1.0f));
        topBar.addView(title);

        Button closeBtn = new Button(this);
        closeBtn.setText("✕");
        closeBtn.setTextColor(Color.WHITE);
        closeBtn.setBackgroundColor(Color.TRANSPARENT);
        closeBtn.setOnClickListener(v -> {
            if (!completed) {
                NativeBridge.onSignInResult(false, "");
                completed = true;
            }
            finish();
        });
        topBar.addView(closeBtn);
        root.addView(topBar);

        // Progress bar
        progressBar = new ProgressBar(this, null, android.R.attr.progressBarStyleHorizontal);
        progressBar.setMax(100);
        progressBar.setVisibility(View.GONE);
        root.addView(progressBar, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, (int) (3 * getResources().getDisplayMetrics().density)));

        // WebView
        webView = new WebView(this);
        webView.setLayoutParams(new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1.0f));

        WebSettings settings = webView.getSettings();
        settings.setJavaScriptEnabled(true);
        settings.setDomStorageEnabled(true);
        settings.setDatabaseEnabled(true);
        settings.setSupportZoom(true);
        settings.setBuiltInZoomControls(true);
        settings.setDisplayZoomControls(false);

        // Clean user agent (strip Version/4.0 and ; wv) so Google login allows webview
        String rawUa = settings.getUserAgentString();
        String chromeUa = rawUa.replace("; wv", "").replaceAll("Version/[0-9.]+\\s*", "");
        settings.setUserAgentString(chromeUa);

        CookieManager cookieManager = CookieManager.getInstance();
        cookieManager.setAcceptCookie(true);
        cookieManager.setAcceptThirdPartyCookies(webView, true);

        if (isDiscord) {
            webView.addJavascriptInterface(new Object() {
                @JavascriptInterface
                public void onToken(String raw) {
                    if (raw == null) return;
                    final String token = raw.trim().replaceAll("^\"+|\"+$", "");
                    if (token.length() < 20 || token.startsWith("Bot ")) return;
                    runOnUiThread(() -> {
                        if (!completed) {
                            completed = true;
                            NativeBridge.onSignInResult(true, token);
                            finish();
                        }
                    });
                }
            }, "NotMusicDiscord");
            discordPoller = new Runnable() {
                @Override
                public void run() {
                    if (completed || webView == null) return;
                    extractDiscordToken();
                    handler.postDelayed(this, 600);
                }
            };
        }

        webView.setWebChromeClient(new WebChromeClient() {
            @Override
            public void onProgressChanged(WebView view, int newProgress) {
                if (newProgress < 100) {
                    progressBar.setVisibility(View.VISIBLE);
                    progressBar.setProgress(newProgress);
                } else {
                    progressBar.setVisibility(View.GONE);
                }
            }
        });

        webView.setWebViewClient(new WebViewClient() {
            @Override
            public void onPageStarted(WebView view, String url, Bitmap favicon) {
                super.onPageStarted(view, url, favicon);
                if (isDiscord) {
                    injectDiscordStoragePreserve();
                } else {
                    checkCookies(url, finishPrefix);
                }
            }

            @Override
            public void onPageFinished(WebView view, String url) {
                super.onPageFinished(view, url);
                if (isDiscord) {
                    extractDiscordToken();
                } else {
                    checkCookies(url, finishPrefix);
                }
            }
        });

        root.addView(webView);
        setContentView(root);

        webView.loadUrl(startUrl);
        if (isDiscord && discordPoller != null) {
            handler.postDelayed(discordPoller, 800);
        }
    }

    private void injectDiscordStoragePreserve() {
        if (completed || webView == null) return;
        webView.evaluateJavascript("try{window.__nm_ls=window.__nm_ls||window.localStorage;}catch(e){}", null);
    }

    private void extractDiscordToken() {
        if (completed || webView == null) return;
        String js = "(function(){try{if(!location.hostname.endsWith('discord.com')||location.pathname.indexOf('/login')===0)return;"
            + "var t=window.__nm_ls&&window.__nm_ls.getItem('token');"
            + "if(!t){var f=document.createElement('iframe');f.style.display='none';(document.body||document.documentElement).appendChild(f);"
            + "t=f.contentWindow&&f.contentWindow.localStorage&&f.contentWindow.localStorage.getItem('token');f.remove();}"
            + "if(t&&window.NotMusicDiscord){window.NotMusicDiscord.onToken(t);}}catch(e){}})();";
        webView.evaluateJavascript(js, null);
    }

    private void checkCookies(String url, String finishPrefix) {
        if (completed || url == null) return;
        boolean matchesPrefix = (finishPrefix != null && url.startsWith(finishPrefix))
                || url.startsWith("https://music.youtube.com")
                || url.startsWith("https://www.youtube.com");

        if (matchesPrefix) {
            CookieManager cm = CookieManager.getInstance();
            String ytCookies = cm.getCookie("https://youtube.com");
            String musicCookies = cm.getCookie("https://music.youtube.com");

            Map<String, String> map = new HashMap<>();
            parseCookies(ytCookies, map);
            parseCookies(musicCookies, map);

            if (map.containsKey("SAPISID") || map.containsKey("__Secure-1PAPISID") || map.containsKey("SID")) {
                StringBuilder sb = new StringBuilder();
                for (Map.Entry<String, String> entry : map.entrySet()) {
                    if (sb.length() > 0) sb.append("; ");
                    sb.append(entry.getKey()).append("=").append(entry.getValue());
                }
                String finalCookie = sb.toString();
                Log.i(TAG, "Extracted valid session cookies from WebView! Passing to Rust JNI.");
                completed = true;
                NativeBridge.onSignInResult(true, finalCookie);
                finish();
            }
        }
    }

    private static void parseCookies(String cookieHeader, Map<String, String> target) {
        if (cookieHeader == null || cookieHeader.isEmpty()) return;
        String[] pairs = cookieHeader.split(";");
        for (String pair : pairs) {
            String trimmed = pair.trim();
            int eq = trimmed.indexOf('=');
            if (eq > 0) {
                String key = trimmed.substring(0, eq).trim();
                String val = trimmed.substring(eq + 1).trim();
                target.put(key, val);
            }
        }
    }

    @Override
    public void onBackPressed() {
        if (webView != null && webView.canGoBack()) {
            webView.goBack();
        } else {
            if (!completed) {
                NativeBridge.onSignInResult(false, "");
                completed = true;
            }
            super.onBackPressed();
        }
    }

    @Override
    protected void onDestroy() {
        handler.removeCallbacksAndMessages(null);
        if (!completed) {
            NativeBridge.onSignInResult(false, "");
            completed = true;
        }
        if (webView != null) {
            webView.destroy();
        }
        super.onDestroy();
    }
}
