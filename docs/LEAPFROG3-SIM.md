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
| momentos > 50 MiB sobre el budget (máx. 1/min) | – | 12 → 3 sostenidas, 3 pasajeras |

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
| sin fork (3.1.8) | 39 % | 83 % | 85 % | 10 / 55 / 55 | 6090 | 0.0 (0.0) | 0 | 22.28 | 4387 | 839 | +0.0 % (+0.0 a +0.0) |
| fork 3.0 (cuenta vieja) | 48 % | 96 % | 96 % | 18 / 55 / 55 | 7720 | 3.9 (3.3) | 110 | 1.34 | 1714 | 1043 | -1.9 % (-4.5 a +1.2) |
| PRUEBA 1: 3.3 por defecto | 12 % | 82 % | 82 % | 6 / 55 / 55 | 4412 | 0.0 (0.0) | 0 | 14.74 | 2462 | 1029 | -1.6 % (-4.1 a +1.5) |
| PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 12 % | 82 % | 82 % | 6 / 55 / 55 | 4409 | 1.0 (0.9) | 85 | 14.75 | 2462 | 1029 | -1.6 % (-4.1 a +1.6) |

### T4. Monte Carlo: 1000 sesiones de 120 min, budget 6278/6646/7071 por tercios, semilla 3130047

|  | P30 | P60 | P120 | min ≥128 afuera p50/p90/p95 | MiB·min | squeezes (en vano) | s c/u | reclaims | MiB a RAM | al lado (media) | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| sin fork (3.1.8) | 55 % | 85 % | 98 % | 71 / 114 / 118 | 16799 | 0.0 (0.0) | 0 | 59.58 | 7723 | 844 | +0.0 % (+0.0 a +0.0) |
| fork 3.0 (cuenta vieja) | 61 % | 87 % | 98 % | 70 / 108 / 120 | 22541 | 6.6 (5.6) | 111 | 3.00 | 3736 | 1037 | -2.1 % (-4.4 a +0.4) |
| PRUEBA 1: 3.3 por defecto | 41 % | 70 % | 92 % | 55 / 102 / 113 | 13904 | 0.0 (0.0) | 0 | 43.39 | 4850 | 1004 | -1.2 % (-3.4 a +1.7) |
| PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 40 % | 69 % | 90 % | 55 / 102 / 113 | 13920 | 3.3 (2.0) | 80 | 46.38 | 4847 | 1004 | -1.2 % (-3.4 a +1.7) |
| budget 6278, sin fork (3.1.8) | 74 % | 98 % | 100 % | 82 / 115 / 120 | 21022 | 0.0 (0.0) | 0 | 59.98 | 3500 | 1077 | +0.0 % (+0.0 a +0.0) |
| budget 6278, fork 3.0 (cuenta vieja) | 99 % | 100 % | 100 % | 102 / 120 / 120 | 37637 | 10.5 (9.7) | 113 | 1.11 | 830 | 1098 | -2.2 % (-1.2 a -4.6) |
| budget 6278, PRUEBA 1: 3.3 por defecto | 79 % | 99 % | 100 % | 82 / 114 / 120 | 20887 | 0.0 (0.0) | 0 | 54.66 | 1088 | 1095 | -0.2 % (-0.4 a +0.1) |
| budget 6278, PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 76 % | 98 % | 100 % | 81 / 114 / 120 | 20840 | 6.6 (4.1) | 79 | 62.45 | 1085 | 1095 | -0.2 % (-0.4 a +0.1) |
| budget 6646, sin fork (3.1.8) | 50 % | 81 % | 98 % | 62 / 113 / 118 | 14971 | 0.0 (0.0) | 0 | 59.88 | 10028 | 909 | +0.0 % (+0.0 a +0.0) |
| budget 6646, fork 3.0 (cuenta vieja) | 54 % | 90 % | 100 % | 54 / 102 / 109 | 17664 | 7.4 (5.8) | 110 | 2.92 | 2389 | 1079 | -1.3 % (-3.7 a +1.6) |
| budget 6646, PRUEBA 1: 3.3 por defecto | 34 % | 68 % | 94 % | 32 / 100 / 106 | 11884 | 0.0 (0.0) | 0 | 42.74 | 3779 | 1069 | -1.1 % (-3.4 a +1.9) |
| budget 6646, PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 34 % | 67 % | 94 % | 32 / 100 / 106 | 11880 | 1.9 (1.3) | 82 | 42.91 | 3776 | 1069 | -1.1 % (-3.4 a +1.9) |
| budget 7071, sin fork (3.1.8) | 42 % | 73 % | 95 % | 58 / 111 / 115 | 14201 | 0.0 (0.0) | 0 | 57.23 | 9641 | 545 | +0.0 % (+0.0 a +0.0) |
| budget 7071, fork 3.0 (cuenta vieja) | 30 % | 69 % | 95 % | 32 / 93 / 99 | 11834 | 1.8 (1.2) | 109 | 5.03 | 8018 | 934 | -2.6 % (-8.1 a +4.6) |
| budget 7071, PRUEBA 1: 3.3 por defecto | 15 % | 45 % | 81 % | 8 / 90 / 97 | 8659 | 0.0 (0.0) | 0 | 30.84 | 9729 | 848 | -2.2 % (-6.4 a +3.3) |
| budget 7071, PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 13 % | 40 % | 76 % | 8 / 90 / 97 | 8645 | 1.2 (0.6) | 78 | 31.57 | 9724 | 848 | -2.2 % (-6.4 a +3.3) |

### T5a. PRUEBA 1 (por defecto: sin squeeze ni reclaim del fork): solo el margen

