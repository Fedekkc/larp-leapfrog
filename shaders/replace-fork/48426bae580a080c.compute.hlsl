// 48426bae580a080c, compute: CSGenerateHairIB. larp-leapfrog 2 (fork, Fase 3), from larp-amd 4.6.1's fork file. GPL-3.0-or-later.
// Not in shaders/replace (every file there is always used): opt-in. apps/clancy/build.rs compiles it into
// target/shader-replace-fork (bin\shader-replace-fork in the zip, both view-heap layouts) and the layer uses
// it only with CLANCY_FORK_REPLACE=48426bae580a080c (or =all); docs/LEAD_SHADERS.md.
// Checked against this translator: the 1.7.1 and 1.7.5 translations of the program (IR dumped offline with
// crates/clancy-shader/examples/fork_shader_stats.rs, CLANCY_FORK_SHADER_DUMP=1) are the same operations as
// larp's this file was written from; interface: 12 user-data dwords (4, 5, 6, 7, 11), raw SRVs t252, t253 space1.
//
// Console program (GFX10, wave64, numthreads(64,1,1), 130 groups): thread idx = (group + ud11) * 64 + lane.
// Each thread looks for the FIRST strand i in [0, count) (count = ud7, records from ud6) whose range
// [rec.dw8 & 0x0fffffff, +(rec.dw12 & 0x01ffffff)) holds idx; the console does it with a scalar loop
// (one s_buffer_load_dwordx2 per strand, scalar cache) that ends when every lane has its strand.
// The translation (MEDIDO, IR dumped offline) turns that loop into a per-lane loop with a vector
// load per strand and per iteration (and a cut at 4,096 iterations): one memory latency per strand.
// Here the same search reads 64 (or 32) strands per load, one per lane, and every lane tests them
// with WaveReadLaneAt (uniform index: v_readlane), in strand order, so each lane keeps the first match:
// the same result as the console. A lane with no strand stores nothing, as on the console.
// The rest (division of idx - rec.dw8 by 6*(b0-1), the quad table {0,1,2,1,3,2} the console code
// carries after s_endpgm, the typed store of 4 copies at index idx) follows the translation's IR
// operation by operation (same float reciprocal and legacy multiply by 0 as the translation).
//
// Bindings (README "Bindings"): the translation's interface, 12 user-data dwords: 4 = table 0 (the
// strand records, raw, at table byte 96), 5 = table 1 (the UAV, typed, at table byte 0, read as a slot
// alone), 6 = first strand, 7 = strand count, 11 = first group (Other 260). t252/t253 space1.

#include "view_heap_layout.hlsli"

ByteAddressBuffer table_lists : register(t252, space1);
ByteAddressBuffer view_shifts : register(t253, space1);
cbuffer UserData : register(b0, space0) { uint4 ud[3]; };

static const uint RAW_CLAMP = 2147483584u;   // translation: min(byte, 0x7fffffc0)
static const uint SEARCH_CAP = 65536u;       // safety: strands searched at most (console: none; translation: 4096)

uint list_dword(uint table_ud, uint table_byte)
{
    return table_lists.Load(min(((table_ud + table_byte) >> 5u) << 2u, RAW_CLAMP));
}

// The raw view of a table's buffer and the byte its bytes begin at (README "Descriptors"; IR of the
// translation: bit 31 = the bytes lie in title memory, at (dword << 4) of the heap view).
void raw_view(uint dw, out uint slot, out uint base)
{
    if ((dw >> 31u) != 0u) {
        slot = HEAP_VIEW_SLOT;
        base = dw << 4u;
    } else {
        slot = min(dw, NULL_SLOT);
        base = view_shifts.Load(min(min(dw, 2097151u) << 2u, RAW_CLAMP));
    }
}

uint raw_load(uint slot, uint base, uint offset)
{
    uint b = base + offset;
    b = (b < base) ? offset : b;   // as the translation: a sum past 2^32 takes the offset alone
    ByteAddressBuffer v = ResourceDescriptorHeap[slot];
    return v.Load(min(b, RAW_CLAMP));
}

[numthreads(64, 1, 1)]
void main(uint3 gid : SV_GroupID, uint3 tid : SV_GroupThreadID)
{
    const uint t0 = ud[1].x;          // ud 4
    const uint t1 = ud[1].y;          // ud 5
    const uint first = ud[1].z;       // ud 6
    const uint count = min(ud[1].w, SEARCH_CAP);   // ud 7
    const uint idx = ((gid.x + ud[2].w) << 6u) + tid.x;   // ud 11: group base

    uint slot, base;
    raw_view(list_dword(t0, 96u), slot, base);

    const uint lanes = WaveGetLaneCount();
    const uint me = WaveGetLaneIndex();
    uint found = 0xffffffffu;
    // Uniform loop: every lane runs every pass (WaveReadLaneAt needs the whole wave).
    for (uint c = 0u; c < count; c += lanes) {
        uint s = 0u, n = 0u;
        const uint i = c + me;
        if (i < count) {
            const uint rec = (first + i) * 24u;
            s = raw_load(slot, base, rec + 8u) & 0x0fffffffu;
            n = raw_load(slot, base, rec + 12u) & 0x01ffffffu;
        }
        const uint m = min(lanes, count - c);
        for (uint j = 0u; j < m; ++j) {
            const uint sj = WaveReadLaneAt(s, j);
            const uint nj = WaveReadLaneAt(n, j);
            // console: sj <= idx && idx < sj + nj (no wrap: sj < 2^28, nj < 2^25)
            if (found == 0xffffffffu && sj <= idx && idx < sj + nj) {
                found = first + c + j;
            }
        }
        if (WaveActiveAllTrue(found != 0xffffffffu)) {
            break;
        }
    }
    if (found == 0xffffffffu) {
        return;
    }

    // From here as the translation's IR (block B7), lane by lane.
    const uint rec = found * 24u;
    const uint d8 = raw_load(slot, base, rec + 8u);
    const uint d20 = raw_load(slot, base, rec + 20u);
    const uint a = idx - d8;
    const uint b0 = d20 & 255u;
    const uint dv = b0 * 6u - 6u;
    const uint ng = 6u - 6u * b0;
    const float rcp = 1.0f / (float)dv;
    const float scaled = (rcp == 0.0f) ? 0.0f : asfloat(0x4f7ffffeu) * rcp;
    uint v6 = (uint)scaled;
    v6 = v6 + (uint)(((uint64_t)v6 * (uint64_t)(ng * v6)) >> 32);
    uint q = (uint)(((uint64_t)a * (uint64_t)v6) >> 32);
    uint r = a - q * dv;
    const bool c1 = r >= dv;
    r = c1 ? r - dv : r;
    q = c1 ? q + 1u : q;
    const bool c2 = r >= dv;
    r = c2 ? r - dv : r;
    q = c2 ? q + 1u : q;
    const uint r6 = (uint)(((uint64_t)0xaaaaaaabu * (uint64_t)r) >> 32) >> 2u;   // r / 6
    const uint k = r - r6 * 6u;                                                    // r % 6
    static const uint QUAD[6] = { 0u, 1u, 2u, 1u, 3u, 2u };
    const uint value = ((b0 * q + r6) << 1u) + QUAD[min(k, 5u)];

    const uint uslot = min(list_dword(t1, 0u), NULL_SLOT);
    RWBuffer<float4> o = ResourceDescriptorHeap[uslot];
    const float f = asfloat(value);
    o[min(idx, 134217727u)] = float4(f, f, f, f);
}
