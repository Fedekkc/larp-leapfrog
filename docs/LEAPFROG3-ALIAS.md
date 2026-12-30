# larp-leapfrog 3: ¿conviene que las texturas de render compartan memoria?

En el motor nativo cada textura donde el juego dibuja tiene memoria propia (`textures.rs` `make`, un recurso committed por textura). MEDIDO: ~1650–1900 MiB en
una RX 6600. En la consola, y en el motor normal de Clancy (*alias pool*), las que no se usan a la vez están en la misma memoria.
Acá hay un **registro** y un **estimador** para decidir con una sola sesión corta. **El alias pool no está implementado en el nativo.**

MEDIDO = alguien lo midió (se dice dónde está escrito) · CÓDIGO = se lee en el código · INFERIDO = cuenta mía · SUPUESTO = sin comprobar.

## Qué hacer (5 minutos de juego)

1. Launcher: *Soporte* > *Más variables* > «Variables de entorno»: `CLANCY_FORK_ALIAS_LOG=1` (si ya hay otras, separadas por `;`).
2. JUGAR, cargar la partida y jugar normal **5 minutos** desde que se ve el mundo: caminar, manejar, entrar a un interior, agua cerca, abrir el mapa una vez. Que uno
   de los minutos sea de noche o con sombras largas, si se puede.
3. Cerrar el juego y mandar **`logs\leapfrog3-pages.csv`** y **`logs\native.log`**, antes de volver a jugar: los dos se pisan en cada inicio.
4. Sacar la variable.

El `.csv` no tiene rutas, nombres ni direcciones de memoria. `native.log` puede tener rutas con tu usuario de Windows.
Para verlo ahí mismo: `python alias_estimate.py leapfrog3-pages.csv` (está en el overlay).

## Lo que ya se puede decir sin jugar

| Dato | Valor | De dónde |
|---|---|---|
| Páginas del pool que el juego pide en consola | Series S: 0x1290 × 64 KiB = **297 MiB**; Series X: 0x2C60 = **710 MiB** | CÓDIGO, `crates/clancy-game/src/hooks.rs` `alias_pages`. Ahí entra todo lo que está vivo a la vez, con buffers, en el formato de la consola |
| Motor normal, RX 6600 | 1571 MB con memoria propia, **593** compartida | MEDIDO por upstream, `cardmem.rs:1668` |
| 1440p nativo, según cuánto se exige compartir | propia 3391; cualquier página 1129; 50 % 1219; 90 % 1760; todas 2045 MB | MEDIDO por upstream, `poolheap.rs` `share_min` |
| Límites de 8 GB, 1440p | propia 2314; cualquier página 1287; por bytes 1928 MB | MEDIDO por upstream, `poolheap.rs` `alias_bytes` |
| De lo que el juego crea, cuánto usa | 530 de 644 recursos; 1072 de 1645 MiB (**65 %**) | MEDIDO por upstream, cabecera de `poolheap.rs` |

El 1571 cuenta **todo** lo que el juego crea; el nativo crea cada textura recién cuando se usa, así que esa parte del ahorro ya la tiene. INFERIDO, con la cuenta a la vista:

- usado: 1571 × 0,65 ≈ 1020 MB. Empaquetado, solo lo usado: 593 × (387/476) ≈ 480 MB; todo: 593 MB.
- **Regla de 8 GB del motor normal (cualquier página): ~430–540 MB menos.** Es la que deja puntos en el agua y bordes de color.
- **Regla por bytes**: 1928 empaquetado contra 2314 × 0,65 ≈ 1505 usado: **~0**. Con *todas las páginas* upstream vio lo mismo: 4453 MB de texturas y copias sin
  compartir contra 4473 compartiendo, en una de 16 GB (`cardmem.rs` `share_pool`).
- El techo es ~1020 − 297 ≈ 720 MB, y no se alcanza: lo impiden el formato de la PC y que una textura es un solo tramo del heap.

O sea: lo esperable es **DUDOSO** (pasa de 300 MiB solo con la regla que deja artefactos). Es una proyección de otro motor y otras resoluciones: no se sabe a qué resolución
se midió el 1571, ni qué parte de los 1650–1900 MiB del nativo es del pool. Eso contesta el registro. Además parte de esos MiB son texturas que nadie usa hace rato, que
otro cambio puede sacar sin compartir nada: el estimador da también el ahorro **sin contarlas**, y ese es el que se suma al otro.

