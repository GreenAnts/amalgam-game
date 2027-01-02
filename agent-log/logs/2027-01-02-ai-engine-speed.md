# 2027-01-02, AI: engine speed-ups from a profile of the ordered search

Changed:
- Task 6. The bot's search at depth 4 is twice as fast on identical trees. No public item of the engine or of `amalgam-ai` changed.
  - The ability check after a Move, Swap or Launch asks yes or no, stopping at the first option, over one list of the mover's pieces. It used to build four option lists.
  - Move enumeration writes destinations into one buffer and pushes actions in canonical order.
  - The small sets a `Rules` carries are searched, not hashed (one line of the evaluator too).
- New `turn/ability_query_tests.rs`: the move-relevance rules stated a second time, holding the option lists, the new queries and the turn-ending check. The suite barely exercised those rules before.
- Docs: plan Sections 22 and 23 (design, profile before and after, what remains), `AGENTS.md` (two stale sentences, one new paragraph), `next-ai.md`.

Checked, in a chat sandbox with Rust 1.97.1:
- `scripts/check.sh` `fmt`, `core` (437 tests), `gui` (174 tests), `gui-lint`, `msrv`: all pass, after rebasing onto the strategy track's first-game commit. `cargo doc` without the GUI, with warnings denied, passed before the rebase.
- Against the engine as it was, in a throwaway harness not in the repository: 75,000 random games, 55% under altered rules, from positions not bound by a game's piece counts, about 1.8 million applies through `apply_action` and `apply_listed`. Actions, outcomes and states matched at every step; destinations, attacks, ability areas and the options after each possible moved coordinate at every sixth.
- Nodes, cutoffs and scores are identical on `search_speed` corpora at depths 3, 4, 5 and 6.
- Broke it on purpose: an amplifier or the launched piece ignored, only the first moved coordinate asked about, a used launch counted, an ability left out of the turn-ending check, each query never answering yes. A break in the Wave query's own copy of the target walk passed, so the list and the query now share that walk.

Not checked: CI on GitHub; `:bot` by hand.

Times, old and new builds alternating in one sitting. Depth 3 is the default corpus and depths 4 to 6 are the cases in the transposition table log; best of 10 runs at depths 3 and 4, one run at 5 and 6:

| depth | positions | before | after |
|---|---|---|---|
| 3 | 9 | 0.123 s | 0.073 s |
| 4 | 9 | 1.31 s | 0.64 s |
| 5 | 5 | 6.1 s | 3.3 s |
| 6 | 3 | 10.6 s | 5.2 s |

Left for later: plan Section 22, "What remains".
