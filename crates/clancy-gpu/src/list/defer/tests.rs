use std::sync::Mutex as Locked;
use std::sync::atomic::AtomicU32;
use std::thread::ThreadId;
use std::time::{Duration, Instant};

use super::*;
use crate::object::{Object, Table};

/// A value of `T` from words (the test's plain-data stand-ins for types
/// whose fields are private elsewhere).
fn from_words<T: Plain, const N: usize>(words: [u64; N]) -> T {
    assert_eq!(size_of::<T>(), 8 * N);
    // SAFETY: as many bytes as `T` has, of plain data.
    unsafe { std::ptr::read_unaligned(words.as_ptr().cast::<T>()) }
}

fn encoded(rec: &Rec<'_>) -> Vec<u64> {
    let mut words = Vec::new();
    assert!(encode(rec, &mut words));
    words
}

#[test]
fn every_record_reads_back_as_written() {
    let viewports = [
        D3D12_VIEWPORT { TopLeftX: 1.0, TopLeftY: 2.0, Width: 640.0, Height: 360.0, MinDepth: 0.0, MaxDepth: 1.0 },
        D3D12_VIEWPORT { TopLeftX: 0.5, TopLeftY: 0.0, Width: 8.0, Height: 8.0, MinDepth: 0.25, MaxDepth: 0.75 },
    ];
    let rects = [RECT { left: 1, top: 2, right: 3, bottom: 4 }, RECT { left: -5, top: 0, right: 7, bottom: 9 }, RECT::default()];
    let heaps = [0x1000 as This, std::ptr::null(), 0x2000 as This];
    let constants = [1u32, 2, 3, 0xdead_beef, 5];
    let vertex: [VertexView; 3] = [from_words([0x10_0000, 64 | 16 << 32]), from_words([0, 0]), from_words([0x20_0000, 12 | 4 << 32])];
    let index: IndexView = from_words([0x30_0000, 96 | 42 << 32]);
    let views: [RtvRecord; 2] = [from_words([1, 0x5000, 2, 3, 4]), from_words([5, 0x6000, 7, 8, 9])];
    let depth_view: RtvRecord = from_words([10, 0x7000, 11, 12, 13]);
    let handles = [0xa000u64, 0xa080, 0xa100];
    let barriers = [
        Barrier { kind: 0, flags: 0, first: 0x8000 as This, second: 3 | 4 << 32, last: 0x80 },
        Barrier { kind: 1, flags: 0, first: std::ptr::null(), second: 0x9000, last: 0 },
        Barrier { kind: 2, flags: 0, first: std::ptr::null(), second: 0, last: 0 },
    ];
    let group_words = [pair(2, 1), 1, 2, 0x4000, 0, 64];
    let samples = [
        Rec::Pipeline(0x1234 as This),
        Rec::Topology(4),
        Rec::Viewports(&viewports),
        Rec::Viewports(&[]),
        Rec::Scissors(&rects),
        Rec::BlendFactor(Some([0.25, 0.5, 0.75, 1.0])),
        Rec::BlendFactor(None),
        Rec::StencilRef(0x7f),
        Rec::DepthBounds(0.125, 0.875),
        Rec::QuadMask(0xffff_0000_ffff_0001),
        Rec::Heaps(&heaps),
        Rec::Table { compute: true, slot: 3, handle: 0xc000, noted: Some(0x77) },
        Rec::Table { compute: false, slot: 9, handle: 0xc040, noted: None },
        Rec::Constants { compute: false, slot: 1, offset: 6, values: &constants },
        Rec::Constants { compute: true, slot: 0, offset: 0, values: &constants[..1] },
        Rec::View { compute: true, slot: 2, address: 0xd000, size: 256 },
        Rec::IndexBuffer(Some(index)),
        Rec::IndexBuffer(None),
        Rec::VertexBuffers { start: 1, views: &vertex },
        Rec::ClearVertexBuffers { start: 2, count: 5 },
        Rec::Targets { handles: &handles, depth: 0xb000, views: &views, depth_view: Some(depth_view) },
        Rec::Targets { handles: &[], depth: 0, views: &[], depth_view: None },
        Rec::UploadBlock { at: 0xe000, len: 4096 },
        Rec::Draw { vertices: 3, instances: 2, first: 1, first_instance: 7 },
        Rec::DrawIndexed { indices: 36, instances: 1, first: 6, base: -4, first_instance: 2 },
        Rec::Dispatch { x: 8, y: 4, z: 1, threads: true },
        Rec::Dispatch { x: 1, y: 1, z: 1, threads: false },
        Rec::DispatchMesh { x: 99 },
        Rec::Barriers(&barriers),
        Rec::BarrierGroups { count: 1, words: &group_words },
        Rec::Close,
    ];
    let mut words = Vec::new();
    for rec in &samples {
        assert!(encode(rec, &mut words));
    }
    let read: Vec<Rec<'_>> = Records::new(&words).collect();
    assert_eq!(read.len(), samples.len());
    for (written, read) in samples.iter().zip(&read) {
        assert_eq!(encoded(written), encoded(read));
    }
    // A few by their fields.
    match read[13] {
        Rec::Constants { compute, slot, offset, values } => {
            assert_eq!((compute, slot, offset, values), (false, 1, 6, &constants[..]))
        }
        _ => panic!("constants"),
    }
    match read[24] {
        Rec::DrawIndexed { indices, base, first_instance, .. } => assert_eq!((indices, base, first_instance), (36, -4, 2)),
        _ => panic!("indexed draw"),
    }
    match read[20] {
        Rec::Targets { handles: h, depth, views: v, depth_view: d } => {
            assert_eq!((h, depth, v.len()), (&handles[..], 0xb000, 2));
            assert_eq!((v[1].resource, d.map(|d| d.resource)), (0x6000 as This, Some(0x7000 as This)));
        }
        _ => panic!("targets"),
    }
    match read[11] {
        Rec::Table { compute, slot, handle, noted } => assert_eq!((compute, slot, handle, noted), (true, 3, 0xc000, Some(0x77))),
        _ => panic!("table"),
    }
    match read[8] {
        Rec::DepthBounds(min, max) => assert_eq!((min, max), (0.125, 0.875)),
        _ => panic!("depth bounds"),
    }
    assert!(matches!(read.last(), Some(Rec::Close)));
}

