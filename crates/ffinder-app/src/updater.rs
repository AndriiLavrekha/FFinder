//! Downloads, verifies and installs signed updates. See ADR 0007.
//!
//! The running tray cannot replace its own files. It copies the program to
//! the updates folder and exits. That copy stops the background service, runs
//! Windows Installer and starts the installed program again.

use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use ffinder_gui::{UpdateInstaller, system_command};
use minisign_verify::{PublicKey, Signature};
use semver::Version;

use crate::single_instance::{SingleInstance, TRAY_SINGLE_INSTANCE_NAME};

/// The publisher holds the private key offline. Replacing this file means users
/// of older versions must install the next release by hand.
const PUBLIC_KEY: &str = include_str!("../../../assets/update-key.pub");
const DOWNLOADS: &str = "https://github.com/AndriiLavrekha/FFinder/releases/download";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const FILE_SHARE_READ: u32 = 1;
const EXIT_TIMEOUT: Duration = Duration::from_secs(60);

pub(crate) struct Updater {
    directory: PathBuf,
    downloads: String,
    key: PublicKey,
}

impl Updater {
    /// Only the copy installed by Windows Installer can update itself.
    pub(crate) fn for_installed_copy() -> Option<Self> {
        let executable = std::env::current_exe().ok()?;
        crate::installed_startup::is_installed(&executable)
            .ok()?
            .then(Self::load)?
            .ok()
    }

    fn load() -> Result<Self, String> {
        Ok(Self {
            directory: dirs::data_local_dir()
                .ok_or("The local application folder is unavailable.")?
                .join("FFinder")
                .join("updates"),
            downloads: DOWNLOADS.into(),
            key: PublicKey::decode(PUBLIC_KEY)
                .map_err(|_| "This build has no update signing key.")?,
        })
    }

    fn package(&self) -> PathBuf {
        self.directory.join("update.msi")
    }

    fn signature(&self) -> PathBuf {
        self.directory.join("update.msi.minisig")
    }

    fn result(&self) -> PathBuf {
        self.directory.join("result.txt")
    }

    fn download(&self, url: &str, target: &Path) -> Result<(), String> {
        // Only the local test server uses plain HTTP.
        let local = cfg!(test) && self.downloads.starts_with("http://127.0.0.1:");
        let protocol = if local { "=http" } else { "=https" };
        let status = system_command("curl.exe")?
            // Must come first: ignores the user's curl configuration.
            .arg("--disable")
            .args(["--silent", "--fail", "--location", "--max-redirs", "5"])
            .args(["--proto", protocol, "--proto-redir", protocol])
            .args(["--connect-timeout", "15", "--max-time", "900"])
            .args(["--max-filesize", "100000000", "--user-agent", "FFinder"])
            .arg("--output")
            .arg(target)
            .arg(url)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|error| format!("Could not start the download: {error}"))?;
        if status.success() {
            Ok(())
        } else {
            Err("The update could not be downloaded.".into())
        }
    }

    /// Returns the open package. Holding it keeps other programs from
    /// changing the file between this check and the installation.
    fn verified_package(&self, version: &Version) -> Result<File, String> {
        let signature = fs::read_to_string(self.signature())
            .map_err(|error| format!("Cannot read the update signature: {error}"))?;
        let mut package = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(self.package())
            .map_err(|error| format!("Cannot read the update: {error}"))?;
        let mut bytes = Vec::new();
        package
            .read_to_end(&mut bytes)
            .map_err(|error| format!("Cannot read the update: {error}"))?;
        verify(&self.key, version, &bytes, &signature)?;
        Ok(package)
    }

    fn install(&self, version: &Version, executable: &Path) -> Result<(), String> {
        let current = option_env!("FFINDER_VERSION").and_then(|text| Version::parse(text).ok());
        if current.is_none_or(|current| version.cmp_precedence(&current).is_le()) {
            return Err("The update is not newer than the installed version.".into());
        }
        let package = self.verified_package(version)?;
        // An error means that no service is running.
        let _ = crate::tray_app::send_service_request(ffinder_ipc::IpcRequest::Shutdown);
        wait_until_unused(executable, EXIT_TIMEOUT)?;
        let status = system_command("msiexec.exe")?
            .arg("/i")
            .arg(self.package())
            .args(["/qn", "/norestart", "/L*v"])
            .arg(self.directory.join("install.log"))
            .status()
            .map_err(|error| format!("Could not start Windows Installer: {error}"))?;
        drop(package);
        match status.code() {
            // 3010 and 1641: installed, Windows wants a restart.
            Some(0 | 3010 | 1641) => Ok(()),
            code => Err(format!(
                "Windows Installer stopped with code {}. The previous version was kept.",
                code.unwrap_or(-1)
            )),
        }
    }
}

