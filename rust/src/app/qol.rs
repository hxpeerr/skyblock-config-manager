use super::*;

impl App {
    /// Puts back the search text, group and filter each settings page had last time.
    pub(super) fn restore_views(&mut self) {
        for (kind, view) in [("shared", &mut self.shared), ("unique", &mut self.unique)] {
            let (query, group, show) = prefs::view(&self.prefs, kind);
            view.query = query;
            view.group = if group.is_empty() { ALL.into() } else { group };
            view.show = Show::from_key(&show);
            view.built = None;
        }
    }

    pub(super) fn save_views(&mut self, ctx: &egui::Context) {
        let mut changed = false;
        for (kind, view) in [("shared", &self.shared), ("unique", &self.unique)] {
            let (old_q, old_g, old_s) = prefs::view(&self.prefs, kind);
            let old = (
                old_q,
                if old_g.is_empty() { ALL.to_string() } else { old_g },
                Show::from_key(&old_s).key().to_string(),
            );
            let now = (view.query.clone(), view.group.clone(), view.show.key().to_string());
            if old != now {
                prefs::set_view(&mut self.prefs, kind, &view.query, &view.group, view.show.key());
                changed = true;
            }
        }
        if changed {
            self.views_dirty = true;
        }
        if self.views_dirty {
            let wait = std::time::Duration::from_secs(1);
            let elapsed = self.views_at.elapsed();
            if elapsed >= wait {
                self.flush_views();
            } else {
                ctx.request_repaint_after(wait - elapsed);
            }
        }
    }

    /// Writes the view state out now, so a search typed in the last second isn't lost on quit.
    pub(super) fn flush_views(&mut self) {
        if !self.views_dirty {
            return;
        }
        self.views_dirty = false;
        self.views_at = Instant::now();
        self.save_prefs();
    }

    /// Shows every file that will be written, how many settings change and where its backup goes.
    pub(super) fn save_preview(&mut self) {
        let folder = self.ws.folder.clone().unwrap_or_default();
        let lines: Vec<SaveLine> = self
            .ws
            .changed_per_file()
            .into_iter()
            .map(|(f, changes)| {
                let cf = &self.ws.files[f];
                let name = cf.path.strip_prefix(&folder).unwrap_or(&cf.path).to_string_lossy().replace('\\', "/");
                let backup = format!("{name}.bak_*");
                SaveLine { name, changes, backup }
            })
            .collect();
        if lines.is_empty() {
            return self.say("Nothing to save.");
        }
        self.dialog = Some(Dialog::SavePreview(lines));
    }

    /// Remembers the window size once it settles, so the next launch opens the same size.
    pub(super) fn track_window(&mut self, ctx: &egui::Context) {
        let (size, maxed, minimized, dragging) = ctx.input(|i| {
            let vp = i.viewport();
            let size = vp.inner_rect.map(|r| r.size()).unwrap_or_default();
            (size, vp.maximized == Some(true), vp.minimized == Some(true), i.pointer.any_down())
        });
        if maxed || minimized || dragging || size.x < 1.0 || size.y < 1.0 {
            return;
        }
        let rounded = (size.x.round(), size.y.round());
        if rounded == (self.window.0.round(), self.window.1.round()) {
            return;
        }
        self.window = rounded;
        prefs::set_window_size(&mut self.prefs, rounded.0, rounded.1);
        self.save_prefs();
    }

    /// Files that changed on disk since they were loaded, so the user can reload instead of hitting an error at save time.
    pub(super) fn check_stale(&mut self) {
        if self.stale_at.elapsed() < std::time::Duration::from_secs(1) {
            return;
        }
        self.stale_at = Instant::now();
        if self.ws.folder.is_none() {
            self.stale.clear();
            return;
        }
        self.stale = (0..self.ws.files.len())
            .filter(|&f| {
                let cf = &self.ws.files[f];
                cf.stamp.is_some_and(|st| scm::fsutil::stamp(&cf.path).map(|now| now != st).unwrap_or(false))
            })
            .collect();
    }

