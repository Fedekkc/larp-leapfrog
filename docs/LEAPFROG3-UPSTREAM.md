# larp-leapfrog 3: seguir a upstream

Upstream ([ka1qux/clancy-larp](https://github.com/ka1qux/clancy-larp)) saca versiones casi a diario (3.0.0 el 27/12, 3.1.0–3.1.2 el 28/12, 3.1.3 y 3.1.4 el 29/12)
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
   Si upstream reescribió la función donde enganchamos, no forzar: dejar ese enganche afuera, anotarlo en la sección 3 y rehacerlo aparte.
6. Texto que nombra la versión: `docs/LEAPFROG3-INSTALAR.md`, `docs/LEAPFROG3-OVERLAY-README.txt`, las dos primeras líneas de `docs/LEAPFROG3.md` y
   el comentario de `.github/workflows/leapfrog3-native.yml`. (El overlay ya saca la base de `VERSION`; los workflows ya corren en `v3-*`.)
7. Commit, push y CI: `gh run list -R Fedekkc/larp-leapfrog -b v3-NUEVO-int`, `gh run watch <id>`, `gh run view <id> --log-failed`.
   Tienen que quedar verdes `sim`, `native` y `launcher`. El paso «Whole crate tests» es informativo: fallan a veces ~11 tests que pierden la GPU WARP,
   `whoever_waits_lends_his_rank…` y `what_a_draw_wants_is_made_first`; no son regresiones.
8. Agregar la versión a la sección 3 de este doc (qué trajo, qué se superpone, qué supuesto cambia).
9. El jugador instala el overlay **sobre la release oficial de esa misma versión** (el `render.pipelines` y el pack son los de ella) y prueba. No se publica nada antes.

## 3. Qué trajo cada versión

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
| 3 | Cuenta neta del lugar para el reclaim y `fetch_back` | `fcbc6066` (`fits`, `on_card`) | upstream: `R/render/hooks.rs:1056–1062` y `R/render/files_card.rs` `fetch_back` (`used + ROOM <= room` → `used − outside + ROOM <= room`), más leer `strayed::bytes()` antes. ~6 líneas sin `fork_room` | MEDIDO en el log: salieron 256 MiB y el uso de DXGI no bajó (sigue contando lo de afuera), así que pedir `uso + 384 ≤ budget` pide el lugar dos veces; con 86 MiB libres de mediana no se cumple nunca. Simulador: T6 de `LEAPFROG3-SIM.md` | **lo más valioso y lo menos probado**: una sesión en la RX 6600 que muestre `reclaimed residency` corriendo y lo de afuera bajando; medir cuánto frena cada reclaim (riesgo: 2,5 → 5,4 reclaims en 2 h en el simulador) |
| 4 | Log de la memoria que pide XeSS FG | `d8f1cad4` (parte) | `R/render/xess.rs:494–501`: un `tracing::info!` con `properties.buffers/textures/constants/descriptors`. 8 líneas | los campos ya los devuelve la librería de Intel y upstream no los muestra; sin riesgo (solo log) | ver el número en un log real, para decir cuánto pesa en 8 GB |
| 5 | XeSS FG se reanuda tras una pausa como en el otro motor | `d740656e` (parte) | `R/render/xess.rs`: `streak` (374), `resumes`/`steady` (411–435), ceros en 527 y 551, el orden prender-y-describir (572–580), `reset: … !ran` (598); test en `xess_tests.rs:13`. ~45 líneas | MEDIDO en el código: el otro motor lo hace así desde 2.0 (`CLANCY_XESS_FG_STEADY=resume`, `xefg.rs`); en el nativo el primer cuadro tras una pausa se describía con FG apagado y se perdía el «no hay cuadro anterior». Test sin GPU | `native/docs/PC_RENDER.md` dice que XeSS FG nativo solo se probó en una NVIDIA sin HDR: hace falta probarlo en la RX 6600 (salir de menú, video y carga) antes y después. Ojo con `b4dd0959` (3.1.3): upstream ya pausa FG antes de cambiar la cuenta de cuadros; proponerlo como continuación de eso |
| 6 | Soltar el bench de builds de rayos ocioso | `d8f1cad4` (parte) | `R/render/structures.rs:454–474` (`bench_tidy`) y su llamada en `R/render/recorder.rs:845`. ~25 líneas | INFERIDO del código: un bench > 32 MiB queda vivo si ese recorder no vuelve a construir | medir cuántos MiB devuelve en una sesión (`leapfrog3: bench: an idle ray-build bench of N MiB goes back`); sin ese número no se propone |

No candidatos por ahora: `fork_room` (track/squeeze), `fork_reserve`, `fork_stream` y el perfil `8gb` (grandes, sin probar en el juego, y upstream va por otro camino con
`texture_relief`); `CLANCY_FORK_RT` y el shader final (cambian la imagen).

Orden sugerido, cuando el jugador haya probado: 4 y 1 (triviales) → 2 → 5 → 3 con el log de la sesión como evidencia. Uno por PR, en inglés, con el log adjunto.
