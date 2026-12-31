# larp-leapfrog 3: seguir a upstream

Upstream ([ka1qux/clancy-larp](https://github.com/ka1qux/clancy-larp)) saca versiones casi a diario (3.0.0 el 27/12, 3.1.0–3.1.2 el 28/12, 3.1.3 a 3.1.9 el 29/12, 3.1.10 y 3.1.11 el 30/12)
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
| 3. Nombres y números de upstream | (a) lo que nuestras líneas llaman por ruta (`super::strayed::bytes`), encontrado solo; (b) `tools/leapfrog3/upstream_watch.tsv`: los números que citan el fork y los docs (`ROOM`, `OUTSIDE`, `SHORT`, `CLOSE`, `ALWAYS`…) | una fila = cambió la **línea de definición**. Si cambia un número de (b), el doc que lo cita quedó viejo |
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

Con v3.1.8 (MEDIDO): la sección 1 marcó 21 archivos (11 son los `texts/*.txt` del launcher) y 5 «LIKELY CONFLICT»; el merge chocó en 2 (`VERSION`,
`views.rs`). **La sección 3 no marcó nada y sin embargo el merge no compilaba**: `textures.rs` entró solo con dos `sleeps()` (el de upstream y el
nuestro, con otra firma) y con los dos mecanismos de dormir enganchados uno detrás del otro en `of()`. La herramienta mira nombres que el fork *llama*,
no nombres que el fork *define* y upstream define también: cuando upstream agrega un módulo que hace lo mismo que uno nuestro, hay que leerlo entero.
Tampoco vio el cooldown nuevo del reclaim (una constante nueva, no una línea de definición cambiada): ahora está en `upstream_watch.tsv`.
Y **`Cargo.lock` de upstream quedó en 3.1.7** con `Cargo.toml` en 3.1.8 (los dos, el de la raíz y el de `native/`): el CI del launcher compila con
`--locked` y falla. Se corrigen a mano las 14 (raíz) y 16 (`native/`) líneas `version = "3.1.7"` de los paquetes `clancy-*`. Mirarlo en cada versión.

Con v3.1.9 (MEDIDO): la sección 1 marcó 9 archivos y 4 «LIKELY CONFLICT», y el merge chocó en esos 4 (`VERSION`, los dos `Cargo.lock` y `hooks.rs`,
justo en el reclaim). Esta vez los `Cargo.lock` de upstream **sí** estaban al día (los arregló él mismo después del tag 3.1.8, `a36e68db`; 14 y 16
paquetes en 3.1.9): se tomaron los de upstream. La sección 3 no marcaba nada antes de agregar las líneas nuevas al `.tsv`, y de nuevo lo importante
era un nombre que upstream **define** y hace lo que uno nuestro: `Space::pageables` contra nuestro `Space::fork_pageables`.

Con v3.1.11 (MEDIDO): la sección 1 marcó 30 archivos y 9 «LIKELY CONFLICT», y el merge chocó en esos 9. La sección 3 marcó 16 filas, 13 de ellas
«gone»: **cuando la mayoría de los nombres desaparece no hay que rehacer enganches, hay que borrar los nuestros**. Lo que no marcó, otra vez, fue lo que
upstream *agregó* y hace lo mismo que algo nuestro (`files_heat.rs` contra `fork_cold`, `BENCH_SMALL` contra el bench compartido). Los `Cargo.lock` vinieron al
día. También hubo un texto del launcher que en el fork era falso (`v_sharp_default_native`, «0,2»): mirar los textos que nombran un valor que el fork cambia.

Cuando un doc nuestro cite un número nuevo de upstream, agregarle una línea a `upstream_watch.tsv`.

## 2. Procedimiento, paso a paso

Nombres: la rama integrada sobre el tag `vA.B.C` es `v3-ABC-int` (`v3-314-int`). No se tocan `main`, las `v2-*` ni la integrada anterior.

1. `git remote add upstream https://github.com/ka1qux/clancy-larp` (una vez) y `python3 tools/leapfrog3/upstream_check.py --list`.
2. `python3 tools/leapfrog3/upstream_check.py --fetch vNUEVO --out /tmp/informe.md`.
3. Leer, del informe: los conflictos de la sección 2, las filas de la 3, y el diff de cada commit de la 4 que toque
   `files_card.rs`, `card.rs`, `strayed.rs`, `limit.rs`, `space.rs`, `structures.rs`, `textures.rs`, `stale.rs`, `hooks.rs`, `streamed.rs`, `xess.rs`, `fsr.rs`, `sharpen.rs`
   (`git show <sha> -- <archivo>`). Preguntas: ¿arregló algo que el fork también arregla? (entonces lo nuestro se va) ¿cambió algo que un doc da por cierto?
4. `git checkout -b v3-NUEVO-int origin/v3-ANTERIOR-int && git merge --no-ff --no-commit vNUEVO`.
   Merge y no rebase: la integrada tiene merges de las ramas de trabajo, y con merge la próxima vez `base..fork` sigue siendo «lo nuestro».
5. Conflictos: `VERSION` siempre (`<upstream>-leapfrog3.N`). En código, quedarse con **lo de upstream y volver a poner nuestro enganche encima**, nunca al revés.
   Después, aunque no haya conflicto: mirar las filas de la sección 3 (funciones duplicadas, constantes que el fork reusa para otra cosa). El nativo solo
   compila para Windows: lo verifica el CI (o la PC del jugador).
   Si upstream reescribió la función donde enganchamos, no forzar: dejar ese enganche afuera, anotarlo en la sección 3 y rehacerlo aparte.
6. Texto que nombra la versión: `docs/LEAPFROG3-INSTALAR.md`, `docs/LEAPFROG3-OVERLAY-README.txt`, las dos primeras líneas de `docs/LEAPFROG3.md` y
   el comentario de `.github/workflows/leapfrog3-native.yml`. (El overlay ya saca la base de `VERSION`; los workflows ya corren en `v3-*`.)
7. Commit, push y CI: `gh run list -R Fedekkc/larp-leapfrog -b v3-NUEVO-int`, `gh run watch <id>`, `gh run view <id> --log-failed`.
   Tienen que quedar verdes `tools`, `native` y `launcher`. El paso «Whole crate tests» es informativo: fallan a veces ~11 tests que pierden la GPU WARP,
   `whoever_waits_lends_his_rank…` y `what_a_draw_wants_is_made_first`; no son regresiones.
8. Agregar la versión a la sección 3 de este doc (qué trajo, qué se superpone, qué supuesto cambia).
9. El jugador instala el overlay **sobre la release oficial de esa misma versión** (el `render.pipelines` y el pack son los de ella) y prueba. No se publica nada antes.

## 3. Qué trajo cada versión

(Las secciones de 3.1.9 para atrás son historia: describen enganches, tablas y un simulador que 3.4 quitó.)

### v3.1.17 (31/12, 1 commit: `d89b16bb`) → rama `v3-3117-int`

- El conversor limpia más los programas de RX 6000 y RX 7000 (el pack de shaders se rehace: la primera preparación tarda más).
- Un pipeline que el driver rechaza por falta de memoria se vuelve a pedir (antes quedaba sin dibujar: piel negra).
- Las colas esperan lo que escribe la placa sin mirarlo una y otra vez (`CLANCY_NATIVE_RENDER_WORDS_WAKE`); cables enteros; más lugar para 55.000 objetos que cerraban el juego.
- Conflictos: solo `VERSION`.

### v3.1.13 a v3.1.16 (30 y 31/12, 4 commits) → rama `v3-3116-int`

- **3.1.15** `render/drivers_own.rs` (`CLANCY_NATIVE_DRIVERS_OWN`): la memoria *scratch* que el driver de AMD hace para cada cola pasa a contar más para Windows. Era
  lo primero que salía de una placa llena, y los programas que la usan quedaban 20 a 40 veces más lentos: el colapso de `6697dff1…` (niebla) y `39f0e9ae…` (GI).
- **3.1.14** remedio anterior al mismo problema (colas hechas de nuevo); 3.1.15 va a la causa. **3.1.13** arranque sin Resizable BAR y RX 7000.
- **3.1.16** menos tirones con 16 GB de RAM y avisos en pantalla (`panels/warns.rs`): placa pasada de su límite, RAM, procesador o placa al tope, disco lleno.
- `fetch_back` corta si falta lugar; barreras para los programas que arman bloques de textura (cuadrados de color en el piso y tatuajes).
- Conflictos: `VERSION` y `apps/game/src/main.rs` (`compile` de upstream, más nuestro `no-rays`).

Medido en la RX 6600 con 3.4 sobre 3.1.12: sin `CLANCY_FORK_TRACK`, 300 a 430 MiB afuera desde el minuto 6 y 11 a 23 fps; con `TRACK=1` y 300 MiB, 40 minutos con
0 MiB afuera y mediana de 34,6 fps. Por eso la receta lo lleva prendido.

### v3.1.12 (30/12, 1 commit: `14f879f`) → rama `v3-3112-int`

- `render/rays_packed.rs` (`CLANCY_NATIVE_RAYS_PACK`, solo en placas chicas): copia cada estructura de rayos de los archivos a su tamaño justo y, cuando la copia
  está lista, devuelve la primera. Según su comentario, ~900 MiB donde alcanzan ~330.
- `rays_turns.rs` (`CLANCY_NATIVE_RAYS_STEADY`): el cupo del motor para estructuras deja de achicarse con lo que espera sus cuadros.
- `limit.rs`: con más de 256 MiB de exceso la placa cuenta como llena a los 0,5 s, no a los 3. `files_card.rs`: salen hasta tres heaps a la vez.
- Conflictos: `VERSION` y `rays.rs` (campos de `Taken`, `rests` junto a `used`, la línea de `structures:`): van las dos partes. Con `CLANCY_FORK_RT=min` se saltean
  actualizaciones; las que se actualizan no se compactan, así que no se cruzan.

### v3.1.10 y v3.1.11 (30/12, 2 commits: `70536370`, `4dd41feb`) → rama `v3-3111-int`

MEDIDO leyendo los diffs. Las líneas son las de `v3-3111-int`; `R` = `native/crates/clancy-native-pc/src/render`.

**(a) 3.1.10: se va el reclaim, vuelve la memoria de rayos**
- **El reclaim completo se borró**: `ask_reclaim`, `take_reclaim_if_needed`, `reclaim_pageables` (`strayed.rs`), `split_pageables`, los tres `pageables()`,
  `Submission::with_idle` y el bloque de `hooks.rs`. `CLANCY_CARD_RECLAIM` ya no existe. **No lo reemplaza nada que traiga memoria**: queda `fetch_back`
  (`R/files_card.rs:1260`; ≥ 192 MiB afuera y 384 libres por 10 s, `:47`), que en 8 GB casi nunca corre. El título del commit dice por qué («no more memory
  recovery stops»): los tirones que causaba.
- **Bloques de rayos vacíos** (`R/field.rs:93` `goes`, `:98` `idle`): en Radeon (`STAYS_MAPPED`) se quedan mientras sobre lugar; con `card::short()` (< 768 MiB
  libres, `R/card.rs:316`) vuelven a los 300 cuadros vacíos, o a los 5 s y al menos 6 cuadros. Su comentario: retenerlos dejaba 1288 MiB tomados por 750 en uso.
  Riesgo en `LEAPFROG3-RT.md`: es desmapear otra vez lo que 3.1.9 dejó de desmapear por un «device removed».

**(b) 3.1.11: qué texturas salen** (`R/files_heat.rs`, `R/files_card.rs`)
- *Cuán fría es una* (`files_heat.rs:35`): 2 puntos por cada nivel fino que el motor no pide (máx 3 niveles; lo decide la distancia), 1 por cada vez que es 4×
  más grande que 64 KiB (máx 4), 1 si vino entera con un recurso. Nadie la tiene: 15. Está en una tabla que comparten todos los pases: 0. Caliente es ≤ 2
  (`:17`); fría para irse directo, ≥ 4 (`:19`).
- *Cuánto lee la placa* (`:44`): `bytes / 4^frío`. Sale el heap con la suma **más chica** y vuelve el de la más grande (`files_card.rs:1172` `turn_of`); antes, el
  menos lleno.
- *Cambio de lugares* (`files_heat.rs:52` `exchange`, `files_card.rs:1184` `weigh`, cada 1 s): una caliente al lado entra por una de la placa ≥ 2 puntos más fría; hasta
  96 texturas y un heap (16 MiB) por sentido; la que se movió se queda 30 s (`:56–59`). No pueden intercambiarse de ida y vuelta (su test).
- *Las recién llegadas* (`files_card.rs:1017`): una caliente puede tomar hasta 32 MiB de lo que se deja libre; una fría va al lado si hay algo caliente esperando.
- `CLANCY_CARD_RELIEF_COLD=0` vuelve al heap menos lleno. «What it brings in frames is not measured», dice su propia documentación.

**(c) 3.1.11: cuándo se está pasado** (`R/limit.rs`)
- Empieza con **64 MiB de más** (`:47` `MARGIN`) por 3 s; antes, con un byte. Se dejan libres **64 MiB** (`:56` `CLOSE`; antes 256, menos las muertas). Vuelven con 64 MiB
  además de lo que ocupan (`:66`; antes 128). Medido por ellos en logs de tres PCs: Windows saca algo en 1 de 20 miradas hasta 256 MiB de más, en 1 de 3 hasta 512
  y en 9 de 10 más allá.
- `card.rs`: `CLANCY_CARD_SIZE_MB` (`:233`), solo para tests: la placa cuenta como una más chica. `CLANCY_CARD_BUDGET_MB` no cambió de comportamiento, solo su
  documentación: limita lo que se usa, no el tamaño que decide lo demás.

**(d) 3.1.11: las estructuras de rayos esperan turno** (`R/rays_turns.rs`, `R/hooks_rays.rs:147`, `:241`)
- Con el cupo del motor lleno (lo contado + 1/32 ≥ el máximo) **y** la placa corta, entran 16 nuevas de archivos por cuadro (`rays_turns.rs:13`) y las demás esperan
  otro cuadro. Las que hace el motor (autos, gente) no esperan. Sigue así hasta que el cupo se vacía, aunque la placa afloje (`:29`), para no oscilar.
- Antes cada nueva echaba a otra que volvía a ser nueva: 1000–2500 builds por segundo y 300–750 MiB de más en placas de 8 GB (medido por ellos).
- `CLANCY_NATIVE_RAYS_WAIT=0` lo apaga. Y el espacio de los builds arranca en 8 MiB por contexto en ≤ 9 GiB (`R/structures.rs:11`; `CLANCY_NATIVE_BUILDS_ROOM_MB`).

**(e) 3.1.11: guarda para AMD** (`R/card.rs:147`): las colas que solo copian van sin barreras con el driver de AMD en Windows, porque una global ahí frenó placas
(`0x887A0006`). Lo que depende de otra copia va en una lista aparte (`files_card.rs:1792`, `carry.rs`). `CLANCY_COPY_QUEUE_BARRIER` lo fuerza. **Nos conviene mucho.**

**(f) Lo demás de 3.1.11**: 29 lugares del juego con fallas conocidas respondidos en vez de cerrarse (`title_faults.rs`, `CLANCY_FAULT_GUARD`), interiores sin objeto, entradas sin tipo y una
tarea que giraba para siempre (`engine/empty_interior.rs`, `entry_type.rs`, `unheld.rs`); Streamline devuelve su memoria al apagarse (NVIDIA); audio; launcher.

**Conflictos** (9: `VERSION`, `files.rs`, `files_card.rs`, `hooks.rs`, `limit.rs`, `rays.rs`, `strayed.rs`, `structures.rs`, `textures.rs`): se partió del archivo de upstream y se
repuso solo lo que queda. `files.rs`, `limit.rs`, `mapper.rs`, `card.rs`, `submit_tests.rs`, `structures_tests.rs` y `recorder_tests.rs` son **iguales a los de upstream**.

**Qué de lo nuestro se quitó, y por qué**

| Quitado | Por qué |
|---|---|
| Salvaguardas del reclaim (`fork_at_rest`, `fork_held`, `fork_quiet`, `fork_by_copies`, `BROKEN`, `fork_vital_again`), `CLANCY_FORK_RECLAIM` | no hay reclaim que cuidar |
| `CLANCY_FORK_SQUEEZE`, `fetch_now`, `ROOM_NET`, `believes`, nuestros umbrales de `fetch_back` | hacían lugar para el reclaim. `fetch_back` vuelve a ser el de upstream |
| `CLANCY_FORK_RELEASE` (`card::press`) | hacía contar la placa como corta 2 s; en 8 GB ya lo está, y ahora «corta» también decide los bloques y turnos de rayos |
| `fork_owner` salvo lo «vital» | decidía qué valía la pena traer |
| `CLANCY_FORK_COLD` | lo mismo que `files_heat.rs`, con otra señal |
| `CLANCY_FORK_BENCH`, `BENCH_SHARED` | con 8 MiB por contexto no queda de dónde ahorrar, y compartirlo era lo más riesgoso del fork |
| `CLANCY_FORK_RESERVE_MB` (192), `RETURN` | upstream bajó a 64 lo que se deja libre, y midió que con 192 se pierde 3 % de fps |
| `CLANCY_FORK_STREAM` | restaba lo que está al lado del presupuesto del streaming; ahora que algo frío esté al lado es lo normal |
| `CLANCY_FORK_SPARE` | apagado siempre; con menos repuesto que `LOW` podía crear y soltar heaps en ciclo |
| Prueba de presión, simulador | probaban y modelaban lo de arriba |

`CLANCY_FORK_TRACK` quedó, reescrito en `R/fork_track.rs`, **apagado**: choca con (c).

Sin medir en el juego: todo lo de 3.1.10 y 3.1.11.


### v3.1.9 (29/12, 3 commits; el de la versión es `9fd189ba`, los otros dos ponen `VERSION` y los `Cargo.lock` de 3.1.8 al día) → rama `v3-319-int`

MEDIDO leyendo el diff entero (308 líneas, 20 archivos). Las líneas son las de `v3-319-int`; `R` = `native/crates/clancy-native-pc/src/render`.
Atribuido en `native/NOTICE.md` a Mandy (OreoFR y MoonEyes), salvo el reclaim completo, que es del autor.

| Qué trae | Dónde | Para una RX 6600 de 8 GB |
|---|---|---|
| **Reclaim completo**: entran los heaps de buffers / datos de cuadro y, con lugar, los de texturas de archivos | `R/space.rs:2184`, `R/files_card.rs:1725`, `R/hooks.rs:1092` | **sí**: es lo que en las sesiones medidas quedaba afuera sin volver |
| **Tres guardas de ray tracing para Radeon** con driver de Windows, prendidas solas | `R/rays_far.rs` (nuevo), `R/rays.rs`, `R/field.rs`, `R/programs.rs`, `R/recorder.rs` | **sí**: una RX 6600 es `Radeon::Rdna2` (`R/card.rs:61`) |
| Las texturas **más cercanas** también preguntan su nivel | `engine/small.rs:32` | nunca piden más que antes (abajo) |
| Cierre: la cola de tareas ya no puede perder un trabajo ni dejar a alguien esperando | `system/tasks.rs` | no toca la memoria; menos cuelgues **al salir** |
| XMA: un cabezal estéreo roto ya no gira para siempre | `clancy-native-formats/src/xma.rs:931` | audio; un cuelgue menos |
| El plan de energía de Windows puede apagar la pantalla si el juego no pidió mantenerla | `system/window.rs`, `system/comfort.rs:59` | – |

**(a) El reclaim completo, en detalle** (MEDIDO en el código)

- *Cuándo*: no cambió (`R/strayed.rs:81`): ≥ 128 MiB afuera con `uso + 128 ≤ budget`, o ≥ 256 MiB afuera sin mirar el lugar; 60 s de descanso, o 10 s
  tras un salto de 32 MiB. No hay interruptor nuevo: `CLANCY_CARD_RECLAIM=0` apaga todo junto.
- *Qué heaps entran* (`R/hooks.rs:1074–1100`, en este orden en `v3-319-int`): (1) las texturas de render «vital» del fork, (2) los heaps de
  estructuras de rayos (`Field::pageables`, bloques de 2 MiB), (3) las demás texturas de render «hot», (4) **nuevo**: `Space::pageables`
  (`R/space.rs:2184`): **todos** los heaps enteros (arena de cuadro, copias duraderas) y **todos** los heaps de 4 MiB con algo adentro, si son memoria
  local de la placa (`DEFAULT`, `GPU_UPLOAD` o `CUSTOM` con pool `L1`); (5) **nuevo, solo si `uso + 128 MiB ≤ budget`** (`R/hooks.rs:1096`, el mismo
  `RECLAIM_ROOM`): `Card::pageables` (`R/files_card.rs:1725`), los heaps de texturas de archivos que están en la placa (`!beside`) y tienen algo.
  En upstream el orden es hot, rayos, buffers, archivos; el fork solo adelanta sus «vital». Las «cold» bajan a prioridad `LOW` como desde 3.1.6.
- *Cuánto*: en lo medido, `buf_mib` 1584–2188 MiB son 400–550 heaps de 4 MiB, más 175–290 bloques de rayos con `RT=min` (350–580 MiB), más las
  texturas hot: **2–3 GiB por reclaim**, contra ~0,5–1 antes. Sin tope por pasada: no hay rotación ni presupuesto de MiB.
- *Tandas* (`R/strayed.rs:35`, `:116`): `SetResidencyPriority HIGH` a todo de una vez, y después `Evict` + `MakeResident` **de a 16** (`RECLAIM_CHUNK`),
  una tanda detrás de la otra: 40–60 pares de llamadas. Cada heap está afuera solo entre su `Evict` y el `MakeResident` de su tanda.
- *¿Aquieta las colas antes de sacar heaps que la CPU escribe mapeados?* Upstream espera **las 5 colas del motor** (`Lists::with_idle`,
  `R/submit.rs:301`, hasta 2 s, con sus candados tomados: no entra ninguna lista nueva). **No** espera ni frena: la cola de la ventana, la cola que
  mapea memoria (`R/mapper.rs`, que nombra justo estos heaps en `UpdateTileMappings`), la cola de copias de las texturas de archivos
  (`R/files_card.rs:968`) ni **los hilos del juego que escriben en los buffers mapeados** (heaps `GPU_UPLOAD`, `R/space.rs:117`). O sea: el riesgo
  que nos hizo dejar `CLANCY_FORK_OWNER_BUFFERS=0` **upstream no lo evita: lo acepta**. No hay ninguna precaución en el código sobre las escrituras
  de la CPU.
- *¿Es peligroso?* INFERIDO, no medido: (1) Windows ya saca esos mismos heaps por su cuenta mientras el juego los escribe (es exactamente lo que
  cuenta `outside`), y el juego sigue: el mapeo de la CPU sobrevive a que el heap cambie de lugar. (2) `Evict` no invalida el puntero mapeado ni la
  dirección de GPU (el test de upstream `evict_and_make_resident_keeps_contents_and_address`, `R/strayed.rs`, lo prueba para un buffer `DEFAULT`
  en WARP; no para `GPU_UPLOAD` ni con escrituras a la vez). (3) Lo que la documentación de Microsoft prohíbe es que **la GPU** use un recurso
  mientras está evictado, y eso sí se puede asegurar. Lo que sigue sin documentar: escribir por el mapeo durante el `Evict`. **SUPUESTO** que es
  seguro por (1); la ventana es de microsegundos a milisegundos por tanda.
- *Cuánto tarda / tironea* (INFERIDO): si los heaps estaban en la placa, el par `Evict`/`MakeResident` casi no hace nada (Windows no llega a sacarlos):
  decenas de ms para 2–3 GiB. Lo que estaba afuera vuelve copiándose por el bus: con 450–513 MiB afuera, **0,1–0,3 s**. Peor caso, placa pasada del
  budget y Windows sacando de verdad cada tanda (`R/space.rs:71`: «0,25 ms por MiB» al soltar un heap): **~0,5–1,5 s** de cuadro congelado, hasta una
  vez por minuto (o a los 10 s). El log lo dice: `… in T ms`, y en `watch:` `rc_ms`/`rc_ms_max`.
- *Camino forzado en placa llena* (≥ 256 MiB afuera sin lugar): entran los buffers (HIGH) pero **no** los archivos. INFERIDO: al volver los buffers
  Windows saca otra cosa, y lo que queda con prioridad normal son las texturas de archivos y lo que duerme: puede cambiar «buffers afuera» por
  «archivos afuera», que duele menos (se leen menos por cuadro), y repetirse cada minuto. Es lo que hay que mirar en el primer log.

**¿Respeta las precauciones de nuestra auditoría?** (MEDIDO en el código de upstream, y qué quedó en `v3-319-int`)

| Precaución | Upstream 3.1.9 | En `v3-319-int` |
|---|---|---|
| Cola de la ventana quieta | no | **sigue** (`Screen::fork_at_rest`, `R/hooks.rs:1108`): XeSS/FSR/FG leen por ahí |
| La cola que mapea memoria | no | **reforzada**: antes solo se esperaba que terminara lo pedido; ahora además **no se le dice nada nuevo** hasta que todo volvió (`Mapper::fork_held`, `R/mapper.rs:400`). Con los heaps de buffers adentro, es la cola que los nombra todo el tiempo |
| La cola de las texturas de archivos | no (no es una de las 5) | **nueva** (`Card::fork_quiet`, `R/files_card.rs:1743`): la placa terminó con todo lo enviado y no sale ninguna lista mientras dura; si en 200 ms no terminó, **los heaps de archivos no entran esa vez** y lo demás sí (el log lo dice) |
| No tocar lo que mostró la ventana; las «vital» primero y a `MAXIMUM` después | no | **sigue** (`split_pageables`, `fork_vital_again`) |
| `outside` fantasma | no | **sigue** (`fork_room::believes`, `fork_owner`): más importante ahora, que un reclaim de más mueve 2–3 GiB |
| Lo que no vuelve se reintenta 200 veces y el reclaim se apaga | un reintento por ítem | **sigue** (`BROKEN`, `R/strayed.rs`) |
| Sin Resizable BAR (las escrituras van por una cola de copias propia, `R/carry.rs`) | no: `Space::pageables` incluye también esos heaps (`DEFAULT`) y nadie espera esa cola | **sigue la exclusión del fork** (`Space::fork_by_copies`, `R/hooks.rs`): ahí los heaps de buffers no entran al reclaim. Es el único punto donde no gana upstream; con Resizable BAR prendido no cambia nada. El log lo dice al arrancar: si aparece `PC renderer: the processor cannot write …'s memory in place (is Resizable BAR on in the computer's firmware?)`, la PC está en ese caso |
| Escrituras de la CPU en heaps mapeados durante el `Evict` | no | **no agregado**: habría que frenar los hilos del juego, y no hay dónde. Queda como riesgo aceptado de upstream (arriba) |

**(b) Las tres guardas de Radeon** (`R/rays_far.rs`). Las tres valen `radeon.is_some() && !wine` (`:29`): en una RX 6600 con el driver de AMD en
Windows están **prendidas sin poner nada**. `=0` apaga cada una, `=1` la fuerza en otra placa.

| Guarda | Qué problema | Qué hace | Costo |
|---|---|---|---|
| `CLANCY_RT_EMPTY_TOP` (`:34`, `R/rays.rs:533`, `:1022`) | cuelgues de Radeon al recorrer un TLAS de **0 instancias** (el que recibe todo programa cuya estructura no existe todavía, `Rays::nothing`) | ese TLAS «vacío» se arma con **una** instancia de un BLAS de **un** triángulo a 10 000 km (`FAR = 1e7`): ningún rayo lo alcanza, pero el recorrido ya no es el caso degenerado | un BLAS y un TLAS mínimos (KiB) dentro del primer bloque de 2 MiB, una vez al arrancar. Nada por cuadro |
| `CLANCY_RT_GATHER_BARRIER` (`:44`, `R/programs.rs:199`, `R/recorder.rs:1382`) | cuelgues en los `Dispatch` **indirectos** de los dos «gather lejanos»: `Primary_GatherVBuffer_WithFar` (`3592426e3e9142d8`, sondas de pantalla) e `IrradianceCache_GatherVBuffer_WithFar` (`b58eb3ca6ee46427`) | una barrera completa (`rays::barrier`: estructuras + memoria, `SYNC_ALL`) antes y otra después de cada dispatch indirecto de esos dos programas | 4 barreras globales por cuadro. INFERIDO: fracciones de ms; puede impedir que el driver solape esos dos pases con sus vecinos. Sin medir |
| `CLANCY_RT_STAYS_MAPPED` (`:39`, `R/field.rs:142`, `:229`) | `DEVICE_REMOVED` del driver cuando se **desmapean** tiles ociosos del buffer reservado de las estructuras | un bloque de 2 MiB que se quedó sin piezas **ya no se devuelve nunca** (antes: a los 300 cuadros). Vale para las estructuras y para los triángulos al lado (`Rays::pool`) | **memoria**: abajo |

- **¿`RT_STAYS_MAPPED` sube la memoria de rayos?** Sí: la deja en su **máximo de la sesión**. Los bloques vacíos se reusan (las direcciones quedan
  libres y con memoria detrás), así que no crece sin fin, pero nunca baja. Estimado con lo medido: con `RT=min` los rayos anduvieron entre 350 y
  580 MiB → queda en ~580 (**+0 a +230 MiB** según el momento, ~+100 de media si pasaba la mitad del tiempo en cada extremo; SUPUESTO el reparto); sin
  `RT=min`, 160 → 986: **hasta +800 MiB** al salir de una zona pesada. Más los triángulos (42 → 246 medidos: hasta +200 sin `min`). Con `RT=off`: nada
  (2 MiB fijos). El simulador lo modela con la columna `rays_mib` de la traza (`Physics::rays_stay`; filas «sin que los rayos se queden» de T7 y T11).
  Es el costo de no perder la placa: **no se toca**. Refuerza el caso de `RT=min`.
- **`rays_mib` / `rays_tri_mib` / `bench_mib` de `watch:`** (revisado): `rays_mib` y `rays_tri_mib` cuentan los **bloques con heap**
  (`Field::bytes().1 = backed × 2 MiB`, `R/field.rs:262`), no lo repartido: con la guarda siguen midiendo bien lo que hay en la placa, y pasan a ser un
  máximo que solo sube. `bench_mib` son los buffers de trabajo de los builds (`R/rays.rs:890`), que no son un `Field`: la guarda no los toca.
- **Con `CLANCY_FORK_RT=min`**: nada choca. `min` baja ajustes del motor y saltea actualizaciones; las tres guardas actúan igual. Menos pico de
  rayos = menos memoria retenida por `STAYS_MAPPED`.
- **Con `CLANCY_FORK_RT=off`**: (1) *triángulo inalcanzable*: la estructura vacía se arma igual al arrancar (`Rays::on_a_card` no mira nuestro modo), y
  con `off` **nadie la recorre**: los 64 programas vienen del pack sin rayos (todo rayo es un fallo sin trazar) y lo que todavía trazaría queda afuera.
  No choca: cambia el contenido de una estructura que esos programas no miran. **Nos conviene**: es la red para lo que upstream llama
  `CLANCY_NATIVE_RENDER_RAYS=0` y para cualquier programa que se nos escape, justo el caso que `fork_rt.rs` describe («an AMD card was seen not to
  come back from such a trace»). (2) *Barreras*: los dos gather son de los que el pack sin rayos reemplaza **con el mismo número**
  (`pack/.../ours.rs:53`, `:61`), así que siguen marcados `alone` y sus dispatches indirectos siguen entre barreras: inofensivo, mismo costo.
  (3) *`STAYS_MAPPED`*: sin builds no hay bloques que retener.
- **Con `bench_tidy` / `CLANCY_FORK_BENCH_SHARED`**: no se tocan. El bench (el de upstream por recorder o el compartido del fork) son buffers
  propios, no tiles del buffer reservado: `STAYS_MAPPED` no los retiene y `bench_tidy` los sigue soltando. Las barreras de los gather no pasan por
  el bench (son dispatches de programas del juego, no builds). INFERIDO del código; `BENCH_SHARED` sigue apagado en el perfil.

**(c) Texturas cercanas** (`engine/small.rs:32`, `:161`): un objeto con alguna parte más cerca que el primer umbral recibía el nivel más fino (3) **sin
preguntar**; ahora salta a donde los demás llaman a `level()` (`:17`), con su distancia. `level()` devuelve `3 − umbrales pasados − COARSER`, y multiplica
la distancia por el alivio de texturas (`texture_relief::farther`). Para un objeto cercano sin alivio y con el detalle de texturas en su máximo da 3:
**lo mismo que antes**. Cambia cuando el jugador bajó «detalle de texturas» (`COARSER` > 0, `settings/mod.rs:501`) o cuando upstream está aliviando
la placa: ahí lo cercano también baja. **En 8 GB no sube el uso: solo puede bajarlo** (INFERIDO del código; el nombre «near texture detail» del
commit se lee al revés). A cambio, con la placa apretada lo que está pegado a la cámara puede verse menos nítido que en 3.1.8.

**Conflictos y cómo se resolvieron** (MEDIDO):
- `VERSION` → `3.1.9-leapfrog3.3`. `Cargo.lock` y `native/Cargo.lock`: los de upstream (al día).
- `R/hooks.rs`, en el reclaim: upstream agrega `space.pageables()` y `files.pageables()` donde el fork agregaba `fork_pageables`. Quedó **lo de
  upstream** (todos los heaps de buffers; archivos con lugar), detrás del orden del fork, y la espera pasó de «ventana + mapper terminó» a «ventana +
  mapper frenado + cola de archivos frenada». El mensaje de upstream quedó igual.
- Entraron solos, revisados: `space.rs`, `files.rs`, `files_card.rs`, `rays.rs`, `recorder.rs`, `field.rs`, `programs.rs`, `rays_far.rs` y lo de `system/`.

**(a) Upstream ya lo cubre: qué de lo nuestro se quitó o se apagó**
- **`CLANCY_FORK_OWNER_BUFFERS`, `fork_owner::buffers_too`/`BUFFERS` y `Space::fork_pageables`: quitados.** Hacían lo mismo que `Space::pageables`
  (de a 64 MiB, rotando, apagado). No quedan dos caminos para los heaps de buffers. Ponerla no hace nada.
- **`fetch_now` (mudar texturas de archivos a memoria nueva al final de un squeeze): apagado mientras el reclaim de upstream esté prendido**
  (`R/files_card.rs`, en `budget`). El reclaim ya trae esos heaps donde están; mudar además las mismas texturas eran dos mecanismos sobre los
  mismos heaps. Con `CLANCY_CARD_RECLAIM=0` vuelve a mudar. El squeeze (`CLANCY_FORK_SQUEEZE`, apagado en el perfil) queda solo como «bajar el tope
  para hacer los 128 MiB que el reclaim de archivos pide». El código de `fetch_now` sigue: quitarlo es rehacer `fork_room` y su simulador, y conviene
  hacerlo con un log que confirme que el reclaim de archivos trae lo que promete.
- `Mapper::fork_through` → reemplazado por `fork_held`.
- **Siguen**: `fork_beds` (dormir) sin cambios; `fork_owner` (cuenta de muertas, `fits`, `held_back`, «vital»); `fork_room` (track, release, believes).

**(b) Choques**: un solo reclaim y una sola lista de heaps (la de upstream). Lo que se superpone y se dejó: `CLANCY_FORK_RELEASE` suelta heaps de
buffers **vacíos** cuando hay memoria afuera, y el reclaim de upstream solo toma los que tienen algo (`t.used > 0`): no pisan los mismos heaps.
`stale.rs` pone `MINIMUM` a las muertas y el reclaim `HIGH` a los buffers: de upstream consigo mismo.

**(c) Supuestos del simulador que cambian** (`Upstream::V319`, `sim/src/model.rs`; tablas rehechas)
- «El reclaim alcanza lo que salió»: 50 % hasta 3.1.8 → **70 %** (sin lugar: + buffers) y **80 %** (con 128 MiB libres: + archivos). De dónde sale,
  en `LEAPFROG3-SIM.md`. T7 y T11 lo barren (50 % también en 3.1.9; 0 %; 100 %).
- `Physics::rays_stay`: en una Radeon la memoria de rayos es el máximo de la sesión.
- `upstream_watch.tsv`: nuevos `space.rs pageables`, `files_card.rs pageables`, `rays_far.rs stays_mapped`/`far`/`GATHERS`, `field.rs KEPT`,
  `small.rs level`.

Sin medir en el juego: todo lo de 3.1.9. El overlay de `v3-319-int` va sobre la release oficial **3.1.9**.

### v3.1.7 y v3.1.8 (29/12, 4 commits) → rama `v3-318-int`

MEDIDO con la herramienta y leyendo los diffs. Las líneas son las de `v3-318-int`; `R` = `native/crates/clancy-native-pc/src/render`.

| Commit | Qué trae | Para una RX 6600 de 8 GB |
|---|---|---|
| `8308b0a7` (3.1.8) | **las texturas de render muertas duermen en RAM y se sacan de la placa con `Evict`** (`R/asleep.rs`, nuevo); **reclaim a los 10 s** si salieron 32 MiB más desde el anterior; aviso de ReBAR apagado en Intel Arc (launcher) | **sí**: es lo mismo que nuestro `CLANCY_FORK_SLEEP`, hecho por el autor y **prendido por defecto** |
| `2ab16e27` (3.1.7) | los datos duraderos de cuadro (`R/cached.rs`, `R/space.rs`) se reservan con `MEM_WRITE_WATCH` y se copian solo las páginas de 4 KiB escritas (`GetWriteWatch`); si falla, copia entera como antes. `CLANCY_WRITE_WATCH=0` lo apaga; en Wine no se usa | tiempo de procesador por cuadro, no memoria de la placa. INFERIDO: menos trabajo en el hilo que termina el cuadro. Sin medir |
| `ed4944e7` | teclas de Clancy editables con TrueKeys activo; F9/F10 se pueden capturar (launcher) | no toca el nativo |
| `ab5db4b4` | versión 3.1.7 | – |

**`8308b0a7`, dormir, en detalle** (MEDIDO en el diff; atribuido en `native/NOTICE.md` a Mandy, de OreoFR):
- *Cuándo* (`R/asleep.rs:68`): placa de ≤ 9 GiB (`card::small`, `R/card.rs:307`) **y** `card::short()` (`R/card.rs:302`): menos de 768 MiB libres bajo el
  budget, y desde ahí hasta que haya 1024 (`SHORT`/`NOT_SHORT`, `:234`). En una RX 6600 con budget ~6,6 GiB y uso > 5,8 eso es **casi siempre**. Además
  el mundo tiene que estar dibujándose (`stale::drawing`, `R/stale.rs:33`: 8 imágenes anchas escritas en los últimos 16 cuadros): no en menús ni cargas.
- *Qué es «muerta»* (`R/textures.rs:653` `over_with`): lo que `stale::over_with` ya marcaba (imagen del tamaño del cuadro sin escribirse hace 1200
  cuadros y que no es una de las del cuadro; o 3600 cuadros y pisada por otra o más grande que el cuadro), **y además** 2D, sin multisample, sin
  gemelas (las de depth con copia para shaders quedan afuera), ≥ 1 MiB (`RESTS`, `:40`), dibujable y que el procesador del título no lea en el lugar.
- *Cuánto por pasada*: **una** textura, la más grande. Se le hace una copia (`CopyResource`, `R/asleep.rs:85`) a una textura sustituta en RAM visible
  para la placa (heap `L0`, `limit::ordinary`, `R/textures.rs:679` `stand_beside`; solo si la PC tiene RAM de sobra, `limit::ordinary_has`), se esperan
  **8 cuadros** (`FRAMES`, `R/asleep.rs:17`) y se da vuelta (`sleeps`, `R/textures.rs:705`); al cuadro siguiente busca otra. O sea ~1 cada 9 cuadros,
  **sin tope de MiB por minuto**. Si no encuentra ninguna, o no puede crear la sustituta, espera 300 cuadros (`QUIET`).
- *Las vistas* (`R/views.rs:1351` `rests`): la textura sale de los libros; cada slot **persistente** que la mostraba (anotados desde ahora en
  `seen_in`, `:423`) se vuelve a escribir y pasa a mostrar la sustituta; los slots de un solo draw que se escriban después también (`:1624`). **Solo
  lectura (SRV)**: una vista para escribir desde un shader (UAV) persistente queda mostrando nada y anotada como «no nacida»; una UAV de un draw, o
  quien la ata como destino o depth, o quien copia **hacia** ella, la despierta (`Textures::of` → `awake`). Quien copia **desde** ella lee la sustituta
  (`R/transfer.rs:750`). Depth sin gemelas entra si su formato se puede crear sin la marca de depth; si no, `an old picture stays on the card` y sigue.
- *El `Evict`* (`R/textures.rs:769` `off_the_card`, llamado en cada fin de cuadro): 6 cuadros después de dar vuelta las vistas (`FRAMES` de
  `textures.rs`, el mismo plazo con que upstream libera texturas), si nadie la escribió mientras tanto. No mira el resultado de `Evict`.
- *Despertar* (`awake`, `:743`): cuando alguien la va a escribir. `MakeResident` (un intento, en el hilo que la pide), vuelve a los libros, y
  `Views::born` vuelve a apuntar las vistas a la original y jubila la sustituta. Si `MakeResident` falla, la textura se descarta y se hace otra vacía
  (se iba a escribir igual).
- Interruptor: `CLANCY_NATIVE_PICTURES_SLEEP=0` (`R/asleep.rs:21`). Línea del log (la de texturas, por minuto): `N old pictures with M MiB left a
  full card, K came back`.

**El reclaim más rápido** (`R/strayed.rs:30–33`, `:81` `take_reclaim_if_needed`): la regla es la de 3.1.6 (≥ 128 MiB afuera con 128 libres, o ≥ 256 sin
mirar el lugar). Lo nuevo es el descanso: **10 s en vez de 60** si afuera hay ≥ 32 MiB **más** que cuando corrió el reclaim anterior
(`RECLAIM_SPIKE_COOLDOWN`, `RECLAIM_SPIKE_BYTES`); si no, 60 s como antes. La cadencia de la cuenta de «afuera» (cada 3 s) no cambió.

**¿Respeta las precauciones de nuestra auditoría?** (MEDIDO en el código de upstream, antes de tocar nada)

| Precaución | Upstream 3.1.8 | En `v3-318-int` |
|---|---|---|
| No tocar lo que mostró la ventana (su cola no es del motor; XeSS/FSR/FG leen ahí) | **no**: `over_with` no sabe qué mostró la ventana | agregado: `fork_beds::stays` (`R/textures.rs:664`), con las `vital` |
| `Evict` solo cuando la placa terminó con todo lo que pudo leerla | a medias: espera 6 cuadros contados, no pregunta a las colas | agregado: además `Lists::through(desde que se dieron vuelta las vistas)` (`fork_beds::ready`, `R/textures.rs:779`): lo mismo que hacía nuestro `put_away` |
| Cola de la ventana y mapper quietos antes del `Evict` | no | **no agregado**: la ventana no lee lo que nunca mostró (fila 1) y el mapper nombra heaps, no texturas propias; frenar las colas una vez cada 9 cuadros sería un tirón continuo. En el reclaim sigue como estaba |
| Lo que vuelve, vuelve seguro | un intento de `MakeResident`; si falla se pierde el contenido, no la placa (la textura se rehace) | igual que upstream; contado (`woke_lost`) |
| Freno si lo «muerto» no lo estaba | no hay | agregado: más de 6 despertares en un minuto → no duerme ninguna por 10 minutos, y a la tercera vez ninguna más en la sesión (`fork_beds::woke`) |
| `outside` fantasma / reclaim de más | no hay (y el descanso de 10 s lo agrava: un salto fantasma de 32 MiB dispara otro) | sigue el filtro del fork (`believes`, 4 miradas): al reclaim se le pasa lo que se cree y hace falta |

**Riesgo en una RX 6600** (INFERIDO; nada de esto se midió en el juego):
- *Colgar la placa*: bajo. El camino es más prudente que un `Evict` a secas: nadie tiene una vista de la original cuando sale, y quien la quiere
  escribir la pide primero. Lo que quedaba abierto (ventana, plazo contado en cuadros) es lo que se agregó arriba.
- *Rendimiento*: una «muerta» que en realidad se lee todos los cuadros (la imagen congelada detrás de un menú, según el propio `stale.rs`) pasa a
  leerse de RAM por el bus (PCIe 4.0 **x8** en esa placa). Una pantalla entera por cuadro son ~30 MiB: se nota poco. Varias a la vez, no se sabe.
- *RAM*: cada dormida ocupa su tamaño en RAM compartida («beside» de DXGI sube lo que baja el uso). Con 16 GB y el juego en ~10, 250 MiB más cuentan.
- *Ritmo*: sin tope por minuto, al cruzar los 768 MiB libres por primera vez duerme todo lo muerto en segundos (una copia de pantalla cada 9 cuadros).
- *Si el contador de «afuera» contara lo evictado* (SUPUESTO que no: lo evictado no es memoria compartida con la placa): aparecería un `outside`
  fantasma del tamaño de lo dormido y un reclaim cada 10–60 s. Mirar `out_mib` contra `asleep_mib` en el primer log.

**Conflictos y cómo se resolvieron** (MEDIDO):
- `VERSION` → `3.1.8-leapfrog3.3`.
- `R/views.rs`: se tomó **entero el de upstream** (`seen_in`, `empty`, `rests`, `stand_in_for`) y se le volvió a poner lo único nuestro que no era de
  dormir: `Views::vital`. Se fueron `Naps`, `doze`, `wake`, `is_napping` y el `Asked` dentro de `Keep::Ours`.
- `R/textures.rs` entró solo y mal (dos `sleeps`, dos despertares en `of()`): quedó el de upstream. Se fueron `Sleeper`, `sleepers`, `wanted`, `doze`,
  `dozes`, `put_away`, `wake`, `wake_those`, `wakes_soon`; `get`, `fitting`, `of` y `let_go` volvieron a ser los de upstream.
- Se borraron `R/fork_sleep.rs`, `R/sleep_tests.rs` (y su paso del CI), `Used::asked`/`is_asked_for` (`stale.rs`), `SMALL_WINDOWS` (`space.rs`), la entrada
  `CLANCY_FORK_SLEEP` del perfil, `fork_owner::dead_to_go`, y en `recorder.rs` el despertar por slot y el `|| fork_sleep::any()`.
- Entraron solos, revisados: `hooks.rs` (su `beds.frame` junto a nuestro reclaim), `strayed.rs` (su descanso de 10 s con nuestro `BROKEN` y
  `should_reclaim`), `stale.rs`, `card.rs`, `space.rs`/`cached.rs`, `recorder.rs` (`on_rest`), `transfer.rs`, el launcher y los 11 `texts/*.txt`.
- `Cargo.lock` (raíz) y `native/Cargo.lock`: 3.1.7 → 3.1.8 a mano (arriba).

**(a) Upstream ya lo cubre: qué de lo nuestro se quitó**
- **`CLANCY_FORK_SLEEP` entero.** No quedan dos mecanismos de dormir. Diferencias de técnica: el nuestro anulaba las vistas (quien leía sin avisar veía
  negro) y despertaba al leer; el de upstream deja una copia legible en RAM y despierta solo al escribir. El de upstream es mejor en eso: no hay
  camino de lectura que pueda quedar en negro. El nuestro tenía tope de 128 MiB por minuto y pedía 600 cuadros más de espera; upstream no.
- Lo que quedó del nuestro son **cuatro salvaguardas sobre el camino de upstream** (`R/fork_beds.rs`, 120 líneas con sus tests, y 5 enganches de una
  línea en `asleep.rs` y `textures.rs`): la tabla de arriba, más los contadores de la línea `watch:`. Con `CLANCY_FORK=0` no hacen nada.
- `fork_owner` sigue (cuenta qué de lo de afuera son muertas), pero ya no le pide a nadie que duerma nada: las muertas dormidas salen de
  `limit::behind`, así que lo que el owner da por «muertas afuera» baja solo a medida que duermen.

**(b) Choques**: un solo dormir (upstream), un solo reclaim (upstream, con nuestros resguardos), una sola cuenta de `outside`. El reclaim no toca las
dormidas: `split_pageables` recorre los libros y ellas no están (MEDIDO). `stale::put_behind` tampoco las ve: `tex_over_mib` de la línea `watch:` baja
cuando duermen, y lo dormido está en `asleep_mib`.

**(c) Supuestos del simulador que cambian**
- `Upstream::V318` en `sim/src/model.rs`: mientras la placa está corta las muertas dejan de contar en el uso (SUPUESTO: 3/4 de ellas pueden dormir, a
  32 MiB/s) y el reclaim descansa 10 s tras un salto de 32 MiB. `Physics.pictures_sleep`/`card_reclaim` son los dos interruptores de upstream.
  `Fork.sleep` se fue con `CLANCY_FORK_SLEEP`. **Las tablas se rehicieron**; T11 compara 3.1.6 con 3.1.8 y T12 es la sesión medida (ver `LEAPFROG3-SIM.md`).
- `limit::left_for_files` reserva `max(256 − muertas, 64)` MiB cuando la placa está pasada: con las muertas dormidas la reserva sube de 64 a 256 y
  **salen más texturas de archivos de la placa** (el simulador lo muestra: «MiB a RAM» 6777 → 7723 sin fork). Es de upstream consigo mismo.
- `upstream_watch.tsv`: nuevos `RECLAIM_SPIKE_COOLDOWN`, `RECLAIM_SPIKE_BYTES`, `asleep.rs` `FRAMES`/`QUIET`/`on`, `RESTS`, `card::small`, `over_with`,
  `sleeps`, `off_the_card`, `stale::drawing`.

Sin medir en el juego: todo lo de 3.1.7 y 3.1.8. El overlay de `v3-318-int` va sobre la release oficial **3.1.8**.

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
| 4 | Log de la memoria que pide XeSS FG | `d8f1cad4` (parte) | `R/render/xess.rs:494–501`: un `tracing::info!` con `properties.buffers/textures/constants/descriptors`. 8 líneas | los campos ya los devuelve la librería de Intel y upstream no los muestra; sin riesgo (solo log) | ver el número en un log real, para decir cuánto pesa en 8 GB |
| 5 | XeSS FG se reanuda tras una pausa como en el otro motor | `d740656e` (parte) | `R/render/xess.rs`: `streak` (374), `resumes`/`steady` (411–435), ceros en 527 y 551, el orden prender-y-describir (572–580), `reset: … !ran` (598); test en `xess_tests.rs:13`. ~45 líneas | MEDIDO en el código: el otro motor lo hace así desde 2.0 (`CLANCY_XESS_FG_STEADY=resume`, `xefg.rs`); en el nativo el primer cuadro tras una pausa se describía con FG apagado y se perdía el «no hay cuadro anterior». Test sin GPU | `native/docs/PC_RENDER.md` dice que XeSS FG nativo solo se probó en una NVIDIA sin HDR: hace falta probarlo en la RX 6600 (salir de menú, video y carga) antes y después. Ojo con `b4dd0959` (3.1.3): upstream ya pausa FG antes de cambiar la cuenta de cuadros; proponerlo como continuación de eso |

(Los que faltan en la numeración, la cuenta neta del lugar y el bench ocioso, perdieron su objeto en 3.1.10 y 3.1.11.) Candidato nuevo, sin probar: las salvaguardas de
`fork_beds.rs` (no dormir lo que mostró la ventana; esperar a la placa antes del `Evict`), que upstream sigue sin tener.
No candidatos: `CLANCY_FORK_RT` y el shader final (cambian la imagen).

Orden sugerido, cuando el jugador haya probado: 4 y 1 (triviales) → 2 → 5. Uno por PR, en inglés, con el log adjunto.
