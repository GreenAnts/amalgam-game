# Next: the bot

Updated 2027-01-02.

**First milestone (owner):** a bot that plays reasonably well. The route: connect the bot so it can be tried, make it search faster (Gate 4), then make it judge positions better (Gate 5).

**Now:** Gates 1 to 4 are in: the search state, listed moves, and an alpha-beta search with move ordering, a transposition table and iterative deepening under node and time budgets, still with a placeholder evaluator. `:bot [DEPTH | TIME]` plays it from the CLI and the GUI's terminal (`amalgam-cli/src/driver.rs`); a time such as `5s` is for each action. In a release build on a chat sandbox, depth 4 takes under a tenth of a second per action and depth 5 about half a second. The search benchmark is `cargo bench -p amalgam-ai --bench search_throughput` (about two and a half minutes); add `-- --save-baseline before` ahead of a change and `-- --baseline before` after it. Build both sides in this one tree: a second git worktree sharing `target/` made cargo reuse the other tree's build.

Do the tasks in order. Each is meant to fit one session. Numbers are kept when a task is finished and removed, so that references to them still hold.

## 7. Strength (Gate 5)

The harness is in: `cargo run --release -p amalgam-ai --example strength -- d4 d2` (its options are at the top of `amalgam-ai/examples/strength/main.rs`). It compares depths, node budgets and `Weights` over seeded openings, both colours each. The planning bot still has the strategy track's `arena`.

What it shows today: self-play nearly always goes round in circles. `d4` beat `d2` once in 200 games (seed 1, 100 openings) and never lost. Of 484 loops traced, 483 were each side moving one piece there and back. Clear differences still show (a `d2` with every value zeroed lost 18 to 0 to `d2`), but only a few games in a hundred have a winner, so telling similar weights apart would take thousands of openings.

### 7b. Give the bot a reason to move, then tune `Weights`

The evaluator counts material and the Void's distance to its goal, so most quiet positions score alike and the first action listed wins the tie (the likely cause of the loops; not checked move by move). Add something that tells such positions apart. Judge it by how many games have a winner as well as by who wins.

### 7c. Use a depth the budget cut short

`search_iterative` drops it whole, so the bot can ignore a loss it has already seen there.

Proposed test for the milestone, for the owner to confirm: the bot answers within a few seconds, clearly beats the depth-2 bot that `:bot` used to play by default, and gives the owner a real game. It fails the middle part today. It passes the first: depth 4 takes a fraction of a second per action.

## 8. Repetition rule (goes ahead of 7b once the owner has confirmed it)

The owner wants something like chess: when a player makes the same move over and over, the other may declare a draw (2027-01-02, open to suggestions). Proposed:

- Count positions, not moves: the same pieces on the same squares with the same side to move, at the start of a turn. A "same move" rule could let a losing player force an opponent to step back and forth, then claim, though the game kept changing.
- When a position has come up three times, the player to move may declare a draw or play on. Optionally a fifth time is drawn without a claim.
- The bot claims when behind and otherwise steers away from repeating.

A rough test, not committed (the search valued any earlier position of the game a hair below even; a game was drawn at a third occurrence), against the same pairings without it:

| pairing | winners before | winners with it |
|---|---|---|
| `d2` over `d1` | 10 of 200 | 200 of 200 |
| `d2` against `d2` | 6 of 200 | 10 of 200 |
| `d3` over `d2` | 7 of 200 | 12 of 50 |
| `d4` over `d2` | 1 of 200 | 0 of 10 |

So it does not make the stronger bot win by itself: 7b is still needed. Many games also wandered to 600 turns with no third occurrence (38 of the 50 for `d3` and `d2`), so ask the owner about a second limit, like chess's fifty moves without a capture.

For whoever builds it:
- Engine: there is no draw result (`WinResult` always names a winner). A claim belongs beside `turn::resign`, not in `turn::Action`. Pieces never come back, so only positions since the last elimination need keeping. `position_hash` must not change.
- Search: give it the game's earlier positions. Scoring only those, not repeats within one line of search, gives a position the same value on every path, so the transposition table stays exact. `amalgam-ai/tests/common/reference.rs` has to follow.
- Harness: its stop at the first repeat is wrong for a bot that remembers positions. Use the rule's draw instead.
- Saved games can recount positions by replaying them. The CLI and GUI need a way to claim.

## Optional

- A second pair of eyes on the engine's speed-up code (the stamped fast path in `action_list.rs`, the `PieceMap` window, the `Board` grid and the yes-or-no ability queries). It has had no independent review.
- Keeping the table from one of the bot's actions to the next within a turn. Those searches count turns from the same point and share a root side, so stored values would carry over, which they never do between the walks of one search. Unmeasured. It needs the rules and evaluator held fixed (`amalgam-ai/src/table.rs`).
- More speed, if a profile says it is worth it: plan Section 22 lists what the last one left. The easiest are in `order.rs` (the history table's `HashMap` and the walk for each killer, about 2% of instructions each).

## Waiting on the owner (do not decide these)

- The repetition rule's details (task 8): is the proposal right, may the bot claim a draw, and should there also be a limit on turns without a capture?
- The real start layouts. The owner has retired the `standard` layout for play; it stays as a fixture for code, rules and speed tests. Its replacement has not been picked (`next-strategy.md`).
- Bot difficulty levels, and which side the bot plays. Until there are levels, the driver names `BasicEvaluator` and holds the default depth; levels belong in `amalgam-ai` (`AGENTS.md`, "A front end drives a bot").
- Should `:scenario` accept an Amalgam that has left its starting square? Today `:save` writes such a mid-game position and `:scenario` then refuses to load it (`validate_for_rules` in `amalgam-scenarios`).

## Needs from the other track

- There is a time limit now. `driver::choose_within(&state, Depth::OPEN_ENDED, Budget { time: Some(..), ..Budget::default() })` answers in about that time; play `deepest().result.best_action`. A search still cannot be cancelled, so one left behind runs until its limit: ask if you need a stop flag.
- The GUI terminal draws the CLI's `✓` and `✗` as empty boxes.
- Any line typed in the GUI terminal, `:bot` included, restarts undo history (`run_terminal_line` calls `resync`), so a bot turn played there cannot be undone.
