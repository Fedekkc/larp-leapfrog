//! larp-leapfrog 3: which passes the card's time goes to, once a minute (`CLANCY_FORK_PASS_TIMES=1`, off by default; `docs/LEAPFROG3-MEDICION.md`).
//!
//! The renderer's own clock ([`super::clock`]) takes the timestamps: wherever the kind of work changes in a list, resolved at the list's end, read when
//! the card is through with it. By itself it looks at eight frames of every 3,600 and says one long line of sums and numbers of textures. This looks at
//! eight frames every ten seconds instead, gives programs their names ([`super::fork_pass_names`]), puts them into groups, and says three short lines a
//! minute. Between the looks no list has a timestamp, and while it is off nothing here runs.
//!
//! What a time is: from one timestamp to the next on the same queue. Work that overlaps counts for the later pass, and a pass on one queue holds what the
//! other queue took from it. What Intel's frame generation, the driver and Windows do on the queue between our lists is in no pass: it is in `gfx_gap_ms`,
//! together with the time the queue had nothing to do.
use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use super::fork_pass_names::NAMES;

/// A look begins this long after the last one began, and is of so many frames; so many later the card is through with them.
const EVERY: Duration = Duration::from_secs(10);
const LOOKED_AT: u32 = 8;
const LATER: u32 = 12;
/// How often it is said.
const SAID: Duration = Duration::from_secs(60);
/// So many passes are named.
const TOP: usize = 12;
/// Lists of one queue that are further apart are of different looks (milliseconds).
const APART: f64 = 1500.0;

/// 0: off. 1: draws by what they draw into. 2: by their programs too, which takes many more timestamps.
pub(super) fn level() -> u32 {
    static LEVEL: OnceLock<u32> = OnceLock::new();
    *LEVEL.get_or_init(|| level_of(std::env::var("CLANCY_FORK_PASS_TIMES").ok().as_deref(), std::env::var_os("CLANCY_NATIVE_RENDER_TIMES").is_some()))
}

/// Whoever sets the renderer's own variable gets the renderer's own lines.
fn level_of(said: Option<&str>, own: bool) -> u32 {
    match said.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        _ if own => 0,
        Some("1" | "on" | "true" | "yes") => 1,
        Some("2") => 2,
        _ => 0,
    }
}

#[inline]
pub(super) fn on() -> bool {
    level() > 0
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What is to happen at a frame's end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Then {
    Nothing,
    /// Lists get timestamps from here on.
    Begins,
    /// None from here on.
    Ends,
    Says,
}

#[derive(Clone, Copy)]
enum At {
    Rests,
    Looks(u32),
    /// The card has to come to the end of what was looked at.
    Waits(u32),
}

/// Which frames are looked at.
struct Looks {
    at: At,
    /// When the last look began, and when it was said last (since the first frame of the world).
    look: Option<Duration>,
    said: Duration,
    /// Looks since then.
    looks: u32,
}

impl Looks {
    const NEW: Looks = Looks { at: At::Rests, look: None, said: Duration::ZERO, looks: 0 };

    /// A frame ends, so long after the first one of the world.
    fn then(&mut self, now: Duration) -> Then {
        match self.at {
            At::Looks(1) => {
                self.at = At::Waits(LATER);
                self.looks += 1;
                Then::Ends
            }
            At::Looks(n) => {
                self.at = At::Looks(n - 1);
                Then::Nothing
            }
            At::Waits(n) => {
                self.at = if n > 1 { At::Waits(n - 1) } else { At::Rests };
                Then::Nothing
            }
            At::Rests if self.looks > 0 && now.saturating_sub(self.said) >= SAID => {
                (self.said, self.looks) = (now, 0);
                Then::Says
            }
            At::Rests if self.look.is_none_or(|last| now.saturating_sub(last) >= EVERY) => {
                (self.at, self.look) = (At::Looks(LOOKED_AT), Some(now));
                Then::Begins
            }
            At::Rests => Then::Nothing,
        }
    }
}

static BEGAN: OnceLock<Instant> = OnceLock::new();

