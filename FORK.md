# larp-leapfrog 2: what this fork changes

Base: Clancy **1.7.5** (`fa05f2f`, tag `v1.7.5` of https://github.com/ka1qux/clancy-larp, GPL-3.0-or-later). Every change was first written and tested on Clancy 1.7.1 (`27cfceb`) and then carried over to 1.7.5 commit by commit. Any file not named here is Clancy's file, unchanged.

Status words used below:
- **tested**: run in the game on the reference PC (Ryzen 7 9700X, RX 6600 8 GB, 32 GB, Windows 11, 2560x1440), on the 1.7.1 base.
- **untested**: compiled or parsed, with unit tests where noted, but never run in the game.
- **experimental**: tested, and found a problem. Off by default.

None of the 1.7.5 rebase has been compiled for Windows yet: the first `cargo build --locked --release` (see `tools/leapfrog/`) is the check.

## Switches

The launcher clears the `CLANCY_*` variables it does not set itself. Put the switches either in `bin\clancy-fork.env`, one `NAME=value` per line, or in the launcher's `extra` field.

| Change | Variable(s) | Default | Status | Code |
|---|---|---|---|---|
| Fork variables file | `bin\clancy-fork.env` (only `CLANCY_FORK_*`; never overrides a variable that is already set) | read if present | tested | `apps/clancy/src/fork_env.rs`, `main.rs` |
| VRAM governor for 8 GB cards | `CLANCY_FORK_VRAM=1` | off | tested: does **not** get under budget (below) | `crates/clancy-gpu/src/forkvram.rs`, `pager.rs`, `cardmem.rs`, `mips.rs`, `host.rs` |
| RT index/position bounds (larp #2004) | `CLANCY_FORK_RT_BOUNDS=0` turns it off | **on** | untested in game | `rt.rs` |
| BVH prebuild guard (larp #4927) | none | always on | untested in game | `bvh.rs` |
| Legacy barrier keeps its resources alive (larp f93a07e9) | none | always on | untested in game | `list.rs` |
| Far-first texture pressure (larp #5690) | `CLANCY_FORK_PRESSURE=1`, `CLANCY_FORK_PRESSURE_MAX=1..4` (4) | off | untested (unit tests 6/6) | `cardmem.rs`, `pager.rs`, `frame.rs`, `apps/clancy/src/hooks.rs` |
| Heap creation retry (idea of larp #4620) | `CLANCY_FORK_HEAP_RETRY=1` | off | untested | `heaps.rs` |
| FSR/DLSS frame generation pacing | `CLANCY_FORK_FG_PACE=1` | off | untested (does nothing with XeSS FG) | `forkfgpace.rs`, `dlssfg.rs` |
| Swap chain at the monitor's size | `CLANCY_FORK_SWAP_NATIVE=1` | off | untested (Clancy's `screen_size=on` already does this) | `forkswap.rs`, `host.rs` |
| Tearing with an oversized swap chain | `CLANCY_FORK_TEARING=1` | off | untested | `forkswap.rs`, `host.rs` |
| CPU/GPU overlap (leapfrog 1) | `CLANCY_FORK_OVERLAP=1`, `CLANCY_FORK_OVERLAP_MAX=1..64` (2) | **off** | **experimental** | `forkoverlap.rs`, `fence.rs`, `queue.rs`, `host.rs` |

## Each change

### VRAM governor (`CLANCY_FORK_VRAM=1`)
Every "card memory" line (~5 s), the governor sets its target to the DXGI budget − 300 MB. While use is over the target, it steps down one level every 10 s or more. Each level does the following: streamed textures go one more level below the title's choice (up to 3), the title's pool and its 10 category budgets shrink by 250 MB (never below 2300 MB), and no mips are kept. It steps back up after 30 s under target − 250 MB, and the wait doubles if it bounces. It never calls Evict or MakeResident itself. Log lines: `fork vram: …`.
Measured on the 8 GB RX 6600: card memory still sits **~660 MB over the budget**. Most of the use is outside the title's pool. Clancy's own pools take ~5.6 GB, and the driver plus swap chain plus FG take ~1.8 GB. The governor can only take a few hundred MB from the pool.

### larp fixes: `rt.rs`, `bvh.rs`, `list.rs`
- `rt.rs` (larp c5f9a1d1, #2004): the packed index decode is bounded to the vertex count and the index buffer's length. Positions with |x| > 1e10 become NaN, which drops that triangle. This guards against out-of-range reads while bottom-level structures are built.
- `bvh.rs` (larp de4ae5b4, #4927): the prebuild hook no longer transmutes 0 when the import is not bound, and an empty buffer reserves nothing.
- `list.rs` (larp f93a07e9): a legacy barrier keeps its depth twin or own texture held in the host list until the list is reset, so there is no barrier on a freed resource.
- Rebase onto 1.7.5: `rt.rs` conflicted with 1.7.5's opacity micromaps (`omm_geoms`, a sixth field in `geometry()`'s result). Resolved by keeping both: OMM as upstream has it, plus the index buffer's byte count in `decodes`.

### Texture pressure and heap retry
- `CLANCY_FORK_PRESSURE=1`: while the title's pool refuses requests, streamed textures are thinned by distance band, far ones first, up to `CLANCY_FORK_PRESSURE_MAX` levels. Log: `fork pressure: …`, and the `fork vram` line shows the pressure.
- `CLANCY_FORK_HEAP_RETRY=1`: when creating a heap fails with E_OUTOFMEMORY, the heap is no longer left marked as committed for good. Creation is tried again after 1000 ms. Log: `fork heaps: …`.

### Frame generation pacing and swap chain
- `CLANCY_FORK_FG_PACE=1` (FSR/DLSS FG through Clancy's pacer only; XeSS FG paces itself): a moving average of 1/4, a finer timer for the last part of the wait, a generated picture is not shown right before the real one, and dropped pictures are counted. Log: `fork fg pace`. **Note:** 1.7.5 adds its own even pacing for AMD FG (`CLANCY_EVEN_PACING`, on by default). How the two interact has not been looked at. Leave `FG_PACE` off.
- `CLANCY_FORK_SWAP_NATIVE=1`: uses the monitor's size when the planes are larger and of the same shape (only without `CLANCY_DISPLAY_SIZE`). `CLANCY_FORK_TEARING=1`: allows tearing even with an oversized swap chain (risk: "No Signal" on Alt+Enter with DSC). Log: `fork swap`.
- Rebase onto 1.7.5: `dlssfg.rs` and `host.rs` conflicted with 1.7.5's V-Sync (`Present(present_interval(), …)`). Resolved by keeping upstream's interval and adding the fork's timing calls after it.

### CPU/GPU overlap (`CLANCY_FORK_OVERLAP=1`), experimental
This is leapfrog 1's change. For a fence the title signals on its direct queue every frame, the title is shown at most `CLANCY_FORK_OVERLAP_MAX` (default 2) signals ahead of the card, and only within the frame the card is running. While a fence is taken, the copy queue waits for the other host queues. On leapfrog 1 (larp-amd) it was on by default: about 18 → 21 fps there. On Clancy 1.7.1, a session with it on ended in **device removed** (11/12, 18:30, page fault, no DRED). That is why leapfrog 2 ships it **off**, and the log says `CLANCY_FORK_OVERLAP off (experimental …)`. If you try it and the game crashes, set `CLANCY_FORK_OVERLAP_MAX=1` or turn it off.

## Version and updates
- `VERSION` and the workspace version are `2.0.0`. The update check in Clancy's launcher compares `VERSION` against the latest release by `vX.Y.Z` (`apps/clancy-launcher/src/update.rs`, `order_of`). Because 2.0.0 is above every 1.x, an upstream Clancy launcher placed in this folder will not offer Clancy 1.x over it. It would offer a future Clancy 2.x.
- Why a Clancy folder updated itself to 1.7.5: the launcher checks for updates on start (`update_check=on` by default; `ui.rs` `start_check`), shows the new version, and when the user accepts (or with `--update`), `install()` downloads `Clancy-<v>.zip`, checks its `.sha256`, and copies it over the folder. That overwrites `bin\clancy.exe`, `bin\shader-replace\` and the launcher; `data\`, `cache\`, `logs\`, `launcher.ini` and the DLLs are kept.
- **Still to change in the launcher (its own commit):** `paths.rs` `REPO_URL` / `RELEASE_*` should point to `Fedekkc/larp-leapfrog`, and `update.rs` `Release::name()` should become `larp-leapfrog-<v>.zip`. Releases have to be tagged `vX.Y.Z` (`v2.0.0`), and the zip's `VERSION` must equal the tag without `v`. Also `LAUNCHER_EXE`, if the launcher is renamed.
- `CARGO_PKG_VERSION` also feeds the warm pipeline fingerprint (`pipeline/make.rs`), so the first run after the change retries guarded pipelines once.

## Credits
VIctory (Marvisak), larp (gamingwithhomie; larpcity/larp and its contributors, among them egemego, MrHumanRebel and cjt42554-crypto for the changes above), larp-amd (iceboerg00), Clancy (ka1qux), jaxe (MrEikka), Darner (tyr0nsur and contributors). Details in [NOTICE](NOTICE). The fork's changes were made with Claude Code.
