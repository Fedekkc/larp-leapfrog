# larp-leapfrog 2.5.0 (draft, not published)

**leapfrog 2.5 is leapfrog 2.4 (H1) moved onto Clancy 1.9.0.** Clancy 1.9.0 brings its own work for 8 GB cards (streaming pressure and texture heap compaction on by default under 10 GB, an elastic streamed pool, ray tracing compaction and device-lost fixes); where the fork did the same thing, upstream's code is kept and the fork's switch does nothing. With no `CLANCY_FORK_*` switch on, the game runs as Clancy 1.9.0.

## Download
`larp-leapfrog-2.5.0.zip` and `larp-leapfrog-2.5.0.zip.sha256`, laid out as a Clancy release. `larp-leapfrog-2.5.0-diag.zip` (built with `--features clancy/diagnostics`) is only for one run of per-program GPU times.

## What is new
- **Base Clancy 1.9.0** (from 1.8.4): streamed-texture heaps compacted, elastic pool budget, 64 MB buffer heaps on cards under 10 GB (ceb155c); streaming pressure on by default under 10 GB (82211d0) and at every band past the budget (36b96fe); ray tracing structures compacted (1e5bc4b); device-lost fixes in ray tracing (14b3133, ab2ece6); the 8 GB crash in the title's scripts (a5c6a46); RX 9000 recording threads (9e2a2b8); `CLANCY_LOW_RAM` for PCs with 16 GB or less.
- **No-ops now** (upstream does it): `CLANCY_FORK_VRAM` (the VRAM governor) and `CLANCY_FORK_PRESSURE` / `_MAX` (far texture pressure). The launcher shows a note instead of their switches; `CLANCY_STREAM_PRESSURE=0` in the environment variables turns upstream's pressure off.
- **Launcher (cockpit)**: Clancy 1.9.0's DLSS version picker and Ray Reconstruction file, native keyboard and mouse controls (truekeys), shader cache sizes with the old caches' and the driver's cleanup, what to try after a crash, the offline store's owned content, a card that cannot run the game said plainly, the opacity micromaps switch grey where unused, processor priority and MMCSS on by default. Not taken: the supporters' list and Clancy's Discord.
- **Fix**: the 8 GB profiles (Fluido / Equilibrado / Calidad) wrote a 2500 MB (Calidad: 2800 MB) stream budget, which upstream measured as worse; they now use the automatic budget (3000 MB on 8 GB, and the only one that is elastic). Equilibrado and Calidad no longer change the output resolution; Fluido still sets 1920x1080 and says so in its name and note.
- **Long-session probe**: `tools\sesion_larga.py` reads VidMM per segment (our memory evicted and evicted for preparation, ours in the aperture) and lists minute by minute, marking steps (ms per 1000 draws up 25 % or the card's own memory up 250 MB in a minute). docs/PLAN_PRUEBA_2.5.0.md: one game of 90 minutes or more with the probe alone.

## Fork switches (details and status in FORK.md)
- Kept, all off by default and untested in game on 1.9.0: `CLANCY_FORK_SESSION_PROBE`, `CLANCY_FORK_PAUSE_CAP`, `CLANCY_FORK_TILES_PRIO`, `CLANCY_FORK_STREAM_COLD`, `CLANCY_FORK_REPLACE`, `CLANCY_FORK_SHADER_OPT`, `CLANCY_FORK_PLACE_LIMIT`, `CLANCY_FORK_PROMOTE`, `CLANCY_FORK_HEAP_NOT_ZEROED`, `CLANCY_FORK_FG_PACE`, `CLANCY_FORK_SWAP_NATIVE`, `CLANCY_FORK_TEARING`.
- Not recommended: `CLANCY_FORK_COPIES_PC`, `CLANCY_FORK_HEAP_SPLIT`. Experimental: `CLANCY_FORK_LIBERADOR`, `CLANCY_FORK_OVERLAP`.
- No-op: `CLANCY_FORK_VRAM`, `CLANCY_FORK_PRESSURE`, `CLANCY_FORK_PRESSURE_MAX`, `CLANCY_FORK_HEAP_RETRY`.

## Known issues
- Nothing of 2.5.0 has been run in the game yet: built and unit-tested on Windows CI only.
- On 8 GB cards the card's memory still goes over the budget over long sessions with plain Clancy 1.9.0 too (docs/H1.md, section 5: a step at 134 minutes, +330 MB, 19 to 13 fps in the same scene). docs/PLAN_PRUEBA_2.5.0.md is the game that measures it.
- `CLANCY_FORK_STREAM_COLD` lowers the priority of streamed texture heaps that 1.9.0 now compacts: keep it off unless testing it.

## Credits
VIctory (Marvisak) · larp (gamingwithhomie / larpcity and contributors) · larp-amd (iceboerg00) · Clancy (ka1qux) · jaxe (MrEikka) · Darner (tyr0nsur and contributors). GPL-3.0-or-later; sources at https://github.com/Fedekkc/larp-leapfrog.
