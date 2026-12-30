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
- **Upstream es 3.1.8** (`Upstream::V318` en `model.rs`), con sus dos mecanismos:
  - *El reclaim* (`strayed::take_reclaim_if_needed`): corre solo con ≥ 128 MiB afuera y `uso + 128 ≤ budget`, o con ≥ 256 MiB afuera **sin pedir
    lugar**; a lo sumo uno por minuto, o **a los 10 s** si afuera hay 32 MiB más que en el anterior (3.1.8). Con el fork se le pasa lo que el fork cree
    que hace falta (`fork_room::believes` y `fork_owner`, como en `hooks.rs`); con `RECLAIM=1` el lugar es el del fork (`fork_room::fits`).
  - *Las muertas duermen* (`asleep.rs`): mientras `uso + 768 > budget` (y hasta que `uso + 1024 ≤ budget`), las texturas de render de prioridad
    mínima dejan de contar en el uso, hasta 3/4 de ellas, a 32 MiB/s. Lo dormido no está para que Windows lo saque. Si las muertas bajan (alguien las
    volvió a escribir), lo dormido baja con ellas.
  - Sus interruptores son `Physics.card_reclaim` (`CLANCY_CARD_RECLAIM`) y `Physics.pictures_sleep` (`CLANCY_NATIVE_PICTURES_SLEEP`): «quieta» = los
    dos apagados. `Upstream::V316` (sin dormir, siempre 60 s) queda para las filas «3.1.6» y «3.2» de T11 y T12.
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
| El reclaim alcanza lo que salió con probabilidad 50 % | cubre texturas activas y heaps de rayos, ~1/3 de lo que hay en la placa; **no** `space`, benches ni datos de cuadros | **SUPUESTO**; barrido 0–100 % |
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
| sin fork (3.1.8) | nunca | 761 | 0.2 | 0 (0) | 1 | 4387 | 839 |
| fork 3.0 (cuenta vieja) | nunca | 474 | 0.1 | 0 (0) | 0 | 2046 | 1042 |
| PRUEBA 1: 3.3 por defecto | nunca | 433 | 0.0 | 0 (0) | 0 | 2636 | 1028 |
| PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | nunca | 433 | 0.0 | 0 (0) | 0 | 2636 | 1028 |

### T3. La misma traza (71 min), 1000 veces con la suerte de Windows al azar

|  | P30 | P60 | P120 | min ≥128 afuera p50/p90/p95 | MiB·min | squeezes (en vano) | s c/u | reclaims | MiB a RAM | al lado (media) | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| sin fork (3.1.8) | 29 % | 71 % | 74 % | 5 / 54 / 55 | 4961 | 0.0 (0.0) | 0 | 17.55 | 4387 | 839 | +0.0 % (+0.0 a +0.0) |
| fork 3.0 (cuenta vieja) | 36 % | 89 % | 91 % | 16 / 46 / 55 | 6416 | 3.5 (3.0) | 110 | 1.09 | 1773 | 1043 | -1.9 % (-4.5 a +1.0) |
| PRUEBA 1: 3.3 por defecto | 8 % | 71 % | 71 % | 4 / 37 / 55 | 3497 | 0.0 (0.0) | 0 | 11.39 | 2502 | 1029 | -1.7 % (-4.1 a +1.3) |
| PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 8 % | 71 % | 71 % | 4 / 37 / 55 | 3493 | 0.9 (0.8) | 85 | 11.40 | 2502 | 1029 | -1.7 % (-4.1 a +1.3) |

### T4. Monte Carlo: 1000 sesiones de 120 min, budget 6278/6646/7071 por tercios, semilla 3130047

|  | P30 | P60 | P120 | min ≥128 afuera p50/p90/p95 | MiB·min | squeezes (en vano) | s c/u | reclaims | MiB a RAM | al lado (media) | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| sin fork (3.1.8) | 42 % | 74 % | 94 % | 59 / 110 / 117 | 14449 | 0.0 (0.0) | 0 | 48.89 | 7723 | 844 | +0.0 % (+0.0 a +0.0) |
| fork 3.0 (cuenta vieja) | 52 % | 79 % | 94 % | 64 / 106 / 114 | 19580 | 6.0 (5.1) | 111 | 2.50 | 3839 | 1033 | -2.1 % (-4.3 a +0.1) |
| PRUEBA 1: 3.3 por defecto | 32 % | 62 % | 86 % | 37 / 100 / 107 | 11676 | 0.0 (0.0) | 0 | 34.42 | 4943 | 1001 | -1.2 % (-3.4 a +1.6) |
| PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 31 % | 60 % | 84 % | 38 / 100 / 107 | 11620 | 2.9 (1.8) | 80 | 37.26 | 4940 | 1001 | -1.2 % (-3.4 a +1.7) |
| budget 6278, sin fork (3.1.8) | 59 % | 94 % | 100 % | 76 / 110 / 118 | 18201 | 0.0 (0.0) | 0 | 47.45 | 3500 | 1077 | +0.0 % (+0.0 a +0.0) |
| budget 6278, fork 3.0 (cuenta vieja) | 95 % | 100 % | 100 % | 100 / 116 / 120 | 32972 | 10.1 (9.4) | 113 | 0.88 | 840 | 1098 | -2.2 % (-1.2 a -4.6) |
| budget 6278, PRUEBA 1: 3.3 por defecto | 64 % | 97 % | 100 % | 75 / 109 / 118 | 17927 | 0.0 (0.0) | 0 | 42.45 | 1111 | 1095 | -0.1 % (-0.4 a +0.2) |
| budget 6278, PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 61 % | 96 % | 100 % | 74 / 109 / 118 | 17911 | 6.2 (3.8) | 80 | 50.62 | 1110 | 1095 | -0.1 % (-0.4 a +0.2) |
| budget 6646, sin fork (3.1.8) | 38 % | 68 % | 93 % | 45 / 109 / 117 | 12724 | 0.0 (0.0) | 0 | 49.80 | 10028 | 909 | +0.0 % (+0.0 a +0.0) |
| budget 6646, fork 3.0 (cuenta vieja) | 43 % | 82 % | 99 % | 49 / 99 / 105 | 15775 | 6.5 (5.1) | 109 | 2.45 | 2489 | 1079 | -1.5 % (-3.7 a +1.2) |
| budget 6646, PRUEBA 1: 3.3 por defecto | 25 % | 55 % | 86 % | 11 / 98 / 103 | 9908 | 0.0 (0.0) | 0 | 34.88 | 3923 | 1068 | -1.2 % (-3.4 a +1.7) |
| budget 6646, PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 25 % | 55 % | 85 % | 11 / 98 / 103 | 9914 | 1.5 (1.0) | 82 | 35.09 | 3920 | 1068 | -1.2 % (-3.4 a +1.7) |
| budget 7071, sin fork (3.1.8) | 29 % | 58 % | 88 % | 36 / 107 / 114 | 11950 | 0.0 (0.0) | 0 | 46.83 | 9641 | 545 | +0.0 % (+0.0 a +0.0) |
| budget 7071, fork 3.0 (cuenta vieja) | 22 % | 54 % | 86 % | 18 / 88 / 98 | 9880 | 1.5 (1.0) | 109 | 4.18 | 8206 | 924 | -2.8 % (-7.9 a +3.9) |
| budget 7071, PRUEBA 1: 3.3 por defecto | 10 % | 34 % | 70 % | 5 / 85 / 94 | 6997 | 0.0 (0.0) | 0 | 24.40 | 9825 | 840 | -2.2 % (-6.3 a +2.9) |
| budget 7071, PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 9 % | 29 % | 64 % | 4 / 85 / 94 | 6981 | 1.0 (0.5) | 78 | 25.01 | 9821 | 840 | -2.2 % (-6.3 a +2.9) |

