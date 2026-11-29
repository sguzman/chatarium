//! Read-only, restart-replayable project/session overview projection.
//!
//! All audit replay and cross-domain joins execute on the persistence worker.
//! The UI receives a snapshot; it never invents session or worker state.

use super::{
    ChatContainerId, ContinuationLease, ContinuationLeaseId, EventEnvelope, LocalConversationId,
    RouteClass, RouteEndpointId, RouteGateState, RouteId, RoutePolicy, RouteRequest,
    SessionEndpointBinding, SessionId, SessionLifecyclePhase, WorkerAction, WorkerGoalId, WorkerId,
    WorkerPhase, WorkerSessionBinding, record_chat_container_created,
    record_continuation_lease_created, record_local_conversation_chat_container_bound,
    record_local_conversation_worker_bound, record_local_session_registered, record_route_proposed,
    record_session_endpoint_bound, record_worker_goal_assigned, record_worker_session_bound,
    record_worker_transition, replay_continuation_audit, replay_local_conversation_topologies,
    replay_local_conversation_worker_bindings, replay_routing_audit, replay_session_audit,
    replay_supervision_audit, replay_worker_audit,
};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SessionOverviewStatus {
    Idle,
    Running,
    Waiting,
    Ready,
    NeedsInput,
    NeedsQa,
    Blocked,
    Completed,
    Stopped,
    Error,
    Aging,
    Saturated,
    Retired,
}

