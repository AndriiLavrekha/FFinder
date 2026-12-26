//! Coalesce window moves and column drags. Only one profile writer may
//! run at a time, including saves made by the rest of the window.
use super::*;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const DELAY: Duration = Duration::from_millis(500);

#[derive(Default)]
pub(super) struct LayoutSave {
    pub changed: Option<Instant>,
    /// What this window last loaded or wrote, for merging independent edits.
    pub baseline: GuiPreferences,
    writer: Option<JoinHandle<Result<GuiPreferences, GuiProfileIssue>>>,
}

impl LayoutSave {
    pub fn schedule(&mut self) {
        self.changed = Some(Instant::now());
    }
}

/// Atomic replacement changes the profile's file identity. Lock its stable
/// sibling instead, from the read through the final replacement.
pub(super) struct ProfileUpdate {
    _lock: fs::File,
    pub existed: bool,
    profile: UserProfile,
}

impl std::ops::Deref for ProfileUpdate {
    type Target = UserProfile;
    fn deref(&self) -> &UserProfile {
        &self.profile
    }
}

impl std::ops::DerefMut for ProfileUpdate {
    fn deref_mut(&mut self) -> &mut UserProfile {
        &mut self.profile
    }
}

fn lock_profile(path: &str) -> std::io::Result<fs::File> {
    if let Some(parent) = Path::new(path).parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(format!("{path}.lock"))?;
    let start = Instant::now();
    loop {
        match fs2::FileExt::try_lock_exclusive(&file) {
            Ok(()) => return Ok(file),
            Err(error)
                if error.raw_os_error() == fs2::lock_contended_error().raw_os_error()
                    && start.elapsed() < Duration::from_millis(200) =>
            {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(error) => return Err(error),
        }
    }
}

pub(super) fn read_for_update(path: &str) -> Result<ProfileUpdate, GuiProfileIssue> {
    if path.trim().is_empty() {
        return Err(GuiProfileIssue {
            message: "choose a profile file before loading or saving".to_owned(),
        });
    }
    let lock = lock_profile(path).map_err(|error| GuiProfileIssue {
        message: format!("Could not lock the settings file. Try again. {error}"),
    })?;
    let mut existed = true;
    let profile = match fs::read_to_string(path) {
        Ok(input) => UserProfile::from_project_text(&input).map_err(|error| GuiProfileIssue {
            message: format!("decode profile failed: {error}"),
        }),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            existed = false;
            Ok(UserProfile::new(UserProfileSettings::history_disabled()))
        }
        Err(error) => Err(GuiProfileIssue {
            message: format!("read profile failed: {error}"),
        }),
    }?;
    Ok(ProfileUpdate {
        _lock: lock,
        existed,
        profile,
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SortChange {
    Browse,
    Search,
}

/// Keep fields edited in a different window unless this one changed them.
/// A tab switch alone does not change the default order for future windows.
pub(super) fn merge_preferences(
    saved: &GuiPreferences,
    before: &GuiPreferences,
    after: &GuiPreferences,
    sort_changed: Option<SortChange>,
) -> GuiPreferences {
    fn merge<T: PartialEq>(saved: T, before: T, after: T) -> T {
        if before == after { saved } else { after }
    }
    let mut columns = saved.result_columns().to_vec();
    for column in &mut columns {
        let same = |c: &&GuiResultColumnPreference| c.column() == column.column();
        if let Some(old) = before.result_columns().iter().find(same)
            && let Some(new) = after.result_columns().iter().find(same)
        {
            *column = GuiResultColumnPreference::new(
                column.column(),
                merge(column.is_visible(), old.is_visible(), new.is_visible()),
                merge(column.width(), old.width(), new.width()),
            );
        }
    }
    let mut preferences = GuiPreferences::new(
        merge(saved.panel(), before.panel(), after.panel()),
        merge(
            saved.window_geometry(),
            before.window_geometry(),
            after.window_geometry(),
        ),
        if sort_changed == Some(SortChange::Browse) {
            after.sort()
        } else {
            saved.sort()
        },
        columns,
        merge(
            saved.is_metadata_warning_accepted(),
            before.is_metadata_warning_accepted(),
            after.is_metadata_warning_accepted(),
        ),
    )
    .with_search_sort(if sort_changed == Some(SortChange::Search) {
        after.search_sort()
    } else {
        saved.search_sort()
    })
    .with_space_map(merge(
        saved.space_map(),
        before.space_map(),
        after.space_map(),
    ));
    let shortcut = if shortcut::from_preference(before.shortcut())
        != shortcut::from_preference(after.shortcut())
    {
        after.shortcut()
    } else {
        saved.shortcut()
    };
    if let Some(shortcut) = shortcut {
        preferences = preferences.with_shortcut(shortcut);
    }
    preferences
}

impl FFinderGuiState {
    pub(super) fn drive_layout_save(&mut self, ctx: &egui::Context) {
        if let Some(writer) = &self.layout_save.writer {
            if !writer.is_finished() {
                ctx.request_repaint_after(Duration::from_millis(100));
                return;
            }
            self.finish_layout_write();
        }
        let Some(changed) = self.layout_save.changed else {
            return;
        };
        let remaining = DELAY.saturating_sub(changed.elapsed());
        if ctx.input(|i| i.pointer.any_down()) {
            self.layout_save.schedule();
            ctx.request_repaint_after(DELAY);
            return;
        }
        if !remaining.is_zero() {
            ctx.request_repaint_after(remaining);
            return;
        }
        self.layout_save.changed = None;
        if self.profile_path.trim().is_empty() {
            return;
        }
        let path = self.profile_path.clone();
        let preferences = self.gui_preferences();
        let baseline = self.layout_save.baseline.clone();
        match std::thread::Builder::new()
            .name("layout-save".into())
            .spawn(move || {
                let mut profile = read_for_update(&path)?;
                let merged =
                    merge_preferences(profile.gui_preferences(), &baseline, &preferences, None);
                profile.set_gui_preferences(merged);
                write_gui_profile(&path, &profile)?;
                Ok(preferences)
            }) {
            Ok(writer) => {
                self.layout_save.writer = Some(writer);
                ctx.request_repaint_after(Duration::from_millis(100));
            }
            Err(error) => {
                self.profile_issue = Some(GuiProfileIssue {
                    message: format!("could not start saving the layout: {error}"),
                })
            }
        }
    }

    /// Only a profile operation or shutdown waits for outstanding disk I/O.
    pub(super) fn finish_layout_write(&mut self) {
        if let Some(writer) = self.layout_save.writer.take() {
            match writer.join() {
                Ok(Ok(preferences)) => self.layout_save.baseline = preferences,
                Ok(Err(issue)) => self.profile_issue = Some(issue),
                Err(_) => {
                    self.profile_issue = Some(GuiProfileIssue {
                        message: "Saving the layout was interrupted.".into(),
                    })
                }
            }
        }
    }

    pub(super) fn flush_layout(&mut self) {
        self.finish_layout_write();
        if self.layout_save.changed.take().is_some() {
            self.persist_gui_preferences();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_background_layout_save_preserves_preferences_edited_in_another_window() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("profile.ffprofile");
        let mut first = FFinderGuiState::new();
        first.set_profile_path(path.to_string_lossy());
        first.save_bookmark("A", "C:/a");
        let mut second = FFinderGuiState::new();
        second.set_profile_path(path.to_string_lossy());
        second.load_profile();
        first.set_result_column_visible(GuiResultColumn::Kind, true);
        first.set_sort(GuiSortColumn::Size, SortDirection::Descending);
        first.save_bookmark("B", "C:/b");
        second.result_columns[0] = GuiResultColumnPreference::new(GuiResultColumn::Name, true, 407);
        second.layout_save.changed = Some(Instant::now() - DELAY);
        second.drive_layout_save(&egui::Context::default());
        second.finish_layout_write();
        first.set_panel(GuiPanel::Settings);
        first.load_profile();
        assert!(first.result_column_is_visible(GuiResultColumn::Kind));
        assert_eq!(first.result_column_width(GuiResultColumn::Name), Some(407));
        assert_eq!(
            first.sort(),
            Some((GuiSortColumn::Size, SortDirection::Descending))
        );
        assert_eq!(first.bookmarks.len(), 2);
    }

    #[test]
    fn updating_a_profile_holds_a_lock_until_the_edit_is_finished() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("profile.ffprofile");
        let path = path.to_str().unwrap();
        let edit = read_for_update(path).unwrap();
        assert!(read_for_update(path).is_err());
        drop(edit);
        assert!(read_for_update(path).is_ok());
    }

    #[test]
    fn a_background_layout_save_and_a_newer_edit_are_serialized() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("profile.ffprofile");
        let mut state = FFinderGuiState::new();
        state.set_profile_path(path.to_string_lossy());
        let ctx = egui::Context::default();
        let edit = |state: &mut FFinderGuiState, width| {
            state.result_columns[0] =
                GuiResultColumnPreference::new(GuiResultColumn::Name, true, width);
            state.layout_save.changed = Some(Instant::now() - DELAY);
        };
        edit(&mut state, 380);
        state.drive_layout_save(&ctx);
        assert!(state.layout_save.writer.is_some());
        state.finish_layout_write();
        assert_eq!(
            read_for_update(path.to_str().unwrap())
                .unwrap()
                .gui_preferences()
                .result_columns()[0]
                .width(),
            380
        );
        edit(&mut state, 400);
        state.drive_layout_save(&ctx);
        edit(&mut state, 420);
        state.set_search_text("report");
        state.save_current_search_filter("Mine");
        state.flush_layout();
        state.load_profile();
        assert_eq!(state.result_columns[0].width(), 420);
        assert_eq!(state.saved_filters().len(), 1);
        assert!(state.profile_issue().is_none());
    }
}
