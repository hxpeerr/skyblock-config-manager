use super::*;

impl App {
    pub(super) fn priorities(&mut self, ui: &mut egui::Ui) {
        let by_area = |a: &str| self.counts.by_area.get(self.ws.set.area_index(a)).copied().unwrap_or(0);
        let by_feature = &self.counts.by_feature;
        egui::Panel::left("areas")
            .resizable(false)
            .exact_size(188.0)
            .frame(egui::Frame::new().inner_margin(Margin { right: 12, ..Default::default() }))
            .show(ui, |ui| {
                egui::Panel::bottom("pick-files")
                    .show_separator_line(false)
                    .frame(egui::Frame::new().inner_margin(Margin { top: 12, ..Default::default() }))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let loaded = self.ws.folder.is_some();
                            let import = w::secondary(ui, loaded, "Import…").on_disabled_hover_text("Load your config folder first. Picks are kept for each folder.");
                            if import.on_hover_text("Replace this folder's picks with ones exported from this app, for example from another folder or another computer.").clicked() {
                                self.actions.push(Action::ImportPicks);
                            }
                            let export = w::secondary(ui, loaded, "Export…").on_disabled_hover_text("Load your config folder first. Picks are kept for each folder.");
                            if export.on_hover_text("Save this folder's area and feature picks to a file you can import later or share.").clicked() {
                                self.actions.push(Action::ExportPicks);
                            }
                        });
                    });
                egui::ScrollArea::vertical().id_salt("areas-scroll").auto_shrink([false, false]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for a in &self.ws.set.areas {
                        let live = self.ws.choices.contains_key(a);
                        let n = by_area(a);
                        if w::area_item(ui, a, *a == self.area, live, n).clicked() {
                            self.actions.push(Action::Area(a.clone()));
                        }
                    }
                });
            });

        egui::CentralPanel::default_margins()
            .frame(egui::Frame::new().inner_margin(Margin { left: 24, ..Default::default() }))
            .show(ui, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    let area = self.area.clone();
                    let feats = self.ws.live_features(Some(&area));
                    let n = by_area(&area);
                    let owner = self.ws.owner.get(&area).cloned().unwrap_or_default();
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 3.0;
                            ui.label(title(&area, 18.0));
                            if feats.is_empty() {
                                ui.label(muted("Not compared yet"));
                            } else if n > 0 {
                                ui.label(RichText::new(plural(n, "conflict")).color(pal().bad));
                            } else {
                                ui.label(muted("No conflicts"));
                            }
                        });
                        if n > 0 {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let apply = w::secondary(ui, true, "Apply area");
                                if apply.on_hover_text("Set every conflicting setting in this area to its recommended value.").clicked() {
                                    self.actions.push(Action::Resolve(Some(area.clone())));
                                }
                            });
                        }
                    });
                    ui.add_space(12.0);
                    if feats.is_empty() {
                        let lead = if self.ws.folder.is_some() {
                            "None of your mods share a feature in this area."
                        } else {
                            "Load your config folder to see which features your mods share."
                        };
                        ui.label(muted(format!("{lead} A feature is compared once two of its mods are installed.")));
                        ui.add_space(14.0);
                        egui::Grid::new("tracked").num_columns(2).spacing([32.0, 10.0]).show(ui, |ui| {
                            ui.label(RichText::new("Feature").size(12.5).color(pal().dim));
                            ui.label(RichText::new("Mods").size(12.5).color(pal().dim));
                            ui.end_row();
                            for f in self.ws.set.features.iter().filter(|f| f.area == area) {
                                ui.label(RichText::new(&f.name).color(pal().muted));
                                ui.label(RichText::new(f.mods.iter().map(|(m, _)| m.as_str()).collect::<Vec<_>>().join(", ")).size(13.0).color(pal().dim));
                                ui.end_row();
                            }
                        });
                        return;
                    }
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Keep on in").color(pal().muted));
                        let mut picked = owner.clone();
                        egui::ComboBox::from_id_salt(("owner", &area)).selected_text(strong(&picked).color(pal().fg)).width(200.0).show_ui(ui, |ui| {
                            for m in &self.ws.choices[&area] {
                                ui.selectable_value(&mut picked, m.clone(), m);
                            }
                        });
                        if picked != owner {
                            self.actions.push(Action::SetPriority(area.clone(), picked));
                        }
                    });
                    ui.add(egui::Label::new(small("Each feature below stays on in this mod and is turned off in your other mods. To change a single feature, pick a different mod in the Use column or turn it off everywhere.")).wrap());
                    ui.add_space(16.0);

                    let pad = 7.0;
                    let wide = ui.available_width() > 600.0;
                    ui.spacing_mut().item_spacing = vec2(2.0 * pad, 0.0);
                    let mut table = TableBuilder::new(ui)
                        .id_salt(("features", &area))
                        .vscroll(false)
                        .striped(false)
                        .cell_layout(Layout::left_to_right(Align::Center))
                        .column(Column::remainder().at_least(130.0).clip(true))
                        .column(Column::exact(212.0));
                    if wide {
                        table = table.column(Column::remainder().at_least(100.0).clip(true));
                    }
                    let heads: &[&str] = if wide { &["Feature", "Use", "Turns off", "Conflicts"] } else { &["Feature", "Use", "Conflicts"] };
                    table
                        .column(Column::exact(72.0))
                        .header(30.0, |mut h| {
                            for t in heads {
                                h.col(|ui| head_cell(ui, t, pad));
                            }
                        })
                        .body(|body| {
                            body.rows(44.0, feats.len(), |mut row| {
                                let f = &self.ws.features[feats[row.index()]];
                                row.col(|ui| {
                                    row_line(ui, pad);
                                    ui.add(egui::Label::new(RichText::new(&f.name).color(pal().fg)).truncate());
                                });
                                row.col(|ui| {
                                    row_line(ui, pad);
                                    let stays = self.ws.follows(f).unwrap_or(owner.as_str());
                                    let follow = format!("{FOLLOW} ({stays})");
                                    let current = match self.ws.overrides.get(&f.key) {
                                        Some(o) if o == OFF => OFF_LABEL.to_string(),
                                        Some(o) if o == LEAVE => LEAVE_LABEL.to_string(),
                                        Some(o) if f.switches.contains_key(o) => o.clone(),
                                        _ => follow.clone(),
                                    };
                                    let mut picked = current.clone();
                                    let shown = if current == OFF_LABEL || current == LEAVE_LABEL {
                                        RichText::new(&picked).color(pal().muted)
                                    } else if current == follow {
                                        RichText::new(&picked).color(pal().fg)
                                    } else {
                                        strong(&picked).color(pal().accent_fg)
                                    };
                                    let combo = egui::ComboBox::from_id_salt(("use", &f.key)).selected_text(shown).width(210.0).show_ui(ui, |ui| {
                                        ui.selectable_value(&mut picked, follow.clone(), &follow);
                                        for (m, _) in f.pickable() {
                                            ui.selectable_value(&mut picked, m.clone(), m);
                                        }
                                        ui.selectable_value(&mut picked, OFF_LABEL.to_string(), OFF_LABEL);
                                        ui.selectable_value(&mut picked, LEAVE_LABEL.to_string(), LEAVE_LABEL)
                                            .on_hover_text("Keep each mod's own setting for this feature: nothing is changed and it never counts as a conflict.");
                                    });
                                    if current == follow && stays != owner {
                                        combo.response.on_hover_text(format!("{owner} doesn't have this feature, so it stays on in {stays}."));
                                    }
                                    if picked != current {
                                        let choice = match picked.as_str() {
                                            p if p == follow => None,
                                            OFF_LABEL => Some(OFF.to_string()),
                                            LEAVE_LABEL => Some(LEAVE.to_string()),
                                            _ => Some(picked),
                                        };
                                        self.actions.push(Action::SetOverride(f.key.clone(), choice));
                                    }
                                });
                                if wide {
                                    row.col(|ui| {
                                        row_line(ui, pad);
                                        let left = self.ws.overrides.get(&f.key).is_some_and(|o| o == LEAVE);
                                        let losers: Vec<&str> = f.pickable().map(|(m, _)| m).filter(|m| !left && Some(*m) != f.winner.as_ref()).map(String::as_str).collect();
                                        let text = if losers.is_empty() { "—".to_string() } else { losers.join(", ") };
                                        ui.add(egui::Label::new(RichText::new(text).color(pal().muted)).truncate());
                                    });
                                }
                                row.col(|ui| {
                                    row_line(ui, pad);
                                    count_cell(ui, Some(by_feature.get(f.index).copied().unwrap_or(0)));
                                });
                            });
                        });
                });
            });
    }
}
