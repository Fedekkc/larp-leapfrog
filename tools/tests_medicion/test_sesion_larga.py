"""[2.8.0] tools/leapfrog/sesion_larga.py lee la parte "mem28:" de la sonda, VidMM por clase de prioridad y las
líneas "fork mem28:" de una sola vez (docs/ETAPA1.md), sobre un log sintético con el formato de forkmem.rs/forkh1.rs.

    py -3 tools\\tests_medicion\\test_sesion_larga.py
"""
import contextlib
import io
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "leapfrog"))
import sesion_larga as sl  # noqa: E402


def probe_line(minute, stamp):
    kind = "{} heaps {} free {} empty largest free {}"
    mem28 = (
        "; mem28: geometry: pieces live {} MB, chunks held {} MB (past the pieces {} MB), made over live pieces {} MB "
        "since the start, on chunks of 64K {} 256K {} 1M {} 4M {} MB; rt: top levels {} MB, prebuilt compactable {} MB "
        "other {} MB, title updatable {} MB static {} MB, slabs {} MB (leased {}), blocks {} MB, positions pool {} MB "
        "(taken {}, with memory {}), structure chunks with memory {} MB, kept decoded indices {} MB ({} buffers), "
        "scratch most {} MB; heaps: card {}; tiles {}; long {} (released {}); copies: pool card {} MB pc {} MB, owned "
        "heaps kept {} MB alive {} MB (past the copies {} MB); held for lists {} objects {} MB (most {} MB); elastic "
        "{} MB, rises held by the asked bytes {}"
    ).format(
        700 + minute, 960, 260 - minute, 40, 690, 720, 800, 960,
        30, 120, 80, 90, 40, 300, 210, 150, 96, 60, 64, 140, 12, 7, 16,
        kind.format(28, 300, 1, 60), kind.format(14, 120, 0, 40), kind.format(0, 0, 0, 0), 0,
        780, 20, 400, 250, 150, 1200, 170, 260, 3000, minute,
    )
    vidmm = (
        "vidmm: process local 6600 MB of a budget of 7071 (asked 6900), demoted 300 MB; non-local 700 MB of a budget of "
        "15000 (asked 700), demoted 0 MB; segment 1 (memory): ours 6600 MB, 2 of ours evicted lately, ours evicted for "
        "preparation +0 MB; all resident 7400 MB, evicted +64 MB; demoted by priority class "
        "(minimum/low/normal/high/maximum) 0/256/44/0/0 MB; segment 1 evicted by priority class +0/64/0/0/0 MB"
    )
    return (
        f"{stamp}  INFO clancy_gpu::forksesion: fork session probe (CLANCY_FORK_SESSION_PROBE): minute {minute}: in the "
        "world 60 s: 25.0 fps, 40.0 ms a frame, 10.0 ms waiting for the GPU, 4000 draws a frame, 10.00 ms a frame per "
        "1000 draws; per frame (all 1500 frames): 95 dispatches, 0 title barriers, ray tracing 0.07 builds 0.12 "
        "updates 0.20 top-level builds; ray-tracing structures alive 868 (117 MB); card: clock 2600 of 2044 MHz, "
        "memory 1740 MHz, 60 C (warning at ?), fan 1535 rpm, power 90%; process: commit 16291 MB, working set 7552 MB, "
        f"handles 2729; pause cap: 0 presents held 0 ms (in all 0); H1 x; {vidmm}{mem28}"
    )


def main():
    lines = ["2026-12-18T10:00:00.000000Z  INFO clancy_gpu::host: start"]
    lines.append("2026-12-18T10:00:30.000000Z  INFO clancy_gpu::forkmem: fork mem28: XeSS frame generation's swap chain "
                 "made: the card's own in use 900 MB before, 1100 MB after (+200 MB)")
    for minute in range(1, 21):
        stamp = f"2026-12-18T10:{minute:02}:00.000000Z"
        lines.append(probe_line(minute, stamp))
    with tempfile.TemporaryDirectory() as d:
        log = Path(d) / "play.log"
        log.write_text("\n".join(lines) + "\n", encoding="utf-8")
        out = io.StringIO()
        sys.argv = ["sesion_larga.py", str(log), "10"]
        with contextlib.redirect_stdout(out):
            sl.main()
    text = out.getvalue()
    assert "## 8. mem28" in text, text
    assert "-- geo" in text and "-- rt" in text and "-- heaps" in text and "-- copies" in text, text
    # El tramo 10-19: pieces live 710..719 -> mediana 715 (o 714/716 según la paridad), chunks 960.
    row = next(l for l in text.splitlines() if l.startswith(" 10 ") and " 960 " in l)
    assert row.split()[2] == "960", row
    assert "## 9. VidMM por clase" in text, text
    nine = text.split("## 9. VidMM por clase")[1].splitlines()
    assert any(l.startswith("  0 ") and l.split()[1:6] == ["0", "256", "44", "0", "0"] for l in nine), nine[:4]
    assert "## 9b." in text and "XeSS frame generation's swap chain made" in text, text
    print("ok: sesion_larga lee mem28, VidMM por clase y fork mem28")


if __name__ == "__main__":
    main()