/// A frame is over.
pub(super) fn frame() -> Then {
    static LOOKS: Mutex<Looks> = Mutex::new(Looks::NEW);
    if !super::frames::world_drawn() {
        return Then::Nothing;
    }
    let mut looks = lock(&LOOKS);
    if matches!(looks.at, At::Looks(_)) {
        lock(&SUMS).frames += 1;
    }
    looks.then(BEGAN.get_or_init(Instant::now).elapsed())
}

/// The queues that are told apart: the engine's graphics queue, its four compute queues together, and the lists that bring a picture to the window
/// (those may have a queue of their own).
const QUEUES: [&str; 3] = ["gfx", "compute", "window"];
pub(super) const WINDOW: usize = 2;

/// Of the frames that were looked at since it was said last.
#[derive(Default)]
struct Sums {
    frames: u32,
    /// Ticks and stretches of a kind, by queue.
    kinds: HashMap<(usize, u64), (u64, u64)>,
    /// When each list began and ended.
    lists: [Vec<(u64, u64)>; 3],
    /// Marks that found no room.
    lost: u64,
}

static SUMS: LazyLock<Mutex<Sums>> = LazyLock::new(Mutex::default);

/// The card is through with a list of `queue`: the kinds of its work, and the ticks where each began and the last one ended.
pub(super) fn landed(queue: usize, kinds: &[u64], at: &[u64]) {
    lock(&SUMS).list(queue, kinds, at);
}

/// A timestamp found no room in the clock.
pub(super) fn lost() {
    lock(&SUMS).lost += 1;
}

/// Says what there is, and begins anew. `rate`: ticks of a millisecond.
pub(super) fn say(rate: f64, names: &HashMap<u64, String>) {
    let sums = std::mem::take(&mut *lock(&SUMS));
    let minute = BEGAN.get().map_or(0, |began| began.elapsed().as_secs() / 60);
    sums.lines(minute, rate, names).iter().for_each(|line| tracing::info!("leapfrog3: {line}"));
}

/// How long some work took in all, and from the first of it to the last, of each look by itself.
fn busy_of(lists: &mut [(u64, u64)], apart: u64) -> (u64, u64) {
    lists.sort_unstable();
    let (mut busy, mut whole) = (0, 0);
    let mut stretch: Option<(u64, u64)> = None;
    for &mut (from, to) in lists {
        let to = to.max(from);
        match &mut stretch {
            Some((_, last)) if from <= last.saturating_add(apart) => {
                busy += to.saturating_sub(from.max(*last));
                *last = to.max(*last);
            }
            _ => {
                whole += stretch.map_or(0, |(first, last)| last - first);
                busy += to - from;
                stretch = Some((from, to));
            }
        }
    }
    (busy, whole + stretch.map_or(0, |(first, last)| last - first))
}

impl Sums {
    fn list(&mut self, queue: usize, kinds: &[u64], at: &[u64]) {
        if kinds.is_empty() || at.len() <= kinds.len() || queue >= QUEUES.len() {
            return;
        }
        for (i, &kind) in kinds.iter().enumerate() {
            let k = self.kinds.entry((queue, kind)).or_default();
            *k = (k.0 + at[i + 1].saturating_sub(at[i]), k.1 + 1);
        }
        self.lists[queue].push((at[0], at[kinds.len()]));
    }

