use super::*;

impl App {
    pub(super) fn settings_tab(&mut self, ui: &mut egui::Ui, kind: Kind) {
        let generation = self.generation;
        let (source, group_label, all_label): (Vec<usize>, &str, &str) = match kind {
            Kind::Shared => (self.ws.shared.clone(), "Area", "All areas"),
            Kind::Unique => (self.ws.unique.clone(), "Mod", "All mods"),
        };
        let groups: Vec<String> = match kind {
            Kind::Shared => self.ws.choices.keys().cloned().collect(),
            Kind::Unique => self.ws.mods.values().filter(|m| m.loaded()).map(|m| m.name.clone()).collect(),
        };
        let selected_uid = self.view(kind).selected;
        let selected_conflict = selected_uid.is_some_and(|u| self.ws.settings[u].is_conflict());
        let selected_locked = selected_uid.is_some_and(|u| self.ws.settings[u].locked);
        let loaded = self.ws.folder.is_some();

        let view = match kind {
            Kind::Shared => &mut self.shared,
            Kind::Unique => &mut self.unique,
        };
        if view.group != ALL && !groups.contains(&view.group) {
            view.group = ALL.into();
        }
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 400.0).clamp(200.0, 340.0);
            w::search_field(ui, &mut view.query, "Search settings", width);
            let shown = if view.group == ALL { all_label.to_string() } else { view.group.clone() };
            egui::ComboBox::from_id_salt(("group", group_label)).selected_text(RichText::new(shown).color(pal().fg)).width(170.0).show_ui(ui, |ui| {
                ui.selectable_value(&mut view.group, ALL.to_string(), all_label);
                for g in &groups {
                    ui.selectable_value(&mut view.group, g.clone(), g);
                }
            });
            ui.add_space(8.0);
            w::toggle(ui, &mut view.only_bad, "Conflicts only");
        });
        ui.add_space(6.0);

        let key = (generation, view.query.clone(), view.group.clone(), view.only_bad);
        if view.built.as_ref() != Some(&key) {
            let terms: Vec<String> = view.query.to_lowercase().split_whitespace().map(str::to_string).collect();
            let ws = &self.ws;
            view.rows = source
                .into_iter()
                .filter(|&u| {
                    let s = &ws.settings[u];
                    let g = if kind == Kind::Shared { &s.domain } else { &s.mod_name };
                    (view.group == ALL || *g == view.group)
                        && (!view.only_bad || s.is_conflict())
                        && terms.iter().all(|t| s.hay.contains(t.as_str()))
                })
                .collect();
            view.built = Some(key);
        }

        let count = many(view.rows.len(), "setting");
        let filtered = !view.query.trim().is_empty() || view.group != ALL || view.only_bad;
        let rows = view.rows.clone();
        let where_text = selected_uid
            .map(|u| {
                let s = &self.ws.settings[u];
                let mut w = format!("{} › {}", s.mod_name, s.key);
                if s.shared {
                    if let Some(fi) = s.feature {
                        w = format!("{} › {}  ·  {w}", s.domain, self.ws.features[fi].name);
                    }
                }
                if s.locked {
                    w.push_str("  ·  debug setting, can't be edited");
                }
                w
            })
            .unwrap_or_else(|| "Select a setting to edit it.".into());
        egui::Panel::bottom(("footer", group_label))
            .frame(egui::Frame::new().inner_margin(Margin { top: 12, ..Default::default() }))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(count).size(13.0).color(pal().muted));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let edit = w::secondary(ui, selected_uid.is_some() && !selected_locked, "Edit…");
                        if edit.on_hover_text("You can also double-click a setting or press Enter.").clicked() {
                            if let Some(u) = selected_uid {
                                self.actions.push(Action::Edit(u));
                            }
                        }
                        if w::secondary(ui, selected_conflict, "Use recommended").clicked() {
                            if let Some(u) = selected_uid {
                                self.actions.push(Action::UseRecommended(u));
                            }
                        }
                        ui.add_space(8.0);
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.add_space(8.0);
                            ui.add(egui::Label::new(RichText::new(where_text).size(12.5).color(pal().dim)).truncate());
                        });
                    });
                });
            });

        if rows.is_empty() {
            let (head, detail) = if !loaded {
                ("No folder loaded", "Choose your config folder on the Overview page to see settings.")
            } else if filtered {
                ("No matching settings", "Try a different search or filter.")
            } else {
                ("Nothing here", "None of your mods have settings in this list.")
            };
            w::empty_state(ui, head, detail);
            return;
        }
        let ws = &self.ws;
        let mut clicked: Option<(usize, bool)> = None;
        let mut toggled: Option<usize> = None;
        let pad = 6.0;
        ui.spacing_mut().item_spacing = vec2(2.0 * pad, 0.0);
        let v = ui.visuals_mut();
        v.widgets.hovered.bg_fill = pal().row_hover;
        v.selection.bg_fill = pal().selected;
        v.widgets.noninteractive.bg_stroke = Stroke::NONE;
        TableBuilder::new(ui)
            .id_salt(("settings", group_label))
            .striped(false)
            .sense(Sense::click())
            .auto_shrink([false, false])
            .cell_layout(Layout::left_to_right(Align::Center))
            .column(Column::exact(150.0).clip(true))
            .column(Column::remainder().at_least(160.0).clip(true))
            .column(Column::exact(170.0).clip(true))
            .column(Column::exact(132.0).clip(true))
            .header(30.0, |mut h| {
                for t in ["Mod", "Setting", "Current", "Status"] {
                    h.col(|ui| head_cell(ui, t, pad));
                }
            })
            .body(|body| {
                body.rows(36.0, rows.len(), |mut row| {
                    let uid = rows[row.index()];
                    let s = &ws.settings[uid];
                    row.set_selected(selected_uid == Some(uid));
                    let edited = ws.changed.contains(&uid);
                    let mut switch: Option<Rect> = None;
                    for col in 0..4 {
                        row.col(|ui| {
                            row_line(ui, pad);
                            match col {
                                0 => {
                                    ui.add(egui::Label::new(RichText::new(&s.mod_name).color(if s.locked { pal().dim } else { pal().muted })).truncate().selectable(false));
                                }
                                1 => {
                                    ui.add(egui::Label::new(RichText::new(&s.label).color(if s.locked { pal().dim } else { pal().fg })).truncate().selectable(false));
                                }
                                2 => {
                                    if let Value::Bool(b) = s.value {
                                        let (rect, _) = ui.allocate_exact_size(vec2(24.0, 16.0), Sense::hover());
                                        let hit = rect.expand(4.0);
                                        let hovered = !s.locked && ui.rect_contains_pointer(hit);
                                        w::mini_switch(ui.painter(), rect, b, s.locked, hovered);
                                        if !s.locked {
                                            switch = Some(hit);
                                        }
                                    }
                                    ui.add(egui::Label::new(value_text(&s.value, s.locked)).truncate().selectable(false));
                                }
                                _ => status_cell(ui, s, edited),
                            }
                        });
                    }
                    let resp = row.response();
                    let on_switch = |pos: Option<egui::Pos2>| switch.is_some_and(|r| pos.is_some_and(|p| r.contains(p)));
                    if on_switch(resp.hover_pos()) {
                        resp.ctx.set_cursor_icon(CursorIcon::PointingHand);
                    }
                    if resp.clicked() && on_switch(resp.interact_pointer_pos()) {
                        toggled = Some(uid);
                    } else if resp.double_clicked() {
                        clicked = Some((uid, true));
                    } else if resp.clicked() {
                        clicked = Some((uid, false));
                    }
                });
            });
        if let Some(uid) = toggled {
            self.actions.push(Action::Select(kind, uid));
            self.actions.push(Action::Edit(uid));
        } else if let Some((uid, double)) = clicked {
            self.actions.push(Action::Select(kind, uid));
            if double {
                self.actions.push(Action::Edit(uid));
            }
        }
        if let Some(u) = selected_uid {
            if !ui.ctx().egui_wants_keyboard_input() && ui.input(|i| i.key_pressed(Key::Enter)) && self.edit.is_none() && self.dialog.is_none() {
                self.actions.push(Action::Edit(u));
            }
        }
    }
}
