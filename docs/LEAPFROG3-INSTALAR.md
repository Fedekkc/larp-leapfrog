# larp-leapfrog 3.3: instalar, tres pruebas y validar

Esta versión (3.3 sobre 3.1.8) no se probó todavía en el juego. Va sobre la release oficial de **Clancy 3.1.8** (no sobre 3.1.6, 3.1.7 ni otra versión
del fork: el `render.pipelines` y el pack tienen que ser los de la 3.1.8). Hacelo sobre una **copia** de tu carpeta de Clancy 3.1.8, no sobre la que usás.

Prioridad de esta versión: que no pueda colgar la placa ni reiniciar la PC. Por eso **por defecto solo está prendido lo que baja topes o mide**;
lo que mueve memoria se prueba después, por etapas (PRUEBA 2), y lo que cambia la imagen aparte (PRUEBA 3).

**Dos cosas de upstream vienen prendidas sin que nadie las prenda**, y las dos sacan memoria de la placa (`Evict`):

1. **El reclaim** (desde 3.1.6). Corre solo cuando Windows dejó ≥ 128 MiB afuera y hay 128 MiB libres, o ≥ 256 MiB afuera aunque no haya lugar: saca y
   vuelve a pedir enseguida las texturas de render en uso y los heaps de rayos, con las colas quietas. Hasta una vez por minuto; **desde 3.1.8, a los
   10 s** si salieron 32 MiB más desde el anterior. Acá corre con los resguardos del fork (no toca lo que muestra la ventana, espera a la ventana y al
   mapper, y solo cuenta lo que el fork cree que está afuera de verdad). Se apaga con `CLANCY_CARD_RECLAIM=0`.
2. **Las texturas de render muertas duermen** (nuevo en 3.1.8). Con menos de 768 MiB libres (en una RX 6600: casi siempre), las que nadie escribe hace
   rato se copian a RAM, lo que las leía pasa a leer la copia, y la original sale de la placa hasta que alguien la vuelva a escribir. Es lo que hacía
   `CLANCY_FORK_SLEEP`, que **ya no existe**: quedó el de upstream, con cuatro salvaguardas del fork (no duerme lo que mostró la ventana; no saca nada
   hasta que la placa terminó con lo que podía leerlo; si despiertan más de 6 en un minuto descansa 10 minutos, y a la tercera vez se apaga por la sesión; se cuenta en `watch:`). Se apaga con
   `CLANCY_NATIVE_PICTURES_SLEEP=0`.

La receta «PRUEBA 1 quieta» (abajo) apaga las dos.

## Qué se reemplaza

Son dos artefactos del CI de la rama `v3-318-int`. Los dos tienen que decir el mismo `commit` (`LEAPFROG-VERSION.txt` y `LEAPFROG-LAUNCHER.txt`).

