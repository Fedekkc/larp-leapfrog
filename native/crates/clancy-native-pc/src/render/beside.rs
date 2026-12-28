//! Has compiled what this PC will most likely draw with and what is missing of it, while the game is at its menu (`docs/PC_RENDER.md`, "Pipelines before play").
//!
//! The game's own process does it: what another one compiles, the driver of an AMD card does not see in a process that has its files open already (of 40
//! pipelines compiled beside it, none was found by one that ran). The menu shows how far it is, and the game hears no keys until it is done
//! ([`making`]); in the world few threads go on with what is left.
//!
//! The driver's compiler may crash, and takes the game with it. So what every thread has in hand stands in a file ([`Left`]), which is there still
//! when the process is not. What two starts find in it is left out here, for good: it is compiled when it is drawn with. (Once is not enough: the
//! player, or Windows as it shuts down, may have ended the game just then, and what is left out makes the picture stand still in the world.)
use std::cell::Cell;
use std::collections::HashSet;
use std::fs::{File, OpenOptions};
use std::io::Read;
use std::os::windows::fs::{FileExt, OpenOptionsExt};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::ID3D12Device;
use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL, THREAD_PRIORITY_LOWEST};

use super::ahead::Wanted;
use super::compiled::{self, HEAD, Name};
use super::driver::Place;
use super::filling::Memory;
use super::pack::Pack;
use super::pipelines::Pipelines;
use super::prepare::{self, Far, Ready, Speed};
use super::start::{Places, folder, known};
use super::{driver, finished, frames};
use crate::panels::making;
use crate::system::roomy;

/// The names of what is left out, behind what the threads have in hand.
pub(super) const FILE: &str = "left-out.bin";
/// The driver's own files of a process that compiled much ([`driver::forget`]): the next start deletes them.
const TO_FORGET: &str = "forget.txt";

// ---- What a crash leaves -----------------------------------------------------------------------------------------------------------------

const TAG: &[u8; 8] = b"HPCLEFT2";
const EACH: usize = size_of::<Name>();
const SLOTS: usize = 64;
const IN_HAND: usize = TAG.len() + HEAD;
const NAMES: usize = IN_HAND + SLOTS * EACH;

/// See the module.
pub(super) struct Left {
    file: File,
    out: HashSet<Name>,
    /// Which slots are taken; none when the game ends: then nothing in hand is to be blamed.
    slots: Mutex<Option<[bool; SLOTS]>>,
}

impl Left {
    /// `head`: names the card and its driver. (Another driver is not to blame for what this one crashed on.)
    pub(super) fn open(folder: &Path, head: &[u8; HEAD]) -> std::io::Result<Left> {
        // (Windows writes it when the process is gone, too.)
        let mut file = OpenOptions::new().read(true).write(true).create(true).truncate(false).share_mode(1).open(folder.join(FILE))?;
        let mut have = Vec::new();
        file.read_to_end(&mut have)?;
        let begins = [&TAG[..], head].concat();
        let mut out = HashSet::new();
        if have.starts_with(&begins) && have.len() >= NAMES {
            let names = |bytes: &[u8]| bytes.as_chunks::<EACH>().0.iter().map(|n| Name::from_le_bytes(*n)).filter(|n| *n != 0).collect::<Vec<_>>();
            let mut once = HashSet::new();
            out.extend(names(&have[NAMES..]).into_iter().filter(|name| !once.insert(*name)));
            let crashed: Vec<Name> = names(&have[IN_HAND..NAMES]).into_iter().filter(|name| !out.contains(name)).collect();
            out.extend(crashed.iter().filter(|name| once.contains(*name)));
            if !crashed.is_empty() {
                tracing::warn!(
                    "PC renderer: the game ended out of order while it compiled {} pipelines: what that happens with twice is not made ahead any more ({})",
                    crashed.len(),
                    crashed.iter().map(|n| format!("{n:032x}")).collect::<Vec<_>>().join(", ")
                );
                let whole = NAMES + (have.len() - NAMES) / EACH * EACH;
                write_at(&file, &crashed.iter().flat_map(|n| n.to_le_bytes()).collect::<Vec<u8>>(), whole)?;
            }
        } else {
            file.set_len(0)?;
        }
        write_at(&file, &[&begins[..], &[0; SLOTS * EACH]].concat(), 0)?;
        Ok(Left { file, out, slots: Mutex::new(Some([false; SLOTS])) })
    }

