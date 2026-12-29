# larp-leapfrog 3: a dónde va el cuadro de la GPU, y `CLANCY_FORK_PERF`

Solo motor nativo. Todo lo de acá sale de **un** log de una RX 6600 8 GB (1080p, FSR Rendimiento 960x544, XeSS FG 2x, Clancy 3.1.1,
`native.corrida1_1228.log`, 94 min) y del código. Cada dato dice qué es: **MEDIDO** (en ese log o en el código), **INFERIDO** (se deduce de lo
medido) o **SUPUESTO** (sin dato; hay que medirlo).

Para repetir las tablas: `python tools/leapfrog3/cost.py logs/native.log`.

## 1. Lo que cambió respecto del resumen anterior

`watch.py` promedia las 40 muestras del reloj del motor. 18 de esas 40 son del menú o de la pausa (10 listas, cuadro de 25 ms, 4 ms de GPU):
diluyen todo a casi la mitad. `cost.py` usa solo las 22 tomadas en el mundo y las separa en tres estados.

| Estado (MEDIDO) | muestras | cuadro | GPU con listas nuestras |
|---|---|---|---|
| **antes**: escala 0,5, sin democión | 13 | 41,9 ms (23,9 fps reales) | 37,5 ms (90 %) |
| **después**: escala 0,5, Windows sacó ~256 MiB | 7 | 49,7 ms (20,1 fps) | 43,9 ms |
| **colapso**: escala 0,333, tras sacar 431 MiB | 2 | 81,9 ms (12,2 fps) | 77,6 ms |

Tres cosas que el promedio tapaba:

1. **La línea solo nombra las 16 clases más caras.** El resto ("N ms of it in ~850 kinds more than these") son **17,5 ms: el 47 % del trabajo
   de la GPU** (MEDIDO). Ninguna de esas ~850 clases llega a ~0,4 ms. Es la partida más grande del cuadro y este log no dice qué tiene.
2. **El "antes → después" de los dos programas caros era un artefacto.** Con la misma escala (0,5), `6697dff15287e544` pasa de 2,66 a 2,06 ms y
   `39f0e9aeb156a61c` de 1,73 a 1,74: **no empeoran** con la democión de 256 MiB (MEDIDO). Lo que sí sube es `structures for rays`
   (1,86 → 5,13 ms) y la cola (+1,5 ms).
3. **El colapso son dos despachos.** A las 19:25:21, con escala 0,5, lo sacado de la placa pasa de 256 a 431 MiB y los fps caen de 20 a 13 en
   la misma línea de 5 s (MEDIDO). No hay muestra del reloj en esos tres minutos. Las dos siguientes (ya con 0,333) dan
   `6697…` = 18,2 y 24,9 ms y `39f0…` = 12,5 y 13,5 ms **en un solo despacho por cuadro cada uno**; con `CS_IrradianceCache_Shade` (2,6 ms)
   son 37 de los 78 ms. INFERIDO: esos ~175 MiB que Windows movió incluyen memoria que esos programas leen. El resto del cuadro casi no cambió.

## 2. Qué es cada cosa

Los nombres salen del propio juego: cada programa de cómputo lleva su punto de entrada en la parte `PSV0` de su contenedor
(`CS_<nombre>_<suma>_Wrapped`). Se leyeron de un volcado que el usuario ya tenía (19.275 programas, con la tabla suma ↔ archivo de una fase
anterior). De los 54 programas de los logs del usuario, `fork_pass_names.rs` ya tenía 20: 18 coinciden con ese nombre, uno se corrigió
(`5cf0…` es `…Checkerboard_NoHair`) y uno tiene un nombre descriptivo (`HeapDefragmentation` es `CS_DefragHeap_ComputeRelocations`) (MEDIDO).
Se agregaron los 34 que faltaban (tabla: 326 → 360). Confianza **alta** en el nombre; a qué efecto pertenece sale del nombre.

ms por cuadro, estado **antes** / **después** / **colapso**:

