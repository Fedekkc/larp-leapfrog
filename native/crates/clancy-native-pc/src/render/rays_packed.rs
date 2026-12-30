//! Structures of the game's files take as little memory as they can ([`Packing`]).
//!
//! A console reads them from the file as small as they get. Here they are built from their geometry, and a builder is given room for the worst case: on a
//! Radeon three times what is needed. The engine has those it makes itself made smaller, but knows nothing of these, so all of that stayed taken: some
//! 900 MiB where 330 do, on cards that have 6000 for everything.
//!
//! So the builder says how small one gets. Some frames later, when the card has surely said it, it is copied to a place of that size, at the other end of the
//! structures' addresses; and some frames after that, when the copy is surely there, instances are led to the copy and the first one's memory goes. The engine
//! goes on naming the first one's address, which stays its own until it gives it back: the program that looks instances up finds the copy in a list
//! ([`Rays::places`]). It is the same structure: what rays hit is the same. A structure of instances that was built before that names the first one still: its
//! memory stays until there is none so old (one from before may be shown for as long as a menu is open).
use std::collections::VecDeque;

use super::super::field::FRAMES;
use super::super::space::buffer_desc;
use super::*;

/// So many may wait for their sizes at a time. One that finds no place stays as it is.
const SLOTS: u32 = 8192;
/// Smaller ones are not worth it.
const LEAST: u64 = 16 << 10;
/// So much of the structures' addresses stays free of copies, for what the engine takes.
const FREE: u64 = 384 << 20;

/// `CLANCY_NATIVE_RAYS_PACK`: whether files' structures are made smaller. By itself on cards with little memory.
pub(super) fn wanted() -> bool {
    #[cfg(test)]
    if TEST_PACKS.get() {
        return true;
    }
    far::asked("CLANCY_NATIVE_RAYS_PACK", super::super::card::small())
}

#[cfg(test)]
thread_local! {
    /// Files' structures are made smaller for renderers made on this thread.
    pub(in crate::render) static TEST_PACKS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The copy of a structure: where, how long, and whether instances are led there.
#[derive(Clone, Copy, Debug)]
pub(super) struct Copy {
    at: u64,
    len: u64,
    pub(super) there: bool,
    /// The first one's memory was given back.
    alone: bool,
}

/// Something of a structure that is there some frames after `since`. (`born`: which one it was, as another may lie there by then.)
struct Coming {
    since: u64,
    at: u64,
    born: u64,
    slot: u32,
}

#[derive(Default)]
struct Waiting {
    free: Vec<u32>,
    sizes: VecDeque<Coming>,
    copies: VecDeque<Coming>,
    /// Led to their copies in that frame; the first ones' memory is still there.
    left: VecDeque<Coming>,
}

/// See the module.
pub(super) struct Packing {
    /// Where the card writes sizes, eight bytes each, and where the processor reads them.
    buffer: ID3D12Resource,
    cpu: usize,
    waiting: Mutex<Waiting>,
    made: AtomicU64,
    before: AtomicU64,
    after: AtomicU64,
}

impl Packing {
    pub(super) fn new(device: &ID3D12Device) -> Result<Packing, String> {
        let desc = buffer_desc(u64::from(SLOTS) * 8, D3D12_RESOURCE_FLAG_NONE);
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
        let (mut made, mut cpu) = (None::<ID3D12Resource>, std::ptr::null_mut());
        // SAFETY: a plain creation, mapped for good.
        unsafe {
            device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut made).map_err(err("room for structures' sizes"))?;
            let buffer = made.ok_or("no room for structures' sizes")?;
            buffer.Map(0, None, Some(&mut cpu)).map_err(err("structures' sizes"))?;
            let waiting = Mutex::new(Waiting { free: (0..SLOTS).collect(), ..Default::default() });
            Ok(Packing { buffer, cpu: cpu as usize, waiting, made: AtomicU64::new(0), before: AtomicU64::new(0), after: AtomicU64::new(0) })
        }
    }

    fn waiting(&self) -> MutexGuard<'_, Waiting> {
        self.waiting.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn size(&self, slot: u32) -> *mut u64 {
        (self.cpu + 8 * slot as usize) as *mut u64
    }

    fn line(&self) -> String {
        let n = |v: &AtomicU64| v.load(Relaxed);
        format!("; of files {} packed, {} MiB into {}, {} of them with the first one's memory still there", n(&self.made), n(&self.before) >> 20, n(&self.after) >> 20, self.waiting().left.len())
    }
}

impl Waiting {
    /// Those at the front that have waited long enough.
    fn due(of: &mut VecDeque<Coming>, now: u64) -> Vec<Coming> {
        let count = of.iter().take_while(|c| c.since + FRAMES <= now).count();
        of.drain(..count).collect()
    }
}

impl Rays {
    /// What a file's structure is built as: so that it can be made smaller, if it is worth it. (One that is brought up to date later stays where it is.)
    pub(in crate::render) fn of_a_file(&self, of: Inputs) -> Inputs {
        let may = self.packing.is_some() && of.kind != TOP && of.flags & (ALLOW_UPDATE | ALLOW_COMPACTION) == 0;
        Inputs { flags: of.flags | if may { ALLOW_COMPACTION } else { 0 }, ..of }
    }

    /// How big a file's structure gets, from the engine's description.
    ///
    /// # Safety
    /// As [`Self::sizes_of`].
    pub(crate) unsafe fn size_of_a_file(&self, description: usize) -> u64 {
        // SAFETY: the caller's.
        unsafe {
            let of = self.of_a_file(get::<Inputs>(description));
            if self.on { self.sizes(&of, &of.geometries())[0] } else { 0 }
        }
    }

