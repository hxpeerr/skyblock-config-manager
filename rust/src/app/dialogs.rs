use super::*;

impl App {
    pub(super) fn edit_dialog(&mut self, ctx: &egui::Context) {
        let Some(edit) = &mut self.edit else { return };
        let s = &self.ws.settings[edit.uid];
        let (mut save, mut cancel) = (false, false);
        let modal = egui::Modal::new(Id::unique("edit-setting")).frame(modal_frame()).show(ctx, |ui| {
            ui.set_width(440.0);
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.add(egui::Label::new(title(format!("{} › {}", self.ws.mod_name(edit.uid), s.label), 17.0)).wrap());
            ui.label(RichText::new(format!("{}  ·  {}", s.key, type_name(&s.value))).size(12.5).color(pal().dim));
            ui.add_space(8.0);
            let field = ui.add(egui::TextEdit::singleline(&mut edit.text).margin(vec2(10.0, 7.0)).desired_width(f32::INFINITY));
            if edit.focus {
                field.request_focus();
                edit.focus = false;
            }
            if ui.input(|i| i.key_pressed(Key::Enter)) {
                save = true;
            }
            if !edit.error.is_empty() {
                ui.label(RichText::new(&edit.error).color(pal().bad));
            }
            ui.add_space(12.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if w::primary(ui, true, strong("Apply")).clicked() {
                    save = true;
                }
                if w::secondary(ui, true, "Cancel").clicked() {
                    cancel = true;
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(egui::Label::new(RichText::new("Saved to the file when you click Save changes.").size(12.5).color(pal().dim)).wrap());
                });
            });
        });
        if modal.should_close() || ctx.input(|i| i.key_pressed(Key::Escape)) {
            cancel = true;
        }
        if save {
            match parse_value(&edit.text, &s.value) {
                Ok(v) => {
                    let (uid, unchanged) = (edit.uid, scm::value::same(&v, &s.value));
                    self.edit = None;
                    if !unchanged {
                        self.apply(uid, v);
                    }
                }
                Err(e) => {
                    edit.error = e;
                    edit.focus = true;
                }
            }
        } else if cancel {
            self.edit = None;
        }
    }

    pub(super) fn dialogs(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &self.dialog else { return };
        let (heading, text, yes_label) = match dialog {
            Dialog::Confirm { title, text, then } => {
                let label = match then {
                    Then::Load(_) => "Discard changes",
                    Then::Save | Then::SaveWhileRunning => "Save anyway",
                    Then::Restart(_) => "Restart",
                    Then::Quit => "Quit",
                };
                (title.clone(), text.clone(), Some(label))
            }
            Dialog::Error { title, text } => (title.clone(), text.clone(), None),
        };
        let (mut yes, mut close) = (false, false);
        let modal = egui::Modal::new(Id::unique("dialog")).frame(modal_frame()).show(ctx, |ui| {
            ui.set_max_width(440.0);
            ui.label(title(&heading, 17.0));
            ui.add_space(4.0);
            ui.add(egui::Label::new(RichText::new(&text).color(pal().text2)).wrap());
            ui.add_space(16.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| match yes_label {
                Some(label) => {
                    if w::primary(ui, true, strong(label)).clicked() {
                        yes = true;
                    }
                    if w::secondary(ui, true, "Cancel").clicked() {
                        close = true;
                    }
                }
                None => {
                    if w::primary(ui, true, strong("OK")).clicked() {
                        close = true;
                    }
                }
            });
        });
        if modal.should_close() {
            close = true;
        }
        if yes {
            if let Some(Dialog::Confirm { then, .. }) = self.dialog.take() {
                match then {
                    Then::Load(folder) => self.load_now(&folder),
                    Then::Save => self.save_now(),
                    Then::SaveWhileRunning => self.save_checked(),
                    Then::Restart(target) => self.restart_now(&target),
                    Then::Quit => {
                        self.allow_close = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
            }
        } else if close {
            self.dialog = None;
        }
    }
}
