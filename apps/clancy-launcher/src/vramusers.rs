//! larp-leapfrog 3: who else holds the graphics card's memory as PLAY is pressed. On a card of 8 GB a browser or a recorder that holds 600 MiB or
//! more is what Windows makes room for by moving the game's own memory out of the card. It is only said: no process is touched, or even opened.
//!
//! The numbers are Windows' own performance counters (`GPU Process Memory(*)\Dedicated Usage`, the Task Manager's "Dedicated GPU memory" column),
//! one for each process and card. `CLANCY_FORK_VRAM_WARN=0` turns the question off; a number there is another limit in MiB.

use std::collections::HashMap;
use std::time::Duration;

const SWITCH: &str = "CLANCY_FORK_VRAM_WARN";
/// From this on it is said (MiB, all other processes together).
const USUAL_MIB: u64 = 600;
/// So many processes are named.
const NAMED: usize = 5;
/// The counters are asked on a thread of their own, and PLAY waits no longer than this for them.
const PATIENCE: Duration = Duration::from_secs(2);

/// One other process: its name and what it holds of the card's memory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct User {
    pub name: String,
    pub pid: u32,
    pub mib: u64,
}

/// What all others hold together, and those that hold most.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Others {
    pub mib: u64,
    pub most: Vec<User>,
}

impl Others {
    /// A line for each that is named.
    pub fn lines(&self) -> String {
        self.most.iter().map(|u| format!("{}: {} MiB", u.name, u.mib)).collect::<Vec<_>>().join("\n")
    }
}

/// The limit by what the switch says; `None`: nothing is asked.
fn limit(asked: Option<&str>) -> Option<u64> {
    match asked.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("0" | "off" | "false" | "no") => None,
        Some(v) => Some(v.parse().ok().filter(|&n| n > 1).unwrap_or(USUAL_MIB)),
        None => Some(USUAL_MIB),
    }
}

/// The process and the card of a counter's instance: `pid_4242_luid_0x00000000_0x0000C5A1_phys_0`.
fn instance(name: &str) -> Option<(u32, &str)> {
    let (pid, rest) = name.strip_prefix("pid_")?.split_once("_luid_")?;
    Some((pid.parse().ok()?, rest.split_once("_phys_").map_or(rest, |(luid, _)| luid)))
}

/// What is said of these counters (instance, bytes): of the card most memory is in use of, all processes but `own`, if they hold `limit` MiB.
fn told(counters: &[(String, u64)], names: &HashMap<u32, String>, own: &[u32], limit: u64) -> Option<Others> {
    let mut cards: HashMap<&str, HashMap<u32, u64>> = HashMap::new();
    for (name, bytes) in counters {
        if let Some((pid, card)) = instance(name) {
            *cards.entry(card).or_default().entry(pid).or_default() += bytes;
        }
    }
    let card = cards.into_values().max_by_key(|c| c.values().sum::<u64>())?;
    let mut all: Vec<(u32, u64)> = card.into_iter().filter(|(pid, _)| !own.contains(pid)).collect();
    let mib = all.iter().map(|(_, bytes)| bytes).sum::<u64>() >> 20;
    if mib < limit {
        return None;
    }
    all.sort_by_key(|&(pid, bytes)| (std::cmp::Reverse(bytes), pid));
    let user = |(pid, bytes): (u32, u64)| User { name: names.get(&pid).cloned().unwrap_or_else(|| format!("pid {pid}")), pid, mib: bytes >> 20 };
    Some(Others { mib, most: all.into_iter().take(NAMED).map(user).filter(|u| u.mib > 0).collect() })
}

/// The others, where they hold as much as is worth a word. Said once for each start of the launcher: PLAY pressed again goes on.
pub fn ask_once() -> Option<Others> {
    static SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    // (No test asks this PC.)
    if cfg!(test) || SAID.load(std::sync::atomic::Ordering::Relaxed) {
        return None;
    }
    let limit = limit(std::env::var(SWITCH).ok().as_deref())?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(counters().and_then(|all| told(&all, &names(), &[std::process::id()], limit)));
    });
    let others = rx.recv_timeout(PATIENCE).ok().flatten()?;
    SAID.store(true, std::sync::atomic::Ordering::Relaxed);
    Some(others)
}