| Clase | Qué es | antes | después | colapso | Confianza |
|---|---|---|---|---|---|
| lo que la línea no nombra (~850 clases) | sin dato: ver §3 | 17,51 | 19,04 | 21,05 | – |
| draws a 6 targets + depth | G-buffer: la geometría opaca | 4,41 | 4,95 | 5,17 | alta (formato de los targets) |
| `6697dff15287e544` `GatherRaymarchedLocalLightsClassified16` | niebla: luz de las lámparas en el volumen (ray march) | 2,66 | 2,06 | 21,55 | alta |
| lists of our own | FSR, XeSS FG y la imagen para la ventana | 2,18 | 2,74 | 2,10 | alta (código) |
| structures for rays | builds y updates de BLAS/TLAS | 1,86 | 5,13 | 3,76 | alta (código) |
| `39f0e9aeb156a61c` `CS_ScreenProbes_ActivateRays` | GI: elige los rayos de las sondas de pantalla | 1,73 | 1,74 | 13,00 | alta |
| draws a [Target Target Depth Depth] | SUPUESTO: transparentes / pase forward | 1,20 | 1,09 | 0,85 | baja |
| `a53a7977fe762268` `CS_IrradianceCache_Shade` | GI: sombrea la caché de irradiancia | 0,94 | 0,75 | 2,62 | alta |
| clears + vuelta a layouts | bookkeeping del render | 1,54 | 1,61 | 1,45 | alta |
| `0a5ecfee…` / `5cf00dc3…` `CS_GenerateShadowMasks_*` | máscaras de sombra (pelo / resto) | 0,65 | 0,50 | 0,88 | alta |
| draws a [Depth] | mapas de sombra o pre-pase de profundidad | 0,20 | 1,33 | 0 | media |
| `915ed81e…` `Gather_Classified_3` y hermanos | luces directas por tiles | 0,62 | 0,37 | 0 | alta |
| `2fe078146e7045ff` `CS_Primary_Shade` | GI: sombrea los impactos de los rayos primarios | 0,25 | 0,20 | 0,94 | alta |
| `8b566eec…`, `f93a3a0d…`, `be87288a…` `CS_RaytracingResolve` | reflejos: resuelve lo trazado | 0,04 | 0,23 | 1,92 | alta |
| `5a51983c7d66607b` `CS_IrradianceCache_ShadeVerify` | GI: verificación de la caché | 0,11 | 0,11 | 0 | alta |
| `6b82bc7d22016cb5` `CS_CollectTriangles_Meshlets` | copia triángulos para los BLAS | 0 | 0 | 0,66 | alta |
| `fd465200…`, `53bf43a0…`, `4edee813…`, `93cbd0fb…`, `838fb796…` | post: grilla de luminancia, upscale de profundidad, difusión de la niebla, bloom, TAA | <0,1 c/u | | | alta |

Por efecto (`cost.py`), estado **antes**: cola 17,5 ms (47 %) · geometría 4,9 (13 %) · GI 3,3 (9 %) · niebla 2,7 (7 %) · upscaler y generador
2,2 (6 %) · BVH 1,9 (5 %) · draws a 1-2 targets 1,8 (5 %) · copias y clears 1,7 (5 %) · sombras 0,9 (2 %) · luces 0,6 (2 %) · reflejos 0,1.

Sin identificar: el contenido de la cola, y a qué pase corresponden los draws a `[Target Target Depth Depth]` y a `[Target]`.

## 3. Por qué bajar la resolución interna no subió los fps

- MEDIDO: el cambio a 0,333 fue a las 19:28:49, **tres minutos después** del colapso (19:25:21, con 0,5). Los fps ya estaban en 8–13 y
  quedaron en 12–17: la resolución no era lo que frenaba.
- MEDIDO: con 2,25 veces menos píxeles, el G-buffer (4,95 → 5,17), la cola (19,0 → 21,1), las listas propias y los clears **no bajaron**.
  Lo único que bajó es chico: draws a 1-3 targets (−0,7 ms) y las luces por tiles (salen del top).
- No dependen de la resolución interna: las estructuras de rayos (dependen de la escena), `ActivateRays` (un `Dispatch(3600,1,1)` fijo,
  MEDIDO por upstream en `PERF_PLAN.md`), la caché de irradiancia (está en el mundo, no en la pantalla), los mapas de sombra (tamaño propio),
  FSR/XeSS (resolución de **salida**), el skinning y el culling (cantidad de cosas). INFERIDO: la niebla trabaja en una grilla acotada
  (`volumetrics_raymarch_resolution_unclamped` existe para sacarle ese tope).
- Referencia de upstream (`cost.rs`, RX 7800 XT, 1440p): de nativo a ultra rendimiento, 9 veces menos píxeles, el cuadro baja solo 34 %.
- INFERIDO: en esta placa, a 960x544, **al menos el 85 % del cuadro ya no depende de los píxeles**: depende de cuántas cosas hay (6.500 draws
  por cuadro, MEDIDO), de los rayos y de la memoria.

