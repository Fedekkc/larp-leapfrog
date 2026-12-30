# larp-leapfrog 3: un solo dueño del budget, y las texturas muertas que duermen (upstream 3.1.8)

Cada afirmación va marcada: **MEDIDO** (log o corrida), **INFERIDO** (código o documentación) o **SUPUESTO**. Nada de esto se probó en el juego.

**3.3**: dormir ya no es del fork. Upstream 3.1.8 lo hace a su manera (`render/asleep.rs`) y `CLANCY_FORK_SLEEP` se quitó entero; del nuestro quedaron las
salvaguardas (`render/fork_beds.rs`). La sección 2 describe el camino de upstream y qué le agrega el fork.

| Pieza | Dónde | Estado |
|---|---|---|
| Orden de qué sale, y qué no hace falta traer | `render/fork_owner.rs` (`CLANCY_FORK_OWNER`) | prendido con el perfil `8gb`. Desde 3.2 `CLANCY_FORK_RECLAIM` está en `0`: el owner cuenta y da prioridades, pero no pide reclaims (ni su «prueba») sin `CLANCY_FORK_RECLAIM=1` |
| Dormir texturas de render muertas | **upstream**: `render/asleep.rs`, `textures.rs`, `views.rs` (`CLANCY_NATIVE_PICTURES_SLEEP`) | **prendido** en placas de ≤ 9 GiB (3.1.8) |
| Salvaguardas sobre eso | `render/fork_beds.rs` | con el fork activo (`CLANCY_FORK=0` las saca) |
| Buffers (`space.rs`) y texturas de archivos en el reclaim | **upstream 3.1.9**: `Space::pageables`, `Card::pageables` | **prendido** con el reclaim. Lo nuestro (`Space::fork_pageables`, `CLANCY_FORK_OWNER_BUFFERS`) se quitó |
| Reclaim con todas las colas quietas | `hooks.rs`, `screen.rs` `fork_at_rest`, `mapper.rs` `fork_held`, `files_card.rs` `fork_quiet` | siempre (también el de upstream) |

## 1. El dueño

**Orden**: texturas de render muertas → de archivos guardadas «para después» → de archivos en la placa → benches ociosos y heaps vacíos.
Los render targets en uso y las estructuras de rayos no tienen clase: no pueden salir. `plan()` reparte lo que falta, y la clase siguiente empieza cuando
la anterior no tiene más. Quién lo ejecuta:
1. las muertas: upstream las duerme (3.1.8) mientras la placa está corta; las que no puede dormir, Windows, porque tienen prioridad mínima;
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
las texturas de render de las entradas que nombra quedan marcadas (`Tex::vital`): prioridad máxima, primeras en el reclaim, nunca muertas ni dormidas (`fork_beds::stays`). El log dice
el tamaño y formato de cada una. **No cubre**: buffers sueltos, texturas de archivos ni lo que el programa busque por número. Las estructuras de rayos ya tenían
prioridad máxima (`field.rs:190`) y van segundas en el reclaim.

**Otra explicación, a mirar primero (INFERIDO).** `PERF_PLAN.md:69-81` dice que esos dos programas no entran en los registros y vuelcan a *scratch* (2,3 KB
por hilo la niebla, 3,6 las sondas; las sondas esperan 500–950 ciclos en cada una de 9831 lecturas). El scratch lo reserva el **driver**, no Direct3D: si Windows lo saca, son
justo ellos los que se frenan, y nada nuestro puede darle prioridad ni traerlo. Esos datos son de una RX 7000: falta verlos en RDNA2. Si es eso, sirven
no llegar a 431 MiB afuera, o una variante de esos programas que no vuelque.

### Buffers en el reclaim: por qué estaba apagado, y qué pasó con 3.1.9
- Con Resizable BAR los heaps están mapeados y los hilos del juego los escriben cuando quieren, aunque las colas estén quietas. La documentación de `Evict`,
  la de residencia y la de *GPU upload heaps* no dicen si se puede escribir un heap mientras está afuera. INFERIDO: sí, porque Windows ya lo hace solo al sacarlos.
