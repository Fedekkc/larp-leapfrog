# larp-leapfrog 3 (3.1.3-leapfrog3.0)

Fork GPL de [Clancy](https://github.com/ka1qux/clancy-larp) **v3.1.3**, solo sobre el **motor nativo** (`native/`).
Objetivo: que en placas de 8 GB (probado contra el log de una RX 6600) Windows no deje memoria del juego
"moved out" en la RAM para siempre, y si lo hace, traerla de vuelta.

## Problema (medido en el log 3.1.1 de un jugador)

- Budget DXGI ~6646 MiB; libre (budget − uso) p50 = 86 MiB; ≥ 384 MiB libres solo en el 0,7 % de las muestras.
- A los ~47 min VidMM mueve 175–320 MiB a la RAM y no vuelven: fps 23–35 → 15–26.
- Upstream (3.1.2/3.1.3) trae `fetch_back` (texturas de archivos a heaps nuevos) y `reclaim_pageables`
  (Evict+MakeResident de render targets y heaps de rayos), pero ambos piden 384 MiB libres sostenidos:
  en esa placa casi nunca pasa. Además lo expulsado sobre todo **no** son texturas de archivos.

## Diseño

Todo está en `native/crates/clancy-native-pc/src/render/`.

| Pieza | Dónde | Qué hace |
|---|---|---|
| Máquina de estados pura | `fork_room.rs` (`Room::step`) | Calcula el tope del "room" de las texturas de archivos y qué hacer (press/fetch/reclaim). Tests sin GPU. |
| Integración | `files_card.rs` `Card::budget()` | Cada vez que se mira el budget (≈ cada 250 ms) da un paso: aplica `room = min(budget, tope)` y ejecuta lo pedido. |
| Traer de vuelta texturas | `files_card.rs` `fetch_now`, `fetch_back` | `fetch_now` pone `fetch_back` en *Moving* ya (mismo camino que upstream). `fetch_back` usa 128 MiB / `need()` en vez de 192 / 384. |
| Reclaim de RT y rayos | `hooks.rs` (después de `s.r.frame()`) | Exige `need(outside)` libres en vez de 384 MiB. |
| Soltar heaps vacíos | `card.rs` `press()` | Cuenta como "memoria corta" 2 s (como tras un rechazo de memoria): `space`/`field` sueltan sus heaps vacíos ya; `files_card.empties()` también. |
| Bench de rayos ocioso | `structures.rs` `bench_tidy`, llamado en `recorder.rs` `begin` | Un bench de builds de rayos > 32 MiB sin uso y sin builds grandes en 20 s se suelta (por `no_longer`, respetando los cuadros en vuelo) aunque ese recorder no vuelva a construir. |

### Por qué bajar el room de archivos es seguro

En el motor viejo bajar los budgets del **título** colgaba el menú de pausa. Acá no se toca el título:
el room es el de Clancy para *sus* texturas de archivos (`Card::budget()` → `left_for_files`, `Fullness`,
`short`, y el `most` de `Files::trim()` para las "kept for later"). Es el mismo valor que ya baja upstream con
la opción del jugador `card_budget` (`limit::set_most`), que se aplica en caliente. Con el room más bajo:
1. `Files::trim()` suelta primero las texturas "kept for later" (las menos usadas, LRU),
2. `Fullness` pasa a *too full* antes y las texturas nuevas/menos usadas van "beside" (RAM, a propósito, elegidas por Clancy y no por Windows),
3. con margen, `fetch_back`/reclaim traen lo que Windows sacó.
El reclaim de `hooks.rs` y la decisión de `need()` usan el budget **real** (`card::memory()`), no el tope.

### a) track — prevención (`CLANCY_FORK_TRACK`)
`objetivo = budget − margen(300 MiB) − afuera` (afuera solo si ≥ 64 MiB), piso `max(budget − 1280 MiB, budget/2)`.
Banda muerta ±32 MiB: baja de una si el objetivo cae > 32 MiB; sube como mucho 64 MiB cada 10 s.

### b) squeeze — hacer lugar (`CLANCY_FORK_SQUEEZE`)
- `need(afuera) = max(min(afuera, 256) + 64, 160)` MiB (175 → 239, 320 → 320).
- Calm → si afuera ≥ 128 MiB **sostenido 15 s** (las demociones de 80–112 MiB vuelven solas) y pasó el cooldown:
  - si ya hay `need` libres: fetch + reclaim directo (Hold);
  - si no: tope −448 MiB (Squeeze).
- Squeeze → cuando `uso + need ≤ budget`: fetch_back ya + ask_reclaim (Hold). Si en 45 s no hay lugar: se rinde (Rise).
- Hold → espera ≥ 10 s y que termine de mover (máx 60 s); al salir pide reclaim otra vez si hace falta (el cooldown propio de 60 s del reclaim decide).
- Rise → devuelve 64 MiB cada 10 s; al llegar a 0, Calm con cooldown 60 s, que se duplica (hasta 16 min) si no bajó lo de afuera de 128 MiB.

### c) release (`CLANCY_FORK_RELEASE`)
Mientras afuera ≥ 64 MiB o durante el squeeze: `card::press()` + `files_card.empties()`.
Nota: en 8 GB `card::short()` ya está casi siempre activo (< 768 MiB libres), así que esto rinde poco por sí solo.

## Interruptores (variables de entorno)

| Variable | Por defecto | Efecto |
|---|---|---|
| `CLANCY_FORK` | auto: on en AMD (0x1002) con < 10 GB dedicados | `0` apaga todo; `1` lo prende en cualquier placa |
| `CLANCY_FORK_TRACK` | on | `0` apaga (a) |
| `CLANCY_FORK_SQUEEZE` | on | `0` apaga (b) |
| `CLANCY_FORK_RELEASE` | on | `0` apaga (c) |
| `CLANCY_FORK_MARGIN_MB` | 300 | margen de (a), máx 1024 |
| `CLANCY_FORK_SQUEEZE_MB` | 448 | cuánto baja (b), máx 1024 |
| `CLANCY_FORK_BENCH` | on (si el fork está activo) | `0` no suelta benches de rayos ociosos |
| `CLANCY_FORK_SPARE` | **off** | `1`: 16 MiB de heaps vacíos de buffers en vez de 48 cuando la memoria está corta (riesgo de crear/soltar heaps en ciclo, ver abajo) |
| `CLANCY_CARD_RECLAIM` | (upstream) on | `0` apaga el reclaim de RT/rayos |

Otros cambios (commits aparte):
- `CLANCY_FSR_VERSION` (la manda el launcher) ahora se respeta en el nativo (`fsr.rs` `Context::of`, `asked_version`): `3` elige la 3.x más nueva.
- Nitidez por defecto 0.5 (como el motor normal) en vez de 0.2 (`sharpen.rs` `USUAL`, F1 `settings.rs`).

## Qué mirar en el log (`logs\native.log`)

Todas las líneas del fork empiezan con `leapfrog3:`.

- `leapfrog3: card 0x1002 with 8176 MiB: track on (margin 300 MiB), squeeze on (448 MiB), release on` — al arrancar; dice si está activo.
- `leapfrog3: track: files' room N MiB (budget …, margin …, outside …, used …)` — al empezar y cada vez que el tope se mueve ≥ 128 MiB.
- `leapfrog3: squeeze: X MiB outside for 15 s, Y MiB free of the Z MiB needed: files' room 448 MiB lower until there is`
- `leapfrog3: squeeze: room made in N s (…): moving textures into new memory and reclaiming`
- `leapfrog3: fetch_back now: …` — texturas a heaps nuevos.
- `PC renderer: N MiB still outside the card after textures moved: reclaimed residency for …` — (upstream) el reclaim corrió.
- `leapfrog3: squeeze: textures moved (…), X MiB still outside: room rises 64 MiB every 10 s`
- `leapfrog3: squeeze: over (A MiB outside before, B MiB now): next one in N s at the earliest` — si B < 128, funcionó.
- `leapfrog3: squeeze: no room after 45 s …` — no alcanzó con bajar el room de archivos (lo que ocupa es otra cosa).
- `leapfrog3: release: …`, `leapfrog3: bench: an idle ray-build bench of N MiB goes back …`
- `leapfrog3: XeSS FG memory: buffers … textures …` — cuánto pesa XeSS FG.
- `leapfrog3: FSR: version 3.1.x (id …) as CLANCY_FSR_VERSION=3 asks`.
- Las líneas de memoria de upstream: `… of … MiB on the card, … beside it (N MiB of the card's moved out by Windows)`.

## No hecho / documentado

- **Liberar texturas de render "surely over with"** (`textures.rs` `put_behind`, `stale.rs`): upstream solo les baja
  la prioridad. Liberarlas de verdad mientras el título conserva el objeto exige recrearlas si el título las vuelve
  a leer (los `touch()` no cubren lecturas de shaders, `stale.rs`): un error es page fault / TDR. No implementado.
  Ojo: Windows expulsa primero lo de menor prioridad, así que parte de lo "moved out" pueden ser justamente esas, y
  `active_pageables()` ya no las re-trae.
- **Reclaim por tandas de ~64 MiB**: `reclaim_pageables` evicta/re-residentea todo en lotes de 16 objetos sin saber
  cuáles están afuera; no se cambió. En su lugar el umbral bajó a `need()`.
- **Reserva CLOSEST 64 → 192 MiB con rayos**: no se cambió; el margen de *track* (300 MiB) cumple ese rol.
- **SPARE 48 → 16 MiB**: implementado pero apagado: con `LOW` = 32 MiB los heaps se crean por adelantado, y con
  menos spare que eso podrían crearse y soltarse en ciclo.
- Fila de versión de FSR en el launcher (`page_quality.rs`): no se compila el launcher en este fork.
