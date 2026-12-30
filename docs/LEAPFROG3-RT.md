# larp-leapfrog 3: ray tracing barato o apagado (`CLANCY_FORK_RT`)

Solo motor nativo. **Apagado por defecto**: sin la variable todo queda como en upstream.

| `CLANCY_FORK_RT` | Qué hace |
|---|---|
| sin poner, `on` | upstream |
| `min` | mismo camino de render, con menos trabajo de rayos |
| `off` | no se construye nada para rayos y ningún programa traza; la luz indirecta se estima |

## Lo de upstream para rayos en Radeon y placas de 8 GB (3.1.9 a 3.1.11), y `CLANCY_FORK_RT`

Upstream 3.1.9 trae tres guardas para Radeon con el driver de AMD en Windows (`render/rays_far.rs`), **prendidas solas** en una RX 6600. No son del
fork y no dependen de `CLANCY_FORK_RT`. MEDIDO en el código; el detalle con líneas está en `LEAPFROG3-UPSTREAM.md` («v3.1.9», (b)).

| Guarda | Qué hace | Con `RT=min` | Con `RT=off` |
|---|---|---|---|
| `CLANCY_RT_EMPTY_TOP` | la estructura «sin escena» lleva un triángulo inalcanzable: recorrerla ya no cuelga la placa | actúa igual | la estructura se arma igual al arrancar y **nadie la recorre** (los 64 programas vienen del pack sin rayos). No choca; es la red si algún programa que traza se nos escapara |
| `CLANCY_RT_GATHER_BARRIER` | barreras completas alrededor de los dispatch indirectos de `Primary_GatherVBuffer_WithFar` e `IrradianceCache_GatherVBuffer_WithFar` | actúa igual | esos dos están entre los que el pack sin rayos reemplaza, con el mismo número: siguen entre barreras. Inofensivo |
| `CLANCY_RT_STAYS_MAPPED` | un bloque de 2 MiB vacío no se devuelve **mientras a la placa le sobra lugar**; desde 3.1.10, con menos de 768 MiB libres, sí, a los 300 cuadros o 5 s (`render/field.rs`, `goes`, `idle`) | actúa igual: `rays_mib` sube y baja | sin builds no hay nada que retener (2 MiB) |
| `CLANCY_NATIVE_RAYS_WAIT` (3.1.11) | con el cupo de estructuras del motor lleno y la placa corta, entran 16 nuevas de archivos por cuadro y las demás esperan (`render/rays_turns.rs`) | actúa igual; `min` baja el cupo del motor (`bvh_quality`), así que puede esperar más seguido | no corre: sin rayos no hay estructuras |
| `CLANCY_NATIVE_BUILDS_ROOM_MB` (3.1.11) | el espacio de trabajo de los builds arranca en 8 MiB por contexto en placas de ≤ 9 GiB (64 en total en vez de 256) | igual | no se crea ninguno |

- Antes de 3.1.9 este doc decía que con `CLANCY_NATIVE_RENDER_RAYS=0` «an AMD card was seen not to come back» de trazar una escena vacía: eso es lo
  que `CLANCY_RT_EMPTY_TOP` arregla en upstream. `CLANCY_FORK_RT=off` sigue siendo mejor (no traza nada), y ahora tiene esa red debajo.
- **Riesgo que hay que saber** (INFERIDO del código): `STAYS_MAPPED` nació en 3.1.9 porque desmapear bloques ociosos se había visto terminar en «device removed».
  3.1.10 los vuelve a desmapear cuando falta lugar, y en una placa de 8 GB falta casi siempre: en la práctica se vuelve a lo de antes de 3.1.9, con más
  espera. Con esa conducta el usuario jugó 40 min en 3.1.6 sin cuelgues (MEDIDO). No hay valor que lo deje retener siempre. Si hay un «device removed», la
  receta es `RT=off`, que no desmapea nada.
- El bench compartido del fork (`CLANCY_FORK_BENCH_SHARED`) y su limpieza se quitaron en 3.4: con 8 MiB por contexto ya no hay de dónde ahorrar.

## Cómo se pone

El launcher **borra** las variables `CLANCY_*` del sistema antes de lanzar el juego (`play.rs`, `with_environment`): ponerla con `setx`
o en un .bat no alcanza. Va en el campo de variables extra del launcher (clave `extra`): `CLANCY_FORK_RT=min`. Cuenta desde el próximo inicio.

En `logs\native.log`: `leapfrog3: rt: off (asked: off): ...`. Si dice `min (asked: off)`, la línea de arriba explica por qué.

## Por qué upstream sacó el apagado

El commit `303c10e` saca la opción de F10/ajustes y hace que `Light::Rays` no guarde nada. No da motivo (el mensaje es solo el título).
El mecanismo quedó entero: `light::rays()`, tamaños 0, `ray_scene.rs`, `estimate.rs` y `CLANCY_NATIVE_RENDER_RAYS=0`.
SUPUESTO: lo sacaron por la imagen (interiores oscuros).

En 3.1.1 el código ya no construía estructuras con off: `Recorder::structures` vuelve antes de grabar y las de geometría "miden" 0. Se decide una
vez por proceso. O sea que un log de 3.1.1 con off **y** estructuras construidas mezcla dos arranques, o el off se eligió con el juego abierto
(la opción contaba desde el próximo inicio). INFERIDO del código; no se vio el log.

