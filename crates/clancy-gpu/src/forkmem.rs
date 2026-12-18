//! [fork 2.8.0] Etapa 1 (docs/ETAPA1.md): where the card's memory sits, in the session probe's
//! line (`crate::forksesion`, `CLANCY_FORK_SESSION_PROBE=1`) as one part that starts `mem28:`,
//! and three one-time lines of the card's use around what the run makes once and the layer does
//! not count (the upscaler's context, XeSS frame generation's swap chain, ray tracing's first
//! programs).
//!
//! The part, once a minute, all in MB:
//!
//! - `geometry`: the live pieces' bytes (`crate::pieces`) against the bytes of the chunks the
//!   pieces' reserved buffers hold (`crate::sparse`, class geometry), what the chunks hold past
//!   the pieces, the bytes made twice over live pieces since the start, and what the live pieces
//!   would hold on chunks of 64 KiB, 256 KiB, 1 MiB and 4 MiB.
//! - `rt`: top levels; prebuilt structures still compactable and the others; the title's own
//!   structures built updatable and static; the slabs and their leased bytes; the title's
//!   structure blocks; the positions' pool, its taken bytes and its chunks with memory; the
//!   structure blocks' chunks with memory; the kept decoded indices (buffers); the most scratch of
//!   one rehydrate call (`crate::rt::fork_mem`).
//! - `heaps`: the layer's heaps of placed buffers by kind (card, card tiles, card long): heaps,
//!   free, empty, largest free piece (`crate::heaps::fork_card_kinds`).
//! - `copies`: the copies pool on the card and in the PC (`crate::hostmem`); the owned copies'
//!   heaps kept and the copies alive in them, and their difference, what the heaps hold past
//!   their copies.
//! - `held for lists`: what was let go and waits for the lists live then (`crate::host`, the hold
//!   of 58d6dbf), now and its most.
//! - `elastic`: the streamed pool's elastic budget and the rises the asked bytes held
//!   (`crate::pager`, `CLANCY_FORK_ELASTIC_ASKED`).
//!
//! Cost: atomics, one pass over the live pieces and one over ray tracing's structures under their
//! locks, a minute; nothing while the probe is off.

/// MB of `b` bytes.
fn mb(b: u64) -> u64 {
    b >> 20
}

/// The probe's `mem28` part (starts with `; `).
pub(crate) fn probe_part() -> String {
    let live = crate::pieces::fork_live_bytes();
    let held = crate::sparse::fork_held(crate::sparse::Class::Geometry);
    let steps = crate::pieces::fork_on_steps();
    let rt = crate::rt::fork_mem();
    let (kinds, long_released) = crate::heaps::fork_card_kinds();
    let account = crate::hostmem::now();
    let copies = account.pools[crate::hostmem::Pool::Copies as usize];
    let (slab_live, slab_kept) = crate::ownedslab::fork_counts();
    let held_lists = crate::host::held_for_lists();
    let (elastic, elastic_held) = crate::pager::fork_elastic_state();
    let kind = |k: [u64; 4]| format!("{} heaps {} free {} empty largest free {}", k[0], mb(k[1]), k[2], mb(k[3]));
    format!(
        "; mem28: geometry: pieces live {} MB, chunks held {} MB (past the pieces {} MB), made over live pieces {} MB \
         since the start, on chunks of 64K {} 256K {} 1M {} 4M {} MB; rt: top levels {} MB, prebuilt compactable {} MB \
         other {} MB, title updatable {} MB static {} MB, slabs {} MB (leased {}), blocks {} MB, positions pool {} MB \
         (taken {}, with memory {}), structure chunks with memory {} MB, kept decoded indices {} MB ({} buffers), \
         scratch most {} MB; heaps: card {}; tiles {}; long {} (released {}); copies: pool card {} MB pc {} MB, owned \
         heaps kept {} MB alive {} MB (past the copies {} MB); held for lists {} objects {} MB (most {} MB); elastic \
         {} MB, rises held by the asked bytes {}",
        mb(live),
        mb(held),
        mb(held.saturating_sub(live)),
        mb(crate::pieces::fork_over_bytes()),
        mb(steps[0]),
        mb(steps[1]),
        mb(steps[2]),
        mb(steps[3]),
        mb(rt.top),
        mb(rt.prebuilt_compactable),
        mb(rt.prebuilt_other),
        mb(rt.updatable),
        mb(rt.fixed),
        mb(rt.slabs),
        mb(rt.slabs_leased),
        mb(rt.blocks),
        mb(rt.pool),
        mb(rt.pool_used),
        mb(crate::sparse::fork_held(crate::sparse::Class::Positions)),
        mb(crate::sparse::fork_held(crate::sparse::Class::Structures)),
        mb(rt.kept),
        rt.kept_buffers,
        mb(rt.scratch_most),
        kind(kinds[0]),
        kind(kinds[1]),
        kind(kinds[2]),
        long_released,
        mb(copies[crate::hostmem::Place::Card as usize]),
        mb(copies[crate::hostmem::Place::Pc as usize]),
        mb(slab_kept),
        mb(slab_live),
        mb(slab_kept.saturating_sub(slab_live)),
        held_lists[0],
        mb(held_lists[1]),
        mb(held_lists[2]),
        mb(elastic),
        elastic_held,
    )
}

/// The card's own memory in use now by DXGI's count (`None` before the host or without figures).
fn used_now() -> Option<u64> {
    crate::host::host_if_initialized()?.video_memory().map(|v| v[1])
}

/// [fork 2.8.0] Runs `make` (something made once that the layer's account does not count) and
/// says the card's use by DXGI's count before and after it, as `what`. The driver may place some
/// of it later (at the first use): a lower bound.
pub(crate) fn around<T>(what: &str, make: impl FnOnce() -> T) -> T {
    let before = used_now();
    let made = make();
    said(what, before, used_now());
    made
}

/// [fork 2.8.0] The line of [`around`], for a caller that read the use itself (`before`, `after`).
pub(crate) fn said(what: &str, before: Option<u64>, after: Option<u64>) {
    match (before, after) {
        (Some(b), Some(a)) => tracing::info!(
            "fork mem28: {what}: the card's own in use {} MB before, {} MB after ({:+} MB)",
            mb(b),
            mb(a),
            (a as i64 - b as i64) >> 20
        ),
        _ => tracing::info!("fork mem28: {what}: the card's use not known"),
    }
}