### T5a. PRUEBA 1 (por defecto: sin squeeze ni reclaim del fork): solo el margen

|  | P30 | P60 | P120 | min ≥128 afuera p50/p90/p95 | MiB·min | squeezes (en vano) | s c/u | reclaims | MiB a RAM | al lado (media) | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| MARGIN 0 | 45 % | 77 % | 95 % | 61 / 109 / 117 | 14494 | 0.0 (0.0) | 0 | 46.15 | 6921 | 887 | -0.5 % (-1.0 a +0.0) |
| MARGIN 200 | 35 % | 65 % | 88 % | 43 / 101 / 110 | 12240 | 0.0 (0.0) | 0 | 36.67 | 5639 | 968 | -0.9 % (-2.7 a +1.3) |
| MARGIN 250 | 33 % | 62 % | 86 % | 38 / 100 / 107 | 11751 | 0.0 (0.0) | 0 | 34.70 | 5285 | 984 | -1.0 % (-3.0 a +1.6) |
| MARGIN 300 | 32 % | 62 % | 86 % | 37 / 100 / 107 | 11676 | 0.0 (0.0) | 0 | 34.42 | 4943 | 1001 | -1.2 % (-3.4 a +1.6) |
| MARGIN 350 | 32 % | 62 % | 85 % | 37 / 100 / 107 | 11544 | 0.0 (0.0) | 0 | 34.01 | 4613 | 1017 | -1.3 % (-3.7 a +1.7) |
| MARGIN 400 | 32 % | 62 % | 85 % | 36 / 100 / 107 | 11540 | 0.0 (0.0) | 0 | 34.00 | 4295 | 1031 | -1.5 % (-4.0 a +1.7) |
| MARGIN 500 | 32 % | 62 % | 85 % | 35 / 99 / 107 | 11482 | 0.0 (0.0) | 0 | 33.80 | 3647 | 1056 | -1.8 % (-4.6 a +1.7) |

### T5. Barrido con PRUEBA 2 (`CLANCY_FORK_SQUEEZE=1`, `CLANCY_FORK_RECLAIM=1`; un parámetro por vez; el resto: 300 / 256 / 128 / 15)

|  | P30 | P60 | P120 | min ≥128 afuera p50/p90/p95 | MiB·min | squeezes (en vano) | s c/u | reclaims | MiB a RAM | al lado (media) | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| MARGIN 200 | 33 % | 64 % | 87 % | 44 / 101 / 110 | 12191 | 2.9 (1.8) | 80 | 39.63 | 5636 | 968 | -0.9 % (-2.7 a +1.3) |
| MARGIN 250 | 31 % | 61 % | 84 % | 38 / 100 / 107 | 11690 | 2.9 (1.8) | 79 | 37.56 | 5282 | 984 | -1.0 % (-3.0 a +1.6) |
| MARGIN 300 | 31 % | 60 % | 84 % | 38 / 100 / 107 | 11620 | 2.9 (1.8) | 80 | 37.26 | 4940 | 1001 | -1.2 % (-3.4 a +1.7) |
| MARGIN 350 | 30 % | 60 % | 84 % | 37 / 100 / 107 | 11487 | 2.9 (1.8) | 80 | 36.84 | 4610 | 1017 | -1.3 % (-3.7 a +1.7) |
| MARGIN 400 | 30 % | 60 % | 83 % | 37 / 100 / 107 | 11482 | 2.9 (1.8) | 79 | 36.83 | 4293 | 1031 | -1.5 % (-4.0 a +1.7) |
| MARGIN 500 | 30 % | 60 % | 83 % | 36 / 99 / 107 | 11435 | 2.9 (1.8) | 79 | 36.64 | 3646 | 1056 | -1.7 % (-4.6 a +1.8) |
| SQUEEZE 256 | 31 % | 60 % | 84 % | 38 / 100 / 107 | 11620 | 2.9 (1.8) | 80 | 37.26 | 4940 | 1001 | -1.2 % (-3.4 a +1.7) |
| SQUEEZE 384 | 31 % | 60 % | 84 % | 38 / 100 / 107 | 11620 | 2.9 (1.8) | 99 | 37.26 | 4937 | 1001 | -1.2 % (-3.4 a +1.7) |
| SQUEEZE 448 | 31 % | 60 % | 84 % | 38 / 100 / 107 | 11620 | 2.8 (1.8) | 109 | 37.26 | 4934 | 1001 | -1.2 % (-3.4 a +1.7) |
| SQUEEZE 640 | 31 % | 60 % | 84 % | 38 / 100 / 107 | 11620 | 2.7 (1.7) | 138 | 37.26 | 4927 | 1002 | -1.2 % (-3.4 a +1.7) |
| umbral 128 | 31 % | 60 % | 84 % | 38 / 100 / 107 | 11620 | 2.9 (1.8) | 80 | 37.26 | 4940 | 1001 | -1.2 % (-3.4 a +1.7) |
| umbral 192 | 31 % | 60 % | 84 % | 38 / 100 / 107 | 11620 | 2.1 (1.2) | 80 | 37.26 | 4941 | 1001 | -1.2 % (-3.4 a +1.7) |
| umbral 256 | 31 % | 60 % | 84 % | 38 / 100 / 107 | 11620 | 0.9 (0.5) | 77 | 37.26 | 4943 | 1001 | -1.2 % (-3.4 a +1.7) |
| espera 10 s | 31 % | 60 % | 84 % | 38 / 100 / 107 | 11620 | 3.0 (1.9) | 80 | 37.26 | 4940 | 1001 | -1.2 % (-3.4 a +1.7) |
| espera 15 s | 31 % | 60 % | 84 % | 38 / 100 / 107 | 11620 | 2.9 (1.8) | 80 | 37.26 | 4940 | 1001 | -1.2 % (-3.4 a +1.7) |
| espera 20 s | 31 % | 60 % | 84 % | 38 / 100 / 107 | 11620 | 2.8 (1.7) | 79 | 37.26 | 4940 | 1001 | -1.2 % (-3.4 a +1.7) |
| espera 30 s | 31 % | 60 % | 84 % | 38 / 100 / 107 | 11620 | 2.6 (1.7) | 80 | 37.26 | 4941 | 1001 | -1.2 % (-3.4 a +1.7) |
| MARGIN 0 | 44 % | 76 % | 94 % | 60 / 109 / 117 | 14475 | 2.9 (1.8) | 79 | 49.34 | 6906 | 887 | -0.5 % (-1.0 a +0.0) |

