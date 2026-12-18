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
        android.webkit.WebView.setWebContentsDebuggingEnabled((getApplicationInfo().flags & android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE) != 0);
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

    public static boolean scanRequested(android.app.Activity activity) {
        android.content.Intent intent=activity.getIntent();
        if(intent==null)return false;
        android.net.Uri uri=intent.getData();
        return intent.getBooleanExtra("scan",false) || (uri!=null && uri.getQueryParameterNames().contains("scan"));
    }
    private final android.webkit.WebView[] referencePlayers=new android.webkit.WebView[4];
    private final android.widget.PopupWindow[] referenceWindows=new android.widget.PopupWindow[4];
    private boolean referenceResumed;
    private final int[][] referenceRects=new int[4][4];
    private final boolean[] referenceVisible=new boolean[4];
    private final String[] referenceCommands=new String[4];
    private static final java.util.concurrent.atomic.AtomicInteger referenceScroll=new java.util.concurrent.atomic.AtomicInteger();
    public static float takeReferenceScroll(){return referenceScroll.getAndSet(0)/1024f;}
    private static final java.util.concurrent.atomic.AtomicInteger referenceStart=new java.util.concurrent.atomic.AtomicInteger();
    private static final java.util.concurrent.atomic.AtomicIntegerArray referenceStatuses=new java.util.concurrent.atomic.AtomicIntegerArray(4);
    public static int referenceStatus(int index){return index>=0&&index<4?referenceStatuses.get(index):0;}
    public static int takeReferenceStart(){return referenceStart.getAndSet(0);}
    public final class ReferenceBridge {
        @android.webkit.JavascriptInterface public void started(int index){if(index>=0&&index<2)referenceStart.set(index+1);}
        @android.webkit.JavascriptInterface public void status(int index,int status){if(index>=0&&index<4)referenceStatuses.set(index,status);}
    }
    public static void referenceVideo(android.app.Activity activity,int index,int x,int y,int width,int height,boolean visible,String command,String html) {
        MainActivity main=(MainActivity)activity;if(index<0||index>=4)return;
        main.runOnUiThread(()->{
            boolean ready=false,audible=false;try{org.json.JSONObject state=new org.json.JSONObject(command);ready=state.optBoolean("ready",false);audible=state.optBoolean("running",false)&&state.optBoolean("audible",false);}catch(org.json.JSONException ignored){}
            main.referenceVisible[index]=visible&&(ready||audible);main.referenceCommands[index]=command;
            main.referenceRects[index]=new int[]{x,y,width,height};
            if(!main.referenceResumed)return;
            android.webkit.WebView view=main.referencePlayers[index];
            if(!visible){if(view!=null){view.evaluateJavascript("window.referenceCommand&&window.referenceCommand({running:false,audible:false,suspend:true})",null);main.referenceWindows[index].dismiss();}return;}
            if(view==null){
                view=new android.webkit.WebView(main);main.referencePlayers[index]=view;
                view.setBackgroundColor(android.graphics.Color.BLACK);view.getSettings().setJavaScriptEnabled(true);
                view.getSettings().setDomStorageEnabled(true);
                // Playback is requested explicitly by the Scan Video button or the player's Play control.
                view.getSettings().setMediaPlaybackRequiresUserGesture(false);
                view.addJavascriptInterface(main.new ReferenceBridge(),"ReferenceBridge");
                final float density=main.getResources().getDisplayMetrics().density;
                view.setOnGenericMotionListener((v,e)->{
                    if(e.getAction()==android.view.MotionEvent.ACTION_SCROLL){referenceScroll.addAndGet(Math.round(-e.getAxisValue(android.view.MotionEvent.AXIS_VSCROLL)*48*1024));return true;}return false;
                });
                view.setOnTouchListener(new android.view.View.OnTouchListener(){
                    float startX,startY,lastY;boolean scrolling;
                    public boolean onTouch(android.view.View v,android.view.MotionEvent e){
                        float x=e.getRawX(),y=e.getRawY();int action=e.getActionMasked();
                        if(action==android.view.MotionEvent.ACTION_DOWN){startX=x;startY=lastY=y;scrolling=false;return false;}
                        if(action==android.view.MotionEvent.ACTION_MOVE){
                            if(!scrolling && Math.abs(y-startY)>8*density && Math.abs(y-startY)>Math.abs(x-startX)){
                                scrolling=true;android.view.MotionEvent cancel=android.view.MotionEvent.obtain(e);cancel.setAction(android.view.MotionEvent.ACTION_CANCEL);((android.webkit.WebView)v).onTouchEvent(cancel);cancel.recycle();
                            }
                            if(scrolling){referenceScroll.addAndGet(Math.round((lastY-y)/density*1024));lastY=y;return true;}
                        }
                        return scrolling;
                    }
                });
                view.setWebViewClient(new android.webkit.WebViewClient());view.setWebChromeClient(new android.webkit.WebChromeClient());
                // NativeActivity owns the window surface; ordinary child views cannot draw
                // above it. Each player needs its own Android window surface.
                android.widget.PopupWindow popup=new android.widget.PopupWindow(view,width,height,false);
                popup.setBackgroundDrawable(new android.graphics.drawable.ColorDrawable(android.graphics.Color.TRANSPARENT));
                popup.setOutsideTouchable(false);popup.setClippingEnabled(true);popup.setTouchable(false);
                view.setFocusable(false);view.setFocusableInTouchMode(false);view.setAlpha(0.5f);
                main.referenceWindows[index]=popup;
                view.loadDataWithBaseURL("https://"+main.getPackageName()+"/reference-player.html?index="+index,html,"text/html","utf-8",null);
            }
            view.setAlpha(ready?0.5f:0f);
            if(ready||audible)main.showReferenceWindow(index);else {
                main.referenceWindows[index].dismiss();
                view.measure(android.view.View.MeasureSpec.makeMeasureSpec(width,android.view.View.MeasureSpec.EXACTLY),android.view.View.MeasureSpec.makeMeasureSpec(height,android.view.View.MeasureSpec.EXACTLY));
                view.layout(0,0,width,height);
            }
            view.evaluateJavascript("window.referenceCommand&&window.referenceCommand("+command+")",null);
        });
    }
    private void showReferenceWindow(int index) {
        int[] r=referenceRects[index];android.widget.PopupWindow popup=referenceWindows[index];
        if(popup.isShowing())popup.update(r[0],r[1],r[2],r[3]);
        else {popup.setWidth(r[2]);popup.setHeight(r[3]);popup.showAtLocation(findViewById(android.R.id.content),android.view.Gravity.TOP|android.view.Gravity.LEFT,r[0],r[1]);}
    }
    private void pauseReferencePlayers(){
        referenceResumed=false;
        for(int i=0;i<4;i++){android.webkit.WebView view=referencePlayers[i];if(view!=null){
            view.evaluateJavascript("window.referenceCommand&&window.referenceCommand({running:false,audible:false,suspend:true})",null);
            referenceWindows[i].dismiss();
        }}
    }
    private void removeReferencePlayer(){for(int i=0;i<4;i++){android.webkit.WebView view=referencePlayers[i];if(view!=null){referenceWindows[i].dismiss();view.loadUrl("about:blank");view.destroy();referencePlayers[i]=null;}}}
    @Override protected void onResume(){
        super.onResume();referenceResumed=true;
        for(int i=0;i<4;i++){android.webkit.WebView view=referencePlayers[i];if(view!=null&&referenceVisible[i]){
            showReferenceWindow(i);view.evaluateJavascript("window.referenceCommand&&window.referenceCommand("+referenceCommands[i]+")",null);
        }}
    }
    @Override protected void onDestroy(){removeReferencePlayer();super.onDestroy();}

    private static final int PRINT_EXPORT=6412;
    private String pendingPrintExport;
    public static void savePrintExport(android.app.Activity activity,String path) {
        MainActivity main=(MainActivity)activity;
        main.runOnUiThread(()->{
            main.pendingPrintExport=path;
            try {
                android.content.Intent intent=new android.content.Intent(android.content.Intent.ACTION_CREATE_DOCUMENT);
                intent.addCategory(android.content.Intent.CATEGORY_OPENABLE);
                intent.setType(path.endsWith(".3mf") ? "model/3mf" : "application/zip");
                intent.putExtra(android.content.Intent.EXTRA_TITLE,new java.io.File(path).getName());
                main.startActivityForResult(intent,PRINT_EXPORT);
            } catch(Exception error) {main.pendingPrintExport=null;android.widget.Toast.makeText(main,error.getMessage(),android.widget.Toast.LENGTH_LONG).show();}
        });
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
        if(request==PRINT_EXPORT) {
            String path=pendingPrintExport;pendingPrintExport=null;
            if(result!=RESULT_OK || data==null || data.getData()==null || path==null)return;
            android.net.Uri uri=data.getData();
            new Thread(()->{
                String message;
                try(java.io.InputStream input=new java.io.FileInputStream(path);
                    java.io.OutputStream output=getContentResolver().openOutputStream(uri)) {
                    if(output==null)throw new java.io.IOException("Cannot open destination");
                    byte[] buffer=new byte[65536];int count;
                    while((count=input.read(buffer))!=-1)output.write(buffer,0,count);
                    message="Print set saved";
                }catch(Exception error){message="Save failed: "+error.getMessage();}
                String toast=message;runOnUiThread(()->android.widget.Toast.makeText(this,toast,android.widget.Toast.LENGTH_LONG).show());
            },"print-export").start();
        } else if(request==QR_CAMERA) {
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
        pauseReferencePlayers();
        if (hasMusicSession()) {
            android.content.Intent service = new android.content.Intent(this, MusicService.class);
            startForegroundService(service);
        }
        super.onPause();
    }
}
