//! Per-build addresses in known title builds.
//!
//! Only per-build offsets live here (nothing of the title
//! itself). Every lookup checks the build's hash first.

/// First 16 hex digits of the BLAKE3 of the Series X 1.0.2.1 executable.
const BUILD_1_0_2_1: &str = "b99f876b74d4a77f";

/// The watchdog's heartbeat (title+0x71b6338): a time three of the title's
/// functions store there as it advances. The watchdog thread looks at it
/// once a second and ends the process when it has not changed for 30 looks
/// in a row, or when a section the title marked as GPU work has been open
/// for 300 s (the loop's first form only). The handler it calls decodes
/// "GPU Loc Sig" and writes 0x4d8bd421 to address 0: the kill the crash
/// reports show. Only the watchdog reads the heartbeat, and only to see
/// whether it changed, so a value written to it from outside counts as
/// the title advancing.
const HEARTBEAT: usize = 0x71b6338;

/// The address of the title's watchdog heartbeat ([`HEARTBEAT`]) in the
/// image at `base` whose original BLAKE3 is `hash`; `None` for another build.
pub fn watchdog_heartbeat(base: usize, hash: &blake3::Hash) -> Option<usize> {
    hash.to_hex().starts_with(BUILD_1_0_2_1).then_some(base + HEARTBEAT)
}

/// The watchdog's quit flag (bit 0 of the byte at title+0x71b6340): set,
/// its thread leaves before it counts (found in VIctory-NVIDIA #1428).
const WATCHDOG_QUIT: usize = 0x71b6340;

/// Where the watchdog kills the process (title+0x23cf683):
/// `mov dword ptr [0], 0x4d8bd421`.
const WATCHDOG_TRAP: usize = 0x23cf683;
const WATCHDOG_TRAP_BYTES: [u8; 11] = [0xc7, 0x04, 0x25, 0x00, 0x00, 0x00, 0x00, 0x21, 0xd4, 0x8b, 0x4d];

/// The address of the title's watchdog quit flag ([`WATCHDOG_QUIT`]) in the
/// image at `base` whose original BLAKE3 is `hash`, when the watchdog's trap
/// is where it was found; `None` for another build.
pub fn watchdog_quit_flag(base: usize, hash: &blake3::Hash) -> Option<usize> {
    if !hash.to_hex().starts_with(BUILD_1_0_2_1) {
        return None;
    }
    // SAFETY: inside the mapped image of the build the offsets were read
    // from; code is readable.
    let found = unsafe {
        std::slice::from_raw_parts((base + WATCHDOG_TRAP) as *const u8, WATCHDOG_TRAP_BYTES.len())
    };
    (found == WATCHDOG_TRAP_BYTES).then_some(base + WATCHDOG_QUIT)
}

/// A place where the title ends itself, with what is known of why and what
/// the user can do about it.
pub(crate) struct KnownEnd {
    /// Where in the title: `title+rva`, as the crash report's first line
    /// has it.
    pub rvas: &'static [usize],
    pub cause: &'static str,
    pub what_helps: &'static str,
}

