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

    fn restore_dialog(&mut self, ctx: &egui::Context) {
        let Some(Dialog::Restore(points)) = &self.dialog else { return };
        let (mut picked, mut close) = (None, false);
        let mut reveal: Option<PathBuf> = None;
        let modal = egui::Modal::new(Id::unique("restore")).frame(modal_frame()).show(ctx, |ui| {
            ui.set_width(540.0);
            ui.label(title("Restore a backup", 17.0));
            ui.add_space(4.0);
            ui.add(egui::Label::new(RichText::new("Each backup holds your config files as they were just before a save. The files you have now are backed up first.").color(pal().text2)).wrap());
            ui.add_space(12.0);
            egui::ScrollArea::vertical().max_height(320.0).auto_shrink([false, true]).show(ui, |ui| {
                for (i, point) in points.iter().enumerate() {
                    let names: Vec<String> = point.files.iter().map(|(p, _)| self.relative(p)).collect();
                    let files = match names.as_slice() {
                        [one] => one.clone(),
                        [first, rest @ ..] => format!("{first} and {}", plural(rest.len(), "more file")),
                        [] => String::new(),
                    };
                    ui.horizontal(|ui| {
                        ui.set_min_height(44.0);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.label(strong(point.when()).color(pal().fg));
                            ui.add(egui::Label::new(small(files)).truncate());
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if w::secondary(ui, true, "Restore…").on_hover_text(names.join("\n")).clicked() {
                                picked = Some(i);
                            }
                        });
                    });
                    ui.separator();
                }
            });
            ui.add_space(12.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if w::secondary(ui, true, "Cancel").clicked() {
                    close = true;
                }
                if w::secondary(ui, true, "Open backup folder").clicked()
                    && let Some(dir) = points.first().and_then(|p| p.files.first()).and_then(|(f, _)| f.parent())
                {
                    reveal = Some(dir.to_path_buf());
                }
            });
        });
        if modal.should_close() {
            close = true;
        }
        if let Some(dir) = reveal {
            self.actions.push(Action::Reveal(dir));
        } else if let Some(i) = picked {
            if let Some(Dialog::Restore(mut points)) = self.dialog.take() {
                self.ask_restore(points.swap_remove(i));
            }
        } else if close {
            self.dialog = None;
        }
    }

    fn argument_dialog(&mut self, ctx: &egui::Context) {
        let Some(Dialog::JavaArgument(arg)) = &self.dialog else { return };
        let arg = arg.clone();
        let (mut close, mut copied) = (false, false);
        let places = [
            ("CurseForge", "Settings › Minecraft › Java Settings › Additional Arguments"),
            ("Minecraft Launcher", "Installations › … next to the installation › Edit › More options › JVM arguments"),
            ("Modrinth App", "the instance's Settings › Java and memory › Java arguments"),
            ("ATLauncher", "Settings › Java/Minecraft › Java Parameters"),
            ("Other launchers", "the Java or JVM arguments of the instance or profile"),
        ];
        let modal = egui::Modal::new(Id::unique("java-argument")).frame(modal_frame()).show(ctx, |ui| {
            ui.set_width(540.0);
            ui.label(title("Add this to your launcher", 17.0));
            ui.add_space(4.0);
            ui.add(egui::Label::new(RichText::new("Paste it at the end of your launcher's Java arguments, after a space. Each time the game starts, the app sets every conflicting setting to its recommended value first.").color(pal().text2)).wrap());
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let mut shown = arg.as_str();
                let width = ui.available_width() - 72.0;
                ui.add(egui::TextEdit::singleline(&mut shown).font(egui::TextStyle::Monospace).margin(vec2(10.0, 7.0)).desired_width(width));
                if w::primary(ui, true, strong("Copy")).clicked() {
                    ctx.copy_text(arg.clone());
                    copied = true;
                }
            });
            ui.add_space(14.0);
            ui.label(caption("Where to paste it"));
            ui.add_space(2.0);
            egui::Grid::new("java-argument-places").num_columns(2).spacing(vec2(14.0, 6.0)).show(ui, |ui| {
                for (launcher, place) in places {
                    ui.label(strong(launcher).color(pal().fg));
                    ui.add(egui::Label::new(RichText::new(place).color(pal().text2)).wrap());
                    ui.end_row();
                }
            });
            ui.add_space(8.0);
            ui.add(egui::Label::new(small("Prism Launcher, PolyMC and MultiMC don't need this: open an instance's config folder and the switch sets it up there.")).wrap());
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                ui.add_space(ui.available_width() - 64.0);
                if w::secondary(ui, true, "Done").clicked() {
                    close = true;
                }
            });
        });
        if modal.should_close() {
            close = true;
        }
        if copied {
            self.note("Copied the Java argument.");
        }
        if close {
            self.dialog = None;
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
                    Then::Restore(_) => "Restore",
                    Then::Quit => "Quit",
                };
                (title.clone(), text.clone(), Some(label))
            }
            Dialog::Error { title, text } => (title.clone(), text.clone(), None),
            Dialog::Restore(_) => return self.restore_dialog(ctx),
            Dialog::JavaArgument(_) => return self.argument_dialog(ctx),
            Dialog::SavePreview(_) | Dialog::Compare(_) | Dialog::Wizard => return,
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
                    Then::Load(folder) => {
                        self.load_now(&folder);
                    }
                    Then::Save => self.save_now(),
                    Then::SaveWhileRunning => self.save_checked(),
                    Then::Restart(target) => self.restart_now(&target),
                    Then::Restore(point) => self.restore_now(point),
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
