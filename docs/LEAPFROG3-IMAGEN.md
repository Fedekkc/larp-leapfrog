# larp-leapfrog 3: imagen y launcher

Marcas: **MEDIDO** (visto en el código, el historial o el CI), **INFERIDO** (se deduce), **SUPUESTO** (sin comprobar).
Nada de esto se probó todavía en el juego.

| Interruptor (variable de entorno) | Por defecto | Efecto |
|---|---|---|
| `CLANCY_FORK_FINAL_BLUR` | **off** | `1` *mientras se hace el pack*: usa nuestro shader final con motion blur |
| `CLANCY_FORK_XESS_RESUME` | **off** (desde 3.2) | `1`: XeSS FG vuelve de una pausa desde el segundo cuadro, como el motor normal. Sin ponerla: como upstream |
| `CLANCY_FORK_VRAM_WARN` | on (600 MiB) | launcher: `0` no avisa; un número es otro límite en MiB. Es la única que se pone como variable de Windows (`setx`): el launcher la lee de su propio entorno, no de su campo de variables |

## 1. Vidrios rompibles (`cad3ecfdcdcf2a7d`)

- MEDIDO: el motor normal lo salteaba en toda AMD hasta el commit `23052886` (15/12). Ese commit lo devolvió a RX 6000 y
  RX 7000 y lo dejó afuera en RX 9000, donde se cae el compilador del driver (`amdxc64`). La prueba que cita son cuatro
  corridas en una **RX 7800 XT**; para RX 6000 no cita ninguna.
- MEDIDO: el nativo entró entero en `04a67e99` (27/12) con otra regla, tomada de otros forks (vodka-rdna, Vados2343 #3699,
  ver `native/NOTICE.md`): afuera en RX 6000 y RX 9000 porque "tira el driver o para la placa".
- INFERIDO: divergen por tener orígenes distintos, no porque alguien los haya comparado. Los dos traducen el shader con
  conversores distintos, así que andar en el normal no garantiza nada en el nativo.
- **3.2: el interruptor `CLANCY_FORK_GLASS_PREPASS` se quitó del código.** En RX 6000 (RDNA2) el nativo saltea siempre el prepase,
  igual que upstream; ponerla no hace nada y no hay forma de pedirlo. Motivo: lo único que podía dar era un cuelgue del driver (TDR)
  con posible reinicio, y contra un cuelgue de la placa *dibujando* no hay red. Los vidrios de los autos pueden verse algo más oscuros.
- El motor normal (no el nativo) conserva la suya de upstream, `CLANCY_AMD_GLASS_PREPASS`: no es del fork y no se toca.

## 2. Shader final con desenfoque de movimiento (`6318f669e4f17d65`)

- MEDIDO: el nativo **ya dibuja el motion blur**: sin reemplazo usa la traducción del shader del juego. El reemplazo hace
  las mismas cuentas leyendo menos veces las constantes. INFERIDO: la ganancia sería de tiempo de GPU, no de imagen.
- Portado: `native/pack/shaders/replace/6318f669e4f17d65.pixel.hlsl` = el del motor normal más los cambios que el nativo ya
  tenía en `7c649c422f6208e4`. Un test obliga a que los dos difieran solo en el tramo del blur, otro a que declaren los
  mismos recursos. En NVIDIA queda la traducción, como con el hermano.
- **Cómo se distribuye** (MEDIDO en `build.rs` y `apps/game/src/setup`): el HLSL se compila en el CI y va *dentro* de
  `clancy-native.exe`, que está en el overlay. Pero el juego lee `render.pack`, que ese exe arma en la PC del usuario, y
  un pack con la versión vigente (`PACK_VERSION` 5) no se rehace. El overlay solo no cambia nada en un pack existente.
- No se subió `PACK_VERSION`: obligaría a todos a rehacer el pack por algo sin probar.
- El atajo de `render/renewed.rs` (cambiar un shader sin rehacer el pack) hoy es solo para compute y exige que los
  recursos declarados coincidan. INFERIDO: acá no coincidirían, porque la traducción toma sus vistas por registros.
