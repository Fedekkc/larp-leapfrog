# larp-leapfrog 3: simulador, Monte Carlo y prueba de presión de 5 minutos

La degradación real aparece recién a los ~47 min de partida. Esto la estudia sin jugar una hora:
un simulador determinista con la lógica **real** del fork, 1000 sesiones sintéticas, y una prueba corta en la placa.

Cada número está marcado: **MEDIDO** (sale del log), **INFERIDO** (se deduce del código o del log) o **SUPUESTO**.

## Cómo se corre

```
cd tools/leapfrog3/sim
cargo test --release                                          # incluye los tests propios de fork_room.rs
cargo run --release                                           # todas las tablas (~2 min)
cargo run --release -- --sessions 100                         # vistazo rápido
cargo run --release -- --write ../../../docs/LEAPFROG3-SIM.md # rehace las tablas de abajo
python3 extract_trace.py native.log traza.csv [segundo_final] # otra traza desde otro log
```

Sin GPU, sin Windows, sin dependencias. Semilla fija: el CI rehace las tablas y falla si no son estas.

- `build.rs` toma `native/.../render/fork_room.rs` **tal cual** (`Room::step`, `Settings::from_env`). Para barrer el umbral y la espera,
  que son constantes, genera copias con esa única línea cambiada; si la línea ya no existe, no compila.
- `fork_owner.rs` también se toma tal cual (hasta la marca `ENGINE:`). `fork_room_31.rs` es una copia congelada de la lógica de leapfrog3.1:
  las filas «3.0» y «3.1» salen de ella.
- **«PRUEBA 1»** es el código de hoy con sus valores por defecto (3.3, los mismos de 3.2: `track`, `release`, `owner`; sin squeeze y sin reclaims del fork; un test lo ata a
  `Settings::from_env`). **«PRUEBA 2»** es lo mismo con `CLANCY_FORK_SQUEEZE=1` y `CLANCY_FORK_RECLAIM=1` (lo que 3.1 + owner hacía sin pedirlo).
  Son las recetas de `LEAPFROG3-INSTALAR.md`. El modelo **no** tiene `CLANCY_FORK_BENCH_SHARED`, `CLANCY_FORK_COLD` ni `CLANCY_FORK_STREAM`: para él
  PRUEBA 2 son solo esos dos interruptores, y lo que esos otros ahorren de memoria entra, si acaso, por T8.
- **Upstream es 3.1.9 en una Radeon** (`Upstream::V319` en `model.rs`). Sobre 3.1.8 cambia dos cosas:
  - *El reclaim es completo*: alcanza lo que Windows sacó con probabilidad **70 %** (los heaps de buffers entran siempre) u **80 %** (además los de
    texturas de archivos, cuando `uso + 128 ≤ budget`), contra 50 % hasta 3.1.8 (`Physics::back`, `back_buffers`, `back_files`; abajo, de dónde salen).
  - *La memoria de rayos se queda* (`CLANCY_RT_STAYS_MAPPED`, `Physics::rays_stay`): el uso lleva, en vez de los rayos del momento, el **máximo** que
    tuvieron en la sesión (columna `rays_mib` de la traza: mediana 484, máximo 1212 MiB).
  - Las texturas cercanas (que solo pueden pedir menos) y las otras dos guardas no se modelan.
- De 3.1.8 siguen sus dos mecanismos (`Upstream::V318` es eso solo, para las filas «3.1.8»):
  - *El reclaim* (`strayed::take_reclaim_if_needed`): corre solo con ≥ 128 MiB afuera y `uso + 128 ≤ budget`, o con ≥ 256 MiB afuera **sin pedir
    lugar**; a lo sumo uno por minuto, o **a los 10 s** si afuera hay 32 MiB más que en el anterior (3.1.8). Con el fork se le pasa lo que el fork cree
    que hace falta (`fork_room::believes` y `fork_owner`, como en `hooks.rs`); con `RECLAIM=1` el lugar es el del fork (`fork_room::fits`).
  - *Las muertas duermen* (`asleep.rs`): mientras `uso + 768 > budget` (y hasta que `uso + 1024 ≤ budget`), las texturas de render de prioridad
    mínima dejan de contar en el uso, hasta 3/4 de ellas, a 32 MiB/s. Lo dormido no está para que Windows lo saque. Si las muertas bajan (alguien las
    volvió a escribir), lo dormido baja con ellas.
  - Sus interruptores son `Physics.card_reclaim` (`CLANCY_CARD_RECLAIM`) y `Physics.pictures_sleep` (`CLANCY_NATIVE_PICTURES_SLEEP`): «quieta» = los
    dos apagados (los rayos se quedan igual: esa guarda no se apaga en la receta). `Upstream::V316` (sin dormir, siempre 60 s) queda para las filas
    «3.1.6» y «3.2» de T11 y T12.
  - Las filas «fork 3.0» y «3.1» y la T1 (el log es de 3.1.1) usan la regla vieja (`Upstream::V313`): solo si alguien lo pide al terminar un
    `fetch_back`, y con `uso + 384 ≤ budget`.
- `trace_rx6600.csv`: traza numérica (segundos y MiB) de los primeros 74,7 min del log de una RX 6600 con 3.1.1, sin rutas, nombres ni horas.
  Se corta donde el jugador cambió ajustes. El simulador empieza a los 200 s.

## Lo que mostró el log al armar el modelo

1. **La primera democión sostenida no vino de estar lleno, sino de un pico.** MEDIDO: a los 48,4 min el uso saltó de 6591 a 6755 MiB (budget 6646)
   durante menos de 5 s; salieron 256 MiB y no volvieron en el resto de la traza, aunque el uso bajó enseguida a ~6570.
2. **Pasarse no siempre cuesta.** MEDIDO: 17 momentos a más de 50 MiB sobre el budget (contando uno por minuto): 3 demociones sostenidas, 3 pasajeras,
   11 sin efecto. Un pico de +519 no sacó nada y uno de +109 sacó 256. Por eso Windows se modela con una probabilidad y no con un umbral.
3. **`CurrentUsage` de DXGI sigue contando lo que está afuera.** MEDIDO: al salir 256 MiB el uso no bajó (6591 → 6601 MiB); lo dice también
   `strayed.rs`. Entonces `uso + need(afuera) ≤ budget`, con `need = afuera + 64`, pedía el lugar
   **dos veces**. Corregido en 3.1: `uso − afuera + need(afuera) ≤ budget` (`CLANCY_FORK_ROOM_NET`).
4. **Las texturas de archivos casi no están en la placa.** MEDIDO: p50 = 164 MiB en la placa y 884 al lado. El uso típico es
   justo la línea de upstream (`budget − 64`), o sea que upstream ya las manda a RAM hasta ahí. Bajar el tope 448 MiB no puede liberar lo que no hay.
5. «N MiB go first when the card is full» **no** son texturas de archivos: son texturas de render que `stale.rs` marcó con prioridad mínima.
6. El pico largo (min 55–60, hasta +1021 MiB) coincide con las estructuras de rayos pasando de ~480 a ~1000–1200 MiB. Con 0 MiB de archivos en la placa,
   `fork_room` no tiene nada que soltar ahí.

## El modelo

Cada 0,25 s: `uso = exo + archivos_en_placa`, donde `exo` (todo lo demás) y el total de texturas de archivos vienen de la traza.

| Pieza | Valor | Origen |
|---|---|---|
| `exo`, total de archivos, prioridad mínima | la traza | MEDIDO (interpolado: las categorías se dicen cada 15–45 s) |
| Decisiones del fork | `fork_room.rs` | el código real |
| Cuándo van al lado / vuelven las texturas; `OVER`; `fetch_back` de 3.1.3 | `limit.rs`, `files_card.rs` | INFERIDO del código (reescrito) |
| Cuándo corre el reclaim (solo; 128 MiB afuera con 128 de lugar, o 256 afuera; 60 s, o 10 s tras un salto de 32 MiB) | `strayed.rs`, `hooks.rs` | INFERIDO del código (reescrito). Que solo toque las «hot» (escritas en los últimos 300 cuadros) no se modela aparte: es el 50 % de abajo |
| Velocidad de mudanza 16 MiB/s | caída neta en la placa: p99 19, máx 38 MiB/s | INFERIDO; barrido 6–32 |
| Democión: por cada minuto con > 50 MiB de más, 3/17 sostenida y 3/17 pasajera | conteo del log | MEDIDO con n = 17: intervalo 90 % ≈ 7–36 % |
| Tamaños: 256 (para siempre), después 175 (2–5 min), pasajeras 80–128 (5–10 s) | eventos del log | MEDIDO, 6 eventos |
| Sin pasarse del budget no hay democión | los 6 eventos fueron con uso > budget | INFERIDO |
| El reclaim alcanza lo que salió con probabilidad 50 % (hasta 3.1.8) | cubre texturas activas y heaps de rayos, ~1/3 de lo que hay en la placa; **no** `space`, benches ni datos de cuadros | **SUPUESTO**; barrido 0–100 % |
| Con 3.1.9: **70 %** sin lugar, **80 %** con 128 MiB libres | MEDIDO en el código qué entra (`Space::pageables`: todos los heaps de buffers y datos de cuadro, siempre; `Card::pageables`: los de archivos, con lugar). Con la composición de la sesión medida de T12 (a la mitad: uso ~6700 MiB; render no muertas ~1600, rayos ~570, buffers ~1890, archivos ~580), lo que el reclaim alcanza pasa de 32 % de la placa a 61 % (69 % con lugar): de lo que **no** alcanzaba, ahora alcanza 43 % (54 %). El supuesto sube en esa proporción: 0,5 + 0,5 × 0,43 ≈ 0,7 y 0,5 + 0,5 × 0,54 ≈ 0,8. Quedan afuera: triángulos de rayos, benches, texturas «cold» y ~1500 MiB que la línea no nombra | **SUPUESTO** (la regla de tres; que Windows elija en proporción al tamaño). T7 y T11 lo barren: 50 % también en 3.1.9, 0 % y 100 % |
| Con 3.1.9 en Radeon, la memoria de rayos no baja | `field.rs`: un bloque vacío no se devuelve (`CLANCY_RT_STAYS_MAPPED`) | INFERIDO del código; que el pico de la traza (sin `RT=min`) valga para otra sesión, SUPUESTO. T7 y T11 lo sacan («los rayos no se quedan») |
| Si hay lugar y lo alcanza, vuelve todo de una | – | SUPUESTO |
| Windows saca primero texturas de render muertas, tantas como haya con prioridad mínima | prioridad `MINIMUM` de `stale.rs` | INFERIDO; T11 lo prueba al revés. El log lo contradice en parte: ver `LEAPFROG3-OWNER.md` |
| Si las muertas bajan de lo que hay afuera, esas se usan de nuevo y faltan; el reclaim las alcanza | son texturas de render | INFERIDO |
| Las muertas duermen con menos de 768 MiB libres (y hasta que haya 1024) | `asleep.rs`, `card::short` | INFERIDO del código (reescrito) |
| Tres cuartos de las muertas pueden dormir (2D, sin gemelas, ≥ 1 MiB, y con el fork no las que mostró la ventana), a 32 MiB/s, y ninguna despierta de golpe | `Textures::over_with` | **SUPUESTO**; T11 lo prueba con la mitad. La velocidad sale de «una pantalla cada 9 cuadros»: cualquier valor > 2 MiB/s da las mismas tablas |
| fps: 256 MiB afuera = +8 % de tiempo por cuadro (3–19 %) | regresión con draws y rayos: 3 % ± 2 sin la escena pesada, 19 % ± 10 con ella | INFERIDO, muy confundido con la escena |
| fps: 256 MiB más de archivos al lado = +3 % (0–6 %) | misma regresión | INFERIDO, confundido |
| Budget 6278/6646/7071 por tercios | medidos en sesiones distintas; el peso, no | SUPUESTO |
| Sesiones: tramos de 1–4 min de la traza al azar, con el crecimiento de texturas de render según la hora | – | SUPUESTO: que otra partida se parezca a esta |

