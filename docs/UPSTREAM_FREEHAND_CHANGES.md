# Upstream Sync Guide: Changes Relative to `microsoft/FreeHand`

This document maps Prong's `--freehand` session mode (`crates/codegen/xai-grok-shell/src/freehand/`) back to upstream [`microsoft/FreeHand`](https://github.com/microsoft/FreeHand) and records every intentional divergence so future upstream improvements can be ported cleanly.

---

## 1. Upstream Baseline

- **Upstream repository:** `https://github.com/microsoft/FreeHand`
- **Reference commit at migration/audit:** `3a712af82a5a` (`2026-12-18`, `main`)
- **Upstream license:** MIT License (`Copyright (c) Microsoft Corporation`) — reproduced in [`THIRD_PARTY_NOTICES.md`](../THIRD_PARTY_NOTICES.md)
- **Implementation language:** Upstream is Python (`src/freehand/`); Prong's port is 100% pure Rust inside `xai-grok-shell::freehand` with zero new Cargo dependencies.

---

## 2. Source-to-Rust File Mapping

| Upstream `microsoft/FreeHand` File | Prong Rust Module | Ported Responsibilities |
|---|---|---|
| `src/freehand/runtime/auth.py` (`home()`) | `crates/codegen/xai-grok-shell/src/freehand/mod.rs` | `$FREEHAND_HOME` resolution (default `~/.freehand`, `0700` on writes only), `SessionMode`, endpoint & `[auth_provider.*]` credential resolution |
| `src/freehand/prompt.md` + `src/freehand/session.py` | `crates/codegen/xai-grok-shell/src/freehand/store.rs` | Flat session store (`YYYYMMDD-HHMMSS-6hex`), `session.json`, `config.json`, `prompt.md`, `transcript.json`, `messages.json`, `.state/meta.json`, `.state/session.lock` (`fs2`), `log/journal.jsonl`, `asked`-timestamp sorting, prefix/title lookup, `fork`, `export_markdown`, path-traversal validation |
| `src/freehand/snapshots.py` | `crates/codegen/xai-grok-shell/src/freehand/snapshots.rs` | External `git` CLI private snapshot repo (`$FREEHAND_HOME/snapshots/<folder>-<sha16>/`), `workdir`, `freehand.lock`, `objects/info/alternates` borrowing, `>1 MiB` & build-dir exclusion, pre-turn `checkpoint`, post-turn `finish`, bare-array `snapshots.json`, commit-anchored `/rewind` (`All` / `ConversationOnly` / `FilesOnly`), 200-path `:(literal)` checkout batching |
| `src/freehand/runtime/agent.py` | `crates/codegen/xai-grok-shell/src/freehand/runtime.rs` | Bitter-Lesson loop (`bash`-only tool, output spill to `log/outputs/`), SHA-256 `transcript.json` self-edit detection (between turns & mid-turn preserving tail), `.state/transcript.last_good.json` rollback with `merge_rollback_items`, per-turn `[harness]` meter (`meta.t0` elapsed), OpenAI Responses API SSE + non-streaming fallback + HTTP 401 `auth_provider` re-mint |
| `src/freehand/runtime/compaction.py` *(not ported)* | `crates/codegen/xai-grok-shell/src/freehand/compaction.rs` | Manual opt-in `/compact` powered by Prong's native Apache-2.0 `xai-grok-compaction` (`select_turns_to_compact`, `build_summary_prompt`, `format_compact_summary_content`) + `xai-token-estimation`, plus parallel `function_call`/`function_call_output` split protection *(auto-compaction stays OFF)* |
| `src/freehand/ui.py` / `tui.py` / `cli.py` | `crates/codegen/xai-grok-shell/src/freehand/acp_bridge.rs` + `crates/codegen/xai-grok-pager/src/freehand_cmd.rs` | Bridges `FreehandAgent` directly into Prong's existing `MvpAgent` ACP trait so Minimal TUI and headless `-p` are 100% shared; `freehand_cmd.rs` handles `export` only |
| `tests/test_*.py` | `crates/codegen/xai-grok-shell/tests/freehand_tests.rs` | 16 integration tests including bidirectional upstream `~/.freehand/` fixture compatibility and parallel tool-call compaction safety |

