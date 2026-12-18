# larp-leapfrog 2.8.0 (draft, not published)

**leapfrog 2.8 is leapfrog 2.7.1 moved onto Clancy 1.9.9, with the AMD/RDNA2 stability fixes of 1.9.1-1.9.9 on, two bugs of the fork fixed and the telemetry the next stage needs.** Where upstream does what the fork did, upstream's code is kept. Only one behaviour changes by default beyond upstream: the tiles heaps (streamed geometry, ray tracing's structures) are born HIGH instead of LOW. Detail: docs/ETAPA1.md (Spanish).

## Download
`larp-leapfrog-2.8.0.zip` and `larp-leapfrog-2.8.0.zip.sha256`, laid out as a Clancy release. `larp-leapfrog-2.8.0-diag.zip` (built with `--features clancy/diagnostics`) is only for one run of per-program GPU times.

## What is new
- **Base Clancy 1.9.9** (from 1.9.0): on AMD cards what is let go waits for the lists live then (58d6dbf, the page faults in freed heaps of #704 and #1215, one at 312 minutes); streamed geometry's refills wait for the graphics and compute queues (763caa3f); the title's watchdog fed while the card waits (a3179326, 04ad9857); the elastic pool's rise kept out of the loan's repayment (3944eff); refusal streaks yield (920c68e); lists' card buffers kept for the next list (a471ce0); alias-pool heaps evicted once unread (e288abe, 0a6ac69); ray tracing updates reuse their decoded indices and two compaction fixes (b581230, e71ee54, fc2425f); empty texture heaps kept under a ceiling (c3da8591). FSR 4 is the default on RX 6000 again (`CLANCY_FSR_VERSION=3` for FSR 3.1, which upstream says uses less memory).
- **On for AMD cards under 10 GB** (off upstream): `CLANCY_SLAB_REUSE` (owned copies placed in ranges freed by others; the copies pool grew 672 -> 979 MB at 1440p with its live bytes flat) and `CLANCY_SPILL_GUARD` (empty card heaps let go once the use stands past the budget). `0` turns either off. Upstream's pool of three fifths (~4000 MB on 8 GB) stays off: the automatic pool stays 3000 MB.
- **Tiles heaps HIGH by default** (`CLANCY_FORK_TILES_PRIO=low` for upstream's LOW): they were the only LOW objects on the card, the first VidMM demoted, in whole heaps, and they are read every frame. The shader-visible descriptor heap is never touched.
- **Elastic pool held by the asked bytes**: it rises only while the card's use plus what VidMM demoted stays 300 MB under the budget (`CLANCY_FORK_ELASTIC_ASKED=0` for upstream's rise).
- **Fixes**: `clancy_d3d12ma_heap_of` read the texture's piece as a D3D12MA allocation (undefined behaviour with `CLANCY_FORK_STREAM_COLD=1`); residency priorities put committed UAVs at 0x90000000, under D3D12's own default for them (HIGH | size/10 MB): both high tiers are now D3D12's default with the size tie-break (`CLANCY_FORK_RESIDENCY_TIEBREAK=0` for upstream's values); a change of a fork switch no longer throws away the warm pipeline manifest (shader switches still do).
- **Telemetry** (`CLANCY_FORK_SESSION_PROBE=1`): a `mem28:` part a minute (geometry pieces vs chunks held and the 64K-4M chunk calculator, ray tracing by kind, the layer's heaps by kind, copies pool vs live, held for lists, the elastic budget), VidMM's demoted and evicted bytes by priority class, and one-time lines of the card's use around the FSR context, XeSS FG's swap chain (and its own heaps' sizes) and the first ray tracing. `tools\sesion_larga.py` reads them (sections 8, 9, 9b).

## Upgrading
If your `bin\clancy-fork.env` says `CLANCY_FORK_TILES_PRIO=low`, the tiles heaps stay LOW: delete the line or set `high`.

## Known issues
- Nothing of 2.8.0 has been run in the game yet: built and unit-tested on Windows CI only.
- The full retire hold (`CLANCY_RETIRE_HOLD=1`) stays off, as upstream left it (+170 MB at peaks, slowest 1 % ~7 ms slower on an RX 7800 XT held to 8 GB); the narrow hold of 58d6dbf is on on AMD.
- Launcher: 1.9.1-1.9.9's page work (Ko-fi, PS5 Pro profile, saves folder choice, the END GAME window) lives in upstream's pages, which the cockpit replaces; not taken.

## Credits
VIctory (Marvisak) · larp (gamingwithhomie / larpcity and contributors) · larp-amd (iceboerg00) · Clancy (ka1qux) · jaxe (MrEikka) · Darner (tyr0nsur and contributors). GPL-3.0-or-later; sources at https://github.com/Fedekkc/larp-leapfrog.
