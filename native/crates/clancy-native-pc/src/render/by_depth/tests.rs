use super::super::bindings::tests::{Data, MESH, PIXEL};
use super::super::created;
use super::super::desc::{Pipeline, Stage};
use super::super::pack::tests::pack;
use super::super::pipelines::tests::compiled;
use super::*;

const M: u64 = 1;
const P: u64 = 2;
/// A pixel program that takes what the mesh program does not hand on.
const OTHER: u64 = 3;

const TRIANGLE: &str = "struct V { float4 at : SV_Position; float2 uv : TEXCOORD0; };
    [outputtopology(\"triangle\")] [numthreads(1, 1, 1)] void main(out vertices V v[3], out indices uint3 t[1]) {
        SetMeshOutputCounts(3, 1); t[0] = uint3(0, 1, 2);
        for (uint n = 0; n < 3; ++n) { float2 at = float2(n == 2 ? 3 : -1, n == 1 ? -3 : 1); v[n].at = float4(at, 0.5, 1); v[n].uv = at; } }";
const USUAL: &str = "float4 main(float4 at : SV_Position, float2 uv : TEXCOORD0) : SV_Target { clip(uv.x); return 1; }";
const DEPTH: &str = "float4 main(float4 at : SV_Position, float2 uv : TEXCOORD0, out float z : SV_Depth) : SV_Target { z = uv.x < 0 ? 0 : at.z; return 1; }";
const WANTS_MORE: &str = "float4 main(float4 at : SV_Position, float4 uv : TEXCOORD1, out float z : SV_Depth) : SV_Target { z = at.z; return uv; }";

fn world() -> Graphics {
    let mut g = created::plain();
    g.depth.DepthEnable = true.into();
    g.depth.DepthWriteMask = D3D12_DEPTH_WRITE_MASK_ALL;
    g.depth.DepthFunc = D3D12_COMPARISON_FUNC_GREATER_EQUAL;
    g
}

#[test]
fn only_a_pipeline_that_writes_the_greater_depth_and_nothing_else_fits() {
    assert!(fits(&world()));
    let changes: [fn(&mut Graphics); 9] = [
        |g| g.depth.DepthEnable = false.into(),
        |g| g.depth.DepthWriteMask = D3D12_DEPTH_WRITE_MASK_ZERO,
        |g| g.depth.DepthFunc = D3D12_COMPARISON_FUNC_EQUAL,
        |g| g.depth.DepthFunc = D3D12_COMPARISON_FUNC_LESS_EQUAL,
        |g| g.rasterizer.DepthBias = 1,
        |g| g.rasterizer.SlopeScaledDepthBias = -1.0,
        |g| g.blend.RenderTarget[0].BlendEnable = true.into(),
        |g| g.blend.AlphaToCoverageEnable = true.into(),
        |g| (g.depth.StencilEnable, g.depth.BackFace.StencilDepthFailOp) = (true.into(), D3D12_STENCIL_OP_REPLACE),
    ];
    for (n, change) in changes.iter().enumerate() {
        let mut g = world();
        change(&mut g);
        assert!(!fits(&g), "change {n}");
    }
    // A stencil that stays where the depth fails does no harm, and neither does blending in a target nobody asks about.
    let mut g = world();
    (g.depth.StencilEnable, g.depth.FrontFace.StencilDepthFailOp, g.depth.BackFace.StencilDepthFailOp) = (true.into(), D3D12_STENCIL_OP_KEEP, D3D12_STENCIL_OP_KEEP);
    g.blend.RenderTarget[3].BlendEnable = true.into();
    assert!(fits(&g));
    g.blend.IndependentBlendEnable = true.into();
    assert!(!fits(&g));
}

#[test]
fn the_form_by_the_depth_runs_where_the_pipeline_allows_it() {
    let made = |profile, source| compiled(profile, source);
    let (Some(mesh), Some(usual), Some(depth), Some(more)) = (made("ms_6_5", TRIANGLE), made("ps_6_0", USUAL), made("ps_6_0", DEPTH), made("ps_6_0", WANTS_MORE)) else { return };
    let of = |stage| Data::of(stage).written();
    let all = [
        (M, 4, 0, of(MESH), mesh),
        (P, 2, 0, of(PIXEL), usual.clone()),
        (P, 2, 4, Vec::new(), depth.clone()),
        (OTHER, 2, 0, of(PIXEL), usual.clone()),
        (OTHER, 2, 4, Vec::new(), more),
    ];
    let pack = pack("by_depth", &all);
    let spared = |pixel, mut g: Graphics, takes| {
        let p = Pipeline { compute: None, mesh: Some(M), vertex: None, pixel: Some(pixel), graphics: Some(g.clone()) };
        let mut programs = Programs::of(&pack, &p, false).unwrap();
        let says = spare_with(&pack, &mut programs, Some(&mut g), takes);
        let Pixel::Of(shader) = programs.pixel else { panic!("no pixel program") };
        assert_eq!(shader.stage, Stage::Pixel);
        (says, *shader.code == depth[..], g.depth.DepthFunc == D3D12_COMPARISON_FUNC_GREATER)
    };
    assert_eq!(spared(P, world(), Takes::All), ("by depth", true, true));
    assert_eq!(spared(P, world(), Takes::None), ("", false, false));
    assert_eq!(spared(P, world(), Takes::Stopped), ("", false, false), "no card was seen to stop in it");
    let mut glass = world();
    glass.depth.DepthWriteMask = D3D12_DEPTH_WRITE_MASK_ZERO;
    assert_eq!(spared(P, glass, Takes::All), ("", false, false));
    assert_eq!(spared(OTHER, world(), Takes::All), ("", false, false), "it takes what the mesh program does not hand on");
}

#[test]
fn by_itself_only_the_programs_cards_stopped_in_are_taken() {
    let [unset, on, off, odd] = [None, Some(" On "), Some("0"), Some("?")].map(Takes::of);
    assert_eq!([unset, on, off, odd], [Takes::Stopped, Takes::All, Takes::None, Takes::Stopped]);
    assert!(STOPPED.is_sorted() && STOPPED.iter().all(|&p| unset.has(p) && on.has(p) && !off.has(p)));
    assert_eq!([unset, on, off].map(|t| t.has(P)), [false, true, false]);
}