No se modelan: heaps vacíos que se sueltan antes, benches de rayos ociosos, ni lo de `LEAPFROG3-PREVENCION.md` (reserva, vuelta de las texturas, streaming):
«al lado» puede salir más alto acá que en la placa.
«min ≥128 afuera»: minutos de la sesión con 128 MiB o más afuera. «P30/60/120»: probabilidad de una democión sostenida (≥ 128 MiB por ≥ 60 s) antes de ese minuto.
«MiB a RAM»: texturas que se mudaron de la placa a RAM, sumadas. «al lado»: cuántas hay en RAM en promedio.
«de lo que hace falta» (T11): lo mismo sin contar las muertas. Los fps se calculan solo con lo que hace falta. En la columna de fps, el rango combina los extremos de las dos últimas relaciones.

## Resultados

<!-- tablas: tools/leapfrog3/sim -->
### T1. El modelo contra el log (sin fork)

| | log | modelo |
|---|---|---|
| uso, error medio absoluto / sesgo (MiB) | – | 36 / -25 |
| primera democión sostenida (min) | 48.5 | 48.4 |
| MiB·min afuera | 7616 | 7744 |
| momentos > 50 MiB sobre el budget (máx. 1/min) | – | 17 → 3 sostenidas, 3 pasajeras |

### T2. Traza real, con las demociones del log donde el uso simulado también pasa el budget

| | primera sostenida (min) | MiB·min | min ≥128 afuera | squeezes (en vano) | reclaims | MiB a RAM | al lado (media) |
|---|---|---|---|---|---|---|---|
| sin fork (3.1.9) | 71.4 | 1047 | 3.4 | 0 (0) | 1 | 1542 | 980 |
| fork 3.0 (cuenta vieja) | nunca | 474 | 0.1 | 0 (0) | 0 | 2046 | 1042 |
| PRUEBA 1: 3.3 sobre 3.1.9, por defecto | 71.4 | 1048 | 3.4 | 0 (0) | 0 | 1396 | 1046 |
| PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 71.4 | 1048 | 3.4 | 0 (0) | 0 | 1396 | 1046 |

### T3. La misma traza (71 min), 1000 veces con la suerte de Windows al azar

|  | P30 | P60 | P120 | min ≥128 afuera p50/p90/p95 | MiB·min | squeezes (en vano) | s c/u | reclaims | MiB a RAM | al lado (media) | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| sin fork (3.1.9) | 19 % | 80 % | 95 % | 7 / 23 / 54 | 3844 | 0.0 (0.0) | 0 | 8.15 | 1542 | 980 | +0.0 % (+0.0 a +0.0) |
| fork 3.0 (cuenta vieja) | 36 % | 89 % | 91 % | 16 / 46 / 55 | 6416 | 3.5 (3.0) | 110 | 1.09 | 1773 | 1043 | -0.9 % (-1.5 a -0.5) |
| PRUEBA 1: 3.3 sobre 3.1.9, por defecto | 24 % | 89 % | 98 % | 9 / 23 / 54 | 3989 | 0.0 (0.0) | 0 | 7.12 | 1396 | 1046 | -0.8 % (-1.6 a -0.2) |
| PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 18 % | 89 % | 98 % | 9 / 23 / 54 | 3985 | 2.5 (2.4) | 81 | 7.96 | 1396 | 1046 | -0.8 % (-1.6 a -0.1) |

### T4. Monte Carlo: 1000 sesiones de 120 min, budget 6278/6646/7071 por tercios, semilla 3130047

|  | P30 | P60 | P120 | min ≥128 afuera p50/p90/p95 | MiB·min | squeezes (en vano) | s c/u | reclaims | MiB a RAM | al lado (media) | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| sin fork (3.1.9) | 50 % | 82 % | 98 % | 39 / 100 / 106 | 13458 | 0.0 (0.0) | 0 | 29.48 | 3229 | 1025 | +0.0 % (+0.0 a +0.0) |
| fork 3.0 (cuenta vieja) | 52 % | 79 % | 94 % | 64 / 106 / 114 | 19580 | 6.0 (5.1) | 111 | 2.50 | 3839 | 1033 | -0.5 % (-0.3 a -0.9) |
| PRUEBA 1: 3.3 sobre 3.1.9, por defecto | 51 % | 80 % | 98 % | 43 / 97 / 103 | 13265 | 0.0 (0.0) | 0 | 23.97 | 1942 | 1069 | -0.5 % (-1.0 a +0.0) |
| PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 51 % | 79 % | 97 % | 43 / 98 / 103 | 13227 | 9.2 (8.5) | 82 | 25.97 | 1944 | 1069 | -0.5 % (-1.0 a +0.1) |
| budget 6278, sin fork (3.1.9) | 84 % | 100 % | 100 % | 70 / 105 / 111 | 18096 | 0.0 (0.0) | 0 | 36.84 | 1376 | 1089 | +0.0 % (+0.0 a +0.0) |
| budget 6278, fork 3.0 (cuenta vieja) | 95 % | 100 % | 100 % | 100 / 116 / 120 | 32972 | 10.1 (9.4) | 113 | 0.88 | 840 | 1098 | -2.3 % (-1.1 a -5.2) |
| budget 6278, PRUEBA 1: 3.3 sobre 3.1.9, por defecto | 93 % | 100 % | 100 % | 70 / 105 / 111 | 18475 | 0.0 (0.0) | 0 | 31.39 | 833 | 1097 | -0.2 % (-0.2 a -0.2) |
| budget 6278, PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 92 % | 100 % | 100 % | 72 / 105 / 111 | 18588 | 13.2 (12.8) | 84 | 32.24 | 833 | 1097 | -0.2 % (-0.2 a -0.3) |
| budget 6646, sin fork (3.1.9) | 43 % | 91 % | 100 % | 47 / 98 / 103 | 14537 | 0.0 (0.0) | 0 | 30.64 | 2813 | 1050 | +0.0 % (+0.0 a +0.0) |
| budget 6646, fork 3.0 (cuenta vieja) | 43 % | 82 % | 99 % | 49 / 99 / 105 | 15775 | 6.5 (5.1) | 109 | 2.45 | 2489 | 1079 | +0.4 % (-0.4 a +1.6) |
| budget 6646, PRUEBA 1: 3.3 sobre 3.1.9, por defecto | 47 % | 92 % | 100 % | 48 / 95 / 101 | 14573 | 0.0 (0.0) | 0 | 25.16 | 1526 | 1085 | -0.4 % (-0.8 a -0.1) |
| budget 6646, PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 46 % | 92 % | 100 % | 49 / 95 / 100 | 14627 | 11.0 (10.6) | 83 | 26.46 | 1524 | 1085 | -0.4 % (-0.8 a -0.1) |
| budget 7071, sin fork (3.1.9) | 23 % | 57 % | 93 % | 11 / 94 / 103 | 8496 | 0.0 (0.0) | 0 | 22.83 | 5415 | 935 | +0.0 % (+0.0 a +0.0) |
| budget 7071, fork 3.0 (cuenta vieja) | 22 % | 54 % | 86 % | 18 / 88 / 98 | 9880 | 1.5 (1.0) | 109 | 4.18 | 8206 | 924 | +0.8 % (+0.5 a +1.5) |
| budget 7071, PRUEBA 1: 3.3 sobre 3.1.9, por defecto | 16 % | 51 % | 92 % | 12 / 75 / 92 | 7007 | 0.0 (0.0) | 0 | 15.10 | 3451 | 1025 | -0.7 % (-2.0 a +0.8) |
| budget 7071, PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 14 % | 49 % | 91 % | 10 / 75 / 92 | 6858 | 3.2 (2.0) | 79 | 19.24 | 3457 | 1025 | -0.7 % (-1.9 a +0.9) |

### T5a. PRUEBA 1 (por defecto: sin squeeze ni reclaim del fork): solo el margen

|  | P30 | P60 | P120 | min ≥128 afuera p50/p90/p95 | MiB·min | squeezes (en vano) | s c/u | reclaims | MiB a RAM | al lado (media) | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| MARGIN 0 | 55 % | 84 % | 98 % | 43 / 99 / 106 | 13824 | 0.0 (0.0) | 0 | 25.82 | 2973 | 1029 | -0.1 % (-0.1 a -0.2) |
| MARGIN 200 | 52 % | 81 % | 98 % | 43 / 97 / 103 | 13304 | 0.0 (0.0) | 0 | 24.10 | 2230 | 1058 | -0.4 % (-0.8 a +0.0) |
| MARGIN 250 | 52 % | 80 % | 98 % | 43 / 97 / 103 | 13261 | 0.0 (0.0) | 0 | 23.96 | 2085 | 1064 | -0.4 % (-0.9 a +0.0) |
| MARGIN 300 | 51 % | 80 % | 98 % | 43 / 97 / 103 | 13265 | 0.0 (0.0) | 0 | 23.97 | 1942 | 1069 | -0.5 % (-1.0 a +0.0) |
| MARGIN 350 | 51 % | 80 % | 98 % | 43 / 97 / 102 | 13197 | 0.0 (0.0) | 0 | 23.79 | 1799 | 1074 | -0.5 % (-1.1 a +0.1) |
| MARGIN 400 | 51 % | 80 % | 98 % | 43 / 97 / 102 | 13190 | 0.0 (0.0) | 0 | 23.77 | 1658 | 1078 | -0.6 % (-1.2 a +0.1) |
| MARGIN 500 | 51 % | 80 % | 98 % | 43 / 97 / 102 | 13186 | 0.0 (0.0) | 0 | 23.76 | 1397 | 1085 | -0.7 % (-1.4 a +0.1) |

### T5. Barrido con PRUEBA 2 (`CLANCY_FORK_SQUEEZE=1`, `CLANCY_FORK_RECLAIM=1`; un parámetro por vez; el resto: 300 / 256 / 128 / 15)

