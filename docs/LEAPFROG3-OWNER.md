# larp-leapfrog 3: un solo dueño del budget, y texturas muertas que duermen

Cada afirmación va marcada: **MEDIDO** (log o corrida), **INFERIDO** (código o documentación) o **SUPUESTO**. Nada de esto se probó en el juego.

| Pieza | Dónde | Estado |
|---|---|---|
| Orden de qué sale, y qué no hace falta traer | `render/fork_owner.rs` (`CLANCY_FORK_OWNER`) | prendido con el perfil `8gb`. Desde 3.2 `CLANCY_FORK_RECLAIM` está en `0`: el owner cuenta y da prioridades, pero no pide reclaims (ni su «prueba») sin `CLANCY_FORK_RECLAIM=1` |
| Dormir texturas de render muertas | `render/fork_sleep.rs` (`CLANCY_FORK_SLEEP`) | implementado, **apagado** |
| Buffers (`space.rs`) en el reclaim | `Space::fork_pageables` (`CLANCY_FORK_OWNER_BUFFERS`) | implementado, **apagado** |
| Reclaim con todas las colas quietas | `hooks.rs`, `screen.rs` `fork_at_rest`, `mapper.rs` `fork_through` | siempre (también el de upstream) |

## 1. El dueño

**Orden**: texturas de render muertas → de archivos guardadas «para después» → de archivos en la placa → benches ociosos y heaps vacíos.
Los render targets en uso y las estructuras de rayos no tienen clase: no pueden salir. `plan()` reparte lo que falta, y la clase siguiente empieza cuando
la anterior no tiene más. Quién lo ejecuta:
1. las muertas: `sleep`, si está prendido; si no, Windows, porque tienen prioridad mínima;
2. y 3. el tope de las texturas de archivos (`fork_room`): `Files::trim` suelta primero las guardadas;
4. `card::press()` y el bench ocioso, **como en 3.1: apenas hay memoria afuera, sin esperar su turno**. Soltar algo vacío no cuesta nada; hacerlo esperar sería peor.

**Qué no hace falta traer.** INFERIDO: Windows saca primero lo de prioridad mínima. De lo que está afuera se descuentan tantas muertas como haya habido *como
mínimo* desde que salió algo. Si alcanza para todo, no hay squeeze.

**Esa suposición es floja, y por eso se prueba sola.** MEDIDO en el log: a los 58 min había 358 MiB afuera y solo 117 de muertas, o sea que al menos 241 no lo eran
en ese momento (pudieron serlo al salir). A los 20 s de descontar todo, el dueño corre un reclaim igual: si bajan ≥ 64 MiB, deja de descontar por el resto de la
sesión. Si no baja nada, no se repite por 20 min, salvo que salgan 64 MiB más. Con la prueba a los 120 s, el simulador daba P60 = 78 % en vez de 64 % cuando la
suposición es falsa.

### Lo que nunca sale
MEDIDO (rama `v3-313-w3-costo`): al pasar de 256 a 431 MiB afuera, dos despachos pasan de ~2 ms a 18–25 y 12–13: `6697dff15287e544`
(`GatherRaymarchedLocalLightsClassified16`, niebla) y `39f0e9aeb156a61c` (`CS_ScreenProbes_ActivateRays`, GI).
Los recursos que ligan no están escritos en el código: son entradas de tablas del juego. Se averiguan jugando: cada 600 cuadros, cuando corre uno de los dos,
las texturas de render de las entradas que nombra quedan marcadas (`Tex::vital`): prioridad máxima, primeras en el reclaim, nunca muertas ni dormidas. El log dice
el tamaño y formato de cada una. **No cubre**: buffers sueltos, texturas de archivos ni lo que el programa busque por número. Las estructuras de rayos ya tenían
prioridad máxima (`field.rs:190`) y van segundas en el reclaim.

**Otra explicación, a mirar primero (INFERIDO).** `PERF_PLAN.md:69-81` dice que esos dos programas no entran en los registros y vuelcan a *scratch* (2,3 KB
por hilo la niebla, 3,6 las sondas; las sondas esperan 500–950 ciclos en cada una de 9831 lecturas). El scratch lo reserva el **driver**, no Direct3D: si Windows lo saca, son
justo ellos los que se frenan, y nada nuestro puede darle prioridad ni traerlo. Esos datos son de una RX 7000: falta verlos en RDNA2. Si es eso, sirven
no llegar a 431 MiB afuera, o una variante de esos programas que no vuelque.

### Buffers en el reclaim: por qué está apagado
- Con Resizable BAR los heaps están mapeados y los hilos del juego los escriben cuando quieren, aunque las colas estén quietas. La documentación de `Evict`,
  la de residencia y la de *GPU upload heaps* no dicen si se puede escribir un heap mientras está afuera. INFERIDO: sí, porque Windows ya lo hace solo al sacarlos.