impl UpdateInstaller for Updater {
    fn prepare(&self, version: &Version) -> Result<(), String> {
        fs::create_dir_all(&self.directory)
            .map_err(|error| format!("Cannot create the updates folder: {error}"))?;
        let url = format!(
            "{}/v{version}/FFinder-{version}-windows-x64.msi",
            self.downloads
        );
        self.download(&format!("{url}.minisig"), &self.signature())?;
        self.download(&url, &self.package())?;
        self.verified_package(version).map(drop)
    }

    fn launch(&self, version: &Version, show: bool) -> Result<(), String> {
        let _changes = crate::file_actions::update_guard()?;
        let executable = std::env::current_exe().map_err(|error| error.to_string())?;
        let helper = self.directory.join("helper");
        copy_program(&executable, &helper)
            .map_err(|error| format!("Cannot prepare the update: {error}"))?;
        let mut command = Command::new(helper.join("ffinder.exe"));
        command
            .args(["admin", "apply-update", &version.to_string()])
            .current_dir(&self.directory)
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if show {
            command.arg("--show");
        }
        command
            .spawn()
            .map(drop)
            .map_err(|error| format!("Cannot start the update: {error}"))
    }

    fn take_result(&self) -> Option<String> {
        let text = fs::read_to_string(self.result()).ok()?;
        for file in [self.result(), self.package(), self.signature()] {
            let _ = fs::remove_file(file);
        }
        Some(text)
    }
}

fn verify(
    key: &PublicKey,
    version: &Version,
    package: &[u8],
    signature: &str,
) -> Result<(), String> {
    let refuse = |_| "The update signature is not valid. Nothing was installed.".to_owned();
    let signature = Signature::decode(signature).map_err(refuse)?;
    key.verify(package, &signature, false).map_err(refuse)?;
    // The signed comment stops an older signed package from being offered
    // under a newer version.
    if signature.trusted_comment() != format!("FFinder {version} windows-x64") {
        return Err("The update was signed for another version. Nothing was installed.".into());
    }
    Ok(())
}

fn copy_program(executable: &Path, target: &Path) -> std::io::Result<()> {
    if target.exists() {
        fs::remove_dir_all(target)?;
    }
    fs::create_dir_all(target)?;
    fs::copy(executable, target.join("ffinder.exe"))?;
    let source = executable.parent().ok_or(ErrorKind::NotFound)?;
    for entry in fs::read_dir(source)? {
        let path = entry?.path();
        if path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("dll"))
            && let Some(name) = path.file_name()
        {
            fs::copy(&path, target.join(name))?;
        }
    }
    Ok(())
}

/// Windows Installer would leave files in use for the next restart.
fn wait_until_unused(executable: &Path, timeout: Duration) -> Result<(), String> {
    let deadline = Instant::now() + timeout;
    loop {
        match OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(0)
            .open(executable)
        {
            Ok(_) => return Ok(()),
            Err(error) if Instant::now() >= deadline => {
                return Err(format!(
                    "FFinder is still running. Close its other windows and try again. ({error})"
                ));
            }
            Err(_) => std::thread::sleep(Duration::from_millis(200)),
        }
    }
}

