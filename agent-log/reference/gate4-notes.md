# Gate 4 notes, from the Gate 3 to Gate 4 handoff

Sections 6 to 12 of the handoff, unchanged. Delete this folder's Gate 4 files once Gate 4 is done.

Read with these corrections:

- The handoff was written for a copy of the project without the GUI, so "GUI jobs not run" no longer applies: they pass (see the log of 2026-12-27).
- "Not yours: GUI, CLI or driver work" was about the Gate 4 task only. The bot's connection to the client now comes first (`../next-ai.md`, task 1).
- `GATE3_HANDOFF.md`, `FINDINGS.md`, tarball names and "section 13" refer to files or parts that are not in this repository.
- Times and node rates were measured on the author's machine. Node counts are exact.

## 6. Verification

All run in a clean copy of the delivered code (identical to the tarball except that the workspace manifest lacks the `amalgam-gui` member and the lock is pruned to match, as in Gate 3; the documentation was edited after these runs and no code was):

| Check | Result |
|---|---|
| `cargo fmt --all -- --check` | clean |
| `cargo clippy --workspace --all-targets -- -D warnings` (rustc 1.97.0) | clean |
| `cargo test --workspace`, debug | 378 passed, 0 failed |
| `cargo test --workspace --release` | 376 passed, 0 failed (two tests exist only in debug builds) |
| `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps` | clean |
| `cargo check -p amalgam-sim --benches` | ok |
| Rust 1.75.0, `cargo check --workspace --locked` (the six non-GUI crates) | ok |

On the 1.75 check: run it with the real 1.75 compiler pinned. In this container the only 1.75 was a distro `cargo`; started bare it called the rustup `rustc` proxy (stable) and then failed on two dependencies' `rust-toolchain.toml`. `env PATH=/usr/bin:/bin RUSTC=/usr/bin/rustc RUSTDOC=/usr/bin/rustdoc cargo check --workspace --locked` is what passed.

**Not run:** the GUI jobs and the board-geometry script (no `amalgam-gui` crate in the tarball). Their inputs are unchanged: the `pub const` board tables in `board.rs` are byte-identical to Gate 3's, no public item was removed or changed, and `GameState` is the same size as before (176 bytes).

**Same behaviour, checked three ways.** The search walks node for node the tree Gate 3's walked: every one of the nine corpus searches and the other rows of section 9 gave identical nodes, cutoffs and scores on the Gate 3 build and the delivered one. The equivalence tests hold `apply_listed`, the enumeration and the dense structures to the validating path at every node of the corpora. And a bot played the same games on both builds: the same outcomes, the same number of decisions and the same mean nodes per decision in every row of the smoke-game table in section 9.

**Proven live, by breaking the code on purpose.** Each "mutant" is one deliberate break in a scratch copy, run against the tests that should notice it.
- Fast path (16 mutants in `search_position.rs`, `action_list.rs`, `search.rs`): lineage, generation and depth checks removed; stamp fields made constant; the index ignored; the stamp set before the fill or not cleared first; the debug re-check removed; the checked path made trusting; the search always applying index 0 or not refilling its list. 14 were caught (one only after a missing test, `the_checked_apply_refuses_every_action_that_is_not_on_offer_exactly_as_apply_action_does`, was added). 2 survived and are explained: removing the *depth* check is equivalent (the generation already implies the depth), and making the fast path run the checked core changes only speed.
- Dense lookups (32 mutants, 18 in `PieceMap`, 14 in the `Board` grid): writes that skip the window (wholly or on some squares) or write the wrong piece, no fallback outside the window, a window too small, too big or shifted, rows that collide, a reach that is too small, grid offsets and flags wrong, and so on. 30 were caught. 2 survived and are explained: a transposed slot formula is a different but equally valid layout, and a `piece_at` that ignores the window changes only speed.

