// The filters of the finished picture (src/render/filters/, where each is told and has its reference on the processor): for finished.hlsl, which has what
// is named here and does not stand here. The numbers are those of finish.rs.
float3 graded(float3 c, float3 gains, float saturation, float3 tint, float tint_strength, float3 luma, float separation)
{
    c = max(c, 0.0) * gains;
    const float y = dot(c, luma);
    if (separation > 0.0)
    {
        const float3 others = 0.5 * (c.gbr + c.brg);
        const float3 s = max(c + separation * (c - others), 0.0);
        const float ys = dot(s, luma);
        c = ys > 1e-6 ? s * (y / ys) : s;
    }
    c = lerp(c, y * tint, tint_strength);
    const float y2 = dot(c, luma);
    return max(y2 + (c - y2) * saturation, 0.0);
}

float3 s_curve(float3 x, float k)
{
    x = saturate(x);
    const float3 low = 0.5 * pow(2.0 * x, k);
    const float3 high = 1.0 - 0.5 * pow(2.0 - 2.0 * x, k);
    return select(x < 0.5, low, high);
}

#define REACH 0.25
#define FINE_LIMIT 0.06
#define GREY 0.25
#define COLOURED 0.6
#define A 4.5
#define B 1.5
#define C 10.5
#define D 4.5
cbuffer Finish : register(b1)
{
    float3 strip_r; float clarity;
    float3 strip_g; float sharpness;
    float3 strip_b; float split;
    float3 shadow_tint; float grain;
    float3 light_tint; float vignette;
    float2 texel_size; float spread; float code_white;
    float2 across; uint seed; uint cell;
    uint parts; float greys;
};
float light_at(float2 uv)
{
    return dot(max(plane.SampleLevel(stretch, uv, 0).rgb, 0.0), grade_luma) / code_white;
}
// A ring's tap: how much lighter it is than the pixel, nothing once too far.
float ring(float2 uv, float2 at, float x)
{
    const float d = light_at(uv + at * spread * texel_size) - x;
    return d * saturate(1.0 - abs(d) / REACH);
}
// One draw a grain, from -1 to 1, mostly near 0.
float noise(uint2 at)
{
    uint h = at.x * 0x9E3779B1u ^ at.y * 0x85EBCA77u ^ seed * 0xC2B2AE3Du;
    h ^= h >> 16; h *= 0x85EBCA6Bu;
    h ^= h >> 13; h *= 0xC2B2AE35u;
    h ^= h >> 16;
    return (float(h & 0xFFFFu) - float(h >> 16)) / 65535.0;
}
float4 finished(Corner c) : SV_Target
{
    const float2 uv = c.uv;
    float4 col = plane.SampleLevel(stretch, uv, 0);
    const bool hdr = (flags & 1u) != 0u;
    float gain = exposure_mul;
    [branch] if ((parts & 1u) != 0u)
    {
        const float x = dot(max(col.rgb, 0.0), grade_luma) / code_white;
        float away = 0.0;
        [branch] if (sharpness > 0.0)
        {
            const float near = 0.25 * (light_at(uv + float2(texel_size.x, 0.0)) + light_at(uv - float2(texel_size.x, 0.0))
                                       + light_at(uv + float2(0.0, texel_size.y)) + light_at(uv - float2(0.0, texel_size.y)));
            const float d = sharpness * (x - near);
            away += d / (1.0 + abs(d) / FINE_LIMIT);
        }
        [branch] if (clarity > 0.0)
        {
            const float around = ring(uv, float2(A, B), x) + ring(uv, float2(-B, A), x)
                               + ring(uv, float2(-A, -B), x) + ring(uv, float2(B, -A), x)
                               + ring(uv, float2(C, -D), x) + ring(uv, float2(D, C), x)
                               + ring(uv, float2(-C, D), x) + ring(uv, float2(-D, -C), x);
            away -= clarity * around / 8.0;
        }
        const float ratio = 1.0 + 4.0 * saturate(1.0 - x) * away;
        if (hdr)
        {
            const float was = pq_to_linear((x * code_white).xxx).x;
            gain *= was > 1e-4 ? pq_to_linear((x * ratio * code_white).xxx).x / was : 1.0;
        }
        else
        {
            gain *= pow(ratio, 2.2);
        }
    }
    float3 lin = hdr ? pq_to_linear(col.rgb) * (gain / paper_white_nits) : pow(max(col.rgb, 0.0), 2.2) * gain;
    const float3 own = lin;
    [branch] if ((parts & 2u) != 0u)
    {
        const float y = dot(lin, grade_luma);
        const float3 print = max(float3(dot(strip_r, lin), dot(strip_g, lin), dot(strip_b, lin)), 0.0);
        const float yp = dot(print, grade_luma);
        lin = yp > 1e-6 ? print * (y / yp) : print;
    }
    lin = graded(lin, grade_gains, grade_saturation, grade_tint, grade_tint_strength, grade_luma, grade_separation);
    [branch] if ((parts & 4u) != 0u)
    {
        const float y = dot(lin, grade_luma);
        const float at = pow(saturate(y), 1.0 / 2.2);
        lin = lerp(lin, y * lerp(shadow_tint, light_tint, at * at * (3.0 - 2.0 * at)), split);
    }
    [branch] if ((parts & 32u) != 0u)
    {
        const float top = max(own.r, max(own.g, own.b));
        const float low = min(own.r, min(own.g, own.b));
        const float grey = 1.0 - smoothstep(GREY, COLOURED, (top - low) / max(top, 1e-6));
        const float lit = smoothstep(0.1, 0.4, pow(saturate(dot(own, grade_luma)), 1.0 / 2.2));
        const float pink = greys * grey * lit * max(min(lin.r, lin.b) - lin.g, 0.0);
        const float3 clean = lin - float3(pink, 0.0, pink);
        lin = clean * (dot(lin, grade_luma) / max(dot(clean, grade_luma), 1e-6));
    }
    [branch] if ((parts & 8u) != 0u)
    {
        const float2 from = (uv * 2.0 - 1.0) * across;
        const float fall = 1.0 + vignette * dot(from, from);
        lin /= fall * fall;
    }
    if (hdr)
    {
        lin = 0.18 * pow(max(lin, 0.0) / 0.18, grade_contrast);
        col.rgb = linear_to_pq(lin * paper_white_nits);
    }
    else
    {
        col.rgb = s_curve(pow(saturate(lin), 1.0 / 2.2), grade_contrast);
    }
    [branch] if ((parts & 16u) != 0u)
    {
        const float x = dot(col.rgb, grade_luma) / code_white;
        col.rgb = saturate(col.rgb * (1.0 + grain * noise(uint2(c.at.xy / float(cell))) * saturate(1.0 - x)));
    }
    return col;
}
