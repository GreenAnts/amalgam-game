# Next: the bot

Updated 2027-01-02.

**First milestone (owner):** a bot that plays reasonably well. The route: connect the bot so it can be tried, make it search faster (Gate 4), then make it judge positions better (Gate 5).

**Now:** Gates 1 to 4 are in: the search state, listed moves, and an alpha-beta search with move ordering, a transposition table and iterative deepening under node and time budgets, still with a placeholder evaluator. `:bot [DEPTH | TIME]` plays it from the CLI and the GUI's terminal (`amalgam-cli/src/driver.rs`); a time such as `5s` is for each action. In a release build on a chat sandbox, depth 4 takes under a tenth of a second per action and depth 5 about half a second. The search benchmark is `cargo bench -p amalgam-ai --bench search_throughput` (about two and a half minutes); add `-- --save-baseline before` ahead of a change and `-- --baseline before` after it. Build both sides in this one tree: a second git worktree sharing `target/` made cargo reuse the other tree's build.

Do the tasks in order. Each is meant to fit one session. Numbers are kept when a task is finished and removed, so that references to them still hold.

## 7. Strength (Gate 5), to be split into sessions when reached

The strategy track now has a match runner with varied openings (`arena` in `amalgam-strategy`) and an evaluator of its own. Read `next-strategy.md` first, so that the two tracks do not build the same thing twice.

- A harness above `amalgam-ai` and `amalgam-sim` that plays paired batches from varied openings.
- Tune the evaluator's `Weights` against it.
- Try using a depth that the budget cut short. `search_iterative` drops it whole, so the bot can ignore a loss it has already seen there.
- Proposed test for the milestone, for the owner to confirm: the bot answers within a few seconds, clearly beats the depth-2 bot that `:bot` used to play by default, and gives the owner a real game.

## Optional

- A second pair of eyes on the engine's speed-up code (the stamped fast path in `action_list.rs`, the `PieceMap` window, the `Board` grid and the yes-or-no ability queries). It has had no independent review.
- Keeping the table from one of the bot's actions to the next within a turn. Those searches count turns from the same point and share a root side, so stored values would carry over, which they never do between the walks of one search. Unmeasured. It needs the rules and evaluator held fixed (`amalgam-ai/src/table.rs`).
- More speed, if a profile says it is worth it: plan Section 22 lists what the last one left. The easiest are in `order.rs` (the history table's `HashMap` and the walk for each killer, about 2% of instructions each).

## Waiting on the owner (do not decide these)

- Repetition: should a repeated position end the game, draw it, or change nothing? There is no rule now, so games can go back and forth forever. A rule would also change what the transposition table may assume.
- The real start layouts. The owner has retired the `standard` layout for play; it stays as a fixture for code, rules and speed tests. Its replacement has not been picked (`next-strategy.md`).
- Bot difficulty levels, and which side the bot plays. Until there are levels, the driver names `BasicEvaluator` and holds the default depth; levels belong in `amalgam-ai` (`AGENTS.md`, "A front end drives a bot").
- Should `:scenario` accept an Amalgam that has left its starting square? Today `:save` writes such a mid-game position and `:scenario` then refuses to load it (`validate_for_rules` in `amalgam-scenarios`).

## Needs from the other track

- There is a time limit now. `driver::choose_within(&state, Depth::OPEN_ENDED, Budget { time: Some(..), ..Budget::default() })` answers in about that time; play `deepest().result.best_action`. A search still cannot be cancelled, so one left behind runs until its limit: ask if you need a stop flag.
- The GUI terminal draws the CLI's `✓` and `✗` as empty boxes.
- Any line typed in the GUI terminal, `:bot` included, restarts undo history (`run_terminal_line` calls `resync`), so a bot turn played there cannot be undone.
