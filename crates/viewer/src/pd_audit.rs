//! Explicit local diagnostics for the native editor. Android's Java entry
//! rejects these intents in non-debuggable APKs; desktop requires an opt-in
//! environment directory in a debug Rust build.
use super::*;
use std::sync::{Mutex,atomic::{AtomicI32,Ordering}};
static REQUEST:AtomicI32=AtomicI32::new(0);
static LAST_FILE:Mutex<String>=Mutex::new(String::new());
pub(crate) fn request(action:i32){REQUEST.store(action,Ordering::Relaxed);}
pub(super) fn pending()->bool{
    #[cfg(all(any(debug_assertions,feature="pd-timing"),not(target_os="android")))]
    if std::env::var_os("VISIBLE_DAVE_PD_TEST_DIR").is_some(){return true;}
    REQUEST.load(Ordering::Relaxed)!=0
}
impl Viewer{
    pub(super) fn poll_pd_audit(&mut self,window:&mut Window,cx:&mut Context<Self>){
        let mut action=REQUEST.swap(0,Ordering::Relaxed);let mut token=String::new();let mut output:Option<std::path::PathBuf>=None;
        #[cfg(all(any(debug_assertions,feature="pd-timing"),not(target_os="android")))]
        if let Some(root)=std::env::var_os("VISIBLE_DAVE_PD_TEST_DIR"){
            let root=std::path::PathBuf::from(root);
            if let Ok(value)=std::fs::read_to_string(root.join("request.txt")){
                let mut previous=LAST_FILE.lock().unwrap();if *previous!=value{*previous=value.clone();if let Some((id,command))=value.trim().split_once(':'){token=id.into();action=command.parse().unwrap_or(0);output=Some(root.join("response.json"));}}
            }
        }
        if action==0{return;}
        #[cfg(all(feature="scan",feature="pd-timing"))]
        if (239..=245).contains(&action) || (1800..=2200).contains(&action) || (2800..=3200).contains(&action) {
            if action == 240 {self.choose_page(Page::Scan,window,cx);}
            let scan=self.scan.as_ref().map(|s|s.update(cx,|s,cx|s.audit_scan(action,cx)));
            let now=self.music.session_clock().map(|c|c.host_ms);
            let status=self.music.network_status();
            let value=serde_json::json!({"token":token,"host_ms":now,"rtt_ms":status.rtt_ms,"peers":status.peers,"ready":status.ready,"host":status.host,"ack":status.application_ready,"scan":scan});
            log::info!("SCAN_TEST {value}");
            if let Some(path)=output {let _=std::fs::write(path,value.to_string());}
            return;
        }
        if (200..=216).contains(&action)||action==227{self.stop_cinema();self.editor_mode=false;self.requested_view=None;}
        self.ensure_pd_workspace(window,cx);
        self.vu_visible=true;
        let mut error=None;
        match action{
            200..=216=>{
                self.pd_mode=true;self.music_mode=false;
                if let Some(example)=gpui_pd::library::examples().get((action-200) as usize){if let Some(host)=&self.pd_native_host{if let Err(e)=gpui_pd::EditorHost::dispatch(host.as_ref(),"example",&example.id){error=Some(e);}}}
            }
            #[cfg(any(debug_assertions,feature="pd-timing"))]
            229..=239=>{if let Err(e)=self.probe_action(action){error=Some(e);}}
            221=>{if !self.vu_monitor.read(cx).muted{self.mute_vu_source(cx);}}
            222=>{if self.vu_monitor.read(cx).muted{self.mute_vu_source(cx);}}
            223=>self.volume_vu_source(25,cx),
            224=>self.volume_vu_source(75,cx),
            225=>{if let Some(host)=&self.pd_native_host{host.stop();}}
            226=>self.open_music(window,cx),
            227=>self.choose_page(Page::Pd,window,cx),
            228=>{if let Some(host)=&self.pd_native_host{if let Err(e)=gpui_pd::EditorHost::dispatch(host.as_ref(),"play-example",""){error=Some(e);}}}
            _=>{}
        }
        self.poll_vu(cx);self.refresh_pd_view_menu(cx);cx.notify();
        let host=self.pd_native_host.as_ref().unwrap();let data=host.levels();
        let value=serde_json::json!({"token":token,"action":action,"id":host.example_id(),"running":data[0]>0.,"muted":data[1]>0.,"rms":[data[2],data[3]],"peak":[data[4],data[5]],"volume":data[6],"monitorPd":self.vu_monitor.read(cx).source_pd,"monitorVisible":self.vu_visible,"pdMode":self.pd_mode,"error":error});
        log::info!("PD_EDITOR_TEST {value}");
        if let Some(output)=output{let _=std::fs::write(output,value.to_string());}
    }
}

