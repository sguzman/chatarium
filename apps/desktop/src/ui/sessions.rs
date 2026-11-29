//! Native overview of local conversation sessions and their observed request states.
//! This page is read-only apart from explicitly opening or creating a session.
use super::*;
use std::hash::{Hash, Hasher};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SessionSignal {
    Idle,
    Saved,
    Queued,
    Sending,
    Waiting,
    Responding,
    RunningTool,
    Retrying,
    Ready,
    Stopping,
    Stopped,
    NeedsReview,
    Failed,
    Unconfirmed,
}

impl SessionSignal {
    fn from_phase(phase: delivery_telemetry::Phase) -> Self {
        match phase {
            delivery_telemetry::Phase::Durable => Self::Saved,
            delivery_telemetry::Phase::BridgeQueued => Self::Queued,
            delivery_telemetry::Phase::WireAttempted => Self::Sending,
            delivery_telemetry::Phase::Acknowledged => Self::Waiting,
            delivery_telemetry::Phase::Streaming => Self::Responding,
            delivery_telemetry::Phase::RetryScheduled => Self::Retrying,
            delivery_telemetry::Phase::Complete => Self::Ready,
            delivery_telemetry::Phase::Cancelled => Self::Stopped,
            delivery_telemetry::Phase::Failed => Self::Failed,
            delivery_telemetry::Phase::Unconfirmed => Self::Unconfirmed,
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Self::Idle => "Idle",
            Self::Saved => "Saved locally",
            Self::Queued => "Queued",
            Self::Sending => "Sending",
            Self::Waiting => "Waiting for output",
            Self::Responding => "Responding",
            Self::RunningTool => "Running tool",
            Self::Retrying => "Retry scheduled",
            Self::Ready => "Ready",
            Self::Stopping => "Stopping",
            Self::Stopped => "Stopped locally",
            Self::NeedsReview => "Tool review",
            Self::Failed => "Failed",
            Self::Unconfirmed => "Outcome unknown",
        }
    }

    const fn next_action(self) -> &'static str {
        match self {
            Self::Idle => "Start a session",
            Self::Saved | Self::Queued => "Wait for dispatch",
            Self::Sending | Self::Waiting | Self::Responding | Self::Retrying | Self::Stopping => {
                "Wait for request outcome"
            }
            Self::RunningTool => "Wait for tool result",
            Self::Ready => "Write the next message",
            Self::Stopped => "Review partial output or send again",
            Self::NeedsReview => "Review the tool request",
            Self::Failed => "Inspect the failure",
            Self::Unconfirmed => "Verify outcome before retrying",
        }
    }

    const fn is_in_flight(self) -> bool {
        matches!(
            self,
            Self::Queued
                | Self::Sending
                | Self::Waiting
                | Self::Responding
                | Self::RunningTool
                | Self::Retrying
                | Self::Stopping
        )
    }

    const fn needs_attention(self) -> bool {
        matches!(self, Self::NeedsReview | Self::Failed | Self::Unconfirmed)
    }

    fn color(self) -> egui::Color32 {
        match self {
            Self::Idle => theme::muted(),
            Self::Saved | Self::Queued | Self::Waiting => theme::info(),
            Self::Sending | Self::Retrying | Self::Stopping | Self::NeedsReview => theme::warning(),
            Self::RunningTool => theme::info(),
            Self::Responding | Self::Ready => theme::success(),
            Self::Stopped => theme::muted(),
            Self::Failed | Self::Unconfirmed => theme::danger(),
        }
    }

    fn surface(self) -> egui::Color32 {
        match self {
            Self::Idle | Self::Ready | Self::Stopped => theme::raised(),
            Self::Saved | Self::Queued | Self::Waiting | Self::RunningTool => theme::info_surface(),
            Self::Sending | Self::Retrying | Self::Stopping | Self::NeedsReview => {
                theme::warning_surface()
            }
            Self::Responding => theme::success_surface(),
            Self::Failed | Self::Unconfirmed => theme::danger_surface(),
        }
    }
}

#[derive(Debug)]
struct SessionRow {
    id: LocalConversationId,
    title: String,
    project: String,
    project_path: Option<String>,
    preview: String,
    message_count: usize,
    authored_words: usize,
    last_message: String,
    last_activity: String,
    last_activity_sort: f64,
    elapsed: Option<String>,
    next_action: &'static str,
    identity_summary: String,
    continuation_summary: Option<String>,
    overview: Option<crate::session_overview::SessionOverviewRow>,
    accent: egui::Color32,
    signal: SessionSignal,
    attention: Option<local_conversations::SessionAttention>,
    current: bool,
}

#[derive(Default)]
struct SessionOverviewCache {
    watermark: Option<(usize, Option<u64>, u64)>,
    requested: Option<(usize, Option<u64>, u64)>,
    projection: Option<crate::session_overview::SessionOverviewProjection>,
    error: Option<String>,
    pending: Option<
        std::sync::mpsc::Receiver<
            Result<crate::session_overview::SessionOverviewProjection, String>,
        >,
    >,
}

