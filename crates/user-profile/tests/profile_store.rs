use ffinder_user_profile::{
    Bookmark, FileListEntry, FileListExport, GuiPanelPreference, GuiPreferences, GuiResultColumn,
    GuiResultColumnPreference, GuiSortColumnPreference, GuiSortPreference, ProfileFormatError,
    ProfilePathError, SavedFilter, SortDirectionPreference, UserProfile, UserProfileSettings,
    WindowGeometry, default_profile_path,
};

#[test]
fn history_respects_disabled_privacy_mode_and_capacity() {
    let mut disabled = UserProfile::new(UserProfileSettings::history_disabled());
    disabled.record_search("secret query");
    disabled.record_run("D:/private.txt");

    assert!(disabled.search_history().is_empty());
    assert!(disabled.run_history().is_empty());

    let mut profile = UserProfile::new(UserProfileSettings::history_enabled(2));
    profile.record_search("alpha");
    profile.record_search("beta");
    profile.record_search("alpha");
    profile.record_search("gamma");
    profile.record_run("D:/one.txt");
    profile.record_run("D:/two.txt");
    profile.record_run("D:/one.txt");

    assert_eq!(profile.search_history(), &["gamma", "alpha"]);
    assert_eq!(profile.run_history(), &["D:/one.txt", "D:/two.txt"]);
}

#[test]
fn bookmarks_and_saved_filters_roundtrip_project_owned_text() {
    let mut profile = UserProfile::new(UserProfileSettings::history_enabled(10));
    profile.record_search("kind:rs path:src");
    profile.add_saved_filter(SavedFilter::new("Rust sources", "ext:rs path:src"));
    profile.add_bookmark(Bookmark::new("Workspace", "D:/Projects/FFinder"));

    let encoded = profile.to_project_text();
    assert!(encoded.starts_with("FFINDER-USER-PROFILE\t2\n"));

    let decoded = UserProfile::from_project_text(&encoded).expect("profile text should decode");
    assert_eq!(decoded.search_history(), &["kind:rs path:src"]);
    assert_eq!(decoded.saved_filters(), profile.saved_filters());
    assert_eq!(decoded.bookmarks(), profile.bookmarks());
}

#[test]
fn version_one_profile_migrates_to_default_gui_preferences() {
    let version_one = concat!(
        "FFINDER-USER-PROFILE\t1\n",
        "history_enabled\ttrue\n",
        "history_limit\t10\n",
        "search\trust sources\n",
        "filter\tRust\text:rs\n",
        "bookmark\tWorkspace\tD:/Projects/FFinder\n",
    );

    let profile = UserProfile::from_project_text(version_one).expect("v1 profiles migrate");

    assert_eq!(profile.search_history(), &["rust sources"]);
    assert_eq!(profile.gui_preferences(), &GuiPreferences::default());
    assert_eq!(
        profile.to_project_text().lines().next(),
        Some("FFINDER-USER-PROFILE\t2")
    );
}

#[test]
fn gui_preferences_roundtrip_in_version_two_profile() {
    let mut profile = UserProfile::new(UserProfileSettings::history_disabled());
    let preferences = GuiPreferences::new(
        GuiPanelPreference::Settings,
        Some(WindowGeometry::new(-200, 120, 900, 600)),
        Some(GuiSortPreference::new(
            GuiSortColumnPreference::Path,
            SortDirectionPreference::Descending,
        )),
        vec![
            GuiResultColumnPreference::new(GuiResultColumn::Name, true, 230),
            GuiResultColumnPreference::new(GuiResultColumn::Path, false, 320),
        ],
        true,
    );
    let search_sort = GuiSortPreference::new(
        GuiSortColumnPreference::Size,
        SortDirectionPreference::Ascending,
    );
    profile.set_gui_preferences(
        preferences
            .with_search_sort(Some(search_sort))
            .with_shortcut("Ctrl+Alt+F"),
    );

    let decoded = UserProfile::from_project_text(&profile.to_project_text())
        .expect("v2 GUI preferences should decode");

    assert_eq!(decoded.gui_preferences(), profile.gui_preferences());
}

#[test]
fn older_columns_gain_the_creation_date() {
    let text = concat!(
        "FFINDER-USER-PROFILE\t2\n",
        "history_enabled\tfalse\n",
        "history_limit\t0\n",
        "gui_column\tname\ttrue\t230\n",
        "gui_column\tmodified\tfalse\t110\n",
        "gui_column\tkind\ttrue\t80\n",
    );
    let profile = UserProfile::from_project_text(text).unwrap();
    let expected = [
        GuiResultColumnPreference::new(GuiResultColumn::Name, true, 230),
        GuiResultColumnPreference::new(GuiResultColumn::Modified, false, 130),
        GuiResultColumnPreference::new(GuiResultColumn::Created, false, 130),
        GuiResultColumnPreference::new(GuiResultColumn::Kind, true, 80),
    ];
    assert_eq!(profile.gui_preferences().result_columns(), expected);
    let again = UserProfile::from_project_text(&profile.to_project_text()).unwrap();
    assert_eq!(again.gui_preferences(), profile.gui_preferences());
}

