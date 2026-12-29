larp-leapfrog 3 - overlay del motor nativo para Clancy 3.1.3
=============================================================

Que es: clancy_native.dll y clancy-native.exe compilados desde la rama v3-313 de
Fedekkc/larp-leapfrog (Clancy v3.1.3 + cambios de memoria para placas de 8 GB).
Ver LEAPFROG3.md.

Requisito: tener instalada la release oficial de Clancy 3.1.3 (con bin\native\
render.pipelines). Este overlay NO trae render.pipelines: se usa el de la 3.1.3.

Instalar
1. Cerrar el juego y el launcher.
2. Backup: copiar <Clancy>\bin\native\clancy_native.dll y clancy-native.exe a otro lado.
3. Copiar el contenido de bin\native\ de este zip sobre <Clancy>\bin\native\ (reemplazar).
4. Abrir el launcher con el motor nativo. Como cambiaron esos dos archivos, el launcher
   vuelve a preparar el programa del juego (clancy-native.exe setup) la primera vez: tarda.
5. En logs\native.log buscar lineas "leapfrog3:". La primera dice si esta activo.

Interruptores (variables de entorno, ver LEAPFROG3.md): CLANCY_FORK=0 apaga todo;
CLANCY_FORK_TRACK / _SQUEEZE / _RELEASE / _BENCH = 0 apagan cada parte.

Volver atras: restaurar los dos archivos del backup (el launcher vuelve a preparar).

Notas: los shaders propios del pack se compilan con el dxc del Windows SDK del runner de
GitHub; pueden diferir en bytes de los de la release oficial. SHA256SUMS.txt tiene los hashes.
