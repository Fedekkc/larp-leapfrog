#!/usr/bin/env python3
# larp-leapfrog, frente shaders (GPL-3.0-or-later). Ranking de programas por ms de GPU por frame.
#
# Lee play.log de una corrida con CLANCY_CARD_TIMES=1 (cualquier build; lineas "the card's time by what
# ran (CLANCY_CARD_TIMES)") y/o del zip de diagnostico con CLANCY_GPU_TIMING=1 (lineas "the card's time by
# command (timing run)", nivel debug). Descarta los primeros reportes (carga/calentamiento) y da, por
# programa, la media y la mediana de ms por frame entre reportes, y el top N.
#
#   py -3 ranking_programas.py ..\logs\play.log                 (top 30, salta los 6 primeros reportes)
#   py -3 ranking_programas.py A\play.log B\play.log            (A/B: diferencia por programa)
#   py -3 ranking_programas.py play.log --top 50 --skip 10 --csv ranking.csv
#
# Solo biblioteca estandar. No modifica nada: escribe en pantalla (y en --csv si se pide).
import argparse
import csv
import re
import statistics
import sys
from collections import defaultdict

ANSI = re.compile(r"\x1b\[[0-9;]*m")
HASH = re.compile(r"\b(vertex|pixel|compute|mesh|amplification|hull|domain|geometry) ([0-9a-f]{16})\b")
CARD = "the card's time by what ran (CLANCY_CARD_TIMES)"
HEAVIEST = "the heaviest as ms a frame (stretches a frame, the longest stretch in ms): "
DRAWS = "as ms a frame: "
ITEM = re.compile(r"^(.*) (-?\d+(?:\.\d+)?) \((\d+(?:\.\d+)?), (\d+(?:\.\d+)?)\)$")
LAST = re.compile(r"^(.*) (-?\d+(?:\.\d+)?)$")
TOTAL = re.compile(r"graphics queue ([\d.]+) ms in \d+ kinds, compute queue ([\d.]+) ms")
TIMING = re.compile(r"the card's time by command \(timing run\): ([\d.]+) ms a frame in ([\d.]+) commands a frame, the longest ([\d.]+) ms: (.*)$")
FRAMES = re.compile(r"per frame over (\d+) frames")


def split_items(text):
    # "a 1.0 (2.0, 3.0); b 0.5 (1.0, 0.7)": ';' separa (los nombres no la llevan).
    return [t.strip() for t in text.split("; ") if t.strip()]


def parse(path, skip):
    """Por reporte: {nombre: ms/frame}; tambien los draws por su ultima etapa y los totales."""
    reports, draws, totals, timing = [], [], [], []
    timing_block, last_timing_frame = {}, None
    other = defaultdict(list)
    with open(path, encoding="utf-8", errors="replace") as f:
        for raw in f:
            line = ANSI.sub("", raw.rstrip("\n"))
            if CARD in line and HEAVIEST in line:
                frames = FRAMES.search(line)
                if frames and int(frames.group(1)) < 10:
                    continue  # un reporte de pocos frames (carga, menu) no representa
                head, rest = line.split(HEAVIEST, 1)
                tot = TOTAL.search(head)
                if tot:
                    totals.append((float(tot.group(1)), float(tot.group(2))))
                heavy, _, tail = rest.partition("; the draws of all pipelines by their last stage's program")
                rep = {}
                for it in split_items(heavy):
                    m = ITEM.match(it)
                    if m:
                        rep[m.group(1)] = rep.get(m.group(1), 0.0) + float(m.group(2))
                reports.append(rep)
                d = {}
                if DRAWS in tail:
                    for it in split_items(tail.split(DRAWS, 1)[1]):
                        m = LAST.match(it)
                        if m:
                            d[m.group(1)] = float(m.group(2))
                draws.append(d)
            elif "the card's time by command (timing run): " in line:
                m = TIMING.search(line)
                if m:
                    timing_block[m.group(4).strip()] = float(m.group(1))
            elif "the card's time by command (timing run), all" in line:
                if timing_block:
                    timing.append(timing_block)
                timing_block = {}
            for key in ("shader replaced", "shader replacement refused", "fork: CLANCY_FORK_REPLACE", "CLANCY_FORK_SHADER_OPT",
                        "shader replacements: folder read"):
                if key in line:
                    other[key].append(line[-300:])
    if timing_block:
        timing.append(timing_block)
    return reports[skip:], draws[skip:], totals[skip:], timing[skip:], other, len(reports)


