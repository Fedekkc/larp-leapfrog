# Plan de prueba de larp-leapfrog 2.5.0: una partida larga con la sonda

Una sola partida, de **90 minutos o más** (mejor 2 h 20 min, para pasar el minuto 134), con la sonda de sesión larga
y **nada más del fork**. Sirve para dos cosas: ver en la línea por minuto qué hace VidMM (lo nuestro degradado y
desalojado, por segmento) a lo largo de la partida, y agarrar con ese detalle un escalón brusco como el de Clancy 1.9.0
vanilla (docs/H1.md §5: a los ~134 min, +330 MB de VRAM propia en un minuto y 19 → 13 fps en la misma escena).

Etiquetas: **MEDIDO** (sale de un log o del código), **INFERIDO** (se deduce), **SUPUESTO** (sin medir).

## 1. Antes de jugar

1. Instalá el zip de 2.5.0 en la carpeta de siempre (el launcher: Ajustes > Launcher, o "Instalar larp-leapfrog en
   esta carpeta"). Con ningún `CLANCY_FORK_*` prendido, 2.5.0 es Clancy 1.9.0 (**INFERIDO** del código: los
   interruptores del fork están apagados por defecto y `CLANCY_FORK_VRAM` / `CLANCY_FORK_PRESSURE` ya no hacen nada).
2. `bin\clancy-fork.env` con **una sola línea**: `CLANCY_FORK_SESSION_PROBE=1`. Desde el launcher: Rendimiento >
   Experimental > "Sonda de sesión larga" prendida y todo lo demás como viene (si "Partida de prueba completa" de 2.3.0
   está activa, terminala antes: escribe otros interruptores).
3. Ajustes de juego: los de siempre (1440p, el mismo escalador y la misma generación de frames que en la partida de
   1.9.0 vanilla), para que el escalón sea comparable. Si usás un perfil de Rendimiento, anotá cuál: desde 2.5.0 todos
   dejan el pool de streaming en automático (3000 MB y elástico en 8 GB) y solo Fluido cambia la salida a 1080p.
   En Ajustes > Técnico, "Variables de entorno" vacío (nada de `CLANCY_STREAM_PRESSURE`: la presión de 1.9.0 queda
   como viene, prendida en placas de menos de 10 GB).
4. Reiniciá la PC antes (VidMM arranca de cero) y cerrá lo que no haga falta.

## 2. La partida

- La misma partida guardada y la misma zona de las corridas anteriores, recorriendo como siempre. Volvé cada tanto
  (por ejemplo a los 30, 60, 90 y 120 min, y apenas notes una caída) a un **punto fijo de referencia** y quedate 1-2
  minutos quieto mirando lo mismo: es la escena comparable.
- Si aparece el escalón (fps que caen de golpe y no vuelven en la misma escena), **anotá la hora del reloj de
  Windows** y seguí jugando 5-10 minutos más en la misma zona antes de salir: hace falta ver los minutos de después.
- Pausas y menús no cuentan como tiempo de juego para ms@4000 (el script filtra por draws), pero sí para VidMM:
  si pausás, anotalo.
- Al salir, copiá `logs\play.log` a otro nombre (por ejemplo `logs\play-2.5.0-larga.log`) antes de volver a jugar:
  el próximo JUGAR lo pisa.

## 3. Qué se registra (cada minuto, una línea "fork session probe")

Lo de 2.3.0/2.4.0 (frame del mundo por 1000 draws, reloj/temperatura/consumo de la placa, commit y handles, copias por
lugar, pedidos desde la PC, rechazos de `may_place`) y la parte de VidMM (`D3DKMTQueryStatistics`, **MEDIDO** del
código `forkh1.rs`):

- `vidmm: process local U MB of a budget of B (asked R), demoted D MB`: uso local del proceso, presupuesto y lo
  **degradado** (bytes nuestros que VidMM bajó a memoria de sistema por su cuenta).
- `segment n (memory|aperture): ours C MB, k of ours evicted lately, ours evicted for preparation +P MB; all resident
  R MB, evicted +E MB`: por segmento, lo nuestro comprometido, asignaciones nuestras **desalojadas** en el período del
  kernel, MB nuestros desalojados para preparar un paquete (desde la línea anterior), y del segmento entero lo
  residente y lo desalojado. `memory` es la VRAM; `aperture` es memoria de la PC que la GPU lee por PCIe.
- `adapter paging since the last line (all processes): filled F MB, to the card T MB, to the PC P MB`.

Además, cada 5 s, la línea "card memory" con la VRAM propia (`own`) contra el budget de DXGI.

## 4. Cómo correr el análisis

