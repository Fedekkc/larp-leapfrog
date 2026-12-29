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
- `fork_owner.rs` también se toma tal cual (hasta la marca `ENGINE:`). `fork_room_31.rs` es una copia congelada de la lógica de leapfrog3.1:
  las filas «3.0» y «3.1» salen de ella.
- **«PRUEBA 1»** es el código de hoy con sus valores por defecto (3.2: `track`, `release`, `owner`; sin squeeze y sin reclaims del fork; un test lo ata a
  `Settings::from_env`). **«PRUEBA 2»** es lo mismo con `CLANCY_FORK_SQUEEZE=1` y `CLANCY_FORK_RECLAIM=1` (lo que 3.1 + owner hacía sin pedirlo).
  Son las recetas de `LEAPFROG3-INSTALAR.md`. El modelo **no** tiene `CLANCY_FORK_BENCH_SHARED`, `CLANCY_FORK_COLD` ni `CLANCY_FORK_STREAM`: para él
  PRUEBA 2 son solo esos dos interruptores, y lo que esos otros ahorren de memoria entra, si acaso, por T8.
- Con `RECLAIM=0` el modelo hace lo que `fork_owner::fits`: el fork no pide reclaims, y el de upstream (que sí puede pedirse al terminar un
  `fetch_back`) corre solo si `uso + 384 ≤ budget`.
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
| Windows saca primero texturas de render muertas, tantas como haya con prioridad mínima | prioridad `MINIMUM` de `stale.rs` | INFERIDO; T11 lo prueba al revés. El log lo contradice en parte: ver `LEAPFROG3-OWNER.md` |
| Si las muertas bajan de lo que hay afuera, esas se usan de nuevo y faltan; el reclaim las alcanza | son texturas de render | INFERIDO |
| La mitad de las muertas puede dormir, 128 MiB por minuto, y ninguna despierta de golpe | `fork_sleep::suits` | SUPUESTO |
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
| sin fork (3.1.3) | 48.4 | 7744 | 26.3 | 0 (0) | 0 | 3733 | 899 |
| fork 3.0 (cuenta vieja) | nunca | 474 | 0.1 | 0 (0) | 0 | 2046 | 1042 |
| PRUEBA 1: 3.2 por defecto | nunca | 474 | 0.1 | 0 (0) | 0 | 2058 | 1042 |
| PRUEBA 2: 3.2 + RECLAIM + SQUEEZE | nunca | 474 | 0.1 | 0 (0) | 0 | 2058 | 1042 |

### T3. La misma traza (71 min), 1000 veces con la suerte de Windows al azar

|  | P30 | P60 | P120 | min ≥128 afuera p50/p90/p95 | MiB·min | squeezes (en vano) | s c/u | reclaims | MiB a RAM | al lado (media) | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| sin fork (3.1.3) | 59 % | 95 % | 97 % | 46 / 69 / 69 | 11796 | 0.0 (0.0) | 0 | 0.00 | 3733 | 899 | +0.0 % (+0.0 a +0.0) |
| fork 3.0 (cuenta vieja) | 36 % | 89 % | 91 % | 16 / 46 / 55 | 6416 | 3.5 (3.0) | 110 | 1.09 | 1773 | 1043 | +0.4 % (-2.6 a +5.2) |
| PRUEBA 1: 3.2 por defecto | 42 % | 91 % | 92 % | 21 / 46 / 55 | 8069 | 0.0 (0.0) | 0 | 0.17 | 1888 | 1043 | -0.3 % (-2.8 a +3.4) |
| PRUEBA 2: 3.2 + RECLAIM + SQUEEZE | 36 % | 89 % | 91 % | 16 / 46 / 55 | 5766 | 1.1 (0.9) | 83 | 2.82 | 1951 | 1043 | +0.8 % (-2.4 a +6.0) |

### T4. Monte Carlo: 1000 sesiones de 120 min, budget 6278/6646/7071 por tercios, semilla 3130047

|  | P30 | P60 | P120 | min ≥128 afuera p50/p90/p95 | MiB·min | squeezes (en vano) | s c/u | reclaims | MiB a RAM | al lado (media) | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| sin fork (3.1.3) | 76 % | 95 % | 100 % | 101 / 118 / 120 | 30577 | 0.0 (0.0) | 0 | 0.01 | 6777 | 888 | +0.0 % (+0.0 a +0.0) |
| fork 3.0 (cuenta vieja) | 52 % | 79 % | 94 % | 64 / 106 / 114 | 19580 | 6.0 (5.1) | 111 | 2.50 | 3839 | 1033 | +1.2 % (-2.3 a +7.0) |
| PRUEBA 1: 3.2 por defecto | 55 % | 80 % | 95 % | 88 / 111 / 120 | 23380 | 0.0 (0.0) | 0 | 0.60 | 4116 | 1025 | +0.2 % (-2.5 a +4.4) |
| PRUEBA 2: 3.2 + RECLAIM + SQUEEZE | 52 % | 80 % | 95 % | 49 / 99 / 109 | 15197 | 4.9 (3.5) | 80 | 5.44 | 4259 | 1023 | +2.5 % (-1.7 a +10.1) |
| budget 6278, sin fork (3.1.3) | 96 % | 100 % | 100 % | 104 / 120 / 120 | 37834 | 0.0 (0.0) | 0 | 0.00 | 2617 | 1084 | +0.0 % (+0.0 a +0.0) |
| budget 6278, fork 3.0 (cuenta vieja) | 95 % | 100 % | 100 % | 100 / 116 / 120 | 32972 | 10.1 (9.4) | 113 | 0.88 | 840 | 1098 | +1.1 % (+0.2 a +3.1) |
| budget 6278, PRUEBA 1: 3.2 por defecto | 96 % | 100 % | 100 % | 103 / 120 / 120 | 37489 | 0.0 (0.0) | 0 | 0.02 | 841 | 1098 | -0.1 % (-0.3 a +0.2) |
| budget 6278, PRUEBA 2: 3.2 + RECLAIM + SQUEEZE | 95 % | 100 % | 100 % | 69 / 110 / 118 | 23908 | 11.2 (8.7) | 82 | 4.44 | 851 | 1098 | +3.7 % (+1.1 a +9.5) |
| budget 6646, sin fork (3.1.3) | 68 % | 94 % | 100 % | 99 / 118 / 120 | 27539 | 0.0 (0.0) | 0 | 0.00 | 8438 | 969 | +0.0 % (+0.0 a +0.0) |
| budget 6646, fork 3.0 (cuenta vieja) | 43 % | 82 % | 99 % | 49 / 99 / 105 | 15775 | 6.5 (5.1) | 109 | 2.45 | 2489 | 1079 | +1.9 % (-1.4 a +7.8) |
| budget 6646, PRUEBA 1: 3.2 por defecto | 47 % | 86 % | 99 % | 86 / 104 / 120 | 22363 | 0.0 (0.0) | 0 | 0.16 | 2601 | 1078 | +0.1 % (-2.0 a +3.4) |
| budget 6646, PRUEBA 2: 3.2 + RECLAIM + SQUEEZE | 43 % | 83 % | 99 % | 31 / 94 / 104 | 12494 | 2.1 (1.3) | 80 | 7.43 | 2934 | 1077 | +2.8 % (-1.0 a +10.1) |
| budget 7071, sin fork (3.1.3) | 65 % | 93 % | 100 % | 98 / 116 / 118 | 26492 | 0.0 (0.0) | 0 | 0.01 | 9302 | 609 | +0.0 % (+0.0 a +0.0) |
| budget 7071, fork 3.0 (cuenta vieja) | 22 % | 54 % | 86 % | 18 / 88 / 98 | 9880 | 1.5 (1.0) | 109 | 4.18 | 8206 | 924 | +0.5 % (-5.6 a +10.5) |
| budget 7071, PRUEBA 1: 3.2 por defecto | 24 % | 56 % | 88 % | 27 / 91 / 98 | 10693 | 0.0 (0.0) | 0 | 1.67 | 8897 | 899 | +0.6 % (-5.2 a +9.9) |
| budget 7071, PRUEBA 2: 3.2 + RECLAIM + SQUEEZE | 23 % | 55 % | 87 % | 20 / 88 / 97 | 9612 | 1.3 (0.6) | 79 | 4.45 | 8993 | 895 | +0.9 % (-5.0 a +10.6) |

