"""Pruebas de alias_estimate.py con registros inventados. `python test_alias_estimate.py --write` rehace example_pages.csv."""
import sys
import unittest
from pathlib import Path

from alias_estimate import (COPIED, COPIED_INTO, DEPTH, MIB, OURS, PAGE, READ, TAKEN, TARGET, WRITTEN, Facts, best, estimate, frames, lowest, read,
                            report, spoiled)

EXAMPLE = Path(__file__).with_name('example_pages.csv')


def tex(n, mib, pages, frame=1, fmt=10, twins=0, in_place=0, pool=1, samples=1, title=None, skew=0):
    title = int(mib * MIB) if title is None else title
    return f'T,{frame},{frame * 40},{n},960,544,1,1,{fmt},{fmt},{samples},3,5,5,{int(mib * MIB)},{twins},{in_place},{pool},{title},{skew},{pages}'


def look(frame, lists, ages='', world=1):
    """Una mirada de cuatro cuadros iguales. `lists`: por lista, [(textura, primero, todo)]."""
    out = [f'P,{frame},1,512,8192,8192,1024,0', f'S,{frame},{frame * 40},{world},6400,6646,5,1700', f'A,{frame},{ages}', f'F,{frame},{frame * 40}']
    n = frame * 100
    for turn in range(1, 5):
        for uses in lists:
            n += 1
            out += [f"L,{n},{n},0," + ';'.join(':'.join(map(str, u)) for u in uses), f'R,0,{n}']
        out += [f'B,{frame + turn},{n}', f'F,{frame + turn},{(frame + turn) * 40}']
    return out + [f'D,{frame + 4},100,10,8,8', f'W,{frame + 4}']


def write(*ids):
    return [(i, TARGET, TARGET) for i in ids]


def seen(*ids):
    return [(i, READ, READ) for i in ids]


def made(textures, lists, looks=12, **how):
    return read(['#leapfrog3-pages 1', *textures, *(l for i in range(looks) for l in look(150 * (i + 1), lists, **how))])


def example():
    """Cinco grupos de cuatro blancos de 40 MiB sobre las mismas páginas, más lo que no puede compartir."""
    size, textures, n = 40, [], 0
    for group in range(5):
        for _ in range(4):
            n += 1
            textures.append(tex(n, size, f'{1 + group * 640}:640'))
    textures += [tex(21, 32, '3300:512', fmt=26), tex(22, 24, '3900:384', twins=1), tex(23, 8, '4300:128', in_place=1), tex(24, 64, '', pool=0),
                 tex(25, 16, '4500:256'), tex(26, 40, '1:640', frame=700)]
    lists = [write(*(g * 4 + k + 1 for g in range(5))) + seen(*(g * 4 + k for g in range(5) if k)) for k in range(4)]
    lists += [seen(4, 8, 12, 16, 20, 21) + [(25, COPIED, COPIED | OURS)], write(21, 22, 23, 26)]
    out = ['#leapfrog3-pages 1', '# SINTETICO: test_alias_estimate.py, no es de una partida', *textures[:-1]]
    for i in range(12):
        frame = 150 * (i + 1)
        if frame == 750:
            out.append(textures[-1])
        out += look(frame, lists, ages=';'.join(f'{t}:{4000 if t == 24 else 0}:0' for t in range(1, 26)))
    return '\n'.join(out + ['X,1810,72400,26']) + '\n'


