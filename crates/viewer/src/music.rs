#[cfg(not(any(target_family = "wasm", target_os = "android")))]
pub use e_midi::audio::Player;
#[cfg(target_family = "wasm")]
pub use e_midi::browser::Player;

pub fn player() -> Player {
    #[cfg(all(feature = "experimental-iox-tunnel", not(any(target_family = "wasm", target_os = "android"))))]
    if let Err(error) = crate::experimental_tunnel::configure() { log::error!("Tunnel setup: {error}"); }
    #[allow(unused_mut)]
    let mut player = Player::default();
    #[cfg(not(any(target_family = "wasm", target_os = "android")))]
    player.enable_ipc();
    #[cfg(all(feature = "experimental-iox-tunnel", not(any(target_family = "wasm", target_os = "android"))))]
    crate::experimental_tunnel::start();
    #[cfg(all(feature = "experimental-iox-tunnel", not(any(target_family = "wasm", target_os = "android"))))]
    if crate::experimental_tunnel::enabled() {
        player.use_ipc_network(true);
        player.start_network(if benchmark_mode().is_some() { join_options() } else { host_options() });
    }
    #[cfg(not(any(target_family = "wasm", target_os = "android")))]
    if benchmark_mode().as_deref() == Some("direct") { player.start_network(join_options()); }
    #[cfg(not(any(target_family = "wasm", target_os = "android")))]
    if let Ok(role) = std::env::var("VISIBLE_DAVE_NETWORK") {
        match role.as_str() {
            "host" => player.start_network(e_midi::network::Options::host()),
            "join" => player.start_network(e_midi::network::Options::join(None)),
            _ => {}
        }
    }
    player
}

// Keep the vendored crate's JNI bridge linked into the NativeActivity library.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_zeroconf_android_NsdBridge_initialize(
    env: zeroconf::android::jni::JNIEnv<'_>,
    class: zeroconf::android::jni::objects::JClass<'_>,
    context: zeroconf::android::jni::objects::JObject<'_>,
) {
    zeroconf::android::initialize_from_java(env, class, context);
}

#[cfg(target_os = "android")]
static ANDROID_PLAYER: std::sync::OnceLock<std::sync::Mutex<e_midi::audio::Player>> =
    std::sync::OnceLock::new();

#[cfg(target_os = "android")]
fn android_player() -> &'static std::sync::Mutex<e_midi::audio::Player> {
    ANDROID_PLAYER.get_or_init(|| {
        #[allow(unused_mut)]
        let mut player = e_midi::audio::Player::default();
        #[cfg(feature = "experimental-iox-tunnel")]
        if crate::experimental_tunnel::enabled() {
            match crate::experimental_tunnel::configure() {
                Ok(()) => {
                    player.enable_ipc();
                    player.use_ipc_network(true);
                    crate::experimental_tunnel::start();
                    player.start_network(if benchmark_mode().is_some() { host_options() } else { join_options() });
                    log::info!("Visible Dave Android player: experimental IPC enabled");
                }
                Err(error) => log::error!("Tunnel setup: {error}"),
            }
        }
        if benchmark_mode().as_deref() == Some("direct") { player.start_network(host_options()); }
        std::sync::Mutex::new(player)
    })
}

pub fn benchmark_mode() -> Option<String> {
    #[cfg(feature="transport-benchmark")]
    { std::env::var("VISIBLE_DAVE_BENCH").ok().filter(|s| s == "direct" || s == "tunnel") }
    #[cfg(not(feature="transport-benchmark"))]
    { None }
}

#[cfg(not(target_family = "wasm"))]
pub fn host_options() -> e_midi::network::Options {
    #[allow(unused_mut)]
    let mut options = e_midi::network::Options::host();
    if benchmark_mode().as_deref() == Some("direct") { options.port=7477; options.advertise=false; }
    #[cfg(feature="experimental-iox-tunnel")]
    if crate::experimental_tunnel::enabled() { options.port=7467; options.advertise=false; }
    options
}
#[cfg(not(target_family = "wasm"))]
pub fn join_options() -> e_midi::network::Options {
    #[allow(unused_mut)]
    let mut options = e_midi::network::Options::join(None);
    if benchmark_mode().as_deref() == Some("direct") {
        options.port=7477;
        options.endpoint=std::env::var("VISIBLE_DAVE_BENCH_DIRECT_ENDPOINT").ok();
    }
    #[cfg(feature="experimental-iox-tunnel")]
    if crate::experimental_tunnel::enabled() { options.port=7467; }
    options
}

