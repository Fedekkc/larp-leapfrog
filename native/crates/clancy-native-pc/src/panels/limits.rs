//! What limits the frames (F2), and what the player can do about it. From Clancy's overlay (`overlay/display.rs`, `advice`).
use super::figures::Figures;
use super::page::*;
use clancy_native_core::i18n;

/// What is known besides the figures.
#[derive(Clone, Copy, Default, Debug)]
pub(super) struct Also {
    /// So many frames a second are wanted at the most.
    pub(super) most: Option<u32>,
    /// Because the screen shows no more, and the player wants it so.
    pub(super) for_screen: bool,
    /// What Windows can still promise: memory and page file.
    pub(super) promise: Option<u64>,
    /// Milliseconds Reflex holds each frame back, if it is on.
    pub(super) reflex: Option<f32>,
    /// The memory runs slower than it is made for.
    pub(super) slow_memory: Option<(u16, u16)>,
}

impl Also {
    pub(super) fn now() -> Also {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        // SAFETY: a question with a structure that says how large it is.
        let promise = unsafe {
            let mut all: MEMORYSTATUSEX = std::mem::zeroed();
            all.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
            (GlobalMemoryStatusEx(&mut all) != 0).then_some(all.ullAvailPageFile)
        };
        Also { most: crate::render::frames::most(), for_screen: crate::render::frames::screen_holds(), promise, reflex: crate::render::reflex::holds(), slow_memory: crate::advice::slow_memory() }
    }
}

/// Each thing, and what helps, the gravest first.
fn causes(f: &Figures, also: &Also) -> Vec<(String, String)> {
    /// The card counts as busy all the time from here on (percent).
    const BUSY: f32 = 93.0;
    /// From here on a frame is hardly longer than the card's work in it.
    const NEARLY: f32 = 80.0;
    /// Held back for so much of a frame, the processor has time left: it is the card that is waited for.
    const HELD: f32 = 0.25;
    let mut all = Vec::new();
    let Some(frame) = f.frame.filter(|&ms| ms > 0.0) else { return all };
    let mut say = |what: &str, figures: &[&dyn std::fmt::Display]| {
        // (What helps with a card Reflex waits for is what helps with a busy one.)
        let helps = if what == "limits.reflex" { "limits.card.help".to_owned() } else { format!("{what}.help") };
        all.push((i18n::format(what, figures), i18n::text(&helps).to_owned()));
    };
    if let Some(left) = also.promise.filter(|&left| left < 2 << 30) {
        say("limits.windows", &[&format!("{:.1}", left as f64 / f64::from(1 << 30))]);
    }
    let most = also.most.filter(|&most| 1000.0 / frame >= 0.95 * most as f32);
    if f.waiting > 0 {
        say("limits.pipelines", &[&f.waiting]);
    }
    match (most, f.card) {
        (Some(most), _) if also.for_screen => {
            say("limits.screen", &[&most]);
        }
        (Some(most), _) => say("limits.cap", &[&most]),
        (None, Some(busy)) if busy >= BUSY => say("limits.card", &[&format!("{busy:.0}")]),
        (None, Some(busy)) if busy >= NEARLY && also.reflex.is_some_and(|ms| ms >= HELD * frame) => {
            let held = also.reflex.unwrap_or_default();
            say("limits.reflex", &[&format!("{busy:.0}"), &format!("{held:.0}")]);
        }
        (None, Some(busy)) if busy >= NEARLY => {
            say("limits.both", &[&format!("{busy:.0}")]);
        }
        (None, Some(busy)) if f.waiting == 0 => {
            say("limits.cpu", &[&format!("{busy:.0}")]);
        }
        _ => {}
    }
    // (What only stays on the card for later goes as soon as anything needs the room.)
    if let Some([has, may]) = f.card_memory.filter(|&[has, may]| may > 0 && has.saturating_sub(f.card_later) >= may / 100 * 97) {
        let [has, may] = [has, may].map(|n| n as f64 / f64::from(1 << 30));
        say("limits.vram", &[&format!("{has:.1}"), &format!("{may:.1}")]);
    }
    if let Some((runs, made_for)) = also.slow_memory {
        say("limits.ram", &[&runs, &made_for]);
    }
    all
}

