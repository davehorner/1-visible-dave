"""Scan YouTube two-speaker probe. No captured audio is written to disk."""
import argparse
import csv
import json
import subprocess
import time
import threading
import urllib.request
from pathlib import Path
import numpy as np
from scipy import signal,fft
import websocket
from scan_speaker_offset import SpeakerOffset, nearest, stable

RATE = 48000
FS = 12000
EVENTS = [(0,'play',243),(12,'solo',0),(15,'pause',243),(18,'resume',243),
          (30,'next1',244),(42,'next2',244),(54,'solo',0),(57,'pause',243)]


LONG_EVENTS = [(0,'play',243),(21,'pause',243),(25,'resume',243),
               (44,'next1',244),(64,'next2',244),(82,'solo',0),(86,'pause',243)]


def host(root,action):
    key=str(time.time_ns())
    (root/'request.txt').write_text(f'{key}:{action}')
    end=time.monotonic()+4
    while time.monotonic()<end:
        try:
            result=json.loads((root/'response.json').read_text())
            if result.get('token')==key:
                return result
        except (OSError,ValueError):
            pass
        time.sleep(.015)
    raise TimeoutError('Windows viewer timeout')


class Moto:
    def __init__(self,port,serial):
        self.serial=serial
        page,=json.load(urllib.request.urlopen(f'http://127.0.0.1:{port}/json',timeout=4))
        self.ws=websocket.create_connection(page['webSocketDebuggerUrl'],suppress_origin=True,timeout=3)
        self.counter=0

    def offset(self,expected=None):
        deadline=time.monotonic()+5
        while time.monotonic()<deadline:
            values=[p.get('offset') for p in self.players()]
            if len(values)==2 and values[0] is not None and values[0]==values[1]:
                if expected is None or values[0]==expected:
                    return values[0]
            time.sleep(.1)
        raise RuntimeError(f'Follower offset did not converge to {expected}: {values}')

    def set_offset(self,ms):
        if not -200<=ms<=200:
            raise ValueError('Follower offset outside ±200 ms')
        subprocess.run(['adb','-s',self.serial,'shell','am','start','-n',
                        'org.visibledave.brain/.MainActivity','--ei','emidi-test',str(3000+ms)],
                       check=True,stdout=subprocess.DEVNULL,timeout=10)
        self.offset(ms)

    def players(self,solo=False):
        # Only mute the active YouTube player in the control segment before pause.
        expr="""[...document.querySelectorAll('iframe')].map(f=>{
        const p=f.contentWindow.eval('player');
        if(SOLO&&f.command?.audible)p?.mute();
        return {i:+f.src.split('=').pop(),on:f.command?.audible,
            offset:f.command?.speakerOffsetMs,
            time:p?.getCurrentTime?.(),state:p?.getPlayerState?.(),
            queue:p?f.contentWindow.eval('anchor && 2000-(anchor.expires-anchor.at)'):null,
            error:p?f.contentWindow.eval('anchor && mediaError(anchor.time+(performance.now()-anchor.at)/1000)*1000'):null,
            rate:p?.getPlaybackRate?.(),gain:p?.isMuted?.()?0:p?.getVolume?.()}
        }).filter(p=>p.i<2).sort((a,b)=>a.i-b.i)""".replace('SOLO',json.dumps(solo))
        self.counter+=1
        self.ws.send(json.dumps(dict(id=self.counter,method='Runtime.evaluate',
                         params=dict(expression=expr,returnByValue=True))))
        while True:
            m=json.loads(self.ws.recv())
            if m.get('id')==self.counter:
                return m['result']['result']['value']


