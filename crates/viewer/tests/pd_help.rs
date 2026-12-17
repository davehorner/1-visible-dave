#[cfg(all(feature = "pd-editor", not(target_family = "wasm")))]
#[test]
fn pd_editor_opens_without_requesting_help() {
    use gpui_pd::EditorHost;
    let storage = std::env::temp_dir().join(format!("visible-dave-help-startup-{}", std::process::id()));
    let host = gpui_pd::native_host::NativeHost::new_with_help(storage, true)
        .expect("editor initializes offline with help enabled");
    assert!(!host.poll().iter().any(|(_, message)| message.contains("help catalog")));
    host.dispatch("stop", "").expect("editor remains usable");
}
