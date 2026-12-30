#!/usr/bin/env python3
"""python -m unittest discover -s tools/leapfrog3"""
import datetime
import json
import unittest

import watch

BEGAN = datetime.datetime(2026, 12, 29, 1, 0, 0)


def stamp(s, text, ansi=False):
    at = (BEGAN + datetime.timedelta(seconds=s)).strftime("%Y-%m-%dT%H:%M:%S.123456Z")
    if ansi:
        return f"\x1b[2m{at}\x1b[0m \x1b[32m INFO\x1b[0m \x1b[2mclancy_native_pc::render\x1b[0m\x1b[2m:\x1b[0m {text}\n"
    return f"{at}  INFO clancy_native_pc::render: {text}\n"


def minute(n, fps=20.0, out=0, demoted="na", **more):
    words = {
        "min": n, "world_s": 60 * n, "frames": 900, "fps_p50": fps, "fps_p5": fps - 5, "fps_gen": 2 * fps, "gpu_pct": 98, "used_mib": 6500, "budget_mib": 6646,
        "free_p5": 40, "free_p50": 86, "out_mib": out, "out_p50": out, "out_max": out, "demoted_at_s": demoted, "long": 6, "h50": 100, "h100": 2,
        "cause": "waiting_for_card:70%", "cause2": "none", **more,
    }
    return "leapfrog3: watch: " + " ".join(f"{k}={v}" for k, v in words.items())


