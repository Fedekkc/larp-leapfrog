# El launcher de Clancy 1.8 / 1.9 y la cabina de larp-leapfrog

Desde 2.1.0 (base Clancy 1.8.2; 2.2.0 sobre 1.8.4) la cabina conserva su diseño (título propio, cuatro indicadores, JUGAR, tres puertas: Partidas, Rendimiento, Ajustes) y no copia las páginas de Clancy. Lo que el launcher de Clancy sumó entre 1.7.5 y 1.8.2 se trajo como lógica (los módulos de upstream: `options.rs`, `mods.rs`, `optiscaler.rs`, `paths.rs`, `play.rs`, `system.rs`) y se dibujó a la manera de la cabina en `apps/clancy-launcher/src/ui/upstream18.rs` y `ui/cockpit.rs`.

## Traído

| Upstream (commit) | En la cabina |
|---|---|
| PLAY → END GAME mientras corre el juego de esta carpeta (72fd00d) | JUGAR pasa a **Terminar juego** (píldora oscura, borde rojo, cuadrado de stop) y pregunta antes. La ventana solo se despierta cada 1 s mientras el juego corre. |
| Página Game options: el catálogo del F10 (`clancy settings-catalog`) escrito al instante en los archivos del F10 (5ec339e, 2a86c7d, f2a32b4…) | Ajustes > **Opciones del F10**, con las pestañas del F10 como botones; oculta lo que ya eligen las otras secciones (`options::managed`). |
| Tools > Saves > Import (48447c0) | Partidas > **Importar partidas** (respalda antes las de acá; usa `import_picked` / `replace_saves` de upstream). |
| Tools > tiempo límite de la GPU, `clancy tdr` como administrador (72fd00d, 07f1de2) | Rendimiento > Mantenimiento > **Tiempo límite de la GPU (TDR)**: Subir a 10 s / Valor de Windows. |
| Carpeta de la caché de shaders elegible y mudanza (bbf23ba) | Rendimiento > Mantenimiento > **Carpeta de la caché de shaders**; Borrar caché y el estado usan la carpeta elegida. |
| Página Mods (60d282c) y OptiScaler / MFG Unlocker (9b77f61) | Rendimiento > **Mods nativos** y **Generación de fotogramas con OptiScaler**. Se bajan solo si el jugador lo pide, de sus releases oficiales, verificados por SHA-256 (nada de terceros va en el zip). |
| Prioridad por encima de lo normal y tarea Games de Windows (1a9b0e8) | Ajustes > Técnico: dos interruptores, apagados por defecto. |
| Aviso de Windows frenando la PC (1a9b0e8) | Una nota en la cabina, sobre JUGAR, mientras dure. |
| 1.8.4: Tools > Prepare shaders (2d0e8db) | Rendimiento > Memoria y mantenimiento > **Preparar shaders**: arranca el juego con `CLANCY_PRELOAD=1` (`play::prepare`, log en `logs\prepare.log`), muestra el tiempo en la nota de la fila y avisa al terminar. Mismos chequeos que upstream (carpeta del juego, juego cerrado, lista de pipelines). |
| 1.8.4: aviso de generación de frames en placas de 8 GB o menos (2d0e8db) | Una nota tocable en la cabina (abre Ajustes > Fluidez) y el aviso completo en Ajustes > Fluidez, debajo de la generación de frames. El tamaño de la placa sale de la lectura de hardware o, si no, del adaptador DXGI. |
| 1.8.4: opciones que no se pueden guardar y archivos del juego que no se pueden escribir se avisan (fb79427) | `save_choices` en `ui.rs` (una vez por sesión) y JUGAR avisa y se queda abierto; textos con el nombre del launcher del fork. |
| Correcciones de lógica (escritura de archivos del juego que no cambian, #569 582bd10; FSR 4 nota 886f5b0; descargas por la API de GitHub bd7c3a9; F10 → launcher `take_f10_changes`) | Entran solas: son de `play.rs`, `deps.rs`, `clancy-net` y la lógica de `ui.rs`, que la cabina usa tal cual. |

Textos nuevos en `texts/fork-es.txt` con voseo (y `fork-en`/`fork-pt` donde el texto base nombraba a Clancy o a sus páginas). `texts/es.txt` y `locales/es.json` son los de 1.8.2 con el voseo de 2.0 reaplicado en las líneas que upstream no cambió (más `status.xess_waiting`, cambiada a mano).

## Dejado afuera, y por qué

| Upstream | Por qué no |
|---|---|
| Botón "Buy me a coffee" en la barra lateral y Tools > Launcher > Support Clancy con el código PIX (b5dda25) | Es la donación del autor de Clancy (PIX, Brasil) y no va en el launcher del fork: confundiría a quién se le dona. En su lugar Acerca de acredita a Clancy y tiene el botón a su página (github.com/ka1qux/clancy-larp), donde está su forma de apoyarlo. `DONATE_URL` y `PIX_CODE` no existen en `paths.rs` del fork. |
| La estructura de páginas (barra lateral Game / Display / Quality / Controls / Game options / Advanced / Mods / Tools, `Ctrl+1..8`, `--page 0..7`, `last_tab`) | La cabina es una sola pantalla con tres paneles (`Ctrl+1..3`, `--page 0..3`). Todo lo de esas páginas está en algún panel (tabla de arriba). |
| Cabecera, pie y colores de Clancy (Bahnschrift, acento azul, tarjetas por opción) | Identidad visual propia del fork (vidrio, lima/agua, la rana). |
| 1.8.4: nombres, montos y mensajes de los donantes en la barra lateral y su tarea horaria (55d9530, deb4c00) | Igual que la donación: es del autor de Clancy. `donors.rs`, `.github/workflows/donors.yml` y `tools/donors*` se borraron; `donors_tip` no está en los textos. |
| Texto del informe de crash con "Clancy never asks…" (141d012) | Se conserva el aviso de seguridad, con el nombre de larp-leapfrog (`services.rs`). |
| Busca de actualizaciones de Clancy | Ya en 2.0: el launcher del fork busca releases del fork, no las de Clancy (instalaría Clancy encima). |

## Clancy 1.9.0 (larp-leapfrog 2.5.0)

1.9.0 partió `ui.rs` en `ui/mod.rs` y ocho páginas (`page_*.rs`, con `frame.rs`, `theme.rs`, `widgets.rs`, `brand.rs`, `pages.rs`): esos archivos **no se compilan en el fork**; la cabina sigue en `ui.rs` + `ui/cockpit.rs`, `sheets.rs`, `look.rs`, `upstream18.rs` y ahora `ui/upstream19.rs`. La lógica nueva de upstream entra sola (`settings.rs`, `play.rs`, `deps.rs`, `system.rs`, `options.rs`, `services.rs`, `cachesize.rs`, `keymap.rs`, `nativekeys.rs`).

| Upstream 1.9.0 (commit) | En la cabina |
|---|---|
| Versión de DLSS (1a07b45: la más nueva 310.9.16, 310.5.3 o la 3.7.20 CNN), se baja al elegirla | Ajustes > Fluidez, debajo de la versión de FSR (solo con placa NVIDIA y DLSS en `bin\dlss`). |
| Archivo de Ray Reconstruction con los de DLSS (d23fcaf) | Rendimiento > Componentes: DLSS sin RR se marca "falta el archivo de Ray Reconstruction: Descargar". |
| Controles nativos de teclado y mouse (truekeys, 4089f13, 62d294d) | Ajustes > Controles: interruptor que los instala/saca de la carpeta del juego; se reinstalan solos si faltan o los puso otra versión. El editor de teclas de upstream (5a6f99b) no se trajo: la fila "Teclas" muestra `truekeys.ini`. |
| Caché de shaders: tamaños, versiones viejas y la caché del driver (e358df3, 5dccc8d) | Rendimiento > Memoria y mantenimiento: "Borrar caché vieja" con los tamaños y "Caché de shaders del driver"; el ofrecimiento de borrar > 3 GB viejos, una vez por sesión. Medido fuera del hilo de la ventana. |
| Qué probar después de un cierre, por tipo (43a227b, `services::crash_hint`) | En el aviso de cierre al abrir el launcher. |
| Sugerencia por potencia de la placa, HDR, versión de DLSS y opciones del juego (d7a1eaf, 3699384) | "Recomendado para esta PC" aplica también densidad de peatones/tráfico y distancias (escritas en el `settings.ini` del juego). Sin casillas por cambio: se acepta o no todo junto. |
| Placa que no puede correr el juego, dicho claramente (edbc36f) y nombre de placa disfrazado (9091012) | JUGAR se niega con el aviso; fila "Tarjeta gráfica" en Componentes. |
| Interruptor de micromapas de opacidad gris en placas que no los usan (f4cde44) | Ajustes > Detalle. |
| IDs de la Store sin conexión (536f1ed) | Ajustes > Juego: Ultimate Edition, Pack Vice City e IDs adicionales (textos en voseo en `fork-es`). |
| Prioridad y MMCSS prendidos por defecto (be9bed7, `priority_version`) | Entra solo (`settings.rs`): un `launcher.ini` anterior los prende una vez. |
| Opciones del juego guardadas antes del primer inicio, distancias y densidades (586fced, 21d2327, 62d294d) | Las distancias y densidades son opciones del F10: están en Ajustes > Opciones del F10 (no como deslizadores propios). |
| Pánico del launcher a `logs\launcher-crash.log` (5dccc8d) | `main.rs`, con el nombre del fork. |
| Tamaño real de la primera descarga, Series S nativo que se cortó al arrancar (0e3b58a, c8b9fbc) | Textos y `play.rs` de upstream. |

Dejado afuera en 1.9.0: la lista de donantes completa, sus montos y su tarea (5eedf5b, b26b227, abff76f, edbc36f en su parte de donantes), el botón de Discord de Clancy (9091012) y el aviso de releases al Discord de Clancy (`release-discord.yml`, cbe11f0); los perfiles Liviano/Equilibrado/Alto de Gráficos (ec87b2f, `system::profile`), porque la cabina ya tiene Fluido/Equilibrado/Calidad (Rendimiento > Medición y perfiles); el editor de teclas; la estructura de páginas, la marca y la tipografía Barlow.

Riesgos: nada de esto corrió en Windows con el juego; compila en CI y se chequeó con `cargo check`/tests del launcher en Linux (arnés con stubs de Windows). Los controles nativos copian archivos a la carpeta del juego (los saca al apagarlos, como upstream).

## Riesgos
- Nada de esto se probó todavía en Windows con el juego: compila en CI y se vio en el arnés de Linux (capturas). Los diálogos de Windows (carpeta, administrador para `tdr`) solo existen en Windows.
- Opciones del F10: si `clancy.exe` no es de 1.8 (por ejemplo una carpeta de Clancy 1.7.x sin el fork), la sección dice que no hay catálogo.
