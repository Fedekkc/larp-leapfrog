# larp-leapfrog 3 — qué texturas de archivos quedan en la placa (`CLANCY_FORK_COLD`)

Etiquetas: **MEDIDO** (log de una sesión o código), **INFERIDO** (se deduce de lo medido), **SUPUESTO** (sin dato).
**Nada de esto se probó en el juego**: compila, pasan los tests sin GPU (`render::fork_cold`) y un test con GPU de las mudanzas dirigidas.

Archivos: `native/crates/clancy-native-pc/src/render/fork_cold.rs` (lógica pura y tests), `files_card.rs` (memoria, mudanzas), `files.rs` (libros).

## 1. Ciclo de vida de una textura de archivos (MEDIDO en el código, 3.1.3)

| Paso | Dónde | Qué pasa |
|---|---|---|
| El título pide niveles | `handles.rs:124` `hand_out`, `:129` `set_levels` → `files.rs:2176`, `:2191` | Un *handle* reemplaza a la dirección de memoria. `Kind::Whole` (juego de niveles con memoria propia) o `InPlace` ("that grow"). El título decide **solo** qué niveles quiere (finer/coarser); Clancy nunca le cambia el pedido. |
| Cambio de niveles | `files.rs:1213` `open` | Cada pedido es un `Change` con un `Tex` **nuevo** para los niveles `first..` (`files_card.rs:367`), o uno que ya existe con ese nombre (`Store::find`, `files.rs:588`: "answered from the card"). |
| Bytes | `files.rs:2211` `read_into`, `:1386` `bytes_landed`, `:2233` `issued` | Las lecturas caen en buffers propios; el hilo que trae el último byte arma las filas (`Card::lay`). |
| Completo | `files.rs:1265` `complete` | Se manda un `Job`: filas nuevas + niveles que ya tenía el `Tex` anterior, copiados en la GPU (`Card::common`, `files_card.rs:1668`; `fill`, `:1985`). |
| Memoria | `Tex::there` `files_card.rs:425` → `placed` `:483` → `Card::take` `:976` | Un tramo de un heap: de 4 MiB (texturas chicas, pasos de 4 KiB) o de 16 MiB (pasos de 64 KiB); una textura más grande tiene heap propio. **Primero un hueco de un heap en la placa; si no hay y la placa está llena (`limit::beside()` y `left < heap`), un heap "beside"** (RAM que la GPU lee por el bus, `limit::ordinary`); si no, un heap nuevo en la placa. |
| Se muestra | `files.rs:1665` `publish` → `:1696` `arrive` → `Shows::arrived` (`views.rs`) | Los slots del handle se reescriben; el `Tex` anterior muere cuando ninguna lista lo lee (`Made::drop`, `files_card.rs:328` → `graves` → `give` `:1055`). |
| Vistas | `files.rs:1958` `view` (slot persistente), `:2013` `now` (slot del anillo, por draw) | `Tex::view` (`files_card.rs:518`) adapta las palabras de la vista a los niveles que el `Tex` tiene. |
| Mudanza | `Card::choose` `files_card.rs:1069` (cada 250 ms, `tidy` `:2334`) → cola `moves` → `Worker::moves` `:2202` → `land` `:2250` → `Files::moved` `files.rs:1634` | Tres motivos: (a) `fetch_back` (`:1142`): todo a heaps nuevos; (b) `turns` (`:170`): con `left < 0` un heap de la placa se vacía hacia "beside", con `left ≥ comfort + heap` uno de "beside" vuelve; (c) compactación: con mucho libre, el heap menos lleno de la placa se reparte en los otros. La mudanza es por textura: lugar nuevo, `CopyResource`, y al terminar los slots se reescriben; el lugar viejo vive hasta que nadie lo lee. |
| El título lo suelta | `files.rs:2249` `release` → `Books::remove` `:916` → `Store::leave` `:634` | Sin usuarios queda "kept for later" (LRU real: `Store::kept`, `trim` `:660`), mientras haya lugar: `Files::trim` `:1824`, reserva `RESERVE` 1 GiB `:44`, `reserve` `:676`. Con algo "beside" lo "kept" se suelta primero. |
| Sale de la placa | `take_evicted` `files.rs:1886`, `capture_snapshot` `files_card.rs:1460` | Con presión, una copia en RAM (snapshot, TTL 30 s `files.rs:243`) para volver sin leer del disco (`restore` `:1634`). |