## 4. Los cinco más caros y qué los abarata

Todos los ajustes son campos del propio juego. El nativo los escribe en cada bloque de ajustes que el motor está por hacer vigente
(`settings/mod.rs`, `applying`), así que ya el primero los tiene, y lo dice en el log: `settings: the engine's first ones: clave = valor
(it had X)`. MEDIDO en el log del usuario para `volumetrics_quality`, `grass_lod`, `object_detail_distance`, `texture_distance_all` y
`rt_dynamic_shadows`. **Ningún ahorro de esta tabla está medido en el nativo**: son rangos SUPUESTOS sobre los ms medidos.

| # | Efecto | ms (antes/después) | Ajuste (`settings.ini`) | Cuándo | Ahorro esperado | Se pierde |
|---|---|---|---|---|---|---|
| 1 | cola de ~850 clases | 17,5 / 19,0 | ninguno directo. `crowd_density`, `traffic_density` (0–150 %), `object_detail_distance`, `local_shadow_quality` | en vivo | 0,6–1,5 ms con 75 % de gente y autos (SUPUESTO: 10–15 % de lo que escala con la cantidad) | calles menos llenas |
| 2 | geometría (G-buffer) | 4,9 / 5,7 | `object_detail_distance` (ya 0,75), `grass_lod` (ya 0,5), las densidades | en vivo | dentro del de arriba | pop-in si se bajan más las distancias |
| 3 | GI | 3,3 / 3,2 (16,8 en el colapso) | `global_illumination_quality`: low/medium/high/ultra (hoy medium) | reset de cuadro; el perfil, al inicio | 0,7–1,6 ms (20–50 %; `ActivateRays` es un despacho fijo y puede no bajar) | luz indirecta más gruesa y con más ruido, interiores más planos |
| 4 | niebla | 2,7 / 2,1 (21,6 en el colapso) | `volumetrics_lighting_quality`, `volumetrics_raymarch_quality` (low…ultra), `volumetrics_raymarch_resolution_unclamped` (off/on) | reset de cuadro; el perfil, al inicio | 0,8–1,6 ms (30–60 %) **si hoy no están en low**; 0 si ya lo están | haces de luz y niebla con menos pasos: bandas, bordes más gruesos |
| 5 | estructuras de rayos | 1,9 / 5,1 | `bvh_quality` low…ultra; `rt_dynamic_shadows` (ya off), `rt_lod_light_shadows` | en vivo | 0,4–0,9 ms antes, 1,0–2,5 después (20–50 %) y memoria (upstream midió 343–357 MB en total a su valor) | sombras y reflejos trazados de objetos chicos menos exactos |

Hallazgo del #4 (MEDIDO en el texto del propio ajuste, `settings.rs`): **`volumetrics_quality` no hace nada**. "The game leaves this one unused
and goes by Volumetric lighting quality and Volumetric ray marching quality". El `volumetrics_quality = low (it had 4)` del usuario no bajó
nada; los que cuentan son los otros dos, y su valor actual no está en el log. Lo mismo `water_quality` (cuentan `water_lighting_quality` y
`water_simulation_quality`).

Para las listas propias (2,2 ms) no hay ajuste del título: son FSR 4 (`fsr4_model`, ya `lite`) y XeSS FG.

### Los ajustes "untested" del motor normal en el nativo

- Los 81 del motor normal están en el nativo con la misma clave, el mismo campo y los mismos valores, más uno que solo tiene el nativo:
  `volumetrics_raymarch_quality` (MEDIDO, comparando las dos tablas).
- Cuatro cambian de momento: `reflection_quality` es "al próximo inicio" en el nativo (hubo un cierre al cambiarla jugando) y
  `shadow_alpha_tinted_shadows`, `shadow_long_shadows`, `shadow_particle_shadows` son en vivo. `rt_local_shadows` es al inicio en los dos.
- Siete no hacen nada según su propio texto: `desired_fps`, `graphics_quality_preset`, `texture_quality`, `sharpen_intensity` (sin lector),
  `volumetrics_quality`, `water_quality` (el juego no los usa), `vrs_enabled` (en PC se sombrea cada píxel).
