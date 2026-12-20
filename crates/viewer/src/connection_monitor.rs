use super::*;
pub(super) fn monitor_safe_area() -> (f32, f32, f32, f32) {
    #[cfg(target_os = "android")]
    if let Some(window) =
        gpui_mobile::android::jni::platform().and_then(|platform| platform.primary_window())
    {
        let safe = window.safe_area_insets_logical();
        return (safe.top, safe.right, safe.bottom, safe.left);
    }
    (0., 0., 0., 0.)
}

#[derive(Default)]
pub(super) struct Monitor {
    position: Option<[f32; 2]>,
    drag: Option<[f32; 2]>,
    compact: bool,
    #[cfg(target_family = "wasm")]
    disconnected_ble: bool,
    was_active: bool,
    had_clock: bool,
    sounds: LinkSounds,
    #[cfg(not(target_family = "wasm"))]
    effect: Option<e_midi::audio::Player>,
}
impl Viewer {
    pub(super) fn disconnect_session(&mut self) {
        self.connection_monitor.sounds = LinkSounds::default();
        #[cfg(all(
            feature = "ble",
            not(any(target_family = "wasm", target_os = "android"))
        ))]
        if crate::ble_native::enabled() || crate::ble_native::status().starts_with("BLE:") {
            crate::ble_native::stop();
        }
        #[cfg(target_os = "android")]
        if crate::ble_clock::enabled() {
            if let Err(e) = crate::ble_clock::stop() {
                self.music.status = e;
            }
        }
        self.music.leave_network();
        self.connection_monitor.drag = None;
        self.connection_monitor.had_clock = false;
        self.connection_monitor.compact = false;
    }
    pub(super) fn with_connection_monitor(
        &mut self,
        content: Div,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let s = self.music.network_status();
        #[cfg(all(
            feature = "ble",
            not(any(target_family = "wasm", target_os = "android"))
        ))]
        let s = {
            let mut status = s;
            if !status.active && crate::ble_native::status().starts_with("BLE:") {
                status.message = crate::ble_native::status();
            }
            status
        };
        #[cfg(target_family = "wasm")]
        let (visible, host, ble) = {
            // Leaving clears the transport. Keep a manual BLE disconnect visible
            // until Dismiss or a new session, including while still in Scan.
            if s.active {
                self.connection_monitor.disconnected_ble = false;
            }
            let ble = s.transport == "BLE" || self.connection_monitor.disconnected_ble;
            (s.active || ble, false, ble)
        };
        #[cfg(not(target_family = "wasm"))]
        let (visible, host, ble) = {
            #[cfg(target_os = "android")]
            let ble = crate::ble_clock::enabled();
            #[cfg(all(feature = "ble", not(target_os = "android")))]
            let ble = crate::ble_native::enabled() || (!s.active && s.message.starts_with("BLE:"));
            #[cfg(all(not(feature = "ble"), not(target_os = "android")))]
            let ble = false;
            (s.active || ble, s.host, ble)
        };
        let monitor = &mut self.connection_monitor;
        if monitor.was_active && !s.active {
            monitor.compact = false;
        }
        monitor.was_active = s.active;
        if !s.active || !ble {
            monitor.had_clock = false;
        }
        if !visible || self.ble_dialog {
            monitor.drag = None;
            crate::touch::set_connection_panel(None);
            return content;
        }
        let clock = self.music.session_clock();
        let synced = s.active && clock.is_some();
        monitor.had_clock |= ble && synced;
        let recovering = monitor.had_clock && !synced && !host;
        let linked = synced || recovering;
        let kind = if ble { "BLE" } else { "LAN" };
        let title = format!(
            "{kind} · {} host{}",
            u8::from(linked),
            if linked { "" } else { "s" }
        );
        #[cfg(not(target_family = "wasm"))]
        let title = if host {
            format!("{kind} · {} peers · {} ready", s.peers, s.ready)
        } else {
            title
        };
        let label = if !s.active {
            "Disconnected"
        } else if host {
            "Hosting"
        } else if synced {
            "Synced"
        } else if recovering {
            "Resynchronizing"
        } else {
            "Connecting"
        };
        let color = if !s.active {
            0xff887c
        } else if synced || host {
            0x54d2aa
        } else {
            0xf0c264
        };
        let timing = clock.map(|c| {
            if host {
                format!("Max RTT {:.0} ms", c.rtt_ms)
            } else {
                format!("RTT {:.0} ms · offset {:+.0} ms", c.rtt_ms, c.offset_ms)
            }
        });
        #[cfg(feature = "pd-editor")]
        let detail = self.presentation_sync.live.status.clone().unwrap_or(s.message);
        #[cfg(not(feature = "pd-editor"))]
        let detail = s.message;
        let compact = monitor.compact;
        let safe = monitor_safe_area();
        let size = window.viewport_size();
        let width = (f32::from(size.width) - safe.1 - safe.3 - 12.)
            .clamp(0., if compact { 206. } else { 254. });
        let height = if compact { 34. } else { 140. };
        let right = (f32::from(size.width) - safe.1 - width - 6.).max(safe.3);
        let bottom = (f32::from(size.height) - safe.2 - height - 6.).max(safe.0);
        let [x, y] = monitor.position.unwrap_or([right, safe.0 + 60.]);
        let (x, y) = (x.clamp(safe.3, right), y.clamp(safe.0, bottom));
        crate::touch::set_connection_panel(Some([x, y, width, height]));
        let mut panel = div()
            .id("session-monitor")
            .absolute()
            .left(px(x - safe.3))
            .top(px(y - safe.0))
            .w(px(width))
            .h(px(height))
            .occlude()
            .rounded_md()
            .shadow_lg()
            .border_1()
            .border_color(rgb(0x506580))
            .bg(rgb(0x101d2c))
            .text_color(rgb(0xe5edf7))
            .text_size(px(12.))
            .flex()
            .flex_col()
            .px_2()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _, cx| cx.stop_propagation()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(32.))
                    .gap_1()
                    .child(
                        div()
                            .id("session-handle")
                            .flex_1()
                            .h_full()
                            .flex()
                            .items_center()
                            .gap_1()
                            .cursor_move()
                            .child(div().rounded_full().size(px(8.)).bg(rgb(color)))
                            .child(title)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                    this.connection_monitor.drag = Some([
                                        x - f32::from(event.position.x),
                                        y - f32::from(event.position.y),
                                    ]);
                                    cx.stop_propagation();
                                }),
                            ),
                    )
                    .child(
                        Button::new("session-collapse")
                            .label(if compact { "+" } else { "−" })
                            .small()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.connection_monitor.compact = !this.connection_monitor.compact;
                                cx.notify();
                            })),
                    ),
            );
        if !compact {
            let buttons = div().flex().gap_1().items_center().h(px(38.)).child(
                self.button(
                    "session-disconnect",
                    if host {
                        "Stop hosting"
                    } else if s.active {
                        "Disconnect"
                    } else {
                        "Dismiss"
                    },
                    false,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    #[cfg(target_family = "wasm")]
                    {
                        this.connection_monitor.disconnected_ble =
                            ble && this.music.network_status().active;
                    }
                    this.disconnect_session();
                    cx.notify();
                })),
            );
            #[cfg(feature="pd-editor")]
            let buttons=buttons.when(self.pd_mode, |b|{
                let enabled=self.presentation_sync.play.enabled;
                if host{
                    b.child(self.button("pd-play-mode",if enabled{"Play ✓"}else{"Watch"},enabled)
                      .on_click(cx.listener(|this,_,_,cx|{
                        let play=&mut this.presentation_sync.play;
                        play.enabled=!play.enabled;
                        play.marks.clear();
                        cx.notify();
                      })))
                }else{b.child(if enabled{"Play"}else{"Watch"})}
            });
            #[cfg(target_family = "wasm")]
            let buttons = buttons.when(ble, |b| {
                b.child(
                    self.button("session-reconnect", "Reconnect", true)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.connection_monitor.had_clock = false;
                            warm_alarm();
                            this.music.join_ble();
                            cx.notify();
                        })),
                )
            });
            panel =
                panel
                    .child(div().text_color(rgb(color)).child(
                        timing.map_or_else(|| label.to_owned(), |t| format!("{label} · {t}")),
                    ))
                    .child(
                        div()
                            .flex_1()
                            .overflow_hidden()
                            .text_color(rgb(0xbccde0))
                            .child(detail),
                    )
                    .child(buttons);
        }
        div()
            .relative()
            .size_full()
            .child(content)
            .child(panel)
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                if let Some([dx, dy]) = this.connection_monitor.drag {
                    this.connection_monitor.position = Some([
                        f32::from(event.position.x) + dx,
                        f32::from(event.position.y) + dy,
                    ]);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.connection_monitor.drag = None),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.connection_monitor.drag = None),
            )
    }
}

