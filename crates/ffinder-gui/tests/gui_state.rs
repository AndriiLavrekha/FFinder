use ffinder_core_model::{ItemId, SnapshotGeneration};
use ffinder_gui::{
    FFinderGuiState, GuiIpcClient, GuiPanel, GuiSearchIssue, GuiServiceError, GuiServiceIssue,
    GuiSortColumn, METADATA_PRIVACY_WARNING, SortDirection,
};
use ffinder_ipc::{
    CURRENT_PROTOCOL_VERSION, CancelRequest, FolderRootFreshness, FolderRootStatus, IpcErrorCode,
    IpcRequest, IpcResponse, PageSpec, SearchRequest, ServiceHealth, StatusResponse,
    VolumeFreshness, VolumeStatus,
};
use ffinder_query_engine::{SearchResultRow, SearchResultSource};
use ffinder_user_profile::{
    Bookmark, GuiPanelPreference, GuiResultColumn, GuiSortColumnPreference, SavedFilter,
    SortDirectionPreference, UserProfile, UserProfileSettings, WindowGeometry,
    default_profile_path,
};

fn temp_gui_path(name: &str) -> std::path::PathBuf {
    let unique = format!(
        "ffinder-gui-{}-{}",
        std::process::id(),
        name.replace([' ', ':', '\\', '/'], "_")
    );
    std::env::temp_dir().join(unique)
}

#[derive(Default)]
struct FakeGuiClient {
    responses: Vec<Result<IpcResponse, GuiServiceError>>,
    requests: Vec<IpcRequest>,
}

impl FakeGuiClient {
    fn new(responses: Vec<Result<IpcResponse, GuiServiceError>>) -> Self {
        Self {
            responses: responses.into_iter().rev().collect(),
            requests: Vec::new(),
        }
    }
}

impl GuiIpcClient for FakeGuiClient {
    fn send(&mut self, request: IpcRequest) -> Result<IpcResponse, GuiServiceError> {
        self.requests.push(request);
        self.responses
            .pop()
            .expect("fake GUI IPC response must be provided")
    }
}

fn negotiate_request() -> IpcRequest {
    IpcRequest::Negotiate {
        client_min_version: CURRENT_PROTOCOL_VERSION,
        client_max_version: CURRENT_PROTOCOL_VERSION,
    }
}

fn negotiated_response() -> Result<IpcResponse, GuiServiceError> {
    Ok(IpcResponse::Negotiated {
        version: CURRENT_PROTOCOL_VERSION,
    })
}

#[test]
fn loads_ready_status_and_indexed_volumes() {
    let mut client = FakeGuiClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::Status(StatusResponse {
            health: ServiceHealth::Ready,
            generation: Some(SnapshotGeneration::new(42)),
            volumes: vec!["C:\\".to_owned()],
            volume_statuses: vec![VolumeStatus::fresh("C:\\")],
            client_sid: "S-1-5-21-gui".to_owned(),
        })),
    ]);
    let mut state = FFinderGuiState::new();

    state.refresh_status(&mut client);

    assert_eq!(
        client.requests,
        vec![negotiate_request(), IpcRequest::Status]
    );
    assert_eq!(state.status().unwrap().health, ServiceHealth::Ready);
    assert_eq!(
        state.status().unwrap().generation,
        Some(SnapshotGeneration::new(42))
    );
    assert_eq!(state.volumes()[0].root, "C:\\");
    assert_eq!(state.service_issue(), None);
}

#[test]
fn service_unavailable_sets_actionable_issue_without_panicking() {
    let mut client = FakeGuiClient::new(vec![Err(GuiServiceError::service_unavailable(
        "named pipe is not available",
    ))]);
    let mut state = FFinderGuiState::new();

    state.refresh_status(&mut client);

    assert_eq!(
        state.service_issue(),
        Some(&GuiServiceIssue::ServiceUnavailable {
            message: "service unavailable: named pipe is not available; start the FFinder service and retry".to_owned(),
        })
    );
    assert!(state.status().is_none());
}

#[test]
fn rebuild_required_status_is_visible_in_state() {
    let mut client = FakeGuiClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::Status(StatusResponse {
            health: ServiceHealth::RebuildRequired,
            generation: None,
            volumes: vec!["C:\\".to_owned()],
            volume_statuses: vec![VolumeStatus::dirty(
                "C:\\",
                VolumeFreshness::RebuildRequired,
                "journal-mismatch",
            )],
            client_sid: "S-1-5-21-gui".to_owned(),
        })),
    ]);
    let mut state = FFinderGuiState::new();

    state.refresh_status(&mut client);

    assert_eq!(
        state.service_issue(),
        Some(&GuiServiceIssue::RebuildRequired {
            message: "index rebuild required".to_owned(),
        })
    );
    assert_eq!(
        state.volumes()[0].freshness,
        VolumeFreshness::RebuildRequired
    );
}

#[test]
fn dirty_volume_status_is_visible_as_stale_index_issue() {
    let mut client = FakeGuiClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::Status(StatusResponse {
            health: ServiceHealth::Ready,
            generation: Some(SnapshotGeneration::new(11)),
            volumes: vec!["C:\\".to_owned()],
            volume_statuses: vec![VolumeStatus::dirty(
                "C:\\",
                VolumeFreshness::Dirty,
                "checkpoint-behind",
            )],
            client_sid: "S-1-5-21-gui".to_owned(),
        })),
    ]);
    let mut state = FFinderGuiState::new();

    state.refresh_status(&mut client);

    assert_eq!(
        state.service_issue(),
        Some(&GuiServiceIssue::StaleIndex {
            message: "index is stale or replaying".to_owned(),
        })
    );
}