    /// Three lines, or nothing if no frame was looked at.
    fn lines(mut self, minute: u64, rate: f64, names: &HashMap<u64, String>) -> Vec<String> {
        if self.frames == 0 || rate <= 0.0 || self.kinds.is_empty() {
            return Vec::new();
        }
        let frames = f64::from(self.frames);
        let ms = |ticks: u64| ticks as f64 / rate / frames;
        let [(gfx, whole), (compute, _), (window, _)] = self.lists.each_mut().map(|lists| busy_of(lists, (APART * rate) as u64));
        let frame = ms(whole);
        let share = |ticks: u64| if whole > 0 { 100.0 * ticks as f64 / whole as f64 } else { 0.0 };

        let mut passes: HashMap<(usize, &'static str, String), (u64, u64)> = HashMap::new();
        let mut groups: HashMap<(usize, &'static str), u64> = HashMap::new();
        for (&(queue, kind), &(ticks, times)) in &self.kinds {
            let (group, label) = known_as(names.get(&kind).map_or("", |n| n.as_str()));
            let pass = passes.entry((queue, group, label)).or_default();
            *pass = (pass.0 + ticks, pass.1 + times);
            *groups.entry((queue, group)).or_default() += ticks;
        }
        let mut passes: Vec<_> = passes.into_iter().collect();
        passes.sort_by(|a, b| b.1.0.cmp(&a.1.0).then_with(|| a.0.cmp(&b.0)));
        let mut groups: Vec<_> = groups.into_iter().collect();
        groups.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

        let times = format!(
            "pass times: min={minute} frames={} frame_ms={frame:.2} gfx_ms={:.2} gfx_gap_ms={:.2} compute_ms={:.2} window_ms={:.2} lost={}",
            self.frames,
            ms(gfx),
            ms(whole - gfx.min(whole)),
            ms(compute),
            ms(window),
            self.lost,
        );
        let mut of_groups = format!("pass groups: min={minute}");
        for ((queue, group), ticks) in groups {
            let _ = write!(of_groups, " {}.{group}={:.2}ms/{:.1}%", QUEUES[queue], ms(ticks), share(ticks));
        }
        let mut top = format!("pass top: min={minute}");
        for (i, ((queue, group, label), (ticks, times))) in passes.iter().take(TOP).enumerate() {
            let _ = write!(top, " {}={}/{group}/{:.2}ms/{:.1}%/{:.1}x/{label}", i + 1, QUEUES[*queue], ms(*ticks), share(*ticks), *times as f64 / frames);
        }
        vec![times, of_groups, top]
    }
}

/// What draws go into, for a name: width, height, slices (or a volume's depth), format, whether it is one of depth, whether it is a volume.
pub(super) type Into = ([u32; 3], u32, bool, bool);

/// A name for draws into these by the programs `by` (none, if draws are not told apart by them). [`known_as`] reads it.
pub(super) fn draws(into: &[Into], by: &str) -> String {
    let mut all: Vec<Into> = Vec::new();
    // (Depth and stencil of one texture are two.)
    into.iter().for_each(|t| {
        if !t.2 || !all.iter().any(|a| a.2) {
            all.push(*t);
        }
    });
    let colours = all.iter().filter(|t| !t.2).count();
    let depth = colours < all.len();
    let group = match all.first() {
        None => "draws",
        Some(_) if all.iter().any(|t| t.3) => "volumetrics",
        Some(([w, h, _], ..)) if colours == 0 && w == h => "shadows",
        Some(_) if colours == 0 || colours >= 3 => "geometry",
        Some(_) => "draws",
    };
    let mut text = format!("draw {group} ");
    match all.first() {
        None => text.push_str("no_target"),
        Some(&([w, h, slices], format, ..)) => {
            let _ = write!(text, "{w}x{h}");
            if slices > 1 {
                let _ = write!(text, "x{slices}");
            }
            let _ = match colours {
                0 => Ok(()),
                1 => write!(text, "_1c_f{format}"),
                n => write!(text, "_{n}c"),
            };
            if depth {
                text.push_str("_depth");
            }
        }
    }
    if !by.is_empty() {
        let _ = write!(text, " {by}");
    }
    text
}

fn name_of(hash: u64) -> Option<&'static str> {
    NAMES.binary_search_by_key(&hash, |n| n.0).ok().map(|i| NAMES[i].1)
}

/// The group a kind of work belongs to and how it is called, without spaces.
fn known_as(name: &str) -> (&'static str, String) {
    // (The hash of a stage, and its name if somebody knows it.)
    let stage = |of: &str| {
        let hash = name.split(' ').find_map(|word| word.strip_prefix(of)?.strip_prefix('='))?;
        Some((hash, u64::from_str_radix(hash, 16).ok().and_then(name_of)))
    };
    if let Some(rest) = name.strip_prefix("draw ") {
        let mut words = rest.split(' ');
        let (group, into) = (words.next().unwrap_or(""), words.next().unwrap_or("?"));
        let group = ["shadows", "geometry", "volumetrics"].into_iter().find(|g| *g == group).unwrap_or("draws");
        let by = ["ps", "ms", "vs"].into_iter().find_map(|of| stage(of).map(|(hash, name)| name.map_or_else(|| format!(":{of}={hash}"), |n| format!(":{n}:{hash}"))));
        return (group, format!("{into}{}", by.unwrap_or_default()));
    }
    if let Some((hash, name)) = stage("cs") {
        return match name {
            Some(name) => (group_of(name), format!("{name}:{hash}")),
            None => ("unnamed", format!("cs={hash}")),
        };
    }
    let group = match name {
        "structures for rays" => "rays_build",
        "copies" | "clears" | "rows for the title's processor" | "back to the layouts between lists" => "copies",
        "our own: FSR" | "our own: XeSS" | "our own: DLSS" | "our own: Ray Reconstruction" | "our own: sharpening" => "upscaler",
        "our own: copies for pictures in between" => "framegen",
        "our own: the picture for the window" => "present",
        "" => "unnamed",
        _ => "ours",
    };
    let label = if name.is_empty() { "?".into() } else { name.trim_start_matches("our own: ").replace([' ', '/'], "_") };
    (group, label)
}

/// By words of a program's name, the first that fits.
fn group_of(program: &str) -> &'static str {
    const WORDS: [(&str, &[&str]); 15] = [
        // (Before the others: the picture's own temporal resolve is no reflection, and the fog's diffusion no light.)
        ("post", &["scenecolortemporalresolve", "taa2_", "bloom", "tonemap", "luminancebilateral", "depthupscale", "disocclusion"]),
        ("rays_shadows", &["rtshadow", "rtdistant", "raytraceshadow", "traceshadowrays", "laserlight", "rtclassification", "balancertcost"]),
        ("rays_gi", &["screenprobes_tracerays", "ppr_raytrace", "gathervbuffer", "deferredgather", "irradiancecache_shadowtrace"]),
        ("rays_reflections", &["raytracevbuffer", "gatheralphavbuffer", "rayprepass", "raytracingresolve"]),
        ("rays_other", &["collisionraytraced", "computeclosestdepth", "raytraced_name", "collecttriangles"]),
        ("water", &["water", "transmissionvolumetrics", "tv_tiled", "facingcount", "classifytilesoptimised", "singlerender"]),
        ("volumetrics", &["raymarch", "volumetric", "inscattering", "density", "cloud", "diffusionhierarchy"]),
        ("shadows", &["shadow", "rasterclassification", "screenspaceonly"]),
        ("gi", &["screenprobes", "finalgather", "irradiancecache", "primary_register", "lightprobes", "ambientmap", "bentcones", "feedbacklist", "svgf", "primary_shade"]),
        ("reflections", &["reflections_", "temporalresolve", "spatialfilter", "raybin", "raybudget", "sortraytiles", "generateraycoords", "variancefilter"]),
        ("lighting", &["gather_classified", "lightloop", "lightgrid", "lightmap", "tileclassification", "tileclassify", "tiling_generate", "skyradiance"]),
        ("culling", &["batchcull", "culling", "scanmip", "mergequads", "emit_static", "visibility", "drawbatch"]),
        ("geometry", &["projdecal", "materialmasks", "skinning", "interpolatestrands"]),
        ("post", &["exposure", "blur", "poweroftwo"]),
        ("transparency", &["transmission"]),
    ];
    let program = program.to_ascii_lowercase();
    WORDS.iter().find(|(_, words)| words.iter().any(|word| program.contains(word))).map_or("compute_other", |(group, _)| group)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GRAPHICS: usize = 0;
    const COMPUTE: usize = 1;

