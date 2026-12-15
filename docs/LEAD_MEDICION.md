# Frente MEDICIÓN Y AJUSTE (rama `v2-lead-medicion`)

Qué hay acá: cómo medir una corrida de forma comparable, cómo correr un benchmark de 10 minutos
que se pueda repetir, tres perfiles de configuración para placas de 8 GB, y la matriz de prueba
mínima para confirmarlos. Cada número va marcado: **MEDIDO** (sale de un log), **INFERIDO**
(cálculo o modelo sobre lo medido) o **SUPUESTO** (sin medir).

Para los otros frentes (VRAM, SHADERS, SESIÓN LARGA): la sección 1.3 dice qué campo mirar.

---

## 1. Análisis comparable: `tools/leapfrog_analisis.py`

Solo Python 3 (sin librerías), lee los `play.log` que el juego ya escribe. Nada nuevo en el juego.

```
py -3 tools\leapfrog_analisis.py LOG[=ETIQUETA] [LOG[=ETIQUETA] ...] [--html informe.html] [--json datos.json]
      [--bench [--ventana 10]] [--desde HH:MM:SS --hasta HH:MM:SS] [--draws 1000]
```

- Texto por consola, `--html` un informe **autocontenido** (SVG propio, sin internet, con tooltip
  al pasar el mouse, modo claro/oscuro) y `--json` los mismos números para otras herramientas.
- `--bench`: recorta cada log a 10 min desde la primera línea del mundo (para logs del benchmark).
- Si al lado del log hay `<nombre>.bench.json` (lo escribe la cabina, sección 2), toma de ahí la
  etiqueta, el perfil y los ajustes.

Ejemplos:

```
py -3 tools\leapfrog_analisis.py Clancy-1.8.2\logs\play.log=c182 leapfrog-2.1.0\logs\play.log=lf210 --html comp.html
py -3 tools\leapfrog_analisis.py logs\bench\*.log --bench --html bench.html      (PowerShell expande el *)
```