### T5a. PRUEBA 1 (por defecto: sin squeeze ni reclaim del fork): solo el margen

|  | P30 | P60 | P120 | min ≥128 afuera p50/p90/p95 | MiB·min | squeezes (en vano) | s c/u | reclaims | MiB a RAM | al lado (media) | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| MARGIN 0 | 76 % | 95 % | 100 % | 97 / 118 / 120 | 27061 | 0.0 (0.0) | 0 | 0.55 | 5657 | 931 | +0.5 % (-0.6 a +2.4) |
| MARGIN 200 | 58 % | 85 % | 97 % | 86 / 110 / 120 | 22915 | 0.0 (0.0) | 0 | 0.89 | 4613 | 995 | +0.7 % (-1.8 a +4.9) |
| MARGIN 250 | 57 % | 84 % | 97 % | 88 / 111 / 120 | 23174 | 0.0 (0.0) | 0 | 0.78 | 4342 | 1011 | +0.5 % (-2.2 a +4.7) |
| MARGIN 300 | 55 % | 80 % | 95 % | 88 / 111 / 120 | 23380 | 0.0 (0.0) | 0 | 0.60 | 4116 | 1025 | +0.2 % (-2.5 a +4.4) |
| MARGIN 350 | 54 % | 79 % | 95 % | 89 / 112 / 120 | 23497 | 0.0 (0.0) | 0 | 0.53 | 3836 | 1039 | -0.0 % (-2.9 a +4.3) |
| MARGIN 400 | 52 % | 77 % | 94 % | 88 / 112 / 120 | 23242 | 0.0 (0.0) | 0 | 0.43 | 3534 | 1052 | -0.1 % (-3.1 a +4.4) |
| MARGIN 500 | 51 % | 76 % | 94 % | 88 / 113 / 120 | 23535 | 0.0 (0.0) | 0 | 0.25 | 2787 | 1072 | -0.5 % (-3.6 a +4.1) |

### T5. Barrido con PRUEBA 2 (`CLANCY_FORK_SQUEEZE=1`, `CLANCY_FORK_RECLAIM=1`; un parámetro por vez; el resto: 300 / 256 / 128 / 15)

