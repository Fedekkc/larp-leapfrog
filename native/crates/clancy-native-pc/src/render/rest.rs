//! `CLANCY_MESH_REST=1`: a mesh pipeline is not left bound behind its own draws. (Origin: NOTICE.md.)
//!
//! RTX 50 cards stop for good, with no address they could not read, in lists of mesh draws (reports of 2026-12-28: RTX 5060, 5060 Ti and 5070). The
//! cause is not known. Another maker's card stopped whenever a mesh pipeline stayed bound while copies, clears, dispatches, barriers or the list's end
//! were recorded behind it: with this a list gets a plain pipeline, with which nothing is ever drawn, in front of any such work, and the mesh pipeline
//! again before its next draw. The picture is the same. Cards elsewhere were lost in the same way with it, and it takes a few hundredths of the
//! frame rate: so it is only there to be tried.
use std::sync::OnceLock;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;

use crate::d3d::err;

const PLAIN: &[u8] = include_bytes!("../../shaders/rest.dxil");

/// The plain pipeline; `None` where a mesh pipeline may stay bound.
pub(super) fn plain(device: &ID3D12Device) -> Option<&'static ID3D12PipelineState> {
    static MADE: OnceLock<Option<ID3D12PipelineState>> = OnceLock::new();
    MADE.get_or_init(|| {
        if std::env::var("CLANCY_MESH_REST").map_or(true, |said| said.trim() != "1") {
            return None;
        }
        match make(device) {
            Ok(made) => {
                tracing::info!("PC renderer: no mesh pipeline stays bound behind its draws (CLANCY_MESH_REST=1)");
                Some(made)
            }
            Err(why) => {
                tracing::warn!("PC renderer: mesh pipelines stay bound behind their draws: {why}");
                None
            }
        }
    })
    .as_ref()
}

/// The plain pipeline on `device`.
pub(super) fn make(device: &ID3D12Device) -> Result<ID3D12PipelineState, String> {
    let what = "the pipeline that takes a mesh pipeline's place";
    // SAFETY: descriptions that live for the calls; a program of ours.
    unsafe {
        let mut blob = None;
        D3D12SerializeRootSignature(&D3D12_ROOT_SIGNATURE_DESC::default(), D3D_ROOT_SIGNATURE_VERSION_1_0, &mut blob, None).map_err(err(what))?;
        let blob = blob.ok_or("no root signature")?;
        let bytes = std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
        let signature: ID3D12RootSignature = device.CreateRootSignature(0, bytes).map_err(err(what))?;
        let mut desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::ManuallyDrop::new(Some(signature)),
            VS: D3D12_SHADER_BYTECODE { pShaderBytecode: PLAIN.as_ptr().cast(), BytecodeLength: PLAIN.len() },
            SampleMask: u32::MAX,
            RasterizerState: D3D12_RASTERIZER_DESC { FillMode: D3D12_FILL_MODE_SOLID, CullMode: D3D12_CULL_MODE_NONE, DepthClipEnable: true.into(), ..Default::default() },
            PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_POINT,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        let made = device.CreateGraphicsPipelineState(&desc);
        std::mem::ManuallyDrop::drop(&mut desc.pRootSignature);
        made.map_err(err(what))
    }
}

/// The mesh pipeline of an open list, where it is not to stay bound.
#[derive(Default)]
pub(super) struct Rest {
    /// It, and whether the plain one is there in its place.
    mesh: Option<(ID3D12PipelineState, bool)>,
}

impl Rest {
    /// The list has this pipeline now: `mesh` where it is one of a mesh program that is not to stay.
    pub(super) fn has(&mut self, mesh: Option<&ID3D12PipelineState>) {
        self.mesh = mesh.map(|p| (p.clone(), false));
    }

    /// Work that is no draw comes next in `list`.
    pub(super) fn off(&mut self, list: &ID3D12GraphicsCommandList, plain: Option<&ID3D12PipelineState>) {
        if let (Some((_, away @ false)), Some(plain)) = (&mut self.mesh, plain) {
            // SAFETY: an open list; the pipeline lives as long as the process.
            unsafe { list.SetPipelineState(plain) };
            *away = true;
        }
    }

    /// A draw with the list's pipeline comes next.
    pub(super) fn on(&mut self, list: &ID3D12GraphicsCommandList) {
        if let Some((mesh, away @ true)) = &mut self.mesh {
            // SAFETY: an open list, and the pipeline it had, which stays as long as the lists that may have it.
            unsafe { list.SetPipelineState(&*mesh) };
            *away = false;
        }
    }
}
