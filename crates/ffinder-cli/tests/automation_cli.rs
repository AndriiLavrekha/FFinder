use ffinder_cli::{
    CliCancellationSignal, CliError, CliIpcClient, CliServiceError, EXIT_CANCELLED,
    EXIT_INVALID_QUERY, EXIT_NO_RESULTS, EXIT_PERMISSION_DENIED, EXIT_SERVICE_UNAVAILABLE,
    EXIT_USAGE, RealIpcClient, ScanSnapshot, run_with_ipc, run_with_ipc_and_cancellation,
};
use ffinder_core_model::{ItemId, SnapshotGeneration};
use ffinder_diagnostics::{DiagnosticEvent, DiagnosticRootId, HealthTimeline};
use ffinder_ipc::{
    CURRENT_PROTOCOL_VERSION, CancelRequest, FolderRootStatus, IpcErrorCode, IpcRequest,
    IpcResponse, PageSpec, RebuildRequest, SearchRequest, ServiceCore, ServiceHealth, ServiceState,
    StatusResponse, VolumeFreshness, VolumeStatus,
};
use ffinder_query_engine::{SearchResultRow, SearchResultSource};
use ffinder_winfs_usn::DriveRoot;

fn temp_cli_path(name: &str) -> std::path::PathBuf {
    let unique = format!(
        "ffinder-cli-{}-{}",
        std::process::id(),
        name.replace([' ', ':', '\\', '/'], "_")
    );
    std::env::temp_dir().join(unique)
}

#[derive(Default)]
struct FakeClient {
    responses: Vec<Result<IpcResponse, CliServiceError>>,
    requests: Vec<IpcRequest>,
}

impl FakeClient {
    fn new(responses: Vec<Result<IpcResponse, CliServiceError>>) -> Self {
        Self {
            responses: responses.into_iter().rev().collect(),
            requests: Vec::new(),
        }
    }
}

impl CliIpcClient for FakeClient {
    fn send(&mut self, request: IpcRequest) -> Result<IpcResponse, CliServiceError> {
        self.requests.push(request);
        self.responses
            .pop()
            .expect("fake response must be provided for request")
    }
}

struct TestCancellationSignal {
    cancellation_id: Option<&'static str>,
    cancelled: bool,
}

impl CliCancellationSignal for TestCancellationSignal {
    fn cancellation_id(&self) -> Option<&str> {
        self.cancellation_id
    }

    fn is_cancelled(&self) -> bool {
        self.cancelled
    }
}

fn negotiate_request() -> IpcRequest {
    IpcRequest::Negotiate {
        client_min_version: CURRENT_PROTOCOL_VERSION,
        client_max_version: CURRENT_PROTOCOL_VERSION,
    }
}

fn negotiated_response() -> Result<IpcResponse, CliServiceError> {
    Ok(IpcResponse::Negotiated {
        version: CURRENT_PROTOCOL_VERSION,
    })
}

fn unused_scan(_: &DriveRoot) -> Result<ScanSnapshot, CliError> {
    panic!("scan should not run for IPC command")
}

fn timeline_with_reconciliation(root_id: u64) -> HealthTimeline {
    let mut timeline = HealthTimeline::new();
    timeline.mark_reconcile_succeeded(DiagnosticRootId::assigned(root_id), 1_700_000_000_000);
    timeline
}

#[test]
fn profile_commands_update_local_profile_without_ipc() {
    let profile_path = temp_cli_path("profile_commands_update_local_profile_without_ipc.profile");
    let _ = std::fs::remove_file(&profile_path);
    let profile_arg = profile_path.to_string_lossy().to_string();
    let mut client = FakeClient::default();

    let record = run_with_ipc(
        [
            "ffinder",
            "profile",
            "record-search",
            &profile_arg,
            "ext:rs path:src",
            "--history-limit",
            "3",
            "--output",
            "json",
        ],
        unused_scan,
        &mut client,
    );
    let filter = run_with_ipc(
        [
            "ffinder",
            "profile",
            "add-filter",
            &profile_arg,
            "Rust sources",
            "ext:rs path:src",
            "--output",
            "json",
        ],
        unused_scan,
        &mut client,
    );
    let bookmark = run_with_ipc(
        [
            "ffinder",
            "profile",
            "add-bookmark",
            &profile_arg,
            "Workspace",
            "D:/depot/FFinder",
            "--output",
            "json",
        ],
        unused_scan,
        &mut client,
    );
    let show = run_with_ipc(
        [
            "ffinder",
            "profile",
            "show",
            &profile_arg,
            "--output",
            "json",
        ],
        unused_scan,
        &mut client,
    );

    assert_eq!(record.exit_code, 0);
    assert_eq!(filter.exit_code, 0);
    assert_eq!(bookmark.exit_code, 0);
    assert_eq!(show.exit_code, 0);
    assert!(client.requests.is_empty());
    assert!(
        show.stdout
            .contains("\"search_history\":[\"ext:rs path:src\"]")
    );
    assert!(
        show.stdout.contains(
            "\"saved_filters\":[{\"name\":\"Rust sources\",\"query\":\"ext:rs path:src\"}]"
        )
    );
    assert!(
        show.stdout
            .contains("\"bookmarks\":[{\"name\":\"Workspace\",\"path\":\"D:/depot/FFinder\"}]")
    );

    let stored = std::fs::read_to_string(&profile_path).expect("profile text should be written");
    assert!(stored.starts_with("FFINDER-USER-PROFILE\t2\n"));
    let _ = std::fs::remove_file(profile_path);
}

