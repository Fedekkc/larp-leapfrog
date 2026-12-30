# larp-leapfrog 3: lo que nunca sale primero, y las salvaguardas de las texturas que duermen

Cada afirmación va marcada: **MEDIDO** (log o código), **INFERIDO** o **SUPUESTO**. `R` = `native/crates/clancy-native-pc/src/render`.

Hasta 3.3 este doc describía además un «dueño del budget» que ordenaba qué salía y qué valía la pena traer con el reclaim. Upstream borró el reclaim en
3.1.10 y el dueño se fue con él. Quedan dos piezas chicas; ninguna mueve ni retira memoria por su cuenta.

## 1. Lo que nunca sale primero (`R/fork_vital.rs`, `CLANCY_FORK_OWNER`)

MEDIDO en un log: al pasar de 256 a 431 MiB afuera, dos despachos pasan de ~2 ms a 18–25 y 12–13: `6697dff15287e544`
(`GatherRaymarchedLocalLightsClassified16`, niebla) y `39f0e9aeb156a61c` (`CS_ScreenProbes_ActivateRays`, luz indirecta).
Cada 600 cuadros, cuando corre uno de los dos, las texturas de render que nombra quedan marcadas: prioridad de residencia **máxima** (es un pedido a Windows de que
las deje donde están), nunca de prioridad mínima y nunca dormidas. El log dice cuáles: `leapfrog3: vital: never goes: a texture of WxHxD, format F, N KiB`.
**No cubre** buffers, texturas de archivos ni lo que el programa busque por número. `CLANCY_FORK_OWNER=0` lo apaga.

Otra explicación posible (INFERIDO, `PERF_PLAN.md`): esos dos programas vuelcan a *scratch*, que reserva el driver. Si es eso lo que Windows saca, nada nuestro
puede evitarlo.

## 2. Las texturas de render muertas que duermen

El mecanismo es **de upstream** (`R/asleep.rs`, 3.1.8; 3.1.10 y 3.1.11 no lo tocaron): en placas de ≤ 9 GiB con menos de 768 MiB libres, una textura que nadie
escribe hace rato se copia a RAM, las vistas de lectura pasan a la copia y la original sale de la placa (`Evict`) hasta que alguien la escriba.
Desde 3.1.10 ese es el **único** `Evict` de memoria de la placa que queda en el motor (MEDIDO: el otro, `system/pieces.rs`, es de memoria del juego en RAM).
`CLANCY_NATIVE_PICTURES_SLEEP=0` lo apaga.

Lo que agrega el fork (`R/fork_beds.rs`, con el fork activo):

| Salvaguarda | Enganche | Por qué |
|---|---|---|
| No duerme lo que la ventana mostró alguna vez ni lo de la sección 1 | `fork_beds::stays` en `Textures::over_with` | la cola de la ventana (y XeSS/FSR/FG por ella) puede leer mientras las del motor descansan |
| El `Evict` espera a que la placa termine toda lista empezada antes de dar vuelta las vistas | `fork_beds::ready` en `off_the_card`, con `Lists::through` | seis cuadros es una cuenta; `through` es la pregunta. Hasta entonces está en la placa **y** en RAM (`asleep_wait_mib`) |
| Más de 6 despertares en un minuto: ninguna duerme por 10 minutos; a la tercera vez, ninguna más en la sesión | `fork_beds::woke`, `fork_beds::off` en `R/asleep.rs` | si despiertan seguido, lo «muerto» no lo estaba |
| Contadores | `Textures::fork_asleep`, `fork_beds::COUNTS` | línea `watch:` (`LEAPFROG3-MEDICION.md`) |

Quién llega a una textura dormida (MEDIDO en el código): quien la escribe la despierta antes; las lecturas, también por número, leen la copia de RAM; la ventana no
la encuentra nunca dormida. Lo que queda sin red: una vista de escritura **persistente** no la despierta y lo que se escriba por ahí se pierde. Es una imagen mal, no
un cuelgue. Si algo se ve congelado o negro: `CLANCY_NATIVE_PICTURES_SLEEP=0`.

El camino de upstream no tiene tests; las salvaguardas tienen dos de lógica, sin placa.
