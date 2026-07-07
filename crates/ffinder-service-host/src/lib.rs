use std::env;
use std::error::Error;
use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};

use ffinder_core_model::SnapshotGeneration;
use ffinder_ipc::{
    IpcError, NamedPipeDevServer, NamedPipeName, PipeTransportError, ServiceCore, ServiceLimits,
    ServiceState,
};

pub const DEFAULT_PIPE_NAME: &str = "ffinder-prod";
pub const DEFAULT_SERVICE_NAME: &str = "FFinderService";
const FOLDER_ROOT_CONFIG_FILE_NAME: &str = "folder-roots.ffroots";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ServiceHostConfig {
    pipe_name: String,
    folder_root_config_path: PathBuf,
    request_limit: Option<usize>,
}

impl ServiceHostConfig {
    pub fn from_args<I, S>(args: I) -> Result<Self, ServiceHostConfigError>
    where
        I: IntoIterator<Item = S>,
        S: Into<OsString>,
    {
        let mut args = args.into_iter().map(Into::into);
        let _program_name = args.next();
        let mut pipe_name = DEFAULT_PIPE_NAME.to_owned();
        let mut folder_root_config_path = default_folder_root_config_path();
        let mut request_limit = None;

        while let Some(arg) = args.next() {
            let arg = os_string_to_string(arg)?;
            match arg.as_str() {
                "--pipe" => {
                    pipe_name = os_string_to_string(take_required_value(&mut args, "--pipe")?)?;
                    validate_pipe_name(&pipe_name)?;
                }
                "--folder-root-config" => {
                    folder_root_config_path =
                        PathBuf::from(take_required_value(&mut args, "--folder-root-config")?);
                }
                "--request-limit" => {
                    let raw_limit =
                        os_string_to_string(take_required_value(&mut args, "--request-limit")?)?;
                    request_limit = Some(parse_request_limit(&raw_limit)?);
                }
                _ => return Err(ServiceHostConfigError::UnknownArgument(arg)),
            }
        }

        validate_pipe_name(&pipe_name)?;
        Ok(Self {
            pipe_name,
            folder_root_config_path,
            request_limit,
        })
    }

    #[must_use]
    pub fn pipe_name(&self) -> &str {
        &self.pipe_name
    }

    #[must_use]
    pub fn folder_root_config_path(&self) -> &Path {
        &self.folder_root_config_path
    }

    #[must_use]
    pub const fn request_limit(&self) -> Option<usize> {
        self.request_limit
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ServiceHostConfigError {
    MissingValue(&'static str),
    UnknownArgument(String),
    InvalidUtf8Argument,
    InvalidPipeName(String),
    InvalidRequestLimit(String),
}

impl fmt::Display for ServiceHostConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingValue(flag) => write!(formatter, "missing value for {flag}"),
            Self::UnknownArgument(argument) => write!(formatter, "unknown argument {argument}"),
            Self::InvalidUtf8Argument => write!(formatter, "argument is not valid UTF-8"),
            Self::InvalidPipeName(name) => {
                write!(
                    formatter,
                    "invalid pipe name {name}; expected an ffinder-* segment"
                )
            }
            Self::InvalidRequestLimit(limit) => {
                write!(
                    formatter,
                    "invalid request limit {limit}; expected a positive integer"
                )
            }
        }
    }
}

impl Error for ServiceHostConfigError {}

#[derive(Debug)]
pub struct ServiceHostReport {
    requests_served: usize,
    folder_root_config_path: PathBuf,
}

impl ServiceHostReport {
    #[must_use]
    pub const fn requests_served(&self) -> usize {
        self.requests_served
    }

    #[must_use]
    pub fn folder_root_config_path(&self) -> &Path {
        &self.folder_root_config_path
    }
}

#[derive(Debug)]
pub enum ServiceHostError {
    ServiceCore(IpcError),
    Transport(PipeTransportError),
}

impl fmt::Display for ServiceHostError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ServiceCore(error) => {
                write!(formatter, "service core initialization failed: {error:?}")
            }
            Self::Transport(error) => write!(formatter, "named-pipe transport failed: {error:?}"),
        }
    }
}

impl Error for ServiceHostError {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ServiceLifecycleAction {
    Install,
    Start,
    Stop,
    Uninstall,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ServiceLifecyclePlan {
    service_name: String,
    executable_path: PathBuf,
    config_path: PathBuf,
    action: ServiceLifecycleAction,
}

impl ServiceLifecyclePlan {
    #[must_use]
    pub fn service_name(&self) -> &str {
        &self.service_name
    }

