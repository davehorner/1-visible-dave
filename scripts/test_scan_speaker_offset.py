import unittest
from scan_speaker_offset import SpeakerOffset


def segment(cursor, acoustic, rate=1):
    row=dict(selected=True, moto_state=1, rate=rate, track=0, event='play',
             win_gain=100, moto_gain=100, win_time=10+(cursor-12)/1000, moto_time=10, read_ms=12)
    return [(row,[(115,12),(115+acoustic,8)]) for i in range(10)]


class PlaybackTests(unittest.TestCase):
    def test_estimates_path_delay_with_either_sign_of_cursor_gap(self):
        m=SpeakerOffset(115)
        self.assertTrue(m.observe(segment(80,118),'late'))
        self.assertEqual(m.trim,0)
        self.assertTrue(m.observe(segment(-110,-72),'early'))
        self.assertEqual(m.trim,38)

    def test_ignores_ambiguous_speed_echo_and_stalled_inputs(self):
        m=SpeakerOffset(115,[27])
        for data in (segment(0,27),segment(20,12),segment(60,94,1.25),
                     segment(0,89)[:4],segment(0,220)):
            self.assertFalse(m.observe(data,'invalid'))
        self.assertFalse(m.initialized)

    def test_update_is_bounded(self):
        m=SpeakerOffset(115)
        for j in range(2):
            m.observe(segment(70,110),'calibrate')
        self.assertEqual(m.trim,40)
        m.observe(segment(50,140),'outlier')
        self.assertEqual(m.trim,40)
        m.observe(segment(50,140),'drift')
        self.assertEqual(m.trim,55)


if __name__=='__main__':
    unittest.main()
