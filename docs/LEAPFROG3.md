# larp-leapfrog 3 (3.1.4-leapfrog3.2)

Fork GPL de [Clancy](https://github.com/ka1qux/clancy-larp) **v3.1.4**, solo sobre el **motor nativo** (`native/`).
Objetivo: que en placas de 8 GB (probado contra el log de una RX 6600) Windows no deje memoria del juego
"moved out" en la RAM para siempre, y si lo hace, traerla de vuelta.

Rama `v3-314-int2`: la `v3-314-int` (3.1 sobre upstream v3.1.4; qué cambió y qué supuestos toca: `LEAPFROG3-UPSTREAM.md`) más las seis ramas
`w2`/`w3` (owner y sleep, bench compartido, registro de alias, línea `present:`, `PERF`, texturas frías).

**Nada de esto se probó todavía en el juego**: compila, pasan los tests sin GPU y el simulador. Para instalar y validar: `LEAPFROG3-INSTALAR.md`.

**3.2: por defecto solo queda prendido lo que baja topes o mide.** Todo lo que mueve memoria, se la pide de vuelta a Windows o cambia quién la tiene
(squeeze, reclaim del fork, bench compartido y su limpieza, texturas frías, streaming por budget, sleep) está en `0` en el perfil hasta la primera
prueba en una placa real, y se prende por su nombre con `=1`. Las tres recetas para probar por etapas están en `LEAPFROG3-INSTALAR.md`.
El interruptor del prepase de vidrios (`CLANCY_FORK_GLASS_PREPASS`) se quitó del código: en RX 6000 se saltea siempre, como en upstream.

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
| Soltar heaps vacíos | `card.rs` `press()` | Cuenta como "memoria corta" 2 s (como tras un rechazo de memoria): `space`/`field` sueltan sus heaps vacíos ya. `files_card.empties()` (los de archivos, incluido el de repuesto de 3.1.4) solo mientras dura un squeeze (`Act::empties`). |
| Bench de rayos ocioso | `structures.rs` `bench_tidy`, llamado en `recorder.rs` `begin` | Un bench de builds de rayos > 32 MiB sin uso y sin builds grandes en 20 s se suelta (por `no_longer`, respetando los cuadros en vuelo) aunque ese recorder no vuelva a construir. |

### Por qué bajar el room de archivos es seguro

En el motor viejo bajar los budgets del **título** colgaba el menú de pausa. Acá no se toca el título:
el room es el de Clancy para *sus* texturas de archivos (`Card::budget()` → `left_for_files`, `Fullness`,
`short`, y el `most` de `Files::trim()` para las "kept for later"). Es el mismo valor que ya baja upstream con
la opción del jugador `card_budget` (`limit::set_most`), que se aplica en caliente. Con el room más bajo:
1. `Files::trim()` suelta primero las texturas "kept for later" (las que hace más que nadie muestra),
2. `Fullness` pasa a *too full* antes: las texturas nuevas van "beside" (RAM, a propósito, elegidas por Clancy y no por Windows) y de las que ya están
   se muda un heap por vez. En upstream **no es LRU**: `Card::choose` elige el heap **menos lleno** (`min_by_key(used)`), sin mirar cuándo se usó cada textura;
   con `CLANCY_FORK_COLD=1` (perfil: 0 desde 3.2) sale el heap con menos MiB pedidos hace poco por el título (`LEAPFROG3-CACHE.md`),
3. con margen, `fetch_back`/reclaim traen lo que Windows sacó.
El reclaim de `hooks.rs` y `Room::step` comparan con el budget **real**, no con el tope; `fetch_back`, con el tope.

«N MiB go first when the card is full» en el log **no** son texturas de archivos: son texturas de **render** a las que `stale.rs` bajó la prioridad al
mínimo porque ya no son parte de la imagen (`limit::behind`).

### a) track — prevención (`CLANCY_FORK_TRACK`)
`objetivo = budget − margen(300 MiB) − afuera` (afuera solo si ≥ 64 MiB desde hace 5 s, y ≤ 256), piso `max(budget − 1280 MiB, budget/2)`.
Banda muerta ±32 MiB: baja de una si el objetivo cae > 32 MiB; sube como mucho 64 MiB cada 10 s.

### b) squeeze — hacer lugar (`CLANCY_FORK_SQUEEZE=1`; apagado por defecto desde 3.2)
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
Mientras afuera ≥ 64 MiB o durante el squeeze: `card::press()` (heaps vacíos de buffers).
`files_card.empties()` **solo durante un squeeze** (3.2): upstream 3.1.4 (`af613d28`, `Heap::goes`) guarda un heap vacío de repuesto por tipo cuando la
placa está llena, porque soltarlo y volver a pedirlo un cuarto de segundo después obligaba a Windows a sacar algo. Hasta 3.1 el fork lo deshacía en
cada mirada al budget con memoria afuera. Con `SQUEEZE=0` (el valor por defecto) el fork no llama nunca a `empties()`.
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
| `CLANCY_FORK_SQUEEZE` | perfil: **0** | `1`: hacer lugar (b): baja el room 256 MiB más y muda texturas | medio: sin probar en una placa |
| `CLANCY_FORK_SQUEEZE_MB` | perfil: 256 | cuánto baja (b), si `SQUEEZE=1`; máx 1024 | bajo |
| `CLANCY_FORK_ROOM_NET` | perfil: 1 | cuenta neta del lugar; `0` = la de 3.0 | medio: más reclaims, cada uno un posible tirón |
| `CLANCY_FORK_RELEASE` | perfil: 1 | soltar heaps vacíos de buffers (c); los de archivos solo en un squeeze | bajo |
| `CLANCY_FORK_BENCH` | perfil: **0** | `1`: soltar benches de rayos ociosos (solo cuenta con `BENCH_SHARED=0`) | bajo; sin probar en una placa |
| `CLANCY_FORK_BENCH_SHARED` | perfil: **0** | `1`: un bench de rayos para todos (`LEAPFROG3-BENCH.md`); `0` = uno por recorder, como upstream | medio: sin probar en el juego; dos listas con el mismo pedazo serían un cuelgue |
| `CLANCY_FORK_BENCH_MB` | perfil: 128 | cuánto puede quedar del bench compartido, si `BENCH_SHARED=1`; 32 a 1024 | bajo: chico, más bloques temporales |
| `CLANCY_FORK_SPARE` | perfil: 0 | `1`: 16 MiB de heaps vacíos en vez de 48 | medio: crear y soltar heaps en ciclo |
| `CLANCY_FORK_RESERVE_MB` | perfil: 192 | mínimo libre con ray tracing; `0` = upstream (64); máx 1024 | bajo |
| `CLANCY_FORK_RETURN` | perfil: 1 | `0`: margen y línea de upstream se suman | bajo |
| `CLANCY_FORK_COLD` | perfil: **0** | qué texturas de archivos van al lado: `1` sale el heap menos pedido y lo caliente vuelve primero a los huecos; `2` además lo frío de la placa hace lugar; `0` = upstream | medio: la señal es "pedido por el título", no "leído por la GPU"; `2` puede mandar al lado lo que se dibuja siempre |
| `CLANCY_FORK_COLD_MBPS` | perfil: 8 | tope de MiB por segundo que se mudan por eso (1–64) | bajo |
| `CLANCY_FORK_STREAM` | perfil: **0** | `1`: el streaming del título sigue al budget real (`LEAPFROG3-PREVENCION.md`); `0` = upstream | medio: texturas borrosas si baja de más; en los picos baja más lento que upstream |
| `CLANCY_FORK_RECLAIM` | perfil: **0** | `0`: el fork no pide reclaims; queda el de upstream, con 384 MiB libres. `1`: los pide el fork (squeeze, prueba del owner) y corren con la cuenta del fork | con 1: un tirón posible por reclaim (Evict + MakeResident con las colas quietas) |
| `CLANCY_FORK_OWNER` | perfil: 1 | contabilidad y prioridades: qué cuenta como afuera "que hace falta", prioridad máxima a lo que ligan niebla y sondas, orden dentro de un reclaim; `0` = como 3.1. No saca nada de la placa por sí solo (ver abajo) | bajo: hasta 20 s más antes de traer algo |
| `CLANCY_FORK_OWNER_BUFFERS` | perfil: 0 | `1`: buffers en el reclaim, de a 64 MiB | **medio**: el juego los escribe mientras tanto y Microsoft no lo documenta |
| `CLANCY_FORK_SLEEP` | perfil: 0 | `1`: texturas de render muertas duermen fuera de la placa | medio: algo negro si se lee sin avisar |
| `CLANCY_FORK_WATCH` | 1 | línea por minuto en el log | – |
| `CLANCY_FORK_PRESENT` | 1 | línea por minuto `leapfrog3: present:` (qué frena el cuadro; `LEAPFROG3-PRESENT.md`) | – |
| `CLANCY_FORK_PASS_TIMES` | 0 | `1`: tiempos de GPU por pase; `2`: por programa | bajo: solo para medir |
| `CLANCY_FORK_RT` | sin poner = como upstream | `min`: menos trabajo de rayos; `off`: sin trazas | medio: imagen; `off` arma otro pack la primera vez |
| `CLANCY_FORK_PERF` | 0 | `1`: niebla, estructuras de rayos y espejos en low; `2`: además GI, sombras, reflejos, partículas, agua y 75 % de gente y autos ([LEAPFROG3-COSTO.md](LEAPFROG3-COSTO.md)) | bajo: imagen; no escribe `settings.ini` |
| `CLANCY_FORK_FINAL_BLUR` | 0 | `1` *al hacer el pack*: shader final propio con blur | **alto**: imagen negra si falla; pide el launcher del fork y rehacer el pack |
| `CLANCY_FORK_XESS_RESUME` | **0** | `1`: XeSS FG vuelve de una pausa desde el segundo cuadro, como el motor normal; `0` = como upstream | bajo; nunca visto en una placa |
| `CLANCY_FORK_TEST_PRESSURE_MB` | 0 (apagada) | prueba de presión: MiB a tomar; **384 la primera vez**, 768 la completa; tope duro 2048 | baja los fps mientras dura; **no es para la primera sesión**; **sacarla después** |
| `CLANCY_FORK_TEST_PRESSURE_AFTER_S`, `_HOLD_S` | 60, 90 | cuándo empieza y cuánto dura | – |
| `CLANCY_FORK_ALIAS_LOG` | 0 | `1`: escribe `logs\leapfrog3-pages.csv` (`LEAPFROG3-ALIAS.md`) | ninguno para la imagen: solo registra |
| `CLANCY_FORK_ALIAS_EVERY` | 150 | cada cuántos cuadros mira ese registro | – |
| `CLANCY_FORK_VRAM_WARN` | 600 | **del launcher**: MiB de otros programas desde los que avisa; `0` no avisa | – |
| `CLANCY_CARD_RECLAIM` | 1 (upstream) | `0` apaga el reclaim de RT y rayos | sin él, casi nada vuelve |

`CLANCY_FORK_VRAM_WARN` es la excepción: la lee el propio launcher de su entorno. Va con `setx CLANCY_FORK_VRAM_WARN 0` y reabriendo el launcher.

### Qué queda prendido por defecto en el perfil `8gb` (3.2)

`TRACK=1`, `MARGIN_MB=300`, `ROOM_NET=1`, `RELEASE=1`, `RESERVE_MB=192`, `RETURN=1`, `OWNER=1`, y fuera del perfil `WATCH=1` y `PRESENT=1` (líneas de log).
Un test (`fork_profile.rs`, `unasked_the_profile_only_lowers_limits_and_measures`) falla si alguien prende otro sin anotarlo ahí.

MEDIDO en el código, **con `RECLAIM=0` y `SQUEEZE=0` `OWNER` no retira nada de la placa**:
- `Owner::look`/`plans` son cuentas: restan de «afuera» las texturas de render muertas antes de dárselo a `fork_room` y a `fetch_back`, y escriben la línea `owner:`.
- Su «prueba» (pedir un reclaim para ver si lo de afuera hacía falta) está detrás de `fork_owner::reclaim_on()`: con `RECLAIM=0` no se pide.
- `is_vital` marca lo que ligan dos programas (niebla, sondas) con prioridad de residencia **máxima** (`SetResidencyPriority`): es un pedido de que *no* salgan.
- `dead_to_go` solo lo lee `fork_sleep`, que pide `SLEEP=1`.
- Lo único que saca y vuelve a traer memoria (`Evict` + `MakeResident`) es el reclaim de upstream, que con `RECLAIM=0` corre como en upstream: con 384 MiB libres.
INFERIDO: al restar las muertas, `fetch_back` y ese reclaim corren *menos* seguido que en upstream, no más.

### Con `CLANCY_FORK=0`: qué sigue distinto de upstream 3.1.4

`CLANCY_FORK=0` (o `CLANCY_FORK_PROFILE=off`, o una placa que no es AMD de menos de 10 GB) apaga todo lo que dice «perfil» en la tabla. MEDIDO en el
diff contra `v3.1.4` (`git diff be58bbea -- native`), esto **no** depende de ese interruptor:

| Qué | Dónde | Cómo se apaga |
|---|---|---|
| Nitidez por defecto 0.5 en vez de 0.2 | `sharpen.rs` `USUAL`, F1 `settings.rs` | elegir 0.2 en F1 |
| `CLANCY_FSR_VERSION` se respeta en el nativo (`3` elige la 3.x más nueva) | `fsr.rs` | no mandarla (launcher: «la más reciente») |
| Línea por minuto `leapfrog3: watch:` | `fork_watch.rs` | `CLANCY_FORK_WATCH=0` |
| Línea por minuto `leapfrog3: present:` | `fork_present.rs` | `CLANCY_FORK_PRESENT=0` |
| Línea por minuto `leapfrog3: cold:` si hay texturas al lado (solo cuenta) | `fork_cold.rs` | `CLANCY_FORK_WATCH=0` |
| Líneas al arrancar: `profile …`, `card …`, `XeSS FG goes on …`, `XeSS FG memory …` | – | no se apagan |
| «Afuera» (`strayed::bytes`) cuenta desde el mínimo que duró 4 miradas, no desde el mínimo de una sola | `strayed.rs` `outside` | no se apaga |
| El reclaim de upstream: no toca lo que muestra la ventana, espera a que la cola de la ventana y el mapper terminen (200 ms; si no, se saltea), trae primero heaps de rayos, y reintenta `MakeResident` hasta 200 veces cada 5 ms si falla (después no hay más reclaims) | `hooks.rs`, `screen.rs`, `mapper.rs`, `strayed.rs`, `textures.rs` | `CLANCY_CARD_RECLAIM=0` (de upstream) apaga el reclaim entero |
| Las texturas anotan cuándo las pidió alguien (`touch`, `keep`) | `files.rs`, `stale.rs`, `textures.rs` | no se apaga; solo anota |
| `CLANCY_FORK_RT`, `CLANCY_FORK_PERF`, `CLANCY_FORK_PASS_TIMES`, `CLANCY_FORK_SPARE`, `CLANCY_FORK_ALIAS_LOG`, `CLANCY_FORK_TEST_PRESSURE_MB`, `CLANCY_FORK_XESS_RESUME`, `CLANCY_FORK_FINAL_BLUR` | – | apagados si no se ponen; funcionan con cualquier perfil |
| Launcher del fork: aviso de memoria de la placa usada por otros programas, y pasa `CLANCY_FORK_FINAL_BLUR` al armar el pack | `apps/clancy-launcher` | `setx CLANCY_FORK_VRAM_WARN 0`; o usar el launcher oficial |

Lo que **vuelve a ser** como upstream con `CLANCY_FORK=0`: el room de archivos, `fetch_back` (192 / 384 MiB), el cuarto del reclaim (384 MiB), la reserva,
el streaming, qué heap sale (`choose`), el bench de rayos por recorder, y `press`/`empties`. El prepase de vidrios es el de upstream con cualquier valor.

## Qué mirar en el log (`logs\native.log`)

Todas las líneas del fork empiezan con `leapfrog3:`.

- `leapfrog3: profile 8gb (auto): track=1, …; whatever the profile: watch=1, …, rt=(not set), …` — al arrancar: todos los valores, y `(the player's)` en
  lo que puso el jugador.
- `leapfrog3: card 0x1002 with 8176 MiB: track on (margin 300 MiB), squeeze off (256 MiB), release on, net room on` — al arrancar; dice si está activo
  (`squeeze on` solo con `CLANCY_FORK_SQUEEZE=1`).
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