def take(args,trim):
    import pyaudiowpatch as pa
    root=args.directory
    query=lambda n:host(root,n)
    initial=query(239)
    if not(initial.get('host') and initial['ready']==initial['peers']==1):
        raise RuntimeError('One ready follower required')
    if initial['scan'] and initial['scan']['video']['running']:
        raise RuntimeError('Start paused')
    # Leave Scan first to create fresh players on both sides for each Play.
    query(226)
    time.sleep(2)
    query(240)
    time.sleep(args.load)
    check=query(239)
    if check['scan']['video']['running']:
        raise RuntimeError('Expected a paused Scan page')
    moto=Moto(args.port,args.serial)
    previous=None
    chunks=[[],[]]
    model=args.model
    next_measure=7
    rows=[]
    events=(LONG_EVENTS if args.long else EVENTS).copy()
    duration=events[-1][0]+1
    streams=[]
    try:
        previous=moto.offset()
        if previous!=trim:
            moto.set_offset(trim)
        print('Ready',trim,check['rtt_ms'],moto.players(),flush=True)
        with pa.PyAudio() as p:
            loop=p.get_default_wasapi_loopback()
            mic,=[x for x in p.get_device_info_generator() if x['hostApi']==loop['hostApi']
                  and x['maxInputChannels'] and x['name']==args.mic]
            print('Inputs:',loop['name'],mic['name'],flush=True)
            # Maintain a continuous WASAPI clock even between songs.
            speaker=p.get_device_info_by_index(p.get_host_api_info_by_type(pa.paWASAPI)['defaultOutputDevice'])
            streams.append(p.open(format=pa.paFloat32,channels=2,rate=RATE,output=True,
                output_device_index=speaker['index'],frames_per_buffer=480,
                stream_callback=lambda _,n,t,s:(bytes(n*8),pa.paContinue)))
            stop=threading.Event()
            threads=[]
            for j,dev in enumerate([loop,mic]):
                stream=p.open(format=pa.paFloat32,channels=2,rate=RATE,input=True,
                    input_device_index=dev['index'],frames_per_buffer=480)
                streams.append(stream)
                def read(j=j,stream=stream):
                    while not stop.is_set():
                        data=stream.read(480,exception_on_overflow=False)
                        chunks[j].append((time.monotonic(),data))
                thread=threading.Thread(target=read,daemon=True)
                threads.append(thread)
                thread.start()
            try:
                time.sleep(.8)
                print('Input packets',list(map(len,chunks)),flush=True)
                start=time.monotonic()
                while time.monotonic()-start<duration:
                    tick=time.monotonic()
                    elapsed=tick-start
                    if elapsed>8 and not all(chunks):
                        stop.set()
                        raise RuntimeError(f'Audio packets {list(map(len,chunks))}')
                    cmd=239
                    if events and elapsed>=events[0][0]:
                        _,event,cmd=events.pop(0)
                        print(trim,round(elapsed,2),event,flush=True)
                        cmd=cmd or 239
                    r=query(cmd)
                    if not r.get('scan') or r['ready']!=1:
                        raise RuntimeError('Scan or follower disconnected')
                    video=r['scan']['video']
                    before=time.time_ns()/1e6
                    players=moto.players(event=='solo')
                    read_ms=(before+time.time_ns()/1e6)/2-r['host_ms']
                    k=video['active']
                    m=players[k]
                    g=[x.get('gain') if x else None for x in r['scan']['players']]
                    rows.append(dict(seconds=round(elapsed,3),event=event,trim_ms=m.get('offset'),host_setting_ms=r['scan']['media_trim_ms'],read_ms=round(read_ms,2),track=k,prepare=r['scan']['prepare'],ack=r['ack'],
                        rtt=r['rtt_ms'],win_time=video['positions'][k],moto_time=m.get('time'),
                        moto_state=m.get('state'),rate=m.get('rate'),win_gain=g[k],moto_gain=m.get('gain'),
                        other_win=g[1-k],other_moto=players[1-k].get('gain'),selected=m.get('on'),
                        standby_win=video['positions'][1-k],standby_moto=players[1-k].get('time'),
                        standby_state=players[1-k].get('state'),queue_ms=m.get('queue'),local_error_ms=m.get('error')))
                    if model and elapsed>=next_measure and stable(rows[-1]):
                        next_measure=elapsed+4
                        window=[v for v in rows if elapsed-v['seconds']<4.5]
                        if all(stable(v) and v['event']==event for v in window):
                            if update_from_music(chunks,start,elapsed,rows,model):
                                if model.trim!=m.get('offset'):
                                    moto.set_offset(model.trim)
                                print(model.history[-1],flush=True)
                    time.sleep(max(0,.2-(time.monotonic()-tick)))
            finally:
                stop.set()
                for thread in threads:
                    thread.join(1)
                for s in streams:
                    s.stop_stream()
                    s.close()
    finally:
        try:
            current=query(239)
            if current.get('scan') and current['scan']['video']['running']:
                query(243)
        finally:
            try:
                if previous is not None and (previous!=trim or model):
                    moto.set_offset(previous)
                    print('Restored follower offset',previous,flush=True)
            finally:
                moto.ws.close()
    save(args.output/f'players-{trim}.csv',rows)
    arrays=[]
    for j,blocks in enumerate(chunks):
        times=np.array([x[0] for x in blocks])
        origin=np.median(times-(np.arange(len(times))+1)*.01)-start
        audio=np.frombuffer(b''.join(x[1] for x in blocks),dtype=np.float32).reshape(-1,2)
        print('Channel',j,'duration',len(audio)/RATE,
              'origin',round(origin,3),'peak',np.abs(audio).max(),flush=True)
        arrays.append(signal.resample_poly(audio.mean(axis=1),1,4)[round(-origin*FS):])
    return arrays,rows


def save(file,rows):
    with file.open('x',newline='') as f:
        out=csv.DictWriter(f,fieldnames=list(rows[0]),lineterminator='\n')
        out.writeheader()
        out.writerows(rows)


