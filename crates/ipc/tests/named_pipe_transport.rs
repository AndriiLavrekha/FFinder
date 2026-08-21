use ffinder_core_model::{ItemId, ItemKind, SnapshotGeneration};
use ffinder_ipc::{
    CURRENT_PROTOCOL_VERSION, CancelRequest, ClientIdentity, ConcurrentServerLimits, IpcEnvelope,
    IpcErrorCode, IpcPayload, IpcRequest, IpcResponse, NamedPipeDevServer, NamedPipeName,
    NamedPipeTransport, PageSpec, PipeFrame, PipeSecurityDescriptor, PipeTransportErrorCode,
    RequestId, SearchRequest, ServiceCore, ServiceHealth, ServiceState, ShutdownPolicy,
    StatusResponse, StopSignal, VolumeStatus,
};
#[cfg(all(windows, feature = "test-dispatch-barrier"))]
use ffinder_ipc::{ConcurrentAcceptCancellationTestHook, ConcurrentDispatchTestBarrier};
use ffinder_query_engine::{SearchDocument, SearchResultRow};

#[cfg(windows)]
use std::io::{Read, Write};
#[cfg(windows)]
use std::sync::mpsc::{TrySendError, sync_channel};
#[cfg(windows)]
use std::sync::{Arc, Barrier};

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
    let descriptor = PipeSecurityDescriptor::default_local_service();

    assert_eq!(
        descriptor.sddl(),
        "D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;OW)(A;;GRGW;;;AU)"
    );
    assert!(descriptor.allows_local_system());
    assert!(descriptor.allows_builtin_administrators());
    assert!(descriptor.allows_authenticated_users_read_write());
}

#[test]
fn concurrent_server_limits_reject_zero_bounds_and_expose_test_defaults() {
    assert!(ConcurrentServerLimits::new(0, 1).is_none());
    assert!(ConcurrentServerLimits::new(1, 0).is_none());

    let limits = ConcurrentServerLimits::for_tests();
    assert!(limits.max_active_connections() > 0);
    assert!(limits.max_queued_requests() > 0);
}

#[test]
fn concurrent_server_production_limits_are_finite_and_nonzero() {
    let limits = ConcurrentServerLimits::default();

    assert!(limits.max_active_connections() > 0);
    assert!(limits.max_queued_requests() > 0);
    assert!(limits.max_active_connections() < usize::MAX);
    assert!(limits.max_queued_requests() < usize::MAX);
}

#[cfg(windows)]
#[test]
fn bounded_dispatch_queue_rejects_a_second_synthetic_item_without_blocking() {
    struct SyntheticDispatchItem {
        request_id: ffinder_ipc::RequestId,
        client_sid: String,
        client_is_admin: bool,
        request: IpcRequest,
        reply: std::sync::mpsc::SyncSender<IpcResponse>,
    }

    fn synthetic_item(request_id: u64) -> SyntheticDispatchItem {
        let (reply, _receiver) = sync_channel(1);
        SyntheticDispatchItem {
            request_id: ffinder_ipc::RequestId::new(request_id),
            client_sid: "S-1-5-21-synthetic".to_owned(),
            client_is_admin: false,
            request: IpcRequest::Status,
            reply,
        }
    }

    let (dispatch, _receiver) = sync_channel(1);
    dispatch
        .try_send(synthetic_item(1))
        .expect("first bounded dispatch item is admitted");

    match dispatch.try_send(synthetic_item(2)) {
        Err(TrySendError::Full(item)) => {
            assert_eq!(item.request_id.get(), 2);
            assert_eq!(item.client_sid, "S-1-5-21-synthetic");
            assert!(!item.client_is_admin);
            assert_eq!(item.request, IpcRequest::Status);
            drop(item.reply);
        }
        other => panic!("expected a full bounded dispatch queue, got {other:?}"),
    }
}