#[test]
fn untouched_old_columns_get_the_new_defaults_and_choices_stay() {
    let profile = |source: &str| {
        let text = format!(
            "FFINDER-USER-PROFILE\t2\nhistory_enabled\tfalse\nhistory_limit\t0\n\
             gui_column\tname\ttrue\t180\ngui_column\tpath\ttrue\t320\n\
             gui_column\tsize\ttrue\t80\ngui_column\tmodified\ttrue\t130\n\
             gui_column\tcreated\ttrue\t130\ngui_column\tkind\ttrue\t80\n\
             gui_column\tsource\t{source}\n"
        );
        UserProfile::from_project_text(&text).unwrap()
    };
    let visible = |profile: &UserProfile| {
        let columns = profile.gui_preferences().result_columns();
        columns.iter().filter(|column| column.is_visible()).count()
    };
    let untouched = profile("true\t120");
    assert_eq!(untouched.gui_preferences(), &GuiPreferences::default());
    assert_eq!(visible(&untouched), 5);
    // The location column is gone. The other choices stay.
    for chosen in ["true\t121", "false\t120"] {
        let profile = profile(chosen);
        assert_eq!(visible(&profile), 6);
        let kind = profile.gui_preferences().result_columns()[5];
        assert_eq!(
            kind,
            GuiResultColumnPreference::new(GuiResultColumn::Kind, true, 140)
        );
    }
}

#[test]
fn profiles_that_used_the_location_column_still_load() {
    let text = "FFINDER-USER-PROFILE\t2\nhistory_enabled\tfalse\nhistory_limit\t0\n\
                gui_sort\tsource\tascending\ngui_search_sort\tsource\tascending\n\
                gui_column\tname\tfalse\t320\ngui_column\tsource\ttrue\t200\n";
    let profile = UserProfile::from_project_text(text).unwrap();
    assert_eq!(profile.gui_preferences(), &GuiPreferences::default());
}

#[test]
fn version_two_rejects_invalid_gui_preference_values() {
    let invalid_panel = concat!(
        "FFINDER-USER-PROFILE\t2\n",
        "history_enabled\tfalse\n",
        "history_limit\t0\n",
        "gui_panel\tlauncher\n",
    );
    let invalid_geometry = concat!(
        "FFINDER-USER-PROFILE\t2\n",
        "history_enabled\tfalse\n",
        "history_limit\t0\n",
        "window_geometry\t0\t0\t0\t600\n",
    );

    assert_eq!(
        UserProfile::from_project_text(invalid_panel).unwrap_err(),
        ProfileFormatError::InvalidField
    );
    assert_eq!(
        UserProfile::from_project_text(invalid_geometry).unwrap_err(),
        ProfileFormatError::InvalidField
    );
}

#[test]
fn file_list_export_import_roundtrips_versioned_rows() {
    let export = FileListExport::new()
        .with_entry(FileListEntry::new(
            "D:/Projects/FFinder/Cargo.toml",
            "folder-root-1",
        ))
        .with_entry(FileListEntry::new("C:/Windows/notepad.exe", "volume:C"));

    let encoded = export.to_project_text();
    assert!(encoded.starts_with("FFINDER-FILE-LIST\t1\n"));

    let decoded = FileListExport::from_project_text(&encoded).expect("file list should decode");
    assert_eq!(decoded.entries(), export.entries());

    let unsupported = encoded.replacen("FFINDER-FILE-LIST\t1", "FFINDER-FILE-LIST\t99", 1);
    assert!(FileListExport::from_project_text(&unsupported).is_err());
}

#[test]
fn default_profile_path_uses_local_app_data_project_directory() {
    let path = default_profile_path(r"C:\Users\Ada\AppData\Local")
        .expect("local app data root should produce a default profile path");

    assert_eq!(
        path,
        std::path::PathBuf::from(r"C:\Users\Ada\AppData\Local")
            .join("FFinder")
            .join("profile.ffprofile")
    );
    assert_eq!(
        default_profile_path("").unwrap_err(),
        ProfilePathError::MissingLocalAppDataRoot
    );
}

#[cfg(windows)]
#[test]
fn relative_profile_base_never_writes_preferences_to_the_working_directory() {
    assert!(default_profile_path("untrusted-relative").is_err());
}

#[test]
fn a_profile_without_visible_columns_shows_the_default_ones() {
    let defaults = GuiPreferences::default();
    let hidden = defaults
        .result_columns()
        .iter()
        .map(|column| GuiResultColumnPreference::new(column.column(), false, column.width()))
        .collect();
    let mut profile = UserProfile::new(UserProfileSettings::history_disabled());
    profile.set_gui_preferences(GuiPreferences::new(
        GuiPanelPreference::Search,
        None,
        None,
        hidden,
        false,
    ));
    let loaded = UserProfile::from_project_text(&profile.to_project_text()).unwrap();
    assert_eq!(
        loaded.gui_preferences().result_columns(),
        defaults.result_columns()
    );
}
