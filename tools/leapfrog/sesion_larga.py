#!/usr/bin/env python3
"""Sesión larga: métricas de play.log contra el tiempo, normalizadas por escena (docs/LEAD_SESION.md).

Uso:  python sesion_larga.py <play.log> [minutos_por_tramo=10]

Imprime, por tramo de N minutos desde el arranque:
  1. Mundo normalizado: regresión ms/frame = a + b*draws sobre las líneas de 5 s del mundo
     (draws >= 1500, fps < 45) y el valor en 4000 draws ("ms@4000"): compara escenas de distinto peso.
     Si ms@4000 crece con el tiempo de juego, la degradación es real y no la escena.
  2. Memoria: card own/shared (DXGI), privada del proceso, copias del título (cuenta/MB), CPU prep.
  3. Rechazos del streaming del título por segundo (pager).
  4. Si el log tiene "fork session probe" (CLANCY_FORK_SESSION_PROBE=1): reloj/temperatura/potencia de la
     placa, dispatches/barreras/RT por frame, estructuras RT vivas, commit y handles del proceso.
Solo biblioteca estándar. No toca el log.
"""
import collections
import re
import sys
from datetime import datetime

ANSI = re.compile(r"\x1b\[[0-9;]*m")
FRAME = re.compile(
    r"([\d.]+) fps, ([\d.]+) ms/frame \(([\d.]+) ms preparing.*?; ([\d.]+) ms on the GPU.*?(\d+) draws/frame"
)
MEM = re.compile(r"in use (\d+) MB of a budget of (\d+) MB, the PC.s shared with the card in use (\d+)")
SHADOW = re.compile(r"process (\d+) MB private.*?title memory (\d+) alive (\d+) MB")
REFUSE = re.compile(r"streamed memory: (\d+) refusals of ([\d.]+) MB in all for the title.s budget.*?in the last (\d+) s")
PROBE_W = re.compile(r"(\d+) draws a frame, ([\d.]+) ms a frame per 1000 draws")
PROBE_K = re.compile(
    r"([\d.]+) dispatches, ([\d.]+) title barriers, ray tracing ([\d.]+) builds ([\d.]+) updates ([\d.]+) top-level builds; "
    r"ray-tracing structures alive (\d+) \((\d+) MB\)"
)
PROBE_C = re.compile(r"card: clock (\S+) of (\S+) MHz, memory (\S+) MHz, (\S+?)(?: C)? \(warning at [^)]*\), fan (.+?), power (\S+?)%?;")
PROBE_P = re.compile(r"commit (\d+) MB, working set (\d+) MB, handles (\d+)")


def ts(line):
    try:
        return datetime.strptime(line[:19], "%Y-%m-%dT%H:%M:%S")
    except ValueError:
        return None