    #[test]
    fn it_is_off_until_asked_for_and_leaves_the_renderers_own_alone() {
        assert_eq!([None, Some("0"), Some(""), Some("no")].map(|v| level_of(v, false)), [0; 4]);
        assert_eq!([Some("1"), Some(" on "), Some("2")].map(|v| level_of(v, false)), [1, 1, 2]);
        assert_eq!(level_of(Some("1"), true), 0);
    }

    #[test]
    fn eight_frames_are_looked_at_every_ten_seconds_and_said_once_a_minute() {
        let mut looks = Looks::NEW;
        // 20 frames a second for two and a half minutes.
        let all: Vec<(u32, Then)> = (0..3000).map(|n| (n, looks.then(Duration::from_millis(50 * u64::from(n))))).filter(|(_, t)| *t != Then::Nothing).collect();
        assert_eq!(all[..3], [(0, Then::Begins), (LOOKED_AT, Then::Ends), (200, Then::Begins)]);
        let count = |of: Then| all.iter().filter(|(_, t)| *t == of).count();
        assert_eq!((count(Then::Begins), count(Then::Ends), count(Then::Says)), (15, 15, 2));
        // It is never said while the card may still be at what was looked at.
        for pair in all.windows(2).filter(|p| p[1].1 == Then::Says) {
            assert!(pair[0].1 == Then::Ends && pair[1].0 - pair[0].0 >= LATER, "{pair:?}");
        }
    }

