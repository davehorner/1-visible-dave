"""Identify persistent acoustic arrivals against Windows-only control intervals."""
import csv
import sys
from pathlib import Path
import statistics as st

def read(f):
    with f.open() as stream:
        return list(csv.DictReader(stream))

def candidates(row):
    return [(float(row[f'lag{i}']), float(row[f'strength{i}'])) for i in range(12)
            if row[f'lag{i}'] and float(row[f'strength{i}'])>=4]

def mode(groups):
    values=[v for g in groups for v,s in g]
    if not values:
        return None
    return max(values,key=lambda v:sum(abs(w-v)<=1.5 for w in values))

def fine_gaps(row, pc):
    points=[(float(row[f'fine_lag{i}']),float(row[f'fine_strength{i}'])) for i in range(32)
            if row.get(f'fine_lag{i}') and float(row[f'fine_strength{i}'])>=4]
    direct=min((x for x,s in points if abs(x-pc)<1.25),key=lambda x:abs(x-pc),default=None)
    if direct is None:
        return None
    return [x-direct for x,s in points if 2<=abs(x-direct)<=20]


def close_arrival(windows,controls):
    # Each window casts at most one vote per delay. Exclude recurring room
    # echoes before ranking candidates, even if louder than the second device.
    controls=[g for g in controls if g is not None]
    if len(controls)<6 or len(windows)<10:
        return None
    def score(d):
        hits=[(t,min(g,key=lambda x:abs(x-d))) for t,g in windows
              if g and any(abs(x-d)<=.8 for x in g)]
        return hits
    def echoes(d):
        return sum(any(abs(x-d)<=1.25 for x in g) for g in controls)
    candidates={x for _,g in windows if g for x in g if echoes(x)<=1}
    hits=max((score(d) for d in sorted(candidates)),key=len,default=[])
    if len(hits)<max(9,.65*len(windows)) or hits[-1][0]-hits[0][0]<3:
        return None
    gap=st.median(x for _,x in hits)
    if echoes(gap)>1 or any(len(score(d))>=.5*len(windows) for d in candidates if abs(d-gap)>2):
        return None
    return hits,echoes(gap),round(gap,2)


def local_arrivals(valid,fine,solo,pc):
    """Independent four-second bins for drift that moves during an event."""
    if not valid or len(solo)<6:
        return
    start=valid[0][0]
    controls=[fine_gaps(r,pc) for r in solo]
    while start<=valid[-1][0]:
        group=[v for v in valid if start<=v[0]<start+4]
        near=close_arrival([(t,g) for t,g in fine if start<=t<start+4],controls)
        def echo(v):
            return sum(any(abs(x-v)<=1.5 for x,s in candidates(r)) for r in solo)>1
        center=mode([[(v,s) for v,s in g if not echo(v)] for _,_,g in group])
        hits=[(t,v-x) for t,x,g in group for v,s in g if center is not None and abs(v-center)<=1.5]
        far=(len(hits)>=max(8,.65*len(group)) and hits[-1][0]-hits[0][0]>=2
             and not echo(center))
        gap=None
        if near and (not far or abs(near[2]-st.median(d for _,d in hits))<2):
            hits,_,gap=near
        elif far and not near:
            gap=round(st.median(d for _,d in hits),2)
        yield [start,start+4,len(group),len(hits),gap]
        start+=4


