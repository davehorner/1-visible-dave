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

    private android.net.ConnectivityManager.NetworkCallback musicWifiCallback;
    private String[] pendingMusicWifi;
    private static final int WIFI_PERMISSION=6406;
    public static void releaseMusicWifi(android.app.Activity activity) {
        MainActivity main=(MainActivity)activity;
        main.runOnUiThread(()->{
            android.net.ConnectivityManager manager=(android.net.ConnectivityManager)main.getSystemService(CONNECTIVITY_SERVICE);
            if(main.musicWifiCallback!=null){try{manager.unregisterNetworkCallback(main.musicWifiCallback);}catch(Exception ignored){}main.musicWifiCallback=null;}
            manager.bindProcessToNetwork(null);
        });
    }
    public static void joinMusicWifi(android.app.Activity activity,String ssid,String password,String security,String path) {
        MainActivity main=(MainActivity)activity;
        main.runOnUiThread(()->{
            main.pendingMusicWifi=new String[]{ssid,password,security,path};
            if(android.os.Build.VERSION.SDK_INT<29){main.finishMusicWifi(false,"Connect to the hotspot in Wi-Fi settings, then retry Join music.");return;}
            String permission=android.os.Build.VERSION.SDK_INT>=33?"android.permission.NEARBY_WIFI_DEVICES":"android.permission.ACCESS_FINE_LOCATION";
            if(main.checkSelfPermission(permission)!=android.content.pm.PackageManager.PERMISSION_GRANTED){main.requestPermissions(new String[]{permission},WIFI_PERMISSION);return;}
            main.requestMusicWifi();
        });
    }
    private void finishMusicWifi(boolean connected,String error) {
        if(pendingMusicWifi==null)return;
        try {
            org.json.JSONObject result=new org.json.JSONObject();
            if(connected)result.put("connected",true);else result.put("error",error==null?"Hotspot connection was not approved":error);
            java.io.File target=new java.io.File(pendingMusicWifi[3]),temporary=new java.io.File(pendingMusicWifi[3]+".part");
            try(java.io.FileOutputStream file=new java.io.FileOutputStream(temporary)){file.write(result.toString().getBytes(java.nio.charset.StandardCharsets.UTF_8));}
            if(!temporary.renameTo(target))throw new java.io.IOException("Cannot finish Wi-Fi result");
        }catch(Exception ignored){}finally{pendingMusicWifi=null;}
    }
    @Override public void onRequestPermissionsResult(int request,String[] permissions,int[] results) {
        super.onRequestPermissionsResult(request,permissions,results);
        if(request==WIFI_PERMISSION){if(results.length>0 && results[0]==android.content.pm.PackageManager.PERMISSION_GRANTED)requestMusicWifi();else finishMusicWifi(false,"Wi-Fi permission was denied. Connect in settings, then retry Join music.");}
    }
    private void requestMusicWifi() {
        if(pendingMusicWifi==null || android.os.Build.VERSION.SDK_INT<29)return;
        try {
            android.net.ConnectivityManager manager=(android.net.ConnectivityManager)getSystemService(CONNECTIVITY_SERVICE);
            if(musicWifiCallback!=null){try{manager.unregisterNetworkCallback(musicWifiCallback);}catch(Exception ignored){}musicWifiCallback=null;manager.bindProcessToNetwork(null);}
            android.net.wifi.WifiNetworkSpecifier.Builder builder=new android.net.wifi.WifiNetworkSpecifier.Builder().setSsid(pendingMusicWifi[0]);
            if("wpa3".equals(pendingMusicWifi[2]))builder.setWpa3Passphrase(pendingMusicWifi[1]);else if(!"open".equals(pendingMusicWifi[2]))builder.setWpa2Passphrase(pendingMusicWifi[1]);
            android.net.NetworkRequest request=new android.net.NetworkRequest.Builder().addTransportType(android.net.NetworkCapabilities.TRANSPORT_WIFI).removeCapability(android.net.NetworkCapabilities.NET_CAPABILITY_INTERNET).setNetworkSpecifier(builder.build()).build();
            musicWifiCallback=new android.net.ConnectivityManager.NetworkCallback(){
                @Override public void onAvailable(android.net.Network network){runOnUiThread(()->{boolean bound=manager.bindProcessToNetwork(network);finishMusicWifi(bound,bound?null:"Cannot use this hotspot connection");});}
                @Override public void onUnavailable(){runOnUiThread(()->finishMusicWifi(false,"Hotspot unavailable or connection not approved. Retry on the same Wi-Fi."));}
                @Override public void onLost(android.net.Network network){manager.bindProcessToNetwork(null);}
            };
            manager.requestNetwork(request,musicWifiCallback,60000);
        }catch(Exception error){finishMusicWifi(false,"Unable to join hotspot. Connect in Wi-Fi settings, then retry Join music.");}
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
