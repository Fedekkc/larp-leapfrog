#!/usr/bin/env python3
"""larp-leapfrog 3: cuánta memoria de la placa ahorraría que las texturas de render compartan memoria (docs/LEAPFROG3-ALIAS.md).

Lee logs\\leapfrog3-pages.csv, que escribe el motor nativo con CLANCY_FORK_ALIAS_LOG=1. No necesita ni el juego ni una placa.

    python alias_estimate.py leapfrog3-pages.csv [--json] [--heap-mib 64]

Tres reglas para que dos texturas se pisen, de más ahorro a más segura:
  paginas  comparten alguna página del título (poolheap.rs en placas de 8 GB; dejó puntos en el agua y bordes de color)
  bytes    se pisan a lo sumo en los bytes que comparten en la consola (CLANCY_ALIAS_BYTES=1), y sin las que guardan un cuadro anterior
  entera   el título comparte todas las páginas de la más chica (CLANCY_ALIAS_SHARE_MIN=1), y sin las que guardan un cuadro anterior
"""
import argparse
import json
import sys
from collections import Counter, defaultdict
from statistics import median

PAGE, MIB = 64 << 10, 1 << 20
WORTH = 300
RULES = ('paginas', 'bytes', 'entera')
# Lo que una lista hizo con una textura (fork_alias_log.rs, `did`).
READ, WRITTEN, TARGET, DEPTH, COPIED, OURS, TAKEN, COPIED_INTO = (1 << i for i in range(8))
# R11G11B10: la copia de la escena que el agua lee en el cuadro siguiente (CLANCY_ALIAS_OWN).
OWN_FORMATS = {26}
OLD = 3600
ENOUGH_SAMPLES = 10
FIELDS = ('frame ms id width height depth mips title_format card_format samples dimension title_flags card_flags bytes twins in_place in_pool '
          'title_bytes skew').split()


class Tex:
    def __init__(self, cells):
        for name, cell in zip(FIELDS, cells):
            setattr(self, name, int(cell))
        self.died = None
        self.pages = []
        for run in filter(None, cells[len(FIELDS)].split(';')):
            first, count = map(int, run.split(':'))
            self.pages += [first + i if first else 0 for i in range(count)]

    def parts(self):
        """(página, desde, hasta) de cada página con número."""
        at, end = self.skew, self.skew + self.title_bytes
        for i, page in enumerate(self.pages):
            if page:
                yield page, max(at, i * PAGE) - i * PAGE, min(end, (i + 1) * PAGE) - i * PAGE


class Session:
    def __init__(self):
        self.textures, self.samples, self.looks, self.ages = {}, [], [], {}
        self.pages, self.barriers, self.bad_lines, self.full = None, [0] * 4, 0, False


def read(lines):
    s, look = Session(), None
    for line in lines:
        line = line.strip()
        if not line or line.startswith('#'):
            continue
        kind, _, rest = line.partition(',')
        cells = rest.split(',')
        try:
            if kind == 'T':
                t = Tex(cells)
                s.textures[t.id] = t
            elif kind == 'X':
                if int(cells[2]) in s.textures:
                    s.textures[int(cells[2])].died = int(cells[0])
            elif kind == 'P':
                s.pages = dict(zip('frame ranges range_mib told known distinct bad'.split(), map(int, cells)))
            elif kind == 'S':
                s.samples.append(dict(zip('frame ms world used budget textures mib'.split(), map(int, cells))))
                look = {'lists': {}, 'stream': []}
                s.looks.append(look)
            elif kind == 'A':
                s.ages[int(cells[0])] = {int(i): int(age) for i, age, _ in (x.split(':') for x in cells[1].split(';') if x)}
            elif kind == 'D':
                s.barriers = [a + int(b) for a, b in zip(s.barriers, cells[1:5])]
            elif kind == 'E':
                s.full = True
            elif look is not None and kind == 'L':
                uses = [tuple(map(int, u.split(':'))) for u in cells[3].split(';')]
                look['lists'][int(cells[0])] = (int(cells[2]), uses)
            elif look is not None and kind in 'RBF':
                look['stream'].append((kind, int(cells[0]), int(cells[1])))
        except (ValueError, IndexError):
            # (El juego se cerró en medio de una línea.)
            s.bad_lines += 1
    return s


def frames(look):
    """Las listas de cada cuadro entero de una mirada, en el orden en que fueron a la placa: [(lista, cola)]."""
    runs = [(n, q) for kind, q, n in look['stream'] if kind == 'R']
    place = {n: i for i, (n, _) in enumerate(runs)}
    ends = sorted({place[n] + 1 for kind, _, n in look['stream'] if kind == 'B' and n in place})
    if len(ends) < 2:
        ends, seen = [], 0
        for kind, *_ in look['stream']:
            seen += kind == 'R'
            if kind == 'F' and seen:
                ends.append(seen)
    return [runs[a:b] for a, b in zip(ends, ends[1:]) if b > a]


