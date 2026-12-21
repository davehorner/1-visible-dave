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
    public static native boolean blePeerWrite(String key,byte[] packet);
    public static native void blePeerPoll(String key);
    public static void deliverBlePeerPacket(android.app.Activity activity,String key,byte[] packet,boolean snapshot){MainActivity main=(MainActivity)activity;if(main.bleServer!=null)main.bleServer.packet(key,packet,snapshot);}
    public static native void bleDisconnected();
    public static native double bleClockNow();
    public static native void bleClockHeartbeat();
    public static native void blePollSession();
    public static native boolean bleWriteSession(byte[] packet);
    public static native boolean blePong(byte[] identity,double t0,double t1,double t2);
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
    public static void deliverBlePacket(android.app.Activity activity,byte[] packet,byte[] compact){
        MainActivity main=(MainActivity)activity;
        if(main.bleClient!=null)main.bleClient.packet(packet,compact);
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
    private static native void bleJoinNamed(String name);
    private void testAction(android.content.Intent intent) {
        if ((getApplicationInfo().flags & android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE) != 0
            && intent != null && intent.hasExtra("ble-join")) {
            String name=intent.getStringExtra("ble-join");
            intent.removeExtra("ble-join");
            if(name!=null && !name.trim().isEmpty() && name.length()<=248) {
                bleJoinNamed(name.trim());
            } else {
                android.util.Log.w("VisibleDaveBLE","Expected a nonempty BLE host name");
            }
            return;
        }
        if ((getApplicationInfo().flags & android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE) != 0
            && intent != null && intent.getBooleanExtra("video-renderer-crash-test",false)) {
            intent.removeExtra("video-renderer-crash-test");
            if(referenceHost!=null){
                android.util.Log.i("VisibleDaveVideo","Testing renderer-loss recovery");
                referenceHost.loadUrl("chrome://crash");
            }
        }
        if ((getApplicationInfo().flags & android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE) != 0
            && intent != null && intent.hasExtra("emidi-test")) {
            int action=intent.getIntExtra("emidi-test",0);
            intent.removeExtra("emidi-test");
            // Repeated activity launches call onPause and interrupt the very
            // decoders being measured. Sample in place for a bounded run.
            if(action==249){
                referenceHandler.removeCallbacks(scanSampler);
                remainingSamples=90;
                referenceHandler.postDelayed(scanSampler,500);
                return;
            }
            if(action==247 && referenceHost!=null){referenceHost.loadUrl("about:blank");return;}
            if(action==246 && bleClient!=null){bleClient.testClockLoss();return;}
            networkTestCommand(action);
        }
    }

    public static boolean scanRequested(android.app.Activity activity) {
        android.content.Intent intent=activity.getIntent();
        if(intent==null)return false;
        android.net.Uri uri=intent.getData();
        return intent.getBooleanExtra("scan",false) || (uri!=null && uri.getQueryParameterNames().contains("scan"));
    }
    // One WebContents owns audio focus for every source and wall mirror.
    private android.webkit.WebView referenceHost;
    private android.widget.PopupWindow referenceWindow;
    private boolean referenceResumed, referenceHostReady, referenceEvaluating;
    private volatile String referenceTemplate;
    private String referenceEvaluated;
    private int referenceGeneration;
    private static final String REFERENCE_URL="https://org.visibledave.brain/reference-host.html";
    private final android.os.Handler referenceHandler=new android.os.Handler(android.os.Looper.getMainLooper());
    private int remainingSamples;
    private final Runnable scanSampler=new Runnable(){
        @Override public void run(){
            if(!referenceResumed || remainingSamples<=0)return;
            networkTestCommand(239);
            if(--remainingSamples>0)referenceHandler.postDelayed(this,500);
        }
    };
    private final Runnable referenceWatchdog=this::checkReferencePage;
    private boolean referenceCheckPending;
    private long lastReferenceAck;
    private void checkReferencePage(){
        referenceCheckPending=false;
        if(referenceHost==null||!referenceResumed)return;
        boolean wanted=false;
        for(boolean visible:referenceVisible)wanted|=visible;
        if(!wanted)return;
        long silence=android.os.SystemClock.elapsedRealtime()-lastReferenceAck;
        if(referenceHostReady && silence<6000){
            armReferenceWatchdog(6000-silence);
            return;
        }
        if(!referenceHostReady||referenceEvaluating){
            android.util.Log.w("VisibleDaveVideo","Player page stalled; reloading local host");
            loadReferencePage();
            return;
        }
        // A discarded document can be blank even if the last command was acknowledged.
        referenceEvaluated=null;
        pumpReferenceCommands();
    }
    private void armReferenceWatchdog(long millis){
        if(referenceCheckPending)return;
        referenceCheckPending=true;
        referenceHandler.postDelayed(referenceWatchdog,millis);
    }
    private void loadReferencePage(){
        referenceGeneration++;
        referenceHostReady=false;referenceEvaluating=false;referenceEvaluated=null;
        referenceHandler.removeCallbacks(referenceWatchdog);referenceCheckPending=false;
        for(int i=0;i<4;i++)referenceStatuses.set(i,0);
        synchronized(MainActivity.class){java.util.Arrays.fill(videoAt,0);}
        referenceHost.loadUrl(REFERENCE_URL);
        armReferenceWatchdog(6000);
    }
    private final int[][] referenceRects=new int[4][4];
    private final boolean[] referenceVisible=new boolean[4];
    private final String[] referenceCommands=new String[4];
    private final Runnable[] referencePending=new Runnable[4];
    private final boolean[] referenceQueued=new boolean[4];
    private static final java.util.concurrent.atomic.AtomicInteger referenceScroll=new java.util.concurrent.atomic.AtomicInteger();
    public static float takeReferenceScroll(){return referenceScroll.getAndSet(0)/1024f;}
    private static final java.util.concurrent.atomic.AtomicInteger referenceStart=new java.util.concurrent.atomic.AtomicInteger();
    private static final java.util.concurrent.atomic.AtomicInteger referencePrepared=new java.util.concurrent.atomic.AtomicInteger();
    private static final java.util.concurrent.atomic.AtomicIntegerArray referenceStatuses=new java.util.concurrent.atomic.AtomicIntegerArray(4);
    public static int referenceStatus(int index){return index>=0&&index<4?referenceStatuses.get(index):0;}
    public static int takeReferencePrepared(){return referencePrepared.getAndSet(0);}
    private static final java.util.concurrent.atomic.AtomicInteger referenceEnd=new java.util.concurrent.atomic.AtomicInteger();
    public static int takeReferenceEnd(){return referenceEnd.getAndSet(0);}
    public static int takeReferenceStart(){return referenceStart.getAndSet(0);}
    private static final double[] videoSeconds = new double[2];
    private static final long[] videoAt = new long[2];
    private static final boolean[] videoPlaying = new boolean[2];
    public static synchronized boolean referencePlaying(int index) {
        return index>=0 && index<2 && videoPlaying[index]
            && android.os.SystemClock.elapsedRealtime()-videoAt[index]<1000;
    }
    public static synchronized double referencePosition(int index) {
        if(index<0 || index>=2 || videoAt[index]==0)return -1;
        long age=android.os.SystemClock.elapsedRealtime()-videoAt[index];
        return age>2000 ? -1 : videoSeconds[index]+(videoPlaying[index]?age/1000.0:0);
    }
    public final class ReferenceBridge {
        @android.webkit.JavascriptInterface public void aligned(int index,double errorMs) {
            if ((getApplicationInfo().flags & android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE) != 0)
                android.util.Log.i("ScanVideo","unmute player="+index+" error_ms="+errorMs);
        }
        @android.webkit.JavascriptInterface public void position(int index,double seconds,boolean playing) {
            if(index<0 || index>=2 || !Double.isFinite(seconds) || seconds<0)return;
            synchronized(MainActivity.class){
                videoSeconds[index]=seconds;
                videoAt[index]=android.os.SystemClock.elapsedRealtime();
                videoPlaying[index]=playing;
            }
        }
        @android.webkit.JavascriptInterface public void prepared(int index){if(index>=0&&index<2)referencePrepared.set(index+1);}
        @android.webkit.JavascriptInterface public void ended(int turn){referenceEnd.set(turn);}
        @android.webkit.JavascriptInterface public void started(int index){if(index>=0&&index<2)referenceStart.set(index+1);}
        @android.webkit.JavascriptInterface public void status(int index,int status){if(index>=0&&index<4)referenceStatuses.set(index,status);}
    }
    public static void referenceVideo(android.app.Activity activity,int index,int x,int y,int width,int height,boolean visible,String command,String html) {
        MainActivity main=(MainActivity)activity;if(index<0||index>=4)return;
        synchronized(main.referencePending){
            main.referencePending[index]=()->main.applyReferenceVideo(index,x,y,width,height,visible,command,html);
            if(main.referenceQueued[index])return;
            main.referenceQueued[index]=true;
        }
        main.runOnUiThread(()->{
            Runnable latest;
            synchronized(main.referencePending){latest=main.referencePending[index];main.referencePending[index]=null;main.referenceQueued[index]=false;}
            if(latest!=null)latest.run();
        });
    }
    private void applyReferenceVideo(int index,int x,int y,int width,int height,boolean visible,String command,String html) {
        referenceVisible[index]=visible;referenceCommands[index]=command;referenceRects[index]=new int[]{x,y,width,height};
        if(referenceTemplate==null)referenceTemplate=html;
        if(!referenceResumed)return;
        if(referenceHost==null){
            if(!visible)return;
            referenceHost=new android.webkit.WebView(this);
            referenceHost.setBackgroundColor(android.graphics.Color.TRANSPARENT);
            referenceHost.setRendererPriorityPolicy(android.webkit.WebView.RENDERER_PRIORITY_IMPORTANT,false);
            referenceHost.getSettings().setJavaScriptEnabled(true);
            referenceHost.getSettings().setDomStorageEnabled(true);
            referenceHost.getSettings().setMediaPlaybackRequiresUserGesture(false);
            referenceHost.addJavascriptInterface(new ReferenceBridge(),"ReferenceBridge");
            referenceHost.setFocusable(false);referenceHost.setFocusableInTouchMode(false);
            referenceHost.setWebChromeClient(new android.webkit.WebChromeClient());
            referenceHost.setWebViewClient(new android.webkit.WebViewClient(){
                @Override public android.webkit.WebResourceResponse shouldInterceptRequest(android.webkit.WebView view,android.webkit.WebResourceRequest request){
                    android.net.Uri uri=request.getUrl();
                    if(REFERENCE_URL.equals(uri.toString())){
                        try{return new android.webkit.WebResourceResponse("text/html","utf-8",getAssets().open("reference-host.html"));}
                        catch(java.io.IOException error){throw new IllegalStateException("Missing reference player host",error);}
                    }
                    if("org.visibledave.brain".equals(uri.getHost())&&"/reference-player.html".equals(uri.getPath())){
                        return new android.webkit.WebResourceResponse("text/html","utf-8",new java.io.ByteArrayInputStream(referenceTemplate.getBytes(java.nio.charset.StandardCharsets.UTF_8)));
                    }
                    return null;
                }
                @Override public boolean onRenderProcessGone(android.webkit.WebView view,android.webkit.RenderProcessGoneDetail detail){
                    android.util.Log.e("VisibleDaveVideo","WebView renderer lost; crashed="+detail.didCrash()+", priority="+detail.rendererPriorityAtExit());
                    if(view!=referenceHost){view.destroy();return true;}
                    removeReferencePlayer();
                    for(int i=0;i<4;i++)referenceStatuses.set(i,0);
                    // Return from Chromium's loss callback before creating a replacement renderer.
                    new android.os.Handler(android.os.Looper.getMainLooper()).postDelayed(()->{
                        if(!referenceResumed||referenceHost!=null)return;
                        for(int i=0;i<4;i++){if(referenceVisible[i]&&referenceCommands[i]!=null){
                            int[] r=referenceRects[i];applyReferenceVideo(i,r[0],r[1],r[2],r[3],true,referenceCommands[i],referenceTemplate);break;
                        }}
                    },250);
                    return true;
                }
                @Override public void onPageFinished(android.webkit.WebView view,String url){
                    if(view!=referenceHost)return;
                    if(!REFERENCE_URL.equals(url)){
                        referenceHostReady=false;
                        armReferenceWatchdog(1500);
                        return;
                    }
                    referenceHostReady=true;referenceEvaluated=null;pumpReferenceCommands();
                }
            });
            referenceWindow=new android.widget.PopupWindow(referenceHost,1,1,false);
            referenceWindow.setBackgroundDrawable(new android.graphics.drawable.ColorDrawable(android.graphics.Color.TRANSPARENT));
            referenceWindow.setOutsideTouchable(false);referenceWindow.setClippingEnabled(true);referenceWindow.setTouchable(false);
            loadReferencePage();
        }
        showReferenceWindow();pumpReferenceCommands();
    }
    private void showReferenceWindow(){
        if(referenceWindow==null||!referenceResumed)return;
        android.util.DisplayMetrics metrics=getResources().getDisplayMetrics();
        if(referenceWindow.isShowing())referenceWindow.update(0,0,metrics.widthPixels,metrics.heightPixels);
        else {referenceWindow.setWidth(metrics.widthPixels);referenceWindow.setHeight(metrics.heightPixels);referenceWindow.showAtLocation(findViewById(android.R.id.content),android.view.Gravity.TOP|android.view.Gravity.LEFT,0,0);}
    }
    private void pumpReferenceCommands(){
        if(referenceHost==null||!referenceResumed)return;
        armReferenceWatchdog(6000);
        if(!referenceHostReady||referenceEvaluating)return;
        org.json.JSONArray updates=new org.json.JSONArray();float density=getResources().getDisplayMetrics().density;
        int[] hostOrigin=new int[2];referenceHost.getLocationOnScreen(hostOrigin);
        try{for(int i=0;i<4;i++){if(referenceCommands[i]==null)continue;
            int[] r=referenceRects[i];org.json.JSONObject entry=new org.json.JSONObject();
            entry.put("index",i);entry.put("visible",referenceVisible[i]);entry.put("state",new org.json.JSONObject(referenceCommands[i]));
            entry.put("x",(r[0]-hostOrigin[0])/density);entry.put("y",(r[1]-hostOrigin[1])/density);entry.put("width",r[2]/density);entry.put("height",r[3]/density);updates.put(entry);
        }}catch(org.json.JSONException error){return;}
        String command=updates.toString();if(command.equals(referenceEvaluated))return;
        referenceEvaluating=true;android.webkit.WebView current=referenceHost;
        int generation=referenceGeneration;
        current.evaluateJavascript("typeof window.referenceUpdate==='function' && (window.referenceUpdate("+command+"),true)",result->{
            if(current!=referenceHost||generation!=referenceGeneration)return;
            referenceEvaluating=false;
            if(!"true".equals(result)){
                referenceHostReady=false;
                android.util.Log.w("VisibleDaveVideo","Player document did not accept update");
                return;
            }
            lastReferenceAck=android.os.SystemClock.elapsedRealtime();
            referenceEvaluated=command;pumpReferenceCommands();
        });
    }
    private void pauseReferencePlayers(){
        referenceResumed=false;referenceEvaluated=null;
        if(referenceHost!=null)referenceHost.evaluateJavascript("window.referencePause&&window.referencePause()",null);
        if(referenceWindow!=null)referenceWindow.dismiss();
    }
    private void removeReferencePlayer(){
        if(referenceWindow!=null)referenceWindow.dismiss();
        referenceHandler.removeCallbacks(referenceWatchdog);referenceCheckPending=false;
        if(referenceHost!=null){referenceHost.destroy();referenceHost=null;}
        referenceHostReady=false;referenceEvaluating=false;referenceEvaluated=null;
    }
    @Override protected void onResume(){super.onResume();referenceResumed=true;showReferenceWindow();pumpReferenceCommands();}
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
        referenceHandler.removeCallbacks(scanSampler);
        pauseReferencePlayers();
        if (hasMusicSession()) {
            android.content.Intent service = new android.content.Intent(this, MusicService.class);
            startForegroundService(service);
        }
        super.onPause();
    }
}
