# Native campaigns and desktop redesign

Decision: 2026-11-28. Resume local-first Chatarium as the primary agent workstation. This is an explicit scope extension to the earlier workstation roadmap. Preserve the paused website transport/mirroring track. Do not use alternate clients, credentials, routes or accounts to bypass restrictions. Authenticated testing and execution are blocked until legitimate access is restored and the integration's current eligibility and limits are verified.

## Product acceptance

The desktop should support a visually coherent multi-project workflow with persistent sessions, explicitly armed bounded campaigns, direct status signals and local context succession. Do not claim ordinary hosted-chat history parity. Inference currently uses local input composition; context exhaustion is not necessarily a hosted conversation-length event.

| Phase | Deliverable | Acceptance |
| --- | --- | --- |
| C0 | Exact status adapter and architecture inventory | Offline tests for all signals, malformed/duplicate/nonfinal/fenced examples; parser has no effect authority |
| C1 | Visual design and shell | Restrained charcoal/orange theme, legible typography, consistent spacing, responsive navigation and clean reader/composer; actual synthetic screenshots and regression measurements |
| C2 | Sessions overview and signals | Single dashboard of project/session identity, running/waiting/input/QA/stopped/error states, elapsed/wake time, iteration budget, focus and stop-all; projections off render thread; no fake state |
| C3 | Campaign policy and instructions | Explicit per-campaign arm/stop, immutable instruction snapshot, bounded permits, durable completion correlation, default and requested wait; no duplicate or ambiguous retries |
| C4 | Context succession | Local checkpoint with objective, verified facts, pending steps and provenance; preserved predecessor, linked successor, bounded context composition, validate before resuming; no rollover for rate/auth/security errors |
| C5 | Convenience parity | Clipboard-to-text attachment, durable local file representation, capability-aware submission or explicit text-context fallback, full local export, navigation, completion notifications |
| C6 | Integrated acceptance | Synthetic multi-session campaign with waiting, pause, restart, terminal states, context transition and failure injection; preserve journal and policy invariants. Authorized live verification only after restriction resolution |

The earlier Nix, inference, read-side and trust-boundary roadmap remains prerequisite work where relevant. In particular, no autonomous tool dispatch before reviewing existing host-shell defaults. Do not silently enable permissions or widen limits. Existing single serialized inference path remains the initial scheduler boundary: multiple active logical sessions do not imply parallel remote requests.

## Design direction

Use a real native egui design system, not a pile of collapsible developer panels. Default dark charcoal, one restrained orange brand accent, neutral readable text, flat compact surfaces, subtle separators, structured hierarchy, consistent 4/8/12/16/24 spacing, and deliberate focus/hover/disabled states. Preserve readable light mode. Use existing system font discovery; no bundled proprietary fonts. Distinguish state colors from conversation identity and pair all colors with labels. Hide diagnostics behind explicit inspection. Main window: project/session rail, spacious conversation reader, stable composer, optional details drawer. Separate overview page: summary counts and a dense searchable session table with status, last activity, budget and next action. Validate actual rendered screenshots at normal and narrow sizes, not just mockups. Respect existing custom colors and accessibility.

## Compatibility marker contract

A response is a proposal, never a permission. The parser receives only complete assistant text from a durably correlated terminal turn. Use the existing typed lifecycle, continuation permit, durable journal and authorized scheduler boundaries instead of introducing parallel authority. One final standalone paragraph with one of:
- `[[CONTINUE]]`: request one permit-gated next iteration.
- `[[ALL_DONE]]`: finish the campaign.
- `[[QA_REQUIRED]]` / `[[INPUT_REQUIRED]]`: suspend for operator review or input.
- `[[BLOCKED]]`: stop on a blocker.
- `[[CONTEXT_LIMIT]]`: prepare verified checkpoint/successor, never evade limits.
- `[[WAITING]]` / `[[WAITING: 5m]]`: wait using default or explicit 1 second–24 hour interval, then revalidate authorization.
- Optional separate `[[MILESTONE]]` immediately before the terminal status.

Initial reusable instruction template (user-editable, opt-in per campaign, snapshot at start):
> Work within the approved goal. Continue the next unfinished step only. Persist artifacts and project state in the designated durable location, verify them, and report completed, pending, blocked and unverified work accurately. Do not fabricate actions or extend scope. Stop when acceptance criteria are satisfied. End every campaign response with exactly one of the status markers above, as its own plain-text final paragraph. Use waiting only for a real external dependency; use QA or input when human action is necessary. A milestone annotation may precede the final status. When context is exhausted, preserve a checkpoint and request a context transition. Ordinary non-campaign conversations do not receive these instructions.

No instructions or controller dispatch are wired in C0. On launch/restart, prior history is inspectable but automated dispatch remains disarmed until explicitly reauthorized. Missing, malformed, conflicting or uncertain output pauses rather than guesses. All generated continuation intents must be labeled as automated rather than forged human authorship. The account-wide safety gate stops new inference on security/authentication errors and respects service limits; no retries of uncertain mutations.

## Current state

C0 initial source and tests added; verification pending. C1–C6 not delivered. Latest baseline prior to this scope: dcdba863c61d62b7e96cf732153e82d1e31112c0. Existing lifecycle, session successor, coordination wake lease, instruction fields and local journal are reusable foundations; do not rebuild them wholesale. The active restriction is an explicit live-test blocker; local development remains actionable.
