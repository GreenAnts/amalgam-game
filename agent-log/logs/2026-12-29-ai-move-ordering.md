# 2026-12-29, AI: move ordering

Changed:
- New `amalgam-ai/src/order.rs`: killers (two per atomic ply), then history (action kind and two squares), handed out by index. `SearchConfig` gains `order: MoveOrder`. `SearchConfig::new`, which `:bot` uses, orders; `MoveOrder::Canonical` is the Gate 3 search.
- Tie-break kept: first best in canonical order. The root is not reordered, so the chosen action is unchanged. This goes against the last review's advice to relax it; the figures are below.
- Tests: every alpha-beta check against the reference runs both orders; a property test compares the two on full boards (depth 2) and crowded corners (depth 3); unit tests for the handout order. The hand-traced pruning test is pinned to canonical order.
- Benchmark: depth 4 added, measurement time cut to 3 s. `search_speed` takes `:canonical`.
- Docs: `AGENTS.md`, AI plan, `next-ai.md`.

Checked, in a chat sandbox with Rust 1.97.1:
- `scripts/check.sh` `fmt`, `core` (392 tests), `msrv`, `gui` (131 tests), `gui-lint`: all pass.
- Broke the ordering five ways (drop an action, hand a killer out twice, reorder the root, never record a cutoff, count cutoffs by list index): at least one test failed each time.
- The production code visits exactly the nodes of a separately written prototype on 20 positions at depths 3 and 4, and at depth 3 returns the canonical search's score and action on all 20.

Not checked:
- CI on GitHub.
- `:bot` by hand in the GUI window.

Benchmark at depth 3, `main` then this change, one run each (node counts are exact, times are this machine's):

| position | nodes before | nodes after | time before | time after |
|---|---|---|---|---|
| opening | 650,146 | 9,598 | 733 ms | 15.0 ms |
| midgame_1 | 26,678 | 7,524 | 33.6 ms | 12.5 ms |
| midgame_2 | 521,440 | 7,847 | 613 ms | 13.7 ms |
| midgame_3 | 109,817 | 11,397 | 125 ms | 17.2 ms |
| post_primary | 66,175 | 1,985 | 74.4 ms | 4.2 ms |
| post_launch | 12,147 | 843 | 13.7 ms | 2.4 ms |

Depth 4 now takes 9,193 to 45,937 nodes (15 to 134 ms). Allocations per node rose (about 10 before, 10 to 24 now) because interior nodes are a larger share; totals fell.

Tie-break evidence, from the prototype over 20 positions with the previous depth's best root action tried first (nodes of the last depth only; root left alone: 198,936 and 923,458):

| rule | depth 3 | depth 4 |
|---|---|---|
| any best action | 196,148 | 682,513 |
| first best in canonical order | 197,189 | 683,469 |

A trap hit while measuring: building `main` in a second worktree with the same `target/` left cargo using that build for this tree. The first "after" run timed the old search. It was redone after `cargo clean --release -p` for each project crate.

Left for later: the task queue (next: iterative deepening and budgets).
