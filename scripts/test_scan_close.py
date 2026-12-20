"""Synthetic room-path checks for the Scan microphone estimator."""
import runpy
import unittest
from pathlib import Path

import numpy as np

root=Path(__file__).parent
analysis=runpy.run_path(str(root/'analyze-scan-youtube.py'))
capture=runpy.run_path(str(root/'measure-scan-youtube.py'))


class CloseArrival(unittest.TestCase):
    def measure(self,ms):
        fs=capture['FS']
        x=np.random.default_rng(12).normal(0,.04,fs*12)
        y=np.roll(x,fs//10)+.6*np.roll(x,fs//10+144)
        if ms is not None:
            y[:fs*7]+=.45*np.roll(x,fs//10+round(ms*fs/1000))[:fs*7]
        def gaps(t):
            fine=[]
            capture['peaks'](x,y,t,fine)
            row={}
            for i,(lag,strength) in enumerate(fine):
                row[f'fine_lag{i}']=lag
                row[f'fine_strength{i}']=strength
            return analysis['fine_gaps'](row,100)
        return analysis['close_arrival']([(t,gaps(t)) for t in np.arange(2,6.5,.25)],
                                         [gaps(t) for t in np.arange(8,10.5,.25)])

    def test_early_and_late(self):
        for ms in [-7,4,9]:
            with self.subTest(ms=ms):
                self.assertAlmostEqual(self.measure(ms)[2],ms,delta=.8)

    def test_echo_or_merged_arrivals(self):
        for ms in [None,0,12]:
            with self.subTest(ms=ms):
                self.assertIsNone(self.measure(ms))

    def test_moving_gap_and_reflection_in_independent_bins(self):
        solo=[{k:v for i in range(12) for k,v in
               [(f'lag{i}',[100,140][i] if i<2 else ''),(f'strength{i}',9)]} for _ in range(8)]
        valid=[(i/4,100,[(140,12)]+([(165 if i<16 else 75,8)] if i<32 else []))
               for i in range(48)]
        bins=list(analysis['local_arrivals'](valid,[],solo,100))
        self.assertEqual([b[-1] for b in bins],[65,-25,None])


if __name__=='__main__':
    unittest.main()
