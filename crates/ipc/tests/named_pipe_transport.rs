use ffinder_core_model::{ItemId, ItemKind, SnapshotGeneration};
use ffinder_ipc::{
    CURRENT_PROTOCOL_VERSION, CancelRequest, ClientIdentity, IpcErrorCode, IpcRequest, IpcResponse,
    NamedPipeDevServer, NamedPipeName, NamedPipeTransport, PageSpec, PipeFrame,
    PipeSecurityDescriptor, PipeTransportErrorCode, SearchRequest, ServiceCore, ServiceHealth,
    ServiceState, ShutdownPolicy, StatusResponse, StopSignal, VolumeStatus, WakeSignal,
};
use ffinder_query_engine::{SearchDocument, SearchResultRow};

#[cfg(windows)]
use std::io::Write;

#[test]
fn pipe_names_are_project_owned_and_reject_unsafe_segments() {
    let pipe = NamedPipeName::new("ffinder-test-transport").expect("pipe name is valid");

    assert_eq!(pipe.as_str(), r"\\.\pipe\ffinder-test-transport");
    assert_eq!(pipe.segment(), "ffinder-test-transport");

    assert_eq!(
        NamedPipeName::new("").unwrap_err().code(),
        PipeTransportErrorCode::InvalidPipeName
    );
    assert_eq!(
        NamedPipeName::new("other-prefix").unwrap_err().code(),
        PipeTransportErrorCode::InvalidPipeName
    );
    assert_eq!(
        NamedPipeName::new(r"ffinder-..\escape").unwrap_err().code(),
        PipeTransportErrorCode::InvalidPipeName
    );
}

#[test]
fn pipe_frames_roundtrip_and_reject_truncated_or_oversized_payloads() {
    let payload = b"hello ipc".to_vec();
    let frame = PipeFrame::encode(&payload).expect("frame encodes");

    assert_eq!(PipeFrame::decode(&frame).expect("frame decodes"), payload);
    assert_eq!(
        PipeFrame::decode(&frame[..frame.len() - 1])
            .unwrap_err()
            .code(),
        PipeTransportErrorCode::TruncatedFrame
    );
    assert_eq!(
        PipeFrame::encode(&vec![0_u8; PipeFrame::MAX_PAYLOAD_BYTES + 1])
            .unwrap_err()
            .code(),
        PipeTransportErrorCode::FrameTooLarge
    );
}

#[test]
fn default_pipe_security_descriptor_is_explicit_project_owned_sddl() {
    let descriptor = PipeSecurityDescriptor::default_local_service().unwrap();

    let sid = ffinder_ipc::current_process_user_sid().unwrap();
    assert_eq!(descriptor.sddl(), format!("O:{sid}D:P(A;;GA;;;{sid})"));
}

#[cfg(windows)]
#[test]
fn named_pipe_transport_smoke_roundtrips_status_request() {
    let pipe = NamedPipeName::new(format!(
        "ffinder-test-{}-{}",
        std::process::id(),
        unique_suffix()
    ))
    .expect("pipe name is valid");
    let service = ServiceCore::new(ServiceState::ready(
        SnapshotGeneration::new(17),
        vec!["C:\\".to_owned()],
        vec![],
    ));
    let server_pipe = pipe.clone();
    let server = std::thread::spawn(move || {
        NamedPipeTransport::serve_one(&server_pipe, &service).expect("server handles one request")
    });

    let response = NamedPipeTransport::send_request(
        &pipe,
        ClientIdentity::local_user("S-1-5-21-test"),
        IpcRequest::Status,
    )
    .expect("client receives response");

    assert_status_response_uses_captured_sid(response, SnapshotGeneration::new(17));
    server.join().expect("server thread joins");
}