#[test]
fn profile_default_path_reports_local_app_data_policy_without_ipc() {
    let local_app_data = r"C:\Users\Ada\AppData\Local";
    let mut client = FakeClient::default();

    let outcome = run_with_ipc(
        [
            "ffinder",
            "profile",
            "default-path",
            "--local-app-data",
            local_app_data,
            "--output",
            "json",
        ],
        unused_scan,
        &mut client,
    );

    assert_eq!(outcome.exit_code, 0);
    assert!(client.requests.is_empty());
    assert!(
        outcome
            .stdout
            .contains("\"command\":\"profile default-path\"")
    );
    assert!(
        outcome
            .stdout
            .contains("C:\\\\Users\\\\Ada\\\\AppData\\\\Local\\\\FFinder\\\\profile.ffprofile")
    );
}

#[test]
fn file_list_commands_export_and_import_project_owned_rows_without_ipc() {
    let list_path = temp_cli_path("file_list_commands_export_and_import.fflist");
    let _ = std::fs::remove_file(&list_path);
    let list_arg = list_path.to_string_lossy().to_string();
    let mut client = FakeClient::default();

    let export = run_with_ipc(
        [
            "ffinder",
            "file-list",
            "export",
            &list_arg,
            "--source",
            "manual",
            "D:/depot/FFinder/Cargo.toml",
            "C:/Windows/notepad.exe",
            "--output",
            "json",
        ],
        unused_scan,
        &mut client,
    );
    let import = run_with_ipc(
        [
            "ffinder",
            "file-list",
            "import",
            &list_arg,
            "--output",
            "json",
        ],
        unused_scan,
        &mut client,
    );

    assert_eq!(export.exit_code, 0);
    assert_eq!(import.exit_code, 0);
    assert!(client.requests.is_empty());
    assert!(export.stdout.contains("\"entries\":2"));
    assert!(import.stdout.contains("\"entries\":2"));

    let stored = std::fs::read_to_string(&list_path).expect("file list should be written");
    assert!(stored.starts_with("FFINDER-FILE-LIST\t1\n"));
    assert!(stored.contains("file\tD:/depot/FFinder/Cargo.toml\tmanual\n"));
    let _ = std::fs::remove_file(list_path);
}

#[test]
fn alpha_triage_summarizes_local_issue_inputs_without_ipc() {
    let mut client = FakeClient::default();

    let outcome = run_with_ipc(
        [
            "ffinder",
            "alpha-triage",
            "summarize",
            "--issue",
            "A-1",
            "correctness",
            "critical",
            "query returns stale deleted rows",
            "--issue",
            "A-2",
            "ux",
            "medium",
            "diagnostics label is unclear",
            "--issue",
            "A-3",
            "feature",
            "low",
            "add optional dark mode",
            "--output",
            "json",
        ],
        unused_scan,
        &mut client,
    );

    assert_eq!(outcome.exit_code, 0);
    assert!(client.requests.is_empty());
    assert!(outcome.stderr.is_empty());
    assert!(
        outcome
            .stdout
            .contains("\"command\":\"alpha-triage summarize\"")
    );
    assert!(outcome.stdout.contains("\"issues\":3"));
    assert!(outcome.stdout.contains("\"correctness\":1"));
    assert!(outcome.stdout.contains("\"performance\":0"));
    assert!(outcome.stdout.contains("\"ux\":1"));
    assert!(outcome.stdout.contains("\"packaging\":0"));
    assert!(outcome.stdout.contains("\"feature\":1"));
    assert!(outcome.stdout.contains("\"high_priority\":1"));
    assert!(outcome.stdout.contains("\"blocks_v1_candidate\":true"));
}

#[test]
fn v1_regression_check_reports_local_gates_without_ipc() {
    let mut client = FakeClient::default();

    let outcome = run_with_ipc(
        ["ffinder", "v1-regression", "check", "--output", "json"],
        unused_scan,
        &mut client,
    );

    assert_eq!(outcome.exit_code, 0);
    assert!(client.requests.is_empty());
    assert!(outcome.stderr.is_empty());
    assert!(
        outcome
            .stdout
            .contains("\"command\":\"v1-regression check\"")
    );
    assert!(outcome.stdout.contains("\"status\":\"ok\""));
    assert!(outcome.stdout.contains("\"all_passed\":true"));
    assert!(outcome.stdout.contains("\"gate\":\"query-budget\""));
    assert!(outcome.stdout.contains("\"gate\":\"regex-budget\""));
    assert!(
        outcome
            .stdout
            .contains("\"gate\":\"profile-format-roundtrip\"")
    );
    assert!(
        outcome
            .stdout
            .contains("\"gate\":\"file-list-format-roundtrip\"")
    );
}

