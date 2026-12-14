use super::*;

impl App {
    pub(super) fn app_updates(&mut self, ui: &mut egui::Ui) {
        let newer = self.release.as_ref().is_some_and(|r| r.is_newer_than(scm::VERSION));
        let (text, color) = if self.checking_app {
            ("Checking GitHub for a newer version…".to_string(), pal().muted)
        } else if let Some(e) = &self.release_error {
            (format!("Couldn't check for app updates: {e}"), pal().bad)
        } else if let Some(r) = &self.release {
            if self.installed.is_some() {
                (format!("Version {} is installed. Restart the app to use it.", r.version()), pal().fg)
            } else if newer {
                let when = if r.published.is_empty() { String::new() } else { format!(" It was released {}.", r.published) };
                (format!("Version {} is available.{when}", r.version()), pal().warn)
            } else {
                ("You have the latest version.".to_string(), pal().fg)
            }
        } else {
            ("Not checked yet.".to_string(), pal().muted)
        };
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let enabled = !self.checking_app && self.download.is_none();
                if w::secondary(ui, enabled, "Check for app updates").clicked() {
                    self.actions.push(Action::CheckApp);
                }
                ui.add_space(16.0);
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(egui::Label::new(RichText::new(text).size(15.0).color(color)).wrap());
                });
            });
        });
        if let Some(release) = self.release.clone().filter(|_| newer) {
            ui.add_space(6.0);
            if self.installed.is_some() {
                if w::primary(ui, true, strong("Restart now")).clicked() {
                    self.actions.push(Action::RestartApp);
                }
            } else if let Some(progress) = &self.download {
                let mb = |b: u64| b as f64 / 1_048_576.0;
                let text = format!("Downloading… {:.1} of {:.1} MB", mb(progress.done.load(Ordering::Relaxed)), mb(progress.total.load(Ordering::Relaxed)));
                ui.label(muted(text));
                ui.add(egui::ProgressBar::new(progress.fraction()).desired_width(420.0).desired_height(6.0).fill(pal().accent).corner_radius(3));
            } else if let Some(asset) = release.asset(selfupdate::asset_name()).cloned() {
                ui.horizontal(|ui| {
                    if w::primary(ui, true, strong(format!("Update to {}", release.version()))).clicked() {
                        self.actions.push(Action::InstallApp);
                    }
                    ui.add_space(4.0);
                    let size = asset.size as f64 / 1_048_576.0;
                    ui.add(egui::Label::new(RichText::new(format!("Downloads {} ({size:.1} MB) from GitHub and replaces this copy of the app.", asset.name)).size(13.0).color(pal().dim)).wrap());
                });
            } else {
                ui.label(muted("This release doesn't have a download for your system yet."));
            }
            if let Some(e) = &self.install_error {
                ui.label(RichText::new(format!("Couldn't update the app: {e}")).color(pal().bad));
            }
        }

        ui.add_space(14.0);
        ui.separator();
        ui.add_space(10.0);
        ui.label(caption("Mod list"));
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let mut auto = self.auto_features();
                let hint = "Downloads the newest list of mods and settings from the project's page, so new mods and renamed settings work without a new release.";
                if w::toggle(ui, &mut auto, "Keep the mod list up to date").on_hover_text(hint).changed() {
                    self.actions.push(Action::AutoFeatures(auto));
                }
                ui.add_space(16.0);
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let mut line = format!("Using {}.", self.ws.set.describe());
                    if let Some(p) = &self.pending_set {
                        line.push_str(&format!(" Revision {} is ready and loads the next time you reload the folder.", p.revision));
                    }
                    ui.add(egui::Label::new(muted(line)).wrap());
                });
            });
        });

        let Some(release) = self.release.clone() else { return };
        ui.add_space(14.0);
        ui.separator();
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.label(caption("Release notes"));
            let when = if release.published.is_empty() { String::new() } else { format!(" · {}", release.published) };
            ui.label(RichText::new(format!("{}{when}", release.version())).size(12.5).color(pal().dim));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.link("Open the release page").clicked() {
                    self.actions.push(Action::OpenReleasePage);
                }
            });
        });
        ui.add_space(4.0);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| release_notes(ui, &release.notes));
    }
}

fn release_notes(ui: &mut egui::Ui, notes: &str) {
    let lines = selfupdate::note_lines(notes);
    if lines.is_empty() {
        ui.label(muted("No release notes."));
        return;
    }
    let body = pal().text2;
    for line in lines {
        let mut job = egui::text::LayoutJob::default();
        for (span, text) in &line.spans {
            let mut piece = RichText::new(text).color(body);
            if line.block == Block::Heading {
                piece = piece.size(15.0).family(bold()).color(pal().fg);
            }
            piece = match span {
                Span::Plain => piece,
                Span::Strong => piece.family(bold()).color(pal().fg),
                Span::Code => piece.code(),
            };
            piece.append_to(&mut job, ui.style(), egui::FontSelection::Default, Align::Center);
        }
        match line.block {
            Block::Gap => ui.add_space(6.0),
            Block::Heading => {
                ui.add_space(4.0);
                ui.add(egui::Label::new(job).wrap());
                ui.add_space(2.0);
            }
            Block::Bullet => {
                ui.horizontal_top(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(10.0, 18.0), Sense::hover());
                    ui.painter().circle_filled(pos2(rect.center().x, rect.top() + 9.5), 2.0, pal().muted);
                    ui.add(egui::Label::new(job).wrap());
                });
            }
            Block::Text => {
                ui.add(egui::Label::new(job).wrap());
            }
        }
    }
}
