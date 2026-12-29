# larp-leapfrog 3, etapa 2: prevención

Complementa a `LEAPFROG3.md` (etapa 1: hacer lugar y traer de vuelta). Rutas relativas a `native/crates/clancy-native-pc/src/`.
**MEDIDO** = log de la RX 6600 o código leído; **INFERIDO** = se deduce del código; **SUPUESTO** = falta probarlo jugando.
Nada de esto se probó todavía en el juego: solo compilación y tests sin GPU.

## 1. Reserva (`render/fork_reserve.rs`, `CLANCY_FORK_RESERVE_MB`, 192)

Qué es `CLOSEST` (MEDIDO, `render/limit.rs`): cuando la placa ya quedó "too full", las texturas de archivos la llenan hasta
`room − max(256 MiB − behind, CLOSEST)`. `behind` son texturas de render que ya no son parte de la imagen: cuentan como si fueran
espacio libre. `CLOSEST` (64 MiB) es, entonces, el mínimo **realmente** libre cuando hay mucho `behind`.

- Con ray tracing ese mínimo pasa a 192 MiB, y la placa cuenta como "too full" desde ahí y no desde el último byte (sigue pidiendo 3 s).
- Con el margen de la etapa 1 (`track`, 300 MiB) la reserva ya está cubierta: **no se suman**, manda el mayor. O sea que con los valores
  por defecto los 192 no cambian nada; son la red si se apaga `track` o se baja `CLANCY_FORK_MARGIN_MB` a menos de 192.
- 300 MiB cubren el p99 medido de salto en 5 s (267); 192 solos cubren el p95 (84) pero no el p99.
- Histéresis: se sale de la placa al bajar de la línea y se vuelve con 128 MiB + un bloque (16) más. Es la de upstream (`limit::comfort`).
- Límite: esto gobierna las texturas de archivos. No frena render targets ni estructuras de rayos, que son los que pegan el salto.

## 2. Streaming atado al budget (`system/fork_stream.rs`, `CLANCY_FORK_STREAM=1`; **apagado por defecto desde 3.2**)

3.2: el perfil lo deja en `0` (streaming como upstream). Motivo de la auditoría: en los picos baja los budgets más lento que upstream (espera 15 s sin
lugar), y nadie lo corrió en una placa. Lo que sigue describe qué hace con `=1`.

Upstream (MEDIDO, `system/aim.rs`, `streamed.rs::follow`): crece con 128 MiB libres por encima de `max(10 %, 512 MiB)` (con 6646 de budget,
**792 MiB libres**) y baja en el mismo segundo en que hay menos de 664. Con p95 = 230 MiB libres, en esa placa queda clavado en el mínimo.

`meta = streaming cargado + budget − colchón − (usado − guardadas para después) − texturas al lado de la placa`

- **Baja** solo tras 15 s seguidos sin lugar; después 2/16 por segundo (del máximo al mínimo en ~8 s).
- **Sube** 1/16 cada 5 s, tras 10 s seguidos con ≥128 MiB sobre el colchón (~428 libres), sin texturas al lado, con <64 MiB sacados por Windows y
  descontando lo que el presupuesto ya permite y todavía no llegó.
- Después de bajar descansa 60 s; si la subida no duró 5 min, 120, 240, 480 s.
- Piso (el inicial, ~990 MiB en Series S) y techo (1446) siguen siendo los de `Aim`. **No baja del piso** a propósito: las texturas borrosas
  y el bloqueo del título con presupuestos bajos están documentados por upstream (`docs/troubleshooting-and-crashes.md`).
- `CLANCY_STREAM_BUDGET_MB` manda: con ella `AIM` no existe y nada de esto corre.

Expectativa honesta (INFERIDO): mientras haya texturas al lado (hoy ~815 MiB en promedio) el streaming va a seguir en el piso, igual que hoy.
La ganancia aparece solo en zonas livianas.

## 3. "Too full" y la vuelta de las texturas (`CLANCY_FORK_RETURN`, 1)