#[test]
fn loads_folder_roots_for_settings_surface() {
    let mut client = FakeGuiClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::FolderRoots {
            roots: vec![
                FolderRootStatus::stale("folder-root-1", "D:/shared", "recursive scan"),
                FolderRootStatus::offline(
                    "offline-root",
                    "Z:/share",
                    "folder root is not available",
                ),
            ],
        }),
    ]);
    let mut state = FFinderGuiState::new();

    state.refresh_folder_roots(&mut client);

    assert_eq!(
        client.requests,
        vec![negotiate_request(), IpcRequest::FolderRoots]
    );
    assert_eq!(state.folder_roots()[0].id, "folder-root-1");
    assert_eq!(
        state.folder_roots()[0].freshness,
        FolderRootFreshness::Stale
    );
    assert_eq!(
        state.folder_roots()[0].detail.as_deref(),
        Some("recursive scan")
    );
    assert_eq!(
        state.folder_roots()[1].freshness,
        FolderRootFreshness::Offline
    );
    assert_eq!(
        state.folder_roots()[1].detail.as_deref(),
        Some("folder root is not available")
    );
}

fn connected_gui_state() -> FFinderGuiState {
    let mut client = FakeGuiClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::Status(StatusResponse {
            health: ServiceHealth::Ready,
            generation: Some(SnapshotGeneration::new(1)),
            volumes: vec![],
            volume_statuses: vec![],
            client_sid: "S-1-5-21-gui".to_owned(),
        })),
    ]);
    let mut state = FFinderGuiState::new();
    state.refresh_status(&mut client);
    assert!(state.actions_enabled());
    state
}

#[test]
fn combined_refresh_does_not_request_folder_roots_after_status_disconnects() {
    let mut client = FakeGuiClient::new(vec![Err(GuiServiceError::service_unavailable(
        "named pipe is not available",
    ))]);
    let mut state = FFinderGuiState::new();

    state.refresh_status_and_folder_roots(&mut client);

    assert_eq!(client.requests, vec![negotiate_request()]);
    assert!(!state.actions_enabled());
}

#[test]
fn adds_folder_root_through_the_service_and_retains_returned_status() {
    let mut client = FakeGuiClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::FolderRootChanged {
            root: FolderRootStatus::stale("docs", "D:/docs", "configured; scan required"),
        }),
    ]);
    let mut state = connected_gui_state();

    state.add_folder_root(&mut client, "docs", "D:/docs");

    assert_eq!(
        client.requests,
        vec![
            negotiate_request(),
            IpcRequest::FolderRootAdd {
                id: "docs".to_owned(),
                path: "D:/docs".to_owned(),
            },
        ]
    );
    assert_eq!(
        state.folder_roots()[0].freshness,
        FolderRootFreshness::Stale
    );
    assert_eq!(
        state.folder_roots()[0].detail.as_deref(),
        Some("configured; scan required")
    );
    assert_eq!(state.folder_root_issue(), None);
}

#[test]
fn removes_folder_root_through_the_service_and_updates_the_settings_list() {
    let mut state = connected_gui_state();
    let mut initial = FakeGuiClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::FolderRoots {
            roots: vec![FolderRootStatus::fresh("docs", "D:/docs")],
        }),
    ]);
    state.refresh_folder_roots(&mut initial);
    let mut client = FakeGuiClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::FolderRootRemoved {
            id: "docs".to_owned(),
        }),
    ]);

    state.remove_folder_root(&mut client, "docs");

    assert_eq!(
        client.requests,
        vec![
            negotiate_request(),
            IpcRequest::FolderRootRemove {
                id: "docs".to_owned(),
            },
        ]
    );
    assert!(state.folder_roots().is_empty());
    assert_eq!(state.folder_root_issue(), None);
}

#[test]
fn remove_rejects_a_changed_root_response_and_retains_local_root_state() {
    let mut state = connected_gui_state();
    let mut initial = FakeGuiClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::FolderRoots {
            roots: vec![FolderRootStatus::fresh("docs", "D:/docs")],
        }),
    ]);
    state.refresh_folder_roots(&mut initial);
    let mut client = FakeGuiClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::FolderRootChanged {
            root: FolderRootStatus::stale("docs", "D:/docs", "unexpected response"),
        }),
    ]);

    state.remove_folder_root(&mut client, "docs");

    assert_eq!(
        state.folder_roots(),
        &[FolderRootStatus::fresh("docs", "D:/docs")]
    );
    assert_eq!(
        state.folder_root_issue(),
        Some(
            "could not remove folder root: service returned an unexpected response; refresh the root list and retry"
        )
    );
}

#[test]
fn remove_rejects_a_response_for_a_different_root_and_retains_local_root_state() {
    let mut state = connected_gui_state();
    let original_roots = vec![
        FolderRootStatus::fresh("docs", "D:/docs"),
        FolderRootStatus::offline("archive", "Z:/archive", "share unavailable"),
    ];
    let mut initial = FakeGuiClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::FolderRoots {
            roots: original_roots.clone(),
        }),
    ]);
    state.refresh_folder_roots(&mut initial);
    let mut client = FakeGuiClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::FolderRootRemoved {
            id: "archive".to_owned(),
        }),
    ]);

    state.remove_folder_root(&mut client, "docs");

    assert_eq!(state.folder_roots(), original_roots.as_slice());
    assert_eq!(
        state.folder_root_issue(),
        Some(
            "could not remove folder root: service responded for a different root; refresh the root list and retry"
        )
    );
}

#[test]
fn force_rebuilds_folder_root_through_the_service_and_preserves_offline_detail() {
    let mut state = connected_gui_state();
    let mut client = FakeGuiClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::FolderRootRebuilt {
            root: FolderRootStatus::offline("archive", "Z:/archive", "share is unavailable"),
            generation: SnapshotGeneration::new(9),
            indexed_entries: 0,
        }),
    ]);

    state.rebuild_folder_root(&mut client, "archive");

    assert_eq!(
        client.requests,
        vec![
            negotiate_request(),
            IpcRequest::FolderRootRebuild {
                id: "archive".to_owned(),
                force: true,
            },
        ]
    );
    assert_eq!(
        state.folder_roots()[0].freshness,
        FolderRootFreshness::Offline
    );
    assert_eq!(
        state.folder_roots()[0].detail.as_deref(),
        Some("share is unavailable")
    );
}