### T6. El mismo barrido con la cuenta vieja (`CLANCY_FORK_ROOM_NET=0`)

|  | P30 | P60 | P120 | min ≥128 afuera p50/p90/p95 | MiB·min | squeezes (en vano) | s c/u | reclaims | MiB a RAM | al lado (media) | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| MARGIN 200 | 38 % | 67 % | 89 % | 42 / 101 / 110 | 12242 | 4.4 (3.6) | 81 | 30.63 | 5632 | 968 | -0.9 % (-2.7 a +1.3) |
| MARGIN 250 | 36 % | 64 % | 87 % | 38 / 100 / 107 | 11747 | 4.5 (3.6) | 81 | 28.68 | 5281 | 984 | -1.0 % (-3.0 a +1.6) |
| MARGIN 300 | 35 % | 64 % | 87 % | 38 / 100 / 107 | 11672 | 4.5 (3.6) | 81 | 28.37 | 4938 | 1001 | -1.2 % (-3.4 a +1.6) |
| MARGIN 350 | 35 % | 64 % | 86 % | 37 / 100 / 107 | 11543 | 4.5 (3.6) | 81 | 28.01 | 4609 | 1017 | -1.3 % (-3.7 a +1.7) |
| MARGIN 400 | 35 % | 64 % | 86 % | 37 / 100 / 107 | 11540 | 4.5 (3.6) | 81 | 28.00 | 4291 | 1031 | -1.5 % (-4.0 a +1.7) |
| MARGIN 500 | 35 % | 64 % | 86 % | 36 / 100 / 107 | 11491 | 4.5 (3.6) | 81 | 27.83 | 3645 | 1056 | -1.8 % (-4.6 a +1.7) |
| SQUEEZE 256 | 35 % | 64 % | 87 % | 38 / 100 / 107 | 11672 | 4.5 (3.6) | 81 | 28.37 | 4938 | 1001 | -1.2 % (-3.4 a +1.6) |
| SQUEEZE 384 | 35 % | 64 % | 87 % | 38 / 100 / 107 | 11672 | 4.3 (3.5) | 100 | 28.37 | 4935 | 1002 | -1.2 % (-3.4 a +1.6) |
| SQUEEZE 448 | 35 % | 64 % | 87 % | 38 / 100 / 107 | 11672 | 4.2 (3.5) | 110 | 28.37 | 4931 | 1002 | -1.2 % (-3.4 a +1.6) |
| SQUEEZE 640 | 35 % | 64 % | 87 % | 38 / 100 / 107 | 11672 | 4.1 (3.3) | 139 | 28.37 | 4919 | 1002 | -1.2 % (-3.4 a +1.6) |
| umbral 128 | 35 % | 64 % | 87 % | 38 / 100 / 107 | 11672 | 4.5 (3.6) | 81 | 28.37 | 4938 | 1001 | -1.2 % (-3.4 a +1.6) |
| umbral 192 | 35 % | 64 % | 87 % | 38 / 100 / 107 | 11672 | 3.3 (2.7) | 81 | 28.37 | 4940 | 1001 | -1.2 % (-3.4 a +1.6) |
| umbral 256 | 35 % | 64 % | 87 % | 38 / 100 / 107 | 11672 | 1.7 (1.5) | 81 | 28.37 | 4942 | 1001 | -1.2 % (-3.4 a +1.6) |
| espera 10 s | 35 % | 64 % | 87 % | 38 / 100 / 107 | 11672 | 4.6 (3.7) | 81 | 28.37 | 4938 | 1001 | -1.2 % (-3.4 a +1.6) |
| espera 15 s | 35 % | 64 % | 87 % | 38 / 100 / 107 | 11672 | 4.5 (3.6) | 81 | 28.37 | 4938 | 1001 | -1.2 % (-3.4 a +1.6) |
| espera 20 s | 35 % | 64 % | 87 % | 38 / 100 / 107 | 11672 | 4.4 (3.6) | 82 | 28.37 | 4938 | 1001 | -1.2 % (-3.4 a +1.6) |
| espera 30 s | 35 % | 64 % | 87 % | 38 / 100 / 107 | 11672 | 4.2 (3.4) | 81 | 28.37 | 4938 | 1001 | -1.2 % (-3.4 a +1.6) |
| MARGIN 0 | 49 % | 79 % | 95 % | 60 / 109 / 117 | 14472 | 4.6 (3.6) | 81 | 39.47 | 6921 | 888 | -0.5 % (-1.0 a +0.0) |

### T7. Sensibilidad a lo que se supone

