# larp-leapfrog 2

**larp-leapfrog 2.7.1 is [Clancy](https://github.com/ka1qux/clancy-larp) 1.9.0 with a few switches for 8 GB AMD cards, and a launcher of its own.** Clancy is a layer that runs an Xbox Series title natively on Windows from files you supply. Each change made here is listed in [FORK.md](FORK.md), with the variable that turns it on and whether it has been tested. Clancy's own README follows below, unchanged.

> **This repository contains no game files, code or assets.** You need your own copy of the game. The project is not affiliated with or endorsed by the game's developer or publisher, or by Clancy's authors.

**Where it comes from:** [VIctory](https://github.com/Marvisak/VIctory) (Marvisak) → [larp](https://github.com/gamingwithhomie/larp) (gamingwithhomie, now [larpcity/larp](https://github.com/larpcity/larp)) → [larp-amd](https://github.com/iceboerg00/larp-amd) (iceboerg00) → [Clancy](https://github.com/ka1qux/clancy-larp) (ka1qux), which also carries [jaxe](https://github.com/MrEikka/jaxe) (MrEikka, XeSS frame generation) and [Darner](https://github.com/tyr0nsur/Darner) (tyr0nsur and contributors). All of them are GPL-3.0-or-later or GPL-3.0, and so is this repository. The full list is in [NOTICE](NOTICE).

**Branches:** `main` is leapfrog 2, on Clancy. [`v1`](https://github.com/Fedekkc/larp-leapfrog/tree/v1) is leapfrog 1: larp-amd 4.6.1 plus CPU/GPU overlap, released as `amd-4.6.1-leapfrog.1`.

## Install

1. Download `larp-leapfrog-2.7.1.zip` and its `.sha256` from [Releases](https://github.com/Fedekkc/larp-leapfrog/releases). Check the hash: in PowerShell, `Get-FileHash larp-leapfrog-2.7.1.zip` must print the same value as the `.sha256` file.
2. Unzip it into a **new** folder. It has the same layout as a Clancy release (launcher, `bin\clancy.exe`, `bin\shader-replace\`, …). Don't unzip it over a Clancy folder you want to keep: Clancy's launcher can update that folder and replace `bin\clancy.exe`.
3. From there, follow Clancy's steps ([Install and play](#install-and-play)). On first open, the launcher downloads DirectX 12 (Agility SDK) and FSR from Microsoft and AMD. None of those files ship in the zip. On NVIDIA cards, also run `nvidia-shader-heap.cmd`. Then pick the game folder and press PLAY.
4. Saves: copy your `data\` folder from the Clancy folder (Clancy keeps saves there).

With no `CLANCY_FORK_*` variable set, this build behaves as Clancy 1.9.0 (its streaming pressure and texture heap compaction on by default under 10 GB included; the fork's VRAM governor and far texture pressure are no-ops since 2.5.0, see [FORK.md](FORK.md)). To turn a switch on, put a `CLANCY_FORK_*=…` line in `bin\clancy-fork.env`, or add it to the launcher's `extra` field.

## leapfrog 1 → leapfrog 2 (one PC, measured)

PC: Ryzen 7 9700X, Radeon RX 6600 8 GB, 32 GB RAM, Windows 11, 2560x1440 monitor. These numbers come from play sessions in the open world on that PC. leapfrog 2 was measured on its Clancy **1.7.1** base. On 2.1.0 (base 1.8.2), `CLANCY_FORK_COPIES_PC` + `CLANCY_FORK_HEAP_SPLIT` + the liberador gave 15–19 fps against 22–23 for plain Clancy 1.8.2 in comparable scenes (FORK.md: not recommended). The 1.8.4 base of 2.2.0-2.4.0 and the 1.9.0 base of 2.5.0 have not been measured with the fork yet (plain Clancy 1.9.0 was played on that PC: docs/H1.md, section 5).

| | leapfrog 1 (larp-amd 4.6.1) | leapfrog 2 (Clancy base) |
|---|---|---|
| Render resolution / output | 1920x1080 | 2560x1440 (1.8x the pixels) |
| Upscaler | FSR, balanced | FSR, performance |
| Frame generation | FSR FG 2x, uneven: 35–48 % of shown pictures came less than 8 ms after the previous one | XeSS FG 2x, even: ~35–40 pictures/s, frame-to-frame change median ~1 ms |
| Real frames in the world | ~21 fps | ~18–20 fps |
| CPU/GPU overlap | on (the reason for leapfrog 1) | **off**, experimental (`CLANCY_FORK_OVERLAP=1`) |

What you gain: 1.8x the pixels on screen and even frame pacing. Real fps are about the same as before, while each frame covers almost twice the pixels.

What is still open:
- **The overlap from leapfrog 1 is off in leapfrog 2.** In one session with it on, Clancy lost the device (11/12, 18:30, a page fault). It is kept as an experimental switch until that is understood.
- **The VRAM governor (`CLANCY_FORK_VRAM=1`) did not bring use under the DXGI budget on 8 GB.** It stays about 660 MB over. Most of the memory belongs to Clancy and the driver, not to the title's pool (see FORK.md).

---

# Clancy

**A compatibility layer that runs an Xbox Series title natively on Windows,
from files you supply.** The title's own x86-64 code runs directly on your CPU;
its system calls are answered by the layer, and its Direct3D 12.X command
streams and shaders are translated to ordinary Direct3D 12 on your graphics
card. Where the code came from is in [NOTICE](NOTICE).

> 🇧🇷 **[Guia em português (instalar e jogar)](README.pt-BR.md)**

> **Discord:** [discord.gg/CTUvmvEMRu](https://discord.gg/CTUvmvEMRu): help, news and the
> community, in English and Portuguese. Support Clancy: [livepix.gg/ka1qux](https://livepix.gg/ka1qux).

> **This repository contains no game files, code or assets.** You need your
> own copy of the game. The project is not affiliated with or endorsed by the
> game's developer or publisher.

> [!IMPORTANT]
> **NVIDIA cards (GeForce RTX): one required step, once.** In the Clancy
> folder, right-click **`nvidia-shader-heap.cmd`** > **Run as administrator**.
> Without it the NVIDIA driver keeps only 512 MB for the game's shaders, and the
> game **closes after a while with "Device Lost" / `0x887A0005`**. It takes a
> second and changes only the setting for `clancy.exe`. Details in
> [Step 4](#step-4---nvidia-cards-only-raise-the-drivers-shader-heap).

<p align="center">
  <img src="docs/images/launcher-en-1.png" width="49%" alt="The launcher: Home">
  <img src="docs/images/launcher-en-2.png" width="49%" alt="The launcher: Graphics, with the profiles">
</p>

## Contents

- [What it does](#what-it-does)
- [Requirements](#requirements)
- [Install and play](#install-and-play)
- [What is clancy.exe?](#what-is-clancyexe)
- [The launcher](#the-launcher)
- [In the game](#in-the-game)
- [Picture quality](#picture-quality)
- [Memory](#memory)
- [Frame time: what this version changes](#frame-time-what-this-version-changes)
- [Measuring performance](#measuring-performance)
- [How it works](#how-it-works)
- [Building from source](#building-from-source)
- [Running without the launcher](#running-without-the-launcher)
- [Troubleshooting](#troubleshooting)
- [Documentation](#documentation)
- [Apoie / Support](#apoie--support)

## What it does

| Feature | What it means |
|---|---|
| **Native code** | The title's executable is mapped and run in-process; there is no CPU emulation. |
| **Graphics** | Xbox D3D12.X command streams and GFX10 shaders become host D3D12 and DXIL, with a persistent shader and pipeline cache. Hardware ray tracing included. |
| **Any modern GPU** | Uses the capabilities the card reports at run time (wave size, tiers, heaps), not a vendor list. |
| **Upscaling** | FSR 3.1 / FSR 4 (as anti-aliasing at native resolution, or upscaling), DLSS where available, and frame generation. |
| **Picture at your screen's size** | The picture is made at the monitor's resolution instead of the console's 4K, so 1440p and 1080p screens get a sharp image. |
| **Input** | Mouse and keyboard with a 1:1 mouse camera, Xbox pads, DualSense / DualShock 4 with adaptive triggers and lightbar. |
| **Display** | HDR10 (Rec.2100 PQ) or SDR, borderless or windowed, a 30/40/60 fps cap, the Series X or Series S console profile. |
| **Tools** | An in-game settings menu (F10), a performance panel (F9), per-frame metrics to CSV, log bundles for bug reports. |

## Requirements

| Part | Minimum | Tested on |
|---|---|---|
| Windows | 10 or 11, x64 | Windows 11 |
| CPU | 64-bit x86 (the release build targets plain x86-64) | Intel Core i5-13600KF |
| Graphics | DirectX 12 Ultimate (mesh shaders, DXR 1.1 ray tracing, enhanced barriers): AMD Radeon RX 6000 or newer, NVIDIA GeForce RTX 20 or newer, Intel Arc; 8 GB of memory or more. NVIDIA GeForce GTX cards (all of them, GTX 16 included) are not supported. Older cards (RX 400/500/5000) cannot run the game | AMD Radeon RX 7800 XT, 16 GB |
| Memory | 32 GB recommended, and RAM and page file together at least 40 GB (the process commits 24-30 GB in a long session; since 1.7.3 the launcher does not start the game with less, and shows how to set the page file, with the sizes to type) | 32 GB |
| Disk | Room for the game plus ~2 GB of shader cache | NVMe SSD, 512 GB (game and cache on the same drive) |
| Game | Your own copy of the Xbox Series title (the folder with `game_scarlett_master.exe`) | As the minimum |

Third-party DLLs are not in this repository or in the release zip;
the launcher (`Clancy Launcher.exe`) fetches them from Microsoft, AMD and (on
NVIDIA cards) NVIDIA for you at its first open
([Install and play](#install-and-play)):

| Folder | What | Where from |
|---|---|---|
| `bin\D3D12\` | `D3D12Core.dll`, `d3d12SDKLayers.dll` (Agility SDK 1.620.2), **required** | [`Microsoft.Direct3D.D3D12` on nuget.org](https://www.nuget.org/packages/Microsoft.Direct3D.D3D12/1.620.2), `build/native/bin/x64` |
| `bin\fsr\` | AMD FidelityFX DLLs (`amd_fidelityfx_loader_dx12.dll` and the others), optional | [FidelityFX SDK, `signedbin`](https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/tree/main/Kits/FidelityFX/signedbin) |
| `bin\dlss\` | NVIDIA DLSS 310.9.16 (`nvngx_dlss.dll`, `nvngx_dlssg.dll`, `nvngx_dlssd.dll`), optional, NVIDIA RTX cards only | [NVIDIA/DLSS on GitHub](https://github.com/NVIDIA/DLSS/tree/v310.9.16/lib/Windows_x86_64/rel) |

Without the FSR DLLs the game's own anti-aliasing is used; without the DLSS
DLLs a DLSS choice falls back to the same FSR mode.

## Install and play

No programming, no building: about 10 minutes of your time, plus one longer
wait the first time the game starts.

**Before you start, you need:**
- Windows 10 or 11 (64-bit) and a **DirectX 12 Ultimate** graphics card with 8 GB or more:
  AMD RX 6000 or newer, NVIDIA RTX 20 or newer, or Intel Arc. NVIDIA GeForce GTX cards
  (GTX 16 included) are not supported. Older cards (RX 400/500/5000) cannot run the game:
  it uses mesh shaders.
- **Your own copy of the game**: the folder that has `game_scarlett_master.exe`
  in it. Clancy does not include the game.
- About 3 GB free on the disk where you put Clancy (it keeps a shader cache
  there).

### Step 1 - Download Clancy

Open [Releases](https://github.com/ka1qux/clancy-larp/releases/latest) and
download the file **`Clancy-<version>.zip`** (under *Assets*).

### Step 2 - Extract it

Right-click the zip > **Extract All...** and pick a folder of its own, for
example **`D:\Clancy`**.

> Avoid `Program Files` and the *Downloads* folder's zip view: Clancy writes
> its saves, settings and cache next to itself, so it needs a normal folder.

### Step 3 - Open Clancy Launcher and let it fetch the DirectX and FSR files

Inside the folder, double-click **`Clancy Launcher.exe`**. The first time, it
asks to download these files straight from their makers, and checks that each
file is the genuine one (its digital signature and its fingerprint):

| What | From | Needed? |
|---|---|---|
| DirectX 12 Agility SDK | Microsoft (nuget.org) | **Yes** |
| AMD FSR (sharper picture) | AMD (GitHub) | Recommended |
| NVIDIA DLSS (NVIDIA RTX cards only; skipped on other cards) | NVIDIA (GitHub) | Recommended on RTX |

Answer **Yes**: the download runs inside the window and it tells you when it
is done (about 120 MB, 240 MB on an NVIDIA card, only once). The *Get it* buttons on the **Status** panel
fetch a file again one at a time.

### Step 4 - NVIDIA cards only: raise the driver's shader heap

> [!WARNING]
> **Do not skip this on an NVIDIA card.** It is a common cause of crashes
> on NVIDIA ("Device Lost", `0x887A0005`, "the GPU will not respond to more
> commands").

1. Open the Clancy folder.
2. Right-click **`nvidia-shader-heap.cmd`** > **Run as administrator**, and
   answer **Yes** to Windows' question.
3. The window shows the driver's new setting (2048 MiB); press any key to close it.

It raises the NVIDIA driver's shader heap for `clancy.exe` from 512 MB to
2048 MB (only for `clancy.exe`; other games are not touched). You do it once;
do it again if the game starts closing with "Device Lost" after a driver
update. The launcher also reminds you when it opens if it is not done yet.

AMD and Intel cards skip this step.

### Step 5 - Choose the game

In the Clancy Launcher window (`Clancy Launcher.exe`; `Clancy.cmd` opens it
too):

1. On the **Home** page, press **Browse...** and select the folder of your
   copy of the game (the one with `game_scarlett_master.exe`).
2. Look at the **Status** panel: every line should have a **green dot**. A
   *Get it* button next to a red line installs what is missing. A graphics
   card that cannot run the game (no mesh shaders) is said there too.
3. Pick the launcher's language on the **Support** page if you like.

### Step 6 - Play

Press the big **PLAY** button.

**The first time takes a while** (10 to 30 minutes): Clancy prepares every
shader of the game for your graphics card. A counter at the top of the game
window shows the progress, and the game waits at its first screen until it
reaches 100%. **This happens only once**: next time the game starts in
seconds.

### If Windows shows a blue warning

*"Windows protected your PC"* can appear the first time, because Clancy is a
free project without a paid code-signing certificate. Click **More info** >
**Run anyway**. Everything in the zip is built from the code in this
repository.

### Good to know

- **Recommended settings** (Home page): the launcher reads the graphics card's
  memory, the screen, the RAM and the processor and suggests the output
  resolution, the upscaler mode and its sharpening, the frame-rate cap, the
  texture detail, the pedestrian and traffic density and motion blur off (and,
  on cards of 12 GB or more, anisotropic filtering 16x and, on AMD's, the
  sharper distant textures); nothing changes unless you accept. A new
  folder asks once, at its first open. **Graphics > Profile** sets the whole
  picture at once (*Light*, *Balanced*, *High*), listing every change first.
- **F10** in the game opens Clancy's menu (picture, controls, frame rate);
  **F9** shows the performance panel: the frame rate, the size the game
  renders at and the output's, the upscaler and the game's and the PC's RAM;
  the full one also the CPU's and the graphics card's load and clocks, the
  card's temperature, fan and power draw (as far as the driver reports them)
  and the video memory.
- The upscaler and its mode chosen in F10 take effect at the next start:
  changing them while playing crashed the game. The game's own graphics
  options in F10 (global illumination, reflections, mirrors...) are still
  untested: changing them while playing
  can spoil the picture or the frame rate; restart the game after one.
- Your saves stay in the Clancy folder (`data\`). **Updates:** the launcher
  looks for a newer release when it opens; *Support > This launcher* downloads it,
  checks its SHA-256 and installs it over the folder (saves, settings, cache
  and the DLLs stay). Releases are numbered (`v1.1.0`, ...); the version is in
  the window's header and in `VERSION`. (From v1.0.0, the first release,
  extract the new zip over the old folder once.)
- Something wrong? On the **Support** page, *Logs for a bug report* > **Make zip**, and attach
  it to an [issue](https://github.com/ka1qux/clancy-larp/issues). The same page shows the
  game's last crash with what to try for its kind.

## What is clancy.exe?

`clancy.exe` (in `bin\`) is the compatibility layer itself: a Windows program
that loads the game's own executable and runs it, answering its calls to the
Xbox system and turning its graphics into Direct3D 12. You do not open it
yourself: **`Clancy Launcher.exe` is the launcher, and PLAY starts `clancy.exe`
with your choices.** Opened by itself (a double-click) it only prints its
command-line help and closes. It comes ready in the release zip, or is built
from this repository ([Building from source](#building-from-source));
`clancy.exe run <game folder>\game_scarlett_master.exe --execute` starts the
game without the launcher ([Running without the launcher](#running-without-the-launcher)).

## The launcher

`Clancy Launcher.exe` (a native Windows program, no script) opens a dark window in eleven
languages with five pages in the side bar (`Ctrl+1` to `Ctrl+5`) and **PLAY** at the bottom of
every page. Settings are rows with a line of help; numbers (field of view, scales, distances,
density) are sliders, two or three choices a segmented control. The window scales sharply at
125-200 % Windows scaling and opens on the page used last; its choices are kept in
`launcher.ini` beside it. Those the in-game F10 menu also has are written into the game's own
settings files, so F10 can still change them while playing; the rest are passed as `CLANCY_*`
variables.

| Page | What is in it |
|---|---|
| **Home** | The game folder, the recommended settings for this PC (graphics card, screen, RAM and processor), Series X or S, the language of the layer's menus, button icons, skipping the intro, and a status panel that checks the layer, the Agility SDK, FSR, DLSS, the graphics card and the shader cache, with a *Get it* next to whatever is missing. *Prepare shaders* compiles ahead the shaders earlier games used. |
| **Graphics** | Profiles (*Light*, *Balanced*, *High*, *For this PC*); window and monitor, render resolution, frame-rate cap, V-Sync, HDR10, exposure; the upscaler (FSR or DLSS, native to performance), the FSR and DLSS versions (DLSS 310.9.16, 310.5.3 or the lighter 3.7.20), sharpening, frame generation; texture detail and streaming budget; render, grass and texture distance; pedestrian and traffic density; and the game's own F10 options in tabs (best left at the game's values). |
| **Controls** | Input (auto / mouse and keyboard / pad), first-person view, mouse sensitivity and inverted Y, DualSense triggers, other pads through SDL3. The game's own control options of F10. With the native keyboard and mouse mod on, a key editor: click a key and press the new one. |
| **Mods** | OptiScaler for frame generation on RTX 20 and 30 cards, the optional native keyboard and mouse controls (truekeys; with it the game does not switch to a controller), and the `mods` folders with each mod's switch. |
| **Support** | The launcher's language, the last crash with what to try, the logs and saves folders, a logs zip for a bug report, the shader cache (this version and old drivers or cards, the driver's own cache, cleaning), the GPU timeout, updates, the supporters, and the advanced options (diagnostics, audio, ray tracing, pipelines, processor priority, extra `CLANCY_*` variables). |

<details>
<summary>The other pages</summary>

<p align="center">
  <img src="docs/images/launcher-en-3.png" width="49%" alt="Graphics: upscaling and card memory">
  <img src="docs/images/launcher-en-4.png" width="49%" alt="Controls">
  <img src="docs/images/launcher-en-5.png" width="49%" alt="Mods">
  <img src="docs/images/launcher-en-6.png" width="49%" alt="Support: updates and the advanced options">
</p>
<p align="center">
  <img src="docs/images/launcher-pt-1.png" width="49%" alt="Em português: início">
  <img src="docs/images/launcher-pt-2.png" width="49%" alt="Em português: gráficos">
</p>
</details>

Run from a clone of this repository, the launcher uses
`target\release\clancy.exe` and keeps saves, cache and logs in `target\play`.
`Clancy Launcher.exe --dry-run` (from a command prompt) prints the game's settings,
the variables and the command PLAY would start, without starting it.

## In the game

| Key | What it does |
|---|---|
| `F10` | The layer's settings menu: frame-rate cap, upscaler, frame generation, HDR, HUD, controls and more, most of them live |
| `F9` | Performance panel: a small one, the full one (frame times, memory, card, ray tracing), off |
| `F6` | Let the mouse go / take it back (mouse camera) |
| `[` `]` | Mouse sensitivity down / up |
| `F7` | First-person view on / off |
| `Alt+Enter` | Borderless window / windowed |

The full keyboard and mouse layout, the vehicle options, `controls.ini` and
the PlayStation pad options are in
[docs/controls-and-input.md](docs/controls-and-input.md).

## Picture quality

The rule of the project is **no loss of picture quality**: the reference is
the game as it looks on the console. Nothing lowers render-target resolution
or precision, skips high-resolution mips, or drops lighting, shadow,
reflection or post-processing passes.

- **At the size of the screen.** The console makes its picture at 3840x2160.
  With *Picture at the size of the screen* on, the back buffer is your
  monitor's size, so a 1440p screen does not get a 4K image scaled down by the
  window system.
- **FSR native.** With the FidelityFX DLLs, FSR runs at the output
  resolution as the anti-aliasing (no upscaling): sharper than the title's
  TAA in motion, at some cost in frame time. FSR 4 is used where the card
  supports it, FSR 3.1 elsewhere.
- **One anti-aliasing at a time.** While FSR, DLSS or DittoSR runs, the
  title takes its FidelityFX path, where its own TAA pass does not run, so
  the picture is not smoothed twice.
- **Upscaling** (FSR quality / balanced / performance) renders below the
  output size for more frames per second.
- **SDR or HDR10.** The F10 menu's *Output* row picks SDR (gamma 2.4) or HDR10
  (Rec.2100 PQ, with HDR on in Windows), at the next start. The *Gamma* row
  shows the gamma itself (1.60 to 3.20, 2.40 by default). In HDR10 the
  interface's brightness is `CLANCY_HDR_PAPER_WHITE` (150 nits by default).

## Memory

The layer keeps the title's memory in a few pools on the card. On a 16 GB
card, idle, it looks like this:

![Card memory by pool](docs/images/vram-pools.svg)

Part of each heap is space reserved but not in use. Putting tiled resources
in heaps of their own and using 32 MB texture heaps (the defaults) cut that
by about half a gigabyte on a drive through the city:

![Card memory held free in the heaps](docs/images/heap-free.svg)

Use over a drive stays under the budget Windows gives the process:

![Card memory during a drive](docs/images/drive-memory.svg)

For cards of 8-10 GB, *Texture detail* one or two levels down and a lower
*Streaming budget* (Quality tab) take memory off. The charts are made from
the layer's own metrics (`CLANCY_METRICS`, below).

## Frame time: what this version changes

Each change below has a `CLANCY_*` variable, so it can be turned off for a
comparison. None of them changes the picture. Measured on an Intel Core
i5-13600KF with an AMD Radeon RX 7800 XT and 32 GB, the first two minutes in
the world, two runs of each version in turn (A/B/B/A), 1.7.0 against 1.7.1:

| Variable | Default | What it does |
|---|---|---|
| `CLANCY_BUFOBJ_MAPPED` | on (`0` off) | The copies of the game's buffers live in card memory the processor writes directly (Resizable BAR) when the game writes them, instead of going through the copy queue before each submission; without Resizable BAR the old way is kept |
| `CLANCY_ZERO_LOOPS` | on (`0` off) | On processors without the console's `clzero` instruction (Intel), the game's memory-clearing loops run as ordinary code of the layer's, instead of one trapped exception each (about 30,000 a second) |

| Output | Average fps | Median frame | Slowest 1% of frames (P99) |
|---|---|---|---|
| 1280x720, drawn at 640x360 (FSR Performance) | 38.4 to 43.3 (+13 %) | 24.7 to 23.0 ms (-7 %) | 40.7 to 30.3 ms (-26 %) |
| 1280x720 | 38.0 to 42.3 (+11 %) | 25.2 to 23.3 ms (-7 %) | 41.2 to 30.1 ms (-27 %) |
| 2560x1440 | 29.1 to 29.5 (the card is the limit) | 34.2 to 33.8 ms | 43.4 to 36.4 ms (-16 %) |

The gain is on the processor's side: where the card is the limit (2560x1440
on that card) it shows as fewer slow frames rather than a higher average; at
a lower resolution, or with a slower processor, as more frames a second.

## Measuring performance

`CLANCY_METRICS=<file.csv>` (the *Record frame times and memory* box on the
Support page, under Advanced) writes one line per frame:

| Columns | What they hold |
|---|---|
| `frame_ms`, `draws` | frame time and draw count |
| `ram_commit_mb`, `ram_working_set_mb` | process memory |
| `vram_used_mb`, `vram_budget_mb`, `shared_used_mb` | card memory and the budget the system gives |
| `card_*_mb` | the layer's pools: textures, copies, streamed, geometry, ray tracing, bindings, free space held in the heaps |

It is in every build, release included. Other switches for
measuring: `CLANCY_PERF_OVERLAY=1` (the F9 panel from the start),
`CLANCY_CARD_TIMES=1` (graphics-queue time per program),
`CLANCY_FRAME_RATE` (the cap). See
[docs/environment-variables.md](docs/environment-variables.md).

## How it works

```mermaid
flowchart LR
    exe["Game executable<br/>(x86-64, your copy)"] --> loader["clancy-loader<br/>maps and runs the image natively"]
    loader --> hle["clancy-hle<br/>the Xbox system API:<br/>files, memory, input, audio, display"]
    loader --> gpu["clancy-gpu<br/>D3D12.X command streams<br/>to host D3D12"]
    gpu --> shader["clancy-shader<br/>DXBC/DXIL + GFX10<br/>to host DXIL"]
    shader --> cache[("Shader and<br/>pipeline cache")]
    gpu --> d3d["Direct3D 12<br/>(Agility SDK)"]
    d3d --> fsr["FSR / DLSS<br/>frame generation"]
    fsr --> screen["Your screen"]
    hle --> win["Windows"]
```

| Crate | Role |
|---|---|
| `apps/clancy` | Command-line front end: `run`, `inspect`, `census`, shader tools, `zip-logs` |
| `clancy-loader` | Runs the title's original x86-64 image natively inside the process |
| `clancy-hle` | The Xbox system API surface the title imports |
| `clancy-gpu` | D3D12.X command streams and GPU memory, translated onto host D3D12 |
| `clancy-shader` | Xbox shader containers (DXBC/DXIL + precompiled GFX10) to host shaders |
| `clancy-pipeline` | Offline conversion of game data into host formats, with a content-addressed cache |
| `clancy-formats` | Texture layouts, compressed textures, audio codecs |
| `clancy-game` | What is specific to the title: containers, build identities, patches |
| `clancy-pe` | Read-only analysis of PE32+ images and import libraries |
| `clancy-core` | Paths, logging, the guard that keeps game data out of the source tree |
| `clancy-tracy` | Tracy profiler zones (only with the `tracy` feature) |

## Building from source

Windows 10/11 x64, the Rust toolchain named in `rust-toolchain.toml`, Visual
Studio 2022 C++ build tools and a Windows SDK (its `dxc.exe` compiles the
replacement shaders).

```powershell
cargo build --locked --release -p clancy
```

Beside `target\release\clancy.exe` the program needs `D3D12\` with the Agility
SDK DLLs: the launcher (`cargo build --release -p clancy-launcher`, then
`target\release\clancy-launcher.exe`) offers to put them (and FSR's) in
`target\release` when run from a clone. The replacement shaders are
compiled by the build into `target\shader-replace`; `CLANCY_SHADER_REPLACE`
names that folder when the program runs elsewhere. `tools\package.ps1 -Out
<folder>` copies the layer, the replacement shaders and the launcher (as `Clancy Launcher.exe`)
into a folder ready to play (what the release zip holds).

Tests and lints:

```powershell
cargo test --workspace
cargo clippy --workspace --all-targets
```

## Running without the launcher

```powershell
$env:CLANCY_DATA_DIR  = '<folder for saves and settings>'
$env:CLANCY_CACHE_DIR = '<folder for the shader cache>'
$env:CLANCY_DISPLAY_SIZE = 'host'          # picture at the screen's size
clancy.exe run '<game folder>\game_scarlett_master.exe' --execute --console series-x
```

Useful options: `--console series-s`, `--stream-budget <MB>`. Every switch is
in [docs/environment-variables.md](docs/environment-variables.md); the batch
files in [docs/launchers](docs/launchers) are ready-made examples.

## Troubleshooting

| Problem | What to do |
|---|---|
| The first start takes long | It is compiling every shader once; watch the counter. Later starts are quick. |
| "No device" / closes at once | `bin\D3D12\D3D12Core.dll` is missing (the launcher's Game tab shows it): press *Get it* on the launcher's Status panel. |
| NVIDIA: "Device Lost" / 0x887A0005 after a while | The driver's shader heap is at its default 512 MB. Right-click **`nvidia-shader-heap.cmd`** in the Clancy folder > **Run as administrator**: it sets 2048 MB for `clancy.exe` only (a driver profile named "Clancy (shader heap)"). Once is enough. |
| Soft picture on a 1440p or 1080p screen | Turn on *Picture at the size of the screen*; use FSR native if you have the DLLs. |
| Hitches the first time a place is seen | New pipelines are being made; they are cached for the next time, and those drawn in earlier sessions are kept in memory once made (`CLANCY_KEEP_DRAWN_PIPELINES`, on). *Make every known pipeline at the start* trades a longer start and more memory for fewer hitches. |
| A PlayStation pad does nothing | Close Steam and DS4Windows, which take the pad. |
| Out of card memory on an 8-10 GB card | Texture detail one level down and a lower streaming budget. |
| Something broke | Support page > *Logs for a bug report* > **Make zip** (your Windows user name is taken out) and open an issue with it. |

## Documentation

- [docs/environment-variables.md](docs/environment-variables.md): every `CLANCY_*` switch
- [docs/controls-and-input.md](docs/controls-and-input.md): keyboard, mouse, pads, mods
- [docs/controls.example.ini](docs/controls.example.ini): a commented `controls.ini`
- [NOTICE](NOTICE): where the code came from, and the licences

## Apoie / Support

Clancy is free and open source. If you want to support development: https://ko-fi.com/ka1qux

Pix (Brasil): https://livepix.gg/ka1qux

O Clancy é gratuito e de código aberto. Se quiser apoiar o desenvolvimento: https://ko-fi.com/ka1qux
