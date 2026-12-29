# larp-leapfrog 3.1: instalar y validar

Nada de esto se probó todavía en el juego. Hacelo sobre una **copia** de tu carpeta de Clancy 3.1.3, no sobre la que usás.

## Qué se reemplaza

Son dos artefactos del CI de la rama `v3-313-int`. Los dos tienen que decir el mismo `commit` (`LEAPFROG-VERSION.txt` y `LEAPFROG-LAUNCHER.txt`).

| Artefacto | Archivo | Va a |
|---|---|---|
| `leapfrog3-native-overlay-<commit>` | `bin\native\clancy_native.dll` | `<Clancy>\bin\native\` |
| | `bin\native\clancy-native.exe` | `<Clancy>\bin\native\` |
| | `bin\native\NOTICE.md`, `THIRD-PARTY-NOTICES.md` | igual (textos de licencia) |
| `leapfrog3-launcher-<commit>` | `Clancy Launcher.exe` | `<Clancy>\` (la raíz) |

Lo demás del overlay (los `.md`, `watch.py`, `pressure_report.py`) no lo usa el juego: dejalo en una carpeta aparte.
**No** copies ni borres `bin\native\render.pipelines`: es el de la 3.1.3, sin él el launcher no ofrece el motor nativo.

## Pasos

1. Cerrá el juego y el launcher.
2. Copiá la carpeta entera de Clancy 3.1.3 a otro lado (por ejemplo `Clancy-leapfrog`). El original queda como backup.
   Las partidas pueden estar fuera de esa carpeta: hacé también una copia de ellas (página *Partidas*).
3. En la copia, guardá en `backup-3.1.3\` los tres que se van a reemplazar: `bin\native\clancy_native.dll`, `bin\native\clancy-native.exe` y
   `Clancy Launcher.exe`.
4. Copiá encima los de los artefactos. (Opcional: comparar con `SHA256SUMS.txt`: `Get-FileHash archivo` en PowerShell.)
5. Abrí el `Clancy Launcher.exe` **de la copia**. En *Inicio*, *Motor*: Nativo.
6. JUGAR. Si avisa que otros programas usan mucha memoria de la placa, cerralos: es del fork.

### Qué se vuelve a preparar la primera vez

MEDIDO en el código (`engine.rs` `stamp`, `setup/mod.rs`): el launcher anota tamaño y fecha de esos dos archivos de `bin\native` y del juego. Como cambiaron:
- corre `clancy-native.exe setup`, que rehace el programa del juego (`clancy-game.exe`);
- **no** rehace `render.pack` (lo largo) si ya estaba hecho para tu placa: su versión no cambió;
- vuelve a pasar por los pipelines. INFERIDO: va rápido si el driver los tiene guardados; si no, tarda como la primera vez.

### Confirmar que está activo

En `logs\native.log`, cerca del principio:

    leapfrog3: profile 8gb (auto): track=1, squeeze=1, ..., squeeze_mb=256, room_net=1, ...
    leapfrog3: card 0x1002 with ... MiB: track on (margin 300 MiB), squeeze on (256 MiB), release on, net room on

### Volver atrás

Cerrá todo y restaurá los tres archivos de `backup-3.1.3\` (o usá la carpeta original). El launcher vuelve a preparar solo.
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

## Validación corta (unos 20 minutos, una sola vez)

**Ojo**: `logs\native.log` se borra en cada JUGAR. Después de cada corrida cerrá el juego y copiá el log con otro nombre **antes** de volver a abrir.
Los scripts piden Python 3; si no lo tenés, salteá esos comandos y mandá los logs.

### (a) Prueba de presión: ~7 minutos

Provoca a propósito lo que en una partida pasa recién a los 47 minutos.

1. Cerrá navegador, Discord y grabadores. Campo de variables: `CLANCY_FORK_TEST_PRESSURE_MB=768`
2. JUGAR, cargá la partida y quedate **quieto en el mismo lugar**, sin menús, **7 minutos** desde que se ve el mundo. En el medio los fps bajan: es la prueba.
3. Cerrá el juego. Copiá `logs\native.log` como `presion.log`.
4. **Sacá la variable del campo.**
5. En la carpeta del overlay: `python pressure_report.py "C:\ruta\presion.log"`

| Dice | Significa |
|---|---|
| `PASA` | Windows sacó ≥ 128 MiB, volvió a < 64 MiB en ≤ 180 s y los fps quedaron en ≥ 95 % de los de antes. El arreglo funciona en tu placa |
| `NO PASA` | no volvió, no volvieron los fps o se perdió la placa. La línea de arriba dice cuál |
| `NO CONCLUYENTE` | no llegó a probar nada (Windows no sacó memoria, ya había afuera, se cerró antes). Si no sacó nada, repetir con `=1024` |

El simulador espera que vuelva en ~140 s, **si** el reclaim alcanza lo que Windows eligió sacar; eso es SUPUESTO y es lo que esta prueba contesta.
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