impl SessionOverviewStatus {
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Idle => "IDLE",
            Self::Running => "RUNNING",
            Self::Waiting => "WAITING",
            Self::Ready => "READY",
            Self::NeedsInput => "INPUT",
            Self::NeedsQa => "QA",
            Self::Blocked => "BLOCKED",
            Self::Completed => "COMPLETED",
            Self::Stopped => "STOPPED",
            Self::Error => "ERROR",
            Self::Aging => "AGING",
            Self::Saturated => "SATURATED",
            Self::Retired => "RETIRED",
        }
    }

    pub(crate) const fn next_action(self) -> &'static str {
        match self {
            Self::Idle => "Open chat",
            Self::Running => "Monitor",
            Self::Waiting => "Start manually",
            Self::Ready => "Write next message",
            Self::NeedsInput => "Provide input",
            Self::NeedsQa => "Review approval",
            Self::Blocked => "Resolve blocker",
            Self::Completed => "Review result",
            Self::Stopped => "Review stopped worker",
            Self::Error => "Inspect failure",
            Self::Aging => "Review session age",
            Self::Saturated => "Review rollover",
            Self::Retired => "Inspect retired session",
        }
    }

    pub(crate) const fn needs_attention(self) -> bool {
        matches!(
            self,
            Self::NeedsInput | Self::NeedsQa | Self::Blocked | Self::Error | Self::Saturated
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SessionOverviewRow {
    pub(crate) conversation_id: LocalConversationId,
    pub(crate) title: String,
    pub(crate) project_directory: Option<String>,
    pub(crate) archived: bool,
    pub(crate) container_id: Option<ChatContainerId>,
    pub(crate) session_id: Option<SessionId>,
    pub(crate) session_phase: Option<SessionLifecyclePhase>,
    pub(crate) session_count: usize,
    pub(crate) worker_id: Option<WorkerId>,
    pub(crate) goal_id: Option<WorkerGoalId>,
    pub(crate) worker_phase: Option<WorkerPhase>,
    pub(crate) controller_session_id: Option<SessionId>,
    pub(crate) supervised_worker_count: usize,
    pub(crate) pending_approvals: usize,
    pub(crate) continuation_allowance: Option<u32>,
    pub(crate) continuation_remaining: Option<u32>,
    pub(crate) continuation_issued: Option<u32>,
    pub(crate) continuation_consumed: Option<u32>,
    pub(crate) status: SessionOverviewStatus,
    pub(crate) running_since_unix_ms: Option<u64>,
    pub(crate) last_activity_unix_ms: Option<u64>,
    pub(crate) last_activity_sequence: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SessionOverviewProjection {
    pub(crate) watermark: Option<u64>,
    pub(crate) rows: Vec<SessionOverviewRow>,
    pub(crate) pending_approvals_total: usize,
    pub(crate) unattributed_pending_approvals: usize,
}

#[allow(clippy::too_many_lines)] // Keep this deterministic journal-to-row projection as one reviewable boundary.
pub(crate) fn project(
    events: &[EventEnvelope],
    catalog: &crate::local_conversations::LocalConversationCatalog,
) -> Result<SessionOverviewProjection, String> {
    let topologies = replay_local_conversation_topologies(events)?;
    let worker_bindings = replay_local_conversation_worker_bindings(events)?;
    let worker_records = replay_worker_audit(events)?;
    let session_records = replay_session_audit(events)?;
    let supervision = replay_supervision_audit(events)?;
    let routes = replay_routing_audit(events)?;
    let leases = replay_continuation_audit(events)?;

    let event_times = events
        .iter()
        .map(|event| (event.sequence, event.at_unix_ms))
        .collect::<BTreeMap<_, _>>();

    let topology_by_conversation = topologies
        .iter()
        .map(|record| (record.conversation_id, record))
        .collect::<BTreeMap<_, _>>();
    let worker_binding_by_conversation = worker_bindings
        .iter()
        .map(|record| (record.conversation_id, record.worker_id))
        .collect::<BTreeMap<_, _>>();
    let worker_by_id = worker_records
        .iter()
        .map(|record| (record.worker_id, record))
        .collect::<BTreeMap<_, _>>();
    let session_by_endpoint = session_records
        .iter()
        .filter_map(|record| {
            record
                .endpoint_binding
                .as_ref()
                .map(|binding| (binding.endpoint_id(), binding.session_id()))
        })
        .collect::<BTreeMap<_, _>>();
    let conversation_by_session = topologies
        .iter()
        .map(|record| (record.current_session_id, record.conversation_id))
        .collect::<BTreeMap<_, _>>();

    let mut controller_by_worker_session = BTreeMap::new();
    let mut supervised_worker_count = BTreeMap::<SessionId, usize>::new();
    for record in &supervision.bindings {
        let controller = record.binding.controller_session_id();
        let worker = record.binding.worker_session_id();
        controller_by_worker_session.insert(worker, controller);
        *supervised_worker_count.entry(controller).or_default() += 1;
    }

    // A pending approval is the concrete human-review/QA signal. Attribute it
    // to the originating local session; do not infer QA from generic blockage.
    let pending_approvals_total = routes
        .iter()
        .filter(|route| matches!(&route.gate_state, RouteGateState::PendingApproval))
        .count();
    let mut pending_approvals = BTreeMap::<LocalConversationId, usize>::new();
    let mut approval_last_sequence = BTreeMap::<LocalConversationId, u64>::new();
    for route in &routes {
        if !matches!(&route.gate_state, RouteGateState::PendingApproval) {
            continue;
        }
        let Some(session_id) = session_by_endpoint.get(&route.request.source) else {
            continue;
        };
        let Some(conversation_id) = conversation_by_session.get(session_id) else {
            continue;
        };
        *pending_approvals.entry(*conversation_id).or_default() += 1;
        approval_last_sequence
            .entry(*conversation_id)
            .and_modify(|sequence| *sequence = (*sequence).max(route.last_sequence))
            .or_insert(route.last_sequence);
    }
    let attributed_approvals = pending_approvals.values().sum::<usize>();

    // The latest StartOrResume event begins the current Working interval.
    // ReportProgress does not reset elapsed time.
    let mut running_since = BTreeMap::<WorkerId, u64>::new();
    for event in events {
        if let Some(transition) =
            chatarium_store::worker_audit::decode_worker_transition_event(event)?
            && transition.action == WorkerAction::StartOrResume
        {
            running_since.insert(transition.worker_id, event.at_unix_ms);
        }
    }

    // Only expose the lease attached to the worker's current goal. A lease
    // from an earlier goal is historical, not current continuation budget.
    let mut continuation_budget =
        BTreeMap::<(WorkerId, WorkerGoalId), (u64, u32, u32, u32, u32)>::new();
    for lease in &leases {
        let key = (lease.worker_id, lease.goal_id);
        let value = (
            lease.created_sequence,
            lease.allowance,
            lease.remaining,
            lease.issued,
            lease.consumed,
        );
        continuation_budget
            .entry(key)
            .and_modify(|current| {
                if value.0 > current.0 {
                    *current = value;
                }
            })
            .or_insert(value);
    }

    let mut rows = Vec::new();
    for entry in catalog.entries() {
        let topology = topology_by_conversation.get(&entry.id).copied();
        let worker_id = worker_binding_by_conversation.get(&entry.id).copied();
        let worker = worker_id.and_then(|id| worker_by_id.get(&id).copied());
        let worker_phase = worker
            .map(|record| record.lifecycle.phase())
            .or_else(|| worker_id.map(|_| WorkerPhase::Unassigned));
        let goal_id = worker.and_then(|record| record.lifecycle.goal_id());
        let session_id = topology.map(|record| record.current_session_id);
        let session_phase = topology.map(|record| record.current_session_phase);
        let approvals = pending_approvals
            .get(&entry.id)
            .copied()
            .unwrap_or_default();

        let status = match worker_phase {
            Some(WorkerPhase::Failed) => SessionOverviewStatus::Error,
            Some(WorkerPhase::Stopped) => SessionOverviewStatus::Stopped,
            Some(WorkerPhase::Blocked) => SessionOverviewStatus::Blocked,
            Some(WorkerPhase::NeedsInput) => SessionOverviewStatus::NeedsInput,
            Some(WorkerPhase::Completed) => SessionOverviewStatus::Completed,
            Some(WorkerPhase::Working) | None if approvals > 0 => {
                SessionOverviewStatus::NeedsQa
            }
            Some(WorkerPhase::Working) => SessionOverviewStatus::Running,
            Some(WorkerPhase::Ready | WorkerPhase::Unassigned) if approvals > 0 => {
                SessionOverviewStatus::NeedsQa
            }
            Some(WorkerPhase::Ready | WorkerPhase::Unassigned)
                if session_phase == Some(SessionLifecyclePhase::Saturated) =>
            {
                SessionOverviewStatus::Saturated
            }
            Some(WorkerPhase::Ready | WorkerPhase::Unassigned)
                if session_phase == Some(SessionLifecyclePhase::Retired) =>
            {
                SessionOverviewStatus::Retired
            }
            Some(WorkerPhase::Ready | WorkerPhase::Unassigned)
                if session_phase == Some(SessionLifecyclePhase::Aging) =>
            {
                SessionOverviewStatus::Aging
            }
            Some(WorkerPhase::Ready | WorkerPhase::Unassigned) => SessionOverviewStatus::Waiting,
            None if session_phase == Some(SessionLifecyclePhase::Saturated) => {
                SessionOverviewStatus::Saturated
            }
            None if session_phase == Some(SessionLifecyclePhase::Retired) => {
                SessionOverviewStatus::Retired
            }
            None if session_phase == Some(SessionLifecyclePhase::Aging) => {
                SessionOverviewStatus::Aging
            }
            None if session_phase == Some(SessionLifecyclePhase::Healthy) => {
                SessionOverviewStatus::Ready
            }
            None => SessionOverviewStatus::Idle,
        };

        let mut last_sequence = topology.map(|record| record.container_last_sequence);
        if let Some(worker) = worker {
            last_sequence = Some(last_sequence.unwrap_or_default().max(worker.last_sequence));
        }
        if let Some(session_id) = session_id
            && let Some(session) = session_records
                .iter()
                .find(|record| record.session_id == session_id)
        {
            last_sequence = Some(last_sequence.unwrap_or_default().max(session.last_sequence));
        }
        if let Some(sequence) = approval_last_sequence.get(&entry.id) {
            last_sequence = Some(last_sequence.unwrap_or_default().max(*sequence));
        }
        let last_activity_unix_ms =
            last_sequence.and_then(|sequence| event_times.get(&sequence).copied());

        let title = entry
            .title
            .clone()
            .filter(|title| !title.trim().is_empty())
            .unwrap_or_else(|| {
                entry
                    .project_directory
                    .as_deref()
                    .and_then(|directory| std::path::Path::new(directory).file_name())
                    .map(|name| name.to_string_lossy().into_owned())
                    .filter(|name| !name.is_empty())
                    .unwrap_or_else(|| {
                        let short_id = entry.id.to_string().chars().take(8).collect::<String>();
                        format!("Chat {short_id}")
                    })
            });

        let budget = worker_id
            .zip(goal_id)
            .and_then(|key| continuation_budget.get(&key).copied());
        rows.push(SessionOverviewRow {
            conversation_id: entry.id,
            title,
            project_directory: entry.project_directory,
            archived: entry.archived,
            container_id: topology.map(|record| record.container_id),
            session_id,
            session_phase,
            session_count: topology.map_or(0, |record| record.session_count),
            worker_id,
            goal_id,
            worker_phase,
            controller_session_id: session_id
                .and_then(|id| controller_by_worker_session.get(&id).copied()),
            supervised_worker_count: session_id
                .and_then(|id| supervised_worker_count.get(&id).copied())
                .unwrap_or_default(),
            pending_approvals: approvals,
            continuation_allowance: budget.map(|(_, allowance, _, _, _)| allowance),
            continuation_remaining: budget.map(|(_, _, remaining, _, _)| remaining),
            continuation_issued: budget.map(|(_, _, _, issued, _)| issued),
            continuation_consumed: budget.map(|(_, _, _, _, consumed)| consumed),
            status,
            running_since_unix_ms: if worker_phase == Some(WorkerPhase::Working) {
                worker_id.and_then(|id| running_since.get(&id).copied())
            } else {
                None
            },
            last_activity_unix_ms,
            last_activity_sequence: last_sequence,
        });
    }

    rows.sort_by(|left, right| {
        right
            .last_activity_unix_ms
            .cmp(&left.last_activity_unix_ms)
            .then_with(|| left.title.cmp(&right.title))
            .then_with(|| {
                left.conversation_id
                    .to_string()
                    .cmp(&right.conversation_id.to_string())
            })
    });

    Ok(SessionOverviewProjection {
        watermark: events.last().map(|event| event.sequence),
        rows,
        pending_approvals_total,
        unattributed_pending_approvals: pending_approvals_total
            .saturating_sub(attributed_approvals),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chatarium_store::MemoryEventStore;

    #[test]
    fn projects_real_session_worker_budget_and_approval_state() {
        let mut store = MemoryEventStore::default();
        let conversation = LocalConversationId::new();
        let session = SessionId::new(11);
        let endpoint = RouteEndpointId::new(21);
        let container = ChatContainerId::new(31);
        let worker = WorkerId::new(41);
        let goal = WorkerGoalId::new(51);
        let lease_id = ContinuationLeaseId::new(61);

        record_local_session_registered(&mut store, session).unwrap();
        record_session_endpoint_bound(&mut store, SessionEndpointBinding::new(session, endpoint))
            .unwrap();
        record_chat_container_created(&mut store, container, session).unwrap();
        record_local_conversation_chat_container_bound(&mut store, conversation, container)
            .unwrap();
        record_local_conversation_worker_bound(&mut store, conversation, worker).unwrap();
        record_worker_session_bound(&mut store, WorkerSessionBinding::new(worker, session))
            .unwrap();
        record_worker_goal_assigned(&mut store, worker, goal).unwrap();
        record_worker_transition(&mut store, worker, goal, WorkerAction::StartOrResume).unwrap();
        record_continuation_lease_created(
            &mut store,
            &ContinuationLease::new(lease_id, worker, goal, 4),
        )
        .unwrap();
        record_route_proposed(
            &mut store,
            RouteRequest {
                id: RouteId::new(71),
                source: endpoint,
                destination: RouteEndpointId::new(81),
                class: RouteClass::ToolCall,
            },
            RoutePolicy::RequireApproval,
        )
        .unwrap();

        let mut catalog = crate::local_conversations::LocalConversationCatalog::default();
        catalog.create(conversation, 1);
        catalog
            .rename(conversation, Some("Session alpha".to_owned()), 2)
            .unwrap();

        let projection = project(store.events(), &catalog).unwrap();
        let row = projection.rows.first().unwrap();
        assert_eq!(row.title, "Session alpha");
        assert_eq!(row.session_id, Some(session));
        assert_eq!(row.container_id, Some(container));
        assert_eq!(row.session_count, 1);
        assert_eq!(row.worker_id, Some(worker));
        assert_eq!(row.goal_id, Some(goal));
        assert_eq!(row.worker_phase, Some(WorkerPhase::Working));
        assert_eq!(row.status, SessionOverviewStatus::NeedsQa);
        assert_eq!(row.pending_approvals, 1);
        assert_eq!(row.continuation_allowance, Some(4));
        assert_eq!(row.continuation_remaining, Some(4));
        assert_eq!(row.continuation_issued, Some(0));
        assert_eq!(row.continuation_consumed, Some(0));
        assert!(row.running_since_unix_ms.is_some());
        assert!(row.last_activity_unix_ms.is_some());
        assert_eq!(projection.pending_approvals_total, 1);
        assert_eq!(projection.unattributed_pending_approvals, 0);
    }

    #[test]
    fn healthy_session_without_worker_is_ready_for_the_next_message() {
        let mut store = MemoryEventStore::default();
        let conversation = LocalConversationId::new();
        let session = SessionId::new(91);
        let container = ChatContainerId::new(92);

        record_local_session_registered(&mut store, session).unwrap();
        record_chat_container_created(&mut store, container, session).unwrap();
        record_local_conversation_chat_container_bound(&mut store, conversation, container)
            .unwrap();

        let mut catalog = crate::local_conversations::LocalConversationCatalog::default();
        catalog.create(conversation, 1);

        let projection = project(store.events(), &catalog).unwrap();
        let row = projection.rows.first().unwrap();
        assert_eq!(row.session_phase, Some(SessionLifecyclePhase::Healthy));
        assert_eq!(row.status, SessionOverviewStatus::Ready);
        assert_eq!(row.status.next_action(), "Write next message");
        assert_eq!(row.worker_id, None);
        assert_eq!(row.goal_id, None);
    }

    #[test]
    fn unbound_local_chats_are_not_given_fake_session_or_worker_ids() {
        let mut catalog = crate::local_conversations::LocalConversationCatalog::default();
        let conversation = LocalConversationId::new();
        catalog.create(conversation, 1);

        let projection = project(&[], &catalog).unwrap();
        let row = projection.rows.first().unwrap();
        assert_eq!(row.session_id, None);
        assert_eq!(row.container_id, None);
        assert_eq!(row.worker_id, None);
        assert_eq!(row.status, SessionOverviewStatus::Idle);
        assert_eq!(row.continuation_remaining, None);
        assert_eq!(projection.pending_approvals_total, 0);
    }
}