## Cómo funciona en el motor normal

`crates/clancy-gpu/src/poolheap.rs`, `barriers.rs`, `host.rs` (`pool_init_send`).

1. **Quién**: los objetos del título (texturas y buffers) con dirección dentro del rango del pool. El título los crea todos antes de usar ninguno, y de nuevo al cambiar resolución u opciones.
2. **Quién con quién**: las páginas físicas detrás de cada dirección (`regions::pool_pages`). Dos se pisan solo si comparten páginas; `CLANCY_ALIAS_SHARE_MIN` dice cuántas (0 = alguna en placas
   de < 10 GB, 1 = todas en las demás).
3. **Empaquetado**: de mayor a menor, cada uno en el lugar más bajo que se lo permite; un heap (tres si la placa no mezcla tipos), `CreatePlacedResource`.
4. **Sincronización**: la del título. Toma cada recurso con una barrera desde UNDEFINED (con DISCARD, o un clear detrás) y en esa misma barrera devuelve a UNDEFINED a los que comparten
   páginas con él. El motor las pasa tal cual y agrega: espera a todo lo anterior si `SyncBefore` es NONE, descarte al primer uso y ceros donde el título lee sin escribir.
5. **Final**: el heap espera a que terminen todos sus miembros, las listas que los pudieron nombrar y las copias; recién ahí se reutiliza o se saca de la placa.

### Qué excluye y qué se rompió

| Qué pasó | Arreglo | Commit |
|---|---|---|
| Placa perdida en los primeros cuadros del mundo, 12 de 62 corridas (0 de 30 sin compartir, 1 de 15 en el heap sin pisarse) | descarte de cada textura antes de su primer uso: 0 de 25 | `6944a2dd`, `848fdc1f` |
| Puntos de color en el borde del agua: la copia de la escena se lee un cuadro después | exigir todas las páginas en ≥ 10 GB; R11G11B10 siempre aparte. En una RX 9070 XT seguían aun con todas las páginas: el orden de los texels en PC no es el de la consola | `e5167c56`, `1f73c648`, `adae0edb` |
| Bordes de color: se pisaba más de lo que comparten en la consola | `CLANCY_ALIAS_BYTES`, apagado: cuesta ~640 MB | `af2b98ca`, `f09c5c29` |
| Bloques de color y flecos: el título lee después de un DISCARD sin escribir, y en consola da cero | clear a cero (`CLANCY_POOL_ZEROS`); también copiando ceros costaba 1/5 de los fps | `524e4fe8` |
| Carrera entre la que se suelta y la que se toma | esperar a todo lo anterior | `cdace975` |
| Barrera sobre una textura ya destruida; page faults en heaps liberados (RDNA2 sobre todo) | la lista y las colas de retiro sostienen textura y heap | `df5c08d2`, `58d6dbfd` |
| Cambio de resolución: heap viejo y nuevo a la vez, 1,1 → 3,1 GB | reutilizar el heap, y ocho arreglos más sobre cuándo es seguro y con qué memoria se cuenta | `29a40ee1` … `675b1447`, `e288abe9` |
| fps por el piso en 8 GB: el heap tenía prioridad normal | prioridad de render target | `b4a24524` |

Al final upstream lo dejó **automático**: comparte solo si las propias no entran, porque en placas grandes no ahorraba nada.

## Qué tiene y qué le falta al nativo

| Hace falta | En el nativo |
|---|---|
| Rango del pool | **Está**: `system/memory.rs` `pool_range`, `in_pool` |
| Páginas por dirección | **Llega y se tiraba**: `pool_page(at, número)`. Ahora se anota, solo con el registro prendido. Que el segundo argumento sea el número es INFERIDO de la firma; el registro cuenta lo que no se entienda |
| Todos los objetos antes del primer uso | A medias: se avisan (`Hears::made`), pero la textura se crea al usarse. Por eso el estimador reparte lugar **en orden de creación** |
| Saber cuándo se toma una textura | **Falta**: `recorder.rs` `waiting` no lee las `Flags` de la barrera (+56), y `hooks.rs` `nothing` descarta las barreras entre segmentos. El registro cuenta cuántas desde UNDEFINED y con DISCARD sí llegan |
| Barreras de aliasing | **Falta**, y choca con el diseño: `layouts.rs` deja toda textura en COMMON al empezar y terminar cada lista |
| Descarte al primer uso, ceros | **Falta** |
| Retiro que espera listas y vistas | Está para texturas (`retire`, 6 cuadros, `make_room`); falta que el heap espere a todas las suyas |