- Sin Resizable BAR se escriben por una cola de copias (`carry.rs`) que nadie espera ahí: excluidos siempre.
- **3.1.9**: upstream los metió al reclaim, **todos** (no 64 MiB rotando) y sin ninguna precaución sobre las escrituras de la CPU ni sobre la cola
  de copias de «sin Resizable BAR» (`Space::pageables` incluye también los heaps `DEFAULT`). Como gana upstream, `CLANCY_FORK_OWNER_BUFFERS` y
  `Space::fork_pageables` se quitaron. Lo que el fork le agrega: la cola que mapea memoria queda **frenada** durante el reclaim
  (`Mapper::fork_held`), la de texturas de archivos también (`Card::fork_quiet`), y **sin Resizable BAR los heaps de buffers siguen sin entrar**
  (`Space::fork_by_copies`: ahí las escrituras van por la cola de `carry.rs`, que nadie espera). Las escrituras por el mapeo siguen sin poder frenarse: riesgo aceptado de upstream, INFERIDO bajo (primera
  viñeta). Detalle en `LEAPFROG3-UPSTREAM.md`, «v3.1.9».

## 2. Dormir (upstream 3.1.8) y lo que el fork le agrega

`R` = `native/crates/clancy-native-pc/src/render`, líneas de `v3-318-int` (3.1.9 no tocó `asleep.rs`, `textures.rs` ni `views.rs`: siguen valiendo). MEDIDO en el código salvo donde dice otra cosa.

**El camino de upstream** (`R/asleep.rs`, una textura por vez, al final de cada cuadro):
1. Condición (`:68`): placa ≤ 9 GiB, `card::short()` (menos de 768 MiB libres; sigue hasta que haya 1024), el mundo dibujándose, y el interruptor.
2. Elige **la más grande** de las muertas que cumplen (`R/textures.rs:653`): muerta según `stale.rs`, 2D, sin multisample, sin gemelas, ≥ 1 MiB,
   dibujable, no leída en el lugar por el procesador del título.
3. Crea una textura igual en RAM visible para la placa (`stand_beside`, `:679`) y copia la original ahí (`CopyResource` en una lista propia).
4. Ocho cuadros después (`sleeps`, `:705`): la original **sale de los libros** y las vistas de lectura persistentes pasan a mostrar la copia
   (`Views::rests`, `R/views.rs:1351`). Las de escritura (UAV) persistentes quedan mostrando nada, anotadas como «no nacidas».
5. Seis cuadros después (`off_the_card`, `:769`), si nadie la escribió: `Evict`.
6. Despierta cuando alguien la va a **escribir** (`awake`, `:743`, desde `Textures::of`): `MakeResident`, libros, y `Views::born` devuelve las vistas a
   la original. Leerla no la despierta: se lee la copia.

Contra nuestro `fork_sleep` (retirado): no anula vistas de lectura, así que **no hay lectura que pueda dar negro**; a cambio lo dormido se lee de RAM
por el bus, y ocupa RAM. No tiene tope por minuto (el nuestro: 128 MiB) ni pide que nadie la haya pedido en 600 cuadros.

**Lo que agrega el fork** (`R/fork_beds.rs`; cada uno es una línea en el código de upstream):

