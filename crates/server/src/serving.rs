//! The configuration read at the start, and the server run.

use super::*;

/// Called by the WM loop with every line the automation graph logs.
pub type LogCallback = Arc<dyn Fn(String, gevrek_model::graph::LogLevel, i64) + Send + Sync>;

/// Called by the WM loop when a node runs and for runtime events.
pub type NodeEventCallback = Arc<dyn Fn(gevrek_engine::executor::NodeExecutionEvent) + Send + Sync>;

/// The callbacks a WM loop is given so that what it logs and what its
/// nodes do reaches the subscribers of the event stream.
pub fn event_callbacks(
    event_broadcaster: &Arc<broadcast::Sender<ExecutionEvent>>,
) -> (LogCallback, NodeEventCallback) {
    // Create log broadcast callback for Runtime
    let log_event_broadcaster = Arc::clone(event_broadcaster);
    let log_broadcast_callback: LogCallback = Arc::new(
        move |message: String, level: gevrek_model::graph::LogLevel, timestamp_ms: i64| {
            use gevrek_protocol::proto::execution_event::Event;
            use gevrek_protocol::proto::{ExecutionEvent, LogEvent, LogLevel};

            // Convert core LogLevel to proto LogLevel
            let proto_level = match level {
                gevrek_model::graph::LogLevel::Debug => LogLevel::Debug,
                gevrek_model::graph::LogLevel::Info => LogLevel::Info,
                gevrek_model::graph::LogLevel::Warning => LogLevel::Warn,
                gevrek_model::graph::LogLevel::Error => LogLevel::Error,
            };

            let event = ExecutionEvent {
                event: Some(Event::LogEvent(LogEvent {
                    message,
                    level: proto_level as i32,
                    timestamp_ms,
                })),
            };

            let _ = log_event_broadcaster.send(event);
        },
    );

    let node_event_broadcaster = Arc::clone(event_broadcaster);
    let node_event_callback: NodeEventCallback = Arc::new(move |event| {
        use gevrek_engine::executor::NodeExecutionEvent as CoreEvent;
        use gevrek_protocol::proto::execution_event::Event;

        // (Nobody listens: nothing is made of it. Every event of every
        // window comes through here.)
        if node_event_broadcaster.receiver_count() == 0 {
            return;
        }

        let event = match event {
            CoreEvent::Started {
                node_id,
                node_type,
                timestamp_ms,
            } => Event::NodeStarted(NodeExecutionStarted {
                node_id: node_id.to_string(),
                node_type: gevrek_protocol::conversions::node_type_to_proto(&node_type) as i32,
                timestamp_ms,
            }),
            CoreEvent::Completed {
                node_id,
                node_type,
                timestamp_ms,
                duration_ms,
            } => Event::NodeCompleted(NodeExecutionCompleted {
                node_id: node_id.to_string(),
                node_type: gevrek_protocol::conversions::node_type_to_proto(&node_type) as i32,
                timestamp_ms,
                duration_ms,
                outputs: std::collections::HashMap::new(),
            }),
            CoreEvent::Failed {
                node_id,
                node_type,
                timestamp_ms,
                error,
            } => Event::NodeFailed(NodeExecutionFailed {
                node_id: node_id.to_string(),
                node_type: gevrek_protocol::conversions::node_type_to_proto(&node_type) as i32,
                timestamp_ms,
                error,
            }),
            CoreEvent::Runtime(runtime_event) => {
                Event::RuntimeEvent(gevrek_protocol::proto::RuntimeEvent {
                    kind: runtime_event.kind.as_str().to_string(),
                    timestamp_ms: runtime_event.timestamp_ms,
                    window_id: runtime_event.window_handle.map(|handle| handle.0 as u64),
                    fields: runtime_event.fields.into_iter().collect(),
                })
            }
        };

        let _ = node_event_broadcaster.send(ExecutionEvent { event: Some(event) });
    });

    (log_broadcast_callback, node_event_callback)
}