    #[test]
    fn frames_of_a_second_each_are_looked_at_all_the_same() {
        let mut looks = Looks::NEW;
        let said = (0..300).filter(|&n| looks.then(Duration::from_secs(n)) == Then::Says).count();
        assert!((2..=5).contains(&said), "{said}");
    }

    #[test]
    fn work_that_overlaps_counts_once_and_the_time_between_two_looks_not_at_all() {
        assert_eq!(busy_of(&mut [], 1000), (0, 0));
        assert_eq!(busy_of(&mut [(10, 30), (0, 20), (50, 60)], 1000), (40, 60));
        // (One inside another.)
        assert_eq!(busy_of(&mut [(0, 100), (10, 20), (90, 110)], 1000), (110, 110));
        assert_eq!(busy_of(&mut [(0, 100), (5000, 5050), (5060, 5100)], 1000), (190, 200));
    }

    #[test]
    fn names_are_in_order_and_each_once() {
        assert!(NAMES.windows(2).all(|n| n[0].0 < n[1].0));
        assert!(NAMES.iter().all(|(_, name)| !name.contains([' ', '/', '='])));
        assert_eq!(name_of(0x6d7f_e774_5ab9_c6d8), Some("RaytraceVBuffer_RayBinning_ShaderBinning_Mixed_WithFar"));
        assert_eq!(name_of(1), None);
    }

    #[test]
    fn programs_find_their_group() {
        for (name, group) in [
            ("RaytraceVBuffer_ShaderBinning", "rays_reflections"),
            ("ScreenProbes_TraceRays_BVH_Mixed_ShaderBinning", "rays_gi"),
            ("RTShadowTrace32TemporalHQ_Tiled", "rays_shadows"),
            ("CS_TraceShadowRays_Half", "rays_shadows"),
            ("CS_ScreenProbes_ActivateRays", "gi"),
            ("FinalGather_0_1_1_0", "gi"),
            ("CS_ShadowRenderTiledCascades", "shadows"),
            ("CS_DensityShadowMapMips", "volumetrics"),
            ("GatherRaymarchedLocalLightsClassified16", "volumetrics"),
            ("CS_TransmissionVolumetrics", "water"),
            ("Gather_Classified_3", "lighting"),
            ("TemporalResolve2_Opaque_FrameStatistics", "reflections"),
            ("BatchCullMeshlets", "culling"),
            ("HeapDefragmentation", "compute_other"),
            // (Those of `docs/LEAPFROG3-COSTO.md`.)
            ("CS_IrradianceCache_Shade", "gi"),
            ("CS_Primary_Shade", "gi"),
            ("CS_ScreenProbes_RadianceSpatialFilter", "gi"),
            ("CS_RaytracingResolve", "rays_reflections"),
            ("CS_SceneColorTemporalResolveDualOutput", "post"),
            ("CS_ScreenProbes_TemporalResolve_ReflectiveCaustics", "gi"),
            ("CS_BloomDownsampleKaris", "post"),
            ("CS_GenerateDiffusionHierarchy_Downscale", "volumetrics"),
            ("CS_ApplyDiffusionInScattering_HeatHaze", "volumetrics"),
            ("CS_CloudMultiScatteringCache_TimeSliced", "volumetrics"),
            ("CS_PedStandardSkinning_9", "geometry"),
            ("CS_CollectTriangles_Meshlets", "rays_other"),
            ("CS_SkyRadianceCache_Camera_Gather", "lighting"),
        ] {
            assert_eq!(group_of(name), group, "{name}");
        }
    }