| Salvaguarda | Enganche | Por qué |
|---|---|---|
| No duerme lo que la ventana mostró alguna vez, ni lo `vital` | `fork_beds::stays` en `over_with` (`R/textures.rs:664`) | la cola de la ventana (y XeSS/FSR/FG por ella) no es del motor: puede leer mientras las del motor descansan. Hallazgo 1 de la auditoría |
| El `Evict` espera a que la placa termine toda lista empezada antes de dar vuelta las vistas | `fork_beds::ready` en `off_the_card` (`:779`), con `Lists::through` (`R/recorder.rs:278`) | seis cuadros es una cuenta; `through` es la pregunta. Si no se cumple, la textura queda en la placa **y** en RAM hasta que sí (`asleep_wait_mib`) |
| Más de 6 despertares en un minuto: no duerme ninguna por 10 minutos, y a la tercera vez ninguna más en la sesión | `fork_beds::woke` en `awake` (`:763`), `fork_beds::off` en `R/asleep.rs:68` | si despiertan seguido, lo «muerto» no lo estaba, y cada vuelta es una copia de pantalla y un `MakeResident` en el hilo que dibuja. No es definitivo a la primera porque abrir el mapa o un menú despierta varias juntas sin que sea un problema (SUPUESTO: no se vio en el juego) |
| Contadores | `Textures::fork_asleep` (`:734`), `fork_beds::COUNTS` → línea `watch:` | upstream solo dice totales en su línea de texturas |

No se agregó: esperar la cola de la ventana y el mapper antes de cada `Evict` (se hace en el reclaim, una vez por minuto; acá sería una vez cada nueve
cuadros), ni reintentar `MakeResident` (si falla, upstream descarta la textura y hace otra: se pierde una imagen que se iba a pisar, no la placa).

### Auditoría: caminos por los que el motor llega a una textura de render que duerme

| Camino | Dónde | Qué pasa si duerme |
|---|---|---|
| La pide para escribir: dibujar, computar, copiar hacia ella | `Textures::of` (`textures.rs`) | despierta ahí (`awake`), antes de volver |
| Render target / profundidad | `targets.rs` → `of` | despierta |
| Copia **desde** ella | `transfer.rs:750` → `get`, y si no está, `Views::stand_in_for` | lee la copia en RAM; no despierta |
| `Renderer::texture(objeto, false)`, barreras | `recorder.rs` → `get` | no la encuentra: como una textura con la que todavía no se hizo nada |
| La ventana y la generación de cuadros | `screen.rs` → `get` | no duerme si alguna vez se mostró (**fork**); si no, no la encuentra |
| Vista de lectura nueva, persistente o de un draw | `views.rs` `own` (`:1624`) | muestra la copia en RAM |
| Vista de escritura (UAV) de un draw | `views.rs` `own` → `of` | despierta |
| Vista de escritura persistente | `views.rs` `rests` → `own` | muestra nada y queda «no nacida» hasta que algo la despierte: lo que se escriba por ahí **se pierde** (no es un acceso inválido) |
| Lectura por número salido de datos del juego (bindless) | nadie se entera | lee la copia: **bien** (con el nuestro era negro) |
| Lista en vuelo que la lee | – | 6 cuadros (upstream) **y** `through()` (fork) |
| El título suelta el objeto | `Textures::let_go` | se libera sin despertar |
| El reclaim | `split_pageables` recorre los libros | no la ve: ni la trae ni le toca la prioridad |

Lo que queda sin red (INFERIDO): la vista de escritura persistente. Si un compute escribe una textura «muerta» por un slot que el motor no vuelve a
escribir, upstream no se entera, la textura no despierta y esa escritura va a ninguna parte. Es una imagen mal, no un cuelgue; el freno de despertares
no lo detecta. Señal en el log: ninguna. Si algo se ve congelado o negro solo con 3.1.8: `CLANCY_NATIVE_PICTURES_SLEEP=0`.

MEDIDO antes, en el CI con WARP y nuestro `sleep_tests.rs` (ya borrado): `Evict` baja `CurrentUsage` de 64 a 0 MiB y `MakeResident` devuelve los bytes
intactos. Eso vale para el camino de upstream también, pero **el camino de upstream no tiene ningún test** (ni de ellos ni nuestro): las salvaguardas
tienen dos tests de lógica (`fork_beds::tests`), sin placa. En la RX 6600 falta correrlo.

