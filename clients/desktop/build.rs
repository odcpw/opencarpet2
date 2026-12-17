use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    // The browser presenter uses the headless mixer and a canvas for output.
    if env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("wasm32") {
        return;
    }
    println!("cargo:rerun-if-changed=src/sdl_shim.c");
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let obj = out_dir.join("sdl_shim.o");
    let lib = out_dir.join("libsdl_shim.a");

    for name in [
        "MC2_SDL_INCLUDE_DIR",
        "MC2_SDL_LIB_DIR",
        "MC2_SDL_CC",
        "MC2_SDL_AR",
        "CC",
        "AR",
    ] {
        println!("cargo:rerun-if-env-changed={name}");
    }
    let cc = env::var("MC2_SDL_CC")
        .or_else(|_| env::var("CC"))
        .unwrap_or_else(|_| "gcc".to_string());
    let ar = env::var("MC2_SDL_AR")
        .or_else(|_| env::var("AR"))
        .unwrap_or_else(|_| "ar".to_string());
    let headers =
        env::var("MC2_SDL_INCLUDE_DIR").unwrap_or_else(|_| "/usr/include/SDL2".to_string());
    let status = Command::new(&cc)
        .args([
            "-O2",
            "-Wall",
            "-Wextra",
            "-I",
            &headers,
            "-D_REENTRANT",
            "-c",
            "src/sdl_shim.c",
            "-o",
        ])
        .arg(&obj)
        .status()
        .expect("failed to invoke C compiler for sdl_shim.c");
    assert!(status.success(), "C compiler failed compiling sdl_shim.c");

    let status = Command::new(ar)
        .arg("rcs")
        .arg(&lib)
        .arg(&obj)
        .status()
        .expect("failed to invoke ar for libsdl_shim.a");
    assert!(status.success(), "ar failed archiving libsdl_shim.a");

    println!("cargo:rustc-link-search=native={}", out_dir.display());
    if let Ok(dir) = env::var("MC2_SDL_LIB_DIR") {
        println!("cargo:rustc-link-search=native={dir}");
    }
    if env::var("TARGET").as_deref() == Ok("x86_64-pc-windows-gnu") {
        // Give the desktop simulation the same headroom as a Unix main thread.
        println!("cargo:rustc-link-arg-bins=-Wl,--stack,16777216");
    }
    println!("cargo:rustc-link-lib=static=sdl_shim");
    println!("cargo:rustc-link-lib=SDL2");
}
