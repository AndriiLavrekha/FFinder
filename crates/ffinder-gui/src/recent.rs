//! Remembers opened files, so that they come first in later searches.
use super::*;
use ffinder_ipc::MAX_PREFERRED_PATHS;

/// Longer paths would make every search request large.
const MAX_PATH_BYTES: usize = 1024;

#[derive(Default)]
pub(super) struct Recent {
    /// The last opened file first.
    paths: Vec<String>,
    enabled: bool,
}

impl Recent {
    pub fn from_profile(profile: &UserProfile) -> Self {
        let settings = profile.settings();
        Self {
            paths: profile.run_history().to_vec(),
            // Older versions stored "off" without asking, always with room
            // for no entries. Turning it off keeps the room.
            enabled: settings.is_history_enabled() || settings.max_history_entries() == 0,
        }
    }

    pub const fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn len(&self) -> usize {
        self.paths.len()
    }

    pub fn preferred(&self) -> Vec<String> {
        let paths = self.paths.iter();
        paths.take(MAX_PREFERRED_PATHS).cloned().collect()
    }
}

/// The profile with these opened files. Turning the history off also drops
/// recorded searches.
fn with_history(profile: &UserProfile, enabled: bool, runs: &[String]) -> UserProfile {
    let searches = profile.search_history();
    let limit = MAX_PREFERRED_PATHS.max(profile.settings().max_history_entries());
    let mut settings = UserProfileSettings::history_enabled(limit);
    let mut copy = UserProfile::new(settings.clone());
    if !enabled {
        settings = UserProfileSettings::history_off(limit);
        copy = UserProfile::new(settings);
    }
    // The newest entry is recorded last.
    for query in searches.iter().rev() {
        copy.record_search(query);
    }
    for path in runs.iter().rev() {
        copy.record_run(path);
    }
    for filter in profile.saved_filters() {
        copy.add_saved_filter(filter.clone());
    }
    for bookmark in profile.bookmarks() {
        copy.add_bookmark(bookmark.clone());
    }
    copy.set_gui_preferences(profile.gui_preferences().clone());
    copy
}

impl FFinderGuiState {
    /// Called after files were opened.
    pub(super) fn remember_opened(&mut self, paths: &[String]) {
        if !self.recent.enabled || self.profile_path.trim().is_empty() {
            return;
        }
        let mut recent = self.recent.paths.clone();
        for path in paths.iter().filter(|path| path.len() <= MAX_PATH_BYTES) {
            recent.retain(|known| known != path);
            recent.insert(0, path.clone());
        }
        recent.truncate(MAX_PREFERRED_PATHS);
        self.save_recent(true, &recent);
    }

    pub(super) fn set_remember_opened(&mut self, enabled: bool) {
        self.save_recent(enabled, &[]);
    }

    pub(super) fn forget_opened(&mut self) {
        self.save_recent(self.recent.enabled, &[]);
    }

    fn save_recent(&mut self, enabled: bool, paths: &[String]) {
        if let Some(profile) = self.profile_for_write() {
            self.write_and_apply_profile(&with_history(&profile, enabled, paths));
        }
    }
}

impl FFinderGuiApp {
    pub(super) fn render_recent(&mut self, ui: &mut egui::Ui) {
        let mut enabled = self.state.recent.is_enabled();
        if ui
            .checkbox(&mut enabled, "Show files I opened before first")
            .changed()
        {
            self.state.set_remember_opened(enabled);
        }
        theme::muted(
            ui,
            "FFinder remembers the last 200 files that you opened with it. The list stays in your settings file on this PC.",
        );
        let count = self.state.recent.len();
        let clear = egui::Button::new(format!("Forget {count} opened files"));
        if count > 0 && ui.add(clear).clicked() {
            self.state.forget_opened();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opened_files_come_first_until_the_user_turns_it_off() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("profile.ffprofile");
        // As written by earlier versions.
        std::fs::write(
            &path,
            "FFINDER-USER-PROFILE\t2\nhistory_enabled\tfalse\nhistory_limit\t0\nfilter\tMine\text:pdf\n",
        )
        .unwrap();
        let load = || {
            let mut state = FFinderGuiState::new();
            state.set_profile_path(path.to_str().unwrap());
            state.load_profile();
            state
        };
        let mut state = load();
        assert!(state.recent.is_enabled());
        state.remember_opened(&["C:/a.txt".into()]);
        state.remember_opened(&["C:/b.txt".into()]);
        state.remember_opened(&["C:/a.txt".into()]);
        let mut state = load();
        assert_eq!(state.recent.preferred(), ["C:/a.txt", "C:/b.txt"]);
        state.set_search_text("a");
        assert_eq!(state.prepare_search(0).preferred.len(), 2);
        state.set_sort(GuiSortColumn::Size, SortDirection::Descending);
        assert!(state.prepare_search(0).preferred.is_empty());

        state.set_remember_opened(false);
        let mut state = load();
        assert!(!state.recent.is_enabled());
        state.remember_opened(&["C:/a.txt".into()]);
        assert_eq!(load().recent.len(), 0);
        assert_eq!(load().saved_filters().len(), 1);
    }
}