|  | P30 | P60 | P120 | min ≥128 afuera p50/p90/p95 | MiB·min | squeezes (en vano) | s c/u | reclaims | MiB a RAM | al lado (media) | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| MARGIN 200 | 51 % | 79 % | 97 % | 43 / 98 / 103 | 13268 | 9.2 (8.5) | 82 | 26.13 | 2229 | 1058 | -0.4 % (-0.8 a +0.0) |
| MARGIN 250 | 51 % | 79 % | 97 % | 43 / 98 / 103 | 13221 | 9.2 (8.5) | 82 | 25.95 | 2086 | 1064 | -0.4 % (-0.9 a +0.1) |
| MARGIN 300 | 51 % | 79 % | 97 % | 43 / 98 / 103 | 13227 | 9.2 (8.5) | 82 | 25.97 | 1944 | 1069 | -0.5 % (-1.0 a +0.1) |
| MARGIN 350 | 51 % | 79 % | 97 % | 43 / 98 / 103 | 13156 | 9.2 (8.5) | 82 | 25.73 | 1798 | 1074 | -0.5 % (-1.1 a +0.1) |
| MARGIN 400 | 51 % | 79 % | 97 % | 43 / 98 / 103 | 13150 | 9.2 (8.5) | 82 | 25.71 | 1659 | 1078 | -0.6 % (-1.2 a +0.1) |
| MARGIN 500 | 51 % | 79 % | 97 % | 43 / 98 / 103 | 13148 | 9.2 (8.5) | 82 | 25.71 | 1397 | 1085 | -0.7 % (-1.4 a +0.1) |
| SQUEEZE 256 | 51 % | 79 % | 97 % | 43 / 98 / 103 | 13227 | 9.2 (8.5) | 82 | 25.97 | 1944 | 1069 | -0.5 % (-1.0 a +0.1) |
| SQUEEZE 384 | 51 % | 79 % | 97 % | 43 / 98 / 103 | 13227 | 8.9 (8.2) | 101 | 25.97 | 1943 | 1069 | -0.5 % (-1.0 a +0.1) |
| SQUEEZE 448 | 51 % | 79 % | 97 % | 43 / 98 / 103 | 13227 | 8.5 (7.9) | 111 | 25.97 | 1943 | 1069 | -0.5 % (-1.0 a +0.1) |
| SQUEEZE 640 | 51 % | 79 % | 97 % | 43 / 98 / 103 | 13226 | 8.1 (7.5) | 140 | 25.97 | 1942 | 1069 | -0.5 % (-1.0 a +0.1) |
| umbral 128 | 51 % | 79 % | 97 % | 43 / 98 / 103 | 13227 | 9.2 (8.5) | 82 | 25.97 | 1944 | 1069 | -0.5 % (-1.0 a +0.1) |
| umbral 192 | 51 % | 79 % | 97 % | 43 / 98 / 103 | 13227 | 5.8 (5.3) | 82 | 25.97 | 1944 | 1069 | -0.5 % (-1.0 a +0.1) |
| umbral 256 | 51 % | 79 % | 97 % | 43 / 98 / 103 | 13227 | 2.8 (2.7) | 82 | 25.97 | 1945 | 1069 | -0.5 % (-1.0 a +0.1) |
| espera 10 s | 51 % | 79 % | 97 % | 43 / 98 / 103 | 13227 | 9.4 (8.7) | 82 | 25.97 | 1944 | 1069 | -0.5 % (-1.0 a +0.1) |
| espera 15 s | 51 % | 79 % | 97 % | 43 / 98 / 103 | 13227 | 9.2 (8.5) | 82 | 25.97 | 1944 | 1069 | -0.5 % (-1.0 a +0.1) |
| espera 20 s | 51 % | 79 % | 97 % | 43 / 98 / 103 | 13227 | 9.1 (8.4) | 82 | 25.97 | 1944 | 1069 | -0.5 % (-1.0 a +0.1) |
| espera 30 s | 51 % | 79 % | 97 % | 43 / 98 / 103 | 13227 | 8.8 (8.2) | 82 | 25.97 | 1944 | 1069 | -0.5 % (-1.0 a +0.1) |
| MARGIN 0 | 56 % | 84 % | 98 % | 44 / 100 / 106 | 13830 | 9.3 (8.6) | 82 | 28.05 | 2965 | 1029 | -0.1 % (-0.1 a -0.2) |

### T6. El mismo barrido con la cuenta vieja (`CLANCY_FORK_ROOM_NET=0`)

|  | P30 | P60 | P120 | min ≥128 afuera p50/p90/p95 | MiB·min | squeezes (en vano) | s c/u | reclaims | MiB a RAM | al lado (media) | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| MARGIN 200 | 57 % | 86 % | 99 % | 45 / 99 / 104 | 13928 | 10.7 (10.1) | 83 | 21.58 | 2214 | 1058 | -0.5 % (-0.8 a -0.4) |
| MARGIN 250 | 56 % | 85 % | 99 % | 44 / 99 / 104 | 13883 | 10.7 (10.1) | 83 | 21.47 | 2074 | 1064 | -0.6 % (-1.0 a -0.4) |
| MARGIN 300 | 56 % | 85 % | 99 % | 45 / 99 / 104 | 13882 | 10.7 (10.1) | 83 | 21.48 | 1936 | 1069 | -0.7 % (-1.1 a -0.4) |
| MARGIN 350 | 56 % | 85 % | 99 % | 44 / 99 / 104 | 13811 | 10.7 (10.1) | 83 | 21.36 | 1794 | 1074 | -0.7 % (-1.2 a -0.3) |
| MARGIN 400 | 56 % | 85 % | 99 % | 44 / 99 / 104 | 13813 | 10.7 (10.1) | 83 | 21.36 | 1655 | 1078 | -0.8 % (-1.3 a -0.3) |
| MARGIN 500 | 56 % | 85 % | 99 % | 44 / 99 / 104 | 13814 | 10.7 (10.1) | 83 | 21.35 | 1397 | 1085 | -0.8 % (-1.4 a -0.3) |
| SQUEEZE 256 | 56 % | 85 % | 99 % | 45 / 99 / 104 | 13882 | 10.7 (10.1) | 83 | 21.48 | 1936 | 1069 | -0.7 % (-1.1 a -0.4) |
| SQUEEZE 384 | 56 % | 85 % | 99 % | 45 / 99 / 104 | 13882 | 10.2 (9.7) | 102 | 21.48 | 1933 | 1069 | -0.7 % (-1.1 a -0.4) |
| SQUEEZE 448 | 56 % | 85 % | 99 % | 45 / 99 / 104 | 13882 | 9.9 (9.4) | 112 | 21.48 | 1932 | 1069 | -0.7 % (-1.1 a -0.4) |
| SQUEEZE 640 | 56 % | 85 % | 99 % | 45 / 99 / 104 | 13882 | 9.4 (8.9) | 141 | 21.48 | 1933 | 1069 | -0.7 % (-1.1 a -0.4) |
| umbral 128 | 56 % | 85 % | 99 % | 45 / 99 / 104 | 13882 | 10.7 (10.1) | 83 | 21.48 | 1936 | 1069 | -0.7 % (-1.1 a -0.4) |
| umbral 192 | 56 % | 85 % | 99 % | 45 / 99 / 104 | 13882 | 6.7 (6.4) | 83 | 21.48 | 1937 | 1069 | -0.7 % (-1.1 a -0.4) |
| umbral 256 | 56 % | 85 % | 99 % | 45 / 99 / 104 | 13882 | 3.1 (3.1) | 82 | 21.48 | 1937 | 1069 | -0.7 % (-1.1 a -0.4) |
| espera 10 s | 56 % | 85 % | 99 % | 45 / 99 / 104 | 13882 | 10.8 (10.3) | 83 | 21.48 | 1936 | 1069 | -0.7 % (-1.1 a -0.4) |
| espera 15 s | 56 % | 85 % | 99 % | 45 / 99 / 104 | 13882 | 10.7 (10.1) | 83 | 21.48 | 1936 | 1069 | -0.7 % (-1.1 a -0.4) |
| espera 20 s | 56 % | 85 % | 99 % | 45 / 99 / 104 | 13882 | 10.5 (10.1) | 83 | 21.48 | 1935 | 1069 | -0.7 % (-1.1 a -0.4) |
| espera 30 s | 56 % | 85 % | 99 % | 45 / 99 / 104 | 13882 | 10.4 (9.9) | 83 | 21.48 | 1935 | 1069 | -0.7 % (-1.1 a -0.4) |
| MARGIN 0 | 60 % | 88 % | 99 % | 46 / 101 / 106 | 14394 | 10.7 (10.1) | 83 | 22.96 | 2943 | 1029 | -0.3 % (-0.2 a -0.6) |

### T7. Sensibilidad a lo que se supone

