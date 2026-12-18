@echo off
rem larp-leapfrog, frente shaders: ranking de programas por ms de GPU por frame del ultimo play.log.
rem Uso: doble clic (lee ..\logs\play.log) o: ranking.bat A\play.log B\play.log  (A/B)
setlocal
cd /d "%~dp0"
set "LOGS=%*"
if "%LOGS%"=="" set "LOGS=..\logs\play.log"
where py >nul 2>&1 && (py -3 ranking_programas.py %LOGS% --csv ranking.csv) || (python ranking_programas.py %LOGS% --csv ranking.csv)
echo.
echo Ranking completo en %~dp0ranking.csv. Manda este texto y ranking.csv.
pause