|  | P30 | P60 | P120 | min ≥128 afuera p50/p90/p95 | MiB·min | squeezes (en vano) | s c/u | reclaims | MiB a RAM | al lado (media) | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| MARGIN 0 | 57 % | 85 % | 98 % | 71 / 113 / 118 | 16603 | 0.0 (0.0) | 0 | 55.35 | 6782 | 894 | -0.5 % (-1.1 a +0.2) |
| MARGIN 200 | 44 % | 74 % | 94 % | 60 / 104 / 118 | 14492 | 0.0 (0.0) | 0 | 45.98 | 5513 | 972 | -0.9 % (-2.7 a +1.4) |
| MARGIN 250 | 42 % | 71 % | 92 % | 55 / 103 / 117 | 14029 | 0.0 (0.0) | 0 | 43.88 | 5179 | 987 | -1.0 % (-3.1 a +1.7) |
| MARGIN 300 | 41 % | 70 % | 92 % | 55 / 102 / 113 | 13904 | 0.0 (0.0) | 0 | 43.39 | 4850 | 1004 | -1.2 % (-3.4 a +1.7) |
| MARGIN 350 | 41 % | 70 % | 91 % | 54 / 102 / 113 | 13816 | 0.0 (0.0) | 0 | 43.09 | 4524 | 1019 | -1.3 % (-3.8 a +1.8) |
| MARGIN 400 | 41 % | 70 % | 91 % | 54 / 102 / 113 | 13825 | 0.0 (0.0) | 0 | 43.15 | 4200 | 1034 | -1.5 % (-4.1 a +1.8) |
| MARGIN 500 | 41 % | 70 % | 91 % | 54 / 102 / 113 | 13781 | 0.0 (0.0) | 0 | 42.99 | 3538 | 1057 | -1.7 % (-4.6 a +1.8) |

### T5. Barrido con PRUEBA 2 (`CLANCY_FORK_SQUEEZE=1`, `CLANCY_FORK_RECLAIM=1`; un parámetro por vez; el resto: 300 / 256 / 128 / 15)

|  | P30 | P60 | P120 | min ≥128 afuera p50/p90/p95 | MiB·min | squeezes (en vano) | s c/u | reclaims | MiB a RAM | al lado (media) | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| MARGIN 200 | 43 % | 73 % | 92 % | 60 / 104 / 118 | 14521 | 3.3 (2.0) | 80 | 49.07 | 5509 | 972 | -0.9 % (-2.7 a +1.4) |
| MARGIN 250 | 40 % | 70 % | 91 % | 56 / 103 / 117 | 14044 | 3.3 (2.0) | 80 | 46.89 | 5176 | 988 | -1.0 % (-3.1 a +1.6) |
| MARGIN 300 | 40 % | 69 % | 90 % | 55 / 102 / 113 | 13920 | 3.3 (2.0) | 80 | 46.38 | 4847 | 1004 | -1.2 % (-3.4 a +1.7) |
| MARGIN 350 | 40 % | 68 % | 90 % | 54 / 102 / 113 | 13831 | 3.3 (2.0) | 80 | 46.07 | 4520 | 1019 | -1.3 % (-3.8 a +1.8) |
| MARGIN 400 | 40 % | 68 % | 89 % | 55 / 102 / 113 | 13841 | 3.3 (2.0) | 80 | 46.14 | 4196 | 1034 | -1.5 % (-4.1 a +1.8) |
| MARGIN 500 | 39 % | 68 % | 89 % | 54 / 102 / 113 | 13795 | 3.3 (2.0) | 80 | 45.97 | 3538 | 1057 | -1.7 % (-4.6 a +1.8) |
| SQUEEZE 256 | 40 % | 69 % | 90 % | 55 / 102 / 113 | 13920 | 3.3 (2.0) | 80 | 46.38 | 4847 | 1004 | -1.2 % (-3.4 a +1.7) |
| SQUEEZE 384 | 40 % | 69 % | 90 % | 55 / 102 / 113 | 13920 | 3.2 (2.0) | 99 | 46.38 | 4843 | 1004 | -1.2 % (-3.4 a +1.7) |
| SQUEEZE 448 | 40 % | 69 % | 90 % | 55 / 102 / 113 | 13920 | 3.2 (2.0) | 109 | 46.38 | 4841 | 1004 | -1.2 % (-3.4 a +1.7) |
| SQUEEZE 640 | 40 % | 69 % | 90 % | 55 / 102 / 113 | 13920 | 3.1 (1.9) | 138 | 46.38 | 4834 | 1004 | -1.2 % (-3.4 a +1.7) |
| umbral 128 | 40 % | 69 % | 90 % | 55 / 102 / 113 | 13920 | 3.3 (2.0) | 80 | 46.38 | 4847 | 1004 | -1.2 % (-3.4 a +1.7) |
| umbral 192 | 40 % | 69 % | 90 % | 55 / 102 / 113 | 13920 | 2.4 (1.4) | 81 | 46.38 | 4849 | 1004 | -1.2 % (-3.4 a +1.7) |
| umbral 256 | 40 % | 69 % | 90 % | 55 / 102 / 113 | 13920 | 1.2 (0.6) | 78 | 46.38 | 4850 | 1004 | -1.2 % (-3.4 a +1.7) |
| espera 10 s | 40 % | 69 % | 90 % | 55 / 102 / 113 | 13920 | 3.4 (2.1) | 80 | 46.38 | 4847 | 1004 | -1.2 % (-3.4 a +1.7) |
| espera 15 s | 40 % | 69 % | 90 % | 55 / 102 / 113 | 13920 | 3.3 (2.0) | 80 | 46.38 | 4847 | 1004 | -1.2 % (-3.4 a +1.7) |
| espera 20 s | 40 % | 69 % | 90 % | 55 / 102 / 113 | 13920 | 3.2 (2.0) | 79 | 46.38 | 4847 | 1004 | -1.2 % (-3.4 a +1.7) |
| espera 30 s | 40 % | 69 % | 90 % | 55 / 102 / 113 | 13920 | 3.0 (1.9) | 80 | 46.38 | 4848 | 1004 | -1.2 % (-3.4 a +1.7) |
| MARGIN 0 | 55 % | 85 % | 98 % | 70 / 113 / 118 | 16633 | 3.2 (2.0) | 79 | 58.49 | 6767 | 894 | -0.5 % (-1.1 a +0.1) |