## 3. Hallazgos de la auditoría de `v3-313-int`

| # | Verificado | Qué se hizo |
|---|---|---|
| 1 | **Cierto.** La cola de la ventana lee la imagen del motor (`screen.rs`, `show`: `picture.resource` en la lista de `front.queue`) y `with_idle` no la espera | El reclaim toma la pantalla con `try_lock`, espera su cola (200 ms) y la del mapper (200 ms); si no llegan, no corre. Además excluye lo que la ventana mostró. XeSS y Streamline solo reciben copias (`xess.rs` `copies.depth`/`vectors`, `plain`; `streamline.rs` `inputs.copies`). Por eso `CLANCY_FORK_RECLAIM` queda en 1; `0` lo apaga |
| 1b | Agregado | Si `MakeResident` fallaba, upstream lo intentaba una vez más y seguía con la memoria afuera. Ahora insiste 1 s por objeto y no reclama nunca más. **Queda**: si ni así vuelve, la placa puede leer algo que no está |
| 2 | **Cierto** (`strayed.rs`, `outside`) | El mínimo tiene que durar 4 lecturas (12 s). **No decae con el tiempo**, a propósito: una democión real dura media hora y desaparecería. «Afuera» se cree solo si la placa estaba a ≤ 128 MiB del budget en los 30 s anteriores (`Room::believes`). La resta en el tope: ≤ 256 MiB y tras 5 s |
| 3 | **Cierto** | Lugar sostenido 5 s; `fetch_now` ya no pisa `Over`; ≤ 256 MiB por vez (`FETCHES`). Toca `files_card.rs` (`budget`, `fetch_now`, `next_moves`, `fetched`), no `choose` |
| 4 | **Cierto** | `saturating_mul`; `fits_if`/`need_if` se prueban con el fork activo |
| 5 | **Cierto**, con un matiz | Las que WARP puede correr (`files_card`, `textures`, `strayed`, `submit`, `mapper`, `field`, copias y 3 de `hooks`) ahora son obligatorias, una por vez. **La mayoría de `recorder`, `structures` y `views` no**: WARP no hace buffers de 4 GiB. MEDIDO: con un hilo fallan ~32; en paralelo «pasan». MEDIDO también: en esa corrida ya no hay dispositivo (las de `sleep_tests`, que lo exigían y se borraron en 3.3, fallaban ahí), así que salen sin probar nada. Hacen falta en una placa real |

## Log

- `leapfrog3: owner: N MiB short; outside: X MiB nobody needs, Y MiB to bring back; goes first: …` — como mucho una por minuto.
- `leapfrog3: owner: N MiB outside are taken for textures nobody needs: put to the test by a reclaim`, y después `a reclaim brought nothing back …` (la suposición
  aguantó) o `a reclaim brought memory back …` (era falsa).
- `leapfrog3: owner: asked back: what never goes … MiB in …, ray heaps …, render textures …, buffer heaps …` — qué se pidió traer, por clase.
- `leapfrog3: owner: never goes: a texture of WxHxD, format F, N KiB` — lo que ligan los dos programas de arriba.
- `textures: … N old pictures with M MiB left a full card, K came back` (upstream, por minuto) y en `leapfrog3: watch:` `asleep_n`, `asleep_mib`,
  `asleep_wait_mib`, `slept`, `woke`, `woke_early`, `woke_lost`, `sleep_rests`.
- `leapfrog3: beds: an old picture of N MiB came back to the card in T ms` (las primeras 16) y `leapfrog3: beds: more than 6 old pictures woke in a
  minute: none goes to sleep for 10 minutes (time N of 3; …)`; a la tercera, `… any more in this session`.
- Ya no existen las líneas `leapfrog3: sleep: …`.

## Probarlo en la placa real

