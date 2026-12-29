# larp-leapfrog 3: ¿a dónde se va el cuadro entre el motor y la ventana?

Pregunta: en la sesión de 94 min del 28/12 (RX 6600 8 GB, 1080p de salida, FSR 4.1.2 Rendimiento 960x544, XeSS FG 2x, HDR, tope 40)
un cuadro real tarda ~38–47 ms, pero «los pases suman 15 ms» y el procesador trabaja ~3 ms. ¿Dónde están los otros ~20 ms?

**Respuesta corta: no hay 20 ms perdidos. La placa trabaja en nuestras listas ~90 % del cuadro.** El «15 ms» era una lectura
equivocada de una línea del log. El tope de fps, XeLL y el Present no frenan nada en el mundo: son el procesador *esperando* a la placa.

Etiquetas: **MEDIDO** (sale de un log), **INFERIDO** (se deduce de lo medido), **SUPUESTO** (sin dato).

## 1. Los números

Logs: `native.corrida1_1228.log` (94 min, XeSS FG 2x, tope 40) y `native.log` (7 min, sin FG, tope 30), motor 3.1.1.
Tabla de `python tools\leapfrog3\present.py <log>`; ms por cuadro real, mediana de tramos de 300 cuadros.

| Tramo | cuadros | cuadro | placa en nuestras listas | resto de la cola | dormido en el tope | dentro de `show`/Present | XeLL duerme |
|---|---|---|---|---|---|---|---|
| Mundo, FG 2x, tope 40 (frena: **gpu**) | 70 497 | 46,8 | **43,7** | 4,4 | **0,0** | 42,4 | 19,0 |
| Menús/pausa, tope 40 (frena: **cap**) | 54 901 | 25,0 | 4,6 | 20,5 | **24,3** | 0,6 | 0,0 |
| Mundo, sin FG, tope 30 (frena: **cap**) | 12 002 | 33,3 | 26,9 | 7,0 | **32,5** | 0,6 | – |
| Mundo, sin FG, placa al límite (frena: **gpu**) | 599 | 35,5 | 35,9 | ~1 | 1,2 | 34,3 | – |

- **MEDIDO — el origen del «15 ms»**: la línea `the card's time per frame over 8 frames` dice, por ejemplo (18:23:28):
  `the graphics queue worked 36.63 ms of 40.97 in 58 lists, 16.94 ms of it in 782 kinds more than these: | 3.998 ms ...`.
  Los 16,94 ms son **solo el resto** («782 tipos más que estos»); los 16 tipos listados suman 19,69. Total 36,63 ms de 40,97.
  En los 22 muestreos de mundo con FG de la sesión: trabajo 28,4–89,1 ms de un tramo de 32,7–93,3 ms (86–95 %).
- **MEDIDO — el tope no actúa en el mundo**: `pace: ... slept N ms in all` no sube nada en los tramos de mundo con FG (0,0 ms por
  cuadro) y sube 24,3 de cada 25 ms en los menús. El motor nunca llega a los 40 reales, así que nunca duerme.
- **MEDIDO — `handing the picture over 27–46 ms`** es el hilo que dibuja **bloqueado dentro de `Present`** del swap chain de XeSS,
  esperando a que la placa termine. `screen: ... ms in that` sube 42,4 ms por cuadro con FG y 0,6 ms con la placa holgada
  (sin FG y al tope de 30). Sin FG pero con la placa al límite (20:40:12) también sube a 34–35 ms: no es XeSS, es la cola llena.
- **MEDIDO — `asleep until the card was so far` (14,3 ms por cuadro)**: lo mismo, hilos del motor esperando un fence de la placa.
- **MEDIDO — XeLL** duerme el tick 19 ms de mediana (`XeLL: 300 sleeps before a tick, N ms each`), en *otro* hilo y **mientras la
  placa trabaja**: la cola gráfica sigue ocupada ~90 %, así que no quita cuadros. `xellSetSleepMode` va con intervalo mínimo 0
  (`xess.rs:461`), o sea sin límite propio de fps.

### Reparto de un cuadro típico de mundo con FG (41 ms, 18:23:28)

| Qué | ms | % | |
|---|---|---|---|
| Placa en listas del juego y nuestras | 36,6 | 89 % | MEDIDO |
| – de eso, `lists of our own` (FSR 4.1.2 + copias para XeSS + imagen a la ventana) | ≤ 2,2 | ≤ 5 % | MEDIDO (cota) |
| Resto de la cola: interpolación de XeSS FG + escritorio + ocio | 4,3 | 11 % | MEDIDO el total; INFERIDO que casi todo es XeSS |
| Tope de fps / pacing | 0,0 | 0 % | MEDIDO |
| Present, XeLL, fences | 0 de costo | – | son esperas en paralelo, MEDIDO |

El resto de la cola es 4,2–4,5 ms en 15 muestreos y 5,7–5,9 en los 7 de entre 19:05 y 19:25, **igual con cuadros de 33 que de 93 ms**:
es un costo fijo por cuadro y no ocio (el ocio crecería con el cuadro). Sin FG y con la placa al límite es ~1 ms.
INFERIDO: **XeSS FG cuesta 3,5–5 ms de placa por cuadro real** (~10 %).

