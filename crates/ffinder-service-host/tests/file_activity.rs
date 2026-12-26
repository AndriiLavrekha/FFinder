use ffinder_core_model::SnapshotGeneration;
use ffinder_daemon::{
    FolderWatcherEvent, FolderWatcherPollLimits, ScriptedFolderWatcherRuntime, poll_root_outcomes,
};
use ffinder_ipc::{
    ClientIdentity, FolderRootWatchEventKind as Kind, HistoryAction, IpcRequest, IpcResponse,
    ServiceCore, ServiceLimits, ServiceState, ShutdownPolicy,
};

#[test]
fn history_keeps_order_across_a_burst_and_honors_the_consent_boundary() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("files");
    std::fs::create_dir(&folder).unwrap();
    let service = ServiceCore::with_profile_cache(
        ServiceState::ready(SnapshotGeneration::new(1), vec![], vec![]),
        ServiceLimits::default(),
        dir.path().join("settings"),
        true,
    )
    .unwrap();
    service.set_shutdown_policy(ShutdownPolicy::RequireOwnerSid("owner".into()));
    let send = |request| service.handle_request(ClientIdentity::local_user("owner"), request);
    send(IpcRequest::FolderRootAdd {
        id: "files".into(),
        path: folder.to_string_lossy().into_owned(),
    });
    let event = |kind, name: &str| FolderWatcherEvent::new("files", kind, folder.join(name));
    let before = event(Kind::Created, "before");
    send(IpcRequest::ChangeHistory(HistoryAction::Enable));
    let mut watcher = ScriptedFolderWatcherRuntime::new(vec![vec![
        before,
        event(Kind::Created, "test"),
        event(Kind::Removed, "test"),
        event(Kind::Created, "test"),
        event(Kind::Renamed, "after"),
    ]]);
    poll_root_outcomes(&mut watcher, &service, FolderWatcherPollLimits::new(10)).unwrap();
    let IpcResponse::ChangeHistory(page) =
        send(IpcRequest::ChangeHistory(HistoryAction::Before(0)))
    else {
        panic!("history missing")
    };
    let actions: Vec<_> = page.events.iter().map(|event| event.kind).collect();
    assert_eq!(
        actions,
        [Kind::Renamed, Kind::Created, Kind::Removed, Kind::Created]
    );
    assert!(page.events.iter().all(|e| !e.path.ends_with("before")));
}