#[test]
fn rebuild_rejects_a_response_for_a_different_root_and_retains_local_root_state() {
    let mut state = connected_gui_state();
    let original = FolderRootStatus::fresh("docs", "D:/docs");
    let mut initial = FakeGuiClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::FolderRoots {
            roots: vec![original.clone()],
        }),
    ]);
    state.refresh_folder_roots(&mut initial);
    let mut client = FakeGuiClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::FolderRootRebuilt {
            root: FolderRootStatus::stale("archive", "Z:/archive", "wrong root"),
            generation: SnapshotGeneration::new(9),
            indexed_entries: 0,
        }),
    ]);

    state.rebuild_folder_root(&mut client, "docs");

    assert_eq!(state.folder_roots(), &[original]);
    assert_eq!(
        state.folder_root_issue(),
        Some(
            "could not rebuild folder root: service responded for a different root; refresh the root list and retry"
        )
    );
}

#[test]
fn folder_root_action_failure_has_a_safe_retry_message() {
    let mut state = connected_gui_state();
    let mut client = FakeGuiClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::Error {
            code: IpcErrorCode::AlreadyExists,
            message: "folder root id already exists".to_owned(),
        }),
    ]);

    state.add_folder_root(&mut client, "docs", "D:/docs");

    assert_eq!(
        state.folder_root_issue(),
        Some(
            "could not add folder root: folder root id already exists; refresh the root list, correct the input, and retry"
        )
    );
}

#[test]
fn folder_root_actions_do_not_send_requests_while_service_actions_are_disabled() {
    let mut state = FFinderGuiState::new();
    let mut client = FakeGuiClient::default();

    state.add_folder_root(&mut client, "docs", "D:/docs");

    assert!(client.requests.is_empty());
    assert_eq!(
        state.folder_root_issue(),
        Some("service is not connected; reconnect before managing folder roots")
    );
}

#[test]
fn folder_root_transport_failure_disconnects_and_gates_later_actions() {
    let mut state = connected_gui_state();
    let mut failing = FakeGuiClient::new(vec![
        negotiated_response(),
        Err(GuiServiceError::service_unavailable(
            "named pipe is not available",
        )),
    ]);

    state.add_folder_root(&mut failing, "docs", "D:/docs");

    assert!(!state.actions_enabled());
    assert_eq!(
        state.folder_root_issue(),
        Some(
            "could not add folder root: service unavailable: named pipe is not available; reconnect and retry"
        )
    );

    let mut later_action = FakeGuiClient::default();
    state.remove_folder_root(&mut later_action, "docs");
    assert!(later_action.requests.is_empty());
}

#[test]
fn refreshing_folder_roots_clears_a_resolved_action_error() {
    let mut state = connected_gui_state();
    let mut failing = FakeGuiClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::Error {
            code: IpcErrorCode::AlreadyExists,
            message: "folder root id already exists".to_owned(),
        }),
    ]);
    state.add_folder_root(&mut failing, "docs", "D:/docs");
    let mut refresh = FakeGuiClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::FolderRoots {
            roots: vec![FolderRootStatus::fresh("docs", "D:/docs")],
        }),
    ]);

    state.refresh_folder_roots(&mut refresh);

    assert_eq!(state.folder_root_issue(), None);
    assert_eq!(
        state.folder_roots()[0].freshness,
        FolderRootFreshness::Fresh
    );
}

#[test]
fn search_maps_path_rows_to_table_ready_results() {
    let mut client = FakeGuiClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::Search {
            generation: SnapshotGeneration::new(7),
            rows: vec![
                SearchResultRow::new(ItemId::new(1), "C:/src/main.rs"),
                SearchResultRow::new(ItemId::new(2), "C:/docs/readme.md"),
            ],
            next_offset: Some(50),
        }),
    ]);
    let mut state = FFinderGuiState::new();
    state.set_search_text("src ext:rs");

    state.run_search(&mut client);

    assert_eq!(
        client.requests,
        vec![
            negotiate_request(),
            IpcRequest::Search(SearchRequest {
                query: "src ext:rs".to_owned(),
                page: PageSpec {
                    offset: 0,
                    limit: 50,
                },
                cancellation_id: Some(format!("gui-search-{}-1", std::process::id())),
                sort: Some(ffinder_query_engine::SortOrder {
                    field: GuiSortColumn::Relevance,
                    descending: false,
                }),
            }),
        ]
    );
    assert_eq!(state.search_results()[0].name, "main.rs");
    assert_eq!(state.search_results()[0].path, "C:/src/main.rs");
    assert_eq!(state.search_results()[0].size_text, "unknown");
    assert_eq!(state.search_results()[0].modified_text, "unknown");
    assert_eq!(state.search_results()[0].kind_text, "unknown");
    assert_eq!(state.next_offset(), Some(50));
    assert_eq!(state.search_issue(), None);
}

#[test]
fn search_maps_folder_source_to_table_ready_result() {
    let mut client = FakeGuiClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::Search {
            generation: SnapshotGeneration::new(7),
            rows: vec![SearchResultRow::new_with_source(
                ItemId::new(1),
                "D:/shared/report.txt",
                SearchResultSource::folder_root("folder-root-1"),
            )],
            next_offset: None,
        }),
    ]);
    let mut state = FFinderGuiState::new();
    state.set_search_text("report");

    state.run_search(&mut client);

    assert_eq!(state.search_results()[0].source_text, "folder-root-1");
}

#[test]
fn a_new_order_is_requested_from_the_service_and_keeps_the_selected_file() {
    let page = |paths: [&str; 2]| {
        Ok(IpcResponse::Search {
            generation: SnapshotGeneration::new(7),
            rows: paths
                .iter()
                .map(|path| SearchResultRow::new(ItemId::new(1), *path))
                .collect(),
            next_offset: Some(2),
        })
    };
    let mut client = FakeGuiClient::new(vec![
        negotiated_response(),
        page(["C:/src/zeta.rs", "C:/src/alpha.rs"]),
    ]);
    let mut state = FFinderGuiState::new();
    state.set_search_text("src");
    state.set_sort(GuiSortColumn::Size, SortDirection::Descending);
    state.run_search(&mut client);
    let Some(IpcRequest::Search(request)) = client.requests.last() else {
        panic!("expected a search");
    };
    assert_eq!(
        request.sort,
        Some(ffinder_query_engine::SortOrder {
            field: GuiSortColumn::Size,
            descending: true
        })
    );
    // Rows keep the order of the service, which covers every match.
    assert_eq!(state.search_results()[0].name, "zeta.rs");
    state.select_next_result();
    state.set_sort(GuiSortColumn::Name, SortDirection::Ascending);
    assert_eq!(state.selected_result_path(), Some("C:/src/zeta.rs"));
    // A page of the previous order must not be added to the new one.
    assert_eq!(state.next_offset(), None);
}