def summarize(root,trim,reference=None,segments=None):
    peaks=read(root/f'peaks-{trim}.csv')
    players=read(root/f'players-{trim}.csv')
    for r in peaks:
        t=float(r['seconds'])
        r['player']=min(players,key=lambda p:abs(float(p['seconds'])-t))
        r['t']=t
    solo=[r for r in peaks if r['event']=='solo' and all(s['event']=='solo' for s in peaks if abs(s['t']-r['t'])<=.75) and float(r['player']['moto_gain'] or 0)==0
          and float(r['player']['win_gain'] or 0)>90 and float(r.get('mic_peak',0))<.99]
    pc=mode([candidates(r)[:1] for r in solo])
    if pc is None:
        # Earlier extended captures did not include their final control window.
        # Require the same stationary direct path as the short-run controls.
        pc=mode([candidates(r)[:1] for r in peaks])
        if reference is None or pc is None or abs(pc-reference)>3:
            raise ValueError('Missing Windows control')
    print(root,trim,'pc',pc,'solo',len(solo))
    for event in ['play','resume','next1','next2']:
        valid=[]
        fine=[]
        for row in peaks:
            p=row['player']
            if (p['track']!=('1' if event=='next1' else '0') or row['event']!=event or p['selected']!='True' or p['moto_state']!='1' or
                p['rate']!='1' or float(row.get('mic_peak',0))>=.99 or
                min(float(p[k] or 0) for k in ('win_gain','moto_gain'))<90):
                continue
            points=candidates(row)
            win=[v for v,s in points if abs(v-pc)<6]
            if not win:
                continue
            others=[(v,s) for v,s in points if abs(v-pc)>18 and abs(v)<820]
            valid.append((row['t'],win[0],others))
            fine.append((row['t'],fine_gaps(row,pc)))
        if segments is not None:
            segments.extend([root.name,trim,event,*part] for part in local_arrivals(valid,fine,solo,pc))
        other=mode([g for t,x,g in valid])
        close=close_arrival(fine,[fine_gaps(r,pc) for r in solo])
        if close and (other is None or sum(any(abs(v-other)<=1.5 for v,s in g)
                                          for _,_,g in valid)<len(valid)*.5):
            hits,control,gap=close
            print(event,'fine',len(hits),'of',len(valid),'control',control,'diff',gap)
            yield [root.name,trim,event,len(valid),len(hits),len(solo),control,hits[0][0],hits[-1][0],gap]
            continue
        if other is None:
            yield [root.name,trim,event,len(valid),0,len(solo),'','','','']
            continue
        hits=[(t,v-x) for t,x,g in valid for v,s in g if abs(v-other)<=1.5]
        control=sum(any(abs(v-other)<=1.5 for v,s in candidates(r)) for r in solo)
        if len(hits)<max(6,len(valid)*.5) or hits[-1][0]-hits[0][0]<2 or control>1:
            yield [root.name,trim,event,len(valid),len(hits),len(solo),control,'','','']
            continue
        print(event,'other',other,'valid',len(valid),'hits',len(hits),'control',control,'span',hits[0][0],hits[-1][0],'diff',round(st.median(v for t,v in hits),2))
        yield [root.name,trim,event,len(valid),len(hits),len(solo),control if solo else None,hits[0][0],hits[-1][0],round(st.median(v for t,v in hits),2)]

def handoffs(root, trim):
    """Player samples bound the timing of gain changes, not acoustic onset."""
    rows=read(root/f'players-{trim}.csv')
    for event,track in [('next1','1'),('next2','0')]:
        samples=[r for r in rows if r['event']==event]
        if not samples:
            continue
        start=float(samples[0]['seconds'])
        def first(matches):
            return next((round(float(r['seconds'])-start,3) for r in samples if matches(r)),None)
        # Commit can clear prepare before the first sample carrying its ack.
        token=next((r['prepare'] for r in samples if r['prepare']),None)
        ack=first(lambda r:token and r['ack']==token)
        def incoming(r):
            return r['track']==track and r['selected']=='True' and r['moto_state']=='1'
        def gain(device,level):
            return first(lambda r:r['track']==track and (device=='win' or incoming(r))
                         and float(r[device+'_gain'] or 0)>=level)
        both=[r for r in samples if incoming(r) and min(float(r[k] or 0) for k in ('win_gain','moto_gain'))>=90]
        yield [root.name,trim,event,ack,gain('win',1),gain('win',90),gain('moto',1),gain('moto',90),
               len(both),sum(float(r['rate'] or 1)!=1 for r in both)]

if __name__=='__main__':
    import argparse
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('runs',nargs='+',type=Path)
    parser.add_argument('--reference',type=float,help='Control lag from equivalent setup if solo windows missing')
    parser.add_argument('--csv',type=Path)
    parser.add_argument('--segments',type=Path,help='Write local four-second acoustic measurements')
    parser.add_argument('--handoffs',type=Path,help='Write sampled readiness and gain delays separately')
    args=parser.parse_args()
    results=[]
    timings=[]
    segments=[] if args.segments else None
    for root in args.runs:
        for file in sorted(root.glob('peaks-*.csv')):
            trim=int(file.stem.removeprefix('peaks-'))
            results.extend(summarize(root,trim,args.reference,segments))
            if args.handoffs:
                timings.extend(handoffs(root,trim))
    if args.segments:
        with args.segments.open('x',newline='') as f:
            writer=csv.writer(f,lineterminator='\n')
            writer.writerow('run trim_ms event start_s end_s eligible_windows matched_windows moto_minus_windows_ms'.split())
            writer.writerows(segments)
    if args.handoffs:
        with args.handoffs.open('x',newline='') as f:
            writer=csv.writer(f,lineterminator='\n')
            writer.writerow('run trim_ms event ack_s win_first_s win_90_s moto_first_s moto_90_s both_90_samples moto_nonunit_rate_samples'.split())
            writer.writerows(timings)
    if args.csv:
        with args.csv.open('x',newline='') as f:
            writer=csv.writer(f,lineterminator='\n')
            writer.writerow('run trim_ms event eligible_windows matched_windows control_windows control_hits first_s last_s moto_minus_windows_ms'.split())
            writer.writerows(results)