### T6. El mismo barrido con la cuenta vieja (`CLANCY_FORK_ROOM_NET=0`)

|  | P30 | P60 | P120 | min ≥128 afuera p50/p90/p95 | MiB·min | squeezes (en vano) | s c/u | reclaims | MiB a RAM | al lado (media) | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| MARGIN 200 | 48 % | 76 % | 94 % | 60 / 104 / 118 | 14570 | 5.0 (4.1) | 82 | 39.89 | 5503 | 972 | -0.9 % (-2.8 a +1.3) |
| MARGIN 250 | 45 % | 73 % | 93 % | 55 / 103 / 117 | 14094 | 5.1 (4.1) | 81 | 37.73 | 5172 | 988 | -1.0 % (-3.1 a +1.6) |
| MARGIN 300 | 44 % | 73 % | 93 % | 55 / 103 / 113 | 13966 | 5.1 (4.1) | 81 | 37.22 | 4845 | 1004 | -1.2 % (-3.4 a +1.7) |
| MARGIN 350 | 44 % | 72 % | 92 % | 55 / 103 / 113 | 13880 | 5.0 (4.1) | 81 | 36.95 | 4519 | 1019 | -1.3 % (-3.8 a +1.7) |
| MARGIN 400 | 44 % | 72 % | 92 % | 55 / 103 / 113 | 13888 | 5.0 (4.1) | 81 | 37.01 | 4196 | 1034 | -1.5 % (-4.1 a +1.7) |
| MARGIN 500 | 44 % | 72 % | 92 % | 54 / 102 / 113 | 13843 | 5.0 (4.1) | 81 | 36.85 | 3536 | 1057 | -1.8 % (-4.6 a +1.7) |
| SQUEEZE 256 | 44 % | 73 % | 93 % | 55 / 103 / 113 | 13966 | 5.1 (4.1) | 81 | 37.22 | 4845 | 1004 | -1.2 % (-3.4 a +1.7) |
| SQUEEZE 384 | 44 % | 73 % | 93 % | 55 / 103 / 113 | 13966 | 4.9 (3.9) | 101 | 37.22 | 4839 | 1004 | -1.2 % (-3.4 a +1.7) |
| SQUEEZE 448 | 44 % | 73 % | 93 % | 55 / 103 / 113 | 13966 | 4.8 (3.9) | 111 | 37.22 | 4836 | 1005 | -1.2 % (-3.4 a +1.7) |
| SQUEEZE 640 | 44 % | 73 % | 93 % | 55 / 103 / 113 | 13966 | 4.6 (3.7) | 139 | 37.22 | 4824 | 1005 | -1.2 % (-3.5 a +1.7) |
| umbral 128 | 44 % | 73 % | 93 % | 55 / 103 / 113 | 13966 | 5.1 (4.1) | 81 | 37.22 | 4845 | 1004 | -1.2 % (-3.4 a +1.7) |
| umbral 192 | 44 % | 73 % | 93 % | 55 / 103 / 113 | 13966 | 3.9 (3.2) | 82 | 37.22 | 4847 | 1004 | -1.2 % (-3.4 a +1.7) |
| umbral 256 | 44 % | 73 % | 93 % | 55 / 103 / 113 | 13966 | 2.5 (2.1) | 80 | 37.22 | 4848 | 1004 | -1.2 % (-3.4 a +1.7) |
| espera 10 s | 44 % | 73 % | 93 % | 55 / 103 / 113 | 13966 | 5.2 (4.1) | 81 | 37.22 | 4845 | 1004 | -1.2 % (-3.4 a +1.7) |
| espera 15 s | 44 % | 73 % | 93 % | 55 / 103 / 113 | 13966 | 5.1 (4.1) | 81 | 37.22 | 4845 | 1004 | -1.2 % (-3.4 a +1.7) |
| espera 20 s | 44 % | 73 % | 93 % | 55 / 103 / 113 | 13966 | 4.9 (4.0) | 82 | 37.22 | 4844 | 1004 | -1.2 % (-3.4 a +1.7) |
| espera 30 s | 44 % | 73 % | 93 % | 55 / 103 / 113 | 13966 | 4.7 (3.9) | 82 | 37.22 | 4844 | 1004 | -1.2 % (-3.4 a +1.7) |
| MARGIN 0 | 61 % | 86 % | 98 % | 70 / 113 / 118 | 16600 | 5.1 (4.0) | 81 | 48.55 | 6780 | 894 | -0.5 % (-1.1 a +0.2) |

### T7. Sensibilidad a lo que se supone

