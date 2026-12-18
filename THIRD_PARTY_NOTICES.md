# Third-Party Notices and Attribution

**Prong** (`prong`) is an independent, pure-local terminal AI coding agent licensed under the [Apache License, Version 2.0](LICENSE).

This repository incorporates or derives from the following open-source works, whose copyright notices, modification summaries, and licenses are reproduced below.

---

## 1. `xai-org/grok-build` (Apache License 2.0)

- **Source:** https://github.com/xai-org/grok-build
- **Copyright:** Copyright 2023-2026 SpaceXAI
- **License:** Apache License, Version 2.0 (full text in [`LICENSE`](LICENSE))
- **Prominent Notice of Modifications (Apache-2.0 §4(b)):**
  Prong is a heavily stripped-down, pure-local derivative of `xai-org/grok-build`. Major modifications include:
  - Removed 20 workspace crates and 75+ heavy native/cloud/GUI/database/VCS dependencies (telemetry/OTEL/Sentry, OAuth/cloud sync, SQLite/FTS, MCP/LSP/Plugins/Marketplaces, Worktree/Git engine crates `git2`/`gix`, GUI clipboard, voice/media, Dashboard, and `protoc`).
  - Converged runtime modes to scrollback-native Minimal terminal UI + headless (`-p` / `agent stdio`), Auto-review permissions, OpenAI Responses API (`/v1/responses`) with keyless custom endpoint and non-streaming fallback support, and 17 pure-local tools.
  - Added an opt-in FreeHand-compatible session mode (`--session-mode freehand`) and rebranded all user-facing CLI/paths/UI surfaces to **Prong** (`prong`, `~/.prong/`, `.prong/`, `PRONG_HOME`).

---

## 2. `microsoft/FreeHand` (MIT License)

- **Used in:** `crates/codegen/xai-grok-shell/src/freehand/` (optional `--session-mode freehand` flat session store, minimal prompt, model-editable `transcript.json` with SHA-256 detection and `.state/transcript.last_good.json` rollback, per-turn meter, external `git` workspace snapshots, session lock, and trash-based soft deletion)
- **Source:** https://github.com/microsoft/FreeHand (`src/freehand/prompt.md`, `src/freehand/session.py`, `src/freehand/snapshots.py`, `src/freehand/runtime/agent.py`, `src/freehand/runtime/compaction.py`)
- **Changes:** Reimplemented in Rust inside `xai-grok-shell::freehand` and bridged into Prong's ACP/Minimal TUI runtime while preserving on-disk compatibility with `~/.freehand/`.
- **License:** MIT License

```text
MIT License

Copyright (c) Microsoft Corporation.

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

---

## 3. `pi-mono` (`@earendil-works/pi-coding-agent`, `@earendil-works/pi-ai`) (MIT License)

- **Used in:** `crates/codegen/xai-grok-shell/src/freehand/compaction.rs` (opt-in manual `/compact` rolling summary format, cut-point selection preserving tool call pairs, and token estimation, ported via `microsoft/FreeHand`'s `runtime/compaction.py`)
- **Source:** https://github.com/badlogic/pi-mono (`packages/coding-agent/src/core/compaction/compaction.ts`, `utils.ts`, `messages.ts`)
- **Changes:** Reimplemented in Rust for Prong's FreeHand session mode.
- **License:** MIT License

```text
MIT License

Copyright (c) 2026 Earendil Inc.

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

---

## Trademark & Non-Affiliation Notice

**Prong** is an independent open-source project and is not affiliated with, sponsored by, or endorsed by SpaceXAI / xAI, Microsoft Corporation, or Earendil Inc. All product names, trademarks, and registered trademarks mentioned in attribution notices are the property of their respective owners.