**Independent review: not done.** A fresh reviewer was started twice and resumed twice (given the diff, the baseline and `AGENTS.md`, with no conclusions of mine) to look for ways to apply an unlisted action, to make the two halves of `PieceMap` disagree, to make the board grid differ from the old sets, and for vacuous tests or false documentation. Every time it was cut off by the account's usage limit before it reported a finding, so nobody but me has read this diff with fresh eyes. What stands in for it is a last adversarial re-read of the places where a defect would matter, done after the test and mutation runs above, in which I found nothing:
- *`ActionList` and `apply_listed`.* No door outside `action_list.rs` can build, write to or reorder a list: its fields are private, it has no `DerefMut`, `From`, `Extend` or `FromIterator`, and a `Default` or cloned list is empty or a copy of a real listing. A stamp names one state of one position exactly: the lineage is unique per position for the process, `SearchPosition` is not `Clone` (so no lineage can be duplicated), and a generation is handed out once. Every refusal (never filled, another position, another state, index past the end) panics before anything changes.
- *The skipped check.* `confirm` replaces the one `if` it replaced, in the same place with the same error, and the three checked doors pass `true`. What a Launch's `target` must satisfy (`apply_launch`) and the piece-present and side checks run whatever `VERIFY` is.
- *`PieceMap`.* `new`, `insert` and `remove` are the only code that writes either half and each writes both; there is no `DerefMut` and no `Default`, so nothing outside the module can build or swap in a map that disagrees with its array. The slot arithmetic wraps and cannot alias a coordinate outside the window, including at both ends of `i32`. `GameState::pieces()` still returns `&HashMap<Coord, Piece>`.
- *The board grid.* Built from the same two sets by the only public constructor; the cell arithmetic has the same wrapping argument; the size `assert!` can only fire on edited tables.

That is not independence. Having someone else try to break it early in Gate 4 is cheap insurance, because every search the next agent builds sits on it.

## 7. The remaining engine work, in order

Plan Section 22 has the profiles and the full reasoning; this is the shape. Every item waits for Gate 4's search benchmark and for a profile of the *ordered* search, and each needs the recipe in section 8, item 9.

1. **The ability check after an apply** (`finish_action`: 31% of a leaf-heavy search, 21% of the ordered prototype). After every Move, Swap or Launch the engine asks whether any of the four abilities is available and answers by building each ability's whole option list and discarding it; the pair finding inside (`eligible_pairs`) scans every piece four times per apply. Design: gather the mover's pieces of the abilities' eligible kinds once per apply and share them, and replace the lists by an existence query that shares the option-building code through a visitor (one copy of the rules). Expected to recover on the order of a tenth of all instructions: an estimate, not a measurement.
   **The trap:** do not "skip an ability's check when the piece that just moved could not take part in it". Fire, Wave and Sap ask "did a pair member move, or did a Void land where it amplifies?", so a guard on the moved piece's kind is sound for them. Launch alone also asks whether the piece just beyond the pair's end -- the piece that would be launched, of any kind and either side -- is the one that moved (`abilities/launch.rs`). A kind guard is wrong for Launch, and a test that only moves eligible pieces cannot tell.
2. **Movement destinations** (`legal_destinations`: 26% and 29%): the per-call `HashSet<Coord>` (inserting and growing it is 9% in hashing alone) and golden-line walking. A `Vec`-returning prototype gained about 6% (leaf-heavy) and 15 to 20% (ordered, noisy). The function is public and returns the set, so the change is a crate-private core filling a reusable buffer, with the public function a thin wrapper, as `legal_actions` is over `legal_actions_core`.
3. **The small sets and maps a `Rules` carries** (about 10%, in hashing alone: `PieceKind` sets asked from `legal_destinations`, `check_win`, `attack_targets`, `phase_rule_for` and `swap_options`; `Side`-keyed goal lookups in `reached_goal` and `goal_coord`). A crate-private table compiled once from a `Rules`, indexed by kind and side, removes them without changing a public type.
4. **The evaluator** (16% leaf-heavy, 8% ordered): incremental evaluation (plan Section 24), when the ordered profile says so.
5. **Smaller, bounded:** `TurnContext::moved` (a fresh `Vec` per Move, cloned into every undo snapshot, cloned again in `any_ability_available`); `Launch` cloning its option per target; the golden-line table (about 2% in a prototype); and `PieceMap`'s `HashMap` writes (about 3.6%), which only the owner's decision on `pieces()`'s type can remove.
6. **The hasher** -- section 12.

## 8. Your task, and things that will bite

