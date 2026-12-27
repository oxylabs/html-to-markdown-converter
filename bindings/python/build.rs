//! On Apple systems, links the module without the libraries it uses nothing from.

fn main() {
    // The `libc` crate links libiconv on Apple systems, though nothing here calls it; without
    // this the module would load it for nothing.
    if std::env::var("CARGO_CFG_TARGET_VENDOR").as_deref() == Ok("apple") {
        println!("cargo:rustc-cdylib-link-arg=-Wl,-dead_strip_dylibs");
    }
}
