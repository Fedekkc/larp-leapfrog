# larp-leapfrog 2.2.0 (draft, not published)

**leapfrog 2.2 is leapfrog 2.1 moved from Clancy 1.8.2 to Clancy 1.8.4.** Everything the fork adds is still behind its own switch and off by default; what changes is the Clancy underneath, and the cockpit takes in 1.8.4's launcher features.

## Download
`larp-leapfrog-2.2.0.zip` and `larp-leapfrog-2.2.0.zip.sha256`, laid out as a Clancy release. Unzip into a new folder (or use "Instalar larp-leapfrog en esta carpeta" from the launcher) and follow the README. No game files and no third-party DLLs inside.

## Why update (Clancy 1.8.3 / 1.8.4)
- Views of a released resource let go at once, and views asked for again survive long sessions (4434c3f, a9bd049).
- Streaming: no zeroing or copying under the mips' lock, upload bytes given back (da609f0); unsent mips read from upload memory (c754804); 2800 MB stays the automatic stream budget on 8 GB cards (b5979b9).
- `CLANCY_COPY_SLAB`, `CLANCY_POOL_ZEROS`, `CLANCY_INDIRECT_PARTS` on by default (270aaa6, 524e4fe, fdd6c9d, a0f12ef).
- Texture allocator: a full heap refuses a placement without walking its free blocks (8ae3a24, 36f87af).
- Many GPU fixes (barriers, root views reading zeros when unset, RT on AMD over unbuilt structures, FSR FG after device loss) and input fixes.

## Fork switches (details in FORK.md)
- On: RT index bounds (`CLANCY_FORK_RT_BOUNDS`, same as upstream's). The legacy barrier lifetime fix is now upstream's own (1.8.4, df5c08d).
- **Not recommended**: `CLANCY_FORK_COPIES_PC` and `CLANCY_FORK_HEAP_SPLIT`. On the RX 6600 8 GB, COPIES_PC + HEAP_SPLIT + LIBERADOR (HOT=0) gave 15–19 fps against 22–23 for plain Clancy 1.8.2 in comparable scenes; initial spill to system RAM 1159 vs 362 MB (measured on 2.1.0).
- **Experimental**: `CLANCY_FORK_LIBERADOR` only reaches committed textures (74 textures, 50 MB of ~1050 MB over budget, measured on 2.1.0).
- Off: VRAM governor (`CLANCY_FORK_VRAM`), far-first texture pressure (`CLANCY_FORK_PRESSURE`), shader read hoisting (`CLANCY_FORK_SHADER_OPT`), FG pacing (`CLANCY_FORK_FG_PACE`), swap chain size / tearing (`CLANCY_FORK_SWAP_NATIVE`, `CLANCY_FORK_TEARING`).
- Off and experimental: CPU/GPU overlap (`CLANCY_FORK_OVERLAP`).
- No-op: `CLANCY_FORK_HEAP_RETRY`.

## Launcher (the cockpit)
- Rendimiento > Memoria y mantenimiento > **Preparar shaders**: compiles the shaders of earlier games (after a driver update, for example) so the next game does not stop to compile them.
- **Frame generation on cards of 8 GB or less**: a note on the cockpit (tap: Ajustes > Fluidez) and the warning in Ajustes.
- Choices that cannot be saved, and game settings files that cannot be written, are said instead of lost.
- Not taken from Clancy's launcher: the supporters' list and the donation (see docs/LAUNCHER_UPSTREAM.md).

## Known issues
- Nothing of 2.2.0 has been run in the game yet: built and unit-tested on Windows CI only.
- Over the VRAM budget on 8 GB cards, with or without the fork's switches.
- Overlap: possible device removed.

## Credits
VIctory (Marvisak) · larp (gamingwithhomie / larpcity and contributors) · larp-amd (iceboerg00) · Clancy (ka1qux) · jaxe (MrEikka) · Darner (tyr0nsur and contributors). GPL-3.0-or-later; sources at https://github.com/Fedekkc/larp-leapfrog.