    pub(super) fn reload_stale(&mut self) {
        let Some(folder) = self.ws.folder.clone() else { return };
        if !self.ws.changed.is_empty() {
            self.dialog = Some(Dialog::Confirm {
                title: "Unsaved changes".into(),
                text: "Reloading discards your unsaved changes. Continue?".into(),
                then: Then::Load(folder.to_string_lossy().into_owned()),
            });
            return;
        }
        if self.load_now(&folder.to_string_lossy()) {
            self.note("Reloaded the files that changed on disk.");
        }
    }

    pub(super) fn toggle_ignore(&mut self, uid: usize) {
        let s = &self.ws.settings[uid];
        let id = prefs::ignore_id(&self.ws.mods[s.m].name, &s.key);
        let now_ignored = !self.ignored.contains(&id);
        if now_ignored {
            self.ignored.insert(id);
        } else {
            self.ignored.remove(&id);
        }
        if let Some(folder) = self.ws.folder.clone() {
            prefs::set_ignored(&mut self.prefs, &folder, &self.ignored);
            self.save_prefs();
        }
        let ids = self.ignored.clone();
        self.ws.set_ignored(&ids);
        self.changed();
        let label = self.ws.settings[uid].label.clone();
        self.note(&format!("{label} is {} a conflict.", if now_ignored { "no longer" } else { "counted as" }));
    }

    pub(super) fn bulk_set(&mut self, kind: Kind, on: bool) {
        let rows: Vec<usize> = self.view(kind).rows.clone();
        let mut batch = Vec::new();
        for u in rows {
            let s = &self.ws.settings[u];
            if s.locked || !s.value.is_boolean() || s.value == Value::Bool(on) {
                continue;
            }
            let old = s.value.clone();
            if self.ws.set_value(u, Value::Bool(on)).is_ok() {
                batch.push((u, old, Value::Bool(on)));
            }
        }
        let n = batch.len();
        if n == 0 {
            return self.say("Nothing to change in these rows.");
        }
        self.record(batch);
        self.changed();
        self.note(&format!("Set {} to {}. Save to keep them.", plural(n, "setting"), if on { "on" } else { "off" }));
    }

    pub(super) fn bulk_revert(&mut self, kind: Kind) {
        let rows: Vec<usize> = self.view(kind).rows.clone();
        let mut batch = Vec::new();
        for u in rows {
            if let Some(orig) = self.ws.changed.get(&u).cloned() {
                let now = self.ws.settings[u].value.clone();
                if self.ws.set_value(u, orig.clone()).is_ok() {
                    batch.push((u, now, orig));
                }
            }
        }
        let n = batch.len();
        if n == 0 {
            return self.say("Nothing to revert in these rows.");
        }
        self.record(batch);
        self.changed();
        self.note(&format!("Put back {} they had when loaded.", plural(n, "setting")));
    }

    pub(super) fn jump_history(&mut self, at: usize) {
        if at >= self.history.undo.len() {
            return;
        }
        let mut n = 0usize;
        for batch in self.history.undo.drain(at..).rev() {
            n += batch.len();
            for (uid, before, _) in batch.into_iter().rev() {
                let _ = self.ws.set_value(uid, before);
            }
        }
        self.history.redo.clear();
        self.changed();
        self.note(&format!("Went back past {}.", plural(n, "change")));
    }

    pub(super) fn open_compare(&mut self) {
        let start = self.ws.folder.clone().unwrap_or_else(|| prefs::home().unwrap_or_default());
        let Some(other) = rfd::FileDialog::new().set_title("Compare with another config folder").set_directory(start).pick_folder() else { return };
        self.actions.push(Action::CompareWith(other));
    }