#[test]
fn status_human_output_uses_service_status() {
    let mut client = FakeClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::Status(StatusResponse {
            health: ServiceHealth::Ready,
            generation: Some(SnapshotGeneration::new(42)),
            volumes: vec!["C:\\".to_owned()],
            volume_statuses: vec![VolumeStatus::fresh("C:\\")],
            client_sid: "S-1-5-21-test".to_owned(),
        })),
    ]);

    let outcome = run_with_ipc(["ffinder", "status"], unused_scan, &mut client);

    assert_eq!(outcome.exit_code, 0);
    assert_eq!(
        client.requests,
        vec![negotiate_request(), IpcRequest::Status]
    );
    assert!(outcome.stderr.is_empty());
    assert!(outcome.stdout.contains("status=ok\n"));
    assert!(outcome.stdout.contains("command=status\n"));
    assert!(outcome.stdout.contains("health=ready\n"));
    assert!(outcome.stdout.contains("generation=42\n"));
    assert!(outcome.stdout.contains("volumes=1\n"));
}

#[test]
fn status_json_output_is_valid_and_stable() {
    let mut client = FakeClient::new(vec![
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
            client_sid: "S-1-5-21-test".to_owned(),
        })),
    ]);

    let outcome = run_with_ipc(
        ["ffinder", "status", "--output", "json"],
        unused_scan,
        &mut client,
    );

    assert_eq!(outcome.exit_code, 0);
    assert_eq!(
        outcome.stdout,
        concat!(
            "{\"status\":\"ok\",\"command\":\"status\",\"health\":\"rebuild_required\",",
            "\"generation\":null,\"volumes\":[\"C:\\\\\"],",
            "\"volume_statuses\":[{\"root\":\"C:\\\\\",\"freshness\":\"rebuild_required\",",
            "\"dirty_reason\":\"journal-mismatch\"}],\"client_sid\":\"S-1-5-21-test\"}\n"
        )
    );
}

#[test]
fn volumes_csv_output_escapes_delimiters_quotes_and_newlines() {
    let mut client = FakeClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::Status(StatusResponse {
            health: ServiceHealth::Ready,
            generation: Some(SnapshotGeneration::new(1)),
            volumes: vec!["C:\\".to_owned()],
            volume_statuses: vec![VolumeStatus::dirty(
                "C:\\",
                VolumeFreshness::Dirty,
                "needs \"operator\", review\nsoon",
            )],
            client_sid: "S-1-5-21-test".to_owned(),
        })),
    ]);

    let outcome = run_with_ipc(
        ["ffinder", "volumes", "--output", "csv"],
        unused_scan,
        &mut client,
    );

    assert_eq!(outcome.exit_code, 0);
    assert_eq!(
        outcome.stdout,
        "root,freshness,dirty_reason\nC:\\,dirty,\"needs \"\"operator\"\", review\nsoon\"\n"
    );
}

#[test]
fn folders_json_output_lists_stale_and_offline_roots() {
    let mut client = FakeClient::new(vec![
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

    let outcome = run_with_ipc(
        ["ffinder", "folders", "--output", "json"],
        unused_scan,
        &mut client,
    );

    assert_eq!(outcome.exit_code, 0);
    assert_eq!(
        client.requests,
        vec![negotiate_request(), IpcRequest::FolderRoots]
    );
    assert_eq!(
        outcome.stdout,
        concat!(
            "{\"status\":\"ok\",\"command\":\"folders\",\"roots\":[",
            "{\"id\":\"folder-root-1\",\"path\":\"D:/shared\",\"freshness\":\"stale\",\"detail\":\"recursive scan\"},",
            "{\"id\":\"offline-root\",\"path\":\"Z:/share\",\"freshness\":\"offline\",",
            "\"detail\":\"folder root is not available\"}]}\n"
        )
    );
}

#[test]
fn folders_add_sends_service_request_and_reports_acceptance() {
    let mut client = FakeClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::FolderRootChanged {
            root: FolderRootStatus::stale(
                "docs-root",
                "D:/shared/docs",
                "configured; scan required",
            ),
        }),
    ]);

    let outcome = run_with_ipc(
        [
            "ffinder",
            "folders",
            "add",
            "docs-root",
            "D:/shared/docs",
            "--output",
            "json",
        ],
        unused_scan,
        &mut client,
    );

    assert_eq!(outcome.exit_code, 0);
    assert_eq!(
        client.requests,
        vec![
            negotiate_request(),
            IpcRequest::FolderRootAdd {
                id: "docs-root".to_owned(),
                path: "D:/shared/docs".to_owned(),
            }
        ]
    );
    assert_eq!(
        outcome.stdout,
        concat!(
            "{\"status\":\"ok\",\"command\":\"folders add\",\"root\":",
            "{\"id\":\"docs-root\",\"path\":\"D:/shared/docs\",",
            "\"freshness\":\"stale\",\"detail\":\"configured; scan required\"}}\n"
        )
    );
}

