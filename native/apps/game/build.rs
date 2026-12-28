//! Windows finds the version and the folder of the Direct3D runtime among a program's exports.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    for name in ["D3D12SDKVersion", "D3D12SDKPath"] {
        println!("cargo:rustc-link-arg-bin=clancy-native=/EXPORT:{name},DATA");
    }
}
