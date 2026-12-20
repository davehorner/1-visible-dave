"""Two-speaker Scan calibration. Only matched peak timestamps are written to disk."""
import argparse
import array
import cmath
import csv
import json
import math
from pathlib import Path
import statistics
import subprocess
import time

RATE = 48000
PERIOD = 18240  # 380 ms
COUNT = 7
N = 3840


def kernel(mobile):
    base, sweep = (3200, -1100) if mobile else (800, 1000)
    def sample(i):
        t = i / RATE
        return math.sin(math.pi*i/N)**2 * cmath.exp(2j*math.pi*(base*t+sweep*t*t/.16))
    return [sample(i) for i in range(N)]


def detect(samples, mobile):
    """Coarse quadrature matched filter, then refine all seven peaks at 48 kHz."""
    name = 'Moto' if mobile else 'Windows'
    template = kernel(mobile)
    decimated = template[::6]
    def score(i):
        return abs(sum(s*k for s,k in zip(samples[i:i+N:6], decimated)))
    # Search for a complete train, never pair peaks across adjacent repetitions.
    stop = len(samples) - N - (COUNT-1)*PERIOD
    if stop < RATE:
        raise ValueError('Incomplete recording')
    scores = [score(i) for i in range(0, len(samples)-N, 24)]
    def refine(k):
        return abs(sum(s*v for s,v in zip(samples[k:k+N],template)))
    # Use the full-band template for confidence and timestamps, decimate only
    # to locate candidates. Sample the background at non-periodic offsets.
    floor = max(1., statistics.median(refine(i) for i in range(RATE,len(samples)-N,1301)))
    stride = PERIOD//24
    # A transient can dominate a simple sum. Use the median across the train.
    # Use total correlation with a cap to limit isolated transients.
    cap = sorted(scores)[-12]
    peak = max(range(stop//24), key=lambda i: sum(min(cap,v) for v in scores[i:i+COUNT*stride:stride]))
    # Require seven distinct strong peaks, including both edges. A periodic
    # correlation shifted by one beat will be missing at least one of them.
    centers = [peak + j*stride for j in range(COUNT)]
    strengths = [max(scores[max(0,c-16):c+17]) for c in centers]
    strongest = statistics.median(strengths)
    times = []
    for j in range(COUNT):
        center = peak + j*stride
        i = max(range(max(0,center-16),min(len(scores),center+17)), key=scores.__getitem__)
        hit = max(range(max(0,i*24-15), min(len(samples)-N,i*24+16)), key=refine)
        ratio = refine(hit)/floor
        if ratio < 10 or scores[i] < .18*strongest:
            raise ValueError(f'{name} chirp {j+1} unclear (peak/noise {ratio:.1f})')
        times.append(hit)
    if max(abs(b-a-PERIOD) for a,b in zip(times,times[1:])) > RATE*.006:
        raise ValueError(f'{name} inconsistent spacing')
    return times


def probe(root, action):
    token = str(time.time_ns())
    (root/'request.txt').write_text(f'{token}:{action}')
    deadline = time.monotonic()+3
    while time.monotonic()<deadline:
        try:
            r = json.loads((root/'response.json').read_text())
            if r['token']==token:
                if not r.get('host') or r['ready']!=1 or r['peers']!=1:
                    raise RuntimeError('Expected one clock-ready follower')
                if not r['scan'] or r['scan']['video']['running']:
                    raise RuntimeError('Open Scan with videos paused')
                return r
        except (OSError,ValueError):
            pass
        time.sleep(.02)
    raise TimeoutError('No response from the timing build')


def capture(root, mic):
    # Read the first half second before firing. The stream goes only to memory.
    cmd = ['ffmpeg','-nostdin','-loglevel','error','-f','dshow','-audio_buffer_size','30',
           '-i','audio='+mic,'-af','asetpts=N/SR/TB','-t','7','-ac','1','-ar',str(RATE),'-f','s16le','pipe:1']
    with subprocess.Popen(cmd,stdout=subprocess.PIPE) as proc:
        try:
            first = proc.stdout.read(RATE)
            if len(first)!=RATE:
                raise RuntimeError('Microphone unavailable')
            response = probe(root,245)
            body,_ = proc.communicate(timeout=10)
        finally:
            if proc.poll() is None:
                proc.kill()
    samples = array.array('h', first+body)
    if proc.returncode or len(samples)<5*RATE:
        raise RuntimeError(f'Incomplete microphone capture (exit {proc.returncode}, {len(samples)/RATE:.3f} seconds)')
    # Reject saturation in the actual chirps. Exclude microphone startup transients.
    samples[:RATE] = array.array('h',[0])*RATE
    pc = detect(samples,False)
    moto = detect(samples,True)
    clean = [j for j,(a,b) in enumerate(zip(pc,moto))
             if all(max(map(abs,samples[i:i+N]))<32767 for i in (a,b))]
    print('Clean pairs:',[j+1 for j in clean])
    if len(clean)<4:
        raise ValueError('Fewer than four unclipped pairs')
    offsets = [(b-a)/48 for a,b in zip(pc,moto)]
    if max(offsets)-min(offsets)>8:
        raise ValueError(f'Ambiguous timing {offsets}')
    return response,pc,moto,offsets,clean


def run(args):
    root = args.directory
    old = probe(root,239)['scan']['trim_ms']
    def apply(ms):
        if probe(root,2000+ms)['scan']['trim_ms']!=ms:
            raise RuntimeError('Failed to set trim')
    with args.csv.open('x', newline='') as out:
        writer = csv.writer(out,lineterminator='\n')
        writer.writerow('stage pair trim_ms rtt_ms windows_ms moto_ms moto_minus_windows_ms'.split())
        def measure(stage):
            result,pc,moto,offsets,clean = capture(root,args.mic)
            trim = result['scan']['trim_ms']
            for i,(a,b,delta) in enumerate(zip(pc,moto,offsets),1):
                if i-1 not in clean:
                    continue
                writer.writerow([stage,i,trim,result['rtt_ms'],round(a/48,3),round(b/48,3),round(delta,3)])
            out.flush()
            offsets = [offsets[j] for j in clean]
            median = statistics.median(offsets)
            print(f'{stage}: Moto minus Windows {median:+.2f} ms, range {min(offsets):+.2f} to {max(offsets):+.2f} ms, trim {trim} ms',flush=True)
            return median
        try:
            apply(0)
            if getattr(args,'series',False):
                trials = [measure('before-'+str(j)) for j in range(1,4)]
                before = statistics.median(map(abs,trials))
                estimate = statistics.median(trials)
                # Require agreement on direction and avoid corrections near the
                # full period. A single unusual cold start cannot set the trim.
                if any(t*estimate<=0 for t in trials):
                    raise ValueError('No consistent correction within 200 ms')
                apply(max(-200,min(200,round(estimate))))
                check = [measure('after-'+str(j)) for j in range(1,4)]
                after = statistics.median(map(abs,check))
                print(f'Median absolute offset {before:.2f} -> {after:.2f} ms')
                if after>=before:
                    print('No improvement. Restoring previous trim.')
                    apply(old)
                return
            before = measure('before')
            estimate = measure('calibration')
            if abs(estimate)>200 or abs(before-estimate)>25:
                raise ValueError('Offset changed by more than 25 ms across untrimmed trains')
            # Positive means Moto arrived late. Advance its next deadline.
            apply(round(estimate))
            after = measure('after')
            if abs(after)>=abs(before):
                print('No improvement. Restoring previous trim.')
                apply(old)
        except BaseException:
            apply(old)
            raise


if __name__=='__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('directory',type=Path,help='VISIBLE_DAVE_PD_TEST_DIR')
    parser.add_argument('csv',type=Path,help='New output file')
    parser.add_argument('--series',action='store_true',help='Three independent starts before and three after')
    parser.add_argument('--mic',default='Microphone (HK 5M CAM)')
    run(parser.parse_args())
