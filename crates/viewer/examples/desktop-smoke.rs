// Launch the desktop UI independently of an already running visible-dave binary.
#[cfg(not(any(target_family = "wasm", target_os = "android")))]
fn main() { brain_viewer::run(); }

#[cfg(any(target_family = "wasm", target_os = "android"))]
fn main() {}