#[test]
fn invalid_query_and_permission_denied_are_mapped_for_display() {
    let mut client = FakeGuiClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::Error {
            code: IpcErrorCode::InvalidQuery,
            message: "invalid query: InvalidNumber".to_owned(),
        }),
    ]);
    let mut state = FFinderGuiState::new();
    state.set_search_text("size:abc");

    state.run_search(&mut client);

    assert_eq!(
        state.search_issue(),
        Some(&GuiSearchIssue::InvalidQuery {
            message: "invalid query: InvalidNumber".to_owned(),
        })
    );

    let mut client = FakeGuiClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::Error {
            code: IpcErrorCode::PermissionDenied,
            message: "not authorized".to_owned(),
        }),
    ]);
    state.run_search(&mut client);

    assert_eq!(
        state.search_issue(),
        Some(&GuiSearchIssue::PermissionDenied {
            message: "not authorized".to_owned(),
        })
    );
}

#[test]
fn cancelling_active_search_sends_cancel_request_and_updates_state() {
    let mut client = FakeGuiClient::new(vec![Ok(IpcResponse::Cancelled)]);
    let mut state = FFinderGuiState::new();
    state.mark_search_in_progress_for_test("gui-search-9");

    state.cancel_search(&mut client);

    assert_eq!(
        client.requests,
        vec![IpcRequest::Cancel(CancelRequest {
            cancellation_id: "gui-search-9".to_owned(),
        })]
    );
    assert_eq!(state.search_issue(), Some(&GuiSearchIssue::Cancelled));
    assert!(!state.is_searching());
}

#[test]
fn system_wide_metadata_warning_is_present_until_accepted() {
    let mut state = FFinderGuiState::new();

    assert!(state.should_show_metadata_warning());
    assert!(METADATA_PRIVACY_WARNING.contains("not filtered by Windows folder permissions"));

    state.accept_metadata_warning();

    assert!(!state.should_show_metadata_warning());
}

#[test]
fn loads_local_profile_filters_and_bookmarks_without_ipc() {
    let profile_path = temp_gui_path("loads_local_profile_filters_and_bookmarks.profile");
    let mut profile = UserProfile::new(UserProfileSettings::history_enabled(10));
    profile.add_saved_filter(SavedFilter::new("Rust sources", "ext:rs path:src"));
    profile.add_bookmark(Bookmark::new("Workspace", "D:/depot/FFinder"));
    std::fs::write(&profile_path, profile.to_project_text()).expect("profile writes");

    let mut state = FFinderGuiState::new();
    let client = FakeGuiClient::default();
    state.set_profile_path(profile_path.to_string_lossy());

    state.load_profile();

    assert!(client.requests.is_empty());
    assert_eq!(state.profile_issue(), None);
    assert_eq!(state.saved_filters()[0].name, "Rust sources");
    assert_eq!(state.saved_filters()[0].query, "ext:rs path:src");
    assert_eq!(state.bookmarks()[0].name, "Workspace");
    assert_eq!(state.bookmarks()[0].path, "D:/depot/FFinder");
    let _ = std::fs::remove_file(profile_path);
}

#[test]
fn saves_current_search_filter_and_bookmark_to_explicit_profile_file() {
    let profile_path = temp_gui_path("saves_current_search_filter_and_bookmark.profile");
    let _ = std::fs::remove_file(&profile_path);

    let mut state = FFinderGuiState::new();
    state.set_profile_path(profile_path.to_string_lossy());
    state.set_search_text("ext:rs path:src");

    state.save_current_search_filter("Rust sources");
    state.save_bookmark("Workspace", "D:/depot/FFinder");

    assert_eq!(state.profile_issue(), None);
    assert_eq!(state.saved_filters()[0].name, "Rust sources");
    assert_eq!(state.bookmarks()[0].name, "Workspace");

    let stored = std::fs::read_to_string(&profile_path).expect("profile should be persisted");
    let decoded = UserProfile::from_project_text(&stored).expect("profile should decode");
    assert_eq!(decoded.saved_filters()[0].name(), "Rust sources");
    assert_eq!(decoded.saved_filters()[0].query(), "ext:rs path:src");
    assert_eq!(decoded.bookmarks()[0].name(), "Workspace");
    assert_eq!(decoded.bookmarks()[0].path(), "D:/depot/FFinder");
    let _ = std::fs::remove_file(profile_path);
}

#[test]
fn user_driven_gui_preferences_save_to_the_configured_profile() {
    let profile_path = temp_gui_path("user_driven_gui_preferences.profile");
    let _ = std::fs::remove_file(&profile_path);
    let mut state = FFinderGuiState::new();
    state.set_profile_path(profile_path.to_string_lossy());

    state.set_panel(GuiPanel::Settings);
    state.set_sort(GuiSortColumn::Path, SortDirection::Descending);
    state.set_result_column_visible(GuiResultColumn::Source, false);
    state.set_window_geometry(Some(WindowGeometry::new(-20, 40, 880, 620)));
    state.accept_metadata_warning();

    let decoded = UserProfile::from_project_text(
        &std::fs::read_to_string(&profile_path).expect("GUI preferences should persist"),
    )
    .expect("persisted GUI profile should decode");
    let preferences = decoded.gui_preferences();
    assert_eq!(preferences.panel(), GuiPanelPreference::Settings);
    assert_eq!(
        preferences.sort().expect("sort should persist").column(),
        GuiSortColumnPreference::Path
    );
    assert_eq!(
        preferences.sort().expect("sort should persist").direction(),
        SortDirectionPreference::Descending
    );
    assert_eq!(
        preferences.window_geometry(),
        Some(WindowGeometry::new(-20, 40, 880, 620))
    );
    assert!(preferences.is_metadata_warning_accepted());
    assert!(
        preferences
            .result_columns()
            .iter()
            .any(|column| column.column() == GuiResultColumn::Source && !column.is_visible())
    );
    let _ = std::fs::remove_file(profile_path);
}

