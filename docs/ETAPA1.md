# Etapa 1 (larp-leapfrog 2.8.0): base Clancy 1.9.9, estabilidad, bugs y telemetría

Rama `v2-199`. Nada de esto se corrió en el juego todavía: lo único verificado es la compilación de Windows en CI y
los tests unitarios. Marcas: **MEDIDO** (en un log o en CI), **INFERIDO** (cuenta sobre lo medido), **SUPUESTO**.

## 1. Cómo se portó

`v2-purge` (2.7.1 = Clancy 1.9.0 + 48 commits nuestros) se **fusionó** sobre `v1.9.9` (`90b62a5`) en un merge de tres
vías en lugar de 48 cherry-picks: los mismos conflictos resueltos una sola vez, y cada commit nuestro sigue en la
historia con su hash (`git log v1.9.9..v2-199`). Regla: upstream gana; lo nuestro queda detrás de su switch.

Conflictos (archivo: cómo quedó):
- `cardmem.rs` `may_place`: la gracia tras un reset de frame de 1.9.9 queda tal cual; `CLANCY_FORK_PLACE_LIMIT`
  (`target`/`off`) solo si se pide; `would_place` (promoción H1) sigue la misma línea.
- `heaps.rs`: `make_heap`/`install`/`cut`/heaps hechos por adelantado y heaps chicos de 1.9.9; encima, nuestro
  `Kind::CardLong` (HEAP_SPLIT, best fit en `cut`, tamaño propio en `sized_for`), NOT_ZEROED, la prioridad de los
  tiles, el guardián (`let_go_spares`) y los contadores por tipo. `let_go_empty_card_spares` (spill guard) también
  suelta los `CardLong`.
- `pager.rs`: el elástico de 1.9.9 (`ELASTIC_NOW`, `rest_budget`). Antes nuestro "resto" era `lowered_now` (con los
  topes del gobernador y del guardián); ahora `rest_budget` = topes del gobernador/guardián sobre
  `max(LOWERED, ELASTIC_NOW)`: el guardián sigue pudiendo bajar el pool.
- `rt.rs`: los índices decodificados guardados de 1.9.9 (b581230); `CLANCY_FORK_RT_BOUNDS=0` sigue dando al shader
  límites inalcanzables (solo A/B).
- `mips.rs`: el tope de mips guardadas por RAM baja (1.9.9) y el gobernador/guardián (a 0) juntos.
- `list.rs`, `host.rs`, `dlssfg.rs`, `apps/clancy/src/main.rs`, `resource.rs`, `shadow.rs`, `texheap.rs`,
  `emit/shader.rs`, `emit/mod.rs`: las dos cosas.
- Lanzador: queda nuestra cabina; las páginas de upstream que reemplaza siguen afuera; `report_url` con la firma de
  1.9.9 (build del crash y stack); los textos toman la redacción de upstream donde ambos cambiaron una clave.
- Arreglo post-merge: el volcado de shaders de `CLANCY_FORK_SHADER_OPT` no conocía `Const::Half` de 1.9.9.

## 2. Arreglos de upstream que el equipo pidió verificar