def summarize(reports):
    names = defaultdict(list)
    for rep in reports:
        for name in rep:
            names[name]
    n = len(reports)
    out = []
    for name in names:
        # Un reporte sin el nombre: no entro en el top 40 de ese reporte -> cuenta como 0 (cota baja).
        vals = [rep.get(name, 0.0) for rep in reports]
        out.append((statistics.fmean(vals), statistics.median(vals), sum(1 for v in vals if v > 0), name))
    out.sort(key=lambda r: -r[0])
    return out, n


def hashes(name):
    return " ".join(f"{s} {h}" for s, h in HASH.findall(name))


def print_rank(title, rows, n, top):
    print(f"\n== {title} (media sobre {n} reportes; 'en' = reportes donde aparece) ==")
    print(f"{'#':>3} {'ms/frame':>9} {'mediana':>8} {'en':>4}  programa")
    for i, (mean, med, seen, name) in enumerate(rows[:top], 1):
        print(f"{i:>3} {mean:9.3f} {med:8.3f} {seen:>4}  {name[:150]}")


def main():
    ap = argparse.ArgumentParser(description="Ranking de programas por ms de GPU por frame (play.log)")
    ap.add_argument("logs", nargs="+", help="play.log (uno, o dos para A/B)")
    ap.add_argument("--top", type=int, default=30)
    ap.add_argument("--skip", type=int, default=6, help="reportes iniciales descartados (carga)")
    ap.add_argument("--csv", help="escribe el ranking completo (o el A/B) en este CSV")
    a = ap.parse_args()
    runs = []
    for path in a.logs[:2]:
        reports, draws, totals, timing, other, seen = parse(path, a.skip)
        print(f"\n##### {path}: {seen} reportes CLANCY_CARD_TIMES, {len(reports)} usados (--skip {a.skip}); "
              f"{len(timing)} reportes de timing run")
        for key, lines in other.items():
            print(f"  {key}: {len(lines)} linea(s); ultima: ...{lines[-1][-200:]}")
        if totals:
            g = statistics.fmean(t[0] for t in totals)
            c = statistics.fmean(t[1] for t in totals)
            print(f"  cola grafica {g:.2f} ms/frame, cola compute {c:.2f} ms/frame (media)")
        rows, n = summarize(reports)
        if rows:
            print_rank("lo que corrio (CLANCY_CARD_TIMES)", rows, n, a.top)
            drows, dn = summarize(draws)
            print_rank("draws por programa de la ultima etapa", drows, dn, min(a.top, 15))
        trows, tn = summarize(timing)
        if trows:
            print_rank("timing run (CLANCY_GPU_TIMING, zip de diagnostico; cada lista sola)", trows, tn, a.top)
        runs.append(rows or trows)
        if a.csv and len(a.logs) == 1:
            with open(a.csv, "w", newline="", encoding="utf-8") as f:
                w = csv.writer(f)
                w.writerow(["rank", "ms_per_frame_mean", "ms_per_frame_median", "reports_seen", "hashes", "what"])
                for i, (mean, med, seen_n, name) in enumerate(rows or trows, 1):
                    w.writerow([i, f"{mean:.4f}", f"{med:.4f}", seen_n, hashes(name), name])
    if len(runs) == 2:
        A = {r[3]: r[0] for r in runs[0]}
        B = {r[3]: r[0] for r in runs[1]}
        keys = sorted(set(A) | set(B), key=lambda k: -max(A.get(k, 0), B.get(k, 0)))
        print(f"\n== A/B por programa: A={a.logs[0]}  B={a.logs[1]} (ms/frame, media; B-A negativo = B mas rapido) ==")
        print(f"{'A':>8} {'B':>8} {'B-A':>8}  programa")
        for k in keys[: a.top]:
            print(f"{A.get(k, 0):8.3f} {B.get(k, 0):8.3f} {B.get(k, 0) - A.get(k, 0):+8.3f}  {k[:150]}")
        if a.csv:
            with open(a.csv, "w", newline="", encoding="utf-8") as f:
                w = csv.writer(f)
                w.writerow(["A_ms", "B_ms", "B_minus_A", "hashes", "what"])
                for k in keys:
                    w.writerow([f"{A.get(k, 0):.4f}", f"{B.get(k, 0):.4f}", f"{B.get(k, 0) - A.get(k, 0):+.4f}", hashes(k), k])
    return 0


if __name__ == "__main__":
    sys.exit(main())