1. PRUEBA 1 de `LEAPFROG3-INSTALAR.md`, jugando normal 15–20 minutos. En `watch:` mirar `asleep_mib` (cuánto duerme), `woke` (si despiertan),
   `asleep_wait_mib` (si queda algo esperando para siempre: sería el `through` del fork que no se cumple) y `out_mib` contra `asleep_mib` (si el contador
   de «afuera» cuenta lo dormido).
2. Si algo anda mal, la misma con `;CLANCY_NATIVE_PICTURES_SLEEP=0` (y la «quieta», que apaga también el reclaim).
3. La prueba de presión de 7 minutos. **Ojo**: `pressure_report.py` pide afuera < 64 MiB; si lo que quedó afuera son muertas dirá `NO PASA` sin que
   falte nada. La línea `owner:` lo aclara.

## Simulador (T11 de `LEAPFROG3-SIM.md`, rehecha con 3.1.8)

(Números de las tablas sobre **3.1.8**. Con 3.1.9 —reclaim completo y rayos que se quedan— están en `LEAPFROG3-SIM.md`, «Qué cambia 3.1.9».)

| Supuesto (reclaim 50 % / 100 %) | | P30 | P60 | P120 | min con ≥ 128 MiB que hacen falta, p50 |
|---|---|---|---|---|---|
| salen primero las muertas | sin fork, 3.1.6 | 69 / 61 % | 93 / 91 % | 100 / 99 % | 8 / 0 |
| | sin fork, 3.1.8 | 42 / 14 % | 74 / 42 % | 94 / 70 % | 57 / 2 |
| | 3.2 (PRUEBA 1 sobre 3.1.6) | 51 / 48 % | 79 / 77 % | 94 / 94 % | 6 / 1 |
| | **3.3 (PRUEBA 1 sobre 3.1.8)** | 32 / 23 % | 62 / 52 % | 86 / 77 % | 36 / 3 |
| | 3.3 quieta (sin dormir ni reclaim) | 55 / 55 % | 81 / 81 % | 95 / 95 % | 88 / 88 |
| no sale ninguna muerta | sin fork, 3.1.6 | 52 / 0 % | 81 / 0 % | 97 / 0 % | 91 / 0 |
| | sin fork, 3.1.8 | 39 / 0 % | 71 / 0 % | 93 / 0 % | 82 / 0 |
| | 3.2 (PRUEBA 1 sobre 3.1.6) | 41 / 14 % | 70 / 37 % | 90 / 67 % | 80 / 4 |
| | **3.3 (PRUEBA 1 sobre 3.1.8)** | 33 / 23 % | 62 / 52 % | 86 / 77 % | 64 / 3 |
| | 3.3 quieta | 55 / 55 % | 81 / 81 % | 95 / 95 % | 93 / 93 |

- **Dormir las muertas baja la probabilidad de una democión** (P60 79 → 62 % con el fork, 93 → 74 % sin él): ~190 MiB menos de uso de media.
- **Pero lo que sale después es lo que hace falta.** Si Windows sacaba primero las muertas, eran el colchón: dormidas, lo que saca es memoria viva, y
  los minutos con ≥ 128 MiB necesarios afuera suben de 6 a 36 cuando el reclaim alcanza la mitad. Si el reclaim alcanza todo, no cambia (1 → 3).
  Es el mismo resultado que daba nuestro `sleep` en la tabla anterior (10 → 36), y depende de dos SUPUESTOS: que Windows saque primero lo de
  prioridad mínima y que el reclaim alcance la mitad de lo que sale.
- **La receta quieta es la peor en el modelo** (88 minutos con memoria necesaria afuera): sin reclaim nada vuelve. Sirve para comparar tirones y para
  descartar un problema, no para quedarse.
- Qué fracción de las muertas puede dormir (3/4) y cuántas despiertan (ninguna) son SUPUESTOS; con la mitad, P60 con el fork da 66 %.
- Para la sesión medida (crecen rayos y geometría, no las muertas) ver T12: dormir saca ~190 de los ~750 MiB de exceso.
