use ffinder_app::notify_portable_restart;
use ffinder_gui::{GuiIpcClient, GuiServiceError};
use ffinder_ipc::{IpcRequest, IpcResponse};

#[derive(Default)]
struct FakeClient {
    requests: Vec<IpcRequest>,
}

impl GuiIpcClient for FakeClient {
    fn send(&mut self, request: IpcRequest) -> Result<IpcResponse, GuiServiceError> {
        self.requests.push(request);
        match self.requests.last() {
            Some(IpcRequest::Negotiate { .. }) => Ok(IpcResponse::Negotiated {
                version: ffinder_ipc::CURRENT_PROTOCOL_VERSION,
            }),
            Some(IpcRequest::PortableChildRestarted) => {
                Ok(IpcResponse::PortableChildRestartedAccepted)
            }
            other => panic!("unexpected request: {other:?}"),
        }
    }
}

#[test]
fn portable_restart_notifies_service_with_fixed_event_request() {
    let mut client = FakeClient::default();

    let request = notify_portable_restart(&mut client).expect("portable restart notifies");

    assert_eq!(request, IpcRequest::PortableChildRestarted);
    assert_eq!(
        client.requests,
        vec![
            IpcRequest::Negotiate {
                client_min_version: ffinder_ipc::CURRENT_PROTOCOL_VERSION,
                client_max_version: ffinder_ipc::CURRENT_PROTOCOL_VERSION,
            },
            IpcRequest::PortableChildRestarted,
        ]
    );
}
