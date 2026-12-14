# Frente VRAM (rama `v2-lead-vram`, desde `v2-184`)

Marcas: **MEDIDO** (sale de un log real de la PC de referencia, RX 6600 8 GB), **INFERIDO** (deducido del código y de esos números, sin correr), **SUPUESTO** (sin evidencia directa). Nada de esta rama se corrió en el juego: solo compila en el CI de Windows con sus tests.

## 1. Diagnóstico

### 1.1 El "desborde a RAM" es casi todo memoria propia de la capa en la PC (MEDIDO)
Líneas `session watch` de `Clancy-1.8.2/logs/play.log` (2h44, vanilla). La "PC's shared with the card in use" incluye las heaps de upload, lectura y staging de la capa, que viven en la PC **a propósito** (`hostmem.rs` `Place::Pc`, "the layer's in the PC's memory"):

| minuto | uso propio de la placa | budget | compartida en uso | de la capa en la PC | resto (lo que movió el sistema + base) |
|---|---|---|---|---|---|
| 1 (menú) | 2669 | 7378 | 234 | 142 | 92 |
| 24 | 7633 | 6690 | 914 | 620 | 294 |
| 80 | 7386 | 6690 | 1045 | 748 | 297 |
| 156 | 7556 | 6687 | 919 | 620 | 299 |

- Lo que el sistema (VidMM) sacó de la placa es **~200–300 MB** (el resto menos la base de ~90 MB del menú), no los ~900–1050 que sugería la cifra compartida. En 2.1.0 con COPIES_PC+HEAP_SPLIT el resto llegó a 345–392 MB (MEDIDO, `leapfrog-2.1.0/logs/play.lib_conservador.log`).
- El uso local queda 745–1068 MB **sobre el budget**, pero por debajo de los 8 GB físicos. El sistema tolera ese exceso mientras haya memoria y solo mueve lo que le hace falta mover.
- El resto queda **casi fijo** (294 → 299 MB), mientras los fps bajan de 24,7 a 16–17 y la espera por la GPU sube de 8 a 17–18 ms. INFERIDO: el tamaño del exceso no explica por sí solo la caída con el tiempo, que corresponde al frente SESIÓN LARGA. Lo que sí puede pesar es **qué** está en ese bloque de ~250 MB.

