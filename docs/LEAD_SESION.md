# Frente "sesión larga": los fps que caen con el tiempo

Rama `v2-lead-sesion` (desde `v2-184`). Etiquetas: **MEDIDO** (sale de un log), **INFERIDO** (se deduce de
mediciones), **SUPUESTO** (sin medir).

## 1. Qué se midió y cómo

Logs (PC del usuario, solo lectura): Clancy 1.8.2 vanilla `play.log` (2 h 44), leapfrog 2.1.0
`play.lib_conservador.log` (80 min), leapfrog 2.0.0 `play.ronda2b.log` (108 min, log de 41 min de juego útil), Clancy
1.8.4 `play.log` (15 min, todavía no es la partida larga).

El problema de comparar "fps al principio contra fps al final" es que la escena cambia. Por eso se normaliza: en
cada tramo de 10 min se ajusta `ms/frame = a + b·draws` sobre las líneas de 5 s del mundo (draws ≥ 1500, fps < 45)
y se toma el valor en 4000 draws (**ms@4000**). Todo el juego depende de la GPU (la placa figura "~100% busy" en
todas las líneas del mundo, el CPU prepara en 1,5–2,7 ms), así que ms@4000 mide cuánto tarda la GPU en una escena
"tipo". La herramienta es `tools/leapfrog/sesion_larga.py <play.log> [min]` (solo biblioteca estándar).

## 2. Resultado: la degradación es real, sigue al tiempo DE JUEGO y no al de menú

Clancy 1.8.2 vanilla, MEDIDO (tramos de 10 min desde el arranque; "—" = menú/pausa, 60 fps con 84–114 draws):

| min | estado | ms@4000 | fps@4000 | espera GPU ms | own / budget MB | shared MB | privada MB | rechazos streaming /s (máx) |
|---:|---|---:|---:|---:|---|---:|---:|---:|
| 0 | juego | 43,1 | 23,2 | 10,0 | 7469 / 6690 | 978 | 8301 | 1,8 k |
| 10 | juego | 44,4 | 22,5 | 10,7 | 7633 / 6690 | 914 | 9226 | 455 k |
| 20–55 | pausa 40 min | — | — | — | 7633 / 6690 | 914 | ~9100 | — |
| 60 | juego | **41,9** | **23,9** | 12,2 | 7527 / 6690 | 921 | 9270 | 977 k |
| 70 | juego | 49,3 | 20,3 | 12,0 | 7386 / 6690 | 1045 | 8866 | 252 k |
| 90 | juego | 55,4 | 18,0 | 15,4 | 7621 / 6690 | 1047 | 10397 | 751 k |
| 100 | juego | 55,3 | 18,1 | 14,9 | 7755 / 6690 | 919 | 9539 | 960 k |
| 105–140 | pausa 40 min | — | — | — | 7755 / 6690 | 919 | 9539 | — |
| 140 | juego | **60,5** | **16,5** | 12,2 | 7792 / 6690 | 919 | 9694 | — |
| 150 | juego | 56,9 | 17,6 | 15,3 | 7636 / 6687 | 919 | 10391 | 1,7 M |
| 160 | juego | 57,0 | 17,5 | 16,5 | 7420 / 6703 | 921 | 10485 | 1,2 M |

Forks (MEDIDO, ms@4000): 2.1.0 lib_conservador 49,4 → 61,4 (min 10) → 65,9 (20) → 65,1 (60) → 61,6 (70);
2.0.0 ronda2b 54,1 → 64,7 (10) → 64,2 (20) → 69,2 (30). Clancy 1.8.4, primeros 15 min: 37,9.

Lectura:
- MEDIDO: el tiempo de GPU de una escena tipo sube ~30–35 % (43 → 57 ms en 1.8.2; 49 → 65 en 2.1.0) y se
  estabiliza; no se derrumba. El CPU no cambia.
- MEDIDO: tras la primera pausa de 40 min (19 min de juego acumulados) 1.8.2 sigue en 42 ms: la "vuelta a 23,6 fps"
  que se vio no fue una recuperación, todavía no se había degradado. INFERIDO: lo que degrada es el **tiempo de
  juego acumulado** (entre los minutos ~20 y ~45 de juego), no el reloj: 40 min de menú no degradan.
- MEDIDO: la segunda pausa de 40 min (min 105–140) **no** recupera (60,5 ms al volver). INFERIDO: la pausa no
  deshace nada; solo reiniciar el juego lo deshace.
- En los forks la caída llega antes (10 min): partían ya con más carga (2.0.0 sobre 1.7.5, 2.1.0 con liberador).

## 3. Hipótesis

**(a) Acumulación en estructuras de la capa — DESCARTADA para lo que el log cuenta; abierta para lo que no.**
MEDIDO, sin cambio que acompañe a ms@4000: copias del título 6200–6970 (≈800 MB) constantes; copias mapeadas de
buffers 560 MB constantes; pools de la capa en la placa 5,5–5,9 GB oscilando con la escena; tiempo de CPU
constante (una caché o lista que crece sin cota encarece primero al CPU, y no pasa). "En la placa fuera de pools"
crece 1136 → 1650 al entrar al mundo y luego solo 1720 → 1860 (+140 MB en 2 h): no sigue a la degradación.
"Borrador de enlaces, tablas" 175 → 246 MB, pequeño. La memoria privada del proceso oscila ±800 MB con la escena
(8,3 → 10,5 GB con tendencia +1–1,5 GB); no correlaciona con ms@4000 (min 70: 8,9 GB y 49 ms; min 60: 9,3 GB y 42 ms)
y no es memoria que la GPU lea. Sin medir hasta esta rama: dispatches, barreras, BLAS/TLAS de trazado de rayos
vivos y construidos por frame — la sonda los agrega.

