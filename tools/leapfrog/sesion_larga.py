#!/usr/bin/env python3
"""Sesión larga: métricas de play.log contra el tiempo, normalizadas por escena (docs/LEAD_SESION.md).

Uso:  python sesion_larga.py <play.log> [minutos_por_tramo=10] [--minutos]

Imprime, por tramo de N minutos desde el arranque:
  1. Mundo normalizado: regresión ms/frame = a + b*draws sobre las líneas de 5 s del mundo
     (draws >= 1500, fps < 45) y el valor en 4000 draws ("ms@4000"): compara escenas de distinto peso.
     Si ms@4000 crece con el tiempo de juego, la degradación es real y no la escena.
  2. Memoria: card own/shared (DXGI), privada del proceso, copias del título (cuenta/MB), CPU prep.
  3. Rechazos del streaming del título por segundo (pager).
  4. Si el log tiene "fork session probe" (CLANCY_FORK_SESSION_PROBE=1): reloj/temperatura/potencia de la
     placa, dispatches/barreras/RT por frame, estructuras RT vivas, commit y handles del proceso.
  5. Si la sonda trae la parte H1 (2.4.0, docs/H1.md): copias del título por lugar (placa/PC), MB pedidos por
     frame desde copias en la PC, rechazos de may_place y lo que dice VidMM (uso local, degradado, paginación).
  6. (2.5.0) VidMM por segmento (suma de los segmentos de memoria de la placa y de los "aperture", la memoria de
     la PC que ve la GPU): lo nuestro comprometido, asignaciones nuestras desalojadas en el período del kernel y MB
     nuestros desalojados para preparar (por línea), por tramo.
  7. (2.5.0, con --minutos o siempre que haya escalones) Minuto a minuto: own (VRAM propia de la línea de memoria),
     ms por 1000 draws de la sonda, degradado, desalojos y paginación; marca ESCALÓN donde ms/1kdraws sube 25 % o
     más sobre la mediana de los 5 minutos anteriores, o own sube 250 MB o más en un minuto.
  8. (2.8.0, docs/ETAPA1.md) La parte "mem28:" de la sonda, medianas del tramo: geometría (piezas vivas, chunks
     retenidos, lo que retienen de más, lo hecho dos veces, la calculadora de chunks de 64K/256K/1M/4M), RT por tipo,
     heaps de la capa por tipo, copias (pool contra lo vivo), lo retenido por listas y el presupuesto elástico.
  9. (2.8.0) VidMM por clase de prioridad: lo degradado nuestro por clase (mínima/baja/normal/alta/máxima) y lo
     desalojado por clase en cada segmento (todos los procesos), y las líneas de una sola vez "fork mem28:" (uso de
     la placa antes/después del contexto de FSR, de la swap chain de XeSS FG y del primer RT; heaps propios de XeSS).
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
H1_C = re.compile(
    r"title buffers on the card (\d+) \((\d+) MB\), in the PC (\d+) \((\d+) MB\) of them 1 MB or more (\d+) \((\d+) MB\); "
    r"windows on the card (\d+) \((\d+) MB\), in the PC (\d+) \((\d+) MB\)"
)
H1_A = re.compile(r"from the PC ([\d.]+) MB \(buffers 1 MB\+ ([\d.]+), small ([\d.]+), windows ([\d.]+)\), from the card ([\d.]+) MB")
H1_R = re.compile(r"may_place refused this minute: buffers (\d+) \((\d+) MB\), windows (\d+) \((\d+) MB\), mapped uploads (\d+)")
H1_M = re.compile(r"left in the PC's memory for room in all (\d+)")
H1_V = re.compile(r"vidmm: process local (\d+) MB of a budget of (\d+) \(asked (\d+)\), demoted (\d+) MB; non-local (\d+|\?)")
H1_P = re.compile(r"adapter paging since the last line \(all processes\): filled (\d+) MB, to the card (\d+) MB, to the PC (\d+) MB")
# 2.5.0: una parte por segmento de VidMM en la línea de la sonda (forkh1.rs `vidmm`).
H1_S = re.compile(
    r"segment (\d+) \((memory|aperture)\): ours (\d+) MB, (\d+) of ours evicted lately, ours evicted for preparation \+(\d+) MB; "
    r"all resident (\d+) MB, evicted \+(\d+) MB"
)
# 2.8.0: la parte "mem28:" de la sonda (forkmem.rs) y VidMM por clase de prioridad (forkh1.rs).
MEM28 = [
    ("geo", re.compile(
        r"mem28: geometry: pieces live (\d+) MB, chunks held (\d+) MB \(past the pieces (\d+) MB\), made over live pieces (\d+) MB "
        r"since the start, on chunks of 64K (\d+) 256K (\d+) 1M (\d+) 4M (\d+) MB"),
     ("geo_live", "geo_held", "geo_past", "geo_over", "geo_64k", "geo_256k", "geo_1m", "geo_4m")),
    ("rt", re.compile(
        r"rt: top levels (\d+) MB, prebuilt compactable (\d+) MB other (\d+) MB, title updatable (\d+) MB static (\d+) MB, "
        r"slabs (\d+) MB \(leased (\d+)\), blocks (\d+) MB, positions pool (\d+) MB \(taken (\d+), with memory (\d+)\), "
        r"structure chunks with memory (\d+) MB, kept decoded indices (\d+) MB \((\d+) buffers\), scratch most (\d+) MB"),
     ("rt_top", "rt_pre_c", "rt_pre_o", "rt_upd", "rt_static", "rt_slabs", "rt_leased", "rt_blocks", "rt_pos", "rt_pos_taken",
      "rt_pos_mem", "rt_struct_mem", "rt_kept", "rt_kept_n", "rt_scratch")),
    ("heaps", re.compile(
        r"heaps: card (\d+) heaps (\d+) free (\d+) empty largest free (\d+); tiles (\d+) heaps (\d+) free (\d+) empty largest "
        r"free (\d+); long (\d+) heaps (\d+) free (\d+) empty largest free (\d+)"),
     ("hp_card_n", "hp_card_free", "hp_card_empty", "hp_card_big", "hp_tiles_n", "hp_tiles_free", "hp_tiles_empty", "hp_tiles_big",
      "hp_long_n", "hp_long_free", "hp_long_empty", "hp_long_big")),
    ("copies", re.compile(
        r"copies: pool card (\d+) MB pc (\d+) MB, owned heaps kept (\d+) MB alive (\d+) MB \(past the copies (\d+) MB\); "
        r"held for lists (\d+) objects (\d+) MB \(most (\d+) MB\); elastic (\d+) MB, rises held by the asked bytes (\d+)"),
     ("cp_card", "cp_pc", "cp_kept", "cp_alive", "cp_past", "hl_n", "hl_mb", "hl_most", "el_mb", "el_held")),
]
MEM28_COLS = tuple(c for _, _, cols in MEM28 for c in cols)
VM_CLASS = re.compile(r"demoted by priority class \(minimum/low/normal/high/maximum\) (\d+)/(\d+)/(\d+)/(\d+)/(\d+) MB")
VM_CLASS_COLS = ("dem_min", "dem_low", "dem_normal", "dem_high", "dem_max")
SEG_CLASS = re.compile(r"segment (\d+) evicted by priority class \+(\d+)/(\d+)/(\d+)/(\d+)/(\d+) MB")
SEG_CLASS_COLS = ("ev_min", "ev_low", "ev_normal", "ev_high", "ev_max")
ONCE = re.compile(r"fork mem28: (.*)$")
SEG_COLS = ("mem_ours", "mem_evl", "mem_prep", "mem_all_ev", "ap_ours", "ap_evl", "ap_prep", "ap_all_ev")
PROBE_MIN = re.compile(r"fork session probe \(CLANCY_FORK_SESSION_PROBE\): minute (\d+)")
H1_COLS = (
    "buf_card", "buf_card_mb", "buf_pc", "buf_pc_mb", "buf_pc_big", "buf_pc_big_mb", "win_card", "win_card_mb", "win_pc", "win_pc_mb",
    "pc_mb_frame", "pc_big_frame", "pc_small_frame", "pc_win_frame", "card_mb_frame",
    "ref_buf", "ref_buf_mb", "ref_win", "ref_win_mb", "ref_up",
    "win_left_pc", "vm_local", "vm_budget", "vm_asked", "vm_demoted", "vm_nonlocal", "pg_fill", "pg_to_card", "pg_to_pc",
)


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
    minutes = []  # (minuto desde el arranque, fila de la sonda, own de la última línea de memoria)
    own_now = None
    cur = None
    once = []  # 2.8.0: líneas de una sola vez "fork mem28:" (XeSS FG, FSR, primer RT)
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
            if "fork mem28:" in line and "fork session probe" not in line:
                mm = ONCE.search(line)
                if mm:
                    once.append((int((t - t0).total_seconds() // 60), mm[1].strip()))
                continue
            m = MEM.search(line)
            if m:
                last[k].update(own=int(m[1]), budget=int(m[2]), shared=int(m[3]))
                own_now = int(m[1])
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
                    (H1_C, H1_COLS[0:10]),
                    (H1_A, H1_COLS[10:15]),
                    (H1_R, H1_COLS[15:20]),
                    (H1_M, H1_COLS[20:21]),
                    (H1_V, H1_COLS[21:26]),
                    (H1_P, H1_COLS[26:29]),
                ):
                    mm = rx.search(line)
                    if mm:
                        row.update(zip(names, mm.groups()))
                segs = H1_S.findall(line)
                if segs:
                    acc = dict.fromkeys(SEG_COLS, 0)
                    for _sid, kind, ours, evl, prep, _res, all_ev in segs:
                        pre = "mem" if kind == "memory" else "ap"
                        acc[pre + "_ours"] += int(ours)
                        acc[pre + "_evl"] += int(evl)
                        acc[pre + "_prep"] += int(prep)
                        acc[pre + "_all_ev"] += int(all_ev)
                    row.update({c: str(v) for c, v in acc.items()})
                for _name, rx, names in MEM28:
                    mm = rx.search(line)
                    if mm:
                        row.update(zip(names, mm.groups()))
                mm = VM_CLASS.search(line)
                if mm:
                    row.update(zip(VM_CLASS_COLS, mm.groups()))
                evs = SEG_CLASS.findall(line)
                if evs:
                    acc = [0] * 5
                    for ev in evs:
                        for i in range(5):
                            acc[i] += int(ev[i + 1])
                    row.update({c: str(v) for c, v in zip(SEG_CLASS_COLS, acc)})
                probe[k].append(row)
                pm = PROBE_MIN.search(line)
                minute = int(pm[1]) if pm else int((t - t0).total_seconds() // 60)
                minutes.append((minute, row, own_now))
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
    if any("buf_card" in r for rows in probe.values() for r in rows):
        print("\n## 5. H1: copias por lugar, pedidos desde la PC, may_place, VidMM (medianas del tramo)")
        print("min " + " ".join(H1_COLS))
        for k in sorted(probe):
            out = []
            for c in H1_COLS:
                vals = sorted(float(r[c]) for r in probe[k] if re.fullmatch(r"[\d.]+", r.get(c, "")))
                out.append(f"{vals[len(vals) // 2]:.1f}" if vals else "?")
            print(f"{k:3d} " + " ".join(out))
    if any("mem_ours" in r for rows in probe.values() for r in rows):
        print("\n## 6. VidMM por segmento (sumas por tipo; medianas del tramo, desalojos y prep: suma del tramo)")
        print("min " + " ".join(SEG_COLS))
        for k in sorted(probe):
            out = []
            for c in SEG_COLS:
                vals = sorted(float(r[c]) for r in probe[k] if c in r)
                if not vals:
                    out.append("?")
                elif c.endswith(("_evl", "_prep", "_all_ev")):
                    out.append(f"{sum(vals):.0f}")
                else:
                    out.append(f"{vals[len(vals) // 2]:.0f}")
            print(f"{k:3d} " + " ".join(out))
    steps = escalones(minutes)
    if minutes and ("--minutos" in sys.argv or steps):
        print("\n## 7. Minuto a minuto (sonda) y escalones")
        print("min   own  ms/1kdraws  draws  vm_demoted  mem_evl  mem_prep  ap_ours  pg_to_card  pg_to_pc")
        marks = {m for m, _ in steps}
        for minute, r, own in minutes:
            if "--minutos" not in sys.argv and not any(abs(minute - m) <= 3 for m in marks):
                continue
            g = lambda c: r.get(c, "?")
            flag = "  <- ESCALÓN: " + "; ".join(w for m, w in steps if m == minute) if minute in marks else ""
            print(
                f"{minute:3d} {own if own is not None else '?':>5} {g('ms_per_kdraw'):>10} {g('draws'):>6} {g('vm_demoted'):>10} "
                f"{g('mem_evl'):>8} {g('mem_prep'):>9} {g('ap_ours'):>8} {g('pg_to_card'):>10} {g('pg_to_pc'):>9}{flag}"
            )
    if any("geo_live" in r for rows in probe.values() for r in rows):
        print("\n## 8. mem28 (2.8.0): dónde está la memoria (medianas del tramo, MB salvo cuentas)")
        for name, _rx, cols in MEM28:
            print(f"-- {name}")
            print("min " + " ".join(cols))
            for k in sorted(probe):
                out = []
                for c in cols:
                    vals = sorted(float(r[c]) for r in probe[k] if re.fullmatch(r"[\d.]+", r.get(c, "")))
                    out.append(f"{vals[len(vals) // 2]:.0f}" if vals else "?")
                print(f"{k:3d} " + " ".join(out))
    if any("dem_low" in r or "ev_low" in r for rows in probe.values() for r in rows):
        print("\n## 9. VidMM por clase de prioridad (2.8.0): degradado nuestro (mediana) y desalojado por clase (suma del tramo)")
        print("min " + " ".join(VM_CLASS_COLS + SEG_CLASS_COLS))
        for k in sorted(probe):
            out = []
            for c in VM_CLASS_COLS + SEG_CLASS_COLS:
                vals = sorted(float(r[c]) for r in probe[k] if re.fullmatch(r"[\d.]+", r.get(c, "")))
                if not vals:
                    out.append("?")
                elif c.startswith("ev_"):
                    out.append(f"{sum(vals):.0f}")
                else:
                    out.append(f"{vals[len(vals) // 2]:.0f}")
            print(f"{k:3d} " + " ".join(out))
    if once:
        print("\n## 9b. Una sola vez (fork mem28): minuto y qué")
        for minute, what in once:
            print(f"{minute:4d}  {what}")
    print(
        "\nQué mirar: ms@4000 sube con el tiempo de JUEGO (no de menú) = degradación real. Si con la sonda el reloj de la\n"
        "placa baja respecto de max_mhz o la temperatura se acerca a la de aviso mientras ms@4000 sube: térmico/potencia.\n"
        "Si el reloj se mantiene y suben dispatches/barreras/rt_*: más trabajo por frame. Si nada de eso cambia y own\n"
        "sigue sobre budget: residencia de WDDM (memoria en la RAM compartida que la placa lee por PCIe).\n"
        "H1 (sección 5): se sostiene si buf_pc_big_mb/win_pc_mb y pc_mb_frame crecen con el tiempo de juego junto con\n"
        "ms@4000; si quedan planos y crecen vm_demoted o pg_to_card, lo que se va a la PC lo decide VidMM, no may_place.\n"
        "VidMM por segmento (6-7): en un escalón, si en ese minuto saltan mem_evl/mem_prep (desalojos nuestros de la VRAM),\n"
        "ap_ours (lo nuestro en la memoria de la PC que ve la GPU) o pg_to_card/pg_to_pc, el escalón es residencia de WDDM.\n"
        "mem28 (8): geo_past = chunks retenidos de más sobre las piezas; geo_64k..4m = cuánto ocuparían las piezas con\n"
        "chunks de ese tamaño (geo_4m ~ geo_held: el chunk de 4 MB no desperdicia; geo_held >> geo_256k: chunks chicos\n"
        "ahorrarían). rt_slabs - rt_leased y cp_kept - cp_alive = retenido sin usar; hl_mb = retenido por listas vivas;\n"
        "el_held > 0 = el elástico quiso crecer y lo frenó lo pedido (uso + degradado) cerca del budget.\n"
        "VidMM por clase (9): si dem_low crece y los heaps de tiles ya están en HIGH, lo degradado es streaming/copias en\n"
        "LOW; si crece dem_high, VidMM está bajando cosas calientes (render targets, heaps de la capa)."
    )


def escalones(minutes):
    """Minutos donde ms/1kdraws sube >= 25 % sobre la mediana de los 5 anteriores, u own sube >= 250 MB en un minuto."""
    out = []
    prev_own = None
    hist = []
    for minute, r, own in minutes:
        why = []
        try:
            v = float(r.get("ms_per_kdraw", "nan"))
        except ValueError:
            v = float("nan")
        if v == v and len(hist) >= 5:
            base = sorted(hist[-5:])[2]
            if base > 0 and v >= base * 1.25:
                why.append(f"ms/1kdraws {base:.1f} -> {v:.1f}")
        if own is not None and prev_own is not None and own - prev_own >= 250:
            why.append(f"own +{own - prev_own} MB")
        if why:
            out.append((minute, ", ".join(why)))
        if v == v:
            hist.append(v)
        if own is not None:
            prev_own = own
    return out


if __name__ == "__main__":
    main()
