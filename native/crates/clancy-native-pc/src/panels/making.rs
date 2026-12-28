//! How far the pipelines are that are made while the game is at its menu (`render/beside.rs`): a card in the middle of the top of the picture, as
//! Clancy has always shown it. Until they are done the game hears no keys, as long as it gets on.
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

use super::f1::i18n;
use super::page::{Colour, How, Page, Side};
use super::{Event, lock, tell};

const RED: Colour = [229, 57, 53];
const WHITE: Colour = [242, 243, 246];
const QUIET: Colour = [148, 153, 162];
const TRACK: Colour = [36, 37, 41];

/// Of fewer nobody is told.
const SHOWN_FROM: u64 = 10;
/// None was made for so long: the player is held no longer, whatever the driver is at.
const STUCK: Duration = Duration::from_secs(180);
/// How often the card is painted anew at most.
const EVERY: Duration = Duration::from_millis(250);

/// How far it is, and since when.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) struct Far {
    made: u64,
    of: u64,
    /// Thousandths of the work, which is what takes the time.
    part: u32,
    /// Minutes, begun ones too.
    left: Option<u32>,
}

impl Far {
    pub(crate) fn new(made: u64, of: u64, part: f32, left: Option<Duration>) -> Far {
        Far { made, of, part: (part.clamp(0.0, 1.0) * 1000.0) as u32, left: left.map(|left| (left.as_secs_f32() / 60.0).ceil().max(1.0) as u32) }
    }
}

struct Now {
    far: Far,
    /// When the last one was made.
    since: Instant,
    painted: Option<Instant>,
}

static NOW: Mutex<Option<Now>> = Mutex::new(None);
static HOLDS: AtomicBool = AtomicBool::new(false);
static SHOWN: Mutex<Option<Far>> = Mutex::new(None);

/// Whether the keys and pads are kept from the game.
pub(crate) fn holds() -> bool {
    HOLDS.load(Relaxed)
}

/// Nothing is counted yet: from here on the player is told that the game waits, all the same.
const QUIET_FOR: Duration = Duration::from_secs(1);

/// While the keys are held and nobody has counted yet: the player sees why, and is let go when that takes too long. `false`: there is no more to look at.
fn uncounted() -> bool {
    let since = match &*lock(&NOW) {
        Some(now) if holds() && now.far.of == 0 => now.since.elapsed(),
        _ => return false,
    };
    if since >= STUCK {
        HOLDS.store(false, Relaxed);
        tracing::warn!("PC renderer: nobody said for {} s which pipelines are missing: the player may go on", STUCK.as_secs());
        show(None);
        return false;
    }
    if since >= QUIET_FOR {
        show(Some(Far::default()));
    }
    true
}

/// It is to be looked at whether something is missing. (`CLANCY_NATIVE_RENDER_HOLD=0`: the player may go on meanwhile.)
pub(crate) fn begins() {
    *lock(&NOW) = Some(Now { far: Far::default(), since: Instant::now(), painted: None });
    HOLDS.store(!std::env::var("CLANCY_NATIVE_RENDER_HOLD").is_ok_and(|v| v.trim() == "0"), Relaxed);
    let watch = || while uncounted() { std::thread::sleep(EVERY) };
    if let Err(why) = std::thread::Builder::new().name("pc-making".into()).spawn(watch) {
        // (Nobody would let the player go.)
        tracing::warn!("PC renderer: a thread: {why}");
        HOLDS.store(false, Relaxed);
    }
}

/// So many are made of so many. In the world (`played`) nobody is told.
pub(crate) fn at(far: Far, played: bool) {
    let mut now = lock(&NOW);
    let Some(now) = now.as_mut() else { return };
    let t = Instant::now();
    if (far.made, far.of) != (now.far.made, now.far.of) {
        now.since = t;
    }
    now.far = far;
    if holds() && (played || t - now.since >= STUCK) {
        HOLDS.store(false, Relaxed);
        if !played {
            tracing::warn!("PC renderer: none of the {} pipelines that are left was made for {} s: the player may go on", far.of - far.made, STUCK.as_secs());
        }
    }
    if far.of == 0 {
        // ([`uncounted`] has the say.)
        return;
    }
    let shown = Some(far).filter(|far| holds() && far.of >= SHOWN_FROM);
    if shown.is_some() && now.painted.is_some_and(|then| t - then < EVERY) {
        return;
    }
    now.painted = Some(t);
    show(shown);
}

/// The player may go on.
pub(crate) fn over() {
    HOLDS.store(false, Relaxed);
    *lock(&NOW) = None;
    show(None);
}

fn show(far: Option<Far>) {
    if std::mem::replace(&mut *lock(&SHOWN), far) != far {
        tell(Event::Changed);
    }
}

/// The card, as it is painted.
#[derive(Default)]
pub(super) struct Card(Option<Far>);

impl Card {
    /// Whether it is another one than before.
    pub(super) fn turn(&mut self) -> bool {
        let far = *lock(&SHOWN);
        std::mem::replace(&mut self.0, far) != far
    }

    pub(super) fn page(&self) -> Option<Page> {
        self.0.map(page)
    }
}