|  | P30 | P60 | P120 | min ≥128 afuera p50/p90/p95 | MiB·min | squeezes (en vano) | s c/u | reclaims | MiB a RAM | al lado (media) | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| MARGIN 200 | 56 % | 84 % | 97 % | 49 / 99 / 109 | 15659 | 4.9 (3.5) | 80 | 5.95 | 4803 | 991 | +2.8 % (-0.9 a +10.0) |
| MARGIN 250 | 55 % | 83 % | 97 % | 49 / 99 / 109 | 15517 | 4.9 (3.6) | 80 | 5.75 | 4521 | 1008 | +2.6 % (-1.3 a +10.0) |
| MARGIN 300 | 52 % | 80 % | 95 % | 49 / 99 / 109 | 15197 | 4.9 (3.5) | 80 | 5.44 | 4259 | 1023 | +2.5 % (-1.7 a +10.1) |
| MARGIN 350 | 51 % | 78 % | 94 % | 51 / 99 / 109 | 15193 | 4.9 (3.5) | 80 | 5.36 | 3967 | 1038 | +2.3 % (-2.0 a +10.0) |
| MARGIN 400 | 49 % | 76 % | 93 % | 50 / 99 / 109 | 14990 | 4.9 (3.5) | 80 | 5.15 | 3643 | 1051 | +2.1 % (-2.3 a +10.1) |
| MARGIN 500 | 48 % | 75 % | 93 % | 50 / 99 / 109 | 14938 | 4.9 (3.5) | 80 | 5.12 | 2893 | 1072 | +1.9 % (-2.8 a +10.1) |
| SQUEEZE 256 | 52 % | 80 % | 95 % | 49 / 99 / 109 | 15197 | 4.9 (3.5) | 80 | 5.44 | 4259 | 1023 | +2.5 % (-1.7 a +10.1) |
| SQUEEZE 384 | 52 % | 80 % | 95 % | 49 / 99 / 109 | 15179 | 4.6 (3.4) | 100 | 5.34 | 4256 | 1023 | +2.5 % (-1.7 a +10.1) |
| SQUEEZE 448 | 52 % | 80 % | 95 % | 49 / 99 / 109 | 15240 | 4.5 (3.3) | 109 | 5.31 | 4254 | 1023 | +2.5 % (-1.7 a +10.0) |
| SQUEEZE 640 | 52 % | 80 % | 95 % | 48 / 99 / 109 | 15328 | 4.4 (3.2) | 138 | 5.17 | 4246 | 1023 | +2.4 % (-1.7 a +10.0) |
| umbral 128 | 52 % | 80 % | 95 % | 49 / 99 / 109 | 15197 | 4.9 (3.5) | 80 | 5.44 | 4259 | 1023 | +2.5 % (-1.7 a +10.1) |
| umbral 192 | 54 % | 80 % | 95 % | 54 / 99 / 107 | 15626 | 3.4 (2.4) | 80 | 4.04 | 4215 | 1024 | +2.3 % (-1.7 a +9.7) |
| umbral 256 | 55 % | 80 % | 95 % | 55 / 99 / 109 | 15773 | 2.5 (1.7) | 80 | 3.62 | 4208 | 1024 | +2.3 % (-1.7 a +9.6) |
| espera 10 s | 52 % | 80 % | 95 % | 50 / 99 / 108 | 15155 | 5.1 (3.7) | 80 | 5.41 | 4260 | 1023 | +2.5 % (-1.7 a +10.1) |
| espera 15 s | 52 % | 80 % | 95 % | 49 / 99 / 109 | 15197 | 4.9 (3.5) | 80 | 5.44 | 4259 | 1023 | +2.5 % (-1.7 a +10.1) |
| espera 20 s | 52 % | 80 % | 95 % | 50 / 99 / 108 | 15212 | 4.8 (3.5) | 80 | 5.42 | 4259 | 1023 | +2.5 % (-1.7 a +10.1) |
| espera 30 s | 52 % | 80 % | 95 % | 49 / 99 / 109 | 15210 | 4.6 (3.4) | 81 | 5.42 | 4258 | 1023 | +2.5 % (-1.7 a +10.1) |
| MARGIN 0 | 71 % | 94 % | 100 % | 53 / 107 / 116 | 16917 | 5.0 (3.6) | 80 | 7.69 | 6278 | 914 | +3.5 % (+0.8 a +9.4) |

### T6. El mismo barrido con la cuenta vieja (`CLANCY_FORK_ROOM_NET=0`)

|  | P30 | P60 | P120 | min ≥128 afuera p50/p90/p95 | MiB·min | squeezes (en vano) | s c/u | reclaims | MiB a RAM | al lado (media) | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| MARGIN 200 | 57 % | 85 % | 97 % | 62 / 107 / 114 | 20321 | 5.4 (4.4) | 81 | 2.55 | 4713 | 992 | +1.5 % (-1.4 a +6.6) |
| MARGIN 250 | 56 % | 84 % | 97 % | 63 / 106 / 113 | 20252 | 5.3 (4.4) | 81 | 2.44 | 4449 | 1009 | +1.3 % (-1.8 a +6.6) |
| MARGIN 300 | 54 % | 80 % | 95 % | 63 / 107 / 114 | 19895 | 5.2 (4.4) | 81 | 2.20 | 4210 | 1023 | +1.2 % (-2.1 a +6.7) |
| MARGIN 350 | 52 % | 78 % | 94 % | 64 / 107 / 114 | 19922 | 5.2 (4.3) | 81 | 2.15 | 3926 | 1038 | +1.0 % (-2.5 a +6.7) |
| MARGIN 400 | 50 % | 76 % | 93 % | 63 / 107 / 114 | 19668 | 5.2 (4.3) | 81 | 2.01 | 3613 | 1051 | +0.8 % (-2.8 a +6.7) |
| MARGIN 500 | 50 % | 76 % | 93 % | 63 / 107 / 114 | 19603 | 5.2 (4.3) | 81 | 2.00 | 2881 | 1072 | +0.6 % (-3.2 a +6.7) |
| SQUEEZE 256 | 54 % | 80 % | 95 % | 63 / 107 / 114 | 19895 | 5.2 (4.4) | 81 | 2.20 | 4210 | 1023 | +1.2 % (-2.1 a +6.7) |
| SQUEEZE 384 | 54 % | 80 % | 95 % | 63 / 107 / 115 | 20076 | 5.0 (4.2) | 101 | 2.17 | 4208 | 1024 | +1.1 % (-2.2 a +6.6) |
| SQUEEZE 448 | 54 % | 80 % | 95 % | 64 / 107 / 115 | 20159 | 4.9 (4.1) | 111 | 2.13 | 4202 | 1024 | +1.1 % (-2.2 a +6.6) |
| SQUEEZE 640 | 54 % | 80 % | 95 % | 64 / 107 / 116 | 20327 | 4.8 (4.0) | 139 | 2.08 | 4185 | 1024 | +1.0 % (-2.2 a +6.4) |
| umbral 128 | 54 % | 80 % | 95 % | 63 / 107 / 114 | 19895 | 5.2 (4.4) | 81 | 2.20 | 4210 | 1023 | +1.2 % (-2.1 a +6.7) |
| umbral 192 | 55 % | 81 % | 95 % | 77 / 107 / 118 | 21505 | 4.7 (4.2) | 82 | 1.15 | 4095 | 1027 | +0.7 % (-2.4 a +5.7) |
| umbral 256 | 55 % | 81 % | 95 % | 80 / 110 / 120 | 22178 | 4.5 (4.0) | 82 | 1.00 | 4083 | 1027 | +0.5 % (-2.4 a +5.3) |
| espera 10 s | 54 % | 80 % | 95 % | 62 / 106 / 113 | 19930 | 5.3 (4.5) | 82 | 2.19 | 4206 | 1023 | +1.2 % (-2.1 a +6.7) |
| espera 15 s | 54 % | 80 % | 95 % | 63 / 107 / 114 | 19895 | 5.2 (4.4) | 81 | 2.20 | 4210 | 1023 | +1.2 % (-2.1 a +6.7) |
| espera 20 s | 54 % | 80 % | 95 % | 63 / 107 / 114 | 19770 | 5.2 (4.3) | 81 | 2.24 | 4216 | 1023 | +1.2 % (-2.1 a +6.8) |
| espera 30 s | 53 % | 80 % | 95 % | 62 / 107 / 114 | 19727 | 5.0 (4.2) | 82 | 2.25 | 4212 | 1023 | +1.2 % (-2.1 a +6.9) |
| MARGIN 0 | 74 % | 94 % | 100 % | 79 / 111 / 118 | 22864 | 5.5 (4.4) | 81 | 2.32 | 5932 | 920 | +1.8 % (+0.0 a +5.2) |

