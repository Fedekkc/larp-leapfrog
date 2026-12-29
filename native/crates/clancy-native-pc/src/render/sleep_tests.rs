//! larp-leapfrog 3: [`super::fork_sleep`] and what the reclaim may touch, on a card. (They run on Windows' own renderer too, one after the other:
//! `--test-threads=1`.)
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::Interface;

use super::files::Files;
use super::space::{SMALL_WINDOWS, Space};
use super::testgpu::{Gpu, committed};
use super::textures::Textures;
use super::views::{Mapped, Views, WORDS};
use super::fork_sleep::puts_to_sleep;
use super::strayed;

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
    // (Without a device nothing would be tested, and nobody would know.)
    let gpu = Gpu::get().expect("a device, Windows' own at the least");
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
    println!("software: {soft}; {} MiB of textures; in use before {}, put away {}, back {} KiB", bytes >> 20, before >> 10, away >> 10, used() >> 10);
    assert!(soft || away + bytes / 2 <= before, "DXGI goes on counting what was put away");
    assert!(all.iter().zip(1..).all(|(t, n)| holds(&gpu, &t.resource, n)));
    assert_eq!(gpu.complaints(), Vec::<String>::new());
}

/// All of it: out of the books, out of the views, put away when nobody can read it any more, and back for whoever asks.
#[test]
fn a_texture_sleeps_when_nobody_can_name_it_and_wakes_for_who_does() {
    // (Without a device nothing would be tested, and nobody would know.)
    let gpu = Gpu::get().expect("a device, Windows' own at the least");
    SMALL_WINDOWS.set(Some(super::space::STEP));
    let space = Arc::new(Space::new(&gpu.device).expect("space"));
    // (SAFETY: a plain question.) Where the card goes, if it does.
    let alive = |after: &str| unsafe { gpu.device.GetDeviceRemovedReason() }.unwrap_or_else(|why| panic!("the card is gone after {after}: {why}"));
    alive("the space");
    let textures = Arc::new(Textures::new(&gpu.device).expect("textures"));
    let tables = Arc::new(Mapped::new(&gpu.device, WORDS + 65536).expect("tables"));
    let v = Views::new(&gpu.device, space, textures.clone(), tables, Files::new(&gpu.device).expect("the books")).expect("views");
    alive("the views");
    let of = Arc::downgrade(&v);
    textures.on_birth(Box::new(move |object| of.upgrade().into_iter().for_each(|v| v.born(object))));
    const OBJECT: usize = 0x7000;
    let tex = textures.of(OBJECT, &SHAPE).expect("a texture");
    fill(&gpu, &tex.resource, 77);
    alive("the first copy");
    let id = tex.id;
    [101, 102, 103].iter().for_each(|&slot| v.own(slot, OBJECT, &SHAPE, None, false));
    let shows = || [101, 102, 103].map(|slot| v.shown(slot).is_some());
    let frames = |n: u64| (0..n).for_each(|_| v.frame());
    let (through, patient) = (AtomicBool::new(false), Duration::from_secs(3600));
    let put_away = || textures.put_away(&gpu.device, patient, |_| through.load(Relaxed)).0;
    assert_eq!(shows(), [true; 3]);
    alive("its views");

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
    alive("it was put away");

    // A view written meanwhile shows nothing either, and has it wake at the frame's end; who reads a slot has it at once, in all of them.
    v.own(104, OBJECT, &SHAPE, None, false);
    assert!(textures.sleeps(OBJECT) && v.shown(104).is_none() && [101, 104].iter().all(|&slot| v.is_napping(slot)));
    v.wake(102);
    alive("it woke");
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
    // (Without a device nothing would be tested, and nobody would know.)
    let gpu = Gpu::get().expect("a device, Windows' own at the least");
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
    // (Without a device nothing would be tested, and nobody would know.)
    let gpu = Gpu::get().expect("a device, Windows' own at the least");
    SMALL_WINDOWS.set(Some(super::space::STEP));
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
        (0..50).for_each(|_| _ = strayed::reclaim_pageables(&gpu.device, &heaps, &[]));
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