## 2. Las hipótesis

| | Hipótesis | Veredicto |
|---|---|---|
| a | Costo de GPU sin medir de XeSS FG + FSR 4 | **Parcial, chico**: FG ≈ 3,5–5 ms (INFERIDO); FSR + copias ≤ 2,2 ms (MEDIDO). ≤ 7 de 41 ms. |
| b | El tope se aplica a la mitad con FG (tope 40 → 20 reales) | **Descartada** (MEDIDO + código). El tope es de cuadros **reales**: `pace.rs:27` (`length` = 1 s / tope) con `frames.rs:71` (`most()`), sin dividir por FG. Tope 40 + FG 2x = hasta 80 en pantalla. Solo `stay_under_screen` divide, y por los Hz del monitor (180: no llega a actuar). |
| c | XeLL retiene cuadros | **Descartada como pérdida** (MEDIDO): duerme en paralelo a la placa. |
| d | Present / swap chain / DWM | **Descartada como causa**: es contrapresión de la placa. *No medido*: el modo de presentación (flip directo o compuesto) con XeSS; el motor no lo pregunta con el swap chain de Intel (`screen.rs`, `says_how`). |
| e | Esperas por memoria fuera de la placa | **No como espera, sí como sospechosa del costo**: 4,0–6,1 GB «beside it» toda la sesión con el budget lleno. Ver 3. |

## 3. Entonces, ¿por qué 37–47 ms de placa a 960x544?

Eso ya no es presentación; queda para las líneas de memoria y de costo de pases. Dos datos de esta sesión:

- **MEDIDO**: a las 19:28 se sacó el ray tracing y se pasó a Ultra rendimiento (640x360). El cuadro de mundo pasó de 49,3 ms de
  mediana (472 muestras) a **69,9 ms** (138 muestras) con los mismos ~5 800–6 000 dibujos. Bajar la resolución **no** bajó el cuadro.
- **MEDIDO**: tiempo de cuadro contra MiB al lado de la placa: correlación −0,02; contra dibujos por cuadro: +0,22.
- INFERIDO: la placa no está limitada por píxeles. Candidatos (SUPUESTO hasta medir con `CLANCY_FORK_PASS_TIMES=1`): lectura de
  texturas/buffers desde memoria compartida por el bus, geometría/sombras (6 000 dibujos), estructuras de rayos, degradación con el tiempo.

## 4. Qué se agregó

Sin cambios de comportamiento: no se encontró error en el limitador ni espera evitable, así que no hay interruptor que lo «corrija».

### `leapfrog3: present:` — una línea por minuto (`CLANCY_FORK_PRESENT=0` la saca)

    leapfrog3: present: min=7 frames=1464 frame_ms=40.97 real_fps=24.4 shown_fps=48.8 gpu_ms=36.63 gpu_span_ms=40.97 gpu_gap_ms=4.34
      gpu_frames=600 limiter_ms=0.00 present_ms=35.40 handing_ms=36.00 card_wait_ms=14.30 latency_sleep_ms=8.90 cap=40 cap_ms=25.00
      fg=2x generated=1464 limit=gpu

Todo en ms **por cuadro real** del minuto (desde el primer cuadro del mundo; cuenta también menús abiertos después).

| Clave | Qué es |
|---|---|
| `frame_ms`, `real_fps`, `shown_fps` | cuadro real medio; fps reales; fps con los generados |
| `gpu_ms` / `gpu_span_ms` / `gpu_frames` | trabajo de la placa en nuestras listas de la cola gráfica, cuánto duraron esos cuadros y cuántos se midieron (los ~3 de cada 8 s en que el motor ya pone timestamps; `na` si ninguno) |
| `gpu_gap_ms` | `gpu_span_ms − gpu_ms`: lo que la cola no trabajó en nuestras listas. Con `limit=gpu` y FG prendida ≈ **costo de XeSS FG** (más escritorio) |
| `limiter_ms` | dormido en el tope de fps (`pace.rs`) |
| `present_ms` | dentro de `IDXGISwapChain::Present` (con XeSS: su swap chain; incluye esperar a la placa y su pacing) |
| `handing_ms` | todo `show` (armar la imagen para la ventana + Present); es el «handing the picture over» |
| `card_wait_ms` | hilos del motor dormidos hasta que la placa llega a un fence («asleep until the card was so far»; suma de hilos) |
| `latency_sleep_ms` | sueño antes del tick por baja latencia (XeLL con XeSS; Reflex/Anti-Lag si no) |
| `cap`, `cap_ms` | tope **efectivo de cuadros reales** ahora (ajuste, menú o `stay_under_screen`) y su período; `none` sin tope |
| `fg`, `generated` | cuántas imágenes por cuadro real se piden (`off`, `2x`…) y cuántas generadas llegaron a la ventana |
| `limit` | qué frena: `cap` (≥ 15 % del cuadro dormido en el tope), `gpu` (placa ≥ 80 % ocupada en nuestras listas), `present` (≥ 50 % en Present con la placa libre: FG, vsync o escritorio), `engine` (ninguna), `unknown` (placa sin medir) |