|  | P30 | P60 | P120 | min ≥128 afuera p50/p90/p95 | MiB·min | squeezes (en vano) | s c/u | reclaims | MiB a RAM | al lado (media) | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| reclaim recupera 0 %: sin fork (3.1.8) | 64 % | 90 % | 99 % | 95 / 116 / 119 | 22809 | 0.0 (0.0) | 0 | 79.07 | 7723 | 844 | +0.0 % (+0.0 a +0.0) |
| reclaim recupera 0 %: fork 3.0 (cuenta vieja) | 55 % | 80 % | 95 % | 79 / 109 / 120 | 21233 | 5.8 (4.9) | 111 | 3.04 | 3689 | 1036 | -0.4 % (-3.8 a +4.4) |
| reclaim recupera 0 %: PRUEBA 1: 3.3 por defecto | 40 % | 68 % | 90 % | 79 / 106 / 115 | 18201 | 0.0 (0.0) | 0 | 57.21 | 4654 | 1011 | -0.8 % (-3.4 a +2.8) |
| reclaim recupera 0 %: PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 40 % | 68 % | 90 % | 78 / 106 / 115 | 18199 | 2.2 (1.2) | 80 | 60.66 | 4653 | 1011 | -0.8 % (-3.4 a +2.8) |
| reclaim recupera 100 %: sin fork (3.1.8) | 14 % | 42 % | 70 % | 3 / 14 / 16 | 3572 | 0.0 (0.0) | 0 | 6.46 | 7723 | 844 | +0.0 % (+0.0 a +0.0) |
| reclaim recupera 100 %: fork 3.0 (cuenta vieja) | 50 % | 78 % | 94 % | 29 / 102 / 105 | 17291 | 6.3 (5.4) | 110 | 1.87 | 4045 | 1029 | -4.3 % (-5.0 a -5.1) |
| reclaim recupera 100 %: PRUEBA 1: 3.3 por defecto | 23 % | 52 % | 77 % | 3 / 19 / 22 | 3338 | 0.0 (0.0) | 0 | 4.08 | 5310 | 989 | -1.7 % (-3.4 a -0.0) |
| reclaim recupera 100 %: PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 19 % | 45 % | 69 % | 3 / 14 / 17 | 3102 | 3.3 (2.4) | 81 | 4.43 | 5308 | 989 | -1.6 % (-3.3 a +0.1) |
| prob. sostenida 7 % (extremo 5 %): sin fork (3.1.8) | 18 % | 44 % | 72 % | 11 / 97 / 105 | 9251 | 0.0 (0.0) | 0 | 28.82 | 7723 | 844 | +0.0 % (+0.0 a +0.0) |
| prob. sostenida 7 % (extremo 5 %): fork 3.0 (cuenta vieja) | 32 % | 57 % | 81 % | 38 / 100 / 104 | 13683 | 4.5 (4.0) | 110 | 1.56 | 4097 | 1026 | -2.3 % (-4.3 a -0.4) |
| prob. sostenida 7 % (extremo 5 %): PRUEBA 1: 3.3 por defecto | 16 % | 40 % | 64 % | 7 / 89 / 98 | 7375 | 0.0 (0.0) | 0 | 19.92 | 5102 | 995 | -1.3 % (-3.3 a +1.0) |
| prob. sostenida 7 % (extremo 5 %): PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 15 % | 39 % | 62 % | 6 / 89 / 98 | 7318 | 1.9 (1.2) | 80 | 22.05 | 5100 | 995 | -1.3 % (-3.3 a +1.0) |
| prob. sostenida 36 % (extremo 95 %): sin fork (3.1.8) | 69 % | 93 % | 100 % | 83 / 117 / 120 | 19699 | 0.0 (0.0) | 0 | 70.21 | 7723 | 844 | +0.0 % (+0.0 a +0.0) |
| prob. sostenida 36 % (extremo 95 %): fork 3.0 (cuenta vieja) | 69 % | 93 % | 99 % | 78 / 111 / 120 | 25902 | 7.2 (6.0) | 111 | 3.51 | 3669 | 1039 | -2.0 % (-4.4 a +0.6) |
| prob. sostenida 36 % (extremo 95 %): PRUEBA 1: 3.3 por defecto | 50 % | 79 % | 96 % | 68 / 105 / 120 | 16175 | 0.0 (0.0) | 0 | 51.45 | 4775 | 1008 | -1.0 % (-3.5 a +2.1) |
| prob. sostenida 36 % (extremo 95 %): PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 49 % | 77 % | 95 % | 69 / 105 / 120 | 16262 | 3.5 (2.1) | 80 | 54.75 | 4770 | 1008 | -1.1 % (-3.5 a +2.0) |
| cuenta desde +0 MiB: sin fork (3.1.8) | 40 % | 72 % | 92 % | 55 / 108 / 116 | 13727 | 0.0 (0.0) | 0 | 45.92 | 7723 | 844 | +0.0 % (+0.0 a +0.0) |
| cuenta desde +0 MiB: fork 3.0 (cuenta vieja) | 52 % | 80 % | 95 % | 62 / 106 / 113 | 18725 | 5.8 (5.0) | 110 | 2.55 | 3845 | 1034 | -2.2 % (-4.4 a +0.1) |
| cuenta desde +0 MiB: PRUEBA 1: 3.3 por defecto | 31 % | 59 % | 82 % | 34 / 98 / 104 | 10974 | 0.0 (0.0) | 0 | 31.71 | 4967 | 1000 | -1.2 % (-3.4 a +1.6) |
| cuenta desde +0 MiB: PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 30 % | 57 % | 81 % | 34 / 98 / 104 | 10961 | 2.8 (1.7) | 80 | 34.63 | 4964 | 1000 | -1.2 % (-3.4 a +1.6) |
| cuenta desde +100 MiB: sin fork (3.1.8) | 37 % | 70 % | 93 % | 52 / 104 / 115 | 13552 | 0.0 (0.0) | 0 | 44.86 | 7723 | 844 | +0.0 % (+0.0 a +0.0) |
| cuenta desde +100 MiB: fork 3.0 (cuenta vieja) | 52 % | 79 % | 95 % | 63 / 106 / 116 | 20194 | 6.0 (5.1) | 110 | 2.45 | 3817 | 1034 | -2.5 % (-4.5 a -0.6) |
| cuenta desde +100 MiB: PRUEBA 1: 3.3 por defecto | 32 % | 63 % | 87 % | 37 / 100 / 109 | 11573 | 0.0 (0.0) | 0 | 33.99 | 4941 | 1002 | -1.4 % (-3.5 a +1.1) |
| cuenta desde +100 MiB: PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 31 % | 62 % | 86 % | 36 / 100 / 109 | 11532 | 3.0 (1.9) | 80 | 36.72 | 4939 | 1002 | -1.4 % (-3.5 a +1.1) |
| mudanza 6 MiB/s: sin fork (3.1.8) | 42 % | 73 % | 93 % | 58 / 111 / 118 | 14283 | 0.0 (0.0) | 0 | 47.41 | 5763 | 839 | +0.0 % (+0.0 a +0.0) |
| mudanza 6 MiB/s: fork 3.0 (cuenta vieja) | 54 % | 80 % | 95 % | 63 / 107 / 116 | 19581 | 6.0 (5.2) | 111 | 2.56 | 3005 | 1029 | -2.2 % (-4.4 a +0.1) |
| mudanza 6 MiB/s: PRUEBA 1: 3.3 por defecto | 34 % | 64 % | 87 % | 40 / 100 / 110 | 11890 | 0.0 (0.0) | 0 | 35.32 | 3776 | 998 | -1.3 % (-3.5 a +1.4) |
| mudanza 6 MiB/s: PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 33 % | 62 % | 85 % | 41 / 100 / 110 | 11826 | 3.0 (1.8) | 80 | 38.16 | 3775 | 998 | -1.3 % (-3.5 a +1.5) |
| mudanza 32 MiB/s: sin fork (3.1.8) | 40 % | 74 % | 95 % | 60 / 107 / 117 | 14293 | 0.0 (0.0) | 0 | 48.67 | 9066 | 845 | +0.0 % (+0.0 a +0.0) |
| mudanza 32 MiB/s: fork 3.0 (cuenta vieja) | 53 % | 82 % | 96 % | 64 / 105 / 113 | 19790 | 5.9 (5.1) | 110 | 2.68 | 4440 | 1036 | -2.2 % (-4.4 a +0.0) |
| mudanza 32 MiB/s: PRUEBA 1: 3.3 por defecto | 32 % | 62 % | 85 % | 36 / 99 / 107 | 11513 | 0.0 (0.0) | 0 | 33.84 | 5786 | 1002 | -1.2 % (-3.4 a +1.6) |
| mudanza 32 MiB/s: PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 30 % | 60 % | 83 % | 36 / 99 / 107 | 11455 | 2.9 (1.8) | 80 | 36.66 | 5783 | 1002 | -1.1 % (-3.4 a +1.6) |
| el juego pide +150 MiB: sin fork (3.1.8) | 53 % | 80 % | 96 % | 71 / 111 / 118 | 16181 | 0.0 (0.0) | 0 | 50.04 | 6698 | 925 | +0.0 % (+0.0 a +0.0) |
| el juego pide +150 MiB: fork 3.0 (cuenta vieja) | 64 % | 86 % | 97 % | 87 / 116 / 120 | 23814 | 6.8 (6.2) | 111 | 2.06 | 2785 | 1068 | -2.2 % (-3.5 a -1.3) |
| el juego pide +150 MiB: PRUEBA 1: 3.3 por defecto | 46 % | 72 % | 91 % | 60 / 103 / 113 | 14224 | 0.0 (0.0) | 0 | 38.47 | 3851 | 1047 | -1.0 % (-2.6 a +1.1) |
| el juego pide +150 MiB: PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 46 % | 72 % | 91 % | 60 / 103 / 113 | 14206 | 4.5 (3.5) | 82 | 40.09 | 3849 | 1047 | -0.9 % (-2.6 a +1.1) |