|  | P30 | P60 | P120 | min ≥128 afuera p50/p90/p95 | MiB·min | squeezes (en vano) | s c/u | reclaims | MiB a RAM | al lado (media) | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| reclaim recupera 0 %: sin fork (3.1.9) | 75 % | 95 % | 100 % | 99 / 117 / 119 | 27545 | 0.0 (0.0) | 0 | 65.75 | 3229 | 1025 | +0.0 % (+0.0 a +0.0) |
| reclaim recupera 0 %: fork 3.0 (cuenta vieja) | 55 % | 80 % | 95 % | 79 / 109 / 120 | 21233 | 5.8 (4.9) | 111 | 3.04 | 3689 | 1036 | +2.8 % (+0.8 a +7.1) |
| reclaim recupera 0 %: PRUEBA 1: 3.3 sobre 3.1.9, por defecto | 61 % | 88 % | 99 % | 94 / 111 / 118 | 25768 | 0.0 (0.0) | 0 | 56.66 | 1859 | 1069 | -0.1 % (-0.9 a +1.1) |
| reclaim recupera 0 %: PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 61 % | 88 % | 99 % | 94 / 111 / 118 | 25762 | 6.0 (5.1) | 81 | 60.99 | 1859 | 1069 | -0.1 % (-0.9 a +1.1) |
| reclaim recupera 100 %: sin fork (3.1.9) | 38 % | 74 % | 96 % | 16 / 27 / 29 | 6087 | 0.0 (0.0) | 0 | 10.21 | 3229 | 1025 | +0.0 % (+0.0 a +0.0) |
| reclaim recupera 100 %: fork 3.0 (cuenta vieja) | 50 % | 78 % | 94 % | 29 / 102 / 105 | 17291 | 6.3 (5.4) | 110 | 1.87 | 4045 | 1029 | -1.8 % (-0.7 a -4.0) |
| reclaim recupera 100 %: PRUEBA 1: 3.3 sobre 3.1.9, por defecto | 48 % | 78 % | 97 % | 22 / 36 / 39 | 6778 | 0.0 (0.0) | 0 | 8.42 | 1967 | 1069 | -0.7 % (-1.1 a -0.5) |
| reclaim recupera 100 %: PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 46 % | 74 % | 95 % | 21 / 35 / 38 | 6543 | 9.9 (9.4) | 83 | 8.78 | 1968 | 1069 | -0.7 % (-1.1 a -0.4) |
| reclaim recupera 50 % (3.1.9 no alcanza más que 3.1.8): sin fork (3.1.9) | 58 % | 88 % | 99 % | 80 / 111 / 117 | 19473 | 0.0 (0.0) | 0 | 45.28 | 3229 | 1025 | +0.0 % (+0.0 a +0.0) |
| reclaim recupera 50 % (3.1.9 no alcanza más que 3.1.8): fork 3.0 (cuenta vieja) | 52 % | 79 % | 94 % | 64 / 106 / 114 | 19580 | 6.0 (5.1) | 111 | 2.50 | 3839 | 1033 | +1.1 % (+0.3 a +2.9) |
| reclaim recupera 50 % (3.1.9 no alcanza más que 3.1.8): PRUEBA 1: 3.3 sobre 3.1.9, por defecto | 55 % | 84 % | 98 % | 76 / 105 / 112 | 18499 | 0.0 (0.0) | 0 | 37.35 | 1907 | 1069 | -0.3 % (-1.0 a +0.5) |
| reclaim recupera 50 % (3.1.9 no alcanza más que 3.1.8): PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 55 % | 83 % | 98 % | 75 / 105 / 112 | 18338 | 7.9 (7.1) | 82 | 40.27 | 1908 | 1069 | -0.3 % (-0.9 a +0.6) |
| los rayos no se quedan (`CLANCY_RT_STAYS_MAPPED=0`): sin fork (3.1.9) | 30 % | 60 % | 87 % | 10 / 94 / 103 | 8199 | 0.0 (0.0) | 0 | 24.88 | 7723 | 844 | +0.0 % (+0.0 a +0.0) |
| los rayos no se quedan (`CLANCY_RT_STAYS_MAPPED=0`): fork 3.0 (cuenta vieja) | 52 % | 79 % | 94 % | 64 / 106 / 114 | 19580 | 6.0 (5.1) | 111 | 2.50 | 3839 | 1033 | -3.7 % (-4.9 a -3.7) |
| los rayos no se quedan (`CLANCY_RT_STAYS_MAPPED=0`): PRUEBA 1: 3.3 sobre 3.1.9, por defecto | 27 % | 57 % | 81 % | 7 / 82 / 97 | 6920 | 0.0 (0.0) | 0 | 16.92 | 5152 | 994 | -1.5 % (-3.4 a +0.7) |
| los rayos no se quedan (`CLANCY_RT_STAYS_MAPPED=0`): PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 27 % | 55 % | 78 % | 7 / 81 / 97 | 6882 | 3.4 (2.2) | 80 | 18.98 | 5148 | 995 | -1.5 % (-3.4 a +0.7) |
| prob. sostenida 7 % (extremo 5 %): sin fork (3.1.9) | 26 % | 59 % | 88 % | 14 / 90 / 100 | 8614 | 0.0 (0.0) | 0 | 13.66 | 3229 | 1025 | +0.0 % (+0.0 a +0.0) |
| prob. sostenida 7 % (extremo 5 %): fork 3.0 (cuenta vieja) | 32 % | 57 % | 81 % | 38 / 100 / 104 | 13683 | 4.5 (4.0) | 110 | 1.56 | 4097 | 1026 | -0.5 % (-0.2 a -1.1) |
| prob. sostenida 7 % (extremo 5 %): PRUEBA 1: 3.3 sobre 3.1.9, por defecto | 32 % | 67 % | 91 % | 19 / 87 / 97 | 8459 | 0.0 (0.0) | 0 | 9.99 | 1962 | 1069 | -0.5 % (-1.0 a +0.0) |
| prob. sostenida 7 % (extremo 5 %): PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 32 % | 66 % | 90 % | 19 / 87 / 97 | 8454 | 6.0 (5.6) | 82 | 11.19 | 1962 | 1069 | -0.5 % (-1.0 a +0.0) |
| prob. sostenida 36 % (extremo 95 %): sin fork (3.1.9) | 70 % | 92 % | 99 % | 74 / 105 / 114 | 19868 | 0.0 (0.0) | 0 | 53.83 | 3229 | 1025 | +0.0 % (+0.0 a +0.0) |
| prob. sostenida 36 % (extremo 95 %): fork 3.0 (cuenta vieja) | 69 % | 93 % | 99 % | 78 / 111 / 120 | 25902 | 7.2 (6.0) | 111 | 3.51 | 3669 | 1039 | -0.2 % (-0.3 a -0.0) |
| prob. sostenida 36 % (extremo 95 %): PRUEBA 1: 3.3 sobre 3.1.9, por defecto | 63 % | 88 % | 99 % | 72 / 103 / 107 | 19126 | 0.0 (0.0) | 0 | 45.77 | 1918 | 1069 | -0.4 % (-1.0 a +0.4) |
| prob. sostenida 36 % (extremo 95 %): PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 63 % | 87 % | 99 % | 72 / 103 / 108 | 19158 | 10.9 (9.9) | 82 | 48.61 | 1919 | 1069 | -0.4 % (-1.0 a +0.3) |
| cuenta desde +0 MiB: sin fork (3.1.9) | 46 % | 82 % | 98 % | 32 / 99 / 106 | 12388 | 0.0 (0.0) | 0 | 24.62 | 3229 | 1025 | +0.0 % (+0.0 a +0.0) |
| cuenta desde +0 MiB: fork 3.0 (cuenta vieja) | 52 % | 80 % | 95 % | 62 / 106 / 113 | 18725 | 5.8 (5.0) | 110 | 2.55 | 3845 | 1034 | -0.6 % (-0.4 a -1.1) |
| cuenta desde +0 MiB: PRUEBA 1: 3.3 sobre 3.1.9, por defecto | 49 % | 80 % | 98 % | 35 / 95 / 102 | 12040 | 0.0 (0.0) | 0 | 18.91 | 1944 | 1069 | -0.5 % (-1.0 a +0.1) |
| cuenta desde +0 MiB: PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 47 % | 79 % | 97 % | 34 / 95 / 102 | 11982 | 8.6 (7.9) | 82 | 20.74 | 1944 | 1069 | -0.4 % (-1.0 a +0.2) |
| cuenta desde +100 MiB: sin fork (3.1.9) | 50 % | 83 % | 98 % | 47 / 99 / 103 | 14156 | 0.0 (0.0) | 0 | 33.35 | 3229 | 1025 | +0.0 % (+0.0 a +0.0) |
| cuenta desde +100 MiB: fork 3.0 (cuenta vieja) | 52 % | 79 % | 95 % | 63 / 106 / 116 | 20194 | 6.0 (5.1) | 110 | 2.45 | 3817 | 1034 | -0.4 % (-0.3 a -0.8) |
| cuenta desde +100 MiB: PRUEBA 1: 3.3 sobre 3.1.9, por defecto | 52 % | 81 % | 98 % | 46 / 97 / 102 | 14018 | 0.0 (0.0) | 0 | 27.70 | 1944 | 1069 | -0.5 % (-1.0 a +0.0) |
| cuenta desde +100 MiB: PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 51 % | 80 % | 97 % | 47 / 98 / 102 | 14046 | 9.6 (8.9) | 82 | 29.74 | 1943 | 1069 | -0.5 % (-1.0 a -0.0) |
| mudanza 6 MiB/s: sin fork (3.1.9) | 52 % | 83 % | 98 % | 42 / 101 / 107 | 13759 | 0.0 (0.0) | 0 | 30.48 | 2717 | 1021 | +0.0 % (+0.0 a +0.0) |
| mudanza 6 MiB/s: fork 3.0 (cuenta vieja) | 54 % | 80 % | 95 % | 63 / 107 / 116 | 19581 | 6.0 (5.2) | 111 | 2.56 | 3005 | 1029 | -0.4 % (-0.3 a -0.7) |
| mudanza 6 MiB/s: PRUEBA 1: 3.3 sobre 3.1.9, por defecto | 53 % | 81 % | 98 % | 43 / 97 / 103 | 13376 | 0.0 (0.0) | 0 | 24.33 | 1672 | 1066 | -0.5 % (-1.0 a +0.2) |
| mudanza 6 MiB/s: PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 52 % | 80 % | 97 % | 43 / 98 / 103 | 13339 | 9.2 (8.6) | 82 | 26.40 | 1674 | 1066 | -0.5 % (-1.0 a +0.2) |
| mudanza 32 MiB/s: sin fork (3.1.9) | 49 % | 82 % | 98 % | 39 / 99 / 105 | 13325 | 0.0 (0.0) | 0 | 29.09 | 3580 | 1026 | +0.0 % (+0.0 a +0.0) |
| mudanza 32 MiB/s: fork 3.0 (cuenta vieja) | 53 % | 82 % | 96 % | 64 / 105 / 113 | 19790 | 5.9 (5.1) | 110 | 2.68 | 4440 | 1036 | -0.5 % (-0.4 a -1.0) |
| mudanza 32 MiB/s: PRUEBA 1: 3.3 sobre 3.1.9, por defecto | 51 % | 80 % | 98 % | 43 / 97 / 102 | 13211 | 0.0 (0.0) | 0 | 23.84 | 2100 | 1070 | -0.5 % (-1.0 a -0.0) |
| mudanza 32 MiB/s: PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 50 % | 79 % | 97 % | 43 / 98 / 103 | 13172 | 9.2 (8.5) | 82 | 25.79 | 2102 | 1070 | -0.5 % (-1.0 a +0.0) |
| el juego pide +150 MiB: sin fork (3.1.9) | 59 % | 90 % | 99 % | 51 / 103 / 111 | 15433 | 0.0 (0.0) | 0 | 32.56 | 2496 | 1050 | +0.0 % (+0.0 a +0.0) |
| el juego pide +150 MiB: fork 3.0 (cuenta vieja) | 64 % | 86 % | 97 % | 87 / 116 / 120 | 23814 | 6.8 (6.2) | 111 | 2.06 | 2785 | 1068 | -1.2 % (-0.8 a -2.3) |
| el juego pide +150 MiB: PRUEBA 1: 3.3 sobre 3.1.9, por defecto | 63 % | 90 % | 99 % | 51 / 101 / 106 | 15211 | 0.0 (0.0) | 0 | 26.37 | 1512 | 1082 | -0.3 % (-0.7 a +0.1) |
| el juego pide +150 MiB: PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 62 % | 89 % | 99 % | 53 / 102 / 107 | 15464 | 11.2 (10.5) | 83 | 28.77 | 1512 | 1082 | -0.4 % (-0.7 a -0.1) |

### T8. Cuánto cambia si otra cosa (RT, streaming, reserva) hace que el juego pida menos (fps: solo por memoria)

|  | P30 | P60 | P120 | min ≥128 afuera p50/p90/p95 | MiB·min | squeezes (en vano) | s c/u | reclaims | MiB a RAM | al lado (media) | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| -150 MiB: sin fork (3.1.9) | 42 % | 76 % | 94 % | 35 / 97 / 104 | 12244 | 0.0 (0.0) | 0 | 29.31 | 4340 | 987 | +0.0 % (+0.0 a +0.0) |
| -150 MiB: fork 3.0 (cuenta vieja) | 41 % | 72 % | 91 % | 46 / 99 / 104 | 15392 | 4.6 (3.8) | 109 | 3.21 | 4820 | 983 | +0.3 % (+0.2 a +0.6) |
| -150 MiB: PRUEBA 1: 3.3 sobre 3.1.9, por defecto | 40 % | 72 % | 92 % | 37 / 93 / 99 | 11492 | 0.0 (0.0) | 0 | 22.19 | 2421 | 1051 | -0.6 % (-1.4 a +0.4) |
| -150 MiB: PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 39 % | 72 % | 92 % | 37 / 93 / 100 | 11569 | 8.0 (7.4) | 82 | 23.60 | 2421 | 1051 | -0.6 % (-1.4 a +0.3) |
| -300 MiB: sin fork (3.1.9) | 32 % | 69 % | 90 % | 26 / 95 / 104 | 10918 | 0.0 (0.0) | 0 | 27.20 | 5235 | 932 | +0.0 % (+0.0 a +0.0) |
| -300 MiB: fork 3.0 (cuenta vieja) | 31 % | 64 % | 88 % | 35 / 96 / 102 | 12785 | 3.6 (2.8) | 109 | 3.29 | 5900 | 919 | +0.6 % (+0.5 a +1.2) |
| -300 MiB: PRUEBA 1: 3.3 sobre 3.1.9, por defecto | 27 % | 61 % | 81 % | 27 / 86 / 95 | 9712 | 0.0 (0.0) | 0 | 18.89 | 3120 | 1025 | -0.8 % (-2.1 a +0.6) |
| -300 MiB: PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 27 % | 62 % | 82 % | 27 / 87 / 95 | 9756 | 6.4 (5.7) | 81 | 21.10 | 3121 | 1025 | -0.8 % (-2.1 a +0.6) |
| -450 MiB: sin fork (3.1.9) | 25 % | 60 % | 86 % | 16 / 93 / 103 | 9479 | 0.0 (0.0) | 0 | 25.66 | 5907 | 865 | +0.0 % (+0.0 a +0.0) |
| -450 MiB: fork 3.0 (cuenta vieja) | 24 % | 56 % | 82 % | 20 / 87 / 96 | 9830 | 2.2 (1.3) | 105 | 4.05 | 6906 | 837 | +1.2 % (+1.0 a +2.0) |
| -450 MiB: PRUEBA 1: 3.3 sobre 3.1.9, por defecto | 17 % | 49 % | 70 % | 12 / 81 / 93 | 7801 | 0.0 (0.0) | 0 | 15.76 | 4170 | 988 | -1.1 % (-2.7 a +0.8) |
| -450 MiB: PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 17 % | 50 % | 70 % | 11 / 81 / 92 | 7789 | 4.4 (3.8) | 80 | 17.68 | 4169 | 988 | -1.1 % (-2.7 a +0.8) |
| -600 MiB: sin fork (3.1.9) | 23 % | 52 % | 79 % | 9 / 92 / 101 | 8397 | 0.0 (0.0) | 0 | 24.69 | 6774 | 786 | +0.0 % (+0.0 a +0.0) |
| -600 MiB: fork 3.0 (cuenta vieja) | 20 % | 48 % | 77 % | 13 / 85 / 95 | 8552 | 1.3 (0.7) | 106 | 3.88 | 7776 | 740 | +1.4 % (+1.4 a +2.0) |
| -600 MiB: PRUEBA 1: 3.3 sobre 3.1.9, por defecto | 13 % | 38 % | 60 % | 4 / 72 / 87 | 6120 | 0.0 (0.0) | 0 | 13.14 | 5098 | 935 | -1.3 % (-3.3 a +1.1) |
| -600 MiB: PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 12 % | 36 % | 61 % | 4 / 72 / 88 | 6017 | 3.3 (2.7) | 80 | 13.95 | 5098 | 935 | -1.2 % (-3.2 a +1.2) |