/// Every instance of the counter with its bytes; `None` where Windows does not have it.
fn counters() -> Option<Vec<(String, u64)>> {
    use windows_sys::Win32::System::Performance::{
        PDH_CSTATUS_NEW_DATA, PDH_CSTATUS_VALID_DATA, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_LARGE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA, PdhAddEnglishCounterW,
        PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW,
    };
    struct Query(PDH_HQUERY);
    impl Drop for Query {
        fn drop(&mut self) {
            // SAFETY: a query of ours, closed once.
            unsafe { PdhCloseQuery(self.0) };
        }
    }
    let path: Vec<u16> = r"\GPU Process Memory(*)\Dedicated Usage".encode_utf16().chain([0]).collect();
    // SAFETY: plain questions with places for the answers; the list is as long as Windows asked for, and the names in it are read while it lives.
    unsafe {
        let mut query: PDH_HQUERY = std::ptr::null_mut();
        if PdhOpenQueryW(std::ptr::null(), 0, &mut query) != 0 {
            return None;
        }
        let query = Query(query);
        let mut counter: PDH_HCOUNTER = std::ptr::null_mut();
        if PdhAddEnglishCounterW(query.0, path.as_ptr(), 0, &mut counter) != 0 || PdhCollectQueryData(query.0) != 0 {
            return None;
        }
        let (mut bytes, mut count) = (0u32, 0u32);
        if PdhGetFormattedCounterArrayW(counter, PDH_FMT_LARGE, &mut bytes, &mut count, std::ptr::null_mut()) != PDH_MORE_DATA {
            return None;
        }
        // (The names lie behind the items, in the same memory.)
        let mut items = vec![PDH_FMT_COUNTERVALUE_ITEM_W::default(); (bytes as usize).div_ceil(size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>())];
        if PdhGetFormattedCounterArrayW(counter, PDH_FMT_LARGE, &mut bytes, &mut count, items.as_mut_ptr()) != 0 {
            return None;
        }
        let mut all = Vec::with_capacity(count as usize);
        for item in items.iter().take(count as usize) {
            if !matches!(item.FmtValue.CStatus, PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA) || item.szName.is_null() {
                continue;
            }
            let len = (0..256).take_while(|&i| *item.szName.add(i) != 0).count();
            let name = String::from_utf16_lossy(std::slice::from_raw_parts(item.szName, len));
            all.push((name, u64::try_from(item.FmtValue.Anonymous.largeValue).unwrap_or(0)));
        }
        Some(all)
    }
}

/// The names of the processes there are.
fn names() -> HashMap<u32, String> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
    let mut found = HashMap::new();
    // SAFETY: a snapshot of our own, walked with a sized entry and closed.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return found;
        }
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snap, &mut entry) != 0;
        while more {
            let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
            found.insert(entry.th32ProcessID, String::from_utf16_lossy(&entry.szExeFile[..len]));
            more = Process32NextW(snap, &mut entry) != 0;
        }
        CloseHandle(snap);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: u64 = 1 << 20;

    fn at(pid: u32, card: &str, mib: u64) -> (String, u64) {
        (format!("pid_{pid}_luid_0x00000000_{card}_phys_0"), mib * MIB)
    }

    #[test]
    fn a_counters_name_says_the_process_and_the_card() {
        assert_eq!(instance("pid_4242_luid_0x00000000_0x0000C5A1_phys_0"), Some((4242, "0x00000000_0x0000C5A1")));
        assert_eq!([instance("_Total"), instance("pid_x_luid_0x0_0x1_phys_0"), instance("")], [None; 3]);
    }

    #[test]
    fn the_five_that_hold_most_are_named_and_all_are_counted() {
        let all: Vec<_> = (1..=7).map(|n| at(n, "0xA", u64::from(n) * 100)).collect();
        let names = HashMap::from([(7, "browser.exe".to_owned())]);
        // Seven of them, one of which is the launcher.
        let said = told(&all, &names, &[6], 600).unwrap();
        assert_eq!(said.mib, 2200);
        assert_eq!(said.most.iter().map(|u| (u.pid, u.mib)).collect::<Vec<_>>(), [(7, 700), (5, 500), (4, 400), (3, 300), (2, 200)]);
        assert!(said.lines().starts_with("browser.exe: 700 MiB\npid 5: 500 MiB\n"));
    }

    #[test]
    fn little_is_not_worth_a_word_and_another_card_does_not_count() {
        let none = HashMap::new();
        assert_eq!(told(&[at(1, "0xA", 599)], &none, &[], 600), None);
        assert!(told(&[at(1, "0xA", 600)], &none, &[], 600).is_some());
        assert_eq!(told(&[at(1, "0xA", 590), at(2, "0xB", 500)], &none, &[], 600), None);
        assert_eq!(told(&[], &none, &[], 600), None);
    }

    #[test]
    fn the_switch_turns_it_off_or_says_another_limit() {
        assert_eq!([None, Some(""), Some("1"), Some("0"), Some(" off "), Some("900")].map(limit), [Some(600), Some(600), Some(600), None, None, Some(900)]);
    }

    /// Windows' own counters: whatever they say, or that there are none, it is an answer.
    #[test]
    fn this_pcs_counters_can_be_asked() {
        if let Some(all) = counters() {
            assert!(all.iter().all(|(name, _)| !name.is_empty()));
        }
        assert!(names().contains_key(&std::process::id()));
    }
}