- "Funcionan" quiere decir: el nativo los escribe y el motor los toma. **Cuánto cuesta cada uno en el nativo no lo midió nadie.** Lo único
  medido es del motor normal, otra placa, 1440p nativo, contra ultra: GI ultra +18,2 ms, `rt_local_shadows` ultra +5,5,
  `local_shadow_quality` ultra +1,2 ms y +1.666 MB, sol y `rt_directional_shadows` ultra +0,5 ms.

## 5. `CLANCY_FORK_PERF=1|2`

**Apagado por defecto.** Módulo `render/fork_cost.rs`; un enganche en `settings::load`.

- Se pone en el campo de variables extra del launcher (clave `extra`), como `CLANCY_FORK_RT`: el launcher borra las `CLANCY_*` del sistema.
- Retiene cada ajuste de su nivel como lo haría una variable de entorno propia de ese ajuste: gana sobre `settings.ini`, **no lo escribe**, y
  vale para toda la corrida (F1 no lo cambia y dice que `CLANCY_FORK_PERF` lo fija).
- Nunca sube nada: los campos del título solo se retienen en su valor más bajo, y lo que el jugador ya tiene igual o más barato queda suyo.
- No saltea pases ni toca programas: son valores que el título ya tiene para ese ajuste.
- Log: `leapfrog3: perf: level 1 (CLANCY_FORK_PERF=1): held for this run: volumetrics_lighting_quality=low, …; settings.ini is not written`.
  Justo después, la línea `settings: the engine's first ones: … (it had X)` dice qué valor tenía el motor en cada uno: **ese es el dato que
  falta** para saber si el nivel 1 baja algo en la niebla.