    #[test]
    fn draws_are_named_by_what_they_go_into() {
        let colour = |n: u32| ([960, 544, 1], n, false, false);
        let depth = |w, h, slices| ([w, h, slices], 40, true, false);
        let of = |into: &[Into], by: &str| known_as(&draws(into, by));
        assert_eq!(of(&[depth(2048, 2048, 4)], ""), ("shadows", "2048x2048x4_depth".into()));
        // (Depth and stencil.)
        assert_eq!(of(&[depth(960, 544, 1); 2], ""), ("geometry", "960x544_depth".into()));
        assert_eq!(of(&[colour(28), colour(28), colour(24), depth(960, 544, 1)], ""), ("geometry", "960x544_3c_depth".into()));
        assert_eq!(of(&[colour(24)], ""), ("draws", "960x544_1c_f24".into()));
        assert_eq!(of(&[([160, 90, 64], 10, false, true)], ""), ("volumetrics", "160x90x64_1c_f10".into()));
        assert_eq!(of(&[], ""), ("draws", "no_target".into()));
        assert_eq!(of(&[colour(24)], "vs=0000000000000001 ps=006267451f43e7de"), ("draws", "960x544_1c_f24:PS_TexturedDeferred:006267451f43e7de".into()));
        assert_eq!(of(&[colour(24)], "vs=0000000000000001"), ("draws", "960x544_1c_f24:vs=0000000000000001".into()));
    }

    #[test]
    fn a_minute_is_said_in_three_lines_that_a_program_can_read() {
        let names: HashMap<u64, String> = [
            (1, "structures for rays"),
            (2, "cs=6d7fe7745ab9c6d8"),
            (3, "our own: FSR"),
            (4, "cs=00000000000000ff"),
            (5, "our own: the picture for the window"),
            // (Another object of the same program.)
            (6, "cs=6d7fe7745ab9c6d8"),
        ]
        .map(|(kind, name)| (kind, name.to_owned()))
        .into();
        let mut sums = Sums { frames: 2, ..Sums::default() };
        // Ticks of a microsecond; two frames of 50 ms.
        sums.list(GRAPHICS, &[1, 2], &[0, 10_000, 40_000]);
        sums.list(GRAPHICS, &[6, 3], &[50_000, 80_000, 100_000]);
        sums.list(COMPUTE, &[4], &[5_000, 9_000]);
        sums.list(WINDOW, &[5], &[41_000, 42_000]);
        // (Nothing in it, and one that was not read.)
        sums.list(GRAPHICS, &[], &[]);
        sums.list(GRAPHICS, &[1], &[7]);
        let lines = sums.lines(12, 1000.0, &names);
        assert_eq!(
            lines,
            [
                "pass times: min=12 frames=2 frame_ms=50.00 gfx_ms=45.00 gfx_gap_ms=5.00 compute_ms=2.00 window_ms=0.50 lost=0",
                "pass groups: min=12 gfx.rays_reflections=30.00ms/60.0% gfx.upscaler=10.00ms/20.0% gfx.rays_build=5.00ms/10.0% compute.unnamed=2.00ms/4.0% window.present=0.50ms/1.0%",
                "pass top: min=12 1=gfx/rays_reflections/30.00ms/60.0%/1.0x/RaytraceVBuffer_RayBinning_ShaderBinning_Mixed_WithFar:6d7fe7745ab9c6d8 2=gfx/upscaler/10.00ms/20.0%/0.5x/FSR \
                 3=gfx/rays_build/5.00ms/10.0%/0.5x/structures_for_rays 4=compute/unnamed/2.00ms/4.0%/0.5x/cs=00000000000000ff 5=window/present/0.50ms/1.0%/0.5x/the_picture_for_the_window",
            ]
        );
        assert!(Sums::default().lines(1, 1000.0, &names).is_empty());
    }

    #[test]
    fn no_more_than_twelve_are_named() {
        let names: HashMap<u64, String> = (0..40).map(|n| (n, format!("cs={n:016x}"))).collect();
        let mut sums = Sums { frames: 1, ..Sums::default() };
        let kinds: Vec<u64> = (0..40).collect();
        let at: Vec<u64> = (0..=40).map(|n| n * n * 10).collect();
        sums.list(GRAPHICS, &kinds, &at);
        let top = sums.lines(1, 1.0, &names).pop().unwrap();
        assert!(top.contains(" 1=gfx/") && top.contains(" 12=gfx/") && !top.contains(" 13=gfx/"), "{top}");
        assert!(top.contains("cs=0000000000000027"), "the longest is there: {top}");
    }
}
