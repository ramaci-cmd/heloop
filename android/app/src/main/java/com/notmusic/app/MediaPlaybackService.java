package com.notmusic.app;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.ServiceInfo;
import android.media.AudioAttributes;
import android.media.AudioFocusRequest;
import android.media.AudioManager;
import android.media.MediaMetadata;
import android.media.session.MediaSession;
import android.media.session.PlaybackState;
import android.os.Build;
import android.os.IBinder;
import android.util.Log;

public class MediaPlaybackService extends Service {
    private static final String TAG = "notMusic:Service";
    private static final String CHANNEL_ID = "notmusic_playback_channel";
    private static final int NOTIFICATION_ID = 1001;

    public static final String ACTION_PLAY = "com.notmusic.app.ACTION_PLAY";
    public static final String ACTION_PAUSE = "com.notmusic.app.ACTION_PAUSE";
    public static final String ACTION_NEXT = "com.notmusic.app.ACTION_NEXT";
    public static final String ACTION_PREV = "com.notmusic.app.ACTION_PREV";
    public static final String ACTION_STOP = "com.notmusic.app.ACTION_STOP";

    private static volatile MediaPlaybackService sInstance;

    private MediaSession mMediaSession;
    private NotificationManager mNotificationManager;
    private AudioManager mAudioManager;
    private AudioFocusRequest mFocusRequest;

    private boolean mIsPlaying = false;
    private String mCurrentTitle = "notMusic";
    private String mCurrentArtist = "Ready";
    private String mCurrentAlbum = "";
    private long mDurationSecs = 0;
    private long mPositionSecs = 0;

    private boolean mReceiverRegistered = false;
    private final BroadcastReceiver mBecomingNoisyReceiver = new BroadcastReceiver() {
        @Override
        public void onReceive(Context context, Intent intent) {
            if (AudioManager.ACTION_AUDIO_BECOMING_NOISY.equals(intent.getAction())) {
                Log.i(TAG, "Headphones disconnected (becoming noisy), pausing playback");
                NativeBridge.onMediaCommand(NativeBridge.CMD_PAUSE);
            }
        }
    };

    private final AudioManager.OnAudioFocusChangeListener mAudioFocusListener = new AudioManager.OnAudioFocusChangeListener() {
        @Override
        public void onAudioFocusChange(int focusChange) {
            switch (focusChange) {
                case AudioManager.AUDIOFOCUS_LOSS:
                case AudioManager.AUDIOFOCUS_LOSS_TRANSIENT:
                    Log.i(TAG, "Audio focus lost, pausing");
                    NativeBridge.onMediaCommand(NativeBridge.CMD_PAUSE);
                    break;
                case AudioManager.AUDIOFOCUS_GAIN:
                    Log.i(TAG, "Audio focus gained");
                    break;
                default:
                    break;
            }
        }
    };

    public static MediaPlaybackService getInstance() {
        return sInstance;
    }

    @Override
    public void onCreate() {
        super.onCreate();
        sInstance = this;
        Log.i(TAG, "MediaPlaybackService onCreate");

        mNotificationManager = (NotificationManager) getSystemService(Context.NOTIFICATION_SERVICE);
        mAudioManager = (AudioManager) getSystemService(Context.AUDIO_SERVICE);

        createNotificationChannel();
        initMediaSession();
        registerNoisyReceiver();
        requestAudioFocus();

        startInForeground();
    }