fn catalog_fingerprint(catalog: &crate::local_conversations::LocalConversationCatalog) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for entry in catalog.entries() {
        entry.id.to_string().hash(&mut hasher);
        entry.title.hash(&mut hasher);
        entry.project_directory.hash(&mut hasher);
        entry.archived.hash(&mut hasher);
        entry.updated_at_unix_ms.hash(&mut hasher);
    }
    hasher.finish()
}

/// Audit replay and cross-domain joins happen on the persistence worker. The
/// UI only consumes a snapshot matching its exact journal/catalog watermark.
fn project_session_overview(
    ctx: &egui::Context,
    events: &[EventEnvelope],
    catalog: &crate::local_conversations::LocalConversationCatalog,
    persist_tx: Option<&Sender<PersistCommand>>,
) -> (
    Option<crate::session_overview::SessionOverviewProjection>,
    Option<String>,
    bool,
) {
    let cache_id = egui::Id::new("chatarium-durable-session-overview");
    let cache = ctx.data_mut(|data| {
        data.get_temp::<Arc<Mutex<SessionOverviewCache>>>(cache_id)
            .unwrap_or_else(|| {
                let cache = Arc::new(Mutex::new(SessionOverviewCache::default()));
                data.insert_temp(cache_id, cache.clone());
                cache
            })
    });
    let current = (
        events.len(),
        events.last().map(|event| event.sequence),
        catalog_fingerprint(catalog),
    );
    let mut state = cache
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());

    if let Some(receiver) = state.pending.take() {
        match receiver.try_recv() {
            Ok(result) => {
                state.watermark = state.requested.take();
                match result {
                    Ok(projection) if projection.watermark == current.1 => {
                        state.projection = Some(projection);
                        state.error = None;
                    }
                    Ok(_) => {
                        state.projection = None;
                        state.error = Some(
                            "durable overview returned a mismatched journal watermark".to_owned(),
                        );
                    }
                    Err(error) => {
                        state.projection = None;
                        state.error = Some(error);
                    }
                }
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => state.pending = Some(receiver),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                state.watermark = state.requested.take();
                state.projection = None;
                state.error = Some("durable overview projection channel disconnected".to_owned());
            }
        }
    }

    if state.pending.is_none() && state.watermark != Some(current) {
        if let Some(sender) = persist_tx {
            let (reply, receiver) = std::sync::mpsc::channel();
            match sender.send(PersistCommand::ProjectSessionOverview {
                prefix_len: current.0,
                last_sequence: current.1,
                catalog: catalog.clone(),
                reply,
            }) {
                Ok(()) => {
                    state.requested = Some(current);
                    state.pending = Some(receiver);
                    state.error = None;
                }
                Err(error) => {
                    state.watermark = Some(current);
                    state.projection = None;
                    state.error = Some(format!("cannot request durable session overview: {error}"));
                }
            }
        } else {
            state.error = Some("durable session overview is waiting for persistence".to_owned());
        }
    }

    let current_projection = state.watermark == Some(current);
    let projection = if current_projection {
        state.projection.clone()
    } else {
        None
    };
    let error = if current_projection {
        state.error.clone()
    } else {
        None
    };
    let pending = state.pending.is_some();
    drop(state);

    if pending {
        ctx.request_repaint_after(std::time::Duration::from_millis(75));
    }
    (projection, error, pending)
}

fn overview_status_color(status: crate::session_overview::SessionOverviewStatus) -> egui::Color32 {
    use crate::session_overview::SessionOverviewStatus as Status;
    match status {
        Status::Running | Status::Ready | Status::Completed => theme::success(),
        Status::Waiting => theme::info(),
        Status::NeedsInput
        | Status::NeedsQa
        | Status::Blocked
        | Status::Aging
        | Status::Saturated => theme::warning(),
        Status::Error => theme::danger(),
        Status::Idle | Status::Stopped | Status::Retired => theme::muted(),
    }
}

fn overview_status_surface(
    status: crate::session_overview::SessionOverviewStatus,
) -> egui::Color32 {
    use crate::session_overview::SessionOverviewStatus as Status;
    match status {
        Status::Running | Status::Ready | Status::Completed => theme::success_surface(),
        Status::Waiting => theme::info_surface(),
        Status::NeedsInput
        | Status::NeedsQa
        | Status::Blocked
        | Status::Aging
        | Status::Saturated => theme::warning_surface(),
        Status::Error => theme::danger_surface(),
        Status::Idle | Status::Stopped | Status::Retired => theme::raised(),
    }
}

fn elapsed_label(seconds: f64) -> String {
    if seconds < 60.0 {
        format!("{seconds:.0}s")
    } else if seconds < 3600.0 {
        format!("{}m", (seconds / 60.0).floor() as u64)
    } else if seconds < 86_400.0 {
        let hours = (seconds / 3600.0).floor() as u64;
        let minutes = ((seconds % 3600.0) / 60.0).floor() as u64;
        format!("{hours}h {minutes}m")
    } else {
        format!("{}d", (seconds / 86_400.0).floor() as u64)
    }
}

