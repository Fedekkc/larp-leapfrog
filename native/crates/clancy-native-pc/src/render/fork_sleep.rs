//! larp-leapfrog 3 (`docs/LEAPFROG3-OWNER.md`): render textures that are surely over with sleep outside the card (`CLANCY_FORK_SLEEP=1`; off by default).
//!
//! [`super::stale`] says which nobody writes any more. Windows puts those away first, but only once the card is too full, and then it may take others
//! too. Here they go before that, one by one. The card must never read memory that is not there (it would be lost), and programs can name any view by a
//! number out of the game's data, so nobody could be asked whether one of them still does. Hence the order:
//!
//! 1. The texture leaves the books ([`super::textures::Textures::doze`]): whoever asks for it from here on wakes it.
//! 2. Every slot that shows it shows nothing, and is written down as one whose texture is not born yet ([`super::views::Views::doze`]).
//! 3. The card gets through every list that was begun before that. No list begun later can have a view of it, and nobody has the texture itself: the
//!    books' is the only [`std::sync::Arc`] of it there is.
//! 4. Only now is it put away (`Evict`).
//!
//! It wakes the other way round, on the thread that asks: `MakeResident`, which returns when it is there; the books; its views
//! ([`super::views::Views::born`]). What reads it in a way nobody hears of finds nothing in its view: black, and no access.
//!
//! Only plain pictures of the frame's kind sleep ([`suits`]).
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::recorder::Renderer;
use super::textures::{DEPTH, Tex};
use super::{fork_owner, fork_profile, fork_room, stale, strayed};

const MIB: u64 = 1 << 20;
/// Nobody wrote it, and nobody asked for it, for so many frames more than it takes to be over with.
const LONGER: u32 = 600;
/// Smaller ones are not worth it.
const LEAST: u64 = 2 * MIB;
/// So much goes to sleep in a minute at the most, and so many at a time.
const A_MINUTE: u64 = 128 * MIB;
const AT_ONCE: usize = 2;
/// Looked for every so many frames.
const EVERY: u32 = 60;
/// More of them than this wake in a minute: they are not over with, and none goes to sleep any more.
const WAKES: usize = 6;
const MINUTE: Duration = Duration::from_secs(60);
/// One that somebody still has after so long stays awake.
const PATIENCE: Duration = Duration::from_secs(20);

/// Some sleep, or are about to.
static ANY: AtomicBool = AtomicBool::new(false);
static OFF: AtomicBool = AtomicBool::new(false);
static FRAMES: AtomicU32 = AtomicU32::new(0);
static POLICY: Mutex<Policy> = Mutex::new(Policy::NEW);
pub(super) static COUNTS: Counts = Counts::NEW;

#[derive(Default)]
pub(super) struct Counts {
    pub(super) slept: AtomicU64,
    pub(super) woke: AtomicU64,
    /// Those that woke before they were put away.
    pub(super) dozed: AtomicU64,
    pub(super) held: AtomicU64,
    /// Of those put away now.
    pub(super) bytes: AtomicU64,
    pub(super) longest_us: AtomicU64,
}

impl Counts {
    const NEW: Counts =
        Counts { slept: AtomicU64::new(0), woke: AtomicU64::new(0), dozed: AtomicU64::new(0), held: AtomicU64::new(0), bytes: AtomicU64::new(0), longest_us: AtomicU64::new(0) };
}

/// Whether anything is, or may be, asleep: what every draw asks.
#[inline]
pub(super) fn any() -> bool {
    ANY.load(Relaxed)
}

pub(super) fn some() {
    ANY.store(true, Relaxed);
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    // (Asked for by name only: the profile does not turn it on.)
    *ON.get_or_init(|| {
        let on = fork_room::active() && fork_profile::var("CLANCY_FORK_SLEEP").is_some_and(|v| !fork_profile::is_no(&v));
        if on {
            tracing::info!("leapfrog3: sleep: on: render textures that are over with go to sleep outside the card, up to {} MiB a minute", A_MINUTE / MIB);
        }
        on
    }) && !OFF.load(Relaxed)
}

