# Liberador de VRAM (`CLANCY_FORK_LIBERADOR=1`, apagado por defecto)

Rama `v2-vram-liberador` (desde `v2-int`). Código: `crates/clancy-gpu/src/forkfree.rs`.

## Qué existía (archivo:línea en esta rama)
- Prioridades fijas al crear: `residency.rs:1-30,154-205` (RT/depth HIGH, UAV elevada, texturas de solo lectura NORMAL, staging LOW); pool de alias HIGH (`poolheap.rs:~655`).
- **Heaps de tiles de buffers reservados en LOW** (`heaps.rs:351`, `Kind::CardTiles`): geometría/estructuras de RT que se leen cada frame. En el log MEDIDO hay 9 heaps de tiles (~980 MB en uso). INFERIDO: es lo primero que WDDM saca de la placa.
- Reloj de último uso: `host.rs:715` `moment`, `:735` `note_used`, `:746` `long_ago`; solo lo usaba `shadow.rs:85/2023/5222` (copias de memoria del título, `let_go_idle` ~`shadow.rs:1790`).
- Cada textura que lee o escribe un draw, una copia o un target pasa una vez por lista por `HostList::uses` (`host.rs:~11960`; llamadas en `draw.rs:7695/7740`, `texture.rs:165`, `list.rs:1184`).
- El gobernador achica el presupuesto de streaming del título en `forkvram.rs:135-150` (`plan`: `base - k*step`, piso 2300 MB) → `forkvram.rs:213` `pager::fork_set_pool(pool)` → `pager.rs:199` `lowered_now()` (usado en `pager.rs:667`). Eso es lo que dejó al título pidiendo cargas rechazadas.

## Qué se agregó
- `forkfree.rs:166` `used()`: `HostList::uses` (`host.rs:11962`) anota el último uso en la textura (`resource.rs:1310-1316`, campos `fork_*`) y registra las candidatas: commiteadas, de solo lectura, no en el pool de alias (`resource.rs:1740`, `poolheap.rs:262` `is_pooled`). Si estaba bajada, vuelve a NORMAL en el hilo que graba, antes del submit.
- `forkfree.rs:302` `tick()` (cada línea de frame, unos 5 s): con el uso por encima de `budget - MARGIN`, a lo que no se usó en `COLD_S` le pone LOW y a lo que no se usó en `MIN_S` le pone MINIMUM (un solo `SetResidencyPriority` por lote). Tiene histéresis: NORMAL para todo tras `CALM_S` por debajo de `línea - HYST`.
- Lo caliente se sube a HIGH: los heaps de tiles (`heaps.rs:348`) y los heaps de vistas visibles por shaders (`descriptor/host.rs:415`). No se usa MAXIMUM porque no está garantizado.
- Gobernador corregido: con el liberador, `forkvram.rs:159` no baja el detalle de texturas ni el pool, y solo suelta los mips guardados (`mips.rs:1707`, una caché de niveles que el título ya soltó). Además `pager.rs:215` rechaza cualquier presupuesto distinto de 0 y lo cuenta.
- Huecos: `heaps.rs:716` `fork_sparse()` cuenta los heaps con menos de 10 % en uso. **No se mueve nada**: las direcciones GPU de esos buffers están en estructuras del título y de la capa y en las BLAS/TLAS, y moverlos obliga a reescribir cada referencia.
- Línea `fork liberador:` cada `LOG_S`: uso/budget/exceso, texturas seguidas (MB calientes / NORMAL / LOW / MINIMUM), llamadas ok/falladas, heaps subidos, mips guardados, rebajas de pool rechazadas y heaps con <10 %.

Variables: `CLANCY_FORK_LIBERADOR=1`; `_COLD_S` (20), `_MIN_S` (120), `_MARGIN_MB` (128), `_HYST_MB` (256), `_CALM_S` (60), `_BATCH` (4096), `_HOT` (1), `_SHED` (1), `_LOG_S` (5).

## Sin Evict/MakeResident explícitos
Los shaders llegan a las vistas por índice dentro del heap entero (bindless), así que la capa no sabe de antemano todo lo que lee una lista. Si la placa lee algo desalojado, se cae el dispositivo (device removed). Por eso solo se usan prioridades: lo degradado se sigue leyendo, más lento.

## Esperado (INFERIDO, sin medir)
- Las texturas objeto (994 MB) son candidatas. Si 30-60 % están frías, WDDM tiene 300-600 MB para degradar antes de tocar lo caliente. Los heaps de tiles (~1 GB) dejan de ser su primera opción.
- Si lo degradado deja de ser lo que se lee cada frame, la espera por la GPU (17,2 ms al final) debería volver cerca de los 7-9 ms del principio, o sea 2-4 fps. El exceso de ~900 MB no baja con esto: solo cambia **qué** queda en memoria del sistema.
- Soltar los mips guardados libera lo que muestre `kept mips` (0 a unos cientos de MB).

## Riesgos
- Device removed: bajo, porque nada se desaloja a mano y las llamadas de prioridad que fallan se cuentan y se ignoran.
- Cuelgues: el pool del título ya no se reduce.
- Texturas borrosas: no deberían aparecer, porque no se baja el detalle.
- Tirones: puede aparecer uno al volver a una zona con texturas en MINIMUM (las trae WDDM).
- Los shaders que leen el heap entero sin pasar por `uses` pueden leer texturas marcadas como frías: sería más lento pero correcto.
- Los streamed (heaps D3D12MA) y las copias del título (`shadow.rs`) todavía no se tocan.

## Qué probar primero
1. `CLANCY_FORK_LIBERADOR=1` solo, sin `CLANCY_FORK_VRAM` ni `CLANCY_FORK_PRESSURE`, 60+ min. Comparar "ms waiting for the GPU" y "PC's shared" contra la sesión de 108 min.
2. Si mejora poco: `_COLD_S=10 _MIN_S=60`.
3. A/B de `_HOT=0` para aislar el efecto de los tiles.
