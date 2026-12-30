larp-leapfrog 3 - overlay del motor nativo para Clancy 3.1.11
==============================================================

Que es: clancy_native.dll y clancy-native.exe compilados desde la rama v3-3111-int de
Fedekkc/larp-leapfrog (Clancy v3.1.11 + cambios para placas de 8 GB). Es lo mismo que sale de
compilar en tu PC: LEAPFROG3-INSTALAR.md, seccion 1. Ver LEAPFROG3.md.

Requisito: la release oficial de Clancy 3.1.11 (con bin\native\render.pipelines, que este
overlay NO trae).

Instalar
1. Cerrar el juego y el launcher.
2. Backup: copiar <Clancy>\bin\native\clancy_native.dll y clancy-native.exe a otro lado.
3. Copiar el contenido de bin\native\ de aca sobre <Clancy>\bin\native\ (reemplazar).
4. Abrir el launcher con el motor nativo: la primera vez vuelve a preparar el juego.
5. En logs\native.log buscar lineas "leapfrog3:".

Interruptores (tabla en LEAPFROG3.md): en el launcher, Soporte > Mas variables > "Variables de
entorno", como NOMBRE=valor separadas por ; . Con set, setx o un .bat NO llegan al juego.
Recomendada RX 6600: CLANCY_FORK_PROFILE=8gb;CLANCY_FORK_PERF=1;CLANCY_FORK_RT=min

Volver atras: restaurar los dos archivos del backup.