/// Something went wrong, or too many wake: none goes to sleep from here on. (Those that sleep wake as before.)
pub(super) fn stop(why: &str) {
    if !OFF.swap(true, Relaxed) {
        tracing::warn!("leapfrog3: sleep: off for the rest of this session: {why}");
    }
}

/// What a texture is, for [`suits`].
#[derive(Clone, Copy, Debug)]
pub(super) struct Kind {
    pub(super) size: [u64; 2],
    /// The title draws or computes into it. (What it only copies into is looked up while views are written, where nothing can wake.)
    pub(super) drawn: bool,
    pub(super) flat: bool,
    pub(super) depth: bool,
    pub(super) twins: bool,
    pub(super) in_place: bool,
    pub(super) shown: bool,
    pub(super) bytes: u64,
    pub(super) least: bool,
    /// Frames since somebody wrote or copied it, and since somebody asked for it at all.
    pub(super) written: u32,
    pub(super) asked: u32,
}

impl Kind {
    fn of(t: &Tex, now: u32) -> Kind {
        Kind {
            size: [t.title.width, t.title.height.into()],
            drawn: t.title.drawn(),
            flat: !t.title.volume() && t.title.slices() == 1 && t.title.samples == 1,
            depth: t.flags & DEPTH != 0,
            twins: t.twins.iter().any(Option::is_some),
            in_place: t.in_place.is_some(),
            shown: t.shown.load(Relaxed),
            bytes: t.bytes,
            least: t.used.is_least(),
            written: now.saturating_sub(t.used.last()),
            asked: now.saturating_sub(t.used.asked()),
        }
    }
}

/// Whether one may sleep: a flat picture as wide as a frame's that is over with for long. Not what is square (maps of shadows and of the world, which are
/// read without being written), depth, what has twins, what the title's processor reads, or what the window ever showed, whose queue is another.
pub(super) fn suits(k: &Kind) -> bool {
    k.least
        && k.drawn
        && k.flat
        && !(k.depth || k.twins || k.in_place || k.shown)
        && k.size[0] >= 640
        && k.size[1] >= 360
        && k.size[0] != k.size[1]
        && k.bytes >= LEAST
        && k.written >= stale::OLD_PICTURE + LONGER
        && k.asked >= LONGER
}

/// How much may go to sleep, and whether it is worth it.
struct Policy {
    slept: VecDeque<(Instant, u64)>,
    woke: VecDeque<Instant>,
}

impl Policy {
    const NEW: Policy = Policy { slept: VecDeque::new(), woke: VecDeque::new() };

    fn may(&mut self, bytes: u64, now: Instant) -> bool {
        while self.slept.front().is_some_and(|(at, _)| now.saturating_duration_since(*at) >= MINUTE) {
            self.slept.pop_front();
        }
        if self.slept.iter().map(|(_, b)| b).sum::<u64>() + bytes > A_MINUTE {
            return false;
        }
        self.slept.push_back((now, bytes));
        true
    }

    /// One woke. Whether that is too many.
    fn wakes(&mut self, now: Instant) -> bool {
        self.woke.push_back(now);
        while self.woke.front().is_some_and(|at| now.saturating_duration_since(*at) >= MINUTE) {
            self.woke.pop_front();
        }
        self.woke.len() > WAKES
    }
}

/// One that was put away is there again.
pub(super) fn woke(bytes: u64, took: Duration) {
    let c = &COUNTS;
    let n = c.woke.fetch_add(1, Relaxed);
    c.bytes.fetch_sub(bytes, Relaxed);
    c.longest_us.fetch_max(took.as_micros() as u64, Relaxed);
    let many = POLICY.lock().unwrap_or_else(|e| e.into_inner()).wakes(Instant::now());
    if n < 16 {
        tracing::info!("leapfrog3: sleep: one of {} MiB woke in {:.1} ms", bytes / MIB, took.as_secs_f64() * 1e3);
    }
    if many {
        stop("too many of them wake");
    }
}

