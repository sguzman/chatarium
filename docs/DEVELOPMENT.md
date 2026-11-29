# Development

## Toolchain

Chatarium is Rust-first and Windows-first initially. The repository pins Rust in [`rust-toolchain.toml`](../rust-toolchain.toml), with `rustfmt` and `clippy` components.

Use normal Cargo dependency resolution. Do not add bootstrap scripts that silently download or execute opaque binaries. If extra Windows tooling becomes necessary, document the dependency and prefer a reproducible Scoop installation path.

## Desktop launch and diagnostics

From the repository root:

```sh
cargo run -p chatarium-desktop --bin chatarium-desktop
```

The package also declares `default-run = "chatarium-desktop"`, so the shorter
`cargo run -p chatarium-desktop` selects the GUI. The optional
`node tools/run-desktop.mjs` wrapper launches the same binary.

The local workspace can open without authenticated inference. The pinned Sign
in with ChatGPT DevKit is prepared separately in a background worker. An
eligible, authorized authenticated setup requires Node.js 22+ and network
access for initial dependency preparation. On Linux, it also requires a working
Secret Service implementation and `secret-tool`; missing credential protection
must fail closed. Chatarium does not install operating-system packages.
Authenticated execution is currently paused under the
[native campaign policy](NATIVE_CAMPAIGNS.md). Successful GUI startup is not
proof of live inference.

Terminal diagnostics are enabled at INFO by default. Set `CHATARIUM_LOG=debug`
for more detail, `CHATARIUM_LOG=warn` for warnings and errors, or
`CHATARIUM_LOG=off` to silence logs. Diagnostics are stage-oriented and must
not expose private conversation bodies, account identifiers, cookies,
authorization material, or raw browser request headers.

For the deferred live memory acceptance procedure, see
[OpenViking first live QA](OPENVIKING_FIRST_LIVE_QA.md). Do not run it while
authenticated testing is paused.

## Baseline commands

```text
cargo fmt --all -- --check
cargo clippy --workspace --all-targets
cargo test --workspace
```

## Native conversation integration gate

The desktop binary includes a deterministic integration journey exercised by
CI on Linux and by the Windows workspace test suite. The dedicated command is:

```text
cargo test -p chatarium-desktop --bin chatarium-desktop integration_journey_ -- --nocapture
```

The journey uses the production authored-message commit, local display
projection, Context Composer, route permission gate, checked tool-result
observation, explicit result admission, outgoing dispatch manifest, and
reverse provenance lookup. It writes a temporary, real JSONL journal and
reopens it to verify restart replay. Negative cases cover an unexecuted
denied tool, attempted cross-conversation admission, and revocation after
a Send-click admission snapshot was frozen.

Remote assistant responses in this test are **synthetic typed observations**;
the test does not contact an inference provider, execute an untrusted
process, authenticate a browser, or prove rendering fidelity. Those
boundaries remain covered by separate transport/sandbox CI and targeted
desktop or browser QA. The owner does not need to run this test manually.

## Native conversation search scaling

The sidebar's native-chat search is local-only and scoped to typed authored
user turns and their matching assistant snapshot/completion observations.
Tool output, controller events, provider diagnostics, and imported remote
mirror bodies cannot become native-chat search documents simply because
they share a journal or turn scope.

The search corpus groups journal events by the typed owning conversation in
one chronological projection pass, then applies the existing display-message
deduplication rules. It is cached in egui's transient session memory.
Append-only draft, tool, controller, and other non-transcript journal events
advance the cache cursor **without** rebuilding the native message corpus.
An authored user message or assistant snapshot/completion incrementally
reprojects the affected native conversation. Unaffected conversation message
vectors remain shared; malformed or contradictory authorship falls back to a
full authoritative rebuild. A replaced/truncated journal prefix is not
eligible for append-only reuse. An equal-length newly loaded journal
also invalidates transient search caches when its backing storage differs,
even if its last recorded event is unchanged. This is a cheap cache identity
check, not a substitute for journal integrity validation. Conversation titles
remain owned by the local catalog; the index is rebuildable and contains
no separate authoritative database, persisted search query, or background
provider requests. A regression test compares indexed messages with the
existing single-conversation projector, including streamed snapshot
replacement and cross-conversation isolation.
Native search retains Ctrl+Shift+K focus and adds Up/Down selection with
Enter to open the highlighted local conversation. Changing or clearing the
query resets that selection; Escape clears query and focus. Selection is
transient and cannot change journal history or tool permissions.
For message-text matches, the sidebar displays a bounded excerpt around the
matching term, drawn exclusively from the indexed local user/assistant
messages for that conversation. Unicode case-folding can change byte
length; the excerpt uses original-character boundaries so accented and
multilingual searches never slice invalid UTF-8. No raw tool result or
remote-mirror content is searched or surfaced through this control.
Opening a native message hit, by mouse or Enter, passes the exact trimmed
search query to the transcript reader and targets the explicitly selected
matching message. A title-only match never fabricates
a transcript hit. The handoff is local UI state, not an additional
inference-context admission or durable mutation.

