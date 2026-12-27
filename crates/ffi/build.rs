//! The shared library's link settings: the name a program records for it, and no libraries it
//! uses nothing from. Windows needs none: rustc writes the exports and the import library, and
//! the library pins itself when first called (`pin` in `src/lib.rs`).

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if std::env::var("CARGO_CFG_TARGET_VENDOR").as_deref() == Ok("apple") {
        // The `libc` crate links libiconv on Apple systems, though nothing here calls it.
        println!("cargo::rustc-link-arg-cdylib=-Wl,-dead_strip_dylibs");
        // Found next to the program, or wherever its run paths say, not at the build path.
        println!("cargo::rustc-link-arg-cdylib=-Wl,-install_name,@rpath/libhtm.dylib");
    } else if os == "linux" {
        // Unversioned, the file's own name: hosts load it by path and check htm_abi_version.
        println!("cargo::rustc-link-arg-cdylib=-Wl,-soname,libhtm.so");
        // Never unloaded: PHP without preloading closes the library after each request, which
        // would start the process's state (the request limit, the HTTP client) again each time.
        println!("cargo::rustc-link-arg-cdylib=-Wl,-z,nodelete");
    }
}
