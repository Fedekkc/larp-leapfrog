#!/usr/bin/env python3
"""[fork fase 1] Resumen de una corrida de Clancy / larp-leapfrog desde logs/play.log.

Uso:  py -3 tools\\bench_resumen.py [logs\\play.log] [--draws 1000] [--desde HH:MM:SS] [--hasta HH:MM:SS]

Lee el log (con o sin colores ANSI) y da:
  - fps reales en el mundo: las lineas "N fps, N ms/frame (...), N draws/frame" de clancy_gpu::host
    (una cada ~5 s; cuentan los Present del juego, no las imagenes generadas). Son "del mundo"
    las de mas de --draws draws/frame (1000 = WORLD_DRAWS de sessionwatch.rs). Mediana, p10, p90;
    y de las lineas "times between presents" de las mismas ventanas: p99 y la mas larga.
  - VRAM: "card memory, the system's count: the card's own in use U MB of a budget of B MB":
    min/mediana/max de U y de B, y % de las lineas (= del tiempo, una cada ~5 s) con U > B.
  - generacion de frames: XeSS ("XeSS frame generation: P presents a second, S pictures shown;
    between presents longest L ms, a over 50 ms, b over 100 ms; ... n paused") y FSR ("AMD's swap
    chain showed N pictures a second"): imagenes/s, relacion imagenes/present, intervalos largos.
    Tambien "fork fg pace" si esta (CLANCY_FORK_FG_PACE).
  - pausas del pager: "the title holds the game for the streaming" -> "pause is over", su duracion,
    y los rechazos del presupuesto de streaming (ultima linea "refusals").
  - caidas: device removed / 0x887A0005 / "host GPU failure", con resumen DRED (page fault,
    breadcrumbs: listas terminadas y la primera sin terminar) y las submissions en vuelo.
  - CLANCY_AB: lineas de fps con "| A/B side X bits N" (mediana por lado, sin las "mixed") y lineas
    "A/B phase N [side X] bits N on [...]" (mediana de medianas por lado y pares consecutivos).
"""
import re
import statistics as st
import sys
from collections import defaultdict
from pathlib import Path

ANSI = re.compile(r"\x1b\[[0-9;]*m")
TS = re.compile(r"^(\d{4}-\d\d-\d\dT(\d\d):(\d\d):(\d\d(?:\.\d+)?))Z")
FPS = re.compile(r"clancy_gpu::host: ([\d.]+) fps, ([\d.]+) ms/frame \(([\d.]+) ms preparing.*?; ([\d.]+) ms on the GPU;"
                 r".*?\), (\d+) draws/frame")
BUSY = re.compile(r"the card about (\d+)% busy")
SIDE = re.compile(r"\| A/B side (\w+)")
TIMES = re.compile(r"times between presents over (\d+) frames: shortest ([\d.]+) ms, median ([\d.]+), "
                   r"95th percentile ([\d.]+), 99th ([\d.]+), longest ([\d.]+)")
VRAM = re.compile(r"card memory, the system's count: the card's own in use (\d+) MB of a budget of (\d+) MB"
                  r"(?:, the PC's shared with the card in use (\d+) MB)?")
XEFG = re.compile(r"XeSS frame generation: ([\d.]+) presents a second, ([\d.]+) pictures shown; between presents "
                  r"longest ([\d.]+) ms, (\d+) over 50 ms, (\d+) over 100 ms; (\d+) without inputs, (\d+) paused")
FSRFG = re.compile(r"FSR frame generation: AMD's swap chain showed ([\d.]+) pictures a second")
PACE = re.compile(r"fork fg pace: ([\d.]+) Presents of ours a second; between them median ([\d.]+) ms")
HOLD = re.compile(r"streamed memory: the title holds the game for the streaming")
OVER = re.compile(r"streamed memory: the title's streaming pause is over")
REFUSE = re.compile(r"streamed memory: (\d+) refusals of ([\d.]+) MB in all for the title's budget.*?"
                    r"(in the last \d+ s|since the start)")
