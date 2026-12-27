# Next: the bot

Updated 2026-12-27.

**First milestone (owner):** a bot that plays reasonably well. The route: connect the bot so it can be tried, make it search faster (Gate 4), then make it judge positions better (Gate 5).

**Now:** Gates 1 to 3 are in: the search state, listed moves, and a fixed-depth alpha-beta search with a placeholder evaluator. No front end uses the bot yet. Depth 3 takes under a second on the `search_speed` positions (release build).

Do the tasks in order. Each is meant to fit one session.

## 1. Connect the bot: a `:bot` command (next)

Read `AGENTS.md` "`amalgam-ai`" (especially "A front end drives a bot; it does not contain one") and "`amalgam-client`".

- `amalgam-client`: add a provided `EngineClient` method that applies an engine `Action` (for example `apply_engine_action`), with a default that returns an error, as `preview_action` has. `DirectEngineClient` implements it with its private `apply_engine`.
- `amalgam-cli`: add the `amalgam-ai` dependency and a public `driver` module in two parts, because the GUI will later search on another thread:
  - choose: take a `&GameState`, build a `SearchPosition` with `Rules::standard()` and `Board::standard()`, call `search` with `BasicEvaluator`, return `best_action`;
  - play: take `snapshot()`, choose, apply through the new client method, and repeat until the side to move changes or the game ends.
- `CliSession::execute_command`: add `bot`, with an optional depth (`:bot 3`, default 2), and a help line. It plays whatever is left of the current turn, for whichever side is to move.
- Refuse during setup and after the game ends. Report "nothing to play" when `best_action` is `None`. The driver never resigns.
- `amalgam-ai/tests/sim_players.rs` (`SearchPlayer`) already calls the search from a `GameState`.
- Tests in `amalgam-cli`: on `tactic_fire_win`, `:bot` wins the game; on `standard`, the side to move changes; during setup it is refused.
- The new dependency changes `Cargo.lock`: run `cargo build` once without `--locked` and commit the lock file.

Done when the checks pass and the owner can do this: Workshop, Sandbox, "Start hotseat game", Terminal tab, `:scenario standard`, `:bot`, and see the board change.

## 2. Search benchmark (Gate 4, part 1)

A `criterion` bench in `amalgam-ai/benches/` over fixed positions (plan Section 27). Add it to `bench-check` in `ci.yml` and to `scripts/check.sh`. Commit the `Cargo.lock` change.

## 3. Move ordering (Gate 4, part 2)

Read `reference/gate4-notes.md` Sections 8 and 9.

- First settle the tie-break and record the choice. `search` now returns the first action in canonical order among the best. Either keep that, or relax it to "a best-valued action, chosen deterministically", which is cheaper and which the last review recommended. Relaxing it means updating `AGENTS.md` "Choosing the action", `search_vs_reference.rs` and `tactics.rs`.
- Then killer moves and history, on a list of indices (never reorder an `ActionList`). Keep the unordered search as the reference.
- `reference/ordering_experiment.rs` shows what to expect: depth 3 over six positions took 1,331,439 nodes unordered and 61,320 ordered (reproduced 2026-12-27).

## 4. Iterative deepening, node and time budgets, diagnostics

Plan Section 25, Stage D. Then `:bot` can take a time limit instead of a depth.

## 5. Transposition table

First make `Rules::id` unique per configuration (plan Section 14; notes Section 8, items 1 and 2).

## 6. Profile again and take engine speed-ups

Plan Section 22; notes Section 7.

## 7. Strength (Gate 5), to be split into sessions when reached

- A harness above `amalgam-ai` and `amalgam-sim` that plays paired batches from varied openings.
- Tune the evaluator's `Weights` against it.
- Proposed test for the milestone, for the owner to confirm: the bot answers within a few seconds, clearly beats the depth-2 bot of task 1, and gives the owner a real game.

## Optional

A second pair of eyes on the engine's speed-up code (stamped fast path, dense lookups). It has had no independent review (notes Section 6).

## Waiting on the owner (do not decide these)

- Repetition: should a repeated position end the game, draw it, or change nothing? There is no rule now, so games can go back and forth forever.
- The real start layouts. The `standard` scenario (the same as the GUI's "Standard" opening) is documented as a placeholder.
- Bot difficulty levels, and which side the bot plays.

## Needs from the other track

Nothing yet.