/// The ends of 1.0.2.1 whose cause is known: the table of
/// `docs/troubleshooting-and-crashes.md` (section 3), one entry per heading
/// there, so the crash report can say it where the user reads the address.
/// A test holds the two to the same addresses.
const KNOWN_ENDS: &[KnownEnd] = &[
    KnownEnd {
        rvas: &[0x3e42541],
        cause: "the game folder has no data\\ttdb\\graphics\\ttdb_graphics.ttpf (34,411,776 bytes), so the title's lookup in the graphics texture database fails as it enters the world",
        what_helps: "restore that file from a complete game package, and check that the launcher's game folder is the complete one",
    },
    KnownEnd {
        rvas: &[0x247af2d],
        cause: "the title's check of its UI render-target pool, after `resolution` was set to an output size this build has no pool for",
        what_helps: "set Resolution in the launcher back to the default, or pick one of the sizes it lists",
    },
    KnownEnd {
        rvas: &[0x2473e88],
        cause: "the title's render-target alias pool is full: the render targets it needs at one step (rax) are more than the pool holds (rcx)",
        what_helps: "lower the render size (upscaler Quality or Balanced in the launcher), or turn Ultra quality off",
    },
    KnownEnd {
        rvas: &[0x2219650],
        cause: "when rdx and rdi are 0x882000: the Series S profile has no room for native 1920x1080 DLAA (`upscaler_mode = native`)",
        what_helps: "pick an upscaler mode other than native (Quality or Performance) in the launcher, or play as Series X",
    },
    KnownEnd {
        rvas: &[0x2237178, 0x2237320],
        cause: "the title could not mount its packages: appdata0.rpf is missing, damaged or renamed, or game_scarlett_master.exe is not in the folder of the .rpf files",
        what_helps: "keep game_scarlett_master.exe in the same folder as appdata0.rpf and the other .rpf files, and choose that folder in the launcher",
    },
    KnownEnd {
        rvas: &[0x1ce6e13, 0x29defb1],
        cause: "an extracted .rpf file may be smaller than expected or contain zeros at its expected size after an interrupted copy or extraction",
        what_helps: "compare the .rpf files with a fresh extraction from your verified original archive for the same build; compare size first, then SHA-256 if sizes match",
    },
    KnownEnd {
        rvas: &[0x4dcbc9d],
        cause: "the title could not set up the default playback device, went on without an audio output, and one of its audio command buffers filled",
        what_helps: "set Spatial sound on the playback device once (Windows Settings, System, Sound, the device), then start again; say so in a report if play.log has `hook: audio mix lock not patched`",
    },
    KnownEnd {
        rvas: &[0x2279daa],
        cause: "the title's own streaming deadlock check: it was paused for a scripted prestream while its stream pool was full, which happens when the pool's budget is far below what the title is sized for (6 GB and 8 GB cards, or a low `stream_budget`)",
        what_helps: "set Streaming budget to Automatic in the launcher (never below it); on 6 GB and 8 GB cards play as Series S and lower Texture detail instead",
    },
    KnownEnd {
        rvas: &[0x4da6315],
        cause: "the title could not read its own data: the drive the game is on stopped answering, or a game file is damaged (the read that failed is named below, and in play.log as `dstorage: request failed`)",
        what_helps: "if the drive stopped answering, check its cable or USB port and its health, or move the game to another drive; if a file is damaged, restore it from a complete game package, and test the PC's memory if it comes back",
    },
    KnownEnd {
        rvas: &[0x31f50, 0x3202c],
        cause: "the title's own assertion: a per-frame graphics pool ran out of room, at its top (+0x31f50) or at its bottom (+0x3202c); r12 is the pool, r14 its bottom (its top in the high half), r15 (top) or rsi (bottom) the side asked for",
        what_helps: "no known fix: send the report with play.log, naming the scene, the render size and the card's memory",
    },
    KnownEnd {
        rvas: &[0x5248f91],
        cause: "the title's own assertion: a pool of the objects its worker threads take was full; its allocator (+0x5248d70) reaches it when the free list's head is the empty mark 0x1fffe or the pool has no storage; rcx is the pool, eax the head",
        what_helps: "no known fix: send the report with play.log and how long the session ran",
    },
    KnownEnd {
        rvas: &[0x2215c35, WATCHDOG_TRAP],
        cause: "the game stood still for 30 s and its own watchdog closed it: while loading for the first time it is pipelines being compiled; during play it is usually the graphics card that stopped answering",
        what_helps: "while loading for the first time, start again: the pipelines compiled so far are kept. During play: keep Windows' default GPU timeout (the launcher's Support page), try textures one level lower and update the graphics driver. If it happens every time, send the report. CLANCY_STACKS_AT_KILL=1 shows what stood still; CLANCY_TITLE_WATCHDOG=0 tells the watchdog to quit",
    },
];

/// What is known of an end at `rva` in the image named `image` (the name
/// `PreparedImage::file_name` gives the title's copy, which carries its
/// build); `None` for another module, another build, or a place not in
/// [`KNOWN_ENDS`].
pub(crate) fn known_end(image: &str, rva: usize) -> Option<&'static KnownEnd> {
    if !is_1_0_2_1(image) {
        return None;
    }
    KNOWN_ENDS.iter().find(|end| end.rvas.contains(&rva))
}