### T9. Las sesiones sintéticas contra el log (sin fork, budget 6646)

| | log | sintéticas |
|---|---|---|
| margen p5/p50/p95 (MiB) | -483 / 75 / 205 | -646 / -249 / 276 |
| salto en 5 s p95/p99 (MiB) | +72 / +247 | +88 / +290 |
| tiempo sobre el budget | 11.4 % | 70.7 % |

### T10a. La prueba de presión por adelantado, con 384 MiB: segundos desde que se sueltan hasta que afuera < 64 MiB (128 MiB sacados; budget 6646; 15 min)

| uso sin texturas de archivos (MiB) | sin fork | fork 3.0 (cuenta vieja) | PRUEBA 1 | PRUEBA 2 | cualquiera, si el reclaim no alcanza lo sacado |
|---|---|---|---|---|---|
| 6150 | 0 s | no saca nada | no saca nada | no saca nada | no saca nada |
| 6250 | 0 s | no saca nada | no saca nada | no saca nada | no saca nada |
| 6350 | 0 s | 100 s | no saca nada | no saca nada | no saca nada |
| 6450 | 0 s | 100 s | 0 s | 0 s | no vuelve |
| 6550 | 0 s | no vuelve | 0 s | 0 s | no vuelve |

### T10b. La prueba de presión por adelantado, con 768 MiB: segundos desde que se sueltan hasta que afuera < 64 MiB (256 MiB sacados; budget 6646; 15 min)

| uso sin texturas de archivos (MiB) | sin fork | fork 3.0 (cuenta vieja) | PRUEBA 1 | PRUEBA 2 | cualquiera, si el reclaim no alcanza lo sacado |
|---|---|---|---|---|---|
| 6150 | 0 s | 97 s | 0 s | 0 s | no vuelve |
| 6250 | 0 s | 97 s | 0 s | 0 s | no vuelve |
| 6350 | 0 s | no vuelve | 0 s | 0 s | no vuelve |
| 6450 | 0 s | no vuelve | 0 s | 0 s | no vuelve |
| 6550 | 0 s | no vuelve | 0 s | 0 s | no vuelve |

### T11. Un solo dueño, las muertas que duermen (3.1.8) y el reclaim completo (3.1.9): las sesiones de T4, según qué saca Windows primero y qué alcanza el reclaim

