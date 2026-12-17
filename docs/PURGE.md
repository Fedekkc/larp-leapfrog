# Purgado de VRAM (`CLANCY_FORK_PURGE=1`, 2.7.0)

Apagado por defecto. Código: `crates/clancy-gpu/src/forkpurge.rs` (controlador, tecla, mediciones y línea `fork purge:`), con enganches en `forkguard.rs` (`pressure_floor`, `shed_caches`, `let_go_spares`, `compact`), `forksesion.rs` (`presented` lee la tecla, `second` hace avanzar el purgado), `heaps.rs` (`fork_tiles_heaps`, prioridad de los heaps de tiles nuevos) y `forkh1.rs` (`vidmm::purge_now`). Launcher: Rendimiento > Memoria de video.

Etiquetas: **MEDIDO** (sale de un log), **INFERIDO** (deducido de lo medido), **SUPUESTO** (sin medir).

## 1. Qué se pidió y qué se puede hacer

El pedido era "apretás un botón, se vacía la VRAM y se carga solo lo que pide el juego". Eso **no se puede hacer con seguridad**: casi todo lo que hay en la placa el título lo tiene referenciado por dirección GPU (piezas de geometría en direcciones fijas, tiles de las estructuras de trazado de rayos, el pool de alias, las tablas de descriptores bindless). Soltarlo o moverlo obliga a reescribir cada referencia; si la placa lee algo que se desalojó, el dispositivo se cae (device removed). Ver `docs/FORK_LIBERADOR.md` y `docs/GUARD.md`.

Lo que sí hace el purgado: durante una ventana corta pone **todas las palancas seguras al máximo** y le da a lo caliente prioridad alta, para que la memoria propia pedida baje del presupuesto de Windows y VidMM pueda volver a traer a la placa lo que degradó.

## 2. Diagnóstico que lo motiva (MEDIDO, play.log 2.5.0, 1440p, RX 6600 8 GB)

| minuto | uso local | pedido (uso + degradado) | degradado | ms a 4000 draws |
|---|---|---|---|---|
| 1 | 6531 | 6498 | 0 | 33 |
| 20 | 6825 | 7379 | 592 | 30 |
| 40 | 6645 | 7280 | 672 | 40 |
| 60 | 6430 | 7130 | 736 | 48 |
| 70 | 6436 | 7574 | 1177 | 71 |
| 80 | 6213 | 7479 | 1305 | 91 |

Presupuesto 6564–6581 MB. Del minuto 60 al 80 el **uso** local estuvo 50–370 MB **por debajo** del presupuesto y aun así lo degradado no bajó (640 → 1305 MB). Lo que estuvo siempre por encima fue lo **pedido** (`Requested` de `D3DKMTQueryStatistics`, que la sonda imprime como `asked`), que es uso + degradado.

**INFERIDO**: VidMM no re-promueve solo porque haya lugar libre en la placa mientras lo pedido por el proceso siga por encima del presupuesto. El guardián (`forkguard.rs`) mira el uso (`CurrentUsage` de DXGI), que en ese tramo daba "por debajo": por eso el purgado mide y apunta a lo **pedido**.

## 3. Qué hace el purgado

Disparo: la tecla (`_KEY`, Ctrl+F12 por defecto, solo con la ventana del juego al frente; se lee cada 50 ms desde el present) o, con `_AUTO=1`, el degradado de VidMM ≥ `_AUTO_MB` (256) **y** lo pedido (uso + degradado) > budget − `_MARGIN_MB` (el mismo criterio que el guardián desde 2.7.1, `forkguard::over_line`), en el mundo.

Durante `_SECONDS` (8):