class Reads(unittest.TestCase):
    def test_a_texture_and_its_pages(self):
        s = read(['#T', tex(7, 0.25, '5:3;0:1', skew=100, title=3 * PAGE), 'X,9,1,7', 'X,9,1,8', 'T,1,2,3', 'E,full'])
        t = s.textures[7]
        self.assertEqual((t.pages, t.died, t.bytes, s.bad_lines, s.full), ([5, 6, 7, 0], 9, 4 * PAGE, 1, True))
        self.assertEqual(list(t.parts()), [(5, 100, PAGE), (6, 0, PAGE), (7, 0, PAGE)])

    def test_whole_frames_end_where_the_engine_says(self):
        s = made([], [write(1), seen(1)], looks=1)
        self.assertEqual([len(f) for f in frames(s.looks[0])], [2, 2, 2])
        # Si no se vio ir la lista del final, vale el fin del cuadro.
        s.looks[0]['stream'] = [x for x in s.looks[0]['stream'] if x[0] != 'B']
        self.assertEqual([len(f) for f in frames(s.looks[0])], [2, 2, 2])

    def test_what_was_read_after_another_wrote_there(self):
        a = lambda *x: list(x)
        self.assertTrue(spoiled(a((0, TARGET, TARGET), (4, READ, READ)), a((2, WRITTEN, WRITTEN))))
        self.assertFalse(spoiled(a((0, TARGET, TARGET), (4, TARGET, TARGET | READ)), a((2, WRITTEN, WRITTEN))), 'otra vida')
        self.assertFalse(spoiled(a((0, TARGET, TARGET), (4, READ, READ | TAKEN)), a((2, WRITTEN, WRITTEN))))
        self.assertFalse(spoiled(a((0, TARGET, TARGET), (4, READ, READ)), a((2, READ, READ), (4, DEPTH, DEPTH))), 'solo la leen, o en la misma lista')
        self.assertTrue(spoiled(a((0, COPIED_INTO, COPIED_INTO), (4, COPIED, COPIED)), a((3, TAKEN, TAKEN))))


