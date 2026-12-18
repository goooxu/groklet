<div align="center">

<img src="assets/icon.svg" alt="Prong icon" width="96" height="96">

# Prong (`prong`)

**Prong** *(named after the pronghorn antelope)* is a fast, lightweight, pure-local terminal AI coding agent derived from [`xai-org/grok-build`](https://github.com/xai-org/grok-build) with an optional [`microsoft/FreeHand`](https://github.com/microsoft/FreeHand)-compatible session mode.

</div>

## Design

- **Display mode**: Scrollback-native Minimal terminal UI + headless mode (`prong -p` / `prong agent stdio`)
- **Permission mode**: Auto-review (fast-path rules + LLM safety classifier)
- **Inference protocol**: OpenAI Responses API (`/v1/responses`), supporting API-key, dynamic `[auth_provider.*]` command credentials, and keyless custom `base_url` endpoints with SSE streaming and automatic non-streaming fallback
- **Pure-local core**: 17 local tools (`ReadFile`, `Write`, `SearchReplace`, `ListDir`, `Grep`, `Bash`, `TaskOutput`, `WaitTasks`, `KillTask`, `Monitor`, `Task`, `SendSubagentMessage`, `TodoWrite`, `UpdateGoal`, `AskUserQuestion`), local JSONL sessions, local Hooks, local Skills, and local Subagents
- **Zero external service lock-in**: No telemetry/OTEL/Sentry, no OAuth/cloud sync, no SQLite/MCP/LSP/Worktree/GUI or compile-time Git library (`git2`/`gix`) dependencies, and no `protoc` required to build *(only FreeHand mode optionally shells out to system `git` for `/rewind` snapshots)*

## Quick install (Linux x86_64)

Download the single 100% static binary (zero glibc dependency — works on Rocky/RHEL/CentOS, Ubuntu, Debian, Alpine) from GitHub Releases:

```sh
mkdir -p ~/.local/bin
curl -fsSL https://github.com/goooxu/prong/releases/latest/download/prong-x86_64-unknown-linux-musl.tar.gz \
  | tar -xz -C ~/.local/bin prong
prong --version
```

## Building from source

Requires Rust (toolchain pinned in [`rust-toolchain.toml`](rust-toolchain.toml)):

```sh
cargo build -p xai-grok-pager-bin --release
# Output binary: target/release/prong
```

Verify the binary:

```sh
./target/release/prong --version
./target/release/prong --help
```

## Configuration

Prong stores configuration and local session history in `~/.prong/` (overridable via `PRONG_HOME`). Project-level overrides live in `.prong/` (`config.toml`, `hooks/`, `skills/`, `agents/`).

Example `~/.prong/config.toml` for any OpenAI Responses API endpoint:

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
prong

# Headless one-shot execution
prong -p "Summarize the repository structure"
prong -p "List all Rust crates" --output-format json
prong -p "Run tests and fix failures" --output-format streaming-json

# Resume or inspect local sessions
prong -c                       # continue most recent session
prong sessions list
prong export <session-id>
prong du
prong inspect
prong doctor
```

## Session modes (`default` vs. `freehand`)

Prong ships two coexisting local session managers selectable via `--session-mode`, `PRONG_SESSION_MODE`, or `[session] mode` in `~/.prong/config.toml`:

- **`default` (Prong)**: Harness-managed JSONL sessions under `~/.prong/sessions/<cwd>/<uuid>/`, 17 local tools, and automatic context compaction.
- **`freehand`** (on-disk compatible with [`microsoft/FreeHand`](https://github.com/microsoft/FreeHand)): Flat sessions under `$FREEHAND_HOME/sessions/YYYYMMDD-HHMMSS-<6hex>/` (default `~/.freehand/sessions/`), single `bash` tool + ~200-word minimal prompt, model-editable `transcript.json` with SHA-256 detection and `.state/transcript.last_good.json` rollback, per-turn context/token/elapsed meter, auto-compaction off (manual `/compact` available), external `git` workspace snapshots under `$FREEHAND_HOME/snapshots/` (`/rewind`), `.state/session.lock`, and soft-delete trash (`$FREEHAND_HOME/trash/`).

```sh
# Switch via CLI flag (or PRONG_SESSION_MODE=freehand, or [session] mode = "freehand")
prong --session-mode freehand
prong --session-mode freehand -p "Inspect the repo and run tests" --output-format json
prong --session-mode freehand -c
prong --session-mode freehand sessions list
prong --session-mode freehand sessions delete <id>      # soft-delete to ~/.freehand/trash/
prong --session-mode freehand sessions restore <id>
prong --session-mode freehand sessions delete <id> --purge
```

## License & Attribution

- Licensed under the [Apache License 2.0](LICENSE).
- Third-party attributions, modification notices, and MIT license texts (`microsoft/FreeHand`, `pi-mono`) are documented in [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md).
- **Non-affiliation notice**: Prong is an independent open-source project and is not affiliated with, sponsored by, or endorsed by SpaceXAI / xAI, Microsoft Corporation, or Earendil Inc.