#[cfg(windows)]
#[test]
fn named_pipe_transport_ignores_spoofed_envelope_sid() {
    let pipe = NamedPipeName::new(format!(
        "ffinder-test-{}-{}",
        std::process::id(),
        unique_suffix()
    ))
    .expect("pipe name is valid");
    let service = ServiceCore::new(ServiceState::ready(
        SnapshotGeneration::new(18),
        vec!["C:\\".to_owned()],
        vec![],
    ));
    let server_pipe = pipe.clone();
    let server = std::thread::spawn(move || {
        NamedPipeTransport::serve_one(&server_pipe, &service).expect("server handles one request")
    });

    let response = NamedPipeTransport::send_request(
        &pipe,
        ClientIdentity::local_user("S-1-5-21-spoofed"),
        IpcRequest::Status,
    )
    .expect("client receives response");

    match response {
        IpcResponse::Status(status) => {
            assert_eq!(status.health, ServiceHealth::Ready);
            assert_eq!(status.generation, Some(SnapshotGeneration::new(18)));
            assert_ne!(status.client_sid, "S-1-5-21-spoofed");
            assert!(status.client_sid.starts_with("S-1-"));
        }
        other => panic!("expected status response, got {other:?}"),
    }
    server.join().expect("server thread joins");
}

#[cfg(windows)]
#[test]
fn named_pipe_transport_roundtrips_search_request() {
    let pipe = unique_pipe_name();
    let service = search_service(SnapshotGeneration::new(19));
    let server_pipe = pipe.clone();
    let server = std::thread::spawn(move || {
        NamedPipeTransport::serve_one(&server_pipe, &service).expect("server handles search")
    });

    let response = NamedPipeTransport::send_request(
        &pipe,
        ClientIdentity::local_user("S-1-5-21-spoofed"),
        IpcRequest::Search(SearchRequest {
            query: "src -draft ext:rs".to_owned(),
            page: PageSpec {
                offset: 0,
                limit: 10,
            },
            cancellation_id: None,
            sort: None,
            preferred: Vec::new(),
        }),
    )
    .expect("client receives search response");

    assert_eq!(
        response,
        IpcResponse::Search {
            generation: SnapshotGeneration::new(19),
            rows: vec![
                SearchResultRow::new(ItemId::new(1), "C:/src/main.rs").with_metadata(
                    ItemKind::File,
                    100,
                    20260703
                )
            ],
            next_offset: None,
            corrected: None,
        }
    );
    server.join().expect("server thread joins");
}

#[cfg(windows)]
#[test]
fn named_pipe_transport_reports_version_mismatch_as_ipc_error() {
    let pipe = unique_pipe_name();
    let service = search_service(SnapshotGeneration::new(20));
    let server_pipe = pipe.clone();
    let server = std::thread::spawn(move || {
        NamedPipeTransport::serve_one(&server_pipe, &service).expect("server handles negotiate")
    });

    let response = NamedPipeTransport::send_request(
        &pipe,
        ClientIdentity::local_user("S-1-5-21-spoofed"),
        IpcRequest::Negotiate {
            client_min_version: CURRENT_PROTOCOL_VERSION + 1,
            client_max_version: CURRENT_PROTOCOL_VERSION + 2,
        },
    )
    .expect("client receives negotiation response");

    assert_eq!(
        response.error_code(),
        Some(IpcErrorCode::UnsupportedVersion)
    );
    server.join().expect("server thread joins");
}

#[cfg(windows)]
#[test]
fn named_pipe_transport_closes_cleanly_on_malformed_frame_payload() {
    let pipe = unique_pipe_name();
    let service = search_service(SnapshotGeneration::new(21));
    let server_pipe = pipe.clone();
    let server = std::thread::spawn(move || NamedPipeTransport::serve_one(&server_pipe, &service));

    write_raw_frame(
        &pipe,
        &PipeFrame::encode(&[]).expect("empty payload frame encodes"),
    );

    assert_eq!(
        server
            .join()
            .expect("server thread joins")
            .unwrap_err()
            .code(),
        PipeTransportErrorCode::IpcDecodeFailed
    );
}

#[cfg(windows)]
#[test]
fn named_pipe_transport_closes_cleanly_on_oversized_frame() {
    let pipe = unique_pipe_name();
    let service = search_service(SnapshotGeneration::new(22));
    let server_pipe = pipe.clone();
    let server = std::thread::spawn(move || NamedPipeTransport::serve_one(&server_pipe, &service));

    let oversized_length = ((PipeFrame::MAX_PAYLOAD_BYTES + 1) as u32).to_le_bytes();
    write_raw_frame(&pipe, &oversized_length);

    assert_eq!(
        server
            .join()
            .expect("server thread joins")
            .unwrap_err()
            .code(),
        PipeTransportErrorCode::FrameTooLarge
    );
}

