# larp-leapfrog 3: medición (etapa 2)

Para saber **qué** pasa en una sesión (memoria, tirones) y **a qué pase de la placa** se va el cuadro, y poder comparar dos builds.
Todo sale en `logs\native.log`, en líneas `leapfrog3: ...` de `clave=valor`. Nada cambia lo que el juego dibuja.

| Variable | Por defecto | Efecto |
|---|---|---|
| `CLANCY_FORK_WATCH` | **on** | `0`: sin la línea por minuto |
| `CLANCY_FORK_PRESENT` | **on** | `0`: sin la línea por minuto `leapfrog3: present:` (tope, Present, XeLL, placa: `LEAPFROG3-PRESENT.md`) |
| `CLANCY_FORK_PASS_TIMES` | **off** | `1`: tiempos de GPU por pase. `2`: además separa los dibujos por programa (muchos más timestamps, solo para mirar algo puntual) |

Si está puesta `CLANCY_NATIVE_RENDER_TIMES` (la del motor), manda esa y `CLANCY_FORK_PASS_TIMES` no hace nada.
No dependen de `CLANCY_FORK`: miden también con el fork apagado, para comparar con upstream.

## Uso

En el launcher, *Soporte* > *Más variables* > «Variables de entorno»: `CLANCY_FORK_PASS_TIMES=1` (solo si se quieren los pases; con `set`, `setx` o un .bat
no llega al juego, ver `LEAPFROG3-INSTALAR.md`). Después de jugar, y **antes de volver a abrir el juego**, que borra el log:

    python tools\leapfrog3\watch.py logs\native.log
    python tools\leapfrog3\watch.py logs\native.log --json > sesion.json

`watch.py` (Python estándar, con o sin ANSI) da una tabla por 5 minutos y las métricas del plan: minutos hasta la primera
democión sostenida (≥ 192 MiB afuera por ≥ 15 s), fps mediana de los primeros 45 min y después de 60, tirones por minuto,
margen p50/p5; y con los pases, el ms medio de cada grupo **antes y después** de esa democión.

**También sirve con logs viejos** (sin líneas del fork): usa la línea de fps de cada 5 s, las de `long frame` y la de
`the card's time per frame over 8 frames`, que el motor nativo ya escribe solo cada 3600 cuadros. Ahí los fps son promedios
de 5 s y no de cada cuadro, así que el p5 no es comparable con el de `watch`. Si hay varias sesiones en un log, cuenta la última.

## `leapfrog3: watch:` — una por minuto, desde el primer cuadro del mundo

    leapfrog3: watch: min=1 world_s=60 frames=870 fps_p50=14.6 fps_p5=11.2 fps_gen=29 gpu_pct=97 used_mib=6500 budget_mib=6646
    free_p5=41 free_p50=86 out_mib=0 out_p50=0 out_max=0 demoted_at_s=na tex_mib=1500 tex_over_mib=300 files_mib=2000
    files_free_mib=100 files_beside_mib=50 files_kept_mib=25 snap_mib=16 buf_mib=900 buf_empty=2 rays_mib=400 rays_tri_mib=60
    bench_mib=64 stream_mib=1800 stream_tex_mib=700 stream_tex_budget_mib=691 h50=870 h100=4 long=6 cause=waiting_for_card:70% cause2=unexplained:20%
    asleep_n=7 asleep_mib=190 asleep_wait_mib=0 slept=9 woke=1 woke_early=1 woke_lost=0 sleep_rests=0

(es una sola línea; los números son de ejemplo). `na` = no se sabe.