| | P30 | P60 | P120 | min ≥128 afuera p50/p90 | min ≥128 de lo que hace falta p50/p90 | MiB afuera que hacen falta (media) | MiB dormidos (media) | squeezes (en vano) | reclaims | MiB a RAM | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| primero las muertas, reclaim según el código (50 %; 3.1.9: 70/80 %): sin fork (3.1.6) | 69 % | 93 % | 100 % | 49 / 106 | 8 / 106 | 58 | 0 | 0.0 (0.0) | 37.48 | 6777 | +0.0 % (+0.0 a +0.0) |
| primero las muertas, reclaim según el código (50 %; 3.1.9: 70/80 %): sin fork (3.1.8) | 42 % | 74 % | 94 % | 59 / 110 | 57 / 110 | 106 | 189 | 0.0 (0.0) | 48.89 | 7723 | -1.0 % (+0.5 a -3.5) |
| primero las muertas, reclaim según el código (50 %; 3.1.9: 70/80 %): sin fork (3.1.9) | 50 % | 82 % | 98 % | 39 / 100 | 35 / 100 | 92 | 189 | 0.0 (0.0) | 29.48 | 3229 | -2.6 % (-3.5 a -2.4) |
| primero las muertas, reclaim según el código (50 %; 3.1.9: 70/80 %): 3.1 | 51 % | 79 % | 94 % | 51 / 99 | 14 / 96 | 69 | 0 | 5.3 (3.9) | 5.18 | 3888 | -2.0 % (-3.5 a -0.8) |
| primero las muertas, reclaim según el código (50 %; 3.1.9: 70/80 %): 3.2: PRUEBA 1 sobre 3.1.6 | 51 % | 79 % | 94 % | 46 / 98 | 6 / 93 | 52 | 0 | 0.0 (0.0) | 21.45 | 4261 | -1.4 % (-3.1 a +0.5) |
| primero las muertas, reclaim según el código (50 %; 3.1.9: 70/80 %): 3.3: PRUEBA 1 sobre 3.1.8 | 32 % | 62 % | 86 % | 37 / 100 | 36 / 99 | 84 | 189 | 0.0 (0.0) | 34.42 | 4943 | -2.1 % (-2.9 a -1.9) |
| primero las muertas, reclaim según el código (50 %; 3.1.9: 70/80 %): PRUEBA 1 (3.3 sobre 3.1.9, por defecto) | 51 % | 80 % | 98 % | 43 / 97 | 38 / 97 | 91 | 189 | 0.0 (0.0) | 23.97 | 1942 | -3.1 % (-4.5 a -2.4) |
| primero las muertas, reclaim según el código (50 %; 3.1.9: 70/80 %): PRUEBA 1 sin que los rayos se queden (`CLANCY_RT_STAYS_MAPPED=0`) | 27 % | 57 % | 81 % | 7 / 82 | 6 / 81 | 44 | 189 | 0.0 (0.0) | 16.92 | 5152 | -0.8 % (-2.3 a +1.1) |
| primero las muertas, reclaim según el código (50 %; 3.1.9: 70/80 %): PRUEBA 1 sin dormir (`CLANCY_NATIVE_PICTURES_SLEEP=0`) | 70 % | 95 % | 100 % | 54 / 87 | 10 / 71 | 54 | 0 | 0.0 (0.0) | 24.19 | 1640 | -2.0 % (-4.3 a +0.3) |
| primero las muertas, reclaim según el código (50 %; 3.1.9: 70/80 %): PRUEBA 1 quieta (sin dormir ni reclaim; los rayos se quedan igual) | 73 % | 95 % | 100 % | 99 / 117 | 96 / 115 | 215 | 0 | 0.0 (0.0) | 0.00 | 1570 | -6.9 % (-6.1 a -11.0) |
| primero las muertas, reclaim según el código (50 %; 3.1.9: 70/80 %): PRUEBA 2 sin owner | 44 % | 76 % | 96 % | 39 / 98 | 35 / 98 | 88 | 189 | 8.6 (8.2) | 29.38 | 1941 | -3.0 % (-4.5 a -2.2) |
| primero las muertas, reclaim según el código (50 %; 3.1.9: 70/80 %): PRUEBA 2 | 51 % | 79 % | 97 % | 43 / 98 | 38 / 98 | 91 | 189 | 9.2 (8.5) | 25.97 | 1944 | -3.1 % (-4.5 a -2.4) |
| primero las muertas, reclaim 50 % también en 3.1.9: sin fork (3.1.6) | 69 % | 93 % | 100 % | 49 / 106 | 8 / 106 | 58 | 0 | 0.0 (0.0) | 37.48 | 6777 | +0.0 % (+0.0 a +0.0) |
| primero las muertas, reclaim 50 % también en 3.1.9: sin fork (3.1.8) | 42 % | 74 % | 94 % | 59 / 110 | 57 / 110 | 106 | 189 | 0.0 (0.0) | 48.89 | 7723 | -1.0 % (+0.5 a -3.5) |
| primero las muertas, reclaim 50 % también en 3.1.9: sin fork (3.1.9) | 58 % | 88 % | 99 % | 80 / 111 | 79 / 111 | 143 | 189 | 0.0 (0.0) | 45.28 | 3229 | -4.2 % (-4.1 a -6.1) |
| primero las muertas, reclaim 50 % también en 3.1.9: 3.1 | 51 % | 79 % | 94 % | 51 / 99 | 14 / 96 | 69 | 0 | 5.3 (3.9) | 5.18 | 3888 | -2.0 % (-3.5 a -0.8) |
| primero las muertas, reclaim 50 % también en 3.1.9: 3.2: PRUEBA 1 sobre 3.1.6 | 51 % | 79 % | 94 % | 46 / 98 | 6 / 93 | 52 | 0 | 0.0 (0.0) | 21.45 | 4261 | -1.4 % (-3.1 a +0.5) |
| primero las muertas, reclaim 50 % también en 3.1.9: 3.3: PRUEBA 1 sobre 3.1.8 | 32 % | 62 % | 86 % | 37 / 100 | 36 / 99 | 84 | 189 | 0.0 (0.0) | 34.42 | 4943 | -2.1 % (-2.9 a -1.9) |
| primero las muertas, reclaim 50 % también en 3.1.9: PRUEBA 1 (3.3 sobre 3.1.9, por defecto) | 55 % | 84 % | 98 % | 76 / 105 | 75 / 104 | 135 | 189 | 0.0 (0.0) | 37.35 | 1907 | -4.4 % (-5.0 a -5.6) |
| primero las muertas, reclaim 50 % también en 3.1.9: PRUEBA 1 sin que los rayos se queden (`CLANCY_RT_STAYS_MAPPED=0`) | 32 % | 62 % | 86 % | 37 / 100 | 36 / 99 | 84 | 189 | 0.0 (0.0) | 34.42 | 4943 | -2.1 % (-2.9 a -1.9) |
| primero las muertas, reclaim 50 % también en 3.1.9: PRUEBA 1 sin dormir (`CLANCY_NATIVE_PICTURES_SLEEP=0`) | 71 % | 95 % | 100 % | 59 / 102 | 16 / 100 | 71 | 0 | 0.0 (0.0) | 26.00 | 1628 | -2.6 % (-4.5 a -1.0) |
| primero las muertas, reclaim 50 % también en 3.1.9: PRUEBA 1 quieta (sin dormir ni reclaim; los rayos se quedan igual) | 73 % | 95 % | 100 % | 99 / 117 | 96 / 115 | 215 | 0 | 0.0 (0.0) | 0.00 | 1570 | -6.9 % (-6.1 a -11.0) |
| primero las muertas, reclaim 50 % también en 3.1.9: PRUEBA 2 sin owner | 49 % | 81 % | 97 % | 75 / 104 | 73 / 104 | 134 | 189 | 7.7 (7.0) | 44.17 | 1904 | -4.4 % (-5.0 a -5.5) |
| primero las muertas, reclaim 50 % también en 3.1.9: PRUEBA 2 | 55 % | 83 % | 98 % | 75 / 105 | 74 / 104 | 134 | 189 | 7.9 (7.1) | 40.27 | 1908 | -4.4 % (-5.0 a -5.5) |
| primero las muertas, reclaim 100 %: sin fork (3.1.6) | 61 % | 91 % | 99 % | 24 / 56 | 0 / 2 | 11 | 0 | 0.0 (0.0) | 20.41 | 6777 | +0.0 % (+0.0 a +0.0) |
| primero las muertas, reclaim 100 %: sin fork (3.1.8) | 14 % | 42 % | 70 % | 3 / 14 | 2 / 12 | 14 | 189 | 0.0 (0.0) | 6.46 | 7723 | +0.4 % (+1.0 a -0.2) |
| primero las muertas, reclaim 100 %: sin fork (3.1.9) | 38 % | 74 % | 96 % | 16 / 27 | 12 / 22 | 29 | 189 | 0.0 (0.0) | 10.21 | 3229 | -2.1 % (-3.4 a -1.3) |
| primero las muertas, reclaim 100 %: 3.1 | 48 % | 77 % | 93 % | 20 / 79 | 5 / 53 | 45 | 0 | 6.0 (4.5) | 4.49 | 4108 | -2.7 % (-3.6 a -2.5) |
| primero las muertas, reclaim 100 %: 3.2: PRUEBA 1 sobre 3.1.6 | 48 % | 77 % | 94 % | 20 / 58 | 1 / 6 | 14 | 0 | 0.0 (0.0) | 13.37 | 4344 | -1.6 % (-3.1 a -0.2) |
| primero las muertas, reclaim 100 %: 3.3: PRUEBA 1 sobre 3.1.8 | 23 % | 52 % | 77 % | 3 / 19 | 3 / 16 | 14 | 189 | 0.0 (0.0) | 4.08 | 5310 | -1.3 % (-2.4 a -0.2) |
| primero las muertas, reclaim 100 %: PRUEBA 1 (3.3 sobre 3.1.9, por defecto) | 48 % | 78 % | 97 % | 22 / 36 | 18 / 32 | 36 | 189 | 0.0 (0.0) | 8.42 | 1967 | -2.9 % (-4.4 a -1.8) |
| primero las muertas, reclaim 100 %: PRUEBA 1 sin que los rayos se queden (`CLANCY_RT_STAYS_MAPPED=0`) | 23 % | 52 % | 77 % | 3 / 19 | 3 / 16 | 14 | 189 | 0.0 (0.0) | 4.08 | 5310 | -1.3 % (-2.4 a -0.2) |
| primero las muertas, reclaim 100 %: PRUEBA 1 sin dormir (`CLANCY_NATIVE_PICTURES_SLEEP=0`) | 69 % | 95 % | 100 % | 49 / 65 | 3 / 12 | 24 | 0 | 0.0 (0.0) | 20.44 | 1644 | -2.6 % (-4.5 a -0.9) |
| primero las muertas, reclaim 100 %: PRUEBA 1 quieta (sin dormir ni reclaim; los rayos se quedan igual) | 73 % | 95 % | 100 % | 99 / 117 | 96 / 115 | 215 | 0 | 0.0 (0.0) | 0.00 | 1570 | -8.2 % (-6.6 a -14.0) |
| primero las muertas, reclaim 100 %: PRUEBA 2 sin owner | 34 % | 68 % | 91 % | 16 / 27 | 12 / 22 | 27 | 189 | 8.3 (8.1) | 10.05 | 1966 | -2.6 % (-4.3 a -1.1) |
| primero las muertas, reclaim 100 %: PRUEBA 2 | 46 % | 74 % | 95 % | 21 / 35 | 17 / 31 | 34 | 189 | 9.9 (9.4) | 8.78 | 1968 | -2.8 % (-4.4 a -1.7) |
| ninguna muerta entre lo que sale, reclaim según el código: sin fork (3.1.6) | 52 % | 81 % | 97 % | 91 / 114 | 91 / 114 | 202 | 0 | 0.0 (0.0) | 84.30 | 6777 | +0.0 % (+0.0 a +0.0) |
| ninguna muerta entre lo que sale, reclaim según el código: sin fork (3.1.8) | 39 % | 71 % | 93 % | 82 / 113 | 82 / 113 | 170 | 189 | 0.0 (0.0) | 78.34 | 7723 | +1.5 % (+1.4 a +2.4) |
| ninguna muerta entre lo que sale, reclaim según el código: sin fork (3.1.9) | 38 % | 72 % | 95 % | 79 / 104 | 79 / 104 | 165 | 189 | 0.0 (0.0) | 73.79 | 3229 | -0.5 % (-2.8 a +2.7) |
| ninguna muerta entre lo que sale, reclaim según el código: 3.1 | 47 % | 73 % | 92 % | 82 / 105 | 82 / 105 | 178 | 0 | 4.0 (2.8) | 5.41 | 3724 | -1.0 % (-3.1 a +1.8) |
| ninguna muerta entre lo que sale, reclaim según el código: 3.2: PRUEBA 1 sobre 3.1.6 | 41 % | 70 % | 90 % | 80 / 105 | 80 / 105 | 164 | 0 | 0.0 (0.0) | 47.12 | 4107 | -0.5 % (-2.8 a +2.8) |
| ninguna muerta entre lo que sale, reclaim según el código: 3.3: PRUEBA 1 sobre 3.1.8 | 33 % | 62 % | 86 % | 64 / 102 | 64 / 102 | 129 | 189 | 0.0 (0.0) | 44.01 | 4817 | +0.9 % (-1.9 a +5.6) |
| ninguna muerta entre lo que sale, reclaim según el código: PRUEBA 1 (3.3 sobre 3.1.9, por defecto) | 52 % | 80 % | 98 % | 73 / 102 | 73 / 102 | 155 | 189 | 0.0 (0.0) | 32.15 | 1925 | -0.7 % (-3.6 a +3.5) |
| ninguna muerta entre lo que sale, reclaim según el código: PRUEBA 1 sin que los rayos se queden (`CLANCY_RT_STAYS_MAPPED=0`) | 28 % | 57 % | 81 % | 17 / 93 | 17 / 93 | 80 | 189 | 0.0 (0.0) | 26.00 | 5063 | +2.6 % (-1.1 a +9.5) |
| ninguna muerta entre lo que sale, reclaim según el código: PRUEBA 1 sin dormir (`CLANCY_NATIVE_PICTURES_SLEEP=0`) | 50 % | 84 % | 99 % | 84 / 105 | 84 / 105 | 187 | 0 | 0.0 (0.0) | 37.70 | 1636 | -1.7 % (-4.1 a +1.1) |
| ninguna muerta entre lo que sale, reclaim según el código: PRUEBA 1 quieta (sin dormir ni reclaim; los rayos se quedan igual) | 73 % | 95 % | 100 % | 99 / 117 | 99 / 117 | 285 | 0 | 0.0 (0.0) | 0.00 | 1570 | -4.7 % (-5.3 a -6.0) |
| ninguna muerta entre lo que sale, reclaim según el código: PRUEBA 2 sin owner | 32 % | 66 % | 93 % | 74 / 102 | 74 / 102 | 155 | 189 | 5.9 (5.4) | 69.00 | 1926 | -0.7 % (-3.6 a +3.5) |
| ninguna muerta entre lo que sale, reclaim según el código: PRUEBA 2 | 51 % | 80 % | 97 % | 73 / 103 | 73 / 103 | 155 | 189 | 8.0 (7.3) | 35.25 | 1926 | -0.7 % (-3.6 a +3.5) |
| ninguna muerta entre lo que sale, reclaim 100 %: sin fork (3.1.6) | 0 % | 0 % | 0 % | 0 / 1 | 0 / 1 | 2 | 0 | 0.0 (0.0) | 10.17 | 6777 | +0.0 % (+0.0 a +0.0) |
| ninguna muerta entre lo que sale, reclaim 100 %: sin fork (3.1.8) | 0 % | 0 % | 0 % | 0 / 0 | 0 / 0 | 1 | 189 | 0.0 (0.0) | 6.65 | 7723 | +0.5 % (+1.0 a +0.0) |
| ninguna muerta entre lo que sale, reclaim 100 %: sin fork (3.1.9) | 0 % | 0 % | 0 % | 0 / 1 | 0 / 1 | 2 | 189 | 0.0 (0.0) | 13.91 | 3229 | -1.6 % (-3.2 a -0.0) |
| ninguna muerta entre lo que sale, reclaim 100 %: 3.1 | 37 % | 58 % | 83 % | 7 / 82 | 7 / 82 | 77 | 0 | 7.0 (5.2) | 3.91 | 4471 | -3.8 % (-3.8 a -5.4) |
| ninguna muerta entre lo que sale, reclaim 100 %: 3.2: PRUEBA 1 sobre 3.1.6 | 14 % | 37 % | 67 % | 4 / 13 | 4 / 13 | 13 | 0 | 0.0 (0.0) | 8.16 | 4514 | -1.8 % (-3.1 a -0.8) |
| ninguna muerta entre lo que sale, reclaim 100 %: 3.3: PRUEBA 1 sobre 3.1.8 | 23 % | 52 % | 77 % | 3 / 20 | 3 / 20 | 15 | 189 | 0.0 (0.0) | 4.39 | 5306 | -1.6 % (-2.5 a -1.0) |
| ninguna muerta entre lo que sale, reclaim 100 %: PRUEBA 1 (3.3 sobre 3.1.9, por defecto) | 48 % | 78 % | 97 % | 25 / 40 | 25 / 40 | 52 | 189 | 0.0 (0.0) | 9.53 | 1967 | -3.6 % (-4.7 a -3.6) |
| ninguna muerta entre lo que sale, reclaim 100 %: PRUEBA 1 sin que los rayos se queden (`CLANCY_RT_STAYS_MAPPED=0`) | 23 % | 52 % | 77 % | 3 / 20 | 3 / 20 | 15 | 189 | 0.0 (0.0) | 4.39 | 5306 | -1.6 % (-2.5 a -1.0) |
| ninguna muerta entre lo que sale, reclaim 100 %: PRUEBA 1 sin dormir (`CLANCY_NATIVE_PICTURES_SLEEP=0`) | 28 % | 53 % | 83 % | 10 / 21 | 10 / 21 | 27 | 0 | 0.0 (0.0) | 15.50 | 1690 | -3.0 % (-4.6 a -1.9) |
| ninguna muerta entre lo que sale, reclaim 100 %: PRUEBA 1 quieta (sin dormir ni reclaim; los rayos se quedan igual) | 73 % | 95 % | 100 % | 99 / 117 | 99 / 117 | 285 | 0 | 0.0 (0.0) | 0.00 | 1570 | -10.5 % (-7.4 a -19.0) |
| ninguna muerta entre lo que sale, reclaim 100 %: PRUEBA 2 sin owner | 0 % | 0 % | 0 % | 0 / 1 | 0 / 1 | 2 | 189 | 0.0 (0.0) | 13.51 | 1976 | -2.1 % (-4.2 a -0.0) |
| ninguna muerta entre lo que sale, reclaim 100 %: PRUEBA 2 | 46 % | 74 % | 95 % | 24 / 40 | 24 / 40 | 48 | 189 | 11.9 (11.3) | 9.68 | 1969 | -3.5 % (-4.7 a -3.4) |
| primero las muertas, reclaim según el código, duerme la mitad: sin fork (3.1.6) | 69 % | 93 % | 100 % | 49 / 106 | 8 / 106 | 58 | 0 | 0.0 (0.0) | 37.48 | 6777 | +0.0 % (+0.0 a +0.0) |
| primero las muertas, reclaim según el código, duerme la mitad: sin fork (3.1.8) | 52 % | 84 % | 98 % | 52 / 110 | 39 / 110 | 91 | 126 | 0.0 (0.0) | 44.66 | 7472 | -0.5 % (+0.6 a -2.4) |
| primero las muertas, reclaim según el código, duerme la mitad: sin fork (3.1.9) | 60 % | 91 % | 100 % | 42 / 99 | 21 / 99 | 77 | 126 | 0.0 (0.0) | 29.88 | 3094 | -2.2 % (-3.4 a -1.4) |
| primero las muertas, reclaim según el código, duerme la mitad: 3.1 | 51 % | 79 % | 94 % | 51 / 99 | 14 / 96 | 69 | 0 | 5.3 (3.9) | 5.18 | 3888 | -2.0 % (-3.5 a -0.8) |
| primero las muertas, reclaim según el código, duerme la mitad: 3.2: PRUEBA 1 sobre 3.1.6 | 51 % | 79 % | 94 % | 46 / 98 | 6 / 93 | 52 | 0 | 0.0 (0.0) | 21.45 | 4261 | -1.4 % (-3.1 a +0.5) |
| primero las muertas, reclaim según el código, duerme la mitad: 3.3: PRUEBA 1 sobre 3.1.8 | 39 % | 66 % | 88 % | 42 / 100 | 29 / 100 | 75 | 126 | 0.0 (0.0) | 30.62 | 4790 | -1.9 % (-2.8 a -1.2) |
| primero las muertas, reclaim según el código, duerme la mitad: PRUEBA 1 (3.3 sobre 3.1.9, por defecto) | 58 % | 87 % | 99 % | 46 / 96 | 26 / 95 | 77 | 126 | 0.0 (0.0) | 21.95 | 1875 | -2.7 % (-4.4 a -1.4) |
| primero las muertas, reclaim según el código, duerme la mitad: PRUEBA 1 sin que los rayos se queden (`CLANCY_RT_STAYS_MAPPED=0`) | 35 % | 61 % | 85 % | 9 / 81 | 6 / 78 | 44 | 126 | 0.0 (0.0) | 16.19 | 4951 | -0.8 % (-2.3 a +1.1) |
| primero las muertas, reclaim según el código, duerme la mitad: PRUEBA 1 sin dormir (`CLANCY_NATIVE_PICTURES_SLEEP=0`) | 70 % | 95 % | 100 % | 54 / 87 | 10 / 71 | 54 | 0 | 0.0 (0.0) | 24.19 | 1640 | -2.0 % (-4.3 a +0.3) |
| primero las muertas, reclaim según el código, duerme la mitad: PRUEBA 1 quieta (sin dormir ni reclaim; los rayos se quedan igual) | 73 % | 95 % | 100 % | 99 / 117 | 96 / 115 | 215 | 0 | 0.0 (0.0) | 0.00 | 1570 | -6.9 % (-6.1 a -11.0) |
| primero las muertas, reclaim según el código, duerme la mitad: PRUEBA 2 sin owner | 50 % | 84 % | 99 % | 42 / 96 | 22 / 95 | 74 | 126 | 9.9 (9.2) | 30.43 | 1854 | -2.6 % (-4.4 a -1.2) |
| primero las muertas, reclaim según el código, duerme la mitad: PRUEBA 2 | 57 % | 86 % | 99 % | 46 / 96 | 27 / 95 | 78 | 126 | 9.7 (8.9) | 24.18 | 1873 | -2.7 % (-4.4 a -1.4) |