    pub(super) fn is_out(&self, name: Name) -> bool {
        self.out.contains(&name)
    }

    /// The driver gets it now. Its slot, for [`Self::ends`].
    pub(super) fn begins(&self, name: Name) -> Option<usize> {
        let mut slots = self.slots.lock().unwrap_or_else(PoisonError::into_inner);
        let slots = slots.as_mut()?;
        let at = slots.iter().position(|taken| !taken)?;
        slots[at] = true;
        let _ = write_at(&self.file, &name.to_le_bytes(), IN_HAND + at * EACH);
        Some(at)
    }

    pub(super) fn ends(&self, at: usize) {
        if let Some(slots) = self.slots.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
            slots[at] = false;
            let _ = write_at(&self.file, &[0; EACH], IN_HAND + at * EACH);
        }
    }

    /// The game ends in good order.
    fn over(&self) {
        let mut slots = self.slots.lock().unwrap_or_else(PoisonError::into_inner);
        if slots.take().is_some() {
            let _ = write_at(&self.file, &[0; SLOTS * EACH], IN_HAND);
        }
    }
}

fn write_at(file: &File, mut bytes: &[u8], at: usize) -> std::io::Result<()> {
    let mut at = at as u64;
    while !bytes.is_empty() {
        let n = file.seek_write(bytes, at)?;
        (bytes, at) = (&bytes[n..], at + n as u64);
    }
    Ok(())
}

static NOW: Mutex<Option<Arc<Left>>> = Mutex::new(None);

/// The game ends itself, or the player ends it.
pub(crate) fn over() {
    if let Some(left) = NOW.lock().unwrap_or_else(PoisonError::into_inner).take() {
        left.over();
    }
}

// ---- How many threads --------------------------------------------------------------------------------------------------------------------

/// Of `cores`: all but two at the menu, where the game has little to do, one or two in the world. When the PC's memory is nearly full, one goes on.
fn threads(cores: usize, in_the_world: bool, full: bool) -> usize {
    match (full, in_the_world) {
        (true, _) => 1,
        (_, true) => if cores >= 12 { 2 } else { 1 },
        (_, false) => cores.saturating_sub(2).clamp(1, MOST),
    }
}

const MOST: usize = 24;

/// What the threads go by.
pub(super) struct Beside {
    pub(super) left: Arc<Left>,
    /// So many work now.
    now: AtomicUsize,
    /// The player is let go, and what is made now is what nobody waited for: [`Self::is_the_rest`].
    rest: AtomicBool,
}

impl Beside {
    /// Whether thread `i` goes on with another one.
    pub(super) fn may(&self, i: usize) -> bool {
        thread_local! { static AS: Cell<Option<bool>> = const { Cell::new(None) } }
        let world = self.is_the_rest() || frames::world_drawn();
        if AS.replace(Some(world)) != Some(world) {
            crate::system::cores::anywhere();
            // SAFETY: this thread's own priority.
            let _ = unsafe { SetThreadPriority(GetCurrentThread(), if world { THREAD_PRIORITY_LOWEST } else { THREAD_PRIORITY_BELOW_NORMAL }) };
        }
        i < self.now.load(Relaxed)
    }

    /// Whether the menu's part is through. Then the programs of compute that are left are made, a few at a time and behind everything else: each has
    /// the picture stand still for seconds when it is first wanted in the world, and there are only some hundreds.
    pub(super) fn is_the_rest(&self) -> bool {
        self.rest.load(Relaxed)
    }

    fn look(&self, cores: usize) {
        self.now.store(threads(cores, self.is_the_rest() || frames::world_drawn(), Memory::now().is_some_and(|m| m.is_short())), Relaxed);
    }
}

