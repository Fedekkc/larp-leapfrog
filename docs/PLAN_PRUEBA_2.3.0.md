# Partida de prueba de larp-leapfrog 2.3.0

Una sola partida larga (≈ 1 h 45 en total, con un reinicio en el medio) que contesta lo máximo de los cuatro frentes. Marcas: **MEDIDO** (sale de un log), **INFERIDO** (deducido del código), **SUPUESTO** (sin evidencia). Nada de 2.3.0 se corrió todavía en el juego.

## Qué contesta

| Pregunta | Frente | Tramo | Dónde se ve |
|---|---|---|---|
| ¿La partida larga se degrada por calor/potencia, por trabajo por frame o por residencia? | sesión | 1 y 2 | `fork session probe` + `sesion_larga.py` |
| ¿El tope en pausa deja descansar la placa y se recupera al volver a jugar? | sesión | 1 (pausa) | `presents held`, reloj y temperatura de la sonda en la pausa |
| ¿Qué programas se comen los ms de la placa? | shaders | 1 y 2 | `CLANCY_CARD_TIMES` + `perf\ranking.bat` |
| ¿Subir la prioridad de los heaps de tiles y bajar las texturas frías cambia qué sale de la placa y la espera por la GPU? | VRAM | 2 contra 1 | `fork stream:` + `leapfrog_analisis.py` (fps normalizado) |
| ¿Los indicadores normalizados y las herramientas funcionan con un log real? | medición | todo | cabina (Última partida) + `leapfrog_analisis.py` |

Quedan **fuera** a propósito (cada uno pide su propia corrida A/B, ver `perf\LEEME_medir_programas.txt`): `CLANCY_FORK_SHADER_OPT` (retraduce todos los shaders: la primera partida compila de nuevo y ensucia los tiempos) y `CLANCY_FORK_REPLACE` (hay que mirar pelo/barba de cerca contra una corrida sin él). El zip `-diag` tampoco se usa acá.

## Antes de empezar

1. Zip **normal** de 2.3.0 (no el `-diag`), instalado con "Instalar larp-leapfrog en esta carpeta" o en una carpeta nueva.
2. Mismo lugar del mundo de siempre para los dos tramos (calle con tráfico, de día), mismos ajustes del juego, sin perfil de medición nuevo (no tocar Fluido/Equilibrado/Calidad entre tramos).
3. Launcher > Rendimiento > Experimental > **Partida de prueba completa** > **Empezar prueba**. Hace esto solo:
   - guarda tu `bin\clancy-fork.env` y tu campo `extra` en `bin\clancy-fork.env.antes-de-prueba`;
   - escribe un `clancy-fork.env` nuevo con **solo** los interruptores del tramo 1 (todo lo demás del fork apagado, `CLANCY_FORK_OVERLAP=0` incluido);
   - agrega `CLANCY_CARD_TIMES=1` a `extra`.

## Ajustes al plan original (por detalles técnicos)

- **`CLANCY_FORK_PAUSE_CAP` se lee una sola vez, al arrancar el juego** (`forksesion.rs`, `OnceLock`): no se puede prender a mitad de partida para la pausa. Por eso va **desde el arranque del tramo 1**. No toca el juego normal: actúa solo después de 5 s seguidos de frames con menos de 500 draws (menús, pausa, cargas) y se levanta con el primer frame del mundo (INFERIDO del código). Que no actuó mientras jugabas se verifica en el log: `presents held 0` en los minutos de juego. Efecto colateral posible: menús y pantallas de carga a 30 FPS (SUPUESTO: las cargas no deberían alargarse, porque solo se espera antes del present).
- **`CLANCY_CARD_TIMES=1` en los dos tramos**, no solo en el 1: así el tramo 2 se compara con el 1 con el mismo costo de medición (y `ranking.bat` puede hacer A/B de programas entre tramos).
- **5 minutos de juego después de la pausa** en el tramo 1: es lo que dice si el tope ayudó a recuperar (ms@4000 al volver contra antes de pausar).
- **El `play.log` se pisa en cada arranque**: el botón "Tramo 2" copia el del tramo 1 a `logs\prueba-2.3.0-tramo1.log`, y "Terminar" copia el del tramo 2 a `logs\prueba-2.3.0-tramo2.log`. Si se hace a mano, copiarlo **antes** de volver a JUGAR.

## Tramo 1 (0–50 min): sonda + tope en pausa

`clancy-fork.env`: `CLANCY_FORK_SESSION_PROBE=1`, `CLANCY_FORK_PAUSE_CAP=30` (resto en su valor por defecto). `extra`: `CLANCY_CARD_TIMES=1`.

1. JUGAR. Cargar la partida y jugar **30 min** en el mundo (moverse normal, sin menús).
2. Abrir el menú de pausa y dejarlo **15 min** quieto.
3. Volver a jugar **5 min** en el mismo lugar.
4. Cerrar el juego normal (no matar el proceso).

