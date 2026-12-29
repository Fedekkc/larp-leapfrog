#!/usr/bin/env python3
"""larp-leapfrog 3: a donde se va el tiempo de un cuadro entre el motor y la ventana (docs/LEAPFROG3-PRESENT.md).

    python tools/leapfrog3/present.py logs/native.log [--json] [--all]

Usa las lineas "leapfrog3: present:" (una por minuto). En un log sin ellas (upstream, o el fork anterior) arma lo mismo con lo que
el motor ya escribia cada ~8 s: "screen: N frames shown ... ms in that", "pace: ... slept N ms in all", "XeLL: ... ms each",
"the card worked N ms for a frame" y "the card's time per frame". Solo biblioteca estandar; acepta logs con colores ANSI.

Cada tramo dice que frena los cuadros (las mismas reglas que fork_present.rs):
  cap      el tope de fps: el motor duerme esperando su turno (>= 15 % del cuadro)
  gpu      la placa: trabaja en nuestras listas >= 80 % del tiempo
  present  el Present espera (>= 50 % del cuadro) con la placa sin tanto trabajo nuestro: frame generation, vsync o el escritorio
  engine   ninguna de las tres: el propio motor
  unknown  no se midio la placa en ese tramo
"""
import argparse
import json
import re
import sys
from pathlib import Path
from statistics import median

ANSI = re.compile(r"\x1b\[[0-9;?]*[A-Za-z]")
STAMP = re.compile(r"\d{4}-\d\d-\d\d[T ](\d\d):(\d\d):(\d\d(?:\.\d+)?)")
SCREEN = re.compile(r"screen: (\d+) frames shown.*?; ([\d.]+) ms in that")
XESS = re.compile(r"XeSS: (\d+) presents, \d+ with what pictures are made of, (\d+) pictures shown by its own count")
PACE = re.compile(r"pace: a frame every ([\d.]+)(ms|µs|us|s)\b.*?slept (\d+) ms in all")
XELL = re.compile(r"(?:XeLL|Reflex|Anti-Lag 2)[^:]*: (\d+) sleeps before a tick, ([\d.]+) ms each")
WORKED = re.compile(r"the card worked ([\d.]+) ms for a frame")
QUEUE = re.compile(r"waited for a queue [\d+]+ times.*?(\d+) ms asleep in all")
CLOCK = re.compile(r"graphics queue worked ([\d.]+) ms of ([\d.]+) in (\d+) lists")
PAIR = re.compile(r"(\w+)=(\S+)")

CAP_HOLDS, CARD_HOLDS, PRESENT_HOLDS = 0.15, 0.80, 0.50  # las mismas que fork_present.rs
KEYS = ["frame_ms", "gpu_ms", "gpu_gap_ms", "limiter_ms", "present_ms", "handing_ms", "card_wait_ms", "latency_sleep_ms", "cap", "shown_per_real"]


def limit(frame, paced, present, card):
    """card: (ms de trabajo, ms del tramo medido) o None."""
    if not frame or frame <= 0:
        return "unknown"
    busy = card[0] / card[1] if card and card[1] > 0 else None
    if paced / frame >= CAP_HOLDS:
        return "cap"
    if busy is None:
        return "unknown"
    if busy >= CARD_HOLDS:
        return "gpu"
    return "present" if present / frame >= PRESENT_HOLDS else "engine"


def seconds(line):
    m = STAMP.search(line)
    return int(m[1]) * 3600 + int(m[2]) * 60 + float(m[3]) if m else None


def number(text):
    try:
        return float(text)
    except ValueError:
        return None


def own_lines(lines):
    """Las lineas "leapfrog3: present:" como tramos."""
    rows = []
    for line in lines:
        if "leapfrog3: present:" not in line:
            continue
        words = dict(PAIR.findall(line.split("leapfrog3: present:", 1)[1]))
        row = {k: number(v) for k, v in words.items() if k not in ("fg", "limit")}
        row["fg"], row["limit"] = words.get("fg", "off"), words.get("limit", "unknown")
        frames = row.get("frames") or 0
        row["shown_per_real"] = (frames + (row.get("generated") or 0)) / frames if frames else None
        row["source"] = "present"
        rows.append(row)
    return rows


