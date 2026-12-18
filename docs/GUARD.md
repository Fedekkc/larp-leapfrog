# Guardián del presupuesto de VRAM (`CLANCY_FORK_BUDGET_GUARD=1`, 2.6.0)

Apagado por defecto. Código: `crates/clancy-gpu/src/forkguard.rs` (controlador y línea `fork guard:`), con enganches en `cardmem.rs` (`band_drop`), `pager.rs` (`lowered_now`, `refuse`, `fork_guard_pool`), `mips.rs` (`Store::trim`, `compact`), `heaps.rs` (`let_go_quiet_spares`), `forksesion.rs` (sonda), `forkvram.rs` (`tick`), `pieces.rs` / `sparse.rs` (contadores). Launcher: Rendimiento > Memoria de video (VRAM).

Etiquetas: **MEDIDO** (sale de un log), **INFERIDO** (deducido de lo medido), **SUPUESTO** (sin medir).

## 1. Diagnóstico (2.5.0, RX 6600 8 GB, 1080p FSR performance, 2 h 24 min)

Log: `leapfrog-2.5.0\logs\play.log`, sonda `CLANCY_FORK_SESSION_PROBE=1` con VidMM (D3DKMTQueryStatistics).

- **MEDIDO**: 60 min con la VRAM propia en 6,6–6,8 GB, budget DXGI 7071 MB, VidMM 0 MB degradados, ms@4000 draws = 36 ms (27,5 fps) plano. Minuto ~74: 7,15–7,24 GB, 128 MB degradados, 2–3× por draw. Minuto 91: +630 MB en un minuto (7466 MB), 384–400 MB degradados. Después 21–23 fps.
- **MEDIDO — qué categoría crece** (`session watch`, MB; el mundo empieza en el minuto 16, antes es el menú con 2,4 GB, así que se compara 18–30 contra 80–90):

| categoría (session watch) | min 18–30 media (rango) | min 80–90 media (rango) | Δ |
|---|---|---|---|
| uso propio de la placa | 6626 (6570–6733) | 6957 (6760–7066) | **+331** |
| piezas de geometría (`Pool::Geometry`) | 668 (592–796) | 960 (928–972) | **+292** |
| trazado de rayos | 244 (174–337) | 322 (259–431) | +78 |
| borrador de enlaces, tablas | 185 (174–201) | 258 (256–260) | +73 |
| copias de memoria del juego | 701 (681–734) | 763 (647–790) | +62 |
| objetos de textura | 870 (856–916) | 911 (900–921) | +41 |
| en la placa en ningún pool | 1692 | 1738 | +46 |
| texturas por streaming | 757 (673–879) | 715 (552–959) | **−42** |
| libre en los heaps del layer | 648 | 429 | −219 |
| libre en los heaps de texturas | 188 | 100 | −88 |

  El piso sube por **geometría** (+292 MB, el mayor), RT, tablas y copias; el streaming de texturas **no** crece en promedio, pero oscila +300–400 MB en un minuto (min 73: 1067, min 91: 1182). Los cruces del budget son esas oscilaciones sobre un piso ~330 MB más alto. El espacio libre de los heaps absorbió ~300 MB del crecimiento hasta agotarse.
- **MEDIDO** (`card memory summary`): `pool_budget_mb=3000` toda la sesión (el pool elástico nunca bajó de su base: la base es el piso, `pager.rs` `elastic_next`), `pool_mb` 1,8–2,9 GB, `refused=0` salvo el minuto 91 (530); `kept_mb` ~0 desde el min 40; `no_room` de la compactación sube de 8 a 228 835 (no encuentra lugar para mover); la presión llega a 2 en el target y a 4 recién pasado el budget (min 73 y 91).
- **Por qué las palancas de upstream 1.9.0 no alcanzan (INFERIDO)**: todas arrancan en el *target* = budget − budget/32 (6850 MB acá, `cardmem.rs` `Figures::target`); la presión se queda en nivel 2 entre target y budget (`CARD_OVER_MOST`, `cardmem.rs` `card_most`) y vuelve a 0 a los ~450 frames de calma bajo el target, así que el uso "monta" el target sin margen para la próxima oscilación; el pool elástico solo sube sobre la base y nunca la baja; los mips guardados ya están en 0; y lo que crece (geometría, RT, tablas, copias) no es streaming de texturas, que es lo único que la presión adelgaza.
- **Lo que no se puede bajar con seguridad**: la geometría son piezas vivas del título en direcciones fijas (`pieces.rs`): no se pueden mover ni soltar. RT, tablas y copias son memoria requerida o ya se colocan en la PC pasado el 80 % (`cardmem.rs` `may_place`).

