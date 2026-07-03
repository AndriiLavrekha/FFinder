use ffinder_core_model::SnapshotGeneration;
use ffinder_ipc::{
    ClientIdentity, IpcRequest, IpcResponse, NamedPipeName, NamedPipeTransport, PipeFrame,
    PipeTransportErrorCode, ServiceCore, ServiceHealth, ServiceState, StatusResponse,
};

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

    assert_eq!(
        response,
        IpcResponse::Status(StatusResponse {
            health: ServiceHealth::Ready,
            generation: Some(SnapshotGeneration::new(17)),
            volumes: vec!["C:\\".to_owned()],
            client_sid: "S-1-5-21-test".to_owned(),
        })
    );
    server.join().expect("server thread joins");
}

#[cfg(windows)]
fn unique_suffix() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock after epoch")
        .as_nanos()
}