def peaks(x,y,t,fine=None):
    # Cross-correlate a microphone window with a longer digital reference.
    half=int(.45*FS)
    pad=int(.85*FS)
    i=round(t*FS)
    a=x[i-half-pad:i+half+pad]
    b=y[i-half:i+half]
    size=fft.next_fast_len(len(a)+len(b))
    X=fft.rfft(a*signal.windows.tukey(len(a),.12),size)
    Y=fft.rfft(b*signal.windows.tukey(len(b),.4),size)
    freq=fft.rfftfreq(size,1/FS)
    band=(freq>350)&(freq<5100)
    cross=Y*X.conj()
    power=np.abs(cross)
    z=fft.irfft(band*cross/(power+np.median(power[band])*.7+1e-12),size)
    z=z[np.arange(-2*pad,1)]
    mag=np.sqrt(np.maximum(0,signal.convolve(z*z,np.ones(10),mode='same')))
    ix=signal.find_peaks(mag,distance=round(.012*FS))[0]
    ix=ix[np.argsort(-mag[ix])][:12]
    scale=max(float(np.median(mag)),1e-10)
    if fine is not None:
        # Preserve the wide search for comparability. Separate local maxima
        # at 2 ms spacing for a second pass against Windows-only reflections.
        local=signal.find_peaks(mag,distance=round(.002*FS))[0]
        for j in local[np.argsort(-mag[local])][:32]:
            fine.append((round((j-pad)*1000/FS,2),round(mag[j]/scale,2)))
    return [(round((j-pad)*1000/FS,2),round(mag[j]/scale,2)) for j in ix]


def update_from_music(chunks,start,elapsed,rows,model):
    # Use a bounded slice from each continuous capture. Independent device
    # start times cancel when subtracting peaks in the same microphone window.
    arrays=[]
    base=elapsed-6
    for channel in chunks:
        blocks=channel[-720:]
        if len(blocks)<640:
            return False
        origin=np.median([stamp-start-(i+1)*.01 for i,(stamp,_) in enumerate(blocks)])
        offset=round((base-origin)*FS)
        raw=np.frombuffer(b''.join(b for _,b in blocks),np.float32).reshape(-1,2)
        arrays.append(signal.resample_poly(raw.mean(axis=1),1,4)[offset:])
    points=[]
    for t in np.arange(2,4.5,.25):
        if min(map(len,arrays))<(t+1.35)*FS:
            continue
        if np.max(np.abs(arrays[1][int((t-.45)*FS):int((t+.45)*FS)]))<.99:
            points.append((nearest(rows,base+t),peaks(*arrays,t)))
    return model.observe(points,f"{rows[-1]['event']}-{elapsed:.1f}")


def analyse(arrays,rows,path):
    x,y=arrays
    data=[]
    for t in np.arange(1.5,min(len(x)/FS-1.4,len(y)/FS-1.4),.25):
        r=min(rows,key=lambda r:abs(r['seconds']-t))
        fine=[]
        p=peaks(x,y,t,fine)
        d=dict(seconds=t,event=r['event'],trim_ms=r['trim_ms'])
        d['mic_peak']=round(float(np.max(np.abs(y[int((t-.45)*FS):int((t+.45)*FS)]))),4)
        for k in range(12):
            d[f'lag{k}'],d[f'strength{k}']=p[k] if k<len(p) else ('','')
        for k in range(32):
            d[f'fine_lag{k}'],d[f'fine_strength{k}']=fine[k] if k<len(fine) else ('','')
        data.append(d)
    save(path,data)


if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('directory',type=Path)
    parser.add_argument('output',type=Path)
    parser.add_argument('port',type=int)
    parser.add_argument('--serial',required=True,help='ADB serial of the measured follower')
    parser.add_argument('--mic',default='Microphone (HK 5M CAM)')
    parser.add_argument('--long',action='store_true')
    parser.add_argument('--load',default=16,type=float)
    parser.add_argument('--trim',type=int,nargs='+',default=[0],help='Explicit YouTube-only offsets in ms (default 0)')
    parser.add_argument('--learn-from',type=Path,help='Learn from a zero-trim capture of this speaker setup, then track it live')
    args=parser.parse_args()
    args.model=None
    if args.learn_from:
        if args.trim!=[0]:
            parser.error('Use either a fixed trim or learning')
        args.model=SpeakerOffset.learn(args.learn_from)
        args.trim=[args.model.trim]
        print('Playback estimate',args.model.trim,'ms',flush=True)
    args.output.mkdir(exist_ok=False)
    for trim in args.trim:
        arrays,rows=take(args,trim)
        analyse(arrays,rows,args.output/f'peaks-{trim}.csv')
        if args.model:
            save(args.output/'offsets.csv',args.model.history)
        del arrays
