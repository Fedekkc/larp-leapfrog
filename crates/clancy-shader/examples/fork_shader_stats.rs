//! larp-leapfrog 2 (fork, offline, not shipped): translates console shader containers as for
//! an AMD RDNA 2 host (waves of 64) and prints, per program, the counts before and after the
//! fork's pass (`CLANCY_FORK_SHADER_OPT`). Run with `CLANCY_FORK_SHADER_STATS=1`.
//! Usage: fork_shader_stats <file or dir>... > out.tsv
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

fn main() {
    let mut files: Vec<PathBuf> = Vec::new();
    for a in std::env::args().skip(1) {
        let p = PathBuf::from(a);
        if p.is_dir() {
            let mut v: Vec<PathBuf> = std::fs::read_dir(&p).unwrap().filter_map(|e| e.ok().map(|e| e.path())).collect();
            v.sort();
            files.extend(v);
        } else {
            files.push(p);
        }
    }
    clancy_shader::emit::set_host_max_wave(64);
    clancy_shader::emit::set_host_amd(true);
    clancy_shader::emit::set_host_rdna2(true);
    let next = AtomicUsize::new(0);
    let out = Mutex::new(Vec::new());
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                while let Some(f) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let data = std::fs::read(f).unwrap();
                    let h = blake3::hash(&data);
                    let hash = u64::from_be_bytes(h.as_bytes()[..8].try_into().unwrap());
                    let name = f.file_name().unwrap().to_string_lossy().to_string();
                    let line = match std::panic::catch_unwind(|| clancy_shader::emit::translate(&data)) {
                        Ok(Ok(sh)) => {
                            let [_, a] = clancy_shader::emit::fork_last_stats();
                            let dx = blake3::hash(&sh.dxil);
                            format!(
                                "{name}\t{hash:016x}\tok\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                                a.insts, a.loads, a.table_reads, a.table_fixed_place, a.hoisted_groups,
                                a.hoisted_reads, a.bad, a.blocks, sh.dxil.len(), &dx.to_hex()[..16],
                                sh.user_data.len()
                            )
                        }
                        Ok(Err(e)) => format!("{name}\t{hash:016x}\terr\t{e}"),
                        Err(_) => format!("{name}\t{hash:016x}\tpanic"),
                    };
                    out.lock().unwrap().push(line);
                }
            });
        }
    });
    let mut v = out.into_inner().unwrap();
    v.sort();
    println!("file\thash\tstatus\tinsts\tloads\ttab\ttabfix\tgroups\tmoved\tbad\tblocks\tdxil_len\tdxil_hash\tud");
    for l in v {
        println!("{l}");
    }
}