/// Android windows can be recreated while the process-scoped audio player lives on.
#[cfg(target_os = "android")]
pub struct Player {
    pub selected: usize,
    pub playing: bool,
    pub muted: bool,
    pub volume: u8,
    pub status: String,
}
#[cfg(target_os = "android")]
impl Default for Player {
    fn default() -> Self {
        let mut p = Self {
            selected: 0,
            playing: false,
            muted: false,
            volume: 40,
            status: String::new(),
        };
        p.sync();
        p
    }
}
#[cfg(target_os = "android")]
impl Player {
    pub fn transpose(&self) -> i8 { android_player().lock().unwrap().transpose() }
    pub fn cycle_transpose(&mut self) { android_player().lock().unwrap().cycle_transpose(); }
    pub fn set_group(&mut self, group: u8) {
        android_player().lock().unwrap().set_group(group);
    }
    pub fn group_settings(&self) -> (u16, [String; 2]) {
        android_player().lock().unwrap().group_settings()
    }
    pub fn cycle_group_part(&mut self, group: usize) {
        android_player().lock().unwrap().cycle_group_part(group);
    }
    pub fn cycle_group_bars(&mut self) {
        android_player().lock().unwrap().cycle_group_bars();
    }
    pub fn play_groups(&mut self) {
        android_player().lock().unwrap().play_groups();
    }
    pub fn start_network(&mut self, options: e_midi::network::Options) {
        android_player().lock().unwrap().start_network(options);
        self.sync();
    }
    pub fn leave_network(&mut self) {
        android_player().lock().unwrap().leave_network();
        self.sync();
    }
    pub fn network_status(&self) -> e_midi::network::Status {
        android_player().lock().unwrap().network_status()
    }
    pub fn play_together(&mut self) {
        android_player().lock().unwrap().play_together();
    }
    pub fn trade_bars(&mut self) {
        android_player().lock().unwrap().trade_bars();
    }
    pub fn pause_together(&mut self) {
        android_player().lock().unwrap().pause_together();
    }
    fn sync(&mut self) -> bool {
        let mut p = android_player().lock().unwrap();
        let network_changed = p.poll();
        let changed = network_changed
            || self.selected != p.selected
            || self.playing != p.playing
            || self.status != p.status
            || self.muted != p.muted
            || self.volume != p.volume;
        self.selected = p.selected;
        self.playing = p.playing;
        self.muted = p.muted;
        self.volume = p.volume;
        self.status = p.status.clone();
        changed
    }
    pub fn select(&mut self, index: usize) {
        android_player().lock().unwrap().select(index);
        self.sync();
    }
    pub fn toggle(&mut self) {
        android_player().lock().unwrap().toggle();
        self.sync();
    }
    pub fn mute(&mut self) {
        android_player().lock().unwrap().mute();
        self.sync();
    }
    pub fn change_volume(&mut self, delta: i16) {
        android_player().lock().unwrap().change_volume(delta);
        self.sync();
    }
    pub fn poll(&mut self) -> bool {
        self.sync()
    }
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_visibledave_brain_MainActivity_pauseMusic(
    _: *mut std::ffi::c_void,
    _: *mut std::ffi::c_void,
) {
    if let Some(mut player) = ANDROID_PLAYER.get().and_then(|p| p.lock().ok()) {
        player.pause();
        player.leave_network();
    }
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_visibledave_brain_MainActivity_hasMusicSession(
    _: *mut std::ffi::c_void,
    _: *mut std::ffi::c_void,
) -> u8 {
    ANDROID_PLAYER
        .get()
        .and_then(|p| p.lock().ok())
        .is_some_and(|mut p| {
            p.poll();
            p.playing || p.network_status().active
        }) as u8
}

// Debug builds accept explicit adb test actions without depending on screen coordinates.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_visibledave_brain_MainActivity_networkTestCommand(
    _: *mut std::ffi::c_void,
    _: *mut std::ffi::c_void,
    command: i32,
) {
    let mut p = android_player().lock().unwrap();
    match command {
        1 => p.start_network(host_options()),
        2 => p.start_network(join_options()),
        3 => p.play_together(),
        4 => p.pause_together(),
        5 => {
            p.leave_network();
            p.pause();
        }
        6 => p.trade_bars(),
        7 => p.play_groups(),
        8 => p.set_group(0),
        9 => p.set_group(1),
        _ => {}
    }
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_visibledave_brain_MainActivity_isMusicPlaying(
    _: *mut std::ffi::c_void,
    _: *mut std::ffi::c_void,
) -> u8 {
    ANDROID_PLAYER
        .get()
        .and_then(|p| p.lock().ok())
        .is_some_and(|mut p| {
            p.poll();
            p.playing
        }) as u8
}