## Qué usa rayos (los 64 programas que trazan, por nombre en `native/pack/shaders/replace`)

- Sol: `RTShadowTrace32*` (20). Sol lejano: `CS_RTDistantShadowTrace*` (4). Luces lejanas: `RTDistantLODLightShadow`.
- Luces locales: `CS_TraceShadowRays_*`, `TraceShadowRays_*`, `RaytraceShadows_Shared`, `LaserLightShadowRaytracing`.
- Luz indirecta: `ScreenProbes_TraceRays_*`, `DeferredGather_*`, `IrradianceCache_*`, `Primary_GatherVBuffer*`.
- Reflejos: `RaytraceVBuffer_*`, `GatherAlphaVBuffer*`, `PPR_Raytrace`.
- Otros: `ComputeClosestDepth`, `CollisionRaytraced` (partículas).

Por cuadro: BLAS nuevos de archivos (con tope propio del motor), updates de BLAS de lo que se mueve, y TLAS **reconstruidos** enteros
(en AMD nunca se actualizan: `may_be_updated`). Cada BLAS también corre un compute que copia sus triángulos.

## `min`

1. Fuerza al mínimo, sin tocar `settings.ini`: `rt_directional_shadows`, `rt_local_shadows`, `rt_lod_light_shadows`, `rt_dynamic_shadows`,
   `bvh_quality`, `global_illumination_quality`, `reflection_quality`. Son campos del propio juego; upstream ya los respeta si están en
   `settings.ini`.
2. El update de un BLAS que se mueve se saltea una de cada dos veces, nunca dos seguidas. La estructura salteada sigue construida y válida;
   el TLAS se hace igual todos los cuadros, así que el objeto está en su lugar y solo su pose (piernas, puertas) queda un pedido atrás.

Imagen: menos calidad de luz indirecta y reflejos, sin sombras trazadas de objetos en movimiento, poses un cuadro atrás en sombras y reflejos.
Si algo deja de moverse justo en un update salteado, queda así hasta el próximo pedido.

## `off`

- `light::rays()` da falso: no hay BLAS, ni TLAS con contenido, ni bench; la escena de rayos del motor descansa; corre el estimador
  (`light_estimate`, 0.8), el mismo de 3.1.1.
- **Diferencia con upstream**: ahí los programas trazan igual contra un TLAS vacío. El motor normal documenta que en AMD una traza así no terminó
  (0x887A0006, `CLANCY_SKIP_UNBUILT_RT`). Acá los 64 programas se cambian por su versión sin `RayQuery`, la que upstream hace para placas sin
  DXR 1.1. No enlazan ninguna estructura. Los despachos siguen (hacen el resto del pase) pero no trazan.
- Esos programas salen de los archivos del juego: la **primera vez** `clancy-native.exe no-rays` arma `render.no-rays.pack` al lado de
  `render.pack` antes de que abra la ventana (máximo 5 min; detalle en `render.no-rays.log`). Después se reusa.
- Si falta aunque sea uno, falla o tarda de más, no se apaga: queda en `min`. Si algún otro programa trazara, no se crea su pipeline.
- Fuerza al mínimo los cinco campos de sombras y estructuras; la calidad de luz y reflejos queda como la eligió el jugador.

Imagen: interiores más oscuros o planos, reflejos solo de lo que está en pantalla, vidrios sin acumulación, sin sombras trazadas.

## Ahorro esperado (sin medir en la RX 6600)

| | `min` | `off` |
|---|---|---|
| Updates de BLAS (y su copia de triángulos) | la mitad | 0 |
| BLAS nuevos, TLAS | igual | 0 |
| Rayos | menos solo si los ajustes estaban por encima de low | 0 |
| Memoria de estructuras (medido: 200–1120 MiB) | el presupuesto del nivel bajo del motor | casi toda |
| Bench (medido: 256–512 MiB) | igual | todo |

Si los ajustes ya estaban en low, de `min` solo queda lo de los updates: la ganancia puede ser chica.
Referencia del motor normal (`cost.rs`, otra placa, 1440p): `rt_local_shadows` ultra 5,5–18,2 ms y `global_illumination_quality` ultra
18,2–60,1 ms contra su base.

Para medir: el tipo `structures for rays` de los tiempos de GPU, y en la línea `structures:` los `brought up to date`, `updates left out` y
`the builds work in N buffers`.

## No hecho, y por qué

- **TLAS cada N cuadros**: el motor rehace la lista de instancias cada cuadro y suelta BLAS; un TLAS viejo nombra memoria que ya es de otro
  y sus índices no coinciden con los datos del cuadro. Riesgo de page fault.
- **Tope propio de BLAS nuevos**: el motor da por construido lo que pidió; lo que no se construye no lo vuelve a pedir y falta para siempre.
- **Bajar el presupuesto de memoria del motor**: pasado el tope, las estructuras entran y salen cuadro a cuadro: más builds y parpadeo.
- **Recorte por distancia o tamaño**: necesita cambiar el shader que limpia instancias y la cámara; deja pasar luz por lo que falta.
