# 2026-12-28, AI: the search benchmark

Changed:
- New `amalgam-ai/benches/search_throughput.rs`, with six frozen positions in `benches/positions/` (the opening, three middlegames, one PostPrimary, one PostLaunch), at depths 2 and 3. `criterion` is now a dev-dependency of `amalgam-ai` (one line in `Cargo.lock`).
- `ci.yml` `bench-check` (renamed "Benches compile (sim / ai)") and `scripts/check.sh` compile it.
- To count allocations the bench wraps the system allocator. That is `unsafe` code, in the bench only.
- Docs: `AGENTS.md`, AI plan status lines, `search_speed.rs` header, `next-ai.md` (task 2 removed).

Checked, in a chat sandbox with Rust 1.97.1:
- `scripts/check.sh` `fmt`, `core`, `msrv`: all pass (387 tests in `core`).
- The full benchmark ran more than once. The report was identical across three processes, allocations included. Times of one build differed by over 4%, so the bench sets criterion's noise threshold to 5%.
- At depth 3, `opening`, `midgame_1` and `midgame_2` give the node counts in `reference/gate4-notes.md` Section 9, so the frozen copies search as the originals do.

Not checked:
- CI on GitHub.
- GUI jobs (nothing the GUI builds from changed).

Canonical order, alpha-beta, `BasicEvaluator` (exact, the same on any machine):

| position | depth 2 nodes | depth 3 nodes | depth 3 cutoffs | depth 3 score |
|---|---|---|---|---|
| opening | 7,651 | 650,146 | 7,370 | +20 |
| midgame_1 | 740 | 26,678 | 771 | +60 |
| midgame_2 | 9,835 | 521,440 | 9,195 | +40 |
| midgame_3 | 1,380 | 109,817 | 1,237 | +80 |
| post_primary | 312 | 66,175 | 141 | -40 |
| post_launch | 167 | 12,147 | 152 | +100 |

Noticed, not changed: after an Amalgam moves, `:save` writes a file that `:scenario` refuses (reproduced in the CLI). It also means `:scenario` cannot open some of the benchmark's position files. Added to the owner questions in `next-ai.md`.

Left for later: the task queue (next: move ordering, starting with the tie-break decision).
