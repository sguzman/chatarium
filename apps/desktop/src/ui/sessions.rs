//! Native overview of local conversation sessions and their observed request states.
//! Local attention edits and explicitly requested navigation/cancellation are allowed.
use super::*;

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
            Self::Saved => "Review saved message; no active dispatch",
            Self::Queued => "Wait for dispatch",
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
    last_turn_activity: String,
    last_turn_activity_sort: f64,
    elapsed: Option<String>,
    next_action: &'static str,
    accent: egui::Color32,
    signal: SessionSignal,
    attention: Option<local_conversations::SessionAttention>,
    current: bool,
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

// An older completed request must not mask a newer locally saved turn.
// Current active/pending requests take precedence while they are observed.
fn matches_current_request(
    attempt_id: &str,
    live_request_id: Option<&str>,
    durable_phase: Option<delivery_telemetry::Phase>,
    durable_request_id: Option<&str>,
) -> bool {
    if let Some(live) = live_request_id {
        return attempt_id == live;
    }
    durable_phase.is_none() || durable_request_id == Some(attempt_id)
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
        let qa_trace = std::env::var_os("CHATARIUM_QA_SESSION_TRACE").is_some();
        let entries = self.local_conversation_catalog.entries();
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
                    let new_session = ui.add_enabled(
                        !self.local_conversation_busy(),
                        egui::Button::new(egui::RichText::new("+  New session").strong())
                            .min_size(egui::vec2(142.0, 36.0)),
                    );
                    if qa_trace {
                        trace_overview_bounds(ui, "new-session", new_session.rect);
                    }
                    if new_session.clicked() {
                        create_session_requested = true;
                    }
                });
                ui.add_space(9.0);
                ui.horizontal(|ui| {
                    let width = (ui.available_width() - 58.0).max(100.0);
                    let search = ui.add_sized(
                        [width, 34.0],
                        egui::TextEdit::singleline(&mut query)
                            .id(search_id)
                            .hint_text("Search session titles and local messages…"),
                    );
                    if qa_trace {
                        let center = search.rect.center() * ui.ctx().pixels_per_point();
                        eprintln!("CHATARIUM_QA_OVERVIEW_SEARCH {:.0} {:.0}", center.x, center.y);
                    }
                    if !query.is_empty() && ui.button("Clear").clicked() {
                        query.clear();
                    }
                });
                ui.label(
                    egui::RichText::new(
                        "Search covers local titles and transcript text. Turn activity includes owned request observations, not all journal events; token budget is unavailable.",
                    )
                    .size(10.0)
                    .color(theme::muted()),
                );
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
        let join_started = qa_trace.then(std::time::Instant::now);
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
                let last_turn_activity_ms = native_search_index.last_turn_activity_ms(entry.id);
                let last_turn_activity = last_turn_activity_ms
                    .and_then(|ms| timestamp_display::utc_minute(ms as f64 / 1000.0))
                    .unwrap_or_else(|| "Unavailable".to_owned());
                let last_turn_activity_sort =
                    last_turn_activity_ms.unwrap_or(entry.updated_at_unix_ms) as f64;
                let conversation_id = entry.id.to_string();
                let durable_phase = native_search_index.durable_turn_phase(entry.id);
                let durable_request_id = native_search_index.durable_turn_request_id(entry.id);
                let live_request_id = self
                    .active_remote_turn
                    .as_ref()
                    .filter(|turn| turn.conversation_id == entry.id)
                    .map(|turn| turn.request_id.as_str())
                    .or_else(|| {
                        self.pending_remote_turn
                            .as_ref()
                            .filter(|turn| turn.conversation_id == entry.id)
                            .map(|turn| turn.request_id.as_str())
                    });
                let latest = self
                    .delivery
                    .for_conversation(&conversation_id)
                    .last()
                    .filter(|attempt| {
                        matches_current_request(
                            &attempt.request_id,
                            live_request_id,
                            durable_phase,
                            durable_request_id,
                        )
                    });
                let mut signal = self.signal_for_session(entry.id, latest);
                if signal == SessionSignal::Idle {
                    if let Some(phase) = durable_phase {
                        signal = SessionSignal::from_phase(phase);
                    }
                }
                let elapsed = latest
                    .filter(|attempt| attempt.phase != delivery_telemetry::Phase::Durable)
                    .map(|attempt| {
                        if signal.is_in_flight() {
                            format!("{:.1}s elapsed", attempt.seconds())
                        } else {
                            format!("{:.1}s total", attempt.seconds())
                        }
                    });
                let current = self.selected_historical_conversation.is_none()
                    && self.selected_remote_catalog_id.is_none()
                    && self.local_conversation_id == entry.id;
                let project_path = entry.project_directory.clone();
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
                let rgb = entry.accent_rgb();
                Some(SessionRow {
                    id: entry.id,
                    title: native_row.title.clone(),
                    project,
                    project_path,
                    preview,
                    message_count: native_row.summary.message_count,
                    authored_words: native_row.summary.authored_words,
                    last_message,
                    last_turn_activity,
                    last_turn_activity_sort,
                    elapsed,
                    next_action: signal.next_action(),
                    accent: egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2]),
                    signal,
                    attention: self.local_conversation_catalog.attention(entry.id),
                    current,
                })
            })
            .collect::<Vec<_>>();
        rows.sort_by(|left, right| {
            right
                .last_turn_activity_sort
                .total_cmp(&left.last_turn_activity_sort)
        });

        let in_flight = rows.iter().filter(|row| row.signal.is_in_flight()).count();
        let attention = rows
            .iter()
            .filter(|row| row.signal.needs_attention() || row.attention.is_some())
            .count();
        let ready = rows
            .iter()
            .filter(|row| row.signal == SessionSignal::Ready)
            .count();

        if let Some(started) = join_started {
            eprintln!(
                "CHATARIUM_QA_OVERVIEW_JOIN rows={} micros={}",
                rows.len(),
                started.elapsed().as_micros()
            );
        }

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
                        let metrics = [
                            (
                                "LOCAL SESSIONS",
                                rows.len(),
                                "Matching unarchived chats",
                                theme::text(),
                            ),
                            (
                                "IN FLIGHT",
                                in_flight,
                                "Queued, generating or running tools",
                                theme::success(),
                            ),
                            (
                                "READY",
                                ready,
                                "Completed · awaiting input",
                                theme::info(),
                            ),
                            (
                                "NEEDS ATTENTION",
                                attention,
                                "Review or resolve",
                                if attention == 0 {
                                    theme::muted()
                                } else {
                                    theme::warning()
                                },
                            ),
                        ];
                        let columns = if ui.available_width() >= 920.0 {
                            4
                        } else if ui.available_width() >= 360.0 {
                            2
                        } else {
                            1
                        };
                        for chunk in metrics.chunks(columns) {
                            ui.columns(columns, |uis| {
                                for (column, (label, value, detail, color)) in
                                    uis.iter_mut().zip(chunk.iter().copied())
                                {
                                    metric_card(column, label, value, detail, color, qa_trace);
                                }
                            });
                            ui.add_space(6.0);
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
                                    ui.vertical(|ui| {
                                        ui.vertical(|ui| {
                                            ui.horizontal_wrapped(|ui| {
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
                                                        "Turn activity {}",
                                                        row.last_turn_activity
                                                    ))
                                                    .size(10.0)
                                                    .color(theme::muted()),
                                                );
                                                if let Some(elapsed) = &row.elapsed {
                                                    ui.label(
                                                        egui::RichText::new(elapsed)
                                                            .size(10.0)
                                                            .color(theme::muted()),
                                                    );
                                                }
                                            });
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
                                        let actions = ui.horizontal_wrapped(|ui| {
                                                egui::Frame::default()
                                                    .fill(row.signal.surface())
                                                    .corner_radius(egui::CornerRadius::same(8))
                                                    .inner_margin(egui::Margin::symmetric(10, 6))
                                                    .show(ui, |ui| {
                                                        ui.label(
                                                            egui::RichText::new(row.signal.label())
                                                                .size(10.0)
                                                                .strong()
                                                                .color(row.signal.color()),
                                                        );
                                                    });
                                                if active_request_id.is_some() {
                                                    if ui.button("Stop generation").clicked() {
                                                        if let Err(error) =
                                                            self.request_stop_active_remote_turn()
                                                        {
                                                            self.status = format!(
                                                                "failed to cancel active response: {error}"
                                                            );
                                                        }
                                                        ctx.request_repaint();
                                                    }
                                                } else if continuation_active {
                                                    if ui.button("Stop continuation").clicked() {
                                                        self.agent_mcp_flow = None;
                                                        self.status = "MCP continuation stopped. Already-dispatched tools retain their audited one-shot outcome.".to_owned();
                                                        ctx.request_repaint();
                                                    }
                                                } else if row.current {
                                                    if ui.button("Return to chat").clicked() {
                                                        set_overview(ctx, false);
                                                        ctx.request_repaint();
                                                    }
                                                } else if ui
                                                    .add_enabled(
                                                        !self.local_conversation_busy(),
                                                        egui::Button::new("Open"),
                                                    )
                                                    .clicked()
                                                {
                                                    self.activate_local_conversation(row.id);
                                                    set_overview(ctx, false);
                                                    ctx.request_repaint();
                                                }
                                        });
                                        if qa_trace {
                                            trace_overview_bounds(ui, &format!("actions-{}", row.id), actions.response.rect);
                                        }
                                    });
                                });
                            ui.horizontal_wrapped(|ui| {
                                use local_conversations::SessionAttention;

                                let mut attention = row.attention;
                                let combo = egui::ComboBox::from_id_salt(("session-attention", row.id.to_string()))
                                    .selected_text(match attention {
                                        None => "No human attention label",
                                        Some(SessionAttention::Input) => "Human input required",
                                        Some(SessionAttention::Qa) => "Human QA required",
                                    })
                                    .show_ui(ui, |ui| {
                                        let clear = ui.selectable_value(&mut attention, None, "No label");
                                        let input = ui.selectable_value(
                                            &mut attention,
                                            Some(SessionAttention::Input),
                                            "Human input required",
                                        );
                                        let qa = ui.selectable_value(
                                            &mut attention,
                                            Some(SessionAttention::Qa),
                                            "Human QA required",
                                        );
                                        if qa_trace {
                                            trace_attention_widget(ui, &clear, "clear", row);
                                            trace_attention_widget(ui, &input, "input", row);
                                            trace_attention_widget(ui, &qa, "qa", row);
                                        }
                                    });
                                if qa_trace {
                                    trace_attention_widget(ui, &combo.response, "combo", row);
                                }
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

// Geometry-only instrumentation for the isolated native GUI smoke test.
// It does not change state, invoke commands, or expose transcript content.
fn trace_attention_widget(ui: &egui::Ui, response: &egui::Response, kind: &str, row: &SessionRow) {
    if ui.is_rect_visible(response.rect) {
        let center = response.rect.center() * ui.ctx().pixels_per_point();
        eprintln!(
            "CHATARIUM_QA_ATTENTION {} {:?} {} {:.0} {:.0}",
            row.id, row.attention, kind, center.x, center.y
        );
    }
}

fn trace_overview_bounds(ui: &egui::Ui, kind: &str, rect: egui::Rect) {
    let scale = ui.ctx().pixels_per_point();
    eprintln!(
        "CHATARIUM_QA_OVERVIEW_BOUNDS {} {:.1} {:.1} {:.1} {:.1}",
        kind.replace(' ', "_"),
        rect.min.x * scale,
        rect.max.x * scale,
        ui.clip_rect().min.x * scale,
        ui.clip_rect().max.x * scale
    );
}

fn metric_card(
    ui: &mut egui::Ui,
    label: &str,
    value: usize,
    detail: &str,
    value_color: egui::Color32,
    qa_trace: bool,
) {
    let frame = egui::Frame::default()
        .fill(theme::surface())
        .stroke(egui::Stroke::new(1.0, theme::border()))
        .corner_radius(egui::CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_width((ui.available_width() - 2.0).max(1.0));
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
    if qa_trace {
        trace_overview_bounds(ui, label, frame.response.rect);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_telemetry_cannot_mask_newer_saved_or_dispatched_turn() {
        use delivery_telemetry::Phase;

        assert!(!matches_current_request(
            "old",
            None,
            Some(Phase::Durable),
            None
        ));
        assert!(!matches_current_request(
            "old",
            None,
            Some(Phase::Unconfirmed),
            Some("new")
        ));
        assert!(matches_current_request(
            "new",
            None,
            Some(Phase::Complete),
            Some("new")
        ));
        assert!(matches_current_request(
            "live",
            Some("live"),
            Some(Phase::Durable),
            None
        ));
        assert!(!matches_current_request(
            "old",
            Some("live"),
            Some(Phase::Complete),
            Some("old")
        ));
        assert_ne!(
            SessionSignal::Saved.next_action(),
            SessionSignal::Queued.next_action()
        );
    }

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
