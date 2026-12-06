package org.visibledave.brain;

import android.app.*;
import android.content.Intent;
import android.media.session.MediaSession;
import android.media.session.PlaybackState;
import android.os.*;

/** Keeps native CPAL playback alive while the viewer is in the background. */
public final class MusicService extends Service {
    private final Handler handler = new Handler(Looper.getMainLooper());
    private MediaSession session;
    private final Runnable checkPlayback = new Runnable() {
        public void run() {
            if (!MainActivity.hasMusicSession()) { stopSelf(); return; }
            handler.postDelayed(this, 1000);
        }
    };

    @Override public void onCreate() {
        super.onCreate();
        NotificationManager manager = getSystemService(NotificationManager.class);
        manager.createNotificationChannel(new NotificationChannel("music", "Music playback", NotificationManager.IMPORTANCE_LOW));
        session = new MediaSession(this, "VisibleDaveMusic");
        session.setCallback(new MediaSession.Callback() {
            @Override public void onPause() { MainActivity.pauseMusic(); stopSelf(); }
            @Override public void onStop() { MainActivity.pauseMusic(); stopSelf(); }
        });
        session.setPlaybackState(new PlaybackState.Builder()
            .setActions(PlaybackState.ACTION_PAUSE | PlaybackState.ACTION_STOP)
            .setState(PlaybackState.STATE_PLAYING, 0, 1).build());
        session.setActive(true);
    }

    @Override public int onStartCommand(Intent intent, int flags, int startId) {
        if (intent != null && "pause".equals(intent.getAction())) {
            MainActivity.pauseMusic(); stopSelf(); return START_NOT_STICKY;
        }
        PendingIntent open = PendingIntent.getActivity(this, 0, new Intent(this, MainActivity.class)
            .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP), PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
        PendingIntent pause = PendingIntent.getService(this, 1, new Intent(this, MusicService.class)
            .setAction("pause"), PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
        Notification notification = new Notification.Builder(this, "music")
            .setSmallIcon(android.R.drawable.ic_media_play).setContentTitle("Visible Dave music")
            .setContentText("Playing in the background").setContentIntent(open).setOngoing(true)
            .addAction(new Notification.Action.Builder(android.R.drawable.ic_media_pause, "Pause", pause).build())
            .setStyle(new Notification.MediaStyle().setMediaSession(session.getSessionToken()).setShowActionsInCompactView(0))
            .build();
        startForeground(1, notification);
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
