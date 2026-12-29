# larp-leapfrog 3: seguir a upstream

Upstream ([ka1qux/clancy-larp](https://github.com/ka1qux/clancy-larp)) saca versiones casi a diario (3.0.0 el 27/12, 3.1.0–3.1.2 el 28/12, 3.1.3, 3.1.4, 3.1.5 y 3.1.6 el 29/12)
y toca la misma zona que el fork. Acá está cómo se mira una versión nueva sin rebasar a ciegas, qué trajo cada una, y qué de lo nuestro tendría sentido
ofrecerle al autor. Cada afirmación está marcada **MEDIDO** (salió de un comando o del código), **INFERIDO** (se deduce) o **SUPUESTO**.

**Nada se publicó en upstream**: ni issues, ni PRs, ni comentarios. La lista del final es preparación.

## 1. La herramienta: `tools/leapfrog3/upstream_check.py`

Solo lee (el merge de prueba es `git merge-tree`, en memoria). Python sin dependencias; necesita git ≥ 2.38 para el merge de prueba.

```
python3 tools/leapfrog3/upstream_check.py --list              # ¿hay tag más nuevo que la base? (sale con 10 si hay)
python3 tools/leapfrog3/upstream_check.py --fetch v3.1.5      # informe de ese tag (sale con 1 si hay algo que resolver o revisar)
python3 tools/leapfrog3/upstream_check.py --backtest v3.1.3   # lo mismo sobre la versión anterior: cuánto nos pega cada versión
```

La base es el tag que nombra `VERSION` (`3.1.4-leapfrog3.1` → `v3.1.4`) y el fork es `HEAD`; `--base` y `--fork` los cambian; `--out` guarda el informe.

Qué saca:

| Sección | De dónde sale | Cómo leerla |
|---|---|---|
| 1. Archivos con enganches que upstream cambió | la lista de archivos **no está escrita**: son los de `base..fork` que upstream también tiene (M/D/R) | «LIKELY CONFLICT» = un cambio de ellos a ≤ 3 líneas de uno nuestro. Avisa de más (ver abajo): sirve para saber **dónde mirar** aunque el merge entre solo |
| 2. Merge de prueba | `git merge-tree --write-tree fork tag` | la lista real de conflictos de texto. Que no haya no dice que compile |
| 3. Nombres y números de upstream | (a) lo que nuestras líneas llaman por ruta (`super::strayed::bytes`), encontrado solo; (b) `tools/leapfrog3/upstream_watch.tsv`: los números que citan el fork, el simulador y los docs (`ROOM`, `OUTSIDE`, `RECLAIM_*`, `SHORT`, `CLOSEST`, `SPARE`…) | una fila = cambió la **línea de definición**. Si cambia un número de (b), las tablas de `LEAPFROG3-SIM.md` ya no describen a upstream: revisar `sim/src/model.rs` |
| 4. Commits para leer | los que tocan un archivo con enganches o nombran memoria, AMD, 8 GB, rayos, XeSS/FSR, cuelgues | upstream escribe **solo títulos** (sin cuerpo): hay que leer el diff de los que importan |

Límites (MEDIDO): contra v3.1.4 la sección 1 marcó 7 archivos y el merge real chocó en 2 (`VERSION`, `dlss.rs`); los otros 5 entraron solos y bien.
La sección 3 **no ve** cambios de comportamiento que no tocan la línea de definición: en 3.1.4 no marcó nada y sin embargo cambió cómo se sueltan los heaps
vacíos (sección 3 de este doc). Por eso el paso 3 del procedimiento es leer los diffs de memoria igual. Sus tests (`test_upstream_check.py`, sobre un
repositorio armado ahí mismo) corren en el CI con los demás de `tools/leapfrog3`.

Con v3.1.6 (MEDIDO): la sección 1 marcó 7 archivos, el merge chocó en 4 (`VERSION`, `hooks.rs`, `strayed.rs`, `textures.rs`) y **uno que entró solo no
compilaba**: `stale.rs` quedó con dos `now()` iguales (upstream agregó la misma función que el fork ya tenía, en otro lugar del archivo). La sección 3
lo mostraba (`stale.rs` `now`, dos definiciones): **una fila de la sección 3 con dos líneas en «after» es un duplicado a borrar**.
Y un número compartido se separó: `fork_room::NEED_UPSTREAM` era `strayed::RECLAIM_ROOM` porque `fetch_back` y el reclaim pedían los mismos 384 MiB;
3.1.6 bajó el del reclaim a 128 y con el fork apagado `fetch_back` habría cambiado sin que nadie lo tocara. Ahora está escrito aparte.

Cuando un doc nuestro cite un número nuevo de upstream, agregarle una línea a `upstream_watch.tsv`.

## 2. Procedimiento, paso a paso

Nombres: la rama integrada sobre el tag `vA.B.C` es `v3-ABC-int` (`v3-314-int`). No se tocan `main`, las `v2-*` ni la integrada anterior.

1. `git remote add upstream https://github.com/ka1qux/clancy-larp` (una vez) y `python3 tools/leapfrog3/upstream_check.py --list`.
2. `python3 tools/leapfrog3/upstream_check.py --fetch vNUEVO --out /tmp/informe.md`.
3. Leer, del informe: los conflictos de la sección 2, las filas de la 3, y el diff de cada commit de la 4 que toque
   `files_card.rs`, `card.rs`, `strayed.rs`, `limit.rs`, `space.rs`, `structures.rs`, `textures.rs`, `stale.rs`, `hooks.rs`, `streamed.rs`, `xess.rs`, `fsr.rs`, `sharpen.rs`
   (`git show <sha> -- <archivo>`). Preguntas: ¿arregló algo que el fork también arregla? ¿cambió algo que el simulador da por cierto?
4. `git checkout -b v3-NUEVO-int origin/v3-ANTERIOR-int && git merge --no-ff --no-commit vNUEVO`.
   Merge y no rebase: la integrada tiene merges de las ramas de trabajo, y con merge la próxima vez `base..fork` sigue siendo «lo nuestro».
5. Conflictos: `VERSION` siempre (`<upstream>-leapfrog3.N`). En código, quedarse con **lo de upstream y volver a poner nuestro enganche encima**, nunca al revés.
   Después, aunque no haya conflicto: mirar las filas de la sección 3 (funciones duplicadas, constantes que el fork reusa para otra cosa) y correr el
   simulador (`cargo test` compila `fork_room.rs` y `fork_owner.rs` en Linux; el resto del nativo solo compila en el CI de Windows).
   Si upstream reescribió la función donde enganchamos, no forzar: dejar ese enganche afuera, anotarlo en la sección 3 y rehacerlo aparte.
6. Texto que nombra la versión: `docs/LEAPFROG3-INSTALAR.md`, `docs/LEAPFROG3-OVERLAY-README.txt`, las dos primeras líneas de `docs/LEAPFROG3.md` y
   el comentario de `.github/workflows/leapfrog3-native.yml`. (El overlay ya saca la base de `VERSION`; los workflows ya corren en `v3-*`.)
7. Commit, push y CI: `gh run list -R Fedekkc/larp-leapfrog -b v3-NUEVO-int`, `gh run watch <id>`, `gh run view <id> --log-failed`.
   Tienen que quedar verdes `sim`, `native` y `launcher`. El paso «Whole crate tests» es informativo: fallan a veces ~11 tests que pierden la GPU WARP,
   `whoever_waits_lends_his_rank…` y `what_a_draw_wants_is_made_first`; no son regresiones.
8. Agregar la versión a la sección 3 de este doc (qué trajo, qué se superpone, qué supuesto cambia).
9. El jugador instala el overlay **sobre la release oficial de esa misma versión** (el `render.pipelines` y el pack son los de ella) y prueba. No se publica nada antes.

## 3. Qué trajo cada versión

### v3.1.5 y v3.1.6 (29/12, 8 commits) → rama `v3-316-int`

MEDIDO con la herramienta: 7 de nuestros 64 archivos con enganches cambiaron; 4 conflictos de texto y 3 cambios bajo el fork (`RECLAIM_ROOM`, `stale::now`,
`reclaim_pageables`). Las líneas son las de `v3-316-int`; `R` = `native/crates/clancy-native-pc/src/render`.

| Commit | Qué trae | Para una RX 6600 de 8 GB |
|---|---|---|
| `656046a1` (3.1.5) | RX 7000: el reemplazo de `discard` por depth 0 de 3.1.4 pasa a apagado por defecto (`CLANCY_NATIVE_KILL_BY_DEPTH=1` lo prende): dejaba la piel negra | no aplica a RDNA2 |
| `a76a27fa` (3.1.6) | **el reclaim corre solo y promueve las «hot»**; las texturas de interfaz viejas cuentan como muertas (abajo) | **sí**: es el comportamiento nuevo más grande desde 3.1.3 |
| `128f7a70` (3.1.6) | **snapshots de texturas en bloques de 4 MiB** en vez de 16 (abajo) | **sí**: menos RAM compartida retenida («beside») |
| `45a05dbc` | espera a todos los shaders de «bake» y «blend» de la decoración de personajes (`crates/clancy-gpu`, el otro motor) | no toca el nativo |
| `2c8ac9af`, `e2a3aafb` | todas las teclas de los menús de Clancy (F1/F10, auto-centrado de cámara F8) se pueden cambiar o apagar, en F1/F10 y en el launcher (`CLANCY_AUTO_CENTER_KEY`) | sin relación con la memoria; tocó `apps/clancy-launcher` (entró solo con lo nuestro; los 11 `texts/*.txt` quedaron con las mismas claves) |

**`a76a27fa`, en detalle** (MEDIDO en el diff):
- *Cuándo corre* (`R/strayed.rs:78` `take_reclaim_if_needed`, `:100` la regla): ya no hace falta que nadie lo pida (antes: solo al terminar un
  `fetch_back`). En cada fin de cuadro, con el descanso de 60 s (`:30`): si afuera ≥ **128 MiB** (`RECLAIM_OUTSIDE`, `:23`) y `uso + 128 MiB ≤ budget`
  (`RECLAIM_ROOM`, `:28`; **antes 384**); o si afuera ≥ **256 MiB** (`RECLAIM_FORCED_OUTSIDE`, `:26`) **sin mirar el lugar**: «placas de 8 GB donde WDDM
  sacó render targets en uso en un pico de misión o cinemática y no los vuelve a subir» (su comentario). El minuto ya no se gasta si no corresponde.
- *Qué es «hot»* (`R/textures.rs:1145` `split_pageables`, llamado con 300 cuadros en `R/hooks.rs:1071`): textura de render **no muerta** y **escrita o
  copiada en los últimos 300 cuadros** (`Used::last`, ~5–10 s). Todas las demás son «cold», incluidas las muertas.
- *Qué hace* (`R/strayed.rs:109` `reclaim_pageables`): `SetResidencyPriority` **LOW** a todas las cold (`:117`) y **HIGH** a las hot y a los heaps de
  rayos (`:123`), y después `Evict` + `MakeResident` de hot + heaps de rayos de a 16. La idea: al volver a pedir las hot en una placa llena, Windows
  saca cold y no al revés. Las cold ya no se sacan ni se vuelven a pedir (antes entraban todas las no muertas).
- *`outside`/strayed*: **la cuenta no cambió** (`strayed::bytes`, el contador de PDH menos DXGI). Cambió quién la lee: antes solo `fetch_back`; ahora el
  reclaim en cada cuadro. Un `outside` fantasma de ≥ 256 MiB en upstream puro dispara un reclaim por minuto.
- *Interfaz* (`R/stale.rs:141` `larger`, `:146`): una textura con la forma del cuadro pero **más grande que cualquiera de las del cuadro** (el mapa y
  los menús dibujan a 3840×2160 con cualquier salida) cuenta como muerta a los 3600 cuadros sin escribirse: prioridad mínima, y entra en «N MiB go first».
- Interruptor: el de siempre, `CLANCY_CARD_RECLAIM=0` (`R/strayed.rs:44`). No hay uno aparte para el camino forzado. **Prendido por defecto.**

**`128f7a70`, en detalle** (MEDIDO en el diff): los snapshots son las copias en RAM visible para la placa (heap `L0`, `R/files_card.rs:1470`) de las
texturas de archivos que salieron de la placa; DXGI las cuenta en «beside».
- `SNAPSHOT_CHUNK` 16 → **4 MiB** (`R/files_card.rs:64`); un snapshot de más de 2 MiB tiene un bloque propio de su tamaño redondeado a 64 KiB (`:1605`),
  y ahora puede reusar un bloque vacío (`:1618`). Motivo (su comentario): «un snapshot chico que queda retiene el bloque entero: con 16 MiB lo que
  sobrevivía a una ráfaga retenía varias veces sus propios bytes».
- Los bloques vacíos vuelven a Windows de a **16 MiB cada 25 ms** (`GIVE_AT_ONCE`, `:71`; antes un bloque, que eran los mismos 16 MiB).
- Si el tope de snapshots baja muy por debajo de lo que hay (`MadeRoom::Over`, `:691`, `:1691`), **no se hacen snapshots nuevos ni se tiran viejos**
  hasta que lo sobrante se devuelva a su ritmo. Antes se tiraba un snapshot viejo por cada uno nuevo.
- `PoolState::held` (`:660`): lo retenido se lleva en una cuenta en vez de recorrerse con los libros tomados.
- Sin interruptor. No cambia cuándo salen las texturas de la placa ni cuántas: cambia cuánta RAM queda tomada después.

**¿Explican o atacan los colapsos medidos?** (sesión de 97 min con 3.0: dos caídas a 8–11 fps con el uso bajo el budget, +1,0–1,5 GiB de «beside» y
`outside` en 350/414 MiB)
- `128f7a70` ataca el **tamaño** de esos saltos de «beside» y cuánto duran (INFERIDO: parte del salto era bloques de 16 MiB retenidos por restos). No
  ataca la causa (que tantas texturas salgan de la placa de golpe) ni está medido cuánto baja.
- INFERIDO, sin medir: esos saltos también explican el `outside` de 350/414: es `contador − beside`, y cuando «beside» se mueve 1 GiB en segundos los dos
  no son del mismo momento. Eso es el `outside` fantasma que 3.2 filtra (`believes`, y el mínimo de 4 miradas).
- `a76a27fa` ataca **otra** cosa: lo que Windows sacó de verdad y no vuelve. Si el `outside` de los colapsos era real, es justo el arreglo (su comentario
  describe ese síntoma). Si era fantasma, en **upstream puro** lo empeora: ≥ 256 MiB «afuera» → un reclaim por minuto sobre una placa que no lo necesita.
  En el fork el filtro lo frena, y la línea nueva `leapfrog3: reclaim: … waits` deja escrito cuándo pasó. **Cuál de las dos era no se sabe**: lo dice el
  próximo log (si hay `reclaimed residency` y `outside` baja, era real).

**Conflictos y cómo se resolvieron** (MEDIDO):
- `VERSION` → `3.1.6-leapfrog3.2`.
- `R/strayed.rs`: quedó `take_reclaim_if_needed` de upstream con su regla intacta (aparte en `should_reclaim`, con test). Nuestro: no corre si un
  `MakeResident` no volvió (`BROKEN`), y el lugar se lo pasa quien llama. `take_reclaim` (el nuestro, por pedido) ya no existe.
- `R/textures.rs`: quedó `split_pageables` de upstream. Nuestro encima: lo que mostró la ventana no entra en hot **ni en cold**; las `vital` (niebla,
  sondas) son hot siempre, van primero y nunca son cold. `active_pageables` (el nuestro) ya no existe. Nueva `fork_vital_again`: después de un reclaim
  las `vital` vuelven a prioridad `MAXIMUM` (upstream pone `HIGH` a todo lo que trae).
- `R/hooks.rs`: la estructura y el log son los de upstream. Nuestro encima, como en 3.2: el orden (vital, rayos, resto), esperar la cola de la ventana y
  el mapper antes de cualquier `Evict` (el `SetResidencyPriority` de upstream quedó adentro de esa misma espera), y a la regla se le pasa lo que el
  fork **cree** que hay afuera y de eso lo que **hace falta**, no el contador crudo.
- Sin conflicto pero roto: `R/stale.rs` con dos `now()`: se quitó el nuestro. `sleep_tests.rs`: el argumento nuevo de `reclaim_pageables`.
- Entraron solos, revisados: `files.rs` y `files_card.rs` (el fork no toca los snapshots), `apps/clancy-launcher`, los `locales/*.json` (válidos).

**(a) Upstream ya lo cubre: qué de lo nuestro quedó redundante**
- **`CLANCY_FORK_RECLAIM=1`** (reclaims pedidos por el fork con lugar neto): casi redundante. Lo que hacía falta, un reclaim que no espere 384 MiB, lo
  hace upstream solo. Sigue apagado por defecto y ahora solo cambia la cuenta del lugar entre 128 y 256 MiB afuera. Simulador: PRUEBA 2 = PRUEBA 1.
  Candidato a quitar cuando haya un log que lo confirme.
- **Los pedidos de reclaim** (`strayed::ask_reclaim` desde `fetch_back`, el squeeze y la prueba del owner): siguen llamándose pero **ya no deciden
  nada**: en la regla de upstream «pedido» y «no pedido» dan lo mismo (`should_reclaim`, MEDIDO con un test). No se quitaron para no tocar más líneas
  de upstream.
- **`CLANCY_FORK_SQUEEZE`**: su fin era hacer el lugar que el reclaim pedía. Con el camino forzado ya no hace falta para el reclaim; le queda adelantar
  `fetch_back`. Sigue apagado; el simulador no le encuentra efecto.
- **El orden «no muertas» de nuestro `active_pageables`**: reemplazado por hot/cold de upstream, que trae menos cosas por reclaim (INFERIDO: reclaims
  más cortos que en 3.2).
- **El aporte candidato 3** (cuenta neta del lugar para el reclaim): upstream lo resolvió a su manera (128 MiB, o sin lugar). Queda solo para `fetch_back`.

**(b) Choques**: dos mecanismos sobre lo mismo se evitaron así: **un solo reclaim** (el de upstream; el fork no tiene otro), **una sola cuenta de
`outside`** (`strayed::bytes`, y encima los dos filtros del fork, que solo restan), **una sola promoción**. Lo que sí se superpone y se dejó: prioridades.
Upstream pone `LOW` a las cold en cada reclaim, y `stale.rs` pone `MINIMUM` a las muertas: después de un reclaim las muertas quedan en `LOW` (más alto
que `MINIMUM`) hasta que `put_behind` vuelva a marcarlas. Es de upstream consigo mismo; no se tocó.

**(c) Supuestos del simulador y de `fork_room`/`fork_owner` que cambian**
- `upstream_watch.tsv` (MEDIDO): `RECLAIM_ROOM` **384 → 128**; nuevos `RECLAIM_FORCED_OUTSIDE` 256, `take_reclaim_if_needed`, `split_pageables`,
  `SNAPSHOT_CHUNK` 4 MiB, `GIVE_AT_ONCE`. Sin cambio: `RECLAIM_OUTSIDE` 128, cooldown 60 s, `EVERY` 3 s, `ROOM`/`OUTSIDE` de `fetch_back` (384/192),
  `SHORT`, `CLOSE`/`CLOSEST`, `OLD` 3600.
- **El modelo cambió** (`sim/src/model.rs`, `Upstream::V316`) y **las tablas se rehicieron**: «sin fork» pasa de ~0 a ~37 reclaims por sesión de 2 h, y de
  101 a 49 min de mediana con ≥ 128 MiB afuera. PRUEBA 1: de 88 a 46 min, con 21 reclaims. Las filas «3.0»/«3.1» y T1 quedaron con la regla vieja.
- `fork_owner` daba por hecho que su prueba la corría un reclaim **pedido**; ahora la corre el automático. Mismo resultado, sin `ask_reclaim`.
- `fork_room`: sin cambios de lógica. `believes` pasó de ser un filtro del margen a ser **lo que decide si el reclaim de upstream corre**: si la
  placa no estuvo a ≤ 128 MiB del budget en los 30 s anteriores, lo de afuera no se cree y el reclaim no corre. Con el margen de 300 MiB eso es
  frecuente. Es el punto más dudoso de esta versión (ver `LEAPFROG3.md`, «No hecho»).
- La traza del simulador es de 3.1.1, con bloques de 16 MiB: «al lado» del modelo no tiene el ahorro de `128f7a70`.
- El alivio de texturas de 3.1.4 sigue igual.

Sin medir en el juego: todo lo de 3.1.5 y 3.1.6. El overlay de `v3-316-int` va sobre la release oficial **3.1.6**.

### v3.1.4 (29/12, 12 commits) → rama `v3-314-int`

MEDIDO con la herramienta: 23 de nuestros 50 archivos con enganches cambiaron; 2 conflictos de texto.

| Commit | Qué trae | Para una RX 6600 de 8 GB |
|---|---|---|
| `af613d28` | AMD: los targets y el depth descansan en `DIRECT_QUEUE_COMMON` (`layouts.rs`, `textures.rs`); **en una placa llena queda un heap vacío de cada clase** (`files_card.rs`, `Heap::goes`); `crawl` y prioridad de trabajos cortos | **sí**: upstream midió en una RX 6600 que la barrera de un target 1440p pasa de 47–51 µs a 1–4 µs (lo dice su comentario en `textures.rs`); y cambia cómo se sueltan los heaps de texturas de archivos |
| `67ef1b11` | **texturas lejanas más gruesas solas** cuando la placa está pasada (`engine/texture_relief.rs`, `CLANCY_AUTO_TEXTURES=0` lo apaga); no dibujar draws vacíos; contadores por hilo | **sí**: memoria (abajo) |
| `011d7e6e` | las placas de más de 9 GiB guardan heaps de buffers vacíos hasta estar casi llenas (`card::no_stock`); log del pipeline en un crash; guardas varias | no cambia nada en ≤ 9 GiB (INFERIDO de `no_stock_with`) |
| `d662682d` | FSR Ray Regeneration, solo RX 9000 (`rayregen.rs`, apagado por defecto) | no aplica a RDNA2; tocó `fsr.rs`, `dlss.rs`, F1 |
| `a4a17c21` | RX 7000: `discard` → rechazo por depth 0 en draws de malla | no aplica a RDNA2 (INFERIDO del título y de `Radeon::Rdna3`) |
| `905af51d` | RTX 50: saltea un pase de vidrio que cuelga | no aplica; tocó `left_out` (nuestro `CLANCY_FORK_GLASS_PREPASS` estaba ahí hasta 3.2, que lo quitó) |
| `ba6297e4`, `52b563ec`, `a8731b51`, `6fbdc4d1`, `01811750` | copias parciales al desbloquear buffers, guarda de blob nulo; jitter de DLSS; pelo/reflejos 4K/mira ultrawide; sombra del sol en NVIDIA; silencio en segundo plano, pacing «Even», giroscopio, fotos JPEG | sin relación con la memoria |

**Conflictos y cómo se resolvieron** (MEDIDO):
- `VERSION` → `3.1.4-leapfrog3.1` (la rama `v3-314-int2`, con las seis ramas w2/w3 y los defaults de 3.2: `3.1.4-leapfrog3.2`).
- `render/dlss.rs`, `evaluate`: upstream cambió la línea que elige el color de entrada de FSR (ahora primero la salida de Ray Regeneration) y nosotros
  habíamos agregado al lado `clock::part("FSR")` (tiempos por pase). Quedó la línea de upstream y después la nuestra. Efecto: en una RX 9000 con Ray
  Regeneration su tiempo se cuenta en la parte anterior, no en «FSR». No se perdió nada de ninguno.
- Entraron solos, revisados a mano: `card.rs` (nuestro `press()` junto al `IS_FULL` nuevo), `fsr.rs` (nuestra cadena `OverrideVersion` con las estructuras que
  upstream hizo `pub(super)`), `pipelines.rs` (`left_out` con su tercer argumento; desde 3.2 el vidrio vuelve a ser la línea de upstream), `recorder.rs`, `streamed.rs` (su `texture_relief::frame`
  antes de nuestro `small_card_left`), `files_card.rs`, `space.rs` (`stock_done_with`).

**(a) Upstream ya lo cubre: candidatos a quitar o ajustar**
- **`release` (c) contra el heap de repuesto** — INFERIDO del código, no medido. Upstream ahora deja un heap vacío por clase mientras la placa está corta,
  porque «un heap que quedaba vacío se iba enseguida, un cuarto de segundo después la textura siguiente necesitaba otro, y Windows tenía que sacar algo».
  Nuestro `release` llama `Card::empties()` (suelta **todos** los vacíos, sin repuesto) en cada mirada al budget mientras haya ≥ 64 MiB afuera o dure el
  squeeze: en esos tramos deshace lo que upstream acaba de arreglar. Durante el squeeze tiene sentido (se quiere el lugar ya); con solo «≥ 64 MiB afuera»
  probablemente no. **Aplicado en 3.2**: `Act` tiene `press` (`card::press()`, como antes) y `empties` (solo con el squeeze en curso); `Card::budget` llama a
  `Card::empties()` solo con `empties`. Con `SQUEEZE=0` (el valor por defecto de 3.2) el heap de repuesto de upstream no se toca nunca.
- `CLANCY_FORK_SPARE` (heaps de **buffers**, `space.rs`) no se superpone: en ≤ 9 GiB `no_stock()` es `short()`, igual que antes.
- `fork_stream` / `fork_reserve` contra `texture_relief`: no se pisan en el código (uno mueve los budgets del streaming, el otro la distancia a la que se
  pide cada mip) pero atacan lo mismo. Ver (c).

**(b) Choques con los enganches**: ninguno de fondo. Upstream no reescribió `fetch_back`, `budget()`, `strayed.rs` ni el reclaim de `hooks.rs`.

**(c) Supuestos del simulador y de `fork_room` que cambian**
- Los números de `upstream_watch.tsv` **no cambiaron** (MEDIDO: `ROOM`/`RECLAIM_ROOM` 384, `OUTSIDE` 192, `RECLAIM_OUTSIDE` 128, `SHORT` 768, `CLOSE`/`CLOSEST` 256/64,
  `STEADY` 10 s, cooldown 60 s). `fork_room.rs` no cambió: las tablas de `LEAPFROG3-SIM.md` se reproducen igual (el CI lo comprueba).
- **Alivio de texturas (`texture_relief.rs`)** — INFERIDO: se activa con `left < 0` 4 s seguidos y el streaming ya en su mínimo, donde
  `left = budget − max(budget/10, 512 MiB) − uso + kept-for-later`; vuelve un paso recién con `left ≥ 640 MiB` durante 60 s. En el log medido de la RX 6600 lo libre
  (budget − uso) tiene p50 = 86 MiB: `left` es casi siempre negativo y casi nunca ≥ 640. O sea que en esa placa lo esperable es que llegue a 4/4 pasos
  (cosas contadas hasta el doble de lejos, a lo sumo un mip más grueso) y **no vuelva** en la sesión, con el aviso «card full». Consecuencias:
  (1) el juego pide menos texturas → menos presión que en la traza `trace_rx6600.csv`, que es de 3.1.1: el simulador pasa a ser **pesimista** en la demanda;
  (2) nuestro `track` (margen de 300 MiB) no entra en esa cuenta: usa el budget real de `card::memory_used()`, no el tope de archivos (MEDIDO en el código);
  (3) con `CLANCY_FORK_STREAM=1` el «mínimo» lo decide nuestro `fork_stream`, así que cuándo arranca el alivio depende de él. Línea a mirar en el log:
  `the engine: textures far out are N of 4 steps coarser…` y, en la de streaming, `textures far out N of 4 steps coarser`.
- **Heaps vacíos de archivos** — MEDIDO en el código: `Card::choose` (qué heap se muda para compactar) ya no cuenta los heaps vacíos como lugar libre,
  y `tidy` deja uno vacío por clase mientras la placa está corta y no hay mudanza. `Card::memory()` no cambió: la línea por minuto de `fork_watch` cuenta
  igual que antes, pero va a mostrar hasta un heap vacío por clase que en 3.1.3 no quedaba. El simulador no modela heaps: no le afecta.
- `short()` y la reserva: iguales. Se agregó `IS_FULL` (< 256 MiB libres); nuestro `press()` también lo prende 2 s (comparte `refused` en `look()`), pero en ≤ 9 GiB nadie lo lee.

Sin medir en el juego: todo lo de 3.1.4. El overlay de `v3-314-int` va sobre la release oficial **3.1.4**.

### v3.1.3 (29/12, 12 commits) — backtest

`--base v3.1.3 --fork origin/v3-313-int --backtest v3.1.2` (MEDIDO): 11 de 50 archivos cambiados, 3 sobre nuestras líneas (`VERSION`, `files_card.rs` `fetch_back`,
`hooks.rs` el reclaim). Fue la versión que **creó** el reclaim (`147079f0`) y el freno a soltar heaps en 8 GB (`ab5d27f3`): el fork se escribió encima.
Con dos versiones medidas, upstream toca entre un cuarto y la mitad de nuestros archivos con enganches **por versión**, y la zona de memoria en las dos.

## 4. Aportes candidatos a upstream (preparación; nada enviado)

Upstream acepta código de otros forks GPL y lo acredita en `native/NOTICE.md` (MEDIDO: 3.1.4 cita PRs y commits de TrustNo1/Darner, Mandy y otros).
Cada aporte que acepte es un enganche menos que mantener. Las líneas son las de `v3-314-int`; `R` = `native/crates/clancy-native-pc/src`.
Para aislar un parche: `git diff v3.1.4 v3-314-int -- <archivos>` y sacarle los comentarios «larp-leapfrog 3» y el prefijo `leapfrog3:` de los logs.

| # | Aporte | Commit nuestro | Parche mínimo | Evidencia | Falta antes de proponerlo |
|---|---|---|---|---|---|
| 1 | Nitidez por defecto 0.5 en el nativo | `cf3300a4` | `R/render/sharpen.rs:14` (`USUAL` 0.2 → 0.5) y `R/panels/f1/base/settings.rs:116` (el texto «0.2»). 2 líneas | MEDIDO: el otro motor usa 0.5 desde 2.0 (`crates/clancy-gpu/src/sharpen.rs`, `DEFAULT`, «0.2 until 2.0»); el nativo quedó en 0.2 también en 3.1.4 | captura lado a lado en el juego (FSR y sin upscaler); puede ser una elección del autor: preguntarlo como incoherencia entre motores |
| 2 | El nativo respeta `CLANCY_FSR_VERSION` | `6abffdc7` | `R/render/fsr.rs`: `OVERRIDE_VERSION` (86), `struct OverrideVersion` (113), `versions_with_ids` (305), `asked_version` y su test (322–340), la cadena en `Context::of` (438–455). ~48 líneas, un archivo | MEDIDO: el launcher manda la variable y el otro motor la usa (`crates/clancy-gpu/src/fsr.rs:493`); `git grep` en `native/` de 3.1.4 no la encuentra; test sin GPU en el CI | probar en una AMD que el log diga `FSR: version 3.1.x … as CLANCY_FSR_VERSION=3 asks` y que la imagen sea de FSR 3; el id 5 de `ffxOverrideVersion` está tomado del header de FidelityFX, sin ejecutar |
| 3 | Cuenta neta del lugar para ~~el reclaim y~~ `fetch_back` (el reclaim lo resolvió upstream en 3.1.6 con 128 MiB o sin lugar: proponer solo `fetch_back`) | `fcbc6066` (`fits`, `on_card`) | upstream: `R/render/hooks.rs:1056–1062` y `R/render/files_card.rs` `fetch_back` (`used + ROOM <= room` → `used − outside + ROOM <= room`), más leer `strayed::bytes()` antes. ~6 líneas sin `fork_room` | MEDIDO en el log: salieron 256 MiB y el uso de DXGI no bajó (sigue contando lo de afuera), así que pedir `uso + 384 ≤ budget` pide el lugar dos veces; con 86 MiB libres de mediana no se cumple nunca. Simulador: T6 de `LEAPFROG3-SIM.md` | **lo más valioso y lo menos probado**: una sesión en la RX 6600 que muestre `reclaimed residency` corriendo y lo de afuera bajando; medir cuánto frena cada reclaim (riesgo: 2,5 → 5,4 reclaims en 2 h en el simulador) |
| 4 | Log de la memoria que pide XeSS FG | `d8f1cad4` (parte) | `R/render/xess.rs:494–501`: un `tracing::info!` con `properties.buffers/textures/constants/descriptors`. 8 líneas | los campos ya los devuelve la librería de Intel y upstream no los muestra; sin riesgo (solo log) | ver el número en un log real, para decir cuánto pesa en 8 GB |
| 5 | XeSS FG se reanuda tras una pausa como en el otro motor | `d740656e` (parte) | `R/render/xess.rs`: `streak` (374), `resumes`/`steady` (411–435), ceros en 527 y 551, el orden prender-y-describir (572–580), `reset: … !ran` (598); test en `xess_tests.rs:13`. ~45 líneas | MEDIDO en el código: el otro motor lo hace así desde 2.0 (`CLANCY_XESS_FG_STEADY=resume`, `xefg.rs`); en el nativo el primer cuadro tras una pausa se describía con FG apagado y se perdía el «no hay cuadro anterior». Test sin GPU | `native/docs/PC_RENDER.md` dice que XeSS FG nativo solo se probó en una NVIDIA sin HDR: hace falta probarlo en la RX 6600 (salir de menú, video y carga) antes y después. Ojo con `b4dd0959` (3.1.3): upstream ya pausa FG antes de cambiar la cuenta de cuadros; proponerlo como continuación de eso |
| 6 | Soltar el bench de builds de rayos ocioso | `d8f1cad4` (parte) | `R/render/structures.rs:454–474` (`bench_tidy`) y su llamada en `R/render/recorder.rs:845`. ~25 líneas | INFERIDO del código: un bench > 32 MiB queda vivo si ese recorder no vuelve a construir | medir cuántos MiB devuelve en una sesión (`leapfrog3: bench: an idle ray-build bench of N MiB goes back`); sin ese número no se propone |

No candidatos por ahora: `fork_room` (track/squeeze), `fork_reserve`, `fork_stream` y el perfil `8gb` (grandes, sin probar en el juego, y upstream va por otro camino con
`texture_relief`); `CLANCY_FORK_RT` y el shader final (cambian la imagen).

Orden sugerido, cuando el jugador haya probado: 4 y 1 (triviales) → 2 → 5 → 3 con el log de la sesión como evidencia. Uno por PR, en inglés, con el log adjunto.
