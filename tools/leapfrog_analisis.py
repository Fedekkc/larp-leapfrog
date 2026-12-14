#!/usr/bin/env python3
"""[larp-leapfrog, frente MEDICION] Analisis comparable de corridas desde logs/play.log.

Uso:
  py -3 tools\\leapfrog_analisis.py LOG[=ETIQUETA] [LOG[=ETIQUETA] ...] [opciones]

  --html SALIDA.html     informe HTML autocontenido (SVG propio, sin internet)
  --json SALIDA.json     el mismo analisis en JSON (para otras herramientas / la cabina)
  --draws N              umbral "en el mundo" (draws/frame, por defecto 1000 = WORLD_DRAWS)
  --desde HH:MM:SS / --hasta HH:MM:SS   recorte por reloj del log (todas las corridas)
  --bench                usa solo la ventana de benchmark: 10 min desde la 1ra linea del mundo
                         (o lo que diga logs/play.bench.json, ver docs/LEAD_MEDICION.md)
  --ventana MIN          largo de la ventana --bench en minutos (10)

Que hace (todo sale de lineas que Clancy / larp-leapfrog ya escriben; nada nuevo en el juego):
  - Una MUESTRA por linea de fps de clancy_gpu::host (~cada 5 s): fps reales (Presents del juego,
    no las imagenes generadas), ms/frame, ms esperando a la GPU, draws/frame, % de tarjeta ocupada;
    se le pegan la linea "times between presents" previa (p99), la de "card memory" (VRAM propia,
    budget, compartida = desborde a RAM) y la ultima de XeSS/FSR FG.
  - Series lentas: memoria privada del proceso (clancy_gpu::shadow, cada 60 s), rechazos del pager
    (acumulados o "in the last 60 s"), pausas del pager, cortes de escena (sessionwatch).
  - NORMALIZACION POR ESCENA. La carga de una escena se mide por draws/frame (los dispatches no
    estan en el log: MEDIDO, no hay linea que los cuente). Se agrupan las muestras del mundo en
    bins de draws/frame y se calcula, por corrida y por bin, la mediana de ms/frame. Con eso:
      * "fps normalizado" de una corrida = 1000 / (suma_b w_b * mediana_ms_b), con w_b el peso
        del bin en la MEZCLA DE REFERENCIA (todas las corridas juntas, solo bins que todas tienen
        con >= 6 muestras). Dos corridas con escenas distintas se comparan sobre la misma mezcla.
      * "indice de escena" de cada muestra = ms esperado para sus draws (mediana del bin de la
        propia corrida) / ms observado. 1.0 = rinde como el promedio de esa corrida para esa
        carga; < 1 = peor. La TENDENCIA de ese indice contra el tiempo es la degradacion
        corregida por escena (% por hora, por minimos cuadrados) y "primeros 15 vs ultimos 15 min".
  - Todo lo que es un numero del log es MEDIDO; el fps normalizado y la tendencia son INFERIDOS
    (dependen de que draws/frame represente bien la carga; con pocas muestras por bin, ruido).
"""
import html
import json
import math
import re
import statistics as st
import sys
from pathlib import Path

ANSI = re.compile(r"\x1b\[[0-9;]*m")
TS = re.compile(r"^(\d{4})-(\d\d)-(\d\d)T(\d\d):(\d\d):(\d\d(?:\.\d+)?)Z")
FPS = re.compile(r"clancy_gpu::host: ([\d.]+) fps, ([\d.]+) ms/frame \(([\d.]+) ms preparing.*?; ([\d.]+) ms on the GPU;"
                 r".*?\), (\d+) draws/frame")
BUSY = re.compile(r"the card about (\d+)% busy")
TIMES = re.compile(r"times between presents over (\d+) frames: shortest ([\d.]+) ms, median ([\d.]+), "
                   r"95th percentile ([\d.]+), 99th ([\d.]+), longest ([\d.]+)")
VRAM = re.compile(r"card memory, the system's count: the card's own in use (\d+) MB of a budget of (\d+) MB"
                  r"(?:, the PC's shared with the card in use (\d+) MB)?")
XEFG = re.compile(r"XeSS frame generation: ([\d.]+) presents a second, ([\d.]+) pictures shown")
FSRFG = re.compile(r"FSR frame generation: AMD's swap chain showed ([\d.]+) pictures a second")
PRIV = re.compile(r"clancy_gpu::shadow: memory: process (\d+) MB private")
REFUSE = re.compile(r"streamed memory: (\d+) refusals of ([\d.]+) MB in all for the title's budget.*?"
                    r"(?:in the last (\d+) s|since the start)")
HOLD = re.compile(r"streamed memory: the title holds the game for the streaming")
OVER = re.compile(r"streamed memory: the title's streaming pause is over")
BREAK = re.compile(r"session watch: scene break (\d+) \((\d+) s with under")
REMOVED = re.compile(r"device removed|DEVICE_REMOVED|0x887a0005|0x887a0006|host GPU failure", re.I)
BUILD = re.compile(r"clancy_gpu::host: Clancy \(.*?\): build (\S+)")
ADAPTER = re.compile(r"selected high-performance adapter adapter=(.+?) vendor=\S+ vram_mb=(\d+)")
RENDER = re.compile(r"upscaler: the title made its FidelityFX context upscaler=\"(\w+)\".*?max_render=(\d+x\d+) max_upscale=(\d+x\d+)")
XEMULT = re.compile(r"XeSS frame generation: its swap chain presents .*?multiplier=(\d+)")
FGSTART = re.compile(r"frame generation by (\w+) at the start, .*?\((\d+x)\)")
TEXLV = re.compile(r"card memory: streamed textures (\d+) levels? below")
BUDGET = re.compile(r"budget_mb=(\d+)|of a ([\d.]+) MB budget, asked for at launch")
FORKENV = re.compile(r"fork: variables from clancy-fork.env: (.*)$")
BENCHTAG = re.compile(r"CLANCY_FORK_BENCH_TAG=(\S+)")

