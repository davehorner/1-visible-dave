use super::*;
use brain_viewer_core::atlas::Atlas;
impl Viewer {
    #[cfg(feature="scan")]
    pub(crate) fn open_charm_printer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.atlas_printer = Some(cx.new(|cx| crate::scan::printer::Printer::charm(0, window, cx)));
        cx.notify();
    }

    #[cfg(feature="scan")]
    pub(super) fn open_atlas_printer(&mut self, selection: u8, window: &mut Window, cx: &mut Context<Self>) {
        use brain_viewer_core::atlas::{TOUR_REGIONS,tour_selection_contains};
        let ids=TOUR_REGIONS.into_iter().filter(|&id|tour_selection_contains(selection,id)).collect();
        self.tour_playing=false;
        self.atlas_printer=Some(cx.new(|cx|crate::scan::printer::Printer::atlas(ids,window,cx)));
        cx.notify();
    }

    pub(super) fn demo_region_follows_cut(&self)->bool {
        self.cinema.as_ref().is_some_and(|p|!p.paused && !p.complete)
    }
    pub(super) fn refresh_demo_region(&mut self) {
        if !self.demo_region_follows_cut() {return;}
        let selection=if !self.busy && self.atlas_enabled && self.dicom_mode {
            match (&self.slice_volume,self.cameras[0].slice,Atlas::embedded()) {
                (Some(volume),Some(cut),Ok(atlas))=>Some(atlas.label_at_cut_intersection(volume,self.dicom_world_bounds,cut)),
                _=>None,
            }
        } else {None};
        if self.atlas_selection!=selection {
            self.atlas_selection=selection;
            self.dicom_last_cut=None;
            self.dirty=true;
        }
    }
    pub(super) fn export_brain_mask(&mut self,cx:&mut Context<Self>) {
        let bytes=Atlas::brain_mask_nifti();
        let filename="visible-dave-brain-mask-native.nii.gz";
        #[cfg(target_family="wasm")]
        {
            self.export_status=Some(match crate::export::download(bytes,filename) {
                Ok(())=>"Downloaded native brain mask NIfTI".into(),
                Err(e)=>format!("Brain mask export failed: {e:#}"),
            });
        }
        #[cfg(target_os="android")]
        {
            self.export_status=Some(match crate::EXPORT_DIR.get() {
                Some(dir)=>{
                    let path=dir.join(filename);
                    match std::fs::write(&path,bytes) {
                        Ok(())=>{self.last_export=Some(path.to_string_lossy().into_owned());format!("Saved brain mask: {}",path.display())},
                        Err(e)=>format!("Brain mask export failed: {e}"),
                    }
                },
                None=>"App export directory is unavailable".into(),
            });
        }
        #[cfg(not(any(target_family="wasm",target_os="android")))]
        {
            let selected=cx.prompt_for_new_path(std::path::Path::new("."),Some(filename));
            cx.spawn(async move |this,cx| {
                let result=async {
                    if let Some(path)=selected.await?? {std::fs::write(&path,bytes)?;Ok(Some(format!("Saved brain mask: {}",path.display())))}
                    else {Ok::<_,anyhow::Error>(None)}
                }.await;
                let _=this.update(cx,|this,cx| {this.export_status=match result {Ok(s)=>s,Err(e)=>Some(format!("Brain mask export failed: {e:#}"))};cx.notify();});
            }).detach();
        }
        cx.notify();
    }
    pub(super) fn selected_region_name(&self) -> Option<String> {
        self.atlas_selection.and_then(|id|Atlas::embedded().ok()?.region(id).map(|r|r.name.clone()))
    }
    pub(super) fn select_region(&mut self, id: u8, cx: &mut Context<Self>) {
        self.atlas_selection=Some(id);
        self.dicom_last_cut=None;
        self.manual_change(cx);
    }
    pub(super) fn pick_scene_region(&mut self, view: usize, position: [f32;2], cx: &mut Context<Self>) {
        if !self.atlas_enabled || !self.dicom_mode {return;}
        let (Some(mesh),Some(volume),Some(fit))=(&self.mesh,&self.slice_volume,self.camera_fit) else {return;};
        let Some((anchor,aspect))=crate::touch::image_point(view,position,self.render_size) else {return;};
        if let Ok(atlas)=Atlas::embedded() {
            let id=atlas.pick(mesh,volume,fit,self.cameras[view],aspect,anchor);
            self.select_region(id,cx);
        }
    }
    pub(super) fn atlas_controls(&self,cx:&mut Context<Self>) -> GroupBox {
        self.controls_group("controls-atlas","Brain regions",div().flex().flex_col().gap_2()
            .child(div().flex().flex_wrap().gap_1()
                .child(self.button("atlas-colors",if self.atlas_enabled {"Region colors: on"} else {"Region colors: off"},self.atlas_enabled)
                    .on_click(cx.listener(|this,_,_,cx| {
                        this.atlas_enabled=!this.atlas_enabled; this.dicom_last_cut=None; this.change(cx);
                    })))
                .when(self.dicom_mode,|row|row.child(self.button("atlas-clear","Clear selection",false)
                    .on_click(cx.listener(|this,_,_,cx| {this.atlas_selection=None;this.dicom_last_cut=None;this.manual_change(cx);})))) )
            .when(self.dicom_mode,|group|group.child(self.selected_region_name().unwrap_or_else(||"Tap a colored slice or exposed 3D region to see its name.".into())))
            .child(div().text_color(rgb(0x8fa4bf)).child("Atlas regions + seeded MRI tissue estimates. Left/right follows the source DICOM orientation and is unverified.")))
    }
}