#[test]
fn the_file_list_and_searches_remember_their_own_order() {
    let profile_path = temp_gui_path("separate_orders.profile");
    let _ = std::fs::remove_file(&profile_path);
    let mut state = FFinderGuiState::new();
    state.set_profile_path(profile_path.to_string_lossy());
    let size = Some((GuiSortColumn::Size, SortDirection::Descending));
    let name = Some((GuiSortColumn::Name, SortDirection::Ascending));

    state.set_sort(GuiSortColumn::Size, SortDirection::Descending);
    state.set_search_text("report");
    // A sorted file list must not hide the best matches.
    assert_eq!(state.sort(), None);
    state.set_sort(GuiSortColumn::Name, SortDirection::Ascending);

    let mut state = FFinderGuiState::new();
    state.set_profile_path(profile_path.to_string_lossy());
    state.load_profile();
    assert_eq!(state.sort(), size);
    state.set_search_text("report");
    assert_eq!(state.sort(), name);
    let _ = std::fs::remove_file(profile_path);
}

#[test]
fn loading_a_version_one_profile_applies_deterministic_gui_defaults() {
    let profile_path = temp_gui_path("loads_v1_profile_gui_defaults.profile");
    std::fs::write(
        &profile_path,
        "FFINDER-USER-PROFILE\t1\nhistory_enabled\tfalse\nhistory_limit\t0\n",
    )
    .expect("v1 profile writes");
    let mut state = FFinderGuiState::new();
    state.set_profile_path(profile_path.to_string_lossy());

    state.load_profile();

    assert_eq!(state.profile_issue(), None);
    assert_eq!(state.panel(), GuiPanel::Search);
    assert_eq!(state.sort(), None);
    assert!(!state.is_metadata_warning_accepted());
    assert!(state.result_column_is_visible(GuiResultColumn::Name));
    assert_eq!(state.window_geometry(), None);
    let _ = std::fs::remove_file(profile_path);
}

#[test]
fn invalid_profile_does_not_replace_active_gui_preferences() {
    let profile_path = temp_gui_path("invalid_gui_preferences.profile");
    std::fs::write(
        &profile_path,
        "FFINDER-USER-PROFILE\t2\nhistory_enabled\tfalse\nhistory_limit\t0\ngui_panel\tinvalid\n",
    )
    .expect("invalid profile writes");
    let mut state = FFinderGuiState::new();
    state.set_panel(GuiPanel::Diagnostics);
    state.set_profile_path(profile_path.to_string_lossy());

    state.load_profile();

    assert!(state.profile_issue().is_some());
    assert_eq!(state.panel(), GuiPanel::Diagnostics);
    let _ = std::fs::remove_file(profile_path);
}

#[test]
fn startup_loads_existing_default_profile_without_creating_a_second_preferences_file() {
    let local_app_data = temp_gui_path("default_profile_local_app_data");
    let profile_path = default_profile_path(&local_app_data).expect("default profile path");
    let mut profile = UserProfile::new(UserProfileSettings::history_disabled());
    profile.set_gui_preferences(ffinder_user_profile::GuiPreferences::new(
        GuiPanelPreference::Settings,
        None,
        None,
        ffinder_user_profile::GuiPreferences::default()
            .result_columns()
            .to_vec(),
        false,
    ));
    std::fs::create_dir_all(profile_path.parent().expect("profile directory"))
        .expect("profile directory writes");
    std::fs::write(&profile_path, profile.to_project_text()).expect("default profile writes");
    let mut state = FFinderGuiState::new();

    state.load_default_profile_from(&local_app_data);

    assert_eq!(state.profile_path(), profile_path.to_string_lossy());
    assert_eq!(state.panel(), GuiPanel::Settings);
    assert_eq!(state.profile_issue(), None);
    let _ = std::fs::remove_file(profile_path);
    let _ = std::fs::remove_dir_all(local_app_data);
}

#[test]
fn transport_failure_enters_disconnected_and_schedules_retry() {
    let mut state = FFinderGuiState::new();
    let mut failing = FakeGuiClient::new(vec![Err(GuiServiceError::service_unavailable(
        "named pipe is not available",
    ))]);
    state.refresh_status(&mut failing);
    assert_eq!(
        state.connection_state(),
        ffinder_gui::ConnectionState::Disconnected
    );
    // First failure: retry due after the initial one-second backoff.
    assert!(!state.retry_due(std::time::Duration::from_millis(200)));
    assert!(state.retry_due(std::time::Duration::from_secs(3)));

    // Repeated failures double the backoff.
    let mut failing = FakeGuiClient::new(vec![Err(GuiServiceError::service_unavailable(
        "named pipe is not available",
    ))]);
    state.refresh_status(&mut failing);
    assert!(!state.retry_due(std::time::Duration::from_secs(1)));
    assert!(state.retry_due(std::time::Duration::from_secs(2)));
}

#[test]
fn successful_status_returns_to_connected_and_resets_backoff() {
    let mut state = FFinderGuiState::new();
    let mut failing = FakeGuiClient::new(vec![Err(GuiServiceError::service_unavailable(
        "named pipe is not available",
    ))]);
    state.refresh_status(&mut failing);
    assert_eq!(
        state.connection_state(),
        ffinder_gui::ConnectionState::Disconnected
    );

    let mut healthy = FakeGuiClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::Status(StatusResponse {
            health: ServiceHealth::Ready,
            generation: Some(SnapshotGeneration::new(7)),
            volumes: vec![],
            volume_statuses: vec![],
            client_sid: "S-1-5-21-gui".to_owned(),
        })),
    ]);
    state.refresh_status(&mut healthy);
    assert_eq!(
        state.connection_state(),
        ffinder_gui::ConnectionState::Connected
    );
    assert!(state.retry_due(std::time::Duration::from_secs(1)));
    assert!(state.connection_banner().is_none());
}