# Bins de draws/frame (limite inferior incluido). El primero arranca en el umbral del mundo.
BINS = [1000, 2000, 3000, 3500, 4000, 4500, 5000, 5500, 6000, 7000, 8000]
MIN_BIN = 6  # muestras minimas para que un bin cuente
# MEZCLA ESTANDAR de escenas (% de muestras por bin): las 3 sesiones largas de la RX 6600 (dic 2026:
# Clancy 1.8.2, leapfrog 2.1.0, leapfrog 2.0.0; 2546 muestras). La cabina usa la misma
# (apps/clancy-launcher/src/lastrun.rs STD_MIX): "fps estandar" = fps de la corrida sobre esta mezcla.
STD_MIX = [6.4, 13.1, 7.1, 9.4, 8.3, 7.4, 8.5, 6.9, 16.2, 10.2, 6.5]


def bin_of(draws):
    k = None
    for i, lo in enumerate(BINS):
        if draws >= lo:
            k = i
    return k


def bin_name(i):
    lo = BINS[i]
    hi = BINS[i + 1] if i + 1 < len(BINS) else None
    return f"{lo // 1000 if lo % 1000 == 0 else lo / 1000}k-{(hi // 1000 if hi % 1000 == 0 else hi / 1000) if hi else '+'}" + ("k" if hi else "")


def pct(v, q):
    v = sorted(v)
    if not v:
        return None
    return v[min(len(v) - 1, max(0, round(q / 100 * (len(v) - 1))))]


def med(v):
    v = [x for x in v if x is not None]
    return st.median(v) if v else None


def clock(s):
    h, m, x = s.split(":")
    return int(h) * 3600 + int(m) * 60 + float(x)


def linfit(xs, ys):
    """Pendiente y ordenada por minimos cuadrados; None con menos de 3 puntos o x constante."""
    n = len(xs)
    if n < 3:
        return None
    mx, my = sum(xs) / n, sum(ys) / n
    sxx = sum((x - mx) ** 2 for x in xs)
    if sxx == 0:
        return None
    b = sum((x - mx) * (y - my) for x, y in zip(xs, ys)) / sxx
    return b, my - b * mx


