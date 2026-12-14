"""[frente medicion] tools/leapfrog_analisis.py sobre un log sintetico: mismos numeros que la cabina
(apps/clancy-launcher/src/lastrun.rs, test the_trend_is_corrected_by_scene) y un informe HTML valido.

    py -3 tools\\tests_medicion\\test_leapfrog_analisis.py
"""
import json
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import leapfrog_analisis as la  # noqa: E402


def synthetic():
    out = []
    for i in range(720):
        t = i * 5.0
        draws = [1500, 2500, 4200, 6500, 8500][i % 5]
        ms = (30.0 + 0.004 * draws) * (1.0 + 0.1 * t / 3600.0)
        h, m, s = 10 + i * 5 // 3600, (i * 5 // 60) % 60, (i * 5) % 60
        stamp = f"2026-12-14T{h:02}:{m:02}:{s:02}.000000Z"
        out.append(f"{stamp}  INFO clancy_gpu::host: {1000 / ms:.1f} fps, {ms:.1f} ms/frame (1.0 ms preparing: copies 0.1 ms 0.1 MB; "
                   f"9.0 ms on the GPU; 0.0 ms copying back 0.0 MB), {draws} draws/frame; dropped per frame: 0")
        out.append(f"{stamp}  INFO clancy_gpu::host:   card memory, the system's count: the card's own in use {7400 + i // 2} MB of a "
                   f"budget of 6700 MB, the PC's shared with the card in use 900 MB of 15000 MB")
    return "\n".join(out) + "\n"


def main():
    d = Path(tempfile.mkdtemp())
    log = d / "play.log"
    log.write_text(synthetic(), encoding="utf-8")
    (d / "play.bench.json").write_text(json.dumps({"etiqueta": "20261214-100000_equilibrado", "perfil": "equilibrado"}), encoding="utf-8")
    html, js = d / "r.html", d / "r.json"
    assert la.main([str(log), "--html", str(html), "--json", str(js)]) == 0
    a = json.loads(js.read_text(encoding="utf-8"))["runs"][0]
    assert a["label"] == "20261214-100000_equilibrado", a["label"]
    # Los mismos numeros que lastrun.rs (Rust) sobre el mismo texto.
    assert abs(a["fps_std"] - 19.169112077156225) < 1e-6, a["fps_std"]
    assert a["drop_window"] == "15 min" and -9 < a["drop_pct"] < -4, a["drop_pct"]
    assert -12 < a["trend_pct_h"] < -6, a["trend_pct_h"]
    assert a["over_last"] > a["over_first"]
    text = html.read_text(encoding="utf-8")
    assert text.startswith("<!DOCTYPE html>") and "<svg" in text and 'src="http' not in text  # autocontenido
    # --bench recorta a 10 minutos desde la primera linea del mundo.
    js2 = d / "b.json"
    la.main([str(log), "--bench", "--json", str(js2)])
    b = json.loads(js2.read_text(encoding="utf-8"))["runs"][0]
    assert 110 <= b["n_world"] <= 122, b["n_world"]
    print("ok")


if __name__ == "__main__":
    main()