Costo: relojes del procesador alrededor de llamadas que ya se hacían y contadores atómicos; **no se le pide nada nuevo a la placa**.

### Costo del escalador y de las copias de FG

Ya estaba: con `CLANCY_FORK_PASS_TIMES=1`, la línea `leapfrog3: pass groups:` trae `gfx.upscaler=` (FSR/XeSS/DLSS), `gfx.framegen=`
(copias de profundidad y movimiento para XeSS) y `window.present=`. La interpolación de XeSS corre en listas de Intel, fuera de las
nuestras: no se puede ponerle timestamps sin tocar su biblioteca; su medida es `gfx_gap_ms` / `gpu_gap_ms` con la placa al límite.

### `tools/leapfrog3/present.py`

    python tools\leapfrog3\present.py logs\native.log [--all] [--json]

Resume las líneas `leapfrog3: present:` por lo que frena y por FG. **Sirve con logs viejos** (upstream 3.1.x): arma lo mismo con
`screen:`, `pace:`, `XeLL:`, `the card worked` y `the card's time per frame`, en tramos de 300 cuadros.

## 5. Configuración recomendada hoy (RX 6600)

- **Tope (`frame_rate`)**: no es el problema y no hay que subirlo «por FG». Con FG 2x dejá **30** (= 60 en pantalla) o 40 como ahora
  (= 80). Hoy la placa da 21–28 reales en el mundo, así que ningún tope ≥ 30 cambia los fps; 30 solo empareja los ratos livianos. INFERIDO.
- **XeSS FG 2x**: cuesta ~10 % de los cuadros reales (25 → ~28 sin FG, INFERIDO) y duplica lo que se ve. Dejarla es cuestión de gusto;
  por debajo de ~25 reales interpola mal. No es la causa del cuadro largo.
- **FSR 4.1.2 vs 3.1**: lo propio de un cuadro (FSR + copias) es ≤ 2,2 ms; cambiar a 3.1 da como mucho 1–2 ms (< 5 %). Quedate con el que se vea mejor.
- **No bajes a Ultra rendimiento**: en esta sesión no dio nada (MEDIDO).
- Lo que sí rinde está en memoria y en el costo de los pases (perfil `8gb`, `CLANCY_FORK_RT`, sombras/distancias), no en la presentación.

## 6. Protocolo corto (4 tramos de 2–3 min, parado en el mismo lugar)

Con el overlay de esta rama, `CLANCY_FORK_PASS_TIMES=1` en «Variables de entorno» del launcher. Cargá la partida, andá al lugar de
prueba, **no muevas la cámara**, y dejá 2 min 30 s por tramo (dos líneas `present:` enteras; la primera de cada tramo se descarta).
Los cambios se hacen desde F1 sin cerrar el juego.

| Tramo | Ajuste | Qué mirar en `leapfrog3: present:` |
|---|---|---|
| A | como jugás: tope 40, FG 2x, FSR 4 | `frame_ms`, `gpu_ms`, `gpu_gap_ms`, `limit` (se espera `gpu`, `limiter_ms=0`) |
| B | `frame_generation = off` | `frame_ms` y `gpu_gap_ms`: A − B = costo real de XeSS FG |
| C | FG 2x, `frame_rate = unlimited` | si `frame_ms` ≈ A y `limit=gpu`: el tope no importa (lo esperado) |
| D | FG 2x, tope 40, FSR 3.1 (`CLANCY_FSR_VERSION=3.1`; pide reiniciar: hacelo al final) | `pass groups: gfx.upscaler=` contra A |

Después: `python tools\leapfrog3\present.py logs\native.log --all` (antes de reabrir el juego, que borra el log).

Cómo leerlo: `limit=gpu` con `limiter_ms≈0` → la placa; no toques tope ni latencia. `limit=cap` → el tope frena: subilo si querés
más fps. `limit=present` → recién ahí sospechar de vsync/escritorio/FG. `gpu_gap_ms` mayor a ~6 con `limit=gpu` → FG cara: probá sin ella.

## 7. Lo que sigue sin saberse

- Cuánto de los 4,3–5,9 ms de `gap` es XeSS y cuánto escritorio/HDR (lo dice el tramo B).
- El modo de presentación real (flip independiente o compuesto por DWM) con ventana 2560x1440 sobre buffers 1080p en HDR.
- Qué pases se llevan los 37–47 ms y por qué no bajan con la resolución (hace falta una sesión con `CLANCY_FORK_PASS_TIMES=1`).
- Si los timestamps de nuestras listas incluyen tiempo que la placa le dedicó a otra cola (XeSS) por reparto: inflaría `gpu_ms`
  y achicaría `gap`; la suma no cambia.
- El build medido es 3.1.1; en 3.1.3 + fork no hay sesión todavía.