class Run:
    def __init__(self, path, label):
        self.path = Path(path)
        self.label = label or self.path.stem
        self.samples = []      # dicts por linea de fps
        self.priv = []         # (t, MB)
        self.refuse = []       # (t, n, mb, ventana_s | None)
        self.holds, self.pauses = [], []
        self.breaks = []       # (t, s)
        self.removed = None
        self.cfg = {}
        self.t0 = None
        self.span_min = 0.0
        self.meta = {}

    # ---------------------------------------------------------------- lectura
    def read(self, draws_min, since=None, until=None):
        text = ANSI.sub("", self.path.read_text(encoding="utf-8", errors="replace"))
        side = self.path.with_name(self.path.stem.split(".")[0] + ".bench.json")
        for cand in (Path(str(self.path) + ".bench.json"), side):
            if cand.is_file():
                try:
                    self.meta = json.loads(cand.read_text(encoding="utf-8"))
                except ValueError:
                    pass
                break
        day0, prev_clock, wraps = None, None, 0
        pending_times, vram_last, fg_last = None, None, None
        hold_t = None
        last_t = None
        for line in text.splitlines():
            m = TS.match(line)
            if m:
                c = int(m[4]) * 3600 + int(m[5]) * 60 + float(m[6])
                if since is not None and c < since:
                    continue
                if until is not None and c > until:
                    continue
                if prev_clock is not None and c + 3600 < prev_clock:
                    wraps += 1  # paso la medianoche
                prev_clock = c
                t = c + wraps * 86400
                if self.t0 is None:
                    self.t0 = t
                    self.clock0 = m[0][:19]
                last_t = t - self.t0
            elif last_t is None:
                continue
            t = last_t
            if "clancy_gpu::host" in line:
                mm = TIMES.search(line)
                if mm:
                    pending_times = (float(mm[5]), float(mm[6]))
                    continue
                mm = FPS.search(line)
                if mm:
                    draws = int(mm[5])
                    b = BUSY.search(line)
                    s = dict(t=t, fps=float(mm[1]), ms=float(mm[2]), gpu=float(mm[4]), draws=draws,
                             world=draws > draws_min, busy=int(b[1]) if b else None,
                             p99=pending_times[0] if pending_times else None,
                             longest=pending_times[1] if pending_times else None,
                             used=None, budget=None, shared=None, fg_pics=None)
                    pending_times = None
                    self.samples.append(s)
                    continue
                mm = VRAM.search(line)
                if mm and self.samples:
                    s = self.samples[-1]
                    s["used"], s["budget"] = int(mm[1]), int(mm[2])
                    s["shared"] = int(mm[3]) if mm[3] else None
                    continue
                mm = BUILD.search(line)
                if mm:
                    self.cfg["build"] = mm[1]
                    continue
                mm = ADAPTER.search(line)
                if mm:
                    self.cfg["gpu"] = f"{mm[1]} ({int(mm[2]) // 1024 + (1 if int(mm[2]) % 1024 > 512 else 0)} GB)"
                    continue
            mm = XEFG.search(line)
            if mm:
                p, pics = float(mm[1]), float(mm[2])
                if self.samples and p > 0:
                    self.samples[-1]["fg_pics"] = pics
                    self.samples[-1]["fg_ratio"] = pics / p
                continue
            mm = FSRFG.search(line)
            if mm:
                if self.samples:
                    self.samples[-1]["fg_pics"] = float(mm[1])
                continue
            mm = PRIV.search(line)
            if mm:
                self.priv.append((t, int(mm[1])))
                continue
            mm = REFUSE.search(line)
            if mm:
                self.refuse.append((t, int(mm[1]), float(mm[2]), int(mm[3]) if mm[3] else None))
                continue
            if HOLD.search(line):
                hold_t = t
                self.holds.append(t)
                mb = BUDGET.search(line)
                if mb and mb[1]:
                    self.cfg.setdefault("stream_budget", mb[1] + " MB")
                continue
            if OVER.search(line):
                if hold_t is not None:
                    self.pauses.append(t - hold_t)
                    hold_t = None
                continue
            mm = BREAK.search(line)
            if mm:
                self.breaks.append((t, int(mm[2])))
                continue
            mm = RENDER.search(line)
            if mm:
                self.cfg["upscaler"] = f"{mm[1]} {mm[2]} -> {mm[3]}"
                continue
            mm = XEMULT.search(line)
            if mm:
                self.cfg["fg"] = f"XeSS {mm[1]}x"
                continue
            mm = FGSTART.search(line)
            if mm:
                self.cfg["fg"] = f"{mm[1]} {mm[2]}"
                continue
            mm = TEXLV.search(line)
            if mm:
                self.cfg["texturas"] = f"{mm[1]} nivel(es) abajo"
                continue
            mm = FORKENV.search(line)
            if mm:
                on = [kv for kv in mm[1].split() if not kv.endswith("=0")]
                self.cfg["fork_env"] = " ".join(on) if on else "(todo apagado)"
                tag = BENCHTAG.search(mm[1])
                if tag:
                    self.meta.setdefault("etiqueta", tag[1])
                continue
            mb = BUDGET.search(line)
            if mb and mb[2]:
                self.cfg.setdefault("stream_budget", f"{float(mb[2]):.0f} MB")
            if self.removed is None and REMOVED.search(line) and "data on (CLANCY_D3D12_DRED)" not in line:
                self.removed = (t, line[:200])
        self.span_min = (last_t or 0) / 60
        if self.meta.get("etiqueta") and self.label == self.path.stem:
            self.label = self.meta["etiqueta"]
        for k in ("perfil", "consola"):
            if self.meta.get(k):
                self.cfg[k] = self.meta[k]
        return self

    def bench_window(self, minutes):
        """Recorta a `minutes` desde la primera muestra del mundo (o desde meta['inicio_s'])."""
        start = self.meta.get("inicio_s")
        if start is None:
            w = [s["t"] for s in self.samples if s["world"]]
            if not w:
                return
            start = w[0]
        end = start + minutes * 60
        self.samples = [s for s in self.samples if start <= s["t"] <= end]
        self.priv = [p for p in self.priv if start <= p[0] <= end]
        self.refuse = [r for r in self.refuse if start <= r[0] <= end]
        self.holds = [h for h in self.holds if start <= h <= end]
        self.breaks = [b for b in self.breaks if start <= b[0] <= end]
        self.cfg["ventana"] = f"{minutes:g} min desde {start / 60:.1f}"

    # ---------------------------------------------------------------- analisis
    def world(self):
        return [s for s in self.samples if s["world"]]

    def bin_ms(self):
        bins = {}
        for s in self.world():
            bins.setdefault(bin_of(s["draws"]), []).append(s["ms"])
        return bins

    def analyse(self):
        w = self.world()
        a = dict(label=self.label, log=str(self.path), cfg=self.cfg, meta=self.meta,
                 minutes=round(self.span_min, 1), n_world=len(w), n_other=len(self.samples) - len(w))
        a["world_minutes"] = round(len(w) * 5 / 60, 1)
        fps = [s["fps"] for s in w]
        a["fps_median"] = med(fps)
        a["fps_p10"] = pct(fps, 10)
        a["fps_p90"] = pct(fps, 90)
        a["gpu_ms"] = med([s["gpu"] for s in w])
        a["ms_median"] = med([s["ms"] for s in w])
        a["draws_median"] = med([s["draws"] for s in w])
        a["busy"] = med([s["busy"] for s in w])
        a["p99_ms"] = med([s["p99"] for s in w])
        a["longest_ms"] = max([s["longest"] for s in w if s["longest"]] or [0]) or None
        used = [s for s in w if s["used"] is not None]
        a["vram_used"] = med([s["used"] for s in used])
        a["vram_budget"] = med([s["budget"] for s in used])
        a["vram_over_mb"] = med([s["used"] - s["budget"] for s in used])
        a["vram_over_pct"] = (sum(1 for s in used if s["used"] > s["budget"]) * 100 / len(used)) if used else None
        a["shared_mb"] = med([s["shared"] for s in used])
        a["shared_max"] = max([s["shared"] or 0 for s in used] or [0]) or None
        a["private_mb"] = med([p[1] for p in self.priv])
        a["private_max"] = max([p[1] for p in self.priv] or [0]) or None
        gen = [s for s in w if s.get("fg_ratio") and s["fg_ratio"] > 1.2]
        a["fg_pictures"] = med([s["fg_pics"] for s in gen]) if gen else med([s["fg_pics"] for s in w if s.get("fg_pics")])
        a["fg_ratio"] = med([s["fg_ratio"] for s in gen])
        a["pager_pauses"] = len(self.holds)
        a["pager_pause_ms"] = med([p * 1000 for p in self.pauses])
        a["refusals_per_min"] = self.refusal_rate()
        a["fps_at_4k"] = self.fps_at(4000)
        a["fps_at_6k"] = self.fps_at(6000)
        f = self.fit()
        a["ms_per_1k_draws"] = round(f[1] * 1000, 2) if f else None
        a["scene_breaks"] = len(self.breaks)
        a["removed"] = self.removed[1] if self.removed else None
        a["bins"] = {bin_name(k): dict(n=len(v), ms=st.median(v), fps=1000 / st.median(v))
                     for k, v in sorted(self.bin_ms().items())}
        a.update(self.trend())
        return a

    def refusal_points(self):
        """(minuto, miles de rechazos del pager por minuto): de las lineas "in the last N s" o de la
        diferencia entre dos lineas acumuladas ("since the start"). Un pedido negado se cuenta cada
        vez que se reintenta: es un indicador relativo de hambre de streaming, no MB reales."""
        pts, prev = [], None
        for t, n, mb, win in self.refuse:
            if win:
                pts.append((t / 60, n * 60 / win / 1000))
            else:
                if prev and t > prev[0] and n >= prev[1]:
                    pts.append((t / 60, (n - prev[1]) / ((t - prev[0]) / 60) / 1000))
                prev = (t, n)
        return pts

    def refusal_rate(self):
        pts = self.refusal_points()
        return round(st.median(p[1] for p in pts), 1) if pts else None

    def fit(self):
        """ms/frame = a + b * draws, por minimos cuadrados ponderados sobre las medianas por bin
        (INFERIDO). Devuelve (a, b, draws_min, draws_max) o None."""
        pts = []
        for k, v in self.bin_ms().items():
            if len(v) >= MIN_BIN:
                d = med([s["draws"] for s in self.world() if bin_of(s["draws"]) == k])
                pts += [(d, st.median(v))] * min(len(v), 50)
        f = linfit([p[0] for p in pts], [p[1] for p in pts])
        if not f or len({p[0] for p in pts}) < 3:
            return None
        return f[1], f[0], min(p[0] for p in pts), max(p[0] for p in pts)

    def fps_at(self, draws):
        f = self.fit()
        if not f or not (f[2] * 0.85 <= draws <= f[3] * 1.15):
            return None
        ms = f[0] + f[1] * draws
        return 1000 / ms if ms > 0 else None

    def expected(self):
        """ms esperado por bin (mediana del bin en esta corrida), solo bins con muestras suficientes."""
        return {k: st.median(v) for k, v in self.bin_ms().items() if len(v) >= MIN_BIN}

    def indexed(self):
        """(t_min, indice) por muestra del mundo: ms esperado / ms observado."""
        e = self.expected()
        return [(s["t"] / 60, e[bin_of(s["draws"])] / s["ms"]) for s in self.world() if bin_of(s["draws"]) in e]

    def trend(self):
        """Tendencia corregida por escena. Ventanas: primeros vs ultimos 15 min del mundo si el mundo
        dura >= 40 min; primera vs segunda mitad si dura >= 10 min. La cabina hace lo mismo."""
        idx = self.indexed()
        out = dict(trend_pct_h=None, drop_pct=None, drop_window=None, raw_first=None, raw_last=None,
                   over_first=None, over_last=None)
        w = self.world()
        if len(idx) < 24 or not w:
            return out
        fit = linfit([x for x, _ in idx], [y for _, y in idx])
        if fit:
            out["trend_pct_h"] = round(fit[0] * 60 * 100, 1)
        t_first, t_last = w[0]["t"], w[-1]["t"]
        span = t_last - t_first
        if span >= 40 * 60:
            ea, sb, out["drop_window"] = t_first + 15 * 60, t_last - 15 * 60, "15 min"
        elif span >= 10 * 60:
            ea = sb = t_first + span / 2
            out["drop_window"] = "mitades"
        else:
            return out
        a = [y for x, y in idx if x * 60 <= ea]
        b = [y for x, y in idx if x * 60 >= sb]
        if len(a) >= 6 and len(b) >= 6:
            out["drop_pct"] = round((st.median(b) / st.median(a) - 1) * 100, 1)
        out["raw_first"] = med([s["fps"] for s in w if s["t"] <= ea])
        out["raw_last"] = med([s["fps"] for s in w if s["t"] >= sb])
        out["over_first"] = med([s["used"] - s["budget"] for s in w if s["t"] <= ea and s["used"] is not None])
        out["over_last"] = med([s["used"] - s["budget"] for s in w if s["t"] >= sb and s["used"] is not None])
        return out

    def per_minute(self, key, world_only=True, agg=st.median, every=1.0):
        """Serie (minuto, valor) agregada por `every` minutos de reloj."""
        buckets = {}
        for s in self.samples:
            if world_only and not s["world"]:
                continue
            v = s.get(key)
            if v is None:
                continue
            buckets.setdefault(int(s["t"] / 60 / every), []).append(v)
        return [((k + 0.5) * every, agg(v)) for k, v in sorted(buckets.items())]