### T7. Sensibilidad a lo que se supone

|  | P30 | P60 | P120 | min ≥128 afuera p50/p90/p95 | MiB·min | squeezes (en vano) | s c/u | reclaims | MiB a RAM | al lado (media) | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| reclaim recupera 0 %: sin fork (3.1.3) | 76 % | 95 % | 100 % | 101 / 118 / 120 | 30593 | 0.0 (0.0) | 0 | 0.01 | 6777 | 888 | +0.0 % (+0.0 a +0.0) |
| reclaim recupera 0 %: fork 3.0 (cuenta vieja) | 55 % | 80 % | 95 % | 79 / 109 / 120 | 21233 | 5.8 (4.9) | 111 | 3.04 | 3689 | 1036 | +0.7 % (-2.6 a +5.9) |
| reclaim recupera 0 %: PRUEBA 1: 3.2 por defecto | 55 % | 81 % | 95 % | 91 / 113 / 120 | 24410 | 0.0 (0.0) | 0 | 0.60 | 4043 | 1028 | -0.1 % (-2.7 a +3.8) |
| reclaim recupera 0 %: PRUEBA 2: 3.2 + RECLAIM + SQUEEZE | 55 % | 81 % | 95 % | 63 / 107 / 116 | 17318 | 4.6 (3.3) | 80 | 6.23 | 4182 | 1026 | +1.8 % (-1.9 a +8.5) |
| reclaim recupera 100 %: sin fork (3.1.3) | 76 % | 95 % | 100 % | 101 / 118 / 120 | 30572 | 0.0 (0.0) | 0 | 0.01 | 6777 | 888 | +0.0 % (+0.0 a +0.0) |
| reclaim recupera 100 %: fork 3.0 (cuenta vieja) | 50 % | 78 % | 94 % | 29 / 102 / 105 | 17291 | 6.3 (5.4) | 110 | 1.87 | 4045 | 1029 | +1.8 % (-2.0 a +8.6) |
| reclaim recupera 100 %: PRUEBA 1: 3.2 por defecto | 54 % | 80 % | 95 % | 80 / 110 / 120 | 22077 | 0.0 (0.0) | 0 | 0.60 | 4189 | 1021 | +0.6 % (-2.3 a +5.2) |
| reclaim recupera 100 %: PRUEBA 2: 3.2 + RECLAIM + SQUEEZE | 49 % | 78 % | 94 % | 22 / 74 / 84 | 12520 | 5.3 (3.8) | 80 | 4.47 | 4353 | 1020 | +3.3 % (-1.3 a +12.1) |
| prob. sostenida 7 % (extremo 5 %): sin fork (3.1.3) | 46 % | 76 % | 94 % | 87 / 109 / 116 | 21599 | 0.0 (0.0) | 0 | 0.01 | 6777 | 888 | +0.0 % (+0.0 a +0.0) |
| prob. sostenida 7 % (extremo 5 %): fork 3.0 (cuenta vieja) | 32 % | 57 % | 81 % | 38 / 100 / 104 | 13683 | 4.5 (4.0) | 110 | 1.56 | 4097 | 1026 | +0.2 % (-2.5 a +4.5) |
| prob. sostenida 7 % (extremo 5 %): PRUEBA 1: 3.2 por defecto | 33 % | 58 % | 82 % | 67 / 102 / 108 | 16380 | 0.0 (0.0) | 0 | 0.28 | 4259 | 1021 | -0.4 % (-2.7 a +2.7) |
| prob. sostenida 7 % (extremo 5 %): PRUEBA 2: 3.2 + RECLAIM + SQUEEZE | 31 % | 57 % | 81 % | 27 / 92 / 99 | 10792 | 3.1 (2.4) | 81 | 2.71 | 4366 | 1020 | +1.1 % (-2.1 a +6.5) |
| prob. sostenida 36 % (extremo 95 %): sin fork (3.1.3) | 94 % | 100 % | 100 % | 108 / 120 / 120 | 39496 | 0.0 (0.0) | 0 | 0.01 | 6777 | 888 | +0.0 % (+0.0 a +0.0) |
| prob. sostenida 36 % (extremo 95 %): fork 3.0 (cuenta vieja) | 69 % | 93 % | 99 % | 78 / 111 / 120 | 25902 | 7.2 (6.0) | 111 | 3.51 | 3669 | 1039 | +1.8 % (-2.2 a +8.9) |
| prob. sostenida 36 % (extremo 95 %): PRUEBA 1: 3.2 por defecto | 72 % | 94 % | 99 % | 97 / 120 / 120 | 30529 | 0.0 (0.0) | 0 | 1.08 | 4003 | 1028 | +0.7 % (-2.4 a +5.6) |
| prob. sostenida 36 % (extremo 95 %): PRUEBA 2: 3.2 + RECLAIM + SQUEEZE | 70 % | 94 % | 99 % | 70 / 106 / 120 | 21492 | 6.1 (4.0) | 80 | 9.02 | 4157 | 1026 | +3.2 % (-1.5 a +12.0) |
| cuenta desde +0 MiB: sin fork (3.1.3) | 76 % | 95 % | 100 % | 102 / 118 / 120 | 29806 | 0.0 (0.0) | 0 | 0.00 | 6777 | 888 | +0.0 % (+0.0 a +0.0) |
| cuenta desde +0 MiB: fork 3.0 (cuenta vieja) | 52 % | 80 % | 95 % | 62 / 106 / 113 | 18725 | 5.8 (5.0) | 110 | 2.55 | 3845 | 1034 | +1.2 % (-2.3 a +7.2) |
| cuenta desde +0 MiB: PRUEBA 1: 3.2 por defecto | 54 % | 81 % | 96 % | 87 / 111 / 120 | 22511 | 0.0 (0.0) | 0 | 0.62 | 4096 | 1026 | +0.3 % (-2.5 a +4.6) |
| cuenta desde +0 MiB: PRUEBA 2: 3.2 + RECLAIM + SQUEEZE | 51 % | 80 % | 95 % | 41 / 98 / 106 | 14517 | 4.3 (3.2) | 80 | 5.22 | 4261 | 1024 | +2.5 % (-1.7 a +10.2) |
| cuenta desde +100 MiB: sin fork (3.1.3) | 76 % | 95 % | 100 % | 101 / 119 / 120 | 31252 | 0.0 (0.0) | 0 | 0.00 | 6777 | 888 | +0.0 % (+0.0 a +0.0) |
| cuenta desde +100 MiB: fork 3.0 (cuenta vieja) | 52 % | 79 % | 95 % | 63 / 106 / 116 | 20194 | 6.0 (5.1) | 110 | 2.45 | 3817 | 1034 | +1.1 % (-2.3 a +7.0) |
| cuenta desde +100 MiB: PRUEBA 1: 3.2 por defecto | 55 % | 81 % | 96 % | 89 / 115 / 120 | 24126 | 0.0 (0.0) | 0 | 0.61 | 4115 | 1025 | +0.2 % (-2.5 a +4.4) |
| cuenta desde +100 MiB: PRUEBA 2: 3.2 + RECLAIM + SQUEEZE | 52 % | 80 % | 95 % | 53 / 99 / 109 | 16004 | 5.1 (3.7) | 80 | 5.52 | 4259 | 1024 | +2.4 % (-1.7 a +9.9) |
| mudanza 6 MiB/s: sin fork (3.1.3) | 81 % | 97 % | 100 % | 103 / 119 / 120 | 31185 | 0.0 (0.0) | 0 | 0.06 | 5167 | 880 | +0.0 % (+0.0 a +0.0) |
| mudanza 6 MiB/s: fork 3.0 (cuenta vieja) | 54 % | 80 % | 95 % | 63 / 107 / 116 | 19581 | 6.0 (5.2) | 111 | 2.56 | 3005 | 1029 | +1.3 % (-2.3 a +7.5) |
| mudanza 6 MiB/s: PRUEBA 1: 3.2 por defecto | 56 % | 81 % | 95 % | 89 / 116 / 120 | 23527 | 0.0 (0.0) | 0 | 0.61 | 3219 | 1020 | +0.3 % (-2.5 a +4.8) |
| mudanza 6 MiB/s: PRUEBA 2: 3.2 + RECLAIM + SQUEEZE | 53 % | 80 % | 95 % | 51 / 100 / 113 | 15412 | 4.9 (3.5) | 81 | 5.53 | 3312 | 1018 | +2.6 % (-1.7 a +10.4) |
| mudanza 32 MiB/s: sin fork (3.1.3) | 75 % | 95 % | 100 % | 100 / 118 / 120 | 30290 | 0.0 (0.0) | 0 | 0.00 | 7996 | 889 | +0.0 % (+0.0 a +0.0) |
| mudanza 32 MiB/s: fork 3.0 (cuenta vieja) | 53 % | 82 % | 96 % | 64 / 105 / 113 | 19790 | 5.9 (5.1) | 110 | 2.68 | 4440 | 1036 | +1.0 % (-2.4 a +6.8) |
| mudanza 32 MiB/s: PRUEBA 1: 3.2 por defecto | 55 % | 83 % | 96 % | 88 / 111 / 120 | 23555 | 0.0 (0.0) | 0 | 0.69 | 4764 | 1028 | +0.1 % (-2.6 a +4.2) |
| mudanza 32 MiB/s: PRUEBA 2: 3.2 + RECLAIM + SQUEEZE | 52 % | 82 % | 96 % | 50 / 99 / 109 | 15454 | 4.9 (3.5) | 80 | 5.63 | 4953 | 1026 | +2.4 % (-1.7 a +9.8) |
| el juego pide +150 MiB: sin fork (3.1.3) | 81 % | 97 % | 100 % | 103 / 120 / 120 | 32316 | 0.0 (0.0) | 0 | 0.00 | 5494 | 960 | +0.0 % (+0.0 a +0.0) |
| el juego pide +150 MiB: fork 3.0 (cuenta vieja) | 64 % | 86 % | 97 % | 87 / 116 / 120 | 23814 | 6.8 (6.2) | 111 | 2.06 | 2785 | 1068 | +0.9 % (-1.7 a +5.4) |
| el juego pide +150 MiB: PRUEBA 1: 3.2 por defecto | 66 % | 86 % | 97 % | 96 / 117 / 120 | 26403 | 0.0 (0.0) | 0 | 0.53 | 3053 | 1065 | +0.3 % (-1.9 a +3.6) |
| el juego pide +150 MiB: PRUEBA 2: 3.2 + RECLAIM + SQUEEZE | 64 % | 86 % | 97 % | 54 / 105 / 115 | 17857 | 6.4 (5.1) | 81 | 5.04 | 3205 | 1063 | +2.7 % (-1.0 a +9.6) |