    #[must_use]
    pub fn executable_path(&self) -> &Path {
        &self.executable_path
    }

    #[must_use]
    pub fn config_path(&self) -> &Path {
        &self.config_path
    }

    #[must_use]
    pub const fn action(&self) -> ServiceLifecycleAction {
        self.action
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ServiceLifecycleError {
    ExecutablePathMustBeAbsolute,
    ConfigPathMustBeAbsolute,
}

impl fmt::Display for ServiceLifecycleError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ExecutablePathMustBeAbsolute => {
                write!(formatter, "service executable path must be absolute")
            }
            Self::ConfigPathMustBeAbsolute => {
                write!(formatter, "service config path must be absolute")
            }
        }
    }
}

impl Error for ServiceLifecycleError {}

pub fn plan_service_lifecycle_action(
    action: ServiceLifecycleAction,
    executable_path: PathBuf,
    config_path: PathBuf,
) -> Result<ServiceLifecyclePlan, ServiceLifecycleError> {
    if !executable_path.is_absolute() {
        return Err(ServiceLifecycleError::ExecutablePathMustBeAbsolute);
    }
    if !config_path.is_absolute() {
        return Err(ServiceLifecycleError::ConfigPathMustBeAbsolute);
    }

    Ok(ServiceLifecyclePlan {
        service_name: DEFAULT_SERVICE_NAME.to_owned(),
        executable_path,
        config_path,
        action,
    })
}

pub fn run_service_host_once(
    config: ServiceHostConfig,
) -> Result<ServiceHostReport, ServiceHostError> {
    run_service_host_request_count(config, 1)
}

pub fn run_service_host_request_count(
    config: ServiceHostConfig,
    request_count: usize,
) -> Result<ServiceHostReport, ServiceHostError> {
    let pipe_name = NamedPipeName::new(config.pipe_name()).map_err(ServiceHostError::Transport)?;
    let folder_root_config_path = config.folder_root_config_path().to_path_buf();
    let service = ServiceCore::with_folder_root_config_file(
        ServiceState::ready(SnapshotGeneration::new(1), Vec::new(), Vec::new()),
        ServiceLimits::default(),
        folder_root_config_path.clone(),
    )
    .map_err(ServiceHostError::ServiceCore)?;
    let requests_served =
        NamedPipeDevServer::serve_request_count(&pipe_name, &service, request_count)
            .map_err(ServiceHostError::Transport)?;

    Ok(ServiceHostReport {
        requests_served,
        folder_root_config_path,
    })
}

#[must_use]
pub fn default_folder_root_config_path() -> PathBuf {
    let base = env_path(["ProgramData", "PROGRAMDATA"])
        .or_else(|| env_path(["LOCALAPPDATA", "LocalAppData"]))
        .unwrap_or_else(env::temp_dir);
    base.join("FFinder").join(FOLDER_ROOT_CONFIG_FILE_NAME)
}

fn env_path<const N: usize>(names: [&str; N]) -> Option<PathBuf> {
    names
        .into_iter()
        .find_map(env::var_os)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

fn take_required_value<I>(
    args: &mut I,
    flag: &'static str,
) -> Result<OsString, ServiceHostConfigError>
where
    I: Iterator<Item = OsString>,
{
    let Some(value) = args.next() else {
        return Err(ServiceHostConfigError::MissingValue(flag));
    };
    if value.to_string_lossy().starts_with("--") {
        return Err(ServiceHostConfigError::MissingValue(flag));
    }
    Ok(value)
}

fn os_string_to_string(value: OsString) -> Result<String, ServiceHostConfigError> {
    value
        .into_string()
        .map_err(|_| ServiceHostConfigError::InvalidUtf8Argument)
}

fn validate_pipe_name(pipe_name: &str) -> Result<(), ServiceHostConfigError> {
    NamedPipeName::new(pipe_name)
        .map(|_| ())
        .map_err(|_| ServiceHostConfigError::InvalidPipeName(pipe_name.to_owned()))
}

fn parse_request_limit(value: &str) -> Result<usize, ServiceHostConfigError> {
    let limit = value
        .parse::<usize>()
        .map_err(|_| ServiceHostConfigError::InvalidRequestLimit(value.to_owned()))?;
    if limit == 0 {
        return Err(ServiceHostConfigError::InvalidRequestLimit(
            value.to_owned(),
        ));
    }
    Ok(limit)
}