#[derive(Default)]
struct LinkSounds {
    peers: usize,
    recovering: bool,
}
impl LinkSounds {
    fn update(
        &mut self,
        ble: bool,
        host: bool,
        synced: bool,
        bound: usize,
    ) -> Option<&'static str> {
        if ble && !host && !synced {
            self.recovering = self.peers > 0;
            return None;
        }
        let peers = if !ble {
            0
        } else if host {
            bound
        } else {
            1
        };
        let lost = peers < self.peers;
        self.peers = peers;
        let recovered = std::mem::take(&mut self.recovering);
        if lost {
            Some("panic.mid")
        } else if recovered && !host {
            Some("confirm.mid")
        } else {
            None
        }
    }
}

impl Viewer {
    pub(super) fn poll_ble_alarm(&mut self, active: bool, host: bool, synced: bool) {
        #[cfg(target_family = "wasm")]
        let (ble, bound) = (self.music.network_status().transport == "BLE", 0);
        #[cfg(target_os = "android")]
        let (ble, bound) = (crate::ble_clock::enabled(), crate::ble_clock::bound_peers());
        #[cfg(all(
            feature = "ble",
            not(any(target_os = "android", target_family = "wasm"))
        ))]
        let (ble, bound) = (
            crate::ble_native::enabled(),
            crate::ble_native::bound_peers(),
        );
        #[cfg(all(
            not(feature = "ble"),
            not(any(target_os = "android", target_family = "wasm"))
        ))]
        let (ble, bound) = (false, 0);
        let Some(name) = self
            .connection_monitor
            .sounds
            .update(active && ble, host, synced, bound)
        else {
            return;
        };
        if self.music.muted || self.music.volume == 0 {
            return;
        }
        let songs = e_midi::portable::SONGS;
        let Some(index) = songs.iter().position(|s| s.filename == name) else {
            return;
        };
        // A separate player keeps notifications out of the shared transport.
        #[cfg(not(target_family = "wasm"))]
        {
            let player = self
                .connection_monitor
                .effect
                .get_or_insert_with(Default::default);
            player.change_volume(i16::from(self.music.volume) - i16::from(player.volume));
            player.select(index);
        }
        #[cfg(target_family = "wasm")]
        if let Ok(timeline) = e_midi::portable::parse_midi(songs[index].bytes) {
            let notes: Vec<f32> = timeline
                .notes
                .iter()
                .flat_map(|n| [n.start, n.duration, n.key as f32, n.velocity as f32])
                .collect();
            play_effect(&notes, self.music.volume);
        }
    }
}