---

## 3. On-Disk Compatibility Contract (Preserved 1:1 with Upstream)

Sessions created by Prong `--freehand` can be opened by upstream `freehand` and vice versa:

```text
$FREEHAND_HOME/                       # default ~/.freehand (0700 on writes; $PRONG_HOME/freehand if only PRONG_HOME is set)
├── sessions/
│   └── <YYYYMMDD-HHMMSS-6hex>/       # (or TUI optimistic UUIDv7; upstream scans any subdir with session.json)
│       ├── session.json              # { id, cwd, project, created (+0000), interactive, title, ..extra }
│       ├── config.json               # { provider: "openai-responses", model, api_base, workdir, auth, api_key_env, ..extra }
│       ├── prompt.md                 # Rendered ~200-word prompt pointing at this session's transcript.json
│       ├── transcript.json           # {"items": [...]} (reader also accepts bare [...])
│       ├── messages.json             # [{ time, items, commit, text, ..extra }]
│       ├── snapshots.json            # Bare JSON array: [{ commit, end, label, time, owner, ..extra }]
│       ├── log/
│       │   ├── journal.jsonl         # Append-only { ts, turn, kind, ... }
│       │   └── outputs/              # Spilled tool outputs (>32 KiB)
│       └── .state/
│           ├── meta.json             # Upstream-aligned counters/hashes + #[serde(flatten)] extra
│           ├── transcript.last_good.json
│           └── session.lock          # Exclusive fs2 flock held during turns & delete
└── snapshots/
    └── <dir_name>-<sha256_16>/       # Private bare git store (workdir, freehand.lock, objects/info/alternates)
```

All JSON structs (`SessionManifest`, `FreehandEndpointConfig`, `SessionMeta`, `UserMessageRecord`, `SnapshotEntry`) use `#[serde(flatten)] extra: BTreeMap<String, Value>` so upstream-only fields (e.g. `worktree`, `progress_updates`) survive round-trips losslessly.

---

## 4. Intentional Divergences from Upstream `microsoft/FreeHand`

Keep these intentional differences when porting future upstream commits:

