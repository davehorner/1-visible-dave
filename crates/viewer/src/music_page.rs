use super::*;
use gpui_kit::component::{list::ListItem,tree::{tree,TreeItem}};
use gpui_kit::component::checkbox::Checkbox;

const GROUPS:[(&str,&str);7]=[("pd","Pd"),("midi","MIDI"),("effects","Effects"),("preset","Preset"),("salsa","Salsa"),("bachata","Bachata"),("all","All")];
fn group_songs(group:&str,count:usize)->Vec<usize>{
    (0..count).filter(|i|match group {
        "pd"=>*i>=15,"midi"=>*i<3,"effects"=>(3..15).contains(i),
        "preset"=>*i<3||*i>=17,"salsa"=>*i==15,"bachata"=>*i==16,"all"=>true,_=>false
    }).collect()
}
pub(super) struct MusicQueue { songs:Vec<bool>,repeat_song:bool,repeat_playlist:bool,running:bool,finished_latched:bool }
impl Default for MusicQueue {
    fn default()->Self{Self{songs:vec![false;e_midi::portable::embedded_songs().len()],repeat_song:false,repeat_playlist:false,running:false,finished_latched:false}}
}
impl MusicQueue {
    fn completed(&mut self,current:usize,playing:bool,status:&str,follower:bool)->Option<usize>{
        if playing {self.finished_latched=false;}
        if follower||playing||!status.starts_with("Finished")||!self.running||self.finished_latched{return None;}
        self.finished_latched=true;
        let next=self.next(current);if next.is_none(){self.running=false;}next
    }
    fn next(&self,current:usize)->Option<usize>{
        if !self.running{return None}
        if self.repeat_song&&self.songs.get(current)==Some(&true){return Some(current)}
        self.songs.iter().enumerate().find(|(i,on)|*i>current&&**on).map(|(i,_)|i)
            .or_else(||if self.repeat_playlist{self.songs.iter().position(|on|*on)}else{None})
    }
    fn set_group(&mut self,group:&str,on:bool){for i in group_songs(group,self.songs.len()){self.songs[i]=on;}}
    fn group_checked(&self,group:&str)->bool{let indices=group_songs(group,self.songs.len());!indices.is_empty()&&indices.iter().all(|i|self.songs[*i])}
}

