# larp-leapfrog 2.3.0 (draft, not published)

**leapfrog 2.3 is leapfrog 2.2 (Clancy 1.8.4) with the four leads merged: measuring, long sessions, VRAM and shaders.** Every new switch is off by default; with none of them on, the game runs as 2.2.0 does.

## Download
`larp-leapfrog-2.3.0.zip` and `larp-leapfrog-2.3.0.zip.sha256`, laid out as a Clancy release. A second zip, `larp-leapfrog-2.3.0-diag.zip` (built with `--features clancy/diagnostics`), is only for one run of per-program GPU times (`CLANCY_GPU_TIMING=1`): it is slower, use it in a folder of its own.

## What is new
- **Measuring** (docs/LEAD_MEDICION.md): the cockpit's profiles Fluido / Equilibrado / Calidad (applied together, Undo from their backup), a 10-minute benchmark with the camera turned by a script (`CLANCY_INPUT_SCRIPT`), indicators normalised by scene, and `tools\leapfrog_analisis.py` (same numbers as the cockpit; HTML report).
- **Long sessions** (docs/LEAD_SESION.md): `CLANCY_FORK_SESSION_PROBE=1` writes a line a minute (world ms per 1000 draws, dispatches, barriers, RT, the card's clock, temperature and power, the process's memory and handles); `CLANCY_FORK_PAUSE_CAP=<fps>` holds menus and pauses to that rate (read when the game starts). `tools\sesion_larga.py` reads the log by stretches of time.
- **VRAM** (docs/LEAD_VRAM.md): `CLANCY_FORK_TILES_PRIO=low|normal|elevated|high` (the tiled heaps' residency priority; low is upstream's) and `CLANCY_FORK_STREAM_COLD=1` (streamed texture heaps unused for 30 s lowered to minimum priority over budget).
- **Shaders** (docs/LEAD_SHADERS.md): opt-in hand-written replacements in `bin\shader-replace-fork` (`CLANCY_FORK_REPLACE`, one program so far: `48426bae580a080c`, validated by dxc in CI), `perf\ranking.bat` (programs by GPU ms a frame from `CLANCY_CARD_TIMES=1`), and the diagnostics zip.
- **Launcher**: Rendimiento > Experimental has a row for each new switch (all off) and **"Partida de prueba completa"**, which writes the switches of docs/PLAN_PRUEBA_2.3.0.md stretch by stretch, keeps each stretch's `play.log`, and puts the `clancy-fork.env` and `extra` of before back.

## Fork switches (details and status in FORK.md)
- New, untested in game: `CLANCY_FORK_SESSION_PROBE`, `CLANCY_FORK_PAUSE_CAP`, `CLANCY_FORK_TILES_PRIO`, `CLANCY_FORK_STREAM_COLD`, `CLANCY_FORK_REPLACE`.
- Unchanged from 2.2.0: not recommended `CLANCY_FORK_COPIES_PC`, `CLANCY_FORK_HEAP_SPLIT`; experimental `CLANCY_FORK_LIBERADOR`, `CLANCY_FORK_OVERLAP`; off `CLANCY_FORK_VRAM`, `CLANCY_FORK_PRESSURE`, `CLANCY_FORK_SHADER_OPT`, `CLANCY_FORK_FG_PACE`, `CLANCY_FORK_SWAP_NATIVE`, `CLANCY_FORK_TEARING`; no-op `CLANCY_FORK_HEAP_RETRY`.

## Known issues
- Nothing of 2.3.0 has been run in the game yet: built and unit-tested on Windows CI only. docs/PLAN_PRUEBA_2.3.0.md is the first game.
- Over the VRAM budget on 8 GB cards, with or without the fork's switches.
- `CLANCY_FORK_SHADER_OPT=1` changes the DXIL: the first game with it compiles the shaders again.

## Credits
VIctory (Marvisak) · larp (gamingwithhomie / larpcity and contributors) · larp-amd (iceboerg00) · Clancy (ka1qux) · jaxe (MrEikka) · Darner (tyr0nsur and contributors). GPL-3.0-or-later; sources at https://github.com/Fedekkc/larp-leapfrog.