REMOVED = re.compile(r"device removed|DEVICE_REMOVED|0x887a0005|0x887a0006|host GPU failure", re.I)
FAULT = re.compile(r"page fault at (0x[0-9a-f]+)")
CRUMBS = re.compile(r"breadcrumbs \(done/count, list\) \[([^\]]*)\]")
FLIGHTS = re.compile(r"landing at the removal: (\d+) flights")
PHASE = re.compile(r"A/B phase (\d+)(?: side (\w))? bits (\d+) on \[([^\]]*)\]: (\d+) frames, mean ([\d.]+) ms, "
                   r"median ([\d.]+), p90 ([\d.]+), (\d+) draws a frame")
MINUTE = re.compile(r"session watch .*?minute (\d+): in the world ([\d.]+) fps")


def pct(v, q):
    """Percentil q (0..100) por rango mas cercano; v ordenada."""
    if not v:
        return float("nan")
    return v[min(len(v) - 1, max(0, round(q / 100 * (len(v) - 1))))]


def secs(m):
    return int(m[2]) * 3600 + int(m[3]) * 60 + float(m[4])


def clock(s):
    h, m, x = s.split(":")
    return int(h) * 3600 + int(m) * 60 + float(x)


def side_of(bits):
    return chr(ord("A") + min(int(bits), 25))


def trio(v, unit=""):
    v = sorted(v)
    return f"min {v[0]:.0f}{unit} / mediana {st.median(v):.0f}{unit} / max {v[-1]:.0f}{unit}"