    pub(super) fn compare_with(&mut self, other: PathBuf) {
        let set = Arc::clone(&self.ws.set);
        let version = instance::game_version(&other)
            .map(|(v, _)| set.closest_version(&v).to_string())
            .unwrap_or_else(|| self.ws.game_version.clone());
        let (there_priority, there_overrides, there_fallbacks) = prefs::folder_picks(&self.prefs, &other).unwrap_or_default();
        let mut there = Workspace::new(set, there_priority, there_overrides, &version);
        there.set_fallbacks(there_fallbacks);
        if let Err(e) = there.load(&other) {
            self.dialog = Some(Dialog::Error { title: "Can't compare".into(), text: e });
            return;
        }
        let there_folder = there.folder.clone().unwrap_or_else(|| other.clone());
        let there_ignored = prefs::ignored(&self.prefs, &there_folder);
        there.set_ignored(&there_ignored);
        let mine = self.ws.picks();
        let there_picks = there.picks();
        let mut picks = Vec::new();
        let mut areas: Vec<&String> = mine.0.keys().chain(there_picks.0.keys()).collect();
        areas.sort();
        areas.dedup();
        for area in areas {
            let a = mine.0.get(area).cloned().unwrap_or_default();
            let b = there_picks.0.get(area).cloned().unwrap_or_default();
            if a != b {
                picks.push((area.clone(), if a.is_empty() { "—".into() } else { a }, if b.is_empty() { "—".into() } else { b }));
            }
        }
        let here_mods: HashSet<&str> = self.ws.mods.values().filter(|m| m.loaded()).map(|m| m.name.as_str()).collect();
        let there_mods: HashSet<&str> = there.mods.values().filter(|m| m.loaded()).map(|m| m.name.as_str()).collect();
        let data = Compare {
            other: there_folder,
            picks,
            only_here: here_mods.difference(&there_mods).count(),
            only_there: there_mods.difference(&here_mods).count(),
            conflicts_here: self.ws.conflicts().shared + self.ws.conflicts().unique,
            conflicts_there: there.conflicts().shared + there.conflicts().unique,
        };
        self.dialog = Some(Dialog::Compare(Box::new(data)));
    }

    pub(super) fn export_report(&mut self) {
        let Some(folder) = self.ws.folder.clone() else {
            return self.say("Load a config folder first.");
        };
        let name = format!("skyblock-config-manager-report-{}.md", chrono::Local::now().format("%Y%m%d-%H%M"));
        let Some(path) = rfd::FileDialog::new().set_title("Save the report").set_file_name(&name).add_filter("Markdown", &["md"]).save_file() else { return };
        let text = self.report(&folder);
        match scm::fsutil::atomic_write(&path, &text) {
            Ok(()) => self.note(&format!("Wrote the report to {}.", path.display())),
            Err(e) => self.dialog = Some(Dialog::Error { title: "Couldn't write the report".into(), text: e.to_string() }),
        }
    }

    fn report(&self, folder: &Path) -> String {
        let cell = |text: &str| {
            let clean = text.replace('`', "'").replace(['\r', '\n'], " ").replace('|', "\\|");
            if clean.is_empty() { "—".to_string() } else { format!("`{clean}`") }
        };
        let counts = self.ws.conflicts();
        let mut out = String::new();
        out.push_str(&format!("# {} {}\n\n", APP_TITLE, scm::VERSION));
        out.push_str(&format!("- Config folder: {}\n", cell(&folder.display().to_string())));
        out.push_str(&format!("- Minecraft version: {}\n", cell(&self.ws.game_version)));
        out.push_str(&format!("- Mod list: {}\n", cell(&self.ws.set.describe())));
        out.push_str(&format!("- Mods loaded: {}\n", self.ws.mods.values().filter(|m| m.loaded()).count()));
        out.push_str(&format!("- Settings: {}\n", self.ws.settings.len()));
        out.push_str(&format!("- Conflicts: {} shared, {} unique\n", counts.shared, counts.unique));
        out.push_str(&format!("- Unsaved changes: {}\n\n", self.ws.changed.len()));
        out.push_str("## Mods\n\n| Mod | Settings | State |\n|---|---|---|\n");
        let mut mods: Vec<&ModInfo> = self.ws.mods.values().collect();
        mods.sort_by(|a, b| a.name.cmp(&b.name));
        for m in mods {
            let state = if !m.loaded() {
                "not found"
            } else if m.missing {
                "not compared"
            } else if m.auto {
                "found on its own"
            } else {
                "loaded"
            };
            out.push_str(&format!("| {} | {} | {state} |\n", cell(&m.name), m.settings.len()));
        }
        out.push_str("\n## Picks\n\n| Area | Mod |\n|---|---|\n");
        let (priority, overrides, _) = self.ws.picks();
        let mut areas: Vec<(&String, &String)> = priority.iter().collect();
        areas.sort();
        for (area, m) in areas {
            out.push_str(&format!("| {} | {} |\n", cell(area), cell(m)));
        }
        if !overrides.is_empty() {
            out.push_str("\n## Feature overrides\n\n| Feature | Choice |\n|---|---|\n");
            let mut keys: Vec<(&String, &String)> = overrides.iter().collect();
            keys.sort();
            for (k, v) in keys {
                out.push_str(&format!("| {} | {} |\n", cell(k), cell(v)));
            }
        }
        out
    }

