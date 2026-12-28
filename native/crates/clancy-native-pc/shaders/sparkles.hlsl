// Points that flash in what shines, brought down before the upscaler gets the picture (src/render/sparkles.rs).
//
//   dxc -T cs_6_0 -E main -Fo sparkles.dxil sparkles.hlsl
//
// For each pixel: where it was in the picture before, by how it moved. With nothing there (another depth, out of the picture) it stays as it is. Else
// the bound is `k` times the brightest of the 3x3 there; a pixel brighter than that is brought down to it, in its own colour, unless all of its
// neighbours are as bright (the light changed, not a point) or it was brought down in the `release` pictures before (a light that stays).
cbuffer Constants : register(b0) {
    uint2 render;
    float2 vscale;
    float k;
    float alpha;
    float inv_pre;
    float depth_tol;
    uint flags;
    uint release;
};
#define F_VALID 1u
#define F_DEPTH_INVERTED 2u
Texture2D<float4> colour : register(t0);
Texture2D<float4> depth : register(t1);
Texture2D<float4> vectors : register(t2);
RWTexture2D<float4> bounded : register(u0);
RWTexture2D<uint> before : register(u1);
RWTexture2D<uint> after : register(u2);

bool finite4(float4 v) {
    uint4 e = asuint(v) & 0x7f800000u;
    return all(e != 0x7f800000u);
}

float luma(float4 c) {
    return max(dot(c.rgb, float3(0.2126, 0.7152, 0.0722)), 0.0);
}

float history_luma(uint h) {
    return f16tof32(h & 0x7fffu);
}

float history_depth(uint h) {
    return f16tof32(((h >> 17) & 0x1fffu) << 1);
}

uint history_streak(uint h) {
    return ((h >> 15) & 1u) | ((h >> 30) << 1);
}

bool history_low(uint h) {
    return ((h >> 16) & 1u) != 0u;
}

// `rzh` the depth's half float, its lowest bit already 0.
uint history_pack(float l, uint rzh, uint streak, bool low) {
    return (f32tof16(l) & 0x7fffu) | ((streak & 1u) << 15) | ((low ? 1u : 0u) << 16) | ((rzh & 0x3ffeu) << 16)
        | ((streak >> 1) << 30);
}

// Whether the 8 neighbours of `p` are all beyond `b`: above it, or under it.
// `light` their colours' sum, for its hue.
bool all_beyond(int2 p, int2 last, float b, bool above, out float3 light) {
    bool all_b = true;
    light = 0.0;
    [unroll] for (int ny = -1; ny <= 1; ny++) {
        [unroll] for (int nx = -1; nx <= 1; nx++) {
            if (nx == 0 && ny == 0) {
                continue;
            }
            int2 r = clamp(p + int2(nx, ny), int2(0, 0), last);
            float4 n = colour.Load(int3(r, 0));
            n = finite4(n) ? n : 0.0;
            float nl = luma(n) * inv_pre;
            light += max(n.rgb, 0.0);
            all_b = all_b && (above ? nl > b : nl < b);
        }
    }
    return all_b;
}

// The pixel at `p` (inside the render size): its colour bounded into ours,
// its history after.
void spike(int2 p) {
    float4 c = colour.Load(int3(p, 0));
    int2 last = int2(render) - 1;
    float d = depth.Load(int3(p, 0)).x;
    float rz = (flags & F_DEPTH_INVERTED) != 0u ? d : 1.0 - d;
    // Held in 0-1, where a depth is: the packing's room; compared as kept.
    uint rzh = f32tof16(min(max(rz, 0.0), 1.0)) & 0x3ffeu;
    rz = f16tof32(rzh);
    bool sound = finite4(c);
    float l = sound ? luma(c) * inv_pre : 0.0;
    float4 o = c;
    bool has_history = false;
    float here = 0.0;
    uint streak = 0u;
    bool low = false;
    if ((flags & F_VALID) != 0u && sound) {
        float2 m = vectors.Load(int3(p, 0)).xy * vscale;
        float2 at = float2(p) + 0.5 + m;
        if (all(m == m) && all(at >= 0.0) && all(at < float2(render))) {
            int2 q = int2(floor(at));
            uint h = before[q];
            float hz = history_depth(h);
            if (abs(rz - hz) <= depth_tol * max(rz, hz)) {
                has_history = true;
                here = history_luma(h);
                uint was = history_streak(h);
                bool was_low = history_low(h);
                float most = 0.0;
                [unroll] for (int dy = -1; dy <= 1; dy++) {
                    [unroll] for (int dx = -1; dx <= 1; dx++) {
                        int2 r = clamp(q + int2(dx, dy), int2(0, 0), last);
                        float hl = history_luma(before[r]);
                        most = max(most, hl);
                    }
                }
                float bound = k * most;
                if (l > bound) {
                    uint run = was_low ? 0u : was;
                    float3 light;
                    if (run < release && !all_beyond(p, last, bound, true, light)) {
                        o = float4(c.rgb * (bound / l), c.a);
                        l = bound;
                        streak = run + 1u;
                    }
                }
            }
        }
    }
    bounded[p] = o;
    float kept = has_history ? alpha * here + (1.0 - alpha) * l : l;
    // Held inside half floats: an infinite history would never bound again.
    after[p] = history_pack(min(kept, 65000.0), rzh, streak, low);
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    if (all(id.xy < render))
        spike(int2(id.xy));
}
