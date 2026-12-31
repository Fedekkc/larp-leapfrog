# larp-leapfrog 3.4: compilar en tu PC, instalar y validar

3.4 va sobre la release oficial de **Clancy 3.1.17** (el `render.pipelines` y el pack tienen que ser los de esa). No se probó todavía en el juego.
Hacelo sobre una **copia** de tu carpeta de Clancy 3.1.17.

## 1. Compilar (sin bajar artefactos)

Hace falta (MEDIDO en los `build.rs` y en los workflows):

| Qué | Para qué | Cómo comprobarlo |
|---|---|---|
| Rust 1.98.1, `x86_64-pc-windows-msvc` | lo fija `rust-toolchain.toml`; con rustup se elige solo | `rustc -V` dentro del repo |
| Visual Studio Build Tools con C++ (MSVC 14.44 sirve) | enlazar, y compilar libdeflate y opus, que vienen en `native/third-party` | lo encuentra solo; no hace falta la consola de desarrollador |
| Windows SDK 10.0.26100 con `dxc.exe` | compilar nuestros shaders (`clancy-native-pack`) | `dir "C:\Program Files (x86)\Windows Kits\10\bin\*\x64\dxc.exe"` |
| Internet la primera vez | cargo baja las dependencias de los `Cargo.lock` | – |
| ~10 GB libres | dos carpetas `target` (SUPUESTO, no medido en tu PC) | – |

**Ninguna variable es obligatoria.** Sin `DXC`, el build usa el `dxc.exe` más nuevo de `C:\Program Files (x86)\Windows Kits\10\bin`; solo si el SDK está en otro lado:
`$env:DXC = 'D:\...\x64\dxc.exe'`. No hacen falta cmake, nasm, Python, git ni clang.

En PowerShell, en la carpeta del repo:

    git fetch origin
    git switch v3-3111-int
    cargo build --locked --release -p clancy-native --manifest-path native/Cargo.toml
    cargo build --locked --release -p clancy-launcher

