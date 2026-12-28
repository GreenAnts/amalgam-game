# Next: the bot

Updated 2026-12-28.

**First milestone (owner):** a bot that plays reasonably well. The route: connect the bot so it can be tried, make it search faster (Gate 4), then make it judge positions better (Gate 5).

**Now:** Gates 1 to 3 are in: the search state, listed moves, and a fixed-depth alpha-beta search with a placeholder evaluator. `:bot [DEPTH]` plays it from the CLI and the GUI's terminal (`amalgam-cli/src/driver.rs`). Depth 3 takes under a second on the `search_speed` positions (release build). The search benchmark is `cargo bench -p amalgam-ai --bench search_throughput` (about three minutes); add `-- --save-baseline before` ahead of a change and `-- --baseline before` after it.

Do the tasks in order. Each is meant to fit one session. Numbers are kept when a task is finished and removed, so that references to them still hold.

## 3. Move ordering (Gate 4, part 2)

Read `reference/gate4-notes.md` Sections 8 and 9.

- First settle the tie-break and record the choice. `search` now returns the first action in canonical order among the best. Either keep that, or relax it to "a best-valued action, chosen deterministically", which is cheaper and which the last review recommended. Relaxing it means updating `AGENTS.md` "Choosing the action", `search_vs_reference.rs` and `tactics.rs`.
- Then killer moves and history, on a list of indices (never reorder an `ActionList`). Keep the unordered search as the reference.
- `reference/ordering_experiment.rs` shows what to expect: depth 3 over six positions took 1,331,439 nodes unordered and 61,320 ordered (reproduced 2026-12-27).
- Canonical order's figures on the benchmark are in `logs/2026-12-28-ai-search-benchmark.md`. The benchmark calls `search`, so point it, or a second case, at the ordered search. Then consider adding depth 4 to its `DEPTHS`: ordering gains far more there, but canonical order is too slow to time it (53 million nodes from `midgame_2`).

## 4. Iterative deepening, node and time budgets, diagnostics

Plan Section 25, Stage D. Then `:bot` can take a time limit instead of a depth. Today it has neither a limit nor a way to stop it, so a deep search blocks the terminal (in the GUI, the window) until it is done.

## 5. Transposition table

First make `Rules::id` unique per configuration (plan Section 14; notes Section 8, items 1 and 2).

## 6. Profile again and take engine speed-ups

Plan Section 22; notes Section 7. The benchmark counts about 10 to 13 heap allocations per node, although most nodes are only applied and evaluated.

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
- Should `:scenario` accept an Amalgam that has left its starting square? Today `:save` writes such a mid-game position and `:scenario` then refuses to load it (`validate_for_rules` in `amalgam-scenarios`).

## Needs from the other track

- GUI task 2 is unblocked (bot task 1, the driver, is done). `amalgam_cli::driver::choose` takes a `&GameState` and only reads it; apply its `Action` with `EngineClient::apply_engine_action`.
- The GUI terminal draws the CLI's `✓` and `✗` as empty boxes.
- Any line typed in the GUI terminal, `:bot` included, restarts undo history (`run_terminal_line` calls `resync`), so a bot turn played there cannot be undone.