## Native search archive stress gate

The desktop tests `wide_archive_search_keeps_owner_boundaries_and_incremental_reuse`
and `deep_archive_search_tracks_individual_hits_without_cloning_bodies`
construct synthetic local journals with over 16,000 authored messages across
96 conversations and one separate 4,096-message conversation. They exercise
per-message provenance, archived filters, tool-event exclusion, bounded
excerpts, individual hit cycling and sharing of untouched projected messages.

These are deterministic structural regression workloads, **not** latency or
memory benchmarks against a real account archive. They do not access user
data, launch providers or require manual QA. Real-world responsiveness and
peak-memory measurements remain a separate validation task.

The runtime retains the original two-pass native search row collection.
A proposed single-pass alternative was tested against the same result contract
and profiled on the same hosted runner, alternating old/new execution order
over 10 rounds on 16,384 synthetic messages. The original path took 324,985
microseconds; the candidate took 356,357 microseconds (about 9.7% slower).
The candidate is retained only as a test reference, not a product feature.
The debug-runner result is informative but is not a production SLO.

## Opt-in synthetic native search profile

Linux CI runs one isolated, ignored Rust test named
`native_search_perf_profile` after the desktop correctness tests. It
generates **16,384 synthetic typed user messages**, runs a cold native
journal projection, first-query search, repeated identical cached queries,
query edits, draft-only journal append and one native message append. The
test prints a `CHATARIUM_SEARCH_PROFILE` JSON line containing timings,
result counts, and Linux process RSS samples where available.