| Area | Upstream `microsoft/FreeHand` | Prong `--freehand` | Reason |
|---|---|---|---|
| **UI & Daemon** | Python TUI (`prompt_toolkit`), Web UI, Electron Desktop, background HTTP `daemon.py` (`web.json`) | Shared Rust Minimal TUI (`xai-grok-pager`) + headless (`-p`) via `MvpAgent` ACP bridge; **no HTTP daemon or web server** | Single static Rust binary, zero server/daemon surface |
| **Configuration & Credentials** | `$FREEHAND_HOME/config.json`, `auth.json` (ChatGPT/Google OAuth), multi-provider (`anthropic`, `openai-chat`, `copilot`, LiteLLM gateway) | Unified `~/.prong/config.toml` (`[models]`, `[model.*]`, `[auth_provider.*]`), **OpenAI Responses API only** (keyless custom endpoints + `[auth_provider.*]` with 401 re-mint) | Single protocol, unified config across `--grok` and `--freehand` |
| **Assistant Item Shape in `transcript.json`** | Stores native Responses `message` items | Stores `{"role": "assistant", "content": "<text>"}` (`EasyInputMessageParam`) while reading both string and `[{"type":"output_text","text":...}]` arrays | Compatible with strict Pydantic Responses servers (vLLM/SGLang/OpenAI) and simpler for models to edit |
| **Subagent Self-Invocation Prompt** | `prompt.md` has no subagent line (models infer `freehand` from `~/.freehand` path or may invoke other CLIs on `PATH`) | Adds one line in `FREEHAND_PROMPT_TEMPLATE`: ``If you need to spawn a subagent, invoke this runtime in headless mode via `{own_cmd} --freehand -p "<task>"`; do not invoke other external AI CLIs on PATH (such as claude or freehand).`` | Prevents models from spawning unrelated local CLIs (`claude`, upstream `freehand`) |
| **Session Deletion** | Soft-delete to `$FREEHAND_HOME/trash/` with `.trashed-at` | **Direct hard delete** (`delete_session`), still guarded by non-blocking `.state/session.lock` | Simplified & symmetric with `--grok` mode; no trash management needed |
| **Read-Only Home Creation** | `auth.home()` calls `mkdir(0o700)` on every read | `freehand_home()` is pure path computation; `ensure_private_dir()` runs only on write paths | Read-only commands never create `~/.freehand` |
| **Snapshot 3-Way Conflict Merge** | `snapshots.py:plan()` runs 3-way merge against `end` commit and raises `SnapshotConflict` if user edited lines post-turn | Records `end` commit via `finish()`, but `rewind_at_position()` directly restores `target.commit` (supports `All` / `ConversationOnly` / `FilesOnly`) | Simpler initial port; `end` field is already stored so 3-way conflict checking can be added later without schema changes |
| **First-Message `<context>` Injection** | `session.py:context_block()` prepends `<environment>`, `AGENTS.md`, skills, and MCP notes to message 1 | Not injected (pure ~200-word prompt); reader still strips `</context>` when displaying upstream FreeHand sessions | Keeps `--freehand` strictly minimal; `AGENTS.md`/skills/hooks live in `--grok` mode |
| **Image Viewing via `transcript.json`** | `imagefiles.py` captures image parts added to `transcript.json` | Not ported (text + `bash` focus) | Avoids image decoding dependencies |
| **Compaction (`compaction.rs`)** | `runtime/compaction.py` adapted from `pi-mono` (MIT) | Replaced with Prong's native Apache-2.0 `xai-grok-compaction` + `xai-token-estimation` (manual `/compact` only; auto-compaction stays OFF), plus `snap_past_orphaned_tool_outputs` for parallel Responses API tool-call batches | Single shared compaction engine across `--grok` and `--freehand`; zero third-party `pi-mono` code or attribution needed |

---

## 5. Upstream Sync Playbook (`microsoft/FreeHand`)

1. **Check upstream changes since `3a712af82a5a`:**
   Inspect commits touching only the 4 core files:
   - `src/freehand/prompt.md` → `freehand/store.rs` (`FREEHAND_PROMPT_TEMPLATE`, keep `{own_cmd}` line)
   - `src/freehand/session.py` → `freehand/store.rs` (watch for new fields in `session.json` / `messages.json`)
   - `src/freehand/snapshots.py` → `freehand/snapshots.rs` (watch for `snapshots.json` schema changes, git exclude rules, or 3-way merge improvements)
   - `src/freehand/runtime/agent.py` → `freehand/runtime.rs` (watch for `transcript.json` edit handling, `last_good` rollback edge cases, meter formatting, and Responses API streaming updates)
2. **Ignore upstream commits** touching `web/`, `desktop/`, `daemon.py`, `server.py`, `mcp.py`, `copilot*.py`, `providers.py` (Anthropic/Chat Completions), `auth.py` (ChatGPT/Google OAuth), or `runtime/compaction.py` (Prong uses `xai-grok-compaction`).
3. **Post-sync verification checklist:**
   - Run `cargo test -p xai-grok-shell --test freehand_tests` (especially `upstream_freehand_session_bidirectional_compat`, `mid_turn_transcript_self_edit_preserves_tail_and_last_good`, `rollback_merge_preserves_current_prompt_and_pending_tool_output`, `compaction_never_splits_parallel_tool_calls`, and `external_git_snapshots_*`).
   - Verify `THIRD_PARTY_NOTICES.md` still reflects all upstream copyrights/licenses accurately.
