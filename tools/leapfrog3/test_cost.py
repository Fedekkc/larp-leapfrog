#!/usr/bin/env python3
"""python -m unittest discover -s tools/leapfrog3"""
import json
import unittest

import cost
from test_watch import stamp

LINE = "PC renderer: the card's time per frame over 8 frames (0 lists had no clock): the graphics queue worked {worked} ms of {frame} in {lists} lists, {tail} ms of it in 800 kinds more than these: {kinds}; the compute queue worked 0.00 ms of 0.00 in 0 lists, 0.00 ms of it in 0 kinds more than these:;"
GBUFFER = "draws  to [tex1:Target tex2:Target tex3:Target tex4:Target tex5:Target tex6:Target tex7:Depth tex7:Depth]"


def sample(worked, frame, lists, tail, kinds):
    return LINE.format(worked=worked, frame=frame, lists=lists, tail=tail, kinds=" ".join(f"| {ms:.3f} ms (1.0x) {kind}" for kind, ms in kinds))


class Cost(unittest.TestCase):
    def test_programs_and_draws_find_their_effect(self):
        known = {"6697dff15287e544": "GatherRaymarchedLocalLightsClassified16", "39f0e9aeb156a61c": "CS_ScreenProbes_ActivateRays", "8b566eecfb71cacc": "CS_RaytracingResolve"}
        for kind, effect in [
            ("cs=6697dff15287e544", "niebla y luz volumetrica"),
            ("cs=39f0e9aeb156a61c", "luz indirecta (GI)"),
            ("cs=8b566eecfb71cacc", "reflejos"),
            ("cs=0000000000000001", cost.UNNAMED),
            (GBUFFER, "geometria (G-buffer, piel, pelo)"),
            ("draws  to [tex9:Depth tex9:Depth]", "sombras"),
            ("draws  to [tex9:Target tex8:DepthRead tex8:DepthRead]", "draws a 1-2 targets (transparentes, post, HUD)"),
            ("structures for rays", "estructuras de rayos (BVH)"),
            ("clears", cost.COPIES),
            ("lists of our own", cost.OURS),
        ]:
            self.assertEqual(cost.effect_of(kind, known), effect, kind)
        # Las palabras son las de fork_passes.rs: las del reparto del motor y las de aca no se separan.
        self.assertEqual([cost.group_of(n) for n in ("CS_SceneColorTemporalResolveDualOutput", "CS_IrradianceCache_Shade", "CS_PedStandardSkinning_9", "HeapDefragmentation")], ["post", "gi", "geometry", "compute_other"])

    def test_the_words_are_those_of_the_engine(self):
        import re
        from pathlib import Path

        source = (Path(cost.__file__).resolve().parents[2] / "native/crates/clancy-native-pc/src/render/fork_passes.rs").read_text(encoding="utf-8")
        table = source[source.index("const WORDS") : source.index("let program = program.to_ascii_lowercase()")]
        engine = [(group, re.findall(r'"([^"]+)"', words)) for group, words in re.findall(r'\("(\w+)", &\[([^\]]*)\]\)', table)]
        self.assertEqual(engine, [(group, list(words)) for group, words in cost.WORDS])

    def test_only_the_world_counts_and_the_tail_is_there(self):
        lines = [
            stamp(0, "upscaler: FSR, the engine draws 0.500 of the output's width and height"),
            stamp(10, sample(4.0, 25.0, 10, 1.0, [("clears", 3.0)])),
            stamp(100, sample(40.0, 44.0, 58, 18.0, [(GBUFFER, 5.0), ("cs=6697dff15287e544", 3.0), ("cs=39f0e9aeb156a61c", 2.0), ("structures for rays", 2.0), ("lists of our own", 2.0), ("draws  to [tex9:Depth]", 1.0), ("clears", 1.0), ("cs=0000000000000001", 6.0)])),
            stamp(200, "upscaler: from now on FSR, the engine draws 0.333 of the output's width and height"),
            stamp(300, sample(80.0, 84.0, 62, 20.0, [("cs=6697dff15287e544", 22.0), ("cs=39f0e9aeb156a61c", 13.0), (GBUFFER, 5.0), ("lists of our own", 20.0)])),
        ]
        r = cost.analyse(lines)
        self.assertEqual((r["muestras"], r["en_el_mundo"], r["escala_inicial"], r["democion_s"]), (3, 2, 0.5, None))
        before, other = r["estados"]["antes"], r["estados"]["otra_escala"]
        self.assertEqual((before["muestras"], r["estados"]["despues"]["muestras"], other["muestras"], other["escalas"]), (1, 0, 1, [0.333]))
        self.assertEqual((before["cuadro_ms"], before["gpu_ms"]), (44.0, 40.0))
        effects = before["efectos"]
        self.assertEqual((effects[cost.TAIL], effects["niebla y luz volumetrica"], effects["luz indirecta (GI)"], effects["sombras"], effects[cost.UNNAMED]), (18.0, 3.0, 2.0, 1.0, 6.0))
        self.assertAlmostEqual(sum(effects.values()), before["gpu_ms"])
        self.assertEqual(other["efectos"]["niebla y luz volumetrica"], 22.0)
        self.assertIn("GatherRaymarchedLocalLightsClassified16:6697dff15287e544", before["clases"])
        text = cost.report(r)
        self.assertIn("niebla y luz volumetrica", text)
        self.assertIn("3.00 (8%)", text)
        json.dumps(r)

    def test_a_log_without_samples(self):
        self.assertIn("nada que repartir", cost.report(cost.analyse([stamp(0, "60.0 fps, 16.7 ms/frame, 300 draws/frame")])))


if __name__ == "__main__":
    unittest.main()
