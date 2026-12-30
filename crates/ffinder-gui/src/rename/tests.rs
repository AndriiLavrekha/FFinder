use super::*;
use crate::GuiIpcClient;
#[derive(Default)]
struct Host {
    applied: std::sync::Mutex<Vec<ChangePlan>>,
}
impl FileActions for Host {
    fn copy(&self, _: &[String]) -> Result<(), String> {
        unreachable!()
    }
    fn drag(&self, _: &[String]) -> Result<(), String> {
        unreachable!()
    }
    fn seen(&self, _: &str) -> Result<crate::Seen, String> {
        Ok(None)
    }
    fn recycle(&self, _: &[(String, crate::Seen)]) -> Result<(), String> {
        unreachable!()
    }
    fn picture(&self, _: &str, _: u32) -> Result<crate::Picture, String> {
        unreachable!()
    }
    fn identity(&self, _: &std::fs::File) -> Option<(u64, [u8; 16])> {
        unreachable!()
    }
    fn inspect(&self, _: &str) -> Result<FileStamp, String> {
        Ok(stamp())
    }
    fn preview_changes(
        &self,
        kind: ChangeKind,
        inputs: &[ChangeInput],
        exclusions: &[RootExclusions],
        _: &AtomicBool,
    ) -> Result<ChangePlan, String> {
        let _ = exclusions;
        Ok(ChangePlan {
            id: 123,
            kind,
            snapshot: vec![0xac, 0xff],
            excluded: Vec::new(),
            excluded_count: 0,
            exclusion_warnings: Vec::new(),
            rows: inputs
                .iter()
                .map(|input| ChangeRow {
                    source: input.source.clone(),
                    destination: input.destination.clone(),
                    stamp: input.expected,
                    blocked: None,
                })
                .collect(),
        })
    }
    fn apply_changes(&self, plan: &ChangePlan, _: &AtomicBool) -> Result<ChangeReport, String> {
        self.applied.lock().unwrap().push(plan.clone());
        Ok(ChangeReport {
            rows: plan.rows.clone(),
            pending: false,
            message: "Done".into(),
        })
    }
}

fn receive(session: &mut Session) -> Reply {
    let job = session.job.take().unwrap();
    job.receiver
        .recv_timeout(Duration::from_secs(10))
        .unwrap()
        .unwrap()
}

#[test]
fn edits_invalidate_consent_and_double_activation_cannot_repeat_an_apply() {
    let host = Arc::new(Host::default());
    let mut draft = three(ChangeKind::Rename);
    draft.rules.prefix = "new-".into();
    draft.items[1].included = false;
    let mut s = Session::new(draft);
    s.preview = Some(s.draft.build(&AtomicBool::new(false)).unwrap());
    s.dispatch(Action::Review(ChangeKind::Rename), host.clone());
    let Reply::Review(plan) = receive(&mut s) else {
        panic!()
    };
    assert_eq!(plan.rows.len(), 2);
    s.set_stage(Stage::Review(plan));
    s.dispatch(Action::Back, host.clone());
    s.draft.items.swap(0, 2);
    s.dispatch(Action::Changed, host.clone());
    s.dispatch(Action::Apply, host.clone());
    assert!(s.job.is_none() && s.preview.is_none());
    s.preview = Some(s.draft.build(&AtomicBool::new(false)).unwrap());
    s.dispatch(Action::Review(ChangeKind::Rename), host.clone());
    let Reply::Review(plan) = receive(&mut s) else {
        panic!()
    };
    assert_eq!(plan.rows[0].destination, r"C:\new-c");
    let mut blocked = plan.clone();
    blocked.rows[0].blocked = Some("Occupied".into());
    s.set_stage(Stage::Review(blocked));
    s.dispatch(Action::Apply, host.clone());
    assert!(s.job.is_none());
    s.set_stage(Stage::Review(plan.clone()));
    s.dispatch(Action::Apply, host.clone());
    s.dispatch(Action::Apply, host.clone());
    assert!(matches!(receive(&mut s), Reply::Report(_, _)));
    s.dispatch(Action::Apply, host.clone());
    assert!(s.job.is_none());
    assert_eq!(*host.applied.lock().unwrap(), [plan]);
}

