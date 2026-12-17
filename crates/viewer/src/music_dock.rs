//! Visible Dave owns the dock and wraps the reusable upstream-based Pd editor.
use super::*;
use gpui_kit::component::dock::{BasePanel,Panel,PanelEvent,DockArea,DockSkin,DockLayout,panel_handle};

#[derive(Action,Clone,PartialEq,Eq,serde::Deserialize)]
#[action(namespace=visible_dave_pd,no_json)]
struct PdViewAction{view:String}

struct MusicPanel {owner:WeakEntity<Viewer>,pd:bool,focus:FocusHandle}
impl EventEmitter<PanelEvent> for MusicPanel{}
impl Focusable for MusicPanel{fn focus_handle(&self,_:&App)->FocusHandle{self.focus.clone()}}
impl BasePanel for MusicPanel{
    fn panel_name(&self)->&'static str{if self.pd{"VisibleDavePd"}else{"VisibleDaveMusic"}}
    fn closable(&self,_:&App)->bool{false}
    fn set_active(&mut self,active:bool,_:&mut Window,cx:&mut Context<Self>){
        if active {let pd=self.pd;let _=self.owner.update(cx,|owner,cx|{
            if !(owner.music_mode||owner.pd_mode){return;}
            owner.pd_mode=pd;owner.music_mode=!pd;gpui_pd::set_active(pd);
            #[cfg(target_family="wasm")]
            crate::web_recovery::set_view_url(if pd{"pd"}else{"music"});
            cx.notify();
        });}
    }
}
impl Panel for MusicPanel{fn title(&mut self,_:&mut Window,_:&mut Context<Self>)->impl IntoElement{if self.pd{"Pure Data"}else{"Music"}}}
impl Render for MusicPanel{
    fn render(&mut self,window:&mut Window,cx:&mut Context<Self>)->impl IntoElement{
        let pd=self.pd;
        self.owner.update(cx,|owner,cx|if pd{owner.pd_body(window,cx)}else{owner.music_workspace(window,cx,false)}).unwrap_or_else(|_|div())
    }
}
pub(super) struct MusicDock {area:Entity<DockArea>,music:Entity<MusicPanel>,pd:Entity<MusicPanel>,_skin:std::rc::Rc<DockSkin>}
#[cfg(target_os="android")]
fn android_pd_document(command:&str,source:&str)->Result<std::path::PathBuf,String>{
    use jni::objects::JValue;
    let root=crate::EXPORT_DIR.get().ok_or("App storage is unavailable")?;
    let result=root.join("pd-document-result.json");
    if result.exists(){std::fs::remove_file(&result).map_err(|e|e.to_string())?;}
    gpui_mobile::android::jni::with_env(|env|{
        let class=gpui_mobile::android::jni::find_app_class(env,"org.visibledave.brain.MainActivity")?;
        let activity=gpui_mobile::android::jni::activity(env)?;
        let path=env.new_string(result.to_string_lossy()).map_err(|e|e.to_string())?;
        let text=env.new_string(source).map_err(|e|e.to_string())?;
        env.call_static_method(&class,jni::jni_str!("pdDocument"),jni::jni_sig!("(Landroid/app/Activity;Ljava/lang/String;Ljava/lang/String;Z)V"),&[JValue::Object(&activity),JValue::Object(&path),JValue::Object(&text),JValue::Bool(command=="save")]).map_err(|e|{env.exception_clear();e.to_string()})?;Ok(())
    })?;Ok(result)
}
impl Viewer{
    pub(super) fn select_music_panel(&self,pd:bool,window:&mut Window,cx:&mut Context<Self>){
        if let Some(dock)=&self.music_dock{
            let panel=panel_handle(if pd{dock.pd.clone()}else{dock.music.clone()}).panel_id(cx);
            dock.area.update(cx,|area,cx|area.select_panel(panel,window,cx));
        }
    }
    pub(super) fn music_dock_page(&mut self,window:&mut Window,cx:&mut Context<Self>)->Div{
        crate::touch::set_scene_input_enabled(false);
        if self.music_dock.is_none(){
            let owner=cx.entity();
            let panel=|pd:bool,cx:&mut Context<Self>|cx.new(|cx|{
                cx.observe(&owner,|_,_,cx|cx.notify()).detach();
                MusicPanel{owner:owner.downgrade(),pd,focus:cx.focus_handle()}
            });
            let music=panel(false,cx);let pd=panel(true,cx);
            let (area,skin)=DockSkin::dock_area("visible-dave-music-dock",Some(1),window,cx);
            area.update(cx,|area,cx|area.set_center(DockLayout::tabs().panel_view(panel_handle(music.clone()),cx).panel_view(panel_handle(pd.clone()),cx).active_index(usize::from(self.pd_mode)),window,cx));
            self.music_dock=Some(MusicDock{area,music,pd,_skin:skin});
        }
        if self.pd_mode {self.ensure_pd_workspace(window,cx);}
        div().relative().size_full().flex().flex_col().gap_1().bg(rgb(0x0c1422))
            .on_action(cx.listener(|this,action:&gpui_pd::PdMenuAction,window,cx|{
                if let Some(workspace)=&this.pd_workspace{workspace.update(cx,|workspace,cx|workspace.menu_action(action,window,cx));}
            }))
            .on_action(cx.listener(|this,action:&PdViewAction,window,cx|this.pd_view(&action.view,window,cx)))
            .when(!self.pd_mode,|page|page.child(self.view_navigation(cx)))
            .when(self.pd_mode,|page|page.child(div().flex().items_center().flex_shrink_0()
                .child(div().flex_1().child(self.pd_workspace.as_ref().unwrap().read(cx).menu_bar()))
                .child(self.button("pd-back-to-app","Back to app",false).on_click(cx.listener(|this,_,window,cx|this.open_music(window,cx))))))
            .child(div().flex_1().min_h_0().child(self.music_dock.as_ref().unwrap().area.clone()))
    }
    pub(super) fn ensure_pd_workspace(&mut self,window:&mut Window,cx:&mut Context<Self>){
        if self.pd_workspace.is_none(){
            let mut examples:Vec<gpui_pd::library::Example>=serde_json::from_str(e_midi::pd::EDITOR_EXAMPLES).expect("Valid e_midi song catalog");
            examples.extend(gpui_pd::library::examples());
            #[cfg(target_family="wasm")]
            let host:std::rc::Rc<dyn gpui_pd::EditorHost>=std::rc::Rc::new(gpui_pd::BrowserHost);
            #[cfg(not(target_family="wasm"))]
            let host:std::rc::Rc<dyn gpui_pd::EditorHost>={
                #[cfg(target_os="android")]
                let storage=crate::EXPORT_DIR.get().cloned().unwrap_or_else(std::env::temp_dir).join("pd-editor");
                #[cfg(not(target_os="android"))]
                let storage=std::env::temp_dir().join(format!("visible-dave-pd-editor-{}",std::process::id()));
                let native=gpui_pd::native_host::NativeHost::new_with_help(storage,true).expect("Native Pd editor storage");
                native.mount(e_midi::pd::EDITOR_MANIFEST,e_midi::pd::EDITOR_ASSETS).expect("Embedded Pd song assets");
                #[cfg(target_os="android")]
                let native=native.with_file_dialog(android_pd_document);
                let native=std::rc::Rc::new(native);self.pd_native_host=Some(native.clone());native
            };
            self.pd_workspace=Some(gpui_pd::embedded_workspace_with_examples(host,examples,window,cx));
            self.refresh_pd_view_menu(cx);
            #[cfg(target_family="wasm")]
            gpui_pd::prepare_browser_host_with_library("[]",e_midi::pd::EDITOR_MANIFEST,e_midi::pd::EDITOR_ASSETS);
        }
    }
    pub(super) fn refresh_pd_view_menu(&self,cx:&mut Context<Self>){
        let Some(workspace)=&self.pd_workspace else{return;};
        let views=[("Demo","demo"),("Scene","scene"),("Cutaway","cutaway"),("Exploded","exploded"),("Skin","skin"),("Skull","skull"),("Brain","brain"),("Tour","tour"),("DICOM","dicom"),("Script editor","editor"),("Music","music"),("Pure Data","pd")];
        let mut items=vec![MenuItem::action("Floating VU monitor",PdViewAction{view:"vu-monitor".into()}).checked(self.vu_visible),MenuItem::Separator];
        #[cfg(feature="scan")]
        items.push(MenuItem::action("Scan",PdViewAction{view:"scan".into()}));
        items.extend(views.into_iter().map(|(name,view)|MenuItem::action(name,PdViewAction{view:view.into()}).checked(view=="pd")));
        let menu=Menu{name:"View".into(),disabled:false,items}.owned();
        workspace.update(cx,|workspace,cx|workspace.configure_menu(false,vec![menu],cx));
    }
    pub(super) fn poll_vu(&mut self,cx:&mut Context<Self>){
        #[allow(unused_mut)]let mut levels=self.music.meters();
        #[allow(unused_mut)]let mut source_pd=false;
        #[allow(unused_mut)]let mut muted=self.music.muted;
        #[allow(unused_mut)]let mut volume=self.music.volume;
        #[cfg(target_family="wasm")]
        {
            let data=gpui_pd::browser_output_levels();
            if data.len()==7&&self.pd_mode&&(data[0]>0.||!self.music.playing){
                source_pd=true;muted=data[1]>0.;levels=e_midi::metering::Levels{rms:[data[2],data[3]],peak:[data[4],data[5]]};
                volume=(data[6]*100.).round() as u8;
            }
        }
        #[cfg(not(target_family="wasm"))]
        if let Some(host)=&self.pd_native_host{let data=host.levels();if self.pd_mode&&(data[0]>0.||!self.music.playing){source_pd=true;muted=data[1]>0.;levels=e_midi::metering::Levels{rms:[data[2],data[3]],peak:[data[4],data[5]]};volume=(data[6]*100.).round() as u8;}}
        self.vu_monitor.update(cx,|monitor,cx|monitor.update_levels(levels,source_pd,muted,volume,cx));
    }
    pub(super) fn mute_vu_source(&mut self,cx:&mut Context<Self>){
        #[cfg(not(target_family="wasm"))]
        if self.vu_monitor.read(cx).source_pd{if let Some(host)=&self.pd_native_host{host.mute(!self.vu_monitor.read(cx).muted);}self.poll_vu(cx);return;}
        #[cfg(target_family="wasm")]
        if self.vu_monitor.read(cx).source_pd{
            gpui_pd::mute_browser_output(!self.vu_monitor.read(cx).muted);self.poll_vu(cx);return;
        }
        self.music.mute();self.poll_vu(cx);
    }
    pub(super) fn volume_vu_source(&mut self,volume:u8,cx:&mut Context<Self>){
        #[cfg(not(target_family="wasm"))]
        if self.vu_monitor.read(cx).source_pd{if let Some(host)=&self.pd_native_host{host.volume(volume as f32/100.);}self.poll_vu(cx);return;}
        #[cfg(target_family="wasm")]
        if self.vu_monitor.read(cx).source_pd{gpui_pd::volume_browser_output(volume as f32/100.);self.poll_vu(cx);return;}
        self.music.change_volume(volume as i16-self.music.volume as i16);self.poll_vu(cx);
    }
    fn pd_body(&mut self,window:&mut Window,cx:&mut Context<Self>)->Div{
        self.ensure_pd_workspace(window,cx);
        div().size_full().child(self.pd_workspace.clone().unwrap())
    }
    fn pd_view(&mut self,view:&str,window:&mut Window,cx:&mut Context<Self>){
        if view=="vu-monitor"{self.vu_visible=!self.vu_visible;self.refresh_pd_view_menu(cx);self.poll_vu(cx);cx.notify();return;}
        if view=="music"{self.open_music(window,cx);return;}
        if view=="pd"{self.select_music_panel(true,window,cx);return;}
        if view=="demo"{self.start_demo(window,cx);return;}
        self.pd_mode=false;self.music_mode=false;
        #[cfg(feature="scan")]
        if view=="scan" {
            self.stop_cinema();self.cancel_view_calculation();self.renderer=None;
            gpui_pd::set_active(false);
            self.scan=Some(cx.new(crate::scan::Chamber::new));
            #[cfg(target_family="wasm")]
            crate::web_recovery::set_view_url("scan");
            cx.notify();return;
        }
        if view=="editor"{self.story_set_editor(true,window,cx);return;}
        let target=match view{
            "cutaway"=>RequestedView::Model(Model::All,true),"exploded"=>RequestedView::Exploded,
            "skin"=>RequestedView::Model(Model::Skin,false),"skull"=>RequestedView::Model(Model::Skull,false),
            "brain"=>RequestedView::Model(Model::Tissue,false),"dicom"=>RequestedView::Dicom,
            "tour"=>RequestedView::Model(Model::AtlasRegion(brain_viewer_core::atlas::ALL_NO_BROAD_TISSUE),false),
            _=>RequestedView::Model(Model::All,false)
        };
        self.request_view(target,cx);cx.notify();
    }
}
