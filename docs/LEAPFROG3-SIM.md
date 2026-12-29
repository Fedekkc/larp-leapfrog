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
- **El reclaim es el de upstream 3.1.6** (`strayed::take_reclaim_if_needed`, `Upstream::V316` en `model.rs`): corre solo, a lo sumo uno por minuto,
  con ≥ 128 MiB afuera y `uso + 128 ≤ budget`, o con ≥ 256 MiB afuera **sin pedir lugar**. Con el fork se le pasa lo que el fork cree que hace falta
  (`fork_room::believes` y `fork_owner`, como en `hooks.rs`); con `RECLAIM=1` el lugar es el del fork (`fork_room::fits`) en vez de los 128 MiB.
  Las filas «fork 3.0» y «3.1» y la T1 (el log es de 3.1.1) usan la regla vieja (`Upstream::V313`): solo si alguien lo pide al terminar un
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
| Cuándo corre el reclaim (3.1.6: solo; 128 MiB afuera con 128 de lugar, o 256 afuera) | `strayed.rs`, `hooks.rs` | INFERIDO del código (reescrito). Que solo toque las «hot» (escritas en los últimos 300 cuadros) no se modela aparte: es el 50 % de abajo |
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
| sin fork (3.1.6) | 48.4 | 4577 | 12.1 | 0 (0) | 9 | 3733 | 899 |
| fork 3.0 (cuenta vieja) | nunca | 474 | 0.1 | 0 (0) | 0 | 2046 | 1042 |
| PRUEBA 1: 3.2 por defecto | nunca | 474 | 0.1 | 0 (0) | 0 | 2058 | 1042 |
| PRUEBA 2: 3.2 + RECLAIM + SQUEEZE | nunca | 474 | 0.1 | 0 (0) | 0 | 2058 | 1042 |

### T3. La misma traza (71 min), 1000 veces con la suerte de Windows al azar

|  | P30 | P60 | P120 | min ≥128 afuera p50/p90/p95 | MiB·min | squeezes (en vano) | s c/u | reclaims | MiB a RAM | al lado (media) | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| sin fork (3.1.6) | 46 % | 91 % | 94 % | 15 / 55 / 69 | 6810 | 0.0 (0.0) | 0 | 12.88 | 3733 | 899 | +0.0 % (+0.0 a +0.0) |
| fork 3.0 (cuenta vieja) | 36 % | 89 % | 91 % | 16 / 46 / 55 | 6416 | 3.5 (3.0) | 110 | 1.09 | 1773 | 1043 | -1.8 % (-3.4 a -0.2) |
| PRUEBA 1: 3.2 por defecto | 36 % | 89 % | 91 % | 13 / 46 / 55 | 5338 | 0.0 (0.0) | 0 | 6.90 | 1959 | 1043 | -1.3 % (-3.2 a +1.0) |
| PRUEBA 2: 3.2 + RECLAIM + SQUEEZE | 36 % | 89 % | 91 % | 13 / 46 / 55 | 5308 | 1.0 (0.9) | 83 | 7.55 | 1959 | 1043 | -1.3 % (-3.2 a +1.0) |

### T4. Monte Carlo: 1000 sesiones de 120 min, budget 6278/6646/7071 por tercios, semilla 3130047

|  | P30 | P60 | P120 | min ≥128 afuera p50/p90/p95 | MiB·min | squeezes (en vano) | s c/u | reclaims | MiB a RAM | al lado (media) | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| sin fork (3.1.6) | 69 % | 93 % | 100 % | 49 / 106 / 116 | 15178 | 0.0 (0.0) | 0 | 37.48 | 6777 | 888 | +0.0 % (+0.0 a +0.0) |
| fork 3.0 (cuenta vieja) | 52 % | 79 % | 94 % | 64 / 106 / 114 | 19580 | 6.0 (5.1) | 111 | 2.50 | 3839 | 1033 | -3.1 % (-3.9 a -3.3) |
| PRUEBA 1: 3.2 por defecto | 51 % | 79 % | 94 % | 46 / 98 / 107 | 13706 | 0.0 (0.0) | 0 | 21.45 | 4261 | 1024 | -1.4 % (-3.1 a +0.5) |
| PRUEBA 2: 3.2 + RECLAIM + SQUEEZE | 51 % | 79 % | 94 % | 45 / 98 / 107 | 13639 | 5.4 (4.3) | 81 | 22.32 | 4259 | 1024 | -1.4 % (-3.1 a +0.5) |
| budget 6278, sin fork (3.1.6) | 93 % | 100 % | 100 % | 61 / 109 / 118 | 19349 | 0.0 (0.0) | 0 | 42.41 | 2617 | 1084 | +0.0 % (+0.0 a +0.0) |
| budget 6278, fork 3.0 (cuenta vieja) | 95 % | 100 % | 100 % | 100 / 116 / 120 | 32972 | 10.1 (9.4) | 113 | 0.88 | 840 | 1098 | -3.9 % (-1.8 a -8.8) |
| budget 6278, PRUEBA 1: 3.2 por defecto | 94 % | 100 % | 100 % | 63 / 110 / 118 | 19836 | 0.0 (0.0) | 0 | 31.08 | 851 | 1098 | -0.3 % (-0.4 a -0.4) |
| budget 6278, PRUEBA 2: 3.2 + RECLAIM + SQUEEZE | 94 % | 100 % | 100 % | 63 / 110 / 118 | 19747 | 13.1 (11.2) | 82 | 31.99 | 851 | 1098 | -0.3 % (-0.4 a -0.3) |
| budget 6646, sin fork (3.1.6) | 59 % | 92 % | 100 % | 32 / 106 / 116 | 12982 | 0.0 (0.0) | 0 | 31.45 | 8438 | 969 | +0.0 % (+0.0 a +0.0) |
| budget 6646, fork 3.0 (cuenta vieja) | 43 % | 82 % | 99 % | 49 / 99 / 105 | 15775 | 6.5 (5.1) | 109 | 2.45 | 2489 | 1079 | -2.1 % (-2.9 a -2.0) |
| budget 6646, PRUEBA 1: 3.2 por defecto | 43 % | 83 % | 99 % | 30 / 94 / 104 | 11893 | 0.0 (0.0) | 0 | 18.20 | 2944 | 1077 | -1.1 % (-2.4 a +0.5) |
| budget 6646, PRUEBA 2: 3.2 + RECLAIM + SQUEEZE | 43 % | 83 % | 99 % | 30 / 94 / 104 | 11848 | 2.0 (1.2) | 80 | 19.66 | 2945 | 1077 | -1.1 % (-2.4 a +0.5) |
| budget 7071, sin fork (3.1.6) | 55 % | 89 % | 99 % | 28 / 103 / 112 | 12389 | 0.0 (0.0) | 0 | 35.81 | 9302 | 609 | +0.0 % (+0.0 a +0.0) |
| budget 7071, fork 3.0 (cuenta vieja) | 22 % | 54 % | 86 % | 18 / 88 / 98 | 9880 | 1.5 (1.0) | 109 | 4.18 | 8206 | 924 | -3.3 % (-7.0 a +0.7) |
| budget 7071, PRUEBA 1: 3.2 por defecto | 22 % | 54 % | 86 % | 17 / 88 / 97 | 9399 | 0.0 (0.0) | 0 | 13.86 | 8982 | 896 | -2.9 % (-6.4 a +1.0) |
| budget 7071, PRUEBA 2: 3.2 + RECLAIM + SQUEEZE | 22 % | 53 % | 86 % | 17 / 88 / 97 | 9392 | 1.2 (0.6) | 80 | 13.94 | 8977 | 896 | -2.9 % (-6.4 a +1.0) |