#[test]
fn folders_remove_sends_service_request_and_reports_acceptance() {
    let mut client = FakeClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::FolderRootRemoved {
            id: "docs-root".to_owned(),
        }),
    ]);

    let outcome = run_with_ipc(
        [
            "ffinder",
            "folders",
            "remove",
            "docs-root",
            "--output",
            "json",
        ],
        unused_scan,
        &mut client,
    );

    assert_eq!(outcome.exit_code, 0);
    assert_eq!(
        client.requests,
        vec![
            negotiate_request(),
            IpcRequest::FolderRootRemove {
                id: "docs-root".to_owned(),
            }
        ]
    );
    assert_eq!(
        outcome.stdout,
        "{\"status\":\"ok\",\"command\":\"folders remove\",\"id\":\"docs-root\"}\n"
    );
}

#[test]
fn folders_rebuild_requires_force_before_contacting_service() {
    let mut client = FakeClient::default();

    let outcome = run_with_ipc(
        ["ffinder", "folders", "rebuild", "docs-root"],
        unused_scan,
        &mut client,
    );

    assert_eq!(outcome.exit_code, EXIT_USAGE);
    assert!(client.requests.is_empty());
    assert!(outcome.stderr.contains("folders rebuild requires --force"));
}

#[test]
fn folders_rebuild_sends_service_request_and_reports_scan_result() {
    let mut client = FakeClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::FolderRootRebuilt {
            root: FolderRootStatus::stale(
                "docs-root",
                "D:/shared/docs",
                "recursive scan completed; stale until reconciliation",
            ),
            generation: SnapshotGeneration::new(22),
            indexed_entries: 3,
        }),
    ]);

    let outcome = run_with_ipc(
        [
            "ffinder",
            "folders",
            "rebuild",
            "docs-root",
            "--force",
            "--output",
            "json",
        ],
        unused_scan,
        &mut client,
    );

    assert_eq!(outcome.exit_code, 0);
    assert_eq!(
        client.requests,
        vec![
            negotiate_request(),
            IpcRequest::FolderRootRebuild {
                id: "docs-root".to_owned(),
                force: true,
            }
        ]
    );
    assert_eq!(
        outcome.stdout,
        concat!(
            "{\"status\":\"ok\",\"command\":\"folders rebuild\",\"generation\":22,",
            "\"indexed_entries\":3,\"root\":{\"id\":\"docs-root\",",
            "\"path\":\"D:/shared/docs\",\"freshness\":\"stale\",",
            "\"detail\":\"recursive scan completed; stale until reconciliation\"}}\n"
        )
    );
}

#[test]
fn diagnostics_collect_json_combines_status_and_folder_root_state() {
    let mut client = FakeClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::Status(StatusResponse {
            health: ServiceHealth::Ready,
            generation: Some(SnapshotGeneration::new(31)),
            volumes: vec!["C:\\".to_owned()],
            volume_statuses: vec![VolumeStatus::dirty(
                "C:\\",
                VolumeFreshness::Dirty,
                "checkpoint-behind",
            )],
            client_sid: "S-1-5-21-cli".to_owned(),
        })),
        Ok(IpcResponse::FolderRoots {
            roots: vec![FolderRootStatus::stale(
                "folder-root-1",
                "D:/shared",
                "manual scan required",
            )],
        }),
        Ok(IpcResponse::DiagnosticsTimeline {
            timeline: timeline_with_reconciliation(7),
        }),
    ]);

    let outcome = run_with_ipc(
        ["ffinder", "diagnostics", "collect", "--output", "json"],
        unused_scan,
        &mut client,
    );

    assert_eq!(outcome.exit_code, 0);
    assert_eq!(
        client.requests,
        vec![
            negotiate_request(),
            IpcRequest::Status,
            IpcRequest::FolderRoots,
            IpcRequest::DiagnosticsTimeline,
        ]
    );
    assert!(
        outcome
            .stdout
            .contains("\"command\":\"diagnostics collect\"")
    );
    assert!(outcome.stdout.contains("\"health\":\"ready\""));
    assert!(outcome.stdout.contains("\"freshness\":\"dirty\""));
    assert!(
        outcome
            .stdout
            .contains("\"dirty_reason\":\"checkpoint-behind\"")
    );
    assert!(outcome.stdout.contains("\"folder-root-1\""));
    assert!(outcome.stdout.contains("\"freshness\":\"stale\""));
    assert!(outcome
        .stdout
        .contains("\"health_timeline\":{\"events\":[{\"timestamp_ms\":1700000000000,\"kind\":\"reconciliation_succeeded\",\"subject\":{\"kind\":\"folder_root\",\"root_id\":7},\"reason\":\"none\"}],\"successful_reconciles\":[{\"root_id\":7,\"timestamp_ms\":1700000000000}]}"));
}