class Watch(unittest.TestCase):
    def test_a_session_with_watch_lines(self):
        for ansi in (False, True):
            lines = [stamp(60 * n, minute(n) if n <= 47 else minute(n, 12.0, 300, 2830), ansi) for n in range(1, 81)]
            r = watch.analyse(lines)
            s = r["resumen"]
            self.assertEqual((r["fuente"], s["minutos"], s["minutos_hasta_primera_democion"]), ("watch", 80, 47.2))
            self.assertEqual((s["fps_p50_primeros_45"], s["fps_p50_despues_de_60"], s["margen_p50_mib"]), (20.0, 12.0, 86.0))
            self.assertEqual((s["tirones_por_min"], s["mas_de_100_ms_por_min"], s["causa_dominante"]), (6.0, 2.0, "waiting_for_card"))
            self.assertEqual((len(r["bloques"]), r["bloques"][0]["desde"], r["bloques"][-1]["hasta"]), (16, 0, 80))
            self.assertIn("47.2", watch.report(r))
            json.dumps(r)

    def test_the_last_of_two_sessions_counts(self):
        lines = [stamp(60 * n, minute(n)) for n in (1, 2, 3)] + [stamp(600 + 60 * n, minute(n, 30.0)) for n in (1, 2)]
        self.assertEqual(watch.analyse(lines)["resumen"]["minutos"], 2)

    def test_what_upstream_does_on_a_full_card(self):
        lines = [stamp(60 * n, minute(n, files_hot_beside_mib=hot, files_swapped_mib=100 * n, rays_waited=7 * n)) for n, hot in ((1, 0), (2, 40), (3, 10))]
        r = watch.analyse(lines)
        self.assertEqual(r["resumen"]["alivio"], {"hot_p50": 10.0, "hot_max": 40.0, "swapped": 300.0, "rays_waited": 21.0})
        self.assertIn("p50 10 MiB, max 40; volvieron por otras mas frias 300 MiB", watch.report(r))
        self.assertIsNone(watch.analyse([stamp(60, minute(1))])["resumen"]["alivio"], "a log from before 3.1.11")

    def test_values_nobody_knows(self):
        r = watch.analyse([stamp(60, minute(1, free_p50="na", gpu_pct="na", cause="none"))])
        self.assertIsNone(r["resumen"]["margen_p50_mib"])
        watch.report(r)

    def test_an_older_log_without_them(self):
        lines = [stamp(0, "60.0 fps, 16.7 ms a frame, the longest 20.0 ms; 2000 of 6646 MiB on the card, 300 beside it"), stamp(0, "60.0 fps, 16.7 ms/frame, 300 draws/frame")]
        lines.append(stamp(4, "25.0 fps, 40.0 ms/frame, 6000 draws/frame"))
        for i in range(1, 121):
            out = " (250 MiB of the card's moved out by Windows)" if i > 60 or i == 30 else ""
            lines.append(stamp(5 * i, f"{15.0 if i > 60 else 25.0} fps, 40.0 ms a frame, the longest 140.0 ms, 1 long; 50 fps with generated ones; 6560 of 6646 MiB on the card, 700 beside it{out}"))
        lines.append(stamp(302, "long frame 99: 340.0 ms, usual 40.0; the longest of each kind: compiling programs 300.0 ms (2), pages 0.4 ms (1), unexplained 0.0 ms; 1 of 2 MiB"))
        own = "the card's time per frame over 8 frames (0 lists had no clock): the graphics queue worked 9.00 ms of 9.00 in 4 lists: | {} ms (1.0x) copies;"
        lines.insert(20, stamp(100, own.format("2.000")))
        lines.append(stamp(601, own.format("8.000")))
        r = watch.analyse(lines)
        s = r["resumen"]
        clock = r["reloj_upstream"]
        self.assertEqual([clock[k]["gfx/copies"] for k in ("clases", "antes", "despues")], [5.0, 2.0, 8.0])
        self.assertEqual((r["fuente"], s["minutos"], s["minutos_hasta_primera_democion"]), ("lineas de 5 s", 10, 5.0))
        self.assertEqual((s["fps_p50_primeros_45"], s["fps_p50_despues_de_60"], s["margen_p50_mib"]), (20.0, None, 86.0))
        self.assertEqual((s["tirones_por_min"], s["causa_dominante"]), (12.0, "compiling_programs"))
        watch.report(r)

    def test_passes_before_and_after_the_demotion(self):
        lines = []
        for n in range(1, 5):
            ms = 10.0 if n < 3 else 30.0
            lines += [
                stamp(60 * n, minute(n, demoted=130)),
                stamp(60 * n, f"leapfrog3: pass times: min={n} frames=48 frame_ms=60.00 gfx_ms=50.00 gfx_gap_ms=10.00 compute_ms=8.00 window_ms=0.50 lost=0"),
                stamp(60 * n, f"leapfrog3: pass groups: min={n} gfx.rays_gi={ms:.2f}ms/20.0% compute.gi=5.00ms/8.3%"),
                stamp(60 * n, f"leapfrog3: pass top: min={n} 1=gfx/rays_gi/{ms:.2f}ms/20.0%/2.0x/PPR_Raytrace:be59cd593738e557 2=compute/unnamed/5.00ms/8.3%/1.0x/cs=00000000000000ff"),
            ]
        p = watch.analyse(lines)["pases"]
        self.assertEqual((p["minutos"], p["frame_ms"], p["gfx_gap_ms"]), (4, 60.0, 10.0))
        self.assertEqual((p["grupos"]["gfx.rays_gi"], p["grupos_antes"]["gfx.rays_gi"], p["grupos_despues"]["gfx.rays_gi"]), (20.0, 10.0, 30.0))
        self.assertEqual(p["top"]["gfx/rays_gi/PPR_Raytrace:be59cd593738e557"], (20.0, 4))
        self.assertIn("PPR_Raytrace", watch.report(watch.analyse(lines)))

    def test_the_engines_own_clock(self):
        text = (
            "PC renderer: the card's time per frame over 8 frames (0 lists had no clock): the graphics queue worked 50.00 ms of 60.00 in 40 lists, 1.00 ms of it in 9 kinds more than these:"
            " | 9.000 ms (1.0x) cs=6d7fe7745ab9c6d8 | 2.000 ms (4.0x) draws  to [tex12:Target tex9:Depth]; the compute queue worked 5.00 ms of 60.00 in 9 lists, 0.00 ms of it in 0 kinds more"
            " than these: | 4.000 ms (1.0x) cs=00000000000000ff;"
        )
        clock = watch.analyse([stamp(1, text), stamp(300, text.replace("tex12", "tex77"))])["reloj_upstream"]
        self.assertEqual(clock["veces"], 2)
        self.assertEqual((clock["antes"], clock["despues"]), ({}, {}))
        self.assertEqual(clock["clases"]["gfx/draws  to [Target Depth]"], 2.0)
        self.assertEqual(clock["clases"]["compute/cs=00000000000000ff"], 4.0)
        self.assertEqual(clock["clases"]["gfx/RaytraceVBuffer_RayBinning_ShaderBinning_Mixed_WithFar:6d7fe7745ab9c6d8"], 9.0)

    def test_an_empty_log(self):
        self.assertIn("nada que medir", watch.report(watch.analyse([])))


if __name__ == "__main__":
    unittest.main()