fn page(Far { made, of, part, left }: Far) -> Page {
    const MARGIN: f32 = 1.0;
    const WIDE: f32 = 30.0;
    const ROOM: f32 = WIDE - 2.0 * MARGIN;
    let share = part as f32 / 1000.0;
    let mut p = Page::wide(WIDE);
    p.more(0.6);
    let y = p.more(1.6);
    p.words([MARGIN, y], [5.0, 1.6], "CLANCY", How::of(RED).em(0.85).bold());
    p.words([MARGIN + 4.6, y], [14.4, 1.6], i18n::text("making.title"), How::of(WHITE).bold());
    if of > 0 {
        p.words([WIDE - MARGIN - 9.0, y], [9.0, 1.6], format!("{made} / {of}  {:.0}%", (share * 100.0).floor()), How::of(WHITE).at(Side::Right));
    }
    p.more(0.3);
    let y = p.more(0.34);
    p.fill([MARGIN, y], [ROOM, 0.34], TRACK);
    if share > 0.0 {
        p.fill([MARGIN, y], [ROOM * share, 0.34], RED);
    }
    p.more(0.3);
    let y = p.more(1.4);
    p.words([MARGIN, y], [ROOM, 1.4], i18n::text("making.hint"), How::of(QUIET).em(0.8));
    // (On a line of its own: beside the hint there is no room for it in most languages. Kept free until it is known, or the card would jump.)
    if of > 0 {
        let y = p.more(1.3);
        if let Some(left) = left {
            p.words([MARGIN, y], [ROOM, 1.3], i18n::format("preload.progress.minutes_left", &[&left]), How::of(QUIET).em(0.8));
        }
    }
    p.more(0.5);
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panels::page::Mark;

    #[test]
    fn it_says_how_far_it_is() {
        let bar = |p: &Page| p.marks.iter().find_map(|m| if let Mark::Box { size, colour: RED, .. } = m { Some(size[0]) } else { None });
        let half = page(Far::new(1999, 4000, 0.4999, Some(Duration::from_secs(61))));
        assert!(half.text().contains(&"CLANCY") && half.text().contains(&"1999 / 4000  49%"), "{:?}", half.text());
        assert!(half.text().iter().any(|t| t.contains('2') && !t.contains("1999")), "two minutes: {:?}", half.text());
        // No two texts share a line but the title's, whose three have a place each.
        let mut lines: Vec<f32> = half.marks.iter().filter_map(|m| if let Mark::Words { at, .. } = m { Some(at[1]) } else { None }).collect();
        lines.dedup();
        assert_eq!(lines.len(), 3, "{lines:?}");
        assert_eq!(bar(&page(Far::new(0, 4000, 0.0, None))), None);
        assert_eq!(bar(&page(Far::new(7, 4000, 0.5, None))), Some(14.0));
        assert_eq!(bar(&page(Far::new(4000, 4000, 1.0, None))), Some(28.0));
    }

    /// (One test for all of it: there is one card.)
    #[test]
    fn the_player_is_held_until_it_is_done_or_stands_still() {
        assert!(!holds());
        begins();
        assert!(holds(), "nobody knows yet whether something is missing");
        let at = |made, of, played| super::at(Far::new(made, of, 0.0, None), played);
        at(0, 0, false);
        assert_eq!(*lock(&SHOWN), None);
        // Whoever holds the keys says so, also before anything is counted, and not for ever.
        let ago = |past: Duration| lock(&NOW).as_mut().unwrap().since = Instant::now().checked_sub(past).unwrap();
        ago(QUIET_FOR);
        assert!(uncounted() && *lock(&SHOWN) == Some(Far::default()));
        assert!(!page(Far::default()).text().iter().any(|t| t.contains('%')), "no numbers nobody knows");
        ago(STUCK);
        assert!(!uncounted() && !holds() && lock(&SHOWN).is_none());
        over();
        begins();
        at(3, 9, false);
        assert_eq!((holds(), *lock(&SHOWN)), (true, None), "too few to talk about");
        over();
        begins();
        at(5, 4000, false);
        assert_eq!(*lock(&SHOWN), Some(Far::new(5, 4000, 0.0, None)));
        let mut card = Card::default();
        assert!(card.turn() && !card.turn() && card.page().is_some());
        // It stands still.
        lock(&NOW).as_mut().unwrap().since = Instant::now().checked_sub(STUCK).unwrap();
        at(5, 4000, false);
        assert_eq!((holds(), *lock(&SHOWN)), (false, None));
        over();
        // Somebody is in the world already.
        begins();
        at(5, 4000, true);
        assert_eq!((holds(), *lock(&SHOWN)), (false, None));
        over();
        at(6, 4000, false);
        assert_eq!((holds(), *lock(&SHOWN)), (false, None));
    }

    /// The card as a PPM picture (`CLANCY_NATIVE_TEST_PICTURE`), on grey, at 1440 lines.
    #[test]
    #[ignore = "a picture to look at"]
    fn its_picture() {
        let (size, texels) = crate::panels::paint::paint(&page(Far::new(161, 11418, 0.24, Some(Duration::from_secs(290)))), 1440.0 / 64.0).unwrap();
        let over = |t: u32| {
            let of = |shift: u32| t >> shift & 255;
            let left = 255 - of(24);
            [16, 8, 0].map(|shift| (of(shift) + 90 * left / 255).min(255) as u8)
        };
        let head = format!("P6 {} {} 255\n", size[0], size[1]).into_bytes();
        std::fs::write(std::env::var("CLANCY_NATIVE_TEST_PICTURE").unwrap(), head.into_iter().chain(texels.iter().flat_map(|&t| over(t))).collect::<Vec<u8>>()).unwrap();
    }
}
