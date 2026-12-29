# larp-leapfrog 3: simulador, Monte Carlo y prueba de presión de 5 minutos

La degradación real aparece recién a los ~47 min de partida. Esto la estudia sin jugar una hora:
un simulador determinista con la lógica **real** del fork, 1000 sesiones sintéticas, y una prueba corta en la placa.

Cada número está marcado: **MEDIDO** (sale del log), **INFERIDO** (se deduce del código o del log) o **SUPUESTO**.

## Cómo se corre

```
cd tools/leapfrog3/sim
cargo test --release                                          # incluye los tests propios de fork_room.rs
cargo run --release                                           # todas las tablas (~1 min)
cargo run --release -- --sessions 100                         # vistazo rápido
cargo run --release -- --write ../../../docs/LEAPFROG3-SIM.md # rehace las tablas de abajo
python3 extract_trace.py native.log traza.csv [segundo_final] # otra traza desde otro log
```

Sin GPU, sin Windows, sin dependencias. Semilla fija: el CI rehace las tablas y falla si no son estas.

- `build.rs` toma `native/.../render/fork_room.rs` **tal cual** (`Room::step`, `Settings::from_env`). Para barrer el umbral y la espera,
  que son constantes, genera copias con esa única línea cambiada; si la línea ya no existe, no compila.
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
| Velocidad de mudanza 16 MiB/s | caída neta en la placa: p99 19, máx 38 MiB/s | INFERIDO; barrido 6–32 |
| Democión: por cada minuto con > 50 MiB de más, 3/17 sostenida y 3/17 pasajera | conteo del log | MEDIDO con n = 17: intervalo 90 % ≈ 7–36 % |
| Tamaños: 256 (para siempre), después 175 (2–5 min), pasajeras 80–128 (5–10 s) | eventos del log | MEDIDO, 6 eventos |
| Sin pasarse del budget no hay democión | los 6 eventos fueron con uso > budget | INFERIDO |
| El reclaim alcanza lo que salió con probabilidad 50 % | cubre texturas activas y heaps de rayos, ~1/3 de lo que hay en la placa; **no** `space`, benches ni datos de cuadros | **SUPUESTO**; barrido 0–100 % |
| Si hay lugar y lo alcanza, vuelve todo de una | – | SUPUESTO |
| fps: 256 MiB afuera = +8 % de tiempo por cuadro (3–19 %) | regresión con draws y rayos: 3 % ± 2 sin la escena pesada, 19 % ± 10 con ella | INFERIDO, muy confundido con la escena |
| fps: 256 MiB más de archivos al lado = +3 % (0–6 %) | misma regresión | INFERIDO, confundido |
| Budget 6278/6646/7071 por tercios | medidos en sesiones distintas; el peso, no | SUPUESTO |
| Sesiones: tramos de 1–4 min de la traza al azar, con el crecimiento de texturas de render según la hora | – | SUPUESTO: que otra partida se parezca a esta |

No se modelan: heaps vacíos que se sueltan antes, benches de rayos ociosos, ni lo de `LEAPFROG3-PREVENCION.md` (reserva, vuelta de las texturas, streaming):
«al lado» puede salir más alto acá que en la placa.
«min ≥128 afuera»: minutos de la sesión con 128 MiB o más afuera. «P30/60/120»: probabilidad de una democión sostenida (≥ 128 MiB por ≥ 60 s) antes de ese minuto.
«MiB a RAM»: texturas que se mudaron de la placa a RAM, sumadas. «al lado»: cuántas hay en RAM en promedio.
En la columna de fps, el rango combina los extremos de las dos últimas relaciones.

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
| sin fork (3.1.3) | 48.4 | 7744 | 26.3 | 0 (0) | 0 | 3733 | 899 |
| fork 3.0 (cuenta vieja) | nunca | 474 | 0.1 | 0 (0) | 0 | 2046 | 1042 |
| fork actual (cuenta neta) | nunca | 474 | 0.1 | 0 (0) | 0 | 2046 | 1042 |

### T3. La misma traza (71 min), 1000 veces con la suerte de Windows al azar

|  | P30 | P60 | P120 | min ≥128 afuera p50/p90/p95 | MiB·min | squeezes (en vano) | s c/u | reclaims | MiB a RAM | al lado (media) | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| sin fork (3.1.3) | 59 % | 95 % | 97 % | 46 / 69 / 69 | 11796 | 0.0 (0.0) | 0 | 0.00 | 3733 | 899 | +0.0 % (+0.0 a +0.0) |
| fork 3.0 (cuenta vieja) | 28 % | 86 % | 89 % | 19 / 46 / 55 | 6427 | 3.9 (3.3) | 111 | 1.04 | 1787 | 1043 | +0.7 % (-2.5 a +5.7) |
| fork actual (cuenta neta) | 22 % | 82 % | 83 % | 17 / 46 / 55 | 5684 | 1.7 (1.3) | 75 | 3.05 | 1848 | 1043 | +1.0 % (-2.3 a +6.6) |

