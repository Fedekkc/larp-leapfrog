use windows::Win32::Graphics::Dxgi::Common::*;

use super::super::super::fsr::generated::old;
use super::super::super::generate::{plain, texture};
use super::super::super::passes::{Is, turn};
use super::super::super::testgpu::{Gpu, committed};
use super::*;

#[test]
fn what_the_engine_says_is_told_in_the_library_s_marks() {
    assert_eq!(marks(1 | 1 << 3, true), DEPTH_INVERTED | EXPOSURE);
    assert_eq!(marks(1 | 1 << 3, false), DEPTH_INVERTED | EXPOSURE_BY_ITSELF);
    assert_eq!(marks(1 << 1 | 1 << 2, true), NOT_HDR | VECTORS_AT_OUTPUT | VECTORS_JITTERED, "no exposure where it is not HDR");
}

#[test]
fn the_quality_is_the_nearest_of_those_that_take_the_size() {
    let range = |best, least, most| Range { best, least, most };
    let all = [(106, range([2560, 1440], [2560, 1440], [2560, 1440])), (103, range([1506, 847], [1506, 847], [2560, 1440])), (101, range([1113, 626], [1113, 626], [2560, 1440]))];
    assert_eq!([[2560, 1440], [1704, 960], [1280, 720], [640, 360]].map(|render| quality(render, &all).map(|(q, _)| q)), [Some(106), Some(103), Some(101), None]);
}

/// Intel's own library, where `CLANCY_XESS_PATH` names a folder with it: a light square is as sharp and where it was in the larger picture, a change
/// of the size drawn makes another context, and a size it does not take is refused. With `CLANCY_NATIVE_D3D_DEBUG=1` Direct3D's debug layer looks on.
#[test]
fn the_library_makes_a_picture_larger() {
    let Some(path) = std::env::var_os("CLANCY_XESS_PATH").map(|f| PathBuf::from(f).join(FILE)).filter(|f| f.is_file()) else { return };
    let Some(gpu) = Gpu::get() else { return };
    let api = API.get_or_init(|| load(&path)).as_ref().unwrap_or_else(|e| panic!("{e}"));
    const SMALL: [u32; 2] = [640, 360];
    const LARGE: [u32; 2] = [1280, 720];
    let format = DXGI_FORMAT_R16G16B16A16_FLOAT;
    let made = |size, format, flags| texture(&gpu.device, &plain(size, format, flags)).unwrap();
    let buffer = committed(&gpu.device, D3D12_HEAP_TYPE_DEFAULT, u64::from(LARGE[0] * 8 * LARGE[1]), D3D12_RESOURCE_FLAG_NONE);
    let filled = |t: &ID3D12Resource, size: [u32; 2], pitch: u32, format, value: &dyn Fn(u32, u32) -> Vec<u8>| {
        let rows = (0..size[1]).flat_map(|y| {
            let mut row: Vec<u8> = (0..size[0]).flat_map(|x| value(x, y)).collect();
            row.resize(pitch as usize, 0);
            row
        });
        gpu.write_buffer(&buffer, 0, &rows.collect::<Vec<u8>>());
        gpu.copy_rows(t, &buffer, format, size, pitch, true);
        // SAFETY: an open list, a texture that is there. (That copy leaves it where a copy writes.)
        gpu.run(|list| unsafe { old(list, &[t], D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COMMON) });
    };
    let color = made(SMALL, format, D3D12_RESOURCE_FLAG_NONE);
    let depth = made(SMALL, DXGI_FORMAT_R32_TYPELESS, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL);
    let vectors = made(SMALL, DXGI_FORMAT_R16G16_FLOAT, D3D12_RESOURCE_FLAG_NONE);
    let exposure = made([1, 1], DXGI_FORMAT_R32_FLOAT, D3D12_RESOURCE_FLAG_NONE);
    let out = made(LARGE, format, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS);
    let inside = |x: u32, y: u32| (200..280).contains(&x) && (140..220).contains(&y);
    // (1.0 and an eighth, as half floats.)
    filled(&color, SMALL, SMALL[0] * 8, format, &|x, y| [if inside(x, y) { 0x3C00u16 } else { 0x3000 }; 3].into_iter().chain([0x3C00]).flat_map(u16::to_le_bytes).collect());
    filled(&depth, SMALL, SMALL[0] * 4, DXGI_FORMAT_R32_FLOAT, &|x, y| if inside(x, y) { 0.05f32 } else { 0.001 }.to_le_bytes().to_vec());
    filled(&vectors, SMALL, SMALL[0] * 4, DXGI_FORMAT_R16G16_FLOAT, &|_, _| vec![0; 4]);
    filled(&exposure, [1, 1], 256, DXGI_FORMAT_R32_FLOAT, &|_, _| 1f32.to_le_bytes().to_vec());
    let asked = |render, reset| Picture {
        flags: 1 | 1 << 3,
        color: &color,
        depth: &depth,
        vectors: &vectors,
        exposure: Some(&exposure),
        out: &out,
        render,
        output: LARGE,
        jitter: [0.0; 2],
        vectors_scale: [1.0; 2],
        pre_exposure: 1.0,
        reset,
    };
    let mut side = Side::default();
    let mut picture = |side: &mut Side, render: [u32; 2], reset: bool| {
        let mut said = Ok(());
        gpu.run(|list| {
            // (As `dlss.rs` does it around the engine's call; not where nothing comes of it, as the debug layer wants no list of barriers alone.)
            let reads = if render[0] * 3 >= LARGE[0] { vec![&color, &depth, &vectors, &exposure] } else { vec![] };
            if reads.is_empty() {
                said = side.with(api, &gpu.device, list, &asked(render, reset));
                return;
            }
            turn(list, &out, Is::Home, Is::Written);
            reads.iter().for_each(|t| turn(list, t, Is::Home, Is::Read));
            said = side.with(api, &gpu.device, list, &asked(render, reset));
            reads.iter().for_each(|t| turn(list, t, Is::Read, Is::Home));
            turn(list, &out, Is::Written, Is::Home);
        });
        said
    };
    for n in 0..8 {
        picture(&mut side, SMALL, n == 0).unwrap();
    }
    assert!(side.left.is_empty(), "one context for one size");
    gpu.copy_rows(&out, &buffer, format, LARGE, LARGE[0] * 8, false);
    let row = gpu.read_buffer(&buffer, u64::from(LARGE[0] * 8 * 360), u64::from(LARGE[0] * 8));
    let light: Vec<usize> = row.chunks_exact(8).enumerate().filter(|(_, t)| u16::from_le_bytes([t[0], t[1]]) > 0x3800).map(|(x, _)| x).collect();
    let (from, to) = (light[0], light[light.len() - 1]);
    println!("{}: the square lies from {from} to {to}", RUNS.named("XeSS"));
    assert!(from.abs_diff(400) <= 3 && to.abs_diff(559) <= 3 && light.len() == to - from + 1, "{from} to {to}, not 400 to 559");
    // A third is the least it takes: less is refused, and not asked for again.
    for _ in 0..2 {
        assert!(picture(&mut side, [320, 180], false).is_err());
    }
    picture(&mut side, [432, 240], false).unwrap();
    assert!(!side.is_gone() && !side.left.is_empty(), "the one before waits for the card");
    drop(side);
    if std::env::var("CLANCY_NATIVE_D3D_DEBUG").is_ok_and(|v| v == "1") {
        assert!(gpu.device.cast::<ID3D12InfoQueue>().is_ok(), "the debug layer is not there to complain");
    }
    let complaints = gpu.complaints();
    assert!(complaints.is_empty(), "{}", complaints.join(" | "));
}
