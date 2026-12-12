# El launcher de Clancy 1.8 y la cabina de larp-leapfrog

Desde 2.1.0 (base Clancy 1.8.2) la cabina conserva su diseño (título propio, cuatro indicadores, JUGAR, tres puertas: Partidas, Rendimiento, Ajustes) y no copia las páginas de Clancy. Lo que el launcher de Clancy sumó entre 1.7.5 y 1.8.2 se trajo como lógica (los módulos de upstream: `options.rs`, `mods.rs`, `optiscaler.rs`, `paths.rs`, `play.rs`, `system.rs`) y se dibujó a la manera de la cabina en `apps/clancy-launcher/src/ui/upstream18.rs` y `ui/cockpit.rs`.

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
| Correcciones de lógica (escritura de archivos del juego que no cambian, #569 582bd10; FSR 4 nota 886f5b0; descargas por la API de GitHub bd7c3a9; F10 → launcher `take_f10_changes`) | Entran solas: son de `play.rs`, `deps.rs`, `clancy-net` y la lógica de `ui.rs`, que la cabina usa tal cual. |

Textos nuevos en `texts/fork-es.txt` con voseo (y `fork-en`/`fork-pt` donde el texto base nombraba a Clancy o a sus páginas). `texts/es.txt` y `locales/es.json` son los de 1.8.2 con el voseo de 2.0 reaplicado en las líneas que upstream no cambió (más `status.xess_waiting`, cambiada a mano).

## Dejado afuera, y por qué

| Upstream | Por qué no |
|---|---|
| Botón "Buy me a coffee" en la barra lateral y Tools > Launcher > Support Clancy con el código PIX (b5dda25) | Es la donación del autor de Clancy (PIX, Brasil) y no va en el launcher del fork: confundiría a quién se le dona. En su lugar Acerca de acredita a Clancy y tiene el botón a su página (github.com/ka1qux/clancy-larp), donde está su forma de apoyarlo. `DONATE_URL` y `PIX_CODE` no existen en `paths.rs` del fork. |
| La estructura de páginas (barra lateral Game / Display / Quality / Controls / Game options / Advanced / Mods / Tools, `Ctrl+1..8`, `--page 0..7`, `last_tab`) | La cabina es una sola pantalla con tres paneles (`Ctrl+1..3`, `--page 0..3`). Todo lo de esas páginas está en algún panel (tabla de arriba). |
| Cabecera, pie y colores de Clancy (Bahnschrift, acento azul, tarjetas por opción) | Identidad visual propia del fork (vidrio, lima/agua, la rana). |
| Texto del informe de crash con "Clancy never asks…" (141d012) | Se conserva el aviso de seguridad, con el nombre de larp-leapfrog (`services.rs`). |
| Busca de actualizaciones de Clancy | Ya en 2.0: el launcher del fork busca releases del fork, no las de Clancy (instalaría Clancy encima). |

## Riesgos
- Nada de esto se probó todavía en Windows con el juego: compila en CI y se vio en el arnés de Linux (capturas). Los diálogos de Windows (carpeta, administrador para `tdr`) solo existen en Windows.
- Opciones del F10: si `clancy.exe` no es de 1.8 (por ejemplo una carpeta de Clancy 1.7.x sin el fork), la sección dice que no hay catálogo.
