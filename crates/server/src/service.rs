//! What each request does.

use super::*;

#[tonic::async_trait]
impl WMService for WMServer {
    async fn push_graph(
        &self,
        request: Request<NodeGraph>,
    ) -> Result<Response<PushGraphResponse>, Status> {
        if gevrek_host::lock::is_locked() {
            return Err(locked_status());
        }
        let proto_graph = request.into_inner();

        // (A push without a graph applied the draft editors shared here,
        // while there was one: now it is a push of nothing.)
        let core_graph = if proto_graph.json.is_empty() {
            log::debug!("a push without a graph is refused");
            return Err(Status::invalid_argument(
                "No graph was pushed: the graph is sent as JSON",
            ));
        } else {
            log::debug!(
                "a graph was pushed: {} nodes, {} connections",
                proto_graph.node_count,
                proto_graph.connection_count
            );

            // (It is the working graph once it was taken: see below.)
            gevrek_protocol::conversions::proto_to_node_graph(&proto_graph)
                .map_err(|e| Status::invalid_argument(format!("Failed to convert graph: {}", e)))?
        };

        let node_count = core_graph.nodes.len() as u32;
        let connection_count = core_graph.connections.len() as u32;

        log::debug!(
            "the graph is applied to the running configuration: {} nodes, {} connections",
            node_count,
            connection_count
        );

        // Replace only the graph of the *running* configuration, so runtime
        // toggles and watcher reloads are kept. PushGraph is an explicit
        // apply, so it also creates the file on a fresh installation.
        let revision = {
            let _writer = self.config_write.lock().await;
            // Like UpdateConfiguration: a graph edited from an older
            // revision would replace someone else's change unseen.
            let running = self.config.borrow().revision;
            if proto_graph.base_revision != 0 && proto_graph.base_revision != running {
                log::debug!(
                    "the pushed graph was refused: made from revision {}, the WM is at {running}",
                    proto_graph.base_revision
                );
                return Ok(Response::new(PushGraphResponse {
                    success: false,
                    error: Some(format!(
                        "The configuration changed since revision {} (it is now at {}); reload it and push again",
                        proto_graph.base_revision, running
                    )),
                    node_count,
                    connection_count,
                    revision: running,
                    conflict: true,
                }));
            }
            let mut file = (*self.running_config()).clone();
            file.node_graph = core_graph.clone();
            // The runtime applies the graph onto the config it runs at that
            // moment, so a concurrent toggle is not reverted.
            let revision = self
                .apply_configuration(&file, ConfigRequest::ReplaceGraph(core_graph.clone()))
                .await
                .inspect_err(|error| {
                    log::error!("Graph push failed: {}", error.message());
                })?;
            // Announced with the pushing editor's id, so it recognises its
            // own change.
            announce_configuration(
                &self.event_broadcaster,
                &self.announced_revision,
                revision,
                &proto_graph.editor_id,
            );
            revision
        };
        log::info!("the pushed graph was saved and applied as revision {revision}");
        // Broadcast graph update event
        let event = ExecutionEvent {
            event: Some(execution_event::Event::GraphStarted(
                GraphExecutionStarted {
                    trigger_type: "GraphPush".to_string(),
                    timestamp_ms: SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_millis() as i64,
                },
            )),
        };
        let _ = self.event_broadcaster.send(event);

        Ok(Response::new(PushGraphResponse {
            success: true,
            error: None,
            node_count,
            connection_count,
            revision,
            conflict: false,
        }))
    }

    async fn get_configuration(
        &self,
        _request: Request<Empty>,
    ) -> Result<Response<ConfigurationDocument>, Status> {
        // One snapshot: the JSON and the revision belong together.
        let snapshot = self.config.borrow().clone();
        let json = serde_json::to_string_pretty(&*snapshot.config)
            .map_err(|error| Status::internal(format!("Failed to serialize config: {error}")))?;
        Ok(Response::new(ConfigurationDocument {
            json,
            version: snapshot.config.version.clone(),
            revision: snapshot.revision,
            path: self.config_path.display().to_string(),
            ..Default::default()
        }))
    }

