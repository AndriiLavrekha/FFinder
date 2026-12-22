use ffinder_ipc::{ClientIdentity, IpcRequest, IpcResponse, NamedPipeName, NamedPipeTransport};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

pub fn executable(profile: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_ffinder"));
    cmd.env("LOCALAPPDATA", profile)
        .creation_flags(0x0800_0000)
        .stdin(Stdio::null());
    cmd
}

pub struct Host {
    pub child: Child,
    pipe: NamedPipeName,
}

impl Host {
    pub fn start(profile: &Path, pipe: &NamedPipeName) -> Self {
        let child = executable(profile)
            .args(["service", "--pipe", pipe.segment()])
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let host = Self {
            child,
            pipe: pipe.clone(),
        };
        assert!(matches!(
            host.request(IpcRequest::Status),
            IpcResponse::Status(_)
        ));
        host
    }

    pub fn request(&self, request: IpcRequest) -> IpcResponse {
        NamedPipeTransport::send_request(&self.pipe, ClientIdentity::service(), request).unwrap()
    }

    pub fn shutdown(mut self) {
        assert_eq!(
            self.request(IpcRequest::Shutdown),
            IpcResponse::ShutdownAccepted
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                assert!(status.success());
                return;
            }
            assert!(Instant::now() < deadline, "service failed to stop");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