### T4. Monte Carlo: 1000 sesiones de 120 min, budget 6278/6646/7071 por tercios, semilla 3130047

|  | P30 | P60 | P120 | min ≥128 afuera p50/p90/p95 | MiB·min | squeezes (en vano) | s c/u | reclaims | MiB a RAM | al lado (media) | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| sin fork (3.1.3) | 76 % | 95 % | 100 % | 101 / 118 / 120 | 30594 | 0.0 (0.0) | 0 | 0.01 | 6777 | 888 | +0.0 % (+0.0 a +0.0) |
| fork 3.0 (cuenta vieja) | 50 % | 76 % | 93 % | 85 / 108 / 120 | 22573 | 6.0 (5.2) | 111 | 2.52 | 3699 | 1032 | +0.4 % (-2.6 a +5.1) |
| fork actual (cuenta neta) | 47 % | 73 % | 92 % | 82 / 105 / 120 | 21364 | 4.0 (2.8) | 79 | 5.41 | 3724 | 1032 | +0.7 % (-2.5 a +5.9) |
| budget 6278, sin fork (3.1.3) | 96 % | 100 % | 100 % | 104 / 120 / 120 | 37834 | 0.0 (0.0) | 0 | 0.00 | 2617 | 1084 | +0.0 % (+0.0 a +0.0) |
| budget 6278, fork 3.0 (cuenta vieja) | 95 % | 100 % | 100 % | 102 / 118 / 120 | 36771 | 9.3 (8.7) | 113 | 0.80 | 845 | 1098 | +0.1 % (-0.2 a +0.7) |
| budget 6278, fork actual (cuenta neta) | 92 % | 100 % | 100 % | 100 / 118 / 120 | 34715 | 8.6 (6.6) | 81 | 4.14 | 848 | 1098 | +0.6 % (-0.0 a +1.9) |
| budget 6646, sin fork (3.1.3) | 68 % | 94 % | 100 % | 99 / 118 / 120 | 27539 | 0.0 (0.0) | 0 | 0.00 | 8438 | 969 | +0.0 % (+0.0 a +0.0) |
| budget 6646, fork 3.0 (cuenta vieja) | 40 % | 80 % | 98 % | 75 / 102 / 117 | 20089 | 7.2 (5.9) | 110 | 2.18 | 2441 | 1078 | +0.7 % (-1.8 a +4.7) |
| budget 6646, fork actual (cuenta neta) | 34 % | 71 % | 96 % | 73 / 102 / 117 | 18700 | 2.3 (1.3) | 77 | 6.98 | 2513 | 1078 | +1.0 % (-1.7 a +5.6) |
| budget 7071, sin fork (3.1.3) | 65 % | 93 % | 100 % | 98 / 116 / 118 | 26529 | 0.0 (0.0) | 0 | 0.01 | 9302 | 609 | +0.0 % (+0.0 a +0.0) |
| budget 7071, fork 3.0 (cuenta vieja) | 19 % | 49 % | 81 % | 37 / 94 / 99 | 11021 | 1.5 (1.0) | 109 | 4.62 | 7835 | 921 | +0.4 % (-5.6 a +10.1) |
| budget 7071, fork actual (cuenta neta) | 18 % | 46 % | 80 % | 37 / 94 / 99 | 10988 | 1.3 (0.7) | 79 | 5.14 | 7848 | 921 | +0.4 % (-5.6 a +10.1) |

### T5. Barrido con la lógica actual (un parámetro por vez; el resto, por defecto: 300 / 256 / 128 / 15)

