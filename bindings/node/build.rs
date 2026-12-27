//! Links the addon the way Node.js loads it; on Apple systems, without the libraries it uses
//! nothing from and without the build directory in its name.

fn main() {
    napi_build::setup();
    // The `libc` crate links libiconv on Apple systems, though nothing here calls it; without
    // this the addon would load it for nothing.
    if std::env::var("CARGO_CFG_TARGET_VENDOR").as_deref() == Ok("apple") {
        println!("cargo:rustc-cdylib-link-arg=-Wl,-dead_strip_dylibs");
        // The addon's own name, which Node.js does not use (it loads the file by path): neutral,
        // not the path of the build directory.
        println!(
            "cargo:rustc-cdylib-link-arg=-Wl,-install_name,@rpath/html-to-markdown-converter.node"
        );
    }
}
