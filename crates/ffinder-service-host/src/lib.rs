use std::env;
use std::error::Error;
use std::ffi::OsString;
#[cfg(windows)]
use std::ffi::c_void;
use std::fmt;
use std::path::{Path, PathBuf};
#[cfg(windows)]
use std::ptr::{null, null_mut};
#[cfg(windows)]
use std::sync::atomic::{AtomicPtr, Ordering};
#[cfg(windows)]
use std::sync::{Mutex, OnceLock, mpsc};
#[cfg(windows)]
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ffinder_core_model::SnapshotGeneration;
use ffinder_daemon::{
    FolderReconciliationError, FolderReconciliationScheduler, FolderReconciliationTickLimits,
    FolderReconciliationTickReport, FolderWatcherPollError, FolderWatcherPollLimits,
    FolderWatcherPollReport, FolderWatcherRuntime, ThreadedFolderWatcherRuntime,
    dispatch_folder_watcher_poll_once,
};
use ffinder_diagnostics::{DiagnosticReason, HealthTimeline, HealthTimelineStore};
use ffinder_ipc::{
    ClientIdentity, ConcurrentServerLimits, FolderRootWatchEventKind, IpcError, IpcRequest,
    IpcResponse, NamedPipeDevServer, NamedPipeName, NamedPipeTransport, PipeTransportError,
    ServiceCore, ServiceLimits, ServiceState, ShutdownPolicy, StopSignal,
};

pub const DEFAULT_PIPE_NAME: &str = "ffinder-service";
pub const DEFAULT_SERVICE_NAME: &str = "FFinderService";
const FOLDER_ROOT_CONFIG_FILE_NAME: &str = "folder-roots.ffroots";
const HEALTH_TIMELINE_FILE_NAME: &str = "health-timeline.ffdiag";

/// Limits governing bounded concurrent named-pipe serving by the host.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ServiceHostLimits {
    concurrent_server: ConcurrentServerLimits,
}

impl ServiceHostLimits {
    #[must_use]
    pub const fn new(concurrent_server: ConcurrentServerLimits) -> Self {
        Self { concurrent_server }
    }

    /// Production bounds match the transport's finite default values.
    #[must_use]
    pub fn production() -> Self {
        Self::new(ConcurrentServerLimits::default())
    }

    /// Small bounded values suitable for host integration tests.
    #[must_use]
    pub const fn for_tests() -> Self {
        Self::new(ConcurrentServerLimits::for_tests())
    }

    #[must_use]
    pub const fn concurrent_server(&self) -> ConcurrentServerLimits {
        self.concurrent_server
    }
}

impl Default for ServiceHostLimits {
    fn default() -> Self {
        Self::production()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ServiceHostConfig {
    pipe_name: String,
    folder_root_config_path: PathBuf,
    request_limit: Option<usize>,
    limits: ServiceHostLimits,
    windows_service: bool,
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
        let production_limits = ServiceHostLimits::production();
        let mut max_active_connections = production_limits
            .concurrent_server()
            .max_active_connections();
        let mut max_queued_requests = production_limits.concurrent_server().max_queued_requests();
        let mut windows_service = false;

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
                "--max-active-connections" => {
                    let raw_limit = os_string_to_string(take_required_value(
                        &mut args,
                        "--max-active-connections",
                    )?)?;
                    max_active_connections = parse_max_active_connections(&raw_limit)?;
                }
                "--max-queued-requests" => {
                    let raw_limit = os_string_to_string(take_required_value(
                        &mut args,
                        "--max-queued-requests",
                    )?)?;
                    max_queued_requests = parse_max_queued_requests(&raw_limit)?;
                }
                "--windows-service" => {
                    windows_service = true;
                }
                _ => return Err(ServiceHostConfigError::UnknownArgument(arg)),
            }
        }