|  | P30 | P60 | P120 | min ≥128 afuera p50/p90/p95 | MiB·min | squeezes (en vano) | s c/u | reclaims | MiB a RAM | al lado (media) | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| MARGIN 200 | 50 % | 76 % | 94 % | 85 / 106 / 120 | 22397 | 4.0 (2.8) | 79 | 5.90 | 4244 | 1009 | +0.7 % (-2.0 a +5.2) |
| MARGIN 250 | 48 % | 75 % | 94 % | 84 / 105 / 120 | 21998 | 4.0 (2.8) | 79 | 5.70 | 3957 | 1022 | +0.7 % (-2.3 a +5.5) |
| MARGIN 300 | 47 % | 73 % | 92 % | 82 / 105 / 120 | 21364 | 4.0 (2.8) | 79 | 5.41 | 3724 | 1032 | +0.7 % (-2.5 a +5.9) |
| MARGIN 350 | 46 % | 72 % | 92 % | 80 / 105 / 120 | 21118 | 4.0 (2.8) | 79 | 5.26 | 3460 | 1044 | +0.6 % (-2.7 a +6.0) |
| MARGIN 400 | 45 % | 70 % | 91 % | 79 / 105 / 120 | 20665 | 4.1 (2.9) | 79 | 5.04 | 3240 | 1054 | +0.6 % (-2.9 a +6.3) |
| MARGIN 500 | 45 % | 70 % | 90 % | 78 / 105 / 120 | 20555 | 4.1 (2.9) | 79 | 4.99 | 2672 | 1072 | +0.4 % (-3.3 a +6.4) |
| SQUEEZE 256 | 47 % | 73 % | 92 % | 82 / 105 / 120 | 21364 | 4.0 (2.8) | 79 | 5.41 | 3724 | 1032 | +0.7 % (-2.5 a +5.9) |
| SQUEEZE 384 | 47 % | 73 % | 92 % | 82 / 105 / 120 | 21343 | 4.0 (2.8) | 98 | 5.38 | 3722 | 1032 | +0.7 % (-2.5 a +5.9) |
| SQUEEZE 448 | 47 % | 73 % | 92 % | 82 / 105 / 120 | 21340 | 4.0 (2.8) | 108 | 5.35 | 3720 | 1032 | +0.7 % (-2.5 a +5.9) |
| SQUEEZE 640 | 47 % | 73 % | 92 % | 82 / 106 / 120 | 21415 | 3.9 (2.7) | 137 | 5.31 | 3711 | 1032 | +0.7 % (-2.5 a +5.8) |
| umbral 128 | 47 % | 73 % | 92 % | 82 / 105 / 120 | 21364 | 4.0 (2.8) | 79 | 5.41 | 3724 | 1032 | +0.7 % (-2.5 a +5.9) |
| umbral 192 | 47 % | 73 % | 92 % | 82 / 105 / 120 | 21353 | 4.1 (2.8) | 79 | 5.43 | 3724 | 1032 | +0.7 % (-2.5 a +5.9) |
| umbral 256 | 47 % | 73 % | 92 % | 82 / 105 / 120 | 21353 | 4.1 (2.8) | 79 | 5.43 | 3724 | 1032 | +0.7 % (-2.5 a +5.9) |
| espera 10 s | 47 % | 73 % | 92 % | 82 / 105 / 120 | 21389 | 4.1 (2.9) | 79 | 5.38 | 3724 | 1032 | +0.7 % (-2.5 a +5.9) |
| espera 15 s | 47 % | 73 % | 92 % | 82 / 105 / 120 | 21364 | 4.0 (2.8) | 79 | 5.41 | 3724 | 1032 | +0.7 % (-2.5 a +5.9) |
| espera 20 s | 47 % | 73 % | 92 % | 81 / 105 / 120 | 21363 | 4.0 (2.8) | 79 | 5.40 | 3723 | 1032 | +0.7 % (-2.5 a +5.9) |
| espera 30 s | 47 % | 73 % | 92 % | 82 / 105 / 120 | 21328 | 3.9 (2.8) | 79 | 5.41 | 3724 | 1032 | +0.7 % (-2.5 a +5.9) |
| MARGIN 0 | 61 % | 86 % | 98 % | 92 / 114 / 120 | 25448 | 3.9 (2.7) | 78 | 7.34 | 5328 | 954 | +0.6 % (-1.0 a +3.2) |

### T6. El mismo barrido con la cuenta vieja (`CLANCY_FORK_ROOM_NET=0`)