Upstream **no** elige por uso: (b) y (c) eligen el heap **menos lleno** (`min_by_key(h.used)`), y los heaps propios (> 16 MiB) no vuelven nunca por (b).

## 2. Lo medido en la sesión de 94 min (RX 6600, 3.1.1, `native.corrida1_1228.log`, 481 líneas `files:`)

- ~33.000 handles vivos; **3,71 millones** entregados y soltados en 5.617 s: ~660 por segundo. INFERIDO: un handle vive ~50 s en promedio.
- 838.498 pedidos "answered from the card" (22 %); "kept" casi siempre 0 MiB (la reserva no deja).
- **626.441 texturas mudadas con 40.995 MiB** (7,3 MiB/s), 10.734 heaps vaciados (1,9 por segundo): la elección del heap se hace miles de veces.
- Con algo al lado (460 de 481 muestras): en la placa p50 = **164 MiB** usados (p10 0, p90 562), al lado p50 = **896 MiB** (media 852, p90 1.140).
  Huecos libres en los heaps de la placa: p50 = 14 MiB, media 22.
- INFERIDO: ~85 % de las texturas de archivos se lee por el bus. Elegir mejor cuáles decide solo sobre los ~164–250 MiB que caben; cuánto cabe lo decide
  el budget (`fork_room`, otro frente).

## 3. Señales de uso que existen por textura

| Señal | Dónde se toma | Qué dice | Fidelidad |
|---|---|---|---|
| El título la pide (handle nuevo, otros niveles, o la vuelve a pedir con otro handle) | `Files::open` (`Tex::new` o `Store::find`) | "la quiero ahora" | buena para lo que entra por streaming (~660/s) |
| El título escribe una vista | `Files::view` | slot persistente nuevo | media: una vez por vista, no por cuadro |
| Un draw la va a leer por un slot del anillo | `Files::now` | uso real en ese cuadro | buena, pero solo vistas "propias de un draw" |
| Nadie la tiene ("kept") | `Store::leave` / `find` | nadie puede leerla | exacta |
| Qué muestrea la GPU | — | — | **no existe**: los programas buscan las texturas de materiales por número (bindless), el motor no ve qué se lee |

La marca (`fork_cold::Mark`, un `AtomicU32` de segundos por textura) es el **último pedido del título**, no la última lectura de la GPU.
- *hot*: pedida hace ≤ 30 s. *cold*: hace ≥ 120 s, o "kept". En el medio (*warm*) no se mueve: esa es la banda muerta por tiempo.
- **Punto ciego (SUPUESTO, importante)**: una textura que el título pidió una vez y dibuja todo el tiempo (jugador, vehículo, HUD, cielo) parece fría.
  Por eso lo frío no cuenta como "no se lee" sino como "se lee un cuarto": `Sum::read` = hot + warm/2 + cold/4 + 0·kept, en MiB enteros.
- Señal real que faltaría (no está en mi terreno): un sello por slot en `recorder.rs` `bring()`/`slot_of` (solo cubre entradas que el programa nombra), o sampler feedback.

## 4. Qué hace `CLANCY_FORK_COLD`

| Valor | Efecto |
|---|---|
| `0` | upstream exacto: el heap menos lleno, orden de offsets, nada dirigido. La línea `cold:` sale igual (con `CLANCY_FORK_WATCH`). |
| `1` (hay que pedirlo; el perfil 8gb tiene `0` desde 3.2) | (a) **Qué heap sale** (`pick`, `files_card.rs:228`): el de menos MiB "leídos" (`out_key`), desempate por menos lleno. (b) Al vaciarlo, **lo más reciente primero** (`Heap::leaving`): eso encuentra los huecos de la placa, el resto va al lado. (c) **Qué heap vuelve**: el de más MiB leídos (`back_key`); también vuelven los heaps propios (> 16 MiB) si hay lugar para todo. (d) **Huecos**: texturas *hot* de al lado (≥ 64 KiB) se mudan a tramos libres de heaps de la placa, la más reciente primero (`Exchange::plan` → `Aim::Card`); no pide memoria nueva a la placa. |
| `2` | además **intercambio**: por cada *hot* que espera, una *cold* de la placa de su tamaño (o la siguiente, hasta 4×) va al lado (`Aim::Beside`) y deja su hueco. Solo con ≥ 8 MiB esperando. |