// ---- The work ----------------------------------------------------------------------------------------------------------------------------

/// Before anything is compiled: what the last start's driver kept by itself of all of it is of no use to anybody ([`driver`]).
pub(super) fn forgets(folder: &Path) {
    let Ok(names) = std::fs::read_to_string(folder.join(TO_FORGET)) else { return };
    let freed = driver::forget(&names.lines().map(str::to_owned).collect::<Vec<_>>());
    let _ = std::fs::remove_file(folder.join(TO_FORGET));
    if freed > 0 {
        tracing::info!("PC renderer: {} MiB that the driver had kept of the same are deleted", freed >> 20);
    }
}

/// Whether something is to be looked at in this start. Before the game runs: from here on it hears no keys.
pub(super) fn asked(device: &ID3D12Device, places: &Places) -> Option<Ready> {
    let ready = prepare::to_do(device, places)?;
    making::begins();
    Some(ready)
}

/// All of it, on a thread of its own.
pub(super) fn work(device: &ID3D12Device, pipelines: &Pipelines, pack: &Pack, places: &Places, drawn: Vec<Wanted>, ready: &Ready) {
    // (Whatever comes of it, the player gets on.)
    struct Goes;
    impl Drop for Goes {
        fn drop(&mut self) {
            making::over();
        }
    }
    let _goes = Goes;
    if let Err(why) = work_on(device, pipelines, pack, places, drawn, ready) {
        tracing::warn!(why, "PC renderer: pipelines are not compiled at the menu");
    }
}

fn work_on(device: &ID3D12Device, pipelines: &Pipelines, pack: &Pack, places: &Places, drawn: Vec<Wanted>, ready: &Ready) -> Result<(), String> {
    let folder = folder(places).ok_or("there is no place to keep pipelines")?;
    let head = compiled::card(device)?;
    let left = Arc::new(Left::open(&folder, &head).map_err(|e| format!("{}: {e}", folder.join(FILE).display()))?);
    *NOW.lock().unwrap_or_else(PoisonError::into_inner) = Some(left.clone());
    pipelines.finishes(prepare::finished(device, Some(&folder)));
    let files = driver::files();
    if files.iter().any(|name| name.starts_with("NVIDIA")) {
        let _ = std::fs::write(folder.join(TO_FORGET), files.join("\n"));
    }
    let lists = known(places);
    let mut drawn = drawn;
    // (What runs usually draw with counts as if this PC had: a first start has nothing else to go by.)
    drawn.extend(super::usual::wanted(&lists, &drawn));
    let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
    let beside = Beside { left, now: AtomicUsize::new(0), rest: AtomicBool::new(false) };
    beside.look(cores);
    let (began, last, looked) = (Instant::now(), Cell::new(Far::default()), Cell::new(Instant::now()));
    let speed = std::cell::RefCell::new(Speed::default());
    let look = |far: Far| {
        if far.missing > 0 && last.get().missing == 0 {
            tracing::info!("PC renderer: {} of the engine's pipelines are not finished for this driver, these programs and this place: the menu waits for them", far.missing);
        }
        last.set(far);
        if looked.get().elapsed().as_millis() >= 500 {
            looked.set(Instant::now());
            beside.look(cores);
        }
        // (The large ones come first: by their number it would seem to stand still for minutes.)
        let part = far.done as f32 / far.work.max(1) as f32;
        let left = if far.work > 0 { speed.borrow_mut().left(Instant::now(), far) } else { None };
        making::at(making::Far::new(far.made.into(), far.missing.into(), part, left), frames::world_drawn());
        roomy_now(&folder, far)
    };
    let (said, whole) = prepare::all(pipelines, pack, &lists, drawn.clone(), threads(cores, false, false), None, &Default::default(), Some(&beside), &look)?;
    if let Some(Err(why)) = pipelines.sure().map(|sure| sure.and_then(finished::Sure::say)) {
        tracing::warn!("PC renderer: what is finished cannot be written down: {why}; the next start looks at it again");
    }
    if whole && let Err(why) = ready.say(Place::among(&driver::files()).as_ref()) {
        tracing::warn!("PC renderer: {}: {why}; the next start looks again", folder.display());
    }
    let end = if whole { "every pipeline is compiled" } else { "what is left is compiled when it is drawn with, or by another start" };
    tracing::info!("PC renderer: {end}, {:.1} minutes: {said}", began.elapsed().as_secs_f64() / 60.0);
    // The player may go on; the rest of compute is made meanwhile.
    making::over();
    beside.rest.store(true, Relaxed);
    beside.look(cores);
    let quiet = |far: Far| {
        if looked.get().elapsed().as_millis() >= 500 {
            looked.set(Instant::now());
            beside.look(cores);
        }
        roomy_now(&folder, far)
    };
    let began = Instant::now();
    let (said, _) = prepare::all(pipelines, pack, &lists, drawn, threads(cores, true, false), None, &Default::default(), Some(&beside), &quiet)?;
    if let Some(Err(why)) = pipelines.sure().map(|sure| sure.and_then(finished::Sure::say)) {
        tracing::warn!("PC renderer: what is finished cannot be written down: {why}; the next start looks at it again");
    }
    tracing::info!("PC renderer: the rest of compute, beside the game, {:.1} minutes: {said}", began.elapsed().as_secs_f64() / 60.0);
    Ok(())
}