|  | P30 | P60 | P120 | min ≥128 afuera p50/p90/p95 | MiB·min | squeezes (en vano) | s c/u | reclaims | MiB a RAM | al lado (media) | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| MARGIN 200 | 53 % | 80 % | 95 % | 86 / 108 / 120 | 23545 | 6.2 (5.3) | 82 | 3.01 | 4206 | 1009 | +0.4 % (-2.1 a +4.5) |
| MARGIN 250 | 52 % | 78 % | 94 % | 86 / 108 / 120 | 23145 | 6.2 (5.3) | 82 | 2.84 | 3928 | 1022 | +0.4 % (-2.4 a +4.7) |
| MARGIN 300 | 50 % | 76 % | 93 % | 84 / 108 / 120 | 22498 | 6.1 (5.3) | 82 | 2.59 | 3704 | 1032 | +0.4 % (-2.6 a +5.1) |
| MARGIN 350 | 49 % | 75 % | 93 % | 83 / 108 / 120 | 22263 | 6.1 (5.3) | 81 | 2.51 | 3448 | 1044 | +0.3 % (-2.8 a +5.3) |
| MARGIN 400 | 48 % | 73 % | 92 % | 81 / 108 / 120 | 21816 | 6.1 (5.2) | 81 | 2.37 | 3233 | 1054 | +0.3 % (-3.0 a +5.6) |
| MARGIN 500 | 48 % | 73 % | 92 % | 80 / 108 / 120 | 21706 | 6.1 (5.2) | 81 | 2.32 | 2671 | 1072 | +0.1 % (-3.4 a +5.7) |
| SQUEEZE 256 | 50 % | 76 % | 93 % | 84 / 108 / 120 | 22498 | 6.1 (5.3) | 82 | 2.59 | 3704 | 1032 | +0.4 % (-2.6 a +5.1) |
| SQUEEZE 384 | 50 % | 76 % | 93 % | 85 / 108 / 120 | 22517 | 6.0 (5.2) | 101 | 2.56 | 3703 | 1032 | +0.4 % (-2.6 a +5.1) |
| SQUEEZE 448 | 50 % | 76 % | 93 % | 85 / 108 / 120 | 22573 | 6.0 (5.2) | 111 | 2.52 | 3699 | 1032 | +0.4 % (-2.6 a +5.1) |
| SQUEEZE 640 | 50 % | 76 % | 93 % | 85 / 108 / 120 | 22604 | 5.9 (5.0) | 139 | 2.52 | 3685 | 1033 | +0.4 % (-2.6 a +5.1) |
| umbral 128 | 50 % | 76 % | 93 % | 84 / 108 / 120 | 22498 | 6.1 (5.3) | 82 | 2.59 | 3704 | 1032 | +0.4 % (-2.6 a +5.1) |
| umbral 192 | 50 % | 76 % | 93 % | 84 / 108 / 120 | 22496 | 6.2 (5.3) | 82 | 2.59 | 3704 | 1032 | +0.4 % (-2.6 a +5.1) |
| umbral 256 | 50 % | 76 % | 93 % | 84 / 108 / 120 | 22496 | 6.2 (5.3) | 82 | 2.59 | 3704 | 1032 | +0.4 % (-2.6 a +5.1) |
| espera 10 s | 50 % | 76 % | 93 % | 84 / 108 / 120 | 22513 | 6.2 (5.3) | 81 | 2.57 | 3700 | 1032 | +0.4 % (-2.6 a +5.1) |
| espera 15 s | 50 % | 76 % | 93 % | 84 / 108 / 120 | 22498 | 6.1 (5.3) | 82 | 2.59 | 3704 | 1032 | +0.4 % (-2.6 a +5.1) |
| espera 20 s | 50 % | 76 % | 93 % | 84 / 108 / 120 | 22501 | 6.1 (5.3) | 81 | 2.59 | 3706 | 1032 | +0.4 % (-2.6 a +5.1) |
| espera 30 s | 50 % | 76 % | 93 % | 85 / 108 / 120 | 22509 | 6.0 (5.2) | 81 | 2.60 | 3705 | 1032 | +0.4 % (-2.6 a +5.1) |
| MARGIN 0 | 64 % | 89 % | 99 % | 94 / 115 / 120 | 26655 | 6.6 (5.3) | 79 | 3.92 | 5267 | 956 | +0.2 % (-1.2 a +2.5) |

### T7. Sensibilidad a lo que se supone