#[test]
fn rebuild_required_health_maps_to_rebuilding_banner() {
    let mut state = FFinderGuiState::new();
    let mut client = FakeGuiClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::Status(StatusResponse {
            health: ServiceHealth::RebuildRequired,
            generation: None,
            volumes: vec![],
            volume_statuses: vec![],
            client_sid: "S-1-5-21-gui".to_owned(),
        })),
    ]);
    state.refresh_status(&mut client);
    assert_eq!(
        state.connection_state(),
        ffinder_gui::ConnectionState::Rebuilding
    );
    assert!(state.connection_banner().is_some());
    assert!(state.actions_enabled());
}

#[test]
fn actions_are_disabled_while_disconnected() {
    let mut state = FFinderGuiState::new();
    let mut failing = FakeGuiClient::new(vec![Err(GuiServiceError::service_unavailable(
        "named pipe is not available",
    ))]);
    state.refresh_status(&mut failing);
    assert!(!state.actions_enabled());
    assert!(state.connection_banner().is_some());
}

fn status_response(health: ServiceHealth) -> Result<IpcResponse, GuiServiceError> {
    Ok(IpcResponse::Status(StatusResponse {
        health,
        generation: Some(SnapshotGeneration::new(3)),
        volumes: vec![],
        volume_statuses: vec![],
        client_sid: "S-1-5-21-gui".to_owned(),
    }))
}

fn folder_root(id: &str, path: &str, freshness: FolderRootFreshness) -> FolderRootStatus {
    FolderRootStatus {
        id: id.to_owned(),
        path: path.to_owned(),
        freshness,
        detail: None,
    }
}

#[test]
fn starting_health_maps_to_starting_state_distinct_from_connected() {
    let mut state = FFinderGuiState::new();
    let mut client = FakeGuiClient::new(vec![
        negotiated_response(),
        status_response(ServiceHealth::Starting),
    ]);

    state.refresh_status(&mut client);

    assert_eq!(
        state.connection_state(),
        ffinder_gui::ConnectionState::Starting
    );
    assert!(state.connection_banner().is_some());
    assert!(state.connection_next_action().is_some());
    // The service answers, so service-backed actions stay available.
    assert!(state.actions_enabled());
}

#[test]
fn permission_denied_status_disables_actions_and_reports_permission_issue() {
    let mut state = FFinderGuiState::new();
    let mut client = FakeGuiClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::Error {
            code: IpcErrorCode::PermissionDenied,
            message: "client is not authorized".to_owned(),
        }),
    ]);

    state.refresh_status(&mut client);

    assert_eq!(
        state.connection_state(),
        ffinder_gui::ConnectionState::PermissionDenied
    );
    assert_eq!(
        state.service_issue(),
        Some(&GuiServiceIssue::PermissionDenied {
            message: "client is not authorized".to_owned(),
        })
    );
    assert!(!state.actions_enabled());
    assert!(state.connection_next_action().is_some());
}

#[test]
fn repeated_permission_denials_back_off_instead_of_retrying_every_second() {
    let mut state = FFinderGuiState::new();
    let denial = || {
        FakeGuiClient::new(vec![
            negotiated_response(),
            Ok(IpcResponse::Error {
                code: IpcErrorCode::PermissionDenied,
                message: "client is not authorized".to_owned(),
            }),
        ])
    };

    state.refresh_status(&mut denial());
    assert!(state.retry_due(std::time::Duration::from_secs(3)));

    // A service that keeps refusing must not be polled at the initial rate.
    state.refresh_status(&mut denial());
    assert!(!state.retry_due(std::time::Duration::from_secs(1)));
    assert!(state.retry_due(std::time::Duration::from_secs(2)));
}

#[test]
fn regaining_permission_resets_the_backoff() {
    let mut state = FFinderGuiState::new();
    let mut denied = FakeGuiClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::Error {
            code: IpcErrorCode::PermissionDenied,
            message: "client is not authorized".to_owned(),
        }),
    ]);
    state.refresh_status(&mut denied);
    state.refresh_status(&mut FakeGuiClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::Error {
            code: IpcErrorCode::PermissionDenied,
            message: "client is not authorized".to_owned(),
        }),
    ]));

    let mut allowed = FakeGuiClient::new(vec![
        negotiated_response(),
        status_response(ServiceHealth::Ready),
    ]);
    state.refresh_status(&mut allowed);

    assert_eq!(
        state.connection_state(),
        ffinder_gui::ConnectionState::Connected
    );
    assert!(state.retry_due(std::time::Duration::from_secs(1)));
}

#[test]
fn every_connection_state_has_a_distinct_next_action() {
    use ffinder_gui::ConnectionState;

    let states = [
        ConnectionState::Connecting,
        ConnectionState::Starting,
        ConnectionState::Rebuilding,
        ConnectionState::ShuttingDown,
        ConnectionState::Disconnected,
        ConnectionState::PermissionDenied,
    ];
    let actions: Vec<&'static str> = states
        .iter()
        .map(|state| {
            state
                .next_action()
                .expect("non-nominal state advises action")
        })
        .collect();

    let mut unique = actions.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), actions.len(), "next actions must be distinct");
    assert_eq!(ConnectionState::Connected.next_action(), None);
}

#[test]
fn offline_root_is_flagged_without_degrading_the_connection() {
    let mut state = FFinderGuiState::new();
    let mut client = FakeGuiClient::new(vec![
        negotiated_response(),
        status_response(ServiceHealth::Ready),
        negotiated_response(),
        Ok(IpcResponse::FolderRoots {
            roots: vec![
                folder_root("root-c", "C:\\Projects", FolderRootFreshness::Fresh),
                folder_root("root-e", "E:\\Archive", FolderRootFreshness::Offline),
            ],
        }),
    ]);

    state.refresh_status_and_folder_roots(&mut client);

    // The connection itself is healthy; only the one root is degraded.
    assert_eq!(
        state.connection_state(),
        ffinder_gui::ConnectionState::Connected
    );
    assert!(state.connection_banner().is_none());
    assert!(state.actions_enabled());

    let advisories = state.root_advisories();
    assert_eq!(advisories.len(), 1);
    assert_eq!(advisories[0].id, "root-e");
    assert_eq!(advisories[0].path, "E:\\Archive");
    assert_eq!(
        advisories[0].kind,
        ffinder_gui::GuiRootAdvisoryKind::Offline
    );
    assert!(!advisories[0].next_action.is_empty());
}