| Clave | Qué es |
|---|---|
| `min`, `world_s` | minuto, y segundos desde el primer cuadro del mundo (reloj; las cargas y pausas cuentan) |
| `frames`, `fps_p50`, `fps_p5` | cuadros reales del minuto; 1000/mediana y 1000/percentil 95 de lo que tardó cada uno |
| `fps_gen` | cuadros mostrados por segundo contando los generados (mediana de muestras de 1 s; 0 = sin generación) |
| `gpu_pct` | parte del cuadro usual que trabajó la cola gráfica (sin las listas de XeSS FG), medida en los últimos ~6 s del minuto |
| `used_mib`, `budget_mib` | uso y budget DXGI al cerrar el minuto (con el límite del jugador, si puso uno) |
| `free_p5`, `free_p50` | budget − uso, una muestra por segundo |
| `out_mib/p50/max` | lo que Windows sacó de la placa (`strayed::bytes`, se actualiza cada 3 s; ±64 MiB es ruido) |
| `demoted_at_s` | `world_s` en que empezó la primera democión sostenida; queda fijo |
| `tex_mib`, `tex_over_mib` | texturas donde se dibuja **que están en los libros** (desde 3.1.8 las dormidas no cuentan acá); de esas, las "surely over with" que ya tienen la prioridad más baja (se revisa cada 600 cuadros) |
| `files_*` | texturas de archivos: heaps en la placa, libre en ellos, heaps al lado (RAM, a propósito), guardadas "para después" |
| `snap_mib` | snapshots visibles por la GPU |
| `buf_mib`, `buf_empty` | heaps de `space` en la placa (buffers del título), y cuántos están vacíos (cantidad, no MiB) |
| `rays_mib`, `rays_tri_mib`, `bench_mib` | memoria de las estructuras de rayos, triángulos al lado, bench de builds. Las dos primeras cuentan los bloques de 2 MiB **con memoria** (no lo repartido). Desde 3.1.9, en Radeon (`CLANCY_RT_STAYS_MAPPED`), un bloque no se devuelve nunca: **solo suben**, son el máximo de la sesión. `bench_mib` no cambia con eso |
| `stream_*` | lo que el motor del juego transmite: todo, sus texturas y el presupuesto de esas. 0 si la placa no usa budgets que siguen al margen (≥ 10 GiB) |
| `h50`, `h100` | cuadros de más de 50 y 100 ms. A 15 fps **todos** pasan los 50 ms: ahí mirar `long` |
| `long` | cuadros que se sienten: más de 1,5 veces lo usual y al menos 6 ms más (regla de upstream) |
| `cause`, `cause2` | a qué se fueron los ms de más de los `long`, con su parte |
| `asleep_n`, `asleep_mib` | (3.3) texturas de render muertas que upstream 3.1.8 tiene **ahora** dormidas fuera de la placa (`Evict` hecho), y sus MiB: eso es lo que le sacó al uso. No están en `tex_mib` |
| `asleep_wait_mib` | copiadas a RAM y con las vistas dadas vuelta, pero todavía en la placa: esperan los 6 cuadros de upstream y que la placa termine las listas empezadas antes (salvaguarda del fork). Tiene que volver a 0 en el minuto siguiente; si se queda, mandar el log |
| `slept` | cuántas se pusieron a dormir desde que arrancó (el `N old pictures` de la línea de texturas de upstream) |
| `woke`, `woke_early`, `woke_lost` | cuántas volvieron de afuera porque alguien las escribió (`MakeResident`); cuántas se escribieron antes de salir de la placa; cuántas no volvieron y se rehicieron vacías. `woke` + `woke_early` es el `came back` de upstream. |
| `rc_n`, `rc_ms`, `rc_ms_max` | (3.1.9-leapfrog3.3) reclaims de upstream hasta ahora; milisegundos que tardó el último (con sus esperas) y el más largo de la sesión: **eso es el tirón** |
| `rc_tex_mib`, `rc_rays_mib`, `rc_buf_mib`, `rc_files_mib` | MiB de cada clase que el **último** reclaim sacó y volvió a pedir: texturas de render (con las «vital»), heaps de rayos, heaps de buffers y de datos de cuadro (3.1.9), heaps de texturas de archivos (3.1.9; 0 si no había 128 MiB libres o si su cola estaba ocupada). Es lo que **pasó por el reclaim**, no lo que estaba afuera: Windows no dice qué trajo. Lo que volvió es la caída de `out_mib` |
| `rc_all_tex_mib`, `rc_all_rays_mib`, `rc_all_buf_mib`, `rc_all_files_mib` | lo mismo, sumado desde que arrancó |
| `sleep_rests` | veces que despertaron más de 6 en un minuto: cada vez no duerme ninguna por 10 minutos, y a la tercera vez ninguna más en la sesión (`leapfrog3: beds: …`) |

Causas: las de `slow.rs` (`programs`, `textures`, `making_textures`, `mapping`, `heaps`, `buffers`, `pages`, `lists`, `waiting_for_card`,
`screen`, `windows_memory`, `driver`, `compiling`, `disk_programs`, `report`, `texture_books`, `space_books`). De cada una cuenta solo lo que
pasa de su duración habitual, y es la causa si explica ≥ 30 % de lo que el cuadro tardó de más; si ninguna, `unexplained` (la placa, Windows o
el propio motor del juego). Es una atribución por coincidencia, no una prueba.

## `leapfrog3: pass ...` — tres por minuto con `CLANCY_FORK_PASS_TIMES=1`

    leapfrog3: pass times: min=12 frames=48 frame_ms=66.10 gfx_ms=60.20 gfx_gap_ms=5.90 compute_ms=12.30 window_ms=0.50 lost=0
    leapfrog3: pass groups: min=12 gfx.rays_reflections=9.10ms/13.8% gfx.shadows=7.00ms/10.6% compute.gi=2.00ms/3.0% ...
    leapfrog3: pass top: min=12 1=gfx/rays_reflections/9.10ms/13.8%/1.0x/RaytraceVBuffer_..._WithFar:6d7fe7745ab9c6d8 2=...

- `times`: ms por cuadro. `frame_ms`: del primer trabajo al último en la cola gráfica, por cuadro mirado; `gfx_ms`: lo que esa cola
  trabajó en listas nuestras; `gfx_gap_ms`: el resto; `compute_ms`: las cuatro colas compute juntas; `window_ms`: las listas que llevan la
  imagen a la ventana; `lost`: marcas que no entraron (si no es 0, los tiempos están incompletos).
