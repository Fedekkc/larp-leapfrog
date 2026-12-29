# larp-leapfrog 3: un solo bench para los builds de rayos

Un build de estructura de rayos necesita memoria de trabajo (scratch, «bench»): triángulos desempaquetados, notas del driver, tamaños. No le sirve al
build siguiente. **No se probó en el juego ni en una placa real**: pasa los tests de la lógica y dos de D3D12 sobre WARP (el dispositivo por software del CI).

## Qué había (upstream)

- **Cuántos**: un bench por recorder, y un recorder por contexto del motor que graba (`hooks.rs`, `with`). El código no pone un máximo de contextos.
- **Tamaño**: `max(32 MiB, potencia de 2 ≥ lo que pide un build)`. Cada recorder guarda el máximo que necesitó; solo se cambia si **ese** recorder
  vuelve a construir (o con `bench_tidy`, si hay poca memoria). Total = suma de los máximos de cada recorder, aunque no construyan a la vez: sin tope.
- **MEDIDO** (`tools/leapfrog3/sim/trace_rx6600.csv`, columna `rays_bench`): 256 MiB a los 44 s, 320 a los 1139 s, 416 a los 1179 s, 480 a los
  2916 s, 512 a los 4298 s. Nunca bajó.
- **INFERIDO**: 256 = 8 recorders de 32 MiB. +64 y +96 son compatibles con pasar de 32 a 64/128 MiB o con recorders nuevos; el log no lo distingue.
- **Qué dice el log**: `the builds work in N buffers of M MiB` = cantidad y suma **al momento**. No dice el tamaño de cada uno, ni cuánto se usa.

## Qué hace ahora (`CLANCY_FORK_BENCH_SHARED`)

`fork_bench.rs`: unos pocos buffers compartidos. Cada **lista** que construye toma un pedazo (8 MiB, o lo que pida el build), lo usa ella sola, y lo
devuelve cuando la placa terminó esa lista. Al cerrar la lista, lo que no usó queda libre enseguida.

1. Se busca el hueco más chico que alcance. 2. Si no hay, un buffer nuevo (≥ 32 MiB) mientras el total no pase `CLANCY_FORK_BENCH_MB`; si hace
falta, los que nadie usa dejan el lugar. 3. Si no entra, un **bloque temporal** del tamaño justo, que se reusa y se suelta tras 2 s sin uso.
Los demás se sueltan tras 20 s sin uso; queda uno de 32 MiB.

**Nunca espera a la placa.** La lista que se está grabando puede ser justo la que la placa tiene que correr primero: esperar ahí podría trabar todo.
Por eso el tope es de lo que *queda*, no de lo que puede haber un instante; los temporales no tienen tope (tampoco lo tenía upstream).

## Por qué dos listas nunca comparten bytes

El orden de grabación **no** sirve como garantía: las listas se graban en varios hilos, y hay cinco colas (una gráfica y cuatro de compute). Tampoco
contar cuadros. La garantía es el fence de cada cola:

- El pedazo se entrega con un `Lease` que se guarda en la lista (`Lists::keep`) **antes** de grabar nada que escriba ahí (`structures.rs`, `bench_of`).
- El `Lease` se suelta en un solo lugar, `Submission::give_back` (`submit.rs`), y a eso se llega solo si:
  - `land()` vio que el fence de esa cola llegó a la señal puesta **después** de esa lista, o
  - la lista no va a correr nunca (descartada, olvidada, de otro tipo de cola).
