package org.visibledave.brain;

import android.bluetooth.*;
import android.bluetooth.le.*;
import android.os.*;
import java.nio.*;
import java.io.ByteArrayOutputStream;
import java.util.*;

/** Multiplexed GATT clock sessions, including multiple apps on one central. */
final class BleClockServer {
    static final UUID SERVICE=UUID.fromString("770e3200-65ba-44cc-9e24-816dba9222c0");
    static final UUID RX=UUID.fromString("770e3201-65ba-44cc-9e24-816dba9222c0");
    static final UUID TX=UUID.fromString("770e3202-65ba-44cc-9e24-816dba9222c0");
    static final UUID CCC=UUID.fromString("00002902-0000-1000-8000-00805f9b34fb");
    private final MainActivity activity;
    private final Handler handler=new Handler(Looper.getMainLooper());
    private BluetoothGattServer server;
    private BluetoothLeAdvertiser advertiser;
    private BluetoothGattCharacteristic output;
    private final Map<BluetoothDevice,Link> links=new HashMap<>();
    private final Map<String,Peer> peers=new HashMap<>();
    private final ArrayDeque<String> order=new ArrayDeque<>();
    private volatile boolean stopped;
    private boolean busy;
    private String inFlight;
    private BluetoothDevice sending;
    private long busySince;
    private static final class Link {int mtu=23;boolean subscribed;}
    private static final class Probe {final int sequence;final double t1;Probe(int sequence,double t1){this.sequence=sequence;this.t1=t1;}}
    private static final class Peer {
        final BluetoothDevice device;final int channel;final String key;
        final ByteArrayOutputStream input=new ByteArrayOutputStream();
        final ArrayDeque<byte[]> output=new ArrayDeque<>();
        final ArrayDeque<Probe> clocks=new ArrayDeque<>();
        long seen=SystemClock.elapsedRealtime(),progress;
        boolean bound;
        byte[] waitingSnapshot;
        Peer(BluetoothDevice device,int channel){this.device=device;this.channel=channel;key=key(device,channel);}
    }
    private static String key(BluetoothDevice device,int channel){return device.getAddress()+":"+Integer.toUnsignedString(channel);}
    BleClockServer(MainActivity activity){this.activity=activity;}
    private static void trace(String text){android.util.Log.d("VisibleDaveBLE",text);}
    private void status(){MainActivity.bleStatus("Hosting BLE clock · "+peers.size()+" connected client(s)");}
    private void fail(String reason){MainActivity.bleStatus("BLE: "+reason);stop();}
    private void remove(String key){
        if(peers.remove(key)!=null)MainActivity.blePeerClose(key);
        order.remove(key);status();
    }
    private void removeDevice(BluetoothDevice device){
        links.remove(device);
        for(Peer peer:new ArrayList<>(peers.values()))if(peer.device.equals(device))remove(peer.key);
        if(device.equals(sending)){busy=false;inFlight=null;sending=null;}
    }
    void start(){try{
        BluetoothManager manager=activity.getSystemService(BluetoothManager.class);
        BluetoothAdapter adapter=manager==null?null:manager.getAdapter();
        if(adapter==null||!adapter.isEnabled())throw new IllegalStateException("Turn on Bluetooth before hosting");
        advertiser=adapter.getBluetoothLeAdvertiser();
        if(advertiser==null)throw new IllegalStateException("This phone cannot host a BLE clock");
        server=manager.openGattServer(activity,callback);
        if(server==null)throw new IllegalStateException("Cannot open the BLE music service");
        BluetoothGattService service=new BluetoothGattService(SERVICE,BluetoothGattService.SERVICE_TYPE_PRIMARY);
        service.addCharacteristic(new BluetoothGattCharacteristic(RX,BluetoothGattCharacteristic.PROPERTY_WRITE,BluetoothGattCharacteristic.PERMISSION_WRITE));
        output=new BluetoothGattCharacteristic(TX,BluetoothGattCharacteristic.PROPERTY_NOTIFY,0);
        output.addDescriptor(new BluetoothGattDescriptor(CCC,BluetoothGattDescriptor.PERMISSION_READ|BluetoothGattDescriptor.PERMISSION_WRITE));
        service.addCharacteristic(output);
        if(!server.addService(service))throw new IllegalStateException("Cannot register the BLE music service");
        handler.post(poll);
    }catch(Exception error){fail(error.getMessage());}}
    private final AdvertiseCallback advertising=new AdvertiseCallback(){
        @Override public void onStartSuccess(AdvertiseSettings settings){status();}
        @Override public void onStartFailure(int code){handler.post(()->fail("Advertising failed ("+code+")"));}
    };
    private final BluetoothGattServerCallback callback=new BluetoothGattServerCallback(){
        @Override public void onServiceAdded(int result,BluetoothGattService service){handler.post(()->{
            if(stopped)return;
            if(result!=BluetoothGatt.GATT_SUCCESS){fail("Music service registration failed");return;}
            try{
                AdvertiseSettings settings=new AdvertiseSettings.Builder().setAdvertiseMode(AdvertiseSettings.ADVERTISE_MODE_LOW_LATENCY).setConnectable(true).setTimeout(0).build();
                AdvertiseData data=new AdvertiseData.Builder().addServiceUuid(new ParcelUuid(SERVICE)).build();
                AdvertiseData scan=new AdvertiseData.Builder().setIncludeDeviceName(true).build();
                advertiser.startAdvertising(settings,data,scan,advertising);
            }catch(Exception error){fail(error.getMessage());}
        });}
        @Override public void onConnectionStateChange(BluetoothDevice device,int result,int state){handler.post(()->{
            if(stopped)return;
            if(state==BluetoothProfile.STATE_CONNECTED)links.computeIfAbsent(device,d->new Link());
            else if(state==BluetoothProfile.STATE_DISCONNECTED)removeDevice(device);
        });}
        @Override public void onMtuChanged(BluetoothDevice device,int mtu){handler.post(()->{
            Link link=links.get(device);if(link!=null)link.mtu=Math.max(23,Math.min(mtu,517));
        });}
        @Override public void onDescriptorReadRequest(BluetoothDevice device,int request,int offset,BluetoothGattDescriptor descriptor){handler.post(()->{
            if(stopped||server==null)return;
            Link link=links.get(device);byte[] value=link!=null&&link.subscribed?BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE:BluetoothGattDescriptor.DISABLE_NOTIFICATION_VALUE;
            server.sendResponse(device,request,offset>value.length?BluetoothGatt.GATT_INVALID_OFFSET:BluetoothGatt.GATT_SUCCESS,offset,offset>value.length?null:Arrays.copyOfRange(value,offset,value.length));
        });}
        @Override public void onDescriptorWriteRequest(BluetoothDevice device,int request,BluetoothGattDescriptor descriptor,boolean prepared,boolean response,int offset,byte[] value){handler.post(()->{
            if(stopped||server==null)return;
            Link link=links.computeIfAbsent(device,d->new Link());
            boolean valid=descriptor.getUuid().equals(CCC)&&!prepared&&offset==0&&(Arrays.equals(value,BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE)||Arrays.equals(value,BluetoothGattDescriptor.DISABLE_NOTIFICATION_VALUE));
            if(valid){link.subscribed=Arrays.equals(value,BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE);trace("Notifications "+link.subscribed);}
            if(response)server.sendResponse(device,request,valid?BluetoothGatt.GATT_SUCCESS:BluetoothGatt.GATT_REQUEST_NOT_SUPPORTED,0,null);
            pump();
        });}
        @Override public void onCharacteristicWriteRequest(BluetoothDevice device,int request,BluetoothGattCharacteristic characteristic,boolean prepared,boolean response,int offset,byte[] bytes){
            final int channel=bytes.length>=5?ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN).getInt(1):0;
            final String peerKey=key(device,channel);
            final double received=bytes.length==7&&bytes[0]==5?MainActivity.blePeerNow(peerKey):Double.NaN;
            handler.post(()->{
                if(stopped||server==null)return;
                boolean valid=characteristic.getUuid().equals(RX)&&!prepared&&offset==0&&bytes.length>=5&&bytes.length<=512;
                try{
                    if(!valid)throw new IllegalArgumentException("Invalid BLE channel frame");
                    Peer peer=peers.get(peerKey);
                    if(bytes[0]==13&&bytes.length==5&&peer==null){
                        if(peers.size()>=64)throw new IllegalStateException("BLE client limit reached");
                        if(!MainActivity.blePeerOpen(peerKey))throw new IllegalStateException("BLE host session unavailable");
                        peer=new Peer(device,channel);peers.put(peerKey,peer);order.add(peerKey);trace("Opened channel "+Integer.toUnsignedString(channel));status();
                    }
                    if(peer==null)throw new IllegalArgumentException("Unknown BLE channel");
                    peer.seen=SystemClock.elapsedRealtime();
                    if(bytes[0]==8&&bytes.length==5){remove(peerKey);}
                    else if(bytes[0]==13&&bytes.length==5){}
                    else if(bytes[0]==5&&bytes.length==7){
                        if(peer.clocks.size()>=4||!Double.isFinite(received))throw new IllegalArgumentException("Clock probe unavailable");
                        int sequence=ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN).getShort(5)&65535;
                        peer.clocks.add(new Probe(sequence,received));MainActivity.blePeerHeartbeat(peerKey);
                    }else if((bytes[0]==14||bytes[0]==15)&&bytes.length>7){
                        int start=ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN).getShort(5)&65535;
                        if(start==0)peer.input.reset();
                        if(start!=peer.input.size()||start+bytes.length-7>4100)throw new IllegalArgumentException("Invalid BLE offset");
                        peer.input.write(bytes,7,bytes.length-7);
                        if(bytes[0]==15){
                            byte[] packet=peer.input.toByteArray();peer.input.reset();
                            if(!MainActivity.blePeerWrite(peerKey,packet))throw new IllegalArgumentException("Invalid Postcard packet");
                            if(!peer.bound)trace("Bound channel "+Integer.toUnsignedString(channel));peer.bound=true;
                        }
                    }else throw new IllegalArgumentException("Unknown BLE channel frame");
                }catch(Exception error){
                    valid=false;remove(peerKey);android.util.Log.w("VisibleDaveBLE","Closing one BLE channel: "+error.getMessage());
                }
                // GATT_FAILURE (0x101) truncates to ATT Invalid Handle (0x01).
                // The handle is valid here. Report an ATT application error.
                if(response&&server!=null)server.sendResponse(device,request,valid?BluetoothGatt.GATT_SUCCESS:0x80,0,null);
                pump();
            });
        }
        @Override public void onNotificationSent(BluetoothDevice device,int result){handler.post(()->{
            if(stopped||!busy||!device.equals(sending))return;
            String key=inFlight;busy=false;inFlight=null;sending=null;
            if(result!=BluetoothGatt.GATT_SUCCESS&&key!=null)remove(key);
            pump();
        });}
    };
    private final Runnable poll=new Runnable(){public void run(){
        if(stopped)return;
        long now=SystemClock.elapsedRealtime();
        for(Peer peer:new ArrayList<>(peers.values()))if(now-peer.seen>10000)remove(peer.key);
        for(int i=0;i<Math.min(4,order.size());i++){
            String key=order.removeFirst();order.addLast(key);Peer peer=peers.get(key);
            if(peer!=null&&peer.output.isEmpty()&&peer.waitingSnapshot!=null){
                byte[] waiting=peer.waitingSnapshot;
                peer.waitingSnapshot=null;
                packet(key,waiting,true);
            }
            if(peer!=null&&peer.output.size()<32)MainActivity.blePeerPoll(key);
        }
        if(busy&&now-busySince>5000){
            BluetoothDevice device=sending;removeDevice(device);
            try{server.cancelConnection(device);}catch(Exception ignored){}
        }
        pump();handler.postDelayed(this,10);
    }};
    void packet(String key,byte[] bytes,boolean snapshot){
        Peer peer=peers.get(key);if(stopped||peer==null)return;
        try{
            int type=bytes[0]; // e_midi BlePacket v1 discriminant
            // Keep only the newest complete checkpoint behind in-flight fragments.
            // A new page selection invalidates a pending checkpoint for the old page.
            if(type==0){
                peer.waitingSnapshot=null;
                if(snapshot&&!peer.output.isEmpty()){
                    peer.waitingSnapshot=bytes;
                    return;
                }
            }
            if(type==4&&!peer.bound)trace("Announce channel "+Integer.toUnsignedString(peer.channel));
            if(type==6||(type==4&&peer.bound))return;
            if(type==10){long now=SystemClock.elapsedRealtime();if(now-peer.progress<1000)return;peer.progress=now;}
            Link link=links.get(peer.device);int size=Math.min((link==null?23:link.mtu)-10,174);
            for(int offset=0;offset<bytes.length;offset+=size){
                int n=Math.min(size,bytes.length-offset);
                byte[] frame=ByteBuffer.allocate(n+7).order(ByteOrder.LITTLE_ENDIAN).put((byte)(offset+n==bytes.length?15:14)).putInt(peer.channel).putShort((short)offset).array();
                System.arraycopy(bytes,offset,frame,7,n);peer.output.add(frame);
            }
            if(peer.output.size()>1024)throw new IllegalStateException("BLE client output queue is full");
            pump();
        }catch(Exception error){remove(key);}
    }
    private void pump(){
        if(stopped||busy||server==null)return;
        for(int i=0;i<order.size();i++){
            String key=order.removeFirst();order.addLast(key);Peer peer=peers.get(key);
            if(peer==null)continue;Link link=links.get(peer.device);if(link==null||!link.subscribed)continue;
            byte[] bytes;
            if(!peer.clocks.isEmpty()){
                Probe probe=peer.clocks.remove();double now=MainActivity.blePeerNow(key);
                if(!Double.isFinite(now)||now<probe.t1){remove(key);return;}
                bytes=ByteBuffer.allocate(19).order(ByteOrder.LITTLE_ENDIAN).put((byte)6).putInt(peer.channel).putShort((short)probe.sequence).putDouble(probe.t1).putInt((int)Math.min(0xffffffffL,Math.round((now-probe.t1)*1000))).array();
            }else{bytes=peer.output.poll();if(bytes==null)continue;}
            try{
                output.setValue(bytes);busy=true;busySince=SystemClock.elapsedRealtime();inFlight=key;sending=peer.device;
                if(!server.notifyCharacteristicChanged(peer.device,output,false)){busy=false;remove(key);continue;}
                return;
            }catch(Exception error){busy=false;remove(key);}
        }
    }
    void stop(){
        if(stopped)return;stopped=true;handler.removeCallbacksAndMessages(null);
        for(String key:new ArrayList<>(peers.keySet()))MainActivity.blePeerClose(key);
        peers.clear();order.clear();links.clear();
        try{if(advertiser!=null)advertiser.stopAdvertising(advertising);}catch(Exception ignored){}
        try{if(server!=null)server.close();}catch(Exception ignored){}
        server=null;
    }
}