## Diseño propuesto, si los números dan

1. **Lugares**: módulo nuevo sin D3D (`fork_alias.rs`): páginas, regla y lugar más bajo, igual que el estimador y con las mismas pruebas. En orden de creación, heaps de 64 MiB que se crean al primer uso y se
   sueltan vacíos. Varios heaps y no uno: Windows saca de la placa de a heap entero, y uno de 600 MiB sería todo o nada.
2. **Creación**: `make` recibe un lugar opcional y usa `CreatePlacedResource2` (la variante que acepta layout y formatos casteables, como el `CreateCommittedResource3` de hoy).
   Si falla, committed como ahora. `Tex` sostiene el heap.
3. **Primer uso**: antes de la próxima lista que se mande, UNDEFINED → COMMON con DISCARD. Obligatorio, sin interruptor.
4. **Tomar y soltar**: leer `Flags` en `waiting`, y dejar de descartar en `nothing` las que salen de UNDEFINED. Al tomar B: barrera global de todo a todo, UNDEFINED → destino con DISCARD, y **olvidar** a las que B pisa: su
   estado pasa a «sin contenido», para que `leave` y `enter` no les pongan barreras.
5. **Ceros**: la regla `zeroing` del motor normal, solo los clears.
6. **Aparte siempre**: R11G11B10, profundidad con gemelas, lo que lee el procesador, lo que usan pases nuestros (entradas de FSR/XeSS/DLSS y de la generación de cuadros, niebla, agua),
   lo que se lea antes de escribirse en algún cuadro, y lo que esté fuera del pool. Las texturas propias de XeSS y de la generación no pasan por `textures.rs`: no cambian.

### Riesgos, de peor a menor

| Riesgo | Evidencia | Cómo se acota |
|---|---|---|
| Placa perdida por falta de descarte | 12 de 62 en el motor normal | punto 3, en la primera etapa, antes de pisar nada |
| **Propio del nativo**: al cerrar una lista, `leave` lleva todo a COMMON. Si A ya fue pisada por B, esa barrera puede escribir metadatos de compresión encima de B | CÓDIGO `layouts.rs` `leave`; que escriba es SUPUESTO | punto 4 («olvidar») y prueba en WARP con la capa de depuración |
| **Propio del nativo**: el título deja las barreras de toma entre segmentos, que hoy se tiran. Sin ellas no hay momento seguro para pisar | CÓDIGO `hooks.rs`; cuántas son, lo dice el registro (línea `D`) | si casi ninguna llega, la primera tarea es leer esas funciones; si no se puede, no se hace |
| Lista de compute que todavía usa A mientras la gráfica toma B | CÓDIGO `submit.rs`: una cola gráfica y cuatro de compute | hasta la etapa 4, las que se vean en compute, aparte; el estimador dice cuántos MiB son |
| Agua, bordes, bloques de color | tabla de arriba | formatos aparte, regla por bytes, ceros |
| Page fault por heap soltado o reutilizado temprano | seis arreglos en el motor normal | retiro por heap |
| Residencia: `stale::count` y el sueño de `asleep.rs` trabajan por textura; una *placed* no es residente por sí misma, lo es su heap | CÓDIGO `stale.rs`, `strayed.rs`; lo otro, reglas de D3D12 | prioridad y Evict por heap; toca archivos de otros cambios |
| Vistas que apuntan a la que fue pisada: leen basura, no fallan | INFERIDO | nada: en la consola pasa igual |

### Etapas (cada una apagada por defecto, con su interruptor)

| Etapa | Qué | Pasa si |
|---|---|---|
| 0 | registro y estimador (**esto**) | el veredicto no es «NO VALE LA PENA» ni «NO CONCLUYENTE» |
| 1 | en heaps, **sin pisarse**: descarte, retiro y prioridad por heap | 5 inicios sin perder la placa, misma imagen, uso ±5 % |
| 2 | tomar y soltar: se leen las barreras y se cuentan los errores, sin pisar | 0 usos sin toma previa |
| 3 | se pisan solo blancos de color y profundidad de un cuadro, regla por bytes | imagen igual en agua, vidrio, foco y noche |
| 4 | más clases (compute) o la regla por páginas, si los MiB lo justifican | el estimador y el uso medido coinciden ±100 MiB |