#[cfg(windows)]
#[test]
fn concurrent_server_overloads_second_client_while_first_client_has_partial_frame() {
    let pipe = unique_pipe_name();
    let service = search_service(SnapshotGeneration::new(31));
    let stop = StopSignal::new().expect("stop signal is created");
    let server_pipe = pipe.clone();
    let server_stop = stop.clone();
    let limits = ConcurrentServerLimits::new(1, 1).expect("nonzero limits are valid");
    let server = std::thread::spawn(move || {
        NamedPipeDevServer::serve_until_stopped_concurrent(
            &server_pipe,
            &service,
            &server_stop,
            limits,
        )
        .expect("concurrent server exits cleanly")
    });

    let mut slow_client = connect_raw_client(&pipe);
    slow_client
        .write_all(&[4, 0])
        .expect("partial length prefix writes");
    // `send_request` cannot open its own connection until the acceptor has
    // accepted this one, spawned its worker, and created another pipe
    // instance. That ordering is the admission barrier; no timing sleep is
    // needed to prove the first worker holds the sole slot.

    let response = NamedPipeTransport::send_request(
        &pipe,
        ClientIdentity::local_user("S-1-5-21-spoofed"),
        IpcRequest::Status,
    )
    .expect("overloaded client receives a framed response");
    assert_eq!(response.error_code(), Some(IpcErrorCode::Overloaded));

    drop(slow_client);
    stop.signal();
    assert_eq!(server.join().expect("server thread joins"), 0);
}

#[cfg(windows)]
#[test]
fn concurrent_server_recovers_after_partial_and_oversized_clients() {
    let pipe = unique_pipe_name();
    let service = search_service(SnapshotGeneration::new(41));
    let stop = StopSignal::new().expect("stop signal is created");
    let server_pipe = pipe.clone();
    let server_stop = stop.clone();
    let limits = ConcurrentServerLimits::new(1, 1).expect("nonzero limits are valid");
    let server = std::thread::spawn(move || {
        NamedPipeDevServer::serve_until_stopped_concurrent(
            &server_pipe,
            &service,
            &server_stop,
            limits,
        )
        .expect("concurrent server exits cleanly")
    });

    let mut slow_client = connect_raw_client(&pipe);
    slow_client
        .write_all(&[4, 0])
        .expect("partial length prefix writes");
    let overloaded = NamedPipeTransport::send_request(
        &pipe,
        ClientIdentity::local_user("S-1-5-21-spoofed"),
        IpcRequest::Status,
    )
    .expect("partial-frame contention receives a response");
    assert_eq!(overloaded.error_code(), Some(IpcErrorCode::Overloaded));

    drop(slow_client);
    let oversized_length = ((PipeFrame::MAX_PAYLOAD_BYTES + 1) as u32).to_le_bytes();
    write_raw_frame(&pipe, &oversized_length);

    let response = status_after_worker_release(&pipe);
    assert_status_response_uses_captured_sid(response, SnapshotGeneration::new(41));

    stop.signal();
    assert_eq!(server.join().expect("server thread joins"), 1);
}

#[cfg(windows)]
#[test]
fn concurrent_server_admits_status_after_partial_overload_client_releases_capacity() {
    let pipe = unique_pipe_name();
    let service = search_service(SnapshotGeneration::new(45));
    let stop = StopSignal::new().expect("stop signal is created");
    let server_pipe = pipe.clone();
    let server_stop = stop.clone();
    let limits = ConcurrentServerLimits::new(1, 1).expect("nonzero limits are valid");
    let server = std::thread::spawn(move || {
        NamedPipeDevServer::serve_until_stopped_concurrent(
            &server_pipe,
            &service,
            &server_stop,
            limits,
        )
        .expect("concurrent server exits cleanly")
    });

    let mut admitted_partial = connect_raw_client(&pipe);
    admitted_partial
        .write_all(&[4, 0])
        .expect("admitted partial length prefix writes");
    let mut overload_partial = connect_raw_client(&pipe);
    overload_partial
        .write_all(&[4, 0])
        .expect("over-capacity partial length prefix writes");

    drop(admitted_partial);
    let status = NamedPipeTransport::send_request(
        &pipe,
        ClientIdentity::local_user("S-1-5-21-spoofed"),
        IpcRequest::Status,
    );

    drop(overload_partial);
    stop.signal();
    assert_eq!(server.join().expect("server thread joins"), 1);
    assert_status_response_uses_captured_sid(
        status.expect("status progresses after an over-capacity partial client"),
        SnapshotGeneration::new(45),
    );
}