MIN_WORLD = 60  # muestras del mundo (~5 min) para que una corrida entre en la mezcla


def reference_mix(runs):
    """Pesos por bin comunes a las corridas de >= MIN_WORLD muestras (todas con >= MIN_BIN por bin).
    Las corridas mas cortas se normalizan igual, con el ajuste lineal donde les falte un bin."""
    runs = [r for r in runs if len(r.world()) >= MIN_WORLD] or runs
    per = [r.bin_ms() for r in runs]
    common = [k for k in per[0] if all(len(p.get(k, [])) >= MIN_BIN for p in per)]
    if not common:
        return {}
    tot = {k: sum(len(p[k]) for p in per) for k in common}
    n = sum(tot.values())
    return {k: tot[k] / n for k in common}


def normalized_fps(run, mix):
    """1000 / ms medio sobre la mezcla de referencia; un bin que la corrida no tiene se toma del
    ajuste lineal (si cae en su rango). None si ni asi."""
    if not mix:
        return None
    e, f, tot = run.expected(), run.fit(), 0.0
    for k, w in mix.items():
        if k in e:
            tot += w * e[k]
            continue
        lo = BINS[k]
        hi = BINS[k + 1] if k + 1 < len(BINS) else lo * 1.15
        c = (lo + hi) / 2
        if not f or not (f[2] * 0.85 <= c <= f[3] * 1.15):
            return None
        tot += w * (f[0] + f[1] * c)
    return 1000 / tot if tot > 0 else None


