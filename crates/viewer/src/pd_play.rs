use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use gpui_pd::audience::{self, Input, Mark, Stroke};

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct PageEdit {
    seq: u64,
    color: u32,
    stroke: Stroke,
}
impl PageEdit {
    fn key(&self) -> (u32, u32) {
        (self.stroke.slot, self.stroke.start)
    }
    fn highlight(&self) {
        let s = &self.stroke;
        audience::mark(Mark {
            input: Input {
                generation: s.generation,
                layout: s.layout,
                slot: s.slot,
                value: None,
            },
            color: self.color,
            seq: self.seq,
        });
    }
}

#[derive(Default)]
pub(super) struct Play {
    pub enabled: bool,
    drawing_anchor: Option<(u64, u32)>,
    joined_at: Option<web_time::Instant>,
    incoming: Option<PageEdit>,
    received: std::collections::HashMap<(u32, u32), (u64, bool)>,
    #[cfg(not(target_family = "wasm"))]
    pages: std::collections::VecDeque<PageEdit>,
    #[cfg(not(target_family = "wasm"))]
    revision: u64,
    #[cfg(not(target_family = "wasm"))]
    dirty: bool,
    #[cfg(not(target_family = "wasm"))]
    sent: Option<web_time::Instant>,
    pub marks: Vec<Mark>,
    #[cfg(not(target_family = "wasm"))]
    pub colors: std::collections::HashMap<String, u32>,
}

impl Play {
    #[cfg(not(target_family = "wasm"))]
    fn remember(&mut self, stroke: Stroke, color: u32) {
        self.revision += 1;
        let page = PageEdit {
            stroke,
            color,
            seq: self.revision,
        };
        self.pages.retain(|p| p.key() != page.key());
        page.highlight();
        self.pages.push_front(page);
        self.pages.truncate(128);
        self.dirty = true;
    }
    #[cfg(not(target_family = "wasm"))]
    pub fn checkpoint(&mut self, data: String) -> String {
        let body = self.wrap(data);
        let Some(page) = self.pages.front() else {
            return body;
        };
        let Ok(bytes) = postcard::to_allocvec(page) else {
            return body;
        };
        let packet = format!("W1{}-{body}", STANDARD.encode(bytes));
        if packet.len() > 3000 {
            self.sent = Some(web_time::Instant::now());
            return body;
        }
        self.pages.rotate_left(1);
        self.sent = Some(web_time::Instant::now());
        self.dirty = false;
        packet
    }

    #[cfg(not(target_family = "wasm"))]
    pub fn wrap(&self, data: String) -> String {
        if !self.enabled {
            return data;
        }
        for i in 0..=self.marks.len() {
            let Ok(bytes) = postcard::to_allocvec(&self.marks[i..]) else {
                break;
            };
            let packet = format!("A1{}-{data}", STANDARD.encode(bytes));
            if packet.len() <= 3000 {
                return packet;
            }
        }
        data
    }
    pub fn unwrap(&mut self, data: &mut String) {
        if let Some((meta, body)) = data.strip_prefix("W1").and_then(|v| v.split_once('-')) {
            if meta.len() <= 512 {
                self.incoming = STANDARD
                    .decode(meta)
                    .ok()
                    .and_then(|bytes| postcard::from_bytes(&bytes).ok());
            }
            *data = body.to_owned();
        }
        if let Some((meta, body)) = data.strip_prefix("A1").and_then(|v| v.split_once('-')) {
            if let Some(marks) = STANDARD
                .decode(meta)
                .ok()
                .and_then(|b| postcard::from_bytes::<Vec<Mark>>(&b).ok())
                .filter(|m| m.len() <= 8)
            {
                self.enabled = true;
                self.marks = marks;
                *data = body.to_owned();
            }
        } else if data.starts_with("L1") || data.starts_with("P1") {
            self.enabled = false;
            self.marks.clear();
        }
    }
    #[cfg(not(target_family = "wasm"))]
    fn color(&mut self, node: String) -> u32 {
        const COLORS: [u32; 8] = [
            0x008acc, 0xec4279, 0x00ae74, 0xa651ed, 0xee8300, 0x009dba, 0xcb4d27, 0x6871fa,
        ];
        let n = self.colors.len();
        let color = COLORS
            .get(n)
            .copied()
            .unwrap_or_else(|| ((n as u32).wrapping_mul(0x9e3779) & 0xbfbfbf) | 0x303030);
        *self.colors.entry(node).or_insert(color)
    }
}