#[cfg(all(windows, feature = "test-dispatch-barrier"))]
#[test]
fn concurrent_server_preserves_connection_that_completes_after_injected_cancel_failure() {
    let pipe = unique_pipe_name();
    let service = search_service(SnapshotGeneration::new(46));
    let stop = StopSignal::new().expect("stop signal is created");
    let accept_hook = ConcurrentAcceptCancellationTestHook::install_cancellation_failure(&pipe)
        .expect("accept cancellation hook installs");
    let server_pipe = pipe.clone();
    let server_stop = stop.clone();
    let server = std::thread::spawn(move || {
        NamedPipeDevServer::serve_until_stopped_concurrent(
            &server_pipe,
            &service,
            &server_stop,
            ConcurrentServerLimits::for_tests(),
        )
        .expect("concurrent server exits cleanly")
    });

    assert!(accept_hook.wait_until_cancellation_is_attempted(std::time::Duration::from_secs(2)));
    let mut client = connect_raw_client(&pipe);
    write_raw_request(&mut client, RequestId::new(90), IpcRequest::Status);
    accept_hook.release_cancellation();

    let response = read_raw_response(&mut client);
    assert_eq!(response.request_id(), RequestId::new(90));
    assert!(matches!(
        response.payload(),
        IpcPayload::Response(IpcResponse::Status(_))
    ));

    drop(client);
    stop.signal();
    assert_eq!(server.join().expect("server thread joins"), 1);
}

#[cfg(all(windows, feature = "test-dispatch-barrier"))]
#[test]
fn concurrent_server_cancels_admitted_search_while_a_slow_client_holds_capacity() {
    let pipe = unique_pipe_name();
    let service = search_service(SnapshotGeneration::new(42));
    let stop = StopSignal::new().expect("stop signal is created");
    let search_request_id = RequestId::new(80);
    let cancel_request_id = RequestId::new(81);
    let dispatch_barrier =
        ConcurrentDispatchTestBarrier::install(search_request_id, cancel_request_id)
            .expect("test dispatch barrier installs");
    let server_pipe = pipe.clone();
    let server_stop = stop.clone();
    let limits = ConcurrentServerLimits::new(3, 1).expect("nonzero limits are valid");
    let server = std::thread::spawn(move || {
        NamedPipeDevServer::serve_until_stopped_concurrent(
            &server_pipe,
            &service,
            &server_stop,
            limits,
        )
        .expect("concurrent server exits cleanly")
    });

    let mut slow_client = connect_raw_client(&pipe);
    slow_client
        .write_all(&[4, 0])
        .expect("partial length prefix writes");
    let mut search_client = connect_raw_client(&pipe);
    write_raw_request(
        &mut search_client,
        search_request_id,
        IpcRequest::Search(SearchRequest {
            query: "main".to_owned(),
            page: PageSpec {
                offset: 0,
                limit: 10,
            },
            cancellation_id: Some("concurrent-cancel-1".to_owned()),
        }),
    );

    assert!(dispatch_barrier.wait_until_search_is_dispatching(std::time::Duration::from_secs(1)));

    let mut cancel_client = connect_raw_client(&pipe);
    write_raw_request(
        &mut cancel_client,
        cancel_request_id,
        IpcRequest::Cancel(CancelRequest {
            cancellation_id: "concurrent-cancel-1".to_owned(),
        }),
    );
    assert!(dispatch_barrier.wait_until_cancel_is_queued(std::time::Duration::from_secs(1)));

    dispatch_barrier.release_search();

    let search_response = read_raw_response(&mut search_client);
    assert_eq!(search_response.request_id(), search_request_id);
    assert!(matches!(
        search_response.payload(),
        IpcPayload::Response(IpcResponse::Search { .. })
    ));

    let cancel_response = read_raw_response(&mut cancel_client);
    assert_eq!(cancel_response.request_id(), cancel_request_id);
    assert_eq!(
        cancel_response.payload(),
        &IpcPayload::Response(IpcResponse::Cancelled)
    );

    drop(slow_client);
    drop(search_client);
    drop(cancel_client);
    stop.signal();
    assert_eq!(server.join().expect("server thread joins"), 2);
}

