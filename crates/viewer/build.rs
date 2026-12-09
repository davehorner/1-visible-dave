fn main() {
    println!("cargo:rerun-if-env-changed=CARGO_FEATURE_SCRIPTING");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var_os("CARGO_FEATURE_SCRIPTING").is_some()
    {
        // The embedded Shell runtime overflows Windows' default 1 MiB UI-thread
        // stack in debug builds. Reserve more address space; pages commit on demand.
        let flag = if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
            "/STACK:16777216"
        } else {
            "-Wl,--stack,16777216"
        };
        println!("cargo:rustc-link-arg-bin=visible-dave={flag}");
    }
}
