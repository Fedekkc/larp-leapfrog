# larp-leapfrog 2.8.1 (on Clancy 1.9.9) — not published

- **`CLANCY_SLAB_REUSE` off by default again on every card** (as upstream; `1` turns it on). 2.8.0
  turned it on for AMD cards under 10 GB; the first 2.8.0 session on an RX 6600 8 GB (1440p, no
  frame generation) ended ten minutes into the world in a device removal (DEVICE_HUNG 0x887A0006,
  page fault at `0x5668ea000`, every stopped list at its BEGIN_COMMAND_LIST, op 46). DRED named
  no allocation alive or freed there, so the fault is not placed; of 2.8.0's defaults this one is
  the only one that changes when card memory lists name is let go or placed again, and the copies'
  pool was no smaller with it (636-732 MB). `CLANCY_SPILL_GUARD` stays on for AMD under 10 GB (it
  let go of no heap in that session).
- **Device-removed reports place a fault in the layer's own memory**: the reserved buffer alive
  that holds the address (ray tracing's structures or positions, streamed geometry) and its chunk's
  state (mapped, idle, taken, or with no memory), the heap of copies placed again that holds it,
  and the last 4096 ranges the layer let go (chunks mapped to NULL, reserved buffers ended, heaps of
  copies placed again), with how long before (`crate::forkvamap`).