Baseline GitHub Actions run
[37993692410](https://github.com/sguzman/chatarium/actions/runs/37993692410)
sampled 626,012 µs for cold indexing, 5,076 µs for the first search,
2,528 µs for 100 cached queries, and process RSS of 20,204 KiB after
journal setup versus 29,504 KiB after indexing. These values are retained
as historical evidence for comparing subsequent code changes.

The measurements use a shared hosted runner in a **debug** build. They
are observations, **not** stable latency thresholds, release-build
guarantees, real user archive measurements or isolated heap accounting.
No pass/fail threshold is imposed on timing or resident memory; core
correctness remains covered by the ordinary tests. The fixture never
reads imported or personal conversations and does not execute providers.

## Automated QA ownership

For browser-facing and integration work, Codex owns the complete local QA/debug/Git loop. The principal is not a manual regression runner. Use the Playwright-managed bundled Chromium QA browser with persistent state at `~/.local/share/chatarium-qa-browser/`; do not automate the principal's normal Edge installation. Follow [Codex-owned QA workstation](CODEX_QA_WORKSTATION.md) plus [Human QA protocol](HUMAN_QA.md).

If the automation path itself is missing, build or repair it before requesting another live validation.

## Protocol-facing work

Before changing code because ChatGPT behavior appears to have changed:

1. identify the smallest failing canonical flow;
2. capture the new behavior;
3. sanitize it;
4. create a new protocol snapshot;
5. structurally diff it against the last known-good observation;
6. document what is observed versus inferred;
7. adapt code and add/update fixtures;
8. test degraded/mismatch behavior as well as the happy path.

## Native transport anti-drift gate

The hard product contract is [SELF_SUSTAINING_TRANSPORT.md](SELF_SUSTAINING_TRANSPORT.md).

Before adding browser-control, retry, bridge, cooldown, or remote-health machinery to the ordinary conversation path, answer:

> Does this materially advance native browser-independent ChatGPT reads/writes, or produce protocol evidence required to determine whether those reads/writes are viable?

If not, the work needs explicit architectural justification.

For undocumented first-party transport work, prefer existing HAR/Flight Recorder evidence, local raw mirror specimens, and passive recording of traffic the real client already generated. Active browser automation should answer a specific remaining question rather than manufacture broad duplicate traffic.

The existence or absence of a documented public API is not a substitute for this investigation.

## Undocumented browser integration gate

The 2026-10-03 history-bridge incident established that this project cannot treat partial browser evidence as sufficient merely because implementation is convenient. See [the full postmortem](postmortems/2026-10-03-chatgpt-history-bridge.md).

For any undocumented consumer-web operation, **do not implement beyond scaffolding until a current request-complete capture exists**. Acceptable evidence is a raw HAR, CDP capture, or equivalent first-party trace from the exact target flow. If the evidence does not include a property needed to reproduce the request, that property is unknown.

Before implementation, record parity for:

- HTTP method, host, path, query keys, literal values, duplicates/order where observed;
- request body and content type;
- credentials/origin/referrer behavior where relevant;
- context-bearing headers such as account/workspace/project selection;
- challenge/Sentinel or other dependency-bearing request material;
- request ordering and prerequisite calls;
- expected status/content type/response schema;
- pagination and identity echoes.

Every observed request header relevant to the target flow must be classified as one of:

- semantic context;
- credential/private;
- anti-abuse/challenge context;
- incidental telemetry;
- unknown.

Unknown fields are not silently omitted and later called equivalent.

### Mandatory capture rule

When the product target depends on undocumented first-party behavior and current evidence is incomplete, the engineering response is:

> Current evidence is insufficient; capture is required.

Do **not** tell the operator that HAR/CDP evidence is unnecessary unless the repository already contains equivalent current evidence and the issue names it explicitly.

### Browser prototype promotion rule

Userscripts are prototype/observation tools by default. They may become a runtime dependency only after they pass:

- a documented execution-world model;
- deterministic browser-to-desktop roundtrip;
- browser-version compatibility testing;
- reliable background/worker lifetime;
- first-party request-context parity;
- end-to-end integration diagnostics;
- one focused live validation without speculative manual debugging.

If a browser prototype fails two focused live validations at the same architectural boundary, stop and escalate the architecture instead of requesting another speculative human test.

## UI work

Keep egui rendering cheap. The app should display immutable/cheap snapshots of state and emit commands. Persistence, networking, capture parsing, indexing, and reconciliation run elsewhere.

### Native conversation discovery

The local conversation sidebar has an independent, ephemeral filter for
native Chatarium chats. It matches explicit or derived titles as well as
locally projected user and assistant message text, case-insensitively.
Search results indicate whether the title or transcript matched. Empty
queries preserve the full list, including empty native conversations;
archived visibility stays under its existing explicit toggle.

This is distinct from the imported ChatGPT mirrored archive search.
**Ctrl+Shift+K** focuses the native conversation filter, and **Esc**
clears it and returns keyboard focus. The mirrored archive retains its
separate **Ctrl+K** shortcut. Searching local conversations does not
query a network service, change the active conversation, admit model
context, or read untrusted MCP tool bodies. The matching policy has focused tests in
`apps/desktop/src/native_conversation_search.rs` and the desktop is checked
through the existing GitHub Actions Rust/Linux matrix. The native sidebar
computes its match and Unicode-safe excerpt in one scan of each candidate
conversation, avoiding a second full message pass merely to display previews.
Title hits do not fabricate message previews. A message hit exposes a
**Copy matched message** button that copies only the exact visible native
user/assistant message found in that conversation, using the same provenance-
bearing Markdown export format as a full transcript. The copied reference
contains the source conversation identity and event sequence; it does not
change the active draft, journal, permissions, memory admissions or another
conversation's context. Title-only matches do not expose this action. With native search focused,
**Alt+Enter** copies the highlighted result's matching message (or the first
result if no row is highlighted). It does not open/switch conversations;
**Enter** continues to open the selected result. Copying a title-only result
does nothing. Both copy paths share the same checked, single-message export
helper and regression tests for source isolation.
Search results and bounded excerpts are cached across egui redraws; they are recomputed only when the
projected native messages, query, catalog titles/order/archive state, or
visibility of archived conversations changes. Unrelated draft or tool
journal appends leave both caches reusable.

### Keyboard-first native chat navigation