/// Runs in the copied program after the tray has exited.
pub(crate) fn apply(version: &Version, show: bool) -> i32 {
    let prepared = Updater::load()
        .and_then(|updater| Ok((updater, crate::installed_startup::installed_executable()?)));
    let (updater, executable) = match prepared {
        Ok(prepared) => prepared,
        Err(error) => {
            eprintln!("ffinder admin: {error}");
            return 1;
        }
    };
    // Holding the tray guard keeps a new tray from starting mid-update.
    let deadline = Instant::now() + EXIT_TIMEOUT;
    let guard = loop {
        match SingleInstance::acquire(TRAY_SINGLE_INSTANCE_NAME) {
            Ok(instance) if instance.is_primary() => break instance,
            _ if Instant::now() >= deadline => {
                eprintln!("ffinder admin: the tray did not exit");
                return 1;
            }
            _ => std::thread::sleep(Duration::from_millis(200)),
        }
    };
    let result = crate::file_actions::update_guard()
        .and_then(|_changes| updater.install(version, &executable));
    let message = match &result {
        Ok(()) => format!("FFinder was updated to {version}."),
        Err(error) => format!("The update to {version} failed. {error}"),
    };
    let _ = fs::write(updater.result(), &message);
    drop(guard);
    let mut restart = Command::new(executable);
    if !show {
        restart.arg("tray");
    }
    if let Err(error) = restart.spawn() {
        eprintln!("ffinder admin: could not restart FFinder: {error}");
        return 1;
    }
    println!("ffinder admin: {message}");
    i32::from(result.is_err())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::net::TcpListener;

    // Made with minisign 2.0.1 and a throwaway key that was not kept.
    const KEY: &str = "untrusted comment: minisign public key D5CC30DB8CE84BB6\nRWS2S+iM2zDM1VSZJio/UnVrjo0TYPMtTXZ1U/V8t0ZNiWQ5klJWqmLz\n";
    const PACKAGE: &[u8] = b"test installer";
    const SIGNATURE: &str = "untrusted comment: signature from minisign secret key\nRUS2S+iM2zDM1bcEbhdZvnjCJmrQ1DqPRNXKwmjbW1glU5kkYHJzuxKtaQopp22tyQoJ/y7kbO4K4+Kxd/iLmVz8hcbJu/l2JwI=\ntrusted comment: FFinder 1.1.0 windows-x64\ntk0QYA9AbMRXmv3oZ8TH11MLfM98uJLYvscpC3WYD6H3sIczQj38MZqIMhTk70z/9u03QeXxISVJfz/67OB7CA==\n";
    const OTHER_KEY: &str = "RWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3";

    fn server(package: &'static [u8]) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    let mut byte = [0];
                    if stream.read(&mut byte).unwrap() == 0 {
                        break;
                    }
                    request.push(byte[0]);
                }
                let request = String::from_utf8(request).unwrap();
                let name = "/v1.1.0/FFinder-1.1.0-windows-x64.msi";
                let (status, body) = match request.split(' ').nth(1).unwrap() {
                    path if path == name => ("200 OK", package),
                    path if path == format!("{name}.minisig") => ("200 OK", SIGNATURE.as_bytes()),
                    _ => ("404 Not Found", &b""[..]),
                };
                write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                )
                .unwrap();
                stream.write_all(body).unwrap();
            }
        });
        base
    }

    fn updater(directory: &Path, downloads: String) -> Updater {
        Updater {
            directory: directory.join("updates"),
            downloads,
            key: PublicKey::decode(KEY).unwrap(),
        }
    }

    #[test]
    fn the_built_in_key_is_usable_and_does_not_accept_test_signatures() {
        let key = PublicKey::decode(PUBLIC_KEY).unwrap();
        assert!(verify(&key, &Version::new(1, 1, 0), PACKAGE, SIGNATURE).is_err());
    }

    #[test]
    fn only_the_signed_file_for_the_offered_version_is_accepted() {
        let key = PublicKey::decode(KEY).unwrap();
        let version = Version::new(1, 1, 0);
        assert_eq!(verify(&key, &version, PACKAGE, SIGNATURE), Ok(()));
        assert!(verify(&key, &Version::new(1, 2, 0), PACKAGE, SIGNATURE).is_err());
        assert!(verify(&key, &version, b"test installer!", SIGNATURE).is_err());
        assert!(verify(&key, &version, PACKAGE, "").is_err());
        let relabelled = SIGNATURE.replace("1.1.0", "1.2.0");
        assert!(verify(&key, &Version::new(1, 2, 0), PACKAGE, &relabelled).is_err());
        let other = PublicKey::from_base64(OTHER_KEY).unwrap();
        assert!(verify(&other, &version, PACKAGE, SIGNATURE).is_err());
    }

    #[test]
    fn a_download_is_ready_only_after_its_signature_is_checked() {
        let temp = tempfile::tempdir().unwrap();
        let good = updater(temp.path(), server(PACKAGE));
        assert_eq!(good.prepare(&Version::new(1, 1, 0)), Ok(()));
        assert_eq!(fs::read(good.package()).unwrap(), PACKAGE);
        assert!(good.prepare(&Version::new(9, 9, 9)).is_err());

        let changed = updater(temp.path(), server(b"changed package"));
        let error = changed.prepare(&Version::new(1, 1, 0)).unwrap_err();
        assert!(error.contains("signature"), "{error}");
    }

    #[test]
    fn a_checked_package_cannot_be_replaced_while_it_is_held() {
        let temp = tempfile::tempdir().unwrap();
        let updater = updater(temp.path(), server(PACKAGE));
        let version = Version::new(1, 1, 0);
        updater.prepare(&version).unwrap();
        let held = updater.verified_package(&version).unwrap();
        assert!(fs::write(updater.package(), b"other").is_err());
        assert!(fs::remove_file(updater.package()).is_err());
        assert!(fs::read(updater.package()).is_ok());
        drop(held);
        assert!(fs::write(updater.package(), b"other").is_ok());
    }

    #[test]
    fn installation_waits_for_the_program_to_close() {
        let temp = tempfile::tempdir().unwrap();
        let program = temp.path().join("ffinder.exe");
        fs::write(&program, b"program").unwrap();
        let open = File::open(&program).unwrap();
        assert!(wait_until_unused(&program, Duration::from_millis(300)).is_err());
        let closer = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            drop(open);
        });
        assert!(wait_until_unused(&program, Duration::from_secs(10)).is_ok());
        closer.join().unwrap();
    }

    #[test]
    fn the_helper_gets_the_program_and_its_libraries_only() {
        let temp = tempfile::tempdir().unwrap();
        let program = temp.path().join("ffinder.exe");
        for name in ["ffinder.exe", "runtime.dll", "notes.txt"] {
            fs::write(temp.path().join(name), name).unwrap();
        }
        let helper = temp.path().join("helper");
        copy_program(&program, &helper).unwrap();
        copy_program(&program, &helper).unwrap();
        let mut names: Vec<_> = fs::read_dir(&helper)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(names, ["ffinder.exe", "runtime.dll"]);
    }

    #[test]
    fn a_result_is_reported_once_and_removes_the_download() {
        let temp = tempfile::tempdir().unwrap();
        let updater = updater(temp.path(), String::new());
        fs::create_dir_all(&updater.directory).unwrap();
        fs::write(updater.package(), PACKAGE).unwrap();
        fs::write(updater.result(), "done").unwrap();
        assert_eq!(updater.take_result().as_deref(), Some("done"));
        assert_eq!(updater.take_result(), None);
        assert!(!updater.package().exists());
    }
}