### T5a. PRUEBA 1 (por defecto: sin squeeze ni reclaim del fork): solo el margen

|  | P30 | P60 | P120 | min ≥128 afuera p50/p90/p95 | MiB·min | squeezes (en vano) | s c/u | reclaims | MiB a RAM | al lado (media) | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| MARGIN 0 | 70 % | 94 % | 100 % | 50 / 107 / 116 | 15538 | 0.0 (0.0) | 0 | 26.84 | 6297 | 914 | -0.4 % (-0.6 a -0.2) |
| MARGIN 200 | 56 % | 84 % | 97 % | 46 / 99 / 109 | 14132 | 0.0 (0.0) | 0 | 22.11 | 4816 | 992 | -1.0 % (-2.4 a +0.4) |
| MARGIN 250 | 54 % | 83 % | 97 % | 46 / 98 / 107 | 14019 | 0.0 (0.0) | 0 | 21.70 | 4521 | 1009 | -1.2 % (-2.7 a +0.4) |
| MARGIN 300 | 51 % | 79 % | 94 % | 46 / 98 / 107 | 13706 | 0.0 (0.0) | 0 | 21.45 | 4261 | 1024 | -1.4 % (-3.1 a +0.5) |
| MARGIN 350 | 50 % | 78 % | 94 % | 47 / 98 / 107 | 13671 | 0.0 (0.0) | 0 | 21.41 | 3965 | 1038 | -1.6 % (-3.4 a +0.5) |
| MARGIN 400 | 48 % | 75 % | 93 % | 47 / 98 / 107 | 13468 | 0.0 (0.0) | 0 | 20.98 | 3636 | 1051 | -1.7 % (-3.7 a +0.5) |
| MARGIN 500 | 48 % | 74 % | 93 % | 47 / 98 / 107 | 13413 | 0.0 (0.0) | 0 | 21.02 | 2882 | 1072 | -1.9 % (-4.2 a +0.5) |

### T5. Barrido con PRUEBA 2 (`CLANCY_FORK_SQUEEZE=1`, `CLANCY_FORK_RECLAIM=1`; un parámetro por vez; el resto: 300 / 256 / 128 / 15)

|  | P30 | P60 | P120 | min ≥128 afuera p50/p90/p95 | MiB·min | squeezes (en vano) | s c/u | reclaims | MiB a RAM | al lado (media) | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| MARGIN 200 | 55 % | 84 % | 97 % | 45 / 99 / 109 | 14081 | 5.4 (4.3) | 81 | 23.00 | 4813 | 992 | -1.0 % (-2.3 a +0.4) |
| MARGIN 250 | 54 % | 83 % | 97 % | 46 / 98 / 107 | 13959 | 5.4 (4.3) | 81 | 22.58 | 4522 | 1009 | -1.2 % (-2.7 a +0.5) |
| MARGIN 300 | 51 % | 79 % | 94 % | 45 / 98 / 107 | 13639 | 5.4 (4.3) | 81 | 22.32 | 4259 | 1024 | -1.4 % (-3.1 a +0.5) |
| MARGIN 350 | 50 % | 78 % | 94 % | 46 / 98 / 107 | 13626 | 5.4 (4.3) | 81 | 22.29 | 3964 | 1038 | -1.5 % (-3.4 a +0.5) |
| MARGIN 400 | 48 % | 75 % | 93 % | 46 / 98 / 107 | 13427 | 5.4 (4.3) | 81 | 21.84 | 3634 | 1051 | -1.7 % (-3.7 a +0.5) |
| MARGIN 500 | 48 % | 74 % | 92 % | 46 / 98 / 107 | 13368 | 5.4 (4.3) | 81 | 21.88 | 2880 | 1072 | -1.9 % (-4.1 a +0.5) |
| SQUEEZE 256 | 51 % | 79 % | 94 % | 45 / 98 / 107 | 13639 | 5.4 (4.3) | 81 | 22.32 | 4259 | 1024 | -1.4 % (-3.1 a +0.5) |
| SQUEEZE 384 | 51 % | 79 % | 94 % | 45 / 98 / 107 | 13641 | 5.2 (4.1) | 100 | 22.32 | 4257 | 1024 | -1.4 % (-3.1 a +0.5) |
| SQUEEZE 448 | 51 % | 79 % | 94 % | 45 / 98 / 107 | 13640 | 5.1 (4.0) | 109 | 22.32 | 4255 | 1024 | -1.4 % (-3.1 a +0.5) |
| SQUEEZE 640 | 51 % | 79 % | 94 % | 45 / 98 / 107 | 13624 | 4.9 (3.9) | 138 | 22.27 | 4248 | 1024 | -1.4 % (-3.1 a +0.5) |
| umbral 128 | 51 % | 79 % | 94 % | 45 / 98 / 107 | 13639 | 5.4 (4.3) | 81 | 22.32 | 4259 | 1024 | -1.4 % (-3.1 a +0.5) |
| umbral 192 | 51 % | 79 % | 94 % | 45 / 98 / 107 | 13639 | 3.9 (3.1) | 81 | 22.32 | 4261 | 1024 | -1.4 % (-3.1 a +0.5) |
| umbral 256 | 51 % | 79 % | 94 % | 45 / 98 / 107 | 13639 | 2.1 (1.6) | 81 | 22.32 | 4262 | 1024 | -1.4 % (-3.1 a +0.5) |
| espera 10 s | 51 % | 79 % | 94 % | 45 / 98 / 107 | 13639 | 5.6 (4.4) | 81 | 22.32 | 4259 | 1024 | -1.4 % (-3.1 a +0.5) |
| espera 15 s | 51 % | 79 % | 94 % | 45 / 98 / 107 | 13639 | 5.4 (4.3) | 81 | 22.32 | 4259 | 1024 | -1.4 % (-3.1 a +0.5) |
| espera 20 s | 51 % | 79 % | 94 % | 45 / 98 / 107 | 13639 | 5.3 (4.3) | 81 | 22.32 | 4259 | 1024 | -1.4 % (-3.1 a +0.5) |
| espera 30 s | 51 % | 79 % | 94 % | 45 / 98 / 107 | 13639 | 5.1 (4.1) | 81 | 22.32 | 4259 | 1024 | -1.4 % (-3.1 a +0.5) |
| MARGIN 0 | 70 % | 94 % | 100 % | 50 / 107 / 116 | 15479 | 5.5 (4.3) | 80 | 27.93 | 6281 | 913 | -0.4 % (-0.6 a -0.1) |