|  | P30 | P60 | P120 | min ≥128 afuera p50/p90/p95 | MiB·min | squeezes (en vano) | s c/u | reclaims | MiB a RAM | al lado (media) | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| reclaim recupera 0 %: sin fork (3.1.3) | 76 % | 95 % | 100 % | 101 / 118 / 120 | 30623 | 0.0 (0.0) | 0 | 0.01 | 6777 | 888 | +0.0 % (+0.0 a +0.0) |
| reclaim recupera 0 %: fork 3.0 (cuenta vieja) | 55 % | 80 % | 95 % | 93 / 114 / 120 | 25559 | 5.7 (4.9) | 111 | 2.95 | 3407 | 1040 | -0.5 % (-3.0 a +3.2) |
| reclaim recupera 0 %: fork actual (cuenta neta) | 55 % | 80 % | 95 % | 93 / 114 / 120 | 25559 | 3.4 (2.3) | 78 | 5.92 | 3417 | 1040 | -0.5 % (-3.0 a +3.2) |
| reclaim recupera 100 %: sin fork (3.1.3) | 76 % | 95 % | 100 % | 101 / 118 / 120 | 30585 | 0.0 (0.0) | 0 | 0.01 | 6777 | 888 | +0.0 % (+0.0 a +0.0) |
| reclaim recupera 100 %: fork 3.0 (cuenta vieja) | 44 % | 69 % | 90 % | 43 / 103 / 107 | 16466 | 6.6 (5.7) | 111 | 1.55 | 4306 | 1017 | +2.2 % (-1.6 a +9.1) |
| reclaim recupera 100 %: fork actual (cuenta neta) | 37 % | 58 % | 83 % | 7 / 82 / 89 | 9220 | 7.0 (5.2) | 79 | 3.91 | 4471 | 1016 | +4.1 % (-0.9 a +14.1) |
| prob. sostenida 7 % (extremo 5 %): sin fork (3.1.3) | 46 % | 76 % | 94 % | 87 / 109 / 116 | 21612 | 0.0 (0.0) | 0 | 0.01 | 6777 | 888 | +0.0 % (+0.0 a +0.0) |
| prob. sostenida 7 % (extremo 5 %): fork 3.0 (cuenta vieja) | 30 % | 55 % | 77 % | 57 / 101 / 105 | 14670 | 4.8 (4.2) | 111 | 1.43 | 4086 | 1024 | +0.2 % (-2.5 a +4.4) |
| prob. sostenida 7 % (extremo 5 %): fork actual (cuenta neta) | 28 % | 52 % | 74 % | 52 / 99 / 103 | 13517 | 3.7 (2.9) | 79 | 3.04 | 4108 | 1024 | +0.5 % (-2.4 a +5.1) |
| prob. sostenida 36 % (extremo 95 %): sin fork (3.1.3) | 94 % | 100 % | 100 % | 109 / 120 / 120 | 39560 | 0.0 (0.0) | 0 | 0.01 | 6777 | 888 | +0.0 % (+0.0 a +0.0) |
| prob. sostenida 36 % (extremo 95 %): fork 3.0 (cuenta vieja) | 65 % | 90 % | 99 % | 96 / 119 / 120 | 31421 | 6.5 (5.4) | 111 | 3.56 | 3334 | 1042 | +0.3 % (-2.8 a +5.2) |
| prob. sostenida 36 % (extremo 95 %): fork actual (cuenta neta) | 62 % | 87 % | 99 % | 95 / 118 / 120 | 30356 | 3.5 (2.0) | 78 | 7.65 | 3351 | 1042 | +0.6 % (-2.7 a +5.9) |
| cuenta desde +0 MiB: sin fork (3.1.3) | 76 % | 95 % | 100 % | 102 / 118 / 120 | 29809 | 0.0 (0.0) | 0 | 0.01 | 6777 | 888 | +0.0 % (+0.0 a +0.0) |
| cuenta desde +0 MiB: fork 3.0 (cuenta vieja) | 48 % | 75 % | 92 % | 84 / 108 / 116 | 21752 | 5.9 (5.1) | 111 | 2.56 | 3697 | 1033 | +0.4 % (-2.6 a +5.1) |
| cuenta desde +0 MiB: fork actual (cuenta neta) | 46 % | 72 % | 92 % | 79 / 106 / 115 | 20445 | 4.0 (2.8) | 79 | 5.36 | 3726 | 1033 | +0.7 % (-2.5 a +6.0) |
| cuenta desde +100 MiB: sin fork (3.1.3) | 76 % | 95 % | 100 % | 101 / 119 / 120 | 31285 | 0.0 (0.0) | 0 | 0.00 | 6777 | 888 | +0.0 % (+0.0 a +0.0) |
| cuenta desde +100 MiB: fork 3.0 (cuenta vieja) | 50 % | 76 % | 94 % | 85 / 108 / 120 | 23157 | 6.0 (5.2) | 111 | 2.55 | 3683 | 1033 | +0.4 % (-2.6 a +5.2) |
| cuenta desde +100 MiB: fork actual (cuenta neta) | 48 % | 73 % | 93 % | 82 / 106 / 120 | 22054 | 4.0 (2.7) | 78 | 5.45 | 3708 | 1033 | +0.7 % (-2.5 a +5.9) |
| mudanza 6 MiB/s: sin fork (3.1.3) | 81 % | 97 % | 100 % | 103 / 119 / 120 | 31479 | 0.0 (0.0) | 0 | 0.06 | 5167 | 880 | +0.0 % (+0.0 a +0.0) |
| mudanza 6 MiB/s: fork 3.0 (cuenta vieja) | 52 % | 77 % | 93 % | 86 / 110 / 120 | 22784 | 6.0 (5.2) | 111 | 2.59 | 2865 | 1029 | +0.5 % (-2.6 a +5.5) |
| mudanza 6 MiB/s: fork actual (cuenta neta) | 48 % | 73 % | 92 % | 82 / 108 / 120 | 21506 | 4.1 (2.8) | 80 | 5.51 | 2885 | 1028 | +0.9 % (-2.5 a +6.4) |
| mudanza 32 MiB/s: sin fork (3.1.3) | 75 % | 95 % | 100 % | 100 / 118 / 120 | 30285 | 0.0 (0.0) | 0 | 0.00 | 7996 | 889 | +0.0 % (+0.0 a +0.0) |
| mudanza 32 MiB/s: fork 3.0 (cuenta vieja) | 50 % | 77 % | 95 % | 86 / 108 / 120 | 23003 | 5.9 (5.1) | 111 | 2.78 | 4219 | 1037 | +0.2 % (-2.7 a +4.6) |
| mudanza 32 MiB/s: fork actual (cuenta neta) | 47 % | 74 % | 94 % | 82 / 105 / 120 | 21809 | 4.0 (2.8) | 79 | 5.64 | 4247 | 1037 | +0.5 % (-2.6 a +5.4) |
| el juego pide +150 MiB: sin fork (3.1.3) | 81 % | 97 % | 100 % | 103 / 120 / 120 | 32330 | 0.0 (0.0) | 0 | 0.00 | 5494 | 960 | +0.0 % (+0.0 a +0.0) |
| el juego pide +150 MiB: fork 3.0 (cuenta vieja) | 62 % | 83 % | 95 % | 95 / 116 / 120 | 26507 | 6.7 (6.0) | 111 | 2.14 | 2743 | 1066 | +0.3 % (-1.9 a +3.7) |
| el juego pide +150 MiB: fork actual (cuenta neta) | 58 % | 82 % | 95 % | 91 / 113 / 120 | 25047 | 5.4 (3.9) | 80 | 4.91 | 2758 | 1066 | +0.7 % (-1.8 a +4.6) |