/// (Asked for every hundred of them: a question to the disk.)
fn roomy_now(folder: &Path, far: Far) -> bool {
    !far.made.is_multiple_of(100) || far.made == 0 || roomy(folder)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::compiled::tests::folder as test_folder;
    use crate::render::created;

    #[test]
    fn what_was_in_hand_at_a_crash_is_left_out_for_good() {
        let at = test_folder("left");
        std::fs::create_dir_all(&at).unwrap();
        let (one, other) = ([1; HEAD], [2; HEAD]);
        let left = Left::open(&at, &one).unwrap();
        let slots = [7, 8, 9].map(|name| left.begins(name).unwrap());
        assert_eq!(slots, [0, 1, 2]);
        left.ends(slots[1]);
        assert!(!left.is_out(7), "only the next start knows");
        // It crashes.
        drop(left);
        let left = Left::open(&at, &one).unwrap();
        assert_eq!([7, 8, 9].map(|name| left.is_out(name)), [false; 3], "somebody may just have ended the game");
        // Again, with both of them.
        for name in [7, 9] {
            left.begins(name).unwrap();
        }
        drop(left);
        let left = Left::open(&at, &one).unwrap();
        assert_eq!([7, 8, 9].map(|name| left.is_out(name)), [true, false, true]);
        assert_eq!(left.begins(10), Some(0));
        // This one ends in good order, in the middle of it.
        left.over();
        assert_eq!(left.begins(11), None);
        left.ends(0);
        drop(left);
        let left = Left::open(&at, &one).unwrap();
        assert_eq!([7, 9, 10, 11].map(|name| left.is_out(name)), [true, true, false, false]);
        drop(left);
        for _ in 0..2 {
            Left::open(&at, &one).unwrap().begins(12);
        }
        let left = Left::open(&at, &one).unwrap();
        assert_eq!([7, 9, 12].map(|name| left.is_out(name)), [true; 3]);
        drop(left);
        // Another driver begins anew.
        assert!(!Left::open(&at, &other).unwrap().is_out(7));
        let _ = std::fs::remove_dir_all(&at);
    }

    #[test]
    fn more_threads_than_there_are_places_do_no_harm() {
        let at = test_folder("slots");
        std::fs::create_dir_all(&at).unwrap();
        let left = Left::open(&at, &[1; HEAD]).unwrap();
        assert_eq!((1..=SLOTS as Name + 1).filter_map(|name| left.begins(name)).count(), SLOTS);
        drop(left);
        let _ = std::fs::remove_dir_all(&at);
    }

    #[test]
    fn few_threads_beside_the_world_and_one_where_memory_is_short() {
        assert_eq!([4, 12, 16, 64].map(|cores| threads(cores, false, false)), [2, 10, 14, MOST]);
        assert_eq!([4, 12, 16, 64].map(|cores| threads(cores, true, false)), [1, 2, 2, 2]);
        assert_eq!([threads(16, false, true), threads(16, true, true), threads(1, false, false)], [1, 1, 1]);
    }

    /// With the game's own programs and the card: `CLANCY_NATIVE_TEST_STEPS` processes one after another compile a part of the engine's list as the game does
    /// at its menu. All but the last end as the game does in the middle of it (`CLANCY_NATIVE_TEST_AMID` were made). Each says how much was missing.
    #[test]
    #[ignore = "a measurement: needs the game's programs and a list no run had before (CLANCY_NATIVE_TEST_EVERY)"]
    fn processes_go_on_where_the_last_one_ended() {
        const STEP: &str = "CLANCY_NATIVE_TEST_STEP";
        let var = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name}")).parse::<u32>().unwrap();
        // (Its name has the process in it.)
        let at = std::env::var_os("CLANCY_NATIVE_TEST_AT").map_or_else(|| test_folder("goes-on"), Into::into);
        if let Ok(step) = std::env::var(STEP) {
            let amid = step.parse::<u32>().unwrap();
            let gpu = crate::render::testgpu::Gpu::get().expect("a card");
            let pack = Arc::new(Pack::open(&crate::render::pack::tests::real()).unwrap());
            let head = compiled::card(&gpu.device).unwrap();
            let kept = compiled::Compiled::open(&at.join("kept"), head).unwrap();
            let pipelines = Pipelines::with(&gpu.device, pack.clone(), 0, Some(kept)).unwrap();
            pipelines.finishes(prepare::finished(&gpu.device, Some(&at.join("kept"))));
            let beside = Beside { left: Arc::new(Left::open(&at, &head).unwrap()), now: AtomicUsize::new(0), rest: AtomicBool::new(false) };
            beside.look(16);
            let before = Memory::now().unwrap().own;
            let (began, last) = (Instant::now(), Cell::new(Far::default()));
            let look = |far: Far| {
                last.set(far);
                if amid > 0 && far.made >= amid {
                    beside.left.over();
                    println!("STEP {} were missing, ended behind {}, {:.1} s", far.missing, far.made, began.elapsed().as_secs_f64());
                    crate::system::gone(0);
                }
                true
            };
            let (_, whole) = prepare::all(&pipelines, &pack, &[at.join("list")], created::pipelines(&at.join("list")).unwrap().into_iter().map(|of| (of, false)).collect(), 14, None, &Default::default(), Some(&beside), &look).unwrap();
            pipelines.sure().expect("Windows keeps something").unwrap().say().unwrap();
            let more = (Memory::now().unwrap().own.saturating_sub(before)) >> 20;
            println!("STEP {} were missing, whole: {whole}, {:.1} s, {more} MiB more", last.get().missing, began.elapsed().as_secs_f64());
            return;
        }
        std::fs::create_dir_all(at.join("kept")).unwrap();
        let engine = crate::render::pack::tests::real().with_extension("pipelines");
        println!("{} pipelines", prepare::tests::some_of(&engine, var("CLANCY_NATIVE_TEST_EVERY") as usize, 5000, &at.join("list")));
        for step in 1..=var("CLANCY_NATIVE_TEST_STEPS") {
            let amid = if step < var("CLANCY_NATIVE_TEST_STEPS") - 1 { var("CLANCY_NATIVE_TEST_AMID") } else { 0 };
            let mut other = std::process::Command::new(std::env::current_exe().unwrap());
            other.args(["--exact", "render::beside::tests::processes_go_on_where_the_last_one_ended", "--ignored", "--nocapture", "--test-threads=1"]);
            let said = other.env(STEP, amid.to_string()).env("CLANCY_NATIVE_TEST_AT", &at).output().unwrap();
            let said = String::from_utf8_lossy(&said.stdout).into_owned();
            println!("{}", said.lines().find_map(|l| l.find("STEP").map(|at| l[at..].to_owned())).unwrap_or(said));
        }
        let _ = std::fs::remove_dir_all(&at);
    }
}