#[test]
fn stale_preview_and_replaced_original_cannot_be_authorized() {
    let host = Host::default();
    let draft = three(ChangeKind::Rename)
        .inspect(&host, &AtomicBool::new(false))
        .unwrap();
    assert!(draft.items[0].issue.is_some());
    let mut s = Session::new(draft);
    let (sender, receiver) = mpsc::sync_channel(1);
    let cancel = Arc::new(AtomicBool::new(false));
    s.job = Some(Job {
        task: Task::Names,
        cancel: cancel.clone(),
        receiver,
    });
    sender.send(Ok(Reply::Names(Preview::default()))).unwrap();
    s.edited();
    assert!(cancel.load(Ordering::Relaxed));
    assert!(s.poll(&egui::Context::default()).is_none());
    assert!(s.preview.is_none());
}
fn three(kind: ChangeKind) -> Draft {
    Draft::new(
        kind,
        ["a", "b", "c"]
            .into_iter()
            .enumerate()
            .map(|(i, name)| {
                (
                    format!(r"C:\{name}"),
                    Some(FileStamp {
                        id: [i as u8; 16],
                        ..stamp()
                    }),
                )
            })
            .collect(),
    )
}

#[test]
fn case_change_swap_and_cycle_recover() {
    let cancel = AtomicBool::new(false);
    let mut draft = three(ChangeKind::Rename);
    draft.items[0].alias = Some("A".into());
    let preview = draft.build(&cancel).unwrap();
    assert_eq!(preview.inputs.len(), 1);
    assert_eq!(preview.inputs[0].destination, r"C:\A");
    draft.items[0].alias = Some("b".into());
    draft.items[1].alias = Some("a".into());
    let preview = draft.build(&cancel).unwrap();
    assert_eq!(preview.inputs.len(), 2);
    assert_eq!(preview.skipped.len(), 1);
    draft.items[1].alias = Some("c".into());
    draft.items[2].alias = Some("a".into());
    let preview = draft.build(&cancel).unwrap();
    assert_eq!(preview.inputs.len(), 3);
    draft.items[2].included = false;
    let blocked = draft.build(&cancel).unwrap();
    assert_eq!(
        blocked.errors, 2,
        "both dependencies must be blocked by skipped C"
    );
    assert!(blocked.inputs.is_empty());
    draft.items[2].included = true;
    draft.items[2].alias = Some("B".into());
    assert_eq!(
        draft.build(&cancel).unwrap().errors,
        3,
        "case-equivalent collisions cascade"
    );
    draft.items[2].alias = Some("a".into());
    assert_eq!(draft.build(&cancel).unwrap().inputs, preview.inputs);
}

#[test]
fn transfer_retry_is_a_new_preview_of_the_same_object() {
    let cancel = AtomicBool::new(false);
    let mut draft = three(ChangeKind::Copy);
    draft.folder = r"D:\dest".into();
    draft.items[1].alias = Some("other".into());
    let ready = draft.build(&cancel).unwrap();
    assert_eq!(ready.inputs[1].destination, r"D:\dest\other");
    let retry = Draft::retry(ChangeKind::Copy, &ready.rows[1]);
    assert_eq!(
        retry.build(&cancel).unwrap().inputs,
        [ready.inputs[1].clone()]
    );
    draft.items[1].alias = Some(r"..\elsewhere".into());
    assert_eq!(draft.build(&cancel).unwrap().errors, 1);
    draft.items[0].expected.as_mut().unwrap().directory = true;
    draft.kind = ChangeKind::Move;
    assert_eq!(draft.build(&cancel).unwrap().errors, 2);
    cancel.store(true, Ordering::Relaxed);
    assert!(draft.build(&cancel).is_err());
}

#[test]
fn confirmation_starts_on_cancel_at_small_sizes() {
    for scale in [1.0, 1.5, 2.0] {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let draft = three(ChangeKind::Rename);
        let mut session = Session::new(draft);
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(480.0, 360.0),
            )),
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(scale);
        let _ = ctx.run(input.clone(), |ctx| {
            session.show(ctx);
        });
        session.set_stage(Stage::Review(ChangePlan {
            kind: ChangeKind::Rename,
            id: 9,
            snapshot: vec![0xff],
            excluded: Vec::new(),
            excluded_count: 0,
            exclusion_warnings: Vec::new(),
            rows: vec![ChangeRow {
                source: r"C:\a".into(),
                destination: r"C:\b".into(),
                stamp: Some(stamp()),
                blocked: None,
            }],
        }));
        let _ = ctx.run(input.clone(), |ctx| {
            session.show(ctx);
        });
        let tree = ctx
            .run(input, |ctx| {
                session.show(ctx);
            })
            .platform_output
            .accesskit_update
            .unwrap();
        let (id, button) = tree
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some("Cancel"))
            .expect("Cancel button");
        assert_eq!(*id, tree.focus);
        let bounds = button.bounds().unwrap();
        assert!(
            bounds.x0 >= 0.0 && bounds.y0 >= 0.0 && bounds.x1 <= 480.0 && bounds.y1 <= 360.0,
            "{bounds:?}"
        );
        assert!(
            tree.nodes
                .iter()
                .any(|(_, n)| n.label() == Some("Rename files"))
        );
    }
}
use rules::{Case, Date, Rules};

