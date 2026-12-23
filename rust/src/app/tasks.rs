use super::*;

impl App {
    pub(super) fn follow_instance_version(&mut self, folder: &Path) {
        let Some((version, source)) = instance::game_version(folder) else { return };
        let used = self.ws.set.closest_version(&version).to_string();
        let switched = used != self.ws.game_version;
        if switched {
            self.prefs.insert("game_version".into(), Value::String(used.clone()));
            self.ws.set_game_version(&used);
        }
        if used != version {
            self.log(&format!("This instance runs Minecraft {version} (from {source}), which the mod list doesn't cover yet. Setting names and mod update checks use {used}, the closest version it covers."));
        } else if switched {
            self.log(&format!("This instance runs Minecraft {version} (from {source}), so setting names and mod update checks now use it."));
        }
    }

    pub(super) fn set_game_version(&mut self, version: String) {
        if version == self.ws.game_version {
            return;
        }
        self.prefs.insert("game_version".into(), Value::String(version.clone()));
        self.save_prefs();
        for m in self.ws.mods.values_mut() {
            m.latest = None;
        }
        self.ws.set_game_version(&version);
        if !self.ws.choices.contains_key(&self.area) && let Some(first) = self.ws.choices.keys().next() {
            self.area = first.clone();
        }
        self.changed();
        self.note(&format!("Minecraft {version} selected: setting names and Check for mod updates now follow it."));
    }

    pub(super) fn check_updates(&mut self) {
        let jars: IndexMap<String, (String, PathBuf)> = self
            .ws
            .mods
            .values()
            .filter_map(|m| Some((m.name.clone(), (m.installed.clone()?, m.jar.clone()?))))
            .collect();
        self.check_features(true);
        if jars.is_empty() {
            return self.say("No mod jars found next to the config folder (../mods).");
        }
        let version = self.ws.game_version.clone();
        let folder = self.ws.folder.clone();
        let set = Arc::clone(&self.ws.set);
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        self.checking = true;
        self.say(&format!("Checking Modrinth and CurseForge for Fabric {version} builds..."));
        std::thread::spawn(move || {
            let result = updates::update_status(&jars, &version, &set);
            let _ = tx.send(Msg::Updates { version, folder, result });
            ctx.request_repaint();
        });
    }

