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
        Ok(IpcResponse::ShutdownAccepted)
    }
}

#[test]
fn portable_restart_notifies_service_with_fixed_event_request() {
    let mut client = FakeClient::default();

    let request = notify_portable_restart(&mut client).expect("portable restart notifies");

    assert_eq!(request, IpcRequest::PortableChildRestarted);
    assert_eq!(client.requests, vec![IpcRequest::PortableChildRestarted]);
}