**Ctrl+Shift+N** creates a new isolated native conversation and focuses its
message composer. Any previous native-chat search filter is cleared so the
new chat remains visible. **Ctrl+Tab** switches to the next unarchived
native conversation; **Ctrl+Shift+Tab** switches in the other direction.
The cyclic order is newest-created first, independent of last-opened timestamps
or mutable titles, so repeated shortcut presses walk every chat instead of
oscillating between recent ones. Cycling clears any stale native search
filter after a successful switch so the active row is visible. Archived
conversations are never restored implicitly by cycling. When viewing a remote mirror, the first switch opens
the newest available native chat.

These shortcuts call the same existing persistence-backed create/select
operations as the sidebar. An in-flight local turn still blocks switching
or creation; no draft, model state or tool permissions are moved between
conversations. Cycling decisions are pure/tested in
`apps/desktop/src/conversation_navigation.rs`. Keyboard-focus behavior in
the actual Wayland window remains an interactive QA concern.

### Shared native transcript projection

The local conversation reader and the sidebar now borrow the same
`native_conversation_search::cached_index` projection for visible native
user/assistant messages. Previously the reader separately scanned the entire
journal and cloned all current conversation message text on every egui frame
even when nothing changed. The shared index is rebuilt only when relevant
durable user/assistant observations advance, reusing it across unrelated
draft, MCP tool and lifecycle journal appends. Rebuilds borrow relevant journal
events rather than cloning each raw event payload into a temporary per-chat
event list; the projection still owns its visible text and remains independent
of the journal's subsequent growth. When the journal appends only assistant
snapshots/completions for previously known native turns, a bounded incremental
projection rebuilds the affected conversation(s) and reuses every other
conversation's projected message Arc. Typed authored user turns also extend
their own conversation incrementally. Ownership for a batch is resolved before
assistant messages, preserving the full builder's ordering. Unknown scopes,
legacy/malformed commits, changed owners, and replaced journal prefixes fall
back to a full projection. Regression fixtures cover 128 conversations,
batched new conversation creation, pointer reuse, and cross-chat isolation.

Derived native conversation titles also stop normalizing after their bounded
42-character visible prefix. A very large first user message therefore does
not get fully joined, allocated, and counted just to redraw its sidebar title.

This is a derived, transient performance optimization, not a new source of
truth. The append-only journal remains authoritative. Regression coverage in
`native_conversation_search.rs` compares cached messages with the original
per-conversation display projection, including assistant snapshots, completion,
and foreign-conversation isolation. Indexing never admits tool output as
chat text.

### Native visible transcript export

The selected **native** conversation can be explicitly copied as readable
Markdown or versioned structured JSON from the local sidebar. JSON preserves
exact message whitespace and immutable event sequence; Markdown blockquotes
message bodies so user-supplied headings cannot impersonate Chatarium's role
headers. The caller passes only its current
`projected_local_display_messages` result. Tool results, memory artifacts,
draft WAL, foreign conversations and imported read-only mirrors are not
automatically included.

The clipboard action is user-triggered, produces no new journal events, and
does not silently create a file. An observed, in-progress assistant stream
may be partial. This is a convenient portable copy, **not** a data backup or
verified remote transcript. Pure serializer and conversation-isolation
tests live in `apps/desktop/src/native_transcript_export.rs`.

### Keyboard focus ownership

**Ctrl+L** focuses the native message composer from elsewhere in the local
workspace without submitting or modifying its draft. It is not claimed in
read-only historical/mirrored views. This is separate from **Ctrl+Shift+N**
which creates a new conversation.

Ctrl+Enter commits a message **only while the message composer has keyboard
focus**. The Send / Commit locally button remains separately accessible.
Other focused inputs (archive search, settings, conversation rename) must
not accidentally send a draft.

Reader-navigation keys (Home, End, PageUp, PageDown, Ctrl+N, Ctrl+P) are
handled by the transcript reader only if no text input currently requests
keyboard input. This ensures multiline editing, search, and settings fields
retain their standard editing/navigation keys. Pure focus-boundary tests
live in `apps/desktop/src/conversation_keybindings.rs`. Native visual
QA of actual focus transitions is distinct from CI keyboard-policy tests.

## Commit shape

When practical, keep evidence + documentation + adaptation atomic. A good protocol maintenance commit can say exactly which observation changed and how the implementation was updated in response.