/// A frame that counts ended ([`super::ends`]), on the thread that ends it.
pub(super) fn frame(r: &Renderer) {
    if any() {
        r.textures.wake_those();
        let (slept, bytes) = r.textures.put_away(&r.device, PATIENCE, |when| r.lists.through(when));
        if slept > 0 {
            let c = &COUNTS;
            tracing::info!(
                "leapfrog3: sleep: {slept} more with {} MiB sleep: {} MiB in all ({} went, {} woke, longest {:.1} ms; {} woke before that, {} somebody still had)",
                bytes / MIB,
                c.bytes.load(Relaxed) / MIB,
                c.slept.load(Relaxed),
                c.woke.load(Relaxed),
                c.longest_us.load(Relaxed) as f64 / 1e3,
                c.dozed.load(Relaxed),
                c.held.load(Relaxed)
            );
        }
    }
    if !on() || !FRAMES.fetch_add(1, Relaxed).is_multiple_of(EVERY) {
        return;
    }
    let wanted = fork_owner::dead_to_go().max(if strayed::bytes() >= strayed::WORTH_A_WORD { u64::MAX } else { 0 });
    if wanted == 0 {
        return;
    }
    let now = stale::now();
    let mut some: Vec<_> = r.textures.all().into_iter().filter(|(_, t)| suits(&Kind::of(t, now))).collect();
    // (The oldest first.)
    some.sort_by_key(|(_, t)| t.used.last());
    let mut left = wanted;
    for (object, t) in some.into_iter().take(AT_ONCE) {
        let (id, bytes) = (t.id, t.bytes);
        drop(t);
        if left == 0 || !POLICY.lock().unwrap_or_else(|e| e.into_inner()).may(bytes, Instant::now()) {
            break;
        }
        left = left.saturating_sub(bytes);
        puts_to_sleep(&r.textures, &r.views, object, id);
    }
}

