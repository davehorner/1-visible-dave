"""Synthetic timing fixtures for calibrate-scan.py."""
import array
import random
import runpy
import unittest
from unittest.mock import patch
from types import SimpleNamespace
import tempfile
from pathlib import Path

cal = runpy.run_path(str(Path(__file__).with_name("calibrate-scan.py")))


class Chirps(unittest.TestCase):
    def test_signed_offset_and_missing_speaker(self):
        rng = random.Random(77)
        samples = array.array('h',(rng.randint(-150,150) for _ in range(4*48000)))
        for mobile, start in [(False,48000),(True,46815)]:
            template = cal['kernel'](mobile)
            for j in range(7):
                for i,z in enumerate(template):
                    k = start+j*18240+i
                    samples[k] += round(1000*z.imag)
                    samples[k+180] += round(180*z.imag)
            times = cal['detect'](samples,mobile)
            for j,t in enumerate(times):
                self.assertLessEqual(abs(t-start-j*18240),2)
            if not mobile:
                with self.assertRaises(ValueError):
                    cal['detect'](samples,True)
        self.assertEqual(len(cal['detect'](samples,False)),7)


    def test_holdout_and_restore(self):
        for final,expected in [(1,19),(35,7)]:
            with self.subTest(final=final), tempfile.TemporaryDirectory() as tmp:
                values = iter((20,19,final))
                history = [7]
                def probe(root, action):
                    if action != 239:
                        history.append(action-2000)
                    return {'scan':{'trim_ms':history[-1]}, 'rtt_ms':50}
                def capture(root, mic):
                    delta = next(values)
                    return (probe(root,239), [1000]*7, [1000+delta*48]*7,
                            [delta]*7, list(range(7)))
                opts = SimpleNamespace(directory=Path(tmp),csv=Path(tmp)/'out.csv',mic='fake')
                with patch.dict(cal['run'].__globals__,probe=probe,capture=capture):
                    cal['run'](opts)
                self.assertEqual(history[:3],[7,0,19])
                self.assertEqual(history[-1],expected)


if __name__=='__main__':
    unittest.main()