### T8. Cuánto cambia si otra cosa (RT, streaming, reserva) hace que el juego pida menos (fps: solo por memoria)

|  | P30 | P60 | P120 | min ≥128 afuera p50/p90/p95 | MiB·min | squeezes (en vano) | s c/u | reclaims | MiB a RAM | al lado (media) | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| -150 MiB: sin fork (3.1.8) | 36 % | 66 % | 92 % | 45 / 109 / 116 | 12665 | 0.0 (0.0) | 0 | 47.67 | 8546 | 748 | +0.0 % (+0.0 a +0.0) |
| -150 MiB: fork 3.0 (cuenta vieja) | 41 % | 72 % | 91 % | 46 / 99 / 104 | 15392 | 4.6 (3.8) | 109 | 3.21 | 4820 | 983 | -2.2 % (-5.2 a +1.3) |
| -150 MiB: PRUEBA 1: 3.3 por defecto | 20 % | 49 % | 78 % | 11 / 94 / 102 | 9007 | 0.0 (0.0) | 0 | 29.96 | 6177 | 941 | -1.4 % (-4.1 a +2.1) |
| -150 MiB: PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 20 % | 48 % | 76 % | 11 / 94 / 102 | 8994 | 1.5 (0.9) | 79 | 31.81 | 6175 | 941 | -1.4 % (-4.1 a +2.1) |
| -300 MiB: sin fork (3.1.8) | 30 % | 57 % | 85 % | 33 / 105 / 113 | 11539 | 0.0 (0.0) | 0 | 45.62 | 9238 | 639 | +0.0 % (+0.0 a +0.0) |
| -300 MiB: fork 3.0 (cuenta vieja) | 31 % | 64 % | 88 % | 35 / 96 / 102 | 12785 | 3.6 (2.8) | 109 | 3.29 | 5900 | 919 | -2.4 % (-6.1 a +1.9) |
| -300 MiB: PRUEBA 1: 3.3 por defecto | 15 % | 40 % | 68 % | 6 / 89 / 99 | 7777 | 0.0 (0.0) | 0 | 27.76 | 7206 | 864 | -1.7 % (-4.8 a +2.2) |
| -300 MiB: PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 15 % | 40 % | 67 % | 6 / 89 / 99 | 7772 | 1.1 (0.7) | 80 | 28.02 | 7203 | 864 | -1.7 % (-4.8 a +2.2) |
| -450 MiB: sin fork (3.1.8) | 25 % | 51 % | 79 % | 16 / 102 / 111 | 10575 | 0.0 (0.0) | 0 | 41.27 | 9103 | 521 | +0.0 % (+0.0 a +0.0) |
| -450 MiB: fork 3.0 (cuenta vieja) | 24 % | 56 % | 82 % | 20 / 87 / 96 | 9830 | 2.2 (1.3) | 105 | 4.05 | 6906 | 837 | -2.4 % (-6.7 a +3.0) |
| -450 MiB: PRUEBA 1: 3.3 por defecto | 10 % | 30 % | 59 % | 3 / 85 / 95 | 6365 | 0.0 (0.0) | 0 | 22.53 | 8133 | 770 | -1.9 % (-5.3 a +2.4) |
| -450 MiB: PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 10 % | 29 % | 56 % | 3 / 85 / 95 | 6358 | 0.8 (0.4) | 79 | 22.75 | 8132 | 770 | -1.9 % (-5.3 a +2.4) |
| -600 MiB: sin fork (3.1.8) | 24 % | 46 % | 74 % | 11 / 102 / 111 | 9950 | 0.0 (0.0) | 0 | 39.10 | 8372 | 411 | +0.0 % (+0.0 a +0.0) |
| -600 MiB: fork 3.0 (cuenta vieja) | 20 % | 48 % | 77 % | 13 / 85 / 95 | 8552 | 1.3 (0.7) | 106 | 3.88 | 7776 | 740 | -2.5 % (-7.0 a +3.3) |
| -600 MiB: PRUEBA 1: 3.3 por defecto | 9 % | 26 % | 51 % | 1 / 82 / 93 | 5906 | 0.0 (0.0) | 0 | 21.30 | 8805 | 665 | -2.0 % (-5.4 a +2.3) |
| -600 MiB: PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 9 % | 26 % | 51 % | 1 / 82 / 93 | 5901 | 0.7 (0.4) | 79 | 21.40 | 8803 | 665 | -2.0 % (-5.4 a +2.3) |

