package org.visibledave.brain;

import android.bluetooth.*;
import android.bluetooth.le.*;
import android.os.*;
import java.util.*;
import java.io.ByteArrayOutputStream;
import java.nio.charset.StandardCharsets;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import org.json.JSONObject;

/** Android central: discovers music hosts and carries e_midi session messages. */
final class BleClockClient {
    private final MainActivity activity;
    private final Handler handler=new Handler(Looper.getMainLooper());
    private BluetoothLeScanner scanner;
    private BluetoothGatt gatt;
    private BluetoothGattCharacteristic rx, readyRx;
    private final ArrayDeque<byte[]> frames=new ArrayDeque<>();
    private final ByteArrayOutputStream input=new ByteArrayOutputStream();
    private volatile boolean stopped;
    private boolean busy,ready;
    private long busySince;
    private int writes, lastType;
    private int writePayload=15;
    private volatile int notifications;
    private String node,host;
    private int sequence;
    private volatile long ignoreClockUntil;
    void testClockLoss(){
        ignoreClockUntil=SystemClock.elapsedRealtime()+12000;
        android.util.Log.i("VisibleDaveBLE","Ignoring clock replies for 12 seconds");
    }
    private final Map<Integer,Double> probes=new HashMap<>();
    private final int channel=new java.security.SecureRandom().nextInt();
    BleClockClient(MainActivity activity){this.activity=activity;}
    void start(){try{
        BluetoothAdapter adapter=activity.getSystemService(BluetoothManager.class).getAdapter();
        if(adapter==null||!adapter.isEnabled())throw new IllegalStateException("Turn Bluetooth on before joining");
        scanner=adapter.getBluetoothLeScanner();
        scanner.startScan(Collections.singletonList(new ScanFilter.Builder().setServiceUuid(new ParcelUuid(BleClockServer.SERVICE)).build()),new ScanSettings.Builder().setScanMode(ScanSettings.SCAN_MODE_LOW_LATENCY).build(),scan);
        MainActivity.bleStatus("Scanning for BLE music hosts…");
    }catch(Exception e){fail(e.getMessage());}}
    private final ScanCallback scan=new ScanCallback(){
        @Override public void onScanResult(int type,ScanResult result){
            if(stopped)return;
            BluetoothDevice device=result.getDevice();String name=device.getName();
            if(name==null&&result.getScanRecord()!=null)name=result.getScanRecord().getDeviceName();
            MainActivity.bleFound(device.getAddress(),name==null?"BLE music host":name);
        }
        @Override public void onScanFailed(int error){fail("BLE scan failed ("+error+")");}
    };
    void connect(String address){handler.post(()->{try{
        if(stopped||gatt!=null)return;if(scanner!=null)scanner.stopScan(scan);
        BluetoothAdapter adapter=activity.getSystemService(BluetoothManager.class).getAdapter();
        MainActivity.bleStatus("Connecting BLE clock…");
        gatt=adapter.getRemoteDevice(address).connectGatt(activity,false,callback,BluetoothDevice.TRANSPORT_LE);
    }catch(Exception e){fail(e.getMessage());}});}
    private final ArrayDeque<BluetoothGattService> services=new ArrayDeque<>();
    private boolean discovering, opening, transportInitialized;
    private void subscribe(BluetoothGatt connection){
        BluetoothGattService service=services.poll();
        if(service==null){fail("Music service missing");return;}
        try{
            readyRx=service.getCharacteristic(UUID.fromString("770e3203-65ba-44cc-9e24-816dba9222c0"));
            rx=service.getCharacteristic(BleClockServer.RX);
            BluetoothGattCharacteristic tx=service.getCharacteristic(BleClockServer.TX);
            if(rx==null||tx==null||!connection.setCharacteristicNotification(tx,true))throw new IllegalStateException("Music characteristics unavailable");
            BluetoothGattDescriptor ccc=tx.getDescriptor(BleClockServer.CCC);
            if(ccc==null)throw new IllegalStateException("Notification descriptor missing");
            ccc.setValue(BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE);
            if(!connection.writeDescriptor(ccc))throw new IllegalStateException("Cannot enable BLE notifications");
        }catch(Exception e){
            if(services.isEmpty())fail(e.getMessage());
            else handler.post(()->{if(!stopped)subscribe(connection);});
        }
    }
    private void discover(BluetoothGatt connection){
        if(stopped||discovering)return;
        discovering=true;
        if(!connection.discoverServices())fail("Cannot discover BLE music service");
    }
    private final BluetoothGattCallback callback=new BluetoothGattCallback(){
        @Override public void onConnectionStateChange(BluetoothGatt connection,int result,int state){handler.post(()->{
            if(stopped)return;
            if(result!=BluetoothGatt.GATT_SUCCESS||state==BluetoothProfile.STATE_DISCONNECTED){fail("BLE disconnected; playback paused");return;}
            if(state==BluetoothProfile.STATE_CONNECTED){
                // Negotiate before discovery so the host can send snapshots in fewer notifications.
                if(!connection.requestMtu(517))discover(connection);
                else handler.postDelayed(()->discover(connection),2000);
            }
        });}
        @Override public void onMtuChanged(BluetoothGatt connection,int mtu,int status){
            handler.post(()->{
                // ATT write overhead is 3 bytes, then our 5-byte channel header.
                if(status==BluetoothGatt.GATT_SUCCESS)writePayload=Math.max(15,Math.min(507,mtu-8));
                discover(connection);
            });
        }
        @Override public void onServicesDiscovered(BluetoothGatt connection,int result){handler.post(()->{try{
            if(stopped)return;if(result!=BluetoothGatt.GATT_SUCCESS)throw new IllegalStateException("BLE service discovery failed");
            for(BluetoothGattService candidate:connection.getServices()){
                if(candidate.getUuid().equals(BleClockServer.SERVICE))services.add(candidate);
            }
            subscribe(connection);
        }catch(Exception e){fail(e.getMessage());}});}
        @Override public void onDescriptorWrite(BluetoothGatt connection,BluetoothGattDescriptor descriptor,int result){handler.post(()->{
            if(stopped)return;
            if(result!=BluetoothGatt.GATT_SUCCESS){
                if(services.isEmpty())fail("Cannot subscribe to BLE clock");
                else subscribe(connection);
                return;
            }
            // Notifications may arrive before the channel-open write callback.
            // Create the receiver once, but only poll after the write succeeds.
            if(!transportInitialized){
                MainActivity.bleClientConnected();
                transportInitialized=true;
            }
            connection.requestConnectionPriority(BluetoothGatt.CONNECTION_PRIORITY_HIGH);
            opening=true;
            frames.add(ByteBuffer.allocate(5).order(ByteOrder.LITTLE_ENDIAN).put((byte)7).putInt(channel).array());pump();
            handler.removeCallbacks(poll);
            handler.post(poll);
        });}
        @Override public void onCharacteristicChanged(BluetoothGatt connection,BluetoothGattCharacteristic characteristic){receive(characteristic.getValue());}
        @Override public void onCharacteristicChanged(BluetoothGatt connection,BluetoothGattCharacteristic characteristic,byte[] value){receive(value);}
        @Override public void onCharacteristicWrite(BluetoothGatt connection,BluetoothGattCharacteristic characteristic,int result){handler.post(()->{
            if(stopped)return;
            busy=false;
            if(opening){
                opening=false;
                // A restarted peripheral may leave a stale instance in the central's service list.
                // Retry only the channel-open write, never session commands.
                if(result!=BluetoothGatt.GATT_SUCCESS&&!services.isEmpty()){
                    handler.removeCallbacks(poll);
                    subscribe(connection);
                    return;
                }
                if(result==BluetoothGatt.GATT_SUCCESS){
                    ready=true;
                    MainActivity.bleStatus("Connected over BLE; measuring clock");
                }
            }
            if(result!=BluetoothGatt.GATT_SUCCESS){fail("BLE write failed ("+result+")");return;}
            pump();
        });}
    };
    private synchronized void receive(byte[] value){try{
        if(stopped||value==null)return;
        notifications++;
        if(value.length<5)throw new IllegalStateException("Invalid BLE channel frame");
        if(ByteBuffer.wrap(value).order(ByteOrder.LITTLE_ENDIAN).getInt(1)!=channel)return;
        if(value.length==19&&value[0]==6){
            ByteBuffer packet=ByteBuffer.wrap(value).order(ByteOrder.LITTLE_ENDIAN);int seq=packet.getShort(5)&65535;
            Double t0=probes.remove(seq);if(t0==null||node==null||SystemClock.elapsedRealtime()<ignoreClockUntil)return;
            double t1=packet.getDouble(7),t2=t1+(packet.getInt(15)&0xffffffffL)/1000.;
            JSONObject pong=new JSONObject().put("type","pong").put("node",node).put("host",host).put("t0",t0).put("t1",t1).put("t2",t2);
            if(!MainActivity.bleWriteSession(pong.toString()))throw new IllegalStateException("Clock reply rejected");return;
        }
        if(value[0]!=4)throw new IllegalStateException("Invalid BLE frame");
        for(int i=5;i<value.length;i++){
            if(value[i]==10){String text=new String(input.toByteArray(),StandardCharsets.UTF_8);input.reset();if("pong".equals(new JSONObject(text).optString("type")))continue;if(!MainActivity.bleWriteSession(text))throw new IllegalStateException("Host session packet rejected");}
            else{input.write(value[i]);if(input.size()>4096)throw new IllegalStateException("Host packet exceeds limit");}
        }
    }catch(Exception e){handler.post(()->fail(e.getMessage()));}}
    void packet(String text){handler.post(()->{
        if(stopped||!ready)return;
        try{JSONObject packet=new JSONObject(text);
        // This optional characteristic also signals support for single-write readiness.
        // Keep the original fragmented JSON path for older peripherals.
        if(readyRx!=null && node!=null && "ready".equals(packet.optString("type"))){
            int flags=packet.getInt("group") | (packet.has("application_ready")?128:0);
            int delivery=packet.has("delivery_ms")?(int)Math.round(10*packet.getDouble("delivery_ms")):65535;
            byte[] report=ByteBuffer.allocate(18).order(ByteOrder.LITTLE_ENDIAN)
                .put((byte)9).putInt(channel).put((byte)flags)
                .putShort((short)Math.round(100*packet.getDouble("rtt"))).putShort((short)delivery)
                .putFloat((float)packet.getDouble("offset")).putInt((int)packet.optLong("application_ready",0)).array();
            frames.removeIf(frame -> frame[0]==9);
            frames.addFirst(report);
            pump();return;
        }
        if("ping".equals(packet.optString("type"))){
            if(node==null){node=packet.getString("node");host=packet.getString("host");}
            else {
                // Finish the fragmented identity packet before probing. Never queue
                // stale probes behind a slow ATT write or starve session data.
                if(busy || !frames.isEmpty())return;
                int seq=++sequence&65535;frames.add(ByteBuffer.allocate(7).order(ByteOrder.LITTLE_ENDIAN).put((byte)5).putInt(channel).putShort((short)seq).array());pump();return;}
        }}catch(Exception e){fail("Invalid outgoing session packet");return;}
        byte[] bytes=(text+"\n").getBytes(StandardCharsets.UTF_8);
        if(bytes.length>4097||frames.size()>256){fail("BLE output queue exceeded limit");return;}
        for(int start=0;start<bytes.length;start+=writePayload){int n=Math.min(writePayload,bytes.length-start);byte[] frame=ByteBuffer.allocate(n+5).order(ByteOrder.LITTLE_ENDIAN).put((byte)4).putInt(channel).array();System.arraycopy(bytes,start,frame,5,n);frames.add(frame);}pump();
    });}
    private void pump(){try{
        if(stopped||busy||(!ready&&!opening)||frames.isEmpty())return;
        byte[] frame=frames.remove();
        if(frame.length==7&&frame[0]==5){synchronized(this){if(probes.size()>=16)probes.clear();probes.put(ByteBuffer.wrap(frame).order(ByteOrder.LITTLE_ENDIAN).getShort(5)&65535,MainActivity.bleClockNow());}}
        BluetoothGattCharacteristic dest=frame[0]==9?readyRx:rx;
        dest.setWriteType(BluetoothGattCharacteristic.WRITE_TYPE_DEFAULT);dest.setValue(frame);
        lastType=frame[0];
        writes++;
        busy=true;busySince=SystemClock.elapsedRealtime();if(!gatt.writeCharacteristic(dest))throw new IllegalStateException("BLE write could not start");
    }catch(Exception e){fail(e.getMessage());}}
    private final Runnable poll=new Runnable(){public void run(){
        if(stopped)return;if(busy&&SystemClock.elapsedRealtime()-busySince>15000){android.util.Log.w("DaveGatt","No ACK on write "+writes+" type "+lastType+" notifications "+notifications+" queued "+frames.size());fail("BLE write timed out");return;}
        if(ready&&frames.size()<32)MainActivity.blePollSession();pump();handler.postDelayed(this,10);
    }};
    private void fail(String reason){MainActivity.bleStatus("BLE: "+reason);stop();}
    void stop(){stopped=true;handler.removeCallbacksAndMessages(null);try{if(scanner!=null)scanner.stopScan(scan);if(gatt!=null){gatt.disconnect();gatt.close();}}catch(Exception ignored){}MainActivity.bleClientDisconnected();}
}