| Commit | Qué | Estado en 2.8.0 |
|---|---|---|
| 58d6dbf | AMD: texturas colocadas, heaps, copias y estructuras RT soltadas esperan a toda lista viva (page faults RDNA2) | presente, **activo por defecto en AMD** (`CLANCY_RETIRE_HOLD_HEAPS`) |
| 4cc1646a, abf1f107 | retención de lo soltado hasta que corran las listas vivas (todas las clases) | presentes; el mecanismo corre por 58d6dbf en AMD para las clases de los volcados; la retención total `CLANCY_RETIRE_HOLD=1` queda **apagada** como la dejó upstream (3a7c07b8: +170 MB en picos, 1 % más lento ~7 ms). Decisión: no prenderla en 8 GB |
| 2ac02413 | locks de listas retiradas de a uno | presente, siempre |
| 3a7c07b8 | retención total apagada por defecto | presente (es el default) |
| ecb04979 | marcas de builds RT esperan su envío | presente, siempre (solo cambia algo con la retención total) |
| 763caa3f | copias de piezas esperan a las colas gráfica y compute | presente, **activo** (`CLANCY_PIECES_COPY_ORDER`=fills) |
| a3179326, 04ad9857 | watchdog del título alimentado mientras se espera la placa / la placa está quieta | presentes, activos (`CLANCY_STALL_FEEDS` on) |
| 31a912f + 88e7a72 | `CLANCY_SLAB_REUSE` + holgura 16 MiB en AMD < 10 GB | presentes; SLAB_REUSE era off: **ajustado, on en AMD < 10 GB** (`cardmem::fork_small_amd_switch`) |
| 3944eff | elástico fuera del repago del préstamo | presente, siempre; **ajustado**: solo sube si uso + degradado VidMM + 300 MB < budget (`CLANCY_FORK_ELASTIC_ASKED`) |
| 920c68e | ceder el núcleo en rachas de rechazos | presente, siempre |
| a471ce0 | buffers de listas y de DirectStorage guardados | presente, siempre |
| e288abe + 0a6ac69 + abf1f10 | evict de heaps de alias soltados; el spare espera las listas | presentes, activos (`CLANCY_ALIAS_EVICT`, `CLANCY_ALIAS_REUSE` on) |
| b581230 + e71ee54 + fc2425f | RT: updates con índices guardados; copias sobre su fuente rechazadas; compactación con tamaño menor corre | presentes, siempre |
| fc8bb3f | pool de 3/5 y spill guard, ambos off | spill guard **ajustado, on en AMD < 10 GB**; `CLANCY_STREAM_AUTO_FIFTHS` **sigue off**: pool automático 3000 MB en 8 GB |
| c3da8591 | heaps vacíos de texturas bajo un techo | presente, activo por defecto en 1.9.9 (`CLANCY_TEXHEAP_KEEP_EMPTY`) |

## 3. Bugs nuestros arreglados

- **`d3d12ma/shim.cpp` `clancy_d3d12ma_heap_of`**: leía el dato privado `PIECE` (nuestro `Piece`) como un
  `D3D12MA::Allocation` y llamaba `GetHeap()` sobre eso: comportamiento indefinido (heap equivocado o crash con
  `CLANCY_FORK_STREAM_COLD=1`). Ahora `piece_of` (referencia sobre la pieza), el heap de la pieza con su propia
  referencia para el que llama, y la pieza devuelta. Test en WARP (`texheap.rs`,
  `the_heap_of_a_placed_texture_is_its_pieces_with_a_reference_of_its_own`).