/// Whether the module named `image` is the title's copy of build 1.0.2.1
/// (the name `PreparedImage::file_name` gives it, any case).
pub(crate) fn is_1_0_2_1(image: &str) -> bool {
    image
        .to_ascii_lowercase()
        .strip_prefix("clancy-image-")
        .and_then(|rest| rest.strip_suffix(".dll"))
        == Some(BUILD_1_0_2_1)
}

/// The title's script interpreter in 1.0.2.1: one function (`.pdata`
/// `0x3de2550..0x3de9bab`) of which every opcode's handler is a piece. A
/// thread's interpreter context is in `rbp` all through it: its stack
/// pointer at +0x90, its frame at +0x48 (+0x8 the program, +0x10 the
/// arguments, +0x18 the locals). Opcodes that call (`+0x3de6e06`) or make
/// an object (`+0x3de8760`) name a method by a word: the class in the high
/// byte, the method in the low one.
pub(crate) mod script {
    use std::ops::Range;

    pub(crate) const INTERPRETER: Range<usize> = 0x3de2550..0x3de9bab;
    /// `mov edx, [rdx]`: the opcode that reads a 32-bit field through the
    /// address on top of the script's stack. Issues of the videogame mission
    /// (#426 and its eight duplicates) fault here reading 0x2c: the field at
    /// +0x24 of an object that is null. The four opcodes before it (the
    /// same bytes in every report) store a call's result in a field of the
    /// running object, read it back and take that field's address. The call
    /// is class 2's method 3 with that field and an object of class 2 just
    /// made from one of the function's arguments and a constant of the
    /// program: `this.f = method3(this.f, new class2(argument, constant))`.
    pub(crate) const NULL_FIELD_LOAD: usize = 0x3de5030;
    /// The class table: 0x88 bytes a class, +0x28 its methods (32 bytes
    /// each; +0x15 the count of arguments). Class 2 is one of the engine's
    /// own, made at start by the title's code (`+0x3decd53`, 13 methods
    /// described by `+0x5db31c0`): a path, a list of 24-byte parts (two
    /// u32 and 16 bytes) at +0x10. Its method 3 (`+0x1565380`, the work in
    /// `+0x1565460`) looks for the second path at the end of the first and
    /// gives the first without it: null when the first is null or the two
    /// are equal, the first itself when it is not found.
    pub(crate) const CLASSES: usize = 0xabc3cb0;
    pub(crate) const CLASS_SIZE: usize = 0x88;
    /// The functions of each class: 16 bytes a class (u32 room, u32 count,
    /// the address of an array of 8-byte entries the call opcode calls).
    pub(crate) const FUNCTIONS: usize = 0x98c41e0;
    /// The class and methods of [`NULL_FIELD_LOAD`]'s call.
    pub(crate) const NULL_CALL_CLASS: usize = 2;
    pub(crate) const NULL_CALL_METHODS: [usize; 2] = [0, 3];
}

#[cfg(test)]
mod tests {
    use super::*;

    const IMAGE: &str = "clancy-image-b99f876b74d4a77f.dll";

    #[test]
    fn a_known_end_is_found_by_the_title_image_and_address() {
        let end = known_end(IMAGE, 0x2279daa).expect("the streaming deadlock check");
        assert!(end.cause.contains("streaming deadlock check"));
        assert!(end.what_helps.contains("Streaming budget"));
        // Both addresses of one heading give the same entry.
        let boot = known_end(IMAGE, 0x1ce6e13).unwrap();
        assert!(std::ptr::eq(boot, known_end(IMAGE, 0x29defb1).unwrap()));
        assert!(boot.cause.contains("smaller than expected"));
        assert!(boot.cause.contains("zeros at its expected size"));
        assert!(boot.what_helps.contains("verified original archive for the same build"));
        assert!(boot.what_helps.contains("compare size first, then SHA-256"));
        // Windows hands the file name back as the disk has it.
        assert!(known_end("CLANCY-IMAGE-B99F876B74D4A77F.DLL", WATCHDOG_TRAP).is_some());
    }