    pub(super) fn check_features(&mut self, manual: bool) {
        if !self.auto_features() || self.fetching_features || matches!(self.ws.set.source, Source::UserFile(_)) {
            return;
        }
        let last = self.prefs.get("features_checked").and_then(Value::as_u64).unwrap_or(0);
        if !manual && now_secs().saturating_sub(last) < FEATURES_EVERY {
            return;
        }
        self.fetching_features = true;
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Features { manual, result: updates::fetch_features() });
            ctx.request_repaint();
            let _ = tx.send(Msg::Descriptions(updates::fetch_descriptions()));
            ctx.request_repaint();
        });
    }

    pub(super) fn find_folders(&mut self) {
        if self.scanning {
            return;
        }
        self.scanning = true;
        let set = Arc::clone(&self.ws.set);
        let recent = prefs::recent_dirs(&self.prefs);
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Folders(launchers::folders(&set, &recent)));
            ctx.request_repaint();
        });
    }

    pub(super) fn poll(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Updates { version, folder, result } => self.got_updates(version, folder, result),
                Msg::Features { manual, result } => self.got_features(manual, result),
                Msg::Descriptions(result) => self.got_descriptions(result),
                Msg::Release(result) => self.got_release(result),
                Msg::Installed(result) => self.got_installed(result),
                Msg::Folders(found) => {
                    self.folders = Some(found);
                    self.scanning = false;
                }
            }
        }
    }

    pub(super) fn got_updates(&mut self, version: String, folder: Option<PathBuf>, result: Result<IndexMap<String, (String, State)>, String>) {
        self.checking = false;
        if folder != self.ws.folder {
            return self.say("That check was for another config folder. Click Check for mod updates again for this one.");
        }
        if version != self.ws.game_version {
            let msg = format!("That check was for Minecraft {version}. Click Check for mod updates again for {}.", self.ws.game_version);
            return self.say(&msg);
        }
        let results = match result {
            Ok(r) => r,
            Err(e) => {
                self.log(&format!("Update check failed: {e}"));
                return self.say("Update check failed; see Activity.");
            }
        };
        for (name, r) in &results {
            if let Some(m) = self.ws.mods.get_mut(name) {
                m.latest = Some(r.clone());
            }
        }
        let new: Vec<&str> = results.iter().filter(|(_, (_, s))| *s == State::New).map(|(n, _)| n.as_str()).collect();
        let unread: Vec<&str> = results.iter().filter(|(_, (t, _))| t == updates::NO_JAR).map(|(n, _)| n.as_str()).collect();
        let failed: Vec<&str> = results.iter().filter(|(_, (t, s))| *s == State::Failed && t != updates::NO_JAR).map(|(n, _)| n.as_str()).collect();
        let mut parts = Vec::new();
        if !new.is_empty() {
            parts.push(format!("Updates available for {}.", new.join(", ")));
        }
        if !unread.is_empty() {
            parts.push(format!("{}: the jar couldn't be read (was the mod updated?). Reload the folder, then check again.", unread.join(", ")));
        }
        if !failed.is_empty() {
            parts.push(format!("Couldn't check {}; try again later.", failed.join(", ")));
        }
        let msg = if parts.is_empty() { format!("Everything installed is up to date for Fabric {version}.") } else { parts.join(" ") };
        self.note(&msg);
    }

    pub(super) fn got_features(&mut self, manual: bool, result: Result<(String, FeatureSet), String>) {
        self.fetching_features = false;
        self.prefs.insert("features_checked".into(), Value::from(now_secs()));
        self.save_prefs();
        let (text, set) = match result {
            Ok(x) => x,
            Err(e) => return self.log(&format!("Couldn't check for a newer mod list: {e}")),
        };
        let current = self.pending_set.as_ref().map_or(self.ws.set.revision, |p| p.revision);
        if set.revision <= current {
            if manual {
                self.log(&format!("The mod list is up to date (revision {current})."));
            }
            return;
        }
        let saved_at = prefs::save_feature_cache(&text).unwrap_or_default();
        let set = Arc::new(FeatureSet { source: Source::Downloaded(saved_at), ..set });
        let revision = set.revision;
        if self.ws.changed.is_empty() {
            let folder = self.ws.folder.clone();
            self.pending_set = Some(set);
            let reloaded = match folder {
                Some(f) => self.load_now(&f.to_string_lossy()),
                None => {
                    let set = self.pending_set.take().expect("just set");
                    self.ws.set_feature_set(set);
                    true
                }
            };
            if !self.ws.set.game_versions.contains(&self.ws.game_version) {
                let v = self.ws.set.closest_version(&self.ws.game_version).to_string();
                self.set_game_version(v);
            }
            if reloaded {
                self.note(&format!("Updated the mod list to revision {revision}."));
            }
        } else {
            self.pending_set = Some(set);
            self.log(&format!("Downloaded a newer mod list (revision {revision}). It's used the next time you load or reload the folder."));
        }
    }

    pub(super) fn got_descriptions(&mut self, result: Result<(String, Descriptions), String>) {
        let Ok((text, found)) = result else { return };
        let current = self.descriptions.get_or_insert_with(load_descriptions);
        if found.updated < current.updated || found == *current {
            return;
        }
        prefs::save_description_cache(&text);
        *current = found;
    }

    pub(super) fn check_app(&mut self) {
        if self.checking_app {
            return;
        }
        self.checking_app = true;
        self.checked_app = true;
        self.release_error = None;
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Release(selfupdate::latest_release()));
            ctx.request_repaint();
        });
    }

    pub(super) fn got_release(&mut self, result: Result<Release, String>) {
        self.checking_app = false;
        match result {
            Ok(r) => {
                let msg = if r.is_newer_than(scm::VERSION) {
                    format!("Version {} of the app is available on the App updates tab.", r.version())
                } else {
                    format!("You have the latest version of the app ({}).", scm::VERSION)
                };
                self.say(&msg);
                self.release = Some(r);
            }
            Err(e) => {
                self.log(&format!("Couldn't check for app updates: {e}"));
                self.release_error = Some(e);
                self.say("Couldn't check for app updates; see the App updates tab.");
            }
        }
    }

    pub(super) fn install_app(&mut self) {
        let Some(release) = self.release.clone() else { return };
        let Some(asset) = release.asset(selfupdate::asset_name()).cloned() else { return };
        let Ok(exe) = std::env::current_exe() else {
            self.install_error = Some("couldn't find where the app is".into());
            return;
        };
        let progress = Arc::new(Progress::default());
        self.download = Some(Arc::clone(&progress));
        self.install_error = None;
        let tmp = selfupdate::download_path(&exe);
        let version = release.version().to_string();
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let result = selfupdate::download(&asset, &tmp, &progress).and_then(|()| selfupdate::install(&tmp, &exe, &version));
            if result.is_err() {
                let _ = std::fs::remove_file(&tmp);
            }
            let _ = tx.send(Msg::Installed(result));
            ctx.request_repaint();
        });
        self.say(&format!("Downloading version {}…", release.version()));
    }

    pub(super) fn got_installed(&mut self, result: Result<PathBuf, String>) {
        self.download = None;
        match result {
            Ok(target) => {
                let v = self.release.as_ref().map(|r| r.version().to_string()).unwrap_or_default();
                self.installed = Some(target);
                self.note(&format!("Updated to version {v}. Restart the app to use it."));
            }
            Err(e) => {
                self.log(&format!("Couldn't update the app: {e}"));
                self.install_error = Some(e);
                self.say("Couldn't update the app; see the App updates tab.");
            }
        }
    }

    pub(super) fn restart_app(&mut self) {
        let Some(target) = self.installed.clone() else { return };
        if !self.ws.changed.is_empty() {
            self.dialog = Some(Dialog::Confirm {
                title: "Unsaved changes".into(),
                text: format!("Restart and discard {}?", plural(self.ws.changed.len(), "unsaved change")),
                then: Then::Restart(target),
            });
            return;
        }
        self.restart_now(&target);
    }

    pub(super) fn restart_now(&mut self, target: &Path) {
        match selfupdate::restart(target) {
            Ok(()) => {
                self.allow_close = true;
                self.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Err(e) => {
                self.dialog = Some(Dialog::Error {
                    title: "Couldn't restart".into(),
                    text: format!("{e}. Close the app and open it again to use the new version."),
                });
            }
        }
    }
}