#[test]
fn a_draw_with_its_state_is_a_few_words() {
    let mut words = Vec::new();
    encode(&Rec::Draw { vertices: 3, instances: 1, first: 0, first_instance: 0 }, &mut words);
    encode(&Rec::Table { compute: false, slot: 1, handle: 2, noted: None }, &mut words);
    encode(&Rec::View { compute: false, slot: 1, address: 2, size: 0 }, &mut words);
    assert_eq!(words.len(), 3 + 4 + 4);
}

/// A texture record (64 bytes) and a buffer record (40 bytes) naming
/// `texture` and `buffer`, as words.
fn group_records(texture: u64, buffer: u64) -> ([u64; 8], [u64; 5]) {
    let mut t = [0u64; 8];
    t[0] = pair(1, 2);
    t[3] = texture;
    t[4] = pair(u32::MAX, 0);
    let mut b = [0u64; 5];
    b[0] = pair(4, 8);
    b[2] = buffer;
    b[4] = 256;
    (t, b)
}

#[test]
fn barrier_groups_are_copied_whole_with_the_resources_they_name() {
    let (t, b) = group_records(0x1111_0000, 0x2222_0000);
    let two_buffers = [b, group_records(0, 0).1];
    let groups = [[pair(GROUP_TEXTURE, 1), t.as_ptr() as u64], [pair(GROUP_BUFFER, 2), two_buffers.as_ptr() as u64]];
    let (mut words, mut held) = (Vec::new(), Vec::new());
    assert!(snapshot_groups(2, groups.as_ptr().cast(), &mut words, &mut held));
    // The resources named, the null one left out.
    assert_eq!(held, [0x1111_0000 as This, 0x2222_0000 as This]);
    let view = groups_view(2, &words);
    assert_eq!(view.len(), 2);
    assert_eq!((view[0][0], view[1][0]), (groups[0][0], groups[1][0]));
    // SAFETY: the copies `view` points at, inside `words`.
    let (copied_t, copied_b) = unsafe {
        (
            std::slice::from_raw_parts(view[0][1] as *const u64, 8),
            std::slice::from_raw_parts(view[1][1] as *const u64, 10),
        )
    };
    assert_eq!(copied_t, t);
    assert_eq!(copied_b, two_buffers.concat());
    // Through a record and back.
    let rec = encoded(&Rec::BarrierGroups { count: 2, words: &words });
    match Records::new(&rec).next() {
        Some(Rec::BarrierGroups { count, words: w }) => assert_eq!((count, w), (2, &words[..])),
        _ => panic!("groups"),
    }
}