### T8. Cuánto cambia si otra cosa (RT, streaming, reserva) hace que el juego pida menos (fps: solo por memoria)

|  | P30 | P60 | P120 | min ≥128 afuera p50/p90/p95 | MiB·min | squeezes (en vano) | s c/u | reclaims | MiB a RAM | al lado (media) | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| -150 MiB: sin fork (3.1.3) | 69 % | 94 % | 100 % | 99 / 118 / 120 | 28410 | 0.0 (0.0) | 0 | 0.01 | 7609 | 798 | +0.0 % (+0.0 a +0.0) |
| -150 MiB: fork 3.0 (cuenta vieja) | 41 % | 72 % | 91 % | 46 / 99 / 104 | 15392 | 4.6 (3.8) | 109 | 3.21 | 4820 | 983 | +1.2 % (-3.0 a +8.3) |
| -150 MiB: PRUEBA 1: 3.2 por defecto | 44 % | 73 % | 92 % | 71 / 103 / 113 | 18824 | 0.0 (0.0) | 0 | 0.74 | 5000 | 972 | +0.4 % (-3.1 a +5.9) |
| -150 MiB: PRUEBA 2: 3.2 + RECLAIM + SQUEEZE | 41 % | 71 % | 91 % | 38 / 90 / 102 | 12547 | 3.1 (2.0) | 79 | 5.39 | 5173 | 971 | +2.1 % (-2.4 a +10.3) |
| -300 MiB: sin fork (3.1.3) | 64 % | 92 % | 99 % | 97 / 116 / 119 | 26230 | 0.0 (0.0) | 0 | 0.04 | 8479 | 697 | +0.0 % (+0.0 a +0.0) |
| -300 MiB: fork 3.0 (cuenta vieja) | 31 % | 64 % | 88 % | 35 / 96 / 102 | 12785 | 3.6 (2.8) | 109 | 3.29 | 5900 | 919 | +0.8 % (-3.9 a +8.5) |
| -300 MiB: PRUEBA 1: 3.2 por defecto | 34 % | 66 % | 89 % | 55 / 100 / 104 | 15126 | 0.0 (0.0) | 0 | 1.04 | 6242 | 904 | +0.3 % (-3.7 a +6.8) |
| -300 MiB: PRUEBA 2: 3.2 + RECLAIM + SQUEEZE | 31 % | 64 % | 88 % | 25 / 87 / 99 | 10590 | 1.6 (0.9) | 78 | 5.70 | 6390 | 903 | +1.6 % (-3.3 a +10.0) |
| -450 MiB: sin fork (3.1.3) | 58 % | 89 % | 99 % | 94 / 114 / 117 | 24773 | 0.0 (0.0) | 0 | 0.04 | 8861 | 580 | +0.0 % (+0.0 a +0.0) |
| -450 MiB: fork 3.0 (cuenta vieja) | 24 % | 56 % | 82 % | 20 / 87 / 96 | 9830 | 2.2 (1.3) | 105 | 4.05 | 6906 | 837 | +0.7 % (-4.5 a +9.3) |
| -450 MiB: PRUEBA 1: 3.2 por defecto | 26 % | 59 % | 85 % | 42 / 96 / 101 | 12610 | 0.0 (0.0) | 0 | 1.11 | 7144 | 819 | +0.2 % (-4.4 a +7.4) |
| -450 MiB: PRUEBA 2: 3.2 + RECLAIM + SQUEEZE | 25 % | 56 % | 84 % | 21 / 85 / 96 | 9461 | 1.0 (0.5) | 79 | 4.81 | 7311 | 816 | +1.1 % (-4.0 a +9.5) |
| -600 MiB: sin fork (3.1.3) | 53 % | 83 % | 98 % | 90 / 111 / 116 | 22873 | 0.0 (0.0) | 0 | 0.09 | 8400 | 463 | +0.0 % (+0.0 a +0.0) |
| -600 MiB: fork 3.0 (cuenta vieja) | 20 % | 48 % | 77 % | 13 / 85 / 95 | 8552 | 1.3 (0.7) | 106 | 3.88 | 7776 | 740 | +0.2 % (-5.0 a +8.6) |
| -600 MiB: PRUEBA 1: 3.2 por defecto | 20 % | 50 % | 80 % | 29 / 91 / 97 | 10188 | 0.0 (0.0) | 0 | 1.17 | 8015 | 722 | +0.0 % (-4.8 a +7.5) |
| -600 MiB: PRUEBA 2: 3.2 + RECLAIM + SQUEEZE | 20 % | 48 % | 77 % | 15 / 82 / 93 | 8424 | 0.8 (0.4) | 79 | 4.08 | 8155 | 717 | +0.5 % (-4.5 a +8.7) |

