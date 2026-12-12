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
- Lo caliente se sube a HIGH: solo los heaps de tiles (`heaps.rs:348`, `ID3D12Heap`, por `residency::set_heap`). **Los heaps de vistas visibles por shaders ya no se tocan** (ver "Crash al arrancar"). No se usa MAXIMUM porque no está garantizado.
- Gobernador corregido: con el liberador, `forkvram.rs:159` no baja el detalle de texturas ni el pool, y solo suelta los mips guardados (`mips.rs:1707`, una caché de niveles que el título ya soltó). Además `pager.rs:215` rechaza cualquier presupuesto distinto de 0 y lo cuenta.
- Huecos: `heaps.rs:716` `fork_sparse()` cuenta los heaps con menos de 10 % en uso. **No se mueve nada**: las direcciones GPU de esos buffers están en estructuras del título y de la capa y en las BLAS/TLAS, y moverlos obliga a reescribir cada referencia.
- Línea `fork liberador:` cada `LOG_S`: uso/budget/exceso, texturas seguidas (MB calientes / NORMAL / LOW / MINIMUM), llamadas ok/falladas, heaps subidos, mips guardados, rebajas de pool rechazadas y heaps con <10 %.

Variables: `CLANCY_FORK_LIBERADOR=1`; `_COLD_S` (20), `_MIN_S` (120), `_MARGIN_MB` (128), `_HYST_MB` (256), `_CALM_S` (60), `_BATCH` (4096), `_HOT` (1), `_SHED` (1), `_LOG_S` (5).

## Crash al arrancar (v2.0.0, `play.liberador_crash.log`) y arreglo
MEDIDO (log): 17:37:55.002 se inicializan los parámetros (`fork liberador: on`, hot=true); desde .425 todo create falla con 0x887A0005; .493 `SetResidencyPriority failed ... 0x80070057 n=1`; .501 `host descriptor heap: its slots not made null` (el paso siguiente a crear el heap de vistas, `descriptor/host.rs` `fill_null`); .503 device removed, razón `0x887A0001 DXGI_ERROR_INVALID_CALL`. Sin el liberador, la misma build anda 108 min.

INFERIDO (por la secuencia; sin capa de debug): la llamada inválida es la **primera** del liberador: `hot_made` (`descriptor/host.rs:415` de la versión anterior → `forkfree.rs` `set_many`) con `SetResidencyPriority(1, [heap de vistas shader-visible de 2 097 152 vistas = 64 MB], [HIGH])`. El heap se creó bien (no hubo `host view heap: not made`); la llamada tardó unos 490 ms, el dispositivo se cayó en el medio (.425) y volvió E_INVALIDARG (.493). El WARN sale tarde porque se emite cuando vuelve la llamada, no porque haya sido otra. `tick()` no corrió nunca (no hay ninguna línea `fork liberador: card's own ...`), así que no se tocó ninguna textura. `used()` solo llama si una textura ya se había bajado, cosa que tampoco pasó.

Regla: `ID3D12Pageable` *"does not strongly indicate whether the application can manipulate the object's residency"* (Microsoft, ID3D12Pageable). Los heaps de descriptores shader-visible son del driver: puede subasignarlos dentro de un heap de hardware más grande y ubicarlos en memoria write-combined de la placa (Microsoft, *Shader visible descriptor heaps*). La doc de `SetResidencyPriority` no los prohíbe en forma explícita (`MakeResident` incluye "Descriptor Heaps" entre los objetos admitidos), así que esto es una falla del driver AMD/RDNA 2 frente a esa llamada, no una regla escrita. Por eso el liberador se limita a lo que siempre es memoria propia: `ID3D12Heap` y recursos commiteados.

