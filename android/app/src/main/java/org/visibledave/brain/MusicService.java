package org.visibledave.brain;

import android.app.*;
import android.content.Intent;
import android.media.session.MediaSession;
import android.media.session.PlaybackState;
import android.os.*;

/** Keeps native playback and resumable media controls available in the background. */
public final class MusicService extends Service {
    private final Handler handler = new Handler(Looper.getMainLooper());
    private MediaSession session;
    private Boolean lastPlaying;
    private final Runnable checkPlayback = new Runnable() {
        public void run() {
            refresh(false);
            handler.postDelayed(this, 1000);
        }
    };

    @Override public void onCreate() {
        super.onCreate();
        NotificationManager manager = getSystemService(NotificationManager.class);
        manager.createNotificationChannel(new NotificationChannel("music", "Music playback", NotificationManager.IMPORTANCE_LOW));
        session = new MediaSession(this, "VisibleDaveMusic");
        session.setCallback(new MediaSession.Callback() {
            @Override public void onPlay() { MainActivity.playMusic(); refresh(true); }
            @Override public void onPause() { MainActivity.pauseMusic(); refresh(true); }
            @Override public void onStop() { MainActivity.pauseMusic(); stopSelf(); }
        });
        session.setActive(true);
    }

    private void refresh(boolean force) {
        boolean playing = MainActivity.isMusicPlaying();
        if (!force && lastPlaying != null && lastPlaying == playing) return;
        lastPlaying = playing;
        session.setPlaybackState(new PlaybackState.Builder()
            .setActions(PlaybackState.ACTION_PLAY | PlaybackState.ACTION_PAUSE | PlaybackState.ACTION_PLAY_PAUSE)
            .setState(playing ? PlaybackState.STATE_PLAYING : PlaybackState.STATE_PAUSED,
                PlaybackState.PLAYBACK_POSITION_UNKNOWN, playing ? 1 : 0).build());
        PendingIntent open = PendingIntent.getActivity(this, 0, new Intent(this, MainActivity.class)
            .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP), PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
        PendingIntent action = PendingIntent.getService(this, playing ? 1 : 2, new Intent(this, MusicService.class)
            .setAction(playing ? "pause" : "play"), PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
        Notification notification = new Notification.Builder(this, "music")
            .setSmallIcon(android.R.drawable.ic_media_play).setContentTitle("Visible Dave music")
            .setContentText(playing ? "Playing in the background" : "Paused — tap Play to resume")
            .setContentIntent(open).setOngoing(true).setOnlyAlertOnce(true)
            .addAction(new Notification.Action.Builder(playing ? android.R.drawable.ic_media_pause : android.R.drawable.ic_media_play,
                playing ? "Pause" : "Play", action).build())
            .setStyle(new Notification.MediaStyle().setMediaSession(session.getSessionToken()).setShowActionsInCompactView(0))
            .build();
        startForeground(1, notification);
    }

    @Override public int onStartCommand(Intent intent, int flags, int startId) {
        if (intent != null) {
            if ("pause".equals(intent.getAction())) MainActivity.pauseMusic();
            else if ("play".equals(intent.getAction())) MainActivity.playMusic();
        }
        refresh(true);
        handler.removeCallbacks(checkPlayback); handler.post(checkPlayback);
        return START_NOT_STICKY;
    }

    @Override public void onDestroy() {
        handler.removeCallbacks(checkPlayback);
        if (session != null) { session.setActive(false); session.release(); }
        stopForeground(STOP_FOREGROUND_REMOVE);
        super.onDestroy();
    }
    @Override public IBinder onBind(Intent intent) { return null; }
}