# ==================================================================== texto
def fmt(v, d=1, unit=""):
    if v is None:
        return "-"
    if isinstance(v, float):
        return f"{v:.{d}f}{unit}"
    return f"{v}{unit}"


ROWS = [
    ("fps_std", "fps estandar (mezcla estandar de escenas; = cabina)", 1, "", "INFERIDO"),
    ("fps_norm", "fps normalizado (mezcla comun de estas corridas)", 1, "", "INFERIDO"),
    ("fps_at_4k", "fps a 4000 draws/frame (ajuste lineal)", 1, "", "INFERIDO"),
    ("fps_at_6k", "fps a 6000 draws/frame (ajuste lineal)", 1, "", "INFERIDO"),
    ("ms_per_1k_draws", "ms/frame extra por cada 1000 draws", 2, " ms", "INFERIDO"),
    ("fps_median", "fps reales en el mundo, mediana", 1, "", "MEDIDO"),
    ("fps_p10", "fps p10 (el peor 10 %)", 1, "", "MEDIDO"),
    ("ms_median", "ms/frame mediana", 1, " ms", "MEDIDO"),
    ("gpu_ms", "espera a la GPU por frame, mediana", 1, " ms", "MEDIDO"),
    ("busy", "tarjeta ocupada, mediana", 0, " %", "MEDIDO"),
    ("draws_median", "draws/frame mediana (carga de la escena)", 0, "", "MEDIDO"),
    ("p99_ms", "entre Presents p99, mediana", 1, " ms", "MEDIDO"),
    ("vram_used", "VRAM propia en uso, mediana", 0, " MB", "MEDIDO"),
    ("vram_budget", "budget de VRAM, mediana", 0, " MB", "MEDIDO"),
    ("vram_over_mb", "VRAM sobre el budget, mediana", 0, " MB", "MEDIDO"),
    ("vram_over_pct", "tiempo con VRAM sobre el budget", 0, " %", "MEDIDO"),
    ("shared_mb", "desborde a RAM (compartida), mediana", 0, " MB", "MEDIDO"),
    ("private_max", "memoria privada del proceso, max", 0, " MB", "MEDIDO"),
    ("fg_pictures", "imagenes/s mostradas con FG, mediana", 1, "", "MEDIDO"),
    ("fg_ratio", "imagenes por Present (FG)", 2, "", "MEDIDO"),
    ("pager_pauses", "pausas del pager", 0, "", "MEDIDO"),
    ("refusals_per_min", "rechazos del pager, miles/min (relativo)", 1, "", "MEDIDO"),
    ("trend_pct_h", "tendencia corregida por escena, % por hora", 1, " %/h", "INFERIDO"),
    ("drop_pct", "final vs inicio, corregido por escena", 1, " %", "INFERIDO"),
    ("drop_window", "ventanas de inicio/final", 0, "", ""),
    ("raw_first", "fps crudos al inicio", 1, "", "MEDIDO"),
    ("raw_last", "fps crudos al final", 1, "", "MEDIDO"),
    ("over_first", "VRAM sobre budget al inicio, mediana", 0, " MB", "MEDIDO"),
    ("over_last", "VRAM sobre budget al final, mediana", 0, " MB", "MEDIDO"),
]


def text_report(analyses, mix):
    out = []
    for a in analyses:
        out.append(f"== {a['label']}  ({a['log']}, {a['minutes']} min de log, {a['world_minutes']} min en el mundo)")
        out.append("   config: " + "; ".join(f"{k} {v}" for k, v in a["cfg"].items()))
        for key, name, d, unit, _ in ROWS:
            out.append(f"   {name:48s} {fmt(a.get(key), d, unit)}")
        if a["removed"]:
            out.append(f"   CAIDA: {a['removed'][:150]}")
    if mix:
        out.append("mezcla de referencia (bins de draws/frame comunes): " +
                   ", ".join(f"{bin_name(k)} {w * 100:.0f}%" for k, w in sorted(mix.items())))
    else:
        out.append("mezcla de referencia: sin bins comunes (escenas sin solapamiento): fps normalizado no disponible")
    return "\n".join(out)


# ==================================================================== HTML (SVG propio)
SERIES = ["#257de0", "#f47230", "#00b894", "#d28e05", "#ee7fac", "#008a17", "#6a4ce2", "#ec4647"]
SERIES_DARK = ["#338ced", "#e76624", "#00a888", "#d28e05", "#e24d8b", "#0aac23", "#9887ef", "#eb6263"]


def nice_ticks(lo, hi, n=5):
    if hi <= lo:
        hi = lo + 1
    raw = (hi - lo) / n
    mag = 10 ** math.floor(math.log10(raw))
    step = min((s * mag for s in (1, 2, 2.5, 5, 10) if s * mag >= raw), default=mag * 10)
    a = math.floor(lo / step) * step
    ticks = []
    x = a
    while x <= hi + step * 0.001:
        ticks.append(round(x, 6))
        x += step
    return ticks