- MEDIDO en la integración (`apps/clancy-launcher/src/engine.rs`, `setup`): el launcher prepara el pack **sin ninguna** `CLANCY_*`, tampoco las del campo
  de variables, así que con el launcher oficial este interruptor no hace nada. El launcher del fork le pasa esta sola (`pack_choices`).
- Para probarlo (hace falta el launcher del fork): cerrar el juego, poner `CLANCY_FORK_FINAL_BLUR=1` en *Soporte* > *Más variables*, borrar `bin\native\render.pack.from` y
  `bin\native\ready.txt`, y jugar desde el launcher: rehace el pack (minutos). Para volver, sacar la variable y borrar los
  mismos dos archivos. Riesgo: si el shader fallara, la imagen final sale negra.

## 3. XeSS FG con HDR en AMD: nativo contra normal (`xefg.rs`)

| Tema | Resultado |
|---|---|
| Espacio de color / HDR | Igual: R10G10B10A2, PQ/BT.2020 puesto sobre el swap chain de Intel. El nativo además manda metadatos HDR10 |
| Imagen sin HUD | Mismo tamaño, formato y codificación que el back buffer; con HDR las dos pasan por el mismo shader |
| Profundidad invertida, matrices | Igual (mismas banderas y mismas matrices, por filas) |
| Escala de vectores | Igual, salvo que el nativo cambia un 0 por 1 |
| Jitter | Igual: el que se le pasa al upscaler, en píxeles de render |
| Reset tras cortes | **Distinto**; el arreglo está, apagado por defecto desde 3.2 (`CLANCY_FORK_XESS_RESUME=1`) |

**3.2: apagado por defecto** (nadie lo vio en una placa; sin la variable XeSS FG vuelve de una pausa exactamente como en upstream). Con
`CLANCY_FORK_XESS_RESUME=1`: tras una pausa (menú, video, carga) el nativo describía el primer cuadro con XeSS FG todavía *apagado* y lo
prendía después. El motor normal cambió ese orden (`CLANCY_XESS_FG_STEADY=resume`, su valor por defecto) porque la
librería de Intel no toma lo que se le dice estando apagada. INFERIDO: ese cuadro llevaba el aviso de "historia nueva"; si
se perdía, el siguiente podía interpolarse contra la imagen de antes del corte. Con `=1` hace como el normal: vuelve en el segundo
cuadro seguido con datos, prende primero y describe después, con reset. Log: `leapfrog3: XeSS FG goes on after a rest ...`.

**Dudoso, sin tocar**:
- El nativo informa el tiempo de cuadro real; el normal manda 0 ("no sé") salvo cuando él mismo marca el ritmo.
- Sin cámara válida el nativo no genera; el normal genera con matrices identidad. Lo del nativo es más prudente.
- El normal deja de esperar a XeLL antes del tick si tarda más de 250 ms tres veces seguidas; el nativo no tiene ese
  resguardo. Si aparecen congelones de cientos de ms con XeSS FG, mirar ahí primero.
- `native/docs/PC_RENDER.md` dice que XeSS FG nativo se probó en el juego en una NVIDIA, sin HDR, y en ninguna AMD.

## 4. Launcher (`Clancy Launcher.exe`)

- Aviso antes de jugar (`src/vramusers.rs`): si los demás procesos suman 600 MiB o más de memoria dedicada de la placa, dice
  el total y los 5 mayores, y pregunta si iniciar igual. Una vez por apertura del launcher. No cierra ni abre procesos:
  lee el contador de Windows `GPU Process Memory(*)\Dedicated Usage` (tope de espera: 2 s). `dwm.exe` cuenta.
- La fila de versión de FSR (Gráficos) queda habilitada con el motor nativo. Solo sirve con el `clancy_native.dll` del fork:
  el oficial 3.1.3 ignora la elección.
- Va en su propio workflow, `leapfrog3-launcher`, y en su propio artefacto: **no** está en el overlay del nativo. Para
  instalarlo, reemplazar `Clancy Launcher.exe` en la raíz de Clancy, guardando antes el original.

## Qué tiene que hacer el usuario

Puntos 1 y 3: alcanza el overlay de `bin\native` (el launcher vuelve a preparar solo el programa del juego, no el pack).
Punto 2: rehacer el pack a mano, y es opcional. Punto 4: reemplazar el launcher.