#[cfg(windows)]
#[test]
fn concurrent_server_denies_shutdown_without_stopping_other_clients() {
    let pipe = unique_pipe_name();
    let service = search_service(SnapshotGeneration::new(43));
    service.set_shutdown_policy(ShutdownPolicy::Deny);
    let stop = StopSignal::new().expect("stop signal is created");
    let server_pipe = pipe.clone();
    let server_stop = stop.clone();
    let limits = ConcurrentServerLimits::new(2, 2).expect("nonzero limits are valid");
    let server = std::thread::spawn(move || {
        NamedPipeDevServer::serve_until_stopped_concurrent(
            &server_pipe,
            &service,
            &server_stop,
            limits,
        )
        .expect("concurrent server exits cleanly")
    });

    let mut slow_client = connect_raw_client(&pipe);
    slow_client
        .write_all(&[4, 0])
        .expect("partial length prefix writes");
    let denied = NamedPipeTransport::send_request(
        &pipe,
        ClientIdentity::local_user("S-1-5-21-spoofed"),
        IpcRequest::Shutdown,
    )
    .expect("unauthorized shutdown receives a response");
    assert_eq!(denied.error_code(), Some(IpcErrorCode::PermissionDenied));

    drop(slow_client);
    let response = status_after_worker_release(&pipe);
    assert_status_response_uses_captured_sid(response, SnapshotGeneration::new(43));

    stop.signal();
    assert_eq!(server.join().expect("server thread joins"), 2);
}

#[cfg(windows)]
#[test]
fn concurrent_server_completes_authorized_shutdown_with_a_racing_connection() {
    let pipe = unique_pipe_name();
    let service = search_service(SnapshotGeneration::new(44));
    service.set_shutdown_policy(ShutdownPolicy::RequireOwnerSid(
        ffinder_ipc::current_process_user_sid().expect("current user SID resolves"),
    ));
    let stop = StopSignal::new().expect("stop signal is created");
    let server_pipe = pipe.clone();
    let server_stop = stop.clone();
    let limits = ConcurrentServerLimits::new(2, 2).expect("nonzero limits are valid");
    let server = std::thread::spawn(move || {
        NamedPipeDevServer::serve_until_stopped_concurrent(
            &server_pipe,
            &service,
            &server_stop,
            limits,
        )
        .expect("concurrent server exits cleanly")
    });

    let start = Arc::new(Barrier::new(3));
    let connect_pipe = pipe.clone();
    let connect_start = Arc::clone(&start);
    let racing_connection = std::thread::spawn(move || {
        connect_start.wait();
        connect_raw_client_path(connect_pipe.as_str())
    });
    let shutdown_pipe = pipe.clone();
    let shutdown_start = Arc::clone(&start);
    let shutdown = std::thread::spawn(move || {
        shutdown_start.wait();
        NamedPipeTransport::send_request(
            &shutdown_pipe,
            ClientIdentity::local_user("S-1-5-21-spoofed"),
            IpcRequest::Shutdown,
        )
        .expect("authorized shutdown receives a response")
    });

    start.wait();
    assert_eq!(
        shutdown.join().expect("shutdown thread joins"),
        IpcResponse::ShutdownAccepted
    );
    if let Ok(racing_client) = racing_connection.join().expect("connection thread joins") {
        drop(racing_client);
    }
    assert_eq!(server.join().expect("server thread joins"), 1);
}