def main():
    path = sys.argv[1]
    width = int(sys.argv[2]) if len(sys.argv) > 2 else 10
    t0 = None
    world = collections.defaultdict(list)
    last = collections.defaultdict(dict)
    refuse = collections.defaultdict(list)
    probe = collections.defaultdict(list)
    cur = None
    with open(path, encoding="utf-8", errors="ignore") as f:
        for raw in f:
            line = ANSI.sub("", raw)
            t = ts(line)
            if t is None:
                continue
            t0 = t0 or t
            k = int((t - t0).total_seconds() / 60 // width) * width
            m = FRAME.search(line)
            if m and "draws/frame" in line:
                fps, ms, prep, gw, draws = float(m[1]), float(m[2]), float(m[3]), float(m[4]), int(m[5])
                if draws >= 1500 and fps < 45:
                    world[k].append((ms, draws, gw, prep))
                cur = k
                continue
            m = MEM.search(line)
            if m:
                last[k].update(own=int(m[1]), budget=int(m[2]), shared=int(m[3]))
                continue
            m = SHADOW.search(line)
            if m:
                last[k].update(private=int(m[1]), copies=int(m[2]), copies_mb=int(m[3]))
                continue
            m = REFUSE.search(line)
            if m:
                refuse[k].append(int(m[1]) / max(1, int(m[3])))
                continue
            if "fork session probe" in line:
                row = {}
                for rx, names in (
                    (PROBE_W, ("draws", "ms_per_kdraw")),
                    (PROBE_K, ("disp", "barr", "rt_b", "rt_u", "rt_t", "rt_alive", "rt_mb")),
                    (PROBE_C, ("mhz", "max_mhz", "mem_mhz", "celsius", "fan", "power")),
                    (PROBE_P, ("commit", "ws", "handles")),
                ):
                    mm = rx.search(line)
                    if mm:
                        row.update(zip(names, mm.groups()))
                probe[k].append(row)
    print(f"# {path}\n# tramos de {width} min desde {t0}")
    print("\n## 1-3. mundo normalizado, memoria, streaming")
    print("min  n   ms@4000  fps@4000  ms/1kdraws  draws_med  gpu_wait  prep | own  budget shared private copias(MB) | rechazos/s")
    for k in sorted(set(world) | set(last)):
        v = world.get(k, [])
        mem = last.get(k, {})
        ref = refuse.get(k, [])
        refs = f"{max(ref):.0f} max" if ref else "-"
        memtxt = f"{mem.get('own', '-')} {mem.get('budget', '-')} {mem.get('shared', '-')} {mem.get('private', '-')} {mem.get('copies', '-')}({mem.get('copies_mb', '-')})"
        if len(v) < 8:
            print(f"{k:3d} {len(v):3d}   (pocas líneas del mundo)                                   | {memtxt} | {refs}")
            continue
        n = len(v)
        mx = sum(d for _, d, _, _ in v) / n
        my = sum(ms for ms, _, _, _ in v) / n
        sxx = sum((d - mx) ** 2 for _, d, _, _ in v)
        sxy = sum((d - mx) * (ms - my) for ms, d, _, _ in v)
        b = sxy / sxx if sxx else 0.0
        p = my - b * mx + b * 4000
        med = sorted(d for _, d, _, _ in v)[n // 2]
        gw = sum(g for _, _, g, _ in v) / n
        prep = sum(c for _, _, _, c in v) / n
        print(
            f"{k:3d} {n:3d} {p:8.1f} {1000 / p:8.1f} {b * 1000:10.2f} {med:9d} {gw:9.1f} {prep:5.1f} | {memtxt} | {refs}"
        )
    if probe:
        print("\n## 4. fork session probe (medianas del tramo)")
        cols = ("ms_per_kdraw", "mhz", "max_mhz", "mem_mhz", "celsius", "power", "fan", "disp", "barr", "rt_b", "rt_u", "rt_t", "rt_alive", "rt_mb", "commit", "ws", "handles")
        print("min " + " ".join(cols))
        for k in sorted(probe):
            out = []
            for c in cols:
                vals = []
                for r in probe[k]:
                    try:
                        vals.append(float(re.sub(r"[^\d.]", "", r.get(c, "")) or "nan"))
                    except ValueError:
                        pass
                vals = sorted(x for x in vals if x == x)
                out.append(f"{vals[len(vals) // 2]:.1f}" if vals else "?")
            print(f"{k:3d} " + " ".join(out))
    print(
        "\nQué mirar: ms@4000 sube con el tiempo de JUEGO (no de menú) = degradación real. Si con la sonda el reloj de la\n"
        "placa baja respecto de max_mhz o la temperatura se acerca a la de aviso mientras ms@4000 sube: térmico/potencia.\n"
        "Si el reloj se mantiene y suben dispatches/barreras/rt_*: más trabajo por frame. Si nada de eso cambia y own\n"
        "sigue sobre budget: residencia de WDDM (memoria en la RAM compartida que la placa lee por PCIe)."
    )


if __name__ == "__main__":
    main()
