#[cfg(not(any(target_family = "wasm", target_os = "android")))]
pub use e_midi::audio::Player;
#[cfg(target_family = "wasm")]
pub use e_midi::browser::Player;

#[cfg(all(not(target_family = "wasm"), any(feature = "ble", target_os = "android")))]
pub(crate) fn ensure_ble_host(player: &mut e_midi::audio::Player) {
    let status = player.network_status();
    if status.active && status.host {
        return;
    }
    // start_network(host) on an external follower requests a LAN relay.
    // A GATT server needs its own host clock and must accept peer transports.
    player.leave_network();
    let mut options = e_midi::network::Options::host();
    options.advertise = false;
    player.start_network(options);
}

#[cfg(all(test, feature = "ble", not(target_family = "wasm")))]
#[test]
fn ble_follower_can_become_host_with_or_without_disconnect() {
    let mut player = e_midi::audio::Player::default();
    for disconnect in [true, false] {
        let mut follower = Some(player.join_ble_transport());
        if disconnect {
            drop(follower.take());
        }
        ensure_ble_host(&mut player);
        let status = player.network_status();
        assert!(status.host && !status.relay);
        assert!(player.peer_host().is_ok());
        assert!(player.peer_transport().is_ok());
    }
}

pub fn player() -> Player {
    #[allow(unused_mut)]
    let mut player = Player::default();
    #[cfg(not(any(target_family = "wasm", target_os = "android")))]
    player.enable_ipc();
    #[cfg(not(any(target_family = "wasm", target_os = "android")))]
    if let Ok(role) = std::env::var("VISIBLE_DAVE_NETWORK") {
        match role.as_str() {
            "host" => player.start_network(e_midi::network::Options::host()),
            "join" => player.start_network(e_midi::network::Options::join(
                std::env::var("VISIBLE_DAVE_NETWORK_ENDPOINT").ok(),
            )),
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
pub(crate) fn android_player() -> &'static std::sync::Mutex<e_midi::audio::Player> {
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
    pub fn play_coin_cue(&mut self){android_player().lock().unwrap().play_coin_cue();}
    pub fn meters(&self)->e_midi::metering::Levels {android_player().lock().unwrap().meters()}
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
    pub fn session_clock(&self) -> Option<e_midi::session::SessionClock> {
        android_player().lock().unwrap().session_clock()
    }
    pub fn current_application(&self) -> Option<e_midi::session::ApplicationCue> {
        android_player().lock().unwrap().current_application()
    }
    pub fn publish_snapshot(&self, revision: u64, data: Vec<u8>) -> bool {
        android_player().lock().unwrap().publish_snapshot(revision, data)
    }
    pub fn take_snapshot(&self) -> Option<(e_midi::session::ApplicationCue, e_midi::session::ApplicationSnapshot)> {
        android_player().lock().unwrap().take_snapshot()
    }
    pub fn take_application(&self) -> Option<e_midi::session::ApplicationCue> {
        android_player().lock().unwrap().take_application()
    }
    pub fn publish_application(&self, schema: u32, value: u32, lead_ms: u32) -> anyhow::Result<e_midi::session::ApplicationCue> {
        android_player().lock().unwrap().publish_application(schema, value, lead_ms)
    }
    pub fn send_application_input(&self, data: Vec<u8>) {
        android_player().lock().unwrap().send_application_input(data)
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
        player.poll();
        if player.network_status().active {
            player.pause_together();
        } else {
            player.pause();
        }
    }
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_visibledave_brain_MainActivity_playMusic(
    _: *mut std::ffi::c_void,
    _: *mut std::ffi::c_void,
) {
    if let Some(mut player) = ANDROID_PLAYER.get().and_then(|p| p.lock().ok()) {
        player.poll();
        if !player.playing {
            player.toggle();
        }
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
    #[cfg(feature="pd-editor")]
    if (200..=239).contains(&command){crate::ui::pd_audit::request(command);return;}
    #[cfg(all(feature="pd-timing",feature="scan"))]
    if (2800..=3200).contains(&command){crate::ui::pd_audit::request(command);return;}
    let mut p = android_player().lock().unwrap();
    match command {
        1 => p.start_network(e_midi::network::Options::host()),
        2 => p.start_network(e_midi::network::Options::join(None)),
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
        21 => {if !p.muted {p.mute();}},
        22 => {if p.muted {p.mute();}},
        #[cfg(feature="pd")]
        30 | 31 => {
            let index=e_midi::pd::file_index("sync-test/clocked-tone.pd").unwrap();
            let song=e_midi::pd::assigned_file(index).unwrap();
            if command==30 {p.leave_network();p.pause();}
            if let Err(error)=p.assign(song){log::error!("Assigned Pd test: {error}");}
        },
        100..=199 => {
            let index=(command-100) as usize;
            if index<e_midi::portable::embedded_songs().len(){p.leave_network();p.pause();p.select(index);}
        },
        #[cfg(feature="pd")]
        300..=399 => {
            let offset=(command-300) as usize;
            if let Some(entry)=e_midi::portable::embedded_songs().get(e_midi::pd::MIDI_SONGS+offset){
                p.leave_network();p.pause();
                let song=e_midi::portable::AssignedSong::new(entry.filename,entry.source_bytes()).unwrap();
                if let Err(error)=p.assign(song){log::error!("Assigned embedded Pd test: {error}");}
            }
        },
        _ => {}
    }
    p.poll();
    let levels=p.meters();
    let network=p.network_status();
    log::info!("EMIDI_ANDROID_TEST {}",serde_json::json!({
        "action":command,"selected":p.selected,"playing":p.playing,"muted":p.muted,
        "position":p.position_seconds(),"rms":levels.rms,"peak":levels.peak,"status":p.status,
        "catalogSize":e_midi::portable::embedded_songs().len(),
        "networkActive":network.active,"networkHost":network.host,"ready":network.ready,
        "sequence":network.sequence,"driftMs":network.drift_ms,"startErrorMs":network.start_error_ms,"catchingUp":network.catching_up
    }));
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

// Browser audio must start within the click that grants user activation.
#[cfg(target_family="wasm")]
#[wasm_bindgen::prelude::wasm_bindgen(inline_js = "export function audioGestureActive() { return !!navigator.userActivation?.isActive; }")]
extern "C" {
    #[wasm_bindgen::prelude::wasm_bindgen(js_name=audioGestureActive)]
    pub fn gesture_active() -> bool;
}

/// Advance only naturally completed local ragtime tracks. Pause and mute retain
/// their transport state; joined sessions continue to follow their host.
pub fn poll_playlist(player: &mut Player) -> bool {
    let changed=player.poll();
    if let Some(next)=next_track(player.selected,player.playing,&player.status,player.network_status().active) {
        player.select(next);
        return true;
    }
    changed
}
fn next_track(selected: usize, playing: bool, status: &str, joined: bool) -> Option<usize> {
    if !joined && !playing && selected<3 && status.starts_with("Finished") {
        Some((selected+1)%3)
    } else {None}
}
#[cfg(test)]
mod playlist_tests {
    use super::*;
    #[test]
    fn ragtime_playlist_wraps_without_restarting_paused_or_network_music() {
        for (current,next) in [(0,1),(1,2),(2,0)] {
            assert_eq!(next_track(current,false,"Finished 3:00 / 3:00",false),Some(next));
        }
        for (selected,playing,status,joined) in [(0,false,"Paused",false),(1,true,"Playing",false),(2,false,"Finished",true),(3,false,"Finished",false),(0,false,"Audio: failed",false)] {
            assert_eq!(next_track(selected,playing,status,joined),None);
        }
    }
}
