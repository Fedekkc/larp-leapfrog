# Protocolo de benchmark fijo (10 minutos)

Objetivo: que dos corridas (dos builds, dos ajustes, o los dos lados de un `CLANCY_AB`) se
puedan comparar con `tools/bench_resumen.py`. Lo que cambia entre corridas es UNA cosa.

## Antes de arrancar (siempre igual)

1. PC: reiniciada o, como minimo, sin navegador/Discord/overlays abiertos; enchufada (perfil
   de energia "Alto rendimiento"); misma version de driver de GPU que la corrida de referencia.
2. Mismos `options.ini` y `bin\clancy-fork.env` que la referencia (copiarlos aparte con la fecha).
   Anotar las variables `CLANCY_*` / `CLANCY_FORK_*` en juego (salen en la 1ra linea del log).
3. Misma partida guardada: copiar la carpeta `data\` de la partida de benchmark encima antes de
   cada corrida (el streaming depende de donde se carga).
4. Cache de shaders ya caliente (una corrida previa completa). La primera corrida tras cambiar
   shaders NO cuenta.
5. Borrar o renombrar `logs\play.log` anterior (Clancy lo reescribe al iniciar).

## La corrida (10:00 desde que se controla al personaje)

| Minuto | Que hacer | Para medir |
|---|---|---|
| 0:00-1:00 | Quieto en el punto de carga, camara fija mirando al centro de la zona | base estable, VRAM inicial |
| 1:00-3:00 | Caminar la ruta fija A (siempre la misma, ida) sin correr | streaming a velocidad baja |
| 3:00-5:00 | Correr/sprint por la ruta fija B (zona densa, la que mas draws da) | peor caso de fps y del pager |
| 5:00-6:00 | Girar la camara 360 grados lento, 4 vueltas, en el punto mas denso | picos de VRAM, frame times |
| 6:00-8:00 | Vehiculo por la ruta C (si el juego lo permite en ese punto), velocidad maxima | pausas del pager, caidas |
| 8:00-9:00 | Volver a pie al punto de inicio por la ruta A (vuelta) | memoria que no se libera |
| 9:00-10:00 | Quieto, misma camara que el minuto 0 | comparar contra el minuto 0 |

Reglas: no abrir menus (F10/F9/mapa) durante los 10 minutos; si se abre uno, anotar la hora
(el script descarta las lineas con pocos draws, pero el pager cambia). Si el juego se cae,
anotar el minuto: la caida ES el resultado (el resumen DRED sale del mismo log).

## Con CLANCY_AB (mismo lugar, los dos lados)

En `bin\clancy-fork.env`: `CLANCY_AB=30,CLANCY_FORK_X` (30 s por fase; 10 min = 20 fases,
10 por lado). Primero una corrida con `CLANCY_AB=30,CLANCY_FORK_AB_NOOP`: su "B - A" es el
ruido de la medicion; un efecto real tiene que ser claramente mayor que eso.
Solo cambian en vivo las variables que el codigo lee con `crate::ab::Switch` / `clancy_gpu::switched`;
el log avisa ("changes while the title runs only where...") si la nombrada no lo hace.

## Despues

```
py -3 tools\bench_resumen.py Clancy-1.7.1\logs\play.log
py -3 tools\bench_resumen.py play.log --desde 18:31:00 --hasta 18:41:00   (recortar a los 10 min)
```

Guardar el `play.log` con nombre `AAAA-MM-DD_<build>_<cambio>.log` y la salida del script al lado.
Comparar: mediana y p10 de fps del mundo, % del tiempo con VRAM sobre el budget, pausas del pager,
p99 entre Presents. Una diferencia de mediana menor a ~3 % entre corridas separadas es ruido
(SUPUESTO hasta medir dos corridas iguales); para efectos chicos usar CLANCY_AB.

## Frente medicion (v2-lead-medicion)

El protocolo corto de 10 min con la camara girando sola (CLANCY_INPUT_SCRIPT), el boton
"Jugar benchmark" de la cabina y el analisis comparable por escena (`tools/leapfrog_analisis.py`)
estan en `docs/LEAD_MEDICION.md`. Esta ruta larga sigue sirviendo para medir streaming en movimiento.