def line_chart(cid, title, unit, series, note="", y_zero=False, ref=None, xlabel="minutos desde el inicio del log", xnames=None):
    """series: [(nombre, idx_color, [(x, y), ...])]. Devuelve un bloque HTML con SVG + datos para el hover."""
    W, H, L, R, T, B = 760, 240, 56, 16, 14, 34
    pts = [p for _, _, s in series for p in s]
    if not pts:
        return f"<section class='card'><h3>{html.escape(title)}</h3><p class='muted'>Sin datos en estos logs.</p></section>"
    xs = [p[0] for p in pts]
    ys = [p[1] for p in pts] + ([ref] if ref is not None else [])
    x0, x1 = 0, max(xs)
    y0, y1 = (0 if y_zero else min(ys)), max(ys)
    pad = (y1 - y0) * 0.08 or 1
    if not y_zero:
        y0 -= pad
    y1 += pad
    yt = nice_ticks(y0, y1)
    y0, y1 = min(y0, yt[0]), max(y1, yt[-1])
    xt = nice_ticks(x0, x1, 8) if not xnames else list(xnames)
    if xnames:
        x0, x1 = 0.5, max(xnames) + 0.5
    sx = lambda x: L + (x - x0) / ((x1 - x0) or 1) * (W - L - R)
    sy = lambda y: T + (1 - (y - y0) / ((y1 - y0) or 1)) * (H - T - B)
    g = [f"<svg viewBox='0 0 {W} {H}' role='img' aria-label='{html.escape(title)}' data-chart='{cid}'>"]
    for t in yt:
        g.append(f"<line class='grid' x1='{L}' x2='{W - R}' y1='{sy(t):.1f}' y2='{sy(t):.1f}'/>")
        g.append(f"<text class='tick' x='{L - 6}' y='{sy(t) + 4:.1f}' text-anchor='end'>{t:g}</text>")
    for t in xt:
        if t > x1 + 1e-9:
            continue
        g.append(f"<text class='tick' x='{sx(t):.1f}' y='{H - B + 16}' text-anchor='middle'>{xnames[t] if xnames else f'{t:g}'}</text>")
    g.append(f"<line class='axis' x1='{L}' x2='{W - R}' y1='{H - B}' y2='{H - B}'/>")
    g.append(f"<text class='tick' x='{W - R}' y='{H - 2}' text-anchor='end'>{html.escape(xlabel)}</text>")
    if ref is not None:
        g.append(f"<line class='ref' x1='{L}' x2='{W - R}' y1='{sy(ref):.1f}' y2='{sy(ref):.1f}'/>")
    data = []
    for name, ci, s in series:
        if not s:
            continue
        d = " ".join(("M" if i == 0 or s[i][0] - s[i - 1][0] > 3 else "L") + f"{sx(x):.1f},{sy(y):.1f}"
                     for i, (x, y) in enumerate(s))
        g.append(f"<path class='s{ci}' d='{d}' fill='none' stroke-width='2' stroke-linejoin='round'/>")
        data.append(dict(n=name, c=ci, p=[[round(x, 2), round(y, 2)] for x, y in s]))
    g.append(f"<line class='cross' x1='0' x2='0' y1='{T}' y2='{H - B}' visibility='hidden'/>")
    g.append("</svg>")
    meta = dict(L=L, R=R, W=W, x0=x0, x1=x1, unit=unit, series=data, names={str(k): v for k, v in (xnames or {}).items()})
    legend = "".join(f"<span class='key'><i class='k{ci}'></i>{html.escape(n)}</span>" for n, ci, s in series if s)
    return (f"<section class='card'><h3>{html.escape(title)}</h3>"
            f"<div class='legend'>{legend}</div><div class='plot'>{''.join(g)}<div class='tip'></div></div>"
            f"{f'<p class=note>{note}</p>' if note else ''}"
            f"<script type='application/json' class='data'>{json.dumps(meta)}</script></section>")


def bins_chart(runs_bins, labels):
    """fps (1000/mediana ms) por bin de draws/frame: puntos unidos por corrida (eje x ordinal)."""
    keys = sorted({k for b in runs_bins for k in b})
    if not keys:
        return ""
    series = []
    for i, (b, lab) in enumerate(zip(runs_bins, labels)):
        series.append((lab, i % 8, [(keys.index(k) + 1, 1000 / st.median(b[k])) for k in keys if k in b and len(b[k]) >= MIN_BIN]))
    blk = line_chart("bins", "fps por carga de escena (mediana por bin de draws/frame)", "fps", series,
                     xnames={i + 1: bin_name(k) for i, k in enumerate(keys)},
                     note=f"Solo bins con >= {MIN_BIN} muestras. Comparar corridas BIN A BIN: es la comparacion justa "
                       "cuando la escena cambio (MEDIDO por bin; la curva entre puntos solo guia el ojo).",
                     xlabel="bin de draws/frame (ver nota)")
    return blk


CSS = """
.viz-root{color-scheme:light;--surface-1:#fff;--surface-2:#f6f6f4;--text-primary:#191919;--text-secondary:#666;--grid:#e6e6e6;
--s0:#257de0;--s1:#f47230;--s2:#00b894;--s3:#d28e05;--s4:#ee7fac;--s5:#008a17;--s6:#6a4ce2;--s7:#ec4647;--warn:#b26b00;--bad:#c62828}
@media (prefers-color-scheme:dark){:root:where(:not([data-theme="light"])) .viz-root{color-scheme:dark;--surface-1:#191919;--surface-2:#222;
--text-primary:#efefef;--text-secondary:#9c9c9c;--grid:#333;--s0:#338ced;--s1:#e76624;--s2:#00a888;--s3:#d28e05;--s4:#e24d8b;--s5:#0aac23;--s6:#9887ef;--s7:#eb6263}}
body{margin:0;font:14px/1.45 system-ui,Segoe UI,sans-serif}
.viz-root{background:var(--surface-2);color:var(--text-primary);padding:24px;min-height:100vh;box-sizing:border-box}
h1{font-size:22px;margin:0 0 4px}h2{font-size:17px;margin:28px 0 8px}h3{font-size:14px;margin:0 0 6px}
.muted,.note{color:var(--text-secondary)}.note{font-size:12px;margin:6px 0 0}
.card{background:var(--surface-1);border-radius:10px;padding:14px 16px;margin:12px 0;max-width:980px;overflow-x:auto}
.grid2{display:flex;flex-wrap:wrap;gap:0 16px}
table{border-collapse:collapse;font-size:13px}td,th{padding:4px 10px;border-bottom:1px solid var(--grid);text-align:right;white-space:nowrap}
td:first-child,th:first-child{text-align:left}.cfg td{white-space:normal;max-width:220px;word-break:break-word;font-size:12px}th{font-weight:600}.tag{font-size:11px;color:var(--text-secondary)}
svg{width:100%;height:auto;display:block}.grid{stroke:var(--grid);stroke-width:1}.axis{stroke:var(--text-secondary);stroke-width:1}
.ref{stroke:var(--text-secondary);stroke-dasharray:4 4}.tick{fill:var(--text-secondary);font-size:11px}
.cross{stroke:var(--text-secondary);stroke-width:1}
""" + "".join(f".s{i}{{stroke:var(--s{i})}}.k{i}{{background:var(--s{i})}}" for i in range(8)) + """
.legend{display:flex;gap:14px;flex-wrap:wrap;font-size:12px;margin-bottom:4px}.key i{display:inline-block;width:14px;height:3px;border-radius:2px;margin-right:6px;vertical-align:middle}
.plot{position:relative}.tip{position:absolute;pointer-events:none;background:var(--surface-1);border:1px solid var(--grid);border-radius:6px;
padding:6px 8px;font-size:12px;display:none;box-shadow:0 2px 8px rgba(0,0,0,.15);white-space:nowrap}
.bad{color:var(--bad);font-weight:600}.good{font-weight:600}
"""