    /// Whether the size a structure can be made smaller to is wanted of its build: of files' that are large enough.
    pub(in crate::render) fn wants_size(&self, of: &Inputs, room: u64) -> bool {
        self.packing.is_some() && of.kind != TOP && of.flags & ALLOW_COMPACTION != 0 && room >= LEAST
    }

    /// The build at `address` has just been recorded: where its size goes, in which buffer.
    pub(in crate::render) fn size_goes(&self, address: u64) -> Option<(&ID3D12Resource, u64)> {
        let p = self.packing.as_ref()?;
        let at = address.wrapping_sub(self.structures.va);
        let born = self.taken().get(&at)?.born;
        let mut w = p.waiting();
        let slot = w.free.pop()?;
        // SAFETY: a slot of ours, which no list writes to: it was free.
        unsafe { p.size(slot).write_volatile(0) };
        w.sizes.push_back(Coming { since: self.frame.load(Relaxed), at, born, slot });
        Some((&p.buffer, 8 * u64::from(slot)))
    }

    /// Structures to be copied now, from where and to where: their sizes are known.
    pub(in crate::render) fn to_be_packed(&self) -> Vec<[u64; 2]> {
        let Some(p) = &self.packing else { return Vec::new() };
        let now = self.frame.load(Relaxed);
        let due = Waiting::due(&mut p.waiting().sizes, now);
        if due.is_empty() {
            return Vec::new();
        }
        let mut copies = Vec::new();
        for c in due {
            // SAFETY: a slot of ours; the card is through with the list that wrote it.
            let size = unsafe { p.size(c.slot).read_volatile() };
            let mut taken = self.taken();
            let to = taken.get_mut(&c.at).filter(|t| t.born == c.born && t.copy.is_none() && size != 0 && size <= t.len / 4 * 3).and_then(|t| {
                let at = self.structures.take_behind(size, FREE)?;
                t.copy = Some(Copy { at, len: size, there: false, alone: false });
                Some(at)
            });
            drop(taken);
            let mut w = p.waiting();
            w.free.push(c.slot);
            if let Some(to) = to {
                w.copies.push_back(Coming { since: now, slot: 0, ..c });
                copies.push([c.at, to].map(|at| self.structures.va + at));
            }
        }
        copies
    }

    /// A frame ended: instances are led to copies that are there, and the memory of the first ones goes.
    pub(super) fn packed(&self, now: u64) {
        let Some(p) = &self.packing else { return };
        let due = Waiting::due(&mut p.waiting().copies, now);
        for c in due {
            let mut taken = self.taken();
            let Some(t) = taken.get_mut(&c.at).filter(|t| t.born == c.born) else { continue };
            let (Some(copy), Some(built)) = (&mut t.copy, &mut t.built) else { continue };
            (copy.there, built.small) = (true, true);
            self.led(c.at, copy.at);
            p.waiting().left.push_back(Coming { since: now, ..c });
            p.made.fetch_add(1, Relaxed);
            p.before.fetch_add(t.len, Relaxed);
            p.after.fetch_add(copy.len, Relaxed);
        }
        if p.waiting().left.is_empty() {
            return;
        }
        let mut taken = self.taken();
        let oldest = taken.values().filter(|t| t.top).map(|t| t.when).min().unwrap_or(now);
        let mut w = p.waiting();
        while w.left.front().is_some_and(|c| c.since <= oldest) {
            let c = w.left.pop_front().expect("just seen");
            if let Some(t) = taken.get_mut(&c.at).filter(|t| t.born == c.born)
                && let Some(copy) = &mut t.copy
            {
                copy.alone = true;
                self.structures.leave_memory(c.at, t.len, now);
            }
        }
    }

    /// Instances of the structure at `at` are led to `to` from here on (0: to itself).
    pub(super) fn led(&self, at: u64, to: u64) {
        if self.packing.is_some() {
            self.places.put(((SPAN + at) / ALIGN) as u32, (to / ALIGN) as u32);
        }
    }

    /// What a structure had is given back, with its copy.
    pub(super) fn leaves_with_copy(&self, at: u64, t: &Taken, now: u64) {
        match t.copy {
            None => self.structures.leave(at, t.len, now),
            Some(copy) => {
                self.structures.leave(copy.at, copy.len, now);
                if copy.alone {
                    self.structures.leave_bare(at, t.len, now);
                } else {
                    self.structures.leave(at, t.len, now);
                }
            }
        }
    }

    /// A copy that nobody was led to is given back.
    pub(super) fn leaves_copy(&self, copy: Copy, now: u64) {
        self.structures.leave(copy.at, copy.len, now);
    }

    /// Whether a structure lies in its copy alone: nothing can be built at its address any more.
    pub(in crate::render) fn is_packed(&self, address: u64) -> bool {
        self.packing.is_some() && self.taken().get(&address.wrapping_sub(self.structures.va)).is_some_and(|t| t.copy.is_some_and(|c| c.there))
    }

    /// Where structures of instances are.
    #[cfg(test)]
    pub(in crate::render) fn tops(&self) -> Vec<u64> {
        self.taken().iter().filter(|(_, t)| t.top).map(|(at, _)| self.structures.va + at).collect()
    }

    pub(super) fn packed_line(&self) -> String {
        self.packing.as_ref().map(Packing::line).unwrap_or_default()
    }
}