impl Viewer {
    pub(super) fn poll_players(
        &mut self,
        host: bool,
        connected: bool,
        ready: bool,
        cx: &mut Context<Self>,
    ) {
        let sync = &mut self.presentation_sync;
        let active =
            connected && self.pd_mode && sync.cue.is_some_and(|c| c.value == Page::Pd as u32);
        let anchor = sync.pd_anchor.as_ref().map(|(g, h, _)| (*g, *h));
        let play = &mut sync.play;
        if play.drawing_anchor != anchor {
            play.drawing_anchor = anchor;
            play.joined_at = anchor.map(|_| web_time::Instant::now());
            play.received.clear();
            #[cfg(not(target_family = "wasm"))]
            play.pages.clear();
        }
        let workspace = self.pd_workspace.clone();
        let apply = |s: &Stroke, cx: &mut Context<Self>| {
            if anchor != Some((s.generation, s.layout)) {
                return None;
            }
            workspace
                .as_ref()?
                .update(cx, |w, cx| w.apply_stroke(s, cx))
        };
        audience::configure(
            if active { anchor } else { None },
            active && !host,
            ready && play.enabled,
        );
        if active && ready {
            if !host {
                if let Some(page) = play.incoming.take() {
                    let (seen, confirmed) =
                        play.received.get(&page.key()).copied().unwrap_or_default();
                    // Initial patch loading or a loadbang can replace an early
                    // array write. Confirm it once on a subsequent rotation.
                    let settled = play.joined_at.is_some_and(|at| at.elapsed().as_secs() >= 2);
                    let retry = page.seq == seen && !confirmed && settled;
                    if (page.seq > seen || retry) && apply(&page.stroke, cx).is_some() {
                        play.received.insert(page.key(), (page.seq, settled));
                        page.highlight();
                    }
                }
                if play.enabled {
                    if let Some(s) = audience::take_stroke() {
                        if let Ok(bytes) = postcard::to_allocvec(&s) {
                            self.music
                                .send_application_input(format!("W1{}", STANDARD.encode(bytes)));
                        }
                    }
                }
            }
        }
        #[cfg(not(target_family = "wasm"))]
        if host {
            if active && ready {
                for _ in 0..4 {
                    let Some(s) = audience::take_stroke() else {
                        break;
                    };
                    if let Some(page) = apply(&s, cx) {
                        play.remember(page, 0xe18a27);
                    }
                }
            }
            let live = self.music.network_status().live;
            for _ in 0..32 {
                let Some((node, data)) = live.take_input() else {
                    break;
                };
                if !active || !ready || !play.enabled {
                    continue;
                }
                if let Some(text) = data.strip_prefix("W1") {
                    if let Some(stroke) = STANDARD
                        .decode(text)
                        .ok()
                        .and_then(|bytes| postcard::from_bytes::<Stroke>(&bytes).ok())
                        .filter(|s| s.samples.len() <= audience::INPUT_SAMPLES)
                    {
                        if let Some(page) = apply(&stroke, cx) {
                            let color = play.color(node);
                            play.remember(page, color);
                        }
                    }
                    continue;
                }
                let Some(input) = data
                    .strip_prefix("I1")
                    .and_then(|v| STANDARD.decode(v).ok())
                    .and_then(|b| postcard::from_bytes::<Input>(&b).ok())
                else {
                    continue;
                };
                if anchor != Some((input.generation, input.layout)) {
                    continue;
                }
                let Some(seq) = self
                    .pd_native_host
                    .as_ref()
                    .and_then(|h| h.audience_input(input))
                else {
                    continue;
                };
                let color = play.color(node);
                play.marks.retain(|m| {
                    m.input.slot != input.slot && m.input.generation == input.generation
                });
                if play.marks.len() >= 8 {
                    play.marks.remove(0);
                }
                play.marks.push(Mark { input, color, seq });
                cx.notify();
            }
        }
        #[cfg(not(target_family = "wasm"))]
        if host && active && play.dirty && play.sent.is_none_or(|t| t.elapsed().as_millis() >= 140)
        {
            sync.last_sent = None;
        }
        if active && ready && play.enabled {
            for m in &play.marks {
                audience::mark(*m);
            }
            if !host {
                while let Some(input) = audience::take() {
                    if let Ok(bytes) = postcard::to_allocvec(&input) {
                        self.music
                            .send_application_input(format!("I1{}", STANDARD.encode(bytes)));
                    }
                }
            }
        }
    }
}
#[cfg(all(test, not(target_family = "wasm")))]
#[core::prelude::v1::test]
fn play_colors_survive_snapshots() {
    let mut host = Play::default();
    host.enabled = true;
    let color = host.color("ble".into());
    assert_ne!(color, host.color("lan".into()));
    assert_eq!(color, host.color("ble".into()));
    host.marks.push(Mark {
        input: Input {
            generation: 8,
            layout: 9,
            slot: 2,
            value: None,
        },
        color,
        seq: 1,
    });
    for payload in ["P1abc-", "L1def", "D1ghi"] {
        let mut viewer = Play::default();
        let mut wire = host.wrap(payload.into());
        viewer.unwrap(&mut wire);
        assert_eq!(wire, payload);
        assert!(viewer.enabled);
        assert_eq!(viewer.marks[0].color, color);
        viewer.unwrap(&mut "P1abc-".to_owned());
        assert!(!viewer.enabled);
    }
}

#[cfg(all(test, not(target_family = "wasm")))]
#[core::prelude::v1::test]
fn waveform_pages_rotate_and_recover_after_loss() {
    let mut host = Play::default();
    let mut peer = Play::default();
    host.enabled = true;
    let mut stroke = Stroke {
        generation: u64::MAX,
        layout: u32::MAX,
        slot: u32::MAX,
        start: u32::MAX,
        samples: vec![0.25; 16],
    };
    assert!(
        STANDARD
            .encode(postcard::to_allocvec(&stroke).unwrap())
            .len()
            + 2
            <= 128
    );
    stroke.samples = vec![0.5; 64];
    for start in [0, 64, 128, 192] {
        stroke.start = start;
        host.remember(stroke.clone(), 0x123456);
    }
    let _lost = host.checkpoint("P1abc-".into());
    let mut starts = vec![];
    for _ in 0..4 {
        let mut wire = host.checkpoint("P1abc-".into());
        assert!(wire.len() <= 3000);
        peer.unwrap(&mut wire);
        assert_eq!(wire, "P1abc-");
        starts.push(peer.incoming.take().unwrap().stroke.start);
    }
    starts.sort();
    assert_eq!(starts, [0, 64, 128, 192]);
}