#[cfg(windows)]
#[test]
fn dev_server_serves_multiple_requests_then_stops_cleanly() {
    let pipe = unique_pipe_name();
    let service = search_service(SnapshotGeneration::new(23));
    let server_pipe = pipe.clone();
    let server = std::thread::spawn(move || {
        NamedPipeDevServer::serve_request_count(&server_pipe, &service, 2)
            .expect("dev server handles two requests")
    });

    let search = NamedPipeTransport::send_request(
        &pipe,
        ClientIdentity::local_user("S-1-5-21-spoofed"),
        IpcRequest::Search(SearchRequest {
            query: "file".to_owned(),
            page: PageSpec {
                offset: 0,
                limit: 10,
            },
            cancellation_id: Some("search-1".to_owned()),
            sort: None,
            preferred: Vec::new(),
        }),
    )
    .expect("client receives search response");
    assert!(matches!(search, IpcResponse::Search { .. }));

    let cancel = NamedPipeTransport::send_request(
        &pipe,
        ClientIdentity::local_user("S-1-5-21-spoofed"),
        IpcRequest::Cancel(CancelRequest {
            cancellation_id: "search-1".to_owned(),
        }),
    )
    .expect("client receives cancel response");
    assert_eq!(
        cancel.error_code(),
        Some(ffinder_ipc::IpcErrorCode::CancellationNotFound)
    );

    assert_eq!(server.join().expect("server thread joins"), 2);
}

#[cfg(windows)]
#[test]
fn stop_signal_unblocks_pending_accept_without_client() {
    let pipe = unique_pipe_name();
    let service = ServiceCore::new(ServiceState::ready(
        SnapshotGeneration::new(24),
        vec!["C:\\".to_owned()],
        vec![],
    ));
    let stop = StopSignal::new().expect("stop signal is created");
    let server_stop = stop.clone();
    let server_pipe = pipe.clone();
    let server = std::thread::spawn(move || {
        NamedPipeDevServer::serve_until_stopped(&server_pipe, &service, &server_stop)
            .expect("server exits on stop signal")
    });

    std::thread::sleep(std::time::Duration::from_millis(200));
    stop.signal();

    assert_eq!(server.join().expect("server thread joins"), 0);
}

#[cfg(windows)]
#[test]
fn accepted_shutdown_request_stops_the_serve_loop() {
    // First run: bounded serve to observe the transport-captured current-user SID.
    let sid_pipe = unique_pipe_name();
    let sid_service = search_service(SnapshotGeneration::new(25));
    let sid_server_pipe = sid_pipe.clone();
    let sid_server = std::thread::spawn(move || {
        NamedPipeTransport::serve_one(&sid_server_pipe, &sid_service)
            .expect("server handles status request")
    });
    let status = NamedPipeTransport::send_request(
        &sid_pipe,
        ClientIdentity::local_user("S-1-5-21-spoofed"),
        IpcRequest::Status,
    )
    .expect("client receives status response");
    sid_server.join().expect("sid server thread joins");
    let current_user_sid = match status {
        IpcResponse::Status(status) => status.client_sid,
        other => panic!("expected status response, got {other:?}"),
    };
    assert!(current_user_sid.starts_with("S-1-"));

    // Second run: an accepted Shutdown request must end the serve loop without
    // any stop signal being raised.
    let pipe = unique_pipe_name();
    let service = search_service(SnapshotGeneration::new(26));
    service.set_shutdown_policy(ShutdownPolicy::RequireOwnerSid(current_user_sid));
    let stop = StopSignal::new().expect("stop signal is created");
    let server_pipe = pipe.clone();
    let server = std::thread::spawn(move || {
        NamedPipeDevServer::serve_until_stopped(&server_pipe, &service, &stop)
            .expect("server exits after accepted shutdown")
    });

    let response = NamedPipeTransport::send_request(
        &pipe,
        ClientIdentity::local_user("S-1-5-21-spoofed"),
        IpcRequest::Shutdown,
    )
    .expect("client receives shutdown response");
    assert_eq!(response, IpcResponse::ShutdownAccepted);

    assert!(server.join().expect("server thread joins") >= 1);
}

