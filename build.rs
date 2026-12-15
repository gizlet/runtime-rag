//! Links Gizlet OS Runtime 1's `libraylib.so` (SONAME `libraylib.so.600`) when
//! `gizlet-os` is enabled, and links the statically compiled libretro core `.a`
//! when one of the WASM `core-*` features is enabled.

fn main() {
    println!("cargo:rerun-if-env-changed=GIZLET_RAYLIB_LIB");
    println!("cargo:rerun-if-env-changed=RAG_STATIC_CORE_DIR");
    println!("cargo:rerun-if-env-changed=RAG_STATIC_CORE_LIB");

    if std::env::var_os("CARGO_FEATURE_GIZLET_OS").is_some() {
        if let Some(dir) = std::env::var_os("GIZLET_RAYLIB_LIB") {
            println!("cargo:rustc-link-search=native={}", dir.to_string_lossy());
        }
    }

    let static_core = if std::env::var_os("CARGO_FEATURE_CORE_NESTOPIA").is_some() {
        Some("nestopia_libretro")
    } else if std::env::var_os("CARGO_FEATURE_CORE_GAMBATTE").is_some() {
        Some("gambatte_libretro")
    } else if std::env::var_os("CARGO_FEATURE_CORE_MGBA").is_some() {
        Some("mgba_libretro")
    } else {
        None
    };

    if let Some(default_name) = static_core {
        if let Some(dir) = std::env::var_os("RAG_STATIC_CORE_DIR") {
            println!("cargo:rustc-link-search=native={}", dir.to_string_lossy());
        }
        let lib = std::env::var("RAG_STATIC_CORE_LIB").unwrap_or_else(|_| default_name.to_string());
        println!("cargo:rustc-link-lib=static={lib}");
    }
}
