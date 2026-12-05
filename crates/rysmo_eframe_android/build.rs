fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") {
        // android-activity discovers this ABI entrypoint by name at runtime.
        println!("cargo:rustc-link-arg-cdylib=-Wl,--undefined=android_main");
        println!("cargo:rustc-link-arg-cdylib=-Wl,--export-dynamic");
    }
}
