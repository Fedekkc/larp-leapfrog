//! Copies the engine's `fork_room.rs` as it is into one module, and into others with one constant changed each, for the sweeps. A line that is not
//! there exactly once stops the build: the simulator never runs with something else than what it says.
use std::fmt::Write;

fn only(src: &str, from: &str, to: &str) -> String {
    assert_eq!(src.matches(from).count(), 1, "fork_room.rs has changed: `{from}`");
    src.replace(from, to)
}

fn main() {
    let path = "../../../native/crates/clancy-native-pc/src/render/fork_room.rs";
    println!("cargo::rerun-if-changed={path}");
    let src = std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");
    let src: String = src.lines().filter(|l| !l.starts_with("//!")).map(|l| format!("{l}\n")).collect();
    let (body, tests) = src.split_once("#[cfg(test)]\nmod tests {").expect("its tests are last");
    let mut out = format!("pub mod real {{\n{body}#[cfg(test)]\nmod tests {{{tests}}}\n");
    // leapfrog3.1's, and the owner of the budget (its logic: what is behind the mark is the engine's).
    let old = std::fs::read_to_string("fork_room_31.rs").unwrap().replace("\r\n", "\n");
    println!("cargo::rerun-if-changed=fork_room_31.rs");
    let inner = |s: &str| s.lines().filter(|l| !l.starts_with("//!")).map(|l| format!("{l}\n")).collect::<String>();
    write!(out, "pub mod old {{\n{}}}\n", inner(&old)).unwrap();
    let owner = "../../../native/crates/clancy-native-pc/src/render/fork_owner.rs";
    println!("cargo::rerun-if-changed={owner}");
    let owner = std::fs::read_to_string(owner).unwrap().replace("\r\n", "\n");
    let (logic, _) = owner.split_once("// ENGINE:").expect("its mark");
    let mut arms = String::new();
    for trigger in [128, 192, 256] {
        for sustain in [10, 15, 20, 30] {
            let mut s = only(body, "const TRIGGER: u64 = 128 * MIB;", &format!("const TRIGGER: u64 = {trigger} * MIB;"));
            s = only(&s, "const SUSTAIN: Duration = Duration::from_secs(15);", &format!("const SUSTAIN: Duration = Duration::from_secs({sustain});"));
            let name = format!("v{trigger}_{sustain}");
            write!(out, "pub mod {name} {{\n{s}}}\n").unwrap();
            writeln!(arms, "({trigger}, {sustain}) => Box::new({name}::Room::new({name}::Settings::from_env(env, 0x1002, 8 << 30))),").unwrap();
        }
    }
    let believes = |name: &str| if name == "old" { "o" } else { "self.believes(b, u, o, now)" };
    for name in out.lines().filter_map(|l| l.strip_prefix("pub mod ")).map(|l| l.trim_end_matches(" {").to_owned()).collect::<Vec<_>>() {
        write!(
            out,
            "impl Decide for {name}::Room {{\n fn believed(&mut self, b: u64, u: u64, o: u64, now: Instant) -> u64 {{\n let _ = (b, u, now);\n {}\n }}\n fn step(&mut self, b: u64, u: u64, o: u64, m: bool, now: Instant) -> Did {{\n let a = {name}::Room::step(self, b, u, o, m, now);\n \
             Did {{ cap: a.cap, fetch: a.fetch, reclaim: a.reclaim, say: a.say }}\n }}\n}}\n",
            believes(&name)
        )
        .unwrap();
    }
    write!(
        out,
        "pub mod owner {{\n{}}}\npub fn room(trigger: u64, sustain: u64, env: impl Fn(&str) -> Option<String>) -> Box<dyn Decide> {{\n match (trigger, sustain) {{\n\
         (0, 1) => Box::new(old::Room::new(old::Settings::from_env(env, 0x1002, 8 << 30))),\n\
         (0, 0) => Box::new(real::Room::new(real::Settings::from_env(env, 0x1002, 8 << 30))),\n{arms}_ => panic!(\"no such variant\"),\n}}\n}}\n",
        inner(logic).replace("pub(super)", "pub")
    )
    .unwrap();
    std::fs::write(format!("{}/rooms.rs", std::env::var("OUT_DIR").unwrap()), out).unwrap();
}