**(b) Residencia de WDDM — PROBABLE, no confirmable con el log actual.** MEDIDO: desde el minuto ~7 el uso propio
está 0,7–1,1 GB **sobre** el budget (7,4–7,8 GB contra 6,69) toda la partida y la RAM compartida en uso es ~920–1050
MB. Con la placa sobre budget, el administrador de memoria de video (VidMm) deja en la RAM del sistema lo que
considera frío y la GPU lo lee por PCIe (la RX 6600 va a x8). INFERIDO: si con el tiempo de juego lo que queda en la
RAM del sistema pasa a ser algo caliente (lo rotado por el streaming del título y por los ~1300 heaps de buffers
liberados y rehechos), el frame se encarece sin que cambie ningún total, que es lo que se ve. Además, MEDIDO: "libre
dentro de los heaps de la capa en la placa" es 760–1550 MB: espacio comprometido y vacío que cuenta para el budget.
Es el terreno del líder VRAM; aquí no se tocó.

**(c) Térmico / frecuencia — ABIERTA, sin datos hasta esta rama.** Ningún log trae reloj ni temperatura de la placa.
A favor: la caída llega tras 10–40 min de carga plena y se estabiliza (perfil de calentamiento). En contra: 40 min
de menú no "enfrían" lo perdido (min 140), aunque el menú tiene la placa ~73% ocupada a 60 fps, que no es reposo.
La sonda nueva registra reloj, reloj máximo, reloj de memoria, temperatura y su punto de aviso, ventilador y potencia.

**(d) Más trabajo de GPU por frame — PARCIAL.** MEDIDO: draws por frame comparables (normalizados). MEDIDO: los
rechazos del streaming del título suben con el tiempo de juego (1,8 k/s al inicio → 0,5–1,7 M/s desde el minuto
69), pero 1.8.4 arranca con 2,6 M/s y 26 fps: los rechazos no cuestan GPU por sí (INFERIDO). Falta medir dispatches,
barreras y RT por frame: los agrega la sonda.

## 4. Cambios en la rama (todo apagado por defecto)

| Flag | Qué hace | Riesgo |
|---|---|---|
| `CLANCY_FORK_SESSION_PROBE=1` | Línea `fork session probe` por minuto: ms/frame por 1000 draws del mundo; dispatches, barreras del título, builds/updates/top-level de RT por frame; estructuras RT vivas y MB; reloj de la placa y su máximo, reloj de memoria, temperatura y aviso, ventilador, potencia (`D3DKMTQueryAdapterInfo`, como el panel de rendimiento, sin bibliotecas de terceros); commit, working set y handles del proceso. | Nulo: lecturas una vez por minuto y una suma atómica por llamada de barreras. |
| `CLANCY_FORK_PAUSE_CAP=30` (10–240) | Tras 5 s de frames con menos de 500 draws (pausa, carga, menú), retiene los presents a ese ritmo; el primer frame del mundo lo levanta. Es la mitigación de (c) y baja la carga de la pausa (hoy ~73% de la placa a 60 fps durante 40 min). | Bajo: solo espera antes del present (como un limitador), máx. 100 ms; no toca memoria. |

Archivos: `crates/clancy-gpu/src/forksesion.rs` (nuevo, con pruebas), una línea en `host.rs` (alimenta la sonda),
`list.rs` (cuenta barreras), `queue.rs` (el tope en el present), `rt.rs` (`fork_counts`, lectura de contadores),
`overlay/sensors.rs` + `overlay.rs` (`fork_card`, lectura única de la placa). Ningún archivo de heaps/residencia/streaming.

Mitigación de (a) "limpieza periódica": **no se implementó** porque los datos no muestran una estructura de la capa
que crezca con la degradación; soltar cosas a ciegas en una pausa arriesga más de lo que promete. Si la sonda
muestra que crecen las estructuras RT vivas o el trabajo por frame, el siguiente paso es acotarlo ahí.

## 5. Plan de corrida en la PC (el usuario corre; nosotros leemos)

Build: artefacto del CI de esta rama. En `bin\clancy-fork.env` agregar:

- Corrida A (diagnóstico, ≥ 90 min, jugar 30 + pausa 15 + jugar 45): `CLANCY_FORK_SESSION_PROBE=1`.
- Corrida B (mitigación, misma rutina): `CLANCY_FORK_SESSION_PROBE=1` y `CLANCY_FORK_PAUSE_CAP=30`.

Después: `python sesion_larga.py logs\play.log 10` (desde la carpeta de la versión). Qué mirar:

1. ms@4000 contra el tiempo de juego (¿sube de ~43 a ~57 como en 1.8.2?).
2. Sección 4 de la herramienta: si `mhz` cae respecto de `max_mhz` y `celsius` sube mientras sube ms@4000 →
   **térmico/potencia** (confirmaría (c); la solución es del lado de la PC: curva de ventilador / límite de
   potencia; el tope de pausa ayuda poco).
3. Si el reloj se mantiene y suben `disp`, `barr`, `rt_t`, `rt_alive` → **trabajo por frame** (a/d), acotar ahí.
4. Si nada de eso cambia → **residencia (b)**: pasar al líder VRAM la tabla (own sobre budget + "libre en heaps").
5. En B: comparar ms@4000 al volver de la pausa contra A, y `pause cap: N presents held` (> 0 en pausas).
