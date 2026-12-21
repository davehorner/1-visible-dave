//! Stable wire IDs, independent of which tabs were compiled into this build.
use super::*;

use brain_viewer_core::cinema::Checkpoint;
use e_midi::session::ApplicationCue;

// A section can contain any byte, including NUL and the old dash delimiter.
// The length lets a viewer skip PD metadata without deserializing it.
pub(super) fn section(tag: &[u8; 2], bytes: &[u8], body: &[u8]) -> Option<Vec<u8>> {
    let len = u16::try_from(bytes.len()).ok()?;
    if bytes.len() + body.len() + 4 > 3000 { return None; }
    Some([tag.as_slice(), &len.to_le_bytes(), bytes, body].concat())
}

pub(super) fn parts<'a>(data: &'a [u8], tag: &[u8; 2]) -> Option<(&'a [u8], &'a [u8])> {
    let payload = data.strip_prefix(tag)?;
    let length = u16::from_le_bytes(payload.get(..2)?.try_into().ok()?) as usize;
    payload[2..].split_at_checked(length)
}

fn split_pd(data: &[u8]) -> &[u8] {
    parts(data, b"P2").map_or(data, |(_, v)| v)
}

#[cfg(all(feature = "pd-editor", not(target_family = "wasm")))]
fn combine_pd(visual: Option<Vec<u8>>, pd: Option<gpui_pd::playback::Playback>) -> Option<Vec<u8>> {
    let Some(frame) = pd.filter(|p| p.valid()) else {
        return visual;
    };
    let Ok(bytes) = postcard::to_allocvec(&frame) else {
        return visual;
    };
    section(b"P2", &bytes, visual.as_deref().unwrap_or_default()).or(visual)
}

#[cfg(feature = "pd-editor")]
fn decode_pd(data: &[u8]) -> Option<gpui_pd::playback::Playback> {
    let bytes = if let Some(delta) = data.strip_prefix(b"D2") {
        delta
    } else {
        parts(data, b"P2")?.0
    };
    if bytes.len() > 3000 { return None; }
    let frame: gpui_pd::playback::Playback = postcard::from_bytes(&bytes).ok()?;
    frame.valid().then_some(frame)
}

#[derive(Default)]
pub(super) struct PresentationSync {
    pub(super) cue: Option<ApplicationCue>,
    pub(super) last_sent: Option<f64>,
    #[cfg(all(feature = "scan", not(target_family = "wasm")))]
    video_transition: Option<(bool, usize, u32, Option<u32>, bool)>,
    #[cfg(all(feature = "pd-editor", not(target_family = "wasm")))]
    last_control: Option<f64>,
    #[cfg(all(feature = "pd-editor", not(target_family = "wasm")))]
    last_document_check: Option<f64>,
    #[cfg(feature = "pd-editor")]
    pub(super) live: live_pd::Live,
    #[cfg(feature = "pd-editor")]
    pub(super) play: pd_play::Play,
    #[cfg(feature="pd-editor")]
    pub(super) pd_anchor: Option<(u64, u32, Option<String>)>,
    pub(super) phase: [Option<(web_time::Instant, f32, usize)>; 3],
    pending: Option<(f64, Presentation)>,
    #[cfg(all(feature = "scan", not(target_family = "wasm")))]
    video_probe: Option<(f64, crate::reference_video::VideoSnapshot)>,
}

impl PresentationSync {
    fn clock_unavailable(&mut self, connected: bool) {
        if !connected {
            *self = Self::default();
            return;
        }
        // Selection::take_due delivers a revision once. Keep that revision
        // while probes recover, but never apply pre-gap timing or video ACKs.
        self.pending = None;
        self.last_sent = None;
        #[cfg(all(feature = "scan", not(target_family = "wasm")))]
        {
            self.video_probe = None;
        }
    }
}

#[cfg(feature = "pd-editor")]
impl PresentationSync {
    fn receive_pd(&mut self, data: &[u8]) -> Option<gpui_pd::playback::Playback> {
        let mut frame = decode_pd(data)?;
        if data.starts_with(b"D2") {
            // A delta cannot start a different patch or replace the baseline
            // a late joiner needs to establish its playhead.
            let (generation, layout, example) = self.pd_anchor.as_ref()?;
            if (*generation, *layout) != (frame.generation, frame.layout) {
                return None;
            }
            frame.example = example.clone();
        } else {
            self.pd_anchor = Some((frame.generation, frame.layout, frame.example.clone()));
        }
        Some(frame)
    }
}