    private void createNotificationChannel() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            NotificationChannel channel = new NotificationChannel(
                CHANNEL_ID,
                "notMusic Playback",
                NotificationManager.IMPORTANCE_LOW
            );
            channel.setDescription("Background audio playback controls and track information");
            channel.setShowBadge(false);
            channel.setSound(null, null);
            if (mNotificationManager != null) {
                mNotificationManager.createNotificationChannel(channel);
            }
        }
    }

    private void initMediaSession() {
        mMediaSession = new MediaSession(this, "notMusicSession");
        mMediaSession.setFlags(MediaSession.FLAG_HANDLES_MEDIA_BUTTONS | MediaSession.FLAG_HANDLES_TRANSPORT_CONTROLS);
        mMediaSession.setCallback(new MediaSession.Callback() {
            @Override
            public void onPlay() {
                Log.d(TAG, "MediaSession.onPlay");
                NativeBridge.onMediaCommand(NativeBridge.CMD_PLAY);
            }

            @Override
            public void onPause() {
                Log.d(TAG, "MediaSession.onPause");
                NativeBridge.onMediaCommand(NativeBridge.CMD_PAUSE);
            }

            @Override
            public void onSkipToNext() {
                Log.d(TAG, "MediaSession.onSkipToNext");
                NativeBridge.onMediaCommand(NativeBridge.CMD_NEXT);
            }

            @Override
            public void onSkipToPrevious() {
                Log.d(TAG, "MediaSession.onSkipToPrevious");
                NativeBridge.onMediaCommand(NativeBridge.CMD_PREV);
            }

            @Override
            public void onStop() {
                Log.d(TAG, "MediaSession.onStop");
                NativeBridge.onMediaCommand(NativeBridge.CMD_STOP);
                stopForeground(true);
                stopSelf();
            }

            @Override
            public void onSeekTo(long pos) {
                Log.d(TAG, "MediaSession.onSeekTo: " + pos);
                NativeBridge.onSeekTo(pos);
            }
        });

        updateSessionPlaybackState(false, 0);
        mMediaSession.setActive(true);
    }

    private void startInForeground() {
        Notification notification = buildNotification();
        try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                startForeground(NOTIFICATION_ID, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK);
            } else {
                startForeground(NOTIFICATION_ID, notification);
            }
            Log.i(TAG, "Service started in foreground with mediaPlayback type");
        } catch (Exception e) {
            Log.e(TAG, "Error starting foreground service: " + e.getMessage(), e);
        }
    }

    private Notification buildNotification() {
        Intent launchIntent = getPackageManager().getLaunchIntentForPackage(getPackageName());
        PendingIntent contentPendingIntent = null;
        if (launchIntent != null) {
            contentPendingIntent = PendingIntent.getActivity(
                this, 0, launchIntent,
                PendingIntent.FLAG_UPDATE_CURRENT | (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M ? PendingIntent.FLAG_IMMUTABLE : 0)
            );
        }

        Notification.Builder builder;
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            builder = new Notification.Builder(this, CHANNEL_ID);
        } else {
            builder = new Notification.Builder(this);
        }

        builder.setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(mCurrentTitle)
            .setContentText(mCurrentArtist + (mCurrentAlbum != null && !mCurrentAlbum.isEmpty() ? " • " + mCurrentAlbum : ""))
            .setContentIntent(contentPendingIntent)
            .setVisibility(Notification.VISIBILITY_PUBLIC)
            .setOngoing(mIsPlaying);

        // Action: Previous
        Intent prevIntent = new Intent(this, MediaPlaybackService.class).setAction(ACTION_PREV);
        PendingIntent prevPending = PendingIntent.getService(this, 1, prevIntent, PendingIntent.FLAG_UPDATE_CURRENT | (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M ? PendingIntent.FLAG_IMMUTABLE : 0));
        builder.addAction(new Notification.Action.Builder(android.R.drawable.ic_media_previous, "Previous", prevPending).build());

        // Action: Play / Pause
        if (mIsPlaying) {
            Intent pauseIntent = new Intent(this, MediaPlaybackService.class).setAction(ACTION_PAUSE);
            PendingIntent pausePending = PendingIntent.getService(this, 2, pauseIntent, PendingIntent.FLAG_UPDATE_CURRENT | (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M ? PendingIntent.FLAG_IMMUTABLE : 0));
            builder.addAction(new Notification.Action.Builder(android.R.drawable.ic_media_pause, "Pause", pausePending).build());
        } else {
            Intent playIntent = new Intent(this, MediaPlaybackService.class).setAction(ACTION_PLAY);
            PendingIntent playPending = PendingIntent.getService(this, 3, playIntent, PendingIntent.FLAG_UPDATE_CURRENT | (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M ? PendingIntent.FLAG_IMMUTABLE : 0));
            builder.addAction(new Notification.Action.Builder(android.R.drawable.ic_media_play, "Play", playPending).build());
        }

        // Action: Next
        Intent nextIntent = new Intent(this, MediaPlaybackService.class).setAction(ACTION_NEXT);
        PendingIntent nextPending = PendingIntent.getService(this, 4, nextIntent, PendingIntent.FLAG_UPDATE_CURRENT | (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M ? PendingIntent.FLAG_IMMUTABLE : 0));
        builder.addAction(new Notification.Action.Builder(android.R.drawable.ic_media_next, "Next", nextPending).build());

        // Action: Stop
        Intent stopIntent = new Intent(this, MediaPlaybackService.class).setAction(ACTION_STOP);
        PendingIntent stopPending = PendingIntent.getService(this, 5, stopIntent, PendingIntent.FLAG_UPDATE_CURRENT | (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M ? PendingIntent.FLAG_IMMUTABLE : 0));
        builder.addAction(new Notification.Action.Builder(android.R.drawable.ic_menu_close_clear_cancel, "Stop", stopPending).build());

        // Attach MediaSession Style
        Notification.MediaStyle style = new Notification.MediaStyle();
        if (mMediaSession != null) {
            style.setMediaSession(mMediaSession.getSessionToken());
        }
        style.setShowActionsInCompactView(0, 1, 2);
        builder.setStyle(style);

        return builder.build();
    }

    public void setMetadata(String title, String artist, String album, String coverUrl, long durationSecs) {
        mCurrentTitle = (title != null && !title.isEmpty()) ? title : "notMusic";
        mCurrentArtist = (artist != null) ? artist : "";
        mCurrentAlbum = (album != null) ? album : "";
        mDurationSecs = durationSecs;

        if (mMediaSession != null) {
            MediaMetadata.Builder metaBuilder = new MediaMetadata.Builder();
            metaBuilder.putString(MediaMetadata.METADATA_KEY_TITLE, mCurrentTitle);
            metaBuilder.putString(MediaMetadata.METADATA_KEY_ARTIST, mCurrentArtist);
            metaBuilder.putString(MediaMetadata.METADATA_KEY_ALBUM, mCurrentAlbum);
            if (mDurationSecs > 0) {
                metaBuilder.putLong(MediaMetadata.METADATA_KEY_DURATION, mDurationSecs * 1000L);
            }
            mMediaSession.setMetadata(metaBuilder.build());
        }

        updateNotification();
    }

    public void setPlaybackState(boolean isPlaying, long positionSecs) {
        mIsPlaying = isPlaying;
        mPositionSecs = positionSecs;
        updateSessionPlaybackState(isPlaying, positionSecs);
        updateNotification();
    }

    private void updateSessionPlaybackState(boolean isPlaying, long positionSecs) {
        if (mMediaSession == null) return;

        long actions = PlaybackState.ACTION_PLAY | PlaybackState.ACTION_PAUSE
                     | PlaybackState.ACTION_SKIP_TO_NEXT | PlaybackState.ACTION_SKIP_TO_PREVIOUS
                     | PlaybackState.ACTION_STOP | PlaybackState.ACTION_SEEK_TO;

        int state = isPlaying ? PlaybackState.STATE_PLAYING : PlaybackState.STATE_PAUSED;
        PlaybackState.Builder stateBuilder = new PlaybackState.Builder()
            .setActions(actions)
            .setState(state, positionSecs * 1000L, isPlaying ? 1.0f : 0.0f);

        mMediaSession.setPlaybackState(stateBuilder.build());
    }

    private void updateNotification() {
        if (mNotificationManager != null) {
            try {
                mNotificationManager.notify(NOTIFICATION_ID, buildNotification());
            } catch (Exception e) {
                Log.e(TAG, "Failed to update notification: " + e.getMessage());
            }
        }
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        startInForeground();
        if (intent != null && intent.getAction() != null) {
            String action = intent.getAction();
            Log.d(TAG, "onStartCommand action: " + action);
            switch (action) {
                case ACTION_PLAY:
                    NativeBridge.onMediaCommand(NativeBridge.CMD_PLAY);
                    break;
                case ACTION_PAUSE:
                    NativeBridge.onMediaCommand(NativeBridge.CMD_PAUSE);
                    break;
                case ACTION_NEXT:
                    NativeBridge.onMediaCommand(NativeBridge.CMD_NEXT);
                    break;
                case ACTION_PREV:
                    NativeBridge.onMediaCommand(NativeBridge.CMD_PREV);
                    break;
                case ACTION_STOP:
                    NativeBridge.onMediaCommand(NativeBridge.CMD_STOP);
                    stopForeground(true);
                    stopSelf();
                    break;
                default:
                    break;
            }
        }
        return START_NOT_STICKY;
    }

    private void registerNoisyReceiver() {
        if (!mReceiverRegistered) {
            try {
                IntentFilter filter = new IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY);
                registerReceiver(mBecomingNoisyReceiver, filter);
                mReceiverRegistered = true;
            } catch (Exception e) {
                Log.w(TAG, "Could not register becoming noisy receiver: " + e.getMessage());
            }
        }
    }

    private void unregisterNoisyReceiver() {
        if (mReceiverRegistered) {
            try {
                unregisterReceiver(mBecomingNoisyReceiver);
            } catch (Exception ignored) {}
            mReceiverRegistered = false;
        }
    }

    private void requestAudioFocus() {
        if (mAudioManager == null) return;
        try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                AudioAttributes attrs = new AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_MEDIA)
                    .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                    .build();
                mFocusRequest = new AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
                    .setAudioAttributes(attrs)
                    .setOnAudioFocusChangeListener(mAudioFocusListener)
                    .build();
                mAudioManager.requestAudioFocus(mFocusRequest);
            } else {
                mAudioManager.requestAudioFocus(mAudioFocusListener, AudioManager.STREAM_MUSIC, AudioManager.AUDIOFOCUS_GAIN);
            }
        } catch (Exception e) {
            Log.w(TAG, "Could not request audio focus: " + e.getMessage());
        }
    }

    private void abandonAudioFocus() {
        if (mAudioManager == null) return;
        try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O && mFocusRequest != null) {
                mAudioManager.abandonAudioFocusRequest(mFocusRequest);
            } else {
                mAudioManager.abandonAudioFocus(mAudioFocusListener);
            }
        } catch (Exception ignored) {}
    }

    @Override
    public void onTaskRemoved(Intent rootIntent) {
        Log.i(TAG, "App task removed, stopping playback service cleanly");
        NativeBridge.onMediaCommand(NativeBridge.CMD_STOP);
        stopForeground(true);
        stopSelf();
        super.onTaskRemoved(rootIntent);
    }

    @Override
    public void onDestroy() {
        Log.i(TAG, "MediaPlaybackService onDestroy");
        unregisterNoisyReceiver();
        abandonAudioFocus();

        if (mMediaSession != null) {
            mMediaSession.setActive(false);
            mMediaSession.release();
            mMediaSession = null;
        }

        stopForeground(true);
        sInstance = null;
        super.onDestroy();
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }
}