class Packs(unittest.TestCase):
    PAIR = [write(1), seen(1) + write(2), seen(2)]

    def facts(self, *textures, lists=None):
        s = made(textures, lists or self.PAIR)
        return s, Facts(s)

    def test_same_pages_share_and_others_do_not(self):
        s, f = self.facts(tex(1, 64, '1:1024'), tex(2, 64, '1:1024'), tex(3, 64, '2000:1024'))
        self.assertEqual(best(s.textures.values(), f, 'paginas'), 128 * MIB)

    def test_a_part_of_the_pages(self):
        # Comparten un cuarto (256 de 1024 páginas).
        s, f = self.facts(tex(1, 64, '1:1024'), tex(2, 64, '769:1024'))
        self.assertEqual([best(s.textures.values(), f, r) // MIB for r in ('paginas', 'bytes', 'entera')], [64, 112, 128])
        self.assertEqual(f.room[1, 2], 16 * MIB)

    def test_two_in_one_page_need_not_touch(self):
        s, f = self.facts(tex(1, 0.0625, '9:1', title=1000), tex(2, 0.0625, '9:1', title=1000, skew=2000))
        self.assertEqual((f.room[1, 2], best(s.textures.values(), f, 'bytes'), best(s.textures.values(), f, 'paginas')), (0, 2 * PAGE, PAGE))

    def test_what_is_needed_at_once_never_shares(self):
        s, f = self.facts(tex(1, 64, '1:1024'), tex(2, 64, '1:1024'), lists=[write(1), write(2), seen(1, 2)])
        self.assertEqual((f.clash, best(s.textures.values(), f, 'paginas')), ({(1, 2)}, 128 * MIB))

    def test_no_texture_crosses_from_heap_to_heap(self):
        s, f = self.facts(tex(1, 40, ''), tex(2, 40, ''), tex(3, 24, ''), tex(4, 100, ''))
        placed, room = [], lambda a, b: f.overlap(a, b, 'paginas')
        for n in (1, 2, 3, 4):
            placed.append((s.textures[n], lowest(s.textures[n], placed, room, 64 * MIB)))
        self.assertEqual([at // MIB for _, at in placed], [0, 64, 40, 128])

    def test_nobody_overlaps_more_than_allowed(self):
        import random
        rng = random.Random(3)
        textures = [tex(n, rng.randint(1, 160) / 16, f'{rng.randint(1, 300)}:{rng.randint(1, 160)}') for n in range(1, 60)]
        s, f = self.facts(*textures)
        for rule in ('paginas', 'bytes', 'entera'):
            placed = []
            for t in s.textures.values():
                placed.append((t, lowest(t, placed, lambda a, b: f.overlap(a, b, rule), 64 * MIB)))
            for i, (a, x) in enumerate(placed):
                self.assertEqual((x % PAGE, x // (64 * MIB)), (0, (x + a.bytes - 1) // (64 * MIB)))
                for b, y in placed[:i]:
                    both = min(x + a.bytes, y + b.bytes) - max(x, y)
                    self.assertLessEqual(both, f.overlap(a, b, rule), (rule, a.id, b.id))

    def test_who_keeps_its_own_memory(self):
        s, f = self.facts(tex(1, 4, '1:64'), tex(2, 4, '1:64', twins=1), tex(3, 4, '1:64', in_place=1), tex(4, 4, '', pool=0), tex(5, 4, '1:63;0:1'),
                          tex(6, 4, '1:64', fmt=26), tex(7, 4, '1:64'), tex(8, 4, '1:64'), tex(9, 4, '1:64'),
                          lists=[seen(7) + write(1), write(7) + [(8, COPIED, COPIED | OURS)]])
        why = {rule: {t.id for t in s.textures.values() if f.why_not(t, rule) is None} for rule in ('paginas', 'bytes')}
        self.assertEqual(why, {'paginas': {1, 7, 9}, 'bytes': {1}})


class Judges(unittest.TestCase):
    def verdict(self, textures, lists=Packs.PAIR, **how):
        return estimate(made(textures, lists, **how))['veredicto']

    def test_the_four_answers(self):
        same = lambda mib: [tex(1, mib, f'1:{16 * mib}'), tex(2, mib, f'1:{16 * mib}')]
        self.assertEqual(self.verdict(same(400)), 'VALE LA PENA')
        self.assertEqual(self.verdict(same(200)), 'NO VALE LA PENA')
        self.assertEqual(self.verdict([tex(1, 400, '1:6400'), tex(2, 400, '6400:6400')]), 'DUDOSO')
        self.assertEqual(self.verdict(same(400), looks=3), 'NO CONCLUYENTE')
        self.assertEqual(self.verdict(same(400), world=0), 'NO CONCLUYENTE')
        self.assertEqual(self.verdict(same(400), lists=[write(1), write(2), seen(1, 2)]), 'NO CONCLUYENTE')

    def test_a_map_nobody_understands_is_no_answer(self):
        s = made([tex(1, 400, '1:6400'), tex(2, 400, '1:6400')], Packs.PAIR)
        s.pages['bad'] = 8000
        self.assertEqual(estimate(s)['veredicto'], 'NO CONCLUYENTE')

    def test_an_empty_or_broken_file(self):
        for lines in ([], ['x'], ['T,1'], ['L,1,2'], ['S,1,1,1,1,1,1,1']):
            e = estimate(read(lines))
            self.assertEqual(e['veredicto'], 'NO CONCLUYENTE')
            self.assertIn('NO CONCLUYENTE', report(e))

    def test_the_example(self):
        text = EXAMPLE.read_text(encoding='utf-8')
        self.assertEqual(text, example())
        e = estimate(read(text.splitlines()))
        self.assertEqual((e['veredicto'], e['pares_a_la_vez'], e['cuadros_enteros']), ('VALE LA PENA', 0, 36))
        # Veinte blancos de 40 MiB en cinco heaps de 64; desde la quinta muestra hay uno más sobre páginas del primer grupo.
        self.assertEqual(e['reglas']['bytes']['ahorro_mib'], {'min': 480, 'tipico': 520, 'max': 520})
        self.assertEqual(e['reglas']['bytes']['mejor_caso_final_mib'], 200)
        self.assertEqual(e['titulo']['paginas_mib']['max'], 200 + 32 + 24 + 8 + 16)


if __name__ == '__main__':
    if '--write' in sys.argv:
        EXAMPLE.write_text(example(), encoding='utf-8', newline='\n')
    else:
        unittest.main()