Salida de ejemplo con los logs reales de la RX 6600: `docs/medicion/analisis_ejemplo.html`
(y `.txt`). El zip de la release lleva el script en `tools\`.

### 1.1 Qué mide (todo MEDIDO salvo lo marcado)

Una muestra por línea `N fps, N ms/frame (...), N draws/frame` (~cada 5 s; fps = Presents del
juego, **sin** las imágenes de FG). A cada muestra se le pega la línea de `times between presents`
anterior (p99), la de `card memory` (VRAM propia, budget, compartida = **desborde a RAM**) y la
última de XeSS/FSR FG. Series lentas: memoria privada del proceso (`clancy_gpu::shadow`, cada
60 s), rechazos del pager (acumulados o "in the last 60 s"), pausas del pager, cortes de escena
(`sessionwatch`). "En el mundo" = más de 1000 draws/frame (`WORLD_DRAWS`).

**Dispatches: no están en el log** (MEDIDO: ninguna línea los cuenta), así que la carga de escena
se mide solo con draws/frame.

### 1.2 Normalización por escena (INFERIDO)

- Muestras del mundo en **bins de draws/frame**: 1k-2k, 2k-3k, 3k-3.5k, ... 7k-8k, 8k+. Por bin, la
  mediana de ms/frame (bins con ≥ 6 muestras).
- **fps estándar**: 1000 / ms medio sobre la **mezcla estándar** de escenas (% por bin de las tres
  sesiones largas de la RX 6600, 2546 muestras: `STD_MIX`). Un bin que falta se toma del ajuste
  lineal ms = a + b·draws si cae en el rango de la corrida; si no, no hay fps estándar (típico de un
  benchmark quieto en un lugar: ahí vale la mediana cruda).
- **fps normalizado**: lo mismo sobre la mezcla común de las corridas que se comparan.
- **fps a 4000 / 6000 draws** y **ms extra por cada 1000 draws** (pendiente del ajuste).
- **Índice de escena** por muestra = ms esperado para su bin (en la misma corrida) / ms observado.
  Su **tendencia** (mínimos cuadrados, % por hora) y **final vs inicio** (últimos 15 min contra los
  primeros 15 si el mundo dura ≥ 40 min; si dura 10-40 min, segunda mitad contra la primera) son la
  degradación **corregida por escena**: una escena más cargada no la mueve.
- VRAM sobre el budget al inicio y al final de esas mismas ventanas.

La cabina (`apps/clancy-launcher/src/lastrun.rs`) hace exactamente el mismo cálculo; el test
`tools/tests_medicion/test_leapfrog_analisis.py` (en CI) y `lastrun::tests::the_trend_is_corrected_by_scene`
dan el mismo fps estándar (19,169112) sobre el mismo log sintético, y sobre los 4 logs reales los
dos dan lo mismo (verificado a mano: 18,47 / 15,36 / 16,63; tendencias −11,7 / −12,4 / −0,8 %/h).

### 1.3 Para cada frente

| Frente | Qué mirar | Campo JSON |
|---|---|---|
| VRAM | VRAM sobre budget (mediana, inicio, final), desborde a RAM, memoria privada, rechazos del pager | `vram_over_mb`, `over_first`, `over_last`, `shared_mb`, `private_max`, `refusals_per_min` |
| SHADERS | fps por bin (curva "fps por carga de escena"), `ms_per_1k_draws`, `fps_at_4k/6k`, espera a la GPU | `bins`, `ms_per_1k_draws`, `gpu_ms` |
| SESIÓN LARGA | índice corregido por escena vs tiempo (gráfico), tendencia %/h, final vs inicio | `trend_pct_h`, `drop_pct`, `drop_window`, `raw_first/last` |
| Todos (A/B) | `fps_norm` entre las corridas comparadas; para efectos < 3 %, CLANCY_AB (`tools/bench_ruta.md`) | `fps_norm`, `fps_std` |

### 1.4 Lo que dicen los logs que ya hay (RX 6600, 2560×1440, FSR rendimiento, XeSS 2×, series-s)

| Corrida | fps estándar | tendencia | final vs inicio | VRAM sobre budget inicio → final | desborde RAM |
|---|---|---|---|---|---|
| Clancy 1.8.2 (164 min de log, 54 en el mundo) | 18,5 | −11,7 %/h | −22 % (crudos 23,1 → 17,2) | +738 → +1035 MB | 919 MB |
| leapfrog 2.1.0 lib. conservador (sobre 1.8.2) | 15,4 | −12,4 %/h | −8 % | +838 → +1022 MB | 1281 MB |
| leapfrog 2.0.0 sin liberador (sobre 1.7.5) | 16,6 | −0,8 %/h | −4,5 % | +968 → +1086 MB | 1297 MB |

MEDIDO: la VRAM está **por encima del budget el 100 % del tiempo en el mundo** en las tres; el
sobrante crece ~100-300 MB a lo largo de la sesión. INFERIDO: (a) la mayor parte de la "caída con
el tiempo" de 1.8.2 sigue estando después de corregir por escena (−22 %), y el gráfico del índice
muestra que los **primeros ~10 min rinden 1,2-1,5×** lo normal de esa corrida (arranque con VRAM
vacía): comparar corridas cortas contra largas sin ventana fija engaña; (b) **leapfrog 2.1.0 con
HEAP_SPLIT+COPIES_PC+LIBERADOR rinde ~17 % menos que Clancy 1.8.2 a la misma mezcla de escenas**
(misma base 1.8.2) y desborda ~360 MB más a RAM: candidato fuerte a que COPIES_PC (copias en
memoria del PC) cueste GPU leyendo por PCIe. Son sesiones distintas: confirmarlo con el
benchmark (matriz, corridas F/G).

---

## 2. Benchmark repetible de 10 minutos

### 2.1 Qué ofrece el código (investigado)

- **No hay** replay, cámara fija, ruta grabada ni modo benchmark del juego en Clancy/leapfrog
  (MEDIDO: búsqueda de `CLANCY_*` en `crates/` y `apps/clancy`).
- **Sí hay `CLANCY_INPUT_SCRIPT`** (de Clancy, `crates/clancy-hle/src/modules/gameinput/script.rs`):
  un pad virtual en el slot 0 con pasos temporizados (`h<seg>` = segundos desde que el juego recibe
  input, después de la espera por pipelines). Mueve sticks/botones; no toca el juego. El path no
  entra en la identidad del cache de pipelines (no recompila).
- `CLANCY_AB` (alternar una variable en vivo cada N s) y `sessionwatch` (resumen por minuto y por
  corte de escena) siguen sirviendo para A/B en el mismo lugar.

### 2.2 Modo benchmark de la cabina

Rendimiento → **Medición y perfiles** → **Jugar benchmark**:

1. Juega con los ajustes de ahora (el perfil elegido o los que haya) y agrega
   `CLANCY_INPUT_SCRIPT=logs\bench\script.txt` si **"Cámara girando sola"** está prendido (por
   defecto): `h60 stick r 0.35 0` … `h780 stick r 0 0` = la cámara gira lenta desde 60 s después del
   menú hasta el minuto 13; ningún botón.
2. Escribe `logs\play.bench.json` (etiqueta `<fecha>_<perfil>`, perfil, consola, ajustes).
3. La próxima vez que se abre la cabina (o en el próximo JUGAR) copia `play.log` y la etiqueta a
   `logs\bench\<fecha>_<perfil>.log` / `.bench.json` (solo si el juego escribió el log después de la
   etiqueta y no hay un juego corriendo). Un JUGAR normal no queda etiquetado.

SUPUESTO a confirmar en la 1ª corrida: que el stick derecho no mueva nada en los menús de carga
(si molesta, apagar "Cámara girando sola" y quedarse quieto a mano).

### 2.3 Protocolo (10 min, el usuario lo corre)

1. Una partida guardada fija para benchmark: copiar su carpeta `data\<titleid>\saves` aparte una
   vez y restaurarla antes de cada corrida (el streaming depende de dónde se carga).
2. Cache de shaders caliente (la primera corrida después de cambiar de versión no cuenta).
3. PC en el mismo estado (sin navegador/Discord/overlays; mismo driver).
4. Elegir el perfil, **Jugar benchmark**, cargar la partida de benchmark enseguida, no tocar nada
   (la cámara gira sola) **12 minutos** desde que se controla al personaje, salir del juego.
5. Abrir la cabina (archiva el log) y comparar:
   `py -3 tools\leapfrog_analisis.py logs\bench\*.log --bench --html bench.html`.
6. Ruido: correr **dos veces** la misma config (A y A′ de la matriz). Una diferencia de
   `fps_norm` menor a la que hay entre A y A′ es ruido.

---

## 3. Perfiles para 8 GB (selector en la cabina)

Rendimiento → **Medición y perfiles** → Fluido / Equilibrado / Calidad. Escribe **solo** claves
que `launcher.ini` ya tiene (`console, resolution, upscaler, frame_generation, texture_detail,
stream_budget, rt_omm, quality_ultra`) y `CLANCY_COPY_SLAB` dentro de `extra` (sin tocar las otras
variables de `extra`). Antes del primer perfil guarda `launcher-perfil-respaldo.ini`; **Deshacer
perfil** lo restaura y lo borra (cambiar de un perfil a otro conserva el respaldo original). Nada se
aplica al juego hasta el próximo JUGAR. Código: `apps/clancy-launcher/src/medicion.rs` (tests).

**Desde 2.5.0 (base Clancy 1.9.0)** los tres perfiles dejan el pool de streaming en **automático** (`default`: 3000 MB
y elástico en placas de 8 GB; 1.9.0 midió 2500 peor y solo el automático es elástico) y **Equilibrado y Calidad no
tocan la resolución de salida** (la del jugador queda); solo Fluido la cambia a 1920×1080, y lo dice en su nombre y su
nota. La tabla de abajo es la de 2.3.0 (pool 2500/2800, salida 1440p fija): sus predicciones de VRAM son de entonces.

| | Fluido | Equilibrado | Calidad | Config de referencia (1.8.2) |
|---|---|---|---|---|
| consola | series-s | series-s | series-s | series-s |
| salida | 1920×1080 | 2560×1440 | 2560×1440 | 2560×1440 |
| escalador (interna) | FSR calidad (1280×720) | FSR rendimiento (1280×720) | FSR equilibrado (1485×835) | FSR rendimiento (1280×720) |
| FG | XeSS 2× | XeSS 2× | XeSS 2× | XeSS 2× |
| texturas | 2 niveles abajo | 2 niveles abajo | 1 nivel abajo | 1 nivel abajo |
| pool streaming | 2500 MB | 2500 MB | 2800 MB | 2800 MB |
| OMM / ultra | on / off | on / off | on / off | on / off |
| CLANCY_COPY_SLAB | 0 | (sin tocar) | (sin tocar) | (por defecto 1) |
| **VRAM en uso (INFERIDO)** | 6,6-7,0 GB (−500 a −900 MB) | 7,1-7,3 GB (−300 a −500) | 7,5-7,8 GB (0 a +200) | 7,54 GB MEDIDO, budget 6,69 |
| **fps reales (INFERIDO)** | 21-24 (img/s 42-48) | 18-21 (36-42) | 15-17 (30-34) | 18,5 estándar / 19,5 mediana MEDIDO |

En qué se apoyan (INFERIDO salvo lo dicho): el desglose del layer en VRAM (MEDIDO, mediana 1.8.2):
objetos de textura 967 MB, texturas por streaming 791, geometría 708, copias de memoria del juego
734, grupo de alias (render targets) 722, RT 406, **libre dentro de los heaps del layer 971 MB**,
fuera de pools (swap chain, XeSS FG, FSR, driver) ~1,6-1,9 GB.
- Texturas 2 abajo: las texturas por streaming (~800 MB) bajan ~¾ por nivel en las mips grandes →
  −200 a −400 MB. Pool 2500: hasta −300 MB de techo, con más rechazos (detalle más bajo/tardío).
  El usuario ya juega así en 1.8.4 (corrida corta, MEDIDO: 6754 MB vs budget 6098; 20 fps a ~6300
  draws, 2 min de mundo: no alcanza para comparar). **Equilibrado = la config actual de 1.8.4.**
- Salida 1080p con la misma resolución interna: los buffers de salida, post y la FG de XeSS
  trabajan sobre 56 % de los píxeles → menos VRAM fuera de pools y menos GPU (la GPU está al 100 %).
  Costo: imagen más blanda en un monitor 1440p.
- `CLANCY_COPY_SLAB=0` (docs/environment-variables.md): cada copia en su propia asignación, "puede
  dejar más memoria libre en 8 GB"; apunta a esos ~970 MB libres dentro de heaps.
- FSR equilibrado: +36 % de píxeles internos → más GPU (−10 a −15 % fps) y más render targets.
- No entran en perfiles (no son claves conocidas del launcher o están en la pestaña "sin probar" de
  F10): `object_detail_distance`, sombras (`*_shadow_quality`, `rt_*_shadows`), `bvh_quality`.
  Candidatos para una segunda vuelta de la matriz desde F10.
- Series X vs S: X sube el pool del juego (6236 vs 3977 MB) y el detalle: en 8 GB empeora la VRAM
  (troubleshooting-and-crashes.md recomienda S en 6-8 GB). Los tres perfiles quedan en S.

## 4. Matriz de prueba mínima (benchmark de 10 min cada una, misma partida)

| # | Config | Para qué |
|---|---|---|
| A | Equilibrado (= la actual de 1.8.4) | base |
| A′ | Equilibrado otra vez | ruido de la medición |
| B | Fluido | ¿cumple −500 MB y +15 % fps? |
| C | Calidad | costo de la calidad |
| D | Fluido sin `CLANCY_COPY_SLAB=0` (sacarlo de `extra` a mano) | cuánto aporta COPY_SLAB |
| E | Equilibrado con FG apagada | costo de XeSS 2× en GPU y VRAM (fps reales con y sin FG) |
| F | Equilibrado en leapfrog con `CLANCY_FORK_COPIES_PC=1` | confirmar el −17 % visto en 2.1.0 |
| G | (opcional) una sesión de 60 min en Equilibrado, sin bench | tendencia corregida por escena para SESIÓN LARGA |

Orden sugerido A, B, C, A′, D, E, F (≈ 90 min). Comparar con
`py -3 tools\leapfrog_analisis.py logs\bench\*.log --bench --html matriz.html`; criterios:
`fps_norm` (o mediana si no hay), p10, `vram_over_mb`, `shared_mb`, rechazos del pager, y que no
haya caída. El perfil que gane queda como recomendado; las predicciones de la sección 3 se
reemplazan por lo MEDIDO.

## 5. Cabina: indicadores normalizados

- **FPS**: muestra el **fps estándar** (etiqueta "estándar") cuando la corrida tiene escenas
  suficientes; si no, la mediana cruda ("mediana"). Debajo, el peor 10 % y **"cayó N % en la
  partida" / "subió" / "estable"** (final vs inicio corregido por escena); ámbar si cayó ≥ 10 %. El
  tooltip da la mediana cruda, la tendencia %/h y los fps crudos al inicio y al final.
- **Memoria de video**: abajo, "última: +0,8 GB sobre el budget, en aumento" (mediana en el mundo;
  "en aumento"/"en baja" si el final difiere ≥ 100 MB del inicio); el tooltip agrega inicio, final y
  el desborde a RAM. Ámbar si estuvo sobre el budget.
- **Rendimiento → Última partida**: dos líneas nuevas (corregido por escena; VRAM sobre budget).

Capturas: `docs/medicion/cabina_perfiles.png`.