fn session_identity_summary(
    conversation_id: LocalConversationId,
    overview: Option<&crate::session_overview::SessionOverviewRow>,
) -> String {
    let short_id = conversation_id
        .to_string()
        .chars()
        .take(8)
        .collect::<String>();
    let mut parts = vec![format!("Chat {short_id}")];
    if let Some(overview) = overview {
        if let Some(container_id) = overview.container_id {
            parts.push(format!("Container {container_id:?}"));
        }
        if let Some(session_id) = overview.session_id {
            parts.push(format!("Local session #{}", session_id.get()));
        }
        if let Some(worker_id) = overview.worker_id {
            parts.push(format!("Worker #{}", worker_id.get()));
        }
        if let Some(goal_id) = overview.goal_id {
            parts.push(format!("Goal #{}", goal_id.get()));
        }
        if let Some(controller_id) = overview.controller_session_id {
            parts.push(format!("Controller #{}", controller_id.get()));
        }
        if overview.session_count > 1 {
            parts.push(format!("{} sessions", overview.session_count));
        }
        if overview.supervised_worker_count > 0 {
            parts.push(format!("Supervises {}", overview.supervised_worker_count));
        }
    }
    parts.join(" · ")
}

fn continuation_summary(
    overview: Option<&crate::session_overview::SessionOverviewRow>,
) -> Option<String> {
    let overview = overview?;
    let allowance = overview.continuation_allowance?;
    let remaining = overview.continuation_remaining?;
    Some(format!(
        "Continuation permits {remaining}/{allowance} remaining · {} issued · {} used",
        overview.continuation_issued.unwrap_or_default(),
        overview.continuation_consumed.unwrap_or_default(),
    ))
}

pub(super) fn overview_open(ctx: &egui::Context) -> bool {
    ctx.data_mut(|data| {
        data.get_temp::<bool>(egui::Id::new("chatarium-sessions-overview"))
            .unwrap_or(false)
    })
}

pub(super) fn set_overview(ctx: &egui::Context, open: bool) {
    ctx.data_mut(|data| {
        data.insert_temp(egui::Id::new("chatarium-sessions-overview"), open);
    });
}

fn excerpt(text: &str, limit: usize) -> String {
    let mut chars = text.chars();
    let mut result = chars.by_ref().take(limit).collect::<String>();
    if chars.next().is_some() {
        result.push('…');
    }
    result.replace('\n', " ").replace('\r', " ")
}

impl ChatariumApp {
    fn signal_for_session(
        &self,
        conversation_id: LocalConversationId,
        latest: Option<&delivery_telemetry::Attempt>,
    ) -> SessionSignal {
        if let Some(turn) = self
            .active_remote_turn
            .as_ref()
            .filter(|turn| turn.conversation_id == conversation_id)
        {
            if turn.cancel_requested {
                return SessionSignal::Stopping;
            }
            if turn.retry_at.is_some() {
                return SessionSignal::Retrying;
            }
            if turn.observed_output {
                return SessionSignal::Responding;
            }
            return match latest.map(|attempt| attempt.phase) {
                Some(delivery_telemetry::Phase::BridgeQueued)
                | Some(delivery_telemetry::Phase::Durable) => SessionSignal::Queued,
                Some(delivery_telemetry::Phase::WireAttempted) => SessionSignal::Sending,
                Some(delivery_telemetry::Phase::Acknowledged) => SessionSignal::Waiting,
                Some(delivery_telemetry::Phase::Streaming) => SessionSignal::Responding,
                Some(delivery_telemetry::Phase::RetryScheduled) => SessionSignal::Retrying,
                _ => SessionSignal::Waiting,
            };
        }
        if self
            .pending_remote_turn
            .as_ref()
            .is_some_and(|turn| turn.conversation_id == conversation_id)
        {
            return SessionSignal::Queued;
        }
        if let Some(flow) = self
            .agent_mcp_flow
            .as_ref()
            .filter(|flow| flow.conversation_id == conversation_id)
        {
            return if flow.policy == mcp_agent_defaults::ToolPolicy::Automatic {
                SessionSignal::RunningTool
            } else {
                SessionSignal::NeedsReview
            };
        }
        latest
            .map(|attempt| SessionSignal::from_phase(attempt.phase))
            .unwrap_or(SessionSignal::Idle)
    }

