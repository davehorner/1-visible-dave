use super::*;

impl Printer {
    pub(super) fn atlas_controls(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut panel = div().flex().flex_col().gap_1().child(
            button("printer-atlas", format!("CHARM + Atlas ({}) {}", self.settings.atlas_regions.len()+self.settings.charm_regions.len(), if self.show_atlas {"▾"} else {"▸"}))
                .on_click(cx.listener(|this,_,_,cx| { this.show_atlas = !this.show_atlas; cx.notify(); }))
        );
        if self.show_atlas {
            let catalog = brain_viewer_core::atlas::charm_labels();
            panel = panel.child(div().flex().flex_wrap().gap_1()
                .children([(true, "CHARM", catalog.len()), (false, "Atlas", brain_viewer_core::atlas::TOUR_REGIONS.len())]
                    .map(|(charm, title, count)| {
                        button(if charm { "charm-tab" } else { "atlas-tab" },
                            format!("{} {title} ({count})", if self.charm_tab == charm { "✓" } else { "○" }))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.charm_tab = charm;
                                cx.notify();
                            }))
                    }))
                .when(self.charm_tab, |view| view.child(button("all-charm", "All native")
                    .disabled(self.busy).on_click(cx.listener(|this, _, _, cx| {
                        // The derived estimate is a subset of Fat. Avoid duplicate solids.
                        this.settings.charm_regions = brain_viewer_core::atlas::charm_labels().iter()
                            .enumerate().filter_map(|(i, item)| item.id.map(|_| i as u8 + 1)).collect();
                        this.atlas_dirty = true;
                        cx.notify();
                    })))))
                .child(Input::new(&self.atlas_search).small())
                .child(div().flex().flex_wrap().gap_1()
                    .children([(true,"Together"),(false,"Separate")].map(|(together,label)| {
                        button(if together {"atlas-together"} else {"atlas-separate"}, format!("{} {label}", if self.settings.atlas_together == together {"✓"} else {"○"}))
                            .disabled(self.busy).on_click(cx.listener(move |this,_,_,cx| {this.settings.atlas_together=together; this.apply(cx);} ))
                    }))
                    .child(button("atlas-only", "Labels only").disabled(self.busy).on_click(cx.listener(|this,_,_,cx| {
                        this.settings.skin=false; this.settings.skull=false; this.settings.brain=false; this.apply(cx);
                    })))
                    .child(button("atlas-clear", "Clear").disabled(self.busy).on_click(cx.listener(|this,_,_,cx| {
                        this.settings.atlas_regions.clear(); this.settings.charm_regions.clear(); this.atlas_dirty=true; cx.notify();
                    }))))
                .child(div().text_color(rgb(0x9cb0ba)).child("Select regions, then Apply & arrange. H1–H9 sets the requested tool; click to cycle."));
            let query = self.atlas_search.read(cx).value().to_lowercase();
            let mut list = div().id("atlas-region-list").h(px(150.)).flex_shrink_0().overflow_y_scroll();
            if let Ok(atlas) = brain_viewer_core::atlas::Atlas::embedded() {
                let charm = brain_viewer_core::atlas::charm_labels().iter().enumerate()
                    .map(|(i, item)| (true, i as u8 + 1, format!("{} {}", item.id.map_or_else(|| "~".into(), |id| id.to_string()), item.name)));
                let regions = brain_viewer_core::atlas::TOUR_REGIONS.iter().filter_map(|&id|
                    atlas.region(id).map(|r| (false, id, format!("{id} {}", r.name))));
                for (is_charm, id, label) in charm.chain(regions) {
                    if is_charm != self.charm_tab || !label.to_lowercase().contains(&query) {continue;}
                    let selected = if is_charm { &self.settings.charm_regions } else { &self.settings.atlas_regions };
                    let active = selected.contains(&id);
                    let key = if is_charm { format!("charm-{id:03}") } else { format!("atlas-{id:03}") };
                    let head = self.settings.heads.get(&key).copied().unwrap_or((id-1)%9+1);
                    list = list.child(div().flex().flex_wrap().gap_1().items_center()
                        .child(Button::new(ElementId::Name(format!("select-{key}").into())).label(format!("{} {}",if active {"✓"} else {"○"},label)).small().ghost().disabled(self.busy)
                            .on_click(cx.listener(move |this,_,_,cx| {
                                let ids = if is_charm { &mut this.settings.charm_regions } else { &mut this.settings.atlas_regions };
                                if ids.contains(&id) { ids.retain(|v| *v != id); } else { ids.push(id); }
                                this.atlas_dirty=true; cx.notify();
                            })))
                        .child(Button::new(ElementId::Name(format!("head-{key}").into())).label(format!("H{head}")).small().disabled(self.busy)
                            .on_click(cx.listener(move |this,_,_,cx| {this.settings.heads.insert(key.clone(),head%9+1);this.atlas_dirty=true;cx.notify();})))
                    );
                }
            }
            panel = panel.child(list);
        }
        panel.into_any_element()
    }

    pub(super) fn export_3mf(&mut self, cx: &mut Context<Self>) {
        let Some(plan) = self.plan.clone() else {return};
        let plate = self.plate;
        let filename = format!("dave-plate-{:02}.3mf",plate+1);
        self.busy = true;
        self.message = "Preparing 3MF plate…".into();
        #[cfg(not(any(target_family="wasm",target_os="android")))]
        let chosen = cx.prompt_for_new_path(std::path::Path::new("."),Some(&filename));
        #[cfg(not(target_family="wasm"))]
        let job = cx.background_executor().spawn(async move {printing::three_mf(&plan,plate)});
        cx.spawn(async move |this,cx| {
            #[cfg(target_family="wasm")]
            let bytes = super::super::print_web::three_mf(&plan,plate).await;
            #[cfg(not(target_family="wasm"))]
            let bytes = job.await;
            #[cfg(target_family="wasm")]
            let result = bytes.and_then(|bytes| crate::export::download(&bytes,&filename).map_err(|e|e.to_string()));
            #[cfg(target_os="android")]
            let result = bytes.and_then(|bytes| {
                let path = crate::EXPORT_DIR.get().ok_or("Export folder unavailable")?.join(filename);
                std::fs::write(&path,bytes).map_err(|e|e.to_string())?;
                crate::export::save_android(&path.to_string_lossy())
            });
            #[cfg(not(any(target_family="wasm",target_os="android")))]
            let result = match chosen.await {
                Ok(Ok(Some(path))) => bytes.and_then(|bytes|std::fs::write(path,bytes).map_err(|e|e.to_string())),
                Ok(Ok(None)) => Err("Export cancelled.".into()),
                _ => Err("Could not choose export destination.".into()),
            };
            let _=this.update(cx,|this,cx| {this.busy=false;this.message=match result {Ok(())=>"3MF prepared. Open in Bambu Studio; select H3C and verify tool mapping before slicing.".into(),Err(e)=>e};cx.notify();});
        }).detach();
        cx.notify();
    }
}
