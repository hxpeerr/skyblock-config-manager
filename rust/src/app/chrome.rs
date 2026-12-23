use super::*;

impl App {
    pub(super) fn page(&self) -> (&'static str, String) {
        match self.tab {
            Tab::Overview => {
                let sub = if self.ws.folder.is_some() {
                    let found = self.ws.mods.values().filter(|m| m.loaded()).count();
                    format!("{} · {} · Minecraft {}", plural(found, "mod"), plural(self.ws.settings.len(), "setting"), self.ws.game_version)
                } else {
                    "Choose your Minecraft config folder to begin.".into()
                };
                ("Overview", sub)
            }
            Tab::Priorities => ("Priorities", "Pick the mod that keeps each shared feature switched on.".into()),
            Tab::Shared => ("Shared settings", "Settings for features that more than one of your mods has.".into()),
            Tab::Unique => ("Unique settings", "Settings that only one of your mods has.".into()),
            Tab::AppUpdates => ("App updates", format!("You have version {}.", scm::VERSION)),
        }
    }

    pub(super) fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(title("Skyblock", 14.0));
                ui.label(small("Config Manager"));
            });
        });
        ui.add_space(24.0);
        let (shared_bad, unique_bad) = self.total_conflicts();
        let count = |n: usize| (n > 0).then(|| (n.to_string(), pal().bad));
        let newer = self.release.as_ref().is_some_and(|r| r.is_newer_than(scm::VERSION));
        let app_badge = if self.installed.is_some() {
            Some(("Restart".to_string(), pal().accent_fg))
        } else if newer {
            Some(("New".to_string(), pal().warn))
        } else {
            None
        };
        let items = [
            (Tab::Overview, Icon::Grid, "Overview", None),
            (Tab::Priorities, Icon::Sliders, "Priorities", count(shared_bad)),
            (Tab::Shared, Icon::Shared, "Shared", None),
            (Tab::Unique, Icon::Unique, "Unique", count(unique_bad)),
            (Tab::AppUpdates, Icon::Download, "App updates", app_badge),
        ];
        ui.spacing_mut().item_spacing.y = 2.0;
        for (tab, icon, label, badge) in items {
            let hint = badge.as_ref().map(|_| match tab {
                Tab::Priorities => format!("{} in shared settings", plural(shared_bad, "conflict")),
                Tab::Unique => format!("{} in unique settings", plural(unique_bad, "conflict")),
                _ if self.installed.is_some() => "Restart the app to use the new version.".to_string(),
                _ => "A new version of the app is available.".to_string(),
            });
            let mut resp = w::nav_item(ui, icon, label, self.tab == tab, badge);
            if let Some(hint) = hint {
                resp = resp.on_hover_text(hint);
            }
            if resp.clicked() {
                self.tab = tab;
                if tab == Tab::AppUpdates && !self.checked_app {
                    self.actions.push(Action::CheckApp);
                }
            }
        }
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            let mut dark = crate::theme::is_dark();
            let switch = w::theme_switch(ui, &mut dark).on_hover_text("Switch between the light and dark look. The app remembers your pick.");
            if switch.changed() {
                self.set_dark(dark);
            }
            ui.add_space(12.0);
            let mut picked = self.ws.game_version.clone();
            egui::ComboBox::from_id_salt("mc-version")
                .selected_text(RichText::new(&picked).color(pal().fg))
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    for v in &self.ws.set.game_versions {
                        ui.selectable_value(&mut picked, v.clone(), v);
                    }
                })
                .response
                .on_hover_text("Setting names and mod update checks follow this version.");
            if picked != self.ws.game_version {
                self.actions.push(Action::SetVersion(picked));
            }
            ui.label(caption("Minecraft version"));
        });
    }

    pub(super) fn header(&mut self, ui: &mut egui::Ui) {
        let (heading, sub) = self.page();
        let n = self.ws.changed.len();
        let (shared_bad, unique_bad) = self.total_conflicts();
        let bad = shared_bad + unique_bad;
        let shortcut = ui.ctx().format_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, Key::S));
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let save = if n > 0 { w::primary(ui, true, strong("Save changes")) } else { w::secondary(ui, false, "Save changes") };
                if save.on_hover_text(shortcut).clicked() {
                    self.actions.push(Action::Save);
                }
                let resolve = if n == 0 && bad > 0 && self.tab != Tab::AppUpdates {
                    w::primary(ui, true, strong("Resolve conflicts"))
                } else {
                    w::secondary(ui, bad > 0, "Resolve conflicts")
                };
                if resolve.on_hover_text("Set every conflicting setting to its recommended value.").clicked() {
                    self.actions.push(Action::Resolve(None));
                }
                ui.add_space(4.0);
                let key = |k: Key| ui.ctx().format_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, k));
                let (undo_key, redo_key) = (key(Key::Z), key(Key::Y));
                if w::icon_button(ui, Icon::Redo, !self.history.redo.is_empty(), "Redo").on_hover_text(format!("Redo ({redo_key})")).clicked() {
                    self.actions.push(Action::Redo);
                }
                if w::icon_button(ui, Icon::Undo, !self.history.undo.is_empty(), "Undo").on_hover_text(format!("Undo ({undo_key})")).clicked() {
                    self.actions.push(Action::Undo);
                }
                if w::icon_button(ui, Icon::Grid, !self.history.undo.is_empty(), "History").on_hover_text("See every change you made and go back to an earlier state.").clicked() {
                    self.actions.push(Action::OpenHistory);
                }
                ui.add_space(16.0);
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 3.0;
                        ui.add(egui::Label::new(title(heading, 22.0)).truncate());
                        ui.add(egui::Label::new(muted(sub)).truncate());
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if w::secondary(ui, self.ws.folder.is_some(), "Report").on_hover_text("Write a Markdown report of this folder.").clicked() {
                            self.actions.push(Action::ExportReport);
                        }
                        if w::secondary(ui, self.ws.folder.is_some(), "Compare").on_hover_text("Compare this folder with another config folder.").clicked() {
                            self.actions.push(Action::Compare);
                        }
                    });
                });
            });
        });
    }

    pub(super) fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.set_min_height(20.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let n = self.ws.changed.len();
                if n > 0 {
                    ui.label(RichText::new(plural(n, "unsaved change")).size(13.0).color(pal().accent_fg));
                }
                if self.checking || self.checking_app || self.fetching_features || self.download.is_some() {
                    ui.add(egui::Spinner::new().size(13.0).color(pal().muted));
                }
                if !self.stale.is_empty() {
                    let n = self.stale.len();
                    if w::secondary(ui, true, strong(format!("Reload {}", plural(n, "changed file"))))
                        .on_hover_text("These files changed on disk since they were loaded.")
                        .clicked()
                    {
                        self.actions.push(Action::ReloadStale);
                    }
                }
                if let Some(folder) = self.backups.clone()
                    && w::secondary(ui, true, "Backups").on_hover_text("Open the folder that holds the .bak_* files.").clicked()
                {
                    self.actions.push(Action::Reveal(folder));
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(egui::Label::new(muted(&self.status).size(13.0)).truncate());
                });
            });
        });
    }
}
