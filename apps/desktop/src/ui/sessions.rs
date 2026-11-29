//! Native overview of local conversation sessions and their observed request states.
//! This page is read-only apart from explicitly opening or creating a session.
use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SessionSignal {
    Idle,
    Saved,
    Queued,
    Sending,
    Waiting,
    Responding,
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
            Self::Retrying => "Retry scheduled",
            Self::Ready => "Ready",
            Self::Stopping => "Stopping",
            Self::Stopped => "Stopped locally",
            Self::NeedsReview => "Tool review",
            Self::Failed => "Failed",
            Self::Unconfirmed => "Outcome unknown",
        }
    }

    const fn is_in_flight(self) -> bool {
        matches!(
            self,
            Self::Queued
                | Self::Sending
                | Self::Waiting
                | Self::Responding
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
            Self::Responding | Self::Ready => theme::success(),
            Self::Stopped => theme::muted(),
            Self::Failed | Self::Unconfirmed => theme::danger(),
        }
    }

    fn surface(self) -> egui::Color32 {
        match self {
            Self::Idle | Self::Ready | Self::Stopped => theme::raised(),
            Self::Saved | Self::Queued | Self::Waiting => theme::info_surface(),
            Self::Sending | Self::Retrying | Self::Stopping | Self::NeedsReview => theme::warning_surface(),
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
    updated: String,
    accent: egui::Color32,
    signal: SessionSignal,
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

impl ChatariumApp {
    fn signal_for_session(
        &self,
        conversation_id: LocalConversationId,
        latest: Option<&delivery_telemetry::Attempt>,
    ) -> SessionSignal {
        if self
            .agent_mcp_flow
            .as_ref()
            .is_some_and(|flow| flow.conversation_id == conversation_id)
        {
            return SessionSignal::NeedsReview;
        }
        if self
            .pending_remote_turn
            .as_ref()
            .is_some_and(|turn| turn.conversation_id == conversation_id)
        {
            return SessionSignal::Queued;
        }
        if let Some(turn) = self
            .active_remote_turn
            .as_ref()
            .filter(|turn| turn.conversation_id == conversation_id)
        {
            if turn.cancel_requested {
                return SessionSignal::Stopping;
            }
            return if turn.retry_at.is_some() {
                SessionSignal::Retrying
            } else if turn.observed_output {
                SessionSignal::Responding
            } else {
                SessionSignal::Waiting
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
        let rows = self
            .local_conversation_catalog
            .entries()
            .into_iter()
            .filter(|entry| !entry.archived)
            .map(|entry| {
                let messages = native_search_index.messages(entry.id);
                let title = entry
                    .title
                    .clone()
                    .filter(|title| !title.trim().is_empty())
                    .unwrap_or_else(|| derived_conversation_title(messages));
                let conversation_id = entry.id.to_string();
                let latest = self.delivery.for_conversation(&conversation_id).last();
                let signal = self.signal_for_session(entry.id, latest);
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
                let updated =
                    timestamp_display::utc_minute(entry.updated_at_unix_ms as f64 / 1000.0)
                        .unwrap_or_else(|| "Time unavailable".to_owned());
                let rgb = entry.accent_rgb();
                SessionRow {
                    id: entry.id,
                    title,
                    project,
                    project_path,
                    preview,
                    message_count: messages.len(),
                    updated,
                    accent: egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2]),
                    signal,
                    current,
                }
            })
            .collect::<Vec<_>>();

        let in_flight = rows.iter().filter(|row| row.signal.is_in_flight()).count();
        let attention = rows
            .iter()
            .filter(|row| row.signal.needs_attention())
            .count();
        let ready = rows
            .iter()
            .filter(|row| row.signal == SessionSignal::Ready)
            .count();

        egui::CentralPanel::default()
            .frame(
                egui::Frame::default()
                    .fill(theme::canvas())
                    .inner_margin(egui::Margin::symmetric(28, 24)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(
                                    egui::RichText::new("Workspace overview")
                                        .size(27.0)
                                        .strong()
                                        .color(theme::text()),
                                );
                                ui.label(
                                    egui::RichText::new(
                                        "Independent local sessions · durable on this device",
                                    )
                                    .size(12.0)
                                    .color(theme::muted()),
                                );
                            });
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                egui::RichText::new("+  New session").strong(),
                                            )
                                            .min_size(egui::vec2(142.0, 38.0)),
                                        )
                                        .clicked()
                                    {
                                        let before = self.local_conversation_id;
                                        self.create_local_conversation();
                                        if self.local_conversation_id != before {
                                            set_overview(ctx, false);
                                            ctx.request_repaint();
                                        }
                                    }
                                },
                            );
                        });

                        ui.add_space(8.0);
                        ui.label(
                            egui::RichText::new(
                                "Live status reflects observed delivery events. Remote inference is serialized; multiple local sessions do not imply parallel model requests.",
                            )
                            .size(11.0)
                            .color(theme::muted()),
                        );
                        ui.add_space(22.0);

                        ui.horizontal_wrapped(|ui| {
                            metric_card(
                                ui,
                                "LOCAL SESSIONS",
                                rows.len(),
                                "Unarchived conversations",
                                theme::text(),
                            );
                            metric_card(
                                ui,
                                "IN FLIGHT",
                                in_flight,
                                "Queued or generating",
                                theme::success(),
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

                        ui.add_space(24.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new("Sessions")
                                    .size(17.0)
                                    .strong()
                                    .color(theme::text()),
                            );
                            ui.label(
                                egui::RichText::new(format!(
                                    "{} ready",
                                    ready
                                ))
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
                                            egui::RichText::new("No sessions yet")
                                                .size(18.0)
                                                .strong()
                                                .color(theme::text()),
                                        );
                                        ui.label(
                                            egui::RichText::new(
                                                "Create a local session to start a project or conversation.",
                                            )
                                            .color(theme::muted()),
                                        );
                                    });
                                });
                        }

                        for row in &rows {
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
                                        ui.vertical(|ui| {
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
                                                    egui::RichText::new(format!("Updated {}", row.updated))
                                                        .size(10.0)
                                                        .color(theme::muted()),
                                                );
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
                                        });
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if row.current {
                                                    ui.label(
                                                        egui::RichText::new("OPEN")
                                                            .size(10.0)
                                                            .strong()
                                                            .color(theme::accent_bright()),
                                                    );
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
                                            },
                                        );
                                    });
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
            ui.set_min_width(175.0);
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
        assert!(!SessionSignal::Ready.is_in_flight());
    }
}