### 1.2 Lo que el sistema saca primero: geometría y ray tracing (INFERIDO desde el código)
VidMM decide qué mover según la prioridad de residencia. Mapa actual:
- HIGH: render targets y depth (`resource.rs:560,621,2662`), las heaps de buffers placed en la placa (`heaps.rs:393`, `Kind::Card`) y las heaps del alias pool (`poolheap.rs:704`, `residency.rs:124`).
- Elevated: UAV, montón alimentado, CVV (`host.rs:17277–17577`).
- NORMAL: texturas por streaming (heaps de D3D12MA, `texheap.rs`) y texturas commiteadas de solo lectura.
- **LOW: las heaps de tiles de buffers reservados** (`heaps.rs:393–400`, `Kind::CardTiles`). Caen en la rama `else Low` de upstream, que está pensada para upload y lectura. Upstream `main` sigue igual (`heaps.rs:312`: `if kind == Kind::Card { Critical } else { Low }`). En esas heaps está la memoria de `sparse.rs`: estructuras de RT, el pool de posiciones y **los buffers de la geometría por streaming** (`sparse.rs:85–104`). En el log suman 670–800 MB de geometría y 310–590 MB de RT (MEDIDO).
- En la placa no hay otros objetos LOW: las heaps LOW de la capa están en la PC. Por eso los ~250 MB que el sistema mueve salen, con alta probabilidad, de **vértices, índices y BVH que se leen en cada frame** (INFERIDO). Upstream ya midió qué pasa cuando la prioridad cae sobre algo caliente: con el alias pool en NORMAL, 25,9 → 7,7 fps (#4650, `residency.rs:110–123`).
- El liberador `_HOT=1` ya subía estas heaps a HIGH, pero nunca se midió solo: el log de 2.1.0 es `hot=false`.

### 1.3 Espacio libre retenido ≈ el exceso (MEDIDO)
- "free in the layer's heaps on the card": 763–1262 MB, de los cuales 266–505 MB están en las heaps de texturas por streaming (`hostmem.rs:380`, `sessionwatch.rs:411`). Los 500–760 MB restantes están en heaps de buffers placed.
- Desglose de 2.1.0 (`fork vram2:`): heaps por frame, 3 × 128 MB con ~340 MB libres y ninguna vacía; tiles, 10–11 heaps con 111–297 MB libres; heaps de vida larga, 51–142 MB libres.
- Mover buffers no es viable: sus direcciones GPU están en estructuras del título y de la capa y en las BLAS/TLAS (`FORK_LIBERADOR.md`). Defragmentar texturas placed tampoco: habría que recrear el recurso y reescribir las vistas. **No se toca en esta rama.** Lo que sí hay son perillas de upstream para el tamaño de heap (§3).

### 1.4 Lo que no se puede asignar
- "Fuera de pools" pasa de 1136 MB en el menú a 1720–1865 MB en el mundo (MEDIDO). Incluye runtime, driver, swap chain, XeSS FG y FSR, heaps de descriptores y pipelines. La capa no lo instrumenta: "generación de fotogramas" marca 8 MB porque XeSS FG no pasa por la cuenta. Medir FG on/off es una A/B del frente MEDICIÓN.
- El alias pool ya está en modo compartido mínimo: `members=644 own_mb=1953 shared_mb=722` (MEDIDO, `poolheap.rs:639–645`). Achicarlo exigiría otro empaquetado de miembros, con riesgo de corrupción y de device removed (cf. `CLANCY_ALIAS_INIT`). No se hizo.
- La compactación de BLAS ya existe (`rt.rs:635–660`, `C_COMPACT_UNFLAGGED`). Sus contadores salen solo en la build de diagnóstico, así que no hay evidencia de BLAS sin `ALLOW_COMPACTION`. No se hizo.
- Dedupe o compresión de copias (~590–800 MB) y texturas BC: sin evidencia en los logs de que alguna se expanda. Fuera del alcance de esta ronda.

## 2. Cambios (todos apagados por defecto)

| # | Variable | Qué hace | Código | Línea de log |
|---|---|---|---|---|
| 1 | `CLANCY_FORK_TILES_PRIO=low\|normal\|elevated\|high` (`1` = high) | Fija la prioridad de cada heap de tiles nueva. `low` es upstream; `normal` no hace llamada. Con `CLANCY_FORK_LIBERADOR_HOT=1` quedan en HIGH igual. | `heaps.rs:388–403`, `forkstream.rs:57–135` | `fork stream: tiles heaps of reserved buffers ... at this residency priority` (al inicio) |
| 2 | `CLANCY_FORK_STREAM_COLD=1` (+ `_COLD_S`=30, `_MIN_S`=120, `_MARGIN_MB`=128, `_CALM_S`=60, `_LOG_S`=30) | Prioridad por uso de las heaps de D3D12MA de texturas por streaming. Si ninguna textura de la heap se usó en `_COLD_S` pasa a LOW, y en `_MIN_S` a MINIMUM, siempre que el uso esté sobre budget − margen. Cuando se usa vuelve a NORMAL en el hilo que graba, antes del submit. Tras `_CALM_S` por debajo, todo vuelve a NORMAL. Nunca baja una heap que tenga un target, depth o UAV. | `forkstream.rs:138–474`; gancho `host.rs:12067` (`HostList::uses`); `texheap.rs:235` + `d3d12ma/shim.cpp:227` (`clancy_d3d12ma_heap_of`); campo `fork_heap` en `resource.rs`; tick `forkvram.rs:157` | `fork stream: card's own in use … tiles heaps N (MB) at … streamed heaps tracked …: NORMAL/LOW/MINIMUM/pinned …; lowered, raised at a use, restored; calls ok/failed` (cada 30 s) |

Seguridad:
- Solo se llama `SetResidencyPriority` sobre `ID3D12Heap`, con el mismo `forkfree::admissible` que el liberador. Nunca sobre heaps de descriptores, recursos placed o reserved.
- No hay Evict ni MakeResident.
- Al primer rechazo o falla, ERROR con `GetDeviceRemovedReason`, y no se vuelve a llamar en toda la sesión.
- Las heaps de tiles reciben la misma llamada que ya se usa sin problemas sobre las heaps `Card` (MEDIDO, 108 min).
- La heap rastreada la sostienen sus texturas usadas, y el registro la guarda como referencia débil, así que no se retiene memoria después de la última textura.
- Tests: `forkstream::tests` (parseo, decisión, admisibilidad).

MB y efecto esperados (todo INFERIDO):
- Ninguno de los dos cambios baja el uso total: el exceso sobre el budget sigue en ~750–1050 MB. Lo que cambia es **qué** queda fuera de la placa.
- Con `TILES_PRIO=high`, los ~200–300 MB que el sistema mueve dejan de ser geometría y BVH, y pasan a salir de lo NORMAL: texturas por streaming (1,1–1,6 GB con espacio libre). Si la geometría estaba en la PC, la espera por la GPU tendría que bajar. Cuánto no se puede estimar sin medir (SUPUESTO: entre 0 y unos pocos ms).
- Con `STREAM_COLD=1` además, lo que sale de la placa son texturas que no se usaron en 30–120 s.
- Riesgo: si el driver ignora las prioridades entre heaps del mismo proceso, no cambia nada. Si una textura solo se lee por índice sin pasar por `uses`, puede quedar en una heap marcada como fría: se lee más lento, nunca mal.

## 3. Perillas de upstream que conviene medir (sin código nuevo)
- `CLANCY_TILE_HEAPS=0`: los tiles van a las heaps `Card` (HIGH). Es un control de la hipótesis 1.2 sin esta build, pero vuelve a mezclar vidas cortas y largas y deja más espacio libre (upstream: 20 % → 24–29 %, `heaps.rs:157–163`).
- `CLANCY_HEAP_MB=64`: heaps de buffers placed de 64 MB en lugar de 128 (`heaps.rs:61–75`). Si se vacían más seguido, devuelven memoria: INFERIDO −100 a −300 MB de espacio libre, a cambio de más `CreateHeap` y quizá tirones.
- `CLANCY_TEXHEAP_MB=16`: heaps de texturas de 16 MB (`texheap.rs:74–88`). Upstream midió 64 → 32 MB: libre 36 % → 24 %. INFERIDO −50 a −150 MB.

## 4. Plan de prueba en la PC (lo corre Federico)
Misma partida y zona, unos 10 min de menú → mundo. Siempre con stream_budget 2800 y la configuración de siempre. Vanilla 1.8.4 como referencia (`Clancy-1.8.4`, ya planificada). Flags en `bin\clancy-fork.env`:

1. **A (15 min):** `CLANCY_FORK_TILES_PRIO=high`. Revisar `fork stream: tiles heaps ... at high` y que no aparezca ningún ERROR `fork stream:`. Comparar contra vanilla el `session watch` de los minutos 10–15: `in the world X fps with Y ms a frame waiting for the GPU`, "PC's shared … in use" menos "the layer's in the PC's memory", y "the card's own in use".
2. **B (15 min):** `CLANCY_FORK_TILES_PRIO=normal`. Es el punto intermedio, por si `high` empuja demasiadas texturas fuera de la placa.
3. **C (60–90 min):** el mejor de A/B + `CLANCY_FORK_STREAM_COLD=1`. Cada 30 s mirar `fork stream:`: el MB en LOW/MINIMUM tendría que ser ≥ 250 MB, y "raised at a use" bajo (si sube rápido, las heaps se calientan solas: probar `_COLD_S=60`). En el `session watch`, que la espera por la GPU no crezca más que en vanilla.
4. **Control (15 min):** vanilla con `CLANCY_TILE_HEAPS=0`. Si mejora igual que A, se confirma 1.2 sin código del fork.
5. **Opcional (30 min):** sumar `CLANCY_HEAP_MB=64 CLANCY_TEXHEAP_MB=16` y mirar "free in the layer's heaps on the card" y "the card's own in use".

Para cortar la prueba: device removed, tirones nuevos, o fps más de 1 por debajo del vanilla a escena comparable. En cualquiera de esos casos, quitar la línea del `.env`.