| Sale en | Va a |
|---|---|
| `native\target\release\clancy_native.dll` | `<Clancy>\bin\native\` |
| `native\target\release\clancy-native.exe` | `<Clancy>\bin\native\` |
| `target\release\clancy-launcher.exe` | `<Clancy>\Clancy Launcher.exe` (**cambia de nombre**) |

Ojo: el motor queda en **`native\target\`**, no en `target\`, porque `native/` es un workspace aparte. (El CI y `tools\pgo.ps1` usan `--target-dir target\native`.)
Cada uno termina con un enlazado largo de un solo hilo (LTO completo) que parece colgado y no lo está. MEDIDO en el CI: 9 min el motor (con parte ya compilada por los tests) y 5 el
launcher (con dependencias en caché). La primera vez en tu PC puede tardar más.

Opcionales, no cambian cómo anda: `CLANCY_BUILD_ID` (el nombre que muestra F1; sin ella, 3.1.17), `CLANCY_NATIVE_USUAL` (otra lista de pipelines; sin ella, la del repo),
`RUSTFLAGS=--remap-path-prefix=...` (que tu usuario de Windows no quede escrito en el .exe: conviene solo si lo vas a compartir). No pongas `CLANCY_PROFILE_TRAIN`.

## 2. Instalar

1. Cerrá el juego y el launcher. Copiá la carpeta entera de Clancy 3.1.17 a otro lado (por ejemplo `Clancy-leapfrog`). Copiá también tus partidas.
2. En la copia, guardá en `backup-3.1.17\` los tres que se reemplazan: `bin\native\clancy_native.dll`, `bin\native\clancy-native.exe`, `Clancy Launcher.exe`.
3. Copiá encima los tres de la tabla. **No** toques `bin\native\render.pipelines`: sin él el launcher no ofrece el motor nativo.
4. Abrí el `Clancy Launcher.exe` **de la copia**. *Inicio*, *Motor*: Nativo. JUGAR.

La primera vez el launcher rehace el programa del juego (cambiaron esos dos archivos) y pasa por los pipelines. INFERIDO: `render.pack` no se rehace si ya estaba hecho con 3.1.17.

**Volver atrás**: restaurá los tres de `backup-3.1.17\`. Una actualización desde el launcher también pisa los archivos del fork.

## 3. Las recetas

En el launcher: **Soporte > Más variables > «Variables de entorno»**. Es **todo** el contenido del campo. Un .bat, `set` o `setx` no llegan al juego.

| Receta | Campo | Para qué |
|---|---|---|
| **RECOMENDADA RX 6600** | `CLANCY_FORK_PROFILE=8gb;CLANCY_FORK_PERF=1;CLANCY_FORK_RT=min;CLANCY_FORK_TRACK=1;CLANCY_FORK_MARGIN_MB=300` | jugar |
| **RT APAGADO** | `CLANCY_FORK_PROFILE=8gb;CLANCY_FORK_PERF=1;CLANCY_FORK_RT=off` | si la placa igual se pasa del budget, o si hubo un cuelgue con rayos |
| Base | `CLANCY_FORK_PROFILE=8gb` | para comparar imagen y fps |

Las recetas viejas con `SQUEEZE`, `RECLAIM`, `BENCH_SHARED`, `COLD` o `CLANCY_CARD_RECLAIM` ya no hacen nada: esos mecanismos no existen más.

**RT APAGADO** arma la primera vez un pack sin rayos (unos minutos, una sola vez) y cambia la imagen (`LEAPFROG3-RT.md`). En el log tiene que decir
`leapfrog3: rt: off (asked: off)`; si dice `not off, for there are no programs without rays`, quedó en `min`: mandá `render.no-rays.log`.

## 4. Qué mirar

`logs\native.log` se **borra en cada JUGAR**: al cerrar, copialo con otro nombre. 15–20 minutos de juego normal alcanzan.

Al arrancar:

    leapfrog3: card 0x1002 with ... MiB: profile 8gb (CLANCY_FORK_PROFILE): track=0, margin_mb=300, owner=1; whatever the profile: watch=1, present=1, perf=1 (the player's), pass_times=0, rt=min (the player's), ...
    PC renderer: copies that build on one another are handed in one after the other, with no barrier (CLANCY_COPY_QUEUE_BARRIER)
    PC renderer: rays that have no scene walk one with a single triangle out of their reach (CLANCY_RT_EMPTY_TOP)

Después, `python tools\leapfrog3\watch.py native-copia.log` resume las líneas `watch:`. Contra tu sesión de 3.2 con la misma receta:

| Clave | En 3.2 (MEDIDO) | Qué sería bueno en 3.4 |
|---|---|---|
| `fps_p50` | 29–32 al principio, 14–20 después | que no caiga con los minutos |
| `out_mib` | 450–513 desde el minuto 13, sin volver | **la pregunta principal**: ya nada lo trae de vuelta, tiene que no salir |
| `files_mib` / `files_beside_mib` | 240 / ~1000 | más en la placa, menos al lado |
| `files_hot_beside_mib` | – | cerca de 0 |
| `rays_mib` | 350–580 | igual o menos, y que **baje** al salir de una zona pesada |
| `bench_mib` | – | 64, con subidas cortas |
| `used_mib` − `budget_mib` | al borde | hasta ~100 de más es a propósito (upstream lo permite) |

## 5. Si algo anda mal

| Qué pasó | Primero | Si sigue |
|---|---|---|
| **Cuelgue, pantalla congelada, «device removed», reinicio** | guardá `native.log` y `native-start.log`; probá **RT APAGADO**. No toques `CLANCY_RT_*` ni `CLANCY_COPY_QUEUE_BARRIER`: son guardas | agregá `;CLANCY_NATIVE_PICTURES_SLEEP=0`; después restaurá el backup |
| Imagen negra o congelada en una parte | `;CLANCY_NATIVE_PICTURES_SLEEP=0` | sacar `CLANCY_FORK_RT` y `CLANCY_FORK_PERF` |
| `out_mib` alto y fps por el piso | cerrar otros programas; RT APAGADO | para comparar, `;CLANCY_FORK_TRACK=1;CLANCY_FORK_MARGIN_MB=150` |
| Texturas que cambian de nitidez todo el tiempo | `;CLANCY_CARD_RELIEF_COLD=0` | mandar el log |
| Sombras o reflejos de cosas nuevas que llegan tarde | `;CLANCY_NATIVE_RAYS_WAIT=0` (más memoria de rayos) | – |
| Menos fps que con la 3.1.17 oficial en el mismo lugar | `CLANCY_FORK=0` y comparar | restaurar el backup |

El log puede tener rutas con tu nombre de usuario: miralo antes de publicarlo.