#[test]
fn barrier_groups_that_cannot_be_copied_are_refused() {
    let (t, _) = group_records(0x1111_0000, 0);
    let (mut words, mut held) = (vec![42], vec![]);
    let unknown = [[pair(7, 1), t.as_ptr() as u64]];
    let no_records = [[pair(GROUP_TEXTURE, 1), 0]];
    let too_many = [[pair(GROUP_TEXTURE, MOST_RECORDS + 1), t.as_ptr() as u64]];
    let good_then_bad = [[pair(GROUP_TEXTURE, 1), t.as_ptr() as u64], [pair(GROUP_BUFFER, 0), t.as_ptr() as u64]];
    for groups in [&unknown[..], &no_records, &too_many, &good_then_bad] {
        assert!(!snapshot_groups(groups.len() as u32, groups.as_ptr().cast(), &mut words, &mut held));
        assert_eq!((words.as_slice(), held.len()), (&[42][..], 0));
    }
    assert!(!snapshot_groups(1, std::ptr::null(), &mut words, &mut held));
    assert!(!snapshot_groups(MOST_GROUPS + 1, unknown.as_ptr().cast(), &mut words, &mut held));
}

#[test]
fn the_switch_and_the_worker_count() {
    assert!(!asked(None));
    for off in ["0", "off", "", "2", "no"] {
        assert!(!asked(Some(off)), "{off}");
    }
    for on in ["1", " on ", "TRUE", "yes"] {
        assert!(asked(Some(on)), "{on}");
    }
    assert_eq!([1, 4, 6, 8, 12, 16, 32].map(|cpus| worker_count(cpus, None)), [2, 2, 3, 4, 6, 6, 6]);
    assert_eq!(worker_count(16, Some("3")), 3);
    assert_eq!(worker_count(16, Some("0")), 6);
    assert_eq!(worker_count(16, Some("99")), 6);
}

// ---------------------------------------------------------------------------
// Translation with a fake list: each record logged with its list and thread.

/// What the fake translation saw: (list, value, thread).
static LOG: Locked<Vec<(usize, u32, ThreadId)>> = Locked::new(Vec::new());

/// A record's value in the log: a stencil reference's, the close's `MAX`.
fn logged(target: usize, rec: &Rec<'_>) {
    let value = match *rec {
        Rec::StencilRef(n) => n,
        Rec::Close => u32::MAX,
        Rec::QuadMask(_) => {
            // A record whose translation reaches an accessor of its own list.
            if let Some(core) = NESTED.get() {
                core.settle();
            }
            u32::MAX - 1
        }
        _ => u32::MAX - 2,
    };
    LOG.lock().unwrap().push((target, value, std::thread::current().id()));
}

static BATCHES: AtomicU32 = AtomicU32::new(0);
static NESTED: OnceLock<Arc<Core>> = OnceLock::new();

fn batch(_: usize) {
    BATCHES.fetch_add(1, Ordering::Relaxed);
}

const FAKE: Ops = Ops { translate: logged, batch_done: batch };

