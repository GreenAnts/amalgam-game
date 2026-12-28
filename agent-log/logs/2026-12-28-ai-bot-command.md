# 2026-12-28, AI: the `:bot` command

Changed:
- `amalgam-client`: new provided method `EngineClient::apply_engine_action` (default: unsupported); `DirectEngineClient` implements it.
- `amalgam-cli`: public `driver` module (`choose`, `play_turn`), `:bot [DEPTH]` (default depth 2), new `amalgam-ai` dependency (one line in `Cargo.lock`).
- Docs: `AGENTS.md`, AI plan status lines, `next-ai.md` (task 1 removed).

Checked, in a chat sandbox with Rust 1.97.1:
- `scripts/check.sh` `fmt`, `core`, `msrv`, `gui`, `gui-lint`: all pass (387 tests in `core`, was 378; 131 in `gui`).
- By hand, after `:scenario standard`: `:bot` in the CLI, and in the GUI terminal (virtual display), where it was also refused during setup. Depths 2 to 4 each answered within about 2 s on that opening (release build).

Also checked, because the owner asked about the 1.97.1 pin (`cargo test` and `cargo clippy -D warnings` on the same code):
- 1.100.1 (this sandbox's default compiler): all pass, and `cargo fmt --check` too.
- 1.91.1: all pass. 1.89.0: all pass, the GUI only with `--ignore-rust-version` (it declares 1.91).
- 1.85.1: tests outside the GUI pass; lint fails on `needless_lifetimes` in `amalgam-engine/src/search_position.rs`; the GUI's dependencies do not compile (they need 1.88).
- So the code does not need 1.97.1. The pin is there so that a session can reproduce CI with what Ubuntu's packages offer, and it is held by `ci.yml`, `setup-toolchain.sh` and `check.sh`. `check.sh` puts 1.97 ahead of a newer default compiler without saying so.

Not checked:
- CI on GitHub.
- Rust 1.101.0 (the newest release) and 1.88 (what the GUI's dependencies declare).
- How well the bot plays.

Left for later: the task queue (next: the search benchmark). Whether to move the version pin is the owner's call.