- `groups`: `cola.grupo=ms/% del cuadro`. Colas `gfx`, `compute`, `window`; corren a la vez, así que la suma puede pasar el 100 %.
- `top`: 12 pases, `n=cola/grupo/ms/%/veces por cuadro/nombre`. El nombre termina en el hash del programa (`:hash`); `cs=hash` si nadie sabe cómo se
  llama. Los dibujos van por destino: `960x544_4c_depth` (4 colores y profundidad), `2048x2048x4_depth`, `1920x1080_1c_f24` (formato DXGI 24).

| Grupo | Qué junta |
|---|---|
| `rays_build` | armar/actualizar/compactar estructuras de rayos |
| `rays_reflections`, `rays_gi`, `rays_shadows`, `rays_other` | programas que **trazan** (y el sombreado de lo que tocaron los reflejos) |
| `reflections`, `gi` | resolver y limpiar reflejos y luz indirecta, elegir rayos |
| `shadows` | mapas de sombra (compute y dibujos cuadrados de solo profundidad) y máscaras |
| `volumetrics`, `water`, `lighting`, `geometry`, `culling`, `post`, `transparency` | por el nombre del programa o el destino |
| `upscaler` | FSR / XeSS / DLSS y nitidez |
| `framegen` | solo las **copias** que hacemos para la generación, no la generación |
| `copies`, `ours`, `present`, `draws`, `unnamed`, `compute_other` | copias/clears/barreras; pases propios; imagen a la ventana; dibujos a 1–2 colores (incluye post e interfaz); sin nombre; con nombre y sin grupo |

### Cómo mide y qué cuesta

Reusa el reloj del motor (`clock.rs`): un timestamp donde cambia la clase de trabajo de una lista, `ResolveQueryData` al cerrarla, y se lee cuando la
placa terminó esa lista (nada espera). El motor mira solo 8 cuadros de cada 3600; con la variable son **8 cuadros cada 10 s**, y entre medio no hay
timestamps. Apagado, el camino es el de upstream. Prendido, no sale la línea larga de upstream ni corre su detector de "placa que se arrastra"
(`crawl.rs`), para que medir no cambie cómo arranca la próxima vez.

### Límites

- **XeSS Frame Generation no se puede medir por pase**: su biblioteca graba y manda sus propias listas. Lo que ocupe de la cola gráfica cae en
  `gfx_gap_ms`, mezclado con espera y con lo que hagan el driver y Windows. Para aislarla: comparar `gfx_gap_ms` y `frame_ms` con FG prendida y
  apagada en el mismo lugar. (Si la corre en otra cola, frena a los otros pases y no se ve en el hueco.)
- Trabajo que se superpone cuenta para el pase posterior; un pase gráfico incluye lo que le quite la compute, y al revés.
- Las listas a caballo del borde de una mirada quedan a medias: error de una lista en ~8 cuadros.
- Los grupos salen de palabras del nombre y de la forma del destino: son para leer rápido, el dato firme es el pase con su hash. Los nombres
  (`fork_pass_names.rs`, 326) están juntados de comentarios y documentación de este repo; unos 30 se nombraron por lo que el código dice que hacen.
- 6 miradas por minuto es una muestra: para comparar, quedarse quieto en el mismo lugar 2–3 minutos.

## Cuánto cuesta la línea por minuto (3.2)

Corre en el hilo que cierra el cuadro, una vez por minuto, y lo que tarda se anota como `report` (si alargó un cuadro, lo dice la misma línea).
MEDIDO en el código, no en una placa:
- `buf_empty` (heaps de buffers vacíos): un `try_lock` de los libros de `Space` y una pasada por unos cientos de heaps. **Nunca espera**: si otro hilo
  tiene el lock, usa la cuenta anterior. Lo mismo vale para la mirada cada 60 cuadros de `fork_owner::look_at_idle`. (Hasta 3.1 esperaba ese lock.)
- `tex_mib`/`tex_over_mib`: la lista de texturas de render se lee con su lock de lectura y se copia (unos cientos de `Arc`), como hace la vista de depuración
  de upstream. Puede esperar a quien esté creando o soltando una textura, que lo tiene un instante. No se sacó del hilo del cuadro: pasarlo a otro hilo
  pedía otra copia de la lista o un lock más largo, y el costo es de microsegundos una vez por minuto. INFERIDO, sin medir.
- `files_*`: el lock de los heaps de archivos, para una suma. Ese lock lo toma también el hilo que muda texturas; sus tramos son cortos.
- `CLANCY_FORK_WATCH=0` saca todo esto (y la línea `cold:`).

## Dónde está

En `native/crates/clancy-native-pc/src/render/`: `fork_watch.rs`, `fork_passes.rs`, `fork_pass_window.rs`, `fork_pass_names.rs`. Enganches de pocas líneas en `clock.rs`, `dlss.rs`,
`files_card.rs`, `hooks.rs`, `layouts.rs`, `mod.rs`, `rays.rs`, `recorder.rs`, `screen.rs`, `slow.rs`, `space.rs` y `../system/streamed.rs`.