#[cfg(windows)]
#[test]
fn concurrent_server_serves_two_status_clients_while_a_partial_client_holds_one_slot() {
    let pipe = unique_pipe_name();
    let service = search_service(SnapshotGeneration::new(32));
    let stop = StopSignal::new().expect("stop signal is created");
    let server_pipe = pipe.clone();
    let server_stop = stop.clone();
    let limits = ConcurrentServerLimits::new(2, 2).expect("nonzero limits are valid");
    let server = std::thread::spawn(move || {
        NamedPipeDevServer::serve_until_stopped_concurrent(
            &server_pipe,
            &service,
            &server_stop,
            limits,
        )
        .expect("concurrent server exits cleanly")
    });

    let mut slow_client = connect_raw_client(&pipe);
    slow_client
        .write_all(&[4, 0])
        .expect("partial length prefix writes");
    // The first status connection below is the deterministic admission barrier
    // after this partial-frame worker has been spawned.

    for _ in 0..2 {
        let response = NamedPipeTransport::send_request(
            &pipe,
            ClientIdentity::local_user("S-1-5-21-spoofed"),
            IpcRequest::Status,
        )
        .expect("status client receives a response while slow client is connected");
        assert_status_response_uses_captured_sid(response, SnapshotGeneration::new(32));
    }

    drop(slow_client);
    stop.signal();
    assert_eq!(server.join().expect("server thread joins"), 2);
}

#[cfg(windows)]
#[test]
fn concurrent_server_stops_when_status_client_leaves_response_payload_unread() {
    let pipe = unique_pipe_name();
    let service = search_service(SnapshotGeneration::new(33));
    let stop = StopSignal::new().expect("stop signal is created");
    let server_pipe = pipe.clone();
    let server_stop = stop.clone();
    let limits = ConcurrentServerLimits::new(1, 1).expect("nonzero limits are valid");
    let (done_tx, done_rx) = sync_channel(1);
    let server = std::thread::spawn(move || {
        let result = NamedPipeDevServer::serve_until_stopped_concurrent(
            &server_pipe,
            &service,
            &server_stop,
            limits,
        );
        done_tx.send(result).expect("server result is observed");
    });

    let mut client = connect_raw_client(&pipe);
    write_raw_request(&mut client, RequestId::new(70), IpcRequest::Status);
    let mut response_length = [0_u8; 4];
    client
        .read_exact(&mut response_length)
        .expect("server has written the response header");
    assert!(u32::from_le_bytes(response_length) > 0);

    stop.signal();
    assert_eq!(
        done_rx
            .recv_timeout(std::time::Duration::from_secs(2))
            .expect("stop cancels the unread response flush")
            .expect("server exits cleanly"),
        1
    );
    drop(client);
    server.join().expect("server thread joins");
}

#[cfg(windows)]
#[test]
fn concurrent_server_completes_shutdown_before_client_reads_response_payload() {
    let pipe = unique_pipe_name();
    let service = search_service(SnapshotGeneration::new(34));
    service.set_shutdown_policy(ShutdownPolicy::RequireOwnerSid(
        ffinder_ipc::current_process_user_sid().expect("current process SID is captured"),
    ));
    let stop = StopSignal::new().expect("stop signal is created");
    let server_pipe = pipe.clone();
    let server_stop = stop.clone();
    let limits = ConcurrentServerLimits::new(1, 1).expect("nonzero limits are valid");
    let (done_tx, done_rx) = sync_channel(1);
    let server = std::thread::spawn(move || {
        let result = NamedPipeDevServer::serve_until_stopped_concurrent(
            &server_pipe,
            &service,
            &server_stop,
            limits,
        );
        done_tx.send(result).expect("server result is observed");
    });

    let mut client = connect_raw_client(&pipe);
    write_raw_request(&mut client, RequestId::new(71), IpcRequest::Shutdown);

    assert_eq!(
        done_rx
            .recv_timeout(std::time::Duration::from_secs(2))
            .expect("shutdown does not wait for the unread response payload")
            .expect("server exits cleanly"),
        1
    );
    drop(client);
    server.join().expect("server thread joins");
}

