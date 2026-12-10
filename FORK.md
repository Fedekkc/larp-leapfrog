# larp-leapfrog

**larp-amd 4.6.1 with CPU/GPU frame overlap.** The title and the card leapfrog each other: the title starts its next frame while the card is still running the last one.

A small fork of [larp-amd](https://github.com/iceboerg00/larp-amd) **amd-4.6.1** (commit `42f2cf5`), itself a modified VIctory. It adds one change: the title may record its next frame while the card still runs the previous one.

This repository contains no game files, code or assets. You need a working larp-amd 4.6.1 install and your own copy of the game.

## What changes

In the original, the title's render thread ends each frame polling its fence's memory, and larp sets that fence only when every submission before it has landed on the card. CPU and GPU run one after the other.

In this fork, a fence the title signals on its direct queue in every frame is shown to the title **at most 2 signals ahead** of the card (`LARP_FORK_OVERLAP_MAX`, 1–64). The title starts recording while the card finishes. Two guards keep memory safe:

- Values are only shown ahead within the frame the card is running; a frame's values are never shown before the card finished the frame before it.
- While a fence is taken, every copy-queue submission (the title's graphics heap uploads) waits on the GPU for everything already sent to the graphics and compute queues. Without this, the copies overwrote constants and descriptors still in use and the device was removed (found while testing).

A list that waits on a fence's memory value that is being shown ahead waits for the real landing first.

Code: `crates/larp-gpu/src/forkoverlap.rs` (new), `fence.rs`, `queue.rs`, `host.rs`, `lib.rs`. Every other file is the upstream one.

## Switches

| Variable | Default | Effect |
|---|---|---|
| `LARP_FORK_OVERLAP` | on | `0` turns the fork's behaviour off (the original larp). |
| `LARP_FORK_OVERLAP_MAX` | `2` | Most signals shown ahead (1–64). 4 was tested without crashes and without a clear gain. |

The package's `bin\launch.ps1` clears every `LARP_*` variable before it starts larp, which is why the overlap is on by default here.

The log (`logs\play.log`) shows `fork: frame overlap on (v3 ...)` at start and a `fork overlap:` line after each frame-rate line (signals shown ahead, ms ahead of the card, fences taken).

## Measured (one PC, not a benchmark)

Ryzen 7 9700X, Radeon RX 6600 8 GB, Windows 11, 1080p output, FSR balanced, FSR frame generation 2x, same place in the world:

| Build | Title frames per second in the world (median) |
|---|---|
| larp-amd 4.6.1 | ~18 |
| This fork (max 2) | ~21 (+15–19 %) |

The title ran about 4.9 ms ahead of the card. Past that point this PC is limited by the CPU (title recording plus larp's own preparing), so raising the limit to 4 did not add much.

## Known issues

- One tester reported minor shadow/lighting glitches; it is not yet known whether the original build shows them too.
- Read-backs (occlusion, exposure) can reach the title a frame later than before.
- Only fences on the direct queue are taken; copy and compute queue fences are left alone.

If you see crashes or corruption, set `LARP_FORK_OVERLAP=0` (when starting `larp.exe` yourself) or put the original `larp.exe` back.

## Install

1. Back up `bin\larp.exe` of your larp-amd 4.6.1 install (for example as `bin\larp.release.exe`).
2. Copy `larp.exe` from the release zip (`larp-leapfrog-amd-4.6.1.zip`) over `bin\larp.exe`.
3. Start the game as usual.

To build it yourself: same requirements and command as upstream (`cargo build --release -p larp`, Rust 1.98.1 from `rust-toolchain.toml`, Visual Studio 2022 C++ Build Tools and the Windows SDK).

## License

GPL-3.0-or-later, like larp-amd and VIctory. All credit for everything else goes to the VIctory and larp authors and contributors. Not affiliated with or endorsed by the game's developer or publisher.
