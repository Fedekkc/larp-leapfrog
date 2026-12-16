//! Compiles D3D12 Memory Allocator and the layer's two C functions over it (`d3d12ma/`), for
//! `src/texheap.rs`. Only a Windows target has D3D12.

fn main() {
    println!("cargo:rerun-if-changed=d3d12ma");
    // The directory line covers files added or removed; these name the files
    // compiled below and the header both of them include, so an edit of one
    // reruns the build even where a directory timestamp would not.
    println!("cargo:rerun-if-changed=d3d12ma/D3D12MemAlloc.cpp");
    println!("cargo:rerun-if-changed=d3d12ma/D3D12MemAlloc.h");
    println!("cargo:rerun-if-changed=d3d12ma/shim.cpp");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut build = cc::Build::new();
    build
        .cpp(true)
        .std("c++17")
        .include("d3d12ma")
        .file("d3d12ma/D3D12MemAlloc.cpp")
        .file("d3d12ma/shim.cpp")
        .warnings(false);
    // The shim catches what its counts throw (`d3d12ma/shim.cpp`); without
    // `/EHsc` MSVC catches it but runs no destructor on the way, so a lock
    // taken by a guard stays taken. GCC and Clang unwind by default.
    if build.get_compiler().is_like_msvc() {
        build.flag("/EHsc");
        // The allocator's std::mutex built at run time, as the Visual C++
        // runtime of before 14.40 (msvcp140.dll) expects: a newer compiler
        // builds it constant, and an older runtime installed on the PC then
        // reads a null where it looks for the lock's table at the first
        // lock (MSVCP140.dll+0x18c34 at the start). Microsoft's own switch
        // for this; a newer runtime takes either form.
        build.define("_DISABLE_CONSTEXPR_MUTEX_CONSTRUCTOR", None);
    }
    build.compile("clancy_d3d12ma");
    cc::Build::new()
        .file("d3d12ma/seh_guard.c")
        .warnings(false)
        .compile("clancy_seh_guard");
}