Gate 4 (plan Section 32): ordering, iterative deepening, budgets and diagnostics, the transposition table, and the benchmark suite. Read plan Sections 13-16, 22, 25 (Stages C and D) and 27, and `AGENTS.md` "`amalgam-ai`", "Multi-stage search semantics" and "State identity and replay". You own `amalgam-ai`, its benches and CI's `bench-check`. Engine edits: the `Rules::id` mechanism below, and the items in section 7 only after ordering exists and one at a time. Not yours: GUI, CLI or driver work, `BasicEvaluator`'s weights (Gate 5), and the owner decisions in section 12.

A sensible order: (1) a benchmark over the current search, so every later change is judged against a number; (2) decide the tie-break contract; (3) ordering, compared against Gate 3's search on value and against the node counts of section 9, which a production ordering should land near; (4) iterative deepening with budgets; (5) `Rules::id` uniqueness, then the table; (6) re-profile the ordered search and take engine items from section 7.

1. **`Rules::id` uniqueness is the table's first prerequisite** (`AGENTS.md`, "Neither identity is scoped by ruleset"). `Rules::id` is a `&'static str`; `"standard-v1"` is the only value and is pinned by the saved-game fixtures in `amalgam-scenarios/saved_games/` and by engine tests, so whatever you choose must keep that string for the standard rules. The mechanism (a test over every constructor, a type, a registry) is undecided; the docs only say to enforce it rather than rely on convention.

2. **`(rules.id, SearchKey)` is not the whole of what makes an entry correct.** None of these has been designed.
   - *Perspective.* Scores are from the root side's point of view (`score.rs`). An entry stored while searching for Square has its sign wrong for a search rooted at Circle, unless you store from a fixed side and convert on read (or clear the table per search). `Score` exposes no negation today; `win_in(d)` and `loss_in(d)` are exact numeric mirrors and the evaluator is exactly antisymmetric, so conversion is possible but needs its own tests.
   - *Terminal distance* is relative to one root: store it relative to the node and rebase on read.
   - *Evaluator.* An entry is valid only for the evaluator (weights) that produced it. Tie a table to one evaluator, or clear it when that changes.
   - *Depth.* While the independent reference exists, use a hit only at exactly the depth it was stored for; reusing a deeper entry changes the value and the reference can no longer say whether the search is right.
   - *History.* The engine has no repetition rule, so a position's value depends on the position alone and a table keyed on it is sound. If the owner adds a rule that ends or draws a game on repetition, that stops being true (section 12). Say in the table's module docs that it assumes it.

3. **The tie-break is a contract, and ordering, bounds and deepening each threaten it.** `search` returns the first action, in canonical order, among those with the best value, and `tests/search_vs_reference.rs` compares the action with the reference's, not only the value. With reordered moves, narrowed windows (a value can be a bound rather than exact), table cutoffs and deepening, the first action found is no longer automatically the canonical-first best. Decide on purpose, before writing ordering: keep the contract (break ties by canonical index, and make sure a bound can never be mistaken for a tie), or relax it to "a best-valued action, chosen deterministically" with the reference compared on value. The review recommended relaxing it, which is cheaper because equal-valued moves need not be searched exactly; if you relax it, rewrite `AGENTS.md`'s "Choosing the action", the reference comparison and the pinned-action expectations in `tactics.rs`, with the reason. Either way the choice must stay a function of the position alone, independent of hash-map iteration order.

4. **Keep Gate 3's search as the reference.** `AGENTS.md` holds every later stage to it and to the independent reference. Do not change what `search` does: add the new stage beside it (a new function, or a path whose "off" setting reproduces Gate 3 exactly) and compare the two over the corpora `search_vs_reference.rs` uses, including a deliberately tiny table so that replacement and collisions happen constantly (plan Section 14: a table may make search slower, never wrong). `SearchConfig` is `Copy + Eq` and three test files build it by struct literal (`search_properties.rs`, `tactics.rs`, `sim_players.rs`); a table handle or a deadline does not fit, so pass those separately. `SearchStats` counts positions, atomic actions and completed turns separately; add counters for table probes, hits and stores instead of redefining one.

5. **Budgets run through the undo path the docs warn about.** An aborted iteration is exactly the early exit the "Undo" paragraph exists for: it must still go through `scoped_apply` and the root-restored assertions. A time budget makes the result depend on the wall clock, so tests and benchmarks should use node budgets or fixed depths (determinism tests never compare wall-clock time), and a result should say which depth actually completed.

6. **Do not quote nodes per second as one number.** Across the searches of section 9 the delivered code ran from about 160,000 to 600,000 nodes a second, and the slowest was the one with the most interior nodes (the ones that enumerate), not only a matter of the machine.

7. **Ordering works on indices, not on the list.** An `ActionList` is a read-only proof: do not reorder it, copy actions out of it to apply them, or rebuild one. Visit an index permutation (`apply_listed(&list, order[i])`), and keep killers and history keyed by `Action` or something derived from it. Do not fully sort every node's moves: in the ordered prototype a stable sort of every node's indices took about 15% of all instructions; pick the best remaining move lazily instead.

8. **The list belongs to one state of one position.** `Searcher::buffers[ply]` is taken out, filled, iterated and put back. An apply that is not undone makes the next `apply_listed` panic (in every build); the list is valid again after the matching undo. A clone of a list carries the same stamp, so it is stale as soon as its position moves. Debug builds re-run the checks release skips, so they are slower than they were: time release builds only.

9. **Any new engine fast path follows the same recipe** (`AGENTS.md`, "Testing requirements"): a type-level proof if it skips a check; equivalence with the validating path at every node of the corpora; a direct assertion of any second copy of state, because the reference shares it; a debug build that re-runs what release skips; and a deliberate break of the code to confirm each test fails (section 6 lists what that looked like). A survivor needs an explanation or a new test.

10. **Measure on identical trees, in release, and profile both shapes.** Run `search_speed` first: nodes, cutoffs and score must match before the time means anything. Alternate builds and keep minimums. A leaf-heavy profile (fixed depth, canonical order) and an ordered one differ (plan Section 22), and a gain in one is not a gain in the other.

## 9. Baselines (a labelled snapshot)

One sitting, on the machine and settings of section 4: every time below was measured in the same session with the two builds alternated and the minimum of three kept (five on the depth-2 opening), so the rows are comparable with each other. They still carry the noise of section 4 (a few tens of per cent on a single search), so read times to two figures. Node counts, cutoffs and scores are exact and do not depend on the build. "Position (P, S)" is the position after P atomic actions played by two seeded `RandomPlayer`s (seeds S and S+1) from `standard`; P = 0 is the opening (68 legal actions, Square to move). In `search_speed`'s notation, depth 3 at (10, 1) is `3:10:1`.

**Cost by depth, from the opening**

| depth (completed turns) | nodes, alpha-beta | nodes, unpruned | alpha-beta saves | Gate 3 code | delivered |
|---|---|---|---|---|---|
| 1 | 95 | 95 | 0 | under 1 ms | under 1 ms |
| 2 | 7,651 | 8,367 | 8.6% | 0.04 s | 0.02 s |
| 3 | 650,146 | 742,463 | 12.4% | 2.8 s | 1.1 s |
| 4 | 1,306,128 | not run | | 5.2 s | 2.3 s |

Growth is very uneven (about 80x per step up to depth 3, then about 2x from 3 to 4 here). Pruning depends on where the best line sits in the unordered list, so do not extrapolate from two points.

**It depends on the position**

| position (P, S) | depth-2 nodes, alpha-beta / unpruned | saved | depth-3 nodes | depth-3 time, Gate 3 / delivered |
|---|---|---|---|---|
| (0, -) | 7,651 / 8,367 | 8.6% | 650,146 | 2.8 s / 1.1 s |
| (10, 1) | 5,745 / 6,393 | 10.1% | 72,572 | 0.34 s / 0.18 s |
| (10, 2) | 7,268 / 7,814 | 7.0% | 574,013 | 2.3 s / 1.2 s |
| (20, 1) | 740 / 6,241 | 88.1% | 26,678 | 0.12 s / 0.050 s |
| (20, 2) | 9,835 / 10,035 | 2.0% | 521,440 | 1.9 s / 0.93 s |
| (30, 1) | 764 / 7,123 | 89.3% | 30,692 | 0.11 s / 0.054 s |
| (30, 2) | 8,836 / 18,644 | 52.6% | 1,660,597 | 7.2 s / 3.0 s |
| (40, 1) | 990 / 6,403 | 84.5% | 32,834 | 0.12 s / 0.061 s |
| (40, 2) | 30,948 / 31,196 | 0.8% | 1,620,776 | 5.8 s / 3.0 s |

(30, 2) is Circle to move with 121 legal actions; the others are Square with 68 to 87. Alpha-beta in canonical order saves almost nothing in some positions and nearly everything in others, and the opening is near the unhelpful end.

**Cost per node is not constant**

| run | nodes | interior share | nodes per second, Gate 3 / delivered |
|---|---|---|---|
| depth 3, opening | 650,146 | 6.3% | 229k / 608k |
| depth 4, opening | 1,306,128 | 7.3% | 251k / 571k |
| depth 3, (30, 2) | 1,660,597 | 9.8% | 232k / 557k |
| depth 4, (30, 2) | 4,390,655 | 38.0% | 88k / 159k |

Interior means neither a horizon leaf nor terminal (no search here reached a terminal node). A leaf is applied and evaluated; an interior node also enumerates every legal action, and the last row, with several times the interior share of the others, is the slowest per node on both builds. Among the leaf-heavy rows the rate still varies by up to 30% with the position. It also makes the point that a client needs a budget, not a depth: depth 4 from that middlegame took 50 s on Gate 3's code and 28 s on the delivered code.

**What ordering is worth, per position.** The `ordering_experiment` example (section 1), on the delivered engine. "Ordered" is its full configuration: iterative deepening, an exact-depth table, the table's move, two killers per ply and history. Every ordered value equals the canonical search's. Canonical counts are the production `search`'s and can be reproduced with `search_speed` (for example `4:20:3`).

| position (P, S) | depth 3: canonical to ordered nodes | x fewer | depth 4: canonical to ordered nodes | x fewer |
|---|---|---|---|---|
| (0, -) | 650,146 to 17,224 | 38 | 1,306,128 to 38,781 | 34 |
| (20, 1) | 26,678 to 7,469 | 3.6 | 465,612 to 30,268 | 15 |
| (20, 2) | 521,440 to 7,316 | 71 | 53,042,673 to 34,333 | 1,545 |
| (20, 3) | 95,735 to 7,505 | 13 | 6,977,895 to 35,869 | 195 |
| (20, 4) | 25,649 to 11,324 | 2.3 | 106,841 to 33,322 | 3.2 |
| (20, 5) | 11,791 to 10,482 | 1.1 | 108,719 to 31,915 | 3.4 |
| sum | 1,331,439 to 61,320 | 22 | 62,007,868 to 204,488 | 303 |

The ordered cost is nearly the same from every position (7,000 to 17,000 nodes at depth 3, 30,000 to 39,000 at depth 4); what varies is how much canonical order wasted. Summed time: 128 s canonical against about 1 s ordered at depth 4, 2.8 to 3.8 s against 0.14 to 0.26 s at depth 3 (the range is two sittings; sub-second times are noisy). Sums are dominated by the positions where canonical order is worst, so quote the per-position spread with them. Without ordering information the same table reads, at depth 4 summed, 8.1x for iterative deepening alone and 22x with the table's move; killers are what takes it to 300x.

**Debug against release.** On Gate 3's code depth 2 from the opening took 0.40 to 0.48 s in debug and 0.030 to 0.033 s in release, roughly 13 to 15 times (measured earlier, not re-measured; debug builds now also re-run the skipped checks, so they are slower still). Measure in release only. LTO gave no gain when tried on Gate 3's code.

**Smoke games (they test the wiring, not strength).** A search bot against `RandomPlayer`, 10 games from each side (20 per row); a game that reaches the match runner's action cap without a result is cap-limited. Both builds played every row, one after the other: the outcomes, the number of decisions and the mean nodes per decision came out identical in all seven rows, as identical choices require, and only the decision times differ. The last row is a depth-2 bot against a depth-1 bot, and its times are the depth-2 bot's.

| bot | start | cap | wins | cap-limited | losses | decisions | mean / slowest decision, Gate 3 | mean / slowest decision, delivered |
|---|---|---|---|---|---|---|---|---|
| depth 1 | `standard`, no random opening | 3000 | 20 | 0 | 0 | 263 | 0.3 ms / 1 ms | 0.2 ms / 1 ms |
| depth 2 | `standard`, no random opening | 3000 | 20 | 0 | 0 | 1,450 | 21 ms / 87 ms | 8.9 ms / 41 ms |
| depth 1 | 4 random opening actions | 1000 | 15 | 5 | 0 | 2,687 | 0.3 ms / 4 ms | 0.1 ms / 3 ms |
| depth 1 | 4 random opening actions | 3000 | 18 | 2 | 0 | 6,562 | 0.3 ms / 4 ms | 0.1 ms / 2 ms |
| depth 2 | 4 random opening actions | 1000 | 19 | 1 | 0 | 1,788 | 18 ms / 138 ms | 8.4 ms / 47 ms |
| depth 2 | 4 random opening actions | 3000 | 20 | 0 | 0 | 2,236 | 15 ms / 134 ms | 6.6 ms / 31 ms |
| depth 2 against depth 1 | 4 random opening actions | 400 | 3 | 17 | 0 | 3,475 | 3.6 ms / 70 ms | 1.7 ms / 24 ms |

Cap-limited games are the engine having no repetition rule plus an evaluator with plateaus. In the sample I traced (depth 2 against depth 1, 4 random opening actions, seed 1) the position first repeats at action 37, and from then on each side steps one piece out and back, a cycle of four actions, until the cap: 37 distinct positions in 401 visited. That is not a search bug: deterministic play from a position repeats whenever its best move leads back to one already seen.

**Threads.** The types a front end would move across a thread (`GameState`, `Rules`, `Board`, `Action`, `SearchResult`) are `Send`, checked again against the delivered code with a throwaway program, and a search run on a worker thread returned the identical answer to the same search on the main thread. No test in the repository pins this; if a driver relies on it, pin it there.

## 10. Not bugs (do not chase)

- Games between search players that reach the action cap (above).
- Alpha-beta saving little at the opening: it is the baseline, in canonical order, and ordering is Gate 4's job.
- `best_action: None` from a root with nothing legal: only possible at the first stage of a turn, valued by the evaluator by design.
- `apply_listed` panicking after an apply that was not undone, or on a list from another state: that is the proof working.

## 11. Out of scope for Gate 4

- Any GUI, CLI or client wiring, and the driver. The driver is separate work above `amalgam-ai` and `amalgam-client` (`AGENTS.md`, "A front end drives a bot; it does not contain one."). Gate 4 gives it what it needs: a budget that bounds answer time, and a result that is `Send`.
- Evaluator tuning (Gate 5): changing a weight is a strength question.
- Engine changes beyond section 8's allowance.
- Anything under Owner decisions.

For whoever builds the driver later, so it is not rediscovered. The client exposes `snapshot()` but no `rules()` or `board()`, and `Rules` and `Board` are not `Clone`, so a driver builds its own; that is fine while `Rules::standard()` is the only ruleset, and after that `Rules::id` is how it checks the two agree. No client door applies an engine `Action`: `EngineClient::apply` takes an `ActionIntent`, `apply_engine` and `resolve_intent` are private, and `action_to_options` maps an `Action` to no option (`EndTurn`, which the client offers through `end_turn`), one, or several (a Wave or a Sap, one per target). That mapping belongs to the client, so the door should be added there, as a provided method that defaults to unsupported like `preview_action`; that is the shape the existing code points to.

## 12. Owner decisions (surface them; do not decide them)

1. Repetition: should a repeated position end a game, draw it, or change nothing? It changes bot-against-bot measurement and, if a position's value then depends on its history, the soundness of a table keyed on position alone.
2. Real start layouts, replacing the `standard` placeholder. Every baseline above will move.
3. What a person plays against: level presets and their names.
4. How the GUI lets a person play a bot.
5. Where the driver finally lives. The docs say: start as a module of `amalgam-cli`, and its own crate once something outside the CLI and GUI needs it.
6. **The hasher, and the public types behind it.** A fast hasher across the engine's maps and sets is the cheapest way to remove the hashing that is left (section 7, item 6; the review's prototype did it and was about 7 to 8% faster than what is delivered). It changes the type behind `GameState::pieces()` and the `Rules` set fields, which clients and scenarios read, and a fixed hasher makes iteration order repeat from run to run, which weakens the order-independence tests (`the_answer_does_not_depend_on_the_order_the_pieces_were_inserted_in`). Items 1 to 3 of section 7 reach the same hashing without changing a type, but that total is unmeasured.
7. Who does the remaining engine speed items: the Gate 4 agent after ordering exists, or a separate, engine-only pass. They touch the rules authority and each needs its own proof.