## 2. Qué hace el guardián

Cada línea de frame (~5 s) compara lo **pedido** (uso del sistema + MB degradados de VidMM, `D3DKMTQueryStatistics`; la columna `asked` de la sonda) con **budget − `_MARGIN_MB`** (256) y sube o baja **un nivel por vez**. Si el contador de VidMM no está disponible, cae al uso solo (`forkguard.rs` `asked`/`over_line`).

**Por qué lo pedido y no el uso (2.7.1).** Medido (play.log, 1440p, min 60–80, RX 6600, budget 6581 MB): el uso estuvo 50–370 MB *debajo* del budget y VidMM igual siguió degradando (640 → 1305 MB); un guardián sobre el uso veía lugar y no hacía nada. Lo que estuvo siempre arriba fue lo pedido (uso + degradado), y VidMM no promueve de vuelta mientras siga arriba. Test: `under_the_budget_in_use_but_over_it_asked_it_acts`. El modo automático del purgado (`forkpurge.rs` `auto_due`) usa el mismo criterio: degradado ≥ `_AUTO_MB` **y** pedido > budget − `CLANCY_FORK_PURGE_MARGIN_MB`.


- Sube si lo pedido pasa la línea o si los MB degradados de VidMM crecieron, como mucho un nivel cada `_DOWN_S` (10 s).
- Baja un nivel tras `_UP_S` (60 s) con lo pedido `_HYST_MB` (256) debajo de la línea y nada degradado; si vuelve a subir antes de 90 s, la espera se duplica (tope 10 min).

| nivel | qué hace | mecanismo (upstream, solo antes) |
|---|---|---|
| 1 | suelta los mips guardados, los heaps de placa vacíos ("quiet spares") y compacta los heaps de texturas como pasado el target | `mips.rs` `Store::trim` (límite 0), `heaps.rs` `let_go_quiet_spares` (`tight`), `mips.rs` `compact` (`card_over`) |
| 2–5 | piso de la presión de streaming 1–4 (`_MAX` = 4 por defecto: piso 3; lejos 2 niveles, cerca 1) | `cardmem.rs` `band_drop`: `max(nivel de Clancy, piso)` → `adaptive_drop`; el título baja niveles con sus propios trabajos |
| 2–5, en el mundo | tope al presupuesto del pool del título, bajando 64 MB por mirada, nunca bajo uso + 256 MB ni bajo `_POOL_MIN_MB` (2300) | `pager.rs` `lowered_now` → `Locked::settle` → `repaid` |

Línea `fork guard:` cada 10 s (y en cada cambio de nivel): pedido (uso + degradado) y si está over/under, budget, línea, uso propio de la placa, degradado, nivel, piso, tope del pool, **MB recuperados por palanca** (mips, heaps, compactación movida, texturas por streaming desde que subió el piso), geometría viva contra chunks retenidos, pools de la placa. La sonda por minuto (`fork session probe`) agrega `; fork guard: …` con lo mismo.

### Por qué el tope del pool no repite el cuelgue

El gobernador viejo (`CLANCY_FORK_VRAM`, ≤2.4.0) bajaba el pool **y los 10 presupuestos de categoría** (`pager.rs` `fork_set_pool` → `FORK_CATS_WANT` → `Locked::fork_categories`) y los sostenía: el pool quedaba igual a su uso y el título reintentaba cargas rechazadas ~300 M/min en el menú de pausa. El guardián:

1. **No toca categorías**: `fork_categories` recibe solo el presupuesto del gobernador, nunca el tope del guardián (`pager.rs`, `Locked::settle`, línea con `guard_lowered(…, 0)`), y `fork_guard_pool` no incrementa `FORK_CATS_WANT`.
2. **Nunca bajo el uso**: el tope es ≥ uso + 256 MB al fijarse (`forkguard.rs` `next_pool_cap`) y `settle` nunca deja el presupuesto bajo el uso (`pager.rs` `repaid`).
3. **Cede al primer rechazo**: un `refuse(REFUSED_BUDGET)` con el tope puesto lo borra en el acto (`pager.rs` `refuse`, `GUARD_POOL.swap(0)`); el reintento del título ve el presupuesto del arranque (`settle`: `budget < lowered → lowered`). Después queda apagado `_POOL_COOL_S` (120 s).
4. **Solo en el mundo** (≥1000 draws/frame, `forksesion.rs` `in_world`): en menús, cargas y pausa no hay tope.
5. La pausa de streaming del título sigue con los préstamos de upstream (`Locked::lend`).

Riesgo residual (**SUPUESTO**): las reservas propias del título (páginas de sus trabajos) se rechazan dentro del título sin pasar por `refuse`; quedan cubiertas por los 256 MB de margen sobre el uso, recalculados cada 5 s. `CLANCY_FORK_BUDGET_GUARD_POOL=0` apaga solo esta palanca. Honestamente, el tope **solo frena el crecimiento** entre miradas; no recupera memoria (el título suelta por sus categorías, que no se tocan).

## 3. Variables

`CLANCY_FORK_BUDGET_GUARD=1` y, opcionales: `_MARGIN_MB` (256), `_HYST_MB` (256), `_DOWN_S` (10), `_UP_S` (60), `_MAX` (4; 5 = piso 4), `_POOL` (1; 0 sin tope), `_POOL_MIN_MB` (2300, nunca <2000), `_POOL_STEP_MB` (64), `_POOL_ROOM_MB` (256), `_POOL_COOL_S` (120), `_LOG_S` (10). Todas con el prefijo `CLANCY_FORK_BUDGET_GUARD`.

## 4. Riesgos

- Texturas lejanas más borrosas mientras está activo (piso 3 = lejos 2 niveles, medio y cerca 1). Mismo mecanismo que upstream ya aplica pasado el budget.
- Si la geometría sigue creciendo (piezas vivas del título) el guardián solo puede compensar con texturas: puede quedar en su último nivel. Ver §6.
- Oscilación: limitada por histéresis de 256 MB y espera creciente.
- Nada de esto se corrió en el juego: compila en el CI de Windows y pasan los tests del controlador.

## 5. Plan de prueba

Misma configuración que el log de 2.5.0 (1080p FSR performance; o 1440p), misma partida y recorrido, **90+ minutos** en el mundo:

1. `bin\clancy-fork.env` con `CLANCY_FORK_SESSION_PROBE=1` y `CLANCY_FORK_BUDGET_GUARD=1` (o desde el launcher: Rendimiento > Memoria de video > Guardián, y la sonda en Experimental).
2. Jugar ≥ 90 min sin cerrar el juego; pasar por el menú de pausa al menos 3 veces (10–20 s cada una) y comprobar que responde al control.
3. `python tools\sesion_larga.py logs\play.log`.

**Éxito**: `vidmm … demoted 0 MB` en todas las líneas de la sonda **y** ms@4000 draws plano (±10 % del primer tramo) hasta el final. **Fallo con información**: si hay degradado, mirar en `fork guard:` el nivel (¿llegó a 4?), `yields` del pool (rechazos que lo soltaron), y la geometría viva contra chunks.
**Regresión a vigilar**: menú de pausa que no responde, o `refused` alto en `card memory summary` mientras `pool cap` no es `none` (debería ser 0–1 por episodio). Si pasa: `CLANCY_FORK_BUDGET_GUARD_POOL=0`.

## 6. Siguiente paso si no alcanza (geometría)

La categoría que más crece (geometría, +292 MB) no se puede bajar con seguridad. La línea del guardián dice ahora `geometry pieces X MB live in Y MB of chunks`:
- Si **Y − X crece** (chunks de 4 MB retenidos por piezas dispersas, `pieces.rs` `CHUNK`, colocación first-fit): es fragmentación del layer. Próximo paso: chunks de 1 MB o colocación por clases de tamaño en `pieces.rs` (cambia cuántas operaciones de mapeo hay por frame: medir).
- Si **X crece**: es demanda viva del título. Lo único que la acota es el presupuesto de la categoría de geometría del título, que es lo que colgó al juego con el gobernador viejo: no tocar sin un experimento aparte. Alternativa: margen mayor (`_MARGIN_MB=512`) para que las texturas den más lugar.