#[cfg(windows)]
#[test]
fn admin_policy_denies_shutdown_from_non_elevated_client() {
    // The outcome under RequireAdministrators depends on whether this test
    // process itself is elevated (elevated dev shells and CI runners with
    // UAC disabled impersonate with Administrators ENABLED), so pin the
    // branch matching the environment: denial + continued serving when
    // non-elevated, acceptance + loop exit when elevated.
    let elevated =
        ffinder_ipc::current_process_is_admin().expect("current process admin state resolves");
    let pipe = unique_pipe_name();
    let service = search_service(SnapshotGeneration::new(29));
    service.set_shutdown_policy(ShutdownPolicy::RequireAdministrators);
    let stop = StopSignal::new().expect("stop signal is created");
    let server_stop = stop.clone();
    let server_pipe = pipe.clone();
    let server = std::thread::spawn(move || {
        NamedPipeDevServer::serve_until_stopped(&server_pipe, &service, &server_stop)
            .expect("server exits cleanly")
    });

    let response = NamedPipeTransport::send_request(
        &pipe,
        ClientIdentity::local_user("S-1-5-21-spoofed"),
        IpcRequest::Shutdown,
    )
    .expect("client receives shutdown response");

    if elevated {
        // Elevated environment: the transport-captured impersonation token
        // reports BUILTIN\Administrators membership, the shutdown is
        // accepted, and the accepted shutdown ends the serve loop.
        assert_eq!(response, IpcResponse::ShutdownAccepted);
        assert_eq!(server.join().expect("server thread joins"), 1);
        return;
    }

    // Non-elevated client: the transport-captured impersonation token must
    // not report BUILTIN\Administrators membership and the
    // RequireAdministrators policy must deny the shutdown.
    assert_eq!(
        response,
        IpcResponse::Error {
            code: IpcErrorCode::PermissionDenied,
            message: "shutdown requires authorization".to_owned(),
        }
    );

    // The denial must not stop the serve loop: a follow-up request is still
    // served on the same loop.
    let status = NamedPipeTransport::send_request(
        &pipe,
        ClientIdentity::local_user("S-1-5-21-spoofed"),
        IpcRequest::Status,
    )
    .expect("client receives status response after denied shutdown");
    match status {
        IpcResponse::Status(status) => assert!(status.client_sid.starts_with("S-1-")),
        other => panic!("expected status response, got {other:?}"),
    }

    stop.signal();
    assert_eq!(server.join().expect("server thread joins"), 2);
}

#[cfg(windows)]
#[test]
fn malformed_client_frame_does_not_stop_serve_loop() {
    let pipe = unique_pipe_name();
    let service = search_service(SnapshotGeneration::new(27));
    let stop = StopSignal::new().expect("stop signal is created");
    let server_stop = stop.clone();
    let server_pipe = pipe.clone();
    let server = std::thread::spawn(move || {
        NamedPipeDevServer::serve_until_stopped(&server_pipe, &service, &server_stop)
            .expect("server survives a faulty client")
    });

    // Client 1 writes an oversized length prefix and disconnects; the serve
    // loop must treat this as a per-connection failure and keep accepting.
    let oversized_length = ((PipeFrame::MAX_PAYLOAD_BYTES + 1) as u32).to_le_bytes();
    write_raw_frame(&pipe, &oversized_length);

    // Client 2 must still be served a valid response afterwards.
    let response = NamedPipeTransport::send_request(
        &pipe,
        ClientIdentity::local_user("S-1-5-21-spoofed"),
        IpcRequest::Status,
    )
    .expect("client receives status response after faulty client");
    match response {
        IpcResponse::Status(status) => assert!(status.client_sid.starts_with("S-1-")),
        other => panic!("expected status response, got {other:?}"),
    }

    stop.signal();
    assert_eq!(server.join().expect("server thread joins"), 1);
}