#[test]
fn diagnostics_repair_plan_stays_read_only_when_timeline_reports_failure() {
    let mut client = FakeClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::Status(StatusResponse {
            health: ServiceHealth::RebuildRequired,
            generation: None,
            volumes: vec!["C:\\".to_owned()],
            volume_statuses: vec![VolumeStatus::dirty(
                "C:\\",
                VolumeFreshness::RebuildRequired,
                "journal-wrap",
            )],
            client_sid: "S-1-5-21-cli".to_owned(),
        })),
        Ok(IpcResponse::FolderRoots {
            roots: vec![FolderRootStatus::stale(
                "folder-root-1",
                "D:/shared",
                "manual scan required",
            )],
        }),
        Ok(IpcResponse::DiagnosticsTimeline {
            timeline: HealthTimeline::from_events_and_successful_reconciles(
                vec![DiagnosticEvent::reconciliation_failed(
                    DiagnosticRootId::assigned(7),
                    1_700_000_000_001,
                )],
                std::collections::BTreeMap::new(),
            ),
        }),
    ]);

    let outcome = run_with_ipc(
        ["ffinder", "diagnostics", "repair-plan", "--output", "json"],
        unused_scan,
        &mut client,
    );

    assert_eq!(outcome.exit_code, 0);
    assert_eq!(
        client.requests,
        vec![
            negotiate_request(),
            IpcRequest::Status,
            IpcRequest::FolderRoots,
            IpcRequest::DiagnosticsTimeline,
        ]
    );
    assert!(outcome.stderr.is_empty());
    assert!(
        outcome
            .stdout
            .contains("\"command\":\"diagnostics repair-plan\"")
    );
    assert!(outcome.stdout.contains("\"actions\":2"));
    assert!(outcome.stdout.contains("\"kind\":\"rebuild_volume\""));
    assert!(outcome.stdout.contains("\"target\":\"C:\\\\\""));
    assert!(outcome.stdout.contains("\"reason\":\"journal-wrap\""));
    assert!(outcome.stdout.contains("\"kind\":\"rescan_folder\""));
    assert!(outcome.stdout.contains("\"target\":\"folder-root-1\""));
}

#[test]
fn diagnostics_repair_plan_continues_read_only_when_timeline_transport_fails() {
    let mut client = FakeClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::Status(StatusResponse {
            health: ServiceHealth::RebuildRequired,
            generation: Some(SnapshotGeneration::new(32)),
            volumes: vec!["C:\\".to_owned()],
            volume_statuses: vec![VolumeStatus::dirty(
                "C:\\",
                VolumeFreshness::RebuildRequired,
                "journal-wrap",
            )],
            client_sid: "S-1-5-21-cli".to_owned(),
        })),
        Ok(IpcResponse::FolderRoots {
            roots: vec![FolderRootStatus::stale(
                "folder-root-1",
                "D:/shared",
                "manual scan required",
            )],
        }),
        Err(CliServiceError::Transport {
            message: "timeline transport failed".to_owned(),
        }),
    ]);

    let outcome = run_with_ipc(
        ["ffinder", "diagnostics", "repair-plan", "--output", "json"],
        unused_scan,
        &mut client,
    );

    assert_eq!(outcome.exit_code, 0);
    assert!(outcome.stderr.is_empty());
    assert!(outcome.stdout.contains("\"actions\":2"));
    assert!(outcome.stdout.contains("\"kind\":\"rebuild_volume\""));
    assert!(outcome.stdout.contains("\"kind\":\"rescan_folder\""));
    assert_eq!(
        client.requests,
        vec![
            negotiate_request(),
            IpcRequest::Status,
            IpcRequest::FolderRoots,
            IpcRequest::DiagnosticsTimeline,
        ]
    );
}