def mentions(runs, lists):
    """Por textura, las listas del cuadro que la nombran, en orden: [(lugar, lo primero que le hicieron, todo lo que le hicieron)]."""
    out = defaultdict(list)
    for at, (n, _) in enumerate(runs):
        for tex, first, mask in lists.get(n, (0, ()))[1]:
            out[tex].append((at, first, mask))
    return out


def spoiled(a, b):
    """Una lista lee de `a` algo que se escribió antes de que otra escribiera en `b`: no pueden estar en la misma memoria. (Solo cuenta lo que se
    ve seguro: si `a` se escribe o se toma de nuevo antes de leerla, es otra vida.)"""
    writes = [at for at, _, mask in b if mask & (WRITTEN | TARGET | DEPTH | COPIED_INTO | TAKEN)]
    return any(first in (READ, COPIED) and not mask & TAKEN and any(before < w < at for w in writes)
               for (before, *_), (at, first, mask) in zip(a, a[1:]))


class Facts:
    """Lo que se sabe de cada textura y de cada par que comparte páginas."""

    def __init__(self, s):
        self.s = s
        self.used, self.history, self.ours, self.taken, self.compute, self.frames = set(), set(), set(), set(), set(), 0
        by_page = defaultdict(list)
        for t in s.textures.values():
            for page, a, b in t.parts():
                by_page[page].append((t.id, a, b))
        pages, common = Counter(), Counter()
        for there in by_page.values():
            for i, a, b in there:
                for j, c, d in there:
                    if i < j:
                        pages[i, j] += 1
                        common[i, j] += max(0, min(b, d) - max(a, c))
        own = {t.id: sum(1 for _ in t.parts()) for t in s.textures.values()}
        self.pages = pages
        self.part = {(i, j): n / min(own[i], own[j]) for (i, j), n in pages.items()}
        scaled = lambda n, t: n * t.bytes // max(1, t.title_bytes)
        self.room = {(i, j): min(scaled(n, s.textures[i]), scaled(n, s.textures[j])) for (i, j), n in common.items()}
        self.clash, self.watched = set(), set()
        for look in s.looks:
            for compute, uses in look['lists'].values():
                for tex, _, mask in uses:
                    self.compute |= {tex} if compute else set()
                    self.ours |= {tex} if mask & OURS else set()
                    self.taken |= {tex} if mask & TAKEN else set()
            for runs in frames(look):
                self.frames += 1
                lived = mentions(runs, look['lists'])
                self.used |= lived.keys()
                self.history |= {tex for tex, all_of in lived.items() if all_of[0][1] in (READ, COPIED)}
                for pair in pages:
                    if pair[0] in lived and pair[1] in lived:
                        self.watched.add(pair)
                        if spoiled(lived[pair[0]], lived[pair[1]]) or spoiled(lived[pair[1]], lived[pair[0]]):
                            self.clash.add(pair)

    def why_not(self, t, rule):
        """Por qué una textura se queda con memoria propia; None: puede compartir."""
        if not t.in_pool:
            return 'fuera del pool del título'
        if not t.pages or 0 in t.pages:
            return 'páginas sin número'
        if t.twins:
            return 'profundidad con gemelas'
        if t.in_place:
            return 'la lee el procesador'
        if t.id in self.ours:
            return 'la usan pases nuestros (upscaler, FG, niebla, agua)'
        if OWN_FORMATS & {t.title_format, t.card_format}:
            return 'R11G11B10 (agua)'
        if rule != 'paginas':
            if t.id in self.history:
                return 'guarda algo del cuadro anterior'
            if t.id not in self.used:
                return 'sin uso visto en las muestras'
            if t.samples > 1:
                return 'varias muestras por texel'
        return None

    def overlap(self, a, b, rule):
        """Hasta cuántos bytes se pueden pisar dos texturas."""
        pair = (min(a.id, b.id), max(a.id, b.id))
        if pair not in self.pages or pair in self.clash:
            return 0
        if rule == 'bytes':
            return self.room[pair]
        return max(a.bytes, b.bytes) if rule == 'paginas' or self.part[pair] >= 1 else 0