### T12. La sesión medida con 3.2 sobre 3.1.4 (17 min, budget 6758; solo salen de la placa las 236 MiB de texturas de archivos que salieron): uso 5939 → 7526 MiB; rayos 160 → 986, triángulos 42 → 246, buffers 1584 → 2188, texturas de render 1685 → 1860 (muertas 70 → 254)

| | pico sobre el budget (MiB) | pasa el budget en el min | MiB dormidos al final | archivos en placa al final (MiB) | sobre el budget al final (MiB) |
|---|---|---|---|---|---|
| 3.1.6 sin fork | +754 | 6.8 | 0 | 460 | +754 |
| 3.2 (PRUEBA 1 sobre 3.1.6): lo medido | +754 | 8.8 | 0 | 460 | +754 |
| 3.3 sobre 3.1.8 (PRUEBA 1) | +564 | 10.0 | 190 | 460 | +564 |
| 3.1.9 sin fork | +564 | 7.8 | 190 | 460 | +564 |
| 3.3 sobre 3.1.9 (PRUEBA 1) | +564 | 10.0 | 190 | 460 | +564 |
| 3.3 sobre 3.1.9, si durmieran todas las muertas | +500 | 10.4 | 254 | 460 | +500 |
| 3.3 sobre 3.1.9 quieta (sin dormir ni reclaim) | +754 | 8.8 | 0 | 460 | +754 |
| RECOMENDADA RX 6600: 3.1.9 + `RT=min`, rayos como se midieron con `RT=min` (350 → 580 MiB) | +56 | 14.2 | 190 | 460 | +56 |
| 3.1.9 + `RT=min`, si los rayos bajaran a la mitad (SUPUESTO) | -52 | nunca | 190 | 460 | -52 |
| 3.1.9 + `RT=min` quieta | +247 | 11.8 | 0 | 460 | +247 |
| RT APAGADO: 3.1.9 + `RT=off` (sin rayos ni bench) | -688 | nunca | 190 | 696 | -688 |
<!-- fin de las tablas -->

## Lectura

«fork 3.0» es la lógica de 3.1 con la cuenta vieja y SQUEEZE 448, sobre el upstream de entonces; «PRUEBA 1» y «PRUEBA 2» son el código de hoy sobre 3.1.9.
**Las tablas cambiaron con 3.1.6** (el reclaim corre solo), **con 3.1.8** (las muertas duermen; reclaim a los 10 s tras un salto) **y con 3.1.9**
(reclaim completo; los rayos se quedan).

### Qué cambia 3.1.9 (T4, T7, T11 y T12)

Con el fork (PRUEBA 1), 1000 sesiones de 2 h, los tres budgets, **sin `RT=min`** (la traza es así: rayos entre 36 y 1212 MiB):

| | P30 | P60 | P120 | min con ≥ 128 MiB afuera (p50 / p90) | reclaims por sesión |
|---|---|---|---|---|---|
| 3.3 sobre 3.1.8 | 32 % | 62 % | 86 % | 37 / 100 | 34,4 |
| **3.3 sobre 3.1.9** | **51 %** | **80 %** | **98 %** | 43 / 97 | 24,0 |
| 3.1.9 si los rayos no se quedaran (`CLANCY_RT_STAYS_MAPPED=0`; **solo el reclaim completo**) | 27 % | 57 % | 81 % | **7** / 82 | 16,9 |
| 3.1.9 si el reclaim no alcanzara más que antes (50 %) | 55 % | 84 % | 98 % | 76 / 105 | 37,4 |
| 3.1.9 si alcanzara todo (100 %) | 48 % | 78 % | 97 % | 22 / 36 | 8,4 |
| 3.1.9 con el juego pidiendo 300 MiB menos (T8; del orden de `RT=min`) | 27 % | 61 % | 81 % | 27 / 86 | 18,9 |
| 3.1.9 con 450 MiB menos (T8) | 17 % | 49 % | 70 % | 12 / 81 | 15,8 |

- **El reclaim completo es la mejora**: por sí solo baja la mediana de minutos con memoria afuera de 37 a **7** y los reclaims a la mitad (lo que
  sale, vuelve al primer intento más seguido). Es lo que faltaba en las sesiones medidas (450–513 MiB afuera que no volvían).
- **Que los rayos se queden es el costo**, y en sesiones **sin `RT=min`** pesa más que la mejora: la placa lleva encima el pico de rayos (hasta
  ~700 MiB sobre la mediana) y se pasa del budget más seguido: P60 62 → 80 %. No es un error de upstream: es el precio de no perder la placa.
  **INFERIDO del modelo**, que supone que cualquier sesión toca el pico de rayos de la traza; en una sesión que no pase por una zona pesada no cuesta nada.
- **Por eso la receta recomendada es con `RT=min`**: con rayos entre 350 y 580 MiB (medido) lo retenido son ~230 MiB como mucho, no ~700. Las filas
  «−300» y «−450 MiB» de T8 son la aproximación que el modelo tiene de eso.
- Sensibilidad: si el reclaim de 3.1.9 no alcanzara más que el de 3.1.8, 3.1.9 sería peor en todo (76 minutos afuera de mediana). Lo decide el primer
  log: `out_mib` después de cada `asked back`.

**T12 con 3.1.9** (la sesión medida de la zona pesada, budget 6758): el reclaim no baja el uso (devuelve, no libera) y en 17 minutos de subida los
rayos nunca bajan, así que **3.1.9 da lo mismo que 3.1.8: +564 MiB** sobre el budget. Con la **RECOMENDADA** (`RT=min`, rayos como se midieron en la
otra sesión, 350 → 580 MiB; triángulos en la misma proporción, SUPUESTO): **+56 MiB** al final, y pasa el budget recién en el minuto 14,2 (coincide
con lo medido en esa otra sesión: «uso al borde del budget»). Con `RT=min` y la receta quieta: +247. Con **RT APAGADO**: **−688 MiB**, nunca lo pasa.

### Qué cambió 3.1.8 (T11: 1000 sesiones de 2 h, los tres budgets; filas «3.1.6» y «3.1.8»)

Probabilidad de una democión sostenida (≥ 128 MiB afuera por ≥ 60 s) antes del minuto 30, 60 y 120:

| | P30 | P60 | P120 | min con ≥ 128 MiB afuera (p50) | de eso, lo que hace falta (p50) | reclaims por sesión | MiB dormidos (media) |
|---|---|---|---|---|---|---|---|
| sin fork (3.1.6) | 69 % | 93 % | 100 % | 49 | 8 | 37,5 | 0 |
| sin fork (3.1.8) | 42 % | 74 % | 94 % | 59 | 57 | 48,9 | 189 |
| 3.2 (PRUEBA 1 sobre 3.1.6) | 51 % | 79 % | 94 % | 46 | 6 | 21,5 | 0 |
| **3.3: PRUEBA 1** (sobre 3.1.8) | **32 %** | **62 %** | **86 %** | 37 | 36 | 34,4 | 189 |
| 3.3 sin dormir (`CLANCY_NATIVE_PICTURES_SLEEP=0`) | 51 % | 79 % | 94 % | 46 | 6 | 21,8 | 0 |
| 3.3 quieta (sin dormir ni reclaim) | 55 % | 81 % | 95 % | 93 | 88 | 0 | 0 |
| PRUEBA 2 (+ RECLAIM + SQUEEZE) | 31 % | 60 % | 84 % | 38 | 36 | 37,3 | 189 |

(**Esta tabla y las viñetas de abajo son de la versión anterior del doc, sobre 3.1.8.** En las tablas de hoy quedan de eso las filas «sin fork
(3.1.6)», «sin fork (3.1.8)», «3.2» y «3.3: PRUEBA 1 sobre 3.1.8», con los mismos números; «sin dormir», «quieta» y «PRUEBA 2» ahora son sobre 3.1.9.)
(Eran las filas de T11, «primero las muertas, reclaim 50 %», con la misma suerte para todas. Las de 3.1.6 y 3.2 son **las mismas** que daba la versión
anterior de este doc: la probabilidad por momento se sigue contando con el uso del log, donde nada dormía.)

- **Dormir baja la presión**: ~190 MiB menos de uso de media, y la probabilidad de una democión antes de la hora baja de 79 a 62 % con el fork (de 93 a
  74 % sin él). Es el efecto más grande que trajo una versión de upstream desde el reclaim automático.
- **Pero cambia qué queda afuera.** Con 3.1.6, de los 46 minutos con ≥ 128 MiB afuera solo 6 eran de memoria que hacía falta: el resto eran
  muertas, que Windows saca primero (SUPUESTO) y no molestan. Con las muertas dormidas, lo que Windows saca es memoria viva: 36 de 37 minutos. O sea
  **menos demociones, pero las que hay duelen**; en fps promedio el modelo no ve ganancia (contra 3.1.6 sin fork: −1,0 % sin fork y −2,1 % con él; el
  fork sobre 3.1.6 daba −1,4 %). Si el reclaim alcanza todo lo que sale («reclaim 100 %»), la diferencia desaparece (1 → 3 minutos) y 3.1.8 gana en todo.
- **Más reclaims**: 34 contra 21 con el fork. Dos motivos: lo que queda afuera ya no son muertas (el `owner` no lo descuenta), y el descanso de 10 s.
- **La reserva de upstream sube** al dormir las muertas (`limit::left_for_files` reserva `max(256 − muertas, 64)`): salen más texturas de archivos
  de la placa («MiB a RAM» 6777 → 7723 sin fork, 4261 → 4943 con él).
- **«Sin dormir» = 3.2**: el fork sobre 3.1.8 con `CLANCY_NATIVE_PICTURES_SLEEP=0` da lo mismo que sobre 3.1.6. El descanso de 10 s solo casi no pesa.
- **La receta quieta es la peor**: 93 minutos de 120 con memoria afuera. Es para comparar, no para jugar.
- **`CLANCY_FORK_RECLAIM=1` y el squeeze siguen sin agregar nada medible** (PRUEBA 2 = PRUEBA 1).
- **Lo que agrega el fork sobre 3.1.8** sigue siendo la prevención (`track`): P30 42 → 32 %, P60 74 → 62 %, y menos reclaims (34 contra 49).
- T5a: en PRUEBA 1 el margen es la única perilla: 200 → 400 MiB baja P60 de 65 a 62 % y manda más texturas al lado.