    async fn update_configuration(
        &self,
        request: Request<ConfigurationDocument>,
    ) -> Result<Response<UpdateConfigurationResponse>, Status> {
        if gevrek_host::lock::is_locked() {
            return Err(locked_status());
        }
        let document = request.into_inner();
        let mut config = Config::from_json(&document.json).map_err(|error| {
            Status::invalid_argument(format!("Invalid configuration JSON: {error}"))
        })?;
        // The same check as loading the file. A client must not send graph
        // data that would be dropped silently, so a cleanup is an error here.
        let cleanup = config.normalize().map_err(|issue| {
            Status::invalid_argument(format!(
                "Invalid configuration at {}: {}",
                issue.path, issue.message
            ))
        })?;
        if !cleanup.is_clean() {
            return Err(Status::invalid_argument(format!(
                "Configuration contains invalid graph data ({} nodes and {} connections)",
                cleanup.removed_nodes, cleanup.removed_connections
            )));
        }
        let revision = {
            let _writer = self.config_write.lock().await;
            // Optimistic concurrency: a document edited from an older
            // revision would silently overwrite someone else's change.
            let running = self.config.borrow().revision;
            if document.base_revision != 0 && document.base_revision != running {
                return Ok(Response::new(UpdateConfigurationResponse {
                    success: false,
                    error: Some(format!(
                        "The configuration changed since revision {} (it is now at {}); reload it and apply again",
                        document.base_revision, running
                    )),
                    revision: running,
                    conflict: true,
                }));
            }
            let request = if document.unsaved {
                ConfigRequest::Try {
                    config: Box::new(config.clone()),
                    base_revision: running,
                }
            } else if document.base_revision == 0 {
                ConfigRequest::Replace(Box::new(config.clone()))
            } else {
                // The runtime checks again: it may have changed the
                // configuration itself (a hotkey toggle) since `running`
                // was read.
                ConfigRequest::ReplaceFrom {
                    config: Box::new(config.clone()),
                    base_revision: document.base_revision,
                }
            };
            let revision = self.apply_configuration(&config, request).await?;
            if revision == gevrek_host::config_store::REFUSED {
                let running = self.config.borrow().revision;
                return Ok(Response::new(UpdateConfigurationResponse {
                    success: false,
                    error: Some(format!(
                        "The configuration changed since revision {} (it is now at {}); reload it and apply again",
                        document.base_revision, running
                    )),
                    revision: running,
                    conflict: true,
                }));
            }
            announce_configuration(
                &self.event_broadcaster,
                &self.announced_revision,
                revision,
                &document.client_id,
            );
            revision
        };
        let _ = self.event_broadcaster.send(ExecutionEvent {
            event: Some(execution_event::Event::GraphStarted(
                GraphExecutionStarted {
                    trigger_type: "ConfigurationUpdate".to_string(),
                    timestamp_ms: SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_millis() as i64,
                },
            )),
        });
        Ok(Response::new(UpdateConfigurationResponse {
            success: true,
            error: None,
            revision,
            conflict: false,
        }))
    }

    async fn pause_execution(
        &self,
        _request: Request<Empty>,
    ) -> Result<Response<StatusResponse>, Status> {
        log::info!("Pausing execution");
        let mut paused = self
            .execution_paused
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        *paused = true;
        drop(paused);
        // (The loop reads the flag at its next pass: now.)
        gevrek_host::wake::now();

        Ok(Response::new(StatusResponse {
            success: true,
            error: None,
        }))
    }

    async fn resume_execution(
        &self,
        _request: Request<Empty>,
    ) -> Result<Response<StatusResponse>, Status> {
        log::info!("Resuming execution");
        let mut paused = self
            .execution_paused
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        *paused = false;
        drop(paused);
        gevrek_host::wake::now();

        Ok(Response::new(StatusResponse {
            success: true,
            error: None,
        }))
    }