### T6. El mismo barrido con la cuenta vieja (`CLANCY_FORK_ROOM_NET=0`)

|  | P30 | P60 | P120 | min ≥128 afuera p50/p90/p95 | MiB·min | squeezes (en vano) | s c/u | reclaims | MiB a RAM | al lado (media) | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| MARGIN 200 | 56 % | 84 % | 97 % | 46 / 99 / 109 | 14324 | 6.5 (5.6) | 82 | 18.85 | 4801 | 992 | -1.1 % (-2.4 a +0.3) |
| MARGIN 250 | 55 % | 83 % | 97 % | 47 / 99 / 107 | 14210 | 6.5 (5.6) | 82 | 18.64 | 4508 | 1009 | -1.3 % (-2.8 a +0.3) |
| MARGIN 300 | 52 % | 80 % | 94 % | 47 / 98 / 107 | 13887 | 6.4 (5.6) | 82 | 18.53 | 4252 | 1024 | -1.4 % (-3.1 a +0.4) |
| MARGIN 350 | 51 % | 78 % | 94 % | 48 / 99 / 107 | 13882 | 6.4 (5.6) | 82 | 18.59 | 3955 | 1039 | -1.6 % (-3.4 a +0.3) |
| MARGIN 400 | 49 % | 76 % | 93 % | 47 / 98 / 107 | 13643 | 6.4 (5.6) | 82 | 18.24 | 3630 | 1051 | -1.8 % (-3.7 a +0.4) |
| MARGIN 500 | 49 % | 75 % | 93 % | 47 / 98 / 107 | 13585 | 6.4 (5.6) | 82 | 18.27 | 2878 | 1072 | -2.0 % (-4.2 a +0.4) |
| SQUEEZE 256 | 52 % | 80 % | 94 % | 47 / 98 / 107 | 13887 | 6.4 (5.6) | 82 | 18.53 | 4252 | 1024 | -1.4 % (-3.1 a +0.4) |
| SQUEEZE 384 | 52 % | 80 % | 94 % | 47 / 98 / 107 | 13887 | 6.2 (5.3) | 101 | 18.53 | 4248 | 1024 | -1.4 % (-3.1 a +0.4) |
| SQUEEZE 448 | 52 % | 80 % | 94 % | 47 / 98 / 107 | 13886 | 6.0 (5.2) | 111 | 18.53 | 4247 | 1024 | -1.4 % (-3.1 a +0.4) |
| SQUEEZE 640 | 52 % | 80 % | 94 % | 47 / 98 / 107 | 13873 | 5.7 (5.0) | 139 | 18.51 | 4237 | 1024 | -1.4 % (-3.1 a +0.4) |
| umbral 128 | 52 % | 80 % | 94 % | 47 / 98 / 107 | 13887 | 6.4 (5.6) | 82 | 18.53 | 4252 | 1024 | -1.4 % (-3.1 a +0.4) |
| umbral 192 | 52 % | 80 % | 94 % | 47 / 98 / 107 | 13887 | 4.6 (4.1) | 82 | 18.53 | 4256 | 1024 | -1.4 % (-3.1 a +0.4) |
| umbral 256 | 52 % | 80 % | 94 % | 47 / 98 / 107 | 13887 | 2.5 (2.3) | 82 | 18.53 | 4257 | 1024 | -1.4 % (-3.1 a +0.4) |
| espera 10 s | 52 % | 80 % | 94 % | 47 / 98 / 107 | 13887 | 6.6 (5.7) | 82 | 18.53 | 4253 | 1024 | -1.4 % (-3.1 a +0.4) |
| espera 15 s | 52 % | 80 % | 94 % | 47 / 98 / 107 | 13887 | 6.4 (5.6) | 82 | 18.53 | 4252 | 1024 | -1.4 % (-3.1 a +0.4) |
| espera 20 s | 52 % | 80 % | 94 % | 47 / 98 / 107 | 13887 | 6.3 (5.5) | 82 | 18.53 | 4252 | 1024 | -1.4 % (-3.1 a +0.4) |
| espera 30 s | 52 % | 80 % | 94 % | 47 / 98 / 107 | 13887 | 6.1 (5.3) | 82 | 18.53 | 4252 | 1024 | -1.4 % (-3.1 a +0.4) |
| MARGIN 0 | 72 % | 94 % | 100 % | 51 / 107 / 116 | 15836 | 6.8 (5.7) | 80 | 20.91 | 6278 | 915 | -0.5 % (-0.7 a -0.4) |

