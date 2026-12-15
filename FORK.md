# larp-leapfrog 2: what this fork changes

Base: Clancy **1.9.0** (`467b499`, tag `v1.9.0` of https://github.com/ka1qux/clancy-larp, GPL-3.0-or-later), since larp-leapfrog **2.5.0** (branch `v2-190`: the 42 commits of `v2-h1` replayed on 1.9.0, below under "Rebase onto 1.9.0"). 2.2.0-2.4.0 were built on Clancy 1.8.4 (`895eea6`; 2.3.0 is `v2-184` plus the four leads merged on `v2-lead-int`, 2.4.0 is `v2-h1`). 2.1.0 was built on Clancy 1.8.2 (`2586a0c`, branch `v2-182`) and 2.0.0 on Clancy 1.7.5 (`fa05f2f`); each time the fork's commits were replayed on the new base one by one, upstream's behaviour kept wherever the two met (conflicts below, under "Rebase onto 1.8.4" and "Rebase onto 1.8.2"). Any file not named here is Clancy's file, unchanged.

Status words used below:
- **tested**: run in the game on the reference PC (Ryzen 7 9700X, RX 6600 8 GB, 32 GB, Windows 11, 2560x1440), on an earlier base (1.7.1 or 1.7.5).
- **untested**: compiled (Windows CI), with unit tests where noted, but never run in the game.
- **experimental**: tested, and found a problem. Off by default.
- **no-op**: the variable is still read nowhere / does nothing; kept only so an old `clancy-fork.env` does not break.
- **not recommended**: measured in the game, and worse than plain Clancy.

Nothing of the 1.9.0 rebase (2.5.0) has been run in the game: the Windows CI build and the unit tests are the only checks; docs/PLAN_PRUEBA_2.5.0.md is its first game. Nothing of 2.3.0's four leads (medicion, sesion, vram, shaders) has been run in the game either: they are in the Windows CI build and its unit tests only, and docs/PLAN_PRUEBA_2.3.0.md is the one game that tests most of them. Nothing of the 1.8.4 rebase (2.2.0) has been run in the game yet: the Windows CI build (`.github/workflows/build.yml`) is the only check so far. The measurements quoted for `CLANCY_FORK_COPIES_PC`, `CLANCY_FORK_HEAP_SPLIT` and the liberador were taken on the 2.1.0 build (base 1.8.2) on the user's PC.

## Not recommended / experimental (MEDIDO, 2.1.0 on the user's PC)
- `CLANCY_FORK_COPIES_PC` and `CLANCY_FORK_HEAP_SPLIT`: **no recomendados: en la PC del usuario (RX 6600 8 GB) la configuración con COPIES_PC+HEAP_SPLIT+LIBERADOR(HOT=0) dio 15–19 fps contra 22–23 de Clancy 1.8.2 puro en escenas comparables, desborde a RAM inicial 1159 vs 362 MB (MEDIDO).** Leave both off.
- `CLANCY_FORK_LIBERADOR`: **experimental: solo alcanza texturas committed (74 texturas, 50 MB de ~1050 MB de exceso, MEDIDO).** It cannot bring an 8 GB card under its budget; off by default.

## What 1.9.0 brings that matters here (2.5.0)
- Card memory on small cards (upstream's own work for 8 GB, `cardmem.rs`, `pager.rs`, `texheap.rs`, `mips.rs`): the streaming pressure thins far streamed textures first and is **on by default on cards under 10 GB** (82211d0; `CLANCY_STREAM_PRESSURE=0/1`), every band past the card's budget (36b96fe); the streamed pool's automatic budget is **elastic** (ceb155c: it rises while the card has room, comes back down after); sparse streamed-texture heaps are **compacted** (ceb155c, 71d13b0); buffer heaps of 64 MB on cards under 10 GB (ceb155c, `heaps.rs`); a small category keeps the title's own budget (a5c6a46, the 8 GB crash in the title's script interpreter). These replace the fork's VRAM governor and far texture pressure (both no-ops now, table below).
- Ray tracing: prebuilt structures compacted (1e5bc4b, c479420); a rebuilt top level keeps its bottom levels until it ran, and the layer's passes ordered after the title's writes (14b3133); a replaced copy heap dropped after its lock and builds held to the title's range (ab2ece6): device-lost fixes.
- `CLANCY_LOW_RAM` (16 GiB PCs or less, 4e91e78), RX 9000 cards keep the title's five recording threads (9e2a2b8), a hitch line in the log (d7c0a9b), the world's load pipelines kept (82649d6), shader replacement eae3498e6553afa8 (0e0952d).
- Launcher: DLSS version, native keyboard and mouse controls, shader caches' sizes, crash hints, the offline store's IDs, priority and MMCSS on by default: in the cockpit (docs/LAUNCHER_UPSTREAM.md). Not taken: the supporters' list and Clancy's Discord (button and release post).
- The automatic stream budget of 8 GB cards is **3000 MB** (since 1.8.5) and only the automatic budget is elastic: the cockpit's profiles now take it (2.3.0/2.4.0 wrote 2500/2800).

## What 1.8.4 brings that matters here
- Views: the kept views of a resource the title releases are let go at once (4434c3f), and a view the title asks for again outlives its turn once before it is freed in long sessions (a9bd049).
- Streaming: nothing zeroed or copied under the mips' lock, and the upload bytes of a texture released while it was read are given back (da609f0); mip levels not yet sent are read from upload memory (c754804); the automatic stream budget of 8 GB cards stays 2800 MB (b5979b9, 2500 measured worse upstream).
- `CLANCY_COPY_SLAB=0` gives each owned host copy its own allocation (270aaa6); `CLANCY_POOL_ZEROS` clears an alias-pool render target read unwritten after a discard (524e4fe); `CLANCY_INDIRECT_PARTS` on by default, as many parts as the output needs (fdd6c9d, a0f12ef).
- Texture allocator (D3D12MA's TLSF, `d3d12ma/D3D12MemAlloc.cpp`): a full heap refuses a placement without walking its free blocks (8ae3a24, 36f87af). This is the textures' allocator (`texheap.rs`); the fork's Fase 2 lives in `heaps.rs` (placed buffers), which 1.8.3/1.8.4 did not touch.
- Legacy aliasing / UAV barriers keep the layer's own texture until the list is reset (df5c08d): the same fix as the fork's larp f93a07e9 port, which is gone (below).
- Launcher: Tools > Prepare shaders and the frame generation warning on 8 GB cards (2d0e8db), choices that cannot be saved are said (fb79427): all three in the cockpit. The supporters' list (55d9530, deb4c00) is not taken.

## What 1.8.2 brought
- `CLANCY_ALIAS_INIT` **on by default** (upstream 6944a2d / 848fdc1, `crates/clancy-gpu/src/poolheap.rs`): each texture placed in the alias pool's heap is initialised before its first use. Upstream's fix for device losses in the first frames in the world on 8 GB cards, which is the hang seen with 2.0.0. `CLANCY_ALIAS_INIT=0` turns it off; nothing in the fork sets it.
- Pooled heap growth retried after a transient out-of-memory error (upstream 02fa805, larp #4620), on by default: the same fix as the fork's `CLANCY_FORK_HEAP_RETRY`, which is now a no-op (below).
- `clancy tdr` (Windows' GPU timeout), object detail distance held through the session, `CLANCY_RECORD_PRIORITY` (on), the larp #2004 / #4927 RT guards the fork had ported itself, and the launcher's Game options, Mods, saves import and END GAME (in the cockpit: [docs/LAUNCHER_UPSTREAM.md](docs/LAUNCHER_UPSTREAM.md)).

## Switches

The launcher clears the `CLANCY_*` variables it does not set itself. Put the switches either in `bin\clancy-fork.env`, one `NAME=value` per line, or in the launcher's `extra` field.

| Change | Variable(s) | Default | Status | Launcher (Performance > Experimental) | Code |
|---|---|---|---|---|---|
| Fork variables file | `bin\clancy-fork.env` (only `CLANCY_FORK_*` and `CLANCY_AB`; never overrides a variable that is already set) | read if present | tested | file | `apps/clancy/src/fork_env.rs`, `main.rs` |
| VRAM governor for 8 GB cards | `CLANCY_FORK_VRAM=1` (+ `_MARGIN_MB`, `_HYST_MB`, `_FLOOR_MB`, `_POOL_STEP_MB`, `_MAX_DROP`, `_UP_S`, `_DOWN_S`, `_LOG_S`) | — | **no-op** since 2.5.0: Clancy 1.9.0's streaming pressure and elastic pool do it (the log says so once if set); tested on 1.7.1, did **not** get under budget | - (a note) | `crates/clancy-gpu/src/forkvram.rs`, `pager.rs`, `cardmem.rs`, `mips.rs`, `host.rs` |
| VRAM freer: residency priorities by use | `CLANCY_FORK_LIBERADOR=1` (+ `_COLD_S`, `_MIN_S`, `_MARGIN_MB`, `_HYST_MB`, `_CALM_S`, `_BATCH`, `_HOT`, `_SHED`, `_LOG_S`) | off | **experimental**: solo alcanza texturas committed (74 texturas, 50 MB de ~1050 MB de exceso, MEDIDO) ([docs/FORK_LIBERADOR.md](docs/FORK_LIBERADOR.md)) | - | `forkfree.rs` |
| RT index/position bounds (larp #2004) | `CLANCY_FORK_RT_BOUNDS=0` hands the decode limits nothing reaches (A/B only) | **on** (= upstream 1.8, which has the same fix, 62310c1) | upstream's | - | `rt.rs` |
| BVH prebuild guard (larp #4927) | none | always on | upstream's since 1.8 (683c31f); the fork's copy is gone | - | `bvh.rs` |
| Legacy barrier keeps its resources alive (larp f93a07e9) | none | always on | upstream's since 1.8.4 (df5c08d); the fork's copy is gone | - | `list.rs` (upstream's) |
| Far-first texture pressure (larp #5690) | `CLANCY_FORK_PRESSURE`, `CLANCY_FORK_PRESSURE_MAX` | — | **no-op** since 2.5.0: upstream's own since 1.9.0, on by default under 10 GB (`CLANCY_STREAM_PRESSURE=0/1`) | - (a note) | upstream's `cardmem.rs`, `pager.rs`, `frame.rs`, `hooks.rs` |
| Heap creation retry (larp #4620) | `CLANCY_FORK_HEAP_RETRY` | — | **no-op** since 2.1.0: upstream 02fa805 does it, always | - | `heaps.rs` (upstream's) |
| RT structures in heaps of their own | `CLANCY_FORK_HEAP_SPLIT=1` (+ `CLANCY_FORK_HEAP_LONG_MB`) | off | **not recommended** (above, MEDIDO) | - | `heaps.rs` (`Kind::CardLong`), `rt.rs` |
| Small title copies in PC memory | `CLANCY_FORK_COPIES_PC=1` (+ `_MAX_KB`, `_HYST_MB`, `_CALM_S`) | off | **not recommended** (above, MEDIDO) | - | `shadow.rs`, `copyheaps.rs` |
| Shader host-table read hoisting | `CLANCY_FORK_SHADER_OPT=1` (+ `CLANCY_FORK_SHADER_STATS`, `_DUMP`, `_DEBUG`) | off (upstream DXIL) | untested in game | yes | `crates/clancy-shader` |
| Opt-in hand-written shader replacements (`shaders/replace-fork`, compiled into `bin\shader-replace-fork`) | `CLANCY_FORK_REPLACE=all` or `=<hash>[,<hash>…]` (+ `CLANCY_FORK_REPLACE_DIR`) | off (the layer's replacements only) | untested in game; DXIL compiled and validated by dxc in CI | yes | `crates/clancy-gpu/src/shader_replace.rs` (`fork_merge`), `apps/clancy/build.rs`, [docs/LEAD_SHADERS.md](docs/LEAD_SHADERS.md) |
| A/B sides and process CPU | `CLANCY_AB=…`, `CLANCY_FORK_AB_NOOP` | off | unit tests | - | `apps/clancy/src/ab.rs` |
| FSR/DLSS frame generation pacing | `CLANCY_FORK_FG_PACE=1` | off | untested (does nothing with XeSS FG) | yes | `forkfgpace.rs`, `dlssfg.rs` |
| Swap chain at the monitor's size | `CLANCY_FORK_SWAP_NATIVE=1` | off | untested (Clancy's `screen_size=on` already does this) | yes | `forkswap.rs`, `host.rs` |
| Tearing with an oversized swap chain | `CLANCY_FORK_TEARING=1` | off | untested | yes | `forkswap.rs`, `host.rs` |
| Tiles heaps' residency priority (geometry, RT) | `CLANCY_FORK_TILES_PRIO=low\|normal\|elevated\|high` | low (upstream's) | untested (CI, unit tests) ([docs/LEAD_VRAM.md](docs/LEAD_VRAM.md)) | yes | `heaps.rs`, `forkstream.rs` |
| Cold streamed-texture heaps lowered over budget | `CLANCY_FORK_STREAM_COLD=1` (+ `_COLD_S`, `_MIN_S`, `_MARGIN_MB`, `_CALM_S`, `_LOG_S`) | off | untested (CI, unit tests) ([docs/LEAD_VRAM.md](docs/LEAD_VRAM.md)) | yes | `forkstream.rs`, `texheap.rs`, `d3d12ma/shim.cpp`, `resource.rs`, `host.rs` |
| Long session probe: a line a minute (world ms per 1000 draws, dispatches, barriers, RT, the card's clock, temperature and power, the process's commit and handles) | `CLANCY_FORK_SESSION_PROBE=1` | off | untested (CI, unit tests) ([docs/LEAD_SESION.md](docs/LEAD_SESION.md)); changes nothing drawn | yes | `forksesion.rs`, `host.rs`, `list.rs`, `queue.rs`, `rt.rs`, `overlay/sensors.rs` |
| Frame cap in pauses (after 5 s of frames under 500 draws) | `CLANCY_FORK_PAUSE_CAP=<fps>` (10..240; 0 off) | off | untested (CI, unit tests); **read once when the game starts** (a change takes effect at the next PLAY) | yes (0/30/45/60) | `forksesion.rs`, `host.rs` |
| H1 telemetry on the probe line: title-memory copies by place (card/PC), MB asked a frame from PC copies, `may_place` refusals, windows left in the PC (`MAPPED[2]`), VidMM's process figures (local/non-local use, budget, demoted; per-segment committed and evictions; adapter paging) | inside `CLANCY_FORK_SESSION_PROBE=1` | off (with the probe) | untested (CI, unit tests) ([docs/H1.md](docs/H1.md)); changes nothing drawn | (the probe's row) | `forkh1.rs`, `forksesion.rs`, `shadow.rs` |
| Share of the budget copies of title memory may take on the card | `CLANCY_FORK_PLACE_LIMIT=80\|target\|off` | 80 (upstream's) | untested (CI, unit tests) ([docs/H1.md](docs/H1.md)) | yes (80/target/off) | `forkh1.rs`, `cardmem.rs` (`may_place`) |
| Promotion of windows asked every frame from the PC's memory to the card's | `CLANCY_FORK_PROMOTE=1` (+ `_FRAMES` 30, `_MBPS` 32) | off | untested (CI, unit tests) ([docs/H1.md](docs/H1.md)); windows outside buffers only | yes | `forkh1.rs`, `shadow.rs` (`fork_promote`, `window_mapped_for`) |
| Card heaps of placed buffers not zeroed | `CLANCY_FORK_HEAP_NOT_ZEROED=1` | off | untested (CI); falls back to zeroed heaps if the runtime refuses the flag ([docs/H1.md](docs/H1.md)) | yes | `heaps.rs`, `forkh1.rs` |
| CPU/GPU overlap (leapfrog 1) | `CLANCY_FORK_OVERLAP=1`, `CLANCY_FORK_OVERLAP_MAX=1..64` (2) | **off** | **experimental** | yes | `forkoverlap.rs`, `fence.rs`, `queue.rs`, `host.rs` |

Measuring (no switch; [docs/LEAD_MEDICION.md](docs/LEAD_MEDICION.md)): the cockpit's profiles Fluido / Equilibrado / Calidad and the 10-minute benchmark (`CLANCY_INPUT_SCRIPT`), the normalised indicators (`lastrun.rs`), `tools\leapfrog_analisis.py`, `tools\sesion_larga.py` and `perf\ranking.bat` in the zip: tested only by their unit tests (CI). The launcher's "Full test game" button writes the switches of [docs/PLAN_PRUEBA_2.3.0.md](docs/PLAN_PRUEBA_2.3.0.md) and puts the file of before back.

## Rebase onto 1.9.0 (2.5.0, branch `v2-190`)
The 42 commits of `v2-h1` (`git log --reverse 895eea6..origin/v2-h1 --no-merges`) cherry-picked in order on `v1.9.0`; the five version commits kept only their docs (VERSION, the workspace and `Cargo.lock` stay 1.9.0's until the 2.5.0 commit; 2.0.0's had nothing else and was skipped). Upstream first, the fork behind its flags:
- `cardmem.rs` / `pager.rs` (governor commit): upstream's elastic budget and `lowered_category` kept; the fork's `ORIG_CATS` read beside it, its category scaling through `lowered_category`.
- `cardmem.rs`, `pager.rs`, `frame.rs`, `apps/clancy/src/hooks.rs` (far texture pressure commit): 1.9.0 has the same pressure (ported from the same larp idea, on by default under 10 GB): upstream's files taken whole, `CLANCY_FORK_PRESSURE` / `_MAX` documented no-ops. Then a commit of its own makes `CLANCY_FORK_VRAM` a no-op (`forkvram.rs` `params`: it only logs that it does nothing); the `fork vram2:` line, the liberador and the VRAM lead hang from the same tick and go on.
- `heaps.rs` (Fase 2): upstream's quiet sweeps (`let_go_quiet_spares`) and small-card heap size kept; the fork's per-heap `size`, `Kind::CardLong` (now also in the quiet sweeps and `spare_may_go`) and best fit behind `CLANCY_FORK_HEAP_SPLIT`. Merged by git and checked: `CLANCY_FORK_HEAP_NOT_ZEROED`, the tiles' priority of the VRAM lead.
- `texheap.rs` (VRAM lead): 1.9.0 has a `heap_of` of its own (the heap's number, for the compaction); the fork's (the heap object, for `CLANCY_FORK_STREAM_COLD`) is `fork_heap_object`. Upstream compaction moves textures between heaps: STREAM_COLD stays off.
- `lib.rs`, `build.yml`, `play.rs`: both sides kept (modules; medicion's Python test before the diag job; 1.9.0's native keys beside the benchmark's extra variables).
- Launcher: 1.9.0's `ui/mod.rs` and page files not built; the cockpit's `ui.rs` kept, 1.9.0's logic modules taken, its additions drawn in `ui/upstream19.rs` (docs/LAUNCHER_UPSTREAM.md). `es.txt`: 1.9.0's with the fork's voseo back and 1.9.0's new lines in voseo. Removed: supporters (`donors*`), `release-discord.yml`, `tools/release_discord.py`.
- Bug fixed on the way: the cockpit's 8 GB profiles wrote `stream_budget=2500` (2800 in Calidad), worse than upstream's automatic one (3000 MB, elastic); they take the automatic one now, and only Fluido changes the output resolution (to 1080p, said in its name and note).

## H1 (2.4.0, branch `v2-h1`)
`v2-lead-int` plus the H1 lead ([docs/H1.md](docs/H1.md)): telemetry of where copies of title memory live and of what VidMM does with the process's memory (on the probe line), and three A/B switches (`CLANCY_FORK_PLACE_LIMIT`, `CLANCY_FORK_PROMOTE`, `CLANCY_FORK_HEAP_NOT_ZEROED`), all as upstream by default. `tools\sesion_larga.py` reads the new fields (its section 5). `VERSION`, the workspace, `Cargo.lock` and `LAUNCHER_VERSION` at 2.4.0. Nothing of it has been run in the game.

## The four leads merged (2.3.0, branch `v2-lead-int`)
`v2-184` plus, merged in this order (merge commits, no squash): `v2-lead-medicion` (27a2c02), `v2-lead-sesion` (5be1fb1), `v2-lead-vram` (db4ebf7), `v2-lead-shaders` (782ac9f). Conflicts and how they were settled (everything of each lead kept):
- `crates/clancy-gpu/src/lib.rs` (vram after sesion): both new modules declared, `mod forksesion;` then `mod forkstream;`.
- `.github/workflows/build.yml` (shaders after medicion): the job `windows` keeps medicion's Python test step at its end and shaders' check of `bin\shader-replace-fork`; shaders' `windows-diag` job (build with `--features clancy/diagnostics`, its own `-diag` zip and artefact) follows it.
- Merged by git without conflict but checked: `host.rs` (sesion's two hooks, vram's one line), `resource.rs` (vram), `tools/leapfrog/package.ps1` (medicion's `tools\` folder and shaders' `bin\shader-replace-fork` + `perf\`), FORK.md (vram's and shaders' rows).
- Added on the integration: `tools\sesion_larga.py` in the zip's `tools\`; the launcher's rows for the six new switches and the "Full test game" button (`apps/clancy-launcher/src/fork.rs`, `ui/sheets.rs`, `ui/look.rs`, `texts/fork-*.txt`); `VERSION`, the workspace, `Cargo.lock` and `LAUNCHER_VERSION` at 2.3.0.

## Rebase onto 1.8.4 (2.2.0)
The 23 commits of `v2-182` cherry-picked in order on `v1.8.4`, plus one launcher commit and the version/docs commit. Conflicts and how they were settled (upstream first, the fork behind its flags):
- `list.rs` (larp fixes commit): upstream's `host_barrier` (df5c08d) already keeps an aliasing or UAV barrier's own texture (and a depth texture's colour twin) until the list is reset. Upstream's code taken whole; the fork's `resolve_legacy_barrier` / `LegacyBarrierHost` and their tests dropped. The commit keeps only the `rt.rs` bounds.
- Version files (2.0.0 commit): upstream 1.8.4's lock and manifest, the workspace crates set to the fork's version (now 2.2.0).
- Launcher `ui.rs` / `main.rs` (cockpit commit): the cockpit's files kept; 1.8.4's `fb79427` ported into them (`save_choices`, PLAY saying the settings files it could not write); `mod donors` not built. `es.txt` (installer commit): 1.8.4's new lines in voseo.
- `resource.rs` (liberador commits): upstream's `HostTexture::pooled` (524e4fe) beside the fork's `fork_used` / `fork_prio` / `fork_candidate`; a candidate is still a committed read-only texture (`forkfree::texture_kind == Committed`, which excludes pooled and reserved ones).
- `heaps.rs` (Fase 2): applied without conflicts; upstream's allocator work of 1.8.3/1.8.4 is in D3D12MA (textures), not in `heaps.rs`. Reviewed: `Kind::CardLong` heaps (32 MB by default, never below the largest piece `MOST` = 32 MB, so a piece always fits a new heap), best fit only with `CLANCY_FORK_HEAP_SPLIT=1`, the three card kinds in the idle-spare trim and the release accounting by each heap's own size; with the switch off the code paths are upstream's (one card kind, first fit).
- `shadow.rs` / `copyheaps.rs` (`CLANCY_FORK_COPIES_PC`): applied without conflicts on top of 270aaa6 (`CLANCY_COPY_SLAB`) and cfb21b3.
- Launcher additions (new commit): Prepare shaders in Rendimiento > Memoria y mantenimiento, the 8 GB frame generation note on the cockpit (opens Ajustes > Fluidez) and in Ajustes; the supporters' ticker, its job and scripts removed. Details: [docs/LAUNCHER_UPSTREAM.md](docs/LAUNCHER_UPSTREAM.md).

## Rebase onto 1.8.2 (2.1.0)
Conflicts and how they were settled (upstream first, the fork behind its flags):
- `rt.rs`: 1.8 has larp #2004 itself (decode bounded, NaN/Inf positions dropped). Upstream's code kept; the fork's `fork_rt_bounds()` only swaps the limits handed to the shader when `CLANCY_FORK_RT_BOUNDS=0`. `bvh.rs`: identical to upstream's port, nothing of the fork's left.
- `heaps.rs` (pressure/heap retry commit): upstream's `HeapCreation` (cooldown after E_OUTOFMEMORY, one retry at a time) taken whole; the fork's `refused`/`retry_at` and `fork_heap_retry()` dropped. `CLANCY_FORK_HEAP_RETRY` is a documented no-op, gone from the launcher's switches.
- `heaps.rs` (Fase 2): `Kind::CardLong`, best fit and the spare trim kept on top of upstream's `HeapCreation` (six pools instead of five).
- `dlssfg.rs`: 1.8 counts only the presents the swap chain took (`presented()` returns whether it did); the fork's FG pacing timing call goes after it.
- Version files (`VERSION`, `Cargo.toml`, `Cargo.lock`): upstream's lock taken, the workspace crates set to the fork's version.
- Launcher (`ui.rs`, `main.rs`, `paths.rs`, `services.rs`, `Cargo.toml`, texts): the cockpit kept; 1.8's page code dropped and its logic drawn in the cockpit (`ui/upstream18.rs`); the tasks' result type is the fork's `Done` (`Done::Lines` for upstream's cache move and OptiScaler); `es.txt` / `locales/es.json` are 1.8's with the fork's voseo where the line had not changed upstream. Details: [docs/LAUNCHER_UPSTREAM.md](docs/LAUNCHER_UPSTREAM.md).

## Each change

### VRAM governor (`CLANCY_FORK_VRAM=1`): no-op since 2.5.0
From 2.5.0 the switch does nothing (Clancy 1.9.0's streaming pressure and elastic pool budget work from the same figures; two loops on one budget would fight). What it did, up to 2.4.0:
Every "card memory" line (~5 s), the governor sets its target to the DXGI budget − 300 MB. While use is over the target, it steps down one level every 10 s or more. Each level does the following: streamed textures go one more level below the title's choice (up to 3), the title's pool and its 10 category budgets shrink by 250 MB (never below 2300 MB), and no mips are kept. It steps back up after 30 s under target − 250 MB, and the wait doubles if it bounces. It never calls Evict or MakeResident itself. Log lines: `fork vram: …`.
Measured on the 8 GB RX 6600: card memory still sits **~660 MB over the budget**. Most of the use is outside the title's pool. Clancy's own pools take ~5.6 GB, and the driver plus swap chain plus FG take ~1.8 GB. The governor can only take a few hundred MB from the pool.

### larp fixes: `rt.rs`, `bvh.rs`, `list.rs`
- `rt.rs` (larp c5f9a1d1, #2004): the packed index decode is bounded to the vertex count and the index buffer's length. Positions with |x| > 1e10 become NaN, which drops that triangle. This guards against out-of-range reads while bottom-level structures are built.
- `bvh.rs` (larp de4ae5b4, #4927): the prebuild hook no longer transmutes 0 when the import is not bound, and an empty buffer reserves nothing.
- `list.rs` (larp f93a07e9): a legacy barrier keeps its depth twin or own texture held in the host list until the list is reset, so there is no barrier on a freed resource. From 2.2.0 this is upstream's own code (Clancy 1.8.4, df5c08d) and the fork's copy is gone.
- Rebase onto 1.7.5: `rt.rs` conflicted with 1.7.5's opacity micromaps (`omm_geoms`, a sixth field in `geometry()`'s result). Resolved by keeping both: OMM as upstream has it, plus the index buffer's byte count in `decodes`.

### Texture pressure and heap retry
- `CLANCY_FORK_PRESSURE=1` (up to 2.4.0; a no-op since 2.5.0, Clancy 1.9.0 has it on by default under 10 GB): while the title's pool refuses requests, streamed textures are thinned by distance band, far ones first, up to `CLANCY_FORK_PRESSURE_MAX` levels. Log: `fork pressure: …`, and the `fork vram` line shows the pressure.
- `CLANCY_FORK_HEAP_RETRY=1` (2.0.0 only): when creating a heap failed with E_OUTOFMEMORY, creation was tried again after 1000 ms. Clancy 1.8 does the same on its own (02fa805), so from 2.1.0 the variable does nothing.

### Frame generation pacing and swap chain
- `CLANCY_FORK_FG_PACE=1` (FSR/DLSS FG through Clancy's pacer only; XeSS FG paces itself): a moving average of 1/4, a finer timer for the last part of the wait, a generated picture is not shown right before the real one, and dropped pictures are counted. Log: `fork fg pace`. **Note:** 1.7.5 adds its own even pacing for AMD FG (`CLANCY_EVEN_PACING`, on by default). How the two interact has not been looked at. Leave `FG_PACE` off.
- `CLANCY_FORK_SWAP_NATIVE=1`: uses the monitor's size when the planes are larger and of the same shape (only without `CLANCY_DISPLAY_SIZE`). `CLANCY_FORK_TEARING=1`: allows tearing even with an oversized swap chain (risk: "No Signal" on Alt+Enter with DSC). Log: `fork swap`.
- Rebase onto 1.7.5: `dlssfg.rs` and `host.rs` conflicted with 1.7.5's V-Sync (`Present(present_interval(), …)`). Resolved by keeping upstream's interval and adding the fork's timing calls after it.

### CPU/GPU overlap (`CLANCY_FORK_OVERLAP=1`), experimental
This is leapfrog 1's change. For a fence the title signals on its direct queue every frame, the title is shown at most `CLANCY_FORK_OVERLAP_MAX` (default 2) signals ahead of the card, and only within the frame the card is running. While a fence is taken, the copy queue waits for the other host queues. On leapfrog 1 (larp-amd) it was on by default: about 18 → 21 fps there. On Clancy 1.7.1, a session with it on ended in **device removed** (11/12, 18:30, page fault, no DRED). That is why leapfrog 2 ships it **off**, and the log says `CLANCY_FORK_OVERLAP off (experimental …)`. If you try it and the game crashes, set `CLANCY_FORK_OVERLAP_MAX=1` or turn it off.

## Version and updates
- `VERSION`, the workspace version and the launcher's `LAUNCHER_VERSION` are `2.5.0` (base Clancy 1.9.0; 2.4.0 H1, 2.3.0 the four leads and 2.2.0 on 1.8.4, 2.1.0 on the 1.8.2 base, 2.0.0 on the 1.7.5 base). The update check in Clancy's launcher compares `VERSION` against the latest release by `vX.Y.Z` (`apps/clancy-launcher/src/update.rs`, `order_of`). Because 2.0.0 is above every 1.x, an upstream Clancy launcher placed in this folder will not offer Clancy 1.x over it. It would offer a future Clancy 2.x.
- Why a Clancy folder updated itself to 1.7.5: the launcher checks for updates on start (`update_check=on` by default; `ui.rs` `start_check`), shows the new version, and when the user accepts (or with `--update`), `install()` downloads `Clancy-<v>.zip`, checks its `.sha256`, and copies it over the folder. That overwrites `bin\clancy.exe`, `bin\shader-replace\` and the launcher; `data\`, `cache\`, `logs\`, `launcher.ini` and the DLLs are kept.
- The launcher looks for the fork's releases: `paths.rs` `REPO_URL` / `RELEASE_*` point to `Fedekkc/larp-leapfrog` and `update.rs` `Release::name()` is `larp-leapfrog-<v>.zip`. Releases are tagged `vX.Y.Z`, and the zip's `VERSION` must equal the tag without `v`. The chip by the name and About show the Clancy base (`paths::CLANCY_BASE`, 1.9.0) where the fork is installed.
- `CARGO_PKG_VERSION` also feeds the warm pipeline fingerprint (`pipeline/make.rs`), so the first run after the change retries guarded pipelines once.

## Credits
VIctory (Marvisak), larp (gamingwithhomie; larpcity/larp and its contributors, among them egemego, MrHumanRebel and cjt42554-crypto for the changes above), larp-amd (iceboerg00), Clancy (ka1qux), jaxe (MrEikka), Darner (tyr0nsur and contributors). Details in [NOTICE](NOTICE). The fork's changes were made with Claude Code.