#[cfg(windows)]
#[test]
fn stop_signal_interrupts_in_flight_silent_client() {
    let pipe = unique_pipe_name();
    let service = ServiceCore::new(ServiceState::ready(
        SnapshotGeneration::new(28),
        vec!["C:\\".to_owned()],
        vec![],
    ));
    let stop = StopSignal::new().expect("stop signal is created");
    let server_stop = stop.clone();
    let server_pipe = pipe.clone();
    let server = std::thread::spawn(move || {
        NamedPipeDevServer::serve_until_stopped(&server_pipe, &service, &server_stop)
            .expect("server exits on stop signal despite silent client")
    });

    // Silent client: connects but never sends a byte, keeping the server's
    // per-request read in flight.
    let silent_client = connect_raw_client(&pipe);

    std::thread::sleep(std::time::Duration::from_millis(200));
    stop.signal();

    assert_eq!(server.join().expect("server thread joins"), 0);
    drop(silent_client);
}

#[cfg(windows)]
#[test]
fn current_process_user_sid_returns_canonical_sid() {
    let sid =
        ffinder_ipc::current_process_user_sid().expect("current process user SID is captured");
    assert!(!sid.is_empty());
    assert!(sid.starts_with("S-1-"));

    // The helper must produce exactly the canonical string the transport
    // captures from an impersonated client, because RequireOwnerSid compares
    // the two with exact string equality: round-trip a Status request and
    // pin the equality.
    let pipe = unique_pipe_name();
    let service = search_service(SnapshotGeneration::new(30));
    let server_pipe = pipe.clone();
    let server = std::thread::spawn(move || {
        NamedPipeTransport::serve_one(&server_pipe, &service)
            .expect("server handles status request")
    });
    let status = NamedPipeTransport::send_request(
        &pipe,
        ClientIdentity::local_user("S-1-5-21-spoofed"),
        IpcRequest::Status,
    )
    .expect("client receives status response");
    server.join().expect("server thread joins");
    match status {
        IpcResponse::Status(status) => assert_eq!(status.client_sid, sid),
        other => panic!("expected status response, got {other:?}"),
    }
}

#[cfg(windows)]
fn assert_status_response_uses_captured_sid(response: IpcResponse, generation: SnapshotGeneration) {
    match response {
        IpcResponse::Status(StatusResponse {
            health,
            generation: actual_generation,
            volumes,
            volume_statuses,
            client_sid,
        }) => {
            assert_eq!(health, ServiceHealth::Ready);
            assert_eq!(actual_generation, Some(generation));
            assert_eq!(volumes, vec!["C:\\".to_owned()]);
            assert_eq!(volume_statuses, vec![VolumeStatus::fresh("C:\\")]);
            assert_ne!(client_sid, "S-1-5-21-test");
            assert!(client_sid.starts_with("S-1-"));
        }
        other => panic!("expected status response, got {other:?}"),
    }
}

#[cfg(windows)]
fn unique_pipe_name() -> NamedPipeName {
    NamedPipeName::new(format!(
        "ffinder-test-{}-{}",
        std::process::id(),
        unique_suffix()
    ))
    .expect("pipe name is valid")
}

#[cfg(windows)]
fn write_raw_frame(pipe: &NamedPipeName, bytes: &[u8]) {
    let mut client = connect_raw_client(pipe);
    client.write_all(bytes).expect("raw frame writes");
}