### T9. Las sesiones sintéticas contra el log (sin fork, budget 6646)

| | log | sintéticas |
|---|---|---|
| margen p5/p50/p95 (MiB) | -483 / 75 / 205 | -388 / 231 / 342 |
| salto en 5 s p95/p99 (MiB) | +72 / +247 | +84 / +303 |
| tiempo sobre el budget | 11.4 % | 8.9 % |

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

### T11. Un solo dueño y las muertas que duermen (upstream 3.1.8): las sesiones de T4, según qué saca Windows primero y qué alcanza el reclaim

| | P30 | P60 | P120 | min ≥128 afuera p50/p90 | min ≥128 de lo que hace falta p50/p90 | MiB afuera que hacen falta (media) | MiB dormidos (media) | squeezes (en vano) | reclaims | MiB a RAM | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| primero las muertas, reclaim 50 %: sin fork (3.1.6) | 69 % | 93 % | 100 % | 49 / 106 | 8 / 106 | 58 | 0 | 0.0 (0.0) | 37.48 | 6777 | +0.0 % (+0.0 a +0.0) |
| primero las muertas, reclaim 50 %: sin fork (3.1.8) | 42 % | 74 % | 94 % | 59 / 110 | 57 / 110 | 106 | 189 | 0.0 (0.0) | 48.89 | 7723 | -1.0 % (+0.5 a -3.5) |
| primero las muertas, reclaim 50 %: 3.1 | 51 % | 79 % | 94 % | 51 / 99 | 14 / 96 | 69 | 0 | 5.3 (3.9) | 5.18 | 3888 | -2.0 % (-3.5 a -0.8) |
| primero las muertas, reclaim 50 %: 3.2: PRUEBA 1 sobre 3.1.6 | 51 % | 79 % | 94 % | 46 / 98 | 6 / 93 | 52 | 0 | 0.0 (0.0) | 21.45 | 4261 | -1.4 % (-3.1 a +0.5) |
| primero las muertas, reclaim 50 %: PRUEBA 1 (3.3 por defecto) | 32 % | 62 % | 86 % | 37 / 100 | 36 / 99 | 84 | 189 | 0.0 (0.0) | 34.42 | 4943 | -2.1 % (-2.9 a -1.9) |
| primero las muertas, reclaim 50 %: PRUEBA 1 sin dormir (`CLANCY_NATIVE_PICTURES_SLEEP=0`) | 51 % | 79 % | 94 % | 46 / 98 | 6 / 93 | 52 | 0 | 0.0 (0.0) | 21.81 | 4262 | -1.4 % (-3.1 a +0.5) |
| primero las muertas, reclaim 50 %: PRUEBA 1 quieta (sin dormir ni reclaim) | 55 % | 81 % | 95 % | 93 / 114 | 88 / 113 | 155 | 0 | 0.0 (0.0) | 0.00 | 3934 | -4.6 % (-4.4 a -6.9) |
| primero las muertas, reclaim 50 %: PRUEBA 2 sin owner | 27 % | 56 % | 80 % | 37 / 100 | 35 / 99 | 83 | 189 | 2.8 (1.8) | 38.77 | 4876 | -2.1 % (-2.9 a -1.8) |
| primero las muertas, reclaim 50 %: PRUEBA 2 | 31 % | 60 % | 84 % | 38 / 100 | 36 / 99 | 84 | 189 | 2.9 (1.8) | 37.26 | 4940 | -2.1 % (-2.9 a -1.9) |
| primero las muertas, reclaim 100 %: sin fork (3.1.6) | 61 % | 91 % | 99 % | 24 / 56 | 0 / 2 | 11 | 0 | 0.0 (0.0) | 20.41 | 6777 | +0.0 % (+0.0 a +0.0) |
| primero las muertas, reclaim 100 %: sin fork (3.1.8) | 14 % | 42 % | 70 % | 3 / 14 | 2 / 12 | 14 | 189 | 0.0 (0.0) | 6.46 | 7723 | +0.4 % (+1.0 a -0.2) |
| primero las muertas, reclaim 100 %: 3.1 | 48 % | 77 % | 93 % | 20 / 79 | 5 / 53 | 45 | 0 | 6.0 (4.5) | 4.49 | 4108 | -2.7 % (-3.6 a -2.5) |
| primero las muertas, reclaim 100 %: 3.2: PRUEBA 1 sobre 3.1.6 | 48 % | 77 % | 94 % | 20 / 58 | 1 / 6 | 14 | 0 | 0.0 (0.0) | 13.37 | 4344 | -1.6 % (-3.1 a -0.2) |
| primero las muertas, reclaim 100 %: PRUEBA 1 (3.3 por defecto) | 23 % | 52 % | 77 % | 3 / 19 | 3 / 16 | 14 | 189 | 0.0 (0.0) | 4.08 | 5310 | -1.3 % (-2.4 a -0.2) |
| primero las muertas, reclaim 100 %: PRUEBA 1 sin dormir (`CLANCY_NATIVE_PICTURES_SLEEP=0`) | 48 % | 77 % | 94 % | 20 / 58 | 1 / 6 | 14 | 0 | 0.0 (0.0) | 13.56 | 4345 | -1.6 % (-3.1 a -0.2) |
| primero las muertas, reclaim 100 %: PRUEBA 1 quieta (sin dormir ni reclaim) | 55 % | 81 % | 95 % | 93 / 114 | 88 / 113 | 155 | 0 | 0.0 (0.0) | 0.00 | 3934 | -6.0 % (-5.0 a -10.1) |
| primero las muertas, reclaim 100 %: PRUEBA 2 sin owner | 9 % | 32 % | 58 % | 2 / 11 | 2 / 9 | 10 | 189 | 2.6 (2.2) | 4.83 | 5310 | -1.2 % (-2.3 a +0.1) |
| primero las muertas, reclaim 100 %: PRUEBA 2 | 19 % | 45 % | 69 % | 3 / 14 | 3 / 12 | 12 | 189 | 3.3 (2.4) | 4.43 | 5308 | -1.2 % (-2.4 a -0.1) |
| ninguna muerta entre lo que sale, reclaim 50 %: sin fork (3.1.6) | 52 % | 81 % | 97 % | 91 / 114 | 91 / 114 | 202 | 0 | 0.0 (0.0) | 84.30 | 6777 | +0.0 % (+0.0 a +0.0) |
| ninguna muerta entre lo que sale, reclaim 50 %: sin fork (3.1.8) | 39 % | 71 % | 93 % | 82 / 113 | 82 / 113 | 170 | 189 | 0.0 (0.0) | 78.34 | 7723 | +1.5 % (+1.4 a +2.4) |
| ninguna muerta entre lo que sale, reclaim 50 %: 3.1 | 47 % | 73 % | 92 % | 82 / 105 | 82 / 105 | 178 | 0 | 4.0 (2.8) | 5.41 | 3724 | -1.0 % (-3.1 a +1.8) |
| ninguna muerta entre lo que sale, reclaim 50 %: 3.2: PRUEBA 1 sobre 3.1.6 | 41 % | 70 % | 90 % | 80 / 105 | 80 / 105 | 164 | 0 | 0.0 (0.0) | 47.12 | 4107 | -0.5 % (-2.8 a +2.8) |
| ninguna muerta entre lo que sale, reclaim 50 %: PRUEBA 1 (3.3 por defecto) | 33 % | 62 % | 86 % | 64 / 102 | 64 / 102 | 129 | 189 | 0.0 (0.0) | 44.01 | 4817 | +0.9 % (-1.9 a +5.6) |
| ninguna muerta entre lo que sale, reclaim 50 %: PRUEBA 1 sin dormir (`CLANCY_NATIVE_PICTURES_SLEEP=0`) | 41 % | 70 % | 90 % | 80 / 105 | 80 / 105 | 163 | 0 | 0.0 (0.0) | 48.20 | 4108 | -0.4 % (-2.8 a +2.9) |
| ninguna muerta entre lo que sale, reclaim 50 %: PRUEBA 1 quieta (sin dormir ni reclaim) | 55 % | 81 % | 95 % | 93 / 114 | 93 / 114 | 213 | 0 | 0.0 (0.0) | 0.00 | 3934 | -2.0 % (-3.5 a -0.9) |
| ninguna muerta entre lo que sale, reclaim 50 %: PRUEBA 2 sin owner | 25 % | 53 % | 77 % | 65 / 102 | 65 / 102 | 129 | 189 | 2.2 (1.3) | 59.59 | 4752 | +0.9 % (-1.9 a +5.5) |
| ninguna muerta entre lo que sale, reclaim 50 %: PRUEBA 2 | 32 % | 61 % | 84 % | 64 / 102 | 64 / 102 | 129 | 189 | 2.5 (1.4) | 47.80 | 4813 | +0.9 % (-1.9 a +5.6) |
| ninguna muerta entre lo que sale, reclaim 100 %: sin fork (3.1.6) | 0 % | 0 % | 0 % | 0 / 1 | 0 / 1 | 2 | 0 | 0.0 (0.0) | 10.17 | 6777 | +0.0 % (+0.0 a +0.0) |
| ninguna muerta entre lo que sale, reclaim 100 %: sin fork (3.1.8) | 0 % | 0 % | 0 % | 0 / 0 | 0 / 0 | 1 | 189 | 0.0 (0.0) | 6.65 | 7723 | +0.5 % (+1.0 a +0.0) |
| ninguna muerta entre lo que sale, reclaim 100 %: 3.1 | 37 % | 58 % | 83 % | 7 / 82 | 7 / 82 | 77 | 0 | 7.0 (5.2) | 3.91 | 4471 | -3.8 % (-3.8 a -5.4) |
| ninguna muerta entre lo que sale, reclaim 100 %: 3.2: PRUEBA 1 sobre 3.1.6 | 14 % | 37 % | 67 % | 4 / 13 | 4 / 13 | 13 | 0 | 0.0 (0.0) | 8.16 | 4514 | -1.8 % (-3.1 a -0.8) |
| ninguna muerta entre lo que sale, reclaim 100 %: PRUEBA 1 (3.3 por defecto) | 23 % | 52 % | 77 % | 3 / 20 | 3 / 20 | 15 | 189 | 0.0 (0.0) | 4.39 | 5306 | -1.6 % (-2.5 a -1.0) |
| ninguna muerta entre lo que sale, reclaim 100 %: PRUEBA 1 sin dormir (`CLANCY_NATIVE_PICTURES_SLEEP=0`) | 14 % | 37 % | 67 % | 4 / 13 | 4 / 13 | 13 | 0 | 0.0 (0.0) | 8.16 | 4514 | -1.8 % (-3.1 a -0.8) |
| ninguna muerta entre lo que sale, reclaim 100 %: PRUEBA 1 quieta (sin dormir ni reclaim) | 55 % | 81 % | 95 % | 93 / 114 | 93 / 114 | 213 | 0 | 0.0 (0.0) | 0.00 | 3934 | -8.0 % (-5.7 a -14.5) |
| ninguna muerta entre lo que sale, reclaim 100 %: PRUEBA 2 sin owner | 0 % | 0 % | 0 % | 0 / 0 | 0 / 0 | 1 | 189 | 0.0 (0.0) | 5.18 | 5333 | -1.2 % (-2.3 a +0.1) |
| ninguna muerta entre lo que sale, reclaim 100 %: PRUEBA 2 | 19 % | 45 % | 69 % | 3 / 15 | 3 / 15 | 12 | 189 | 3.6 (2.5) | 4.55 | 5307 | -1.5 % (-2.5 a -0.8) |
| primero las muertas, reclaim 50 %, duerme la mitad: sin fork (3.1.6) | 69 % | 93 % | 100 % | 49 / 106 | 8 / 106 | 58 | 0 | 0.0 (0.0) | 37.48 | 6777 | +0.0 % (+0.0 a +0.0) |
| primero las muertas, reclaim 50 %, duerme la mitad: sin fork (3.1.8) | 52 % | 84 % | 98 % | 52 / 110 | 39 / 110 | 91 | 126 | 0.0 (0.0) | 44.66 | 7472 | -0.5 % (+0.6 a -2.4) |
| primero las muertas, reclaim 50 %, duerme la mitad: 3.1 | 51 % | 79 % | 94 % | 51 / 99 | 14 / 96 | 69 | 0 | 5.3 (3.9) | 5.18 | 3888 | -2.0 % (-3.5 a -0.8) |
| primero las muertas, reclaim 50 %, duerme la mitad: 3.2: PRUEBA 1 sobre 3.1.6 | 51 % | 79 % | 94 % | 46 / 98 | 6 / 93 | 52 | 0 | 0.0 (0.0) | 21.45 | 4261 | -1.4 % (-3.1 a +0.5) |
| primero las muertas, reclaim 50 %, duerme la mitad: PRUEBA 1 (3.3 por defecto) | 39 % | 66 % | 88 % | 42 / 100 | 29 / 100 | 75 | 126 | 0.0 (0.0) | 30.62 | 4790 | -1.9 % (-2.8 a -1.2) |
| primero las muertas, reclaim 50 %, duerme la mitad: PRUEBA 1 sin dormir (`CLANCY_NATIVE_PICTURES_SLEEP=0`) | 51 % | 79 % | 94 % | 46 / 98 | 6 / 93 | 52 | 0 | 0.0 (0.0) | 21.81 | 4262 | -1.4 % (-3.1 a +0.5) |
| primero las muertas, reclaim 50 %, duerme la mitad: PRUEBA 1 quieta (sin dormir ni reclaim) | 55 % | 81 % | 95 % | 93 / 114 | 88 / 113 | 155 | 0 | 0.0 (0.0) | 0.00 | 3934 | -4.6 % (-4.4 a -6.9) |
| primero las muertas, reclaim 50 %, duerme la mitad: PRUEBA 2 sin owner | 33 % | 59 % | 83 % | 41 / 100 | 27 / 100 | 74 | 126 | 3.6 (2.6) | 37.96 | 4625 | -1.9 % (-2.9 a -1.2) |
| primero las muertas, reclaim 50 %, duerme la mitad: PRUEBA 2 | 38 % | 65 % | 87 % | 42 / 100 | 29 / 100 | 75 | 126 | 3.5 (2.3) | 33.04 | 4787 | -1.8 % (-2.8 a -1.2) |

