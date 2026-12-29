// AMD FSR Ray Regeneration remodulation pass (src/render/rayregen.rs): multiplies the denoised
// light back by the floored albedo so texture detail stays crisp.
//
//   dxc -T cs_6_0 -E main -O3 -Qstrip_reflect -Qstrip_debug -Fo rayregen_remod.dxil rayregen_remod.hlsl

cbuffer Remod : register(b0)
{
    uint Width;
    uint Height;
    float AlbedoLeast;
    uint Pad;
};

Texture2D<float4> tLight : register(t0);   // the library's output: the light, denoised
Texture2D<float4> tAlbedo : register(t1);  // the prepass's albedo

RWTexture2D<float4> uColor : register(u0); // the colour FSR upscales

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    if (id.x >= Width || id.y >= Height)
    {
        return;
    }
    int3 c = int3(id.xy, 0);
    float3 light = tLight.Load(c).rgb;
    float3 albedo = tAlbedo.Load(c).rgb;
    // The same floor as the prepass's divided by.
    float3 color = light * max(albedo, AlbedoLeast);
    uColor[id.xy] = float4(color, 1.0);
}