En la carpeta de larp-leapfrog (Python 3, solo biblioteca estándar):

```
py -3 tools\sesion_larga.py logs\play-2.5.0-larga.log 10
py -3 tools\sesion_larga.py logs\play-2.5.0-larga.log 10 --minutos > sesion.txt
```

- El primer número es el ancho de cada tramo en minutos (10 para la vista general; 5 para mirar fino).
- `--minutos` agrega la sección 7 completa (una fila por minuto). Sin `--minutos`, la sección 7 aparece igual si el
  script detecta un escalón, con los 3 minutos de antes y de después.
- Secciones: 1-3 mundo normalizado (ms@4000), memoria y rechazos del streaming; 4 la sonda (reloj, temperatura,
  trabajo por frame); 5 H1 (copias por lugar, VidMM por proceso, paginación); **6 VidMM por segmento** (sumas por
  tipo: `mem_*` la VRAM, `ap_*` el aperture; `_ours` mediana del tramo, `_evl`/`_prep`/`_all_ev` sumas del tramo);
  **7 minuto a minuto** con la marca `<- ESCALÓN` donde ms por 1000 draws sube 25 % o más sobre la mediana de los 5
  minutos anteriores, u `own` sube 250 MB o más en un minuto.

## 5. Qué mirar

| Pregunta | Dónde | Lectura |
|---|---|---|
| ¿Hay degradación lenta como en 1.8.4 / 1.9.0 vanilla? | §1 ms@4000 por tramo | Sube con el tiempo de juego a escena comparable = sí (en 1.9.0 vanilla ~22-23 → ~17-18 fps, MEDIDO por el usuario). |
| ¿La acompaña VidMM? | §5 `vm_demoted`, `pg_to_card`; §6 `mem_evl`, `mem_prep`, `ap_ours` | Si crecen junto con ms@4000: residencia de WDDM (lo nuestro va y viene de la PC). Si quedan planos: buscar en el trabajo por frame (§4) o en las copias del layer (§5). |
| ¿Qué pasa en el escalón? | §7, la fila marcada y las de al lado | En ese minuto: ¿`own` salta (+250 MB o más)?, ¿`mem_evl`/`mem_prep` dejan de ser 0?, ¿`ap_ours` sube?, ¿`pg_to_card` o `pg_to_pc` saltan? Si sí: el escalón es VidMM paginando o leyendo lo nuestro desde la PC (INFERIDO). Si `own` salta y VidMM no muestra desalojos: lo nuevo quedó en la VRAM y lo que se fue es de otro proceso o del driver. |
| ¿Es térmico? | §4 `mhz` contra `max_mhz`, `celsius` | El reloj cae o la temperatura se acerca a la de aviso en el escalón = térmico/potencia, no memoria. |
| ¿Hizo algo la presión de 1.9.0? | el log: líneas "streaming pressure: far streamed textures thinned to level N" y "card memory summary" | Nivel subiendo antes del escalón = 1.9.0 ya estaba bajando texturas; si llega a 4 y el escalón igual pasa, la presión no alcanza para lo que no es streaming (RT, copias, el driver). |

Comparación con 1.9.0 vanilla: el escalón de vanilla fue a los ~134 min con +213 MB de streaming y +105 MB de RT en el
minuto previo (docs/H1.md §5, MEDIDO). 2.5.0 sin interruptores debería comportarse igual (**SUPUESTO**): si el
escalón aparece en otro minuto, mirá en §7 si la escena era otra antes de concluir nada.

## 6. Qué traer de vuelta

- `logs\play-2.5.0-larga.log` entero (o el zip de logs de Rendimiento) y `sesion.txt`.
- Las horas anotadas (escalón, pausas, vueltas al punto de referencia) y los ajustes de juego usados.
- Si el juego se cerró: el zip de logs y la hora.

## 7. Riesgos

- La sonda no cambia lo que se dibuja (**INFERIDO** del código: cuenta y consulta al kernel); su costo es un swap
  atómico por copia y por frame y unas pocas consultas a `D3DKMTQueryStatistics` por minuto. Si una consulta no está
  soportada, el log lo dice una vez y esos campos salen `?`.
- Nada de 2.5.0 corrió todavía en el juego: es la primera partida sobre la base 1.9.0. Si se cierra al arrancar o en
  los primeros minutos, volvé a Clancy 1.9.0 vanilla (Rendimiento > Experimental > "Volver a Clancy") y avisá.
- Una partida de más de 2 h en una placa de 8 GB sobre el presupuesto puede cerrarse por falta de memoria de video
  (device removed) igual que en vanilla; el log hasta ese punto sirve igual.