| Nivel | Retiene | Para qué |
|---|---|---|
| 1 | `volumetrics_lighting_quality=low`, `volumetrics_raymarch_quality=low`, `volumetrics_raymarch_resolution_unclamped=off` | niebla (#4), el programa que más crece en el colapso |
| 1 | `bvh_quality=low`, `rt_lod_light_shadows=off`, `rt_dynamic_shadows=off` | estructuras de rayos (#5) y su memoria |
| 1 | `mirror_quality=low` | un espejo dibuja la escena otra vez |
| 2 | lo del 1, más `global_illumination_quality=low`, `reflection_quality=low`, `lighting_quality=low` | GI (#3), reflejos, luces |
| 2 | `directional_shadow_quality=low`, `local_shadow_quality=low`, `shadow_soft_shadows=low`, `shadow_grass_shadows=low`, `rt_directional_shadows=low`, `rt_local_shadows=low` | sombras (parte de la cola) |
| 2 | `particle_quality=low`, `water_lighting_quality=low` | partículas y agua |
| 2 | `crowd_density=75%`, `traffic_density=75%` | menos skinning, draws, sombras y updates de BLAS (#1, #2) |

Para este usuario, del nivel 2 ya estaban en ese valor `reflection_quality`, `local_shadow_quality`, `rt_directional_shadows`,
`rt_local_shadows` y `rt_dynamic_shadows` (valores propios del título): no suman.

Con `CLANCY_FORK_RT=min` se pisan en cinco campos y dicen lo mismo (el mínimo). No toca distancias ni texturas: nada aparece a la vista por
un nivel.

Riesgo: bajo. Son ajustes de la página "sin probar" del menú (upstream avisa que cambiarlos puede dar parpadeos); acá van desde el primer
bloque de ajustes, que es el camino que menos problemas dio (`reflection_quality` y `rt_local_shadows` solo se toman al inicio). Si algo se ve
mal: sacar la variable.

## 6. Tabla final y proyección

| Efecto | ms hoy (antes / después) | Ajuste | Ahorro estimado | Qué se pierde | Nivel |
|---|---|---|---|---|---|
| niebla (luz de lámparas) | 2,7 / 2,1 | `volumetrics_lighting_quality`, `volumetrics_raymarch_quality` = low | 0,8–1,6 ms; 0 si ya eran low | niebla y haces más gruesos | 1 |
| estructuras de rayos | 1,9 / 5,1 | `bvh_quality` = low, `rt_lod_light_shadows` = off | 0,4–0,9 / 1,0–2,5 ms, y memoria | sombras y reflejos trazados menos exactos | 1 |
| GI | 3,3 / 3,2 | `global_illumination_quality` = low | 0,7–1,6 ms | luz indirecta más gruesa | 2 |
| sombras | 0,9 / 1,8 con nombre + parte de la cola | las seis de sombras = low | 0,5–2,0 ms | sombras más duras y cortas, pasto sin sombra fina | 2 |
| gente y autos | parte de geometría (4,9) y de la cola | `crowd_density`, `traffic_density` = 75 % | 0,6–1,5 ms | calles menos llenas | 2 |
| luces, reflejos, partículas, agua | ~0,8 | `lighting_quality`, `particle_quality`, `water_lighting_quality` = low | 0,2–0,7 ms | brillos y agua más simples | 2 |
| cola de ~850 clases | 17,5 / 19,0 | ninguno directo | – | – | – |
| upscaler y generador | 2,2 / 2,7 | ninguno del título | – | – | – |

**Proyección (INFERIDO, sobre ahorros SUPUESTOS; fps reales, sin los generados):**

| | hoy | nivel 1 | nivel 2 |
|---|---|---|---|
| antes de la democión (41,9 ms) | 23,9 fps | 24,6–25,7 (−1,2 a −3,0 ms; +3–8 %) | 25,7–29,5 (−3 a −8 ms; +8–23 %) |
| después (49,7 ms) | 20,1 fps | 21,0–22,0 (−2 a −4,5 ms) | 21,9–25,2 (−4 a −10 ms) |
| colapso (81,9 ms) | 12,2 fps | 13–15 si low baja el despacho de la niebla | 14–18 si además baja el de GI |

Con XeSS FG 2x en pantalla se ve cerca del doble. Qué **no** es GPU medida: de los 41,9 ms, 4,4 ms (10 %) son tiempo en que la cola no tenía
listas nuestras (lo que hace el generador y el driver en la cola, la espera de la CPU, el present), y 17,5 ms son GPU medida pero sin nombre.
La proyección supone que el cuadro sigue limitado por la GPU (hoy trabaja el 90 % del cuadro).

Honestamente: el nivel 1 son 1–2 fps. Lo que mueve la aguja es (a) no llegar al colapso, que cuesta 30–40 ms y son dos despachos, y (b) saber
qué hay en la cola. Ninguna de las dos es un ajuste de calidad.

## 7. Cómo medirlo sin jugar una hora

1. **30 segundos**: arrancar con `CLANCY_FORK_PERF=1`, cargar la partida, salir. En el log, `the engine's first ones` dice el valor que tenía
   el motor en `volumetrics_lighting_quality` y `volumetrics_raymarch_quality`. Si dice `it had low`, el nivel 1 no baja la niebla.
2. **2 minutos por nivel**, quieto en el mismo lugar de la misma partida, con `CLANCY_FORK_PASS_TIMES=1` (mira 8 cuadros cada 10 s y nombra
   los grupos): sin la variable, con `=1`, con `=2`. `python watch.py logs/native.log` da los ms por grupo (`volumetrics`, `gi`, `rays_build`,
   `shadows`, `geometry`) de cada corrida. Comparar con el mismo número de draws por cuadro (±10 %), como hace upstream.
3. **La cola**: `CLANCY_FORK_PASS_TIMES=1` ya la reparte en grupos (`pass groups`); es la forma de saber qué son esos 17,5 ms.
4. **El colapso** sin esperar 80 minutos: `CLANCY_FORK_TEST_PRESSURE_MB=768` con `CLANCY_FORK_PASS_TIMES=1` y mirar si `volumetrics` y `gi`
   se multiplican. Si lo hacen, queda confirmado el punto 3 de §1 y se puede probar si el nivel 1 lo evita.

## 8. No hecho, y por qué

- **Nombrar todo el volcado** (19.275 programas): la tabla quedaría en miles de filas. Están los 54 de los logs del usuario. El método está
  en §2 y sirve para cualquier suma nueva.
- **Qué memoria leen `6697…` y `39f0…`** y por qué son los que se hunden cuando Windows saca 431 MiB: hace falta la lista de vistas de esos
  dos programas (no tienen reemplazo en `shaders/replace`, así que no hay `.views`). Es el dato que le sirve al trabajo de memoria: darles
  prioridad de residencia a esos recursos.
- **Bajar distancias** (`object_detail_distance`, `grass_lod`) en un nivel: el usuario ya las bajó y upstream las deja fuera de sus
  propuestas automáticas porque las cosas aparecen a la vista.
- **`tessellation`, `tree_quality`, `ssro_sample_count`**: sin dato de qué programa abaratan ni de cómo se ve.
- **`fork_profile.rs`**: `CLANCY_FORK_PERF` no está en su lista de interruptores (el archivo lo tocan otros trabajos); tiene su propia línea.
