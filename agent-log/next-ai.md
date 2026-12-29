# Next: the bot

Updated 2026-12-29.

**First milestone (owner):** a bot that plays reasonably well. The route: connect the bot so it can be tried, make it search faster (Gate 4), then make it judge positions better (Gate 5).

**Now:** Gates 1 to 3 are in: the search state, listed moves, and a fixed-depth alpha-beta search with a placeholder evaluator. Gate 4 has its benchmark and move ordering. `:bot [DEPTH]` plays it from the CLI and the GUI's terminal (`amalgam-cli/src/driver.rs`). In a release build, depth 4 takes about a tenth of a second per action and depth 5 about a second. The search benchmark is `cargo bench -p amalgam-ai --bench search_throughput` (about two and a half minutes); add `-- --save-baseline before` ahead of a change and `-- --baseline before` after it. Build both sides in this one tree: a second git worktree sharing `target/` made cargo reuse the other tree's build.

Do the tasks in order. Each is meant to fit one session. Numbers are kept when a task is finished and removed, so that references to them still hold.

## 4. Iterative deepening, node and time budgets, diagnostics

Plan Section 25, Stage D. Then `:bot` can take a time limit instead of a depth. Today it has neither a limit nor a way to stop it, so a deep search blocks the terminal (in the GUI, the window) until it is done.

- Keep one `order::Memory` across the depths: today each `search` call starts empty.
- The root is deliberately not reordered (`ply > 0` in `search.rs`). Trying the previous depth's best root action first saved about a quarter of the depth-4 nodes on a prototype. When you do, keep engine-order ties: search the actions listed before the current best with a window one wider (`AGENTS.md`, "Choosing the action").
- `reference/ordering_experiment.rs` has a rough deepening loop and an exact-depth table.

## 5. Transposition table

First make `Rules::id` unique per configuration (plan Section 14; notes Section 8, items 1 and 2).

## 6. Profile again and take engine speed-ups

Plan Section 22; notes Section 7. Profile the ordered search (`MoveOrder`'s default), which has far more interior nodes than the old one: the benchmark counts about 10 to 24 heap allocations per node.

## 7. Strength (Gate 5), to be split into sessions when reached

- A harness above `amalgam-ai` and `amalgam-sim` that plays paired batches from varied openings.
- Tune the evaluator's `Weights` against it.
- Proposed test for the milestone, for the owner to confirm: the bot answers within a few seconds, clearly beats the depth-2 bot that `:bot` plays by default, and gives the owner a real game.

## Optional

A second pair of eyes on the engine's speed-up code (stamped fast path, dense lookups). It has had no independent review (notes Section 6).

## Waiting on the owner (do not decide these)

- Repetition: should a repeated position end the game, draw it, or change nothing? There is no rule now, so games can go back and forth forever.
- The real start layouts. The `standard` scenario (the same as the GUI's "Standard" opening) is documented as a placeholder.
- Bot difficulty levels, and which side the bot plays. Until there are levels, the driver names `BasicEvaluator` and the CLI holds the default depth; levels belong in `amalgam-ai` (`AGENTS.md`, "A front end drives a bot").
- `:bot` still defaults to depth 2. Depth 4 now takes about 0.1 s per action and depth 5 about 1 s (release build). Raise the default?
- Should `:scenario` accept an Amalgam that has left its starting square? Today `:save` writes such a mid-game position and `:scenario` then refuses to load it (`validate_for_rules` in `amalgam-scenarios`).

## Needs from the other track

- GUI task 2 is unblocked (bot task 1, the driver, is done). `amalgam_cli::driver::choose` takes a `&GameState` and only reads it; apply its `Action` with `EngineClient::apply_engine_action`.
- The GUI terminal draws the CLI's `✓` and `✗` as empty boxes.
- Any line typed in the GUI terminal, `:bot` included, restarts undo history (`run_terminal_line` calls `resync`), so a bot turn played there cannot be undone.
