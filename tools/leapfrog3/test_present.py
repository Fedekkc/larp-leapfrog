#!/usr/bin/env python3
"""python -m unittest discover -s tools/leapfrog3"""
import unittest

import present


def at(s, text):
    return f"2026-12-29T01:{s // 60:02}:{s % 60:02}.000000Z  INFO clancy_native_pc::render::hooks: {text}\n"


def stock(s, frames, show, paced, card, latency=None, xess=None, queue=0, clock=None):
    """Las lineas regulares del motor de un momento, como las escribe 3.1.x."""
    made = f"; XeSS: {xess[0]} presents, {xess[0]} with what pictures are made of, {xess[1]} pictures shown by its own count; on" if xess else ""
    lines = [
        at(s, f"PC renderer: screen: {frames} frames shown, {frames} with something laid over the picture (1920x1080 of format 24); {show} ms in that; 2 lists; not shown: {{}}{made}"),
        at(s, f"PC renderer: lists: 1+0 run in 1+0 calls; the engine's threads waited for a queue 298+0+1830+0 times (over at once + soon + woken + not woken), {queue} ms asleep in all"),
        at(s, f"PC renderer: device: pace: a frame every 25ms (the engine asks for 16.667ms); 9 waits for an event, 4 of them over at once, 9 that only looked; slept {paced} ms in all; more"),
        at(s, f"PC renderer: the card worked {card} ms for a frame on the graphics queue (70 frames looked at)"),
    ]
    if latency is not None:
        lines.append(at(s, f"XeLL: 300 sleeps before a tick, {latency} ms each, the longest 20.0 ms; 300 presents with a tick's number, 0 with one of their own; 0 calls refused"))
    if clock:
        lines.append(at(s, f"PC renderer: the card's time per frame over 8 frames (0 lists had no clock): the graphics queue worked {clock[0]} ms of {clock[1]} in 58 lists, 16.94 ms of it in 782 kinds more than these: | 3.998 ms (11.5x) draws"))
    return lines


class Present(unittest.TestCase):
    def test_what_holds_the_frames(self):
        self.assertEqual(present.limit(40.97, 0.0, 35.4, (36.63, 40.97)), "gpu")
        self.assertEqual(present.limit(33.3, 32.5, 0.6, (26.9, 33.3)), "cap")
        self.assertEqual(present.limit(33.3, 0.0, 30.0, (9.0, 33.3)), "present")
        self.assertEqual(present.limit(33.3, 0.5, 1.0, (9.0, 33.3)), "engine")
        self.assertEqual(present.limit(41.0, 0.0, 35.0, None), "unknown")
        self.assertEqual(present.limit(0, 0.0, 0.0, None), "unknown")

    def test_a_log_without_the_forks_lines(self):
        lines = stock(0, 1000, 500.0, 20000, 4.3)
        # 300 cuadros en 7.5 s al tope de 40: duerme 24.3 ms de cada 25.
        lines += stock(7, 1280, 668.0, 26804, 4.3)
        # 300 cuadros en 12.3 s con XeSS 2x: nada en el tope, casi todo dentro de show, la placa 36.6 de 41.
        lines += stock(19, 1580, 11288.0, 26804, 36.6, latency=8.9, xess=(300, 600), queue=4290, clock=(36.63, 40.97))
        result = present.analyse(lines)
        self.assertEqual(result["source"], "stock")
        cap, card = result["rows"]
        self.assertEqual((cap["limit"], cap["fg"], cap["cap"], round(cap["frame_ms"], 1), round(cap["limiter_ms"], 1)), ("cap", "off", 40.0, 25.0, 24.3))
        self.assertEqual((card["limit"], card["fg"], round(card["frame_ms"], 1), card["limiter_ms"], round(card["handing_ms"], 1)), ("gpu", "2x", 40.0, 0.0, 35.4))
        self.assertEqual((round(card["gpu_gap_ms"], 2), card["latency_sleep_ms"], round(card["card_wait_ms"], 1), card["shown_per_real"]), (4.34, 8.9, 14.3, 2.0))
        groups = present.summary(result["rows"])
        self.assertEqual([(g["limit"], g["fg"], g["frames"]) for g in groups], [("gpu", "2x", 300), ("cap", "off", 280)])
        self.assertIn("| gpu | 2x | 1 | 300 | 40.0 | 36.6 | 4.3 | 0.0 |", present.report(result, False))

    def test_the_forks_own_lines_win(self):
        line = (
            "leapfrog3: present: min=7 frames=1464 frame_ms=40.97 real_fps=24.4 shown_fps=48.8 gpu_ms=36.63 gpu_span_ms=40.97 gpu_gap_ms=4.34 gpu_frames=600 "
            "limiter_ms=0.00 present_ms=35.40 handing_ms=36.00 card_wait_ms=14.30 latency_sleep_ms=8.90 cap=40 cap_ms=25.00 fg=2x generated=1464 limit=gpu"
        )
        none = "leapfrog3: present: min=8 frames=1800 frame_ms=33.33 real_fps=30.0 shown_fps=30.0 gpu_ms=na gpu_span_ms=na gpu_gap_ms=na gpu_frames=0 limiter_ms=32.00 present_ms=0.50 handing_ms=0.60 card_wait_ms=0.20 latency_sleep_ms=0.00 cap=none cap_ms=0.00 fg=off generated=0 limit=cap"
        result = present.analyse(stock(0, 1000, 500.0, 20000, 4.3) + [at(60, f"\x1b[2m{line}\x1b[0m"), at(120, none)])
        self.assertEqual(result["source"], "present")
        first, second = result["rows"]
        self.assertEqual((first["limit"], first["fg"], first["gpu_ms"], first["present_ms"], first["cap"], first["shown_per_real"]), ("gpu", "2x", 36.63, 35.4, 40.0, 2.0))
        self.assertEqual((second["limit"], second["gpu_ms"], second["cap"], second["shown_per_real"]), ("cap", None, None, 1.0))
        self.assertIn("| cap | off | 1 | 1800 | 33.3 | - | - | 32.0 |", present.report(result, True))

    def test_nothing_to_read(self):
        self.assertIn("No hay lineas", present.report(present.analyse(["nothing\n"]), False))


if __name__ == "__main__":
    unittest.main()