| palanca | archivo | por qué es segura |
|---|---|---|
| mips guardados a 0 | `mips.rs` `Store::trim` vía `forkguard::shed_caches` | es una caché de niveles que el título ya soltó; upstream la recorta pasado el target |
| heaps de placa vacíos ("quiet spares") | `heaps.rs` `let_go_quiet_spares` vía `forkguard::let_go_spares` | solo sale un heap sin ninguna pieza durante 5 barridos, bajo el lock de los pools; mismo código que upstream pasado el target |
| compactación de heaps de texturas | `mips.rs` `compact` vía `forkguard::compact` | mueve texturas de streaming de la capa (no del título) como upstream pasado el target |
| presión de streaming al nivel 4 | `cardmem.rs` `band_drop` vía `forkguard::pressure_floor` | es el mecanismo de upstream pasado el budget: el título elige un nivel menor para las texturas lejanas con sus propios trabajos |
| heaps de tiles a prioridad HIGH (`_TILES=1`) | `forkpurge.rs` `raise_tiles`, `heaps.rs` `fork_tiles_heaps` | solo `ID3D12Heap` propios (`forkfree::admissible`), nunca heaps de descriptores (eso tiró el dispositivo en AMD); el primer rechazo apaga las llamadas por la sesión |

**Qué NO toca**: presupuestos de categoría del título ni el presupuesto del pool (el cuelgue del gobernador viejo), piezas de geometría, tiles, pool de alias, heaps de descriptores. No llama a `Evict` ni a `MakeResident`.

Los heaps de tiles (geometría por streaming, estructuras de RT, pool de posiciones) los crea upstream en **LOW** (`heaps.rs`, rama `else`): en la placa son los únicos objetos LOW, o sea lo primero que VidMM degrada, y se leen en cada frame. Después del primer purgado quedan en HIGH (igual que `CLANCY_FORK_TILES_PRIO=high`) y los nuevos nacen en HIGH.

## 4. MakeResident y la promoción (documentación de Microsoft)