def main(argv):
    args, opts, i = [], {}, 0
    while i < len(argv):
        a = argv[i]
        if a.startswith("--"):
            opts[a[2:]] = argv[i + 1]
            i += 2
        else:
            args.append(a)
            i += 1
    draws_min = int(opts.get("draws", 1000))
    since = clock(opts["desde"]) if "desde" in opts else None
    until = clock(opts["hasta"]) if "hasta" in opts else None
    log = Path(args[0]) if args else Path(__file__).resolve().parent.parent / "logs" / "play.log"
    text = ANSI.sub("", log.read_text(encoding="utf-8", errors="replace"))

    fps_world, fps_all, low = [], [], 0
    gpu_ms, busy = [], []
    times_pending = None
    p99_world, longest_world = [], []
    vram_used, vram_budget, shared, over = [], [], [], 0
    vram_world_over = vram_world = 0
    last_world = False
    xefg, fsrfg, pace = [], [], []
    holds, pauses, refuse_last = [], [], None
    removed, faults, crumbs, flights = [], [], None, None
    ab_fps, ab_mixed = defaultdict(list), 0
    phases = []
    minutes = []
    first_t = last_t = None
    for line in text.splitlines():
        t = TS.match(line)
        now = secs(t) if t else last_t
        if t:
            if since is not None and now < since:
                continue
            if until is not None and now > until:
                continue
            first_t = now if first_t is None else first_t
            last_t = now
        m = TIMES.search(line)
        if m:
            times_pending = (float(m[5]), float(m[6]))
            continue
        m = FPS.search(line)
        if m:
            f, draws = float(m[1]), int(m[5])
            fps_all.append(f)
            last_world = draws > draws_min
            card, mark = BUSY.search(line), SIDE.search(line)
            if mark:
                if mark[1] == "mixed":
                    ab_mixed += 1
                elif last_world:
                    ab_fps[mark[1]].append(f)
            if last_world:
                fps_world.append(f)
                gpu_ms.append(float(m[4]))
                if card:
                    busy.append(int(card[1]))
                if times_pending:
                    p99_world.append(times_pending[0])
                    longest_world.append(times_pending[1])
            else:
                low += 1
            times_pending = None
            continue
        m = VRAM.search(line)
        if m:
            u, b = int(m[1]), int(m[2])
            vram_used.append(u)
            vram_budget.append(b)
            if m[3]:
                shared.append(int(m[3]))
            over += u > b
            if last_world:
                vram_world += 1
                vram_world_over += u > b
            continue
        m = XEFG.search(line)
        if m:
            xefg.append(tuple(float(x) for x in m.groups()))
            continue
        m = FSRFG.search(line)
        if m:
            fsrfg.append(float(m[1]))
            continue
        m = PACE.search(line)
        if m:
            pace.append((float(m[1]), float(m[2])))
            continue
        if HOLD.search(line):
            holds.append(now)
            continue
        if OVER.search(line):
            if holds and now is not None and holds[-1] is not None:
                pauses.append(now - holds[-1])
            continue
        m = REFUSE.search(line)
        if m:
            refuse_last = (int(m[1]), float(m[2]), m[3])
            continue
        m = PHASE.search(line)
        if m:
            phases.append(dict(n=int(m[1]), side=m[2] or side_of(m[3]), on=m[4], frames=int(m[5]),
                               median=float(m[7]), p90=float(m[8]), draws=int(m[9])))
            continue
        m = MINUTE.search(line)
        if m:
            minutes.append((int(m[1]), float(m[2])))
            continue
        if REMOVED.search(line) and "data on (CLANCY_D3D12_DRED)" not in line:
            removed.append(line[:200])
            m = FAULT.search(line)
            if m:
                faults.append(m[1])
            m = CRUMBS.search(line)
            if m:
                crumbs = re.findall(r'"(\d+)/(\d+) (None|Some\((\d+)\))"', m[1])
            continue
        m = FLIGHTS.search(line)
        if m:
            flights = int(m[1])

    out = print
    span = (last_t - first_t) / 60 if first_t is not None and last_t is not None else 0
    out(f"log: {log}  ({span:.1f} min de log)")
    out(f"== fps reales (Present del juego), mundo = > {draws_min} draws/frame")
    if fps_world:
        v = sorted(fps_world)
        out(f"  mundo: mediana {st.median(v):.1f} fps, p10 {pct(v, 10):.1f}, p90 {pct(v, 90):.1f} "
            f"(n={len(v)} lineas de ~5 s; {low} fuera del mundo)")
        out(f"  GPU {st.median(gpu_ms):.1f} ms/frame mediana" + (f", tarjeta ocupada {st.median(busy)} % mediana" if busy else ""))
        if p99_world:
            out(f"  entre Presents en el mundo: p99 mediana {st.median(p99_world):.1f} ms, "
                f"peor p99 {max(p99_world):.1f} ms, el mas largo {max(longest_world):.1f} ms")
    else:
        out(f"  sin lineas del mundo ({len(fps_all)} lineas de fps, todas <= {draws_min} draws/frame)")
    if minutes:
        out("  sessionwatch por minuto: " + ", ".join(f"m{n} {f:.1f}" for n, f in minutes))

    out("== VRAM propia de la tarjeta (cuenta del sistema)")
    if vram_used:
        out(f"  en uso:  {trio(vram_used, ' MB')}")
        out(f"  budget:  {trio(vram_budget, ' MB')}")
        out(f"  por encima del budget: {over * 100 / len(vram_used):.0f} % del tiempo ({over} de {len(vram_used)} lineas)"
            + (f"; en el mundo {vram_world_over * 100 / vram_world:.0f} %" if vram_world else ""))
        if shared:
            out(f"  compartida (RAM del PC) en uso: {trio(shared, ' MB')}")
    else:
        out("  sin lineas de card memory")

    out("== generacion de frames")
    if xefg:
        real = [x for x in xefg if x[0] > 0 and x[1] > x[0] * 1.2]  # ventanas con generacion efectiva
        if real:
            pics = sorted(x[1] for x in real)
            ratio = st.median(x[1] / x[0] for x in real)
            out(f"  XeSS FG: {len(real)} de {len(xefg)} ventanas generando; imagenes/s mediana {st.median(pics):.1f} "
                f"(p10 {pct(pics, 10):.1f}, p90 {pct(pics, 90):.1f}), {ratio:.2f} imagenes por Present")
        else:
            out(f"  XeSS FG: {len(xefg)} ventanas, ninguna con imagenes generadas (menus/carga o FG apagado)")
        longest = sorted(x[2] for x in xefg)
        out(f"  XeSS intervalos: mas largo mediana {st.median(longest):.1f} ms, max {longest[-1]:.1f} ms; "
            f">50 ms {int(sum(x[3] for x in xefg))}, >100 ms {int(sum(x[4] for x in xefg))}; "
            f"pausadas {int(sum(x[6] for x in xefg))}, sin inputs {int(sum(x[5] for x in xefg))}")
    if fsrfg:
        v = sorted(fsrfg)
        out(f"  FSR FG: imagenes/s mediana {st.median(v):.1f} (p10 {pct(v, 10):.1f}, p90 {pct(v, 90):.1f}, n={len(v)})")
    if pace:
        out(f"  fork fg pace: {st.median(p[0] for p in pace):.1f} Presents/s, intervalo mediano {st.median(p[1] for p in pace):.1f} ms")
    if not (xefg or fsrfg or pace):
        out("  sin lineas de generacion de frames")

    out("== pager (streaming)")
    out(f"  pausas del juego por streaming: {len(holds)}" +
        (f"; duracion mediana {st.median(pauses) * 1000:.0f} ms, max {max(pauses) * 1000:.0f} ms" if pauses else ""))
    if refuse_last:
        out(f"  rechazos del presupuesto ({refuse_last[2]}): {refuse_last[0]} por {refuse_last[1]:.0f} MB")

    out("== caidas")
    if removed:
        out(f"  DEVICE REMOVED: {len(removed)} lineas; primera: {removed[0][:160]}")
        if faults:
            out(f"  DRED page fault en {faults[0]}")
        if crumbs:
            done = sum(1 for d, c, _, _ in crumbs if d == c)
            idle = sum(1 for d, c, _, _ in crumbs if int(d) == 0 and d != c)
            mid = [(i, d, c, lst) for i, (d, c, _, lst) in enumerate(crumbs) if 0 < int(d) < int(c)]
            msg = f"  DRED breadcrumbs: {len(crumbs)} listas: {done} terminadas, {idle} sin empezar, {len(mid)} a medias"
            if mid:
                msg += "; a medias: " + ", ".join(f"#{i} {d}/{c}" + (f" (lista {lst})" if lst else "") for i, d, c, lst in mid[:4])
            out(msg)
        if flights is not None:
            out(f"  submissions en vuelo al caer: {flights}")
    else:
        out("  ninguna")

    if ab_fps or phases or ab_mixed:
        out("== CLANCY_AB")
        out(f"  lineas de fps del mundo con lado: {sum(map(len, ab_fps.values()))}, 'mixed' descartadas: {ab_mixed}")
        for s in sorted(ab_fps):
            v = sorted(ab_fps[s])
            out(f"  lado {s}: mediana {st.median(v):.1f} fps (p10 {pct(v, 10):.1f}, n={len(v)})")
        if "A" in ab_fps and "B" in ab_fps:
            a, b = st.median(ab_fps["A"]), st.median(ab_fps["B"])
            out(f"  B vs A: {b - a:+.1f} fps ({(b / a - 1) * 100:+.1f} %)")
        world = [p for p in phases if p["draws"] > draws_min and p["frames"] > 0]
        if world:
            for s in sorted({p["side"] for p in world}):
                ms = [p["median"] for p in world if p["side"] == s]
                out(f"  fases lado {s}: mediana de medianas {st.median(ms):.1f} ms/frame (= {1000 / st.median(ms):.1f} fps), n={len(ms)}")
            pairs = [(x, y) for x, y in zip(world, world[1:]) if x["n"] + 1 == y["n"] and {x["side"], y["side"]} == {"A", "B"}]
            if pairs:
                d = [(y["median"] - x["median"]) * (1 if y["side"] == "B" else -1) for x, y in pairs]
                err = st.stdev(d) / len(d) ** 0.5 if len(d) > 1 else float("nan")
                out(f"  pares consecutivos A/B: {len(d)}; B - A = {st.mean(d):+.2f} ms/frame (+-{err:.2f}), "
                    f"B mas rapido en {sum(1 for x in d if x < 0)} de {len(d)}")


if __name__ == "__main__":
    main(sys.argv[1:])