JS = """
document.querySelectorAll('section.card').forEach(sec=>{
 const d=sec.querySelector('script.data'); if(!d) return; const m=JSON.parse(d.textContent);
 const svg=sec.querySelector('svg'), tip=sec.querySelector('.tip'), cross=svg.querySelector('.cross');
 svg.addEventListener('mousemove',e=>{
  const r=svg.getBoundingClientRect(), k=m.W/r.width, px=(e.clientX-r.left)*k;
  const x=m.x0+(px-m.L)/(m.W-m.L-m.R)*(m.x1-m.x0); if(px<m.L||px>m.W-m.R){tip.style.display='none';cross.setAttribute('visibility','hidden');return;}
  let rows=[], bx=null;
  m.series.forEach(s=>{let best=null;s.p.forEach(p=>{if(best===null||Math.abs(p[0]-x)<Math.abs(best[0]-x))best=p;});
   if(best&&Math.abs(best[0]-x)<=(m.x1-m.x0)/25){rows.push(`<div><i class="k${s.c}" style="display:inline-block;width:10px;height:3px;margin-right:6px;vertical-align:middle"></i>${s.n}: <b>${best[1]}</b> ${m.unit}</div>`);bx=best[0];}});
  if(!rows.length){tip.style.display='none';cross.setAttribute('visibility','hidden');return;}
  const cx=m.L+(bx-m.x0)/((m.x1-m.x0)||1)*(m.W-m.L-m.R); cross.setAttribute('x1',cx);cross.setAttribute('x2',cx);cross.setAttribute('visibility','visible');
  tip.innerHTML=`<div class="muted">${m.names[bx]||('min '+bx)}</div>`+rows.join(''); tip.style.display='block';
  const left=(e.clientX-r.left)+14; tip.style.left=Math.min(left,r.width-tip.offsetWidth-4)+'px'; tip.style.top=(e.clientY-r.top+10)+'px';});
 svg.addEventListener('mouseleave',()=>{tip.style.display='none';cross.setAttribute('visibility','hidden');});
});
"""