### T7. Sensibilidad a lo que se supone

|  | P30 | P60 | P120 | min ≥128 afuera p50/p90/p95 | MiB·min | squeezes (en vano) | s c/u | reclaims | MiB a RAM | al lado (media) | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| reclaim recupera 0 %: sin fork (3.1.6) | 76 % | 95 % | 100 % | 63 / 115 / 118 | 18142 | 0.0 (0.0) | 0 | 48.17 | 6777 | 888 | +0.0 % (+0.0 a +0.0) |
| reclaim recupera 0 %: fork 3.0 (cuenta vieja) | 55 % | 80 % | 95 % | 79 / 109 / 120 | 21233 | 5.8 (4.9) | 111 | 3.04 | 3689 | 1036 | -2.6 % (-3.8 a -2.2) |
| reclaim recupera 0 %: PRUEBA 1: 3.2 por defecto | 55 % | 81 % | 95 % | 61 / 107 / 116 | 16288 | 0.0 (0.0) | 0 | 25.77 | 4199 | 1026 | -1.2 % (-3.0 a +0.9) |
| reclaim recupera 0 %: PRUEBA 2: 3.2 + RECLAIM + SQUEEZE | 55 % | 81 % | 95 % | 60 / 107 / 116 | 16250 | 5.2 (4.0) | 80 | 26.77 | 4196 | 1026 | -1.2 % (-3.0 a +1.0) |
| reclaim recupera 100 %: sin fork (3.1.6) | 61 % | 91 % | 99 % | 24 / 56 / 61 | 10424 | 0.0 (0.0) | 0 | 20.41 | 6777 | 888 | +0.0 % (+0.0 a +0.0) |
| reclaim recupera 100 %: fork 3.0 (cuenta vieja) | 50 % | 78 % | 94 % | 29 / 102 / 105 | 17291 | 6.3 (5.4) | 110 | 1.87 | 4045 | 1029 | -3.9 % (-4.1 a -5.3) |
| reclaim recupera 100 %: PRUEBA 1: 3.2 por defecto | 48 % | 77 % | 94 % | 20 / 58 / 64 | 9776 | 0.0 (0.0) | 0 | 13.37 | 4344 | 1021 | -1.6 % (-3.1 a -0.2) |
| reclaim recupera 100 %: PRUEBA 2: 3.2 + RECLAIM + SQUEEZE | 48 % | 77 % | 93 % | 20 / 57 / 62 | 9699 | 5.8 (4.8) | 80 | 13.80 | 4341 | 1021 | -1.6 % (-3.1 a -0.2) |
| prob. sostenida 7 % (extremo 5 %): sin fork (3.1.6) | 41 % | 72 % | 91 % | 25 / 89 / 104 | 10141 | 0.0 (0.0) | 0 | 20.46 | 6777 | 888 | +0.0 % (+0.0 a +0.0) |
| prob. sostenida 7 % (extremo 5 %): fork 3.0 (cuenta vieja) | 32 % | 57 % | 81 % | 38 / 100 / 104 | 13683 | 4.5 (4.0) | 110 | 1.56 | 4097 | 1026 | -2.8 % (-3.7 a -2.9) |
| prob. sostenida 7 % (extremo 5 %): PRUEBA 1: 3.2 por defecto | 31 % | 57 % | 81 % | 24 / 79 / 97 | 9018 | 0.0 (0.0) | 0 | 9.87 | 4367 | 1020 | -1.5 % (-3.0 a +0.1) |
| prob. sostenida 7 % (extremo 5 %): PRUEBA 2: 3.2 + RECLAIM + SQUEEZE | 31 % | 57 % | 81 % | 23 / 79 / 97 | 8949 | 3.0 (2.5) | 81 | 10.27 | 4368 | 1020 | -1.5 % (-3.0 a +0.1) |
| prob. sostenida 36 % (extremo 95 %): sin fork (3.1.6) | 91 % | 100 % | 100 % | 76 / 116 / 120 | 21691 | 0.0 (0.0) | 0 | 59.79 | 6777 | 888 | +0.0 % (+0.0 a +0.0) |
| prob. sostenida 36 % (extremo 95 %): fork 3.0 (cuenta vieja) | 69 % | 93 % | 99 % | 78 / 111 / 120 | 25902 | 7.2 (6.0) | 111 | 3.51 | 3669 | 1039 | -3.0 % (-4.0 a -3.1) |
| prob. sostenida 36 % (extremo 95 %): PRUEBA 1: 3.2 por defecto | 69 % | 94 % | 99 % | 68 / 106 / 120 | 19463 | 0.0 (0.0) | 0 | 37.41 | 4164 | 1027 | -1.2 % (-3.1 a +1.0) |
| prob. sostenida 36 % (extremo 95 %): PRUEBA 2: 3.2 + RECLAIM + SQUEEZE | 69 % | 94 % | 99 % | 67 / 106 / 120 | 19466 | 6.6 (4.8) | 81 | 38.68 | 4162 | 1027 | -1.2 % (-3.1 a +1.0) |
| cuenta desde +0 MiB: sin fork (3.1.6) | 70 % | 93 % | 100 % | 41 / 105 / 115 | 13959 | 0.0 (0.0) | 0 | 33.19 | 6777 | 888 | +0.0 % (+0.0 a +0.0) |
| cuenta desde +0 MiB: fork 3.0 (cuenta vieja) | 52 % | 80 % | 95 % | 62 / 106 / 113 | 18725 | 5.8 (5.0) | 110 | 2.55 | 3845 | 1034 | -3.1 % (-3.9 a -3.4) |
| cuenta desde +0 MiB: PRUEBA 1: 3.2 por defecto | 51 % | 80 % | 95 % | 40 / 94 / 105 | 12870 | 0.0 (0.0) | 0 | 17.89 | 4264 | 1024 | -1.4 % (-3.1 a +0.4) |
| cuenta desde +0 MiB: PRUEBA 2: 3.2 + RECLAIM + SQUEEZE | 51 % | 80 % | 95 % | 40 / 94 / 105 | 12832 | 4.7 (3.7) | 80 | 18.69 | 4263 | 1024 | -1.4 % (-3.1 a +0.4) |
| cuenta desde +100 MiB: sin fork (3.1.6) | 69 % | 92 % | 100 % | 53 / 109 / 117 | 15894 | 0.0 (0.0) | 0 | 40.42 | 6777 | 888 | +0.0 % (+0.0 a +0.0) |
| cuenta desde +100 MiB: fork 3.0 (cuenta vieja) | 52 % | 79 % | 95 % | 63 / 106 / 116 | 20194 | 6.0 (5.1) | 110 | 2.45 | 3817 | 1034 | -3.1 % (-3.9 a -3.3) |
| cuenta desde +100 MiB: PRUEBA 1: 3.2 por defecto | 52 % | 79 % | 95 % | 52 / 98 / 109 | 14387 | 0.0 (0.0) | 0 | 23.74 | 4257 | 1024 | -1.4 % (-3.1 a +0.5) |
| cuenta desde +100 MiB: PRUEBA 2: 3.2 + RECLAIM + SQUEEZE | 51 % | 79 % | 95 % | 52 / 98 / 109 | 14375 | 5.8 (4.6) | 81 | 24.55 | 4256 | 1024 | -1.4 % (-3.1 a +0.5) |
| mudanza 6 MiB/s: sin fork (3.1.6) | 74 % | 95 % | 100 % | 48 / 107 / 116 | 15185 | 0.0 (0.0) | 0 | 36.43 | 5167 | 880 | +0.0 % (+0.0 a +0.0) |
| mudanza 6 MiB/s: fork 3.0 (cuenta vieja) | 54 % | 80 % | 95 % | 63 / 107 / 116 | 19581 | 6.0 (5.2) | 111 | 2.56 | 3005 | 1029 | -3.1 % (-3.9 a -3.3) |
| mudanza 6 MiB/s: PRUEBA 1: 3.2 por defecto | 53 % | 80 % | 95 % | 47 / 99 / 112 | 13867 | 0.0 (0.0) | 0 | 21.93 | 3317 | 1019 | -1.4 % (-3.1 a +0.4) |
| mudanza 6 MiB/s: PRUEBA 2: 3.2 + RECLAIM + SQUEEZE | 52 % | 80 % | 95 % | 46 / 99 / 112 | 13810 | 5.3 (4.3) | 81 | 22.79 | 3315 | 1019 | -1.4 % (-3.1 a +0.5) |
| mudanza 32 MiB/s: sin fork (3.1.6) | 68 % | 92 % | 100 % | 49 / 106 / 116 | 15076 | 0.0 (0.0) | 0 | 37.32 | 7996 | 889 | +0.0 % (+0.0 a +0.0) |
| mudanza 32 MiB/s: fork 3.0 (cuenta vieja) | 53 % | 82 % | 96 % | 64 / 105 / 113 | 19790 | 5.9 (5.1) | 110 | 2.68 | 4440 | 1036 | -3.1 % (-3.9 a -3.4) |
| mudanza 32 MiB/s: PRUEBA 1: 3.2 por defecto | 52 % | 82 % | 96 % | 46 / 98 / 107 | 13966 | 0.0 (0.0) | 0 | 21.58 | 4951 | 1026 | -1.4 % (-3.1 a +0.4) |
| mudanza 32 MiB/s: PRUEBA 2: 3.2 + RECLAIM + SQUEEZE | 52 % | 82 % | 96 % | 46 / 98 / 107 | 13921 | 5.3 (4.3) | 81 | 22.46 | 4949 | 1026 | -1.4 % (-3.1 a +0.4) |
| el juego pide +150 MiB: sin fork (3.1.6) | 76 % | 96 % | 100 % | 53 / 110 / 117 | 16136 | 0.0 (0.0) | 0 | 37.08 | 5494 | 960 | +0.0 % (+0.0 a +0.0) |
| el juego pide +150 MiB: fork 3.0 (cuenta vieja) | 64 % | 86 % | 97 % | 87 / 116 / 120 | 23814 | 6.8 (6.2) | 111 | 2.06 | 2785 | 1068 | -3.5 % (-3.3 a -5.3) |
| el juego pide +150 MiB: PRUEBA 1: 3.2 por defecto | 64 % | 86 % | 97 % | 51 / 102 / 113 | 15121 | 0.0 (0.0) | 0 | 22.02 | 3206 | 1064 | -1.1 % (-2.3 a +0.3) |
| el juego pide +150 MiB: PRUEBA 2: 3.2 + RECLAIM + SQUEEZE | 64 % | 86 % | 97 % | 51 / 101 / 113 | 15047 | 7.1 (6.0) | 81 | 24.11 | 3202 | 1064 | -1.0 % (-2.3 a +0.4) |

