<div align="center">

<img src="assets/icon.svg" alt="Groklet icon" width="96" height="96">

# Groklet (`groklet`)

**Groklet** is a lightweight, pure-local terminal AI coding agent stripped down from [`xai-org/grok-build`](https://github.com/xai-org/grok-build).

</div>

## Design

- **Display mode**: Scrollback-native Minimal terminal UI + headless mode (`groklet -p` / `groklet agent stdio`)
- **Permission mode**: Auto-review (fast-path rules + LLM safety classifier)
- **Inference protocol**: OpenAI Responses API (`/v1/responses`), supporting both API-key and keyless custom `base_url` endpoints with SSE streaming and automatic non-streaming fallback
- **Pure-local core**: 17 local tools (`ReadFile`, `Write`, `SearchReplace`, `ListDir`, `Grep`, `Bash`, `TaskOutput`, `WaitTasks`, `KillTask`, `Monitor`, `Task`, `SendSubagentMessage`, `TodoWrite`, `UpdateGoal`, `AskUserQuestion`), local JSONL sessions, local Hooks, local Skills, and local Subagents
- **Zero external service lock-in**: No telemetry/OTEL/Sentry, no OAuth/cloud sync, no SQLite/MCP/LSP/Worktree/GUI or compile-time Git library (`git2`/`gix`) dependencies, and no `protoc` required to build *(only FreeHand mode optionally shells out to system `git` for `/rewind` snapshots)*

## Quick install (Linux x86_64)

Download the single self-contained binary from [GitHub Releases](https://github.com/goooxu/groklet/releases):

```sh
mkdir -p ~/.local/bin
curl -fsSL https://github.com/goooxu/groklet/releases/latest/download/groklet-x86_64-unknown-linux-gnu.tar.gz \
  | tar -xz -C ~/.local/bin
groklet --version
```

## Building from source

Requires Rust (toolchain pinned in [`rust-toolchain.toml`](rust-toolchain.toml)):

```sh
cargo build -p xai-grok-pager-bin --release
# Output binary: target/release/groklet
```

Verify the binary:

```sh
./target/release/groklet --version
./target/release/groklet --help
```

## Configuration

Groklet stores configuration and local session history in `~/.groklet/` (overridable via `GROKLET_HOME`). Project-level overrides live in `.groklet/` (`config.toml`, `hooks/`, `skills/`, `agents/`).

Example `~/.groklet/config.toml` for any OpenAI Responses API endpoint:

```toml
[models]
default = "my-model"

[model.my-model]
base_url = "https://api.example.com/v1"
model = "my-model"
env_key = "OPENAI_API_KEY"       # omit for keyless local/internal endpoints
# Or fetch short-lived tokens from a secret manager (1Password, pass, Keychain, etc.):
# auth_provider = "vault"
#
# [auth_provider.vault]
# command = "op"
# args = ["read", "op://Private/OpenAI/credential"]
# token_ttl_secs = 3600

# Optional: switch default session manager to FreeHand mode
# [session]
# mode = "freehand"
```

## Usage

```sh
# Interactive Minimal terminal session
groklet

# Headless one-shot execution
groklet -p "Summarize the repository structure"
groklet -p "List all Rust crates" --output-format json
groklet -p "Run tests and fix failures" --output-format streaming-json

# Resume or inspect local sessions
groklet -c                       # continue most recent session
groklet sessions list
groklet export <session-id>
groklet du
groklet inspect
groklet doctor
```

## Session modes (`default` vs. `freehand`)

Groklet ships two coexisting local session managers selectable via `--session-mode`, `GROKLET_SESSION_MODE`, or `[session] mode` in `~/.groklet/config.toml`:

- **`default` (Groklet)**: Harness-managed JSONL sessions under `~/.groklet/sessions/<cwd>/<uuid>/`, 17 local tools, and automatic context compaction.
- **`freehand`** (on-disk compatible with [`microsoft/FreeHand`](https://github.com/microsoft/FreeHand)): Flat sessions under `$FREEHAND_HOME/sessions/YYYYMMDD-HHMMSS-<6hex>/` (default `~/.freehand/sessions/`), single `bash` tool + ~200-word minimal prompt, model-editable `transcript.json` with SHA-256 detection and `.state/transcript.last_good.json` rollback, per-turn context/token/elapsed meter, auto-compaction off (manual `/compact` available), external `git` workspace snapshots under `$FREEHAND_HOME/snapshots/` (`/rewind`), `.state/session.lock`, and soft-delete trash (`$FREEHAND_HOME/trash/`).

```sh
# Switch via CLI flag (or GROKLET_SESSION_MODE=freehand, or [session] mode = "freehand")
groklet --session-mode freehand
groklet --session-mode freehand -p "Inspect the repo and run tests" --output-format json
groklet --session-mode freehand -c
groklet --session-mode freehand sessions list
groklet --session-mode freehand sessions delete <id>      # soft-delete to ~/.freehand/trash/
groklet --session-mode freehand sessions restore <id>
groklet --session-mode freehand sessions delete <id> --purge
```

## License

Licensed under the [Apache License 2.0](LICENSE).
