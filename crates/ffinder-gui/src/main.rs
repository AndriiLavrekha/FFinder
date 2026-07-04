use ffinder_gui::{FFinderGuiApp, GuiIpcClient, RealGuiIpcClient};

fn main() -> eframe::Result {
    let client: Box<dyn GuiIpcClient> = match RealGuiIpcClient::default_local_service() {
        Ok(client) => Box::new(client),
        Err(error) => Box::new(StartupErrorClient { error }),
    };
    let options = eframe::NativeOptions::default();
    eframe::run_native(
        "FFinder",
        options,
        Box::new(move |_cc| Ok(Box::new(FFinderGuiApp::new(client)))),
    )
}

struct StartupErrorClient {
    error: ffinder_gui::GuiServiceError,
}

impl ffinder_gui::GuiIpcClient for StartupErrorClient {
    fn send(
        &mut self,
        _request: ffinder_ipc::IpcRequest,
    ) -> Result<ffinder_ipc::IpcResponse, ffinder_gui::GuiServiceError> {
        Err(self.error.clone())
    }
}