### La sesión medida (T12): crecen rayos y geometría, no las muertas

MEDIDO en una sesión de 17 minutos con 3.2 sobre 3.1.4 (perfil `8gb`, reclaim y squeeze apagados), en una zona pesada: el uso pasó de 5939 a 7526 MiB
con budget ~6758; crecieron las estructuras de rayos (160 → 986 MiB, y 42 → 246 de triángulos) y los buffers de geometría (1584 → 2188); las
texturas de render, 1685 → 1860 con 70–254 MiB muertas; las de archivos en la placa bajaron de 696 a 460. Terminó con 692 MiB afuera y mínimos de 7 fps.

T12 juega esa sesión otra vez (crecimiento lineal en 15 minutos; **calibrado** para que sin dormir termine donde se midió: de las texturas de archivos
solo pueden salir las 236 MiB que salieron; el modelo da +754 MiB sobre el budget contra +768 medidos). No sortea a Windows: mira cuánto se pasa.

(Tabla de la versión anterior; las filas «a la mitad» y «a un cuarto» eran SUPUESTOS de antes de medir `RT=min`. La de hoy es T12, arriba.)

| | sobre el budget al final | cuándo lo pasa |
|---|---|---|
| lo medido (3.2) | +754 MiB | min 8,8 |
| **3.3 (3.1.8 duerme las muertas)** | **+564 MiB** | min 10,0 |
| 3.3 si durmieran *todas* las muertas | +500 MiB | min 10,4 |
| 3.3 quieta | +754 MiB | min 8,8 |
| 3.3 + rayos a la mitad | −52 MiB | nunca |
| 3.3 + rayos a un cuarto | −360 MiB | nunca |
| 3.3 + sin rayos (`RT=off`) | −688 MiB | nunca |

- **3.1.8 ayuda con un cuarto del problema**: saca 190 MiB (254 como mucho) de un exceso de 754, y lo demora un minuto. La placa termina igual
  ~560 MiB pasada: el colapso de fps de esa sesión **no lo evita** dormir las muertas. INFERIDO del modelo, que acá es pura aritmética.
- **Lo que rompe son los rayos**: 1030 de los ~1600 MiB que crecieron. Con la mitad de esa memoria la sesión no pasa el budget. **Cuánto baja
  `rays_mib` con `CLANCY_FORK_RT=min` no estaba medido** cuando se escribió esto (después se midió: 350–580 MiB, o sea ~0,6 del pico; fila
  «RECOMENDADA» de T12): las filas «a la mitad» y «a un cuarto» eran SUPUESTOS para ubicar el umbral, que está cerca de la mitad. `RT=off` los saca todos (y los 256 del bench): sobran ~690 MiB.
- Los buffers de geometría (+604) no los toca ninguna de las dos. SUPUESTO: no bajan con `RT=off`; si parte de ellos son geometría para rayos, mejor.
- Lo que hay que medir en la próxima sesión, en el mismo lugar: `rays_mib`, `rays_tri_mib`, `buf_mib` y `asleep_mib` minuto a minuto, primero con
  PRUEBA 1 y después con `;CLANCY_FORK_RT=min`.

### Lo demás

(Los números de estas viñetas son de las tablas sobre 3.1.8; las conclusiones no cambian con 3.1.9 salvo lo dicho en «Qué cambia 3.1.9». Con 3.1.9 y
budget 6646: P30/P60/P120 = 43/91/100 % sin fork y 47/92/100 % con PRUEBA 1; el *track* ya no alcanza a compensar los rayos retenidos, y PRUEBA 2
hace ~10 squeezes por sesión casi todos en vano: otra razón para dejarlo apagado.)

- **El fork demora la degradación; no la elimina.** Con budget 6646 la probabilidad de una democión sostenida a los 30 min es 38 % sin fork y 25 %
  con PRUEBA 1 o 2; a los 60: 68 y 55 %; a los 120: 93 y 86 %. El tiempo afuera mediano: 45 y 11 min.
- **Lo que más se sabe que no se sabe es qué saca Windows** y qué alcanza el reclaim (T7, T11): con «recupera 100 %» sin fork quedan 3 min de mediana y
  6 reclaims; con «recupera 0 %», 95 min y 79 reclaims que no sirven para nada.
- **`owner` pesa menos con 3.1.8**: con las muertas dormidas casi no queda qué descontar. PRUEBA 2 sin owner hace 39 reclaims por sesión y con owner
  37 (T11, «primero las muertas, 50 %»). Si Windows no saca muertas y el reclaim alcanza todo, el owner sigue demorando la vuelta (12 MiB de media
  afuera contra 1).
- **Casi todo lo hace el *track* (margen); el *squeeze*, nada medible**: SQUEEZE_MB, umbral y espera dan lo mismo en todo el rango (T5).
- El umbral 128–256 no se distingue por construcción: las demociones sostenidas del modelo son de 175 o 256 MiB. No es prueba de que dé igual.
- **T2 es el caso con suerte**: repite solo las demociones del log. Evitada la de 256 MiB, la escena de rayos pesada podría haber provocado otra;
  eso lo cuenta T3.
- **Lo que más pesa es cuánto pide el juego** (T8): cada 150 MiB menos (rayos, streaming, reserva) bajan P60 con fork unos 4–13 puntos (62 → 49 → 40 → 30 → 26 %).
- Las probabilidades absolutas son más débiles que las comparaciones: la misma traza da 46 % de democión en 30 min, y la partida real aguantó 48.
  Con 7 % por momento en vez de 18 %, P30 sin fork baja a 41 %.
- La traza es de 3.1.1: no tiene el alivio de texturas de 3.1.4 ni los snapshots de 4 MiB de 3.1.6, que bajan lo que el juego pide. El modelo es
  **pesimista** en la demanda (ver `LEAPFROG3-UPSTREAM.md`). Tampoco hay ninguna sesión medida con las muertas durmiendo: cuánto duerme y cuántas
  despiertan sale del primer log con `asleep_mib`/`woke`.

## Qué se aplicó de la recomendación (3.1)

| Parámetro | 3.0 | 3.1 | Por qué |
|---|---|---|---|
| MARGIN_MB | 300 | 300 (400 si se acepta más bus) | 200 → 400 baja P60 de 84 a 76 %; más de 400 no agrega nada |
| SQUEEZE_MB | 448 | **256** | mismo resultado, ciclo más corto |
| umbral, espera | 128, 15 s | igual | sin diferencia medible |
| cuenta del lugar | `uso + need` | **`uso − afuera + need`** | punto 3 de arriba |

La cuenta está en un solo lugar, `fork_room::on_card`, y la usan `Room::step`, el reclaim (`hooks.rs`) y `fetch_back` (`files_card.rs`) por
`fork_room::fits`. `fetch_back` sigue comparando con el room con margen (`budget − 300 − afuera`), no con el budget entero: por su cuenta es más prudente
que el squeeze, que es el que lo adelanta (`fetch_now`).

Hasta 3.1.5 `strayed::take_reclaim` gastaba su minuto de descanso aunque después no hubiera lugar; 3.1.6 (`take_reclaim_if_needed`) mira primero si
corresponde y recién entonces cuenta el minuto (MEDIDO en el código; el modelo imita cada una en su regla).

## Prueba de presión de 5 minutos (en la placa)

`render/fork_pressure.rs`, apagada por defecto. Toma memoria de la placa que nadie usa, con prioridad máxima, la mantiene y la suelta.

| Variable | Por defecto | |
|---|---|---|
| `CLANCY_FORK_TEST_PRESSURE_MB` | sin poner = apagada | MiB a tomar, de a 64 por segundo. **La primera vez: 384.** La prueba completa: 768. Tope duro: 2048 |
| `CLANCY_FORK_TEST_PRESSURE_AFTER_S` | 60 | segundos desde que se dibuja el mundo |
| `CLANCY_FORK_TEST_PRESSURE_HOLD_S` | 90 | cuánto se mantiene; máximo 600 |

**No es para la primera sesión.** Llena la placa a propósito para provocar lo que el resto del fork trata de evitar; primero van PRUEBA 1 y PRUEBA 2 de
`LEAPFROG3-INSTALAR.md`, jugando normal, y recién con las dos sin problemas, esto. La primera vez con **384** MiB: si Windows no saca nada
(`NO CONCLUYENTE`), el escalón siguiente es 768, y después 1024.

1. En el launcher, *Soporte* > *Más variables* > «Variables de entorno»: `CLANCY_FORK_TEST_PRESSURE_MB=384` (con `;` delante si ya hay otra). Con `set`,
   `setx` o un .bat no llega al juego. Los 60 s cuentan desde que se dibuja el mundo; `;CLANCY_FORK_TEST_PRESSURE_AFTER_S=120` da más tiempo.
2. Entrá al mundo y quedate **quieto en el mismo lugar**, sin menús, unos 7 minutos (60 + 6 o 12 de llenado + 90 + 180 de límite + 60 de fps).
3. `python tools/leapfrog3/pressure_report.py ruta\native.log`

**PASA** si: Windows llegó a sacar ≥ 128 MiB, afuera volvió a < 64 MiB y se quedó ahí en ≤ 180 s desde que se soltó, la mediana de fps del minuto
siguiente es ≥ 95 % de la de los 45 s anteriores a la prueba, y no se perdió la placa. Si Windows no sacó nada, si ya había memoria afuera o si se
cerró antes, dice **NO CONCLUYENTE** (probar con el escalón siguiente). Para comparar: una corrida igual con `CLANCY_FORK=0`.

Qué esperar (T10a con 384, T10b con 768), **sobre 3.1.9** (las dos tablas no cambiaron respecto de 3.1.8): si el reclaim alcanza lo que salió, vuelve enseguida («0 s») con PRUEBA 1, con PRUEBA 2 y
también con `CLANCY_FORK=0`, porque el reclaim de upstream ya corre solo. Con 768 (256 MiB sacados) corre incluso con el relleno todavía puesto, sin
lugar: el modelo lo da por vuelto ahí mismo, pero en la placa Windows puede sacarlo de nuevo mientras dure el relleno (SUPUESTO; es justo lo que hay
que mirar en el log: `reclaimed residency … in N ms` una vez por minuto). Con 384 (128 MiB sacados) y la placa casi llena (6550) solo vuelve con
PRUEBA 2, que cuenta el lugar neto. Si el reclaim no lo alcanza, o si lo que salió son texturas muertas, no vuelve con ninguna. Con 384 y la placa
holgada (≤ 6250 MiB) el modelo dice que con el fork Windows no saca nada: `NO CONCLUYENTE`, y ahí corresponde 768. Cuánto saca Windows con cada escalón
(128 y 256 MiB en las tablas) es SUPUESTO.

Seguridad: heaps propios sin ningún recurso del juego; se sueltan al terminar, si no se puede crear uno, si la PC se queda sin RAM o si se pierde la
placa; al cerrar el juego los libera Windows. No se probó todavía en una placa: que el relleno sin usar desaloje lo nuestro es SUPUESTO (lo dice el log).

## Lo que esto no puede predecir

- Qué saca Windows (no se sabe qué son los 256 MiB) ni si el reclaim lo trae de vuelta.
- Otras partidas: todo sale de **una** sesión de 75 min de un jugador, con 6 demociones. Otras misiones, otra configuración u otro driver pueden diferir.
- Tirones, cuelgues, page faults, ni el costo de cada reclaim (frena las colas hasta 2 s; el modelo lo cuenta, pero no lo resta de los fps).
- Picos de menos de 5 s: el log solo los muestra si hubo un cuadro largo.
- Lo demás del fork (rayos, reserva, streaming): T8 solo dice cuánto valdría cada MiB que ahorren, y T12 cuánto haría falta en la sesión medida.
- Cuántas dormidas despiertan, ni qué cuesta leer de RAM lo que duerme.