#[cfg(windows)]
fn connect_raw_client(pipe: &NamedPipeName) -> std::fs::File {
    let mut last_error = None;
    // The server thread can start late on a busy computer.
    for _ in 0..1000 {
        match std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(pipe.as_str())
        {
            Ok(client) => return client,
            Err(error) => {
                last_error = Some(error);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
    }
    panic!("raw pipe client could not connect: {last_error:?}");
}

#[cfg(windows)]
fn search_service(generation: SnapshotGeneration) -> ServiceCore {
    ServiceCore::new(ServiceState::ready(
        generation,
        vec!["C:\\".to_owned()],
        vec![
            SearchDocument::new(
                ItemId::new(1),
                "C:/src/main.rs",
                "main.rs",
                ItemKind::File,
                100,
                20260703,
            ),
            SearchDocument::new(
                ItemId::new(2),
                "C:/src/draft.txt",
                "draft.txt",
                ItemKind::File,
                100,
                20260703,
            ),
        ],
    ))
}

#[cfg(windows)]
fn unique_suffix() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock after epoch")
        .as_nanos()
}

#[cfg(windows)]
#[test]
fn clients_cannot_fabricate_internal_watcher_events() {
    let pipe = NamedPipeName::new(format!("ffinder-test-{}", unique_suffix())).unwrap();
    let server_pipe = pipe.clone();
    let server = std::thread::spawn(move || {
        let service = ServiceCore::new(ServiceState::ready(
            SnapshotGeneration::new(1),
            vec![],
            vec![],
        ));
        NamedPipeTransport::serve_one(&server_pipe, &service).unwrap();
    });
    let response = NamedPipeTransport::send_request(
        &pipe,
        ClientIdentity::service(),
        IpcRequest::FolderRootWatchEvent {
            id: "docs".into(),
            path: "".into(),
            kind: ffinder_ipc::FolderRootWatchEventKind::Offline,
        },
    )
    .unwrap();
    server.join().unwrap();
    assert_eq!(
        response.error_code(),
        Some(ffinder_ipc::IpcErrorCode::PermissionDenied)
    );
}

#[cfg(windows)]
#[test]
fn cancel_interrupts_an_active_search_on_another_connection() {
    let pipe = unique_pipe_name();
    let stop = StopSignal::new().unwrap();
    let doc = SearchDocument::new(
        ItemId::new(1),
        "C:/src/report.txt",
        "report.txt",
        ItemKind::File,
        1,
        20240229,
    );
    let service = ServiceCore::new(ServiceState::ready(
        SnapshotGeneration::new(1),
        vec![],
        vec![doc; 10000],
    ));
    let server = {
        let pipe = pipe.clone();
        let stop = stop.clone();
        std::thread::spawn(move || {
            NamedPipeDevServer::serve_until_stopped(&pipe, &service, &stop).unwrap()
        })
    };
    let send =
        |req| NamedPipeTransport::send_request(&pipe, ClientIdentity::service(), req).unwrap();
    assert!(matches!(send(IpcRequest::Status), IpcResponse::Status(_)));
    let search = {
        let pipe = pipe.clone();
        std::thread::spawn(move || {
            NamedPipeTransport::send_request(
                &pipe,
                ClientIdentity::service(),
                IpcRequest::Search(SearchRequest {
                    // Keep the search active across a client reconnect even on
                    // optimized builds where a type-only scan takes under 1 ms.
                    // The last term rejects every row, so no full page can end
                    // the search early.
                    query: "regex:report ".repeat(127) + "-ext:txt",
                    page: PageSpec {
                        offset: 0,
                        limit: 10,
                    },
                    cancellation_id: Some("running".into()),
                    sort: None,
                    preferred: Vec::new(),
                }),
            )
            .unwrap()
        })
    };
    let cancel = || {
        send(IpcRequest::Cancel(CancelRequest {
            cancellation_id: "running".into(),
        }))
    };
    let mut accepted = false;
    while !search.is_finished() {
        std::thread::sleep(std::time::Duration::from_millis(2));
        if cancel() == IpcResponse::Cancelled {
            accepted = true;
            break;
        }
    }
    let result = search.join().unwrap();
    let late = cancel();
    stop.signal();
    server.join().unwrap();
    assert!(accepted);
    assert_eq!(result.error_code(), Some(IpcErrorCode::SearchCancelled));
    assert_eq!(late.error_code(), Some(IpcErrorCode::CancellationNotFound));
}

#[cfg(windows)]
#[test]
fn stalled_request_does_not_prevent_the_next_client_from_getting_status() {
    check_stalled_peer(&[32, 0, 0, 0, 1]);
}

#[cfg(windows)]
#[test]
fn unread_reply_does_not_prevent_the_next_client_from_getting_status() {
    let request = ffinder_ipc::IpcEnvelope::request(
        ffinder_ipc::RequestId::new(1),
        ClientIdentity::service(),
        IpcRequest::Status,
    );
    check_stalled_peer(&PipeFrame::encode(&request.encode()).unwrap());
}

#[cfg(windows)]
fn check_stalled_peer(frame: &[u8]) {
    let pipe = unique_pipe_name();
    let stop = StopSignal::new().unwrap();
    let server_pipe = pipe.clone();
    let server_stop = stop.clone();
    let server = std::thread::spawn(move || {
        let service = search_service(SnapshotGeneration::new(2));
        NamedPipeDevServer::serve_until_stopped(&server_pipe, &service, &server_stop).unwrap()
    });
    let mut stalled = connect_raw_client(&pipe);
    stalled.write_all(frame).unwrap();
    let next =
        NamedPipeTransport::send_request(&pipe, ClientIdentity::service(), IpcRequest::Status);
    if PipeFrame::decode(frame).is_ok() {
        // Closing the server instance must leave its completed reply readable
        // even after a later request was served on another instance.
        use std::io::Read;
        let mut length = [0u8; 4];
        stalled.read_exact(&mut length).unwrap();
        let size = u32::from_le_bytes(length) as usize;
        assert!(size <= PipeFrame::MAX_PAYLOAD_BYTES);
        let mut payload = vec![0u8; size];
        stalled.read_exact(&mut payload).unwrap();
        assert!(matches!(
            ffinder_ipc::IpcEnvelope::decode(&payload)
                .unwrap()
                .payload(),
            ffinder_ipc::IpcPayload::Response(IpcResponse::Status(_))
        ));
    }
    drop(stalled);
    stop.signal();
    server.join().unwrap();
    assert!(matches!(next, Ok(IpcResponse::Status(_))), "{next:?}");
}

#[cfg(windows)]
#[test]
fn legacy_search_receives_legacy_rows_on_the_same_pipe() {
    use std::io::Read;
    let pipe = unique_pipe_name();
    let service = search_service(SnapshotGeneration::new(1));
    let name = pipe.clone();
    let server =
        std::thread::spawn(move || NamedPipeTransport::serve_one(&name, &service).unwrap());
    let mut raw = connect_raw_client(&pipe);
    let mut request = ffinder_ipc::IpcEnvelope::request(
        ffinder_ipc::RequestId::new(2),
        ClientIdentity::service(),
        IpcRequest::Search(SearchRequest {
            query: "main.rs".into(),
            page: PageSpec {
                offset: 0,
                limit: 10,
            },
            cancellation_id: None,
            sort: None,
            preferred: Vec::new(),
        }),
    )
    .encode();
    // Version 2 messages end before the sort order and the preferred paths.
    request[0] = 2;
    request.truncate(request.len() - 1 - 8);
    raw.write_all(&PipeFrame::encode(&request).unwrap())
        .unwrap();
    let mut length = [0u8; 4];
    raw.read_exact(&mut length).unwrap();
    let mut bytes = vec![0u8; u32::from_le_bytes(length) as usize];
    raw.read_exact(&mut bytes).unwrap();
    server.join().unwrap();
    let reply = ffinder_ipc::IpcEnvelope::decode(&bytes).unwrap();
    assert_eq!(reply.version(), 2);
    let ffinder_ipc::IpcPayload::Response(IpcResponse::Search { rows, .. }) = reply.payload()
    else {
        panic!("expected search reply")
    };
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].metadata(), None);
}

