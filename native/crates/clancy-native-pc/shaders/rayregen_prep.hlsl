// AMD FSR Ray Regeneration prepass (src/render/rayregen.rs): converts depth, motion vectors,
// unpacked G-buffer normals/albedo and HDR colour into the forms FidelityFX Denoiser 1.2.1 expects.
//
//   dxc -T cs_6_0 -E main -O3 -Qstrip_reflect -Qstrip_debug -Fo rayregen_prep.dxil rayregen_prep.hlsl

cbuffer Prep : register(b0)
{
    uint Width;
    uint Height;
    uint MvWidth;      // the vectors' extent in use (render, or output for vectors at the output's size)
    uint MvHeight;
    float2 MvToUv;
    uint HavePrev;
    float AlbedoLeast;
    float4 DepthCoef;  // P32, P33, P23, P22 of the view-to-clip matrix (row vectors)
    float2 JitterUv;   // taken off the vectors: the jitter's change in UV (vectors made with jitter)
    float2 Pad;
};

Texture2D<float> tDepth : register(t0);
Texture2D<float4> tVectors : register(t1);
Texture2D<float4> tNormals : register(t2);   // world normal, roughness in w
Texture2D<float4> tDiffuse : register(t3);   // linear diffuse albedo
Texture2D<float4> tSpecular : register(t4);  // linear specular albedo
Texture2D<float> tPrevDepth : register(t5);  // the previous frame's linear depth
Texture2D<float4> tColor : register(t6);     // the colour the title hands its upscaler

RWTexture2D<float> uDepth : register(u0);
RWTexture2D<float4> uMotion : register(u1);
RWTexture2D<float4> uNormals : register(u2);
RWTexture2D<float4> uAlbedo : register(u3);
RWTexture2D<float4> uLight : register(u4);   // the colour without the albedo

static const float FAR = 3.0e38;
static const float DELTA_MOST = 60000.0;
static const float HALF_MOST = 65504.0;

float linear_depth(float d)
{
    float den = d * DepthCoef.z - DepthCoef.w;
    float z = (DepthCoef.x - d * DepthCoef.y) / den;
    if (abs(den) < 1e-20 || isnan(z) || isinf(z))
    {
        float mid = (DepthCoef.x - 0.5 * DepthCoef.y) / (0.5 * DepthCoef.z - DepthCoef.w);
        return mid < 0.0 ? -FAR : FAR;
    }
    return clamp(z, -FAR, FAR);
}

float2 octahedron(float3 n)
{
    n.xy /= abs(n.x) + abs(n.y) + abs(n.z);
    float2 k = float2(n.x >= 0.0 ? 1.0 : -1.0, n.y >= 0.0 ? 1.0 : -1.0);
    if (n.z < 0.0)
    {
        n.xy = (1.0 - abs(n.yx)) * k;
    }
    return n.xy * 0.5 + 0.5;
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    if (id.x >= Width || id.y >= Height)
    {
        return;
    }
    int3 c = int3(id.xy, 0);
    float z = linear_depth(tDepth.Load(c));
    uDepth[id.xy] = z;

    uint2 mc = min((id.xy * uint2(MvWidth, MvHeight)) / uint2(Width, Height), uint2(MvWidth - 1, MvHeight - 1));
    float2 mv = tVectors.Load(int3(mc, 0)).xy * MvToUv - JitterUv;
    if (any(isnan(mv)) || any(isinf(mv)))
    {
        mv = float2(0.0, 0.0);
    }
    float delta = 0.0;
    if (HavePrev != 0)
    {
        float2 uv = (float2(id.xy) + 0.5) / float2(Width, Height) + mv;
        if (all(uv >= 0.0) && all(uv < 1.0))
        {
            uint2 pc = min(uint2(uv * float2(Width, Height)), uint2(Width - 1, Height - 1));
            delta = clamp(tPrevDepth.Load(int3(pc, 0)) - z, -DELTA_MOST, DELTA_MOST);
        }
    }
    uMotion[id.xy] = float4(mv, delta, 0.0);

    float4 n = tNormals.Load(c);
    float3 nn = dot(n.xyz, n.xyz) > 1e-8 ? normalize(n.xyz) : float3(0.0, 0.0, 1.0);
    uNormals[id.xy] = float4(octahedron(nn), saturate(n.w), 0.0);

    float3 albedo = saturate(tDiffuse.Load(c).rgb + tSpecular.Load(c).rgb);
    uAlbedo[id.xy] = float4(albedo, 1.0);

    // The light alone: the colour over the albedo, channel by channel, floored.
    float3 color = tColor.Load(c).rgb;
    if (any(isnan(color)) || any(isinf(color)))
    {
        color = float3(0.0, 0.0, 0.0);
    }
    float3 light = color / max(albedo, AlbedoLeast);
    uLight[id.xy] = float4(min(max(light, 0.0), HALF_MOST), 1.0);
}