- Sin Resizable BAR se escriben por una cola de copias (`carry.rs`) que nadie espera ahí: excluidos siempre.
- Con `CLANCY_FORK_OWNER_BUFFERS=1` van 64 MiB por reclaim, rotando. `sleep_tests::what_the_processor_writes_meanwhile_is_not_lost` lo ejercita.

## 2. Dormir

Orden (`fork_sleep.rs`): sale de los libros → se anulan sus vistas y se anotan como «no nacidas» → la placa termina **toda lista empezada antes** (`Lists::through`, no
una cuenta de cuadros) y nadie tiene su `Arc` → `Evict`. Despertar: `MakeResident` (vuelve cuando está) → libros → vistas.
Lo que lo hace seguro: **sin `Arc` no hay forma de nombrar la textura, y sin vista no hay forma de leerla**. Una lectura que nadie avisa da negro, no un page fault.

Duerme solo lo que cumple todo (`suits`): muerta según `stale.rs`, ≥ 1800 cuadros sin escribirse y ≥ 600 sin que nadie la pida, plana, dibujada por el juego,
≥ 640×360, no cuadrada, ≥ 2 MiB. Excluidas: profundidad, `twins`, las que lee el procesador del título, las que mostró la ventana, las «vitales». Los historiales de
TAA/FSR/XeSS/FG se escriben o piden en cada cuadro, así que no cumplen la edad; las copias que usa la generación de cuadros son texturas nuestras y no pasan por acá.
Topes: 128 MiB por minuto, 2 por vez; con más de 6 despertares en un minuto se apaga solo. Si `MakeResident` falla 200 veces (1 s), se descarta esa textura y se apaga.

### Auditoría: caminos por los que el motor llega a una textura de render

| Camino | Dónde | Qué pasa si duerme |
|---|---|---|
| La pide para dibujar, copiar, barreras | `Textures::get`, `Textures::of` (`textures.rs`) | despierta ahí, antes de volver |
| Render target / profundidad | `targets.rs:151` → `of` | despierta |
| Copias y visitas | `transfer.rs:383, 542, 750` → `get` / `of` | despierta |
| `Renderer::texture`, `draws` | `recorder.rs:313, 326` → `get` | despierta |
| Upscalers y ray reconstruction | `dlss.rs:629-642`, `rr.rs:439` → `get` | despierta |
| Exposición, hojas de depuración | `estimate.rs:355, 564` → `get`; `sheet.rs` → `all()` | despierta; `all()` no la lista |
| La ventana y la generación de cuadros | `screen.rs:258` → `get` | despierta; y si alguna vez se mostró, no duerme |
| Vista que un programa nombra por su tabla | `recorder.rs` `bring`, desde `words`, `run`, `run_many` | despierta antes de copiar la vista |
| Vista nueva en un lugar persistente | `views.rs` `own` → `Textures::fitting` | queda «no nacida»; despierta al leerse o al fin del cuadro. **No** ahí: ese hilo tiene tomado el lugar y sería un abrazo mortal |
| Vista de un solo dibujo (anillo) | `views.rs` `own`, rama del anillo | despierta |
| Copias de vistas en el anillo | `Recorder::copies` | se olvidan al empezar cada lista (`went`); las de listas ya abiertas se esperan |
| **Lectura por número salido de datos del juego (bindless)** | nadie se entera | vista nula: **negro** hasta que otro camino la despierte |
| Lista en vuelo | – | `through()` la espera |
| El título suelta el objeto | `Textures::let_go` | se libera sin despertar |
| Punteros crudos (`layouts.rs` `Change`, `transfer.rs` `Spot`) | dentro de una lista | los cubren `Arc` y `through()` |

MEDIDO en el CI (WARP, `render/sleep_tests.rs`): `Evict` baja `CurrentUsage` de 64 a 0 MiB y `MakeResident` devuelve los bytes intactos; el ciclo entero (anular vistas,
esperar, sacar, despertar por slot, por `of`, soltar dormida) funciona con vistas de verdad. WARP no es un driver de AMD: en la RX 6600 falta correrlo. Los enganches de
`recorder.rs` (`bring`, `words`) se compilan pero ninguna prueba del CI pasa por ellos.

No encontré un camino de lectura que se escape de las dos redes para las texturas que cumplen `suits`. Es lectura de código, no una prueba.

## 3. Hallazgos de la auditoría de `v3-313-int`