    async fn trigger_manual_event(
        &self,
        request: Request<TriggerRequest>,
    ) -> Result<Response<StatusResponse>, Status> {
        if gevrek_host::lock::is_locked() {
            return Err(locked_status());
        }
        let node_id = request.into_inner().node_id;
        log::info!("Triggering manual event for node: {}", node_id);

        if *self
            .execution_paused
            .lock()
            .unwrap_or_else(|p| p.into_inner())
        {
            return Ok(Response::new(StatusResponse {
                success: false,
                error: Some("Execution is paused".to_string()),
            }));
        }

        let (response_sender, response_receiver) = tokio::sync::oneshot::channel();
        self.manual_command_sender
            .send(ManualCommand {
                command: RuntimeCommand::Trigger(node_id),
                response: response_sender,
            })
            .map_err(|_| Status::unavailable("Window manager runtime is not running"))?;
        // A loop that waits for work is told there is some.
        gevrek_host::wake::now();

        let result = tokio::time::timeout(std::time::Duration::from_secs(5), response_receiver)
            .await
            .map_err(|_| Status::deadline_exceeded("Manual trigger timed out"))?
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

    async fn dispatch(
        &self,
        request: Request<DispatchRequest>,
    ) -> Result<Response<StatusResponse>, Status> {
        if *self
            .execution_paused
            .lock()
            .unwrap_or_else(|p| p.into_inner())
        {
            return Ok(Response::new(StatusResponse {
                success: false,
                error: Some("Execution is paused".to_string()),
            }));
        }

        let command = dispatch_request_to_core(request.into_inner())?;
        self.run_command(command).await
    }

    async fn inject_input(
        &self,
        request: Request<gevrek_protocol::proto::CommandDocument>,
    ) -> Result<Response<StatusResponse>, Status> {
        if !self.input_injection {
            return Err(Status::permission_denied(
                "This window manager does not take made-up input (it was not started with --test-input)",
            ));
        }
        let steps: Vec<gevrek_host::input_injection::InjectedInput> =
            serde_json::from_str(&request.into_inner().json)
                .map_err(|error| Status::invalid_argument(format!("Not input steps: {error}")))?;
        let (response_sender, response_receiver) = tokio::sync::oneshot::channel();
        self.manual_command_sender
            .send(ManualCommand {
                command: RuntimeCommand::InjectInput(steps),
                response: response_sender,
            })
            .map_err(|_| Status::unavailable("Window manager runtime is not running"))?;
        // A loop that waits for work is told there is some.
        gevrek_host::wake::now();
        let result = tokio::time::timeout(std::time::Duration::from_secs(20), response_receiver)
            .await
            .map_err(|_| Status::deadline_exceeded("Input injection timed out"))?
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

    async fn dispatch_command(
        &self,
        request: Request<gevrek_protocol::proto::CommandDocument>,
    ) -> Result<Response<StatusResponse>, Status> {
        if *self
            .execution_paused
            .lock()
            .unwrap_or_else(|p| p.into_inner())
        {
            return Ok(Response::new(StatusResponse {
                success: false,
                error: Some("Execution is paused".to_string()),
            }));
        }
        let json = request.into_inner().json;
        let command: gevrek_model::command::DispatchCommand = serde_json::from_str(&json)
            .map_err(|error| Status::invalid_argument(format!("Not a command: {error}")))?;
        if let gevrek_model::command::DispatchCommand::Unknown(_) = command {
            return Err(Status::invalid_argument(format!(
                "This window manager does not know the command {json}"
            )));
        }
        // What is asked of the zones goes to the shell that runs them and
        // not through the window manager's loop, so that whoever asks is
        // told what the zones said. (A key's command does go through the
        // loop, and is told to the shell as an event: nobody waits there.)
        if let gevrek_model::command::DispatchCommand::Zones { action } = &command {
            refuse_while_locked(&command)?;
            let reply = self.zones.command(action.to_string(), 0, 0).await?;
            return Ok(Response::new(StatusResponse {
                success: reply.success,
                error: reply.error,
            }));
        }
        self.run_command(command).await
    }

    async fn dispatch_batch(
        &self,
        request: Request<DispatchBatchRequest>,
    ) -> Result<Response<DispatchBatchResponse>, Status> {
        if gevrek_host::lock::is_locked() {
            return Err(locked_status());
        }
        let request = request.into_inner();
        if request.requests.is_empty() {
            return Err(Status::invalid_argument(
                "A dispatch batch must contain at least one command",
            ));
        }
        if request.requests.len() > 256 {
            return Err(Status::invalid_argument(
                "A dispatch batch cannot contain more than 256 commands",
            ));
        }

        // Validate and convert the complete request before anything reaches the runtime.
        let commands = request
            .requests
            .into_iter()
            .map(dispatch_request_to_core)
            .collect::<Result<Vec<_>, _>>()?;

        if *self
            .execution_paused
            .lock()
            .unwrap_or_else(|p| p.into_inner())
        {
            return Ok(Response::new(DispatchBatchResponse {
                success: false,
                results: commands
                    .iter()
                    .enumerate()
                    .map(|(index, _)| DispatchBatchItemResult {
                        index: index as u32,
                        success: false,
                        skipped: true,
                        error: Some("Execution is paused".to_string()),
                    })
                    .collect(),
            }));
        }

        let (response_sender, response_receiver) = tokio::sync::oneshot::channel();
        self.manual_command_sender
            .send(ManualCommand {
                command: RuntimeCommand::DispatchBatch {
                    commands,
                    stop_on_error: request.stop_on_error,
                },
                response: response_sender,
            })
            .map_err(|_| Status::unavailable("Window manager runtime is not running"))?;
        // A loop that waits for work is told there is some.
        gevrek_host::wake::now();

        let result = tokio::time::timeout(std::time::Duration::from_secs(10), response_receiver)
            .await
            .map_err(|_| Status::deadline_exceeded("Dispatcher batch timed out"))?
            .map_err(|_| Status::unavailable("Window manager runtime stopped before replying"))?
            .map_err(Status::internal)?;

        let gevrek_host::command::RuntimeCommandResult::Batch(results) = result else {
            return Err(Status::internal(
                "Runtime returned a non-batch response for a batch request",
            ));
        };
        let results = results
            .into_iter()
            .enumerate()
            .map(|(index, result)| DispatchBatchItemResult {
                index: index as u32,
                success: result.success,
                skipped: result.skipped,
                error: result.error,
            })
            .collect::<Vec<_>>();
        Ok(Response::new(DispatchBatchResponse {
            success: results.iter().all(|result| result.success),
            results,
        }))
    }

    async fn query_state(&self, _request: Request<Empty>) -> Result<Response<WmState>, Status> {
        log::trace!("the state is asked for");

        let paused = match self.execution_paused.try_lock() {
            Ok(paused) => *paused,
            Err(std::sync::TryLockError::Poisoned(poisoned)) => *poisoned.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => {
                return Err(Status::unavailable(
                    "Execution state is busy; retry the state query",
                ));
            }
        };

        // Snapshot runtime state immediately and release the shared mutex
        // before acquiring configuration state or building the protobuf
        // response. The editor polls this endpoint while the runtime publishes
        // new overlay frames, so retaining the guard here can create a lock
        // convoy (or a lock-order deadlock with another handler).
        // (Waited for, not given up on: whoever holds it holds it for
        // one copy or one assignment. Two that asked at the same moment
        // used to be told that the state is busy.)
        let overlay_data = self
            .overlay_data
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();

        let active_animations = overlay_data
            .as_ref()
            .map(|data| data.active_animations as u32)
            .unwrap_or(0);
        let rules = overlay_data
            .as_ref()
            .map(|data| {
                data.rule_states
                    .iter()
                    .map(|rule| gevrek_protocol::proto::RuleState {
                        name: rule.name.clone(),
                        enabled: rule.enabled,
                        dynamic: rule.dynamic,
                    })
                    .collect()
            })
            .unwrap_or_default();
        let scratchpads = overlay_data
            .as_ref()
            .map(|data| {
                data.scratchpad_states
                    .iter()
                    .map(|scratchpad| gevrek_protocol::proto::ScratchpadState {
                        id: scratchpad.id.clone(),
                        enabled: scratchpad.enabled,
                        window_id: scratchpad.handle.map(|handle| handle.0 as u64),
                        visible: scratchpad.visible,
                        pending_spawn: scratchpad.pending_spawn,
                    })
                    .collect()
            })
            .unwrap_or_default();
        let startup = overlay_data
            .as_ref()
            .map(|data| {
                data.startup_states
                    .iter()
                    .map(|state| gevrek_protocol::proto::StartupState {
                        id: state.id.clone(),
                        name: state.name.clone(),
                        enabled: state.enabled,
                        status: state.status.clone(),
                        pid: state.pid,
                        restart_count: state.restart_count,
                        last_exit_code: state.last_exit_code,
                        last_error: state.last_error.clone(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let (workspaces, windows, monitors, active_workspace_id) = overlay_data
            .as_ref()
            .map(|data| overlay_state_to_proto(data))
            .unwrap_or_default();

        let (animation, appearance, shadow) = {
            // A snapshot read never waits on a writer.
            let config = self.running_config();
            (
                config.desktop.animations.clone(),
                config.desktop.appearance.clone(),
                config.desktop.platform.windows.shadow,
            )
        };
        Ok(Response::new(WmState {
            workspaces,
            windows,
            monitors,
            active_workspace_id,
            execution_paused: paused,
            animations_enabled: animation.enabled,
            active_animations,
            animation_duration_ms: animation.layout.duration_ms,
            animation_curve: format!("{:?}", animation.layout.curve),
            animate_layout: animation.layout.enabled,
            animate_workspace: animation.workspace.enabled,
            animate_borders: animation.border.enabled,
            rules,
            scratchpads,
            active_binding_submap: overlay_data
                .as_ref()
                .map(|data| data.active_binding_submap.clone())
                .unwrap_or_else(|| "default".to_string()),
            tiling_suspended: overlay_data
                .as_ref()
                .map(|data| data.tiling_suspended)
                .unwrap_or(false),
            desktop_shown: overlay_data.as_ref().is_some_and(|data| data.desktop_shown),
            statuses: overlay_data
                .as_ref()
                .map(|data| statuses_to_proto(data))
                .unwrap_or_default(),
            dim_inactive: appearance.dim_inactive,
            inactive_window_opacity: appearance.inactive_window_opacity as u32,
            dim_fullscreen: appearance.dim_fullscreen,
            shadow_policy: format!("{:?}", shadow),
            startup,
            animation_channels: animation
                .channels()
                .into_iter()
                .map(|(scope, channel)| AnimationChannelState {
                    scope: scope.to_string(),
                    enabled: animation.enabled && channel.enabled,
                    duration_ms: channel.duration_ms,
                    curve: format!("{:?}", channel.curve),
                    enter_style: if scope == "window" {
                        format!("{:?}", animation.window_enter_style)
                    } else {
                        String::new()
                    },
                    exit_style: if scope == "window" {
                        format!("{:?}", animation.window_exit_style)
                    } else {
                        String::new()
                    },
                })
                .collect(),
            gesture: Some(
                overlay_data
                    .as_ref()
                    .map(|data| gesture_state_to_proto(&data.gesture))
                    .unwrap_or_else(|| gevrek_protocol::GestureState {
                        backend: "Windows Precision Touchpad Raw Input".to_string(),
                        ..gevrek_protocol::GestureState::default()
                    }),
            ),
        }))
    }

    type SubscribeToEventsStream =
        tokio_stream::wrappers::ReceiverStream<Result<ExecutionEvent, Status>>;

    async fn subscribe_to_events(
        &self,
        _request: Request<Empty>,
    ) -> Result<Response<Self::SubscribeToEventsStream>, Status> {
        let subscriber_count = self.event_broadcaster.receiver_count();
        log::debug!(
            "a client subscribed to the events ({} subscribers now)",
            subscriber_count + 1
        );
        let receiver = self.event_broadcaster.subscribe();

        // Convert broadcast receiver to a regular receiver for streaming
        let (tx, rx) = tokio::sync::mpsc::channel(100);
        tokio::spawn(forward_events(receiver, tx));

        let stream = tokio_stream::wrappers::ReceiverStream::new(rx);
        Ok(Response::new(stream))
    }

    async fn health_check(
        &self,
        _request: Request<Empty>,
    ) -> Result<Response<HealthStatus>, Status> {
        let running = self.runtime_healthy.load(Ordering::Acquire);
        let mut runtime_error = self
            .runtime_error
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        // The thread is alive but its loop stopped passing: commands would
        // queue and time out, so do not call that healthy.
        let stalled = gevrek_host::heartbeat::time_since_last_beat()
            .filter(|age| running && *age > RUNTIME_STALL_THRESHOLD);
        if let (Some(age), None) = (stalled, &runtime_error) {
            runtime_error = Some(format!(
                "Window manager runtime is not responding (its loop has not run for {} s)",
                age.as_secs()
            ));
        }
        let healthy = running && stalled.is_none();

        let config_error = self.current_config_load_error();
        Ok(Response::new(HealthStatus {
            healthy,
            // With the commit it was built from: what is running.
            version: gevrek_build::version(),
            uptime_seconds: self.get_uptime(),
            message: Some(runtime_error.unwrap_or_else(|| {
                let state = if running {
                    "Window manager runtime running"
                } else {
                    "Window manager runtime starting"
                };
                match config_error {
                    Some(error) => format!("{state} (read-only: {error})"),
                    None => state.to_string(),
                }
            })),
        }))
    }

    async fn get_capabilities(
        &self,
        _request: Request<Empty>,
    ) -> Result<Response<CapabilitiesResponse>, Status> {
        // Up to the newest command; a new one goes at the end.
        let dispatchers = (1..=DispatchType::TileOnce as i32)
            .filter_map(|value| DispatchType::try_from(value).ok())
            .map(|command| {
                let id = command
                    .as_str_name()
                    .trim_start_matches("DISPATCH_TYPE_")
                    .to_ascii_lowercase();
                DispatcherCapability {
                    value: command as i32,
                    id,
                    display_name: dispatcher_display_name(command),
                    argument_kind: dispatcher_argument_kind(command).to_string(),
                }
            })
            .collect();
        // The nodes of the graph this version runs, by the names they
        // are written with in a file.
        let node_types = gevrek_model::graph::node_catalog()
            .into_iter()
            .flat_map(|(_, nodes)| nodes)
            .filter_map(|node| match serde_json::to_value(&node) {
                Ok(serde_json::Value::String(name)) => Some(name),
                Ok(serde_json::Value::Object(map)) => map.keys().next().cloned(),
                _ => None,
            })
            .collect();
        // What every backend can do, then what this one says it can.
        let mut features: Vec<String> = [
            "typed_dispatch",
            "dispatch_batch",
            "dispatch_json",
            "state_query",
            "event_stream",
            "configuration_read_write",
            "advanced_bindings_v8",
            "appearance_effects_v9",
            "supervised_startup_v10",
            "animation_channels_v11",
            "extension_events_v1",
            "configuration_revisions_v1",
            "graph_json_v1",
            "focus_steal_prevention",
            "zones_v1",
            // AttachZones, GetZonesState, SendZonesCommand, the command
            // `zones` and the events `zones.*`.
            "zones_ipc_v1",
            // The command `program_status`, `statuses` in the state and
            // the event `status.changed`.
            "program_status_v1",
            // The commands `ask` and `answer`, the event `ask.answered`.
            "ask_v1",
        ]
        .iter()
        .map(|feature| feature.to_string())
        .collect();
        features.extend(self.backend.features.iter().cloned());
        Ok(Response::new(CapabilitiesResponse {
            server_version: env!("CARGO_PKG_VERSION").to_string(),
            protocol_version: "2".to_string(),
            config_schema_version: DESKTOP_CONFIG_SCHEMA_VERSION,
            platform: self.backend.platform.clone(),
            backend: self.backend.backend.clone(),
            features,
            dispatchers,
            node_types,
        }))
    }

    async fn get_current_graph(
        &self,
        _request: Request<Empty>,
    ) -> Result<Response<NodeGraph>, Status> {
        let config = self.running_config();
        let proto_graph = gevrek_protocol::conversions::node_graph_to_proto(&config.node_graph);

        log::debug!(
            "the running graph is sent: {} nodes, {} connections",
            proto_graph.node_count,
            proto_graph.connection_count
        );

        Ok(Response::new(proto_graph))
    }

    async fn get_overlay_data(
        &self,
        _request: Request<Empty>,
    ) -> Result<Response<OverlayDataResponse>, Status> {
        log::trace!("the overlay's data is asked for");

        // Snapshot each shared state independently. The editor polls this RPC,
        // so never retain the high-frequency overlay guard while waiting for
        // configuration state.
        // (Waited for, not given up on: whoever holds it holds it for
        // one copy or one assignment. Two that asked at the same moment
        // used to be told that the state is busy.)
        let overlay_data = self
            .overlay_data
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        let appearance = self.running_config().desktop.appearance.clone();
        let shadow = self.running_config().desktop.platform.windows.shadow;

        if let Some(data) = overlay_data.as_ref() {
            Ok(Response::new(overlay_response(data, &appearance, shadow)))
        } else {
            // No data available yet
            Ok(Response::new(OverlayDataResponse {
                statuses: Vec::new(),
                timestamp_ms: 0,
                monitors: vec![],
                graph_node_count: 0,
                total_windows: 0,
                event_loop_fps: 0.0,
                last_event: None,
                scratchpads: vec![],
                active_binding_submap: "default".to_string(),
                dim_inactive: false,
                inactive_window_opacity: 255,
                dim_fullscreen: false,
                shadow_policy: "Default".to_string(),
                startup: vec![],
                gesture: Some(gevrek_protocol::GestureState {
                    backend: "Windows Precision Touchpad Raw Input".to_string(),
                    ..gevrek_protocol::GestureState::default()
                }),
                notices: vec![],
                accent_rgb: None,
                keyboard_layout: None,
                frames: vec![],
                remote: None,
            }))
        }
    }

    async fn shutdown(
        &self,
        request: Request<ShutdownRequest>,
    ) -> Result<Response<StatusResponse>, Status> {
        let req = request.into_inner();
        log::info!(
            "Received shutdown request (save_config: {}, delay_ms: {})",
            req.save_config,
            req.delay_ms
        );

        // Optionally save config before shutdown (only if we have a config file)
        let read_only = req.save_config && self.ensure_config_writable().is_err();
        if read_only {
            log::warn!("Skipping config save - the config file failed to parse (read-only)");
        } else if req.save_config && self.has_config_file {
            let config = self.running_config();
            if let Err(e) = config.save(&self.config_path) {
                log::error!("Failed to save config before shutdown: {}", e);
                return Ok(Response::new(StatusResponse {
                    success: false,
                    error: Some(format!("Failed to save config: {}", e)),
                }));
            }
            log::info!("Config saved successfully before shutdown");
        } else if req.save_config && !self.has_config_file {
            log::info!("Skipping config save - running with defaults (no config file)");
        }

        let stop_flag = self.stop_flag.clone();
        if req.delay_ms > 0 {
            let delay = std::time::Duration::from_millis(req.delay_ms as u64);
            tokio::spawn(async move {
                tokio::time::sleep(delay).await;
                stop_flag.ask();
                gevrek_host::wake::now();
                log::info!("Shutdown delay elapsed; stop flag set");
            });
        } else {
            stop_flag.ask();
            gevrek_host::wake::now();
            log::info!("Stop flag set");
        }

        Ok(Response::new(StatusResponse {
            success: true,
            error: None,
        }))
    }

    type AttachZonesStream = tokio_stream::wrappers::ReceiverStream<Result<ZonesRequest, Status>>;

    async fn attach_zones(
        &self,
        request: Request<tonic::Streaming<ZonesReport>>,
    ) -> Result<Response<Self::AttachZonesStream>, Status> {
        let (session, requests) = self.zones.attach()?;
        let hub = Arc::clone(&self.zones);
        let mut reports = request.into_inner();
        // Until the shell's side of the call ends, by its own doing or
        // because the shell is gone: that is the end of the session.
        tokio::spawn(async move {
            while let Ok(Some(report)) = reports.message().await {
                hub.report(session, report);
            }
            hub.detach(session);
        });
        Ok(Response::new(tokio_stream::wrappers::ReceiverStream::new(
            requests,
        )))
    }

    async fn get_zones_state(
        &self,
        request: Request<ZonesStateRequest>,
    ) -> Result<Response<ZonesStateResponse>, Status> {
        let ZonesStateRequest {
            without_items,
            zone,
        } = request.into_inner();
        Ok(Response::new(self.zones.state_of(without_items, &zone)))
    }

    async fn send_zones_command(
        &self,
        request: Request<ZonesCommandDocument>,
    ) -> Result<Response<ZonesCommandReply>, Status> {
        // As every command: nothing of the desktop is changed from
        // outside while the session is locked.
        if gevrek_host::lock::is_locked() {
            return Err(locked_status());
        }
        let ZonesCommandDocument {
            json,
            version,
            timeout_ms,
        } = request.into_inner();
        Ok(Response::new(
            self.zones.command(json, version, timeout_ms).await?,
        ))
    }
}
