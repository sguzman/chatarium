# Native campaigns and desktop redesign

Decision: 2026-11-28. Resume local-first Chatarium as the primary agent workstation. This is an explicit scope extension to the earlier workstation roadmap. Preserve the paused website transport/mirroring track. Do not use alternate clients, credentials, routes or accounts to bypass restrictions. Authenticated testing and execution are blocked until legitimate access is restored and the integration's current eligibility and limits are verified.

## Product acceptance

The desktop should support a visually coherent multi-project workflow with persistent sessions, explicit user-controlled execution, direct status signals and local context succession. Do not claim ordinary hosted-chat history parity. Inference currently uses local input composition; context exhaustion is not necessarily a hosted conversation-length event.

| Phase | Deliverable | Acceptance |
| --- | --- | --- |
| C0 | Scope correction and architecture inventory | Remove marker parser and marker instructions; retain existing typed lifecycle and observation primitives; no automatic continuation |
| C1 | Visual design and shell | Restrained charcoal/orange theme, legible typography, consistent spacing, responsive navigation and clean reader/composer; actual synthetic screenshots and regression measurements |
| C2 | Sessions overview and signals | Single dashboard of project/session identity, running/waiting/input/QA/stopped/error states, elapsed time, last activity, focus and stop controls; projections off render thread; no fake state |
| C3 | Project settings and manual execution | Reusable editable project instructions, immutable request snapshots, explicit user send, durable completion correlation; no automatic follow-up, duplicate or ambiguous retries |
| C4 | Context succession | Local checkpoint with objective, verified facts, pending steps and provenance; preserved predecessor, linked successor, bounded context composition; prepare and review locally, explicit user send in successor; no rollover for rate/auth/security errors |
| C5 | Convenience parity | Clipboard-to-text attachment, durable local file representation, capability-aware submission or explicit text-context fallback, full local export, navigation, completion notifications |
| C6 | Integrated acceptance | Synthetic multi-session workflow with manual sends, pause, restart, terminal states, context transition and failure injection; verify that no response or timer initiates a follow-up; preserve journal and policy invariants. Authorized live verification only after restriction resolution |

The earlier Nix, inference, read-side and trust-boundary roadmap remains prerequisite work where relevant. In particular, no autonomous tool dispatch before reviewing existing host-shell defaults. Do not silently enable permissions or widen limits. Existing single serialized inference path remains the initial scheduler boundary: multiple active logical sessions do not imply parallel remote requests.

## Design direction

Use a real native egui design system, not a pile of collapsible developer panels. Default dark charcoal, one restrained orange brand accent, neutral readable text, flat compact surfaces, subtle separators, structured hierarchy, consistent 4/8/12/16/24 spacing, and deliberate focus/hover/disabled states. Preserve readable light mode. Use existing system font discovery; no bundled proprietary fonts. Distinguish state colors from conversation identity and pair all colors with labels. Hide diagnostics behind explicit inspection. Main window: project/session rail, spacious conversation reader, stable composer, optional details drawer. Separate overview page: summary counts and a dense searchable session table with status, last activity, budget and next action. Validate actual rendered screenshots at normal and narrow sizes, not just mockups. Respect existing custom colors and accessibility.

## Execution policy — revised 2026-11-28

The principal explicitly withdrew approval for the marker-driven continuation protocol following an account restriction. Its cause is unconfirmed. Remove the newly added parser rather than translating its semantics into a different hidden trigger. No status-marker instructions, automatic follow-up sends, timer-triggered inference, or unattended resumption are part of this campaign. Existing orchestration primitives and opt-in worker wake code are historical foundations, not authorization to activate or extend them; keep automated execution disarmed in this development track. No authenticated requests while access is restricted.

Native signals are observations: derive streaming, completion, failure, cancellation and uncertainty from the actual request lifecycle. Human-attention states may be set explicitly and must not be inferred as permission to send. Dashboard notifications and local reminders do not trigger inference. Context checkpoints and successor preparation are local actions; resuming inference requires an explicit user send. Respect all account and service limits. Do not bypass access controls or retry ambiguous remote mutations.

Reusable project instructions remain valuable without automation syntax: work within the approved goal, preserve durable artifacts and state, verify actual changes, distinguish completed/pending/blocked work, and stop at acceptance. User-editable, explicitly selected and snapshotted with a request. No mandatory response suffix or automated submission contract.

## Current state

C0 marker adapter withdrawn and removed from active source; no dispatch was ever wired to it. C1 theme and C2 dashboard implementation have passing general CI and native visual QA at `c14efd95dc505899a0a1999a3b3d2147d39cbdc2` (runs [CI](https://github.com/sguzman/chatarium/actions/runs/46209033109) and [visual QA](https://github.com/sguzman/chatarium/actions/runs/46209033017)). C2 remains partial against its complete acceptance gate: explicit human QA/input labels and an off-render-thread dashboard projection still require verification or implementation.

C3 first slice: reusable project instruction templates are stored in the existing atomic inference settings file, indexed by exact saved project-folder text. Saving or applying a template is explicit; it does not grant permissions, share transcript content, automatically seed another chat or send inference. Send already snapshots the editable conversation instructions into the pending request intent. New template behavior has unit tests; CI is pending for this change. Further C3 acceptance and C4–C6 remain pending.

Latest baseline prior to this scope: dcdba863c61d62b7e96cf732153e82d1e31112c0. Existing lifecycle, session successor, coordination wake lease, instruction fields and local journal are reusable foundations; do not rebuild them wholesale. The active restriction is an explicit live-test blocker; local development remains actionable.
