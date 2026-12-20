//! Live documents share the application snapshot budget. Send one small splice
//! on edit, then cycle complete compressed checkpoints for loss and late joins.
use base64::{Engine, engine::general_purpose::STANDARD};
use gpui_pd::{SessionDocument, playback::Playback};
const LIMIT: usize = 65536;
const CHUNK: usize = 1152;
#[derive(serde::Serialize, serde::Deserialize)]
struct Packet {
    revision: u64,
    part: u16,
    count: u16,
    // Base revision and number of bytes kept at each end.
    splice: Option<(u64, u32, u32)>,
    bytes: Vec<u8>,
    frame: Option<Playback>,
}
#[derive(Default)]
pub(super) struct Live {
    pub status: Option<String>,
    revision: u64,
    raw: Vec<u8>,
    #[cfg(not(target_family = "wasm"))]
    compressed: Vec<u8>,
    #[cfg(not(target_family = "wasm"))]
    cursor: usize,
    assembly: Option<(u64, Vec<Option<Vec<u8>>>)>,
    pub pending: Option<SessionDocument>,
}
impl Live {
    #[cfg(not(target_family = "wasm"))]
    pub fn changed(&self, doc: &SessionDocument) -> bool {
        postcard::to_allocvec(doc).is_ok_and(|raw| raw.len() <= LIMIT && raw != self.raw)
    }
    #[cfg(not(target_family = "wasm"))]
    pub fn reset_sender(&mut self) {
        self.raw.clear();
    }
    #[cfg(not(target_family = "wasm"))]
    pub fn send(&mut self, doc: &SessionDocument, frame: Option<Playback>) -> Option<String> {
        let raw = postcard::to_allocvec(doc).ok()?;
        if raw.len() > LIMIT {
            return None;
        }
        let mut splice = None;
        let mut bytes = vec![];
        if raw != self.raw {
            let old = &self.raw;
            self.compressed = miniz_oxide::deflate::compress_to_vec(&raw, 3);
            if !old.is_empty() {
                let prefix = old.iter().zip(&raw).take_while(|(a, b)| a == b).count();
                let suffix = old[prefix..]
                    .iter()
                    .rev()
                    .zip(raw[prefix..].iter().rev())
                    .take_while(|(a, b)| a == b)
                    .count();
                let insert = &raw[prefix..raw.len() - suffix];
                if insert.len() + 16 < self.compressed.len().min(CHUNK) {
                    splice = Some((self.revision, prefix as u32, suffix as u32));
                    bytes = insert.to_vec();
                }
            }
            self.raw = raw;
            self.revision += 1;
            self.cursor = 0;
        }
        let mut part = 0;
        let mut count = 1;
        if splice.is_none() {
            count = self.compressed.len().div_ceil(CHUNK);
            part = self.cursor;
            bytes = self.compressed.chunks(CHUNK).nth(part)?.to_vec();
            self.cursor = (part + 1) % count;
        }
        let mut packet = Packet {
            revision: self.revision,
            part: part as u16,
            count: count as u16,
            splice,
            bytes,
            frame,
        };
        loop {
            let encoded = postcard::to_allocvec(&packet).ok()?;
            if encoded.len() <= 2247 {
                return Some(format!("L1{}", STANDARD.encode(encoded)));
            }
            let f = packet.frame.as_mut()?;
            if !f.events.is_empty() {
                f.events.remove(0);
            } else if !f.baseline.is_empty() {
                f.baseline.remove(0);
            } else {
                return None;
            }
        }
    }
    pub fn receive(&mut self, data: &str) -> Option<Playback> {
        if data.len() > 3000 {
            return None;
        }
        let p: Packet =
            postcard::from_bytes(&STANDARD.decode(data.strip_prefix("L1")?).ok()?).ok()?;
        if p.revision == 0
            || p.revision < self.revision
            || p.bytes.len() > CHUNK
            || p.count == 0
            || p.count > 60
            || p.part >= p.count
        {
            return None;
        }
        if p.revision > self.revision {
            let raw = if let Some((base, left, right)) = p.splice {
                let (l, r) = (left as usize, right as usize);
                if base != self.revision
                    || l > self.raw.len()
                    || r > self.raw.len() - l
                    || l + r + p.bytes.len() > LIMIT
                {
                    return None;
                }
                [&self.raw[..l], &p.bytes, &self.raw[self.raw.len() - r..]].concat()
            } else {
                if self
                    .assembly
                    .as_ref()
                    .is_some_and(|(rev, _)| *rev > p.revision)
                {
                    return None;
                }
                if self
                    .assembly
                    .as_ref()
                    .is_none_or(|(rev, _)| *rev != p.revision)
                {
                    self.assembly = Some((p.revision, vec![None; p.count as usize]));
                }
                let (_, parts) = self.assembly.as_mut()?;
                if parts.len() != p.count as usize {
                    return None;
                }
                parts[p.part as usize] = Some(p.bytes);
                if parts.iter().any(Option::is_none) {
                    return None;
                }
                let bytes = parts
                    .iter()
                    .flatten()
                    .flatten()
                    .copied()
                    .collect::<Vec<_>>();
                self.assembly = None;
                miniz_oxide::inflate::decompress_to_vec_with_limit(&bytes, LIMIT).ok()?
            };
            let doc: SessionDocument = postcard::from_bytes(&raw).ok()?;
            doc.validate().ok()?;
            self.status = Some(format!(
                "Live PD · {} objects · {} wires",
                doc.nodes.len(),
                doc.wires.len()
            ));
            self.pending = Some(doc);
            self.raw = raw;
            self.revision = p.revision;
            self.assembly = None;
        }
        p.frame.filter(|f| f.example.is_none() && f.valid())
    }
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use super::*;
    fn patch(count: usize) -> SessionDocument {
        let nodes=(1..=count).map(|id|serde_json::json!([id,{"kind":"obj","x":id,"y":50,"text":format!("osc~ {}",id*37)}])).collect::<Vec<_>>();
        serde_json::from_value(serde_json::json!({"tab":2,"nodes":nodes,"wires":[]})).unwrap()
    }
    #[test]
    fn edits_recover_from_loss_and_late_join() {
        let mut host = Live::default();
        let mut viewer = Live::default();
        let mut d = patch(20);
        let first = host.send(&d, None).unwrap();
        viewer.receive(&first);
        assert_eq!(viewer.pending.take().unwrap(), d);
        d.nodes[0].1.x += 12.;
        let edit = host.send(&d, None).unwrap();
        assert!(edit.len() < first.len());
        viewer.receive(&edit);
        assert_eq!(viewer.pending.take().unwrap(), d);
        viewer.receive(&first);
        assert!(viewer.pending.is_none());
        let mut late = Live::default();
        late.receive(&edit);
        assert!(late.pending.is_none());
        late.receive(&host.send(&d, None).unwrap());
        assert_eq!(late.pending.take().unwrap(), d);
        d = patch(256);
        let first = host.send(&d, None).unwrap();
        for _ in 0..5 {
            let chunk = host.send(&d, None).unwrap();
            assert!(chunk.len() <= 3000);
            viewer.receive(&chunk);
            if viewer.pending.is_some() {
                break;
            }
        }
        viewer.receive(&first);
        assert_eq!(viewer.pending.take().unwrap(), d);
    }
    #[test]
    fn reject_remote_scripts_and_invalid_connections() {
        let mut d = patch(2);
        for obj in [
            "js onload",
            "readsf~",
            "netreceive 1234",
            "osc~ 1; pd quit",
            "adc~",
            "declare -lib foo",
        ] {
            d.nodes[0].1.text = obj.into();
            assert!(d.validate().is_err());
        }
        d.nodes[0].1.text = "osc~ 440".into();
        d.wires = serde_json::from_str(r#"[{"from":0,"to":0,"inlet":0,"outlet":0}]"#).unwrap();
        assert!(d.validate().is_err());
        d.wires[0].to = 2;
        assert!(d.validate().is_err());
    }
}