Frenos (todos en `fork_cold.rs`, con test):
- **Tope de MiB/s**: `CLANCY_FORK_COLD_MBPS` (8; 1–64) para huecos + intercambio, con ráfaga de 2 s; y otro tanto (ahorro de hasta 8 s) para lo que un heap
  elegido por frío tiene **de más** que el menos lleno (`afforded`): si no alcanza, se elige el de upstream.
- **Descanso**: una textura mudada por esto no se vuelve a mudar por esto en 30 s. El ciclo más corto posible ida-vuelta-ida es 30 + 120 s.
- **Banda por MiB**: diferencias de menos de 1 MiB entre heaps no cuentan (gana el menos lleno); el intercambio no arranca con menos de 8 MiB esperando;
  8 MiB de huecos quedan para texturas nuevas.
- Como mucho 64 texturas por pasada (cada 2 s) en cada sentido; nunca mientras alguien espera una textura ni durante un `fetch_back`
  (mismas compuertas que las mudanzas de upstream, `Worker::turn`).

Por qué `2` no es el valor del perfil: saca de la placa justo lo que tiene el punto ciego. Con 8 MiB/s, en un minuto de manejo se irían al lado las
texturas del jugador y del vehículo (INFERIDO del diseño, sin medir). `1` solo decide distinto donde upstream ya decide, y usa huecos.

## 5. Medición: `leapfrog3: cold:` (una línea por minuto, también con `COLD=0`)

```
leapfrog3: cold: level=1 s=60 beside_mib=896 beside_used_mib=… beside_hot_mib=… beside_hot_max=… beside_warm_mib=… beside_cold_mib=… beside_kept_mib=…
  beside_big_mib=… card_mib=… card_hot_mib=… card_cold_mib=… card_kept_mib=… went_n=… went_mib=… went_hot_mib=… came_n=… came_mib=… born_beside_mib=…
  cold_out_n=… cold_out_mib=… cold_back_n=… cold_back_mib=… missed=… fro=…
```

| Clave | Qué es |
|---|---|
| `beside_used_mib` | MiB al lado **pedidos por el título en los últimos 60 s** (al cierre del minuto): lo más parecido a "leído por el bus" que hay |
| `beside_hot_mib`, `_max` | media y máximo del minuto de MiB al lado pedidos hace ≤ 30 s. **Es el número a bajar** |
| `beside_cold_mib`, `beside_kept_mib` | MiB al lado fríos (media) y de los que nadie tiene: no cuestan |
| `card_hot_mib`, `card_cold_mib` | lo mismo en la placa: `card_cold_mib` alto con `beside_hot_mib` alto = mal repartido |
| `went_*`, `came_*` | mudanzas del minuto placa→lado y lado→placa (todas, también las de upstream); `went_hot_mib`: de lo que se fue, lo que estaba *hot* |
| `born_beside_mib` | texturas nuevas que nacieron al lado en el minuto (lo más caliente que hay) |
| `cold_out_*`, `cold_back_*` | las que mudó este módulo (intercambio y huecos); `missed`: no encontraron lugar; `fro`: vaivenes (vuelven a donde estaban hace < 10 min) |
| `beside_big_mib` | MiB al lado en texturas ≥ 1 MiB: ×0,75 es lo que ahorraría la variante "mip mayor al lado" (§7) |

No hay línea en un minuto sin nada al lado y sin mudanzas. Comparar dos sesiones de 5–10 min (`COLD=0` contra `1`) por `beside_hot_mib` /
`beside_mib` y `went_hot_mib`, junto con `fps_p50` de la línea `watch:`. **Ojo**: es la misma señal que usa la política; no prueba que la GPU lea menos,
eso lo dicen los tiempos por pase (`CLANCY_FORK_PASS_TIMES`).

## 6. Beneficio esperado

- MEDIDO (base): 896 MiB al lado (p50), 164 MiB en la placa. Cuántos de esos son *hot* no se sabe todavía: es lo que mide la línea con `COLD=0`.
- INFERIDO: con ~660 pedidos/s sobre ~33.000 handles, una parte grande de lo vivo se pidió hace < 30 s; y como upstream manda **lo nuevo** al lado cuando
  la placa está llena, lo de al lado es más caliente que lo de la placa.