- **Prioridades de residencia** (`residency.rs`): D3D12 por defecto pone render targets, depth y **UAV** en el rango
  HIGH con tamaño/10 MB en los 16 bits bajos (saturado en 0xFFFF), y todo lo demás en NORMAL
  ([Residency, "Default priority algorithm"](https://learn.microsoft.com/windows/win32/direct3d12/residency)). El
  nivel `Elevated` (0x90000000) dejaba los UAV committed **por debajo** de ese default, y `Critical` (HIGH pelado)
  sacaba el desempate por tamaño. Ahora ambos niveles son `HIGH | min(tamaño/10 MB, 0xFFFF)`; `Low` igual.
  `CLANCY_FORK_RESIDENCY_TIEBREAK=0` vuelve a los valores de upstream. El heap de descriptores visible por shaders no
  se toca nunca.
- **Manifiesto de pipelines** (`pipeline/manifest.rs`): cualquier `CLANCY_FORK_*` cambiaba la identidad del manifiesto
  y se recompilaban todos los pipelines; ahora solo cuentan `CLANCY_FORK_SHADER_*` y `CLANCY_FORK_REPLACE*`.

## 4. Único cambio de comportamiento propio

Los heaps de tiles (geometría por streaming, estructuras RT, pool de posiciones) nacen en **HIGH** (con el desempate
por tamaño). Upstream los crea en LOW: eran lo único LOW en la placa, lo primero que VidMM degradaba, en heaps enteros
de 64 MB, y se leen en cada frame (MEDIDO: degradado en múltiplos de 64 MB en los logs de 2.5.0; INFERIDO que eran
tiles). `CLANCY_FORK_TILES_PRIO=low` vuelve a lo de upstream; `normal`/`elevated` siguen existiendo. Ojo: si tu
`clancy-fork.env` tiene `CLANCY_FORK_TILES_PRIO=low` escrito, manda eso.

Riesgo (INFERIDO): con los tiles fuera de LOW, VidMM elige otra cosa para degradar cuando lo pedido pasa el budget:
NORMAL (texturas por streaming, copias) en vez de geometría/BVH. Es lo buscado; la sección 9 de `sesion_larga.py`
dice qué clase pagó.

## 5. Telemetría y cómo leerla

Todo con `CLANCY_FORK_SESSION_PROBE=1` (la línea "fork session probe" por minuto), salvo las líneas de una sola vez.
Costo: atómicos, una pasada por las piezas vivas y otra por las estructuras RT bajo sus locks, una vez por minuto.

**Parte `mem28:`** (al final de la línea de la sonda; todo en MB):
- `geometry: pieces live A, chunks held B (past the pieces C), made over live pieces D since the start, on chunks of
  64K E 256K F 1M G 4M H`. C = lo que los chunks de 4 MB retienen de más sobre las piezas (fragmentación); D =
  bytes hechos dos veces sobre piezas vivas (duplicados, antes solo en diagnostics); E..H = cuánto ocuparían las
  piezas con chunks de ese tamaño (si E/F << B, chunks chicos ahorrarían B−E/F; si H ≈ B, no hay desperdicio).
- `rt: top levels, prebuilt compactable / other, title updatable / static, slabs (leased), blocks, positions pool
  (taken, with memory), structure chunks with memory, kept decoded indices (buffers), scratch most`. slabs − leased
  = lo retenido por los slabs de 4 MB sin usar; "prebuilt compactable" = todavía sin compactar; "positions pool with
  memory" = chunks del pool de posiciones con memoria real.
- `heaps: card / tiles / long: N heaps, free, empty, largest free`: los heaps de la capa por tipo. Por clase de chunk
  los heaps de tiles son compartidos (no se pueden separar sin cambiar el diseño); lo que sí se ve por clase es
  "chunks held" (geometría), "with memory" (posiciones) y "structure chunks with memory" (bloques RT).
- `copies: pool card / pc, owned heaps kept / alive (past the copies)`: pool Copies contra lo vivo; "past the copies"
  = retenido en los heaps de copias sin copia viva.
- `held for lists N objects M MB (most K)`: memoria retenida esperando listas vivas (58d6dbf).
- `elastic E MB, rises held by the asked bytes R`: el presupuesto elástico del pool y cuántas subidas frenó la
  condición de lo pedido.

**VidMM por clase** (en la parte `vidmm:` de H1): `demoted by priority class (minimum/low/normal/high/maximum)
a/b/c/d/e MB` (lo nuestro degradado, `Demoted[]` del grupo local) y `segment N evicted by priority class
+a/b/c/d/e MB` (lo desalojado del segmento desde la línea anterior, todos los procesos).

**Líneas de una sola vez** (siempre, sin la sonda): `fork mem28: <qué>: the card's own in use X MB before, Y MB
after (+Z MB)` para el contexto FidelityFX (FSR), la swap chain de XeSS FG y el primer RT; y
`fork mem28: XeSS frame generation's own heaps` con `temp_buffer_heap_mb` / `temp_texture_heap_mb`. El driver puede
ubicar parte después (primer uso): es una cota inferior.

**Herramienta**: `python tools\leapfrog\sesion_larga.py play.log 10` agrega las secciones 8 (mem28 por tramo),
9 (VidMM por clase) y 9b (las líneas de una sola vez). Test: `tools/tests_medicion/test_sesion_larga.py` (CI).

Lo que quedó afuera y por qué: el desglose de heaps de tiles por clase de chunk (los heaps son compartidos entre
clases; haría falta separarlos: es la propuesta P2 de F7-A, no telemetría); el tamaño de los transitorios de
rehydrate por llamada más allá del máximo (`scratch most`) (habría que contar en el camino caliente de cada build).

## 6. Primera partida sugerida

90 minutos o más a 1080p, con `CLANCY_FORK_SESSION_PROBE=1` solo (nada más en `clancy-fork.env`), y el log a
`sesion_larga.py`. Mirar: (1) si `vm_demoted` sigue en 0 más tiempo que en 2.5.0 (60 min); (2) si cuando degrada, la
sección 9 dice `low`/`normal` y no geometría; (3) `el_held` > 0 cerca del budget; (4) `cp_past` y `geo_past` en el
tiempo (retención); (5) las líneas `fork mem28:` de FSR/XeSS.
