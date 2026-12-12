use super::*;
use gpui_kit::component::button::Button;

const WIDTH:f32=180.;
const HEIGHT:f32=112.;
pub(super) enum Event{Mute,Close,Volume(u8)}
pub(super) struct VuMonitor{
    pub source_pd:bool,pub muted:bool,volume:u8,levels:e_midi::metering::Levels,
    hold:[f32;2],held_at:[web_time::Instant;2],last_update:web_time::Instant,
    position:Option<[f32;2]>,drag:Option<[f32;2]>,sliding:bool,
}
impl EventEmitter<Event> for VuMonitor{}
impl VuMonitor{
    pub fn new()->Self{let now=web_time::Instant::now();Self{source_pd:false,muted:false,volume:40,levels:Default::default(),hold:[-100.;2],held_at:[now;2],last_update:now,position:None,drag:None,sliding:false}}
    pub fn update_levels(&mut self,levels:e_midi::metering::Levels,pd:bool,muted:bool,volume:u8,cx:&mut Context<Self>){
        let now=web_time::Instant::now();let dt=now.duration_since(self.last_update).as_secs_f32().min(0.25);self.last_update=now;
        if self.source_pd!=pd{self.hold=[-100.;2];self.held_at=[now;2];}
        self.source_pd=pd;self.muted=muted;self.volume=volume;self.levels=levels;
        for i in 0..2{
            if levels.peak[i]>=self.hold[i]{self.hold[i]=levels.peak[i];self.held_at[i]=now;}
            else if now.duration_since(self.held_at[i]).as_secs_f32()>2.{self.hold[i]=(self.hold[i]-24.*dt).max(levels.peak[i]);}
        }cx.notify();
    }
    fn slide(&self,position:Point<Pixels>,size:Size<Pixels>,cx:&mut Context<Self>){
        let (origin,width)=self.geometry(size);
        cx.emit(Event::Volume((((f32::from(position.x)-origin[0]-5.)/(width-10.)).clamp(0.,1.)*100.).round() as u8));
    }
    pub fn drag_to(&mut self,position:Point<Pixels>,size:Size<Pixels>,cx:&mut Context<Self>){
        if self.sliding{self.slide(position,size,cx);}
        else if let Some(offset)=self.drag{self.position=Some([f32::from(position.x)+offset[0],f32::from(position.y)+offset[1]]);cx.notify();}
    }
    pub fn end_drag(&mut self){self.drag=None;self.sliding=false;}
    pub fn dragging(&self)->bool{self.drag.is_some()||self.sliding}
    pub fn geometry(&self,size:Size<Pixels>)->([f32;2],f32){
        let safe=monitor_safe_area();
        let width=WIDTH.min((f32::from(size.width)-safe.1-safe.3).max(0.));
        let right=(f32::from(size.width)-safe.1-width-8.).max(safe.3);
        let bottom=(f32::from(size.height)-safe.2-HEIGHT-8.).max(safe.0);
        let position=self.position.unwrap_or([right,bottom]);
        ([position[0].clamp(safe.3,right),position[1].clamp(safe.0,bottom)],width)
    }
}
impl Render for VuMonitor{
    fn render(&mut self,_:&mut Window,cx:&mut Context<Self>)->impl IntoElement{
        let fraction=|db:f32|((db+60.)/60.).clamp(0.,1.);
        div().id("floating-vu-monitor").w_full().occlude().rounded_md().border_1().border_color(rgb(0x5b738b))
            .bg(rgb(0x111e2d)).text_color(rgb(0xe5edf7)).text_size(px(10.)).shadow_lg()
            .on_mouse_down(MouseButton::Left,cx.listener(|_,_,_,cx|cx.stop_propagation()))
            .child(div().flex().items_center().px_1().border_b_1().border_color(rgb(0x35475c))
                .child(div().id("vu-drag-handle").flex_1().h(px(28.)).flex().items_center().cursor_move().child(if self.source_pd{"VU · Pd"}else{"VU · Music"})
                    .on_mouse_down(MouseButton::Left,cx.listener(|this,event:&MouseDownEvent,window,cx|{let (position,_)=this.geometry(window.viewport_size());this.drag=Some([position[0]-f32::from(event.position.x),position[1]-f32::from(event.position.y)]);cx.stop_propagation();})))
                )
            .child(div().flex().flex_col().gap_1().p_1().children((0..2).map(|i|{
                let color=if self.levels.rms[i]>=-3.{0xed6666}else if self.levels.rms[i]>=-12.{0xeac65a}else{0x54d2aa};
                div().flex().flex_col()
                    .child(div().flex().justify_between().child(if i==0{"L"}else{"R"}).child(format!("{:.0} · peak {:.0}",self.levels.rms[i],self.hold[i])))
                    .child(div().id(("vu-volume",i)).relative().h(px(8.)).w_full().cursor_pointer().bg(rgb(0x26394c))
                        .on_mouse_down(MouseButton::Left,cx.listener(|this,event:&MouseDownEvent,window,cx|{this.sliding=true;this.slide(event.position,window.viewport_size(),cx);cx.stop_propagation();}))
                        .child(div().h_full().w(relative(fraction(self.levels.rms[i]))).bg(rgb(color)))
                        .child(div().absolute().top_0().h_full().w(px(2.)).left(relative(fraction(self.hold[i])*0.99)).bg(rgb(if self.hold[i]>=0.{0xff5555}else{0xf9e6a0})))
                        .child(div().absolute().bottom_0().h(px(2.)).w(px(4.)).left(relative(self.volume as f32/100.*0.97)).bg(rgb(0xffffff))))
            })).child(div().flex().items_center().justify_between()
                .child(format!("Vol {}% · dBFS",self.volume))
                .child(div().flex().gap_1()
                    .child(Button::new("vu-mute").label(if self.muted{"Unmute"}else{"Mute"}).xsmall().on_click(cx.listener(|_,_,_,cx|cx.emit(Event::Mute))))
                    .child(Button::new("vu-close").label("×").xsmall().on_click(cx.listener(|_,_,_,cx|cx.emit(Event::Close)))))))
    }
}
fn monitor_safe_area()->(f32,f32,f32,f32){
    #[cfg(target_os="android")]
    if let Some(window)=gpui_mobile::android::jni::platform().and_then(|platform|platform.primary_window()){
        let safe=window.safe_area_insets_logical();return (safe.top,safe.right,safe.bottom,safe.left);
    }
    (0.,0.,0.,0.)
}
impl Viewer{
    pub(super) fn with_vu_overlay(&mut self,content:Div,window:&mut Window,cx:&mut Context<Self>)->Div{
        let (position,width)=self.vu_monitor.read(cx).geometry(window.viewport_size());
        crate::touch::set_floating_overlay(self.vu_visible.then_some([position[0],position[1],width,HEIGHT]));
        div().relative().size_full()
            .on_mouse_move(cx.listener(|this,event:&MouseMoveEvent,window,cx|{
                if this.vu_monitor.read(cx).dragging(){this.vu_monitor.update(cx,|monitor,cx|monitor.drag_to(event.position,window.viewport_size(),cx));cx.notify();}
            }))
            .on_mouse_up(MouseButton::Left,cx.listener(|this,event:&MouseUpEvent,window,cx|{this.vu_monitor.update(cx,|monitor,cx|{monitor.drag_to(event.position,window.viewport_size(),cx);monitor.end_drag();});cx.notify();}))
            .on_mouse_up_out(MouseButton::Left,cx.listener(|this,event:&MouseUpEvent,window,cx|{this.vu_monitor.update(cx,|monitor,cx|{monitor.drag_to(event.position,window.viewport_size(),cx);monitor.end_drag();});cx.notify();}))
            .child(content)
            .when(self.vu_visible,|page|page.child(div().absolute().left(px(position[0]-monitor_safe_area().3)).top(px(position[1]-monitor_safe_area().0)).w(px(width)).child(self.vu_monitor.clone())))
    }
}