Por qué nunca vuelve a "roomy again" (MEDIDO en código): `Fullness` exige **1 GiB libre durante 20 s**. En ese mismo estado las texturas vuelven
en cuanto hay ~144 MiB sobre la línea, así que llenan el hueco mucho antes. En 8 GB es inalcanzable por diseño.

**Ese umbral no se tocó, y conviene no tocarlo**: "too full" es el estado que *deja volver* las texturas con 128 MiB (`COMFORT_CLOSE`); en
"roomy" piden 512 por encima de la línea del 10 % (~1,2 GiB libres), y además los bloques nuevos entran sin control. Salir antes sería peor.

Lo que sí frenaba la vuelta: con la etapa 1 sola, el margen de 300 y los 64–256 de upstream se sumaban. Ahora se miden ambos desde el budget:

| | Libre mínimo | Las texturas vuelven con |
|---|---|---|
| Upstream 3.1.3 | 64–256 MiB | 208–400 MiB libres |
| Etapa 1 sola | 364–556 MiB | 508–700 MiB libres |
| Etapa 1 + 2 | 300 MiB | 444 MiB libres |

Recupera 64–256 MiB de texturas en la placa respecto de la etapa 1 sola. Respecto de upstream el margen sigue costando hasta ~236 MiB más
al lado: es el precio de que Windows no elija qué sacar. Si en el log no hay nada "moved out" por mucho rato, probar `CLANCY_FORK_MARGIN_MB=200`.

## 4. Perfil (`render/fork_profile.rs`, `CLANCY_FORK_PROFILE`)

`8gb` | `off` | `auto` (por defecto: `8gb` en AMD con <10 GB). Orden: `CLANCY_FORK=0/1` > `CLANCY_FORK_PROFILE` > auto. Un interruptor
puesto a mano gana al valor del perfil. Un interruptor nuevo del fork se agrega a `RECOMMENDED` para que salga en la línea de inicio.
Con el fork apagado, reserva, vuelta y streaming son los de upstream.

## 5. "Series S main graphics heap takes Series X's 2199 MiB"

**No sube la VRAM, y en 3.1.3 ni siquiera llega a ejecutarse** (MEDIDO leyendo el código):

- `engine/series_s_pool.rs` pregunta `system::model()`, que responde `""` hasta que `system::services::install` guarda el juego. `start.rs` llama a
  `engine::install` **antes** que a `system::install`, así que sale sin hacer nada (no debería aparecer su línea en el log).
- `system/memory.rs` (`HEAP_SIZES`) ya cambia esa misma entrada (+0x6186268) de 1277 a **3840 MiB** en las dos consolas.
- Ese heap está en la **RAM** de la PC, de a 16 MiB y solo cuando el juego los usa.

No se agregó interruptor. Ojo al integrar: **no "arreglar" ese orden**. Si `series_s_pool` escribiera antes, `memory::install` no encontraría el valor que
espera y el juego no arrancaría en Series S.

## Interruptores y log

| Variable | Perfil 8gb | Efecto |
|---|---|---|
| `CLANCY_FORK_PROFILE` | auto | `8gb`, `off`, `auto` |
| `CLANCY_FORK_RESERVE_MB` | 192 | mínimo libre con ray tracing; `0` = upstream (64); máx 1024 |
| `CLANCY_FORK_RETURN` | 1 | `0`: el margen y la línea de upstream se vuelven a sumar |
| `CLANCY_FORK_STREAM` | **0** (3.2) | `1`: streaming atado al budget; `0`: como upstream |

- `leapfrog3: profile 8gb (auto): track=1, …, stream=0, …` (con `(the player's)` en lo que puso el jugador)
- `leapfrog3: reserve: N MiB of the card's B stay free: … from M on they come back (…)`: al empezar "too full" y cuando cambia ≥128 MiB
- `leapfrog3: stream: no room for 15 s, the budgets fall: goal …` / `leapfrog3: stream: there is room, the budgets may rise: goal …`

## Para probar jugando

1. Que la línea `profile` diga lo esperado.
2. "beside it" en las líneas de memoria: comparar contra los ~815 MiB de antes.
3. Que "moved out by Windows" quede en <64 MiB.
4. Que las líneas `stream:` no alternen seguido (más de una por minuto sería una falla).