#[cfg(target_family = "wasm")]
#[wasm_bindgen::prelude::wasm_bindgen(inline_js = r#"
let ctx;
export function warm_alarm(){
  try {
    ctx ??= new (globalThis.AudioContext || globalThis.webkitAudioContext)();
    void ctx.resume().catch(()=>{});
  } catch {}
}
export function play_effect(notes,volume){
  if(ctx?.state!=='running')return;
  const base=ctx.currentTime;
  for(let i=0;i<notes.length;i+=4){
    const start=base+notes[i],end=start+notes[i+1];
    const osc=ctx.createOscillator(),gain=ctx.createGain();
    osc.frequency.value=440*2**((notes[i+2]-69)/12);
    gain.gain.setValueAtTime(0,start);
    gain.gain.linearRampToValueAtTime(0.1*volume/100*notes[i+3]/127,Math.min(start+0.005,end));
    gain.gain.linearRampToValueAtTime(0,end+0.03);
    osc.connect(gain).connect(ctx.destination);
    osc.start(start);
    osc.stop(end+0.03);
  }
}
"#)]
extern "C" {
    pub(super) fn warm_alarm();
    fn play_effect(notes: &[f32], volume: u8);
}

#[cfg(test)]
mod sound_tests {
    use super::LinkSounds;
    #[test]
    fn ble_notifications_are_edge_triggered() {
        let mut s = LinkSounds::default();
        for (active, sync, expected) in [
            (true, false, None),
            (true, true, None),
            (true, false, None),
            (true, true, Some("confirm.mid")),
            (true, true, None),
            (true, false, None),
            (false, false, Some("panic.mid")),
            (false, false, None),
        ] {
            assert_eq!(s.update(active, false, sync, 0), expected);
        }
        assert_eq!(s.update(true, true, true, 2), None);
        assert_eq!(s.update(true, true, true, 1), Some("panic.mid"));
        for name in ["panic.mid", "confirm.mid"] {
            let song = e_midi::portable::SONGS
                .iter()
                .find(|s| s.filename == name)
                .unwrap();
            assert!(!e_midi::portable::parse_midi(song.bytes)
                .unwrap()
                .notes
                .is_empty());
        }
    }
}