- `ID3D12Device::MakeResident`: "explicitly pages-in data and, then, precludes page-out"; es con conteo de referencias y "Objects that support residency are made resident during creation". Es la vuelta de `Evict`. ([doc](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-id3d12device-makeresident))
- La doc **no dice** nada de la memoria degradada (demoted). Un objeto degradado sigue residente (en un segmento de la PC, la GPU lo lee por PCIe), así que **INFERIDO**: `MakeResident` sobre él solo sube el conteo (que después habría que balancear con `Evict`) y no lo promueve. `EnqueueMakeResident` (ID3D12Device3) tiene la misma semántica, asincrónica con fence.
- *Residency*: el kernel mueve heaps de la placa a la PC "only as an extreme last resort" y las prioridades sirven para decidir qué degradar primero. No documenta cuándo los vuelve a subir. ([doc](https://learn.microsoft.com/en-us/windows/win32/direct3d12/residency))
- `SetResidencyPriority` y `D3D12_RESIDENCY_PRIORITY` no explican más que eso; MAXIMUM "no está garantizado", por eso se usa HIGH.
- **MEDIDO** (§2): con lugar libre en la placa VidMM no re-promovió en 20 minutos. **SUPUESTO**: vuelve a subir cuando lo pedido entra en el presupuesto, empezando por lo de prioridad más alta. Eso es justo lo que el purgado tiene que comprobar.

Conclusión: no se llama a `MakeResident`; se baja lo pedido y se sube la prioridad de lo caliente, y la promoción queda en manos de VidMM.

## 5. Mediciones y log

Líneas `fork purge:`:
- `#N started (the key | VidMM's ...)`: palancas, heaps de tiles subidos a HIGH (cantidad y MB) y el **antes**: uso, presupuesto, pedido (y si está por debajo de presupuesto − `_MARGIN_MB`), degradado, lo nuestro en los segmentos de la PC, ms a 4000 draws de los 30 s previos.
- `#N window over`, `#N 30 s after the window` (ms a 4000 draws de los 30 s posteriores), `#N 120 s after the window` (los últimos 30 s), cada una con la diferencia contra el antes.
- La línea por minuto de la sonda suma `; fork purge: N purges, M presses refused, tiles heaps HIGH true|false`.

Modo automático: después del informe de 120 s, si el degradado no bajó al menos 64 MB el enfriamiento se duplica (tope 15 min); si bajó, vuelve a `_COOLDOWN_S`.

## 6. Variables

`CLANCY_FORK_PURGE=1` y, opcionales: `_KEY` (`ctrl+f12`; modificadores `ctrl`, `shift`, `alt` + F1–F24, Pause, Insert, Home, End, PageUp, PageDown, ScrollLock o una letra/dígito con Ctrl o Alt), `_SECONDS` (8, 2–60), `_AUTO` (0), `_AUTO_MB` (256), `_COOLDOWN_S` (120), `_MARGIN_MB` (256, solo para el informe), `_TILES` (1; 0 = sin llamadas de prioridad).

## 7. Riesgos

- Texturas lejanas más borrosas durante la ventana y hasta que el título vuelva a pedir sus niveles (mismo efecto que la presión de upstream pasado el budget).
- Al terminar la ventana el título vuelve a cargar texturas: lo pedido puede volver a pasar el presupuesto. Con el guardián prendido (`CLANCY_FORK_BUDGET_GUARD=1`) se sostiene; sin él, el efecto puede ser temporal.
- Lo que más creció en las sesiones medidas es geometría, RT y tablas (`docs/GUARD.md` §1): eso no se puede soltar; si lo pedido sobre el presupuesto (~900 MB en el minuto 80) es mayor que lo que las texturas pueden ceder, el purgado no alcanza a bajar debajo del presupuesto. El informe lo dice (`over the budget less 256 MB`).
- Prioridad HIGH en los heaps de tiles: el mismo llamado ya se usa sobre los heaps `Card`/`CardLong` desde upstream; sobre tiles es **SUPUESTO** seguro (lo hacía `CLANCY_FORK_LIBERADOR_HOT=1`). Si falla, apagado por la sesión y un ERROR en el log; `_TILES=0` lo evita.
- Tirón de 1–2 s posible cuando VidMM sube cientos de MB por PCIe.
- Nada de esto se corrió en el juego: compila en el CI de Windows y pasan los tests de la lógica (`forkpurge.rs` `tests`).

## 8. Plan de prueba

1. Launcher: Rendimiento > Memoria de video > **Purgado de VRAM (tecla)** prendido; Experimental > **Sonda de sesión larga** prendida. Opcional: guardián prendido (repetir la prueba con y sin él).
2. Jugar en la misma configuración (1440p o 1080p) hasta que caigan los fps (en las sesiones medidas: 40–80 min; en la sonda, `demoted` de cientos de MB).
3. En el mundo, en un lugar quieto, apretar **Ctrl+F12** una vez. Esperar 1–2 minutos sin cambiar de zona.
4. ¿Volvieron los fps? Copiar `logs\play.log`. Buscar las cuatro líneas `fork purge: #1`.

**Éxito**: en la de 120 s, `VidMM demoted` bajó (idealmente a casi 0), `ours in the PC's segments` bajó, y `ms at 4000 draws` bajó contra el antes (−20 % o más).
**Sin efecto**: si `requested` sigue `over`: las texturas no alcanzaron; probar `_SECONDS=20` y anotar cuánto bajó el pedido. Si `requested` quedó `under` y el degradado no bajó: VidMM no promueve solo y hay que pensar otra cosa (la hipótesis del §4 queda refutada).
**Regresión a vigilar**: device removed o un ERROR `fork purge: the tiles heaps' priority call...` (repetir con `CLANCY_FORK_PURGE_TILES=0`); texturas que no vuelven a su detalle después de varios minutos.
5. Recién con eso, probar `CLANCY_FORK_PURGE_AUTO=1` en una sesión larga.

## 9. Botón en el menú del overlay

No se agregó: el menú de F10 (`crates/clancy-hle/src/settings/menu.rs`) es de opciones guardadas por catálogo (`clancy_game::settings`), sin filas de acción salvo "restablecer" en Controles; meter una acción ahí cruza dos crates de upstream. La tecla cubre el caso.