fn log_of(target: usize) -> Vec<(u32, ThreadId)> {
    LOG.lock().unwrap().iter().filter(|e| e.0 == target).map(|e| (e.1, e.2)).collect()
}

fn values(target: usize) -> Vec<u32> {
    log_of(target).into_iter().map(|e| e.0).collect()
}

/// Waits up to 30 s for `done`.
fn until(done: impl Fn() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(30);
    while !done() {
        if Instant::now() > end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    true
}

#[test]
fn nothing_is_translated_before_a_settle_without_workers() {
    const LIST: usize = 0x1_0000;
    let core = Core::new(LIST, FAKE, None);
    for i in 0..3000 {
        assert!(core.push(&Rec::StencilRef(i), &[]));
    }
    assert!(values(LIST).is_empty());
    core.settle();
    let log = log_of(LIST);
    assert_eq!(log.iter().map(|e| e.0).collect::<Vec<_>>(), (0..3000).collect::<Vec<_>>());
    assert!(log.iter().all(|e| e.1 == std::thread::current().id()));
    // Settled again: nothing more.
    core.settle();
    assert_eq!(values(LIST).len(), 3000);
}

#[test]
fn a_flush_point_translates_up_to_where_the_title_stands() {
    const LIST: usize = 0x2_0000;
    let core = Core::new(LIST, FAKE, None);
    for i in 0..10 {
        core.push(&Rec::StencilRef(i), &[]);
    }
    // A call that is not deferred: everything before it first.
    core.settle();
    LOG.lock().unwrap().push((LIST, 1000, std::thread::current().id()));
    for i in 10..20 {
        core.push(&Rec::StencilRef(i), &[]);
    }
    core.settle();
    let mut expected: Vec<u32> = (0..10).collect();
    expected.push(1000);
    expected.extend(10..20);
    assert_eq!(values(LIST), expected);
}

#[test]
fn workers_take_records_in_chunks_and_a_settle_finishes_the_rest() {
    const LIST: usize = 0x3_0000;
    let pool = Pool::start(2, "clancy-lists-test").unwrap();
    let core = Core::new(LIST, FAKE, Some(pool.clone()));
    let me = std::thread::current().id();
    // A record is one word: past a chunk a worker is asked.
    for i in 0..(CHUNK_WORDS as u32 * 3) {
        core.push(&Rec::StencilRef(i), &[]);
    }
    assert!(until(|| log_of(LIST).iter().any(|e| e.1 != me)), "no worker translated");
    for i in (CHUNK_WORDS as u32 * 3)..(CHUNK_WORDS as u32 * 3 + 100) {
        core.push(&Rec::StencilRef(i), &[]);
    }
    core.push(&Rec::Close, &[]);
    core.settle();
    let mut expected: Vec<u32> = (0..(CHUNK_WORDS as u32 * 3 + 100)).collect();
    expected.push(u32::MAX);
    assert_eq!(values(LIST), expected);
    pool.stop();
}

#[test]
fn lists_on_shared_workers_each_keep_their_order() {
    const LISTS: [usize; 4] = [0x4_0000, 0x4_1000, 0x4_2000, 0x4_3000];
    let pool = Pool::start(3, "clancy-lists-test").unwrap();
    let recorders: Vec<_> = LISTS
        .iter()
        .map(|&list| {
            let pool = pool.clone();
            std::thread::spawn(move || {
                let core = Core::new(list, FAKE, Some(pool));
                for i in 0..5000 {
                    core.push(&Rec::StencilRef(i), &[]);
                    if i % 1700 == 0 {
                        // A flush point in the middle.
                        core.settle();
                    }
                }
                core.push(&Rec::Close, &[]);
                core
            })
        })
        .collect();
    // Settled by another thread than the recorder's, as a submission is.
    for (recorder, &list) in recorders.into_iter().zip(&LISTS) {
        let core = recorder.join().unwrap();
        core.settle();
        let mut expected: Vec<u32> = (0..5000).collect();
        expected.push(u32::MAX);
        assert_eq!(values(list), expected, "list {list:#x}");
    }
    pool.stop();
}

#[test]
fn a_settle_while_translating_does_not_wait_for_itself() {
    const LIST: usize = 0x5_0000;
    let core = NESTED.get_or_init(|| Core::new(LIST, FAKE, None));
    core.push(&Rec::StencilRef(1), &[]);
    core.push(&Rec::QuadMask(0), &[]);
    core.push(&Rec::StencilRef(2), &[]);
    core.settle();
    assert_eq!(values(LIST), [1, u32::MAX - 1, 2]);
}

static RELEASES: AtomicU32 = AtomicU32::new(0);

extern "system" fn counted_release(this: This) -> u32 {
    RELEASES.fetch_add(1, Ordering::SeqCst);
    crate::object::release(this)
}

static COUNTED: Table<3> = Table([std::ptr::null(), std::ptr::null(), counted_release as *const ()]);
/// Objects of another test, whose releases are not counted.
static PLAIN: Table<3> = Table([std::ptr::null(), std::ptr::null(), crate::object::release as *const ()]);

/// References `object` has (one added and taken back to read them).
fn refs(object: &Object) -> u32 {
    let this: This = object;
    let n = crate::object::add_ref(this) - 1;
    crate::object::release(this);
    n
}

#[test]
fn objects_are_held_until_the_close_is_settled_then_let_go_on_the_settling_thread() {
    const LIST: usize = 0x6_0000;
    let (a, b) = (Object::new(&COUNTED), Object::new(&COUNTED));
    let (pa, pb): (This, This) = (&a, &b);
    crate::object::add_ref(pa);
    crate::object::add_ref(pb);
    let core = Core::new(LIST, FAKE, None);
    let before = RELEASES.load(Ordering::SeqCst);
    core.push(&Rec::Pipeline(pa), &[pa, pa, std::ptr::null(), pb]);
    // (b named again right after itself: one reference.)
    core.push(&Rec::Pipeline(pb), &[pb]);
    assert_eq!((refs(&a), refs(&b)), (2, 2));
    core.settle();
    assert_eq!((refs(&a), refs(&b)), (2, 2), "let go before the close");
    core.push(&Rec::Close, &[]);
    core.settle();
    assert_eq!((refs(&a), refs(&b)), (1, 1));
    assert_eq!(RELEASES.load(Ordering::SeqCst) - before, 2);
    // A reset lets go of what the next recording held, closed or not.
    core.push(&Rec::Pipeline(pa), &[pa]);
    assert_eq!(refs(&a), 2);
    core.reopened();
    assert_eq!(refs(&a), 1);
    assert_eq!(values(LIST), [u32::MAX - 2, u32::MAX - 2, u32::MAX, u32::MAX - 2]);
}

#[test]
fn a_forgotten_list_translates_nothing_more_and_lets_go() {
    const LIST: usize = 0x7_0000;
    let a = Object::new(&PLAIN);
    let pa: This = &a;
    crate::object::add_ref(pa);
    let core = Core::new(LIST, FAKE, None);
    core.push(&Rec::StencilRef(1), &[pa]);
    core.forget();
    assert_eq!(refs(&a), 1);
    core.push(&Rec::StencilRef(2), &[]);
    core.settle();
    assert!(values(LIST).is_empty());
}

#[test]
fn a_settle_waiting_for_a_worker_gets_every_record_once() {
    const LIST: usize = 0x8_0000;
    let pool = Pool::start(1, "clancy-lists-test").unwrap();
    let core = Core::new(LIST, FAKE, Some(pool.clone()));
    let mut expected = Vec::new();
    for round in 0..50u32 {
        for i in 0..(CHUNK_WORDS as u32 + 7) {
            let v = round * 10_000 + i;
            core.push(&Rec::StencilRef(v), &[]);
            expected.push(v);
        }
        // Races a worker that was just asked.
        core.settle();
        assert_eq!(values(LIST).len(), expected.len());
    }
    assert_eq!(values(LIST), expected);
    assert_eq!(pool.waiters.load(Ordering::SeqCst), 0);
    pool.stop();
}