// Postcard avoids JSON field names and decimal camera floats on the BLE link.
// Keep variant order stable across feature sets.
#[derive(serde::Serialize, serde::Deserialize)]
enum Presentation {
    Anatomy {
        model: Model,
        cutaway: bool,
        dicom: bool,
        cameras: [Option<Camera>; 3],
        animation: [Option<(Camera, f32, bool)>; 3],
        active: usize,
        motion: Option<Checkpoint>,
        tour: Option<(f32, bool)>,
    },
    #[cfg(feature = "scan")]
    Scan(crate::scan::ScanSnapshot),
}
impl Presentation {
    fn decode(data: &[u8]) -> Option<Self> {
        let bytes = data.strip_prefix(b"V3")?;
        let (mut page, extra) = postcard::take_from_bytes(&bytes).ok()?;
        // Keep the postcard layout stable. Older readers ignore unknown trailers.
        #[cfg(feature = "scan")]
        let extra = if let Self::Scan(scan) = &mut page {
            if matches!(extra.len(), 5 | 10 | 12) && extra[extra.len() - 5] == b'T' {
                let (prefix, token) = extra.split_at(extra.len() - 5);
                scan.video.turn = u32::from_le_bytes(token[1..].try_into().ok()?);
                prefix
            } else {
                extra
            }
        } else {
            extra
        };
        // A short optional trailer keeps the original V2 postcard readable
        // by viewers that only understand instantaneous track selection.
        #[cfg(feature = "scan")]
        if let (Self::Scan(scan), [kind @ (b'P' | b'S'), a, b, c, d]) = (&mut page, extra) {
            scan.video.prime = *kind == b'S';
            scan.video.prepare_id = Some(u32::from_le_bytes([*a, *b, *c, *d]));
        }
        #[cfg(feature = "scan")]
        if let (Self::Scan(scan), [b'F', lo, hi, d0, d1]) = (&mut page, extra) {
            let duration = u16::from_le_bytes([*d0, *d1]);
            if (2000..=3000).contains(&duration) {
                scan.video.fade_ms = Some((u16::from_le_bytes([*lo, *hi]), duration));
            }
        }
        #[cfg(all(feature = "scan", feature = "pd-timing"))]
        if let (Self::Scan(scan), [b'C', a, b, c, d, lo, hi]) = (&mut page, extra) {
            scan.video.chirp = Some((
                u32::from_le_bytes([*a, *b, *c, *d]),
                u16::from_le_bytes([*lo, *hi]),
            ));
        }
        Some(page)
    }
    #[cfg(not(target_family = "wasm"))]
    fn encode(&self) -> Option<Vec<u8>> {
        let mut data = postcard::to_allocvec(self).ok()?;
        #[cfg(feature = "scan")]
        if let Self::Scan(scan) = self {
            #[cfg(feature = "pd-timing")]
            if let Some((id, delay)) = scan.video.chirp {
                data.push(b'C');
                data.extend(id.to_le_bytes());
                data.extend(delay.to_le_bytes());
                return Some([b"V3".as_slice(), &data].concat());
            }
            if let Some(token) = scan.video.prepare_id {
                data.push(if scan.video.prime { b'S' } else { b'P' });
                data.extend(token.to_le_bytes());
            } else if let Some((ms, duration)) = scan.video.fade_ms {
                data.push(b'F');
                data.extend(ms.to_le_bytes());
                data.extend(duration.to_le_bytes());
            }
            if scan.video.turn != 0 {
                data.push(b'T');
                data.extend(scan.video.turn.to_le_bytes());
            }
        }
        Some([b"V3".as_slice(), &data].concat())
    }
}

const SCHEMA: u32 = u32::from_be_bytes(*b"VDV1");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub(super) enum Page {
    Demo = 1,
    Scene = 2,
    Cutaway = 3,
    Exploded = 4,
    Skin = 5,
    Skull = 6,
    Brain = 7,
    Tour = 8,
    Dicom = 9,
    Editor = 10,
    Music = 11,
    Pd = 12,
    Scan = 13,
}

impl Page {
    pub(super) const ALL: [Self; 13] = [
        Self::Demo,
        Self::Scene,
        Self::Cutaway,
        Self::Exploded,
        Self::Skin,
        Self::Skull,
        Self::Brain,
        Self::Tour,
        Self::Dicom,
        Self::Editor,
        Self::Music,
        Self::Pd,
        Self::Scan,
    ];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Demo => "Demo",
            Self::Scene => "Scene",
            Self::Cutaway => "Cutaway",
            Self::Exploded => "Exploded",
            Self::Skin => "Skin",
            Self::Skull => "Skull",
            Self::Brain => "Brain",
            Self::Tour => "Tour",
            Self::Dicom => "DICOM",
            Self::Editor => "Editor",
            Self::Music => "Music",
            Self::Pd => "Pd",
            Self::Scan => "Scan",
        }
    }
    pub(super) fn target(self) -> Option<RequestedView> {
        match self {
            Self::Scene => Some(RequestedView::Model(Model::All, false)),
            Self::Cutaway => Some(RequestedView::Model(Model::All, true)),
            Self::Exploded => Some(RequestedView::Exploded),
            Self::Skin => Some(RequestedView::Model(Model::Skin, false)),
            Self::Skull => Some(RequestedView::Model(Model::Skull, false)),
            Self::Brain => Some(RequestedView::Model(Model::Tissue, false)),
            Self::Tour => Some(RequestedView::Model(
                Model::AtlasRegion(brain_viewer_core::atlas::ALL_NO_BROAD_TISSUE),
                false,
            )),
            Self::Dicom => Some(RequestedView::Dicom),

            _ => None,
        }
    }
}

