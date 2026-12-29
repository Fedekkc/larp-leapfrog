"""Pruebas de pressure_report.py con logs inventados."""
import unittest
from datetime import datetime, timedelta

from pressure_report import judge, read

BEGIN, FULL, RELEASED = 100, 112, 202


def log(back_at=60, moved=256, before=30.0, after=30.0, already=0, ends=520, extra=()):
    t0, out = datetime(2026, 1, 1), []

    def say(t, text):
        out.append((t, f'\x1b[2m{(t0 + timedelta(seconds=t)).isoformat(timespec="microseconds")}Z\x1b[0m  INFO clancy_native_pc::{text}\n'))

    def outside(t):
        return already if t < FULL else 0 if t >= RELEASED + back_at else moved

    def memory(t, text):
        say(t, f'render::fork_pressure: leapfrog3: test pressure: {text}: 6500 of 6646 MiB used, {outside(t)} MiB outside')

    say(0, 'render::fork_pressure: leapfrog3: test pressure: armed: 768 MiB, 60 s after the world is drawn, held for 90 s')
    for t in range(0, 520, 5):
        fps = before if t < BEGIN else after if t >= RELEASED + back_at else 20.0
        say(t, f'render::frames: {fps} fps, 33.3 ms a frame, the longest 40.0 ms; 6500 of 6646 MiB on the card, 5000 beside it')
    memory(BEGIN, 'begin')
    memory(FULL, 'full: 768 MiB taken')
    for t in range(FULL + 5, RELEASED, 5):
        memory(t, 'holding 768 MiB')
    memory(RELEASED, 'released: 768 MiB')
    for t in range(5, 305, 5):
        memory(RELEASED + t, f'{t} s after')
    for t, text in extra:
        say(t, text)
    return [line for t, line in sorted(out, key=lambda x: x[0]) if t <= ends]


class Judges(unittest.TestCase):
    def verdict(self, **how):
        return judge(read(log(**how)))[0]

    def test_passes(self):
        self.assertEqual(self.verdict(), 0)
        self.assertEqual(self.verdict(after=28.6), 0)

    def test_fails(self):
        self.assertEqual(self.verdict(back_at=200), 1, 'too late')
        self.assertEqual(self.verdict(back_at=9999), 1, 'never')
        self.assertEqual(self.verdict(after=27.0), 1, 'slower than before')
        self.assertEqual(self.verdict(extra=[(150, "render::x: ; the card's device is gone: 0x887A0005")]), 1)

    def test_proves_nothing(self):
        self.assertEqual(self.verdict(moved=40), 2, 'nothing was moved out')
        self.assertEqual(self.verdict(already=256), 2, 'something was outside before')
        self.assertEqual(self.verdict(ends=150), 2, 'closed while pressed')
        self.assertEqual(self.verdict(ends=250, back_at=9999), 2, 'closed too early')
        self.assertEqual(self.verdict(extra=[(105, 'render::fork_pressure: leapfrog3: test pressure: aborted: no heap')]), 2)
        self.assertEqual(judge(read(['not a log\n']))[0], 2)


if __name__ == '__main__':
    unittest.main()