| # | Verificado | Qué se hizo |
|---|---|---|
| 1 | **Cierto.** La cola de la ventana lee la imagen del motor (`screen.rs`, `show`: `picture.resource` en la lista de `front.queue`) y `with_idle` no la espera | El reclaim toma la pantalla con `try_lock`, espera su cola (200 ms) y la del mapper (200 ms); si no llegan, no corre. Además excluye lo que la ventana mostró. XeSS y Streamline solo reciben copias (`xess.rs` `copies.depth`/`vectors`, `plain`; `streamline.rs` `inputs.copies`). Por eso `CLANCY_FORK_RECLAIM` queda en 1; `0` lo apaga |
| 1b | Agregado | Si `MakeResident` fallaba, upstream lo intentaba una vez más y seguía con la memoria afuera. Ahora insiste 1 s por objeto y no reclama nunca más. **Queda**: si ni así vuelve, la placa puede leer algo que no está |
| 2 | **Cierto** (`strayed.rs`, `outside`) | El mínimo tiene que durar 4 lecturas (12 s). **No decae con el tiempo**, a propósito: una democión real dura media hora y desaparecería. «Afuera» se cree solo si la placa estaba a ≤ 128 MiB del budget en los 30 s anteriores (`Room::believes`). La resta en el tope: ≤ 256 MiB y tras 5 s |
| 3 | **Cierto** | Lugar sostenido 5 s; `fetch_now` ya no pisa `Over`; ≤ 256 MiB por vez (`FETCHES`). Toca `files_card.rs` (`budget`, `fetch_now`, `next_moves`, `fetched`), no `choose` |
| 4 | **Cierto** | `saturating_mul`; `fits_if`/`need_if` se prueban con el fork activo |
| 5 | **Cierto**, con un matiz | Las que WARP puede correr (`files_card`, `textures`, `strayed`, `submit`, `mapper`, `field`, copias y 3 de `hooks`) ahora son obligatorias, una por vez. **La mayoría de `recorder`, `structures` y `views` no**: WARP no hace buffers de 4 GiB. MEDIDO: con un hilo fallan ~32; en paralelo «pasan». MEDIDO también: en esa corrida ya no hay dispositivo (las de `sleep_tests`, que lo exigen, fallan ahí), así que salen sin probar nada. Hacen falta en una placa real |

## Log

- `leapfrog3: owner: N MiB short; outside: X MiB nobody needs, Y MiB to bring back; goes first: …` — como mucho una por minuto.
- `leapfrog3: owner: N MiB outside are taken for textures nobody needs: put to the test by a reclaim`, y después `a reclaim brought nothing back …` (la suposición
  aguantó) o `a reclaim brought memory back …` (era falsa).
- `leapfrog3: owner: asked back: what never goes … MiB in …, ray heaps …, render textures …, buffer heaps …` — qué se pidió traer, por clase.
- `leapfrog3: owner: never goes: a texture of WxHxD, format F, N KiB` — lo que ligan los dos programas de arriba.
- `leapfrog3: sleep: on: …`, `… more with N MiB sleep: …`, `one of N MiB woke in … ms`, `off for the rest of this session: …`.

## Probarlo en la placa real

1. Tests (Windows, Rust, el repo): `cargo test --manifest-path native/Cargo.toml -p clancy-native-pc --lib -- render::sleep_tests --test-threads=1 --nocapture`.
   `what_is_put_away_leaves_the_card_and_comes_back_as_it_was` comprueba que `Evict` baja `CurrentUsage` y que `MakeResident` conserva el contenido.
2. La prueba de presión de 7 minutos, sin `sleep`. **Ojo**: `pressure_report.py` pide afuera < 64 MiB; si lo que quedó afuera son muertas dirá `NO PASA` sin que
   falte nada. La línea `owner:` lo aclara.
3. Recién después, la misma con `CLANCY_FORK_SLEEP=1`. Mirar si algo se ve negro.

## Simulador (T11 de `LEAPFROG3-SIM.md`)

| Supuesto (reclaim 50 % / 100 %) | | P30 | P60 | P120 | min con ≥ 128 MiB que hacen falta, p50 |
|---|---|---|---|---|---|
| salen primero las muertas | 3.1 | 51 / 48 % | 79 / 77 % | 94 / 93 % | 14 / 5 |
| | + owner | 52 / 49 % | 80 / 78 % | 95 / 94 % | 10 / 5 |
| | + owner + sleep | 41 / 36 % | 68 / 62 % | 89 / 84 % | 36 / 5 |
| no sale ninguna muerta | 3.1 | 47 / 37 % | 73 / 58 % | 92 / 83 % | 82 / 7 |
| | + owner | 49 / 41 % | 75 / 64 % | 93 / 88 % | 82 / 7 |
| | + owner + sleep | 41 / 35 % | 67 / 60 % | 89 / 82 % | 70 / 6 |

- **El dueño solo casi no mueve la aguja**: menos squeezes en vano, y 1–6 puntos *peor* en P60 mientras prueba su suposición.
- **`sleep` baja P60 unos 11–16 puntos** contra el dueño solo si salen primero las muertas, 4–8 si no. Pero si salían primero las muertas y el reclaim alcanza la
  mitad, los minutos con algo necesario afuera suben de 10 a 36: dormidas ya no hacen de colchón, y lo que Windows saca pasa a ser lo que se usa.
- La mitad que puede dormir y los cero despertares son SUPUESTOS.
