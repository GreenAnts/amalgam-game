# 2026-12-30, AI: iterative deepening and budgets

Changed:
- New `amalgam-ai/src/iterative.rs`: `search_iterative` deepens one turn at a time under a `Budget` (nodes, time) and reports each completed depth and why it stopped. `search` answers as before. The previous depth's root action is tried first, with a window one wider for actions listed before the best so far. `Depth::OPEN_ENDED` (64) is the depth limit for a search that a budget ends.
- `:bot` takes a time (`:bot 5s`, for each action) as well as a depth, and says how deep it looked. `driver` gained `choose_within` and `play_turn_within`; `choose` and `play_turn` keep their signatures.
- `driver::DEFAULT_DEPTH` is exported, which the GUI queue asked for.
- Benchmark: a `deepening_4` row per position.
- Docs: `AGENTS.md`, AI plan, `next-ai.md`.

Decided here:
- A depth that the budget cuts short is dropped whole, and the first depth is exempt from the budget.
- A proven win or loss ends the search early.
- The time limit is per action. A per-turn limit would leave little for follow-ups.
- No principal-variation ordering below the root (measured; plan Section 25, Stage D).

Checked, in a chat sandbox with Rust 1.97.1:
- `scripts/check.sh` `fmt`, `core` (405 tests), `gui` (143 tests), `gui-lint`, `msrv`: all pass, after rebasing onto the GUI track's "Play against the computer from the Dashboard".
- `tests/search_iterative.rs` holds 562 depths to `search` and to the reference; in 11 of them only the new tie rule picks the right action.
- Broke it on purpose. No wider window, or no takeover on a tie: the comparison test fails. Budget never applied, budget applied to the first depth, or clock never read: budget tests fail. No early stop: the depth-64 tests do not finish. Root hint ignored: nothing fails, since it only saves work.
- Benchmark: the fixed-depth rows' nodes, cutoffs, branching, allocations, score and action are identical before and after. Some times were up to 75% above the baseline on a first run; rerun, they were within 8% of it (one-core sandbox).
- `:bot 2s` and `:bot 5s` by hand in a release CLI: both reached depth 5 from the opening. Depth 6 did not finish in 5 s.

Not checked:
- CI on GitHub.
- `:bot` with a time by hand in the GUI window.

Positions visited, depth 4 (exact):

| position | one fixed search | deepening, all depths | its depth-4 walk | that walk without the root hint |
|---|---|---|---|---|
| opening | 34,713 | 34,437 | 24,927 | 33,876 |
| midgame_1 | 37,962 | 32,759 | 25,288 | 37,586 |
| midgame_2 | 45,937 | 36,840 | 29,527 | 45,685 |
| midgame_3 | 41,909 | 39,666 | 28,277 | 40,825 |
| post_primary | 10,955 | 11,458 | 9,627 | 9,627 |
| post_launch | 9,193 | 10,013 | 9,319 | 9,319 |

Left for later: using a depth the budget cut short; a per-turn time limit; cancelling a search from another thread.