impl Viewer {
    pub(super) fn music_tree_items()->Vec<TreeItem>{
        let songs=e_midi::portable::embedded_songs();
        let rows=|range:std::ops::Range<usize>|range.filter_map(|i|songs.get(i).map(|song|TreeItem::new(format!("song-{i}"),song.title))).collect::<Vec<_>>();
        let mut items=Vec::new();
        if songs.len()>15 {
            items.push(TreeItem::new("pd","Pd music").expanded(true).children([
                TreeItem::new("salsa","Salsa").expanded(true).children(rows(15..16)),
                TreeItem::new("bachata","Bachata").expanded(true).children(rows(16..17)),
                TreeItem::new("stage","Stage II").expanded(true).children(rows(17..20)),
            ]));
        }
        items.push(TreeItem::new("midi","MIDI songs").expanded(true).children(rows(0..3)));
        items.push(TreeItem::new("effects","Sound effects").expanded(true).children(rows(3..15)));
        items
    }
    pub(super) fn open_music(&mut self,_window:&mut Window,cx:&mut Context<Self>){
        self.stop_cinema();self.music_mode=true;self.pd_mode=false;self.music_menu=false;
        self.editor_mode=false;self.requested_view=None;
        #[cfg(feature="pd-editor")]
        self.select_music_panel(false,_window,cx);
        #[cfg(target_family="wasm")]
        crate::web_recovery::set_view_url("music");
        cx.notify();
    }
    pub(super) fn poll_music(&mut self,cx:&mut Context<Self>){
        #[cfg(target_family="wasm")]
        if self.music.ble_selection_pending(){self.ble_dialog=true;cx.notify();}
        if self.ble_dialog{cx.notify();}
        #[cfg(all(feature="pd-editor",not(target_family="wasm")))]
        if super::pd_audit::pending(){cx.notify();}
        #[cfg(all(feature="pd-editor",not(target_family="wasm")))]
        if self.pd_mode&&self.music.playing&&self.pd_native_host.as_ref().is_some_and(|host|host.levels()[0]>0.){self.music.toggle();}
        #[cfg(all(feature="pd-editor",not(target_family="wasm")))]
        if !self.pd_mode{if let Some(host)=&self.pd_native_host{if host.levels()[0]>0.{host.stop();}}}
        #[cfg(feature="pd-editor")]
        if self.vu_visible {self.poll_vu(cx);}
        if self.music_mode {
            let choice=self.music_tree.read(cx).selected_item().and_then(|item|item.id.strip_prefix("song-")).and_then(|id|id.parse::<usize>().ok());
            if let Some(choice)=choice {if self.music_tree_choice!=Some(choice){self.music_tree_choice=Some(choice);self.music_queue.songs[choice]=true;self.music_queue.running=true;self.music.select(choice);cx.notify();}}
        }
        if self.music_mode {
            if self.music.poll(){cx.notify();}
            #[cfg(not(target_family="wasm"))]
            let follower={let s=self.music.network_status();s.active&&!s.host};
            #[cfg(target_family="wasm")]
            let follower=self.music.network_status().active;
            if let Some(next)=self.music_queue.completed(self.music.selected,self.music.playing,&self.music.status,follower) {
                self.music.select(next);
                cx.notify();
            }
        }else if crate::music::poll_playlist(&mut self.music){cx.notify();}
        let status=self.music.network_status();
        #[cfg(not(target_family="wasm"))]
        let (key,events,link)={
            self.qr.update(cx,|qr,cx|qr.poll_host(&status,cx));
            if !status.active {(String::new(),0,None)}else if status.host||status.native_port>0 {
                (format!("host:{}",status.native_port),status.connection_events,None)
            }else{
                (format!("guest:{}",status.remote_endpoint),u64::from(status.ready>0),crate::qr_pairing::joined_pairing(&status.remote_endpoint).and_then(|p|p.link().ok()))
            }
        };
        #[cfg(target_family="wasm")]
        let (key,events,link)={
            let link=crate::qr_pairing::Pairing::parse(&crate::qr_ui::web::current_link()).ok().and_then(|p|p.link().ok());
            if status.active {(link.clone().unwrap_or_default(),u64::from(status.ready),link)}else{(String::new(),0,None)}
        };
        if key!=self.music_connection_key {self.music_connection_key=key;self.music_connection_events=0;}
        if events>self.music_connection_events {
            self.music.play_coin_cue();
            self.qr.update(cx,|qr,cx|qr.connection_ready(link,cx));
            cx.notify();
        }
        self.music_connection_events=events;
    }
    pub(super) fn music_workspace(&mut self,_window:&mut Window,cx:&mut Context<Self>,navigation:bool)->Div{
        crate::touch::set_scene_input_enabled(false);
        let view=cx.entity();let selected=self.music.selected;let checked=self.music_queue.songs.clone();
        let songs=e_midi::portable::embedded_songs();
        let song_tree=tree(&self.music_tree,move|ix,entry,state,_window,_cx|{
            let view=view.clone();let check_view=view.clone();
            let item=entry.item().clone();let folder=entry.is_folder();
            let index=item.id.strip_prefix("song-").and_then(|s|s.parse::<usize>().ok());
            let icon=if folder {if entry.is_expanded(){"−"}else{"+"}}else{"♪"};
            let song_checked=index.and_then(|i|checked.get(i)).copied().unwrap_or(false);
            ListItem::new(ix).w_full().py_1().px_2().pl(px(entry.depth() as f32*18.+8.)).rounded_md()
                .when(state||index==Some(selected),|row|row.bg(rgb(0x174b44)))
                .child(div().flex().items_center().gap_2()
                    .when_some(index,|row,i|row.child(Checkbox::new(("queue-song",i)).checked(song_checked).on_click(move|on,_,cx|{
                        cx.stop_propagation();check_view.update(cx,|this,cx|{this.music_queue.songs[i]=*on;cx.notify();});
                    })))
                    .child(icon).child(item.label.clone()))
                .on_click(move|_,_,cx|{if let Some(index)=index {view.update(cx,|this,cx|{this.music_tree_choice=Some(index);this.music_queue.songs[index]=true;this.music_queue.running=true;this.music.select(index);cx.notify();});}})
        }).h_full().w_full().text_sm();
        div().relative().size_full().flex().flex_col().gap_3().p_3().bg(rgb(0x0c1422)).text_color(rgb(0xe5edf7))
            .child(div().text_lg().child("Visible Dave · Music"))
            .when(navigation,|page|page.child(self.view_navigation(cx)))
            .child(div().text_xl().child(e_midi::portable::playback_song(selected).map_or("Assigned patch",|s|s.title)))
            .child(self.controls_group("music-page-transport","Playback",self.music_controls(cx)))
            .child(self.controls_group("music-page-network","Music connection",self.network_controls(cx)))
            .child(self.music_selection_controls(cx))
            .child(div().flex_1().min_h_0().rounded_lg().border_1().border_color(rgb(0x26364c)).p_2().child(song_tree))
            .child(self.qr.clone())
    }
    fn music_selection_controls(&self,cx:&mut Context<Self>)->Div{
        let count=self.music_queue.songs.iter().filter(|on|**on).count();
        let groups=div().flex().flex_wrap().gap_3().items_center().children(GROUPS.into_iter().enumerate().map(|(ix,(id,label))|{
            Checkbox::new(("queue-group",ix)).label(label).checked(self.music_queue.group_checked(id))
                .on_click(cx.listener(move|this,on,_,cx|{this.music_queue.set_group(id,*on);cx.notify();}))
        }));
        let buttons=div().flex().flex_wrap().gap_2().items_center()
            .child(self.button("queue-play",format!("Play selected ({count})"),false).on_click(cx.listener(|this,_,_,cx|{
                if let Some(first)=this.music_queue.songs.iter().position(|on|*on){this.music_queue.running=true;this.music.select(first);}cx.notify();
            })))
            .child(self.button("queue-next","Next selected",false).on_click(cx.listener(|this,_,_,cx|{
                this.music_queue.running=true;if let Some(next)=this.music_queue.next(this.music.selected){this.music.select(next);}cx.notify();
            })))
            .child(self.button("queue-clear","Clear selection",false).on_click(cx.listener(|this,_,_,cx|{this.music_queue.songs.fill(false);this.music_queue.running=false;cx.notify();})))
            .child(Checkbox::new("queue-repeat-song").label("Loop song").checked(self.music_queue.repeat_song).on_click(cx.listener(|this,on,_,cx|{this.music_queue.repeat_song=*on;if *on{this.music_queue.repeat_playlist=false;}cx.notify();})))
            .child(Checkbox::new("queue-repeat-playlist").label("Loop playlist").checked(self.music_queue.repeat_playlist).on_click(cx.listener(|this,on,_,cx|{this.music_queue.repeat_playlist=*on;if *on{this.music_queue.repeat_song=false;}cx.notify();})));
        div().child(self.controls_group("music-page-selection","Song groups · check songs, then Play selected",div().flex().flex_col().gap_2().child(groups).child(buttons)))
    }
}