    #[test]
    fn the_watchdog_end_says_what_the_launcher_says() {
        // The launcher's hint for this end (`hint_load_crash`, texts/en.txt) names the same
        // causes and steps: first-load pipelines, a card that stopped answering during play,
        // Windows' GPU timeout, textures, the driver.
        for rva in [0x2215c35, WATCHDOG_TRAP] {
            let end = known_end(IMAGE, rva).expect("the watchdog");
            assert!(end.cause.contains("stood still for 30 s and its own watchdog closed it"));
            assert!(end.cause.contains("pipelines being compiled"));
            assert!(end.cause.contains("graphics card that stopped answering"));
            assert!(!end.cause.contains("slow disk"));
            assert!(end.what_helps.contains("start again"));
            assert!(end.what_helps.contains("Windows' default GPU timeout"));
            assert!(end.what_helps.contains("textures one level lower"));
            assert!(end.what_helps.contains("update the graphics driver"));
            assert!(end.what_helps.contains("send the report"));
        }
        let hint = include_str!("../../../apps/clancy-launcher/texts/en.txt")
            .lines()
            .find_map(|l| l.strip_prefix("hint_load_crash = "))
            .expect("the launcher's hint");
        for words in [
            "stood still for 30 s and its own watchdog closed it",
            "pipelines being compiled",
            "graphics card that stopped answering",
            "Windows' default GPU timeout",
            "textures one level lower",
            "update the graphics driver",
            "send the report",
        ] {
            assert!(hint.contains(words), "the launcher's hint_load_crash no longer says {words:?}");
        }
    }

    #[test]
    fn another_module_build_or_address_is_not_known() {
        // The same number in a module of ours, or in the host's, is not the title's.
        assert!(known_end("clancy.exe", 0x2279daa).is_none());
        assert!(known_end("ntdll.dll", 0x2279daa).is_none());
        // Another build of the title has other code there.
        assert!(known_end("clancy-image-0000000000000000.dll", 0x2279daa).is_none());
        assert!(known_end("clancy-image-b99f876b74d4a77f.dll.bak", 0x2279daa).is_none());
        // An address beside a known one.
        assert!(known_end(IMAGE, 0x2279dab).is_none());
        assert!(known_end(IMAGE, 0).is_none());
    }

    #[test]
    fn every_entry_says_a_cause_and_what_helps_once_per_address() {
        let mut seen = Vec::new();
        for end in KNOWN_ENDS {
            assert!(!end.rvas.is_empty());
            assert!(!end.cause.is_empty() && !end.what_helps.is_empty());
            for rva in end.rvas {
                assert!(!seen.contains(rva), "{rva:#x} is listed twice");
                seen.push(*rva);
            }
        }
    }

    /// The addresses in the headings of section 3 of the troubleshooting
    /// page (`### `+0x3e42541` — ...`, with `or` between two).
    fn documented() -> Vec<usize> {
        let page = include_str!("../../../docs/troubleshooting-and-crashes.md");
        let mut rvas = Vec::new();
        for heading in page.lines().filter(|l| l.starts_with("### `+0x")) {
            let title = heading.split('\u{2014}').next().unwrap();
            for part in title.split('`').filter_map(|p| p.strip_prefix("+0x")) {
                rvas.push(usize::from_str_radix(part, 16).expect(heading));
            }
        }
        rvas
    }

    #[test]
    fn the_table_and_the_troubleshooting_page_name_the_same_addresses() {
        let mut documented = documented();
        let mut known: Vec<usize> = KNOWN_ENDS
            .iter()
            .flat_map(|end| end.rvas.iter().copied())
            .collect();
        documented.sort_unstable();
        known.sort_unstable();
        assert!(
            documented.len() >= 12,
            "the page's headings were not read: {documented:x?}"
        );
        assert_eq!(
            known, documented,
            "an address is in KNOWN_ENDS or in docs/troubleshooting-and-crashes.md (section 3) but not in both"
        );
    }
}