def lowest(t, placed, room, heap):
    """El lugar más bajo donde entra sin pisar a nadie más de lo que puede, y sin cruzar de un heap a otro."""
    step = 4 * MIB if t.samples > 1 else PAGE
    up = lambda n, to: -(-n // to) * to
    shut = []
    for o, at in placed:
        r = room(t, o)
        if min(t.bytes, o.bytes) > r:
            shut.append((at + r - t.bytes, at + o.bytes - r))
    shut.sort()
    at = 0
    while True:
        begun = at
        for lo, hi in shut:
            if lo < at < hi:
                at = up(hi, step)
        if heap and at % heap and at // heap != (at + t.bytes - 1) // heap:
            at = up(at, heap)
        if at == begun:
            return at


def heaps(placed, heap):
    """Bytes de los heaps donde hay algo."""
    if not heap:
        return max((at + t.bytes for t, at in placed), default=0)
    return heap * len({n for t, at in placed for n in range(at // heap, (at + t.bytes - 1) // heap + 1)})


def session(s, facts, rule, heap):
    """El tamaño en cada muestra, si cada textura toma lugar cuando se crea (como las crea el nativo) y lo deja al soltarse."""
    can = {t.id for t in s.textures.values() if facts.why_not(t, rule) is None}
    room = lambda a, b: facts.overlap(a, b, rule)
    order = sorted((t for t in s.textures.values() if t.id in can), key=lambda t: (t.frame, t.id))
    placed, out, i = {}, [], 0
    for sample in s.samples:
        frame = sample['frame']
        while i < len(order) and order[i].frame <= frame:
            t = order[i]
            for gone in [k for k, (o, _) in placed.items() if o.died is not None and o.died <= t.frame]:
                del placed[gone]
            placed[t.id] = (t, lowest(t, list(placed.values()), room, heap))
            i += 1
        there = [(t, at) for t, at in placed.values() if t.died is None or t.died > frame]
        out.append((sum(t.bytes for t, _ in there), heaps(there, heap), {t.id for t, _ in there}))
    return out


def best(textures, facts, rule):
    """Todas de una, de mayor a menor, en un heap (`lay_out` de poolheap.rs)."""
    room, placed = lambda a, b: facts.overlap(a, b, rule), []
    for t in sorted(textures, key=lambda t: (-t.bytes, t.id)):
        placed.append((t, lowest(t, placed, room, 0)))
    return heaps(placed, 0)


def spread(numbers):
    return {'min': round(min(numbers)), 'tipico': round(median(numbers)), 'max': round(max(numbers))} if numbers else None


def judge(s, facts, saved):
    p = s.pages
    world = sum(x['world'] for x in s.samples)
    if world < ENOUGH_SAMPLES:
        return 'NO CONCLUYENTE', f'hay {world} muestras con el mundo dibujado y hacen falta {ENOUGH_SAMPLES}: jugar unos minutos más'
    if not p or not p['known']:
        return 'NO CONCLUYENTE', 'el título no dio ningún número de página: el mapa no es el que se supone'
    if p['bad'] * 20 > p['told']:
        return 'NO CONCLUYENTE', f"{p['bad']} de {p['told']} números de página no se entienden: el mapa no es el que se supone"
    if not facts.frames:
        return 'NO CONCLUYENTE', 'ninguna mirada tiene un cuadro entero'
    if len(facts.clash) * 5 > len(facts.watched) > 0:
        return 'NO CONCLUYENTE', (f'{len(facts.clash)} de {len(facts.watched)} pares que comparten páginas se usan a la vez: o el mapa no es el que se supone o '
                                  'el orden de las listas no alcanza')
    most, safe = saved['paginas']['tipico'], saved['bytes']['tipico']
    if most < WORTH:
        return 'NO VALE LA PENA', f'el ahorro típico con la regla que más ahorra es de {most} MiB, menos de {WORTH}'
    if safe >= WORTH:
        return 'VALE LA PENA', f'el ahorro típico con la regla segura (bytes) es de {safe} MiB; con la que más ahorra, {most}'
    return 'DUDOSO', f'llega a {WORTH} MiB solo con la regla que deja artefactos conocidos ({most} MiB); con la segura (bytes) son {safe}'


def estimate(s, heap_mib=64):
    facts, heap = Facts(s), heap_mib * MIB
    keep = [i for i, x in enumerate(s.samples) if x['world']] or range(len(s.samples))
    there = lambda frame: [t for t in s.textures.values() if t.frame <= frame and (t.died is None or t.died > frame)]
    at = [there(s.samples[i]['frame']) for i in keep]
    pool = [[t for t in these if t.in_pool and t.pages] for these in at]
    out = {
        'muestras': len(s.samples), 'muestras_mundo': sum(x['world'] for x in s.samples), 'cuadros_enteros': facts.frames,
        'texturas': len(s.textures), 'lineas_rotas': s.bad_lines, 'archivo_lleno': s.full, 'paginas': s.pages,
        'barreras': dict(zip(('todas', 'desde_undefined', 'con_discard', 'ambas'), s.barriers)),
        'tomadas_vistas': len(facts.taken), 'pares': len(facts.pages), 'pares_vistos': len(facts.watched), 'pares_a_la_vez': len(facts.clash),
        'todas_mib': spread([sum(t.bytes for t in these) / MIB for these in at]),
        'titulo': {
            'texturas_del_pool_mib': spread([sum(t.bytes for t in these) / MIB for these in pool]),
            'direcciones_mib': spread([sum(t.title_bytes for t in these) / MIB for these in pool]),
            'paginas_mib': spread([len({p for t in these for p in t.pages if p}) * PAGE / MIB for these in pool]),
        },
        'reglas': {},
    }
    saved = {}
    for rule in RULES:
        packed = session(s, facts, rule, heap)
        own, shared, saves, fresh = [], [], [], []
        for i in keep:
            a, b, ids = packed[i]
            ages = s.ages.get(s.samples[i]['frame'], {})
            old = sum(s.textures[x].bytes for x in ids if ages.get(x, 0) >= OLD)
            own.append(a / MIB)
            shared.append(b / MIB)
            # (Si compartir sale más caro, se deja como está.)
            saves.append(max(0, a - b) / MIB)
            fresh.append(max(0, a - old - b) / MIB)
        why = Counter()
        for t in at[-1] if at else ():
            why[facts.why_not(t, rule) or 'comparten'] += t.bytes
        last = [t for t in at[-1] if facts.why_not(t, rule) is None] if at else []
        saved[rule] = spread(saves) or {'min': 0, 'tipico': 0, 'max': 0}
        out['reglas'][rule] = {
            'propias_mib': spread(own), 'empaquetadas_mib': spread(shared), 'ahorro_mib': saved[rule], 'ahorro_sin_viejas_mib': spread(fresh),
            'mejor_caso_final_mib': round(best(last, facts, rule) / MIB), 'reparto_final_mib': {k: round(v / MIB) for k, v in why.most_common()},
            'en_compute_final_mib': round(sum(t.bytes for t in last if t.id in facts.compute) / MIB),
        }
    out['veredicto'], out['por'] = judge(s, facts, saved)
    return out


def report(e):
    three = lambda x: f"{x['min']} / {x['tipico']} / {x['max']}" if x else 'sin datos'
    b, t = e['barreras'], e['titulo']
    lines = [
        f"{e['texturas']} texturas, {e['muestras']} muestras ({e['muestras_mundo']} con el mundo), {e['cuadros_enteros']} cuadros enteros"
        + (', archivo lleno' if e['archivo_lleno'] else '') + (f", {e['lineas_rotas']} líneas rotas" if e['lineas_rotas'] else ''),
        f"páginas: {e['paginas'] or 'ninguna'}",
        f"barreras: {b['todas']}, desde UNDEFINED {b['desde_undefined']}, con DISCARD {b['con_discard']}, ambas {b['ambas']}; texturas que se vieron tomar: {e['tomadas_vistas']}",
        f"pares que comparten páginas: {e['pares']}; vistos en un mismo cuadro {e['pares_vistos']}, de esos usados a la vez {e['pares_a_la_vez']} (esos no se pisan)",
        '', 'MiB: mínimo / típico / máximo de la sesión',
        f"  todas las texturas de render, como hoy     {three(e['todas_mib'])}",
        f"  las del pool del título, como hoy          {three(t['texturas_del_pool_mib'])}",
        f"  lo que miden en la consola (direcciones)   {three(t['direcciones_mib'])}",
        f"  páginas que el título les da (compartidas) {three(t['paginas_mib'])}",
    ]
    for rule in RULES:
        r = e['reglas'][rule]
        lines += ['', f'regla {rule}:',
                  f"  hoy {three(r['propias_mib'])}; empaquetadas {three(r['empaquetadas_mib'])} (final, todas de una: {r['mejor_caso_final_mib']})",
                  f"  AHORRO {three(r['ahorro_mib'])}; sin contar las que nadie usa hace {OLD} cuadros: {three(r['ahorro_sin_viejas_mib'])}",
                  '  al final: ' + ', '.join(f'{k} {v}' for k, v in r['reparto_final_mib'].items())
                  + f" (de las que comparten, {r['en_compute_final_mib']} se usan también en colas de compute)"]
    return '\n'.join(lines + ['', f"{e['veredicto']}: {e['por']}"])


def main():
    p = argparse.ArgumentParser(description='Ahorro de memoria si las texturas de render comparten memoria')
    p.add_argument('file')
    p.add_argument('--json', action='store_true')
    p.add_argument('--heap-mib', type=int, default=64, help='tamaño de cada heap; 0: uno solo')
    a = p.parse_args()
    if a.heap_mib < 0:
        p.error('--heap-mib no puede ser negativo')
    with open(a.file, encoding='utf-8', errors='replace') as f:
        e = estimate(read(f), a.heap_mib)
    sys.stdout.reconfigure(encoding='utf-8', errors='replace')
    print(json.dumps(e, ensure_ascii=False, indent=2) if a.json else report(e))


if __name__ == '__main__':
    main()
