"""Estimate relative speaker latency from music plus paired playback cursors.

All times are milliseconds, positive for a late follower. No audio is stored.
"""
from statistics import median
import csv


def nearest(rows, t):
    return min(rows, key=lambda r: abs(float(r['seconds'])-t))


def peak_list(row):
    return [(float(row[f'lag{i}']), float(row[f'strength{i}'])) for i in range(12)
            if row[f'lag{i}'] and float(row[f'strength{i}']) >= 4]


def position_gap(row):
    # Project the desktop cursor to the midpoint of the WebView query.
    return (float(row['win_time'])-float(row['moto_time']))*1000 + float(row['read_ms'])


def stable(row):
    return (row['event'] in ('play','resume','next1','next2')
            and str(row['selected'])=='True' and str(row['moto_state'])=='1'
            and float(row['rate'] or 0)==1 and not row.get('prepare')
            and str(row['track'])==('1' if row['event']=='next1' else '0')
            and min(float(row[k] or 0) for k in ('win_gain','moto_gain'))>=95
            and row['win_time'] not in ('',None) and row['moto_time'] not in ('',None)
            and abs(float(row['read_ms']))<100 and abs(position_gap(row))<500)


class SpeakerOffset:
    def __init__(self, control, echoes=()):
        self.control=control
        self.echoes=echoes
        self.samples=[]
        self.trim=0
        self.history=[]
        self.initialized=False

    def observe(self, points, label):
        # Require both paths in a majority of windows. Reflections stay put
        # in Windows-only playback and cannot identify the phone.
        matches=[]
        for row, peaks in points:
            if not stable(row):
                continue
            win=next((v for v,s in peaks if abs(v-self.control)<6 and s>=4),None)
            if win is None:
                continue
            gap=position_gap(row)
            options=[(v-win,gap) for v,s in peaks if s>=4 and 18<abs(v-win)<650
                     and abs(v-win-gap)<=160 and all(abs(v-win-e)>2 for e in self.echoes)]
            matches.append(options)
        if len(matches)<6:
            return False
        candidates=[delta for group in matches for delta,_ in group]
        if not candidates:
            return False
        center=max(candidates,key=lambda d:sum(abs(d-v)<=2 for v in candidates))
        hits=[(v,g) for group in matches for v,g in group if abs(v-center)<=2]
        if len(hits)<max(5,.60*len(matches)):
            return False
        residuals=[v-g for v,g in hits]
        estimate=median(residuals)
        mad=median(abs(x-estimate) for x in residuals)
        if mad>18 or abs(estimate)>120:
            return False
        self.samples.append(estimate)
        self.samples=self.samples[-7:]
        target=round(median(self.samples))
        if not self.initialized and len(self.samples)>=2:
            if abs(self.samples[-1]-self.samples[-2])<=25:
                self.trim=target
                self.initialized=True
        elif self.initialized and abs(target-self.trim)>=4:
            self.trim+=max(-15,min(15,target-self.trim))
        self.history.append(dict(segment=label,windows=len(matches),matches=len(hits),
            acoustic_ms=round(median(v for v,g in hits),2),cursor_ms=round(median(g for v,g in hits),2),
            residual_ms=round(estimate,2),mad_ms=round(mad,2),estimate_ms=self.trim))
        return True

    @classmethod
    def learn(cls, directory):
        def read(name):
            with (directory/name).open() as f:
                return list(csv.DictReader(f))
        rows=read('players-0.csv')
        pairs=[(nearest(rows,float(p['seconds'])),peak_list(p)) for p in read('peaks-0.csv')
               if float(p['mic_peak'])<.99]
        solo=[p for r,p in pairs if r['event']=='solo' and float(r['moto_gain'] or 0)==0
              and float(r['win_gain'] or 0)>95 and p]
        if len(solo)<6:
            raise ValueError('Insufficient Windows-only reference')
        control=median(p[0][0] for p in solo)
        if sum(abs(p[0][0]-control)<6 for p in solo)<.7*len(solo):
            raise ValueError('Unstable Windows reference')
        echoes=[v-p[0][0] for p in solo[3:-2] for v,s in p[1:] if abs(v-control)<60]
        model=cls(control,echoes)
        for event in ('play','resume','next1','next2'):
            model.observe([(r,p) for r,p in pairs if r['event']==event],'baseline-'+event)
        if not model.initialized:
            raise ValueError('Need two stable playback segments to learn the speaker offset')
        return model