### T9. Las sesiones sintéticas contra el log (sin fork, budget 6646)

| | log | sintéticas |
|---|---|---|
| margen p5/p50/p95 (MiB) | -483 / 75 / 205 | -505 / 93 / 220 |
| salto en 5 s p95/p99 (MiB) | +72 / +247 | +77 / +299 |
| tiempo sobre el budget | 11.4 % | 13.2 % |

### T10a. La prueba de presión por adelantado, con 384 MiB: segundos desde que se sueltan hasta que afuera < 64 MiB (128 MiB sacados; budget 6646; 15 min)

| uso sin texturas de archivos (MiB) | sin fork | fork 3.0 (cuenta vieja) | PRUEBA 1 | PRUEBA 2 | cualquiera, si el reclaim no alcanza lo sacado |
|---|---|---|---|---|---|
| 6150 | no vuelve | no saca nada | no saca nada | no saca nada | no saca nada |
| 6250 | no vuelve | no saca nada | no saca nada | no saca nada | no saca nada |
| 6350 | no vuelve | 100 s | no vuelve | 140 s | no vuelve |
| 6450 | no vuelve | 100 s | no vuelve | 140 s | no vuelve |
| 6550 | no vuelve | no vuelve | no vuelve | 137 s | no vuelve |

### T10b. La prueba de presión por adelantado, con 768 MiB: segundos desde que se sueltan hasta que afuera < 64 MiB (256 MiB sacados; budget 6646; 15 min)

| uso sin texturas de archivos (MiB) | sin fork | fork 3.0 (cuenta vieja) | PRUEBA 1 | PRUEBA 2 | cualquiera, si el reclaim no alcanza lo sacado |
|---|---|---|---|---|---|
| 6150 | no vuelve | 97 s | 157 s | 137 s | no vuelve |
| 6250 | no vuelve | 97 s | 157 s | 137 s | no vuelve |
| 6350 | no vuelve | no vuelve | no vuelve | 137 s | no vuelve |
| 6450 | no vuelve | no vuelve | no vuelve | 137 s | no vuelve |
| 6550 | no vuelve | no vuelve | no vuelve | 137 s | no vuelve |

### T11. Un solo dueño y texturas que duermen: las sesiones de T4, según qué saca Windows primero y qué alcanza el reclaim

