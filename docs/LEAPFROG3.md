# larp-leapfrog 3 (3.1.9-leapfrog3.3)

Fork GPL de [Clancy](https://github.com/ka1qux/clancy-larp) **v3.1.9**, solo sobre el **motor nativo** (`native/`).
Objetivo: que en placas de 8 GB (probado contra el log de una RX 6600) Windows no deje memoria del juego
"moved out" en la RAM para siempre, y si lo hace, traerla de vuelta.

Rama `v3-319-int`: la `v3-318-int` (3.3) con upstream **v3.1.9** mergeado. Qué trajo cada versión de upstream y qué supuestos toca: `LEAPFROG3-UPSTREAM.md`.

**Lo que cambia con 3.1.9 sin tocar ningún interruptor** (detalle, con archivo y línea, en `LEAPFROG3-UPSTREAM.md`):
- **El reclaim es completo**: además de texturas de render «hot» y heaps de rayos, saca y vuelve a pedir **todos los heaps de buffers y datos de
  cuadro** y, con 128 MiB libres, **los de texturas de archivos**: 2–3 GiB por pasada en una RX 6600. Upstream solo aquieta las colas del motor; el
  fork además frena la cola que mapea memoria y la de las texturas de archivos mientras dura. Nuestro `CLANCY_FORK_OWNER_BUFFERS` **se quitó** (era
  lo mismo, de a 64 MiB y apagado) y `fetch_now` ya no corre con el reclaim prendido.
- **Tres guardas de ray tracing para Radeon**, prendidas solas en una RX 6600 (`CLANCY_RT_EMPTY_TOP`, `CLANCY_RT_GATHER_BARRIER`,
  `CLANCY_RT_STAYS_MAPPED`). La tercera hace que la memoria de rayos **no baje nunca** en la sesión: `rays_mib` es un máximo. No se apagan.
- Las texturas más cercanas también respetan el detalle de texturas y el alivio de upstream: nunca piden más que antes.
- Recetas nuevas en `LEAPFROG3-INSTALAR.md`: **RECOMENDADA RX 6600** (`CLANCY_FORK_PROFILE=8gb;CLANCY_FORK_PERF=1;CLANCY_FORK_RT=min`) y **RT APAGADO**.

**Lo que cambió con 3.1.8 y sigue (3.3)**: upstream **duerme las texturas de render muertas**: en placas de ≤ 9 GiB con
menos de 768 MiB libres las copia a RAM, apunta ahí las vistas de lectura y saca la original de la placa (`Evict`); si el juego la vuelve a escribir,
vuelve (`MakeResident`). Es lo que hacía nuestro `CLANCY_FORK_SLEEP`, que **se quitó**: queda un solo mecanismo, el de upstream, prendido como en
upstream, con cuatro salvaguardas del fork encima (`render/fork_beds.rs`: no duerme lo que mostró la ventana ni lo `vital`; el `Evict` espera a que la
placa termine toda lista empezada antes; más de 6 despertares en un minuto lo frenan 10 minutos, y a la tercera por la sesión; contadores en `watch:`).
`CLANCY_NATIVE_PICTURES_SLEEP=0` lo apaga. Y el reclaim descansa 10 s en vez de 60 cuando salieron 32 MiB más desde el anterior.

**Lo que cambió con 3.1.6 y sigue**: el reclaim de upstream (`Evict` + `MakeResident` de texturas de render «hot» y heaps de rayos)
**corre solo**, a lo sumo una vez por minuto (desde 3.1.8, a los 10 s tras un salto): con ≥ 128 MiB afuera y 128 MiB libres, o con ≥ 256 MiB afuera aunque la placa esté llena. En 3.1.4
esperaba 384 MiB libres, que una placa de 8 GB casi nunca tiene. Se dejó prendido como en upstream, con los resguardos del fork encima (abajo);
`CLANCY_CARD_RECLAIM=0` lo apaga entero.

**Nada de esto se probó todavía en el juego**: compila, pasan los tests sin GPU y el simulador. Para instalar y validar: `LEAPFROG3-INSTALAR.md`.

**3.2: por defecto solo queda prendido lo que baja topes o mide.** Todo lo que mueve memoria, se la pide de vuelta a Windows o cambia quién la tiene
(squeeze, reclaim del fork, bench compartido y su limpieza, texturas frías, streaming por budget) está en `0` en el perfil hasta la primera
prueba en una placa real, y se prende por su nombre con `=1`. Las tres recetas para probar por etapas están en `LEAPFROG3-INSTALAR.md`.
El interruptor del prepase de vidrios (`CLANCY_FORK_GLASS_PREPASS`) se quitó del código: en RX 6000 se saltea siempre, como en upstream.

| Documento | Qué tiene |
|---|---|
| `LEAPFROG3-INSTALAR.md` | instalar, volver atrás, dónde van las variables, validación corta |
| este | hacer lugar y traer de vuelta (`fork_room`), y la tabla de **todos** los interruptores |
| `LEAPFROG3-PREVENCION.md` | reserva, vuelta de las texturas, streaming por budget, perfil |
| `LEAPFROG3-OWNER.md` | qué sale primero de la placa, las muertas que duermen (upstream 3.1.8) y las salvaguardas del fork, auditoría |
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
  (Desde 3.1.6 el reclaim ya no los pide: corre solo con 128 MiB libres, o sin lugar con ≥ 256 MiB afuera. `fetch_back` sigue igual.)

## Diseño

Todo está en `native/crates/clancy-native-pc/src/render/`.

| Pieza | Dónde | Qué hace |
|---|---|---|
| Máquina de estados pura | `fork_room.rs` (`Room::step`) | Calcula el tope del "room" de las texturas de archivos y qué hacer (press/fetch/reclaim). Tests sin GPU. |
| Integración | `files_card.rs` `Card::budget()` | Cada vez que se mira el budget (≈ cada 250 ms) da un paso: aplica `room = min(budget, tope)` y ejecuta lo pedido. |
| Traer de vuelta texturas | `files_card.rs` `fetch_now`, `fetch_back` | `fetch_now` pone `fetch_back` en *Moving* ya (mismo camino que upstream). `fetch_back` usa 128 MiB y `fits()` en vez de 192 / 384. |
| Reclaim de RT y rayos | `hooks.rs` (después de `s.r.frame()`) | La regla de upstream 3.1.6 (`take_reclaim_if_needed`), con lo que el fork cree y hace falta de «afuera», y los resguardos (ventana, mapper, `vital`). Con `CLANCY_FORK_RECLAIM=1` el lugar es `fork_room::fits` (`need(afuera)` y la cuenta neta) en vez de los 128 MiB de upstream. |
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
`0` vuelve a la cuenta de 3.0. Con el fork apagado vale la de upstream (384 MiB para `fetch_back`, 128 para el reclaim, sin restar). Para el reclaim la
cuenta del fork solo vale con `CLANCY_FORK_RECLAIM=1`.
Riesgo: el reclaim corre seguido (simulador, sobre 3.1.8: ~34 veces en 2 h por defecto, contra ~49 de upstream puro), y cada vez frena las colas un momento. `afuera` sale de otro contador, con ±64 MiB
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
| `CLANCY_FORK_RECLAIM` | perfil: **0** | `0`: el reclaim es el de upstream 3.1.6, con su lugar (128 MiB libres por la cuenta de DXGI, o ninguno con ≥ 256 MiB afuera). `1`: el lugar lo cuenta el fork (`fork_room::fits`: neto, y según cuánto hay afuera). **Casi redundante desde 3.1.6** (el simulador no los distingue) | con 1: algún reclaim más entre 128 y 256 MiB afuera con la placa llena |
| `CLANCY_FORK_OWNER` | perfil: 1 | contabilidad y prioridades: qué cuenta como afuera "que hace falta", prioridad máxima a lo que ligan niebla y sondas, orden dentro de un reclaim; `0` = como 3.1. No saca nada de la placa por sí solo (ver abajo) | bajo: hasta 20 s más antes de traer algo |
| ~~`CLANCY_FORK_OWNER_BUFFERS`~~ | **quitada** (3.1.9) | los heaps de buffers entran al reclaim por upstream (`Space::pageables`), todos y siempre; ponerla no hace nada | el riesgo que la tenía apagada (el juego los escribe mientras tanto y Microsoft no lo documenta) ahora es de upstream: `CLANCY_CARD_RECLAIM=0` es lo único que lo apaga |
| `CLANCY_RT_EMPTY_TOP`, `CLANCY_RT_GATHER_BARRIER`, `CLANCY_RT_STAYS_MAPPED` | 1 en Radeon con driver de Windows (upstream, 3.1.9) | guardas contra cuelgues y «device removed» del driver de AMD con ray tracing (`LEAPFROG3-RT.md`) | `STAYS_MAPPED`: la memoria de rayos no se devuelve (máximo de la sesión). **No apagar** |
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
| `CLANCY_CARD_RECLAIM` | 1 (upstream) | **el interruptor de la promoción de 3.1.6**: `0` apaga el reclaim entero (el automático, el forzado con ≥ 256 MiB afuera y el que pide el fork); también deja de bajarle la prioridad a las texturas «cold» | con `1` (por defecto): un tirón posible por reclaim, hasta uno por minuto (desde 3.1.8, cada 10 s si sigue saliendo memoria) mientras quede mucho afuera; con `0`: lo que Windows sacó no vuelve salvo por `fetch_back` |
| `CLANCY_NATIVE_PICTURES_SLEEP` | 1 (upstream, 3.1.8) | **el interruptor de las muertas que duermen**: `0` = ninguna textura de render se copia a RAM ni se saca de la placa (como 3.1.6). Reemplaza a `CLANCY_FORK_SLEEP`, que ya no existe | con `1` (por defecto): un `Evict` por textura muerta y un `MakeResident` si se vuelve a escribir; lo que se lee dormido se lee de RAM por el bus. Sin probar en una RX 6600 |
| `CLANCY_WRITE_WATCH` | 1 (upstream, 3.1.7) | `0`: los datos duraderos de cuadro se copian enteros, como en 3.1.6, en vez de solo las páginas escritas | – (procesador, no memoria de la placa) |

`CLANCY_FORK_VRAM_WARN` es la excepción: la lee el propio launcher de su entorno. Va con `setx CLANCY_FORK_VRAM_WARN 0` y reabriendo el launcher.

### Qué queda prendido por defecto en el perfil `8gb` (3.3, igual que 3.2)

`TRACK=1`, `MARGIN_MB=300`, `ROOM_NET=1`, `RELEASE=1`, `RESERVE_MB=192`, `RETURN=1`, `OWNER=1`, y fuera del perfil `WATCH=1` y `PRESENT=1` (líneas de log).
Un test (`fork_profile.rs`, `unasked_the_profile_only_lowers_limits_and_measures`) falla si alguien prende otro sin anotarlo ahí.

MEDIDO en el código, **con `RECLAIM=0` y `SQUEEZE=0` `OWNER` no retira nada de la placa**:
- `Owner::look`/`plans` son cuentas: restan de «afuera» las texturas de render muertas antes de dárselo a `fork_room`, a `fetch_back` y al reclaim, y escriben la línea `owner:`.
- Su «prueba» (dejar pasar un reclaim aunque crea que lo de afuera son muertas, a los 20 s) ya no necesita pedirlo: desde 3.1.6 el reclaim de upstream
  corre solo, y la prueba solo le dice cuánto hay afuera de verdad. Si el reclaim no trajo nada, no se repite hasta 20 min después.
- `is_vital` marca lo que ligan dos programas (niebla, sondas) con prioridad de residencia **máxima** (`SetResidencyPriority`): es un pedido de que *no* salgan.
- Lo que saca memoria de la placa (`Evict`) es todo **de upstream**: su reclaim (3.1.6; saca y vuelve a pedir enseguida) y sus muertas que duermen
  (3.1.8; saca y deja afuera hasta que alguien escriba). Desde 3.1.9 el reclaim alcanza también los heaps de buffers y, con lugar, los de
  texturas de archivos. El fork no tiene ningún `Evict` propio: les pone condiciones a esos dos.

**Las muertas que duermen (3.1.8) con el fork encima** (MEDIDO en el código; detalle en `LEAPFROG3-OWNER.md` y `LEAPFROG3-UPSTREAM.md`):
- *Cuáles no* (`fork_beds::stays`): lo que la ventana mostró alguna vez y lo `vital`. Upstream no las distingue.
- *Cuándo sale* (`fork_beds::ready`): a los 6 cuadros de upstream se suma que la placa haya terminado toda lista empezada antes de dar vuelta las
  vistas (`Lists::through`). Mientras tanto la textura está en la placa **y** su copia en RAM (`asleep_wait_mib` en `watch:`).
- *Freno* (`fork_beds::woke`): más de 6 despertares en un minuto → no duerme ninguna por 10 minutos, y a la tercera vez ninguna más en la sesión (`leapfrog3: beds: … none goes to sleep for 10 minutes`).
- *Medición*: `asleep_n`, `asleep_mib`, `asleep_wait_mib`, `slept`, `woke`, `woke_early`, `woke_lost`, `sleep_rests` en la línea `watch:` (`LEAPFROG3-MEDICION.md`).

**El reclaim de 3.1.6 con el fork encima** (MEDIDO en el código, `hooks.rs`, `strayed.rs`, `textures.rs`):
- *Cuándo*: la regla es la de upstream (`strayed::take_reclaim_if_needed`), pero «afuera» es lo que el fork **cree** (`fork_room::believes`: solo si la
  placa estuvo llena en los 30 s anteriores; un contador que se atrasa no dispara nada) y de eso lo que **hace falta** (`fork_owner`: sin las muertas).
  INFERIDO: corre *menos* seguido que en upstream puro, nunca más (simulador, sobre 3.1.8: 34 contra 49 por sesión de 2 h).
- *Qué*: las «hot» de upstream (escritas en los últimos 300 cuadros y no muertas) más las que nunca salen (`vital`), que van primero; después heaps de
  rayos y el resto. Lo que mostró la ventana no entra ni en «hot» ni en «cold». A las «cold» upstream les baja la prioridad (`LOW`); a las `vital`
  nunca, y después del reclaim vuelven a `MAXIMUM` (upstream las deja en `HIGH` con las demás).
- *Cómo*: con las colas del motor quietas (2 s de tope), la cola de la ventana terminada, **la cola que mapea memoria terminada y sin recibir nada
  nuevo mientras dura** (3.1.9: nombra los heaps de buffers que ahora salen) y **la cola de las texturas de archivos terminada y frenada** (si no
  terminó en 200 ms, esa vez los heaps de archivos no entran); si la ventana o el mapper no terminan en 200 ms, se saltea y se pierde el minuto; `MakeResident` reintentado hasta 200 veces, y ningún reclaim más si algo no volvió.

### Con `CLANCY_FORK=0`: qué sigue distinto de upstream 3.1.9

`CLANCY_FORK=0` (o `CLANCY_FORK_PROFILE=off`, o una placa que no es AMD de menos de 10 GB) apaga todo lo que dice «perfil» en la tabla. MEDIDO en el
diff contra `v3.1.9` (`git diff v3.1.9 -- native`), esto **no** depende de ese interruptor:

| Qué | Dónde | Cómo se apaga |
|---|---|---|
| Nitidez por defecto 0.5 en vez de 0.2 | `sharpen.rs` `USUAL`, F1 `settings.rs` | elegir 0.2 en F1 |
| `CLANCY_FSR_VERSION` se respeta en el nativo (`3` elige la 3.x más nueva) | `fsr.rs` | no mandarla (launcher: «la más reciente») |
| Línea por minuto `leapfrog3: watch:` | `fork_watch.rs` | `CLANCY_FORK_WATCH=0` |
| Línea por minuto `leapfrog3: present:` | `fork_present.rs` | `CLANCY_FORK_PRESENT=0` |
| Línea por minuto `leapfrog3: cold:` si hay texturas al lado (solo cuenta) | `fork_cold.rs` | `CLANCY_FORK_WATCH=0` |
| Líneas al arrancar: `profile …`, `card …`, `XeSS FG goes on …`, `XeSS FG memory …` | – | no se apagan |
| «Afuera» (`strayed::bytes`) cuenta desde el mínimo que duró 4 miradas, no desde el mínimo de una sola | `strayed.rs` `outside` | no se apaga |
| El reclaim de upstream (el automático de 3.1.6 incluido): no toca lo que muestra la ventana (ni le baja la prioridad), espera a que la cola de la ventana y el mapper terminen (200 ms; si no, se saltea), trae primero heaps de rayos, y reintenta `MakeResident` hasta 200 veces cada 5 ms si falla (después no hay más reclaims) | `hooks.rs`, `screen.rs`, `mapper.rs`, `strayed.rs`, `textures.rs` | `CLANCY_CARD_RECLAIM=0` (de upstream) apaga el reclaim entero |
| Las texturas de archivos anotan cuándo las pidió alguien (`touch`, `keep`) | `files.rs` | no se apaga; solo anota |
| Las muertas que duermen (upstream 3.1.8): se cuentan los despertares (`asleep_*`, `slept`, `woke*` en `watch:`) y los primeros 16 se escriben (`leapfrog3: beds: an old picture of N MiB came back to the card in T ms`). Las salvaguardas (`stays`, `ready`, el freno) **sí** se apagan con `CLANCY_FORK=0` | `fork_beds.rs`, `textures.rs` | no se apaga; solo cuenta |
| `CLANCY_FORK_RT`, `CLANCY_FORK_PERF`, `CLANCY_FORK_PASS_TIMES`, `CLANCY_FORK_SPARE`, `CLANCY_FORK_ALIAS_LOG`, `CLANCY_FORK_TEST_PRESSURE_MB`, `CLANCY_FORK_XESS_RESUME`, `CLANCY_FORK_FINAL_BLUR` | – | apagados si no se ponen; funcionan con cualquier perfil |
| Launcher del fork: aviso de memoria de la placa usada por otros programas, y pasa `CLANCY_FORK_FINAL_BLUR` al armar el pack | `apps/clancy-launcher` | `setx CLANCY_FORK_VRAM_WARN 0`; o usar el launcher oficial |

Lo que **vuelve a ser** como upstream con `CLANCY_FORK=0`: el room de archivos, `fetch_back` (192 / 384 MiB), cuándo corre el reclaim (128 MiB afuera con 128 libres, o 256 afuera; todo lo que dice el contador), la reserva,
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
- `PC renderer: N MiB outside the card (U of B MiB used): reclaimed residency for X of Y hot textures, Z ray heaps, S buffer heaps and F file heaps (M MiB; C cold lowered) in T ms` —
  (upstream 3.1.6; con buffers y archivos desde 3.1.9) el reclaim corrió: cuánto frenó (`T ms`) y con cuánto lugar (`U of B`). Antes, con el fork
  activo, `leapfrog3: owner: asked back in T ms: what never goes A of B MiB in n, ray heaps …, render textures …, buffer heaps …, file heaps …`
  (por clase: cuánto pasó de cuánto había, y en cuántos; `; the files' queue was busy: their heaps stayed` si el fork dejó afuera los de archivos).
- `PC renderer: rays that have no scene walk one with a single triangle out of their reach (CLANCY_RT_EMPTY_TOP)` — (upstream 3.1.9) una vez al arrancar en Radeon.
  Si sale **cada minuto** y N no baja, no está trayendo nada: probar `CLANCY_CARD_RECLAIM=0` y comparar tirones.
- `PC renderer: skipped residency reclaim: queues did not drain in time` — no corrió (colas, ventana o mapper ocupados); vuelve a probar al minuto.
- `textures: … N old pictures with M MiB left a full card, K came back` — (upstream 3.1.8, al final de su línea de texturas) cuántas muertas durmieron
  en total y cuántas despertaron. En `watch:` lo mismo por minuto, y lo que está dormido **ahora**: `asleep_n`, `asleep_mib`.
- `leapfrog3: beds: an old picture of N MiB came back to the card in T ms` — una dormida se volvió a escribir (las primeras 16). `T ms` lo pagó el hilo
  que la pidió. `leapfrog3: beds: more than 6 old pictures woke in a minute: none goes to sleep for 10 minutes (time N of 3; …)` — el freno; a la tercera, por la sesión.
- `PC renderer: an old picture stays on the card: …` — (upstream) no se pudo hacer la copia en RAM (sin RAM de sobra, o un formato que no se deja).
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

- **Liberar texturas de render "surely over with"**: **resuelto por upstream en 3.1.8** (duermen en RAM; `LEAPFROG3-OWNER.md`), con `CLANCY_FORK_SLEEP` retirado. Lo que sigue es historia: por qué no alcanzaba con sacarlas (`textures.rs` `put_behind`, `stale.rs`): upstream solo les baja
  la prioridad. Liberarlas de verdad mientras el título conserva el objeto exige recrearlas si el título las vuelve
  a leer (los `touch()` no cubren lecturas de shaders, `stale.rs`): un error es page fault / TDR. No implementado.
  Ojo: Windows expulsa primero lo de menor prioridad, así que parte de lo "moved out" pueden ser justamente esas, y
  `split_pageables()` (3.1.6) no las re-trae y además les baja la prioridad: de contarlas se ocupa `CLANCY_FORK_OWNER`.
- **Reclaim por tandas de ~64 MiB**: `reclaim_pageables` evicta/re-residentea todo en lotes de 16 objetos sin saber
  cuáles están afuera; no se cambió. En su lugar el umbral bajó a `need()`.
- **Reserva CLOSEST 64 → 192 MiB con rayos**: hecha en la etapa 2 (`CLANCY_FORK_RESERVE_MB`, `LEAPFROG3-PREVENCION.md`). Con el margen de *track* (300)
  no se suma, manda el mayor: es la red si se apaga *track* o se baja el margen.
- **SPARE 48 → 16 MiB**: implementado pero apagado: con `LOW` = 32 MiB los heaps se crean por adelantado, y con
  menos spare que eso podrían crearse y soltarse en ciclo.
- **`strayed::take_reclaim` gastaba su minuto de descanso aunque después no hubiera lugar**: upstream lo cambió en 3.1.6 (`take_reclaim_if_needed` mira antes
  si corresponde). Sigue gastándolo cuando el reclaim se saltea porque las colas no se vaciaron.
- **`believes` puede frenar un reclaim que hacía falta**: lo de afuera solo se cree si la placa estuvo a ≤ 128 MiB del budget en los 30 s anteriores.
  Era un filtro para el margen; desde 3.1.6 también decide si el reclaim de upstream corre. Si Windows saca algo de verdad con la placa holgada (otro
  programa, un pico entre dos miradas), el fork no lo trae y upstream puro sí. No se le puso interruptor propio; la línea
  `leapfrog3: reclaim: … waits` lo deja a la vista, y `CLANCY_FORK=0` lo saca del medio.
- **Freno a los reclaims que no traen nada**: upstream repite el reclaim cada minuto mientras queden ≥ 256 MiB afuera, aunque el anterior no
  haya traído nada (y desde 3.1.8 a los 10 s si afuera creció 32 MiB). El fork solo lo frena por `owner` (cuando cree que lo de afuera son muertas). No se agregó un freno propio: sin verlo en una placa
  no se sabe si hace falta. El interruptor es `CLANCY_CARD_RECLAIM=0`.
- **Doble resta en *track***: su objetivo también resta lo de afuera de un uso que lo incluye. Ahí es a propósito (deja lugar para que vuelva), pero
  hace más estricto a `fetch_back`. No se tocó: cambiaría la prevención, y el simulador no midió eso.