### T12. La sesión medida con 3.2 sobre 3.1.4 (17 min, budget 6758; solo salen de la placa las 236 MiB de texturas de archivos que salieron): uso 5939 → 7526 MiB; rayos 160 → 986, triángulos 42 → 246, buffers 1584 → 2188, texturas de render 1685 → 1860 (muertas 70 → 254)

| | pico sobre el budget (MiB) | pasa el budget en el min | MiB dormidos al final | archivos en placa al final (MiB) | sobre el budget al final (MiB) |
|---|---|---|---|---|---|
| 3.1.6 sin fork | +754 | 6.8 | 0 | 460 | +754 |
| 3.2 (PRUEBA 1 sobre 3.1.6): lo medido | +754 | 8.8 | 0 | 460 | +754 |
| 3.1.8 sin fork | +564 | 7.8 | 190 | 460 | +564 |
| 3.3 (PRUEBA 1 sobre 3.1.8) | +564 | 10.0 | 190 | 460 | +564 |
| 3.3, si durmieran todas las muertas | +500 | 10.4 | 254 | 460 | +500 |
| 3.3 quieta (sin dormir ni reclaim) | +754 | 8.8 | 0 | 460 | +754 |
| 3.3 + rayos a la mitad (RT=min, SUPUESTO) | -52 | nunca | 190 | 460 | -52 |
| 3.3 + rayos a un cuarto (RT=min, SUPUESTO) | -299 | nunca | 190 | 460 | -360 |
| 3.3 + sin rayos (RT=off) | -688 | nunca | 190 | 696 | -688 |
<!-- fin de las tablas -->