fn stamp() -> FileStamp {
    FileStamp {
        volume: 1,
        id: [2; 16],
        created: 116_444_736_000_000_000,
        modified: 116_444_736_000_000_000 + 10_000_000 * 86_400 * 12,
        size: 23,
        directory: false,
    }
}

#[test]
fn preview_is_the_execution_plan() {
    let rule = Rules {
        find: "draft".into(),
        replace: "straße".into(),
        case: Case::Upper,
        trim: true,
        remove: "!".into(),
        prefix: "Set-".into(),
        suffix: "-".into(),
        number: true,
        ..Default::default()
    };
    let name = |s, i| rule.compile().unwrap().name(s, i, stamp()).unwrap();
    assert_eq!(name(" draft!.tar.gz", 0), "Set-STRASSE.TAR-001.gz");
    // The skipped second row still owns 002.
    assert_eq!(name(".env", 2), "Set-.ENV-003");
    assert_eq!(name("draft!.jpg", 3), "Set-STRASSE-004.jpg");
    let mut rule = Rules {
        regex: true,
        find: r"^(.+)-(.+)$".into(),
        replace: "$2-$$$1".into(),
        ..Default::default()
    };
    assert_eq!(
        rule.compile()
            .unwrap()
            .name("a-猫.TXT", 0, stamp())
            .unwrap(),
        "猫-$a.TXT"
    );
    rule.extension = true;
    assert_eq!(
        rule.compile()
            .unwrap()
            .name("a-猫.TXT", 0, stamp())
            .unwrap(),
        "猫.TXT-$a"
    );
    rule.replace = "$3".into();
    assert!(rule.compile().is_err(), "unknown group even for nonmatches");
    let mut rule = Rules {
        date: Date::Created,
        ..Default::default()
    };
    let created = rule.compile().unwrap().name("x.jpg", 0, stamp()).unwrap();
    rule.date = Date::Modified;
    let modified = rule.compile().unwrap().name("x.jpg", 0, stamp()).unwrap();
    assert_ne!(created, modified);
    assert!(modified.ends_with("-x.jpg"));
    let invalid = FileStamp {
        modified: u64::MAX,
        ..stamp()
    };
    assert!(rule.compile().unwrap().name("x.jpg", 0, invalid).is_err());
}

#[test]
fn rejects_overflow_and_invalid_names_before_review() {
    let mut rule = Rules {
        regex: true,
        find: "(".into(),
        ..Default::default()
    };
    assert!(rule.compile().is_err());
    rule.find = "x".repeat(129);
    assert!(rule.compile().is_err());
    rule.find = "^".into();
    assert!(rule.compile().unwrap().name("x", 0, stamp()).is_err());
    rule = Rules {
        number: true,
        start: u64::MAX,
        ..Default::default()
    };
    assert!(rule.compile().unwrap().name("x", 1, stamp()).is_err());
    rule.width = 21;
    assert!(rule.compile().is_err());
    rule = Rules {
        find: "a".into(),
        replace: "b".repeat(255),
        ..Default::default()
    };
    assert!(rule.compile().unwrap().name("aa", 0, stamp()).is_err());
    rule.replace = "NUL".into();
    assert!(rule.compile().unwrap().name("a.txt", 0, stamp()).is_err());
    rule.replace = "../x".into();
    assert!(rule.compile().unwrap().name("a.txt", 0, stamp()).is_err());
}

fn window(size: f32) -> egui::RawInput {
    egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::Vec2::splat(size),
        )),
        ..Default::default()
    }
}

fn many(count: usize) -> Draft {
    let files = (0..count)
        .map(|i| (format!(r"C:\folder\file{i}.txt"), Some(stamp())))
        .collect();
    Draft::new(ChangeKind::Rename, files)
}