#[cfg(any(debug_assertions,feature="pd-timing"))]
mod probe {
    use super::*;
    use gpui_pd::EditorHost;
    static RUN: Mutex<Option<(std::time::Instant,usize)>>=Mutex::new(None);
    const PATCH:&str=r#"#N canvas 0 0 480 320 10;
#X obj 20 20 hsl 128 15 0 127 0 0 empty empty empty -2 -8 0 10 -262144 -1 -1 0 1;
#X obj 200 20 bng 15 250 50 0 empty empty empty 17 7 0 10 -262144 -1 -1;
#X obj 20 55 t b;
#X msg 20 85 0.35 1 \, 0 4 95;
#X obj 20 115 vline~;
#X obj 180 85 r vd-probe-hz;
#X obj 180 115 osc~ 1000;
#X obj 120 160 *~;
#X obj 120 200 dac~;
#X connect 0 0 2 0;
#X connect 1 0 3 0;
#X connect 2 0 3 0;
#X connect 3 0 4 0;
#X connect 4 0 7 1;
#X connect 5 0 6 0;
#X connect 6 0 7 0;
#X connect 7 0 8 0;
#X connect 7 0 8 1;
"#;
    fn report(line:String){
        log::info!("PD_TIMING {line}");
        if let Some(dir)=std::env::var_os("VISIBLE_DAVE_PD_TEST_DIR"){
            use std::io::Write;
            if let Ok(mut file)=std::fs::OpenOptions::new().create(true).append(true).open(std::path::PathBuf::from(dir).join("timing.log")){
                let _=writeln!(file,"{line}");
            }
        }
    }
    impl Viewer {
        pub(super) fn probe_action(&mut self,action:i32)->Result<(),String>{
            let host=self.pd_native_host.as_ref().ok_or("No editor")?;
            match action {
                #[cfg(target_os="android")]
                229=>crate::ble_clock::host()?,
                #[cfg(all(feature="ble",not(target_os="android")))]
                229=>{
                    if !self.music.network_status().host {
                        self.music.pause();
                        let mut options=e_midi::network::Options::host();
                        options.advertise=false;
                        self.music.start_network(options);
                    }
                    crate::ble_native::host(self.music.peer_host().map_err(|e|e.to_string())?);
                }
                230=>{
                    self.stop_cinema();self.editor_mode=false;self.pd_mode=true;self.music_mode=false;
                    let host=self.pd_native_host.as_ref().unwrap();
                    let manifest=serde_json::json!({"files":[{"path":"/pd/probe/timing.pd","offset":0,"length":PATCH.len()}],"examples":[{"id":"vd-latency-probe","title":"Timing","category":"Test","path":"probe/timing.pd","description":"Timing","startup":[]}]});
                    host.mount(&manifest.to_string(),PATCH.as_bytes())?;
                    host.dispatch("example","vd-latency-probe")?;
                }
                231=>host.probe_control(0,Some(87.))?,
                232=>host.probe_control(1,None)?,
                233=>host.dispatch("message",r#"{"receiver":"vd-probe-hz","selector":"float","values":[2100]}"#)?,
                234=>{
                    let n=self.music.network_status();
                    report(format!("status host={} port={} ready={} rtt={:?} delivery={:?} clock={:?} patch={:?}",n.host,n.native_port,n.ready,n.rtt_ms,n.control_delivery_ms,self.music.session_clock(),host.playback_snapshot().map(|f|(f.example,f.ms,f.running))));
                }
                235=>*RUN.lock().unwrap()=Some((std::time::Instant::now()+std::time::Duration::from_millis(500),0)),
                #[cfg(all(feature="ble",not(target_os="android")))]
                236=>crate::ble_native::scan(self.music.join_ble_transport()),
                #[cfg(all(feature="ble",not(target_os="android")))]
                237=>{let devices=crate::ble_native::devices();report(format!("BLE {:?} {:?}",crate::ble_native::status(),devices));if devices.len()==1{crate::ble_native::select(devices[0].0.clone());}}
                #[cfg(target_os="android")]
                238=>crate::ble_clock::stop()?,
                #[cfg(all(feature="ble",not(target_os="android")))]
                238=>self.disconnect_session(),
                _=>{}
            }
            Ok(())
        }
        pub(in super::super) fn poll_probe(&mut self){
            let Some(host)=self.pd_native_host.as_ref() else{return};
            let mut run=RUN.lock().unwrap();
            if let Some((next,i))=*run && next<=std::time::Instant::now(){
                let result=if i%2==0 {host.probe_control(0,Some(if i%4==0{25.}else{95.}))}else{host.probe_control(1,None)};
                if let Err(e)=result {report(e);}
                *run=(i<15).then(||(std::time::Instant::now()+std::time::Duration::from_millis(550),i+1));
            }
            for (seq,kind,instant,due) in host.probe_samples(){
                if let Some(clock)=self.music.session_clock(){
                    report(format!("{seq} {kind} {:.3} {due} {:.3}",clock.host_ms-instant.elapsed().as_secs_f64()*1000.,clock.rtt_ms));
                }
            }
        }
    }
}
