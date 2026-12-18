use super::*;

fn short_path(path: &Path, home: Option<&Path>) -> String {
    let sep = std::path::MAIN_SEPARATOR_STR;
    let names: Vec<_> = path.components().filter_map(|c| match c {
        std::path::Component::Normal(n) => Some(n.to_string_lossy()),
        _ => None,
    }).collect();
    match home.and_then(|h| path.strip_prefix(h).ok()) {
        Some(rel) if rel.components().count() <= 3 => format!("~{sep}{}", rel.display()),
        None if names.len() <= 3 => path.display().to_string(),
        _ => format!("…{sep}{}", names[names.len().saturating_sub(3)..].join(sep)),
    }
}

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
                let pick = w::icon_button(ui, Icon::Chevron, true, "Recent folders and launcher instances");
                if pick.clicked() {
                    self.actions.push(Action::FindFolders);
                }
                let pick = pick.on_hover_text("Open a recent folder or an instance from your launcher.");
                egui::Popup::menu(&pick)
                    .align(egui::RectAlign::BOTTOM_END)
                    .gap(4.0)
                    .width(440.0)
                    .show(|ui| self.folder_menu(ui));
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
        ui.add_space(6.0);
        const LABEL: &str = "Apply my picks whenever the game starts";
        const WHY: &str = "Optional. Saving in the app already fixes your config files, but mods switch new features on when they update, so duplicates come back over time.";
        if let Some(hook) = self.hook.clone() {
            let mut on = hook.on;
            let hint = format!("{WHY} With this on, {} runs the app without a window before it starts this instance, and every conflicting setting is set to your pick again. It adds a pre-launch command to the instance. Turn this off before you move or delete the app.", hook.launcher);
            if w::toggle(ui, &mut on, LABEL).on_hover_text(hint).changed() {
                self.actions.push(Action::SetHook(on));
            }
            if let Some(at) = &hook.other_copy {
                self.other_copy(ui, at, &format!("{} can't start the game", hook.launcher), Action::HookThisCopy);
            }
        }
        if self.hook.is_none() || self.agent.on {
            ui.horizontal(|ui| {
                let mut on = self.agent.on;
                let label = if self.hook.is_some() { "Apply my picks in other launchers too" } else { LABEL };
                let hint = format!("{WHY} With this on, the app runs without a window each time the game starts and sets every conflicting setting to your pick again. It works with any launcher: you paste one Java argument into it once.");
                if w::toggle(ui, &mut on, label).on_hover_text(hint).changed() {
                    self.actions.push(Action::SetAgent(on));
                }
                if self.agent.on {
                    ui.add_space(8.0);
                    if w::secondary(ui, true, "Java argument…").on_hover_text("Show the argument to paste into your launcher.").clicked() {
                        self.actions.push(Action::ShowArgument);
                    }
                }
            });
            if let Some(at) = self.agent.other_copy.clone() {
                self.other_copy(ui, &at, "the game starts without your picks", Action::AgentThisCopy);
            }
        }
        ui.add_space(18.0);

        let room = (ui.available_height() - 160.0).clamp(84.0, 480.0);
        egui::Panel::bottom("activity")
            .resizable(true)
            .default_size(140.0)
            .size_range(84.0..=room)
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
        if let Some(name) = self.mods_table(ui, &names) {
            self.actions.push(Action::RequestSupport(name));
        }
    }

    fn other_copy(&mut self, ui: &mut egui::Ui, exe: &Path, missing: &str, action: Action) {
        let folder = short_path(exe.parent().unwrap_or(exe), prefs::home().as_deref());
        let text = if exe.is_file() {
            format!("This runs the copy of the app in {folder}, which applies its own picks instead of these.")
        } else {
            format!("This runs a copy of the app that's no longer in {folder}, so {missing}.")
        };
        ui.horizontal(|ui| {
            ui.add_space(39.0);
            ui.label(RichText::new(text).size(13.0).color(pal().warn)).on_hover_text(exe.display().to_string());
            ui.add_space(8.0);
            if w::secondary(ui, true, "Use this copy").on_hover_text("Run this copy of the app instead, so the game starts with the picks you make here.").clicked() {
                self.actions.push(action);
            }
        });
    }

    fn folder_menu(&mut self, ui: &mut egui::Ui) {
        ui.set_min_width(320.0);
        let Some(folders) = &self.folders else {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(14.0).color(pal().muted));
                ui.label(muted("Looking for launcher instances…"));
            });
            return;
        };
        let current = path_key(&self.path_text);
        let home = prefs::home();
        let now = now_secs();
        let mut picked = None;
        let mut any = false;
        for (head, list) in [("Recent", &folders.recent), ("Launcher instances", &folders.found)] {
            let shown: Vec<_> = list.iter().filter(|i| path_key(&i.config.to_string_lossy()) != current).collect();
            if shown.is_empty() {
                continue;
            }
            if any {
                ui.add_space(6.0);
            }
            any = true;
            ui.horizontal(|ui| {
                ui.add_space(10.0);
                ui.label(caption(head));
            });
            for i in shown {
                let path = i.config.to_string_lossy();
                let place = if i.launcher.is_empty() { short_path(&i.config, home.as_deref()) } else { i.launcher.to_string() };
                let detail = if i.played > 0 { format!("{place}  ·  played {}", ago(i.played, now)) } else { place };
                if w::menu_entry(ui, &i.name, &detail).on_hover_text(path.as_ref()).clicked() {
                    picked = Some(path.into_owned());
                    ui.close();
                }
            }
        }
        if !any {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.add_space(10.0);
                ui.label(muted("No other config folders with supported mods were found. Use Browse… to choose one."));
            });
            ui.add_space(4.0);
        }
        if let Some(p) = picked {
            self.actions.push(Action::Load(p));
        }
    }

    pub(super) fn mods_table(&self, ui: &mut egui::Ui, names: &[String]) -> Option<String> {
        let mut request = None;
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
                    let missing = m.is_some_and(|m| m.missing);
                    let (detail, detail_color) = match m {
                        Some(m) if m.loaded() => {
                            let first = &self.ws.files[m.files[0]].path;
                            let mut rel = first.strip_prefix(&folder).unwrap_or(first).to_string_lossy().replace('\\', "/");
                            if m.files.len() > 1 {
                                rel = format!("{rel} +{} more", m.files.len() - 1);
                            }
                            let mut parts = vec![rel, plural(m.settings.len(), "setting")];
                            if m.auto || m.missing {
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
                        let top = w::truncated(ui, name, FontId::new(14.0, bold()), if loaded { pal().fg } else { pal().muted }, rect.width());
                        let bottom = w::truncated(ui, &detail, FontId::proportional(12.0), detail_color, rect.width());
                        let top_h = top.size().y;
                        let y = rect.center().y - (top_h + 2.0 + bottom.size().y) / 2.0;
                        ui.painter().galley(pos2(rect.left(), y), top, pal().fg);
                        ui.painter().galley(pos2(rect.left(), y + top_h + 2.0), bottom, detail_color);
                        if auto {
                            resp.on_hover_text("Found on its own. Its settings are on the Unique tab and aren't compared with other mods.");
                        } else if missing && loaded {
                            resp.on_hover_text("The mods folder doesn't have this mod, or it's turned off there, so the game doesn't use these settings. They're on the Unique tab and aren't compared with other mods.");
                        }
                    });
                    row.col(|ui| {
                        row_line(ui, pad);
                        if auto && loaded {
                            let hint = format!("Ask for {name} to be compared with your other mods. Opens a new GitHub issue in your browser with its name, id, version and config file names filled in. Nothing is sent until you submit it.");
                            if ui.link("Request").on_hover_text(hint).clicked() {
                                request = Some(name.clone());
                            }
                        } else {
                            count_cell(ui, loaded.then(|| self.ws.mods.get_index_of(name).and_then(|i| self.counts.by_mod.get(i)).copied().unwrap_or(0)));
                        }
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
        request
    }
}