Arreglo:
- `descriptor/host.rs:415`: ya no se fija prioridad sobre el heap de vistas.
- `forkfree.rs:190` `ObjKind`, `:213` `admissible`, `:228` `batch_admissible`: solo `Heap`/`Committed`, prioridad en `MINIMUM..=HIGH`, y del mismo dispositivo (`:258` `of_device`, identidad COM de `GetDevice`). Un lote pasa entero o no pasa ninguno. Se agregó `debug_assert!` y el mismo chequeo en release.
- `forkfree.rs:239` `texture_kind`: si el recurso está en el pool de alias es placed; si no tiene `GetHeapProperties`, es reserved. Solo se toma como candidata una textura commiteada (`resource.rs:1740`).
- `forkfree.rs:269` `disable`: ante la primera llamada rechazada o fallida loguea un ERROR con el motivo y `GetDeviceRemovedReason`, y el liberador no vuelve a llamar en toda la sesión (no reintenta). La línea dice `on` / `off after a refused or failed call`.
- Tests: `forkfree.rs` `only_heaps_and_committed_resources_are_given_a_priority`, `priorities_out_of_minimum_to_high_are_refused`, `another_device_is_refused_and_a_batch_goes_whole_or_not_at_all` (incluye el lote del crash) y `the_liberadors_priorities_are_admissible`.
- `_HOT=0`: el liberador no llama a nada al arrancar; solo prioriza texturas commiteadas cuando hay presión. `_HOT=1`: además pasa los heaps de tiles a HIGH por `residency::set_heap`, que es la misma llamada que ya se usaba sin problemas para los heaps `Card`/`CardLong` (MEDIDO: 108 min). En ninguno de los dos modos queda alguna llamada sobre heaps de descriptores, recursos placed o reserved.

## Sin Evict/MakeResident explícitos
Los shaders llegan a las vistas por índice dentro del heap entero (bindless), así que la capa no sabe de antemano todo lo que lee una lista. Si la placa lee algo desalojado, se cae el dispositivo (device removed). Por eso solo se usan prioridades: lo degradado se sigue leyendo, más lento.

## Esperado (INFERIDO, sin medir)
- Las texturas objeto (994 MB) son candidatas. Si 30-60 % están frías, WDDM tiene 300-600 MB para degradar antes de tocar lo caliente. Los heaps de tiles (~1 GB) dejan de ser su primera opción.
- Si lo degradado deja de ser lo que se lee cada frame, la espera por la GPU (17,2 ms al final) debería volver cerca de los 7-9 ms del principio, o sea 2-4 fps. El exceso de ~900 MB no baja con esto: solo cambia **qué** queda en memoria del sistema.
- Soltar los mips guardados libera lo que muestre `kept mips` (0 a unos cientos de MB).

## Riesgos
- Device removed: la primera versión lo provocó al arrancar (ver abajo). Ahora: nada se desaloja a mano, solo se pasan heaps y recursos commiteados validados, y el primer error apaga el liberador.
- Cuelgues: el pool del título ya no se reduce.
- Texturas borrosas: no deberían aparecer, porque no se baja el detalle.
- Tirones: puede aparecer uno al volver a una zona con texturas en MINIMUM (las trae WDDM).
- Los shaders que leen el heap entero sin pasar por `uses` pueden leer texturas marcadas como frías: sería más lento pero correcto.
- Los streamed (heaps D3D12MA) y las copias del título (`shadow.rs`) todavía no se tocan.

## Qué probar primero
0. Después del crash: primero `CLANCY_FORK_LIBERADOR=1 CLANCY_FORK_LIBERADOR_HOT=0`, unos 10 min, y verificar que no aparezca `fork liberador: a residency priority call was refused or failed`. Después probar con `_HOT=1`.
1. `CLANCY_FORK_LIBERADOR=1` solo, sin `CLANCY_FORK_VRAM` ni `CLANCY_FORK_PRESSURE`, 60+ min. Comparar "ms waiting for the GPU" y "PC's shared" contra la sesión de 108 min.
2. Si mejora poco: `_COLD_S=10 _MIN_S=60`.
3. A/B de `_HOT=0` para aislar el efecto de los tiles.