### T8. Cuánto cambia si otra cosa (RT, streaming, reserva) hace que el juego pida menos (fps: solo por memoria)

|  | P30 | P60 | P120 | min ≥128 afuera p50/p90/p95 | MiB·min | squeezes (en vano) | s c/u | reclaims | MiB a RAM | al lado (media) | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| -150 MiB: sin fork (3.1.6) | 62 % | 91 % | 99 % | 40 / 105 / 114 | 13675 | 0.0 (0.0) | 0 | 34.80 | 7609 | 798 | +0.0 % (+0.0 a +0.0) |
| -150 MiB: fork 3.0 (cuenta vieja) | 41 % | 72 % | 91 % | 46 / 99 / 104 | 15392 | 4.6 (3.8) | 109 | 3.21 | 4820 | 983 | -2.8 % (-4.5 a -1.7) |
| -150 MiB: PRUEBA 1: 3.2 por defecto | 40 % | 71 % | 91 % | 36 / 89 / 102 | 11731 | 0.0 (0.0) | 0 | 17.12 | 5171 | 971 | -1.7 % (-3.8 a +0.7) |
| -150 MiB: PRUEBA 2: 3.2 + RECLAIM + SQUEEZE | 40 % | 71 % | 90 % | 35 / 90 / 102 | 11638 | 3.2 (2.2) | 80 | 18.80 | 5170 | 971 | -1.7 % (-3.8 a +0.8) |
| -300 MiB: sin fork (3.1.6) | 55 % | 88 % | 99 % | 30 / 103 / 113 | 12394 | 0.0 (0.0) | 0 | 33.49 | 8479 | 697 | +0.0 % (+0.0 a +0.0) |
| -300 MiB: fork 3.0 (cuenta vieja) | 31 % | 64 % | 88 % | 35 / 96 / 102 | 12785 | 3.6 (2.8) | 109 | 3.29 | 5900 | 919 | -3.0 % (-5.2 a -1.0) |
| -300 MiB: PRUEBA 1: 3.2 por defecto | 30 % | 63 % | 87 % | 24 / 87 / 99 | 10184 | 0.0 (0.0) | 0 | 15.81 | 6398 | 902 | -2.1 % (-4.6 a +0.7) |
| -300 MiB: PRUEBA 2: 3.2 + RECLAIM + SQUEEZE | 30 % | 63 % | 87 % | 23 / 87 / 99 | 10122 | 1.5 (0.8) | 78 | 17.01 | 6394 | 902 | -2.1 % (-4.6 a +0.8) |
| -450 MiB: sin fork (3.1.6) | 50 % | 85 % | 98 % | 27 / 98 / 109 | 11709 | 0.0 (0.0) | 0 | 33.08 | 8861 | 580 | +0.0 % (+0.0 a +0.0) |
| -450 MiB: fork 3.0 (cuenta vieja) | 24 % | 56 % | 82 % | 20 / 87 / 96 | 9830 | 2.2 (1.3) | 105 | 4.05 | 6906 | 837 | -2.8 % (-5.8 a +0.3) |
| -450 MiB: PRUEBA 1: 3.2 por defecto | 24 % | 55 % | 82 % | 19 / 86 / 96 | 9215 | 0.0 (0.0) | 0 | 14.74 | 7312 | 817 | -2.5 % (-5.3 a +0.7) |
| -450 MiB: PRUEBA 2: 3.2 + RECLAIM + SQUEEZE | 24 % | 55 % | 82 % | 19 / 86 / 96 | 9206 | 1.0 (0.5) | 79 | 15.11 | 7312 | 817 | -2.5 % (-5.3 a +0.7) |
| -600 MiB: sin fork (3.1.6) | 44 % | 78 % | 96 % | 24 / 96 / 107 | 11184 | 0.0 (0.0) | 0 | 32.27 | 8400 | 463 | +0.0 % (+0.0 a +0.0) |
| -600 MiB: fork 3.0 (cuenta vieja) | 20 % | 48 % | 77 % | 13 / 85 / 95 | 8552 | 1.3 (0.7) | 106 | 3.88 | 7776 | 740 | -2.9 % (-6.2 a +0.7) |
| -600 MiB: PRUEBA 1: 3.2 por defecto | 19 % | 46 % | 76 % | 14 / 82 / 93 | 8271 | 0.0 (0.0) | 0 | 12.28 | 8160 | 717 | -2.6 % (-5.6 a +0.8) |
| -600 MiB: PRUEBA 2: 3.2 + RECLAIM + SQUEEZE | 19 % | 46 % | 75 % | 14 / 82 / 93 | 8268 | 0.7 (0.4) | 79 | 12.47 | 8157 | 717 | -2.6 % (-5.6 a +0.8) |

