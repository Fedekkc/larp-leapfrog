#!/usr/bin/env python3
"""larp-leapfrog 3: PASA / NO PASA de la prueba de presión de 5 minutos (docs/LEAPFROG3-SIM.md).

    python3 pressure_report.py native.log [--within 180] [--fps 95]

Lee las líneas `leapfrog3: test pressure` y las de fps. Sale con 0 (PASA), 1 (NO PASA) o 2 (NO CONCLUYENTE: la prueba no llegó a probar nada).
"""
import argparse
import re
import sys
from datetime import datetime
from statistics import median

ANSI = re.compile(r'\x1b\[[0-9;]*m')
MARK = 'leapfrog3: test pressure: '
MEMORY = re.compile(r'(\d+) of (\d+) MiB used, (\d+) MiB outside')
FPS = re.compile(r'render::frames: ([\d.]+) fps, ')
GONE = re.compile(r"device removed|DXGI_ERROR_DEVICE|card's device is gone|the card is gone|nothing that was sent to the card comes back", re.I)
BACK = 64        # MiB afuera: menos que esto es "volvió"
MOVED = 128      # MiB afuera: menos que esto y la prueba no sacó nada
BEFORE = 45      # s de fps antes de empezar
AFTER = 60       # s de fps después de volver


def read(lines):
    """La última prueba del log: sus fases, la memoria que dijo, los fps y si se perdió la placa."""
    t0, found = None, dict(phases={}, memory=[], fps=[], lost=None, aborted=None)
    for line in lines:
        line = ANSI.sub('', line)
        try:
            when = datetime.fromisoformat(line[:26])
        except ValueError:
            continue
        t0 = t0 or when
        t = (when - t0).total_seconds()
        if GONE.search(line) and not found['lost']:
            found['lost'] = (t, line[27:].strip()[:160])
        if m := FPS.search(line):
            found['fps'].append((t, float(m[1])))
        if MARK not in line:
            continue
        said = line.split(MARK, 1)[1]
        name = said.split(':', 1)[0].split()[0]
        if name == 'aborted':
            found['aborted'] = said.strip()
        if name in ('armed', 'begin', 'full', 'released', 'over'):
            found['phases'].setdefault(name, t)
        if m := MEMORY.search(said):
            found['memory'].append((t, *map(int, m.groups())))
    return found


def judge(found, within=180, least=95):
    """(0 | 1 | 2, líneas)"""
    say, phases = [], found['phases']
    if found['lost']:
        return 1, [f"se perdió la placa a los {found['lost'][0]:.0f} s del log: {found['lost'][1]}"]
    if found['aborted']:
        return 2, [f"la prueba se abortó sola: {found['aborted']}"]
    if 'begin' not in phases:
        return 2, ['no hay ninguna prueba en este log (¿CLANCY_FORK_TEST_PRESSURE_MB?, ¿llegaste a entrar al mundo?)']
    if 'released' not in phases:
        return 2, ['el log termina antes de soltar la memoria: la partida se cerró durante la prueba']
    begin, released = phases['begin'], phases['released']
    already = next((o for t, _, _, o in found['memory'] if t >= begin), 0)
    most = max((o for t, _, _, o in found['memory'] if begin <= t <= released + 5), default=0)
    say.append(f'afuera antes / máximo con presión: {already} / {most} MiB')
    if already >= BACK:
        return 2, say + ['ya había memoria afuera antes de empezar: repetila con el juego recién abierto']
    if most < MOVED:
        return 2, say + [f'Windows no sacó nada (< {MOVED} MiB): repetila con más MiB']
    behind = [(t - released, o) for t, _, _, o in found['memory'] if t > released]
    if not behind:
        return 2, say + ['no hay ninguna línea después de soltar']
    # (Volvió: desde ahí ya no pasa de BACK.)
    late = [t for t, o in behind if o >= BACK]
    back = next((t for t, _ in behind if not late or t > late[-1]), None)
    good = back is not None and back <= within
    if back is None and behind[-1][0] < within:
        return 2, say + [f'el log termina {behind[-1][0]:.0f} s después de soltar, sin que volviera: hay que esperar {within} s']
    say.append(f'afuera < {BACK} MiB: ' + (f'a los {back:.0f} s de soltar' if back is not None else f'nunca (quedan {behind[-1][1]} MiB a los {behind[-1][0]:.0f} s)')
               + f' (límite {within} s)')
    before = [f for t, f in found['fps'] if begin - BEFORE <= t < begin]
    since = released + (back if good else within)
    after = [f for t, f in found['fps'] if since <= t <= since + AFTER]
    if len(before) < 3 or len(after) < 3:
        return (2 if good else 1), say + ['faltan líneas de fps para comparar: quedate quieto en el mundo un minuto antes y uno después']
    was, now = median(before), median(after)
    during = [f for t, f in found['fps'] if phases.get('full', begin) <= t <= released]
    share = 100 * now / was
    say.append(f'fps (mediana): {was:.1f} antes, ' + (f'{median(during):.1f} con presión, ' if during else '') + f'{now:.1f} después = {share:.0f} % (mínimo {least} %)')
    if was >= 39:
        say.append('ojo: antes estaba en el tope de fps; el tope puede tapar una pérdida')
    return (0 if good and share >= least else 1), say


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('log')
    ap.add_argument('--within', type=float, default=180, help='segundos para que vuelva (180)')
    ap.add_argument('--fps', type=float, default=95, help='porcentaje de los fps de antes (95)')
    a = ap.parse_args()
    with open(a.log, encoding='utf-8', errors='replace') as f:
        code, say = judge(read(f), a.within, a.fps)
    print('\n'.join(say))
    print(['PASA', 'NO PASA', 'NO CONCLUYENTE'][code])
    return code


if __name__ == '__main__':
    if hasattr(sys.stdout, 'reconfigure'):
        sys.stdout.reconfigure(encoding='utf-8')
    sys.exit(main())