|  | P30 | P60 | P120 | min ≥128 afuera p50/p90/p95 | MiB·min | squeezes (en vano) | s c/u | reclaims | MiB a RAM | al lado (media) | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| reclaim recupera 0 %: sin fork (3.1.8) | 76 % | 95 % | 100 % | 100 / 118 / 120 | 25553 | 0.0 (0.0) | 0 | 89.56 | 7723 | 844 | +0.0 % (+0.0 a +0.0) |
| reclaim recupera 0 %: fork 3.0 (cuenta vieja) | 64 % | 88 % | 98 % | 88 / 116 / 120 | 24483 | 6.1 (5.1) | 111 | 3.61 | 3559 | 1041 | -0.4 % (-3.8 a +4.8) |
| reclaim recupera 0 %: PRUEBA 1: 3.3 por defecto | 51 % | 77 % | 95 % | 87 / 110 / 120 | 21077 | 0.0 (0.0) | 0 | 68.22 | 4534 | 1016 | -0.9 % (-3.5 a +2.8) |
| reclaim recupera 0 %: PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 51 % | 77 % | 95 % | 87 / 110 / 120 | 21085 | 2.3 (1.2) | 79 | 71.25 | 4532 | 1016 | -0.9 % (-3.5 a +2.8) |
| reclaim recupera 100 %: sin fork (3.1.8) | 22 % | 52 % | 80 % | 4 / 17 / 19 | 4013 | 0.0 (0.0) | 0 | 9.20 | 7723 | 844 | +0.0 % (+0.0 a +0.0) |
| reclaim recupera 100 %: fork 3.0 (cuenta vieja) | 58 % | 86 % | 98 % | 35 / 103 / 106 | 19966 | 7.2 (6.1) | 111 | 2.32 | 3974 | 1032 | -4.6 % (-5.2 a -5.8) |
| reclaim recupera 100 %: PRUEBA 1: 3.3 por defecto | 29 % | 59 % | 84 % | 4 / 23 / 25 | 3843 | 0.0 (0.0) | 0 | 5.83 | 5305 | 989 | -1.7 % (-3.4 a -0.0) |
| reclaim recupera 100 %: PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 24 % | 51 % | 75 % | 4 / 17 / 20 | 3567 | 4.3 (3.2) | 81 | 6.32 | 5301 | 989 | -1.6 % (-3.3 a +0.1) |
| prob. sostenida 7 % (extremo 5 %): sin fork (3.1.8) | 18 % | 44 % | 72 % | 12 / 97 / 105 | 9240 | 0.0 (0.0) | 0 | 29.76 | 7723 | 844 | +0.0 % (+0.0 a +0.0) |
| prob. sostenida 7 % (extremo 5 %): fork 3.0 (cuenta vieja) | 32 % | 57 % | 81 % | 38 / 100 / 104 | 13711 | 4.5 (4.0) | 110 | 1.56 | 4100 | 1026 | -2.3 % (-4.3 a -0.5) |
| prob. sostenida 7 % (extremo 5 %): PRUEBA 1: 3.3 por defecto | 16 % | 40 % | 64 % | 7 / 89 / 98 | 7380 | 0.0 (0.0) | 0 | 20.50 | 5098 | 995 | -1.3 % (-3.3 a +1.0) |
| prob. sostenida 7 % (extremo 5 %): PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 15 % | 39 % | 62 % | 6 / 89 / 98 | 7324 | 1.9 (1.2) | 80 | 22.59 | 5096 | 995 | -1.3 % (-3.3 a +1.0) |
| prob. sostenida 36 % (extremo 95 %): sin fork (3.1.8) | 69 % | 93 % | 100 % | 84 / 117 / 120 | 19832 | 0.0 (0.0) | 0 | 71.85 | 7723 | 844 | +0.0 % (+0.0 a +0.0) |
| prob. sostenida 36 % (extremo 95 %): fork 3.0 (cuenta vieja) | 69 % | 93 % | 99 % | 79 / 111 / 120 | 25934 | 7.2 (6.0) | 111 | 3.50 | 3667 | 1039 | -2.0 % (-4.4 a +0.7) |
| prob. sostenida 36 % (extremo 95 %): PRUEBA 1: 3.3 por defecto | 50 % | 79 % | 96 % | 69 / 105 / 120 | 16241 | 0.0 (0.0) | 0 | 52.52 | 4773 | 1008 | -1.0 % (-3.5 a +2.1) |
| prob. sostenida 36 % (extremo 95 %): PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 49 % | 77 % | 95 % | 70 / 105 / 120 | 16330 | 3.5 (2.0) | 80 | 55.71 | 4767 | 1008 | -1.1 % (-3.5 a +2.1) |
| cuenta desde +0 MiB: sin fork (3.1.8) | 57 % | 84 % | 98 % | 74 / 114 / 118 | 17027 | 0.0 (0.0) | 0 | 60.27 | 7723 | 844 | +0.0 % (+0.0 a +0.0) |
| cuenta desde +0 MiB: fork 3.0 (cuenta vieja) | 62 % | 88 % | 98 % | 66 / 110 / 120 | 21739 | 6.6 (5.6) | 111 | 3.15 | 3746 | 1037 | -1.9 % (-4.3 a +0.8) |
| cuenta desde +0 MiB: PRUEBA 1: 3.3 por defecto | 42 % | 69 % | 91 % | 55 / 102 / 111 | 13856 | 0.0 (0.0) | 0 | 43.09 | 4863 | 1004 | -1.1 % (-3.4 a +1.9) |
| cuenta desde +0 MiB: PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 41 % | 67 % | 89 % | 56 / 102 / 111 | 13898 | 3.1 (1.8) | 80 | 46.29 | 4860 | 1004 | -1.1 % (-3.4 a +1.9) |
| cuenta desde +100 MiB: sin fork (3.1.8) | 52 % | 85 % | 98 % | 70 / 111 / 118 | 16598 | 0.0 (0.0) | 0 | 58.63 | 7723 | 844 | +0.0 % (+0.0 a +0.0) |
| cuenta desde +100 MiB: fork 3.0 (cuenta vieja) | 63 % | 89 % | 99 % | 75 / 108 / 120 | 24172 | 6.8 (5.7) | 111 | 3.09 | 3711 | 1038 | -2.4 % (-4.5 a -0.4) |
| cuenta desde +100 MiB: PRUEBA 1: 3.3 por defecto | 43 % | 75 % | 95 % | 57 / 102 / 113 | 14307 | 0.0 (0.0) | 0 | 45.33 | 4836 | 1006 | -1.3 % (-3.5 a +1.3) |
| cuenta desde +100 MiB: PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 42 % | 74 % | 93 % | 55 / 102 / 113 | 14245 | 3.5 (2.2) | 80 | 48.03 | 4833 | 1006 | -1.3 % (-3.5 a +1.4) |
| mudanza 6 MiB/s: sin fork (3.1.8) | 55 % | 83 % | 97 % | 70 / 115 / 119 | 16517 | 0.0 (0.0) | 0 | 57.42 | 5763 | 839 | +0.0 % (+0.0 a +0.0) |
| mudanza 6 MiB/s: fork 3.0 (cuenta vieja) | 63 % | 87 % | 98 % | 72 / 111 / 120 | 22652 | 6.7 (5.7) | 111 | 3.09 | 2927 | 1034 | -2.2 % (-4.4 a +0.2) |
| mudanza 6 MiB/s: PRUEBA 1: 3.3 por defecto | 43 % | 72 % | 93 % | 57 / 104 / 118 | 14114 | 0.0 (0.0) | 0 | 44.23 | 3716 | 1001 | -1.3 % (-3.5 a +1.4) |
| mudanza 6 MiB/s: PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 42 % | 71 % | 92 % | 57 / 104 / 118 | 14119 | 3.4 (2.1) | 81 | 47.20 | 3715 | 1001 | -1.3 % (-3.5 a +1.4) |
| mudanza 32 MiB/s: sin fork (3.1.8) | 53 % | 84 % | 98 % | 71 / 113 / 118 | 16606 | 0.0 (0.0) | 0 | 59.09 | 9066 | 845 | +0.0 % (+0.0 a +0.0) |
| mudanza 32 MiB/s: fork 3.0 (cuenta vieja) | 62 % | 89 % | 99 % | 71 / 108 / 120 | 22631 | 6.5 (5.5) | 110 | 3.12 | 4343 | 1039 | -2.1 % (-4.4 a +0.3) |
| mudanza 32 MiB/s: PRUEBA 1: 3.3 por defecto | 41 % | 70 % | 91 % | 54 / 102 / 113 | 13780 | 0.0 (0.0) | 0 | 42.96 | 5672 | 1005 | -1.2 % (-3.4 a +1.7) |
| mudanza 32 MiB/s: PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 39 % | 68 % | 89 % | 54 / 102 / 113 | 13794 | 3.3 (2.0) | 80 | 45.93 | 5668 | 1005 | -1.2 % (-3.4 a +1.6) |
| el juego pide +150 MiB: sin fork (3.1.8) | 65 % | 88 % | 98 % | 82 / 115 / 119 | 19003 | 0.0 (0.0) | 0 | 62.46 | 6698 | 925 | +0.0 % (+0.0 a +0.0) |
| el juego pide +150 MiB: fork 3.0 (cuenta vieja) | 72 % | 90 % | 99 % | 92 / 118 / 120 | 27180 | 7.3 (6.5) | 111 | 2.48 | 2688 | 1069 | -2.1 % (-3.5 a -1.0) |
| el juego pide +150 MiB: PRUEBA 1: 3.3 por defecto | 55 % | 79 % | 95 % | 72 / 108 / 118 | 16725 | 0.0 (0.0) | 0 | 48.93 | 3750 | 1048 | -0.9 % (-2.6 a +1.3) |
| el juego pide +150 MiB: PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 54 % | 79 % | 95 % | 72 / 108 / 118 | 16702 | 4.7 (3.5) | 82 | 50.61 | 3747 | 1048 | -0.9 % (-2.6 a +1.4) |