    pub(super) fn reveal(path: &Path) {
        let target = if path.is_dir() { path.to_path_buf() } else { path.parent().map(Path::to_path_buf).unwrap_or_else(|| path.to_path_buf()) };
        #[cfg(windows)]
        let mut cmd = {
            let mut c = std::process::Command::new("explorer");
            c.arg(target);
            c
        };
        #[cfg(target_os = "macos")]
        let mut cmd = {
            let mut c = std::process::Command::new("open");
            c.arg(target);
            c
        };
        #[cfg(all(unix, not(target_os = "macos")))]
        let mut cmd = {
            let mut c = std::process::Command::new("xdg-open");
            c.arg(target);
            c
        };
        let _ = cmd.spawn();
    }

    pub(super) fn save_preview_dialog(&mut self, ctx: &egui::Context) {
        let Some(Dialog::SavePreview(lines)) = &self.dialog else { return };
        let (mut yes, mut close) = (false, false);
        let modal = egui::Modal::new(Id::unique("save-preview")).frame(modal_frame()).show(ctx, |ui| {
            ui.set_width(520.0);
            ui.label(title("Save these changes", 17.0));
            ui.add_space(4.0);
            ui.add(egui::Label::new(RichText::new("Each file is backed up first, next to the original.").color(pal().text2)).wrap());
            ui.add_space(12.0);
            egui::Grid::new("save-preview-grid").num_columns(3).spacing(vec2(16.0, 6.0)).show(ui, |ui| {
                for line in lines.iter() {
                    ui.add(egui::Label::new(strong(&line.name)).truncate());
                    ui.label(RichText::new(plural(line.changes, "setting")).color(pal().text2));
                    ui.add(egui::Label::new(small(&line.backup)).truncate());
                    ui.end_row();
                }
            });
            ui.add_space(16.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if w::primary(ui, true, strong("Save")).clicked() {
                    yes = true;
                }
                if w::secondary(ui, true, "Cancel").clicked() {
                    close = true;
                }
            });
        });
        if modal.should_close() {
            close = true;
        }
        if yes {
            self.dialog = None;
            self.save_checked();
        } else if close {
            self.dialog = None;
        }
    }

    pub(super) fn compare_dialog(&mut self, ctx: &egui::Context) {
        let Some(Dialog::Compare(data)) = &self.dialog else { return };
        let data = &**data;
        let mut close = false;
        let modal = egui::Modal::new(Id::unique("compare")).frame(modal_frame()).show(ctx, |ui| {
            ui.set_width(560.0);
            ui.label(title("Compare folders", 17.0));
            ui.add_space(4.0);
            ui.add(egui::Label::new(RichText::new(format!("This folder against {}.", data.other.display())).color(pal().text2)).wrap());
            ui.add_space(12.0);
            ui.label(caption("Conflicts"));
            ui.label(RichText::new(format!("{} here, {} there.", data.conflicts_here, data.conflicts_there)).color(pal().fg));
            ui.add_space(8.0);
            ui.label(caption("Mods"));
            ui.label(RichText::new(format!("{} only here, {} only there.", data.only_here, data.only_there)).color(pal().fg));
            ui.add_space(8.0);
            ui.label(caption("Area picks that differ"));
            ui.add_space(2.0);
            egui::ScrollArea::vertical().max_height(240.0).auto_shrink([false, true]).show(ui, |ui| {
                if data.picks.is_empty() {
                    ui.label(RichText::new("Every area picks the same mod.").color(pal().text2));
                }
                egui::Grid::new("compare-picks").num_columns(3).spacing(vec2(16.0, 6.0)).show(ui, |ui| {
                    for (area, here, there) in &data.picks {
                        ui.label(strong(area));
                        ui.label(RichText::new(here).color(pal().fg));
                        ui.label(RichText::new(there).color(pal().text2));
                        ui.end_row();
                    }
                });
            });
            ui.add_space(16.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if w::secondary(ui, true, "Close").clicked() {
                    close = true;
                }
            });
        });
        if modal.should_close() {
            close = true;
        }
        if close {
            self.dialog = None;
        }
    }

    pub(super) fn wizard_dialog(&mut self, ctx: &egui::Context) {
        if !matches!(self.dialog, Some(Dialog::Wizard)) {
            return;
        }
        let (mut browse, mut done) = (false, false);
        let modal = egui::Modal::new(Id::unique("wizard")).frame(modal_frame()).show(ctx, |ui| {
            ui.set_width(520.0);
            ui.label(title("Welcome", 18.0));
            ui.add_space(6.0);
            ui.add(egui::Label::new(RichText::new("This app finds the settings your Hypixel SkyBlock mods share, and keeps only one of each switched on.").color(pal().text2)).wrap());
            ui.add_space(12.0);
            for (n, text) in [
                ("1", "Choose your Minecraft config folder. The app reads it and never uploads anything."),
                ("2", "Pick which mod keeps each shared feature on the Priorities page."),
                ("3", "Save. Every file is backed up first, and Restore puts one back."),
            ] {
                ui.horizontal(|ui| {
                    ui.label(strong(n).color(pal().accent_fg));
                    ui.add(egui::Label::new(RichText::new(text).color(pal().fg)).wrap());
                });
                ui.add_space(4.0);
            }
            ui.add_space(12.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if w::primary(ui, true, strong("Choose a folder")).clicked() {
                    browse = true;
                }
                if w::secondary(ui, true, "Skip").clicked() {
                    done = true;
                }
            });
        });
        if modal.should_close() {
            done = true;
        }
        if browse {
            self.dialog = None;
            self.actions.push(Action::FinishWizard);
            self.actions.push(Action::Browse);
        } else if done {
            self.dialog = None;
            self.actions.push(Action::FinishWizard);
        }
    }

    pub(super) fn history_dialog(&mut self, ctx: &egui::Context) {
        if !self.history_open {
            return;
        }
        let mut close = false;
        let mut jump = None;
        let entries: Vec<(usize, String)> = self
            .history
            .undo
            .iter()
            .enumerate()
            .map(|(i, batch)| {
                let text = match batch.as_slice() {
                    [(uid, _, _)] => format!("{} › {}", self.ws.mod_name(*uid), self.ws.settings[*uid].label),
                    _ => plural(batch.len(), "change"),
                };
                (i, text)
            })
            .collect();
        let modal = egui::Modal::new(Id::unique("history")).frame(modal_frame()).show(ctx, |ui| {
            ui.set_width(520.0);
            ui.label(title("Undo history", 17.0));
            ui.add_space(4.0);
            ui.add(egui::Label::new(RichText::new("Pick an entry to go back to the state just before it.").color(pal().text2)).wrap());
            ui.add_space(12.0);
            egui::ScrollArea::vertical().max_height(320.0).auto_shrink([false, true]).show(ui, |ui| {
                if entries.is_empty() {
                    ui.label(RichText::new("Nothing changed yet.").color(pal().text2));
                }
                for (i, text) in entries.iter().rev() {
                    ui.horizontal(|ui| {
                        ui.set_min_height(32.0);
                        ui.add(egui::Label::new(RichText::new(text).color(pal().fg)).truncate());
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if w::secondary(ui, true, "Go back").clicked() {
                                jump = Some(*i);
                            }
                        });
                    });
                    ui.separator();
                }
            });
            ui.add_space(12.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if w::secondary(ui, true, "Close").clicked() {
                    close = true;
                }
            });
        });
        if modal.should_close() {
            close = true;
        }
        if let Some(i) = jump {
            self.history_open = false;
            self.actions.push(Action::JumpHistory(i));
        } else if close {
            self.history_open = false;
        }
    }
}
