# larp-leapfrog 2.1.0 (draft, not published)

**leapfrog 2.1 is leapfrog 2.0 moved from Clancy 1.7.5 to Clancy 1.8.2.** Everything the fork adds is still behind its own switch and off by default, as in 2.0.0; what changes is the Clancy underneath, and the launcher's cockpit takes in 1.8's new launcher features.

## Download
`larp-leapfrog-2.1.0.zip` and `larp-leapfrog-2.1.0.zip.sha256`, laid out as a Clancy release. Unzip into a new folder (or use "Instalar larp-leapfrog en esta carpeta" from the launcher) and follow the README. No game files and no third-party DLLs inside.

## Why update
- **Clancy 1.8.2's `CLANCY_ALIAS_INIT`, on by default**: textures placed in the alias pool's heap are initialised before their first use. Upstream's fix for the device losses in the first frames in the world on 8 GB cards, the hang seen with 2.0.0 on the RX 6600. Not measured on the fork yet.
- 197 upstream commits: heap growth retried after a transient out-of-memory (replaces the fork's `CLANCY_FORK_HEAP_RETRY`), `clancy tdr`, the object detail distance held through the session, `CLANCY_RECORD_PRIORITY`, DLSS Ray Reconstruction / Frame Warp (opt-in), many larp ports (shaders, input, saves, DirectStorage), the launcher's Game options and Mods.

## Fork switches (details in FORK.md)
- On: RT index bounds (`CLANCY_FORK_RT_BOUNDS`, now the same as upstream's) and the legacy barrier lifetime fix.
- Off: VRAM governor (`CLANCY_FORK_VRAM`), VRAM freer (`CLANCY_FORK_LIBERADOR`), far-first texture pressure (`CLANCY_FORK_PRESSURE`), RT heaps of their own (`CLANCY_FORK_HEAP_SPLIT`), small copies in PC memory (`CLANCY_FORK_COPIES_PC`), shader read hoisting (`CLANCY_FORK_SHADER_OPT`), FG pacing (`CLANCY_FORK_FG_PACE`), swap chain size / tearing (`CLANCY_FORK_SWAP_NATIVE`, `CLANCY_FORK_TEARING`).
- Off and experimental: CPU/GPU overlap (`CLANCY_FORK_OVERLAP`).
- Removed: `CLANCY_FORK_HEAP_RETRY` does nothing now (Clancy 1.8 retries on its own, always).

## Launcher (the cockpit)
- JUGAR becomes **Terminar juego** while this folder's game runs (asks first).
- Ajustes > **Opciones del F10**: the in-game menu's options the other sections do not have, saved at once in F10's files.
- Partidas > **Importar partidas** from a backup or another install (these backed up first).
- Rendimiento > Mantenimiento: **GPU timeout (TDR)** raised to 10 s or back (as Administrator), and the **shader cache's folder**.
- Rendimiento > **Mods nativos** and **OptiScaler / MFG Unlocker** (RTX 20/30 frame generation, downloaded from their own releases on request).
- Ajustes > Técnico: above-normal priority and Windows' Games task (MMCSS), both opt-in.
- A note on the cockpit when Windows holds the PC back (battery, saver, power plan).
- Not taken from Clancy's launcher: the PIX donation button and Clancy's page layout (see docs/LAUNCHER_UPSTREAM.md). Clancy is credited and linked in Acerca de.

## Known issues
- Nothing of 2.1.0 has been run in the game yet: built and unit-tested on Windows CI only.
- Over the VRAM budget on 8 GB cards, with or without the governor (measured on 1.7.1).
- Overlap: possible device removed.

## Credits
VIctory (Marvisak) · larp (gamingwithhomie / larpcity and contributors) · larp-amd (iceboerg00) · Clancy (ka1qux) · jaxe (MrEikka) · Darner (tyr0nsur and contributors). GPL-3.0-or-later; sources at https://github.com/Fedekkc/larp-leapfrog.