### T9. Las sesiones sintéticas contra el log (sin fork, budget 6646)

| | log | sintéticas |
|---|---|---|
| margen p5/p50/p95 (MiB) | -483 / 75 / 205 | -505 / 93 / 220 |
| salto en 5 s p95/p99 (MiB) | +72 / +247 | +77 / +299 |
| tiempo sobre el budget | 11.4 % | 13.2 % |

### T10a. La prueba de presión por adelantado, con 384 MiB: segundos desde que se sueltan hasta que afuera < 64 MiB (128 MiB sacados; budget 6646; 15 min)

| uso sin texturas de archivos (MiB) | sin fork | fork 3.0 (cuenta vieja) | PRUEBA 1 | PRUEBA 2 | cualquiera, si el reclaim no alcanza lo sacado |
|---|---|---|---|---|---|
| 6150 | 0 s | no saca nada | no saca nada | no saca nada | no saca nada |
| 6250 | 0 s | no saca nada | no saca nada | no saca nada | no saca nada |
| 6350 | 0 s | 100 s | 0 s | 0 s | no vuelve |
| 6450 | 0 s | 100 s | 0 s | 0 s | no vuelve |
| 6550 | no vuelve | no vuelve | no vuelve | 0 s | no vuelve |

### T10b. La prueba de presión por adelantado, con 768 MiB: segundos desde que se sueltan hasta que afuera < 64 MiB (256 MiB sacados; budget 6646; 15 min)

| uso sin texturas de archivos (MiB) | sin fork | fork 3.0 (cuenta vieja) | PRUEBA 1 | PRUEBA 2 | cualquiera, si el reclaim no alcanza lo sacado |
|---|---|---|---|---|---|
| 6150 | 0 s | 97 s | 0 s | 0 s | no vuelve |
| 6250 | 0 s | 97 s | 0 s | 0 s | no vuelve |
| 6350 | 0 s | no vuelve | 0 s | 0 s | no vuelve |
| 6450 | 0 s | no vuelve | 0 s | 0 s | no vuelve |
| 6550 | 0 s | no vuelve | 0 s | 0 s | no vuelve |

### T11. Un solo dueño y texturas que duermen: las sesiones de T4, según qué saca Windows primero y qué alcanza el reclaim

