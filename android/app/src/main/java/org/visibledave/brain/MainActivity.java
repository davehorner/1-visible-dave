package org.visibledave.brain;

public final class MainActivity extends android.app.NativeActivity {
    static { System.loadLibrary("brain_viewer"); }
    public static native void pauseMusic();
    public static native boolean isMusicPlaying();
    public static native boolean hasMusicSession();
    private static native void networkTestCommand(int action);

    @Override public void onCreate(android.os.Bundle state) {
        super.onCreate(state);
        org.zeroconf.android.NsdBridge.initialize(getApplicationContext());
        testAction(getIntent());
    }
    @Override protected void onNewIntent(android.content.Intent intent) {
        super.onNewIntent(intent); setIntent(intent); testAction(intent);
    }
    private void testAction(android.content.Intent intent) {
        if ((getApplicationInfo().flags & android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE) != 0
            && intent != null && intent.hasExtra("emidi-test")) {
            int action=intent.getIntExtra("emidi-test",0);
            intent.removeExtra("emidi-test");
            networkTestCommand(action);
        }
    }

    @Override public void onBackPressed() { moveTaskToBack(true); }

    @Override protected void onPause() {
        if (hasMusicSession()) {
            android.content.Intent service = new android.content.Intent(this, MusicService.class);
            startForegroundService(service);
        }
        super.onPause();
    }
}