#[test]
fn stale_root_advises_a_rebuild_distinct_from_offline() {
    let mut state = FFinderGuiState::new();
    let mut client = FakeGuiClient::new(vec![
        negotiated_response(),
        status_response(ServiceHealth::Ready),
        negotiated_response(),
        Ok(IpcResponse::FolderRoots {
            roots: vec![folder_root(
                "root-d",
                "D:\\Media",
                FolderRootFreshness::Stale,
            )],
        }),
    ]);

    state.refresh_status_and_folder_roots(&mut client);

    let advisories = state.root_advisories();
    assert_eq!(advisories.len(), 1);
    assert_eq!(advisories[0].kind, ffinder_gui::GuiRootAdvisoryKind::Stale);
    assert_ne!(
        ffinder_gui::GuiRootAdvisoryKind::Stale.next_action(),
        ffinder_gui::GuiRootAdvisoryKind::Offline.next_action()
    );
}

#[test]
fn fresh_roots_produce_no_advisories() {
    let mut state = FFinderGuiState::new();
    let mut client = FakeGuiClient::new(vec![
        negotiated_response(),
        status_response(ServiceHealth::Ready),
        negotiated_response(),
        Ok(IpcResponse::FolderRoots {
            roots: vec![
                folder_root("root-c", "C:\\Projects", FolderRootFreshness::Fresh),
                folder_root("root-d", "D:\\Media", FolderRootFreshness::Fresh),
            ],
        }),
    ]);

    state.refresh_status_and_folder_roots(&mut client);

    assert!(state.root_advisories().is_empty());
}

#[derive(Default)]
struct FakeShell {
    opened: Vec<String>,
    folders: Vec<String>,
    copied: Vec<String>,
    fail_with: Option<String>,
}

impl ffinder_gui::GuiShell for FakeShell {
    fn open_file(&mut self, path: &str) -> Result<(), String> {
        if let Some(error) = &self.fail_with {
            return Err(error.clone());
        }
        self.opened.push(path.to_owned());
        Ok(())
    }

    fn open_containing_folder(&mut self, path: &str) -> Result<(), String> {
        if let Some(error) = &self.fail_with {
            return Err(error.clone());
        }
        self.folders.push(path.to_owned());
        Ok(())
    }

    fn copy_text(&mut self, text: &str) -> Result<(), String> {
        if let Some(error) = &self.fail_with {
            return Err(error.clone());
        }
        self.copied.push(text.to_owned());
        Ok(())
    }
}

fn searched_gui_state() -> FFinderGuiState {
    let mut client = FakeGuiClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::Search {
            generation: SnapshotGeneration::new(7),
            rows: vec![
                SearchResultRow::new(ItemId::new(1), "C:/src/alpha.rs"),
                SearchResultRow::new(ItemId::new(2), "C:/src/beta.rs"),
                SearchResultRow::new(ItemId::new(3), "C:/src/gamma.rs"),
            ],
            next_offset: None,
        }),
    ]);
    let mut state = FFinderGuiState::new();
    state.set_search_text("src");
    state.run_search(&mut client);
    assert_eq!(state.search_results().len(), 3);
    state
}

#[test]
fn results_start_unselected_and_first_keypress_selects_the_first_row() {
    let mut state = searched_gui_state();
    assert_eq!(state.selected_result(), None);

    state.select_next_result();

    assert_eq!(state.selected_result(), Some(0));
    assert_eq!(state.selected_result_path(), Some("C:/src/alpha.rs"));
}

#[test]
fn keyboard_selection_clamps_at_both_ends_without_wrapping() {
    let mut state = searched_gui_state();

    state.select_next_result();
    state.select_next_result();
    state.select_next_result();
    assert_eq!(state.selected_result(), Some(2));
    // Already on the last row: stay there rather than wrapping to the top.
    state.select_next_result();
    assert_eq!(state.selected_result(), Some(2));

    state.select_previous_result();
    state.select_previous_result();
    assert_eq!(state.selected_result(), Some(0));
    state.select_previous_result();
    assert_eq!(state.selected_result(), Some(0));
}

#[test]
fn a_new_search_clears_the_previous_selection() {
    let mut state = searched_gui_state();
    state.select_next_result();
    assert_eq!(state.selected_result(), Some(0));

    let mut client = FakeGuiClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::Search {
            generation: SnapshotGeneration::new(7),
            rows: vec![SearchResultRow::new(ItemId::new(9), "C:/other/thing.rs")],
            next_offset: None,
        }),
    ]);
    state.set_search_text("other");
    state.run_search(&mut client);

    assert_eq!(state.selected_result(), None);
}

#[test]
fn paging_more_results_keeps_the_current_selection() {
    let mut client = FakeGuiClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::Search {
            generation: SnapshotGeneration::new(7),
            rows: vec![
                SearchResultRow::new(ItemId::new(1), "C:/src/alpha.rs"),
                SearchResultRow::new(ItemId::new(2), "C:/src/beta.rs"),
            ],
            next_offset: Some(2),
        }),
        negotiated_response(),
        Ok(IpcResponse::Search {
            generation: SnapshotGeneration::new(7),
            rows: vec![SearchResultRow::new(ItemId::new(3), "C:/src/gamma.rs")],
            next_offset: None,
        }),
    ]);
    let mut state = FFinderGuiState::new();
    state.set_search_text("src");
    state.run_search(&mut client);
    state.select_next_result();
    state.select_next_result();
    assert_eq!(state.selected_result(), Some(1));

    state.load_next_page(&mut client);

    assert_eq!(state.selected_result(), Some(1));
    assert_eq!(state.selected_result_path(), Some("C:/src/beta.rs"));
}

#[test]
fn enter_opens_the_selected_result_through_the_shell() {
    let mut state = searched_gui_state();
    let mut shell = FakeShell::default();
    state.select_next_result();
    state.select_next_result();

    state.activate_selected_result(&mut shell, ffinder_gui::GuiResultAction::Open);

    assert_eq!(shell.opened, vec!["C:/src/beta.rs".to_owned()]);
    assert_eq!(state.last_action_issue(), None);
}

