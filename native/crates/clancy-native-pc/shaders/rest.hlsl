// The pipeline that takes the place of a mesh pipeline behind its draws (src/render/rest.rs). Nothing is ever drawn with it.
//
// Compile (Windows SDK 10.0.26100, with dxil.dll beside dxc.exe so the result is signed):
//   dxc -T vs_6_0 -E main -Fo rest.dxil rest.hlsl
float4 main() : SV_Position {
    return float4(2, 2, 2, 1);
}
