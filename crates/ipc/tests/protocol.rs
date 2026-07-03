use ffinder_core_model::SnapshotGeneration;
use ffinder_ipc::{
    CURRENT_PROTOCOL_VERSION, ClientIdentity, IpcEnvelope, IpcErrorCode, IpcPayload, IpcRequest,
    IpcResponse, MAX_REQUEST_BYTES, ProtocolNegotiation, RequestId, ServiceHealth, StatusResponse,
    VolumeFreshness, VolumeStatus,
};

#[test]
fn envelope_roundtrips_version_request_id_identity_and_status_request() {
    let envelope = IpcEnvelope::request(
        RequestId::new(42),
        ClientIdentity::local_user("S-1-5-21-test"),
        IpcRequest::Status,
    );

    let encoded = envelope.encode();
    let decoded = IpcEnvelope::decode(&encoded).expect("envelope decodes");

    assert_eq!(decoded.version(), CURRENT_PROTOCOL_VERSION);
    assert_eq!(decoded.request_id(), RequestId::new(42));
    assert_eq!(decoded.client_identity().sid(), "S-1-5-21-test");
    assert_eq!(decoded.payload(), &IpcPayload::Request(IpcRequest::Status));
}

#[test]
fn oversized_and_unknown_version_messages_return_structured_errors() {
    let oversized = vec![0_u8; MAX_REQUEST_BYTES + 1];

    assert_eq!(
        IpcEnvelope::decode(&oversized).unwrap_err().code(),
        IpcErrorCode::RequestTooLarge
    );

    let mut encoded = IpcEnvelope::request(
        RequestId::new(1),
        ClientIdentity::local_user("S-1-5-21-test"),
        IpcRequest::Status,
    )
    .encode();
    encoded[0] = CURRENT_PROTOCOL_VERSION + 1;

    assert_eq!(
        IpcEnvelope::decode(&encoded).unwrap_err().code(),
        IpcErrorCode::UnsupportedVersion
    );
}

#[test]
fn malformed_messages_return_structured_decode_errors() {
    assert_eq!(
        IpcEnvelope::decode(&[]).unwrap_err().code(),
        IpcErrorCode::MalformedMessage
    );

    let mut truncated = IpcEnvelope::request(
        RequestId::new(99),
        ClientIdentity::local_user("S-1-5-21-test"),
        IpcRequest::Status,
    )
    .encode();
    truncated.pop();

    assert_eq!(
        IpcEnvelope::decode(&truncated).unwrap_err().code(),
        IpcErrorCode::MalformedMessage
    );
}

#[test]
fn negotiation_accepts_overlapping_version_range_and_rejects_mismatch() {
    let accepted =
        ProtocolNegotiation::negotiate(CURRENT_PROTOCOL_VERSION, CURRENT_PROTOCOL_VERSION)
            .expect("versions overlap");

    assert_eq!(accepted.version(), CURRENT_PROTOCOL_VERSION);

    let rejected =
        ProtocolNegotiation::negotiate(CURRENT_PROTOCOL_VERSION + 1, CURRENT_PROTOCOL_VERSION + 2)
            .unwrap_err();

    assert_eq!(rejected.code(), IpcErrorCode::UnsupportedVersion);
}

#[test]
fn response_errors_roundtrip_with_stable_code_and_message() {
    let response = IpcEnvelope::response(
        RequestId::new(7),
        IpcResponse::Error {
            code: IpcErrorCode::MalformedMessage,
            message: "bad request".to_owned(),
        },
    );

    let decoded = IpcEnvelope::decode(&response.encode()).expect("response decodes");

    assert_eq!(
        decoded.payload(),
        &IpcPayload::Response(IpcResponse::Error {
            code: IpcErrorCode::MalformedMessage,
            message: "bad request".to_owned(),
        })
    );
}

#[test]
fn status_response_roundtrips_phase05_volume_freshness() {
    let response = IpcEnvelope::response(
        RequestId::new(8),
        IpcResponse::Status(StatusResponse {
            health: ServiceHealth::RebuildRequired,
            generation: Some(SnapshotGeneration::new(42)),
            volumes: vec!["C:\\".to_owned()],
            volume_statuses: vec![VolumeStatus::dirty(
                "C:\\",
                VolumeFreshness::RebuildRequired,
                "journal-mismatch",
            )],
            client_sid: "S-1-5-21-test".to_owned(),
        }),
    );

    let decoded = IpcEnvelope::decode(&response.encode()).expect("response decodes");

    assert_eq!(decoded.payload(), response.payload());
}
