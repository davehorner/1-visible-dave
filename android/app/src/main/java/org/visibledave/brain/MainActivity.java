package org.visibledave.brain;

public final class MainActivity extends android.app.NativeActivity {
    static { System.loadLibrary("brain_viewer"); }
    public static native void pauseMusic();
    public static native void playMusic();
    public static native boolean isMusicPlaying();
    public static native boolean hasMusicSession();
    private static native void networkTestCommand(int action);
    public static native void bleConnected();
    public static native boolean blePeerOpen(String key);
    public static native void blePeerClose(String key);
    public static native double blePeerNow(String key);
    public static native void blePeerHeartbeat(String key);
    public static native boolean blePeerWrite(String key,String packet);
    public static native void blePeerPoll(String key);
    public static void deliverBlePeerPacket(android.app.Activity activity,String key,String packet){MainActivity main=(MainActivity)activity;if(main.bleServer!=null)main.bleServer.packet(key,packet);}
    public static native void bleDisconnected();
    public static native double bleClockNow();
    public static native void bleClockHeartbeat();
    public static native void blePollSession();
    public static native boolean bleWriteSession(String packet);
    public static native void bleStatus(String message);
    private BleClockServer bleServer;
    private BleClockClient bleClient;
    private boolean bleJoining;
    public static native void bleFound(String address,String name);
    public static native void bleClientConnected();
    public static native void bleClientDisconnected();
    public static void bleJoin(android.app.Activity activity){
        MainActivity main=(MainActivity)activity;main.runOnUiThread(()->{
            main.bleJoining=true;main.bleRequested=true;
            if(main.bleServer!=null){main.bleServer.stop();main.bleServer=null;}
            if(main.bleClient!=null){main.bleClient.stop();main.bleClient=null;}
            String[] permissions=android.os.Build.VERSION.SDK_INT>=31?new String[]{android.Manifest.permission.BLUETOOTH_SCAN,android.Manifest.permission.BLUETOOTH_CONNECT}:new String[]{android.Manifest.permission.ACCESS_FINE_LOCATION};
            for(String permission:permissions){if(main.checkSelfPermission(permission)!=android.content.pm.PackageManager.PERMISSION_GRANTED){main.requestPermissions(permissions,BLE_PERMISSION);return;}}
            main.startBleClock();
        });
    }
    public static void bleChoose(android.app.Activity activity,String address){MainActivity main=(MainActivity)activity;if(main.bleClient!=null)main.bleClient.connect(address);}
    private boolean bleRequested;
    private static final int BLE_PERMISSION=6420;
    public static void bleClock(android.app.Activity activity,boolean enabled){
        MainActivity main=(MainActivity)activity;
        main.runOnUiThread(()->{
            main.bleRequested=enabled;
            main.bleJoining=false;
            if(main.bleClient!=null){main.bleClient.stop();main.bleClient=null;}
            if(main.bleServer!=null){main.bleServer.stop();main.bleServer=null;}
            if(!enabled){bleStatus("BLE clock: off");return;}
            if(android.os.Build.VERSION.SDK_INT>=31&&
               (main.checkSelfPermission(android.Manifest.permission.BLUETOOTH_ADVERTISE)!=android.content.pm.PackageManager.PERMISSION_GRANTED||
                main.checkSelfPermission(android.Manifest.permission.BLUETOOTH_CONNECT)!=android.content.pm.PackageManager.PERMISSION_GRANTED)){
                main.requestPermissions(new String[]{android.Manifest.permission.BLUETOOTH_ADVERTISE,android.Manifest.permission.BLUETOOTH_CONNECT},BLE_PERMISSION);return;
            }
            main.startBleClock();
        });
    }
    private void startBleClock(){if(bleRequested){if(bleJoining){bleClient=new BleClockClient(this);bleClient.start();}else{bleServer=new BleClockServer(this);bleServer.start();}}}
    @Override public void onRequestPermissionsResult(int request,String[] permissions,int[] grants){
        super.onRequestPermissionsResult(request,permissions,grants);
        if(request==BLE_PERMISSION){
            boolean allowed=grants.length>0;for(int grant:grants)allowed&=grant==android.content.pm.PackageManager.PERMISSION_GRANTED;
            if(allowed)startBleClock();else{bleRequested=false;bleStatus("BLE: Nearby devices permission was denied");}
        }
    }
    public static void deliverBlePacket(android.app.Activity activity,String packet){
        MainActivity main=(MainActivity)activity;
        if(main.bleClient!=null)main.bleClient.packet(packet);
    }