- Se suelta antes de que la lista vuelva a estar disponible, así que nadie suelta el pedazo de otro.
- `Pool` solo entrega huecos entre pedazos vigentes. Un buffer se libera solo si no tiene ninguno.
- **Dentro** de una lista, el pedazo se reusa detrás de una barrera global (`finish`), igual que en upstream.
- Las listas de compute no comparten **buffer** con ninguna otra a la vez: D3D12 garantiza un solo escritor por buffer entre colas
  ([DirectX blog](https://devblogs.microsoft.com/directx/a-look-inside-d3d12-resource-state-barriers/)), y al grabar no se sabe a cuál de las cuatro irá.
- Si la placa se pierde, el fence dice «todo terminó» y los pedazos se sueltan; ya no corre nada.

**RX 6000**: el máximo de 4 builds a la vez (`Rays::at_once`; upstream anota que esas placas «are lost in long rows of them») no cambió: es una
barrera cada 4 builds en `finish`. Un pedazo más chico solo parte una tanda en más tandas, cada una con barrera al final.

### Tests

| Test | Qué prueba |
|---|---|
| `two_lists_the_card_may_run_at_the_same_time_never_share_a_byte` | 40 semillas × 1500 pasos al azar: sin solapamiento, sin buffer con dos colas, sin soltar un buffer en uso |
| `a_piece_is_anothers_only_when_the_card_is_through_with_its_list` | reuso solo tras la señal, pasen los cuadros que pasen |
| `a_full_bench_makes_one_for_the_time_being_and_nobody_waits` y otros de `fork_bench` | lleno, build enorme, tope con 8 hilos, buffer que no se puede crear |
| `what_a_list_keeps_goes_when_the_card_is_through_with_it` | D3D12/WARP: cola gráfica frenada, compute que termina antes; cada pedazo vuelve con **su** lista |
| `a_piece_of_the_shared_bench_is_where_its_address_says` | D3D12/WARP: un pedazo que no empieza en 0, por dirección y por lugar en el buffer |
| `rays_hit_what_the_engine_described_with_a_shared_bench` | construir, actualizar, achicar y trazar con el bench compartido. **En el CI no corre** (ver abajo) |
| `no_more_builds_run_beside_each_other_than_the_card_bears` | nunca más de 4 seguidos sin barrera |

**Lo que falta probar**: los tests que construyen y trazan de verdad (`rays_hit_what_...`, también los tres de upstream) no corren en el CI. WARP no puede crear
la ventana de 4 GiB que usan (`0x8007000E`), y en la corrida «Whole crate» salen `ok` en unos 3 ms (INFERIDO: se saltean porque ahí ya no consiguen un dispositivo).
Con una placa con ray tracing y el DXC del SDK 26100:
`cargo test --manifest-path native/Cargo.toml -p clancy-native-pc --lib -- --test-threads=1 --nocapture rays_hit_what`; si corrió, dice `rays were traced, shared bench: true`.

## Ahorro esperado

- **INFERIDO**: de 512 a ≤ 128 MiB estables (−384) al final de la sesión medida, y de 256 a ≤ 128 (−128) al principio. En calma, 32 MiB.
- **SUPUESTO**: que la placa no tenga más de 128 MiB de pedazos en vuelo. No se sabe cuánto usan los builds: si hay ráfagas, los temporales lo pasan
  un momento. `peak` y `temporary blocks` lo dicen en la primera sesión.

## Interruptores

| Variable | Por defecto | Efecto |
|---|---|---|
| `CLANCY_FORK_BENCH_SHARED` | perfil: **0** (3.2: hasta la primera prueba en una placa) | `1`: un bench para todos; `0`: uno por recorder, como upstream (ahí cuenta `CLANCY_FORK_BENCH`, que también está en `0` por defecto) |
| `CLANCY_FORK_BENCH_MB` | perfil: 128 | cuánto puede quedar; 32 a 1024 |

## Log

Una vez por minuto:

    leapfrog3: bench: shared 64 MiB (peak 160), 3 temporary blocks (0 MiB now), 0 waits (5 times full); 12 MiB in use in 2 buffers, at most 128 MiB stay

- `shared`: lo que hay ahora, con temporales; `peak`: el máximo desde el inicio. `temporary blocks`: los creados desde el inicio.
- `waits` es siempre 0, por diseño. Lo que importa es `times full`: veces que un pedido no entró en el tope.
- Muchos temporales por minuto (crear memoria puede dar tirones): subir `CLANCY_FORK_BENCH_MB` a 192 o 256.
- `bench_mib` de `leapfrog3: watch:` y `the builds work in N buffers of M MiB` cuentan lo mismo, temporales incluidos.

## Riesgos que quedan

- Tirón al crear un bloque temporal en medio de una ráfaga.
- Más barreras si una lista tiene muchos builds chicos (pedazos de 8 MiB en vez de 32). No medido.
- Si `peak` pasa 512 MiB, este cambio no conviene con esa escena: `CLANCY_FORK_BENCH_SHARED=0`.