### T8. Cuánto cambia si otra cosa (RT, streaming, reserva) hace que el juego pida menos (fps: solo por memoria)

|  | P30 | P60 | P120 | min ≥128 afuera p50/p90/p95 | MiB·min | squeezes (en vano) | s c/u | reclaims | MiB a RAM | al lado (media) | fps vs sin fork |
|---|---|---|---|---|---|---|---|---|---|---|---|
| -150 MiB: sin fork (3.1.8) | 48 % | 78 % | 96 % | 62 / 111 / 118 | 15026 | 0.0 (0.0) | 0 | 57.87 | 8546 | 748 | +0.0 % (+0.0 a +0.0) |
| -150 MiB: fork 3.0 (cuenta vieja) | 51 % | 80 % | 96 % | 57 / 102 / 109 | 17932 | 5.1 (4.0) | 109 | 3.88 | 4727 | 988 | -2.1 % (-5.2 a +1.7) |
| -150 MiB: PRUEBA 1: 3.3 por defecto | 27 % | 60 % | 85 % | 26 / 99 / 106 | 11001 | 0.0 (0.0) | 0 | 37.70 | 6065 | 946 | -1.3 % (-4.2 a +2.4) |
| -150 MiB: PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 27 % | 59 % | 84 % | 26 / 99 / 106 | 10986 | 1.9 (1.0) | 79 | 39.75 | 6063 | 946 | -1.3 % (-4.2 a +2.4) |
| -300 MiB: sin fork (3.1.8) | 40 % | 69 % | 92 % | 53 / 110 / 117 | 13725 | 0.0 (0.0) | 0 | 54.98 | 9238 | 639 | +0.0 % (+0.0 a +0.0) |
| -300 MiB: fork 3.0 (cuenta vieja) | 41 % | 75 % | 94 % | 44 / 98 / 104 | 14856 | 4.1 (3.1) | 108 | 4.04 | 5767 | 926 | -2.3 % (-6.1 a +2.4) |
| -300 MiB: PRUEBA 1: 3.3 por defecto | 21 % | 50 % | 78 % | 12 / 95 / 102 | 9572 | 0.0 (0.0) | 0 | 34.78 | 7080 | 869 | -1.7 % (-4.9 a +2.4) |
| -300 MiB: PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 20 % | 50 % | 77 % | 12 / 95 / 102 | 9564 | 1.4 (0.8) | 80 | 35.07 | 7076 | 869 | -1.7 % (-4.9 a +2.4) |
| -450 MiB: sin fork (3.1.8) | 35 % | 64 % | 88 % | 44 / 106 / 115 | 12715 | 0.0 (0.0) | 0 | 50.67 | 9103 | 521 | +0.0 % (+0.0 a +0.0) |
| -450 MiB: fork 3.0 (cuenta vieja) | 33 % | 67 % | 90 % | 32 / 91 / 99 | 11689 | 2.6 (1.5) | 105 | 4.82 | 6796 | 846 | -2.3 % (-6.8 a +3.6) |
| -450 MiB: PRUEBA 1: 3.3 por defecto | 15 % | 41 % | 71 % | 7 / 91 / 98 | 8309 | 0.0 (0.0) | 0 | 30.23 | 8028 | 777 | -1.9 % (-5.5 a +2.6) |
| -450 MiB: PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 15 % | 40 % | 69 % | 7 / 91 / 98 | 8300 | 1.0 (0.6) | 79 | 30.51 | 8026 | 777 | -1.9 % (-5.4 a +2.6) |
| -600 MiB: sin fork (3.1.8) | 32 % | 58 % | 84 % | 37 / 105 / 113 | 12079 | 0.0 (0.0) | 0 | 48.42 | 8372 | 411 | +0.0 % (+0.0 a +0.0) |
| -600 MiB: fork 3.0 (cuenta vieja) | 26 % | 61 % | 86 % | 24 / 87 / 97 | 10408 | 1.6 (0.8) | 105 | 4.77 | 7697 | 750 | -2.3 % (-7.1 a +3.9) |
| -600 MiB: PRUEBA 1: 3.3 por defecto | 13 % | 35 % | 63 % | 5 / 88 / 97 | 7608 | 0.0 (0.0) | 0 | 27.89 | 8719 | 673 | -2.0 % (-5.6 a +2.6) |
| -600 MiB: PRUEBA 2: 3.3 + RECLAIM + SQUEEZE | 13 % | 35 % | 62 % | 5 / 88 / 97 | 7601 | 0.9 (0.5) | 80 | 28.01 | 8717 | 673 | -2.0 % (-5.6 a +2.6) |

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
| primero las muertas, reclaim 50 %: sin fork (3.1.6) | 81 % | 97 % | 100 % | 62 / 111 | 13 / 111 | 74 | 0 | 0.0 (0.0) | 48.59 | 6777 | +0.0 % (+0.0 a +0.0) |
| primero las muertas, reclaim 50 %: sin fork (3.1.8) | 55 % | 85 % | 98 % | 71 / 114 | 70 / 114 | 124 | 189 | 0.0 (0.0) | 59.58 | 7723 | -1.0 % (+0.4 a -3.6) |
| primero las muertas, reclaim 50 %: 3.1 | 60 % | 87 % | 98 % | 63 / 104 | 20 / 101 | 83 | 0 | 5.6 (3.9) | 6.44 | 3794 | -2.0 % (-3.5 a -0.7) |
| primero las muertas, reclaim 50 %: 3.2: PRUEBA 1 sobre 3.1.6 | 60 % | 87 % | 98 % | 58 / 103 | 10 / 101 | 65 | 0 | 0.0 (0.0) | 29.32 | 4214 | -1.3 % (-3.1 a +0.7) |
| primero las muertas, reclaim 50 %: PRUEBA 1 (3.3 por defecto) | 41 % | 70 % | 92 % | 55 / 102 | 53 / 102 | 101 | 189 | 0.0 (0.0) | 43.39 | 4850 | -2.2 % (-3.0 a -2.0) |
| primero las muertas, reclaim 50 %: PRUEBA 1 sin dormir (`CLANCY_NATIVE_PICTURES_SLEEP=0`) | 60 % | 87 % | 98 % | 57 / 103 | 10 / 101 | 64 | 0 | 0.0 (0.0) | 29.98 | 4214 | -1.3 % (-3.1 a +0.8) |
| primero las muertas, reclaim 50 %: PRUEBA 1 quieta (sin dormir ni reclaim) | 64 % | 88 % | 98 % | 97 / 120 | 93 / 118 | 181 | 0 | 0.0 (0.0) | 0.00 | 3815 | -4.9 % (-4.6 a -7.6) |
| primero las muertas, reclaim 50 %: PRUEBA 2 sin owner | 36 % | 65 % | 88 % | 55 / 102 | 54 / 102 | 101 | 189 | 3.2 (2.1) | 48.58 | 4770 | -2.2 % (-3.0 a -2.0) |
| primero las muertas, reclaim 50 %: PRUEBA 2 | 40 % | 69 % | 90 % | 55 / 102 | 54 / 102 | 101 | 189 | 3.3 (2.0) | 46.38 | 4847 | -2.2 % (-3.0 a -2.0) |
| primero las muertas, reclaim 100 %: sin fork (3.1.6) | 73 % | 96 % | 100 % | 30 / 64 | 1 / 3 | 11 | 0 | 0.0 (0.0) | 27.79 | 6777 | +0.0 % (+0.0 a +0.0) |
| primero las muertas, reclaim 100 %: sin fork (3.1.8) | 22 % | 52 % | 80 % | 4 / 17 | 3 / 14 | 16 | 189 | 0.0 (0.0) | 9.20 | 7723 | +0.4 % (+1.0 a -0.3) |
| primero las muertas, reclaim 100 %: 3.1 | 57 % | 85 % | 97 % | 27 / 85 | 7 / 60 | 53 | 0 | 6.9 (4.9) | 6.01 | 4049 | -2.9 % (-3.8 a -3.0) |
| primero las muertas, reclaim 100 %: 3.2: PRUEBA 1 sobre 3.1.6 | 57 % | 86 % | 98 % | 24 / 64 | 2 / 6 | 14 | 0 | 0.0 (0.0) | 18.91 | 4310 | -1.7 % (-3.2 a -0.2) |
| primero las muertas, reclaim 100 %: PRUEBA 1 (3.3 por defecto) | 29 % | 59 % | 84 % | 4 / 23 | 4 / 20 | 16 | 189 | 0.0 (0.0) | 5.83 | 5305 | -1.3 % (-2.4 a -0.4) |
| primero las muertas, reclaim 100 %: PRUEBA 1 sin dormir (`CLANCY_NATIVE_PICTURES_SLEEP=0`) | 57 % | 86 % | 98 % | 23 / 64 | 1 / 6 | 14 | 0 | 0.0 (0.0) | 19.24 | 4312 | -1.7 % (-3.1 a -0.2) |
| primero las muertas, reclaim 100 %: PRUEBA 1 quieta (sin dormir ni reclaim) | 64 % | 88 % | 98 % | 97 / 120 | 93 / 118 | 181 | 0 | 0.0 (0.0) | 0.00 | 3815 | -6.8 % (-5.3 a -11.8) |
| primero las muertas, reclaim 100 %: PRUEBA 2 sin owner | 15 % | 40 % | 66 % | 3 / 14 | 2 / 12 | 12 | 189 | 3.7 (3.1) | 6.90 | 5304 | -1.2 % (-2.4 a -0.1) |
| primero las muertas, reclaim 100 %: PRUEBA 2 | 24 % | 51 % | 75 % | 4 / 17 | 3 / 15 | 14 | 189 | 4.3 (3.2) | 6.32 | 5301 | -1.3 % (-2.4 a -0.2) |
| ninguna muerta entre lo que sale, reclaim 50 %: sin fork (3.1.6) | 65 % | 90 % | 99 % | 97 / 118 | 97 / 118 | 232 | 0 | 0.0 (0.0) | 92.70 | 6777 | +0.0 % (+0.0 a +0.0) |
| ninguna muerta entre lo que sale, reclaim 50 %: sin fork (3.1.8) | 51 % | 82 % | 98 % | 91 / 118 | 91 / 118 | 198 | 189 | 0.0 (0.0) | 90.04 | 7723 | +1.6 % (+1.4 a +2.5) |
| ninguna muerta entre lo que sale, reclaim 50 %: 3.1 | 55 % | 80 % | 96 % | 90 / 110 | 90 / 110 | 213 | 0 | 3.9 (2.5) | 6.54 | 3540 | -1.2 % (-3.2 a +1.4) |
| ninguna muerta entre lo que sale, reclaim 50 %: 3.2: PRUEBA 1 sobre 3.1.6 | 51 % | 79 % | 95 % | 89 / 110 | 89 / 110 | 192 | 0 | 0.0 (0.0) | 58.97 | 4000 | -0.4 % (-2.8 a +3.0) |
| ninguna muerta entre lo que sale, reclaim 50 %: PRUEBA 1 (3.3 por defecto) | 42 % | 71 % | 92 % | 76 / 108 | 76 / 108 | 154 | 189 | 0.0 (0.0) | 55.73 | 4683 | +1.0 % (-1.9 a +6.0) |
| ninguna muerta entre lo que sale, reclaim 50 %: PRUEBA 1 sin dormir (`CLANCY_NATIVE_PICTURES_SLEEP=0`) | 51 % | 79 % | 95 % | 89 / 110 | 89 / 110 | 191 | 0 | 0.0 (0.0) | 60.73 | 4001 | -0.4 % (-2.8 a +3.1) |
| ninguna muerta entre lo que sale, reclaim 50 %: PRUEBA 1 quieta (sin dormir ni reclaim) | 64 % | 88 % | 98 % | 97 / 120 | 97 / 120 | 248 | 0 | 0.0 (0.0) | 0.00 | 3815 | -2.2 % (-3.6 a -1.2) |
| ninguna muerta entre lo que sale, reclaim 50 %: PRUEBA 2 sin owner | 34 % | 63 % | 85 % | 76 / 108 | 76 / 108 | 155 | 189 | 2.2 (1.3) | 70.27 | 4599 | +1.0 % (-2.0 a +5.9) |
| ninguna muerta entre lo que sale, reclaim 50 %: PRUEBA 2 | 40 % | 69 % | 90 % | 76 / 108 | 76 / 108 | 154 | 189 | 2.5 (1.4) | 59.49 | 4678 | +1.0 % (-1.9 a +6.0) |
| ninguna muerta entre lo que sale, reclaim 100 %: sin fork (3.1.6) | 0 % | 0 % | 0 % | 0 / 1 | 0 / 1 | 2 | 0 | 0.0 (0.0) | 14.49 | 6777 | +0.0 % (+0.0 a +0.0) |
| ninguna muerta entre lo que sale, reclaim 100 %: sin fork (3.1.8) | 0 % | 0 % | 0 % | 0 / 0 | 0 / 0 | 2 | 189 | 0.0 (0.0) | 9.51 | 7723 | +0.5 % (+1.0 a +0.1) |
| ninguna muerta entre lo que sale, reclaim 100 %: 3.1 | 42 % | 65 % | 89 % | 9 / 81 | 9 / 81 | 85 | 0 | 8.9 (6.3) | 5.68 | 4457 | -4.0 % (-3.9 a -5.9) |
| ninguna muerta entre lo que sale, reclaim 100 %: 3.2: PRUEBA 1 sobre 3.1.6 | 19 % | 47 % | 77 % | 5 / 16 | 5 / 16 | 16 | 0 | 0.0 (0.0) | 11.53 | 4509 | -1.9 % (-3.1 a -1.0) |
| ninguna muerta entre lo que sale, reclaim 100 %: PRUEBA 1 (3.3 por defecto) | 30 % | 59 % | 84 % | 4 / 23 | 4 / 23 | 19 | 189 | 0.0 (0.0) | 6.09 | 5303 | -1.7 % (-2.5 a -1.2) |
| ninguna muerta entre lo que sale, reclaim 100 %: PRUEBA 1 sin dormir (`CLANCY_NATIVE_PICTURES_SLEEP=0`) | 19 % | 47 % | 77 % | 5 / 16 | 5 / 16 | 16 | 0 | 0.0 (0.0) | 11.53 | 4509 | -1.9 % (-3.1 a -1.0) |
| ninguna muerta entre lo que sale, reclaim 100 %: PRUEBA 1 quieta (sin dormir ni reclaim) | 64 % | 88 % | 98 % | 97 / 120 | 97 / 120 | 248 | 0 | 0.0 (0.0) | 0.00 | 3815 | -9.0 % (-6.2 a -16.7) |
| ninguna muerta entre lo que sale, reclaim 100 %: PRUEBA 2 sin owner | 0 % | 0 % | 0 % | 0 / 0 | 0 / 0 | 1 | 189 | 0.0 (0.0) | 7.44 | 5329 | -1.1 % (-2.3 a +0.1) |
| ninguna muerta entre lo que sale, reclaim 100 %: PRUEBA 2 | 25 % | 52 % | 75 % | 3 / 18 | 3 / 18 | 15 | 189 | 4.8 (3.3) | 6.32 | 5301 | -1.6 % (-2.5 a -0.9) |
| primero las muertas, reclaim 50 %, duerme la mitad: sin fork (3.1.6) | 81 % | 97 % | 100 % | 62 / 111 | 13 / 111 | 74 | 0 | 0.0 (0.0) | 48.59 | 6777 | +0.0 % (+0.0 a +0.0) |
| primero las muertas, reclaim 50 %, duerme la mitad: sin fork (3.1.8) | 65 % | 91 % | 99 % | 66 / 114 | 60 / 114 | 108 | 126 | 0.0 (0.0) | 56.12 | 7472 | -0.6 % (+0.5 a -2.5) |
| primero las muertas, reclaim 50 %, duerme la mitad: 3.1 | 60 % | 87 % | 98 % | 63 / 104 | 20 / 101 | 83 | 0 | 5.6 (3.9) | 6.44 | 3794 | -2.0 % (-3.5 a -0.7) |
| primero las muertas, reclaim 50 %, duerme la mitad: 3.2: PRUEBA 1 sobre 3.1.6 | 60 % | 87 % | 98 % | 58 / 103 | 10 / 101 | 65 | 0 | 0.0 (0.0) | 29.32 | 4214 | -1.3 % (-3.1 a +0.7) |
| primero las muertas, reclaim 50 %, duerme la mitad: PRUEBA 1 (3.3 por defecto) | 48 % | 74 % | 93 % | 57 / 103 | 44 / 102 | 90 | 126 | 0.0 (0.0) | 39.10 | 4722 | -1.8 % (-2.9 a -1.2) |
| primero las muertas, reclaim 50 %, duerme la mitad: PRUEBA 1 sin dormir (`CLANCY_NATIVE_PICTURES_SLEEP=0`) | 60 % | 87 % | 98 % | 57 / 103 | 10 / 101 | 64 | 0 | 0.0 (0.0) | 29.98 | 4214 | -1.3 % (-3.1 a +0.8) |
| primero las muertas, reclaim 50 %, duerme la mitad: PRUEBA 1 quieta (sin dormir ni reclaim) | 64 % | 88 % | 98 % | 97 / 120 | 93 / 118 | 181 | 0 | 0.0 (0.0) | 0.00 | 3815 | -4.9 % (-4.6 a -7.6) |
| primero las muertas, reclaim 50 %, duerme la mitad: PRUEBA 2 sin owner | 43 % | 69 % | 90 % | 56 / 103 | 46 / 102 | 89 | 126 | 3.9 (2.9) | 47.82 | 4551 | -1.9 % (-3.0 a -1.1) |
| primero las muertas, reclaim 50 %, duerme la mitad: PRUEBA 2 | 47 % | 73 % | 92 % | 56 / 103 | 45 / 102 | 90 | 126 | 4.0 (2.6) | 41.77 | 4718 | -1.8 % (-2.9 a -1.2) |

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
