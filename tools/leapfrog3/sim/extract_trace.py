#!/usr/bin/env python3
"""larp-leapfrog 3: pasa un native.log a una traza NUMERICA (CSV): segundos desde el inicio y MiB; sin rutas, nombres ni horas.

    python3 extract_trace.py native.log traza.csv

Una fila por vez que el log dice la memoria. kind: 0 = linea de fps (cada ~5 s), 1 = cuadro largo (un instante suelto).
Las categorias (files_*, rt_*, rays_*, space_*) son las ultimas dichas por "render::hooks" (cada ~15-45 s); files_t: cuando se dijo files_*.
Con un tercer argumento se corta en ese segundo.
"""
import csv, re, sys
from datetime import datetime

ANSI = re.compile(r'\x1b\[[0-9;]*m')
MEM = re.compile(r'(\d+) of (\d+) MiB on the card, (\d+) beside it(?: \((\d+) MiB of the card)?')
FPS = re.compile(r'render::frames: ([\d.]+) fps, ([\d.]+) ms a frame')
FILES = re.compile(r'PC renderer: files: .*?(\d+) textures there with (\d+) MiB in \d+ heaps and \d+ small ones \((\d+) MiB, (\d+) free\);.*?'
                   r'(\d+) moved with (\d+) MiB.*?(\d+) MiB of heaps beside the card')
RT = re.compile(r'PC renderer: textures: \d+ there with (\d+) MiB;.*?(\d+) with (\d+) MiB are surely over with, (\d+) MiB go first')
RAYS = re.compile(r'PC renderer: structures: .*?(\d+) MiB in all with (\d+) MiB of memory.*?the builds work in \d+ buffers of (\d+) MiB')
SPACE = re.compile(r'PC renderer: space: \d+ MiB behind addresses, (\d+) MiB in heaps \((\d+) of them dealt out.*?: (\d+) heaps empty')
STREAM = re.compile(r'textures have (\d+) of (\d+) MiB')
COLS = ['t', 'kind', 'fps', 'used', 'budget', 'beside', 'outside', 'files_t', 'files_mib', 'files_card', 'files_card_free', 'files_beside',
        'files_moved_total', 'rt_total', 'rt_dead', 'rt_first', 'rays_mib', 'rays_bench', 'space_mib', 'space_dealt', 'space_empty_heaps', 'stream_tex']


def rows(lines):
    t0, c = None, dict.fromkeys(COLS, 0)
    for line in lines:
        line = ANSI.sub('', line)
        try:
            t = datetime.fromisoformat(line[:26])
        except ValueError:
            continue
        t0 = t0 or t
        if m := FILES.search(line):
            c['files_t'] = f'{(t - t0).total_seconds():.1f}'
            c['files_mib'], c['files_card'], c['files_card_free'], c['files_moved_total'], c['files_beside'] = m[2], m[3], m[4], m[6], m[7]
        elif m := RT.search(line):
            c['rt_total'], c['rt_dead'], c['rt_first'] = m[1], m[3], m[4]
        elif m := RAYS.search(line):
            c['rays_mib'], c['rays_bench'] = m[2], m[3]
        elif m := SPACE.search(line):
            c['space_mib'], c['space_dealt'], c['space_empty_heaps'] = m[1], m[2], m[3]
        elif 'streamed memory' in line and (m := STREAM.search(line)):
            c['stream_tex'] = m[1]
        elif 'render::frames' in line and (m := MEM.search(line)):
            f = FPS.search(line)
            c.update(t=f'{(t - t0).total_seconds():.1f}', kind=0 if f else 1, fps=f[1] if f else '', used=m[1], budget=m[2], beside=m[3], outside=m[4] or 0)
            yield dict(c)


if __name__ == '__main__':
    with open(sys.argv[1], errors='replace') as src, open(sys.argv[2], 'w', newline='') as out:
        w = csv.DictWriter(out, COLS, lineterminator='\n')
        w.writeheader()
        n = 0
        until = float(sys.argv[3]) if len(sys.argv) > 3 else float('inf')
        for r in rows(src):
            if float(r['t']) > until:
                break
            w.writerow(r)
            n += 1
    print(n, 'filas')
