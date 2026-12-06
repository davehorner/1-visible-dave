#[cfg(not(any(target_family = "wasm", target_os = "android")))]
pub use e_midi::audio::Player;
#[cfg(target_family = "wasm")]
pub use e_midi::browser::Player;

pub fn player() -> Player {
    #[allow(unused_mut)]
    let mut player = Player::default();
    #[cfg(not(any(target_family = "wasm", target_os = "android")))]
    player.enable_ipc();
    player
}

#[cfg(target_os = "android")]
static ANDROID_PLAYER: std::sync::OnceLock<std::sync::Mutex<e_midi::audio::Player>> =
    std::sync::OnceLock::new();

#[cfg(target_os = "android")]
fn android_player() -> &'static std::sync::Mutex<e_midi::audio::Player> {
    ANDROID_PLAYER.get_or_init(Default::default)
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
    fn sync(&mut self) -> bool {
        let mut p = android_player().lock().unwrap();
        p.poll();
        let changed = self.selected != p.selected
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