### T8. Cuánto cambia si otra cosa (RT, streaming, reserva) hace que el juego pida menos (fps: solo por memoria)

|  | P30 | P60 | P120 | min ≥128 afuera p50/p90/p95 | MiB·min | squeezes (en vano) | s c/u | reclaims | MiB a RAM | al lado (media) | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| -150 MiB: sin fork (3.1.3) | 69 % | 94 % | 100 % | 99 / 118 / 120 | 28442 | 0.0 (0.0) | 0 | 0.01 | 7609 | 798 | +0.0 % (+0.0 a +0.0) |
| -150 MiB: fork 3.0 (cuenta vieja) | 39 % | 68 % | 88 % | 73 / 102 / 110 | 18189 | 4.6 (3.7) | 109 | 3.39 | 4770 | 983 | +0.5 % (-3.3 a +6.5) |
| -150 MiB: fork actual (cuenta neta) | 35 % | 64 % | 85 % | 69 / 101 / 109 | 17419 | 3.1 (1.9) | 76 | 5.56 | 4791 | 983 | +0.7 % (-3.2 a +7.1) |
| -300 MiB: sin fork (3.1.3) | 64 % | 92 % | 99 % | 97 / 116 / 119 | 26433 | 0.0 (0.0) | 0 | 0.04 | 8479 | 697 | +0.0 % (+0.0 a +0.0) |
| -300 MiB: fork 3.0 (cuenta vieja) | 28 % | 60 % | 84 % | 62 / 99 / 103 | 15013 | 3.7 (2.9) | 109 | 3.46 | 5856 | 918 | +0.4 % (-4.0 a +7.3) |
| -300 MiB: fork actual (cuenta neta) | 24 % | 55 % | 80 % | 56 / 99 / 103 | 14190 | 1.7 (0.9) | 74 | 5.75 | 5895 | 918 | +0.6 % (-3.9 a +7.9) |
| -450 MiB: sin fork (3.1.3) | 58 % | 89 % | 99 % | 94 / 114 / 117 | 24997 | 0.0 (0.0) | 0 | 0.05 | 8861 | 580 | +0.0 % (+0.0 a +0.0) |
| -450 MiB: fork 3.0 (cuenta vieja) | 20 % | 48 % | 76 % | 43 / 95 / 100 | 11768 | 2.6 (1.6) | 106 | 3.97 | 6767 | 837 | +0.4 % (-4.6 a +8.5) |
| -450 MiB: fork actual (cuenta neta) | 18 % | 44 % | 74 % | 41 / 95 / 100 | 11533 | 1.1 (0.5) | 75 | 5.24 | 6794 | 836 | +0.5 % (-4.6 a +8.7) |
| -600 MiB: sin fork (3.1.3) | 53 % | 83 % | 98 % | 90 / 111 / 116 | 23154 | 0.0 (0.0) | 0 | 0.09 | 8400 | 463 | +0.0 % (+0.0 a +0.0) |
| -600 MiB: fork 3.0 (cuenta vieja) | 15 % | 40 % | 69 % | 24 / 92 / 98 | 9615 | 1.4 (0.8) | 106 | 4.12 | 7743 | 739 | +0.3 % (-5.0 a +8.7) |
| -600 MiB: fork actual (cuenta neta) | 14 % | 36 % | 65 % | 25 / 92 / 98 | 9566 | 0.9 (0.4) | 74 | 4.62 | 7754 | 739 | +0.3 % (-5.0 a +8.8) |

