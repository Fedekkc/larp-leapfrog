# larp-leapfrog 3 (3.1.4-leapfrog3.1)

Fork GPL de [Clancy](https://github.com/ka1qux/clancy-larp) **v3.1.4**, solo sobre el **motor nativo** (`native/`).
Objetivo: que en placas de 8 GB (probado contra el log de una RX 6600) Windows no deje memoria del juego
"moved out" en la RAM para siempre, y si lo hace, traerla de vuelta.

Rama `v3-314-int`: la `v3-313-int` mergeada sobre upstream v3.1.4 (qué cambió y qué supuestos toca: `LEAPFROG3-UPSTREAM.md`).

**Nada de esto se probó todavía en el juego**: compila, pasan los tests sin GPU y el simulador. Para instalar y validar: `LEAPFROG3-INSTALAR.md`.

| Documento | Qué tiene |
|---|---|
| `LEAPFROG3-INSTALAR.md` | instalar, volver atrás, dónde van las variables, validación corta |
| este | hacer lugar y traer de vuelta (`fork_room`), y la tabla de **todos** los interruptores |
| `LEAPFROG3-PREVENCION.md` | reserva, vuelta de las texturas, streaming por budget, perfil |
| `LEAPFROG3-OWNER.md` | qué sale primero de la placa, texturas muertas que duermen, auditoría |
| `LEAPFROG3-CACHE.md` | qué texturas de archivos quedan en la placa (`CLANCY_FORK_COLD`), ciclo de vida, línea `cold:` |
| `LEAPFROG3-SIM.md` | simulador, probabilidades, prueba de presión |
| `LEAPFROG3-MEDICION.md` | línea por minuto, tiempos de GPU por pase, `watch.py` |
| `LEAPFROG3-RT.md` | ray tracing barato o apagado |
| `LEAPFROG3-BENCH.md` | el bench compartido de los builds de rayos |
| `LEAPFROG3-ALIAS.md` | si conviene que las texturas de render compartan memoria: registro y estimador |
| `LEAPFROG3-COSTO.md` | presupuesto de GPU por efecto, nombres de programas, `CLANCY_FORK_PERF`, `cost.py` |
| `LEAPFROG3-IMAGEN.md` | vidrios, shader final, XeSS FG, launcher |
| `LEAPFROG3-UPSTREAM.md` | seguir a upstream: `upstream_check.py`, rebase paso a paso, qué cambió en cada versión, aportes candidatos |
| `LEAPFROG3-PRESENT.md` | tope de fps, Present, XeLL y placa: qué frena el cuadro |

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
| Traer de vuelta texturas | `files_card.rs` `fetch_now`, `fetch_back` | `fetch_now` pone `fetch_back` en *Moving* ya (mismo camino que upstream). `fetch_back` usa 128 MiB y `fits()` en vez de 192 / 384. |
| Reclaim de RT y rayos | `hooks.rs` (después de `s.r.frame()`) | Pide `fork_room::fits` (`need(afuera)` y la cuenta neta) en vez de 384 MiB. |
| Soltar heaps vacíos | `card.rs` `press()` | Cuenta como "memoria corta" 2 s (como tras un rechazo de memoria): `space`/`field` sueltan sus heaps vacíos ya; `files_card.empties()` también. |
| Bench de rayos ocioso | `structures.rs` `bench_tidy`, llamado en `recorder.rs` `begin` | Un bench de builds de rayos > 32 MiB sin uso y sin builds grandes en 20 s se suelta (por `no_longer`, respetando los cuadros en vuelo) aunque ese recorder no vuelva a construir. |

### Por qué bajar el room de archivos es seguro

En el motor viejo bajar los budgets del **título** colgaba el menú de pausa. Acá no se toca el título:
el room es el de Clancy para *sus* texturas de archivos (`Card::budget()` → `left_for_files`, `Fullness`,
`short`, y el `most` de `Files::trim()` para las "kept for later"). Es el mismo valor que ya baja upstream con
la opción del jugador `card_budget` (`limit::set_most`), que se aplica en caliente. Con el room más bajo:
1. `Files::trim()` suelta primero las texturas "kept for later" (las que hace más que nadie muestra),
2. `Fullness` pasa a *too full* antes: las texturas nuevas van "beside" (RAM, a propósito, elegidas por Clancy y no por Windows) y de las que ya están
   se muda un heap por vez. En upstream **no es LRU**: `Card::choose` elige el heap **menos lleno** (`min_by_key(used)`), sin mirar cuándo se usó cada textura;
   con `CLANCY_FORK_COLD` (perfil: 1) sale el heap con menos MiB pedidos hace poco por el título (`LEAPFROG3-CACHE.md`),
3. con margen, `fetch_back`/reclaim traen lo que Windows sacó.
El reclaim de `hooks.rs` y `Room::step` comparan con el budget **real**, no con el tope; `fetch_back`, con el tope.

«N MiB go first when the card is full» en el log **no** son texturas de archivos: son texturas de **render** a las que `stale.rs` bajó la prioridad al
mínimo porque ya no son parte de la imagen (`limit::behind`).

### a) track — prevención (`CLANCY_FORK_TRACK`)
`objetivo = budget − margen(300 MiB) − afuera` (afuera solo si ≥ 64 MiB desde hace 5 s, y ≤ 256), piso `max(budget − 1280 MiB, budget/2)`.
Banda muerta ±32 MiB: baja de una si el objetivo cae > 32 MiB; sube como mucho 64 MiB cada 10 s.

### b) squeeze — hacer lugar (`CLANCY_FORK_SQUEEZE`)
- `need(afuera) = max(min(afuera, 256) + 64, 160)` MiB (175 → 239, 320 → 320).
- Calm → si afuera ≥ 128 MiB **sostenido 15 s** (las demociones de 80–112 MiB vuelven solas) y pasó el cooldown:
  - si ya hay `need` libres: fetch + reclaim directo (Hold);
  - si no: tope −256 MiB (Squeeze; 448 en 3.0: el simulador da lo mismo con un ciclo más corto).
- Squeeze → cuando `uso − afuera + need ≤ budget` durante 5 s: fetch_back ya (≤ 256 MiB) + ask_reclaim (Hold). Si en 45 s no hay lugar: se rinde (Rise).
- Hold → espera ≥ 10 s y que termine de mover (máx 60 s); al salir pide reclaim otra vez si hace falta (el cooldown propio de 60 s del reclaim decide).
- Rise → devuelve 64 MiB cada 10 s; al llegar a 0, Calm con cooldown 60 s, que se duplica (hasta 16 min) si no bajó lo de afuera de 128 MiB.

### La cuenta del lugar (`CLANCY_FORK_ROOM_NET`)
MEDIDO: al salir 256 MiB, el uso de DXGI no bajó: sigue contando lo de afuera. 3.0 pedía `uso + need(afuera) ≤ budget`, o sea el mismo lugar dos veces;
con ~66 MiB libres y 256 afuera no se cumplía nunca. 3.1 resta lo de afuera (`fork_room::fits`; en los tres lugares: `Room::step`, reclaim y `fetch_back`).
`0` vuelve a la cuenta de 3.0. Con el fork apagado vale la de upstream (384 MiB, sin restar).
Riesgo: el reclaim corre más seguido (simulador: 2,5 → 5,4 veces en 2 h), y cada vez frena las colas un momento. `afuera` sale de otro contador, con ±64 MiB
de error y hasta 3 s de atraso: si dice de más, se puede creer que hay lugar cuando no lo hay, y Windows volvería a sacar algo.

### c) release (`CLANCY_FORK_RELEASE`)
Mientras afuera ≥ 64 MiB o durante el squeeze: `card::press()` + `files_card.empties()`.
Nota: en 8 GB `card::short()` ya está casi siempre activo (< 768 MiB libres), así que esto rinde poco por sí solo.

## Todos los interruptores

Van en el launcher: **Soporte > Más variables > «Variables de entorno»** (clave `extra` de `launcher.ini`), como `NOMBRE=valor`, separados por `;`.
Con `set`, `setx` o un .bat **no llegan** al juego: el launcher borra las `CLANCY_*` de su entorno (`play.rs`, `with_environment`). Cuentan desde el próximo inicio.

«Perfil»: el valor lo da `CLANCY_FORK_PROFILE` y con el fork apagado no hacen nada. Los demás funcionan siempre, también en placas grandes.

| Variable | Por defecto | Efecto | Riesgo |
|---|---|---|---|
| `CLANCY_FORK` | sin poner (manda el perfil) | `0` apaga todo lo de memoria; `1` lo prende en cualquier placa | – |
| `CLANCY_FORK_PROFILE` | `auto`: `8gb` en AMD con < 10 GB, si no `off` | `8gb`, `off`, `auto` | – |
| `CLANCY_FORK_TRACK` | perfil: 1 | margen bajo el budget (a) | bajo: más texturas leídas por el bus |
| `CLANCY_FORK_MARGIN_MB` | perfil: 300 | cuánto margen; máx 1024 | más alto, más texturas al lado |
| `CLANCY_FORK_SQUEEZE` | perfil: 1 | hacer lugar (b) | bajo |
| `CLANCY_FORK_SQUEEZE_MB` | perfil: 256 | cuánto baja (b); máx 1024 | bajo |
| `CLANCY_FORK_ROOM_NET` | perfil: 1 | cuenta neta del lugar; `0` = la de 3.0 | medio: más reclaims, cada uno un posible tirón |
| `CLANCY_FORK_RELEASE` | perfil: 1 | soltar heaps vacíos (c) | bajo |
| `CLANCY_FORK_BENCH` | perfil: 1 | soltar benches de rayos ociosos (solo cuenta con `BENCH_SHARED=0`) | bajo |
| `CLANCY_FORK_BENCH_SHARED` | perfil: 1 | un bench de rayos para todos (`LEAPFROG3-BENCH.md`); `0` = uno por recorder | medio: sin probar en el juego |
| `CLANCY_FORK_BENCH_MB` | perfil: 128 | cuánto puede quedar del bench compartido; 32 a 1024 | bajo: chico, más bloques temporales |
| `CLANCY_FORK_SPARE` | perfil: 0 | `1`: 16 MiB de heaps vacíos en vez de 48 | medio: crear y soltar heaps en ciclo |
| `CLANCY_FORK_RESERVE_MB` | perfil: 192 | mínimo libre con ray tracing; `0` = upstream (64); máx 1024 | bajo |
| `CLANCY_FORK_RETURN` | perfil: 1 | `0`: margen y línea de upstream se suman | bajo |
| `CLANCY_FORK_COLD` | perfil: 1 | qué texturas de archivos van al lado: `1` sale el heap menos pedido y lo caliente vuelve primero a los huecos; `2` además lo frío de la placa hace lugar; `0` = upstream | medio: la señal es "pedido por el título", no "leído por la GPU"; `2` puede mandar al lado lo que se dibuja siempre |
| `CLANCY_FORK_COLD_MBPS` | perfil: 8 | tope de MiB por segundo que se mudan por eso (1–64) | bajo |
| `CLANCY_FORK_STREAM` | perfil: 1 | `0`: streaming como upstream | medio: texturas borrosas si baja de más |
| `CLANCY_FORK_RECLAIM` | perfil: 1 | `0`: el fork no pide reclaims; queda el de upstream, con 384 MiB libres | con 1: un tirón posible por reclaim |
| `CLANCY_FORK_OWNER` | perfil: 1 | orden de qué sale, y no traer lo que nadie usa; `0` = como 3.1 | bajo: hasta 20 s más antes de traer algo |
| `CLANCY_FORK_OWNER_BUFFERS` | perfil: 0 | `1`: buffers en el reclaim, de a 64 MiB | **medio**: el juego los escribe mientras tanto y Microsoft no lo documenta |
| `CLANCY_FORK_SLEEP` | perfil: 0 | `1`: texturas de render muertas duermen fuera de la placa | medio: algo negro si se lee sin avisar |
| `CLANCY_FORK_WATCH` | 1 | línea por minuto en el log | – |
| `CLANCY_FORK_PRESENT` | 1 | línea por minuto `leapfrog3: present:` (qué frena el cuadro; `LEAPFROG3-PRESENT.md`) | – |
| `CLANCY_FORK_PASS_TIMES` | 0 | `1`: tiempos de GPU por pase; `2`: por programa | bajo: solo para medir |
| `CLANCY_FORK_RT` | sin poner = como upstream | `min`: menos trabajo de rayos; `off`: sin trazas | medio: imagen; `off` arma otro pack la primera vez |
| `CLANCY_FORK_PERF` | 0 | `1`: niebla, estructuras de rayos y espejos en low; `2`: además GI, sombras, reflejos, partículas, agua y 75 % de gente y autos ([LEAPFROG3-COSTO.md](LEAPFROG3-COSTO.md)) | bajo: imagen; no escribe `settings.ini` |
| `CLANCY_FORK_GLASS_PREPASS` | 0 | `1`: prepase de vidrios en RX 6000 | **alto**: cuelgue del driver (TDR) |
| `CLANCY_FORK_FINAL_BLUR` | 0 | `1` *al hacer el pack*: shader final propio con blur | **alto**: imagen negra si falla; pide el launcher del fork y rehacer el pack |
| `CLANCY_FORK_XESS_RESUME` | 1 | `0`: XeSS FG vuelve de una pausa como en 3.1.3 | bajo |
| `CLANCY_FORK_TEST_PRESSURE_MB` | 0 | prueba de presión: MiB a tomar; máx 2048 | baja los fps mientras dura; **sacarla después** |
| `CLANCY_FORK_TEST_PRESSURE_AFTER_S`, `_HOLD_S` | 60, 90 | cuándo empieza y cuánto dura | – |
| `CLANCY_FORK_ALIAS_LOG` | 0 | `1`: escribe `logs\leapfrog3-pages.csv` (`LEAPFROG3-ALIAS.md`) | ninguno para la imagen: solo registra |
| `CLANCY_FORK_ALIAS_EVERY` | 150 | cada cuántos cuadros mira ese registro | – |
| `CLANCY_FORK_VRAM_WARN` | 600 | **del launcher**: MiB de otros programas desde los que avisa; `0` no avisa | – |
| `CLANCY_CARD_RECLAIM` | 1 (upstream) | `0` apaga el reclaim de RT y rayos | sin él, casi nada vuelve |

`CLANCY_FORK_VRAM_WARN` es la excepción: la lee el propio launcher de su entorno. Va con `setx CLANCY_FORK_VRAM_WARN 0` y reabriendo el launcher.

Otros cambios (commits aparte):
- `CLANCY_FSR_VERSION` (la manda el launcher) ahora se respeta en el nativo (`fsr.rs` `Context::of`, `asked_version`): `3` elige la 3.x más nueva.
- Nitidez por defecto 0.5 (como el motor normal) en vez de 0.2 (`sharpen.rs` `USUAL`, F1 `settings.rs`).

## Qué mirar en el log (`logs\native.log`)

Todas las líneas del fork empiezan con `leapfrog3:`.

- `leapfrog3: profile 8gb (auto): track=1, …; whatever the profile: watch=1, …, rt=(not set), …` — al arrancar: todos los valores, y `(the player's)` en
  lo que puso el jugador.
- `leapfrog3: card 0x1002 with 8176 MiB: track on (margin 300 MiB), squeeze on (256 MiB), release on, net room on` — al arrancar; dice si está activo.
- `leapfrog3: track: files' room N MiB (budget …, margin …, outside …, used …)` — al empezar y cada vez que el tope se mueve ≥ 128 MiB.
- `leapfrog3: squeeze: X MiB outside for 15 s, Y MiB free of the Z MiB needed: files' room 256 MiB lower until there is` (con la cuenta neta, el lugar de lo que está afuera cuenta como libre en Y)
- `leapfrog3: squeeze: room made in N s (…): moving textures into new memory and reclaiming`
- `leapfrog3: fetch_back now: …` — texturas a heaps nuevos.
- `PC renderer: N MiB still outside the card after textures moved: reclaimed residency for …` — (upstream) el reclaim corrió.
- `leapfrog3: squeeze: textures moved (…), X MiB still outside: room rises 64 MiB every 10 s`
- `leapfrog3: squeeze: over (A MiB outside before, B MiB now): next one in N s at the earliest` — si B < 128, funcionó.
- `leapfrog3: squeeze: no room after 45 s …` — no alcanzó con bajar el room de archivos (lo que ocupa es otra cosa).
- `leapfrog3: cold: the heap the title asked least of leaves the card first, …` — al arrancar (o `off (upstream chooses …)`).
- `leapfrog3: cold: level=1 s=60 beside_mib=… beside_hot_mib=… went_hot_mib=… cold_back_mib=… fro=…` — por minuto si hay algo al lado, también con
  `CLANCY_FORK_COLD=0`: cuánto de lo que está al lado pidió el título hace poco (`LEAPFROG3-CACHE.md`, §5).
- `leapfrog3: release: …`, `leapfrog3: bench: an idle ray-build bench of N MiB goes back …`
- `leapfrog3: XeSS FG memory: buffers … textures …` — cuánto pesa XeSS FG.
- `leapfrog3: FSR: version 3.1.x (id …) as CLANCY_FSR_VERSION=3 asks`.
- Las líneas de memoria de upstream: `… of … MiB on the card, … beside it (N MiB of the card's moved out by Windows)`.

## No hecho / documentado

- **Liberar texturas de render "surely over with"**: desde w2 pueden *dormir* (`LEAPFROG3-OWNER.md`, apagado). Lo que sigue es por qué no alcanzaba con sacarlas (`textures.rs` `put_behind`, `stale.rs`): upstream solo les baja
  la prioridad. Liberarlas de verdad mientras el título conserva el objeto exige recrearlas si el título las vuelve
  a leer (los `touch()` no cubren lecturas de shaders, `stale.rs`): un error es page fault / TDR. No implementado.
  Ojo: Windows expulsa primero lo de menor prioridad, así que parte de lo "moved out" pueden ser justamente esas, y
  `active_pageables()` ya no las re-trae: de eso se ocupa `CLANCY_FORK_OWNER`.
- **Reclaim por tandas de ~64 MiB**: `reclaim_pageables` evicta/re-residentea todo en lotes de 16 objetos sin saber
  cuáles están afuera; no se cambió. En su lugar el umbral bajó a `need()`.
- **Reserva CLOSEST 64 → 192 MiB con rayos**: hecha en la etapa 2 (`CLANCY_FORK_RESERVE_MB`, `LEAPFROG3-PREVENCION.md`). Con el margen de *track* (300)
  no se suma, manda el mayor: es la red si se apaga *track* o se baja el margen.
- **SPARE 48 → 16 MiB**: implementado pero apagado: con `LOW` = 32 MiB los heaps se crean por adelantado, y con
  menos spare que eso podrían crearse y soltarse en ciclo.
- **`strayed::take_reclaim` gasta su minuto de descanso aunque después no haya lugar**: se dejó como en upstream.
- **Doble resta en *track***: su objetivo también resta lo de afuera de un uso que lo incluye. Ahí es a propósito (deja lugar para que vuelva), pero
  hace más estricto a `fetch_back`. No se tocó: cambiaría la prevención, y el simulador no midió eso.