#[test]
fn diagnostics_bundle_includes_explicit_health_timeline_without_private_data() {
    let bundle_dir = temp_cli_path("diagnostics_bundle_includes_explicit_health_timeline");
    let _ = std::fs::remove_dir_all(&bundle_dir);
    let bundle_arg = bundle_dir.to_string_lossy().to_string();
    let mut client = FakeClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::Status(StatusResponse {
            health: ServiceHealth::Ready,
            generation: Some(SnapshotGeneration::new(44)),
            volumes: vec!["C:\\private".to_owned()],
            volume_statuses: vec![VolumeStatus::dirty(
                "C:\\private",
                VolumeFreshness::Dirty,
                "search_query raw error ffinder search log",
            )],
            client_sid: "S-1-5-21-private-profile".to_owned(),
        })),
        Ok(IpcResponse::FolderRoots {
            roots: vec![FolderRootStatus::stale(
                "folder-root-1",
                "D:/private/search_query",
                "private profile log",
            )],
        }),
        Ok(IpcResponse::DiagnosticsTimeline {
            timeline: timeline_with_reconciliation(7),
        }),
    ]);

    let outcome = run_with_ipc(
        [
            "ffinder",
            "diagnostics",
            "bundle",
            &bundle_arg,
            "--output",
            "json",
        ],
        unused_scan,
        &mut client,
    );

    assert_eq!(outcome.exit_code, 0);
    assert_eq!(
        client.requests,
        vec![
            negotiate_request(),
            IpcRequest::Status,
            IpcRequest::FolderRoots,
            IpcRequest::DiagnosticsTimeline,
        ]
    );
    assert!(
        outcome
            .stdout
            .contains("\"command\":\"diagnostics bundle\"")
    );
    assert!(outcome.stdout.contains("\"files\":3"));

    let manifest = std::fs::read_to_string(bundle_dir.join("FFINDER-DIAGNOSTICS.txt")).unwrap();
    assert!(manifest.starts_with("FFINDER-DIAGNOSTICS\t1\n"));
    assert!(manifest.contains("includes_search_results\tfalse\n"));
    assert!(manifest.contains("includes_logs\tfalse\n"));
    assert!(manifest.contains("includes_profile\tfalse\n"));
    assert!(manifest.contains("telemetry\tnone\n"));
    assert!(manifest.contains("service_state\tservice-state.json\n"));
    assert!(manifest.contains("health_timeline\thealth-timeline.json\n"));

    let service_state = std::fs::read_to_string(bundle_dir.join("service-state.json")).unwrap();
    assert!(service_state.contains("\"command\":\"diagnostics collect\""));
    assert!(service_state.contains("\"generation\":44"));
    assert!(
        service_state.contains("\"dirty_reason\":\"search_query raw error ffinder search log\"")
    );
    assert!(service_state.contains("\"folder-root-1\""));

    let timeline = std::fs::read_to_string(bundle_dir.join("health-timeline.json")).unwrap();
    assert!(timeline.contains("\"kind\":\"reconciliation_succeeded\""));
    assert!(timeline.contains("\"root_id\":7"));
    assert!(timeline.contains("\"timestamp_ms\":1700000000000"));
    assert!(!timeline.contains("C:\\private"));
    assert!(!timeline.contains("search_query"));
    assert!(!timeline.contains("profile"));
    assert!(!timeline.contains("S-1-5"));
    assert!(!timeline.contains("raw error"));
    assert!(!timeline.contains("ffinder search"));
    assert!(!timeline.contains("log"));
}

#[test]
fn diagnostics_bundle_includes_explicit_log_file_with_manifest_entry() {
    let bundle_dir = temp_cli_path("diagnostics_bundle_includes_explicit_log_file");
    let log_dir = temp_cli_path("diagnostics_bundle_log_source");
    let log_path = log_dir.join("diagnostics-service.log");
    let _ = std::fs::remove_dir_all(&bundle_dir);
    let _ = std::fs::remove_dir_all(&log_dir);
    std::fs::create_dir_all(&log_dir).unwrap();
    std::fs::write(&log_path, "service started\nfolder root stale\n").unwrap();
    let bundle_arg = bundle_dir.to_string_lossy().to_string();
    let log_arg = log_path.to_string_lossy().to_string();
    let mut client = FakeClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::Status(StatusResponse {
            health: ServiceHealth::Ready,
            generation: Some(SnapshotGeneration::new(45)),
            volumes: vec!["C:\\".to_owned()],
            volume_statuses: vec![VolumeStatus::fresh("C:\\")],
            client_sid: "S-1-5-21-cli".to_owned(),
        })),
        Ok(IpcResponse::FolderRoots { roots: vec![] }),
        Ok(IpcResponse::DiagnosticsTimeline {
            timeline: HealthTimeline::new(),
        }),
    ]);

    let outcome = run_with_ipc(
        [
            "ffinder",
            "diagnostics",
            "bundle",
            &bundle_arg,
            "--include-log",
            &log_arg,
            "--output",
            "json",
        ],
        unused_scan,
        &mut client,
    );

    assert_eq!(outcome.exit_code, 0);
    assert_eq!(
        client.requests,
        vec![
            negotiate_request(),
            IpcRequest::Status,
            IpcRequest::FolderRoots,
            IpcRequest::DiagnosticsTimeline,
        ]
    );
    assert!(outcome.stdout.contains("\"files\":4"));

    let manifest = std::fs::read_to_string(bundle_dir.join("FFINDER-DIAGNOSTICS.txt")).unwrap();
    assert!(manifest.contains("includes_logs\ttrue\n"));
    assert!(manifest.contains("log_file\tlogs/diagnostics-service.log\n"));

    let copied_log =
        std::fs::read_to_string(bundle_dir.join("logs").join("diagnostics-service.log")).unwrap();
    assert_eq!(copied_log, "service started\nfolder root stale\n");

    let _ = std::fs::remove_dir_all(log_dir);
}

