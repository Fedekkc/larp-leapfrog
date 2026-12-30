#!/usr/bin/env python3
"""larp-leapfrog 3: lee logs/native.log y resume la sesion (docs/LEAPFROG3-MEDICION.md).

    python tools/leapfrog3/watch.py logs/native.log [--json]

Usa las lineas "leapfrog3: watch:" (una por minuto) y, si estan, las de "leapfrog3: pass ...". En un log sin ellas (upstream, o
versiones anteriores del fork) se arregla con lo que el motor ya escribia: la linea de fps cada 5 s, las de "long frame" y las de
"the card's time per frame". Solo biblioteca estandar; acepta logs con o sin colores ANSI.
"""
import argparse
import datetime
import json
import re
import sys
from collections import defaultdict
from pathlib import Path
from statistics import median

ANSI = re.compile(r"\x1b\[[0-9;?]*[A-Za-z]")
STAMP = re.compile(r"(\d{4}-\d\d-\d\d)[T ](\d\d:\d\d:\d\d)(\.\d+)?")
FPS = re.compile(
    r"(?<![\d.])([\d.]+) fps, [\d.]+ ms a frame, the longest ([\d.]+) ms(?:, (\d+) long)?(?:; (\d+) fps with generated ones)?"
    r"(?:; (\d+) of (\d+) MiB on the card, (\d+) beside it(?: \((\d+) MiB of the card's moved out by Windows\))?)?"
)
DRAWS = re.compile(r"ms/frame, (\d+) draws/frame")
LONG = re.compile(r"long frame \d+: ([\d.]+) ms, usual ([\d.]+); the longest of each kind:(.*?) unexplained ([\d.]+) ms")
KIND = re.compile(r" ([a-zA-Z' ]+?) ([\d.]+) ms \(\d+\),")
CLOCK = re.compile(r"the card's time per frame over (\d+) frames")
PROGRAM = re.compile(r"cs=([0-9a-f]{16})")
NAMED = re.compile(r'\(0x([0-9a-f_]{19}), "([^"]+)"\)')

DEMOTED_MIB, DEMOTED_S = 192, 15  # las mismas que fork_watch.rs
WORLD_DRAWS = 1000
BLOCK_MIN = 5


def pairs(text):
    return dict(word.split("=", 1) for word in text.split() if "=" in word)


def number(value):
    try:
        return float(value)
    except (TypeError, ValueError):
        return None


def med(values):
    values = [v for v in values if v is not None]
    return median(values) if values else None


def seconds(line):
    m = STAMP.search(line)
    if not m:
        return None
    moment = datetime.datetime.fromisoformat(f"{m[1]}T{m[2]}").replace(tzinfo=datetime.timezone.utc)
    return moment.timestamp() + float(m[3] or 0)


def read(lines):
    """Lo que hay en el log, crudo."""
    log = {"watch": [], "times": [], "groups": [], "tops": [], "fps": [], "long": [], "clock": []}
    first, world, last = None, False, 0.0
    for raw in lines:
        line = ANSI.sub("", raw).rstrip("\r\n")
        now = seconds(line)
        if now is not None:
            first = now if first is None else first
            last = now - first
        if "leapfrog3: " in line:
            text = line.split("leapfrog3: ", 1)[1]
            for key, prefix in (("watch", "watch: "), ("times", "pass times: "), ("groups", "pass groups: "), ("tops", "pass top: ")):
                if text.startswith(prefix):
                    log[key].append(pairs(text[len(prefix):]))
            continue
        if m := DRAWS.search(line):
            world = world or int(m[1]) >= WORLD_DRAWS
        elif m := FPS.search(line):
            fps, longest, long, gen, used, room, _, out = m.groups()
            log["fps"].append(
                {
                    "at": last,
                    "world": world,
                    "fps": float(fps),
                    "longest": float(longest),
                    "long": int(long or 0),
                    "gen": number(gen),
                    "free": None if used is None else int(room) - int(used),
                    "out": None if used is None else int(out or 0),
                }
            )
        elif m := LONG.search(line):
            kinds = [(float(ms), name.strip()) for name, ms in KIND.findall(m[3])] + [(float(m[4]), "unexplained")]
            log["long"].append({"at": last, "ms": float(m[1]), "cause": max(kinds)[1]})
        elif m := CLOCK.search(line):
            log["clock"].append((last, line[m.end():]))
    return log


def last_session(rows):
    """Los minutos empiezan de nuevo si el log tiene mas de una sesion: la ultima."""
    begin = 0
    for i in range(1, len(rows)):
        if (number(rows[i].get("min")) or 0) < (number(rows[i - 1].get("min")) or 0):
            begin = i
    return rows[begin:]