| | P30 | P60 | P120 | min ≥128 afuera p50/p90 | min ≥128 de lo que hace falta p50/p90 | MiB afuera que hacen falta (media) | MiB dormidos (media) | squeezes (en vano) | reclaims | MiB a RAM | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| primero las muertas, reclaim 50 %: sin fork (3.1.6) | 69 % | 93 % | 100 % | 49 / 106 | 8 / 106 | 58 | 0 | 0.0 (0.0) | 37.48 | 6777 | +0.0 % (+0.0 a +0.0) |
| primero las muertas, reclaim 50 %: 3.1 | 51 % | 79 % | 94 % | 51 / 99 | 14 / 96 | 69 | 0 | 5.3 (3.9) | 5.18 | 3888 | -2.0 % (-3.5 a -0.8) |
| primero las muertas, reclaim 50 %: PRUEBA 2 sin owner | 50 % | 77 % | 93 % | 45 / 98 | 5 / 93 | 48 | 0 | 5.8 (4.7) | 37.02 | 3911 | -1.4 % (-3.2 a +0.7) |
| primero las muertas, reclaim 50 %: PRUEBA 1 (3.2 por defecto) | 51 % | 79 % | 94 % | 46 / 98 | 6 / 93 | 52 | 0 | 0.0 (0.0) | 21.45 | 4261 | -1.4 % (-3.1 a +0.5) |
| primero las muertas, reclaim 50 %: PRUEBA 2 | 51 % | 79 % | 94 % | 45 / 98 | 6 / 93 | 51 | 0 | 5.4 (4.3) | 22.32 | 4259 | -1.4 % (-3.1 a +0.5) |
| primero las muertas, reclaim 50 %: PRUEBA 2 + sleep | 39 % | 65 % | 88 % | 41 / 100 | 27 / 100 | 75 | 121 | 3.6 (2.4) | 31.52 | 4728 | -1.9 % (-2.9 a -1.2) |
| primero las muertas, reclaim 100 %: sin fork (3.1.6) | 61 % | 91 % | 99 % | 24 / 56 | 0 / 2 | 11 | 0 | 0.0 (0.0) | 20.41 | 6777 | +0.0 % (+0.0 a +0.0) |
| primero las muertas, reclaim 100 %: 3.1 | 48 % | 77 % | 93 % | 20 / 79 | 5 / 53 | 45 | 0 | 6.0 (4.5) | 4.49 | 4108 | -2.7 % (-3.6 a -2.5) |
| primero las muertas, reclaim 100 %: PRUEBA 2 sin owner | 45 % | 72 % | 89 % | 15 / 56 | 0 / 2 | 9 | 0 | 6.7 (5.6) | 17.62 | 4133 | -1.6 % (-3.2 a +0.1) |
| primero las muertas, reclaim 100 %: PRUEBA 1 (3.2 por defecto) | 48 % | 77 % | 94 % | 20 / 58 | 1 / 6 | 14 | 0 | 0.0 (0.0) | 13.37 | 4344 | -1.6 % (-3.1 a -0.2) |
| primero las muertas, reclaim 100 %: PRUEBA 2 | 48 % | 77 % | 93 % | 20 / 57 | 1 / 5 | 14 | 0 | 5.8 (4.8) | 13.80 | 4341 | -1.6 % (-3.1 a -0.2) |
| primero las muertas, reclaim 100 %: PRUEBA 2 + sleep | 29 % | 54 % | 77 % | 4 / 24 | 3 / 9 | 15 | 121 | 3.9 (2.9) | 6.10 | 5005 | -1.4 % (-2.5 a -0.3) |
| ninguna muerta entre lo que sale, reclaim 50 %: sin fork (3.1.6) | 52 % | 81 % | 97 % | 91 / 114 | 91 / 114 | 202 | 0 | 0.0 (0.0) | 84.30 | 6777 | +0.0 % (+0.0 a +0.0) |
| ninguna muerta entre lo que sale, reclaim 50 %: 3.1 | 47 % | 73 % | 92 % | 82 / 105 | 82 / 105 | 178 | 0 | 4.0 (2.8) | 5.41 | 3724 | -1.0 % (-3.1 a +1.8) |
| ninguna muerta entre lo que sale, reclaim 50 %: PRUEBA 2 sin owner | 38 % | 66 % | 87 % | 80 / 105 | 80 / 105 | 165 | 0 | 3.5 (2.6) | 69.08 | 3735 | -0.6 % (-2.9 a +2.7) |
| ninguna muerta entre lo que sale, reclaim 50 %: PRUEBA 1 (3.2 por defecto) | 41 % | 70 % | 90 % | 80 / 105 | 80 / 105 | 164 | 0 | 0.0 (0.0) | 47.12 | 4107 | -0.5 % (-2.8 a +2.8) |
| ninguna muerta entre lo que sale, reclaim 50 %: PRUEBA 2 | 41 % | 70 % | 90 % | 80 / 105 | 80 / 105 | 164 | 0 | 3.2 (2.4) | 48.75 | 4104 | -0.5 % (-2.8 a +2.8) |
| ninguna muerta entre lo que sale, reclaim 50 %: PRUEBA 2 + sleep | 37 % | 64 % | 87 % | 70 / 103 | 70 / 103 | 141 | 121 | 2.7 (1.6) | 45.41 | 4604 | +0.5 % (-2.1 a +4.6) |
| ninguna muerta entre lo que sale, reclaim 100 %: sin fork (3.1.6) | 0 % | 0 % | 0 % | 0 / 1 | 0 / 1 | 2 | 0 | 0.0 (0.0) | 10.17 | 6777 | +0.0 % (+0.0 a +0.0) |
| ninguna muerta entre lo que sale, reclaim 100 %: 3.1 | 37 % | 58 % | 83 % | 7 / 82 | 7 / 82 | 77 | 0 | 7.0 (5.2) | 3.91 | 4471 | -3.8 % (-3.8 a -5.4) |
| ninguna muerta entre lo que sale, reclaim 100 %: PRUEBA 2 sin owner | 0 % | 0 % | 0 % | 0 / 1 | 0 / 1 | 1 | 0 | 0.0 (0.0) | 8.62 | 4509 | -1.5 % (-2.9 a +0.0) |
| ninguna muerta entre lo que sale, reclaim 100 %: PRUEBA 1 (3.2 por defecto) | 14 % | 37 % | 67 % | 4 / 13 | 4 / 13 | 13 | 0 | 0.0 (0.0) | 8.16 | 4514 | -1.8 % (-3.1 a -0.8) |
| ninguna muerta entre lo que sale, reclaim 100 %: PRUEBA 2 | 13 % | 35 % | 65 % | 3 / 12 | 3 / 12 | 12 | 0 | 1.6 (1.2) | 8.19 | 4512 | -1.8 % (-3.1 a -0.8) |
| ninguna muerta entre lo que sale, reclaim 100 %: PRUEBA 2 + sleep | 25 % | 50 % | 74 % | 3 / 22 | 3 / 22 | 17 | 121 | 4.0 (2.8) | 5.44 | 5048 | -1.7 % (-2.6 a -1.1) |
<!-- fin de las tablas -->

