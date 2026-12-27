# 2026-12-27, AI: prepare the project for GitHub

Changed:
- Added `agent-log/` (task queues, this log, Gate 4 reference material) and `scripts/` (`setup-toolchain.sh`, `check.sh`).
- CI: toolchain pinned to Rust 1.97.1 (was `stable`), `actions/checkout@v4` moved to `v5`.
- One lint fix in `amalgam-ai/tests/search_properties.rs`, for a loop that Clippy in Rust 1.100 rejects. It tests the same thing.
- Docs: `AGENTS.md` (Start here, log folder, sandbox type, what is next), AI plan (status lines, task order), GUI README (missing files).

Checked, in a chat sandbox with Rust 1.97.1:
- `scripts/check.sh` `fmt`, `core`, `gui`, `gui-lint`, `msrv`: all pass (378 tests in `core`, 131 in `gui`).
- `reference/ordering_experiment.rs` at depth 3 gives the handoff's node counts.

Not checked:
- CI has not yet run on GitHub.
- The GUI was not run by hand.
- The `:bot` design in `next-ai.md` is a proposal from reading the code.

Left for later: the task queues. No code toward Gate 4 has been written.