### T9. Las sesiones sintéticas contra el log (sin fork, budget 6646)

| | log | sintéticas |
|---|---|---|
| margen p5/p50/p95 (MiB) | -483 / 75 / 205 | -505 / 93 / 220 |
| salto en 5 s p95/p99 (MiB) | +72 / +247 | +77 / +299 |
| tiempo sobre el budget | 11.4 % | 13.2 % |

### T10. La prueba de presión por adelantado: segundos desde que se sueltan 768 MiB hasta que afuera < 64 MiB (256 MiB sacados; budget 6646; 15 min)

| uso sin texturas de archivos (MiB) | sin fork | fork 3.0 (cuenta vieja) | fork actual (cuenta neta) | cualquiera, si el reclaim no alcanza lo sacado |
|---|---|---|---|---|
| 6150 | no vuelve | 97 s | 67 s | no vuelve |
| 6250 | no vuelve | 97 s | 67 s | no vuelve |
| 6350 | no vuelve | no vuelve | 67 s | no vuelve |
| 6450 | no vuelve | no vuelve | 67 s | no vuelve |
| 6550 | no vuelve | no vuelve | 67 s | no vuelve |
<!-- fin de las tablas -->

## Lectura

«fork 3.0» es la cuenta vieja con SQUEEZE 448; «fork actual» es 3.1: cuenta neta (`CLANCY_FORK_ROOM_NET`) y SQUEEZE 256.

- **El fork demora y acorta la degradación; no la elimina.** Con budget 6646 la probabilidad de una democión sostenida a los 30 min es 68 % sin fork,
  40 % con 3.0 y 34 % con 3.1; a los 60, 94, 80 y 71 %; a los 120 sigue siendo casi segura (100, 98 y 96 %). El tiempo afuera mediano: 99, 75 y 73 min.
- **La cuenta neta ayuda poco en promedio y mucho en un caso.** Si el reclaim alcanza todo lo que sale, el tiempo afuera mediano baja de 43 a 7 min;
  si no alcanza nada, no cambia nada (T7). Es la incógnita que resuelve la prueba de presión.
- **Casi todo lo hace el *track* (margen); el *squeeze*, poco.** Los squeezes por sesión bajan de 6,0 a 4,0 y los que terminan en vano, de 5,2 a 2,8:
  muchas veces ya no quedan texturas de archivos en la placa. Por eso SQUEEZE_MB, umbral y espera dan lo mismo en todo el rango.
- SQUEEZE 256 en vez de 448: mismo resultado, y el ciclo dura ~79 s en vez de ~108 (T5).
- La cuenta neta hace el doble de reclaims (2,5 → 5,4 por sesión de 2 h). Cada uno frena las colas un momento (hasta 2 s de tope): ese tirón **no** está
  en la columna de fps. Si molesta, `CLANCY_FORK_ROOM_NET=0`.
- El umbral 128–256 no se distingue por construcción: las demociones sostenidas del modelo son de 175 o 256 MiB. No es prueba de que dé igual.
- **T2 es el caso con suerte**: repite solo las demociones del log. Evitada la de 256 MiB, la escena de rayos pesada podría haber provocado otra;
  eso lo cuenta T3.
- **El fps promedio casi no cambia** (+0,7 % en T4, rango −2,5 a +5,9): lo ganado se paga en parte leyendo ~145 MiB más por el bus. La mejora está
  en los tramos degradados, no en el promedio.
