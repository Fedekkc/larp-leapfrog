//! larp-leapfrog 3 (`docs/LEAPFROG3-RT.md`): `clancy-native no-rays <the game's folder> <the folder of render.pack>` makes `render.no-rays.pack`: the
//! programs of the game that trace rays, for the same kind of card, made as for one that traces none (every ray is a miss). The game's program asks for
//! it when `CLANCY_FORK_RT=off` finds none. It is there whole, with every one of them, or not at all.
use std::path::Path;

use clancy_native_pack::Card;
use clancy_native_pc::render::fork_rt;

pub fn make(game: &Path, folder: &Path) -> Result<(), String> {
    if fork_rt::fits(folder) {
        println!("{} is up to date", fork_rt::PACK);
        return Ok(());
    }
    let kind = fork_rt::kind(folder).ok_or("there is no render.pack that setup made")?;
    let card: Card = kind.parse().map_err(|()| format!("no kind of card to make programs for: `{kind}`"))?;
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).saturating_sub(1).max(1);
    let containers = clancy_native_pack::of_game_tracing(game, threads).map_err(|e| format!("{}: {e}", game.display()))?;
    if containers.is_empty() {
        return Err("the game's files hold no program that traces rays".into());
    }
    let (work, part) = (folder.join("making-no-rays"), folder.join(format!("{}.part", fork_rt::PACK)));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| format!("{}: {e}", work.display()))?;
    let check = |made: &clancy_native_pack::Made| if fork_rt::traces(&made.code) { Err("it still traces".to_owned()) } else { Ok(()) };
    let went = clancy_native_pack::make(&containers, Card { rays: false, ..card }, None, &work, &part, threads, &check, &|_, _| {});
    let _ = std::fs::remove_dir_all(&work);
    let went = went?;
    for missing in &went.missing {
        println!("{:016x} not made: {}", missing.hash, missing.why);
    }
    if !went.missing.is_empty() {
        let _ = std::fs::remove_file(&part);
        return Err(format!("{} of {} programs could not be made without rays", went.missing.len(), containers.len()));
    }
    fork_rt::forget(folder);
    std::fs::rename(&part, folder.join(fork_rt::PACK)).map_err(|e| format!("{}: {e}", part.display()))?;
    fork_rt::keep(folder)?;
    println!("{} programs without rays made for {kind}", containers.len());
    Ok(())
}
