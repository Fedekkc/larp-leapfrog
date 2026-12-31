# larp-leapfrog 3 (3.1.17-leapfrog3.4)

Fork GPL de [Clancy](https://github.com/ka1qux/clancy-larp) **v3.1.17**, solo sobre el **motor nativo** (`native/`), para jugar en una RX 6600 de 8 GB.
Prioridad: que no pueda colgar la placa. Rama `v3-3117-int`: la `v3-3116-int` con upstream v3.1.17 mergeado.

**3.4 adelgaza.** Upstream resolvió a su manera casi todo lo que el fork hacía con la memoria, y donde los dos hacían lo mismo quedó lo suyo. El fork ya
**no mueve, no retira ni trae memoria por su cuenta**. Lo que queda: ray tracing más barato o apagado, el modo rendimiento, mediciones, cuatro salvaguardas
sobre las texturas que duermen, dos programas cuyas texturas se pide no sacar, y detalles (FSR, nitidez, aviso del launcher).

**Nada de 3.4 se probó en el juego**: compila en Windows y pasan los tests. Compilar, instalar y validar: `LEAPFROG3-INSTALAR.md`.

| Documento | Qué tiene |
|---|---|
| `LEAPFROG3-INSTALAR.md` | compilar en la PC, instalar, volver atrás, recetas, qué mirar en el log |
| este | qué hace la memoria en 8 GB hoy, y la tabla de **todos** los interruptores |
| `LEAPFROG3-UPSTREAM.md` | seguir a upstream: herramienta, procedimiento, qué trajo cada versión |
| `LEAPFROG3-RT.md` | ray tracing barato o apagado, guardas de Radeon |
| `LEAPFROG3-COSTO.md` | presupuesto de GPU por efecto, `CLANCY_FORK_PERF`, `cost.py` |
| `LEAPFROG3-MEDICION.md` | línea por minuto, tiempos de GPU por pase, `watch.py` |
| `LEAPFROG3-PRESENT.md` | tope de fps, Present, XeLL y placa: qué frena el cuadro |
| `LEAPFROG3-OWNER.md` | lo que nunca sale primero; salvaguardas de las texturas que duermen |
| `LEAPFROG3-IMAGEN.md` | shader final, XeSS FG, launcher |
| `LEAPFROG3-ALIAS.md` | si conviene que las texturas de render compartan memoria: registro y estimador |
| `LEAPFROG3-SIM.md` | histórico: el simulador retirado y las mediciones de las que salía |

## Cómo se maneja la memoria en 8 GB (3.1.11, todo de upstream)

MEDIDO en el código (líneas de `v3-3111-int`; `R` = `native/crates/clancy-native-pc/src/render`):

1. **Cuándo se considera llena** (`R/limit.rs:100`): el uso pasa el budget por **más de 64 MiB durante 3 s** (antes: por un byte). Deja de estarlo con 1 GiB
   libre por 20 s, que en 8 GB no pasa casi nunca.
2. **Qué sale**: solo texturas de archivos, a RAM y a propósito, hasta que queden **64 MiB libres** (antes 256). Un heap por vez, el que la placa **lee
   menos** (`R/files_card.rs:1172`, `R/files_heat.rs:35`); antes el menos lleno. Las calientes que quedaron al lado cambian de lugar con las más frías
   de la placa una vez por segundo (`:1184`).
3. **Rayos**: los bloques vacíos vuelven cuando falta lugar (`R/field.rs:93`), las estructuras nuevas esperan turno (`R/rays_turns.rs`) y el espacio de
   trabajo de los builds es de 64 MiB en vez de 256 (`R/structures.rs:11`).
4. **Texturas de render muertas**: duermen en RAM (`R/asleep.rs`, 3.1.8).
5. **Lo que Windows sacó por su cuenta**: ya **no hay reclaim** que lo traiga. Queda `fetch_back` (`R/files_card.rs:1260`), que pide ≥ 192 MiB afuera y
   384 MiB libres durante 10 s: en 8 GB casi nunca corre. La apuesta de upstream es que no salga, no traerlo.

Comparado con lo medido en 3.2 (450–513 MiB afuera desde el minuto 13, archivos 916 → 240 MiB en la placa y ~1000 al lado, fps 29–32 → 14–20). INFERIDO: el
margen de 300 MiB del fork **más** lo que había afuera (hasta 256) empujaba casi todas las texturas a RAM, y nada garantizaba que fueran las que no se leían.
3.4 deja más en la placa y elige mejor cuáles salen. Si con eso alcanza lo dice el primer log.

## Todos los interruptores del fork

Van en el launcher: **Soporte > Más variables > «Variables de entorno»** (clave `extra` de `launcher.ini`), como `NOMBRE=valor`, separados por `;`.
Con `set`, `setx` o un .bat **no llegan** al juego: el launcher borra las `CLANCY_*` de su entorno (`play.rs`, `with_environment`). Cuentan desde el próximo inicio.

| Variable | Por defecto | Efecto | Riesgo |
|---|---|---|---|
| `CLANCY_FORK_PROFILE` | `auto`: `8gb` en AMD con < 10 GB, si no `off` | prende las tres filas que dicen «perfil» y las salvaguardas de las que duermen | – |
| `CLANCY_FORK` | sin poner (manda el perfil) | `0` lo apaga, `1` lo prende en cualquier placa | – |
| `CLANCY_FORK_OWNER` | perfil: 1 | prioridad máxima a lo que ligan niebla y sondas (`LEAPFROG3-OWNER.md`) | bajo |
| `CLANCY_FORK_TRACK` | perfil: **0** | `1`: margen extra bajo el budget para las texturas de archivos | más texturas leídas por el bus. **Apagado porque choca con 3.1.11** (abajo) |
| `CLANCY_FORK_MARGIN_MB` | perfil: 300 | cuánto margen, si `TRACK=1`; máx 1024 | – |
| `CLANCY_FORK_RT` | sin poner = como upstream | `min`: menos trabajo de rayos; `off`: sin trazas | imagen; `off` arma otro pack la primera vez |
| `CLANCY_FORK_PERF` | 0 | `1`: niebla, estructuras de rayos y espejos en low; `2`: además GI, sombras, reflejos, partículas, agua y 75 % de gente y autos | imagen; no escribe `settings.ini` |
| `CLANCY_FORK_WATCH` | 1 | línea por minuto `leapfrog3: watch:` | – |
| `CLANCY_FORK_PRESENT` | 1 | línea por minuto `leapfrog3: present:` | – |
| `CLANCY_FORK_PASS_TIMES` | 0 | `1`: tiempos de GPU por pase; `2`: por programa | solo para medir |
| `CLANCY_FORK_XESS_RESUME` | 0 | `1`: XeSS FG vuelve de una pausa desde el segundo cuadro | bajo; nunca visto en una placa |
| `CLANCY_FORK_FINAL_BLUR` | 0 | `1` *al hacer el pack*: shader final propio con blur | **alto**: imagen negra si falla |
| `CLANCY_FORK_ALIAS_LOG`, `CLANCY_FORK_ALIAS_EVERY` | 0, 150 | registro de `LEAPFROG3-ALIAS.md` | solo registra |
| `CLANCY_FORK_VRAM_WARN` | 600 | **del launcher** (va con `setx`): MiB de otros programas desde los que avisa; `0` no avisa | – |

**Por qué `TRACK` quedó apagado**: `R/limit.rs:53–56` baja a propósito lo que se deja libre de 256 a 64 MiB, porque con 192 libres «3 % of the frames a second
went to textures read over the bus», y Windows aguanta hasta ~256 MiB de más. Los 300 MiB de `TRACK` se suman a esos 64: es lo contrario de lo que upstream
midió. Se dejó con `=1` para comparar en una placa donde Windows igual saque mucho.

**Quitados en 3.4** (ponerlos no hace nada): `SQUEEZE`, `SQUEEZE_MB`, `ROOM_NET`, `RELEASE`, `RECLAIM`, `BENCH`, `BENCH_SHARED`, `BENCH_MB`, `COLD`, `COLD_MBPS`,
`RESERVE_MB`, `RETURN`, `STREAM`, `SPARE`, `TEST_PRESSURE_MB` (y `_AFTER_S`, `_HOLD_S`). Antes ya se habían ido `SLEEP`, `OWNER_BUFFERS` y `GLASS_PREPASS`. Por qué cada
uno: `LEAPFROG3-UPSTREAM.md`, «v3.1.10 y v3.1.11».

## Los de upstream que importan en 8 GB

| Variable | Por defecto en una RX 6600 | Efecto |
|---|---|---|
| `CLANCY_COPY_QUEUE_BARRIER` | sin barreras (`0`) | **guarda** (3.1.11): una barrera global en una cola que solo copia frenaba placas de AMD (`0x887A0006`). **No tocar** |
| `CLANCY_RT_EMPTY_TOP`, `CLANCY_RT_GATHER_BARRIER` | 1 | **guardas** contra cuelgues con rayos (3.1.9). **No tocar** |
| `CLANCY_RT_STAYS_MAPPED` | 1 | los bloques de rayos vacíos se quedan mientras haya lugar; con la placa corta vuelven (3.1.10). **No tocar** (`LEAPFROG3-RT.md`) |
| `CLANCY_NATIVE_RAYS_WAIT` | 1 | `0`: las estructuras nuevas no esperan turno (3.1.11) |
| `CLANCY_NATIVE_DRIVERS_OWN` | 1 en AMD | `0`: la memoria *scratch* del driver vuelve a ser lo primero que Windows saca de una placa llena (3.1.15) |
| `CLANCY_NATIVE_RAYS_PACK` | 1 en placas chicas | `0`: las estructuras de rayos de archivos no se copian a su tamaño justo (3.1.12; upstream: ~900 MiB donde alcanzan ~330) |
| `CLANCY_NATIVE_RAYS_STEADY` | 1 | `0`: el cupo de estructuras vuelve a achicarse con lo devuelto que espera sus cuadros (3.1.12) |
| `CLANCY_NATIVE_BUILDS_ROOM_MB` | 8 por contexto | 1–256: espacio de trabajo inicial de los builds (3.1.11) |
| `CLANCY_CARD_RELIEF` | 1 | `0`: las texturas nunca van al lado sin pedirlo |
| `CLANCY_CARD_RELIEF_COLD` | 1 | `0`: sale el heap menos lleno, como antes, y nada cambia de lugar (3.1.11) |
| `CLANCY_CARD_BUDGET_MB` | sin poner | tope de memoria del juego, el de F1. Es el margen de upstream: preferirlo a `TRACK` |
| `CLANCY_CARD_SIZE_MB` | sin poner | para tests: la placa cuenta como una más chica (3.1.11) |
| `CLANCY_NATIVE_PICTURES_SLEEP` | 1 | `0`: ninguna textura de render muerta duerme. Es lo único que todavía hace `Evict` |
| `CLANCY_AUTO_TEXTURES` | 1 | `0`: las texturas lejanas no se hacen más gruesas con la placa llena |
| `CLANCY_FAULT_GUARD`, `CLANCY_FAULT_GUARD_SKIP` | 1 | respuestas a fallas conocidas del propio juego en vez de cerrarse (3.1.11) |
| ~~`CLANCY_CARD_RECLAIM`~~ | – | ya no existe: el reclaim se borró en 3.1.10 |

## Con `CLANCY_FORK=0`: qué sigue distinto de upstream 3.1.11

Nitidez por defecto 0.5 en vez de 0.2 (`sharpen.rs`; se elige en F1), `CLANCY_FSR_VERSION` se respeta en el nativo (`fsr.rs`), las líneas `watch:` y `present:`, los
contadores de las que duermen, «afuera» contado desde el mínimo que duró 4 miradas y no una (`strayed.rs`), y el aviso del launcher. Los demás
interruptores de la tabla que no dicen «perfil» funcionan igual, apagados si no se ponen.

## Qué mirar en el log (`logs\native.log`)

- `leapfrog3: card 0x1002 with 8176 MiB: profile 8gb (…): track=0, margin_mb=300, owner=1; whatever the profile: …` al arrancar; `(the player's)` en lo tuyo.
- `PC renderer: copies that build on one another are handed in one after the other, with no barrier (CLANCY_COPY_QUEUE_BARRIER)` al arrancar: la guarda de 3.1.11.
- `PC renderer: rays that have no scene walk one with a single triangle out of their reach (CLANCY_RT_EMPTY_TOP)`: la de 3.1.9.
- `PC renderer: the card is too full (U of B MiB): the files' textures go beside it, a few at a time, until the rest fits`.
- `leapfrog3: watch: …` por minuto (`LEAPFROG3-MEDICION.md`); lo nuevo: `files_hot_beside_mib`, `files_swapped_mib`, `rays_waited`.
- `leapfrog3: vital: never goes: a texture of …`; `leapfrog3: beds: …` (las que duermen); `leapfrog3: track: …` solo con `TRACK=1`.
- `leapfrog3: XeSS FG memory: …`, `leapfrog3: FSR: version 3.1.x … as CLANCY_FSR_VERSION=3 asks`.