**Esfuerzo** (INFERIDO, hecho por agentes): 1000–1500 líneas de Rust con pruebas, 60–80 mil tokens: unos 10 minutos de escritura. Lo largo es la espera: 8–12 corridas de CI de 11–41 minutos (lo que tardaron
las de estas ramas), o sea entre 2 y 8 horas, más **una sesión corta del jugador por etapa** (de la 1 a la 4), que no se puede reemplazar: los artefactos y la placa perdida no salen en CI.

## El registro

`CLANCY_FORK_ALIAS_LOG=1`; `CLANCY_FORK_ALIAS_EVERY` = cada cuántos cuadros mira (150). Código: `render/fork_alias_log.rs`. Apagado, cuesta mirar un bool. Prendido:

- mientras no mira, por cuadro: comparar tres contadores. Una línea por textura creada o soltada;
- 4 cuadros seguidos de cada 150: qué hizo cada lista con cada textura, y en qué orden fueron las listas a la placa. No pide nada a la placa;
- escribe un hilo aparte. Tope: 32 MiB. INFERIDO: 2–5 MB en 5 minutos. Una textura creada y soltada dentro del mismo cuadro no sale.

Texto, una línea por dato, `tipo,campos`; la cabecera del archivo tiene los nombres.

| Línea | Qué |
|---|---|
| `T` | textura nueva: id, medidas, formatos, muestras, flags (1 blanco, 2 profundidad, 4 compute), bytes en la placa, gemelas, si la lee el procesador, si es del pool, bytes en la consola, corrimiento en la primera página, **páginas** `primera:cantidad;...` |
| `X` | textura soltada |
| `P` | páginas que dio el título: cuántas, distintas, y las que no se entendieron |
| `S`, `A` | uso y budget; por textura, cuadros desde que se tocó y si tiene la prioridad mínima |
| `L`, `R` | qué hizo una lista: `id:primero:todo` (1 se lee, 2 la escribe compute, 4 blanco, 8 profundidad, 16 se copia, 32 pase nuestro, 64 tomada desde UNDEFINED, 128 se copia en ella); la lista fue a la cola |
| `F`, `B`, `W` | fin de cuadro; su última lista; fin de la mirada |
| `D` | barreras que llegan al nativo: todas, desde UNDEFINED, con DISCARD, con ambas |

## El estimador

    python tools/leapfrog3/alias_estimate.py leapfrog3-pages.csv [--json] [--heap-mib 64]

Da, como mínimo / típico (mediana) / máximo de las muestras con el mundo dibujado: lo que ocupan hoy, lo que el título ya comparte (direcciones contra páginas), el tamaño empaquetado y el ahorro neto con tres reglas,
qué queda aparte y por qué, y cuánto de lo que comparte se usa también en colas de compute. `tools/leapfrog3/example_pages.csv` es un ejemplo **sintético**.

| Veredicto | Cuándo |
|---|---|
| `NO VALE LA PENA` | ni la regla que más ahorra llega a 300 MiB típicos |
| `VALE LA PENA` | la regla por bytes llega a 300 |
| `DUDOSO` | llega solo la de páginas: el ahorro viene con los artefactos conocidos |
| `NO CONCLUYENTE` | menos de 10 muestras del mundo, números de página que no se entienden, o más del 20 % de los pares se usan a la vez (el mapa no sería el que se supone) |

Límites:
- «Se usan a la vez» cuenta solo lo seguro: una lista lee algo después de que otra escribió en las mismas páginas. Las lecturas por tablas que el juego no anuncia no se ven, y tampoco un blanco que conserva lo que tenía.
- Son 4 cuadros de cada 150: lo que pasa una vez por minuto puede no salir. «Guarda algo del cuadro anterior» puede quedar corta.
- Con bytes o entera también quedan aparte las que no se vieron usar: el ahorro real puede ser algo mayor.
- El tamaño de cada textura es el que dice el driver; los heaps se cuentan enteros, de 64 MiB.
