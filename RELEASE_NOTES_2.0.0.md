# larp-leapfrog 2.0.0

**leapfrog 2 is Clancy 1.7.5 plus switches for 8 GB AMD cards.** It replaces leapfrog 1 (larp-amd 4.6.1 plus overlap, tag `amd-4.6.1-leapfrog.1`, now on branch `v1`).

## Download
`larp-leapfrog-2.0.0.zip` and `larp-leapfrog-2.0.0.zip.sha256`. The zip has the same layout as a Clancy release. Unzip it into a new folder and follow the README. No game files and no third-party DLLs are included: the launcher downloads DirectX 12 and FSR from Microsoft and AMD.

## v1 → v2 on one PC (Ryzen 7 9700X, RX 6600 8 GB, 32 GB, Windows 11, 2560x1440)
| | leapfrog 1 | leapfrog 2 |
|---|---|---|
| Resolution | 1920x1080 | 2560x1440 (1.8x the pixels) |
| Upscaler | FSR balanced | FSR performance |
| Frame generation | FSR FG 2x, uneven (35–48 % of pictures <8 ms after the previous one) | XeSS FG 2x, even (~35–40 pictures/s, frame-to-frame change median ~1 ms) |
| Real fps in the world | ~21 | ~18–20 |

These are measured in play on that PC. leapfrog 2 was measured on its Clancy 1.7.1 base; this release is built on 1.7.5 and has not been measured yet.

## What is in it (details and status in FORK.md)
- VRAM governor `CLANCY_FORK_VRAM=1` (off). Tested: on 8 GB it does **not** get under the budget (~660 MB over).
- larp fixes, on: RT index/position bounds (`CLANCY_FORK_RT_BOUNDS=0` to turn off), BVH prebuild guard, legacy barrier lifetime.
- Off and untested: far-first texture pressure (`CLANCY_FORK_PRESSURE=1`), heap retry (`CLANCY_FORK_HEAP_RETRY=1`), FSR/DLSS FG pacing (`CLANCY_FORK_FG_PACE=1`), swap chain at monitor size / tearing (`CLANCY_FORK_SWAP_NATIVE=1`, `CLANCY_FORK_TEARING=1`).
- **CPU/GPU overlap from leapfrog 1: off and experimental** (`CLANCY_FORK_OVERLAP=1`). On Clancy it caused a device removed (page fault).
- Switches go in `bin\clancy-fork.env` or the launcher's `extra` field.

## Known issues
- Over the VRAM budget on 8 GB cards, with or without the governor.
- Overlap: possible device removed.
- The changes were carried from Clancy 1.7.1 to 1.7.5 with two small conflicts (`rt.rs` with opacity micromaps; `dlssfg.rs`/`host.rs` with V-Sync). See FORK.md.

## Credits
VIctory (Marvisak) · larp (gamingwithhomie / larpcity and contributors) · larp-amd (iceboerg00) · Clancy (ka1qux) · jaxe (MrEikka) · Darner (tyr0nsur and contributors). GPL-3.0-or-later; sources at https://github.com/Fedekkc/larp-leapfrog.
