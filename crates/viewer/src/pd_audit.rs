//! Explicit local diagnostics for the native editor. Android's Java entry
//! rejects these intents in non-debuggable APKs; desktop requires an opt-in
//! environment directory in a debug Rust build.
use super::*;
use std::sync::{Mutex,atomic::{AtomicI32,Ordering}};
static REQUEST:AtomicI32=AtomicI32::new(0);
static LAST_FILE:Mutex<String>=Mutex::new(String::new());
pub(crate) fn request(action:i32){REQUEST.store(action,Ordering::Relaxed);}
pub(super) fn pending()->bool{
    #[cfg(all(debug_assertions,not(target_os="android")))]
    if std::env::var_os("VISIBLE_DAVE_PD_TEST_DIR").is_some(){return true;}
    REQUEST.load(Ordering::Relaxed)!=0
}
impl Viewer{
    pub(super) fn poll_pd_audit(&mut self,window:&mut Window,cx:&mut Context<Self>){
        let mut action=REQUEST.swap(0,Ordering::Relaxed);let mut token=String::new();let mut output:Option<std::path::PathBuf>=None;
        #[cfg(all(debug_assertions,not(target_os="android")))]
        if let Some(root)=std::env::var_os("VISIBLE_DAVE_PD_TEST_DIR"){
            let root=std::path::PathBuf::from(root);
            if let Ok(value)=std::fs::read_to_string(root.join("request.txt")){
                let mut previous=LAST_FILE.lock().unwrap();if *previous!=value{*previous=value.clone();if let Some((id,command))=value.trim().split_once(':'){token=id.into();action=command.parse().unwrap_or(0);output=Some(root.join("response.json"));}}
            }
        }
        if action==0{return;}
        if (200..=216).contains(&action)||action==227{self.stop_cinema();self.editor_mode=false;self.requested_view=None;}
        self.ensure_pd_workspace(window,cx);
        self.vu_visible=true;
        let mut error=None;
        match action{
            200..=216=>{
                self.pd_mode=true;self.music_mode=false;
                if let Some(example)=gpui_pd::library::examples().get((action-200) as usize){if let Some(host)=&self.pd_native_host{if let Err(e)=gpui_pd::EditorHost::dispatch(host.as_ref(),"example",&example.id){error=Some(e);}}}
            }
            221=>{if !self.vu_monitor.read(cx).muted{self.mute_vu_source(cx);}}
            222=>{if self.vu_monitor.read(cx).muted{self.mute_vu_source(cx);}}
            223=>self.volume_vu_source(25,cx),
            224=>self.volume_vu_source(75,cx),
            225=>{if let Some(host)=&self.pd_native_host{host.stop();}}
            226=>self.open_music(window,cx),
            227=>{self.pd_mode=true;self.music_mode=false;self.select_music_panel(true,window,cx);}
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
