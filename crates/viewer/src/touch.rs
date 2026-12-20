use gpui::{App, AppContext, AnyWindowHandle, Entity};
#[cfg(any(target_os = "android", target_family = "wasm"))]
use std::collections::HashMap;
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{Mutex,atomic::{AtomicBool,Ordering}},
};
#[derive(Clone, Copy, Debug)]
pub struct Contact {
    pub id: u64,
    pub phase: u8,
    pub position: [f32; 2],
    pub view: Option<usize>,
}
static QUEUE: Mutex<VecDeque<Contact>> = Mutex::new(VecDeque::new());
static SCENE_INPUT_ENABLED:AtomicBool=AtomicBool::new(true);
static POPUP_OPEN:AtomicBool=AtomicBool::new(false);
pub fn set_popup_open(open:bool) {POPUP_OPEN.store(open,Ordering::Relaxed);}
#[cfg(any(target_os="android",target_family="wasm",test))]
fn scene_input_allowed()->bool {
    SCENE_INPUT_ENABLED.load(Ordering::Relaxed) && !POPUP_OPEN.load(Ordering::Relaxed)
}
pub fn set_scene_input_enabled(enabled:bool) {
    let was_enabled=SCENE_INPUT_ENABLED.swap(enabled,Ordering::Relaxed);
    // Rendering expanded controls must not discard newly queued UI touches.
    if was_enabled && !enabled {QUEUE.lock().unwrap().clear();}
}
static BOUNDS: Mutex<[[f32; 4]; 3]> = Mutex::new([[0.; 4]; 3]);
static CONNECTION_PANEL:Mutex<Option<[f32;4]>>=Mutex::new(None);
pub fn set_connection_panel(bounds:Option<[f32;4]>){*CONNECTION_PANEL.lock().unwrap()=bounds;}
fn connection_hit(p:[f32;2])->bool{
    CONNECTION_PANEL.lock().unwrap().is_some_and(|b|p[0]>=b[0]&&p[1]>=b[1]&&p[0]<b[0]+b[2]&&p[1]<b[1]+b[3])
}
static FLOATING_OVERLAY:Mutex<Option<[f32;4]>>=Mutex::new(None);
pub fn set_floating_overlay(bounds:Option<[f32;4]>){*FLOATING_OVERLAY.lock().unwrap()=bounds;}
const OVERLAY_CONTACT:usize=usize::MAX;
fn overlay_hit(p:[f32;2])->bool{
    #[cfg(feature="pd-editor")]
    if gpui_pd::control_hit(p){return true;}
    connection_hit(p)||FLOATING_OVERLAY.lock().unwrap().is_some_and(|b|p[0]>=b[0]&&p[1]>=b[1]&&p[0]<b[0]+b[2]&&p[1]<b[1]+b[3])
}
pub fn bounds(view: usize, b: gpui::Bounds<gpui::Pixels>) {
    BOUNDS.lock().unwrap()[view] = [
        b.origin.x.into(),
        b.origin.y.into(),
        b.size.width.into(),
        b.size.height.into(),
    ];
}
#[cfg(any(target_os = "android", target_family = "wasm", test))]
fn hit(p: [f32; 2]) -> Option<usize> {
    if !scene_input_allowed() {return None;}
    if connection_hit(p)||FLOATING_OVERLAY.lock().unwrap().is_some_and(|b|p[0]>=b[0]&&p[1]>=b[1]&&p[0]<b[0]+b[2]&&p[1]<b[1]+b[3]){return None;}
    BOUNDS.lock().unwrap().iter().position(|b| {
        b[2] > 0. && p[0] >= b[0] && p[1] >= b[1] && p[0] < b[0] + b[2] && p[1] < b[1] + b[3]
    })
}
pub fn clear_hidden(count: usize) {
    for b in &mut BOUNDS.lock().unwrap()[count..] {
        *b = [0.; 4];
    }
}
pub fn height(view: usize) -> f32 {
    let b = BOUNDS.lock().unwrap()[view];
    b[3].max(1.)
}
pub fn image_point(view: usize, position: [f32;2], image: [u32;2]) -> Option<([f32;2],f32)> {
    let b=BOUNDS.lock().unwrap()[view];
    let aspect=image[0] as f32/image[1].max(1) as f32;
    let width=b[2].min(b[3]*aspect); let height=width/aspect;
    if height<=0. {return None;}
    let x=position[0]-b[0]-(b[2]-width)*0.5;
    let y=position[1]-b[1]-(b[3]-height)*0.5;
    if x<0. || y<0. || x>width || y>height {return None;}
    Some(([(2.*x-width)/height,1.-2.*y/height],aspect))
}
/// Pointer offset in projection units, using height for both axes to preserve aspect.
pub fn zoom_anchor(view: usize, position: [f32; 2]) -> [f32; 2] {
    let b = BOUNDS.lock().unwrap()[view];
    let h = b[3].max(1.);
    [
        (2. * (position[0] - b[0]) - b[2]) / h,
        1. - 2. * (position[1] - b[1]) / h,
    ]
}
#[derive(Default)]
pub struct Tracker {
    points: BTreeMap<u64, [f32; 2]>,
}
#[derive(Debug, PartialEq)]
pub enum Motion {
    Orbit([f32; 2]),
    Transform { ratio: f32, pan: [f32; 2] },
}
impl Tracker {
    pub fn contains(&self,id:u64)->bool {self.points.contains_key(&id)}
    pub fn is_active(&self) -> bool {
        !self.points.is_empty()
    }
    pub fn apply(&mut self, c: Contact) -> Option<Motion> {
        if c.phase == 0 {
            self.points.insert(c.id, c.position);
            return None;
        }
        if c.phase >= 2 {
            self.points.remove(&c.id);
            return None;
        }
        let old = *self.points.get(&c.id)?;
        if self.points.len() == 1 {
            self.points.insert(c.id, c.position);
            return Some(Motion::Orbit([
                c.position[0] - old[0],
                c.position[1] - old[1],
            ]));
        }
        let summary = |p: &BTreeMap<u64, [f32; 2]>| {
            let a = p.values().next().unwrap();
            let b = p.values().nth(1).unwrap();
            (
                [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5],
                (a[0] - b[0]).hypot(a[1] - b[1]),
            )
        };
        let (a, da) = summary(&self.points);
        self.points.insert(c.id, c.position);
        let (b, db) = summary(&self.points);
        Some(Motion::Transform {
            ratio: if da > 4. && db > 4. { da / db } else { 1. },
            pan: [b[0] - a[0], b[1] - a[1]],
        })
    }
}
/// Bridge raw scene contacts before GPUI's single-contact recognizer consumes them.
/// Contacts outside scene bounds retain normal GPUI control/tap behavior.
pub fn install(handle: AnyWindowHandle, viewer: Entity<crate::ui::Viewer>, cx: &mut App) {
    #[cfg(target_os = "android")]
    if let Some(window) = gpui_mobile::android::jni::platform().and_then(|p| p.primary_window()) {
        let scale = window.scale_factor();
        let mut next = 0u64;
        let mut active = HashMap::new();
        window.on_touch(move |t| {
            let pos = [t.x / scale, t.y / scale];
            if t.action == 0 {
                // Android PD has a single mouse pointer. A second contact
                // must not send moves or a release into the first drag.
                #[cfg(feature="pd-editor")]
                if gpui_pd::control_hit(pos) && active.values().any(|&(_,v)|v==Some(OVERLAY_CONTACT)) {
                    return;
                }
                next += 1;
                // Capture the complete gesture at its starting target. GPUI's
                // touch recognizer otherwise turns a drag into scrolling and
                // only synthesizes mouse down/up after a stationary tap.
                active.insert(t.id, (next, if overlay_hit(pos){Some(OVERLAY_CONTACT)}else{hit(pos)}));
            }
            if let Some(&(id, view)) = active.get(&t.id) {
                let phase = match t.action {
                    0 => 0,
                    2 => 1,
                    1 => 2,
                    _ => 3,
                };
                QUEUE.lock().unwrap().push_back(Contact {
                    id,
                    phase,
                    position: pos,
                    view,
                });
                if phase >= 2 {
                    active.remove(&t.id);
                }
            }
        });
    }
    #[cfg(target_family = "wasm")]
    install_web();
    cx.spawn(async move |cx| {
        let mut ui_contacts=std::collections::HashMap::new();
        loop {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(16))
                .await;
            let events: Vec<_> = QUEUE.lock().unwrap().drain(..).collect();
            if events.is_empty() {
                continue;
            }
            for event in events {
                #[cfg(feature="scan")]
                // A gesture captured by a floating control belongs to it until release.
                if event.view != Some(OVERLAY_CONTACT) {
                    match cx.update_window(handle, |_, _, cx| viewer.update(cx, |view,cx| view.scan_touch(event,cx))) {
                        Ok(true) => continue,
                        Err(_) => return,
                        Ok(false) => {}
                    }
                }
                let result = if event.view==Some(OVERLAY_CONTACT) {
                    cx.update_window(handle, |_,window,cx| {
                        let position=gpui::point(gpui::px(event.position[0]),gpui::px(event.position[1]));
                        let input=match event.phase {
                            0=>gpui::PlatformInput::MouseDown(gpui::MouseDownEvent{position,button:gpui::MouseButton::Left,click_count:1,..Default::default()}),
                            1=>gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent{position,pressed_button:Some(gpui::MouseButton::Left),..Default::default()}),
                            _=>gpui::PlatformInput::MouseUp(gpui::MouseUpEvent{position,button:gpui::MouseButton::Left,click_count:1,..Default::default()}),
                        };
                        window.dispatch_event(input,cx);
                    })
                } else if event.view.is_some() {
                    cx.update_window(handle, |_, _, cx| viewer.update(cx, |view, cx| view.touch(event, cx)))
                } else {
                    // Arbitrate once: stationary contacts become clicks;
                    // swipes enter GPUI's touch recognizer only after slop.
                    // Feeding both paths can activate a menu and click through.
                    if event.phase==0 {ui_contacts.insert(event.id,(event.position,false));continue;}
                    let Some((start,moved))=ui_contacts.get_mut(&event.id) else {continue;};
                    let start=*start;
                    let begin_pan=!*moved&&(start[0]-event.position[0]).hypot(start[1]-event.position[1])>8.;
                    *moved|=begin_pan;
                    let pan=*moved;
                    let tap=event.phase==2&&!pan;
                    if event.phase>=2 {ui_contacts.remove(&event.id);}
                    if !pan&&!tap {continue;}
                    cx.update_window(handle, |_, window, cx| {
                        if begin_pan {
                            window.dispatch_event(gpui::PlatformInput::Touch(gpui::TouchEvent{id:gpui::TouchId(event.id),phase:gpui::TouchPhase::Started,position:gpui::point(gpui::px(start[0]),gpui::px(start[1])),..Default::default()}),cx);
                        }
                        let phase = match event.phase {
                            0 => gpui::TouchPhase::Started,
                            1 => gpui::TouchPhase::Moved,
                            2 if tap => gpui::TouchPhase::Cancelled,
                            2 => gpui::TouchPhase::Ended,
                            _ => gpui::TouchPhase::Cancelled,
                        };
                        if pan {window.dispatch_event(
                            gpui::PlatformInput::Touch(gpui::TouchEvent {
                                id: gpui::TouchId(event.id),
                                phase,
                                position: gpui::point(
                                    gpui::px(event.position[0]),
                                    gpui::px(event.position[1]),
                                ),
                                ..Default::default()
                            }),
                            cx,
                        );}
                        if tap {
                            let position=gpui::point(gpui::px(event.position[0]),gpui::px(event.position[1]));
                            window.dispatch_event(gpui::PlatformInput::MouseDown(gpui::MouseDownEvent{position,button:gpui::MouseButton::Left,click_count:1,..Default::default()}),cx);
                            window.dispatch_event(gpui::PlatformInput::MouseUp(gpui::MouseUpEvent{position,button:gpui::MouseButton::Left,click_count:1,..Default::default()}),cx);
                        }
                    })
                };
                if result.is_err() {
                    return;
                }
            }
        }
    })
    .detach();
}
#[cfg(target_family = "wasm")]
fn install_web() {
    use std::{cell::RefCell, rc::Rc};
    use wasm_bindgen::{JsCast, closure::Closure};
    let Some(canvas) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.query_selector("canvas").ok().flatten())
    else {
        return;
    };
    let active = Rc::new(RefCell::new(HashMap::new()));
    for (name, phase) in [
        ("pointerdown", 0),
        ("pointermove", 1),
        ("pointerup", 2),
        ("pointercancel", 3),
    ] {
        let active = active.clone();
        let target = canvas.clone();
        let cb =
            Closure::<dyn FnMut(web_sys::PointerEvent)>::new(move |e: web_sys::PointerEvent| {
                if e.pointer_type() != "touch" {
                    return;
                }
                let p = [e.client_x() as f32, e.client_y() as f32];
                let id = e.pointer_id();
                if !scene_input_allowed() {
                    if active.borrow_mut().remove(&id).is_some() {let _=target.release_pointer_capture(id);}
                    return;
                }
                if phase == 0 {
                    if let Some(view) = hit(p) {
                        active.borrow_mut().insert(id, view);
                        let _ = target.set_pointer_capture(id);
                    }
                }
                let view = active.borrow().get(&id).copied();
                if let Some(view) = view {
                    e.prevent_default();
                    e.stop_immediate_propagation();
                    QUEUE.lock().unwrap().push_back(Contact {
                        id: id as u64,
                        phase,
                        position: p,
                        view: Some(view),
                    });
                    if phase >= 2 {
                        active.borrow_mut().remove(&id);
                    }
                }
            });
        let _ = canvas.add_event_listener_with_callback_and_bool(
            name,
            cb.as_ref().unchecked_ref(),
            true,
        );
        cb.forget();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn editor_and_controls_disable_scene_capture_and_clear_stale_contacts() {
        BOUNDS.lock().unwrap()[0]=[0.,0.,100.,100.];
        set_scene_input_enabled(true);
        assert_eq!(hit([50.,50.]),Some(0));
        set_floating_overlay(Some([0.,0.,20.,20.]));
        set_connection_panel(Some([40.,40.,20.,20.]));
        assert_eq!(hit([10.,10.]),None);
        assert_eq!(hit([50.,50.]),None);
        assert_eq!(hit([80.,80.]),Some(0));
        set_connection_panel(None);
        set_floating_overlay(None);
        assert_eq!(hit([50.,50.]),Some(0));
        set_popup_open(true);
        assert_eq!(hit([50.,50.]),None); // Menu taps over the scene go to GPUI.
        set_scene_input_enabled(true); // Repainting the scene cannot override a menu.
        assert_eq!(hit([50.,50.]),None);
        set_popup_open(false);
        assert_eq!(hit([50.,50.]),Some(0));
        QUEUE.lock().unwrap().push_back(Contact {id:99,phase:0,position:[50.,50.],view:Some(0)});
        set_scene_input_enabled(false);
        assert_eq!(hit([50.,50.]),None);
        assert!(QUEUE.lock().unwrap().is_empty());
        QUEUE.lock().unwrap().push_back(Contact {id:100,phase:0,position:[50.,50.],view:None});
        set_scene_input_enabled(false); // Another animation frame with controls open.
        assert_eq!(QUEUE.lock().unwrap().pop_front().unwrap().id,100);
        set_scene_input_enabled(true);
        assert_eq!(hit([50.,50.]),Some(0));
    }
    #[test]
    fn pointer_zoom_preserves_projected_position_in_offset_view() {
        BOUNDS.lock().unwrap()[2] = [640., 40., 640., 480.];
        for position in [[960., 280.], [1120., 160.], [680., 450.]] {
            let anchor = zoom_anchor(2, position);
            let old_zoom = 1.2;
            let new_zoom = 0.8;
            let pan = [0.12, -0.2];
            for axis in 0..2 {
                let point = anchor[axis] * old_zoom - pan[axis];
                let new_pan = pan[axis] + anchor[axis] * (new_zoom - old_zoom);
                assert!(((point + new_pan) / new_zoom - anchor[axis]).abs() < 1e-6);
            }
        }
    }
    #[test]
    fn pinch_and_pan_do_not_jump_when_fingers_enter_or_leave() {
        let mut t = Tracker::default();
        let event = |id, phase, x, y| Contact {
            id,
            phase,
            position: [x, y],
            view: Some(0),
        };
        assert!(t.apply(event(1, 0, 0., 0.)).is_none());
        assert!(t.apply(event(2, 0, 10., 0.)).is_none());
        assert_eq!(
            t.apply(event(2, 1, 20., 0.)),
            Some(Motion::Transform {
                ratio: 0.5,
                pan: [5., 0.]
            })
        );
        assert!(t.apply(event(2, 2, 20., 0.)).is_none());
        assert_eq!(t.apply(event(1, 1, 1., 2.)), Some(Motion::Orbit([1., 2.])));
    }
}
