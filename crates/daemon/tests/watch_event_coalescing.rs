use std::collections::BTreeMap;
use std::path::PathBuf;

use ffinder_daemon::{
    FolderWatcherEvent, FullReconcileReason, RootWatchOutcome, coalesce_folder_watch_events,
};
use ffinder_ipc::FolderRootWatchEventKind;

fn roots() -> BTreeMap<String, PathBuf> {
    BTreeMap::from([
        ("docs-root".to_owned(), PathBuf::from("D:/docs")),
        ("media-root".to_owned(), PathBuf::from("E:/media")),
    ])
}

fn event(root: &str, kind: FolderRootWatchEventKind, path: &str) -> FolderWatcherEvent {
    FolderWatcherEvent::new(root, kind, PathBuf::from(path))
}

#[test]
fn repeated_events_for_one_path_collapse_to_a_single_change() {
    let events = vec![
        event(
            "docs-root",
            FolderRootWatchEventKind::Modified,
            "D:/docs/report.txt",
        ),
        event(
            "docs-root",
            FolderRootWatchEventKind::Modified,
            "D:/docs/report.txt",
        ),
        event(
            "docs-root",
            FolderRootWatchEventKind::Modified,
            "D:/docs/report.txt",
        ),
    ];

    let outcomes = coalesce_folder_watch_events(events, &roots());

    assert_eq!(outcomes.len(), 1);
    let RootWatchOutcome::Targeted { root_id, changes } = &outcomes[0] else {
        panic!("expected a targeted outcome, got {:?}", outcomes[0]);
    };
    assert_eq!(root_id, "docs-root");
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].path(), &PathBuf::from("D:/docs/report.txt"));
}

#[test]
fn distinct_paths_keep_separate_changes_in_first_seen_order() {
    let events = vec![
        event(
            "docs-root",
            FolderRootWatchEventKind::Created,
            "D:/docs/b.txt",
        ),
        event(
            "docs-root",
            FolderRootWatchEventKind::Created,
            "D:/docs/a.txt",
        ),
        event(
            "docs-root",
            FolderRootWatchEventKind::Created,
            "D:/docs/b.txt",
        ),
    ];

    let outcomes = coalesce_folder_watch_events(events, &roots());

    let RootWatchOutcome::Targeted { changes, .. } = &outcomes[0] else {
        panic!("expected a targeted outcome");
    };
    assert_eq!(changes.len(), 2);
    assert_eq!(changes[0].path(), &PathBuf::from("D:/docs/b.txt"));
    assert_eq!(changes[1].path(), &PathBuf::from("D:/docs/a.txt"));
}

#[test]
fn overflow_forces_a_full_reconcile_and_discards_targeted_changes() {
    let events = vec![
        event(
            "docs-root",
            FolderRootWatchEventKind::Created,
            "D:/docs/a.txt",
        ),
        event("docs-root", FolderRootWatchEventKind::Overflow, "D:/docs"),
        event(
            "docs-root",
            FolderRootWatchEventKind::Created,
            "D:/docs/b.txt",
        ),
    ];

    let outcomes = coalesce_folder_watch_events(events, &roots());

    assert_eq!(
        outcomes,
        vec![RootWatchOutcome::FullReconcile {
            root_id: "docs-root".to_owned(),
            reason: FullReconcileReason::Overflow,
        }]
    );
}

#[test]
fn offline_and_online_transitions_force_a_full_reconcile() {
    for (kind, reason) in [
        (
            FolderRootWatchEventKind::Offline,
            FullReconcileReason::Offline,
        ),
        (
            FolderRootWatchEventKind::Online,
            FullReconcileReason::Online,
        ),
    ] {
        let outcomes = coalesce_folder_watch_events(
            vec![
                event(
                    "docs-root",
                    FolderRootWatchEventKind::Created,
                    "D:/docs/a.txt",
                ),
                event("docs-root", kind, "D:/docs"),
            ],
            &roots(),
        );

        assert_eq!(
            outcomes,
            vec![RootWatchOutcome::FullReconcile {
                root_id: "docs-root".to_owned(),
                reason,
            }]
        );
    }
}

