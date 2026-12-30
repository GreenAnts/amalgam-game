# Next: the bot

Updated 2026-12-30.

**First milestone (owner):** a bot that plays reasonably well. The route: connect the bot so it can be tried, make it search faster (Gate 4), then make it judge positions better (Gate 5).

**Now:** Gates 1 to 3 are in: the search state, listed moves, and a fixed-depth alpha-beta search with a placeholder evaluator. Gate 4 has its benchmark, move ordering, and iterative deepening with node and time budgets. `:bot [DEPTH | TIME]` plays it from the CLI and the GUI's terminal (`amalgam-cli/src/driver.rs`); a time such as `5s` is for each action. In a release build, depth 4 takes about a tenth of a second per action and depth 5 about a second or two. The search benchmark is `cargo bench -p amalgam-ai --bench search_throughput` (about two and a half minutes); add `-- --save-baseline before` ahead of a change and `-- --baseline before` after it. Build both sides in this one tree: a second git worktree sharing `target/` made cargo reuse the other tree's build.

Do the tasks in order. Each is meant to fit one session. Numbers are kept when a task is finished and removed, so that references to them still hold.

## 5. Transposition table

First make `Rules::id` unique per configuration (plan Section 14; notes Section 8, items 1 and 2).

- One `Searcher` serves every depth of `search_iterative`, so a table kept in it carries from depth to depth, and the root side is fixed for the whole call.
- Below the root, a table move can go in the `first` slot of `Picker::start`, which the root already uses for the previous depth's choice.
- `tests/search_iterative.rs` holds every depth to `search` at that depth. With hits only at exactly the stored depth it should keep passing.
- `reference/ordering_experiment.rs` has a rough exact-depth table.

## 6. Profile again and take engine speed-ups

Plan Section 22; notes Section 7. Profile the ordered search (`MoveOrder`'s default), which has far more interior nodes than the old one: the benchmark counts about 10 to 24 heap allocations per node.

## 7. Strength (Gate 5), to be split into sessions when reached

- A harness above `amalgam-ai` and `amalgam-sim` that plays paired batches from varied openings.
- Tune the evaluator's `Weights` against it.
- Try using a depth that the budget cut short. `search_iterative` drops it whole, so the bot can ignore a loss it has already seen there.
- Proposed test for the milestone, for the owner to confirm: the bot answers within a few seconds, clearly beats the depth-2 bot that `:bot` plays by default, and gives the owner a real game.

## Optional

A second pair of eyes on the engine's speed-up code (stamped fast path, dense lookups). It has had no independent review (notes Section 6).

## Waiting on the owner (do not decide these)

- Repetition: should a repeated position end the game, draw it, or change nothing? There is no rule now, so games can go back and forth forever.
- The real start layouts. The `standard` scenario (the same as the GUI's "Standard" opening) is documented as a placeholder.
- Bot difficulty levels, and which side the bot plays. Until there are levels, the driver names `BasicEvaluator` and holds the default depth; levels belong in `amalgam-ai` (`AGENTS.md`, "A front end drives a bot").
- `:bot` still defaults to depth 2. It now takes a time as well (`:bot 2s` reached depth 5 from the opening in a release build). Raise the default depth, or make the default a time?
- Should `:scenario` accept an Amalgam that has left its starting square? Today `:save` writes such a mid-game position and `:scenario` then refuses to load it (`validate_for_rules` in `amalgam-scenarios`).

## Needs from the other track

- `driver::DEFAULT_DEPTH` is exported: `game/computer.rs` can use it in place of its own 2.
- There is a time limit now. `driver::choose_within(&state, Depth::OPEN_ENDED, Budget { time: Some(..), ..Budget::default() })` answers in about that time; play `deepest().result.best_action`. A search still cannot be cancelled, so one left behind runs until its limit: ask if you need a stop flag.
- The GUI terminal draws the CLI's `✓` and `✗` as empty boxes.
- Any line typed in the GUI terminal, `:bot` included, restarts undo history (`run_terminal_line` calls `resync`), so a bot turn played there cannot be undone.
