//! The gRPC server of the window manager: what the CLI, the editor and the
//! overlay talk to. It does not know which windowing system the WM runs
//! on: it reads the published configuration and state, and hands commands
//! and configuration requests to the WM loop through channels.

// Every call answers with `tonic::Status` when it fails. It is a large
// value, and it is the type the protocol library asks for.
#![allow(clippy::result_large_err)]

use anyhow::Result;
/// What the server is asked and how it answers, written to the log.
mod answered;
/// What the window manager keeps and passes on of the shell's zones.
pub mod zones;
use gevrek_host::command::{ManualCommand, RuntimeCommand};
use gevrek_host::config_store::{wait_for_request, ConfigRequest, ConfigWatch};
use gevrek_model::command::{
    Direction as CoreDirection, DispatchCommand, MonitorTarget, WindowSelector, WorkspaceSelector,
};
use gevrek_model::{config::Config, settings::DESKTOP_CONFIG_SCHEMA_VERSION};
use gevrek_protocol::window_manager_server::{WindowManager as WMService, WindowManagerServer};
use gevrek_protocol::*;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::broadcast;
use tonic::{transport::Server, Request, Response, Status};

mod dispatchers;
mod service;
mod serving;
mod states;

use dispatchers::*;
pub use serving::*;
pub use states::*;

/// The gRPC server implementation for the Window Manager
pub struct WMServer {
    /// The running configuration, as published by its owner, the runtime.
    config: ConfigWatch,
    /// Serializes configuration writes: read latest, save, hand to the
    /// runtime, wait until it is applied.
    config_write: Arc<tokio::sync::Mutex<()>>,
    /// The highest revision announced to subscribers (`ConfigurationChanged`).
    announced_revision: Arc<AtomicU64>,
    /// How many `ConfigRequest`s this server has sent to the runtime.
    config_requests_sent: AtomicU64,
    config_path: PathBuf,
    has_config_file: bool, // Only save to disk if there's an actual config file
    /// Set when the config file existed but failed to parse at startup. The
    /// server then runs read-only on defaults and refuses to write the file,
    /// so the user's broken config is never replaced behind their back.
    config_load_error: Mutex<Option<String>>,
    runtime_config_sender: std::sync::mpsc::Sender<ConfigRequest>,
    manual_command_sender: std::sync::mpsc::Sender<ManualCommand>,
    execution_paused: Arc<Mutex<bool>>,
    stop_flag: gevrek_host::stopping::Stop,
    event_broadcaster: Arc<broadcast::Sender<ExecutionEvent>>,
    runtime_healthy: Arc<AtomicBool>,
    runtime_error: Arc<Mutex<Option<String>>>,
    start_time: SystemTime,
    overlay_data: gevrek_host::wm::StateSlot,
    /// What the backend this server runs in says it is and can do.
    backend: gevrek_host::backend_info::BackendInfo,
    /// Whether made-up input is accepted (a WM started for testing).
    input_injection: bool,
    /// The zones of the shell: what it last said of them, and its line.
    zones: Arc<zones::ZonesHub>,
}

/// (Stopping, pausing and going on are not refused while locked, and are
/// meant not to be: `gevrek stop` from another console is the way out of
/// a session whose lock screen has ended by a fault.)
///
/// While the session is locked nobody sees what a command does, and the
/// person at the keyboard may not be the user: only what the keys of a
/// locked keyboard may do is carried out (sound, brightness, media, the
/// displays), and locking itself.
fn refuse_while_locked(command: &gevrek_model::command::DispatchCommand) -> Result<(), Status> {
    use gevrek_model::command::{DispatchCommand, ShellAction};
    if !gevrek_host::lock::is_locked() {
        return Ok(());
    }
    let allowed = matches!(
        command,
        DispatchCommand::Shell {
            action: ShellAction::Lock
                | ShellAction::VolumeUp
                | ShellAction::VolumeDown
                | ShellAction::VolumeMute
                | ShellAction::MicMute
                | ShellAction::BrightnessUp
                | ShellAction::BrightnessDown
                | ShellAction::MediaPlayPause
                | ShellAction::MediaNext
                | ShellAction::MediaPrevious
                | ShellAction::MediaStop
                | ShellAction::DisplaysOff
        }
    );
    if allowed {
        Ok(())
    } else {
        Err(locked_status())
    }
}

fn locked_status() -> Status {
    Status::failed_precondition("The session is locked")
}

impl WMServer {
    /// Say which backend this server runs in. Each window manager calls it
    /// once, right after `new`.
    pub fn with_backend(mut self, backend: gevrek_host::backend_info::BackendInfo) -> Self {
        self.backend = backend;
        self
    }

    /// Accept made-up input (`InjectInput`). For a window manager started
    /// for automated checks only.
    pub fn with_input_injection(mut self, allowed: bool) -> Self {
        self.input_injection = allowed;
        self
    }
}