def html_report(runs, analyses, mix, title="larp-leapfrog: analisis comparable de corridas"):
    labels = [a["label"] for a in analyses]
    esc = html.escape
    h = [f"<!DOCTYPE html><html lang='es'><head><meta charset='utf-8'><meta name='viewport' content='width=device-width,initial-scale=1'>"
         f"<title>{esc(title)}</title><style>{CSS}</style></head><body><div class='viz-root'>",
         f"<h1>{esc(title)}</h1><p class='muted'>Generado por tools/leapfrog_analisis.py desde {len(runs)} log(s). "
         "MEDIDO = numero leido del log; INFERIDO = calculado con un modelo (normalizacion por escena). "
         "fps = Presents reales del juego (sin las imagenes generadas por FG).</p>"]
    # Config
    keys = []
    for a in analyses:
        for k in a["cfg"]:
            if k not in keys:
                keys.append(k)
    h.append("<section class='card'><h3>Corridas y configuracion detectada en el log</h3><table class='cfg'><tr><th></th>"
             + "".join(f"<th><span class='key'><i class='k{i % 8}'></i></span>{esc(l)}</th>" for i, l in enumerate(labels)) + "</tr>")
    h.append("<tr><td>minutos de log / en el mundo</td>" + "".join(f"<td>{a['minutes']} / {a['world_minutes']}</td>" for a in analyses) + "</tr>")
    for k in keys:
        h.append(f"<tr><td>{esc(k)}</td>" + "".join(f"<td>{esc(str(a['cfg'].get(k, '-')))}</td>" for a in analyses) + "</tr>")
    h.append("</table></section>")
    # KPIs
    h.append("<section class='card'><h3>Resumen comparable</h3><table><tr><th>metrica</th><th class='tag'></th>"
             + "".join(f"<th>{esc(l)}</th>" for l in labels) + "</tr>")
    for key, name, d, unit, kind in ROWS:
        vals = [a.get(key) for a in analyses]
        if all(v is None for v in vals):
            continue
        h.append(f"<tr><td>{esc(name)}</td><td class='tag'>{kind}</td>" + "".join(f"<td>{esc(fmt(v, d, unit))}</td>" for v in vals) + "</tr>")
    crash = [a for a in analyses if a["removed"]]
    h.append("</table>")
    if mix:
        h.append("<p class='note'>Mezcla de referencia para el fps normalizado (bins de draws/frame presentes en TODAS las corridas): "
                 + ", ".join(f"{bin_name(k)} {w * 100:.0f} %" for k, w in sorted(mix.items())) + ".</p>")
    else:
        h.append("<p class='note'>Sin bins de draws/frame comunes a todas las corridas: no hay fps normalizado; comparar por bin abajo.</p>")
    for a in crash:
        h.append(f"<p class='bad'>{esc(a['label'])}: la tarjeta se perdio (device removed): {esc(a['removed'][:160])}</p>")
    h.append("</section>")
    # Graficos
    h.append("<h2>Carga de escena</h2>")
    h.append(bins_chart([r.bin_ms() for r in runs], labels))
    every = 1.0 if max(r.span_min for r in runs) <= 45 else 2.0
    def ser(key, world=True, agg=st.median):
        return [(l, i % 8, r.per_minute(key, world, agg, every)) for i, (r, l) in enumerate(zip(runs, labels))]
    h.append("<h2>Contra el tiempo</h2><p class='muted'>Un punto por " + (f"{every:g} minuto(s)" if every != 1 else "minuto")
             + " de reloj (mediana de las muestras de ~5 s). Los huecos son menus, cargas o cortes (menos de 1000 draws/frame).</p>")
    h.append(line_chart("fps", "fps reales en el mundo", "fps", ser("fps")))
    idx_series = []
    for i, (r, l) in enumerate(zip(runs, labels)):
        b = {}
        for x, y in r.indexed():
            b.setdefault(int(x / every), []).append(y)
        idx_series.append((l, i % 8, [((k + 0.5) * every, st.median(v)) for k, v in sorted(b.items())]))
    h.append(line_chart("idx", "indice de rendimiento corregido por escena (1.0 = la media de esa corrida para esa carga)", "",
                        idx_series, ref=1.0,
                        note="INFERIDO: ms esperado para los draws/frame de cada muestra (mediana de su bin en la misma corrida) / ms observado. "
                             "Si baja con el tiempo, la caida NO se explica por escenas mas cargadas: es degradacion de la sesion."))
    h.append(line_chart("draws", "draws/frame (carga de escena)", "draws", ser("draws")))
    h.append(line_chart("gpu", "espera a la GPU por frame", "ms", ser("gpu"), y_zero=True))
    h.append(line_chart("p99", "entre Presents, p99 de cada ventana", "ms", ser("p99"), y_zero=True))
    for r in runs:
        for s in r.samples:
            s["over"] = (s["used"] - s["budget"]) if s["used"] is not None else None
    over = ser("over")
    h.append(line_chart("over", "VRAM propia menos budget (positivo = sobre el budget)", "MB", over, ref=0,
                        note="MEDIDO: 'card memory, the system's count'. Sobre el budget Windows empieza a desalojar a la RAM."))
    h.append(line_chart("shared", "desborde a RAM: memoria compartida con la tarjeta en uso", "MB", ser("shared"), y_zero=True))
    h.append(line_chart("used", "VRAM propia en uso", "MB", ser("used")))
    priv = []
    for i, (r, l) in enumerate(zip(runs, labels)):
        priv.append((l, i % 8, [(t / 60, v) for t, v in r.priv]))
    h.append(line_chart("priv", "memoria privada del proceso (clancy_gpu::shadow)", "MB", priv))
    ref = [(l, i % 8, r.refusal_points()) for i, (r, l) in enumerate(zip(runs, labels))]
    h.append(line_chart("ref", "rechazos del pager (miles por minuto)", "mil/min", ref, y_zero=True,
                        note="MEDIDO: 'refusals ... for the title's budget'. Un pedido negado cuenta en cada reintento: sirve para comparar "
                             "corridas y momentos, no son MB reales. Alto = el juego pide streaming que el budget no deja entrar (detalle mas bajo)."))
    h.append(line_chart("fg", "imagenes mostradas por segundo con FG", "img/s", ser("fg_pics")))
    h.append("<h2>Como leer esto</h2><section class='card'><p>Comparar dos configuraciones: mirar primero <b>fps normalizado</b> y la curva "
             "<b>fps por carga de escena</b> (bin a bin). Comparar sesiones largas: mirar el <b>indice corregido por escena</b> y la "
             "<b>tendencia %/h</b>: los fps crudos bajan tambien porque la escena cambia. Diferencias menores a ~3 % entre corridas "
             "separadas son ruido hasta medir dos corridas iguales (SUPUESTO); para efectos chicos usar CLANCY_AB "
             "(tools/bench_ruta.md).</p></section>")
    h.append(f"<script>{JS}</script></div></body></html>")
    return "".join(h)


def main(argv):
    args, opts, i = [], {}, 0
    flags = {"bench"}
    while i < len(argv):
        a = argv[i]
        if a.startswith("--"):
            if a[2:] in flags:
                opts[a[2:]] = True
                i += 1
            else:
                opts[a[2:]] = argv[i + 1]
                i += 2
        else:
            args.append(a)
            i += 1
    if not args:
        print(__doc__)
        return 2
    draws_min = int(opts.get("draws", 1000))
    since = clock(opts["desde"]) if "desde" in opts else None
    until = clock(opts["hasta"]) if "hasta" in opts else None
    runs = []
    for a in args:
        path, _, label = a.partition("=") if "=" in a and not Path(a).exists() else (a, "", "")
        r = Run(path, label).read(draws_min, since, until)
        if opts.get("bench"):
            r.bench_window(float(opts.get("ventana", 10)))
        runs.append(r)
    mix = reference_mix(runs) if runs else {}
    analyses = []
    for r in runs:
        a = r.analyse()
        a["fps_norm"] = normalized_fps(r, mix)
        a["fps_std"] = normalized_fps(r, {k: w / 100 for k, w in enumerate(STD_MIX)})
        analyses.append(a)
    print(text_report(analyses, mix))
    if "json" in opts:
        Path(opts["json"]).write_text(json.dumps(dict(mix={bin_name(k): w for k, w in mix.items()}, runs=analyses), indent=1, default=str),
                                      encoding="utf-8")
        print(f"json: {opts['json']}")
    if "html" in opts:
        Path(opts["html"]).write_text(html_report(runs, analyses, mix), encoding="utf-8")
        print(f"html: {opts['html']}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
