use super::*;

impl App {
    pub(super) fn settings_tab(&mut self, ui: &mut egui::Ui, kind: Kind) {
        let App { ws, shared, unique, actions, generation, edit, dialog, history_open, new_settings, descriptions, focus_search, .. } = self;
        let (generation, busy) = (*generation, edit.is_some() || dialog.is_some() || *history_open);
        let (view, source, group_label, all_label) = match kind {
            Kind::Shared => (shared, &ws.shared, "Area", "All areas"),
            Kind::Unique => (unique, &ws.unique, "Mod", "All mods"),
        };
        let groups: Vec<&str> = match kind {
            Kind::Shared => ws.choices.keys().map(String::as_str).collect(),
            Kind::Unique => ws.mods.values().filter(|m| m.loaded()).map(|m| m.name.as_str()).collect(),
        };
        let selected_uid = view.selected;
        let selected_conflict = selected_uid.is_some_and(|u| ws.settings[u].is_conflict());
        let selected_locked = selected_uid.is_some_and(|u| ws.settings[u].locked);
        let selected_changed = selected_uid.is_some_and(|u| ws.changed.contains_key(&u));
        let loaded = ws.folder.is_some();

        if view.group != ALL && !groups.contains(&view.group.as_str()) {
            view.group = ALL.into();
        }
        let mut searching = false;
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 400.0).clamp(200.0, 340.0);
            let search = w::search_field(ui, &mut view.query, "Search settings", width);
            let wanted = std::mem::take(focus_search);
            if !busy && (wanted || ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::F))) {
                search.request_focus();
            }
            searching = search.has_focus() || search.lost_focus();
            let shown = if view.group == ALL { all_label } else { view.group.as_str() };
            egui::ComboBox::from_id_salt(("group", group_label)).selected_text(RichText::new(shown).color(pal().fg)).width(170.0).show_ui(ui, |ui| {
                ui.selectable_value(&mut view.group, ALL.to_string(), all_label);
                for &g in &groups {
                    ui.selectable_value(&mut view.group, g.to_string(), g);
                }
            });
            egui::ComboBox::from_id_salt(("show", group_label)).selected_text(RichText::new(view.show.label()).color(pal().fg)).width(150.0).show_ui(ui, |ui| {
                for s in Show::ALL {
                    ui.selectable_value(&mut view.show, s, s.label());
                }
            });
        });
        ui.add_space(6.0);

        let fresh = view.built.as_ref().is_some_and(|(g, q, gr, show)| {
            *g == generation && *q == view.query && *gr == view.group && *show == view.show
        });
        if !fresh {
            let terms: Vec<String> = view.query.to_lowercase().split_whitespace().map(str::to_string).collect();
            view.rows = source
                .iter()
                .copied()
                .filter(|&u| {
                    let s = &ws.settings[u];
                    let m = &ws.mods[s.m];
                    let g = match kind {
                        Kind::Shared => s.feature.map_or("", |fi| ws.features[fi].area.as_str()),
                        Kind::Unique => m.name.as_str(),
                    };
                    let shown = match view.show {
                        Show::All => true,
                        Show::Conflicts => s.is_conflict(),
                        Show::Unsaved => ws.changed.contains_key(&u),
                        Show::New => new_settings.contains(&u),
                        Show::Ignored => s.ignored,
                    };
                    shown
                        && (view.group == ALL || g == view.group)
                        && terms.iter().all(|t| s.hay.contains(t.as_str()) || m.search.contains(t.as_str()))
                })
                .collect();
            view.built = Some((generation, view.query.clone(), view.group.clone(), view.show));
        }

        let count = plural(view.rows.len(), "setting");
        let filtered = !view.query.trim().is_empty() || view.group != ALL || view.show != Show::All;
        let rows = &view.rows;
        let where_text = selected_uid
            .map(|u| {
                let s = &ws.settings[u];
                let mut w = format!("{} › {}", ws.mod_name(u), s.key);
                if let Some(f) = s.feature.map(|fi| &ws.features[fi]) {
                    w = format!("{} › {}  ·  {w}", f.area, f.name);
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
                        if edit.on_hover_text("You can also double-click a setting or press Enter. Use the arrow keys to move between settings and Space to switch one on or off.").clicked()
                            && let Some(u) = selected_uid
                        {
                            actions.push(Action::Edit(u));
                        }
                        if w::secondary(ui, selected_conflict, "Use recommended").clicked() && let Some(u) = selected_uid {
                            actions.push(Action::UseRecommended(u));
                        }
                        let revert = w::secondary(ui, selected_changed, "Revert");
                        if revert.on_hover_text("Put back the value this setting had when it was loaded.").clicked() && let Some(u) = selected_uid {
                            actions.push(Action::Revert(u));
                        }
                        if w::secondary(ui, !rows.is_empty(), "All off").on_hover_text("Switch every setting in these rows off.").clicked() {
                            actions.push(Action::BulkSet(kind, false));
                        }
                        if w::secondary(ui, !rows.is_empty(), "All on").on_hover_text("Switch every setting in these rows on.").clicked() {
                            actions.push(Action::BulkSet(kind, true));
                        }
                        if w::secondary(ui, !rows.is_empty(), "Revert all").on_hover_text("Put every setting in these rows back to the value it had when it was loaded.").clicked() {
                            actions.push(Action::BulkRevert(kind));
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
        let keys = if busy || ui.ctx().egui_wants_keyboard_input() {
            (false, false, false)
        } else {
            ui.input_mut(|i| (i.consume_key(egui::Modifiers::NONE, Key::ArrowUp), i.consume_key(egui::Modifiers::NONE, Key::ArrowDown),
                              i.consume_key(egui::Modifiers::NONE, Key::Space)))
        };
        let at = selected_uid.and_then(|u| rows.iter().position(|&r| r == u));
        let moved = match (keys, at) {
            ((true, _, _), Some(i)) => Some(i.saturating_sub(1)),
            ((_, true, _), Some(i)) => Some((i + 1).min(rows.len() - 1)),
            ((true, _, _) | (_, true, _), None) => Some(0),
            _ => None,
        };
        if let Some(i) = moved {
            actions.push(Action::Select(kind, rows[i]));
        }
        if keys.2 && let Some(u) = at.map(|i| rows[i]).filter(|&u| ws.settings[u].value.is_boolean() && !ws.settings[u].locked) {
            actions.push(Action::Edit(u));
        }
        let mut clicked: Option<(usize, bool)> = None;
        let mut toggled: Option<usize> = None;
        let pad = 6.0;
        ui.spacing_mut().item_spacing = vec2(2.0 * pad, 0.0);
        let v = ui.visuals_mut();
        v.widgets.hovered.bg_fill = pal().row_hover;
        v.selection.bg_fill = pal().selected;
        v.widgets.noninteractive.bg_stroke = Stroke::NONE;
        let mut table = TableBuilder::new(ui).id_salt(("settings", group_label));
        if let Some(i) = moved {
            table = table.scroll_to_row(i, None);
        }
        table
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
                    let edited = ws.changed.contains_key(&uid);
                    let new = new_settings.contains(&uid);
                    let mut switch: Option<Rect> = None;
                    for col in 0..4 {
                        row.col(|ui| {
                            row_line(ui, pad);
                            match col {
                                0 => {
                                    ui.add(egui::Label::new(RichText::new(&ws.mods[s.m].name).color(if s.locked { pal().dim } else { pal().muted })).truncate().show_tooltip_when_elided(false).selectable(false));
                                }
                                1 => {
                                    ui.add(egui::Label::new(RichText::new(&*s.label).color(if s.locked { pal().dim } else { pal().fg })).truncate().show_tooltip_when_elided(false).selectable(false));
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
                                    let text = match ws.changed.get(&uid) {
                                        Some(old) => RichText::new(format!("{} → {}", shown_value(old), shown_value(&s.value))).color(pal().fg),
                                        None => value_text(&s.value, s.locked),
                                    };
                                    ui.add(egui::Label::new(text).truncate().show_tooltip_when_elided(false).selectable(false));
                                }
                                _ => status_cell(ui, s, edited, new),
                            }
                        });
                    }
                    let resp = row.response().on_hover_ui(|ui| {
                        let about = descriptions.get_or_insert_with(load_descriptions).get(&ws.mods[s.m].name, &s.key);
                        setting_tip(ui, ws, about, uid, new);
                    });
                    resp.context_menu(|ui| {
                        if ui.button("Show in Explorer").clicked() {
                            actions.push(Action::Reveal(ws.files[s.cf].path.clone()));
                        }
                        if ui.button(if s.ignored { "Count as a conflict again" } else { "Ignore this setting" }).clicked() {
                            actions.push(Action::Ignore(uid));
                        }
                        if ws.changed.contains_key(&uid) && ui.button("Revert").clicked() {
                            actions.push(Action::Revert(uid));
                        }
                    });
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
            actions.push(Action::Select(kind, uid));
            actions.push(Action::Edit(uid));
        } else if let Some((uid, double)) = clicked {
            actions.push(Action::Select(kind, uid));
            if double {
                actions.push(Action::Edit(uid));
            }
        }
        if let Some(u) = at.map(|i| rows[i]) && !busy && !searching && !ui.ctx().egui_wants_keyboard_input() && ui.input(|i| i.key_pressed(Key::Enter)) {
            actions.push(Action::Edit(u));
        }
    }
}
