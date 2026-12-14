use super::*;

impl App {
    pub(super) fn overview(&mut self, ui: &mut egui::Ui) {
        let loaded = self.ws.folder.is_some();
        ui.label(caption("Config folder"));
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let restore = w::secondary(ui, loaded, "Restore…");
                if restore.on_hover_text("Put back config files from a backup the app made when saving.").clicked() {
                    self.actions.push(Action::OpenRestore);
                }
                let reload = w::secondary(ui, !self.path_text.trim().is_empty(), "Reload");
                if reload.on_hover_text("Read the config files again.").clicked() {
                    self.actions.push(Action::Load(self.path_text.clone()));
                }
                let browse = if loaded { w::secondary(ui, true, "Browse…") } else { w::primary(ui, true, strong("Browse…")) };
                if browse.clicked() {
                    self.actions.push(Action::Browse);
                }
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut self.path_text)
                        .hint_text(RichText::new("Paste the path to your Minecraft config folder").color(pal().dim))
                        .margin(vec2(10.0, 6.0))
                        .desired_width(ui.available_width()),
                );
                if edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    self.actions.push(Action::Load(self.path_text.clone()));
                }
            });
        });
        ui.add_space(18.0);

        egui::Panel::bottom("activity")
            .resizable(true)
            .default_size(140.0)
            .size_range(84.0..=480.0)
            .frame(egui::Frame::new().inner_margin(Margin { top: 14, ..Default::default() }))
            .show(ui, |ui| {
                ui.label(caption("Activity"));
                egui::ScrollArea::vertical().stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    for line in &self.activity {
                        let (time, text) = line.split_once("  ").unwrap_or(("", line.as_str()));
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 12.0;
                            ui.label(RichText::new(time).monospace().size(12.0).color(pal().dim));
                            ui.add(egui::Label::new(RichText::new(text).size(13.0).color(pal().muted)).wrap());
                        });
                    }
                });
            });

        let names: Vec<String> = self.ws.set.mods.keys().cloned()
            .chain(self.ws.mods.values().filter(|m| m.auto).map(|m| m.name.clone()))
            .filter(|n| self.ws.mods.get(n).is_some_and(|m| m.loaded() || m.installed.is_some() || !m.errors.is_empty()))
            .collect();
        ui.horizontal(|ui| {
            ui.label(caption("Mods"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let hint = format!("Looks on Modrinth and CurseForge for newer Fabric {} builds of the mods in your mods folder.", self.ws.game_version);
                if w::secondary(ui, loaded && !self.checking, "Check for mod updates").on_hover_text(hint).clicked() {
                    self.actions.push(Action::CheckUpdates);
                }
                if self.checking {
                    ui.add(egui::Spinner::new().size(14.0).color(pal().muted));
                }
            });
        });
        if names.is_empty() {
            let (head, text) = if loaded {
                ("No supported mods found", "None of the supported mods are in this config folder or the mods folder next to it.")
            } else {
                ("No folder loaded", "Choose your config folder above to see your mods.")
            };
            w::empty_state(ui, head, text);
            return;
        }
        self.mods_table(ui, &names);
    }

    pub(super) fn mods_table(&self, ui: &mut egui::Ui, names: &[String]) {
        let folder = self.ws.folder.clone().unwrap_or_default();
        let pad = 6.0;
        let latest_title = format!("Latest for {}", self.ws.game_version);
        ui.spacing_mut().item_spacing = vec2(2.0 * pad, 0.0);
        TableBuilder::new(ui)
            .id_salt("overview")
            .striped(false)
            .vscroll(true)
            .auto_shrink([false, true])
            .min_scrolled_height(80.0)
            .max_scroll_height(f32::INFINITY)
            .cell_layout(Layout::left_to_right(Align::Center))
            .column(Column::remainder().at_least(200.0).clip(true))
            .column(Column::exact(84.0))
            .column(Column::exact(116.0).clip(true))
            .column(Column::exact(168.0).clip(true))
            .header(30.0, |mut h| {
                for t in ["Mod", "Conflicts", "Installed", latest_title.as_str()] {
                    h.col(|ui| head_cell(ui, t, pad));
                }
            })
            .body(|body| {
                body.rows(50.0, names.len(), |mut row| {
                    let name = &names[row.index()];
                    let m = self.ws.mods.get(name);
                    let loaded = m.is_some_and(|m| m.loaded());
                    let auto = m.is_some_and(|m| m.auto);
                    let (detail, detail_color) = match m {
                        Some(m) if m.loaded() => {
                            let first = &self.ws.files[m.files[0]].path;
                            let mut rel = first.strip_prefix(&folder).unwrap_or(first).to_string_lossy().replace('\\', "/");
                            if m.files.len() > 1 {
                                rel = format!("{rel} +{} more", m.files.len() - 1);
                            }
                            let mut parts = vec![rel, plural(m.settings.len(), "setting")];
                            if m.auto {
                                parts.push("not compared".into());
                            }
                            (parts.join("  ·  "), pal().dim)
                        }
                        Some(m) if !m.errors.is_empty() => (format!("Couldn't read {}", m.errors[0]), pal().bad),
                        _ => ("No config file found".into(), pal().dim),
                    };
                    row.col(|ui| {
                        row_line(ui, pad);
                        let rect = ui.max_rect();
                        let resp = ui.allocate_rect(rect, Sense::hover());
                        let top = truncated(ui, name, FontId::new(14.0, bold()), if loaded { pal().fg } else { pal().muted }, rect.width());
                        let bottom = truncated(ui, &detail, FontId::proportional(12.0), detail_color, rect.width());
                        let top_h = top.size().y;
                        let y = rect.center().y - (top_h + 2.0 + bottom.size().y) / 2.0;
                        ui.painter().galley(pos2(rect.left(), y), top, pal().fg);
                        ui.painter().galley(pos2(rect.left(), y + top_h + 2.0), bottom, detail_color);
                        if auto {
                            resp.on_hover_text("Found on its own. Its settings are on the Unique tab and aren't compared with other mods.");
                        }
                    });
                    row.col(|ui| {
                        row_line(ui, pad);
                        count_cell(ui, loaded.then(|| self.ws.mods.get_index_of(name).and_then(|i| self.counts.by_mod.get(i)).copied().unwrap_or(0)));
                    });
                    row.col(|ui| {
                        row_line(ui, pad);
                        match m.and_then(|m| m.installed.clone()) {
                            Some(v) => ui.add(egui::Label::new(RichText::new(v).color(pal().fg)).truncate()),
                            None => ui.label(RichText::new("not installed").color(pal().dim)),
                        };
                    });
                    row.col(|ui| {
                        row_line(ui, pad);
                        let (text, color) = match m.and_then(|m| m.latest.clone()) {
                            None => ("—".to_string(), pal().dim),
                            Some((t, State::New)) => (t, pal().warn),
                            Some((t, State::Ok | State::Info)) => (t, pal().muted),
                            Some((t, State::Failed)) => (t, pal().bad),
                            Some((t, State::Missing)) => (t, pal().dim),
                        };
                        ui.add(egui::Label::new(RichText::new(text).color(color)).truncate());
                    });
                });
            });
    }
}