impl WMServer {
    /// Hand a command to the runtime and wait for what it says.
    async fn run_command(
        &self,
        command: gevrek_model::command::DispatchCommand,
    ) -> Result<Response<StatusResponse>, Status> {
        refuse_while_locked(&command)?;
        let (response_sender, response_receiver) = tokio::sync::oneshot::channel();
        self.manual_command_sender
            .send(ManualCommand {
                command: RuntimeCommand::Dispatch(command),
                response: response_sender,
            })
            .map_err(|_| Status::unavailable("Window manager runtime is not running"))?;
        // A loop that waits for work is told there is some.
        gevrek_host::wake::now();

        let result = tokio::time::timeout(std::time::Duration::from_secs(5), response_receiver)
            .await
            .map_err(|_| Status::deadline_exceeded("Dispatcher timed out"))?
            .map_err(|_| Status::unavailable("Window manager runtime stopped before replying"))?;

        Ok(Response::new(match result {
            Ok(_) => StatusResponse {
                success: true,
                error: None,
            },
            Err(error) => StatusResponse {
                success: false,
                error: Some(error),
            },
        }))
    }
}

/// The configuration the server answers with: the running one as it is
/// watched, the file it is from, and what went wrong reading it.
pub struct ConfigSource {
    pub config: ConfigWatch,
    pub config_path: PathBuf,
    pub has_config_file: bool,
    pub config_load_error: Option<String>,
}

/// The server's lines to the window manager's own loop: where requests
/// and commands go, the flags they share, the state that is told to
/// clients, the events that are passed on, and how the loop fares.
pub struct RuntimeLinks {
    pub runtime_config_sender: std::sync::mpsc::Sender<ConfigRequest>,
    pub manual_command_sender: std::sync::mpsc::Sender<ManualCommand>,
    pub execution_paused: Arc<Mutex<bool>>,
    pub stop_flag: gevrek_host::stopping::Stop,
    pub overlay_data: gevrek_host::wm::StateSlot,
    pub event_broadcaster: Arc<broadcast::Sender<ExecutionEvent>>,
    pub runtime_healthy: Arc<AtomicBool>,
    pub runtime_error: Arc<Mutex<Option<String>>>,
}

impl WMServer {
    pub fn new(source: ConfigSource, links: RuntimeLinks) -> Self {
        let ConfigSource {
            config,
            config_path,
            has_config_file,
            config_load_error,
        } = source;
        let RuntimeLinks {
            runtime_config_sender,
            manual_command_sender,
            execution_paused,
            stop_flag,
            overlay_data,
            event_broadcaster,
            runtime_healthy,
            runtime_error,
        } = links;
        let config_write = Arc::new(tokio::sync::Mutex::new(()));
        let announced_revision = Arc::new(AtomicU64::new(config.borrow().revision));
        // Changes this server does not make itself (the file watcher, runtime
        // toggles) are announced too. Taking the write lock first lets a
        // handler that is applying a change announce it with its client id.
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            let mut watch = config.clone();
            let (write, announced, events) = (
                Arc::clone(&config_write),
                Arc::clone(&announced_revision),
                Arc::clone(&event_broadcaster),
            );
            runtime.spawn(async move {
                while watch.changed().await.is_ok() {
                    let _writer = write.lock().await;
                    let revision = watch.borrow().revision;
                    announce_configuration(&events, &announced, revision, "");
                }
            });
        }