#[cfg(windows)]
#[test]
fn named_pipe_transport_rejects_remote_unc_clients() {
    let pipe = unique_pipe_name();
    let service = search_service(SnapshotGeneration::new(35));
    let stop = StopSignal::new().expect("stop signal is created");
    let server_pipe = pipe.clone();
    let server_stop = stop.clone();
    let server = std::thread::spawn(move || {
        NamedPipeDevServer::serve_until_stopped(&server_pipe, &service, &server_stop)
            .expect("server exits cleanly")
    });

    let remote_path = format!(r"\\localhost\pipe\{}", pipe.segment());
    let error = connect_raw_client_path(&remote_path).expect_err("remote client is rejected");
    assert_eq!(error.raw_os_error(), Some(5));

    stop.signal();
    assert_eq!(server.join().expect("server thread joins"), 0);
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
        }),
    )
    .expect("client receives search response");

    assert_eq!(
        response,
        IpcResponse::Search {
            generation: SnapshotGeneration::new(19),
            rows: vec![SearchResultRow::new(ItemId::new(1), "C:/src/main.rs")],
            next_offset: None,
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
fn sequential_server_returns_framed_malformed_message_for_response_envelope() {
    let pipe = unique_pipe_name();
    let service = search_service(SnapshotGeneration::new(47));
    let server_pipe = pipe.clone();
    let server = std::thread::spawn(move || NamedPipeTransport::serve_one(&server_pipe, &service));

    let request_id = RequestId::new(91);
    let mut client = connect_raw_client(&pipe);
    let response_envelope = IpcEnvelope::response(request_id, IpcResponse::ShutdownAccepted);
    client
        .write_all(&PipeFrame::encode(&response_envelope.encode()).expect("response frame encodes"))
        .expect("response envelope writes");

    let response = read_raw_response(&mut client);
    server
        .join()
        .expect("server thread joins")
        .expect("server returns a framed malformed-message response");
    assert_eq!(response.request_id(), request_id);
    assert_eq!(
        response.payload(),
        &IpcPayload::Response(IpcResponse::Error {
            code: IpcErrorCode::MalformedMessage,
            message: "server expected request envelope".to_owned(),
        })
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
    assert_eq!(cancel, IpcResponse::Cancelled);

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
fn write_raw_request(client: &mut std::fs::File, request_id: RequestId, request: IpcRequest) {
    let envelope = IpcEnvelope::request(
        request_id,
        ClientIdentity::local_user("S-1-5-21-spoofed"),
        request,
    );
    client
        .write_all(&PipeFrame::encode(&envelope.encode()).expect("request frame encodes"))
        .expect("raw request writes");
}

#[cfg(windows)]
fn read_raw_response(client: &mut std::fs::File) -> IpcEnvelope {
    let mut length = [0_u8; 4];
    client
        .read_exact(&mut length)
        .expect("response frame length reads");
    let payload_length = u32::from_le_bytes(length) as usize;
    assert!(payload_length <= PipeFrame::MAX_PAYLOAD_BYTES);
    let mut payload = vec![0_u8; payload_length];
    client
        .read_exact(&mut payload)
        .expect("response frame payload reads");
    IpcEnvelope::decode(&payload).expect("response envelope decodes")
}

#[cfg(windows)]
fn connect_raw_client(pipe: &NamedPipeName) -> std::fs::File {
    connect_raw_client_path(pipe.as_str()).expect("raw pipe client could not connect")
}

#[cfg(windows)]
fn connect_raw_client_path(path: &str) -> std::io::Result<std::fs::File> {
    let mut last_error = None;
    for _ in 0..100 {
        match std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
        {
            Ok(client) => return Ok(client),
            Err(error) => {
                last_error = Some(error);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
    }
    Err(last_error.expect("client attempts produce an I/O error"))
}

#[cfg(windows)]
fn status_after_worker_release(pipe: &NamedPipeName) -> IpcResponse {
    for _ in 0..100 {
        let response = NamedPipeTransport::send_request(
            pipe,
            ClientIdentity::local_user("S-1-5-21-spoofed"),
            IpcRequest::Status,
        )
        .expect("status request receives a framed response");
        if response.error_code() != Some(IpcErrorCode::Overloaded) {
            return response;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("worker capacity was not released after the malformed client closed");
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
