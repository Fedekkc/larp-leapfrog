//! Radeon ray-tracing stability guards for Windows AMD drivers.
//!
//! 1. **Empty TLAS has one unreachable triangle (`CLANCY_RT_EMPTY_TOP`):** avoids Radeon hangs on 0-instance TLAS traversal.
//! 2. **Full barriers around far-light gather dispatches (`CLANCY_RT_GATHER_BARRIER`):** avoids Radeon hangs on indirect gather dispatches.
//! 3. **Keep RT structure backing mapped (`CLANCY_RT_STAYS_MAPPED`):** prevents Radeon `DEVICE_REMOVED` when idle RT tiles are unmapped.
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R32G32B32_FLOAT, DXGI_FORMAT_UNKNOWN};

use super::*;

/// How far out the triangle lies on each axis, in metres. Below 2^24, so corners a metre apart stay distinct.
const FAR: f32 = 1.0e7;
const TRIANGLE: [f32; 9] = [FAR, -FAR, FAR, FAR + 1.0, -FAR, FAR, FAR, -FAR, FAR + 1.0];
const INSTANCE_AT: usize = 64;
const BYTES: usize = INSTANCE_AT + size_of::<D3D12_RAYTRACING_INSTANCE_DESC>();
const _: () = assert!(size_of::<[f32; 9]>() <= INSTANCE_AT);

/// The screen probes' gather and the irradiance cache's gather.
const GATHERS: [u64; 2] = [0x3592_426e_3e91_42d8, 0xb58e_b3ca_6ee4_6427];

pub(super) fn asked(name: &str, default: bool) -> bool {
    match std::env::var(name).ok().map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("1" | "on" | "true" | "yes") => true,
        Some("0" | "off" | "false" | "no") => false,
        _ => default,
    }
}

/// Whether the card is a Radeon with AMD's Windows driver.
fn wanted(name: &str, radeon: Option<Radeon>) -> bool {
    asked(name, radeon.is_some() && !crate::panels::on_wine())
}

/// Whether the empty TLAS should contain an unreachable triangle instance.
pub(super) fn far(radeon: Option<Radeon>) -> bool {
    wanted("CLANCY_RT_EMPTY_TOP", radeon)
}

/// Whether memory of a [`Field`] stays mapped for the lifetime of the session.
pub(in crate::render) fn stays_mapped() -> bool {
    wanted("CLANCY_RT_STAYS_MAPPED", crate::render::card::radeon())
}

/// Whether a compute program is one of the two far-light gathers that need full barriers on Radeon.
pub(in crate::render) fn gathers(compute: Option<u64>) -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let on = || wanted("CLANCY_RT_GATHER_BARRIER", crate::render::card::radeon());
    #[cfg(test)]
    let on = on();
    #[cfg(not(test))]
    let on = *ON.get_or_init(on);
    let _ = &ON;
    compute.is_some_and(|hash| GATHERS.contains(&hash)) && on
}

fn instance(bottom: u64) -> D3D12_RAYTRACING_INSTANCE_DESC {
    D3D12_RAYTRACING_INSTANCE_DESC {
        Transform: [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0],
        _bitfield1: 0xff << 24,
        _bitfield2: 0,
        AccelerationStructure: bottom,
    }
}

pub(super) struct Far {
    from: Mapped,
    geometry: [D3D12_RAYTRACING_GEOMETRY_DESC; 1],
    bottom: u64,
    scratch: ID3D12Resource,
}

impl Far {
    pub(super) fn new(device: &ID3D12Device, own: &ID3D12Device5, structures: &Field) -> Result<Far, String> {
        let from = Mapped::new(device, BYTES as u64)?;
        let geometry = [D3D12_RAYTRACING_GEOMETRY_DESC {
            Type: D3D12_RAYTRACING_GEOMETRY_TYPE_TRIANGLES,
            Flags: D3D12_RAYTRACING_GEOMETRY_FLAG_OPAQUE,
            Anonymous: D3D12_RAYTRACING_GEOMETRY_DESC_0 {
                Triangles: D3D12_RAYTRACING_GEOMETRY_TRIANGLES_DESC {
                    Transform3x4: 0,
                    IndexFormat: DXGI_FORMAT_UNKNOWN,
                    VertexFormat: DXGI_FORMAT_R32G32B32_FLOAT,
                    IndexCount: 0,
                    VertexCount: 3,
                    IndexBuffer: 0,
                    VertexBuffer: D3D12_GPU_VIRTUAL_ADDRESS_AND_STRIDE { StartAddress: from.va, StrideInBytes: 12 },
                },
            },
        }];
        let [bytes, notes, _] = ask(own, &inputs(BOTTOM, FAST_TRACE, 1, 0, &geometry));
        let (bottom, scratch) = (structures.va + structures.take(bytes)?, own_buffer(device, notes)?);
        // SAFETY: the whole mapping is ours and both fit within `BYTES`.
        unsafe {
            std::ptr::copy_nonoverlapping(TRIANGLE.as_ptr().cast::<u8>(), from.cpu as *mut u8, size_of_val(&TRIANGLE));
            ((from.cpu + INSTANCE_AT) as *mut D3D12_RAYTRACING_INSTANCE_DESC).write_unaligned(instance(bottom));
        }
        Ok(Far { from, geometry, bottom, scratch })
    }

    pub(super) fn top(&self) -> D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS {
        inputs(TOP, FAST_TRACE, 1, self.from.va + INSTANCE_AT as u64, &[])
    }

    /// # Safety
    /// `list` is being recorded and `self` stays alive until execution finishes.
    pub(super) unsafe fn build(&self, list: &ID3D12GraphicsCommandList7) {
        let desc = D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC {
            DestAccelerationStructureData: self.bottom,
            Inputs: inputs(BOTTOM, FAST_TRACE, 1, 0, &self.geometry),
            SourceAccelerationStructureData: 0,
            // SAFETY: live buffer.
            ScratchAccelerationStructureData: unsafe { self.scratch.GetGPUVirtualAddress() },
        };
        // SAFETY: caller's list; our own buffers.
        unsafe { list.BuildRaytracingAccelerationStructure(&desc, None) };
        barrier(list);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_triangle_is_out_of_reach_and_has_an_area() {
        assert!(TRIANGLE.iter().all(|v| v.abs() >= 1.0e6));
        let edge = |i: usize| [0, 1, 2].map(|n| TRIANGLE[3 * i + n] - TRIANGLE[n]);
        assert_eq!((edge(1), edge(2)), ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0]));
        let one = instance(0x1234_5600);
        assert_eq!((one._bitfield1 >> 24, one._bitfield2, one.AccelerationStructure), (0xff, 0, 0x1234_5600));
    }
}