pub(super) fn page(f: &Figures, also: &Also) -> Page {
    const MARGIN: f32 = 0.9;
    let causes = causes(f, also);
    // (As wide as the longest line needs, in any language: a little more than half its height a letter.)
    let longest = causes.iter().map(|(what, helps)| (what.chars().count() as f32).max(helps.chars().count() as f32 * 0.85 + 1.6)).fold(0.0, f32::max);
    let width = (longest * 0.54 + 2.0 * MARGIN).clamp(34.0, 52.0);
    let inside = width - 2.0 * MARGIN;
    let mut p = Page::wide(width);
    p.more(0.35);
    let y = p.more(1.7);
    let rate = f.frame.filter(|&ms| ms > 0.0).map_or("- fps".into(), |ms| format!("{:.0} fps   {ms:.1} ms", 1000.0 / ms));
    p.words([MARGIN, y], [inside, 1.7], i18n::text("limits.title").to_owned(), How::of(VALUE).bold());
    p.words([MARGIN, y], [inside, 1.7], rate, How::of(TEXT).at(Side::Right));
    if causes.is_empty() {
        let y = p.more(1.45);
        p.words([MARGIN, y], [inside, 1.45], i18n::text("limits.unknown").to_owned(), How::of(QUIET));
    }
    for (what, helps) in causes {
        let y = p.more(1.45);
        p.words([MARGIN, y], [inside, 1.45], what, How::of(TEXT));
        let y = p.more(1.45);
        p.words([MARGIN + 0.8, y], [inside - 0.8, 1.45], helps, How::of(QUIET).em(0.85));
    }
    p.more(0.5);
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_limit_is_named() {
        i18n::initialize(Some("en"));
        let first = |f: &Figures, also: &Also| causes(f, also).first().map(|(what, _)| what.clone()).unwrap_or_default();
        let f = Figures { frame: Some(20.0), card: Some(98.0), ..Figures::default() };
        assert!(first(&f, &Also::default()).starts_with("The graphics card"));
        assert!(first(&Figures { card: Some(60.0), ..f.clone() }, &Also::default()).starts_with("The processor"));
        assert!(first(&Figures { card: Some(88.0), ..f.clone() }, &Also::default()).starts_with("The graphics card and the processor"));
        let nearly = Figures { card: Some(88.0), ..f.clone() };
        assert!(first(&nearly, &Also { reflex: Some(12.0), ..Also::default() }).starts_with("The graphics card, busy 88%: Reflex holds"));
        assert!(first(&nearly, &Also { reflex: Some(1.0), ..Also::default() }).starts_with("The graphics card and the processor"));
        assert!(first(&f, &Also { most: Some(50), ..Also::default() }).starts_with("The limit of 50"));
        assert!(first(&f, &Also { most: Some(50), for_screen: true, ..Also::default() }).starts_with("The screen's rate: 50"));
        assert!(first(&f, &Also { most: Some(60), ..Also::default() }).starts_with("The graphics card"));
        assert!(first(&f, &Also { promise: Some(1 << 30), ..Also::default() }).starts_with("Windows has only 1.0 GB"));
        let full = Figures { waiting: 3, card_memory: Some([98, 100].map(|n| n << 26)), ..f };
        let all = causes(&full, &Also::default());
        assert_eq!((all.len(), all[0].0.as_str()), (3, "Graphics programs are being made (3)"));
        assert_eq!(causes(&Figures { card_later: 2 << 26, ..full }, &Also::default()).len(), 2, "two of the hundred only stay for later");
        // (Without a frame nothing is known.)
        assert!(page(&Figures::default(), &Also::default()).text().contains(&"Not known yet"));
    }

    /// The page in four languages as PPM pictures (`CLANCY_TEST_PICTURES`: a folder), on grey, at 1440 lines.
    #[test]
    #[ignore = "pictures to look at"]
    fn its_pictures() {
        let to = std::path::PathBuf::from(std::env::var("CLANCY_TEST_PICTURES").unwrap());
        let f = Figures { frame: Some(20.0), card: Some(88.0), card_memory: Some([98, 100].map(|n| n << 26)), ..Figures::default() };
        let also = Also { reflex: Some(12.0), promise: Some(1 << 30), slow_memory: Some((4800, 6000)), ..Also::default() };
        for language in ["pt-BR", "fr", "de", "ru"] {
            i18n::set_language(Some(language));
            let (size, texels) = crate::panels::paint::paint(&page(&f, &also), 1440.0 / 64.0).unwrap();
            let texel = |t: &u32| [16, 8, 0].map(|shift| ((t >> shift & 255) + 90 * (255 - (t >> 24)) / 255).min(255) as u8);
            let head = format!("P6 {} {} 255\n", size[0], size[1]).into_bytes();
            std::fs::write(to.join(format!("limits-{language}.ppm")), head.into_iter().chain(texels.iter().flat_map(texel)).collect::<Vec<u8>>()).unwrap();
        }
    }
}