#[cfg(windows)]
#[test]
fn large_search_pages_fit_the_frame_and_resume_at_the_first_omitted_row() {
    let pipe = unique_pipe_name();
    let name = pipe.clone();
    let doc = SearchDocument::new(
        ItemId::new(1),
        format!("C:/{}/sample.txt", "long".repeat(90)),
        "sample.txt",
        ItemKind::File,
        42,
        20240229,
    );
    let service = ServiceCore::new(ServiceState::ready(
        SnapshotGeneration::new(2),
        vec![],
        vec![doc; 300],
    ));
    let server = std::thread::spawn(move || NamedPipeTransport::serve_one(&name, &service));
    let response = NamedPipeTransport::send_request(
        &pipe,
        ClientIdentity::service(),
        IpcRequest::Search(SearchRequest {
            query: "sample".into(),
            page: PageSpec {
                offset: 10,
                limit: 290,
            },
            cancellation_id: None,
            sort: None,
            preferred: Vec::new(),
        }),
    );
    let _ = server.join().unwrap();
    let IpcResponse::Search {
        rows, next_offset, ..
    } = response.unwrap()
    else {
        panic!("expected partial page")
    };
    assert!(!rows.is_empty() && rows.len() < 290);
    assert_eq!(next_offset, Some(10 + rows.len()));
}

