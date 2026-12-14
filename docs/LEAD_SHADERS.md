# Frente shaders / tiempo de GPU (rama `v2-lead-shaders`, base `v2-184`)

Objetivo: bajar los ms de GPU por frame en la RX 6600 (RDNA2, 8 GB). La GPU está al 100 % y es el límite;
fps reales en el mundo ~17–23 (FG 2x encima). Etiquetas: **MEDIDO** (dato de una corrida o de una
herramienta), **INFERIDO** (deducido de datos medidos), **SUPUESTO** (sin dato).

Nada de esta rama cambia el juego por defecto: todo está detrás de `CLANCY_FORK_*` apagado. Con las
variables sin poner, el programa traduce y reemplaza exactamente igual que `v2-184`.

## Qué trae

| Qué | Cómo se activa | Estado |
|---|---|---|
| Reemplazos HLSL opt-in del fork (`shaders/replace-fork/`), compilados y validados por dxc en el build igual que los de upstream, en `bin\shader-replace-fork\` (con variante `heap-2097152`) | `CLANCY_FORK_REPLACE=48426bae580a080c` (o `all`, o una lista separada por comas); `CLANCY_FORK_REPLACE_DIR=<carpeta>` para otra carpeta | compila y valida en CI (MEDIDO); sin probar en el juego |
| Reemplazo de `48426bae580a080c` (CSGenerateHairIB, compute) | lo de arriba | DXIL válido (dxc del Windows SDK en CI, cs_6_6, ambos heaps); interfaz revisada contra el IR de la traducción 2.2.0 |
| Hoisting/CSE de lecturas de tablas del host (Fase 3) | `CLANCY_FORK_SHADER_OPT=1` | ya estaba; acá re-verificado sobre el traductor de Clancy 1.8.4 (abajo) |
| Zip de diagnóstico (`--features clancy/diagnostics`) | artefacto `larp-leapfrog-diag-<sha>` del CI | MEDIDO: compila |
| Ranking de programas por ms/frame y A/B | `perf\ranking.bat` / `perf\ranking_programas.py` en ambos zips | probado con logs sintéticos con el formato exacto de `cardzones.rs` / `copystat.rs` |

### Cómo funciona `CLANCY_FORK_REPLACE`
- `apps/clancy/build.rs`: además de `shaders/replace` → `target/shader-replace`, compila `shaders/replace-fork`
  → `target/shader-replace-fork` con los mismos flags (`-T cs_6_6 -HV 2021 -O3 -Qstrip_reflect -Qstrip_debug`,
  validación y hash del contenedor) y `-I shaders/replace` (para `view_heap_layout.hlsli`). Un HLSL que no
  compila o no valida **rompe el build**: el CI es la validación de DXIL.
- `crates/clancy-gpu/src/shader_replace.rs` (`fork_merge`): al abrir la carpeta de reemplazos de la capa,
  si `CLANCY_FORK_REPLACE` está puesta, lee `shader-replace-fork` (al lado de `shader-replace`) con el mismo
  `read()` (variantes de heap, `.views`, `.interface`) y pone encima solo los hashes pedidos. Cada reemplazo
  se sigue chequeando contra la interfaz de la traducción en su primer uso (PSV0): si no coincide, el log
  dice `shader replacement refused` y corre la traducción. Entra en la identidad del manifiesto de pipelines.
- Log: `fork: CLANCY_FORK_REPLACE: N opt-in replacement(s) taken: <hash>.<etapa>`; un hash pedido sin archivo:
  `fork: CLANCY_FORK_REPLACE names a program with no usable file there`.
- `CLANCY_FORK_REPLACE` se puede poner en `bin\clancy-fork.env` (acepta `CLANCY_FORK_*`).

## Resultados offline (MEDIDO)

Traductor de esta rama (Clancy 1.8.4 + fork), `crates/clancy-shader/examples/fork_shader_stats.rs` (como host
AMD RDNA2, waves de 64), sobre los **19.052** contenedores de `s21` (compute, pixel, vertex, mesh):

| | modo 0 (= upstream) | modo 1 (`CLANCY_FORK_SHADER_OPT=1`) |
|---|---|---|
| traducen | 19.047 ok / 5 err / 0 panics | 19.047 ok / 5 err / 0 panics |
| instrucciones DXIL (estáticas) | 97.842.108 | 95.513.425 (−2,4 %) |
| cargas | 4.033.689 | 3.596.620 (−10,8 %) |
| lecturas de tablas del host (t252/253/255) | 791.001 | 493.655 (−37,6 %) |
| operandos sin dominar (chequeo propio) | — | 0 |
| programas con DXIL distinto | — | 13.282 |

Los 5 errores son los mismos en ambos modos ("a descriptor read only as data is not supported") y los 5 ya
tienen reemplazo upstream en `shaders/replace` (`07c93bfb…`, `dbdbf362…`, `96ccb14e…`, `002e93a6…`, `0e64f14f…`).
Los números son idénticos a los de Fase 3 sobre el árbol 1.7.5: el traductor de 1.8.4 no cambió estos programas.

Programas caros conocidos (mismo corpus):

| programa | ms/frame conocidos | instr. m0 → m1 | cargas m0 → m1 | tablas m0 → m1 |
|---|---|---|---|---|
| `39f0e9aeb156a61c` CS_ScreenProbes_ActivateRays | 5,8 (larp-amd, RX 6600) | 12.722 → 12.159 | 658 → 548 | 158 → 48 |
| `89a622617919c92a` mesh | 1–1,9 | 16.072 → 14.887 | 838 → 614 | 122 → 61 |
| `adc5c689b0552cc2` mesh | 1–1,9 | 15.307 → 14.111 | 801 → 575 | 116 → 53 |
| `ff2afa5e9a460ff0` mesh | 1–1,9 | 8.570 → 8.081 | 446 → 350 | 71 → 51 |
| `0a2ea81ca59d6510` mesh | 1–1,9 | 4.091 → 4.003 | 163 → 148 | 42 → 28 |
| `48426bae580a080c` CSGenerateHairIB | 1,0–1,4 | 186 → 175 | 9 → 7 | 5 → 3 |

48426 con el reemplazo: la búsqueda lineal del "primer strand que contiene al hilo" (en la traducción, una
carga dependiente por strand y por vuelta, cortada a 4.096 vueltas) pasa a leer 64 (o 32) strands por carga
y probarlos con `WaveReadLaneAt` en orden: mismo resultado que la consola, ~64× menos latencias en serie.
Interfaz revisada contra el IR de la traducción de esta rama: user data 4, 5, 6, 7, 11 (filas 1 y 2 de b0),
t252 y t253 space1, heap directo, store tipado de 4 copias en `min(idx, 134217727)`.

## Ganancia esperada (INFERIDO, sin medir en GPU)

- `CLANCY_FORK_REPLACE=48426bae580a080c`: de ~1,0–1,4 ms/frame a ~0,1 → **−0,9 a −1,3 ms/frame** (INFERIDO
  de lo medido en larp-amd en la misma RX 6600, con IR idéntico en Clancy). A ~45–55 ms de GPU por frame
  real (~18–22 fps) eso es ~2–3 % de fps.
- `CLANCY_FORK_SHADER_OPT=1`: 0 a −1,5 ms en 39f0 y algo en los mesh (INFERIDO). **Riesgo de que empeore**:
  upstream midió que 39f0 ya está limitado por *spills* (256 VGPRs, ~2,4 KB de scratch por carril, RGA gfx1101,
  `PERF_PLAN.md`); subir lecturas uniformes alarga su vida (SGPRs) y puede aumentar spills. Solo el A/B por
  programa en la RX 6600 decide.
- Techo de lo conocido: 39f0 + 48426 + 4 mesh ≈ 10–14 ms/frame en larp-amd. Lo que no sea esto se verá en el
  ranking de la corrida 1.

## Lo que no se hizo y por qué
- **Reemplazo a mano de 39f0 y de los mesh**: 39f0 son ~74.800 instrucciones de consola (casi todas escalares),
  los mesh 4–16 k instrucciones DXIL. Upstream ya probó una versión "ida y vuelta" (dxil-spirv → SPIRV-Cross →
  dxc) de 39f0 como reemplazo: 34 k en vez de 106 k instrucciones ISA, **más lenta** (0,913 vs 0,819 ms en su
  placa), porque el costo son los spills y no la cantidad de instrucciones. Un reemplazo útil requiere reescribir
  el algoritmo con su semántica completa; sin el ranking real de la RX 6600 no se justifica ese riesgo.
- **Cambios generales del traductor para RDNA2/wave32**: lo que upstream encontró (RGP) es que las ramas
  "saltear si no hay carriles" de la consola (EXEC) se vuelven `if` divergentes reales y cada unión copia los
  valores vivos (46 % de las instrucciones de 39f0 son movimientos). Arreglarlo es cambiar cómo el lowering
  representa esas ramas (upstream: "días de trabajo con riesgo de imagen"). Waves de 32 en toda la placa:
  medido upstream, mucho peor (280 ms la cola gráfica). No hay cambio de bajo riesgo con ganancia
  demostrable offline: los conteos estáticos no predicen el tiempo de un programa limitado por latencia o spills.
  Queda verificado (arriba) el único pase del fork, `CLANCY_FORK_SHADER_OPT`, sobre este traductor.

## Plan de corrida en la PC (la corre el usuario; nosotros no)

Instrucciones también en `perf\LEEME_medir_programas.txt` dentro del zip.

1. **Corrida 1 – ranking real (zip normal)**: Launcher → campo extra: `CLANCY_CARD_TIMES=1` (funciona en
   cualquier build, no frena la GPU como la timing run). 4–5 min en el mismo lugar del mundo. Luego
   `perf\ranking.bat` → top 30 de programas por ms/frame (media y mediana entre reportes, descarta los 6
   primeros) + `perf\ranking.csv` con todos.
2. **Corrida 2 (opcional) – zip de diagnóstico** en otra carpeta: extra `CLANCY_GPU_TIMING=1`. Cada lista se mide
   sola (no sirve para fps); da "the card's time by command (timing run)" y dónde está la memoria de los
   programas más lentos. `perf\ranking.bat` también la lee.
3. **A/B** (cada una 4–5 min, mismo lugar; guardar cada `logs\play.log` con otro nombre):
   - A: nada.  B: `bin\clancy-fork.env` con `CLANCY_FORK_SHADER_OPT=1` (la 1.ª vez retraduce todo).
   - C: `bin\clancy-fork.env` con `CLANCY_FORK_REPLACE=48426bae580a080c`.
   - Comparar: `perf\ranking.bat A.log B.log` (diferencia por programa en ms/frame).
4. **Validación visual de un reemplazo**: en el log, `fork: CLANCY_FORK_REPLACE: 1 opt-in replacement(s) taken`,
   `shader replaced … 48426bae580a080c` y **ninguna** `shader replacement refused`. 48426 arma los índices del pelo:
   mirar pelo y barba de personajes de cerca (Franklin/Michael en primer plano, con y sin viento) en A y en C:
   si hay pelo faltante, puntas estiradas o parpadeo, desactivar (borrar la línea) y avisar.
   Ante DEVICE REMOVED o page fault: borrar la línea y avisar.

## Archivos
- `apps/clancy/build.rs` (`replacement_set`, `-I`), `crates/clancy-gpu/src/shader_replace.rs` (`fork_merge`,
  `fork_wanted`, `fork_folder`, test `fork_replace_switch_reads_all_lists_and_off`), `shaders/replace-fork/`,
  `tools/leapfrog/package.ps1` (copia `shader-replace-fork` y `perf\`), `tools/leapfrog/shaders/`
  (`ranking_programas.py`, `ranking.bat`, `LEEME_medir_programas.txt`), `.github/workflows/build.yml`
  (paso que exige los `.dxil` del fork; job `windows-diag`).