| | P30 | P60 | P120 | min ≥128 afuera p50/p90 | min ≥128 de lo que hace falta p50/p90 | MiB afuera que hacen falta (media) | MiB dormidos (media) | squeezes (en vano) | reclaims | MiB a RAM | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| primero las muertas, reclaim 50 %: sin fork (3.1.3) | 76 % | 95 % | 100 % | 101 / 118 | 98 / 117 | 195 | 0 | 0.0 (0.0) | 0.01 | 6777 | +0.0 % (+0.0 a +0.0) |
| primero las muertas, reclaim 50 %: 3.1 | 51 % | 79 % | 94 % | 51 / 99 | 14 / 96 | 69 | 0 | 5.3 (3.9) | 5.18 | 3888 | +2.3 % (-1.9 a +9.8) |
| primero las muertas, reclaim 50 %: PRUEBA 2 sin owner | 51 % | 79 % | 94 % | 51 / 99 | 13 / 96 | 70 | 0 | 5.2 (3.9) | 5.08 | 3891 | +2.2 % (-1.9 a +9.7) |
| primero las muertas, reclaim 50 %: PRUEBA 1 (3.2 por defecto) | 55 % | 80 % | 95 % | 88 / 111 | 80 / 110 | 137 | 0 | 0.0 (0.0) | 0.60 | 4116 | +0.2 % (-2.5 a +4.4) |
| primero las muertas, reclaim 50 %: PRUEBA 2 | 52 % | 80 % | 95 % | 49 / 99 | 10 / 95 | 66 | 0 | 4.9 (3.5) | 5.44 | 4259 | +2.5 % (-1.7 a +10.1) |
| primero las muertas, reclaim 50 %: PRUEBA 2 + sleep | 41 % | 68 % | 89 % | 45 / 100 | 36 / 100 | 85 | 121 | 3.6 (2.3) | 5.00 | 4717 | +2.1 % (-1.5 a +8.5) |
| primero las muertas, reclaim 100 %: sin fork (3.1.3) | 76 % | 95 % | 100 % | 101 / 118 | 98 / 117 | 195 | 0 | 0.0 (0.0) | 0.01 | 6777 | +0.0 % (+0.0 a +0.0) |
| primero las muertas, reclaim 100 %: 3.1 | 48 % | 77 % | 93 % | 20 / 79 | 5 / 53 | 45 | 0 | 6.0 (4.5) | 4.49 | 4108 | +3.1 % (-1.5 a +11.8) |
| primero las muertas, reclaim 100 %: PRUEBA 2 sin owner | 48 % | 77 % | 94 % | 20 / 80 | 5 / 56 | 46 | 0 | 5.9 (4.5) | 4.32 | 4106 | +3.0 % (-1.5 a +11.7) |
| primero las muertas, reclaim 100 %: PRUEBA 1 (3.2 por defecto) | 54 % | 80 % | 95 % | 80 / 110 | 73 / 108 | 126 | 0 | 0.0 (0.0) | 0.60 | 4189 | +0.6 % (-2.3 a +5.2) |
| primero las muertas, reclaim 100 %: PRUEBA 2 | 49 % | 78 % | 94 % | 22 / 74 | 5 / 45 | 41 | 0 | 5.3 (3.8) | 4.47 | 4353 | +3.3 % (-1.3 a +12.1) |
| primero las muertas, reclaim 100 %: PRUEBA 2 + sleep | 36 % | 62 % | 84 % | 6 / 46 | 5 / 35 | 33 | 121 | 4.8 (3.2) | 3.30 | 4990 | +3.9 % (-0.6 a +12.8) |
| ninguna muerta entre lo que sale, reclaim 50 %: sin fork (3.1.3) | 76 % | 95 % | 100 % | 101 / 118 | 101 / 118 | 255 | 0 | 0.0 (0.0) | 0.01 | 6777 | +0.0 % (+0.0 a +0.0) |
| ninguna muerta entre lo que sale, reclaim 50 %: 3.1 | 47 % | 73 % | 92 % | 82 / 105 | 82 / 105 | 178 | 0 | 4.0 (2.8) | 5.41 | 3724 | +0.7 % (-2.5 a +5.9) |
| ninguna muerta entre lo que sale, reclaim 50 %: PRUEBA 2 sin owner | 48 % | 73 % | 92 % | 82 / 105 | 82 / 105 | 178 | 0 | 4.1 (3.0) | 5.37 | 3744 | +0.7 % (-2.5 a +5.8) |
| ninguna muerta entre lo que sale, reclaim 50 %: PRUEBA 1 (3.2 por defecto) | 54 % | 80 % | 95 % | 90 / 111 | 90 / 111 | 200 | 0 | 0.0 (0.0) | 0.61 | 4045 | +0.1 % (-2.6 a +4.2) |
| ninguna muerta entre lo que sale, reclaim 50 %: PRUEBA 2 | 49 % | 75 % | 93 % | 82 / 106 | 82 / 106 | 178 | 0 | 3.3 (2.3) | 5.53 | 4102 | +0.8 % (-2.3 a +5.9) |
| ninguna muerta entre lo que sale, reclaim 50 %: PRUEBA 2 + sleep | 41 % | 67 % | 89 % | 70 / 103 | 70 / 103 | 150 | 121 | 2.8 (1.6) | 5.25 | 4599 | +1.9 % (-1.6 a +8.1) |
| ninguna muerta entre lo que sale, reclaim 100 %: sin fork (3.1.3) | 76 % | 95 % | 100 % | 101 / 118 | 101 / 118 | 255 | 0 | 0.0 (0.0) | 0.01 | 6777 | +0.0 % (+0.0 a +0.0) |
| ninguna muerta entre lo que sale, reclaim 100 %: 3.1 | 37 % | 58 % | 83 % | 7 / 82 | 7 / 82 | 77 | 0 | 7.0 (5.2) | 3.91 | 4471 | +4.1 % (-0.9 a +14.1) |
| ninguna muerta entre lo que sale, reclaim 100 %: PRUEBA 2 sin owner | 39 % | 60 % | 84 % | 7 / 85 | 7 / 85 | 80 | 0 | 6.9 (5.2) | 3.76 | 4474 | +4.1 % (-0.9 a +13.9) |
| ninguna muerta entre lo que sale, reclaim 100 %: PRUEBA 1 (3.2 por defecto) | 53 % | 79 % | 94 % | 82 / 109 | 82 / 109 | 173 | 0 | 0.0 (0.0) | 0.65 | 4249 | +1.0 % (-2.1 a +6.3) |
| ninguna muerta entre lo que sale, reclaim 100 %: PRUEBA 2 | 41 % | 64 % | 88 % | 7 / 83 | 7 / 83 | 77 | 0 | 4.8 (3.3) | 3.91 | 4492 | +4.1 % (-0.9 a +14.1) |
| ninguna muerta entre lo que sale, reclaim 100 %: PRUEBA 2 + sleep | 35 % | 60 % | 82 % | 6 / 64 | 6 / 64 | 53 | 121 | 4.9 (3.0) | 3.57 | 5007 | +5.2 % (-0.1 a +16.2) |
<!-- fin de las tablas -->