#[test]
fn open_containing_folder_and_copy_path_act_on_the_selected_result() {
    let mut state = searched_gui_state();
    let mut shell = FakeShell::default();
    state.select_next_result();

    state.activate_selected_result(
        &mut shell,
        ffinder_gui::GuiResultAction::OpenContainingFolder,
    );
    state.activate_selected_result(&mut shell, ffinder_gui::GuiResultAction::CopyPath);

    assert_eq!(shell.folders, vec!["C:/src/alpha.rs".to_owned()]);
    assert_eq!(shell.copied, vec!["C:/src/alpha.rs".to_owned()]);
}

#[test]
fn activating_without_a_selection_does_nothing() {
    let mut state = searched_gui_state();
    let mut shell = FakeShell::default();

    state.activate_selected_result(&mut shell, ffinder_gui::GuiResultAction::Open);

    assert!(shell.opened.is_empty());
    assert_eq!(state.last_action_issue(), None);
}

#[test]
fn a_failing_shell_action_reports_actionable_feedback() {
    let mut state = searched_gui_state();
    let mut shell = FakeShell {
        fail_with: Some("access is denied".to_owned()),
        ..FakeShell::default()
    };
    state.select_next_result();

    state.activate_selected_result(&mut shell, ffinder_gui::GuiResultAction::Open);

    let issue = state.last_action_issue().expect("failure is reported");
    assert!(
        issue.contains("access is denied"),
        "unexpected issue: {issue}"
    );
}

#[test]
fn reopening_the_hud_restores_focus_to_the_search_box_once() {
    let mut state = searched_gui_state();
    state.set_panel(ffinder_gui::GuiPanel::Diagnostics);
    // Startup already consumed its focus request.
    let _ = state.take_search_focus_request();

    state.on_hud_shown();
    assert_eq!(state.panel(), ffinder_gui::GuiPanel::Search);

    assert!(state.take_search_focus_request());
    // One-shot: the next frame must not steal focus again.
    assert!(!state.take_search_focus_request());
}

#[test]
fn hiding_and_reopening_the_hud_keeps_results_and_selection() {
    let mut state = searched_gui_state();
    state.select_next_result();
    state.select_next_result();

    state.on_hud_hidden();
    state.on_hud_shown();

    assert_eq!(state.search_results().len(), 3);
    assert_eq!(state.selected_result(), Some(1));
}

#[test]
fn editing_a_query_disarms_actions_on_previous_results() {
    let mut state = searched_gui_state();
    state.select_next_result();
    state.set_search_text("a different query");
    assert_eq!(state.selected_result_path(), None);
    assert!(state.search_results().is_empty());
    assert_eq!(state.next_offset(), None);
}

#[test]
fn pages_from_a_replaced_snapshot_never_mix_with_the_visible_page() {
    let mut client = FakeGuiClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::Search {
            generation: SnapshotGeneration::new(1),
            rows: vec![SearchResultRow::new(ItemId::new(1), "C:/src/old.rs")],
            next_offset: Some(1),
        }),
        negotiated_response(),
        Ok(IpcResponse::Search {
            generation: SnapshotGeneration::new(2),
            rows: vec![SearchResultRow::new(ItemId::new(2), "C:/src/new.rs")],
            next_offset: None,
        }),
    ]);
    let mut state = FFinderGuiState::new();
    state.set_search_text("src");
    state.run_search(&mut client);
    state.select_next_result();
    state.load_next_page(&mut client);
    assert!(state.search_results().is_empty());
    assert!(state.search_issue().is_some());
    assert_eq!(state.selected_result_path(), None);
    assert_eq!(state.next_offset(), None);
}

#[test]
fn search_actions_are_inactive_while_a_new_response_is_pending() {
    let mut state = searched_gui_state();
    let mut shell = FakeShell::default();
    state.select_next_result();
    state.mark_search_in_progress_for_test("waiting");
    state.activate_selected_result(&mut shell, ffinder_gui::GuiResultAction::Open);
    assert!(shell.opened.is_empty());
}

#[test]
fn folder_summary_counts_offline_roots_without_dumping_private_paths() {
    let mut state = FFinderGuiState::new();
    let mut roots = vec![folder_root("docs", "D:/private", FolderRootFreshness::Stale); 8];
    roots.push(folder_root(
        "usb",
        "Z:/external",
        FolderRootFreshness::Offline,
    ));
    let mut client = FakeGuiClient::new(vec![
        negotiated_response(),
        status_response(ServiceHealth::Ready),
        negotiated_response(),
        Ok(IpcResponse::FolderRoots { roots }),
    ]);
    state.refresh_status_and_folder_roots(&mut client);
    assert_eq!(state.folder_summary(), "9 locations  ·  1 offline");
    assert_eq!(state.root_advisories().len(), 9);
}

#[test]
fn a_completed_empty_query_is_distinct_from_the_initial_screen() {
    let mut state = FFinderGuiState::new();
    assert!(!state.has_completed_search());
    let mut client = FakeGuiClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::Search {
            generation: SnapshotGeneration::new(1),
            rows: vec![],
            next_offset: None,
        }),
    ]);
    state.set_search_text("missing");
    state.run_search(&mut client);
    assert!(state.has_completed_search());
    state.set_search_text("another");
    assert!(!state.has_completed_search());
}

#[test]
fn removing_a_folder_invalidates_actions_and_pages_from_the_old_index() {
    let mut state = searched_gui_state();
    let mut client = FakeGuiClient::new(vec![
        negotiated_response(),
        status_response(ServiceHealth::Ready),
        negotiated_response(),
        Ok(IpcResponse::FolderRootRemoved { id: "docs".into() }),
    ]);
    state.refresh_status(&mut client);
    state.select_next_result();
    state.remove_folder_root(&mut client, "docs");
    assert_eq!(state.folder_root_issue(), None);
    assert!(state.search_results().is_empty());
    assert_eq!(state.selected_result_path(), None);
    assert_eq!(state.search_text(), "src");
}
