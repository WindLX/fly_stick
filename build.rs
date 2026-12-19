// Use the target OS, not the build host: Linux can cross-compile the Windows wheel.
fn main() {
    println!("cargo:rerun-if-changed=src/inner/gameinput.cpp");
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        cc::Build::new()
            .cpp(true)
            .file("src/inner/gameinput.cpp")
            .compile("stick_sdk");
        for lib in ["gameinput", "cfgmgr32", "hid"] {
            println!("cargo:rustc-link-lib={lib}");
        }
    }
}
