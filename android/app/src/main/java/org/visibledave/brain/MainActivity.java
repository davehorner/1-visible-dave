package org.visibledave.brain;

public final class MainActivity extends android.app.NativeActivity {
    static { System.loadLibrary("brain_viewer"); }
    public static native void pauseMusic();
    public static native boolean isMusicPlaying();
    public static native boolean hasMusicSession();
    private static native void networkTestCommand(int action);

    @Override public void onCreate(android.os.Bundle state) {
        if ((getApplicationInfo().flags & android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE) != 0) {
            String benchmark = getIntent().getStringExtra("emidi-benchmark");
            if ("direct".equals(benchmark) || "tunnel".equals(benchmark)) {
                try { android.system.Os.setenv("VISIBLE_DAVE_BENCH", benchmark, true); }
                catch (Exception error) { android.util.Log.e("BrainViewer", "Benchmark setup failed", error); }
            }
        }
        if ((getApplicationInfo().flags & android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE) != 0
            && getIntent().getBooleanExtra("emidi-tunnel", false)) {
            try {
                java.io.File root = new java.io.File(getFilesDir(), "iceoryx2-sync-v1");
                java.io.File shm = new java.io.File(root, "shm");
                if (!shm.isDirectory() && !shm.mkdirs()) throw new java.io.IOException("Cannot create IPC directory");
                android.system.Os.chmod(shm.getAbsolutePath(), 0700);
                android.system.Os.setenv("IOX2_ANDROID_SHM_DIRECTORY", shm.getAbsolutePath(), true);
                android.system.Os.setenv("VISIBLE_DAVE_IPC_ROOT", root.getAbsolutePath(), true);
                android.system.Os.setenv("VISIBLE_DAVE_TUNNEL", "host", true);
            } catch (Exception error) { android.util.Log.e("BrainViewer", "Experimental IPC setup failed", error); }
        }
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