        Self {
            zones: Arc::new(zones::ZonesHub::new(Arc::clone(&event_broadcaster))),
            config,
            config_write,
            announced_revision,
            config_requests_sent: AtomicU64::new(0),
            config_path,
            has_config_file,
            config_load_error: Mutex::new(config_load_error),
            runtime_config_sender,
            manual_command_sender,
            execution_paused,
            stop_flag,
            event_broadcaster,
            runtime_healthy,
            runtime_error,
            backend: gevrek_host::backend_info::BackendInfo::none(),
            input_injection: false,
            start_time: SystemTime::now(),
            overlay_data,
        }
    }

    fn get_uptime(&self) -> i64 {
        self.start_time.elapsed().unwrap_or_default().as_secs() as i64
    }

    /// The configuration the runtime is running right now.
    fn running_config(&self) -> Arc<Config> {
        Arc::clone(&self.config.borrow().config)
    }

    #[cfg(test)]
    fn running_config_json(&self) -> String {
        serde_json::to_string(&*self.running_config()).unwrap()
    }

    /// Persist `file` and ask the runtime to apply `request`. Returns the
    /// revision the runtime published for it, so a following
    /// `GetConfiguration` reads it back. Callers hold `config_write`.
    async fn apply_configuration(
        &self,
        file: &Config,
        request: ConfigRequest,
    ) -> Result<u64, Status> {
        if request.is_saved() {
            self.ensure_config_writable().inspect_err(|error| {
                log::debug!("the configuration was not written: {}", error.message())
            })?;
            file.save(&self.config_path).map_err(|error| {
                log::warn!(
                    "the configuration could not be saved to {}: {error}",
                    self.config_path.display()
                );
                Status::internal(format!("Failed to save configuration: {error}"))
            })?;
            log::debug!(
                "the configuration was saved to {}; it is handed to the window manager",
                self.config_path.display()
            );
        }
        self.runtime_config_sender.send(request).map_err(|_| {
            log::debug!("the configuration was not handed over: the window manager's loop is gone");
            Status::unavailable("Window manager runtime is not running")
        })?;
        // A loop that waits for work is told there is some.
        gevrek_host::wake::now();
        // Wait for this request, not for any publish: a runtime toggle or a
        // request left queued by an earlier timeout publishes too.
        let request_number = self.config_requests_sent.fetch_add(1, Ordering::SeqCst) + 1;
        wait_for_request(&self.config, request_number, CONFIG_APPLY_TIMEOUT)
            .await
            .inspect(|revision| {
                log::debug!("the window manager applied the configuration as revision {revision}")
            })
            .ok_or_else(|| {
                log::warn!(
                    "the window manager has not applied the configuration within {} s",
                    CONFIG_APPLY_TIMEOUT.as_secs()
                );
                Status::deadline_exceeded(
                    "The configuration was saved, but the window manager has not applied it yet",
                )
            })
    }

    /// The startup parse error, cleared once the file parses again (or has
    /// been moved away), so fixing the file by hand needs no restart.
    fn current_config_load_error(&self) -> Option<String> {
        let mut error = self
            .config_load_error
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if error.is_some()
            && (!self.config_path.exists() || Config::load(&self.config_path).is_ok())
        {
            log::info!("the config file is readable again: it is written to from now on");
            *error = None;
        }
        error.clone()
    }

    /// Refuses to write the config file while it is in a state we failed to
    /// parse: overwriting it would destroy the user's configuration.
    fn ensure_config_writable(&self) -> Result<(), Status> {
        match self.current_config_load_error() {
            Some(error) => Err(Status::failed_precondition(format!(
                "{error}. Fix or move the file, then apply again."
            ))),
            None => Ok(()),
        }
    }
}

/// Tell subscribers that the running configuration is now at `revision`.
/// Each revision is announced once: by the handler that made the change
/// (with its client id), or else by the watcher task (empty origin).
fn announce_configuration(
    events: &broadcast::Sender<ExecutionEvent>,
    announced: &AtomicU64,
    revision: u64,
    origin_client_id: &str,
) {
    if announced.fetch_max(revision, Ordering::SeqCst) >= revision {
        return;
    }
    log::debug!(
        "the configuration is at revision {revision} now, told to {} subscribers ({})",
        events.receiver_count(),
        if origin_client_id.is_empty() {
            "not changed by a client".to_string()
        } else {
            format!("changed by client {origin_client_id:?}")
        }
    );
    let _ = events.send(ExecutionEvent {
        event: Some(execution_event::Event::ConfigurationChanged(
            ConfigurationChanged {
                revision,
                origin_client_id: origin_client_id.to_string(),
                timestamp_ms: SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis() as i64,
            },
        )),
    });
}

/// Forwards broadcast events to one subscriber's stream. A subscriber that
/// falls behind gets an `EventsDropped` marker and keeps streaming; ending the
/// stream on lag used to look like a lost connection to the editor.
async fn forward_events(
    mut receiver: broadcast::Receiver<ExecutionEvent>,
    sender: tokio::sync::mpsc::Sender<Result<ExecutionEvent, Status>>,
) {
    loop {
        // (Heard at once when the subscriber goes: it was noticed only
        // with the next event, and on a still desktop every command
        // line that had listened left its task and its place in the
        // queue behind until something happened.)
        let heard = tokio::select! {
            heard = receiver.recv() => heard,
            _ = sender.closed() => {
                log::debug!("an event subscriber left");
                return;
            }
        };
        let event = match heard {
            Ok(event) => event,
            Err(broadcast::error::RecvError::Lagged(count)) => {
                log::warn!("an event subscriber fell behind: {count} events were dropped for it");
                ExecutionEvent {
                    event: Some(execution_event::Event::EventsDropped(
                        gevrek_protocol::proto::EventsDropped { count },
                    )),
                }
            }
            Err(broadcast::error::RecvError::Closed) => {
                log::debug!("an event subscriber's stream ended: the server stops");
                return;
            }
        };
        if sender.send(Ok(event)).await.is_err() {
            log::debug!("an event subscriber left");
            return;
        }
    }
}

/// How long a configuration write waits for the runtime to apply it. A hot
/// reload re-runs startup automation, so this is generous.
const CONFIG_APPLY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// A runtime loop that has not started a pass for this long is reported as
/// not responding. Longer than a single pass (or the startup before the first
/// one) should take.
const RUNTIME_STALL_THRESHOLD: std::time::Duration = std::time::Duration::from_secs(15);

fn config_load_error_message(path: &Path, error: &anyhow::Error) -> String {
    format!(
        "Config file {} could not be parsed ({error:#}); the window manager is          running read-only with defaults and will not overwrite it",
        path.display()
    )
}

#[cfg(test)]
mod overlay_conversion_tests;

#[cfg(test)]
mod load_config_tests;