def stock_lines(lines):
    """Lo mismo desde las lineas regulares del motor: un tramo entre dos lineas "screen:"."""
    marks, now = [], None
    for line in lines:
        m = SCREEN.search(line)
        if m:
            now = {"at": seconds(line), "frames": int(m[1]), "show": float(m[2])}
            x = XESS.search(line)
            if x:
                now["xess"] = (int(x[1]), int(x[2]))
            marks.append(now)
            continue
        if now is None:
            continue
        if m := PACE.search(line):
            unit = {"s": 1000.0, "ms": 1.0}.get(m[2], 0.001)
            now["every"], now["paced"] = float(m[1]) * unit, int(m[3])
        elif m := XELL.search(line):
            now["latency"] = float(m[2])
        elif m := WORKED.search(line):
            now["card"] = float(m[1])
        elif m := QUEUE.search(line):
            now["queue"] = int(m[1])
        elif m := CLOCK.search(line):
            now["clock"] = (float(m[1]), float(m[2]))
    rows = []
    for a, b in zip(marks, marks[1:]):
        frames = b["frames"] - a["frames"]
        if frames <= 0 or a["at"] is None or b["at"] is None:
            continue
        took = (b["at"] - a["at"]) % 86400 * 1000.0
        each = lambda key: (b[key] - a[key]) / frames if key in a and key in b else None
        frame, paced, handing = took / frames, each("paced"), each("show")
        card = (b["card"], frame) if "card" in b else None
        clock = b.get("clock")
        row = {
            "frames": frames, "frame_ms": frame, "gpu_ms": b.get("card"), "gpu_gap_ms": clock[1] - clock[0] if clock else None,
            "limiter_ms": paced, "present_ms": None, "handing_ms": handing, "card_wait_ms": each("queue"), "latency_sleep_ms": b.get("latency"),
            "cap": float(round(1000.0 / b["every"])) if b.get("every") else None, "source": "stock",
        }
        shown = b.get("xess")
        row["shown_per_real"] = shown[1] / shown[0] if shown and shown[0] else None
        per = row["shown_per_real"] or 1.0
        # (Un tramo con menus y mundo mezclados: "part".)
        row["fg"] = "off" if per < 1.1 else f"{round(per)}x" if abs(per - round(per)) < 0.1 else "part"
        row["limit"] = limit(frame, paced or 0.0, handing or 0.0, card)
        rows.append(row)
    return rows


def med(rows, key):
    values = [r[key] for r in rows if r.get(key) is not None]
    return median(values) if values else None


def summary(rows):
    """Por lo que frena y con o sin frame generation: cuantos tramos y la mediana de cada cosa."""
    groups = {}
    for row in rows:
        groups.setdefault((row["limit"], row["fg"]), []).append(row)
    out = []
    for (limit_, fg), some in sorted(groups.items(), key=lambda g: -sum(r["frames"] or 0 for r in g[1])):
        out.append({"limit": limit_, "fg": fg, "spans": len(some), "frames": int(sum(r["frames"] or 0 for r in some)), **{k: med(some, k) for k in KEYS}})
    return out


def analyse(lines):
    lines = [ANSI.sub("", line) for line in lines]
    rows = own_lines(lines)
    return {"source": "present" if rows else "stock", "rows": rows or stock_lines(lines)}


def cell(value):
    return "-" if value is None else f"{value:.1f}" if isinstance(value, float) else str(value)


def report(result, every):
    rows = result["rows"]
    if not rows:
        return "No hay lineas de las que sacar el desglose (ni \"leapfrog3: present:\" ni las regulares del motor).\n"
    head = ["frena", "fg", "tramos", "cuadros"] + KEYS
    text = [f"Fuente: {'lineas leapfrog3: present' if result['source'] == 'present' else 'lineas regulares del motor (log sin leapfrog3: present)'}", ""]
    text.append("| " + " | ".join(head) + " |")
    text.append("|" + "---|" * len(head))
    for g in summary(rows):
        text.append("| " + " | ".join(cell(g[k]) for k in ["limit", "fg", "spans", "frames"] + KEYS) + " |")
    if every:
        text += ["", "| " + " | ".join(["limit", "fg", "frames"] + KEYS) + " |", "|" + "---|" * (len(KEYS) + 3)]
        text += ["| " + " | ".join(cell(r.get(k)) for k in ["limit", "fg", "frames"] + KEYS) + " |" for r in rows]
    text += ["", "ms por cuadro real (mediana de los tramos). gpu_gap_ms: lo que la cola grafica no trabajo en nuestras listas (frame generation, escritorio, o nada).", ""]
    return "\n".join(text)


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("log", type=Path)
    parser.add_argument("--json", action="store_true")
    parser.add_argument("--all", action="store_true", help="cada tramo, no solo el resumen")
    args = parser.parse_args()
    with open(args.log, encoding="utf-8", errors="replace") as log:
        result = analyse(log)
    if args.json:
        json.dump({"source": result["source"], "summary": summary(result["rows"]), "rows": result["rows"] if args.all else []}, sys.stdout, indent=1)
    else:
        sys.stdout.write(report(result, args.all))


if __name__ == "__main__":
    main()