- **Lo que más pesa es cuánto pide el juego** (T8): cada 150 MiB menos (rayos, streaming, reserva) bajan P60 con fork unos 8–11 puntos.
- Las probabilidades absolutas son más débiles que las comparaciones: la misma traza da 59 % de democión en 30 min, y la partida real aguantó 48.
  Con 7 % por momento en vez de 18 %, P30 sin fork baja a 46 %.

## Qué se aplicó de la recomendación (3.1)

| Parámetro | 3.0 | 3.1 | Por qué |
|---|---|---|---|
| MARGIN_MB | 300 | 300 (400 si se acepta más bus) | 200 → 400 baja P60 de 76 a 70 %; más de 400 no agrega nada |
| SQUEEZE_MB | 448 | **256** | mismo resultado, ciclo más corto |
| umbral, espera | 128, 15 s | igual | sin diferencia medible |
| cuenta del lugar | `uso + need` | **`uso − afuera + need`** | punto 3 de arriba |

La cuenta está en un solo lugar, `fork_room::on_card`, y la usan `Room::step`, el reclaim (`hooks.rs`) y `fetch_back` (`files_card.rs`) por
`fork_room::fits`. `fetch_back` sigue comparando con el room con margen (`budget − 300 − afuera`), no con el budget entero: por su cuenta es más prudente
que el squeeze, que es el que lo adelanta (`fetch_now`).

Sin tocar: `strayed::take_reclaim` gasta su minuto de descanso aunque después no haya lugar y no haga nada (INFERIDO del código; el modelo lo imita).

## Prueba de presión de 5 minutos (en la placa)

`render/fork_pressure.rs`, apagada por defecto. Toma memoria de la placa que nadie usa, con prioridad máxima, la mantiene y la suelta.

| Variable | Por defecto | |
|---|---|---|
| `CLANCY_FORK_TEST_PRESSURE_MB` | sin poner = apagada | MiB a tomar, de a 64 por segundo; máximo 2048 |
| `CLANCY_FORK_TEST_PRESSURE_AFTER_S` | 60 | segundos desde que se dibuja el mundo |
| `CLANCY_FORK_TEST_PRESSURE_HOLD_S` | 90 | cuánto se mantiene; máximo 600 |

1. En el launcher, *Soporte* > *Más variables* > «Variables de entorno»: `CLANCY_FORK_TEST_PRESSURE_MB=768` (con `;` delante si ya hay otra). Con `set`,
   `setx` o un .bat no llega al juego. Los 60 s cuentan desde que se dibuja el mundo; `;CLANCY_FORK_TEST_PRESSURE_AFTER_S=120` da más tiempo.
2. Entrá al mundo y quedate **quieto en el mismo lugar**, sin menús, unos 7 minutos (60 + 12 + 90 + 180 de límite + 60 de fps).
3. `python tools/leapfrog3/pressure_report.py ruta\native.log`

**PASA** si: Windows llegó a sacar ≥ 128 MiB, afuera volvió a < 64 MiB y se quedó ahí en ≤ 180 s desde que se soltó, la mediana de fps del minuto
siguiente es ≥ 95 % de la de los 45 s anteriores a la prueba, y no se perdió la placa. Si Windows no sacó nada, si ya había memoria afuera o si se
cerró antes, dice **NO CONCLUYENTE** (probar con 1024). Para comparar: una corrida igual con `CLANCY_FORK=0`.

Qué esperar (T10): en el estado típico de esa placa (~6400 MiB sin contar archivos) 3.0 **no debería pasar**, y 3.1 debería volver en ~70 s **si el
reclaim alcanza lo que salió**. Si no lo alcanza, no vuelve con ninguna versión.

Seguridad: heaps propios sin ningún recurso del juego; se sueltan al terminar, si no se puede crear uno, si la PC se queda sin RAM o si se pierde la
placa; al cerrar el juego los libera Windows. No se probó todavía en una placa: que el relleno sin usar desaloje lo nuestro es SUPUESTO (lo dice el log).

## Lo que esto no puede predecir

- Qué saca Windows (no se sabe qué son los 256 MiB) ni si el reclaim lo trae de vuelta.
- Otras partidas: todo sale de **una** sesión de 75 min de un jugador, con 6 demociones. Otras misiones, otra configuración u otro driver pueden diferir.
- Tirones, cuelgues, page faults, ni el costo de cada reclaim (frena las colas hasta 2 s; el modelo lo cuenta, pero no lo resta de los fps).
- Picos de menos de 5 s: el log solo los muestra si hubo un cuadro largo.
- Lo demás del fork (rayos, reserva, streaming): T8 solo dice cuánto valdría cada MiB que ahorren.
