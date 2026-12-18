fn main() {
    #[cfg(feature="pd")]
    if std::env::var("CARGO_CFG_TARGET_FAMILY").as_deref()==Ok("wasm"){
        let root=std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
        let output=root.join("emidi-web");
        if output.exists(){
            let resolved=output.canonicalize().expect("resolve generated assets");
            assert_eq!(resolved.parent(),Some(root.canonicalize().unwrap().as_path()));
            std::fs::remove_dir_all(resolved).expect("clear generated assets");
        }
        e_midi::pd::write_web_assets(output).expect("stage e_midi embedded browser assets");
    }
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
        println!("cargo:rustc-link-arg-examples={flag}");
    }
}
