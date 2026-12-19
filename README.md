<div align="center">

<img src="assets/icon.svg" alt="Prong icon" width="96" height="96">

# Prong (`prong`)

**Prong** *(named after the pronghorn antelope)* is a fast, lightweight, pure-local terminal AI coding agent derived from [`xai-org/grok-build`](https://github.com/xai-org/grok-build) with an optional [`microsoft/FreeHand`](https://github.com/microsoft/FreeHand)-compatible session mode.

</div>

## Design

- **Display mode**: Scrollback-native Minimal terminal UI + headless mode (`prong --grok -p` / `prong --freehand -p`)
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

Prong stores unified configuration in `~/.prong/` (overridable via `PRONG_HOME`), with project-level overrides in `.prong/` (`config.toml`, `hooks/`, `skills/`, `agents/`). Session histories are stored in each mode's upstream-compatible directory (`~/.grok/sessions/` for `--grok`, `~/.freehand/sessions/` for `--freehand`).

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

# Optional: set a persistent session mode so you don't need --grok / --freehand every time
# [session]
# mode = "grok"                  # "grok" or "freehand"
```

## Usage

Session commands require an explicit session mode (`--grok` or `--freehand`, or `[session] mode` in `~/.prong/config.toml` / `PRONG_SESSION_MODE`):

```sh
# Interactive Minimal terminal session (choose --grok or --freehand)
prong --grok
prong --freehand

# Headless one-shot execution
prong --grok -p "Summarize the repository structure"
prong --freehand -p "List all Rust crates" --output-format json
prong --grok -p "Run tests and fix failures" --output-format streaming-json

# Resume or inspect local sessions
prong --grok -c                       # continue most recent Grok session (~/.grok/sessions/)
prong --grok sessions list
prong --grok export <session-id>
prong models
prong du
prong inspect
prong doctor
```

## Session modes (`--grok` vs. `--freehand`)

Prong ships two symmetric, upstream-compatible local session modes selectable explicitly via `--grok` / `--freehand` / `--session-mode <grok|freehand>`, `PRONG_SESSION_MODE`, or `[session] mode` in `~/.prong/config.toml`:

- **`--grok`** (on-disk compatible with [`xai-org/grok-build`](https://github.com/xai-org/grok-build)): Harness-managed JSONL sessions under `$GROK_HOME/sessions/<cwd>/<uuid>/` (default `~/.grok/sessions/`), 17 local tools, local Hooks/Skills/Subagents, and automatic context compaction.
- **`--freehand`** (on-disk compatible with [`microsoft/FreeHand`](https://github.com/microsoft/FreeHand)): Flat sessions under `$FREEHAND_HOME/sessions/YYYYMMDD-HHMMSS-<6hex>/` (default `~/.freehand/sessions/`), single `bash` tool + ~200-word minimal prompt, model-editable `transcript.json` with SHA-256 detection and `.state/transcript.last_good.json` rollback, per-turn context/token/elapsed meter, auto-compaction off (manual `/compact` available), external `git` workspace snapshots under `$FREEHAND_HOME/snapshots/` (`/rewind`), and `.state/session.lock`.

```sh
# Grok mode (sessions in ~/.grok/sessions/)
prong --grok
prong --grok -r <session-id>
prong --grok sessions list
prong --grok sessions delete <id>

# FreeHand mode (sessions in ~/.freehand/sessions/)
prong --freehand
prong --freehand -p "Inspect the repo and run tests" --output-format json
prong --freehand -c
prong --freehand -r <session-id>
prong --freehand sessions list
prong --freehand sessions delete <id>
```

## License & Attribution

- Licensed under the [Apache License 2.0](LICENSE).
- Third-party attributions, modification notices, and MIT license texts (`microsoft/FreeHand`, `pi-mono`) are documented in [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md).
- **Non-affiliation notice**: Prong is an independent open-source project and is not affiliated with, sponsored by, or endorsed by SpaceXAI / xAI, Microsoft Corporation, or Earendil Inc.