/// Load the configuration the WM starts with. Returns it with whether it
/// came from the file, and the reason the file could not be read if it
/// exists but does not parse (the WM then runs read-only on the defaults).
pub fn load_config(config_path: &Path) -> (Config, bool, Option<String>) {
    let mut config_load_error = None;

    // Load config if it exists, otherwise use sane defaults without creating a file
    // The WM runs perfectly fine with defaults - the editor is only needed for customization
    let (config, has_config_file) = if config_path.exists() {
        log::info!("Found config file: {}", config_path.display());
        match Config::load(config_path) {
            Ok(mut config) => {
                log::info!(
                    "Loaded configuration with {} nodes, {} connections",
                    config.node_graph.nodes.len(),
                    config.node_graph.connections.len()
                );

                // If the loaded config has no nodes, use the default graph (but
                // don't overwrite the file). Only the graph: the rest of the
                // file is the user's settings and stays. (All of it was
                // replaced: a graph emptied in the editor started the next
                // session on the defaults for everything, and the editor's
                // next save wrote those over the file.)
                if config.node_graph.nodes.is_empty() {
                    log::warn!("Config file has no nodes, using default graph instead");
                    config.node_graph = Config::with_default_graph().node_graph;
                    log::info!(
                        "Using default graph: {} nodes, {} connections",
                        config.node_graph.nodes.len(),
                        config.node_graph.connections.len()
                    );
                }

                (config, true)
            }
            Err(e) => {
                log::error!(
                    "Failed to parse config file ({}); running read-only with defaults.                      The file will not be written until it parses again.",
                    e
                );
                config_load_error = Some(config_load_error_message(config_path, &e));
                let config = Config::with_default_graph();
                log::info!(
                    "Using default graph: {} nodes, {} connections",
                    config.node_graph.nodes.len(),
                    config.node_graph.connections.len()
                );
                (config, false)
            }
        }
    } else {
        log::info!(
            "No config file found, running with the starting configuration (the example Aurora)"
        );
        let mut config = gevrek_model::examples::starting_configuration();
        if gevrek_tutorial::first_launch(false) {
            // Nobody was asked yet: windows stay where the person has
            // them until the welcome is answered.
            log::info!("The first launch: every workspace floats until the welcome is answered");
            gevrek_tutorial::float_first(&mut config);
        }
        log::info!(
            "Default graph: {} nodes, {} connections",
            config.node_graph.nodes.len(),
            config.node_graph.connections.len()
        );
        log::info!(
            "Input bindings are loaded from the active schema-v7 configuration and automation graph"
        );
        (config, false)
    };
    (config, has_config_file, config_load_error)
}

/// Serve the WM over gRPC until the stop flag is set.
pub async fn serve(
    addr: SocketAddr,
    wm_server: WMServer,
    stop_flag: gevrek_host::stopping::Stop,
) -> Result<()> {
    serve_on(
        gevrek_protocol::Endpoint::Tcp(format!("http://{addr}")),
        wm_server,
        stop_flag,
    )
    .await
}

/// Serve the WM on an endpoint (`gevrek_protocol::endpoint`): the local one
/// of an instance, or a TCP address, until the stop flag is set.
pub async fn serve_on(
    endpoint: gevrek_protocol::Endpoint,
    wm_server: WMServer,
    stop_flag: gevrek_host::stopping::Stop,
) -> Result<()> {
    let (told, mut asked) = tokio::sync::watch::channel(false);
    let mut ends = asked.clone();
    // (Told from whichever thread asks; the line is kept open by `told`
    // until then.)
    stop_flag.when_asked(move || {
        let _ = told.send(true);
    });
    let stopped = async move {
        // (An error: nobody is left who could ask.)
        let _ = ends.wait_for(|asked| *asked).await;
    };
    // Asked to stop, the server lets every call end that is under way,
    // and a client that listens to what happens (the shell, the settings
    // program) never ends its call: the server waited for it for good,
    // the program stayed with its endpoint taken, and whoever had asked
    // it to stop ended it by force. So it waits a moment, and no longer.
    let waited_enough = async move {
        while !*asked.borrow() {
            if asked.changed().await.is_err() {
                std::future::pending::<()>().await;
            }
        }
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    };
    tokio::pin!(waited_enough);
    let router =
        Server::builder().add_service(WindowManagerServer::new(answered::Logged::new(wm_server)));
    match endpoint {
        gevrek_protocol::Endpoint::Local(instance) => {
            let incoming = gevrek_protocol::endpoint::bind_local(&instance)?;
            // Each program that connects (the shell, the settings, each
            // `gevrek` command) is one connection.
            let incoming = tokio_stream::StreamExt::map(incoming, |connection| {
                match &connection {
                    Ok(_) => log::debug!("a client connected to the local endpoint"),
                    Err(error) => {
                        log::debug!("a client could not connect to the local endpoint: {error}")
                    }
                }
                connection
            });
            log::info!(
                "Listening on {}",
                gevrek_protocol::Endpoint::Local(instance.clone()).describe()
            );
            let served = tokio::select! {
                served = router.serve_with_incoming_shutdown(incoming, stopped) => served,
                () = &mut waited_enough => {
                    log::info!("Stopping though a client still listens");
                    Ok(())
                }
            };
            gevrek_protocol::endpoint::release_local(&instance);
            log::debug!(
                "the local endpoint is no longer listened on{}",
                match &served {
                    Ok(()) => String::new(),
                    Err(error) => format!(": {error}"),
                }
            );
            served?;
        }
        gevrek_protocol::Endpoint::Tcp(url) => {
            let addr: SocketAddr = url
                .trim_start_matches("http://")
                .trim_start_matches("https://")
                .parse()
                .map_err(|error| anyhow::anyhow!("{url} is not ip:port: {error}"))?;
            log::warn!(
                "Listening on TCP {addr}: every local program of every user can control this window manager there"
            );
            tokio::select! {
                served = router.serve_with_shutdown(addr, stopped) => served?,
                () = &mut waited_enough => {
                    log::info!("Stopping though a client still listens");
                }
            }
        }
    }
    Ok(())
}