#[cfg(test)]
mod tests {
    use super::{MusicQueue,group_songs};
    #[test] fn group_selection_overlaps_and_preset_membership(){
        assert_eq!(group_songs("preset",20),vec![0,1,2,17,18,19]);
        let mut q=MusicQueue{songs:vec![false;20],..Default::default()};q.set_group("pd",true);
        assert!(q.group_checked("salsa"));q.set_group("salsa",false);assert!(!q.songs[15]);assert!(q.songs[16]);
        q.set_group("all",false);q.set_group("preset",true);assert!(!q.songs[3]);assert!(!q.songs[15]);assert!(q.songs[19]);
    }
    #[test] fn queue_finishes_wraps_and_repeats_only_selected_songs(){
        let mut q=MusicQueue{songs:vec![true,false,true],running:true,..Default::default()};
        assert_eq!(q.next(0),Some(2));assert_eq!(q.next(2),None);
        q.repeat_playlist=true;assert_eq!(q.next(2),Some(0));q.repeat_song=true;assert_eq!(q.next(2),Some(2));
        q.songs.fill(false);assert_eq!(q.next(2),None);q.running=false;assert_eq!(q.next(0),None);
    }
    #[test] fn completion_waits_for_scheduled_start_and_never_advances_guests_or_pauses(){
        let mut q=MusicQueue{songs:vec![true,true],running:true,repeat_playlist:true,..Default::default()};
        assert_eq!(q.completed(0,false,"Paused",false),None);
        assert_eq!(q.completed(0,false,"Finished",true),None);
        assert_eq!(q.completed(0,false,"Finished",false),Some(1));
        assert_eq!(q.completed(0,false,"Finished",false),None);
        assert_eq!(q.completed(1,true,"Playing",false),None);
        assert_eq!(q.completed(1,false,"Finished",false),Some(0));
    }
}