#[cfg(windows)]
#[test]
fn unwinding_a_tick_releases_the_pending_accept_before_rebinding() {
    let pipe = unique_pipe_name();
    let name = pipe.clone();
    let panicked = std::thread::spawn(move || {
        let service = search_service(SnapshotGeneration::new(1));
        let _ = NamedPipeDevServer::serve_until_stopped_with_tick(
            &name,
            &service,
            &StopSignal::new().unwrap(),
            std::time::Duration::from_millis(20),
            &mut |_| panic!("simulated tick failure"),
        );
    })
    .join();
    assert!(panicked.is_err());
    let name = pipe.clone();
    let server = std::thread::spawn(move || {
        NamedPipeTransport::serve_one(&name, &search_service(SnapshotGeneration::new(2))).unwrap()
    });
    assert!(matches!(
        NamedPipeTransport::send_request(&pipe, ClientIdentity::service(), IpcRequest::Status),
        Ok(IpcResponse::Status(_))
    ));
    server.join().unwrap();
}

#[cfg(windows)]
#[test]
fn wake_signal_runs_the_tick_before_its_interval() {
    let pipe = NamedPipeName::new(format!("ffinder-wake-{}", std::process::id())).unwrap();
    let stop = StopSignal::new().unwrap();
    let wake = WakeSignal::new().unwrap();
    let (server_stop, server_wake) = (stop.clone(), wake.clone());
    let (ticked, ticks) = std::sync::mpsc::channel();
    let server = std::thread::spawn(move || {
        let service = ServiceCore::new(ServiceState::ready(
            SnapshotGeneration::new(1),
            vec![],
            vec![],
        ));
        NamedPipeDevServer::serve_until_stopped_with_wake(
            &pipe,
            &service,
            &server_stop,
            std::time::Duration::from_secs(3600),
            &server_wake,
            &mut |_: &ServiceCore| ticked.send(()).unwrap(),
        )
        .unwrap();
    });
    for _ in 0..2 {
        wake.signal();
        wake.signal();
        ticks
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("wake runs the tick");
    }
    // Signals close together share one tick.
    assert!(
        ticks
            .recv_timeout(std::time::Duration::from_millis(600))
            .is_err()
    );
    stop.signal();
    server.join().unwrap();
}

#[cfg(windows)]
#[test]
fn clients_that_keep_their_connection_do_not_stop_the_service() {
    let pipe = unique_pipe_name();
    let stop = StopSignal::new().unwrap();
    let (server_pipe, server_stop) = (pipe.clone(), stop.clone());
    let server = std::thread::spawn(move || {
        let service = search_service(SnapshotGeneration::new(2));
        NamedPipeDevServer::serve_until_stopped(&server_pipe, &service, &server_stop)
    });
    let request = ffinder_ipc::IpcEnvelope::request(
        ffinder_ipc::RequestId::new(1),
        ClientIdentity::service(),
        IpcRequest::Status,
    );
    let frame = PipeFrame::encode(&request.encode()).unwrap();
    // More than the connections that the service can have at once.
    let clients: Vec<_> = (0..12)
        .map(|_| {
            use std::io::Read;
            let mut client = connect_raw_client(&pipe);
            client.write_all(&frame).unwrap();
            client.read_exact(&mut [0; 4]).unwrap();
            client
        })
        .collect();
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert!(!server.is_finished());
    drop(clients);
    let next =
        NamedPipeTransport::send_request(&pipe, ClientIdentity::service(), IpcRequest::Status);
    assert!(matches!(next, Ok(IpcResponse::Status(_))), "{next:?}");
    stop.signal();
    assert_eq!(server.join().unwrap().unwrap(), 13);
}