    @Override public void onCreate(android.os.Bundle state) {
        super.onCreate(state);
        // GPUI reserves these insets while the surface colors the system bars.
        getWindow().clearFlags(android.view.WindowManager.LayoutParams.FLAG_FULLSCREEN);
        getWindow().addFlags(android.view.WindowManager.LayoutParams.FLAG_DRAWS_SYSTEM_BAR_BACKGROUNDS);
        getWindow().getDecorView().setSystemUiVisibility(
            android.view.View.SYSTEM_UI_FLAG_LAYOUT_STABLE |
            android.view.View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN |
            android.view.View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION);
        getWindow().setStatusBarColor(0xff0c1422);
        getWindow().setNavigationBarColor(0xff0c1422);
        if (android.os.Build.VERSION.SDK_INT >= 29) {
            getWindow().setStatusBarContrastEnforced(false);
            getWindow().setNavigationBarContrastEnforced(false);
        }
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
    private static final int PD_OPEN=6410,PD_SAVE=6411;
    private String pdResultPath,pdSaveSource;
    public static void pdDocument(android.app.Activity activity,String path,String source,boolean save){
        MainActivity main=(MainActivity)activity;
        main.runOnUiThread(()->{
            main.pdResultPath=path;main.pdSaveSource=source;
            try{
                android.content.Intent intent=new android.content.Intent(save?android.content.Intent.ACTION_CREATE_DOCUMENT:android.content.Intent.ACTION_OPEN_DOCUMENT);
                intent.addCategory(android.content.Intent.CATEGORY_OPENABLE);intent.setType(save?"application/x-puredata":"*/*");
                if(save)intent.putExtra(android.content.Intent.EXTRA_TITLE,"patch.pd");
                main.startActivityForResult(intent,save?PD_SAVE:PD_OPEN);
            }catch(Exception error){main.finishPd(null,error.getMessage());}
        });
    }
    private void finishPd(org.json.JSONObject value,String error){
        if(pdResultPath==null)return;
        try{
            if(value==null)value=new org.json.JSONObject().put("error",error==null?"Document picker cancelled":error);
            java.io.File target=new java.io.File(pdResultPath),part=new java.io.File(pdResultPath+".part");
            try(java.io.FileOutputStream output=new java.io.FileOutputStream(part)){output.write(value.toString().getBytes(java.nio.charset.StandardCharsets.UTF_8));}
            if(!part.renameTo(target))throw new java.io.IOException("Cannot finish document operation");
        }catch(Exception ignored){}finally{pdResultPath=null;pdSaveSource=null;}
    }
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
        if(request==PD_OPEN||request==PD_SAVE){
            if(result!=RESULT_OK||data==null||data.getData()==null){finishPd(null,null);return;}
            try{
                android.net.Uri uri=data.getData();String name="patch.pd";
                try(android.database.Cursor cursor=getContentResolver().query(uri,new String[]{android.provider.OpenableColumns.DISPLAY_NAME},null,null,null)){if(cursor!=null&&cursor.moveToFirst())name=cursor.getString(0);}
                org.json.JSONObject value=new org.json.JSONObject().put("name",name);
                if(request==PD_SAVE){
                    try(java.io.OutputStream output=getContentResolver().openOutputStream(uri,"wt")){if(output==null)throw new java.io.IOException("Cannot write document");output.write(pdSaveSource.getBytes(java.nio.charset.StandardCharsets.UTF_8));}
                    value.put("saved",true);
                }else{
                    byte[] bytes;
                    try(java.io.InputStream input=getContentResolver().openInputStream(uri);java.io.ByteArrayOutputStream output=new java.io.ByteArrayOutputStream()){
                        if(input==null)throw new java.io.IOException("Cannot read document");byte[] chunk=new byte[8192];int size;
                        while((size=input.read(chunk))!=-1){if(output.size()+size>8*1024*1024)throw new java.io.IOException("Patch exceeds 8 MB");output.write(chunk,0,size);}bytes=output.toByteArray();
                    }
                    java.io.File directory=new java.io.File(getFilesDir(),"pd-import");directory.mkdirs();
                    String safeName=new java.io.File(name).getName();
                    try(java.io.FileOutputStream output=new java.io.FileOutputStream(new java.io.File(directory,safeName))){output.write(bytes);}
                    value.put("source",new String(bytes,java.nio.charset.StandardCharsets.UTF_8)).put("directory",directory.getAbsolutePath());
                }
                finishPd(value,null);
            }catch(Exception error){finishPd(null,error.getMessage());}return;
        }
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