#[test]
fn typing_keeps_focus_while_labels_above_the_field_change() {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut session = Session::new(many(1));
    let run = |session: &mut Session, input: egui::RawInput| {
        let mut action = Action::None;
        let output = ctx.run(input, |ctx| action = session.show(ctx));
        (action, output.platform_output.accesskit_update.unwrap())
    };
    let _ = run(&mut session, window(900.0));
    let (_, tree) = run(&mut session, window(900.0));
    let (field, _) = tree
        .nodes
        .iter()
        .find(|(_, n)| {
            n.role() == egui::accesskit::Role::TextInput && n.label() == Some("Final name")
        })
        .expect("Final name field");
    // AccessKit ids are egui ids.
    let _ = run(&mut session, {
        let mut input = window(900.0);
        input.events.push(egui::Event::AccessKitActionRequest(
            egui::accesskit::ActionRequest {
                action: egui::accesskit::Action::Focus,
                target: *field,
                data: None,
            },
        ));
        input
    });
    for (step, letter) in ["n", "e", "w"].into_iter().enumerate() {
        // Labels above the field come and go between keystrokes.
        session.issue = (step == 1).then(|| "Something above changed.".into());
        session.next_preview = (step == 2).then(Instant::now);
        let mut input = window(900.0);
        input.events.push(egui::Event::Text(letter.into()));
        let _ = run(&mut session, input);
    }
    assert_eq!(session.draft.items[0].alias.as_deref(), Some("new"));
}

#[test]
fn review_stays_tall_after_the_spinner() {
    let ctx = egui::Context::default();
    let mut session = Session::new(many(20));
    let show = |session: &mut Session| {
        let _ = ctx.run(window(900.0), |ctx| {
            session.show(ctx);
        });
    };
    let height = || {
        ctx.memory(|m| m.area_rect(egui::Id::new("review_file_changes")))
            .unwrap()
            .height()
    };
    // A short frame, as while the destinations are checked.
    session.set_stage(Stage::Message("checking".into()));
    show(&mut session);
    show(&mut session);
    let rows = (0..20)
        .map(|i| ChangeRow {
            source: format!(r"C:\a{i}"),
            destination: format!(r"C:\b{i}"),
            stamp: Some(stamp()),
            blocked: None,
        })
        .collect();
    session.set_stage(Stage::Review(ChangePlan {
        kind: ChangeKind::Rename,
        id: 9,
        snapshot: vec![],
        excluded: Vec::new(),
        excluded_count: 0,
        exclusion_warnings: Vec::new(),
        rows,
    }));
    for _ in 0..3 {
        show(&mut session);
    }
    assert!(height() > 500.0, "{}", height());
}