def cause_of(rows):
    """La causa que mas pesa en los tirones de varios minutos."""
    all_ = defaultdict(float)
    for row in rows:
        name, _, share = str(row.get("cause", "none")).partition(":")
        if name != "none":
            all_[name] += (number(share.rstrip("%")) or 0) * max(row.get("long") or 0, 1)
    return max(all_, key=all_.get) if all_ else "-"


def minutes_of_watch(rows):
    minutes = []
    for row in rows:
        minute = {k: number(v) for k, v in row.items()}
        minute["cause"] = row.get("cause", "none")
        minute["t"] = (minute.get("world_s") or 60 * (minute.get("min") or 1)) / 60
        minutes.append(minute)
    return minutes


def minutes_of_fps(log):
    """Los minutos de un log sin lineas de watch, con las de cada 5 s: los fps son el promedio de 5 s, no de cada cuadro."""
    rows = [r for r in log["fps"] if r["world"]] or log["fps"]
    if not rows:
        return [], None, None
    first = rows[0]["at"]
    by = defaultdict(list)
    for r in rows:
        by[int((r["at"] - first) // 60)].append(r)
    longs = defaultdict(list)
    for r in log["long"]:
        if r["at"] >= first:
            longs[int((r["at"] - first) // 60)].append(r)
    minutes = []
    for n, of in sorted(by.items()):
        fps = sorted(r["fps"] for r in of)
        free = sorted(r["free"] for r in of if r["free"] is not None)
        causes = defaultdict(float)
        for r in longs[n]:
            causes[r["cause"].replace(" ", "_")] += r["ms"]
        top = max(causes, key=causes.get) if causes else None
        minutes.append(
            {
                "t": n + 1,
                "fps_p50": median(fps),
                "fps_p5": fps[0],
                "fps_gen": med([r["gen"] for r in of]),
                "free_p50": med(free),
                "free_p5": free[0] if free else None,
                "out_p50": med([r["out"] for r in of]),
                "out_max": max((r["out"] for r in of if r["out"] is not None), default=None),
                "long": sum(r["long"] for r in of),
                "h100": sum(r["ms"] > 100 for r in longs[n]),
                "cause": f"{top}:100%" if top else "none",
            }
        )
    since = demoted = None
    for r in rows:
        if (r["out"] or 0) < DEMOTED_MIB:
            since = None
            continue
        since = r["at"] if since is None else since
        if r["at"] - since >= DEMOTED_S:
            demoted = since - first
            break
    return minutes, demoted, None if demoted is None else first + demoted


def summary(minutes, demoted_s):
    n = len(minutes)
    each = lambda key: sum(m.get(key) or 0 for m in minutes) / n if n else None
    of = lambda key, keep: med([m.get(key) for m in minutes if keep(m["t"])])
    return {
        "minutos": n,
        "minutos_hasta_primera_democion": None if demoted_s is None else round(demoted_s / 60, 1),
        "fps_p50_primeros_45": of("fps_p50", lambda t: t <= 45),
        "fps_p50_despues_de_60": of("fps_p50", lambda t: t > 60),
        "fps_p5_primeros_45": of("fps_p5", lambda t: t <= 45),
        "fps_p5_despues_de_60": of("fps_p5", lambda t: t > 60),
        "tirones_por_min": each("long"),
        "mas_de_100_ms_por_min": each("h100"),
        "margen_p50_mib": of("free_p50", lambda t: True),
        "margen_p5_mib": of("free_p5", lambda t: True),
        "causa_dominante": cause_of(minutes),
        "alivio": relief_of(minutes),
    }


def relief_of(minutes):
    """Lo que hace upstream desde 3.1.11 con la placa llena: lo caliente que quedo al lado (mediana y maximo) y, acumulados hasta el ultimo minuto,
    lo que volvio a la placa en lugar de algo mas frio y cuantas veces una estructura de rayos nueva espero lugar. None si el log no lo tiene."""
    hot = [m["files_hot_beside_mib"] for m in minutes if m.get("files_hot_beside_mib") is not None]
    if not hot:
        return None
    return {"hot_p50": median(hot), "hot_max": max(hot), "swapped": minutes[-1].get("files_swapped_mib"), "rays_waited": minutes[-1].get("rays_waited")}


def blocks(minutes):
    by = defaultdict(list)
    for m in minutes:
        by[int(max(m["t"] - 1, 0) // BLOCK_MIN)].append(m)
    table = []
    for n, of in sorted(by.items()):
        row = {"desde": n * BLOCK_MIN, "hasta": (n + 1) * BLOCK_MIN}
        for key in ("fps_p50", "fps_p5", "fps_gen", "gpu_pct", "free_p50", "free_p5", "out_p50", "tex_mib", "asleep_mib", "files_mib", "files_beside_mib", "rays_mib", "buf_mib", "stream_tex_mib"):
            row[key] = med([m.get(key) for m in of])
        row["out_max"] = max((m["out_max"] for m in of if m.get("out_max") is not None), default=None)
        row["long"] = sum(m.get("long") or 0 for m in of) / len(of)
        row["h100"] = sum(m.get("h100") or 0 for m in of) / len(of)
        row["cause"] = cause_of(of)
        table.append(row)
    return table


def mean_groups(rows):
    """ms por cuadro de cada grupo, promedio de los minutos (el que no esta en un minuto tuvo 0)."""
    sums = defaultdict(float)
    for row in rows:
        for key, value in row.items():
            if "/" in value:
                sums[key] += number(value.split("/")[0].removesuffix("ms")) or 0
    return {k: v / len(rows) for k, v in sums.items()} if rows else {}


def mean_passes(rows):
    """ms por cuadro de cada pase. Solo se sabe de los minutos en que estuvo entre los 12: el promedio es sobre esos."""
    sums = defaultdict(list)
    for row in rows:
        for key, value in row.items():
            if key.isdigit() and value.count("/") >= 5:
                queue, group, ms, _, _, name = value.split("/", 5)
                sums[f"{queue}/{group}/{name}"].append(number(ms.removesuffix("ms")) or 0)
    return {k: (sum(v) / len(v), len(v)) for k, v in sums.items()}


def names():
    """Los nombres de programas, si esto corre desde el repositorio."""
    table = Path(__file__).resolve().parents[2] / "native/crates/clancy-native-pc/src/render/fork_pass_names.rs"
    try:
        return {h.replace("_", ""): name for h, name in NAMED.findall(table.read_text(encoding="utf-8"))}
    except OSError:
        return {}


def clock_kinds(texts):
    """Lo que upstream escribe solo, 8 cuadros de cada 3600 (en versiones que lo tienen): ms por cuadro de cada clase de trabajo."""
    known, sums = names(), defaultdict(float)
    for text in texts:
        queue = "gfx"
        for part in text.split(" | "):
            if m := re.match(r"([\d.]+) ms \([\d.]+x\) ([^;]*)", part):
                name = PROGRAM.sub(lambda p: f"{known[p[1]]}:{p[1]}" if p[1] in known else p[0], m[2].strip())
                # (Los numeros de texturas cambian de una vez a otra.)
                sums[f"{queue}/{re.sub(r'tex[0-9]+:', '', name)}"] += float(m[1])
            if " the compute queue worked" in part:
                queue = "compute"
    return {k: v / len(texts) for k, v in sums.items()} if texts else {}


def cell(value, digits=0):
    if value is None:
        return "-"
    return value if isinstance(value, str) else f"{value:.{digits}f}"


def grid(head, rows):
    wide = [max(len(r[i]) for r in [head, *rows]) for i in range(len(head))]
    return "\n".join("  ".join(c.rjust(w) for c, w in zip(row, wide)).rstrip() for row in [head, *rows])


def analyse(lines):
    log = read(lines)
    rows = last_session(log["watch"])
    if rows:
        minutes = minutes_of_watch(rows)
        demoted, source = number(rows[-1].get("demoted_at_s")), "watch"
        turned = None
    else:
        minutes, demoted, turned = minutes_of_fps(log)
        source = "lineas de 5 s"
    groups, tops, times = (last_session(log[k]) for k in ("groups", "tops", "times"))
    turn = None if demoted is None else demoted / 60
    split = lambda rows_, after: [r for r in rows_ if turn is not None and ((number(r.get("min")) or 0) > turn) == after]
    return {
        "fuente": source,
        "resumen": summary(minutes, demoted),
        "bloques": blocks(minutes),
        "pases": {
            "minutos": len(times),
            "frame_ms": med([number(t.get("frame_ms")) for t in times]),
            "gfx_ms": med([number(t.get("gfx_ms")) for t in times]),
            "gfx_gap_ms": med([number(t.get("gfx_gap_ms")) for t in times]),
            "compute_ms": med([number(t.get("compute_ms")) for t in times]),
            "window_ms": med([number(t.get("window_ms")) for t in times]),
            "grupos": mean_groups(groups),
            "grupos_antes": mean_groups(split(groups, False)),
            "grupos_despues": mean_groups(split(groups, True)),
            "top": mean_passes(tops),
        },
        "reloj_upstream": {
            "veces": len(log["clock"]),
            "clases": clock_kinds([text for _, text in log["clock"]]),
            "antes": clock_kinds([text for at, text in log["clock"] if turned is not None and at < turned]),
            "despues": clock_kinds([text for at, text in log["clock"] if turned is not None and at >= turned]),
        },
    }


def report(result):
    out, s = [f"Fuente: {result['fuente']}"], result["resumen"]
    if not s["minutos"]:
        return "No hay lineas de fps ni de watch en el mundo: nada que medir."
    keys = ["fps_p50", "fps_p5", "fps_gen", "gpu_pct", "free_p50", "free_p5", "out_p50", "out_max", "tex_mib", "asleep_mib", "files_mib", "files_beside_mib", "rays_mib", "buf_mib", "stream_tex_mib"]
    head = ["min", "fps", "p5", "c/gen", "gpu%", "margen", "m.p5", "afuera", "af.max", "render", "dormido", "archivos", "al lado", "rayos", "buffers", "stream", "tirones/m", ">100/m", "causa"]
    rows = [
        [f"{b['desde']}-{b['hasta']}", *(cell(b[k], 1 if k in ("fps_p50", "fps_p5") else 0) for k in keys), cell(b["long"], 1), cell(b["h100"], 1), b["cause"]]
        for b in result["bloques"]
    ]
    out += ["", grid(head, rows), "", "(MiB; tirones: cuadros bastante mas largos que los de alrededor)", ""]
    first = s["minutos_hasta_primera_democion"]
    out.append(f"Minutos hasta la primera democion sostenida (>= {DEMOTED_MIB} MiB por >= {DEMOTED_S} s): {'no hubo' if first is None else first} (de {s['minutos']} minutos)")
    out.append(f"fps mediana: primeros 45 min {cell(s['fps_p50_primeros_45'], 1)}, despues de 60 min {cell(s['fps_p50_despues_de_60'], 1)}")
    out.append(f"fps p5:      primeros 45 min {cell(s['fps_p5_primeros_45'], 1)}, despues de 60 min {cell(s['fps_p5_despues_de_60'], 1)}")
    out.append(f"Tirones por minuto: {cell(s['tirones_por_min'], 1)}; de mas de 100 ms: {cell(s['mas_de_100_ms_por_min'], 1)}; causa dominante: {s['causa_dominante']}")
    out.append(f"Margen libre: p50 {cell(s['margen_p50_mib'])} MiB, p5 {cell(s['margen_p5_mib'])} MiB")
    relief = s["alivio"]
    if relief:
        out.append(f"Texturas de archivos calientes al lado de la placa: p50 {cell(relief['hot_p50'])} MiB, max {cell(relief['hot_max'])}; volvieron por otras mas frias "
                   f"{cell(relief['swapped'])} MiB; estructuras de rayos nuevas que esperaron lugar: {cell(relief['rays_waited'])} veces (3.1.11)")
    p = result["pases"]
    if p["minutos"]:
        out += ["", f"Pases de GPU ({p['minutos']} minutos): cuadro {cell(p['frame_ms'], 1)} ms; cola grafica {cell(p['gfx_ms'], 1)} ms de trabajo y {cell(p['gfx_gap_ms'], 1)} sin listas nuestras; "
                f"compute {cell(p['compute_ms'], 1)}; ventana {cell(p['window_ms'], 1)}", ""]
        before, after = p["grupos_antes"], p["grupos_despues"]
        groups = sorted(p["grupos"].items(), key=lambda g: -g[1])
        out.append(grid(["grupo", "ms", "antes", "despues"], [[k, cell(v, 2), cell(before.get(k, 0.0) if before else None, 2), cell(after.get(k, 0.0) if after else None, 2)] for k, v in groups]))
        out += ["(antes / despues de la primera democion sostenida)", ""]
        top = sorted(p["top"].items(), key=lambda g: -g[1][0])[:20]
        out.append(grid(["ms", "minutos", "pase"], [[cell(ms, 2), str(n), name] for name, (ms, n) in top]))
    elif result["reloj_upstream"]["veces"]:
        clock = result["reloj_upstream"]
        out += ["", f"Reloj propio del motor ({clock['veces']} muestras de 8 cuadros):", ""]
        top = sorted(clock["clases"].items(), key=lambda g: -g[1])[:20]
        before, after = clock["antes"], clock["despues"]
        out.append(grid(["ms", "antes", "despues", "clase de trabajo"], [[cell(ms, 2), cell(before.get(k, 0.0) if before else None, 2), cell(after.get(k, 0.0) if after else None, 2), k] for k, ms in top]))
        out.append("(antes / despues de la primera democion sostenida; lo que no estuvo entre los nombrados de una muestra cuenta 0)")
    return "\n".join(out)


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("log", help="logs/native.log")
    parser.add_argument("--json", action="store_true", help="todo en JSON, para comparar sesiones")
    args = parser.parse_args()
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(encoding="utf-8")
    with open(args.log, encoding="utf-8", errors="replace") as file:
        result = analyse(file)
    print(json.dumps(result, indent=2, ensure_ascii=False) if args.json else report(result))


if __name__ == "__main__":
    main()
