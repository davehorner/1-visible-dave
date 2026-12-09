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

    private String qrResultPath;
    private static final int QR_CAMERA=6404, QR_IMAGE=6405;
    public static void scanMusicQr(android.app.Activity activity,String path,boolean image) {
        MainActivity main=(MainActivity)activity;
        main.runOnUiThread(()->{
            main.qrResultPath=path;
            try {
                if(image) {
                    android.content.Intent intent=new android.content.Intent(android.content.Intent.ACTION_GET_CONTENT);
                    intent.setType("image/*");intent.addCategory(android.content.Intent.CATEGORY_OPENABLE);
                    main.startActivityForResult(intent,QR_IMAGE);
                } else {
                    // NativeActivity does not implement AndroidX ActivityResultRegistry.
                    new com.google.zxing.integration.android.IntentIntegrator(main)
                        .setRequestCode(QR_CAMERA).setDesiredBarcodeFormats(com.google.zxing.integration.android.IntentIntegrator.QR_CODE)
                        .setPrompt("Scan a Visible Dave music pairing code").setBeepEnabled(false).setOrientationLocked(false).initiateScan();
                }
            } catch(Exception error) {main.finishQr(null,null,error.getMessage());}
        });
    }
    private void finishQr(String value,String image,String error) {
        if(qrResultPath==null)return;
        try {
            org.json.JSONObject result=new org.json.JSONObject();
            if(value!=null)result.put("value",value);else if(image!=null)result.put("image",image);else result.put("error",error==null?"Scan cancelled":error);
            java.io.File target=new java.io.File(qrResultPath),temporary=new java.io.File(qrResultPath+".part");
            try(java.io.FileOutputStream file=new java.io.FileOutputStream(temporary)) {file.write(result.toString().getBytes(java.nio.charset.StandardCharsets.UTF_8));}
            if(!temporary.renameTo(target))throw new java.io.IOException("Cannot finish QR result");
        } catch(Exception ignored) {} finally {qrResultPath=null;}
    }
    @Override protected void onActivityResult(int request,int result,android.content.Intent data) {
        super.onActivityResult(request,result,data);
        if(request==QR_CAMERA) {
            com.google.zxing.integration.android.IntentResult scan=com.google.zxing.integration.android.IntentIntegrator.parseActivityResult(result,data);
            finishQr(scan==null?null:scan.getContents(),null,null);
        } else if(request==QR_IMAGE) {
            if(result!=RESULT_OK || data==null || data.getData()==null){finishQr(null,null,null);return;}
            try {
                android.graphics.BitmapFactory.Options options=new android.graphics.BitmapFactory.Options();options.inJustDecodeBounds=true;
                try(java.io.InputStream input=getContentResolver().openInputStream(data.getData())) {android.graphics.BitmapFactory.decodeStream(input,null,options);}
                int sample=1;while(options.outWidth/sample>1600 || options.outHeight/sample>1600)sample*=2;
                options.inJustDecodeBounds=false;options.inSampleSize=sample;
                android.graphics.Bitmap bitmap;
                try(java.io.InputStream input=getContentResolver().openInputStream(data.getData())) {bitmap=android.graphics.BitmapFactory.decodeStream(input,null,options);}
                if(bitmap==null)throw new java.io.IOException("Cannot read image");
                java.io.File image=new java.io.File(getFilesDir(),"music-qr-import.png");
                try(java.io.FileOutputStream output=new java.io.FileOutputStream(image)){bitmap.compress(android.graphics.Bitmap.CompressFormat.PNG,100,output);}
                bitmap.recycle();finishQr(null,image.getAbsolutePath(),null);
            }catch(Exception error){finishQr(null,null,error.getMessage());}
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