#[test]
fn search_paths_output_returns_one_path_per_line_and_sends_page_request() {
    let mut client = FakeClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::Search {
            generation: SnapshotGeneration::new(5),
            rows: vec![
                SearchResultRow::new(ItemId::new(1), "C:/src/main.rs"),
                SearchResultRow::new(ItemId::new(2), "C:/src/lib.rs"),
            ],
            next_offset: Some(20),
        }),
    ]);

    let outcome = run_with_ipc(
        [
            "ffinder",
            "search",
            "src ext:rs",
            "--limit",
            "20",
            "--offset",
            "10",
            "--output",
            "paths",
        ],
        unused_scan,
        &mut client,
    );

    assert_eq!(outcome.exit_code, 0);
    assert_eq!(outcome.stdout, "C:/src/main.rs\nC:/src/lib.rs\n");
    assert_eq!(
        client.requests,
        vec![
            negotiate_request(),
            IpcRequest::Search(SearchRequest {
                query: "src ext:rs".to_owned(),
                page: PageSpec {
                    offset: 10,
                    limit: 20,
                },
                cancellation_id: None,
            })
        ]
    );
}

#[test]
fn search_json_output_includes_result_source_identity() {
    let mut client = FakeClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::Search {
            generation: SnapshotGeneration::new(5),
            rows: vec![SearchResultRow::new_with_source(
                ItemId::new(1),
                "D:/shared/report.txt",
                SearchResultSource::folder_root("folder-root-1"),
            )],
            next_offset: None,
        }),
    ]);

    let outcome = run_with_ipc(
        ["ffinder", "search", "report", "--output", "json"],
        unused_scan,
        &mut client,
    );

    assert_eq!(outcome.exit_code, 0);
    assert_eq!(
        outcome.stdout,
        concat!(
            "{\"status\":\"ok\",\"command\":\"search\",\"generation\":5,",
            "\"next_offset\":null,\"results\":[{\"item_id\":1,",
            "\"path\":\"D:/shared/report.txt\",\"source\":{\"kind\":\"folder_root\",",
            "\"id\":\"folder-root-1\"}}]}\n"
        )
    );
}

#[test]
fn search_no_results_uses_stable_exit_code() {
    let mut client = FakeClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::Search {
            generation: SnapshotGeneration::new(5),
            rows: vec![],
            next_offset: None,
        }),
    ]);

    let outcome = run_with_ipc(["ffinder", "search", "missing"], unused_scan, &mut client);

    assert_eq!(outcome.exit_code, EXIT_NO_RESULTS);
    assert!(outcome.stdout.is_empty());
    assert!(outcome.stderr.contains("status=no_results\n"));
}

#[test]
fn invalid_query_maps_to_stable_exit_code_and_json_error() {
    let mut client = FakeClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::Error {
            code: IpcErrorCode::InvalidQuery,
            message: "invalid query: InvalidNumber".to_owned(),
        }),
    ]);

    let outcome = run_with_ipc(
        ["ffinder", "search", "size:abc", "--output", "json"],
        unused_scan,
        &mut client,
    );

    assert_eq!(outcome.exit_code, EXIT_INVALID_QUERY);
    assert_eq!(
        outcome.stderr,
        "{\"status\":\"error\",\"code\":\"invalid_query\",\"message\":\"invalid query: InvalidNumber\"}\n"
    );
}

#[test]
fn overloaded_maps_to_service_unavailable_without_retrying() {
    let mut client = FakeClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::Error {
            code: IpcErrorCode::Overloaded,
            message: "service is temporarily at capacity".to_owned(),
        }),
    ]);

    let outcome = run_with_ipc(
        ["ffinder", "search", "main", "--output", "json"],
        unused_scan,
        &mut client,
    );

    assert_eq!(outcome.exit_code, EXIT_SERVICE_UNAVAILABLE);
    assert_eq!(
        outcome.stderr,
        "{\"status\":\"error\",\"code\":\"service_unavailable\",\"message\":\"service is temporarily at capacity\"}\n"
    );
    assert_eq!(
        client.requests,
        vec![
            negotiate_request(),
            IpcRequest::Search(SearchRequest {
                query: "main".to_owned(),
                page: PageSpec {
                    offset: 0,
                    limit: 50,
                },
                cancellation_id: None,
            }),
        ]
    );
}

#[test]
fn rebuild_requires_force_before_contacting_service() {
    let mut client = FakeClient::default();

    let outcome = run_with_ipc(["ffinder", "rebuild", "C:\\"], unused_scan, &mut client);

    assert_eq!(outcome.exit_code, EXIT_USAGE);
    assert!(client.requests.is_empty());
    assert!(outcome.stderr.contains("rebuild requires --force"));
}