impl Viewer {
    pub(super) fn choose_page(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(not(target_family = "wasm"))]
        if self.music.network_status().host
            && self
                .music
                .publish_application(SCHEMA, page as u32, 400)
                .is_ok()
        {
            self.pending_page = None;
            return;
        }
        // A local tab click opts out until the next host selection.
        self.presentation_sync = Default::default();
        self.pending_page = None;
        self.apply_page(page, window, cx);
    }

    pub(super) fn poll_session_view(&mut self, cx: &mut Context<Self>) {
        #[cfg(target_os = "android")]
        match crate::ble_clock::poll_named_join() {
            Ok(true) => {
                self.ble_dialog = false;
                cx.notify();
            }
            Err(error) => {
                log::warn!("BLE named join failed: {error}");
                self.music.status = error;
                cx.notify();
            }
            Ok(false) => {}
        }
        // A catalog selection can activate a different editor and audio engine.
        // Switch before publishing either a document checkpoint or fast controls.
        #[cfg(all(feature = "pd-editor", not(target_family = "wasm")))]
        if let Some(active) = self.pd_workspace.as_ref().and_then(|w|w.read(cx).active_native_playback()) {
            if self.pd_native_host.as_ref().is_none_or(|old| !std::rc::Rc::ptr_eq(old,&active)) {
                if let Some(previous) = self.pd_native_host.replace(active) {
                    previous.control_sender(None);
                    previous.playback_role(false,false,None,None);
                }
                self.presentation_sync.pd_anchor = None;
                self.presentation_sync.last_sent = None;
                self.presentation_sync.last_control = None;
                self.presentation_sync.live.reset_sender();
            }
        }
        let sample = self.music.session_clock();
        let status = self.music.network_status();
        #[cfg(not(target_family = "wasm"))]
        let host = status.host;
        #[cfg(target_family = "wasm")]
        let host = false;
        #[cfg(feature = "scan")]
        if let Some(scan) = &self.scan {
            scan.update(cx, |scan, cx| {
                scan.set_video_follower(status.active && !host, cx)
            });
        }
        self.poll_ble_alarm(status.active, host, sample.is_some());
        self.poll_presentation(sample, status.active, host, cx);
        #[cfg(feature="pd-editor")]
        self.poll_players(host,status.active,sample.is_some(),cx);
        #[cfg(feature = "pd-editor")]
        {
            use gpui_pd::session_feed::{Cue, Sample};
            if sample.is_none() && !status.active {
                #[cfg(target_family = "wasm")]
                if self.pd_cue.is_some() {
                    gpui_pd::playback::detach_browser();
                }
                self.pd_cue = None;
                self.pd_pending = None;
            }
            let frame = sample.map(|clock| Sample {
                host_ms: clock.host_ms,
                offset_ms: clock.offset_ms,
                rtt_ms: clock.rtt_ms,
                cue: self.pd_cue.map(|cue| Cue {
                    schema: cue.schema,
                    value: cue.value,
                    revision: cue.revision,
                    at_ms: cue.at,
                }),
            });
            #[cfg(not(target_family = "wasm"))]
            if let Some(host) = &self.pd_native_host {
                let rtt = sample
                    .filter(|_| status.ready > 0)
                    .map(|clock| clock.rtt_ms);
                host.playback_role(
                    sample.is_some() && status.host,
                    sample.is_some(),
                    rtt,
                    status.control_delivery_ms,
                );
                let live = status.live;
                if let Some(cue) = self.pd_cue {
                    if status.host {
                        host.control_sender(Some(Box::new(move |frame| {
                            if let Ok(bytes) = postcard::to_allocvec(&frame) {
                                live.publish(cue.revision, [b"D2".as_slice(), &bytes].concat());
                            }
                        })));
                    } else {
                        host.control_sender(None);
                        if let Some(deliver) = host.control_receiver() {
                            live.listen(
                                cue.revision,
                                std::sync::Arc::new(move |data, age| {
                                    if !data.starts_with(b"D2") || age > 3000. {
                                        return false;
                                    }
                                    decode_pd(data).is_some_and(|delta| deliver(delta, age))
                                }),
                            );
                        }
                    }
                } else {
                    host.control_sender(None);
                }
                host.update_session(frame);
            }
            #[cfg(target_family = "wasm")]
            gpui_pd::session_feed::update_browser(frame);
        }
    }

    #[cfg(feature = "pd-editor")]
    pub(super) fn follow_pd(&self, frame: gpui_pd::playback::Playback, age: f64) {
        #[cfg(not(target_family = "wasm"))]
        if let Some(host) = &self.pd_native_host {
            if let Err(error) = host.follow_playback(frame, age) {
                log::warn!("Pd playback sync: {error}");
            }
        }
        #[cfg(target_family = "wasm")]
        gpui_pd::playback::follow_browser(frame, age);
    }

    #[cfg(all(feature = "pd-editor", not(target_family = "wasm")))]
    fn publish_pd_controls(&mut self, revision: u64, clock: e_midi::session::SessionClock) {
        // Rate-limit continuous drags according to link speed. The first event
        // after an idle period always goes on the next poll.
        let gap = (clock.rtt_ms * 0.4).clamp(12., 45.);
        if self
            .presentation_sync
            .last_control
            .is_some_and(|at| clock.host_ms - at < gap)
        {
            return;
        }
        let Some(delta) = self.pd_native_host.as_ref().and_then(|h| h.control_delta()) else {
            return;
        };
        if self
            .presentation_sync
            .pd_anchor
            .as_ref()
            .is_none_or(|(generation, layout, _)| {
                (*generation, *layout) != (delta.generation, delta.layout)
            })
        {
            // The patch changed between regular checkpoints. Its first control
            // must include the example identity and any retained slider values.
            if let Some(frame) = self
                .pd_native_host
                .as_ref()
                .and_then(|h| h.playback_snapshot())
            {
                self.presentation_sync.pd_anchor =
                    Some((frame.generation, frame.layout, frame.example.clone()));
                if let Some(data) = combine_pd(None, Some(frame)) {
                    self.music.publish_snapshot(revision, data);
                }
            }
            return;
        }
        if let Ok(bytes) = postcard::to_allocvec(&delta) {
            let data = [b"D2".as_slice(), &bytes].concat();
            if self.music.publish_snapshot(revision, self.presentation_sync.play.wrap(data)) {
                self.presentation_sync.last_control = Some(clock.host_ms);
            }
        }
    }

    fn take_session_cue(&mut self) -> Option<ApplicationCue> {
        let cue = self.music.take_application()?;
        #[cfg(feature = "pd-editor")]
        {
            self.pd_cue = Some(cue);
        }
        Some(cue)
    }

    fn poll_presentation(
        &mut self,
        sample: Option<e_midi::session::SessionClock>,
        connected: bool,
        host: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(clock) = sample else {
            self.presentation_sync.clock_unavailable(connected);
            if !connected {
                self.pending_page = None;
            }
            return;
        };
        #[cfg(not(target_family = "wasm"))]
        if host && self.music.current_application().is_none() {
            // A host can start while already showing the demo or a model.
            let page = self.displayed_page();
            if self
                .music
                .publish_application(SCHEMA, page as u32, 0)
                .is_ok()
            {
                self.presentation_sync = PresentationSync {
                    cue: self.take_session_cue(),
                    ..Default::default()
                };
            }
        }
        if let Some(cue) = self.take_session_cue() {
            self.presentation_sync = Default::default();
            if cue.schema == SCHEMA {
                if let Some(page) = Page::ALL.into_iter().find(|p| *p as u32 == cue.value) {
                    self.presentation_sync.cue = Some(cue);
                    self.pending_page = Some(page);
                    cx.notify();
                }
            }
            return;
        }
        let Some(cue) = self.presentation_sync.cue else {
            return;
        };
        if self.pending_page.is_some() {
            return;
        }
        if host {
            // Publish prepare, commit and pause on the next UI poll. Do not
            // increase the steady-state BLE snapshot rate during playback.
            #[cfg(all(feature = "scan", not(target_family = "wasm")))]
            {
                let key = self.scan.as_ref().map(|s| s.read(cx).video_transition(cx));
                if key != self.presentation_sync.video_transition {
                    self.presentation_sync.video_transition = key;
                    self.presentation_sync.last_sent = None;
                }
            }
            // Coalesce editor mutations. An idle editor retains the 400 ms
            // checkpoint rate and controls keep their independent fast path.
            #[cfg(all(feature = "pd-editor", not(target_family = "wasm")))]
            if self.pd_mode && cue.value == Page::Pd as u32
                && self.presentation_sync.last_document_check.is_none_or(|at|clock.host_ms-at>=80.) {
                self.presentation_sync.last_document_check=Some(clock.host_ms);
                if self.pd_workspace.as_ref()
                    .and_then(|w|w.read(cx).session_document(cx).ok().flatten())
                    .is_some_and(|doc|self.presentation_sync.live.changed(&doc)){
                    self.presentation_sync.last_sent=None;
                }
            }
            #[cfg(not(target_family = "wasm"))]
            if self
                .presentation_sync
                .last_sent
                .is_none_or(|t| clock.host_ms - t >= 400.)
            {
                self.presentation_sync.last_sent = Some(clock.host_ms);
                let data = self.capture_presentation(cx).and_then(|p| p.encode());
                #[cfg(feature = "pd-editor")]
                let data = {
                    let frame = self
                        .pd_native_host
                        .as_ref()
                        .and_then(|h| h.playback_snapshot());
                    self.presentation_sync.pd_anchor = frame
                        .as_ref()
                        .map(|p| (p.generation, p.layout, p.example.clone()));
                    self.presentation_sync.live.status=None;
                    let document = if self.pd_mode && cue.value == Page::Pd as u32 {
                        self.pd_workspace.as_ref().and_then(|w| match w.read(cx).session_document(cx) {
                            Ok(doc) => doc,
                            Err(error) => {
                                self.presentation_sync.live.status=Some(format!("PD paused · {error}"));
                                None
                            }
                        })
                    } else { None };
                    if let Some(doc) = document {
                        let packet=self.presentation_sync.live.send(&doc,frame.filter(|p|p.example.is_none()));
                        self.presentation_sync.live.status=Some(if packet.is_some(){
                            format!("Sharing PD · {} objects · {} wires",doc.nodes.len(),doc.wires.len())
                        }else{"PD paused · document too large".into()});
                        packet
                    } else {
                        self.presentation_sync.live.reset_sender();
                        combine_pd(data, frame)
                    }
                };
                if let Some(data) = data {
                    #[cfg(feature="pd-editor")]
                    let data=if cue.value==Page::Pd as u32{self.presentation_sync.play.checkpoint(data)}else{data};
                    self.music.publish_snapshot(cue.revision, data);
                }
            } else {
                #[cfg(feature = "pd-editor")]
                self.publish_pd_controls(cue.revision, clock);
            }
            return;
        }
        if let Some((owner, mut s)) = self.music.take_snapshot() {
            if owner.revision == cue.revision && owner.schema == SCHEMA && owner.value == cue.value
            {
                #[cfg(feature = "pd-editor")]
                if cue.value==Page::Pd as u32 && clock.host_ms-s.at<3000. {
                    self.presentation_sync.play.unwrap(&mut s.data);
                }
                #[cfg(feature="pd-editor")]
                if s.data.starts_with(b"L2") && cue.value == Page::Pd as u32 {
                    if clock.host_ms - s.at < 3000. {
                        let frame = self.presentation_sync.live.receive(&s.data);
                        if let Some(frame)=frame {
                            self.presentation_sync.pd_anchor=Some((frame.generation,frame.layout,None));
                            self.pd_pending=Some((frame,s.at));
                        }
                        if self.presentation_sync.live.pending.is_some() || self.pd_pending.is_some(){
                            cx.notify();
                        }
                    }
                    return;
                }
                let visual = split_pd(&s.data);
                #[cfg(feature = "pd-editor")]
                if let Some(frame) = self.presentation_sync.receive_pd(&s.data) {
                    if frame.example.is_some() && !s.data.starts_with(b"D2") {
                        self.presentation_sync.live.status=None;
                        self.presentation_sync.live.pending=None;
                        self.pd_pending=None;
                    }
                    if s.data.starts_with(b"D2") && self.pd_pending.is_some() {
                        return;
                    }
                    let age = clock.host_ms - s.at;
                    if age < 3000. {
                        if self.pd_workspace.is_none() {
                            self.pd_pending = Some((frame, s.at));
                            cx.notify();
                        } else {
                            self.follow_pd(frame, age);
                        }
                    }
                }
                if let Some(state) = Presentation::decode(visual) {
                    self.presentation_sync.pending = Some((s.at, state));
                }
            }
        }
        if self.script_loading || self.busy || self.requested_view.is_some() {
            return;
        }
        if let Some((at, state)) = self.presentation_sync.pending.take() {
            let age = ((clock.host_ms - at) / 1000.).max(0.);
            if age < 3. {
                #[cfg(all(feature = "scan", not(target_family = "wasm")))]
                {
                    self.presentation_sync.video_probe = match &state {
                        Presentation::Scan(scan)
                            if self.scan.is_some() && scan.video.prepare_id.is_some() =>
                        {
                            Some((at, scan.video.clone()))
                        }
                        _ => None,
                    };
                    if self.presentation_sync.video_probe.is_none() {
                        self.music.network_status().live.acknowledge(None);
                    }
                }
                self.follow_presentation(state, age, cx);
            }
        }
        // Recheck as soon as the decoder catches up between 400 ms snapshots.
        // Send at most one positive response per target sample. Don't extrapolate
        // stale positions across a disconnection or an extended buffering stall.
        #[cfg(all(feature = "scan", not(target_family = "wasm")))]
        if let Some((at, video)) = &self.presentation_sync.video_probe {
            let age = ((clock.host_ms - at) / 1000.).max(0.);
            if age > 1. {
                self.presentation_sync.video_probe = None;
                self.music.network_status().live.acknowledge(None);
            } else if let Some(id) = video.acknowledgement(age) {
                self.music.network_status().live.acknowledge(Some(id));
                self.presentation_sync.video_probe = None;
            } else {
                self.music.network_status().live.acknowledge(None);
            }
        }
    }

    #[cfg(not(target_family = "wasm"))]
    fn displayed_page(&self) -> Page {
        #[cfg(feature = "scan")]
        if self.scan.is_some() {
            return Page::Scan;
        }
        if self.music_mode {
            return Page::Music;
        }
        if self.pd_mode {
            return Page::Pd;
        }
        if self.editor_mode {
            return Page::Editor;
        }
        if self.cinema.is_some() || self.script_loading {
            return Page::Demo;
        }
        if self.dicom_mode {
            return Page::Dicom;
        }
        if self.exploded_view {
            return Page::Exploded;
        }
        match self.model {
            Model::All if self.cutaway_view => Page::Cutaway,
            Model::All => Page::Scene,
            Model::Skin => Page::Skin,
            Model::Skull => Page::Skull,
            Model::Tissue | Model::BrainMask => Page::Brain,
            Model::AtlasRegion(_) => Page::Tour,
        }
    }

    #[cfg(not(target_family = "wasm"))]
    fn capture_presentation(&self, _cx: &App) -> Option<Presentation> {
        #[cfg(feature = "scan")]
        if let Some(scan) = &self.scan {
            let status = self.music.network_status();
            return scan
                .read(_cx)
                .snapshot(_cx, status.rtt_ms, status.application_ready)
                .map(Presentation::Scan);
        }
        if self.music_mode || self.pd_mode || self.editor_mode || self.script_loading {
            return None;
        }
        let waiting = self.busy
            || self.requested_view.is_some()
            || self.transition_image.is_some()
            || self.renderer.is_none();
        let player = self.cinema.as_ref().or(self.exploded_player.as_ref());
        Some(Presentation::Anatomy {
            model: self.model,
            cutaway: self.cutaway_view,
            dicom: self.dicom_mode,
            cameras: std::array::from_fn(|i| (i < self.view_count).then_some(self.cameras[i])),
            animation: std::array::from_fn(|i| {
                (i < self.view_count && self.animate[i] && player.is_none()).then(|| {
                    (
                        self.animation_bases[i],
                        self.animation_started[i].elapsed().as_secs_f32(),
                        self.resuming[i],
                    )
                })
            }),
            active: self.active_view,
            motion: player.map(|p| p.checkpoint(waiting)),
            tour: matches!(self.model, Model::AtlasRegion(_))
                .then_some((self.tour_elapsed, self.tour_playing)),
        })
    }

    fn follow_presentation(&mut self, state: Presentation, age: f64, cx: &mut Context<Self>) {
        match state {
            #[cfg(feature = "scan")]
            Presentation::Scan(scan) => {
                if let Some(entity) = &self.scan {
                    entity.update(cx, |chamber, cx| chamber.follow(scan, age as f32, cx));
                }
            }
            Presentation::Anatomy {
                model,
                cutaway,
                dicom,
                cameras,
                animation,
                active,
                motion,
                tour,
            } => {
                if self.music_mode || self.pd_mode || self.editor_mode {
                    return;
                }
                if self
                    .presentation_sync
                    .cue
                    .is_some_and(|c| c.value == Page::Scan as u32)
                {
                    return;
                }
                #[cfg(feature = "scan")]
                if self.scan.is_some() {
                    return;
                }
                if self.dicom_mode != dicom || self.model != model || self.cutaway_view != cutaway {
                    self.requested_view = Some(if dicom {
                        RequestedView::Dicom
                    } else {
                        RequestedView::Model(model, cutaway)
                    });
                    self.follow_requested_view(cx);
                }
                let now = web_time::Instant::now();
                for i in 0..self.view_count {
                    let source = if self.view_count == 1 {
                        active.min(2)
                    } else {
                        i
                    };
                    let Some(camera) = cameras[source].or(cameras[0]) else {
                        continue;
                    };
                    self.cameras[i] = camera;
                    self.animate[i] = false;
                    self.animation_enabled[i] = false;
                    if let Some((base, elapsed, resuming)) = animation[source] {
                        if elapsed.is_finite() && (0. ..864000.).contains(&elapsed) {
                            self.animation_bases[i] = base;
                            // A browser may have started long after the host. Keep a
                            // relative phase instead of subtracting from page uptime.
                            self.animation_started[i] = now;
                            self.presentation_sync.phase[i] =
                                Some((now, elapsed + age as f32, source));
                            self.animate[i] = true;
                            self.resuming[i] = resuming;
                        }
                    }
                }
                if let Some((t, running)) = tour {
                    self.tour_elapsed = t + if running { age as f32 } else { 0. };
                    self.tour_playing = running;
                    self.tour_clock = now;
                }
                if let Some(state) = motion {
                    if let Some(player) = self.cinema.as_mut().or(self.exploded_player.as_mut()) {
                        if let Ok(camera) = player.restore(&state, age, self.cameras[0]) {
                            self.cameras[0] = camera;
                            self.cinema_clock = now;
                            self.exploded_clock = now;
                        }
                    }
                } else if self.cinema.is_some() {
                    self.stop_cinema();
                }
                self.dicom_last_cut = None;
                self.change(cx);
            }
        }
    }

    pub(super) fn apply_page(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        if (page == Page::Scan && !cfg!(feature = "scan"))
            || (page == Page::Pd && !cfg!(feature = "pd-editor"))
            || (page == Page::Demo
                && !cfg!(any(
                    target_family = "wasm",
                    target_os = "android",
                    feature = "scripting"
                )))
        {
            return;
        }
        #[cfg(feature = "scan")]
        {
            self.scan = None;
            self.atlas_printer = None;
        }
        self.music_mode = false;
        self.pd_mode = false;
        self.ble_dialog = false;
        if page != Page::Editor && self.editor_mode {
            self.story_set_editor(false, window, cx);
        }
        match page {
            #[cfg(any(target_family = "wasm", target_os = "android", feature = "scripting"))]
            Page::Demo => self.start_demo(window, cx),
            Page::Music => self.open_music(window, cx),
            Page::Editor => {
                self.stop_cinema();
                self.story_set_editor(true, window, cx);
            }
            #[cfg(feature = "pd-editor")]
            Page::Pd => {
                self.stop_cinema();
                self.pd_mode = true;
                self.requested_view = None;
                #[cfg(target_family = "wasm")]
                crate::web_recovery::set_view_url("pd");
                self.select_music_panel(true, window, cx);
            }
            #[cfg(feature = "scan")]
            Page::Scan => {
                self.stop_cinema();
                self.cancel_view_calculation();
                self.requested_view = None;
                self.renderer = None;
                #[cfg(target_family = "wasm")]
                crate::web_recovery::set_view_url("scan");
                self.scan = Some(cx.new(crate::scan::Chamber::new));
            }
            _ => {
                if let Some(target) = page.target() {
                    self.request_view(target, cx);
                }
            }
        }
        cx.notify();
    }
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use super::{Camera, Model, Presentation};

    #[test]
    fn binary_sections_preserve_arbitrary_bytes_and_reject_truncation() {
        let bytes = [0, 255, b'-', 0x80];
        let data = super::section(b"P2", &bytes, &bytes).unwrap();
        assert_eq!(super::parts(&data, b"P2"), Some((&bytes[..], &bytes[..])));
        for end in 0..8 {
            assert!(super::parts(&data[..end], b"P2").is_none());
        }
        assert!(super::parts(&data, b"A2").is_none());
        assert!(super::section(b"P2", &[], &[0; 2997]).is_none());
    }

    #[test]
    fn consumed_cue_survives_clock_gaps_but_not_disconnect() {
        let cue = super::ApplicationCue {
            schema: super::SCHEMA,
            value: 1,
            revision: 42,
            at: 1234.,
        };
        let mut sync = super::PresentationSync {
            cue: Some(cue),
            last_sent: Some(2000.),
            ..Default::default()
        };
        for _ in 0..600 {
            sync.clock_unavailable(true);
        }
        assert_eq!(sync.cue.unwrap().revision, 42);
        assert!(sync.last_sent.is_none());
        sync.clock_unavailable(false);
        assert!(sync.cue.is_none());
    }

    #[cfg(feature = "scan")]
    #[test]
    fn video_turn_round_trips_with_legacy_and_timed_snapshots() {
        let mut scan:crate::scan::ScanSnapshot=serde_json::from_value(serde_json::json!({
            "fracture":{"epoch":1,"active":{"seed":2,"pieces":8},"completed":0,"start":0,"recipes":[]},
            "chamber":1,"position":0,"paused":false,"yaw":0,"pitch":0,"zoom":1,"cloud":false,"slices":null,
            "video":{"enabled":true,"running":true,"active":0,"slots":[0,1],"scope":"All","positions":[23.0,null]}
        })).unwrap();
        for (turn, prepare, fade) in [
            (0, None, None),
            (1, None, None),
            (2, Some(8), None),
            (u32::MAX, None, Some((55, 2400))),
        ] {
            scan.video.turn = turn;
            scan.video.prepare_id = prepare;
            scan.video.fade_ms = fade;
            let data = Presentation::Scan(scan).encode().unwrap();
            let Presentation::Scan(restored) = Presentation::decode(&data).unwrap() else {
                panic!("missing Scan")
            };
            assert_eq!(restored.video.turn, turn);
            assert_eq!(restored.video.prepare_id, prepare);
            assert_eq!(restored.video.fade_ms, fade);
            scan = restored;
        }
    }

    #[cfg(feature = "pd-editor")]
    #[test]
    fn pd_and_visual_snapshots_share_the_ble_budget() {
        use gpui_pd::playback::{Event, Playback};
        let event = |i: u64| Event {
            seq: 500000 + i,
            ms: 86400000 + i,
            slot: 20000 + i as u32,
            value: Some(0.75),
        };
        let frame = Playback {
            example: Some("p".repeat(128)),
            layout: u32::MAX,
            generation: 42,
            ms: 86400100,
            running: true,
            baseline: (0..32).map(event).collect(),
            events: (32..64).map(event).collect(),
        };
        let visual = [b"V3".as_slice(), &[0, 45, 255, 10].repeat(250)].concat();
        for image in [None, Some(visual.clone())] {
            let packet = super::combine_pd(image.clone(), Some(frame.clone())).unwrap();
            assert!(packet.len() <= 3000);

            let restored = super::decode_pd(&packet).unwrap();
            assert_eq!(restored.events[31].seq, 500063);
            assert_eq!(super::split_pd(&packet), image.as_deref().unwrap_or_default());
        }
        let mut sync = super::PresentationSync::default();
        let mut delta = frame.clone();
        delta.example = None;
        delta.baseline.clear();
        delta.events.drain(..26);
        let encode = |f: &Playback| {
            [b"D2".as_slice(), &postcard::to_allocvec(f).unwrap()].concat()
        };
        let compact = encode(&delta);
        assert!(compact.len() < 160);
        assert!(sync.receive_pd(&compact).is_none());
        sync.receive_pd(&super::combine_pd(None, Some(frame.clone())).unwrap())
            .unwrap();
        assert_eq!(sync.receive_pd(&compact).unwrap().example, frame.example);
        delta.generation += 1;
        assert!(sync.receive_pd(&encode(&delta)).is_none());
        assert!(super::decode_pd(b"P2\xff\xffbad-").is_none());
        assert_eq!(super::split_pd(&visual), visual);
    }
    #[test]
    fn bundled_demo_snapshots_fit_and_restore() {
        use brain_viewer_core::{
            cinema::{Action, Cue, Player},
            cutaway::Cutaway,
        };
        for text in [
            include_str!("../../../scripts/cinema-demo/android/portrait.json"),
            include_str!("../../../scripts/cinema-demo/android/wide.json"),
        ] {
            let cues: Vec<Cue> = serde_json::from_str(text).unwrap();
            let mut host = Player::new(cues.clone()).unwrap();
            let mut follower = Player::new(cues).unwrap();
            let mut camera = Camera::default();
            for _ in 0..4096 {
                match host.tick(1., false, camera).unwrap() {
                    Some(Action::Camera(c) | Action::FrameCamera(c)) => camera = c,
                    Some(Action::Dicom) => {
                        camera.slice = Some(Cutaway {
                            height: Some(0.),
                            ..Default::default()
                        })
                    }
                    Some(Action::View(_, cut)) => camera.slice = cut.then(Cutaway::default),
                    Some(Action::Surface(s)) => camera.slice.as_mut().unwrap().surface = s,
                    _ => {}
                }
                let state = Presentation::Anatomy {
                    model: Model::All,
                    cutaway: false,
                    dicom: false,
                    cameras: [Some(camera); 3],
                    animation: [None; 3],
                    active: 0,
                    motion: Some(host.checkpoint(false)),
                    tour: None,
                };
                let data = state.encode().unwrap();
                assert!(data.len() <= 3000);
                let Presentation::Anatomy {
                    motion: Some(m), ..
                } = Presentation::decode(&data).unwrap()
                else {
                    panic!()
                };
                follower.restore(&m, 0.125, camera).unwrap();
                assert_eq!(follower.cycle, host.cycle);
                assert_eq!(follower.caption, host.caption);
                if host.cycle > 0 {
                    break;
                }
            }
            assert!(host.cycle > 0);
        }
    }

    #[test]
    fn demo_checkpoint_round_trips_within_ble_budget() {
        use brain_viewer_core::cinema::{Cue, Player};
        let camera = Camera::default();
        let mut player = Player::new(vec![Cue::Camera {
            yaw: 1.,
            pitch: 0.,
            zoom: 2.,
            seconds: 5.,
        }])
        .unwrap();
        player.tick(0., false, camera).unwrap();
        player.tick(1., false, camera).unwrap();
        let snapshot = Presentation::Anatomy {
            model: Model::All,
            cutaway: false,
            dicom: false,
            cameras: [Some(camera); 3],
            animation: [None; 3],
            active: 0,
            motion: Some(player.checkpoint(false)),
            tour: None,
        };
        let data = snapshot.encode().unwrap();
        assert!(data.len() <= 3000);
        let Presentation::Anatomy {
            motion: Some(m), ..
        } = Presentation::decode(&data).unwrap()
        else {
            panic!()
        };
        let predicted = player.restore(&m, 1., camera).unwrap();
        assert!(predicted.zoom > camera.zoom && predicted.zoom < 2.);
        assert!(Presentation::decode(b"V0invalid").is_none());
    }
}