## Lectura

«fork 3.0» es la lógica de 3.1 con la cuenta vieja y SQUEEZE 448, sobre el upstream de entonces; «PRUEBA 1» y «PRUEBA 2» son el código de hoy sobre 3.1.6.
**Las tablas cambiaron con 3.1.6** porque su reclaim ya no espera 384 MiB libres ni que nadie lo pida: «sin fork» pasó de ~0 a ~37 reclaims por sesión.

### Qué cambia 3.1.6, y PRUEBA 1 contra PRUEBA 2 (T4: 1000 sesiones de 2 h, los tres budgets)

Probabilidad de una democión sostenida (≥ 128 MiB afuera por ≥ 60 s) antes del minuto 30, 60 y 120:

| | P30 | P60 | P120 | min con ≥ 128 MiB afuera (p50) | reclaims por sesión | squeezes |
|---|---|---|---|---|---|---|
| sin fork, upstream 3.1.3 (tabla anterior) | 76 % | 95 % | 100 % | 101 | 0,01 | 0 |
| sin fork (3.1.6) | 69 % | 93 % | 100 % | 49 | 37,5 | 0 |
| **PRUEBA 1** (3.2 por defecto) | **51 %** | **79 %** | **94 %** | 46 | 21,5 | 0 |
| **PRUEBA 2** (+ RECLAIM + SQUEEZE) | **51 %** | **79 %** | **94 %** | 45 | 22,3 | 5,4 |

- **3.1.6 hace sola lo que antes solo hacía PRUEBA 2: traer de vuelta.** La mediana de minutos con ≥ 128 MiB afuera baja de 101 a 49 sin fork. El precio
  es un reclaim por minuto mientras queden ≥ 256 MiB afuera que el reclaim no alcanza (SUPUESTO: alcanza el 50 %): ~37 por sesión de 2 h.
- **Lo que agrega el fork por defecto es la prevención (`track`)**: P30 69 → 51 %, P60 93 → 79 %. Y, por `owner` y el filtro de lo que no se cree,
  menos reclaims (21 contra 37) con los mismos minutos afuera (46 contra 49).
- **`CLANCY_FORK_RECLAIM=1` quedó casi redundante**: PRUEBA 2 da lo mismo que PRUEBA 1 (45 contra 46 min, 22 contra 21 reclaims). Lo único que cambia
  es con cuánto lugar corre el reclaim entre 128 y 256 MiB afuera. El squeeze tampoco agrega nada medible en el modelo.
- En fps promedio el modelo da −1,4 % (−3,1 a +0,5) para las dos contra 3.1.6 sin fork: lo que el fork evita afuera lo paga con ~135 MiB más de
  texturas al lado, y ya no tiene la ventaja de traer de vuelta. Dentro del error, y **sin contar el tirón de cada reclaim** (hasta 2 s de tope), que
  el fork hace menos veces.
- T5a: en PRUEBA 1 el margen es la única perilla: 200 → 400 MiB baja P60 de 84 a 75 % y manda más texturas al lado.

### Lo demás

- **El fork demora la degradación; no la elimina.** Con budget 6646 la probabilidad de una democión sostenida a los 30 min es 59 % sin fork y 43 %
  con PRUEBA 1 o 2; a los 60: 92 y 83 %; a los 120 es casi segura (100 y 99 %). El tiempo afuera mediano: 32 y 30 min.
- **Lo que más se sabe que no se sabe es qué saca Windows** y qué alcanza el reclaim (T7, T11): con «recupera 100 %» sin fork quedan 24 min de mediana y
  20 reclaims; con «recupera 0 %», 63 min y 48 reclaims que no sirven para nada.
- **`owner` ahora ahorra reclaims**: PRUEBA 2 sin owner hace 37 por sesión y con owner 22 (T11, «primero las muertas, 50 %»), con los mismos minutos.
  Si Windows no saca muertas y el reclaim alcanza todo, el owner demora la vuelta (13 MiB de media afuera contra 1). **`sleep` baja P60 6–23 puntos**, con
  un caso en que lo sube (ninguna muerta y reclaim 100 %: 35 → 50 %).
- **Casi todo lo hace el *track* (margen); el *squeeze*, nada medible**: SQUEEZE_MB, umbral y espera dan lo mismo en todo el rango (T5).
- El umbral 128–256 no se distingue por construcción: las demociones sostenidas del modelo son de 175 o 256 MiB. No es prueba de que dé igual.
- **T2 es el caso con suerte**: repite solo las demociones del log. Evitada la de 256 MiB, la escena de rayos pesada podría haber provocado otra;
  eso lo cuenta T3.
- **Lo que más pesa es cuánto pide el juego** (T8): cada 150 MiB menos (rayos, streaming, reserva) bajan P60 con fork unos 8–9 puntos.
- Las probabilidades absolutas son más débiles que las comparaciones: la misma traza da 46 % de democión en 30 min, y la partida real aguantó 48.
  Con 7 % por momento en vez de 18 %, P30 sin fork baja a 41 %.
- La traza es de 3.1.1: no tiene el alivio de texturas de 3.1.4 ni los snapshots de 4 MiB de 3.1.6, que bajan lo que el juego pide. El modelo es
  **pesimista** en la demanda (ver `LEAPFROG3-UPSTREAM.md`).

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

Qué esperar (T10a con 384, T10b con 768), **sobre 3.1.6**: si el reclaim alcanza lo que salió, vuelve enseguida («0 s») con PRUEBA 1, con PRUEBA 2 y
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
- Lo demás del fork (rayos, reserva, streaming): T8 solo dice cuánto valdría cada MiB que ahorren.
