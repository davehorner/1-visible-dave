use super::*;
use gpui_kit::base::input::{Editor, EditorState};
impl Viewer {
    #[cfg(target_family = "wasm")]
    pub(super) fn start_browser_demo(&mut self, source: Option<String>, cx: &mut Context<Self>) {
        if self.script_loading {
            return;
        }
        self.script_loading = true;
        self.script_generation += 1;
        let generation = self.script_generation;
        if let Some(player) = &mut self.cinema {
            player.paused = true;
        }
        cx.spawn(async move |this, cx| {
            let result = crate::web_cinema::demo(source).await;
            let _ = this.update(cx, |this, cx| {
                if this.script_generation != generation {
                    return;
                }
                this.script_loading = false;
                match result {
                    Ok((player, source)) => {
                        this.leave_dicom();
                        this.exploded_view=false;
                        this.exploded_player=None;
                        this.script_source = Some(source);
                        if this.editor_mode {this.story_sync_script(&player,cx);}
                        let initial=player.initial_view();
                        this.cinema = Some(player);
                        this.cinema_clock = web_time::Instant::now();
                        this.active_view = 0;
                        this.animate = [false; 3];
                        this.animation_enabled = [false; 3];
                        this.error = None;
                        this.script_editor_error = None;
                        this.script_editor_open = false;
                        this.script_editor = None;
                        if this.editor_mode {this.story_prime_view(initial,cx);}
                        else if this.renderer.is_none() && !this.busy {
                            this.cutaway_view=false;
                            for camera in &mut this.cameras {camera.slice=None;}
                            this.load(Model::All,cx);
                        }
                        this.prepare_views(cx);
                    }
                    Err(error) => {
                        let message = format!("{error:#}");
                        this.script_editor_error = Some(message.clone());
                        this.error = Some(format!("Cinema script: {message}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    pub(super) fn open_script_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.script_editor_was_paused = self.cinema.as_ref().is_none_or(|p| p.paused);
        if let Some(player) = &mut self.cinema {
            player.paused = true;
        }
        let mut source = self
            .script_source
            .clone()
            .unwrap_or_else(|| include_str!("../../../scripts/cinema-demo/timeline.js").into());
        self.script_edit_path = None;
        #[cfg(all(
            feature = "scripting",
            not(any(target_family = "wasm", target_os = "android"))
        ))]
        if let Some(entry) = &self.script_path {
            let timeline = entry
                .parent()
                .unwrap_or_else(|| std::path::Path::new("."))
                .join("timeline.js");
            let path = if timeline.is_file() {
                timeline
            } else {
                entry.clone()
            };
            match std::fs::read_to_string(&path) {
                Ok(text) => {
                    source = text;
                    self.script_edit_path = Some(path);
                }
                Err(error) => {
                    self.error = Some(format!("Cannot open script: {error}"));
                    cx.notify();
                    return;
                }
            }
        }
        let _ = &mut source;
        self.script_editor = Some(cx.new(|cx| {
            EditorState::new(window, cx)
                .language("javascript")
                .line_number(true)
                .folding(false)
                .soft_wrap(true)
                .default_value(source)
        }));
        self.script_editor_error = None;
        self.script_editor_open = true;
        crate::touch::set_scene_input_enabled(false);
        cx.notify();
    }
    fn cancel_script_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.blur(cx);
        self.script_editor_open = false;
        self.script_editor = None;
        if let Some(player) = &mut self.cinema {
            player.paused = self.script_editor_was_paused;
        }
        if self.script_editor_error.take().is_some() {
            self.error = None;
        }
        cx.notify();
    }
    fn run_script_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &self.script_editor else {
            return;
        };
        let source = editor.read(cx).value().to_string();
        window.blur(cx);
        self.script_editor_error = None;
        #[cfg(target_family = "wasm")]
        self.start_browser_demo(Some(source), cx);
        #[cfg(all(
            feature = "scripting",
            not(any(target_family = "wasm", target_os = "android"))
        ))]
        if let (Some(path), Some(entry)) = (self.script_edit_path.clone(), self.script_path.clone())
        {
            match std::fs::write(path, &source) {
                Ok(()) => self.start_script(&entry, window, cx),
                Err(error) => {
                    self.script_editor_error = Some(format!("Cannot save script: {error}"))
                }
            }
        }
        let _ = window;
        #[cfg(not(any(
            target_family = "wasm",
            all(feature = "scripting", not(target_os = "android"))
        )))]
        let _ = source;
        cx.notify();
    }
    pub(super) fn script_editor_overlay(&self, cx: &mut Context<Self>) -> Div {
        if !self.script_editor_open {
            return div();
        }
        let Some(editor) = &self.script_editor else {
            return div();
        };
        let note = self.script_edit_path.as_ref().map_or_else(
            || "Changes run in this tab. Replay uses your last successful edit.".to_owned(),
            |p| format!("Save to {}", p.display()),
        );
        div()
            .occlude()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .p_2()
            .bg(rgba(0x000000d9))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .size_full()
                    .gap_2()
                    .p_2()
                    .rounded_lg()
                    .border_1()
                    .border_color(rgb(0x38536b))
                    .bg(rgb(0x101d2e))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(div().w_full().text_sm().child("Edit cinema script"))
                            .child(
                                self.button(
                                    "script-run",
                                    if self.script_edit_path.is_some() {
                                        "Save and run"
                                    } else {
                                        "Run changes"
                                    },
                                    true,
                                )
                                .disabled(self.script_loading)
                                .on_click(cx.listener(
                                    |this, _, window, cx| this.run_script_edit(window, cx),
                                )),
                            )
                            .child(
                                self.button("script-cancel", "Cancel", false)
                                    .disabled(self.script_loading)
                                    .on_click(
                                        cx.listener(|this, _, window, cx| this.cancel_script_editor(window,cx)),
                                    ),
                            ),
                    )
                    .child(div().text_xs().text_color(rgb(0xa8bbcf)).child(note))
                    .when_some(self.script_editor_error.clone(), |panel, error| {
                        panel.child(
                            div()
                                .max_h(px(80.))
                                .overflow_hidden()
                                .text_sm()
                                .text_color(rgb(0xffb6ab))
                                .child(error),
                        )
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_h_0().h_full().w_full().overflow_hidden()
                            .font_family("Fira Mono").text_size(px(14.)).line_height(relative(1.4))
                            .text_color(rgb(0xd3e0ef)).bg(rgb(0x0b1422))
                            .child(Editor::new(editor)),
                    ),
            )
    }
}