#[test]
fn rebuild_force_sends_service_request_and_reports_acceptance() {
    let mut client = FakeClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::RebuildAccepted {
            target: "C:\\".to_owned(),
        }),
    ]);

    let outcome = run_with_ipc(
        ["ffinder", "rebuild", "C:\\", "--force"],
        unused_scan,
        &mut client,
    );

    assert_eq!(outcome.exit_code, 0);
    assert!(outcome.stdout.contains("status=ok\n"));
    assert!(outcome.stdout.contains("command=rebuild\n"));
    assert!(outcome.stdout.contains("target=C:\\\n"));
    assert_eq!(
        client.requests,
        vec![
            negotiate_request(),
            IpcRequest::Rebuild(RebuildRequest {
                target: "C:\\".to_owned(),
                force: true,
            })
        ]
    );
}

#[test]
fn service_unavailable_has_actionable_stable_error() {
    let mut client = FakeClient::new(vec![Err(CliServiceError::service_unavailable(
        "named pipe is not available",
    ))]);

    let outcome = run_with_ipc(["ffinder", "status"], unused_scan, &mut client);

    assert_eq!(outcome.exit_code, EXIT_SERVICE_UNAVAILABLE);
    assert!(outcome.stdout.is_empty());
    assert!(outcome.stderr.contains("status=error\n"));
    assert!(outcome.stderr.contains("service unavailable"));
    assert!(outcome.stderr.contains("start the FFinder service"));
}

#[test]
fn timeout_search_sends_cancel_request_with_cancellation_id() {
    let mut client = FakeClient::new(vec![
        negotiated_response(),
        Err(CliServiceError::timed_out("cli-search-1")),
        Ok(IpcResponse::Cancelled),
    ]);

    let outcome = run_with_ipc(
        ["ffinder", "search", "src", "--timeout-ms", "1"],
        unused_scan,
        &mut client,
    );

    assert_eq!(outcome.exit_code, EXIT_CANCELLED);
    assert_eq!(
        client.requests,
        vec![
            negotiate_request(),
            IpcRequest::Search(SearchRequest {
                query: "src".to_owned(),
                page: PageSpec {
                    offset: 0,
                    limit: 50,
                },
                cancellation_id: Some("cli-search-1".to_owned()),
            }),
            IpcRequest::Cancel(CancelRequest {
                cancellation_id: "cli-search-1".to_owned(),
            }),
        ]
    );
}

#[test]
fn ctrl_c_search_sends_cancel_request_with_cancellation_id() {
    let mut client = FakeClient::new(vec![negotiated_response(), Ok(IpcResponse::Cancelled)]);
    let signal = TestCancellationSignal {
        cancellation_id: Some("cli-ctrl-c-1"),
        cancelled: true,
    };

    let outcome = run_with_ipc_and_cancellation(
        ["ffinder", "search", "src"],
        unused_scan,
        &mut client,
        &signal,
    );

    assert_eq!(outcome.exit_code, EXIT_CANCELLED);
    assert_eq!(
        client.requests,
        vec![
            negotiate_request(),
            IpcRequest::Cancel(CancelRequest {
                cancellation_id: "cli-ctrl-c-1".to_owned(),
            }),
        ]
    );
}

#[test]
fn permission_denied_maps_to_stable_exit_code() {
    let mut client = FakeClient::new(vec![
        negotiated_response(),
        Ok(IpcResponse::Error {
            code: IpcErrorCode::PermissionDenied,
            message: "not authorized".to_owned(),
        }),
    ]);

    let outcome = run_with_ipc(
        ["ffinder", "rebuild", "C:\\", "--force"],
        unused_scan,
        &mut client,
    );

    assert_eq!(outcome.exit_code, EXIT_PERMISSION_DENIED);
    assert!(outcome.stderr.contains("message=not authorized\n"));
}

#[cfg(windows)]
#[test]
fn status_command_can_use_real_named_pipe_dev_server() {
    use ffinder_ipc::{NamedPipeDevServer, NamedPipeName};

    let pipe = NamedPipeName::new(format!("ffinder-cli-test-{}", std::process::id()))
        .expect("pipe name is valid");
    let server_pipe = pipe.clone();
    let service = ServiceCore::new(ServiceState::ready(
        SnapshotGeneration::new(77),
        vec!["C:\\".to_owned()],
        vec![],
    ));

    let server = std::thread::spawn(move || {
        NamedPipeDevServer::serve_request_count(&server_pipe, &service, 2)
    });

    std::thread::sleep(std::time::Duration::from_millis(50));

    let mut client = RealIpcClient::with_pipe_name(pipe);
    let outcome = run_with_ipc(["ffinder", "status"], unused_scan, &mut client);

    assert_eq!(server.join().expect("server thread joins").unwrap(), 2);
    assert_eq!(outcome.exit_code, 0);
    assert!(outcome.stdout.contains("generation=77\n"));
}
