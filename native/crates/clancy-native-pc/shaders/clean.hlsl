// The picture, or how it moved, without what is no number: an upscaler spreads one such texel over its block and keeps it (src/render/clean.rs).
//
//   dxc -T cs_6_0 -E main -Fo clean.dxil clean.hlsl
float clean(float v, bool non_negative)
{
    if (!isfinite(v))
        return 0.0;
    return non_negative ? max(v, 0.0) : v;
}
float4 clean4(float4 v, bool non_negative)
{
    return float4(clean(v.x, non_negative), clean(v.y, non_negative),
                  clean(v.z, non_negative), clean(v.w, non_negative));
}

// What stands in for the broken colour at `at`: the mean of the finite ones
// around it, one texel away, else two, else four; 0 where all of them are
// broken. The brightest of three or more is left out, so a lone spark beside it
// is not made wider; it never goes into the sum, where it would round the
// colours of a dark place away. `size` texels of `from` are in use.
float3 around(Texture2D<float4> from, int2 at, int2 size)
{
    float4 sum = 0.0;
    [loop] for (int reach = 1; reach <= 4 && sum.w == 0.0; reach *= 2)
    {
        float3 top = 0.0;
        [loop] for (uint i = 0; i < 9; i++)
        {
            int2 beside = at + reach * (int2(i % 3, i / 3) - 1);
            if (all(beside >= 0) && all(beside < size))
            {
                float3 v = from.Load(int3(beside, 0)).rgb;
                if (all(isfinite(v)))
                {
                    v = max(v, 0.0);
                    bool brighter = dot(v, 1.0) > dot(top, 1.0);
                    sum += float4(brighter ? top : v, 1.0);
                    top = brighter ? v : top;
                }
            }
        }
        sum += sum.w > 2.0 ? float4(0.0, 0.0, 0.0, -1.0) : float4(top, 0.0);
    }
    return sum.rgb / max(sum.w, 1.0);
}

// The texel at `at`; with `fill`, a broken colour takes those around it.
float4 texel(Texture2D<float4> from, int2 at, int2 size, bool fill)
{
    float4 v = from.Load(int3(at, 0));
    [branch] if (fill && !all(isfinite(v.rgb)))
        v.rgb = around(from, at, size);
    return v;
}

cbuffer Constants : register(b0) {
    uint width;
    uint height;
    // 1: nothing below nought; 2: a broken colour takes those around it.
    uint flags;
};
Texture2D<float4> source_in : register(t0);
RWTexture2D<float4> clean_out : register(u0);

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    if (id.x >= width || id.y >= height)
        return;
    float4 v = texel(source_in, int2(id.xy), int2(width, height), (flags & 2u) != 0u);
    clean_out[id.xy] = clean4(v, (flags & 1u) != 0u);
}