#[test]
fn a_click_outside_keeps_the_typed_names() {
    let ctx = egui::Context::default();
    let mut session = Session::new(many(1));
    let run = |session: &mut Session, events: Vec<egui::Event>| {
        let mut input = window(900.0);
        input.events = events;
        let mut action = Action::None;
        let _ = ctx.run(input, |ctx| action = session.show(ctx));
        action
    };
    run(&mut session, vec![]);
    run(&mut session, vec![]);
    let outside = egui::pos2(3.0, 3.0);
    for pressed in [true, false] {
        let action = run(
            &mut session,
            vec![
                egui::Event::PointerMoved(outside),
                egui::Event::PointerButton {
                    pos: outside,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        assert!(!matches!(action, Action::Close));
    }
}

#[test]
fn only_recovery_may_apply_around_a_blocked_row() {
    let row = |blocked: Option<String>| ChangeRow {
        source: r"C:\a".into(),
        destination: r"C:\b".into(),
        stamp: Some(stamp()),
        blocked,
    };
    let plan = |kind, rows| ChangePlan {
        kind,
        id: 1,
        snapshot: vec![],
        excluded: Vec::new(),
        excluded_count: 0,
        exclusion_warnings: Vec::new(),
        rows,
    };
    let mixed = vec![row(None), row(Some("occupied".into()))];
    assert!(can_apply(&plan(ChangeKind::Finish, mixed.clone())));
    assert!(can_apply(&plan(ChangeKind::Restore, mixed.clone())));
    assert!(!can_apply(&plan(ChangeKind::Rename, mixed)));
    let blocked = vec![row(Some("occupied".into()))];
    assert!(!can_apply(&plan(ChangeKind::Finish, blocked)));
}

#[test]
fn a_checkbox_keeps_focus_while_the_preview_clears() {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut session = Session::new(many(2));
    let run = |session: &mut Session, events: Vec<egui::Event>| {
        let mut input = window(900.0);
        input.events = events;
        let output = ctx.run(input, |ctx| {
            session.show(ctx);
        });
        output.platform_output.accesskit_update.unwrap()
    };
    session.preview = Some(session.draft.build(&AtomicBool::new(false)).unwrap());
    run(&mut session, vec![]);
    let tree = run(&mut session, vec![]);
    for name in ["Include 2", "Up", "Down"] {
        let (id, _) = tree
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some(name) && !n.is_disabled())
            .unwrap_or_else(|| panic!("{name}"));
        session.preview = Some(session.draft.build(&AtomicBool::new(false)).unwrap());
        session.issue = None;
        run(&mut session, vec![]);
        run(
            &mut session,
            vec![egui::Event::AccessKitActionRequest(
                egui::accesskit::ActionRequest {
                    action: egui::accesskit::Action::Focus,
                    target: *id,
                    data: None,
                },
            )],
        );
        session.preview = None;
        session.issue = Some("Something above changed.".into());
        assert_eq!(run(&mut session, vec![]).focus, *id, "{name}");
        assert_eq!(run(&mut session, vec![]).focus, *id, "{name}");
    }
}

#[test]
fn copy_fetches_index_exclusions_for_covering_roots() {
    struct RecordingHost {
        seen: std::sync::Mutex<Vec<Vec<RootExclusions>>>,
    }
    impl FileActions for RecordingHost {
        fn copy(&self, _: &[String]) -> Result<(), String> {
            unreachable!()
        }
        fn drag(&self, _: &[String]) -> Result<(), String> {
            unreachable!()
        }
        fn seen(&self, _: &str) -> Result<crate::Seen, String> {
            Ok(None)
        }
        fn recycle(&self, _: &[(String, crate::Seen)]) -> Result<(), String> {
            unreachable!()
        }
        fn picture(&self, _: &str, _: u32) -> Result<crate::Picture, String> {
            unreachable!()
        }
        fn identity(&self, _: &std::fs::File) -> Option<(u64, [u8; 16])> {
            unreachable!()
        }
        fn apply_changes(&self, plan: &ChangePlan, _: &AtomicBool) -> Result<ChangeReport, String> {
            Ok(ChangeReport {
                rows: plan.rows.clone(),
                pending: false,
                message: "Done".into(),
            })
        }
        fn preview_changes(
            &self,
            kind: ChangeKind,
            inputs: &[ChangeInput],
            exclusions: &[RootExclusions],
            _: &AtomicBool,
        ) -> Result<ChangePlan, String> {
            self.seen.lock().unwrap().push(exclusions.to_vec());
            Ok(ChangePlan {
                id: 7,
                kind,
                snapshot: vec![],
                excluded: Vec::new(),
                excluded_count: 0,
                exclusion_warnings: Vec::new(),
                rows: inputs
                    .iter()
                    .map(|input| ChangeRow {
                        source: input.source.clone(),
                        destination: input.destination.clone(),
                        stamp: input.expected,
                        blocked: None,
                    })
                    .collect(),
            })
        }
    }
    struct ExclClient {
        fail: bool,
        mismatch_id: bool,
    }
    impl GuiIpcClient for ExclClient {
        fn send(&mut self, request: IpcRequest) -> Result<IpcResponse, crate::GuiServiceError> {
            match request {
                IpcRequest::FolderExclusions {
                    id,
                    exclusions: None,
                } => {
                    if self.fail {
                        Ok(IpcResponse::Error {
                            code: ffinder_ipc::IpcErrorCode::InvalidQuery,
                            message: "custom rules".into(),
                        })
                    } else if self.mismatch_id {
                        Ok(IpcResponse::FolderExclusions {
                            id: "wrong-id".into(),
                            exclusions: vec!["bad".into()],
                        })
                    } else {
                        Ok(IpcResponse::FolderExclusions {
                            id,
                            exclusions: vec!["node_modules".into(), "*.tmp".into()],
                        })
                    }
                }
                _ => Err(crate::GuiServiceError::transport("unexpected")),
            }
        }
    }
    let make_draft = |src: &str| {
        let mut dir_stamp = stamp();
        dir_stamp.directory = true;
        let mut draft = Draft::new(ChangeKind::Copy, vec![(src.into(), Some(dir_stamp))]);
        draft.folder = r"D:\backup".into();
        draft
    };
    let host = Arc::new(RecordingHost {
        seen: std::sync::Mutex::new(Vec::new()),
    });
    // Covers ancestor root AND parent-of-root, deduplicated by root id.
    let mut s = Session::new(make_draft(r"C:\work\proj"));
    s.preview = Some(s.draft.build(&AtomicBool::new(false)).unwrap());
    let factory: ClientFactory = Arc::new(|| {
        Box::new(ExclClient {
            fail: false,
            mismatch_id: false,
        })
    });
    s.dispatch_with_exclusions(
        Action::Review(ChangeKind::Copy),
        host.clone(),
        Some(factory.clone()),
        vec![
            ("r1".into(), r"C:\work".into()),
            ("r1".into(), r"C:\work".into()),
        ],
        true,
    );
    let Reply::Review(plan) = receive(&mut s) else {
        panic!("expected review")
    };
    assert!(plan.exclusion_warnings.is_empty());
    assert_eq!(
        host.seen.lock().unwrap()[0],
        vec![RootExclusions {
            root_path: r"C:\work".into(),
            rules: vec!["node_modules".into(), "*.tmp".into()],
        }]
    );

    // Parent of indexed root must still fetch exclusions for the nested root.
    let mut s_parent = Session::new(make_draft(r"C:\work"));
    s_parent.preview = Some(s_parent.draft.build(&AtomicBool::new(false)).unwrap());
    s_parent.dispatch_with_exclusions(
        Action::Review(ChangeKind::Copy),
        host.clone(),
        Some(factory),
        vec![("r2".into(), r"C:\work\proj".into())],
        true,
    );
    let Reply::Review(plan_parent) = receive(&mut s_parent) else {
        panic!("expected review")
    };
    assert!(plan_parent.exclusion_warnings.is_empty());
    assert_eq!(
        host.seen.lock().unwrap()[1],
        vec![RootExclusions {
            root_path: r"C:\work\proj".into(),
            rules: vec!["node_modules".into(), "*.tmp".into()],
        }]
    );

    // Mismatched response id must warn and gate Apply until acknowledged.
    let mut s_mismatch = Session::new(make_draft(r"C:\work\proj"));
    s_mismatch.preview = Some(s_mismatch.draft.build(&AtomicBool::new(false)).unwrap());
    let mismatch_factory: ClientFactory = Arc::new(|| {
        Box::new(ExclClient {
            fail: false,
            mismatch_id: true,
        })
    });
    s_mismatch.dispatch_with_exclusions(
        Action::Review(ChangeKind::Copy),
        host.clone(),
        Some(mismatch_factory),
        vec![("r1".into(), r"C:\work".into())],
        true,
    );
    let Reply::Review(plan_mismatch) = receive(&mut s_mismatch) else {
        panic!("expected review")
    };
    assert_eq!(plan_mismatch.exclusion_warnings.len(), 1);
    s_mismatch.set_stage(Stage::Review(plan_mismatch));
    s_mismatch.dispatch(Action::Apply, host.clone());
    assert!(
        s_mismatch.job.is_none(),
        "must require explicit warning ack"
    );
    s_mismatch.ack_exclusion_warnings = true;
    s_mismatch.dispatch(Action::Apply, host.clone());
    assert!(s_mismatch.job.is_some(), "apply allowed after explicit ack");
    let _ = receive(&mut s_mismatch);

    // Custom rules error and unloaded roots both produce warnings.
    let mut s2 = Session::new(make_draft(r"C:\work\proj"));
    s2.preview = Some(s2.draft.build(&AtomicBool::new(false)).unwrap());
    let fail_factory: ClientFactory = Arc::new(|| {
        Box::new(ExclClient {
            fail: true,
            mismatch_id: false,
        })
    });
    s2.dispatch_with_exclusions(
        Action::Review(ChangeKind::Copy),
        host.clone(),
        Some(fail_factory),
        vec![("r1".into(), r"C:\work".into())],
        true,
    );
    let Reply::Review(plan2) = receive(&mut s2) else {
        panic!("expected review")
    };
    assert_eq!(plan2.exclusion_warnings.len(), 1);
    assert!(plan2.exclusion_warnings[0].contains("custom rules"));

    let mut s3 = Session::new(make_draft(r"C:\work\proj"));
    s3.preview = Some(s3.draft.build(&AtomicBool::new(false)).unwrap());
    s3.dispatch_with_exclusions(
        Action::Review(ChangeKind::Copy),
        host,
        None,
        Vec::new(),
        false,
    );
    let Reply::Review(plan3) = receive(&mut s3) else {
        panic!("expected review")
    };
    assert_eq!(plan3.exclusion_warnings.len(), 1);
    assert!(plan3.exclusion_warnings[0].contains("not loaded"));
}