## Lectura

«fork 3.0» es la lógica de 3.1 con la cuenta vieja y SQUEEZE 448; «PRUEBA 1» y «PRUEBA 2» son el código de hoy (ver arriba). La 3.1 está en T11.
Las tablas cambiaron respecto de 3.1 porque el modelo ahora saca primero las texturas de render muertas (INFERIDO).

### PRUEBA 1 contra PRUEBA 2 (T4: 1000 sesiones de 2 h, los tres budgets)

Probabilidad de una democión sostenida (≥ 128 MiB afuera por ≥ 60 s) antes del minuto 30, 60 y 120:

| | P30 | P60 | P120 | min con ≥ 128 MiB afuera (p50) | reclaims por sesión | squeezes |
|---|---|---|---|---|---|---|
| sin fork (3.1.3) | 76 % | 95 % | 100 % | 101 | 0,01 | 0 |
| **PRUEBA 1** (3.2 por defecto) | **55 %** | **80 %** | **95 %** | 88 | 0,60 | 0 |
| **PRUEBA 2** (+ RECLAIM + SQUEEZE) | **52 %** | **80 %** | **95 %** | 49 | 5,44 | 4,9 |

- **La prevención es casi toda del margen (`track`), que está en las dos**: P30/P60/P120 son prácticamente iguales (55/80/95 contra 52/80/95).
- **Lo que PRUEBA 1 no hace es traer de vuelta**: una vez que salió algo, se queda afuera casi tanto como sin fork (88 min de mediana contra 101), porque
  el único reclaim que queda es el de upstream, con 384 MiB libres. PRUEBA 2 lo baja a 49 min, a cambio de ~5 reclaims y ~5 squeezes en 2 h, que son
  justo lo que nadie corrió todavía en una placa.
- En fps promedio el modelo da +0,2 % (−2,5 a +4,4) para PRUEBA 1 y +2,5 % (−1,7 a +10,1) para PRUEBA 2: dentro del error en los dos casos.
- T5a: en PRUEBA 1 el margen es la única perilla: 200 → 400 MiB baja P60 de 85 a 77 % y manda más texturas al lado.

### Lo demás

- **El fork demora y acorta la degradación; no la elimina.** Con budget 6646 la probabilidad de una democión sostenida a los 30 min es 68 % sin fork, 47 %
  con PRUEBA 1 y 43 % con PRUEBA 2; a los 60: 94, 86 y 83 %; a los 120 es casi segura (100, 99 y 99 %). El tiempo afuera mediano: 99, 86 y 31 min.
- **Lo que más se sabe que no se sabe es qué saca Windows.** Si son muertas, buena parte de lo de afuera no hace falta; si no, vale T11, abajo.
- **`owner` cambia poco; `sleep` baja P60 4–16 puntos** (T11 y `LEAPFROG3-OWNER.md`), con un caso en que empeora los minutos con algo necesario afuera.
- **Casi todo lo hace el *track* (margen); el *squeeze*, poco**: SQUEEZE_MB, umbral y espera dan lo mismo en todo el rango (T5).
- SQUEEZE 256 en vez de 448: mismo resultado, y el ciclo dura ~80 s en vez de ~109.
- Con PRUEBA 2 son ~5,4 reclaims por sesión de 2 h (0,6 con PRUEBA 1). Cada uno frena las colas un momento (hasta 2 s de tope): ese tirón **no** está en la columna de fps.
- El umbral 128–256 no se distingue por construcción: las demociones sostenidas del modelo son de 175 o 256 MiB. No es prueba de que dé igual.
- **T2 es el caso con suerte**: repite solo las demociones del log. Evitada la de 256 MiB, la escena de rayos pesada podría haber provocado otra;
  eso lo cuenta T3.
- **El fps promedio cambia poco** (PRUEBA 2: +2,5 % en T4, rango −1,7 a +10,1): lo ganado se paga en parte leyendo ~135 MiB más por el bus. La mejora está
  en los tramos degradados, no en el promedio.
- **Lo que más pesa es cuánto pide el juego** (T8): cada 150 MiB menos (rayos, streaming, reserva) bajan P60 con fork unos 7–9 puntos.
- Las probabilidades absolutas son más débiles que las comparaciones: la misma traza da 59 % de democión en 30 min, y la partida real aguantó 48.
  Con 7 % por momento en vez de 18 %, P30 sin fork baja a 46 %.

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

Sin tocar: `strayed::take_reclaim` gasta su minuto de descanso aunque después no haya lugar y no haga nada (INFERIDO del código; el modelo lo imita).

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

Qué esperar (T10a con 384, T10b con 768): en el estado típico de esa placa (~6400 MiB sin contar archivos) **PRUEBA 2** debería volver en ~140 s **si el
reclaim alcanza lo que salió**: espera a que el lugar dure y a la prueba del dueño. **PRUEBA 1 no debería pasar** ahí (no trae de vuelta: «no vuelve»), y 3.0
tampoco con 768. Si el reclaim no lo alcanza, o si lo que salió son texturas muertas, no vuelve con ninguna. Con 384 y la placa holgada (≤ 6250 MiB) el
modelo dice que Windows no saca nada: `NO CONCLUYENTE`, y ahí corresponde 768. Cuánto saca Windows con cada escalón (128 y 256 MiB en las tablas) es SUPUESTO.

Seguridad: heaps propios sin ningún recurso del juego; se sueltan al terminar, si no se puede crear uno, si la PC se queda sin RAM o si se pierde la
placa; al cerrar el juego los libera Windows. No se probó todavía en una placa: que el relleno sin usar desaloje lo nuestro es SUPUESTO (lo dice el log).

## Lo que esto no puede predecir

- Qué saca Windows (no se sabe qué son los 256 MiB) ni si el reclaim lo trae de vuelta.
- Otras partidas: todo sale de **una** sesión de 75 min de un jugador, con 6 demociones. Otras misiones, otra configuración u otro driver pueden diferir.
- Tirones, cuelgues, page faults, ni el costo de cada reclaim (frena las colas hasta 2 s; el modelo lo cuenta, pero no lo resta de los fps).
- Picos de menos de 5 s: el log solo los muestra si hubo un cuadro largo.
- Lo demás del fork (rayos, reserva, streaming): T8 solo dice cuánto valdría cada MiB que ahorren.