- SUPUESTO (40 % de los bytes *hot*, o sea ~420 de 1.050 MiB): al azar, la placa tiene 164/1.050 = 16 % de lo caliente → ~355 MiB calientes por el bus.
  Lo mejor posible con 164 MiB en la placa: ~256 MiB (−28 %). Con 562 MiB en la placa (p90): de ~195 a ~0. Con 0 MiB en la placa (escenas pesadas): nada.
- El nivel 1 no llega a ese techo: mueve un heap por vez y usa huecos (14–22 MiB libres medidos; habrá más al dejar de vaciar el heap menos lleno).
- En tiempo de GPU: los pases que leen fuera de la placa duplicaron su tiempo (MEDIDO); si lo leído por el bus baja 10–28 %, ese exceso baja en proporción (SUPUESTO).

## 7. "Mip mayor al lado, resto en la placa" (`CLANCY_FORK_MIPTAIL`): **solo diseño, no implementado**

Lo que se pedía: tener en la placa la textura sin su nivel más grande (~25 % del peso) y el nivel mayor al lado.

- **Literal no se puede** con el mecanismo actual (MEDIDO en el código): una textura es **un** recurso *placed* en **un** tramo de **un** heap
  (`Tex::placed`, `CreatePlacedResource2`). Niveles en heaps distintos exige recursos *reserved* (tiled) con `UpdateTileMappings`: otro camino de
  creación, de vistas y de copias, y mapear tiles a un heap de RAM (CUSTOM/L0) no sé si el driver lo acepta (SUPUESTO). Sin poder probarlo: riesgo de TDR.
- **Variante viable**: dos `Tex` para el mismo handle: el completo (al lado) y uno desde el nivel siguiente (en la placa), hecho en la GPU con
  `Card::common` sin leer nada; los slots mostrarían el chico. `Tex::view` ya adapta las vistas a un `Tex` con menos niveles (es lo que pasa mientras
  llega un nivel más fino), así que **no** hay que tocar cómo el título pide niveles ni las vistas en uso.
- **Por qué no se hizo**: (1) baja la nitidez un nivel en esas texturas: deja de ser "100 % of their size"; (2) hace falta un estado nuevo en los libros
  (`Record.shown` distinto de `latest`) en `arrive`, `moved`, `publish`, `discard_failed`, y excluir `cpu_read`, `loaded`, `own` y volúmenes
  (`level_image` lee el nivel 0 de lo que se muestra); (3) **gasta** placa justo cuando falta (25 % extra por textura, más el duplicado en RAM);
  (4) se pisa con `CLANCY_FORK_STREAM`, que baja los pedidos del propio título y libera las dos cosas; (5) no hay forma de validarlo sin el juego.
- Cuánto daría: `beside_big_mib` × 0,75 de la línea `cold:` (con 896 MiB al lado, a lo sumo ~600 MiB menos por el bus, a costa de ~220 MiB de placa).

## 8. Riesgos

- **Señal equivocada** (§3): lo que se dibuja siempre sin volver a pedirse puede ir al lado antes que con upstream. Mitigado con el peso 1/4 y el nivel 2
  apagado; `CLANCY_FORK_COLD=0` vuelve a upstream.
- **Más copias**: hasta 16 MiB/s más (contra 7,3 MiB/s medidos). Cada lista de mudanza son ≤ 8 MiB; lo que el motor espera va detrás de una lista como mucho
  (upstream midió 10 ms con 48 MiB de golpe).
- **Menos compactación**: los huecos de la placa se llenan con texturas calientes en vez de juntarse para devolver heaps. Bajo presión upstream igual
  vacía heaps enteros.
- **RAM**: una textura que va al lado necesita un heap de RAM si no hay hueco; `limit::ordinary_has` exige 2 GiB libres, si no, no se muda (`missed`).
- Seguridad: las mudanzas dirigidas usan el mismo camino que las de upstream (lugar nuevo, copia, el viejo vive hasta que nadie lo lee). No se libera
  nada que el título pueda leer; no hay camino nuevo hacia un page fault.
- El escaneo de marcas (cada 2 s, ~36.000 texturas) toma el candado de los heaps en el hilo de archivos; solo lee atómicos (SUPUESTO: < 0,5 ms).