| Artefacto | Archivo | Va a |
|---|---|---|
| `leapfrog3-native-overlay-<commit>` | `bin\native\clancy_native.dll` | `<Clancy>\bin\native\` |
| | `bin\native\clancy-native.exe` | `<Clancy>\bin\native\` |
| | `bin\native\NOTICE.md`, `THIRD-PARTY-NOTICES.md` | igual (textos de licencia) |
| `leapfrog3-launcher-<commit>` | `Clancy Launcher.exe` | `<Clancy>\` (la raíz) |

Lo demás del overlay no lo usa el juego: dejalo en una carpeta aparte. Son los `LEAPFROG3*.md` y los scripts para leer el log
(`watch.py`, `present.py`, `cost.py`, `pressure_report.py`, `alias_estimate.py`, `upstream_check.py` con su `upstream_watch.tsv`).
**No** copies ni borres `bin\native\render.pipelines`: es el de la 3.1.8, sin él el launcher no ofrece el motor nativo.

## Pasos

1. Cerrá el juego y el launcher.
2. Copiá la carpeta entera de Clancy 3.1.8 a otro lado (por ejemplo `Clancy-leapfrog`). El original queda como backup.
   Las partidas pueden estar fuera de esa carpeta: hacé también una copia de ellas (página *Partidas*).
3. En la copia, guardá en `backup-3.1.8\` los tres que se van a reemplazar: `bin\native\clancy_native.dll`, `bin\native\clancy-native.exe` y
   `Clancy Launcher.exe`.
4. Copiá encima los de los artefactos: el contenido de `bin\native\` del overlay sobre `<Clancy>\bin\native\`, y `Clancy Launcher.exe` sobre el de la raíz.
   (Opcional: comparar con `SHA256SUMS.txt`: `Get-FileHash archivo` en PowerShell.)
5. Abrí el `Clancy Launcher.exe` **de la copia**. En *Inicio*, *Motor*: Nativo.
6. JUGAR. Si avisa que otros programas usan mucha memoria de la placa, cerralos: es del fork.

### Qué se vuelve a preparar la primera vez

MEDIDO en el código (`engine.rs` `stamp`, `setup/mod.rs`): el launcher anota tamaño y fecha de esos dos archivos de `bin\native` y del juego. Como cambiaron:
- corre `clancy-native.exe setup`, que rehace el programa del juego (`clancy-game.exe`);
- **no** rehace `render.pack` (lo largo) si ya estaba hecho para tu placa: su versión no cambió;
- vuelve a pasar por los pipelines. INFERIDO: va rápido si el driver los tiene guardados; si no, tarda como la primera vez.

### Confirmar que está activo

En `logs\native.log`, cerca del principio (sin ninguna variable puesta, en una RX 6600):

    leapfrog3: profile 8gb (auto): track=1, squeeze=0, release=1, margin_mb=300, squeeze_mb=256, room_net=1, bench=0, bench_shared=0, ..., cold=0, cold_mbps=8, stream=0, reclaim=0, owner=1, owner_buffers=0; whatever the profile: watch=1, present=1, perf=0, ...
    leapfrog3: card 0x1002 with ... MiB: track on (margin 300 MiB), squeeze off (256 MiB), release on, net room on

Lo que pusiste vos aparece con `(the player's)` al lado.

### Volver atrás

Cerrá todo y restaurá los tres archivos de `backup-3.1.8\` (o usá la carpeta original). El launcher vuelve a preparar solo.
Una actualización desde el launcher también pisa los archivos del fork.

## Dónde van las variables

MEDIDO en el código (`apps/clancy-launcher/src/play.rs`): el launcher **borra** todas las `CLANCY_*` de su entorno antes de abrir el juego
(`with_environment`) y pasa solo las suyas y las de su campo. Un .bat, `set` o `setx` no sirven.

- Dónde: página **Soporte**, grupo **Más variables**, campo **«Variables de entorno»** (en inglés: *Support*, *More variables*, *Environment variables*).
  En `launcher.ini` es la clave `extra`.
- Formato: `NOMBRE=valor`, separadas por **punto y coma**. Los espacios alrededor no importan. Lo que no empiece con `CLANCY_` se ignora sin avisar.
- Ejemplo: `CLANCY_FORK_PASS_TIMES=1;CLANCY_FORK_RT=min`
- Cuentan desde el próximo JUGAR. Lista completa: `LEAPFROG3.md`.
- Excepción: `CLANCY_FORK_VRAM_WARN` la lee el launcher de su propio entorno: `setx CLANCY_FORK_VRAM_WARN 0` y volver a abrirlo.

## Las tres pruebas (recetas para el campo de variables)

Cada receta es **todo** el contenido del campo «Variables de entorno» (*Soporte* > *Más variables*); se copia tal cual, con `;` entre una y otra.
Una prueba por sesión, en este orden, y la siguiente solo si la anterior anduvo bien. No hace falta jugar una hora: 15–20 minutos normales alcanzan
para ver si algo anda mal; lo que tarda 47 minutos en aparecer se mira después en los logs que vayas juntando.

**Siempre**: `logs\native.log` se borra en cada JUGAR. Al cerrar el juego, **copiá `logs\native.log` con otro nombre antes de volver a abrirlo**
(`prueba1.log`, `prueba2.log`, …). Si se colgó o se reinició la PC, copiá también `logs\native-start.log`.

### PRUEBA 1: segura, para jugar normal

    CLANCY_FORK_PROFILE=8gb

(En una RX 6600 el campo vacío hace lo mismo: el perfil `8gb` se elige solo en AMD con menos de 10 GB. Ponerlo deja dicho en el log que fue pedido.)

Qué hace: baja el tope de las texturas de archivos 300 MiB bajo el budget (`track`), deja 192 MiB libres con ray tracing (`reserve`), suelta heaps
vacíos de buffers cuando Windows sacó algo (`release`), lleva la cuenta de qué hay afuera (`owner`) y escribe las líneas por minuto.
**No** hace squeeze, no muda texturas por frías, no toca el streaming ni el bench de rayos: en eso es upstream 3.1.8. El reclaim y las muertas que
duermen son los de upstream 3.1.8 (arriba); el fork le dice al reclaim cuánto hay afuera de verdad, y a los dos les pone sus resguardos.

**PRUEBA 1 quieta** (si querés que **nada** saque memoria de la placa, como era la 3.2 sobre 3.1.4 en la práctica):

    CLANCY_FORK_PROFILE=8gb;CLANCY_CARD_RECLAIM=0;CLANCY_NATIVE_PICTURES_SLEEP=0

Con esa, lo que Windows saque no vuelve salvo por `fetch_back` (pide 384 MiB libres: casi nunca), y las muertas se quedan en la placa. Sirve de
comparación: si los tirones o un problema aparecen con PRUEBA 1 y no con la quieta, es una de las dos cosas de upstream. Para saber cuál, sacá de a
una: solo `;CLANCY_NATIVE_PICTURES_SLEEP=0` (sin dormir, con reclaim) o solo `;CLANCY_CARD_RECLAIM=0` (con dormir, sin reclaim).
El simulador dice que la quieta es la **peor** para jugar largo (nada vuelve): es para comparar, no para quedarse.

Qué mirar en el log:
- `leapfrog3: profile 8gb (CLANCY_FORK_PROFILE): track=1, squeeze=0, …, stream=0, reclaim=0, owner=1, …` y `leapfrog3: card … track on …, squeeze off …`: quedó como se esperaba.
- `leapfrog3: watch: min=… fps_p50=… fps_p5=… free_p50=… out_mib=… out_max=… demoted_at_s=…`: una por minuto. `out_mib` es lo que Windows sacó a la RAM;
  `demoted_at_s=na` quiere decir que no hubo una democión que se quedara. `python watch.py prueba1.log` las resume.
- `leapfrog3: present: …`: una por minuto; qué frena el cuadro (tope de fps, Present, la placa). `python present.py prueba1.log`.
- `leapfrog3: owner: … MiB short; outside: … nobody needs, … to bring back; …`: solo si la placa quedó corta; es una cuenta, no una acción.
- `leapfrog3: track: files' room … MiB (budget …)`: al empezar y cuando el tope se mueve 128 MiB o más.
- `leapfrog3: owner: asked back: …` y enseguida `PC renderer: N MiB outside the card (U of B MiB used): reclaimed residency for X of Y hot textures … in T ms`:
  corrió el reclaim de upstream. **`T ms` es el tirón que costó.** Puede salir hasta una vez por minuto mientras quede mucho afuera; si N no baja de
  una a la otra, no está trayendo nada (probar la receta quieta). `skipped residency reclaim: queues did not drain in time`: no llegó a correr.
- `leapfrog3: reclaim: A MiB outside by the counter, B believed, C missed: upstream's reclaim for much outside waits`: el contador dice que hay ≥ 256 MiB
  afuera y el fork no lo cree (la placa no estaba llena cuando apareció) o cree que son texturas muertas: el reclaim **no** corre por eso. Si esa línea
  coincide con fps por el piso, mandá el log: puede ser que el fork esté frenando algo que hacía falta (se prueba con `;CLANCY_FORK_OWNER=0`).
- En `watch:`, lo nuevo de 3.3: `asleep_n=… asleep_mib=…` (muertas que están dormidas **ahora** y cuánto pesan: eso es lo que 3.1.8 le sacó a la placa),
  `asleep_wait_mib` (copiadas a RAM pero todavía en la placa: tiene que volver a 0 enseguida), `slept` (cuántas durmieron en total), `woke` (cuántas
  volvieron porque el juego las escribió de nuevo), `woke_early` (se escribieron antes de salir), `woke_lost` (no volvieron: se rehicieron vacías), `sleep_rests` (veces que el fork frenó el dormir).
  Lo esperable: `asleep_mib` sube a 100–250 en los primeros minutos y `woke` queda en 0 o muy bajo.
- `leapfrog3: beds: an old picture of N MiB came back to the card in T ms`: una dormida despertó; `T ms` es lo que costó. Si aparece
  `leapfrog3: beds: more than 6 old pictures woke in a minute: none goes to sleep for 10 minutes (time 1 of 3; …)`, el fork frenó el dormir un rato
  (abrir el mapa o un menú despierta varias juntas: una vez es normal); si llega a `… none goes to sleep any more in this session`, mandá el log.
- Con la receta quieta: `asleep_n=0 slept=0` y ningún `reclaimed residency`.
- **No** tienen que aparecer `leapfrog3: squeeze:`, `leapfrog3: fetch_back now`, `leapfrog3: bench:` ni `leapfrog3: stream:`.

### PRUEBA 2: memoria (después de una PRUEBA 1 sin problemas)

    CLANCY_FORK_PROFILE=8gb;CLANCY_FORK_RECLAIM=1;CLANCY_FORK_SQUEEZE=1;CLANCY_FORK_BENCH_SHARED=1;CLANCY_FORK_COLD=1

Qué agrega: con ≥ 128 MiB afuera durante 15 s baja el tope 256 MiB más hasta que haya lugar y muda texturas a memoria nueva; el reclaim (que desde
3.1.6 corre solo) pasa a contar el lugar como el fork (neto, y según cuánto hay afuera) en vez de los 128 MiB de upstream; un solo bench para los builds de rayos; y elige qué texturas
de archivos van al lado por lo que el título pidió hace poco.

Qué mirar en el log, además de lo de PRUEBA 1:
- `leapfrog3: squeeze: X MiB outside for 15 s, … files' room 256 MiB lower until there is` → `squeeze: room made in N s …` → `squeeze: over (A MiB outside before, B MiB now)`:
  si B < 128, funcionó. `squeeze: no room after 45 s` quiere decir que bajar texturas de archivos no alcanzó.
- `leapfrog3: owner: asked back: what never goes … MiB in …, ray heaps …, render textures …` y enseguida `PC renderer: … reclaimed residency for … in N ms`:
  el reclaim corrió; **N ms es el tirón que costó**. `owner: a reclaim brought nothing back` / `brought memory back`: qué aprendió.
- `leapfrog3: bench: shared N MiB (peak …), … temporary blocks (…), 0 waits (… times full); … MiB in use in … buffers, at most 128 MiB stay`: por minuto; `times full` alto quiere decir que 128 MiB quedan cortos (`CLANCY_FORK_BENCH_MB`).
- `leapfrog3: cold: the heap the title asked least of leaves the card first, …` al arrancar y `leapfrog3: cold: level=1 … beside_hot_mib=… went_hot_mib=…` por minuto.
- En `watch:`, comparar con `prueba1.log`: `out_mib`/`out_max` más bajos, `h100` (cuadros de más de 100 ms) no más altos.

Si querés ir más despacio, PRUEBA 2 se puede partir en cuatro sesiones agregando de a una, en este orden: `CLANCY_FORK_COLD=1`,
`CLANCY_FORK_BENCH_SHARED=1`, `CLANCY_FORK_SQUEEZE=1`, `CLANCY_FORK_RECLAIM=1`. Desde 3.1.6 `RECLAIM=1` cambia poco (el simulador no lo distingue de
dejarlo en 0): es el último y el menos importante.

### PRUEBA 3: rendimiento (cambia la imagen; no depende de PRUEBA 2)

Primero una, después la otra, y recién después las dos:

    CLANCY_FORK_PROFILE=8gb;CLANCY_FORK_PERF=1

    CLANCY_FORK_PROFILE=8gb;CLANCY_FORK_RT=min

    CLANCY_FORK_PROFILE=8gb;CLANCY_FORK_PERF=1;CLANCY_FORK_RT=min

Qué hacen: `PERF=1` sostiene en *low* la luz de la niebla y su ray march, las estructuras de rayos y los espejos (valores que el propio juego tiene; no
escribe `settings.ini`; `PERF=2` baja además GI, sombras, reflejos, partículas, agua y cantidad de gente y autos). `RT=min` deja el ray tracing en su
trabajo mínimo (`LEAPFROG3-RT.md`). Ninguna de las dos deja afuera programas ni mueve memoria por su cuenta.

Qué mirar en el log:
- `leapfrog3: perf: level 1 (CLANCY_FORK_PERF=1): held for this run: volumetrics_lighting_quality=low, …; settings.ini is not written` al arrancar: qué opciones quedaron sostenidas (y cuáles ya tenías igual o más bajas).
- `leapfrog3: rt: min (asked: min): the engine's settings for rays at their lowest, moving structures updated every other time` al arrancar.
- En `watch:`: `fps_p50`, `fps_p5` y `gpu_pct` contra `prueba1.log`, **en el mismo lugar y con la misma partida**; `rays_mib` y `used_mib` más bajos.
- **Por qué `RT=min` importa para la memoria** (MEDIDO en una sesión de 17 min con 3.2): el uso pasó de 5,8 a 7,35 GiB con budget 6,6, y lo que creció
  fueron rayos (160 → 986 MiB, más 42 → 246 de triángulos) y buffers de geometría (1584 → 2188); las muertas eran 70–254 MiB. Dormirlas (3.1.8) saca
  ~190 de los ~750 MiB de exceso; **el resto solo baja pidiendo menos rayos**. Cuánto baja `rays_mib` con `min` no está medido: es lo que esta prueba
  contesta (simulador, T12 de `LEAPFROG3-SIM.md`: con la mitad de rayos esa sesión no pasaba el budget). `RT=off` los saca todos, con otra imagen.
- En `present:`: si lo que frena el cuadro deja de ser la placa.
- Para ver qué efecto cuesta qué: agregar `;CLANCY_FORK_PASS_TIMES=1` y `python cost.py prueba3.log` (`LEAPFROG3-COSTO.md`). Solo para medir.

### Si algo anda mal: qué apagar primero

Copiá el log antes de reabrir. Después:

| Qué pasó | Primero | Si sigue |
|---|---|---|
| **Cuelgue, pantalla congelada, «device removed», reinicio** | volver a PRUEBA 1 (borrar del campo todo menos `CLANCY_FORK_PROFILE=8gb`). Si fue en PRUEBA 2, lo más probable por orden: `BENCH_SHARED`, `SQUEEZE`, `COLD`, `RECLAIM`. Si fue en PRUEBA 1: **la receta quieta** (`;CLANCY_CARD_RECLAIM=0;CLANCY_NATIVE_PICTURES_SLEEP=0`), sobre todo si las últimas líneas del log hablan de `reclaimed residency`, `asked back` o `beds:`, o si `asleep_n` venía subiendo | `CLANCY_FORK=0;CLANCY_CARD_RECLAIM=0;CLANCY_NATIVE_PICTURES_SLEEP=0`; si con eso también pasa, restaurar el backup: no es del fork ni de lo nuevo de upstream |
| **Imagen negra, congelada o texturas negras** | sacar `CLANCY_FORK_RT` y `CLANCY_FORK_PERF`; después agregar `;CLANCY_NATIVE_PICTURES_SLEEP=0` (algo que upstream dio por muerto y no lo estaba); después `CLANCY_FORK_COLD` y `CLANCY_FORK_RECLAIM` | `CLANCY_FORK=0` |
| **Tirones nuevos (cada tanto, de 0,1–2 s)** | mirar si coinciden con `reclaimed residency … in N ms` → agregar `;CLANCY_CARD_RECLAIM=0` (el reclaim es de upstream; sacar `CLANCY_FORK_RECLAIM` no lo apaga); con `beds: … came back … in N ms` o `woke` subiendo en `watch:` → agregar `;CLANCY_NATIVE_PICTURES_SLEEP=0`; con `squeeze:`/`fetch_back now` → sacar `CLANCY_FORK_SQUEEZE`; con `cold:` moviendo mucho (`went_hot_mib`) → sacar `CLANCY_FORK_COLD` | `CLANCY_FORK_RELEASE=0`, después `CLANCY_FORK=0` |
| **Texturas borrosas o que tardan en llegar** | bajar el margen: agregar `;CLANCY_FORK_MARGIN_MB=200`; si estaba, sacar `CLANCY_FORK_COLD` | `CLANCY_FORK_TRACK=0` |
| **Menos fps que con la 3.1.8 oficial en el mismo lugar** | `CLANCY_FORK_WATCH=0;CLANCY_FORK_PRESENT=0` (solo miden) | `CLANCY_FORK=0` y comparar de nuevo |

`CLANCY_FORK=0` apaga todo lo de memoria del fork sin desinstalar (y sus salvaguardas sobre lo de upstream), pero **no** el reclaim de upstream (eso es `CLANCY_CARD_RECLAIM=0`) ni las muertas que duermen (`CLANCY_NATIVE_PICTURES_SLEEP=0`); qué sigue distinto de upstream aun así está en `LEAPFROG3.md` («Con `CLANCY_FORK=0`»).
Nunca pongas `CLANCY_FORK_OWNER_BUFFERS`, `CLANCY_FORK_SPARE` ni `CLANCY_FORK_FINAL_BLUR` en estas pruebas: no son parte de ninguna. (`CLANCY_FORK_SLEEP` ya no existe: ponerla no hace nada.)
La prueba de presión (`CLANCY_FORK_TEST_PRESSURE_MB`) **no es para la primera sesión**: recién después de PRUEBA 1 y PRUEBA 2 sin problemas (ver abajo).

## Validación corta (unos 20 minutos, una sola vez; **no en la primera sesión**)

Recién después de PRUEBA 1 y PRUEBA 2 sin problemas. La prueba de presión llena la placa a propósito: es lo contrario de una sesión segura.

**Ojo**: `logs\native.log` se borra en cada JUGAR. Después de cada corrida cerrá el juego y copiá el log con otro nombre **antes** de volver a abrir.
Los scripts piden Python 3; si no lo tenés, salteá esos comandos y mandá los logs.

### (a) Prueba de presión: ~7 minutos

Provoca a propósito lo que en una partida pasa recién a los 47 minutos.

1. Cerrá navegador, Discord y grabadores. Campo de variables, **la primera vez con 384**: la receta que estés probando más `;CLANCY_FORK_TEST_PRESSURE_MB=384`
   (por ejemplo `CLANCY_FORK_PROFILE=8gb;CLANCY_FORK_RECLAIM=1;CLANCY_FORK_SQUEEZE=1;CLANCY_FORK_TEST_PRESSURE_MB=384`). Si con 384 dice `NO CONCLUYENTE`
   porque Windows no sacó nada, repetir con `768`. Sin número no hace nada; el tope duro es 2048, y no hay motivo para pasar de 1024.
2. JUGAR, cargá la partida y quedate **quieto en el mismo lugar**, sin menús, **7 minutos** desde que se ve el mundo. En el medio los fps bajan: es la prueba.
3. Cerrá el juego. Copiá `logs\native.log` como `presion.log`.
4. **Sacá la variable del campo.**
5. En la carpeta del overlay: `python pressure_report.py "C:\ruta\presion.log"`

| Dice | Significa |
|---|---|
| `PASA` | Windows sacó ≥ 128 MiB, volvió a < 64 MiB en ≤ 180 s y los fps quedaron en ≥ 95 % de los de antes. El arreglo funciona en tu placa |
| `NO PASA` | no volvió, no volvieron los fps o se perdió la placa. La línea de arriba dice cuál |
| `NO CONCLUYENTE` | no llegó a probar nada (Windows no sacó memoria, ya había afuera, se cerró antes). Si no sacó nada, repetir con el escalón siguiente: 384 → 768 → 1024 |

El simulador (T10a/T10b de `LEAPFROG3-SIM.md`) espera, sobre 3.1.8, que vuelva enseguida con **PRUEBA 1 y con PRUEBA 2** (el reclaim de upstream ya
corre solo), **si** el reclaim alcanza lo que Windows eligió sacar; eso es SUPUESTO y es lo que esta prueba contesta. Con la receta quieta
(`CLANCY_CARD_RECLAIM=0;CLANCY_NATIVE_PICTURES_SLEEP=0`) lo esperable es `NO PASA` por «no volvió».
Un `NO PASA` por «nunca» es una respuesta útil, no un error tuyo. Si el log dice `owner: a reclaim brought nothing back`, puede que lo que quedó afuera no haga falta.

### (b) FSR 4 contra FSR 3.1: 3 minutos cada uno

1. Campo de variables: `CLANCY_FORK_PASS_TIMES=1`
2. Página *Gráficos*, *Versión de FSR*: **la más reciente** (FSR 4). JUGAR, cargá la partida, quedate quieto **3 minutos** en un lugar que vayas a poder repetir
   (lo mejor: recién cargada, sin moverte). Cerrá y copiá el log como `fsr4.log`.
3. *Versión de FSR*: **FSR 3.1**. JUGAR, **la misma partida, el mismo lugar**, 3 minutos. Cerrá y copiá el log como `fsr31.log`.
4. Volvé a la versión que quieras y sacá la variable.
5. `python watch.py fsr4.log` y `python watch.py fsr31.log`

Comparar: fps mediana, `gfx.upscaler` y `compute.upscaler` (ms por cuadro) y `used_mib` en las líneas `leapfrog3: watch:` del log. No cambies nada más entre las dos (resolución, generación de cuadros,
hora o clima si se puede). Diferencias de menos de ~5 % no dicen nada con 3 minutos. Que se usó la 3.1 lo dice la línea `leapfrog3: FSR: version 3.1…`.

### (c) Qué mandar

- `presion.log`, `fsr4.log` y `fsr31.log` (son copias de `logs\native.log`).
- Si se cerró o se colgó: ese `native.log`, más `logs\native-start.log`, y qué estabas haciendo. Si falló la preparación: `logs\native-setup.log`.
- Pueden tener rutas con tu nombre de usuario de Windows: miralos antes de publicarlos en un lugar abierto.

Si algo anda mal jugando normal, lo primero es `CLANCY_FORK=0`: apaga todo lo de memoria sin desinstalar. Si con eso sigue, restaurá el backup.
