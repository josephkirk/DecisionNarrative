# DecisionNarrative handoff

## Product objective

DecisionNarrative is a local authoring and playtest platform for setting-neutral, nonlinear storylet games. Designers create project-owned entities and storylets; the Rust engine owns deterministic eligibility, world state, choices, effects, and replay. The studio does not use Strata, LLM generation endpoints, image-generation providers, embeddings, or a learned ranker.

External MCP agents remain supported. The Vue studio publishes the active view, project, and focused entity/selection as a local interaction-context snapshot. Agents read `workspace.context` and operate through the existing `narrative_platform` MCP operations without UI automation. This is a context bridge, not an in-app AI provider or a content-generation API.

## Architecture map

- `crates/storylet-engine/`: host-independent deterministic Chrono run kernel (`run.rs` over the `chrono_*` modules), plus a native C ABI over the run kernel.
- `crates/storylet-engine-service/`: local HTTP/MCP service and SQLite project/run persistence.
- `src/web/studio/`: Vue authoring UI, interaction-context provider, storylet graph editor, tag manager, Codex, scenarios, Play runs, and project interchange.
- `src/web/studio/interactionContext.ts`: typed model-free snapshot of route, project revision, and focused entity/selection.
- `docs/design/chrono-decision-engine.md`: runtime architecture, dense contracts, implementation status, and limitations.
- `docs/design/storylet-studio.md`: current product boundaries and MCP context contract.
- `docs/guides/storylet-authoring.md`: manual authoring and review workflow.

## Current authoring rules

- Preconditions are authored in each storylet's dedicated Preconditions graph tab; the separate Story Graph tab owns scene flow. Both graphs connect boolean predicate values to a Condition Node, which owns `true`/`false` flow branches. `Has Entity Tag` uses dot notation and outputs a boolean in both graphs. `Apply Command` performs supported authored mutations. There is no Quality Check node, separate Quality store, storylet-local Variable node, or legacy migration/shim claim. Chrono operations are graph nodes only where supported by runtime.
- Story Graphs require exactly one Start and one or more End nodes, with every node reachable from Start and able to reach an End. Each End is terminal or a jump to another storylet; a jump takes precedence, and a dedicated ending requires every End to be terminal with no jump. Both graphs validate before save, and approval checks the saved revision.
- Go To Location is a Choice-branch action and selects an existing project location.
- Tag editing is inline with suggestions; Tag Manager shows tag references and opens the referenced record.
- Content is authored in the studio or by a requested MCP agent. Approval remains an explicit user decision.

## MCP context workflow

1. Read `workspace.context` before acting on the current UI target.
2. Use `content.get` to verify a focused persisted record; reserve `workspace.inspect` for cross-entity or whole-project checks.
3. Use entity-level MCP operations for edits. Validate material changes and preserve optimistic revisions.
4. Do not use whole-project replacement without explicit user confirmation. Do not approve storylets unless requested.
5. If the context is stale, re-read the focused persisted record with `content.get`; ask only if the active target remains ambiguous.

The MCP server and studio use the same local project database. Context is a local UI snapshot with a capture timestamp and freshness signal; it does not authorize unrelated edits.

## Play run persistence

Starting a run uses the project revision and an idempotency key. Retrying the same start request returns the existing run while its row exists. Reusing the key with a different request is a conflict.

Actions and Architect rewinds share the kernel's key space. Both require the current run revision and a key. A successful rewind advances the revision even when it moves the timeline to an earlier step. A rewind drops the keys of the steps it discards, so retrying one of them is checked as a new request instead of returning a receipt for a discarded event; rewinding forward to a step that still exists restores its keys. Retrying a recorded key returns its receipt even after the project content changed and the run became stale. The service persists the ordered operations and the run revision, so a restart can reproduce the branch, revision, and retry receipts.

The service keeps the replayed kernel in memory. A rejected request leaves that cached kernel in place. Replay and content compilation run before the SQLite write transaction; inside it the service checks that the stored operations, run revision and project revision are unchanged, retries once if another instance wrote first, and only then saves. Two service instances can share one database.

Reload and delete take an expected run revision. Reloading a run that already uses the current project content returns the current envelope. Reloading after an edit replays the stored operations without enforcing their recorded revisions, because a content change can change how many events, and therefore revisions, a step produces. `divergedAt` is the step of the first operation that no longer applies, and the operations from there on are dropped. Delete compares the stored run revision and works even when the run no longer replays. Deleting an absent run succeeds, including a retry after a service restart. The run list keeps a run that no longer replays and marks it with an `error` field. Every list entry carries the stored run `revision`, including entries with an `error`, so a client can pass it to delete as `expectedRevision`.

After a conflict on act, rewind or reload, the Play view reads the run again and shows its latest state with a note that says whether it changed elsewhere or needs a reload. A retry of the same action after a network failure reuses its idempotency key.

The store schema is version 9 and adds the run revision column. Version 8 databases, including the ones with the earlier `run_idempotency` table, are rejected with an error that names the outdated runs schema; there is no migration. The default database files are now `data/storylet_studio_v9.db` and `data/storylet_studio_v9_clean.db`. Set `STORYLET_STUDIO_DB_PATH` to a new file to keep using a different path.

## Build and verification

```sh
bun install
bun run build
bun run typecheck
bun test
cargo test --manifest-path crates/storylet-engine/Cargo.toml
cargo test --manifest-path crates/storylet-engine-service/Cargo.toml
```

`bun run play` uses `data/storylet_studio_v9.db` and shares it with the default MCP server. `bun run play:fresh` opens the separate `data/storylet_studio_v9_clean.db` workspace. Earlier schema versions are rejected without migration; use temporary or in-memory databases for isolated checks.

## Workspace safety

- Read `git status --short` before edits; preserve unrelated user changes and untracked project notes.
- Do not run build/test/format checks while delegated edits are still in flight. Run the relevant gates once after integration.
- Keep generated build directories ignored. Review and preserve local data independently from tracked source.