## Lectura

«fork 3.0» es la lógica de 3.1 con la cuenta vieja y SQUEEZE 448, sobre el upstream de entonces; «PRUEBA 1» y «PRUEBA 2» son el código de hoy sobre 3.1.8.
**Las tablas cambiaron con 3.1.6** (el reclaim corre solo) **y otra vez con 3.1.8** (las muertas duermen; reclaim a los 10 s tras un salto).

### Qué cambia 3.1.8 (T4 y T11: 1000 sesiones de 2 h, los tres budgets)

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

(Son las filas de T11, «primero las muertas, reclaim 50 %», con la misma suerte para todas. Las de 3.1.6 y 3.2 son **las mismas** que daba la versión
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
  `rays_mib` con `CLANCY_FORK_RT=min` no está medido** (`LEAPFROG3-RT.md` dice «el presupuesto del nivel bajo del motor»): las filas «a la mitad» y «a un
  cuarto» son SUPUESTOS para ubicar el umbral, que está cerca de la mitad. `RT=off` los saca todos (y los 256 del bench): sobran ~690 MiB.
- Los buffers de geometría (+604) no los toca ninguna de las dos. SUPUESTO: no bajan con `RT=off`; si parte de ellos son geometría para rayos, mejor.
- Lo que hay que medir en la próxima sesión, en el mismo lugar: `rays_mib`, `rays_tri_mib`, `buf_mib` y `asleep_mib` minuto a minuto, primero con
  PRUEBA 1 y después con `;CLANCY_FORK_RT=min`.

### Lo demás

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

Qué esperar (T10a con 384, T10b con 768), **sobre 3.1.8**: si el reclaim alcanza lo que salió, vuelve enseguida («0 s») con PRUEBA 1, con PRUEBA 2 y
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