        validate_pipe_name(&pipe_name)?;
        let concurrent_server =
            ConcurrentServerLimits::new(max_active_connections, max_queued_requests)
                .expect("positive host configuration limits are valid");
        Ok(Self {
            pipe_name,
            folder_root_config_path,
            request_limit,
            limits: ServiceHostLimits::new(concurrent_server),
            windows_service,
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

    #[must_use]
    pub const fn limits(&self) -> ServiceHostLimits {
        self.limits
    }

    #[must_use]
    pub const fn windows_service(&self) -> bool {
        self.windows_service
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ServiceHostConfigError {
    MissingValue(&'static str),
    UnknownArgument(String),
    InvalidUtf8Argument,
    InvalidPipeName(String),
    InvalidRequestLimit(String),
    InvalidMaxActiveConnections(String),
    InvalidMaxQueuedRequests(String),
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
            Self::InvalidMaxActiveConnections(limit) => {
                write!(
                    formatter,
                    "invalid max active connections {limit}; expected a positive integer"
                )
            }
            Self::InvalidMaxQueuedRequests(limit) => {
                write!(
                    formatter,
                    "invalid max queued requests {limit}; expected a positive integer"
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
    FolderWatcher(FolderWatcherPollError),
    FolderReconciliation(FolderReconciliationError),
}

impl fmt::Display for ServiceHostError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ServiceCore(error) => {
                write!(formatter, "service core initialization failed: {error:?}")
            }
            Self::Transport(error) => write!(formatter, "named-pipe transport failed: {error:?}"),
            Self::FolderWatcher(error) => write!(formatter, "folder watcher failed: {error}"),
            Self::FolderReconciliation(error) => {
                write!(formatter, "folder reconciliation failed: {error}")
            }
        }
    }
}

impl Error for ServiceHostError {}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum FolderRuntimeStartupMode {
    #[default]
    Disabled,
    InjectedTickOnly,
    Autonomous,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FolderWatcherExecutionModel {
    Unavailable,
    Synchronous,
    Nonblocking,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FolderRuntimeStartupPlan {
    mode: FolderRuntimeStartupMode,
    starts_watcher_automatically: bool,
    starts_scheduler_automatically: bool,
}

impl FolderRuntimeStartupPlan {
    #[must_use]
    pub const fn mode(&self) -> FolderRuntimeStartupMode {
        self.mode
    }

    #[must_use]
    pub const fn starts_watcher_automatically(&self) -> bool {
        self.starts_watcher_automatically
    }

    #[must_use]
    pub const fn starts_scheduler_automatically(&self) -> bool {
        self.starts_scheduler_automatically
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FolderRuntimeStartupError {
    NoConfiguredRoots,
    NonblockingWatcherRequired,
    SynchronousWatcherCannotRunAutonomously,
}

impl fmt::Display for FolderRuntimeStartupError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoConfiguredRoots => {
                write!(
                    formatter,
                    "autonomous folder runtime requires a configured root"
                )
            }
            Self::NonblockingWatcherRequired => {
                write!(
                    formatter,
                    "autonomous folder runtime requires a nonblocking watcher"
                )
            }
            Self::SynchronousWatcherCannotRunAutonomously => write!(
                formatter,
                "a synchronous folder watcher cannot run autonomously in service mode"
            ),
        }
    }
}

impl Error for FolderRuntimeStartupError {}

pub fn plan_folder_runtime_startup(
    mode: FolderRuntimeStartupMode,
    watcher: FolderWatcherExecutionModel,
    configured_root_count: usize,
) -> Result<FolderRuntimeStartupPlan, FolderRuntimeStartupError> {
    match mode {
        FolderRuntimeStartupMode::Disabled | FolderRuntimeStartupMode::InjectedTickOnly => {
            Ok(FolderRuntimeStartupPlan {
                mode,
                starts_watcher_automatically: false,
                starts_scheduler_automatically: false,
            })
        }
        FolderRuntimeStartupMode::Autonomous => {
            if configured_root_count == 0 {
                return Err(FolderRuntimeStartupError::NoConfiguredRoots);
            }
            if watcher == FolderWatcherExecutionModel::Synchronous {
                return Err(FolderRuntimeStartupError::SynchronousWatcherCannotRunAutonomously);
            }
            if watcher == FolderWatcherExecutionModel::Unavailable {
                return Err(FolderRuntimeStartupError::NonblockingWatcherRequired);
            }

            Ok(FolderRuntimeStartupPlan {
                mode,
                starts_watcher_automatically: true,
                starts_scheduler_automatically: true,
            })
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FolderRuntimeTickLimits {
    watcher: FolderWatcherPollLimits,
    reconciliation: FolderReconciliationTickLimits,
}

impl FolderRuntimeTickLimits {
    #[must_use]
    pub const fn new(
        watcher: FolderWatcherPollLimits,
        reconciliation: FolderReconciliationTickLimits,
    ) -> Self {
        Self {
            watcher,
            reconciliation,
        }
    }

    #[must_use]
    pub const fn watcher(&self) -> FolderWatcherPollLimits {
        self.watcher
    }

    #[must_use]
    pub const fn reconciliation(&self) -> FolderReconciliationTickLimits {
        self.reconciliation
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FolderRuntimeTickReport {
    watcher: Option<FolderWatcherPollReport>,
    reconciliation: Option<FolderReconciliationTickReport>,
}

impl FolderRuntimeTickReport {
    #[must_use]
    pub const fn watcher(&self) -> Option<&FolderWatcherPollReport> {
        self.watcher.as_ref()
    }

    #[must_use]
    pub const fn reconciliation(&self) -> Option<&FolderReconciliationTickReport> {
        self.reconciliation.as_ref()
    }
}

pub fn run_folder_runtime_tick<W>(
    service: &ServiceCore,
    identity: ClientIdentity,
    watcher: Option<&mut W>,
    scheduler: Option<&mut FolderReconciliationScheduler>,
    now_tick: u64,
    limits: FolderRuntimeTickLimits,
) -> Result<FolderRuntimeTickReport, ServiceHostError>
where
    W: FolderWatcherRuntime,
{
    let watcher = match watcher {
        Some(watcher) => Some(
            dispatch_folder_watcher_poll_once(watcher, service, identity.clone(), limits.watcher())
                .map_err(ServiceHostError::FolderWatcher)?,
        ),
        None => None,
    };
    let reconciliation = match scheduler {
        Some(scheduler) => Some(
            scheduler
                .dispatch_due_reconciliations(service, identity, now_tick, limits.reconciliation())
                .map_err(ServiceHostError::FolderReconciliation)?,
        ),
        None => None,
    };
    Ok(FolderRuntimeTickReport {
        watcher,
        reconciliation,
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WindowsServiceRuntimeState {
    StartPending,
    Running,
    StopPending,
    Stopped,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WindowsServiceRuntimeStatus {
    state: WindowsServiceRuntimeState,
    accepts_stop: bool,
    checkpoint: u32,
    wait_hint_ms: u32,
}

impl WindowsServiceRuntimeStatus {
    #[must_use]
    pub const fn state(&self) -> WindowsServiceRuntimeState {
        self.state
    }

    #[must_use]
    pub const fn accepts_stop(&self) -> bool {
        self.accepts_stop
    }

    #[must_use]
    pub const fn checkpoint(&self) -> u32 {
        self.checkpoint
    }

    #[must_use]
    pub const fn wait_hint_ms(&self) -> u32 {
        self.wait_hint_ms
    }
}

#[must_use]
pub const fn windows_service_status_for_state(
    state: WindowsServiceRuntimeState,
) -> WindowsServiceRuntimeStatus {
    match state {
        WindowsServiceRuntimeState::StartPending => WindowsServiceRuntimeStatus {
            state,
            accepts_stop: false,
            checkpoint: 1,
            wait_hint_ms: 3_000,
        },
        WindowsServiceRuntimeState::Running => WindowsServiceRuntimeStatus {
            state,
            accepts_stop: true,
            checkpoint: 0,
            wait_hint_ms: 0,
        },
        WindowsServiceRuntimeState::StopPending => WindowsServiceRuntimeStatus {
            state,
            accepts_stop: false,
            checkpoint: 1,
            wait_hint_ms: 3_000,
        },
        WindowsServiceRuntimeState::Stopped => WindowsServiceRuntimeStatus {
            state,
            accepts_stop: false,
            checkpoint: 0,
            wait_hint_ms: 0,
        },
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum WindowsServiceRuntimeError {
    InvalidWindowsString(&'static str),
    UnsupportedPlatform,
    Win32 { operation: &'static str, code: u32 },
}

impl fmt::Display for WindowsServiceRuntimeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidWindowsString(field) => {
                write!(formatter, "{field} contains an embedded NUL")
            }
            Self::UnsupportedPlatform => {
                write!(formatter, "Windows service runtime is Windows-only")
            }
            Self::Win32 { operation, code } => {
                write!(formatter, "{operation} failed with Win32 error {code}")
            }
        }
    }
}

impl Error for WindowsServiceRuntimeError {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ServiceLifecycleAction {
    Install,
    Start,
    Stop,
    Uninstall,
}

/// How an installed service starts: on demand (default) or automatically at
/// boot (`--auto-start` installs).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ServiceStartMode {
    #[default]
    Demand,
    Auto,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ServiceLifecyclePlan {
    service_name: String,
    executable_path: PathBuf,
    config_path: PathBuf,
    action: ServiceLifecycleAction,
    start_mode: ServiceStartMode,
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

    #[must_use]
    pub const fn start_mode(&self) -> ServiceStartMode {
        self.start_mode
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

pub trait ServiceManager {
    fn install(&self, plan: &ServiceLifecyclePlan) -> Result<(), ServiceManagerError>;
    fn start(&self, service_name: &str) -> Result<(), ServiceManagerError>;
    fn stop(&self, service_name: &str) -> Result<(), ServiceManagerError>;
    fn uninstall(&self, service_name: &str) -> Result<(), ServiceManagerError>;
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ServiceManagerError {
    WrongLifecycleAction {
        expected: ServiceLifecycleAction,
        actual: ServiceLifecycleAction,
    },
    InvalidWindowsString(&'static str),
    UnsupportedPlatform,
    Win32 {
        operation: &'static str,
        code: u32,
    },
}

impl fmt::Display for ServiceManagerError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongLifecycleAction { expected, actual } => {
                write!(
                    formatter,
                    "wrong lifecycle action: expected {expected:?}, got {actual:?}"
                )
            }
            Self::InvalidWindowsString(field) => {
                write!(formatter, "{field} contains an embedded NUL")
            }
            Self::UnsupportedPlatform => write!(formatter, "SCM adapter is Windows-only"),
            Self::Win32 { operation, code } => {
                write!(formatter, "{operation} failed with Win32 error {code}")
            }
        }
    }
}

impl Error for ServiceManagerError {}

/// The next safe operator action after an administrative service lifecycle
/// command fails. This is deliberately independent of presentation so the
/// CLI, tray elevation helper, and future diagnostics can report the same
/// actionable failure without parsing error text.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ServiceLifecycleRemediation {
    /// Repeat the command from an elevated Administrator prompt.
    RunElevated,
    /// Install the service before attempting this lifecycle action.
    InstallService,
    /// Inspect the service executable, folder-root configuration, and event
    /// logs before retrying the action.
    InspectServiceConfiguration,
}

impl fmt::Display for ServiceLifecycleRemediation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RunElevated => write!(formatter, "run this command from an elevated prompt"),
            Self::InstallService => write!(
                formatter,
                "install the service before retrying this command"
            ),
            Self::InspectServiceConfiguration => write!(
                formatter,
                "inspect the service executable, folder-root configuration, and Windows event logs before retrying"
            ),
        }
    }
}

/// A structured failure from one administrative service lifecycle action.
///
/// The registration-only install action calls `CreateServiceW` once. Windows
/// either creates the registration or reports an error, so an install error
/// never triggers a compensating uninstall that could remove an existing
/// service registration.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ServiceLifecycleFailure {
    pub action: ServiceLifecycleAction,
    pub service_name: String,
    pub error: ServiceManagerError,
    pub remediation: ServiceLifecycleRemediation,
}

impl ServiceLifecycleFailure {
    #[must_use]
    pub fn from_manager_error(
        action: ServiceLifecycleAction,
        service_name: impl Into<String>,
        error: ServiceManagerError,
    ) -> Self {
        let remediation = match &error {
            ServiceManagerError::Win32 { code: 5, .. } => ServiceLifecycleRemediation::RunElevated,
            ServiceManagerError::Win32 {
                operation: "OpenServiceW",
                code: 1060,
            } => ServiceLifecycleRemediation::InstallService,
            _ => ServiceLifecycleRemediation::InspectServiceConfiguration,
        };
        Self {
            action,
            service_name: service_name.into(),
            error,
            remediation,
        }
    }
}

impl fmt::Display for ServiceLifecycleFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "service {:?} failed for {}: {}; next: {}",
            self.action, self.service_name, self.error, self.remediation
        )
    }
}

impl Error for ServiceLifecycleFailure {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&self.error)
    }
}

/// Returns the stable process exit code for an administrative lifecycle
/// failure. Only SCM access denied maps to the CLI permission-denied code;
/// all other lifecycle failures remain generic command failures.
#[must_use]
pub const fn lifecycle_failure_exit_code(failure: &ServiceLifecycleFailure) -> i32 {
    match failure.error {
        ServiceManagerError::Win32 { code: 5, .. } => 6,
        _ => 1,
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsServiceManager;

impl WindowsServiceManager {
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    #[must_use]
    pub fn service_binary_path(plan: &ServiceLifecyclePlan) -> String {
        format!(
            "\"{}\" service --windows-service --folder-root-config \"{}\"",
            plan.executable_path().display(),
            plan.config_path().display()
        )
    }

    #[must_use]
    pub const fn map_win32_error(operation: &'static str, code: u32) -> ServiceManagerError {
        ServiceManagerError::Win32 { operation, code }
    }

    pub fn validate_plan_action(
        plan: &ServiceLifecyclePlan,
        expected: ServiceLifecycleAction,
    ) -> Result<(), ServiceManagerError> {
        if plan.action() == expected {
            Ok(())
        } else {
            Err(ServiceManagerError::WrongLifecycleAction {
                expected,
                actual: plan.action(),
            })
        }
    }
}

impl ServiceManager for WindowsServiceManager {
    fn install(&self, plan: &ServiceLifecyclePlan) -> Result<(), ServiceManagerError> {
        Self::validate_plan_action(plan, ServiceLifecycleAction::Install)?;
        install_service_platform(plan)
    }

    fn start(&self, service_name: &str) -> Result<(), ServiceManagerError> {
        start_service_platform(service_name)
    }

    fn stop(&self, service_name: &str) -> Result<(), ServiceManagerError> {
        stop_service_platform(service_name)
    }

    fn uninstall(&self, service_name: &str) -> Result<(), ServiceManagerError> {
        uninstall_service_platform(service_name)
    }
}

pub fn plan_service_lifecycle_action(
    action: ServiceLifecycleAction,
    executable_path: PathBuf,
    config_path: PathBuf,
) -> Result<ServiceLifecyclePlan, ServiceLifecycleError> {
    plan_service_lifecycle_action_with_start_mode(
        action,
        executable_path,
        config_path,
        ServiceStartMode::Demand,
    )
}

pub fn plan_service_lifecycle_action_with_start_mode(
    action: ServiceLifecycleAction,
    executable_path: PathBuf,
    config_path: PathBuf,
    start_mode: ServiceStartMode,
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
        start_mode,
    })
}

/// Executes exactly one lifecycle operation and returns a typed failure with
/// a safe operator next step. Install remains registration-only: no implicit
/// start or replacement occurs, preserving existing service registrations on
/// failed install attempts.
pub fn execute_service_lifecycle(
    manager: &impl ServiceManager,
    plan: &ServiceLifecyclePlan,
) -> Result<(), ServiceLifecycleFailure> {
    let action = plan.action();
    let result = match action {
        ServiceLifecycleAction::Install => manager.install(plan),
        ServiceLifecycleAction::Start => manager.start(plan.service_name()),
        ServiceLifecycleAction::Stop => manager.stop(plan.service_name()),
        ServiceLifecycleAction::Uninstall => manager.uninstall(plan.service_name()),
    };
    result.map_err(|error| {
        ServiceLifecycleFailure::from_manager_error(action, plan.service_name(), error)
    })
}

#[cfg(not(windows))]
fn install_service_platform(_plan: &ServiceLifecyclePlan) -> Result<(), ServiceManagerError> {
    Err(ServiceManagerError::UnsupportedPlatform)
}

#[cfg(not(windows))]
fn start_service_platform(_service_name: &str) -> Result<(), ServiceManagerError> {
    Err(ServiceManagerError::UnsupportedPlatform)
}

#[cfg(not(windows))]
fn stop_service_platform(_service_name: &str) -> Result<(), ServiceManagerError> {
    Err(ServiceManagerError::UnsupportedPlatform)
}

#[cfg(not(windows))]
fn uninstall_service_platform(_service_name: &str) -> Result<(), ServiceManagerError> {
    Err(ServiceManagerError::UnsupportedPlatform)
}

#[cfg(windows)]
fn install_service_platform(plan: &ServiceLifecyclePlan) -> Result<(), ServiceManagerError> {
    let scm = ScHandle::open_scm(scm_sys::SC_MANAGER_CREATE_SERVICE, "OpenSCManagerW")?;
    let service_name = wide_null(plan.service_name(), "service_name")?;
    let binary_path = WindowsServiceManager::service_binary_path(plan);
    let binary_path = wide_null(&binary_path, "binary_path")?;

    // SAFETY: `scm.raw` is a valid SCM handle from `OpenSCManagerW`; all UTF-16
    // pointers are NUL-terminated and live for the duration of the call; optional
    // parameters are passed as documented null pointers.
    let raw_service = unsafe {
        scm_sys::CreateServiceW(
            scm.raw,
            service_name.as_ptr(),
            service_name.as_ptr(),
            scm_sys::SERVICE_ALL_ACCESS,
            scm_sys::SERVICE_WIN32_OWN_PROCESS,
            match plan.start_mode() {
                ServiceStartMode::Demand => scm_sys::SERVICE_DEMAND_START,
                ServiceStartMode::Auto => scm_sys::SERVICE_AUTO_START,
            },
            scm_sys::SERVICE_ERROR_NORMAL,
            binary_path.as_ptr(),
            null(),
            null_mut(),
            null(),
            null(),
            null(),
        )
    };
    if raw_service.is_null() {
        return Err(last_win32_error("CreateServiceW"));
    }
    let _service = ScHandle { raw: raw_service };
    Ok(())
}

#[cfg(windows)]
fn start_service_platform(service_name: &str) -> Result<(), ServiceManagerError> {
    let scm = ScHandle::open_scm(scm_sys::SC_MANAGER_CONNECT, "OpenSCManagerW")?;
    let service = ScHandle::open_service(&scm, service_name, scm_sys::SERVICE_START)?;

    // SAFETY: `service.raw` is a valid service handle opened with SERVICE_START.
    // No service arguments are passed, so the argument vector pointer is null.
    let started = unsafe { scm_sys::StartServiceW(service.raw, 0, null()) } != 0;
    if started {
        Ok(())
    } else {
        Err(last_win32_error("StartServiceW"))
    }
}

#[cfg(windows)]
fn stop_service_platform(service_name: &str) -> Result<(), ServiceManagerError> {
    let scm = ScHandle::open_scm(scm_sys::SC_MANAGER_CONNECT, "OpenSCManagerW")?;
    let service = ScHandle::open_service(&scm, service_name, scm_sys::SERVICE_STOP)?;
    let mut status = scm_sys::ServiceStatus::default();

    // SAFETY: `service.raw` is a valid service handle opened with SERVICE_STOP,
    // and `status` points to writable storage for the documented output struct.
    let stopped =
        unsafe { scm_sys::ControlService(service.raw, scm_sys::SERVICE_CONTROL_STOP, &mut status) }
            != 0;
    if stopped {
        Ok(())
    } else {
        Err(last_win32_error("ControlService"))
    }
}

#[cfg(windows)]
fn uninstall_service_platform(service_name: &str) -> Result<(), ServiceManagerError> {
    let scm = ScHandle::open_scm(scm_sys::SC_MANAGER_CONNECT, "OpenSCManagerW")?;
    let service = ScHandle::open_service(&scm, service_name, scm_sys::DELETE)?;

    // SAFETY: `service.raw` is a valid service handle opened with DELETE access.
    let deleted = unsafe { scm_sys::DeleteService(service.raw) } != 0;
    if deleted {
        Ok(())
    } else {
        Err(last_win32_error("DeleteService"))
    }
}

#[cfg(windows)]
fn wide_null(value: &str, field: &'static str) -> Result<Vec<u16>, ServiceManagerError> {
    if value.as_bytes().contains(&0) {
        return Err(ServiceManagerError::InvalidWindowsString(field));
    }
    Ok(value.encode_utf16().chain([0]).collect())
}

#[cfg(windows)]
fn last_win32_error(operation: &'static str) -> ServiceManagerError {
    // SAFETY: `GetLastError` has no preconditions and only reads the calling
    // thread's last-error code.
    WindowsServiceManager::map_win32_error(operation, unsafe { scm_sys::GetLastError() })
}

#[cfg(windows)]
struct ScHandle {
    raw: scm_sys::ScHandle,
}

#[cfg(windows)]
impl ScHandle {
    fn open_scm(access: u32, operation: &'static str) -> Result<Self, ServiceManagerError> {
        // SAFETY: Null machine/database names request the local active SCM
        // database, and `access` is one of the documented SCM access masks.
        let raw = unsafe { scm_sys::OpenSCManagerW(null(), null(), access) };
        if raw.is_null() {
            Err(last_win32_error(operation))
        } else {
            Ok(Self { raw })
        }
    }

    fn open_service(
        scm: &Self,
        service_name: &str,
        access: u32,
    ) -> Result<Self, ServiceManagerError> {
        let service_name = wide_null(service_name, "service_name")?;
        // SAFETY: `scm.raw` is a valid SCM handle; `service_name` is
        // NUL-terminated and lives for the duration of the call.
        let raw = unsafe { scm_sys::OpenServiceW(scm.raw, service_name.as_ptr(), access) };
        if raw.is_null() {
            Err(last_win32_error("OpenServiceW"))
        } else {
            Ok(Self { raw })
        }
    }
}

#[cfg(windows)]
impl Drop for ScHandle {
    fn drop(&mut self) {
        // SAFETY: `raw` is either an SCM or service handle returned by an SCM
        // API and owned by this RAII wrapper.
        unsafe {
            let _ = scm_sys::CloseServiceHandle(self.raw);
        }
    }
}

/// Returns whether a Windows service with the given name is registered with
/// the local Service Control Manager. Requires no elevation: connecting to
/// the SCM and querying a service's status are user-level operations.
#[cfg(windows)]
#[must_use]
pub fn windows_service_is_installed(service_name: &str) -> bool {
    const SERVICE_QUERY_STATUS: u32 = 0x0004;
    let Ok(scm) = ScHandle::open_scm(scm_sys::SC_MANAGER_CONNECT, "OpenSCManagerW") else {
        return false;
    };
    ScHandle::open_service(&scm, service_name, SERVICE_QUERY_STATUS).is_ok()
}

/// Returns whether a Windows service is registered; SCM queries are only
/// implemented on Windows.
#[cfg(not(windows))]
#[must_use]
pub fn windows_service_is_installed(_service_name: &str) -> bool {
    false
}

/// Runs the background service role from role-scoped arguments
/// (the argument list after the `service` subcommand). Returns a process exit code.
pub fn run_service_role(role_args: &[String]) -> i32 {
    let mut args: Vec<OsString> = vec!["ffinder-service".into()];
    args.extend(role_args.iter().map(OsString::from));
    let config = match ServiceHostConfig::from_args(args) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("ffinder service configuration error: {error}");
            return 2;
        }
    };
    if config.windows_service() {
        return match run_windows_service(config) {
            Ok(()) => 0,
            Err(error) => {
                eprintln!("ffinder service runtime error: {error}");
                1
            }
        };
    }
    if let Some(request_count) = config.request_limit() {
        // Explicit --request-limit keeps the bounded dev/test loop.
        return match run_service_host_request_count(config, request_count) {
            Ok(report) => {
                println!(
                    "ffinder service stopped after serving {} request(s); folder_root_config={}",
                    report.requests_served(),
                    report.folder_root_config_path().display()
                );
                0
            }
            Err(error) => {
                eprintln!("ffinder service runtime error: {error}");
                1
            }
        };
    }
    // Portable console mode: serve until an authorized shutdown request from
    // the same user that owns this service process.
    let owner_sid = match ffinder_ipc::current_process_user_sid() {
        Ok(sid) => sid,
        Err(error) => {
            eprintln!(
                "ffinder service runtime error: {}",
                ServiceHostError::Transport(error)
            );
            return 1;
        }
    };
    let stop = match StopSignal::new() {
        Ok(stop) => stop,
        Err(error) => {
            eprintln!(
                "ffinder service runtime error: {}",
                ServiceHostError::Transport(error)
            );
            return 1;
        }
    };
    match run_service_host_autonomous(
        config,
        ShutdownPolicy::RequireOwnerSid(owner_sid),
        &stop,
        AutonomousLimits::production(),
    ) {
        Ok(report) => {
            println!(
                "ffinder service stopped after serving {} request(s); folder_root_config={}",
                report.requests_served(),
                report.folder_root_config_path().display()
            );
            0
        }
        Err(error) => {
            eprintln!("ffinder service runtime error: {error}");
            1
        }
    }
}

pub fn run_service_host_once(
    config: ServiceHostConfig,
) -> Result<ServiceHostReport, ServiceHostError> {
    run_service_host_request_count(config, 1)
}

/// Serves named-pipe requests until the stop signal fires or an authorized
/// `Shutdown` request is accepted under the supplied policy.
pub fn run_service_host_until_shutdown(
    config: ServiceHostConfig,
    policy: ShutdownPolicy,
    stop: &StopSignal,
) -> Result<ServiceHostReport, ServiceHostError> {
    let pipe_name = NamedPipeName::new(config.pipe_name()).map_err(ServiceHostError::Transport)?;
    let folder_root_config_path = config.folder_root_config_path().to_path_buf();
    let service = ServiceCore::with_folder_root_config_file(
        ServiceState::ready(SnapshotGeneration::new(1), Vec::new(), Vec::new()),
        ServiceLimits::default(),
        folder_root_config_path.clone(),
    )
    .map_err(ServiceHostError::ServiceCore)?;
    service.set_shutdown_policy(policy);
    let requests_served = NamedPipeDevServer::serve_until_stopped_concurrent(
        &pipe_name,
        &service,
        stop,
        config.limits().concurrent_server(),
    )
    .map_err(ServiceHostError::Transport)?;

    Ok(ServiceHostReport {
        requests_served,
        folder_root_config_path,
    })
}

/// Limits governing the autonomous service runtime's periodic work.
#[derive(Clone, Copy, Debug)]
pub struct AutonomousLimits {
    tick_interval: Duration,
    tick_limits: FolderRuntimeTickLimits,
    reconcile_interval_ticks: u64,
}

impl AutonomousLimits {
    #[must_use]
    pub const fn new(
        tick_interval: Duration,
        tick_limits: FolderRuntimeTickLimits,
        reconcile_interval_ticks: u64,
    ) -> Self {
        Self {
            tick_interval,
            tick_limits,
            reconcile_interval_ticks,
        }
    }

    /// Production defaults: 2 s ticks, bounded per-tick event/root budgets,
    /// scheduled reconciliation roughly every five minutes per root.
    #[must_use]
    pub fn production() -> Self {
        Self::new(
            Duration::from_secs(2),
            FolderRuntimeTickLimits::new(
                FolderWatcherPollLimits::new(64),
                FolderReconciliationTickLimits::new(4),
            ),
            150,
        )
    }

    /// Aggressive settings for integration tests: 100 ms ticks and
    /// reconciliation due every tick.
    #[must_use]
    pub fn for_tests() -> Self {
        Self::new(
            Duration::from_millis(100),
            FolderRuntimeTickLimits::new(
                FolderWatcherPollLimits::new(8),
                FolderReconciliationTickLimits::new(8),
            ),
            1,
        )
    }

    #[must_use]
    pub const fn tick_interval(&self) -> Duration {
        self.tick_interval
    }

    #[must_use]
    pub const fn tick_limits(&self) -> FolderRuntimeTickLimits {
        self.tick_limits
    }

    #[must_use]
    pub const fn reconcile_interval_ticks(&self) -> u64 {
        self.reconcile_interval_ticks
    }
}

/// Runs the autonomous service runtime: interruptible request serving plus
/// periodic watcher draining and scheduled reconciliation on the serving
/// thread, until the stop signal fires or an authorized shutdown is
/// accepted.
///
/// Restart recovery: every configured root is force-reconciled at startup so
/// changes made while the service was stopped are incorporated. Roots whose
/// watcher cannot be opened at startup are reported offline and remain
/// covered by scheduled reconciliation.
pub fn run_service_host_autonomous(
    config: ServiceHostConfig,
    policy: ShutdownPolicy,
    stop: &StopSignal,
    limits: AutonomousLimits,
) -> Result<ServiceHostReport, ServiceHostError> {
    let pipe_name = NamedPipeName::new(config.pipe_name()).map_err(ServiceHostError::Transport)?;
    let folder_root_config_path = config.folder_root_config_path().to_path_buf();
    let health_timeline_path =
        health_timeline_path_for_folder_root_config(&folder_root_config_path);
    let health_timeline = load_health_timeline_for_startup(&health_timeline_path);
    let service = ServiceCore::with_folder_root_config_file(
        ServiceState::ready(SnapshotGeneration::new(1), Vec::new(), Vec::new()),
        ServiceLimits::default(),
        folder_root_config_path.clone(),
    )
    .map_err(ServiceHostError::ServiceCore)?;
    service.enable_persisted_diagnostics(health_timeline, health_timeline_path);
    service.set_shutdown_policy(policy);
    service.record_service_started(current_timestamp_ms());

    // Discover configured roots through the same IPC contract clients use.
    let roots = match service.handle_request(ClientIdentity::service(), IpcRequest::FolderRoots) {
        IpcResponse::FolderRoots { roots } => roots,
        _ => Vec::new(),
    };

    // Restart recovery: force-reconcile every configured root so changes
    // made while the service was stopped are incorporated immediately.
    for root in &roots {
        let _ = service.handle_request(
            ClientIdentity::service(),
            IpcRequest::FolderRootReconcile {
                id: root.id.clone(),
                force: true,
            },
        );
    }

    // Watcher hosting: open each root's thread-hosted watcher individually
    // so one unavailable root cannot disable watching for the others.
    let mut watchers: Vec<ThreadedFolderWatcherRuntime> = Vec::new();
    for root in &roots {
        match ThreadedFolderWatcherRuntime::start_for_roots(vec![(
            root.id.clone(),
            PathBuf::from(&root.path),
        )]) {
            Ok(watcher) => watchers.push(watcher),
            Err(_) => {
                service.record_watcher_failure(
                    &root.id,
                    DiagnosticReason::WatcherUnavailable,
                    current_timestamp_ms(),
                );
                let _ = service.handle_request(
                    ClientIdentity::service(),
                    IpcRequest::FolderRootWatchEvent {
                        id: root.id.clone(),
                        kind: FolderRootWatchEventKind::Offline,
                        path: root.path.clone(),
                    },
                );
            }
        }
    }

    let mut scheduler = FolderReconciliationScheduler::new(
        roots.iter().map(|root| root.id.clone()).collect(),
        limits.reconcile_interval_ticks().max(1),
    );
    let mut tick_index = 0_u64;
    let mut tick = |service: &ServiceCore| {
        // Event-driven freshness: roots that a watcher just marked stale are
        // force-reconciled on this tick instead of waiting for the periodic
        // schedule (which remains the missed-event safety net).
        let mut prompt_roots: Vec<String> = Vec::new();
        for watcher in &mut watchers {
            if let Ok(report) = dispatch_folder_watcher_poll_once(
                watcher,
                service,
                ClientIdentity::service(),
                limits.tick_limits().watcher(),
            ) {
                for response in report.responses() {
                    if let IpcResponse::FolderRootChanged { root } = response
                        && root.freshness == ffinder_ipc::FolderRootFreshness::Stale
                        && !prompt_roots.contains(&root.id)
                    {
                        prompt_roots.push(root.id.clone());
                    }
                }
            }
        }
        for root_id in prompt_roots {
            let _ = service.handle_request(
                ClientIdentity::service(),
                IpcRequest::FolderRootReconcile {
                    id: root_id,
                    force: true,
                },
            );
        }
        let _ = scheduler.dispatch_due_reconciliations(
            service,
            ClientIdentity::service(),
            tick_index,
            limits.tick_limits().reconciliation(),
        );
        tick_index = tick_index.wrapping_add(1);
    };

    let serving_result = NamedPipeDevServer::serve_until_stopped_concurrent_with_tick(
        &pipe_name,
        &service,
        stop,
        config.limits().concurrent_server(),
        limits.tick_interval(),
        &mut tick,
    );

    for mut watcher in watchers {
        watcher.stop();
    }

    let requests_served = serving_result.map_err(ServiceHostError::Transport)?;
    service.record_service_stopped(current_timestamp_ms());

    Ok(ServiceHostReport {
        requests_served,
        folder_root_config_path,
    })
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

pub fn run_service_host_request_count_with_folder_runtime<W>(
    config: ServiceHostConfig,
    request_count: usize,
    mut watcher: Option<&mut W>,
    mut scheduler: Option<&mut FolderReconciliationScheduler>,
    limits: FolderRuntimeTickLimits,
) -> Result<ServiceHostReport, ServiceHostError>
where
    W: FolderWatcherRuntime,
{
    let pipe_name = NamedPipeName::new(config.pipe_name()).map_err(ServiceHostError::Transport)?;
    let folder_root_config_path = config.folder_root_config_path().to_path_buf();
    let service = ServiceCore::with_folder_root_config_file(
        ServiceState::ready(SnapshotGeneration::new(1), Vec::new(), Vec::new()),
        ServiceLimits::default(),
        folder_root_config_path.clone(),
    )
    .map_err(ServiceHostError::ServiceCore)?;

    let mut requests_served = 0;
    while requests_served < request_count {
        run_folder_runtime_tick(
            &service,
            ClientIdentity::service(),
            watcher.as_deref_mut(),
            scheduler.as_deref_mut(),
            requests_served as u64,
            limits,
        )?;
        NamedPipeTransport::serve_one(&pipe_name, &service).map_err(ServiceHostError::Transport)?;
        requests_served += 1;
    }

    Ok(ServiceHostReport {
        requests_served,
        folder_root_config_path,
    })
}

#[cfg(not(windows))]
pub fn run_windows_service(_config: ServiceHostConfig) -> Result<(), WindowsServiceRuntimeError> {
    Err(WindowsServiceRuntimeError::UnsupportedPlatform)
}

#[cfg(windows)]
static WINDOWS_SERVICE_CONFIG: OnceLock<Mutex<Option<ServiceHostConfig>>> = OnceLock::new();
#[cfg(windows)]
static WINDOWS_SERVICE_STOP_SIGNAL: OnceLock<Mutex<Option<StopSignal>>> = OnceLock::new();
#[cfg(windows)]
static WINDOWS_SERVICE_STATUS_HANDLE: AtomicPtr<c_void> = AtomicPtr::new(null_mut());

#[cfg(windows)]
pub fn run_windows_service(config: ServiceHostConfig) -> Result<(), WindowsServiceRuntimeError> {
    {
        let config_slot = WINDOWS_SERVICE_CONFIG.get_or_init(|| Mutex::new(None));
        if let Ok(mut config_slot) = config_slot.lock() {
            *config_slot = Some(config);
        }
    }
    {
        let stop_slot = WINDOWS_SERVICE_STOP_SIGNAL.get_or_init(|| Mutex::new(None));
        if let Ok(mut stop_slot) = stop_slot.lock() {
            *stop_slot = None;
        }
    }
    WINDOWS_SERVICE_STATUS_HANDLE.store(null_mut(), Ordering::SeqCst);

    let mut service_name = wide_null_runtime(DEFAULT_SERVICE_NAME, "service_name")?;
    let mut dispatch_table = [
        scm_sys::ServiceTableEntry {
            service_name: service_name.as_mut_ptr(),
            service_proc: Some(windows_service_main),
        },
        scm_sys::ServiceTableEntry {
            service_name: null_mut(),
            service_proc: None,
        },
    ];

    // SAFETY: `dispatch_table` contains one valid NUL-terminated service name
    // and callback followed by the required null terminator entry. The table
    // storage lives until `StartServiceCtrlDispatcherW` returns.
    let started = unsafe { scm_sys::StartServiceCtrlDispatcherW(dispatch_table.as_mut_ptr()) } != 0;
    if started {
        Ok(())
    } else {
        Err(last_runtime_win32_error("StartServiceCtrlDispatcherW"))
    }
}

#[cfg(windows)]
unsafe extern "system" fn windows_service_main(_argc: u32, _argv: *mut *mut u16) {
    let Ok(service_name) = wide_null_runtime(DEFAULT_SERVICE_NAME, "service_name") else {
        return;
    };
    // SAFETY: `service_name` is NUL-terminated and lives for the duration of
    // the call; `windows_service_control_handler` has the required ABI.
    let status_handle = unsafe {
        scm_sys::RegisterServiceCtrlHandlerW(
            service_name.as_ptr(),
            Some(windows_service_control_handler),
        )
    };
    if status_handle.is_null() {
        return;
    }
    WINDOWS_SERVICE_STATUS_HANDLE.store(status_handle, Ordering::SeqCst);
    let _ = set_windows_service_status(WindowsServiceRuntimeState::StartPending);

    let config = WINDOWS_SERVICE_CONFIG
        .get()
        .and_then(|slot| slot.lock().ok().and_then(|guard| guard.clone()));
    let Some(config) = config else {
        let _ = set_windows_service_status(WindowsServiceRuntimeState::Stopped);
        return;
    };

    let Ok(stop) = StopSignal::new() else {
        let _ = set_windows_service_status(WindowsServiceRuntimeState::Stopped);
        return;
    };
    {
        let stop_slot = WINDOWS_SERVICE_STOP_SIGNAL.get_or_init(|| Mutex::new(None));
        if let Ok(mut stop_slot) = stop_slot.lock() {
            *stop_slot = Some(stop.clone());
        }
    }

    let worker_stop = stop.clone();
    let (finished_tx, finished_rx) = mpsc::channel();
    let worker = thread::spawn(move || {
        // Installed SCM mode: shutdown over IPC requires BUILTIN\
        // Administrators membership on the client's impersonation token; the
        // SCM control handler stops the loop through the shared stop signal.
        let _ = finished_tx.send(run_service_host_autonomous(
            config,
            ShutdownPolicy::RequireAdministrators,
            &worker_stop,
            AutonomousLimits::production(),
        ));
    });

    let _ = set_windows_service_status(WindowsServiceRuntimeState::Running);
    // The worker exits when the SCM control handler signals stop or an
    // authorized IPC shutdown is accepted; recv returns either way.
    let _ = finished_rx.recv();
    let _ = worker.join();
    let _ = set_windows_service_status(WindowsServiceRuntimeState::StopPending);
    let _ = set_windows_service_status(WindowsServiceRuntimeState::Stopped);
}

#[cfg(windows)]
unsafe extern "system" fn windows_service_control_handler(control: u32) {
    if matches!(
        control,
        scm_sys::SERVICE_CONTROL_STOP | scm_sys::SERVICE_CONTROL_SHUTDOWN
    ) {
        if let Some(stop_slot) = WINDOWS_SERVICE_STOP_SIGNAL.get()
            && let Ok(stop_slot) = stop_slot.lock()
            && let Some(stop) = stop_slot.as_ref()
        {
            stop.signal();
        }
        let _ = set_windows_service_status(WindowsServiceRuntimeState::StopPending);
    }
}

#[cfg(windows)]
fn set_windows_service_status(
    state: WindowsServiceRuntimeState,
) -> Result<(), WindowsServiceRuntimeError> {
    let status_handle = WINDOWS_SERVICE_STATUS_HANDLE.load(Ordering::SeqCst);
    if status_handle.is_null() {
        return Err(WindowsServiceRuntimeError::Win32 {
            operation: "RegisterServiceCtrlHandlerW",
            code: 0,
        });
    }
    let status = windows_service_status_for_state(state);
    let mut raw_status = service_status_to_raw(status);
    // SAFETY: `status_handle` was returned by `RegisterServiceCtrlHandlerW`,
    // and `raw_status` points to initialized writable SERVICE_STATUS storage.
    let reported = unsafe { scm_sys::SetServiceStatus(status_handle, &mut raw_status) } != 0;
    if reported {
        Ok(())
    } else {
        Err(last_runtime_win32_error("SetServiceStatus"))
    }
}

#[cfg(windows)]
fn service_status_to_raw(status: WindowsServiceRuntimeStatus) -> scm_sys::ServiceStatus {
    scm_sys::ServiceStatus {
        service_type: scm_sys::SERVICE_WIN32_OWN_PROCESS,
        current_state: match status.state() {
            WindowsServiceRuntimeState::StartPending => scm_sys::SERVICE_START_PENDING,
            WindowsServiceRuntimeState::Running => scm_sys::SERVICE_RUNNING,
            WindowsServiceRuntimeState::StopPending => scm_sys::SERVICE_STOP_PENDING,
            WindowsServiceRuntimeState::Stopped => scm_sys::SERVICE_STOPPED,
        },
        controls_accepted: if status.accepts_stop() {
            scm_sys::SERVICE_ACCEPT_STOP | scm_sys::SERVICE_ACCEPT_SHUTDOWN
        } else {
            0
        },
        win32_exit_code: scm_sys::NO_ERROR,
        service_specific_exit_code: 0,
        check_point: status.checkpoint(),
        wait_hint: status.wait_hint_ms(),
    }
}

#[cfg(windows)]
fn wide_null_runtime(
    value: &str,
    field: &'static str,
) -> Result<Vec<u16>, WindowsServiceRuntimeError> {
    if value.as_bytes().contains(&0) {
        return Err(WindowsServiceRuntimeError::InvalidWindowsString(field));
    }
    Ok(value.encode_utf16().chain([0]).collect())
}

#[cfg(windows)]
fn last_runtime_win32_error(operation: &'static str) -> WindowsServiceRuntimeError {
    // SAFETY: `GetLastError` has no preconditions and only reads the calling
    // thread's last-error code.
    WindowsServiceRuntimeError::Win32 {
        operation,
        code: unsafe { scm_sys::GetLastError() },
    }
}

#[must_use]
pub fn default_folder_root_config_path() -> PathBuf {
    let base = env_path(["ProgramData", "PROGRAMDATA"])
        .or_else(|| env_path(["LOCALAPPDATA", "LocalAppData"]))
        .unwrap_or_else(env::temp_dir);
    base.join("FFinder").join(FOLDER_ROOT_CONFIG_FILE_NAME)
}

/// Default persistent diagnostics store in the same service data directory as
/// the folder-root configuration.
#[must_use]
pub fn default_health_timeline_path() -> PathBuf {
    health_timeline_path_for_folder_root_config(&default_folder_root_config_path())
}

fn health_timeline_path_for_folder_root_config(folder_root_config_path: &Path) -> PathBuf {
    folder_root_config_path.with_file_name(HEALTH_TIMELINE_FILE_NAME)
}

fn load_health_timeline_for_startup(path: &Path) -> HealthTimeline {
    match HealthTimelineStore::load(path) {
        Ok(timeline) => timeline,
        Err(_) => {
            eprintln!(
                "ffinder service diagnostics history is unavailable; starting with an empty timeline; inspect the service data directory before retrying"
            );
            HealthTimeline::new()
        }
    }
}

fn current_timestamp_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis().try_into().unwrap_or(u64::MAX))
        .unwrap_or(0)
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

fn parse_max_active_connections(value: &str) -> Result<usize, ServiceHostConfigError> {
    parse_positive_limit(value, ServiceHostConfigError::InvalidMaxActiveConnections)
}

fn parse_max_queued_requests(value: &str) -> Result<usize, ServiceHostConfigError> {
    parse_positive_limit(value, ServiceHostConfigError::InvalidMaxQueuedRequests)
}

fn parse_positive_limit(
    value: &str,
    invalid: fn(String) -> ServiceHostConfigError,
) -> Result<usize, ServiceHostConfigError> {
    let limit = value
        .parse::<usize>()
        .map_err(|_| invalid(value.to_owned()))?;
    if limit == 0 {
        return Err(invalid(value.to_owned()));
    }
    Ok(limit)
}

#[cfg(windows)]
mod scm_sys {
    use std::ffi::c_void;

    pub type ScHandle = *mut c_void;

    pub const SC_MANAGER_CONNECT: u32 = 0x0001;
    pub const SC_MANAGER_CREATE_SERVICE: u32 = 0x0002;
    pub const SERVICE_ALL_ACCESS: u32 = 0x000F_01FF;
    pub const SERVICE_START: u32 = 0x0010;
    pub const SERVICE_STOP: u32 = 0x0020;
    pub const DELETE: u32 = 0x0001_0000;
    pub const SERVICE_WIN32_OWN_PROCESS: u32 = 0x0000_0010;
    pub const SERVICE_DEMAND_START: u32 = 0x0000_0003;
    pub const SERVICE_AUTO_START: u32 = 0x0000_0002;
    pub const SERVICE_ERROR_NORMAL: u32 = 0x0000_0001;
    pub const SERVICE_CONTROL_STOP: u32 = 0x0000_0001;
    pub const SERVICE_CONTROL_SHUTDOWN: u32 = 0x0000_0005;
    pub const SERVICE_ACCEPT_STOP: u32 = 0x0000_0001;
    pub const SERVICE_ACCEPT_SHUTDOWN: u32 = 0x0000_0004;
    pub const SERVICE_STOPPED: u32 = 0x0000_0001;
    pub const SERVICE_START_PENDING: u32 = 0x0000_0002;
    pub const SERVICE_STOP_PENDING: u32 = 0x0000_0003;
    pub const SERVICE_RUNNING: u32 = 0x0000_0004;
    pub const NO_ERROR: u32 = 0;

    pub type ServiceStatusHandle = *mut c_void;
    pub type ServiceMainFunction = unsafe extern "system" fn(u32, *mut *mut u16);
    pub type HandlerFunction = unsafe extern "system" fn(u32);

    #[repr(C)]
    pub struct ServiceTableEntry {
        pub service_name: *mut u16,
        pub service_proc: Option<ServiceMainFunction>,
    }

    #[repr(C)]
    #[derive(Default)]
    pub struct ServiceStatus {
        pub service_type: u32,
        pub current_state: u32,
        pub controls_accepted: u32,
        pub win32_exit_code: u32,
        pub service_specific_exit_code: u32,
        pub check_point: u32,
        pub wait_hint: u32,
    }

    #[link(name = "advapi32")]
    unsafe extern "system" {
        pub fn OpenSCManagerW(
            lpMachineName: *const u16,
            lpDatabaseName: *const u16,
            dwDesiredAccess: u32,
        ) -> ScHandle;
        pub fn CreateServiceW(
            hSCManager: ScHandle,
            lpServiceName: *const u16,
            lpDisplayName: *const u16,
            dwDesiredAccess: u32,
            dwServiceType: u32,
            dwStartType: u32,
            dwErrorControl: u32,
            lpBinaryPathName: *const u16,
            lpLoadOrderGroup: *const u16,
            lpdwTagId: *mut u32,
            lpDependencies: *const u16,
            lpServiceStartName: *const u16,
            lpPassword: *const u16,
        ) -> ScHandle;
        pub fn OpenServiceW(
            hSCManager: ScHandle,
            lpServiceName: *const u16,
            dwDesiredAccess: u32,
        ) -> ScHandle;
        pub fn StartServiceW(
            hService: ScHandle,
            dwNumServiceArgs: u32,
            lpServiceArgVectors: *const *const u16,
        ) -> i32;
        pub fn StartServiceCtrlDispatcherW(lpServiceStartTable: *mut ServiceTableEntry) -> i32;
        pub fn RegisterServiceCtrlHandlerW(
            lpServiceName: *const u16,
            lpHandlerProc: Option<HandlerFunction>,
        ) -> ServiceStatusHandle;
        pub fn SetServiceStatus(
            hServiceStatus: ServiceStatusHandle,
            lpServiceStatus: *mut ServiceStatus,
        ) -> i32;
        pub fn ControlService(
            hService: ScHandle,
            dwControl: u32,
            lpServiceStatus: *mut ServiceStatus,
        ) -> i32;
        pub fn DeleteService(hService: ScHandle) -> i32;
        pub fn CloseServiceHandle(hSCObject: ScHandle) -> i32;
        pub fn GetLastError() -> u32;
    }
}