    pub(super) fn render_sessions_overview(
        &mut self,
        ctx: &egui::Context,
        native_search_index: &Arc<native_conversation_search::NativeConversationSearchIndex>,
    ) {
        let entries = self.local_conversation_catalog.entries();
        let (overview_projection, overview_error, overview_pending) = project_session_overview(
            ctx,
            &self.events,
            &self.local_conversation_catalog,
            self.persist_tx.as_ref(),
        );
        let overview_by_conversation = overview_projection
            .as_ref()
            .map(|projection| {
                projection
                    .rows
                    .iter()
                    .filter(|row| !row.archived)
                    .map(|row| (row.conversation_id, row))
                    .collect::<BTreeMap<_, _>>()
            })
            .unwrap_or_default();
        let now_ms = unix_now_ms();
        let search_id = egui::Id::new("chatarium-sessions-overview-search");
        let mut query = ctx
            .data_mut(|data| data.get_temp::<String>(search_id))
            .unwrap_or_default();
        let mut create_session_requested = false;

        egui::TopBottomPanel::top("chatarium-sessions-overview-header")
            .frame(
                egui::Frame::default()
                    .fill(theme::surface())
                    .stroke(egui::Stroke::new(1.0, theme::border()))
                    .inner_margin(egui::Margin::symmetric(28, 16)),
            )
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new("Workspace overview")
                                .size(25.0)
                                .strong()
                                .color(theme::text()),
                        );
                        ui.label(
                            egui::RichText::new(
                                "Independent local sessions · durable on this device",
                            )
                            .size(11.0)
                            .color(theme::muted()),
                        );
                    });
                    ui.with_layout(
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            if ui
                                .add_enabled(
                                    !self.local_conversation_busy(),
                                    egui::Button::new(
                                        egui::RichText::new("+  New session").strong(),
                                    )
                                    .min_size(egui::vec2(142.0, 36.0)),
                                )
                                .clicked()
                            {
                                create_session_requested = true;
                            }
                        },
                    );
                });
                ui.add_space(9.0);
                ui.horizontal(|ui| {
                    let width = (ui.available_width() - 58.0).max(100.0);
                    ui.add_sized(
                        [width, 34.0],
                        egui::TextEdit::singleline(&mut query)
                            .id(search_id)
                            .hint_text("Search session titles and local messages…"),
                    );
                    if !query.is_empty() && ui.button("Clear").clicked() {
                        query.clear();
                    }
                });
                ui.label(
                    egui::RichText::new(
                        "Search covers local titles and transcript text. Durable session state is journal-replayed; context-token budget is not exposed by current telemetry.",
                    )
                    .size(10.0)
                    .color(theme::muted()),
                );
                if let Some(error) = &overview_error {
                    ui.colored_label(theme::warning(), format!("Lifecycle status unavailable: {error}"));
                } else if overview_pending {
                    ui.label(
                        egui::RichText::new("Refreshing durable lifecycle status…")
                            .size(10.0)
                            .color(theme::muted()),
                    );
                }
            });
        ctx.data_mut(|data| data.insert_temp(search_id, query.clone()));

        if create_session_requested {
            let before = self.local_conversation_id;
            self.create_local_conversation();
            if self.local_conversation_id != before {
                set_overview(ctx, false);
                ctx.request_repaint();
            }
            return;
        }

        let native_rows = match native_conversation_search::background_session_rows(
            ctx,
            native_search_index,
            &entries,
            false,
            &query,
        ) {
            Ok(Some(rows)) => rows,
            Ok(None) => {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space(42.0);
                        ui.spinner();
                        ui.label("Preparing local session summaries…");
                    });
                });
                return;
            }
            Err(error) => {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.label(format!("Session overview unavailable: {error}"));
                });
                return;
            }
        };

        // The expensive title and transcript scan runs in the independent
        // overview worker. This frame only joins cached summaries with live
        // lifecycle and catalog metadata.
        let mut rows = native_rows
            .iter()
            .filter_map(|native_row| {
                let entry = entries.get(native_row.catalog_index)?;
                let messages = native_search_index.messages(entry.id);
                let last_message_timestamp = messages
                    .last()
                    .and_then(|message| message.timestamp)
                    .filter(|timestamp| timestamp.is_finite());
                let last_message = last_message_timestamp
                    .and_then(timestamp_display::utc_minute)
                    .unwrap_or_else(|| {
                        if messages.is_empty() {
                            "No messages yet".to_owned()
                        } else {
                            "Time unavailable".to_owned()
                        }
                    });
                let overview = overview_by_conversation.get(&entry.id).copied();
                let conversation_id = entry.id.to_string();
                let latest = self.delivery.for_conversation(&conversation_id).last();
                let signal = self.signal_for_session(entry.id, latest);
                let last_message_activity = last_message_timestamp
                    .map(|timestamp| (timestamp * 1000.0).max(0.0) as u64)
                    .unwrap_or_default();
                let durable_activity = overview
                    .and_then(|row| row.last_activity_unix_ms)
                    .unwrap_or_default();
                let last_activity_unix_ms = entry
                    .updated_at_unix_ms
                    .max(last_message_activity)
                    .max(durable_activity);
                let last_activity =
                    timestamp_display::utc_minute(last_activity_unix_ms as f64 / 1000.0)
                        .unwrap_or_else(|| "Time unavailable".to_owned());
                let elapsed = if let Some(started_at) =
                    overview.and_then(|row| row.running_since_unix_ms)
                {
                    Some(format!(
                        "running {}",
                        elapsed_label(now_ms.saturating_sub(started_at) as f64 / 1000.0)
                    ))
                } else if signal.is_in_flight() {
                    latest.map(|attempt| format!("{:.1}s elapsed", attempt.seconds()))
                } else if let Some(overview) = overview {
                    match overview.status {
                        crate::session_overview::SessionOverviewStatus::Waiting
                        | crate::session_overview::SessionOverviewStatus::NeedsInput
                        | crate::session_overview::SessionOverviewStatus::NeedsQa
                        | crate::session_overview::SessionOverviewStatus::Blocked => {
                            overview.last_activity_unix_ms.map(|since| {
                                format!(
                                    "{} {}",
                                    overview.status.label().to_lowercase(),
                                    elapsed_label(now_ms.saturating_sub(since) as f64 / 1000.0)
                                )
                            })
                        }
                        _ => latest
                            .filter(|attempt| attempt.phase != delivery_telemetry::Phase::Durable)
                            .map(|attempt| format!("{:.1}s total", attempt.seconds())),
                    }
                } else {
                    latest
                        .filter(|attempt| attempt.phase != delivery_telemetry::Phase::Durable)
                        .map(|attempt| format!("{:.1}s total", attempt.seconds()))
                };
                let current = self.selected_historical_conversation.is_none()
                    && self.selected_remote_catalog_id.is_none()
                    && self.local_conversation_id == entry.id;
                let project_path = overview
                    .and_then(|row| row.project_directory.clone())
                    .or_else(|| entry.project_directory.clone());
                let project = project_path
                    .as_deref()
                    .map(|path| {
                        std::path::Path::new(path)
                            .file_name()
                            .and_then(|name| name.to_str())
                            .unwrap_or(path)
                            .to_owned()
                    })
                    .unwrap_or_else(|| "No project folder".to_owned());
                let preview = messages
                    .last()
                    .map(|message| excerpt(&message.text, 132))
                    .unwrap_or_else(|| "No messages yet".to_owned());
                let title = if native_row.title.trim().is_empty() {
                    overview
                        .map(|row| row.title.clone())
                        .unwrap_or_else(|| native_row.title.clone())
                } else {
                    native_row.title.clone()
                };
                let attention = self.local_conversation_catalog.attention(entry.id);
                let next_action = match attention {
                    Some(local_conversations::SessionAttention::Input) => "Provide human input",
                    Some(local_conversations::SessionAttention::Qa) => "Perform human QA",
                    None if signal.is_in_flight() || signal.needs_attention() => signal.next_action(),
                    None if overview.is_some_and(|row| row.status.needs_attention()) => overview
                        .map(|row| row.status.next_action())
                        .unwrap_or_else(|| signal.next_action()),
                    None if overview.map_or(true, |row| row.worker_id.is_none())
                        && signal != SessionSignal::Idle =>
                    {
                        signal.next_action()
                    }
                    None => overview
                        .map(|row| row.status.next_action())
                        .unwrap_or_else(|| signal.next_action()),
                };
                let identity_summary = session_identity_summary(entry.id, overview);
                let continuation_summary = continuation_summary(overview);
                let rgb = entry.accent_rgb();
                Some(SessionRow {
                    id: entry.id,
                    title,
                    project,
                    project_path,
                    preview,
                    message_count: native_row.summary.message_count,
                    authored_words: native_row.summary.authored_words,
                    last_message,
                    last_activity,
                    last_activity_sort: last_activity_unix_ms as f64,
                    elapsed,
                    next_action,
                    identity_summary,
                    continuation_summary,
                    overview: overview.cloned(),
                    accent: egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2]),
                    signal,
                    attention,
                    current,
                })
            })
            .collect::<Vec<_>>();
        rows.sort_by(|left, right| right.last_activity_sort.total_cmp(&left.last_activity_sort));

        let in_flight = rows
            .iter()
            .filter(|row| {
                row.signal.is_in_flight()
                    || row.overview.as_ref().is_some_and(|row| {
                        row.status == crate::session_overview::SessionOverviewStatus::Running
                    })
            })
            .count();
        let attention = rows
            .iter()
            .filter(|row| {
                row.signal.needs_attention()
                    || row
                        .overview
                        .as_ref()
                        .is_some_and(|row| row.status.needs_attention())
                    || row.attention.is_some()
            })
            .count();
        let ready = rows
            .iter()
            .filter(|row| {
                row.signal == SessionSignal::Ready
                    || row.overview.as_ref().is_some_and(|row| {
                        row.status == crate::session_overview::SessionOverviewStatus::Ready
                    })
            })
            .count();

        egui::CentralPanel::default()
            .frame(
                egui::Frame::default()
                    .fill(theme::canvas())
                    .inner_margin(egui::Margin::symmetric(28, 20)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            metric_card(
                                ui,
                                "LOCAL SESSIONS",
                                rows.len(),
                                "Matching unarchived chats",
                                theme::text(),
                            );
                            metric_card(
                                ui,
                                "IN FLIGHT",
                                in_flight,
                                "Queued, generating or running tools",
                                theme::success(),
                            );
                            metric_card(
                                ui,
                                "READY",
                                ready,
                                "Available for the next message",
                                theme::info(),
                            );
                            metric_card(
                                ui,
                                "NEEDS ATTENTION",
                                attention,
                                "Review or resolve",
                                if attention == 0 {
                                    theme::muted()
                                } else {
                                    theme::warning()
                                },
                            );
                        });

                        if let Some(projection) = &overview_projection {
                            if projection.pending_approvals_total > 0 {
                                ui.colored_label(
                                    theme::warning(),
                                    format!(
                                        "{} pending approval{} · {} not attributable to a local session",
                                        projection.pending_approvals_total,
                                        if projection.pending_approvals_total == 1 { "" } else { "s" },
                                        projection.unattributed_pending_approvals
                                    ),
                                );
                            }
                        }

                        ui.add_space(24.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new("Sessions")
                                    .size(17.0)
                                    .strong()
                                    .color(theme::text()),
                            );
                            ui.label(
                                egui::RichText::new(format!("{} results", rows.len()))
                                    .size(11.0)
                                    .color(theme::muted()),
                            );
                        });
                        ui.add_space(10.0);

                        if rows.is_empty() {
                            egui::Frame::default()
                                .fill(theme::surface())
                                .stroke(egui::Stroke::new(1.0, theme::border()))
                                .corner_radius(egui::CornerRadius::same(12))
                                .inner_margin(egui::Margin::same(24))
                                .show(ui, |ui| {
                                    ui.vertical_centered(|ui| {
                                        ui.label(
                                            egui::RichText::new(if query.trim().is_empty() {
                                                "No local sessions yet"
                                            } else {
                                                "No sessions match this search"
                                            })
                                            .size(18.0)
                                            .strong()
                                            .color(theme::text()),
                                        );
                                        ui.label(
                                            egui::RichText::new(
                                                "Create a local session or adjust the search.",
                                            )
                                            .color(theme::muted()),
                                        );
                                    });
                                });
                        }

                        for row in &rows {
                            let active_request_id = self
                                .active_remote_turn
                                .as_ref()
                                .filter(|turn| turn.conversation_id == row.id)
                                .map(|turn| turn.request_id.clone());
                            let continuation_active = self
                                .agent_mcp_flow
                                .as_ref()
                                .is_some_and(|flow| flow.conversation_id == row.id);
                            let frame_fill = if row.current {
                                theme::accent_dim()
                            } else {
                                theme::surface()
                            };
                            let frame_stroke = if row.current {
                                row.accent
                            } else {
                                theme::border()
                            };
                            egui::Frame::default()
                                .fill(frame_fill)
                                .stroke(egui::Stroke::new(
                                    if row.current { 1.4 } else { 1.0 },
                                    frame_stroke,
                                ))
                                .corner_radius(egui::CornerRadius::same(11))
                                .inner_margin(egui::Margin::symmetric(16, 13))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        let action_width = 176.0;
                                        let left_width =
                                            (ui.available_width() - action_width - 12.0).max(160.0);
                                        ui.vertical(|ui| {
                                            ui.set_width(left_width);
                                            ui.horizontal(|ui| {
                                                ui.colored_label(row.accent, "●");
                                                ui.label(
                                                    egui::RichText::new(&row.title)
                                                        .size(14.0)
                                                        .strong()
                                                        .color(theme::text()),
                                                );
                                                if row.current {
                                                    ui.label(
                                                        egui::RichText::new("CURRENT")
                                                            .size(9.0)
                                                            .strong()
                                                            .color(theme::accent_bright()),
                                                    );
                                                }
                                            });
                                            ui.horizontal_wrapped(|ui| {
                                                ui.label(
                                                    egui::RichText::new(&row.project)
                                                        .size(10.0)
                                                        .color(theme::muted()),
                                                )
                                                .on_hover_text(
                                                    row.project_path
                                                        .as_deref()
                                                        .unwrap_or("No project folder assigned"),
                                                );
                                                ui.label(
                                                    egui::RichText::new(format!(
                                                        "{} message{}",
                                                        row.message_count,
                                                        if row.message_count == 1 { "" } else { "s" }
                                                    ))
                                                    .size(10.0)
                                                    .color(theme::muted()),
                                                );
                                                ui.label(
                                                    egui::RichText::new(format!(
                                                        "{} authored words",
                                                        row.authored_words
                                                    ))
                                                    .size(10.0)
                                                    .color(theme::muted()),
                                                );
                                                ui.label(
                                                    egui::RichText::new(format!(
                                                        "Last message {}",
                                                        row.last_message
                                                    ))
                                                    .size(10.0)
                                                    .color(theme::muted()),
                                                );
                                                ui.label(
                                                    egui::RichText::new(format!(
                                                        "Last activity {}",
                                                        row.last_activity
                                                    ))
                                                    .size(10.0)
                                                    .color(theme::muted()),
                                                )
                                                .on_hover_text(
                                                    row.overview
                                                        .as_ref()
                                                        .and_then(|overview| overview.last_activity_sequence)
                                                        .map(|sequence| format!("Last durable journal sequence: {sequence}"))
                                                        .unwrap_or_else(|| "Last observed local activity".to_owned()),
                                                );
                                                if let Some(elapsed) = &row.elapsed {
                                                    ui.label(
                                                        egui::RichText::new(elapsed)
                                                            .size(10.0)
                                                            .color(theme::muted()),
                                                    );
                                                }
                                            });
                                            ui.label(
                                                egui::RichText::new(&row.identity_summary)
                                                    .size(10.0)
                                                    .color(theme::muted()),
                                            );
                                            if let Some(overview) = &row.overview {
                                                if let Some(phase) = overview.session_phase {
                                                    ui.label(
                                                        egui::RichText::new(format!("Session phase · {phase:?}"))
                                                            .size(10.0)
                                                            .color(theme::muted()),
                                                    );
                                                }
                                                if overview.pending_approvals > 0 {
                                                    ui.colored_label(
                                                        theme::warning(),
                                                        format!("{} pending approval{}", overview.pending_approvals, if overview.pending_approvals == 1 { "" } else { "s" }),
                                                    );
                                                }
                                            }
                                            if let Some(summary) = &row.continuation_summary {
                                                ui.label(
                                                    egui::RichText::new(summary)
                                                        .size(10.0)
                                                        .color(theme::info()),
                                                );
                                            }
                                            if let Some(attention) = row.attention {
                                                ui.colored_label(
                                                    theme::warning(),
                                                    match attention {
                                                        local_conversations::SessionAttention::Input => {
                                                            "Human input required"
                                                        }
                                                        local_conversations::SessionAttention::Qa => {
                                                            "Human QA required"
                                                        }
                                                    },
                                                );
                                            }
                                            ui.add_space(4.0);
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(&row.preview)
                                                        .size(11.0)
                                                        .color(theme::info()),
                                                )
                                                .truncate(),
                                            );
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "Next: {}",
                                                    row.next_action
                                                ))
                                                .size(10.0)
                                                .color(theme::muted()),
                                            );
                                        });
                                        ui.vertical(|ui| {
                                            ui.set_width(action_width);
                                            ui.horizontal_wrapped(|ui| {
                                                if let Some(overview) = &row.overview {
                                                    egui::Frame::default()
                                                        .fill(overview_status_surface(overview.status))
                                                        .corner_radius(egui::CornerRadius::same(8))
                                                        .inner_margin(egui::Margin::symmetric(9, 5))
                                                        .show(ui, |ui| {
                                                            ui.label(
                                                                egui::RichText::new(overview.status.label())
                                                                    .size(10.0)
                                                                    .strong()
                                                                    .color(overview_status_color(overview.status)),
                                                            );
                                                        });
                                                } else {
                                                    egui::Frame::default()
                                                        .fill(theme::raised())
                                                        .corner_radius(egui::CornerRadius::same(8))
                                                        .inner_margin(egui::Margin::symmetric(9, 5))
                                                        .show(ui, |ui| {
                                                            ui.label(
                                                                egui::RichText::new(if overview_pending { "SYNCING" } else { "UNKNOWN" })
                                                                    .size(10.0)
                                                                    .strong()
                                                                    .color(theme::muted()),
                                                            );
                                                        });
                                                }
                                                if row.signal != SessionSignal::Idle {
                                                    egui::Frame::default()
                                                        .fill(row.signal.surface())
                                                        .corner_radius(egui::CornerRadius::same(8))
                                                        .inner_margin(egui::Margin::symmetric(9, 5))
                                                        .show(ui, |ui| {
                                                            ui.label(
                                                                egui::RichText::new(format!("Request · {}", row.signal.label()))
                                                                    .size(9.0)
                                                                    .strong()
                                                                    .color(row.signal.color()),
                                                            );
                                                        });
                                                }
                                            });
                                            if active_request_id.is_some()
                                                && ui
                                                    .add_sized([action_width, 28.0], egui::Button::new("Stop generation"))
                                                    .clicked()
                                            {
                                                if let Err(error) = self.request_stop_active_remote_turn() {
                                                    self.status = format!("failed to cancel active response: {error}");
                                                }
                                                ctx.request_repaint();
                                            }
                                            if continuation_active
                                                && ui
                                                    .add_sized([action_width, 28.0], egui::Button::new("Stop continuation"))
                                                    .clicked()
                                            {
                                                self.agent_mcp_flow = None;
                                                self.status = "MCP continuation stopped. Already-dispatched tools retain their audited one-shot outcome.".to_owned();
                                                ctx.request_repaint();
                                            }
                                            if let Some(overview) = &row.overview {
                                                if let (Some(worker_id), Some(goal_id)) =
                                                    (overview.worker_id, overview.goal_id)
                                                    && matches!(
                                                        overview.worker_phase,
                                                        Some(WorkerPhase::Ready | WorkerPhase::Working | WorkerPhase::NeedsInput | WorkerPhase::Blocked)
                                                    )
                                                {
                                                    if ui
                                                        .add_enabled(
                                                            !self.lifecycle_command_pending && self.persist_tx.is_some(),
                                                            egui::Button::new("Stop goal").min_size(egui::vec2(action_width, 28.0)),
                                                        )
                                                        .on_hover_text("Records a durable stop for this worker goal. Use Stop generation to cancel an in-flight model response.")
                                                        .clicked()
                                                    {
                                                        self.transition_worker(worker_id, goal_id, WorkerAction::Stop);
                                                    }
                                                }
                                            }
                                            if row.current {
                                                if ui
                                                    .add_sized([action_width, 28.0], egui::Button::new("Return to chat"))
                                                    .clicked()
                                                {
                                                    set_overview(ctx, false);
                                                    ctx.request_repaint();
                                                }
                                            } else if ui
                                                .add_enabled(
                                                    !self.local_conversation_busy(),
                                                    egui::Button::new("Open").min_size(egui::vec2(action_width, 28.0)),
                                                )
                                                .clicked()
                                            {
                                                self.activate_local_conversation(row.id);
                                                set_overview(ctx, false);
                                                ctx.request_repaint();
                                            }
                                        });
                                    });
                                });
                            ui.horizontal_wrapped(|ui| {
                                use local_conversations::SessionAttention;

                                let mut attention = row.attention;
                                egui::ComboBox::from_id_salt(("session-attention", row.id.to_string()))
                                    .selected_text(match attention {
                                        None => "No human attention label",
                                        Some(SessionAttention::Input) => "Human input required",
                                        Some(SessionAttention::Qa) => "Human QA required",
                                    })
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(&mut attention, None, "No label");
                                        ui.selectable_value(
                                            &mut attention,
                                            Some(SessionAttention::Input),
                                            "Human input required",
                                        );
                                        ui.selectable_value(
                                            &mut attention,
                                            Some(SessionAttention::Qa),
                                            "Human QA required",
                                        );
                                    });
                                if attention != row.attention {
                                    let previous = self.local_conversation_catalog.clone();
                                    match self.local_conversation_catalog.set_attention(row.id, attention) {
                                        Ok(()) => {
                                            if !self.persist_local_conversation_catalog() {
                                                self.local_conversation_catalog = previous;
                                            }
                                        }
                                        Err(error) => self.status = error,
                                    }
                                    ctx.request_repaint();
                                }
                            });
                            ui.add_space(9.0);
                        }
                    });
            });
    }
}

