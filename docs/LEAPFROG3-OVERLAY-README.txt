larp-leapfrog 3 - overlay del motor nativo para Clancy 3.1.9
=============================================================

Que es: clancy_native.dll y clancy-native.exe compilados desde la rama v3-319-int de
Fedekkc/larp-leapfrog (Clancy v3.1.9 + cambios de memoria para placas de 8 GB).
Ver LEAPFROG3.md; paso a paso y validacion corta: LEAPFROG3-INSTALAR.md.

Requisito: tener instalada la release oficial de Clancy 3.1.9 (con bin\native\
render.pipelines). Este overlay NO trae render.pipelines: se usa el de la 3.1.9.

Instalar
1. Cerrar el juego y el launcher.
2. Backup: copiar <Clancy>\bin\native\clancy_native.dll y clancy-native.exe a otro lado.
3. Copiar el contenido de bin\native\ de este zip sobre <Clancy>\bin\native\ (reemplazar).
4. Abrir el launcher con el motor nativo. Como cambiaron esos dos archivos, el launcher
   vuelve a preparar el programa del juego (clancy-native.exe setup) la primera vez: tarda.
5. En logs\native.log buscar lineas "leapfrog3:". La primera dice si esta activo.

Interruptores (tabla completa en LEAPFROG3.md): van en el launcher, Soporte > Mas variables >
"Variables de entorno", como NOMBRE=valor separadas por ; . Con set, setx o un .bat NO llegan
al juego. CLANCY_FORK=0 apaga todo lo de memoria.

3.3: por defecto solo esta prendido lo que baja topes o mide. De upstream vienen prendidos el
reclaim (3.1.6; desde 3.1.9 tambien con los heaps de buffers y de texturas de archivos), las
texturas de render muertas que duermen en RAM (3.1.8) y, en Radeon, tres guardas de ray tracing
(3.1.9: CLANCY_RT_*; no apagarlas). CLANCY_FORK_SLEEP y CLANCY_FORK_OWNER_BUFFERS ya no existen.
Recetas (LEAPFROG3-INSTALAR.md):
  RECOMENDADA RX 6600:    CLANCY_FORK_PROFILE=8gb;CLANCY_FORK_PERF=1;CLANCY_FORK_RT=min
  RT APAGADO:             CLANCY_FORK_PROFILE=8gb;CLANCY_FORK_PERF=1;CLANCY_FORK_RT=off
  PRUEBA 1 (segura):      CLANCY_FORK_PROFILE=8gb
  PRUEBA 1 quieta:        CLANCY_FORK_PROFILE=8gb;CLANCY_CARD_RECLAIM=0;CLANCY_NATIVE_PICTURES_SLEEP=0
                          (sin el reclaim ni el dormir de upstream: nada retira memoria de la placa)
  PRUEBA 2 (memoria):     CLANCY_FORK_PROFILE=8gb;CLANCY_FORK_RECLAIM=1;CLANCY_FORK_SQUEEZE=1;CLANCY_FORK_BENCH_SHARED=1;CLANCY_FORK_COLD=1
  PRUEBA 3 (rendimiento): CLANCY_FORK_PROFILE=8gb;CLANCY_FORK_PERF=1   y/o   ;CLANCY_FORK_RT=min
Copiar logs\native.log con otro nombre ANTES de volver a abrir el juego: se borra en cada JUGAR.
Tambien vienen: watch.py, present.py, cost.py, pressure_report.py, alias_estimate.py, upstream_check.py.

Volver atras: restaurar los dos archivos del backup (el launcher vuelve a preparar).

Notas: los shaders propios del pack se compilan con el dxc del Windows SDK del runner de
GitHub; pueden diferir en bytes de los de la release oficial. SHA256SUMS.txt tiene los hashes.