/// The first two steps for the texture `id` of an object.
pub(super) fn puts_to_sleep(textures: &super::textures::Textures, views: &super::views::Views, object: usize, id: u32) {
    if !textures.doze(object, id) {
        return;
    }
    views.doze(object, id);
    // (From this moment on: no list that is begun later finds a view of it.)
    if !textures.dozes(object, id, Instant::now()) {
        // Somebody woke it meanwhile, maybe before the last of its views was written down.
        views.born(object);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    use windows::Win32::Graphics::Direct3D12::*;
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM;
    use windows::Win32::Graphics::Dxgi::*;
    use windows::core::Interface;

    use super::super::files::Files;
    use super::super::space::Space;
    use super::super::testgpu::{Gpu, committed};
    use super::super::textures::Textures;
    use super::super::views::{Mapped, Views, WORDS};
    use super::*;

    /// A picture of 2048x1024 whose 8 MiB are `n`.
    const SIZE: [u32; 2] = [2048, 1024];
    const PITCH: u32 = 2048 * 4;
    const SHAPE: [u32; 14] = [3, 0, 0, 0, SIZE[0], 0, SIZE[1], 1 | 1 << 16, 28, 1, 0, 0, 1, 0];

    fn fill(gpu: &Gpu, texture: &ID3D12Resource, n: u32) {
        let bytes = u64::from(PITCH) * u64::from(SIZE[1]);
        let rows = committed(&gpu.device, D3D12_HEAP_TYPE_UPLOAD, bytes, D3D12_RESOURCE_FLAG_NONE);
        let mut at = std::ptr::null_mut();
        // SAFETY: a buffer of ours, as long as that.
        unsafe {
            rows.Map(0, None, Some(&mut at)).expect("mapped");
            std::slice::from_raw_parts_mut(at.cast::<u32>(), bytes as usize / 4).fill(n);
        }
        gpu.copy_rows(texture, &rows, DXGI_FORMAT_R8G8B8A8_UNORM, SIZE, PITCH, true);
    }

    fn holds(gpu: &Gpu, texture: &ID3D12Resource, n: u32) -> bool {
        let bytes = u64::from(PITCH) * u64::from(SIZE[1]);
        let rows = committed(&gpu.device, D3D12_HEAP_TYPE_READBACK, bytes, D3D12_RESOURCE_FLAG_NONE);
        gpu.copy_rows(texture, &rows, DXGI_FORMAT_R8G8B8A8_UNORM, SIZE, PITCH, false);
        let mut at = std::ptr::null_mut();
        // SAFETY: as above; the card is through with it.
        unsafe {
            rows.Map(0, None, Some(&mut at)).expect("mapped");
            std::slice::from_raw_parts(at.cast::<u32>(), bytes as usize / 4).iter().all(|v| *v == n)
        }
    }

    /// For the player's card too (`docs/LEAPFROG3-OWNER.md` says how to run it there): what is put away is not in use any more by DXGI's count, and is as it
    /// was when it is back. (The runners have Windows' own renderer, whose count is only printed.)
    #[test]
    fn what_is_put_away_leaves_the_card_and_comes_back_as_it_was() {
        const COUNT: u64 = 8;
        let Some(gpu) = Gpu::get() else { return };
        // SAFETY: plain questions.
        let (adapter, soft) = unsafe {
            let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("the list of cards");
            let adapter: IDXGIAdapter3 = factory.EnumAdapterByLuid(gpu.device.GetAdapterLuid()).expect("its card");
            let said = adapter.GetDesc1().expect("what it is");
            (adapter, said.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0)
        };
        let used = || {
            let mut said = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
            // SAFETY: a plain question.
            unsafe { adapter.QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut said) }.expect("its memory");
            said.CurrentUsage
        };
        let textures = Textures::new(&gpu.device).expect("textures");
        let all: Vec<_> = (0..COUNT as usize).map(|n| textures.of(0x1000 * (n + 1), &SHAPE).expect("a texture")).collect();
        all.iter().zip(1..).for_each(|(t, n)| fill(&gpu, &t.resource, n));
        let bytes: u64 = all.iter().map(|t| t.bytes).sum();
        let list: Vec<Option<ID3D12Pageable>> = all.iter().map(|t| t.resource.cast().ok()).collect();
        let before = used();
        // SAFETY: the card is through with them, and is given nothing until they are back.
        unsafe { gpu.device.Evict(&list) }.expect("put away");
        let mut away = used();
        for _ in 0..100 {
            if away + bytes / 2 <= before {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
            away = used();
        }
        // SAFETY: as above.
        unsafe { gpu.device.MakeResident(&list) }.expect("back");
        println!("software: {soft}; {} MiB of textures; in use before {}, put away {}, back {} KiB", bytes / MIB, before >> 10, away >> 10, used() >> 10);
        assert!(soft || away + bytes / 2 <= before, "DXGI goes on counting what was put away");
        assert!(all.iter().zip(1..).all(|(t, n)| holds(&gpu, &t.resource, n)));
        assert_eq!(gpu.complaints(), Vec::<String>::new());
    }

    /// All of it: out of the books, out of the views, put away when nobody can read it any more, and back for whoever asks.
    #[test]
    fn a_texture_sleeps_when_nobody_can_name_it_and_wakes_for_who_does() {
        let Some(gpu) = Gpu::get() else { return };
        let space = Arc::new(Space::new(&gpu.device).expect("space"));
        let textures = Arc::new(Textures::new(&gpu.device).expect("textures"));
        let tables = Arc::new(Mapped::new(&gpu.device, WORDS + 65536).expect("tables"));
        let v = Views::new(&gpu.device, space, textures.clone(), tables, Files::new(&gpu.device).expect("the books")).expect("views");
        let of = Arc::downgrade(&v);
        textures.on_birth(Box::new(move |object| of.upgrade().into_iter().for_each(|v| v.born(object))));
        const OBJECT: usize = 0x7000;
        let tex = textures.of(OBJECT, &SHAPE).expect("a texture");
        fill(&gpu, &tex.resource, 77);
        let id = tex.id;
        [101, 102, 103].iter().for_each(|&slot| v.own(slot, OBJECT, &SHAPE, None, false));
        let shows = || [101, 102, 103].map(|slot| v.shown(slot).is_some());
        let frames = |n: u64| (0..n).for_each(|_| v.frame());
        let (through, patient) = (AtomicBool::new(false), Duration::from_secs(3600));
        let put_away = || textures.put_away(&gpu.device, patient, |_| through.load(Relaxed)).0;
        assert_eq!(shows(), [true; 3]);

        // Its views are gone at once. It is not: somebody has it, then lists may read its views, then the card is not through with those.
        let went = v.went();
        puts_to_sleep(&textures, &v, OBJECT, id);
        assert!(shows() == [false; 3] && v.went() != went && textures.sleeps(OBJECT));
        through.store(true, Relaxed);
        frames(7);
        assert_eq!(put_away(), 0, "`tex` is somebody's");
        drop(tex);
        through.store(false, Relaxed);
        assert_eq!(put_away(), 0, "a list from before goes on");
        through.store(true, Relaxed);
        assert_eq!((put_away(), put_away()), (1, 0));

        // A view written meanwhile shows nothing either, and has it wake at the frame's end; who reads a slot has it at once, in all of them.
        v.own(104, OBJECT, &SHAPE, None, false);
        assert!(textures.sleeps(OBJECT) && v.shown(104).is_none() && [101, 104].iter().all(|&slot| v.is_napping(slot)));
        v.wake(102);
        assert!(!textures.sleeps(OBJECT) && shows() == [true; 3] && v.shown(104).is_some());
        assert!(holds(&gpu, &textures.get(OBJECT).expect("it is there").resource, 77), "as it was");
        textures.wake_those();

        // Whoever draws into it has it too, and it is the same one; one that only dozed was never away.
        for away in [false, true] {
            puts_to_sleep(&textures, &v, OBJECT, id);
            frames(7);
            if away {
                assert_eq!(put_away(), 1);
            }
            assert_eq!(textures.of(OBJECT, &SHAPE).map(|t| t.id), Some(id));
            assert!(shows() == [true; 3] && !textures.sleeps(OBJECT));
        }

        // A slot that shows something else by then stays as it is.
        puts_to_sleep(&textures, &v, OBJECT, id);
        v.null(103, 4);
        let other = textures.of(0x8000, &SHAPE).expect("a texture");
        v.own(103, 0x8000, &SHAPE, None, false);
        frames(7);
        assert_eq!(put_away(), 1);
        v.wake(103);
        assert!(textures.sleeps(OBJECT), "its texture is another");
        drop(textures.get(OBJECT));
        assert_eq!([101, 103].map(|slot| v.shown(slot)), [Some(format!("tex{id}")), Some(format!("tex{}", other.id))]);

        // The engine gives it up while it sleeps: it does not wake, and is gone some frames later.
        puts_to_sleep(&textures, &v, OBJECT, id);
        frames(7);
        assert_eq!(put_away(), 1);
        let there = textures.given_up();
        textures.let_go(OBJECT, 0);
        assert!(textures.given_up() > there && !textures.sleeps(OBJECT) && textures.get(OBJECT).is_none());
        (0..8).for_each(|_| textures.frame());
        assert_eq!(textures.given_up(), 0);
        assert_eq!(gpu.complaints(), Vec::<String>::new());
    }

    /// One somebody keeps for good wakes after a while.
    #[test]
    fn one_that_stays_in_use_does_not_sleep() {
        let Some(gpu) = Gpu::get() else { return };
        let textures = Textures::new(&gpu.device).expect("textures");
        let tex = textures.of(0x7000, &SHAPE).expect("a texture");
        assert!(textures.doze(0x7000, tex.id) && !textures.doze(0x7000, tex.id) && textures.dozes(0x7000, tex.id, Instant::now()));
        assert_eq!(textures.put_away(&gpu.device, Duration::from_secs(3600), |_| true), (0, 0));
        assert!(textures.sleeps(0x7000));
        textures.put_away(&gpu.device, Duration::ZERO, |_| true);
        assert!(!textures.sleeps(0x7000) && textures.get(0x7000).is_some_and(|t| t.id == tex.id));
    }

    /// `CLANCY_FORK_OWNER_BUFFERS`: the processor goes on writing a heap that is put away and brought back all the time.
    #[test]
    fn what_the_processor_writes_meanwhile_is_not_lost() {
        let Some(gpu) = Gpu::get() else { return };
        let space = Space::new(&gpu.device).expect("space");
        const AT: u64 = 0x5_0000_0000;
        const LEN: usize = 1 << 20;
        space.hold(AT, LEN as u64).expect("memory");
        let heaps = space.fork_pageables(64 << 20);
        println!("{} heaps the processor writes in place", heaps.len());
        let done = AtomicBool::new(false);
        let last = std::thread::scope(|s| {
            let writes = s.spawn(|| {
                let mut n = 0u32;
                while !done.load(Relaxed) || n == 0 {
                    n += 1;
                    let bytes = vec![n; LEN / 4];
                    // SAFETY: as many bytes as that.
                    unsafe { space.write(AT, bytes.as_ptr().cast(), LEN as u64) }.expect("written");
                }
                n
            });
            (0..50).for_each(|_| _ = strayed::reclaim_pageables(&gpu.device, &heaps));
            done.store(true, Relaxed);
            writes.join().expect("the writer")
        });
        let mut read = vec![0u32; LEN / 4];
        // SAFETY: room for as many. (Without memory the processor writes in place there is nothing to read here.)
        if unsafe { space.read(AT, read.as_mut_ptr().cast(), LEN as u64) } && !heaps.is_empty() {
            assert!(read.iter().all(|v| *v == last));
        }
        assert_eq!(gpu.complaints(), Vec::<String>::new());
    }

    const DEAD: Kind = Kind {
        size: [2560, 1440],
        drawn: true,
        flat: true,
        depth: false,
        twins: false,
        in_place: false,
        shown: false,
        bytes: 28 * MIB,
        least: true,
        written: stale::OLD_PICTURE + LONGER,
        asked: LONGER,
    };

    #[test]
    fn only_plain_pictures_nobody_wants_sleep() {
        assert!(suits(&DEAD));
        let not = [
            Kind { size: [2048, 2048], ..DEAD },
            Kind { size: [512, 288], ..DEAD },
            Kind { flat: false, ..DEAD },
            Kind { drawn: false, ..DEAD },
            Kind { depth: true, ..DEAD },
            Kind { twins: true, ..DEAD },
            Kind { in_place: true, ..DEAD },
            Kind { shown: true, ..DEAD },
            Kind { bytes: MIB, ..DEAD },
            Kind { least: false, ..DEAD },
            Kind { written: DEAD.written - 1, ..DEAD },
            Kind { asked: LONGER - 1, ..DEAD },
        ];
        assert!(not.iter().all(|k| !suits(k)));
    }

    #[test]
    fn so_much_a_minute_and_no_more_once_they_wake() {
        let (mut p, t0) = (Policy::NEW, Instant::now());
        let at = |sec: u64| t0 + Duration::from_secs(sec);
        assert_eq!([(100, 0), (28, 1), (1, 2), (100, 59), (100, 60), (28, 61)].map(|(mib, sec)| p.may(mib * MIB, at(sec))), [true, true, false, false, true, true]);
        assert!((0..WAKES as u64).all(|n| !p.wakes(at(n))));
        assert!(!p.wakes(at(60)), "the first of them was a minute ago");
        assert!(p.wakes(at(60)));
    }
}