fn metric_card(
    ui: &mut egui::Ui,
    label: &str,
    value: usize,
    detail: &str,
    value_color: egui::Color32,
) {
    egui::Frame::default()
        .fill(theme::surface())
        .stroke(egui::Stroke::new(1.0, theme::border()))
        .corner_radius(egui::CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_width(160.0);
            ui.label(
                egui::RichText::new(label)
                    .size(9.0)
                    .strong()
                    .color(theme::muted()),
            );
            ui.label(
                egui::RichText::new(value.to_string())
                    .size(25.0)
                    .strong()
                    .color(value_color),
            );
            ui.label(egui::RichText::new(detail).size(10.0).color(theme::muted()));
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_delivery_phase_has_an_explicit_session_signal() {
        let cases = [
            (delivery_telemetry::Phase::Durable, SessionSignal::Saved),
            (
                delivery_telemetry::Phase::BridgeQueued,
                SessionSignal::Queued,
            ),
            (
                delivery_telemetry::Phase::WireAttempted,
                SessionSignal::Sending,
            ),
            (
                delivery_telemetry::Phase::Acknowledged,
                SessionSignal::Waiting,
            ),
            (
                delivery_telemetry::Phase::Streaming,
                SessionSignal::Responding,
            ),
            (
                delivery_telemetry::Phase::RetryScheduled,
                SessionSignal::Retrying,
            ),
            (delivery_telemetry::Phase::Complete, SessionSignal::Ready),
            (delivery_telemetry::Phase::Cancelled, SessionSignal::Stopped),
            (delivery_telemetry::Phase::Failed, SessionSignal::Failed),
            (
                delivery_telemetry::Phase::Unconfirmed,
                SessionSignal::Unconfirmed,
            ),
        ];
        for (phase, expected) in cases {
            assert_eq!(SessionSignal::from_phase(phase), expected);
        }
        assert!(SessionSignal::Responding.is_in_flight());
        assert!(SessionSignal::Unconfirmed.needs_attention());
        assert!(SessionSignal::NeedsReview.needs_attention());
        assert!(SessionSignal::Stopping.is_in_flight());
        assert!(!SessionSignal::Stopped.is_in_flight());
        assert_eq!(
            SessionSignal::Stopped.next_action(),
            "Review partial output or send again"
        );
        assert_eq!(
            SessionSignal::RunningTool.next_action(),
            "Wait for tool result"
        );
        assert!(!SessionSignal::Ready.is_in_flight());
    }
}