#[test]
fn a_rename_is_ambiguous_and_forces_a_full_reconcile() {
    // The Windows notification stream maps both the old and new name actions
    // onto Renamed, so a rename pair cannot be resolved from the batch alone.
    let outcomes = coalesce_folder_watch_events(
        vec![event(
            "docs-root",
            FolderRootWatchEventKind::Renamed,
            "D:/docs/renamed.txt",
        )],
        &roots(),
    );

    assert_eq!(
        outcomes,
        vec![RootWatchOutcome::FullReconcile {
            root_id: "docs-root".to_owned(),
            reason: FullReconcileReason::RenameAmbiguity,
        }]
    );
}

#[test]
fn a_path_outside_the_configured_root_forces_a_full_reconcile() {
    let outcomes = coalesce_folder_watch_events(
        vec![
            event(
                "docs-root",
                FolderRootWatchEventKind::Created,
                "D:/docs/inside.txt",
            ),
            event(
                "docs-root",
                FolderRootWatchEventKind::Created,
                "D:/elsewhere/outside.txt",
            ),
        ],
        &roots(),
    );

    assert_eq!(
        outcomes,
        vec![RootWatchOutcome::FullReconcile {
            root_id: "docs-root".to_owned(),
            reason: FullReconcileReason::PathOutsideRoot,
        }]
    );
}

#[test]
fn an_unknown_root_cannot_be_validated_and_forces_a_full_reconcile() {
    let outcomes = coalesce_folder_watch_events(
        vec![event(
            "ghost-root",
            FolderRootWatchEventKind::Created,
            "D:/docs/a.txt",
        )],
        &roots(),
    );

    assert_eq!(
        outcomes,
        vec![RootWatchOutcome::FullReconcile {
            root_id: "ghost-root".to_owned(),
            reason: FullReconcileReason::UnknownRoot,
        }]
    );
}

#[test]
fn one_degraded_root_does_not_force_reconciliation_of_another() {
    let events = vec![
        event("docs-root", FolderRootWatchEventKind::Overflow, "D:/docs"),
        event(
            "media-root",
            FolderRootWatchEventKind::Created,
            "E:/media/clip.mp4",
        ),
    ];

    let outcomes = coalesce_folder_watch_events(events, &roots());

    assert_eq!(outcomes.len(), 2);
    assert_eq!(
        outcomes[0],
        RootWatchOutcome::FullReconcile {
            root_id: "docs-root".to_owned(),
            reason: FullReconcileReason::Overflow,
        }
    );
    let RootWatchOutcome::Targeted { root_id, changes } = &outcomes[1] else {
        panic!("expected the healthy root to stay targeted");
    };
    assert_eq!(root_id, "media-root");
    assert_eq!(changes.len(), 1);
}

#[test]
fn roots_are_reported_in_first_seen_order() {
    let events = vec![
        event(
            "media-root",
            FolderRootWatchEventKind::Created,
            "E:/media/clip.mp4",
        ),
        event(
            "docs-root",
            FolderRootWatchEventKind::Created,
            "D:/docs/a.txt",
        ),
    ];

    let outcomes = coalesce_folder_watch_events(events, &roots());

    assert_eq!(outcomes.len(), 2);
    assert!(matches!(
        &outcomes[0],
        RootWatchOutcome::Targeted { root_id, .. } if root_id == "media-root"
    ));
    assert!(matches!(
        &outcomes[1],
        RootWatchOutcome::Targeted { root_id, .. } if root_id == "docs-root"
    ));
}

#[test]
fn an_empty_batch_produces_no_outcomes() {
    assert!(coalesce_folder_watch_events(Vec::new(), &roots()).is_empty());
}

#[test]
fn a_root_path_itself_is_a_valid_target() {
    let outcomes = coalesce_folder_watch_events(
        vec![event(
            "docs-root",
            FolderRootWatchEventKind::Modified,
            "D:/docs",
        )],
        &roots(),
    );

    assert!(matches!(&outcomes[0], RootWatchOutcome::Targeted { .. }));
}