Qué mirar en `logs\play.log`:
- Al principio: `fork: long session probe (CLANCY_FORK_SESSION_PROBE) on=true` y `fork: frame cap in pauses (CLANCY_FORK_PAUSE_CAP) on at 30 fps after 5 s of frames under 500 draws`. Si dice `off`, el archivo no se leyó: parar y avisar.
- Una línea `fork session probe (CLANCY_FORK_SESSION_PROBE): minute N: …` por minuto (≈ 50). En los minutos de juego, `presents held 0 ms`; en la pausa, `presents held` > 0 y el reloj/temperatura/potencia de la placa bajando.
- Líneas `the card's time by what ran (CLANCY_CARD_TIMES)` (tiempos de la placa por programa).
- Ninguna `DEVICE REMOVED`, `device lost` ni pánico.

Comandos (desde la carpeta de la versión, después de tocar "Tramo 2" o de copiar el log):
```
py -3 tools\sesion_larga.py logs\prueba-2.3.0-tramo1.log 5
py -3 tools\leapfrog_analisis.py logs\prueba-2.3.0-tramo1.log=t1 --html logs\prueba-t1.html
perf\ranking.bat ..\logs\prueba-2.3.0-tramo1.log
```
`sesion_larga.py`: ms@4000 por tramo de 5 min (¿sube con el tiempo de juego?) y la sección de la sonda (reloj contra `max_mhz`, temperatura contra la de aviso, `disp`/`barr`/`rt_alive`). Lectura según docs/LEAD_SESION.md §5: reloj que cae con ms@4000 que sube = térmico/potencia; reloj estable y suben dispatches/barreras/RT = trabajo por frame; nada de eso = residencia (pasa al tramo 2).

## Reinicio

Con el juego cerrado: Rendimiento > Experimental > **Tramo 2**. Copia el log del tramo 1 y reescribe `clancy-fork.env` con el tramo 2. Conviene esperar 5 min con la PC quieta para que la placa se enfríe (así el arranque del tramo 2 se parece al del 1).

## Tramo 2 (45–60 min): sonda + tiles high + texturas frías

`clancy-fork.env`: `CLANCY_FORK_SESSION_PROBE=1`, `CLANCY_FORK_TILES_PRIO=high`, `CLANCY_FORK_STREAM_COLD=1` (`PAUSE_CAP` vuelve a 0). `extra`: `CLANCY_CARD_TIMES=1`.

1. JUGAR, cargar en el mismo lugar y jugar **45–60 min** sin pausas largas.
2. Cerrar el juego normal y tocar **Terminar**: copia el log del tramo 2 y vuelven tu `clancy-fork.env` y tu `extra` de antes.

Qué mirar en `logs\prueba-2.3.0-tramo2.log`:
- Al principio: `fork stream: tiles heaps of reserved buffers … made at this residency priority, not upstream's LOW (CLANCY_FORK_TILES_PRIO)` con `high`, y `fork stream: on (CLANCY_FORK_STREAM_COLD=1)`.
- Cada 30 s `fork stream: card's own in use … MB of a budget of … MB (over by … MB); tiles heaps N (MB) at high; … streamed heaps tracked …: NORMAL / LOW / MINIMUM …; lowered, raised at a use, restored; calls ok/failed`. Esperado (INFERIDO, docs/LEAD_VRAM.md): el exceso sobre el budget **no** baja; cambia qué sale de la placa. `calls failed` > 0 o `a residency priority call was refused` = el driver no acepta las prioridades: avisar.
- Las líneas de la sonda, igual que en el tramo 1.
- Tirones nuevos al girar la cámara (texturas que vuelven de MINIMUM) = efecto malo de `STREAM_COLD`.

Comandos:
```
py -3 tools\sesion_larga.py logs\prueba-2.3.0-tramo2.log 5
py -3 tools\leapfrog_analisis.py logs\prueba-2.3.0-tramo1.log=t1 logs\prueba-2.3.0-tramo2.log=t2 --html logs\prueba-t1-t2.html
perf\ranking.bat ..\logs\prueba-2.3.0-tramo1.log ..\logs\prueba-2.3.0-tramo2.log
```
(La normalización usa solo frames del mundo, así que la pausa del tramo 1 no entra; para recortar a mano: `--desde HH:MM:SS --hasta HH:MM:SS` con la hora del log.)

Comparar t2 contra t1 en los **primeros 30 min de juego** de cada uno: fps normalizado, espera por la GPU, compartida en uso, y ms@4000 en el tiempo. Mejor en t2 con el mismo exceso = la geometría/BVH estaba saliendo de la placa (LEAD_VRAM §1.2); igual = la residencia no es la causa.

## Qué mandar

`logs\prueba-2.3.0-tramo1.log`, `logs\prueba-2.3.0-tramo2.log`, `logs\prueba-t1-t2.html`, la salida de los dos `sesion_larga.py` y `perf\ranking.csv`, más dos líneas: si hubo tirones, cierres o algo raro, y en qué minuto.

Si algo se rompe (cierre, DEVICE REMOVED, imagen rota): cerrar, tocar **Terminar** (vuelve todo como estaba) y avisar con el log.
