# Amalgam — AI Implementation Readiness & Architecture Plan

**Document status:** Future implementation plan — revised against the actual codebase (engine source, `AGENTS.md`, and a measured perft probe) rather than illustrative reasoning alone.
**Audience:** The agent/team implementing the AI phases. The foundation, scenario, replay, simulation, search-foundation and action-enumeration work (Gates 0 to 3, Section 32) is done. What to do next is queued in `agent-log/next-ai.md`.
**Authority:** This is a planning document, subordinate to `AGENTS.md` (see `AGENTS.md`'s "Documentation discipline" and Section 2 below). Durable architectural decisions made during implementation belong in `AGENTS.md`, not only here.

---

# 1. Purpose

Amalgam's next major capability is a strong single-player AI.

The AI must be built in the same spirit as the rest of the project:

- small, explicit responsibilities;
- authoritative rules in `amalgam-engine`;
- deterministic behavior;
- independently testable components;
- narrow dependency direction;
- performance-conscious foundations;
- no duplicated gameplay rules;
- no GUI/client coupling;
- changes localized to the layer that owns the behavior.

The AI should not become a large monolithic subsystem in which search, evaluation, state mutation, move generation, caching, and game rules are intertwined.

The goal is not merely to produce a working bot. The goal is to establish a **durable search architecture that can be incrementally strengthened without repeatedly rewriting the system**.

---

# 2. Relationship to this document and to `AGENTS.md`

This document is sequencing, rationale, and technique recommendation for the AI work. Parts of it have shipped (Gates 0 to 4); those sections carry a status note, and their durable rules now live in `AGENTS.md`. It is not a second architecture document. Where it repeats something `AGENTS.md` already states as law — dependency direction, the `turn::apply_action` mutation funnel, the `position_hash`/`SearchKey` identities and `Rules::id` scoping, engine purity — treat `AGENTS.md` as the source and this document as elaboration on top of it, not a second vote. If the two ever disagree, that is a bug in this document, not a live architectural question, and this document should be corrected to match.

Concretely, that means:

- do not re-litigate a rule stated in `AGENTS.md` here; cite it and move on;
- if implementation surfaces a genuinely new durable decision (a chosen hashing scheme, a finalized `SearchPosition` shape, a crate boundary), write it into `AGENTS.md` at the point it stabilizes, not at the end of the project;
- this document is expected to shrink over time as its conclusions migrate into `AGENTS.md`. A short version of this document, with mostly pointers, is a sign of success, not neglect.

This document also cites specific numbers (branching factors, node counts, coordinate counts) measured against the engine at the time of writing. Numbers are facts about a snapshot, not durable law — re-measure them once real engine changes land, using the same method (Section 3) rather than trusting this document's figures indefinitely.

**Phases and gates are not sequential plans.** `AGENTS.md` owns the broad project roadmap; the gates in Section 32 are AI milestone exit criteria. Current intended alignment: Gates 0–4 mostly sit within Phase 5 (AI foundations/search), Gate 5 mostly sits within Phase 6 (strength evaluation), and Gate 6 may continue across Phase 6 and later advanced-AI work. Keep both status views current as work lands; do not defer roadmap reconciliation until every gate is complete.

---

# 3. Amalgam's actual scale, measured

The search workload is exponential in shape regardless of the specific game: if the effective branching factor is `b` and search depth is `d`, the raw tree is approximately `b^d`, and even modest values become enormous. That argument does not depend on knowing `b` for Amalgam specifically — but design decisions should be informed by the real number, not a placeholder. This section replaces illustration with measurement.

## 3.1 Method

A small `perft`-style probe (`amalgam-scenarios/examples/perft.rs`: a manual probe rather than a fixture; the `amalgam-sim` criterion benches track the same measurement statistically) loads the built-in `standard` scenario, then repeatedly calls the real `turn::legal_actions` and `turn::apply_action` — no reimplemented logic, no shortcuts — and counts leaves at increasing atomic-action depth. This is the same technique chess engines use to validate move generators, and it doubles here as a first real benchmark number instead of a guess. Re-run it with `cargo run --release --example perft -p amalgam-scenarios`. It also walks the same tree through `SearchPosition` apply/undo, enumerating with `legal_actions_into`, and asserts the two counts are equal, so a run is a cross-check of the search pathway against the client-facing one as well as a measurement.

## 3.2 What was measured

Board and piece scale, read directly from `Board::standard()` and `Rules::standard()`:

```text
board coordinates:        457 total (165 golden)
pieces per side at start: 12  (1 Amalgam, 1 Void, 2 Portal, 2 each of Ruby/Pearl/Amber/Jade)
pieces on board at start: 24
```

Every ability that resolves from a piece pair (Fire, Wave, Sap, Launch) has `eligible_kinds = [<gem kind>, Amalgam]`. Because `count_per_gem_kind = 2` and there is exactly one Amalgam per side, that caps the *eligible* pieces for any one ability at 3 per side, and the eligible *pairs* at 3 — this bound comes from the ruleset, not from the size of `eligible_pairs`'s implementation. Launch's targets are bounded too: `range_normal = 4`, `range_amplified = 6`, one direction per `LaunchOption`, so a single option offers at most 6 targets. These numbers were confirmed against the `launch`/`fire_basic`/`wave`/`sap`/`swap` scenario fixtures directly (`amalgam-scenarios/scenarios/*.json`), not inferred from reading the ability code alone.

First-ply branching from the standard opening, and depth-first node counts (atomic-action depth, fully naive: `GameState::clone()` per node, no reversibility, no pruning, no cache):

```text
first-ply legal actions:  68   (64 Move, 4 Swap, 0 ability actions)

perft(1) =         68
perft(2) =      4,242   (~62x)
perft(3) =    272,956   (~64x)
perft(4) = 17,811,622   (~65x)
```

These are facts about the current ruleset and the placeholder `standard` fixture, measured with the `perft` example; they move when either changes (the fixture is due to be replaced), so re-measure before quoting or relying on them. They are deliberately not pinned by a test (`AGENTS.md`, "Testing requirements"). Throughput is machine-dependent, so quote it from your own run: the clone-per-node method manages millions of nodes per second on a single core.

A crude single-path sample (from each first move, greedily following further available actions rather than exploring exhaustively) found 62 of the 68 first moves resolved the whole strategic turn in 1 atomic action and 6 needed 2. Treat this as a lower bound on how often atomic actions chain within one turn, not the true rate — deeper into a game, with more ability pairs already in play, chaining is plausibly more common, not less.

## 3.3 What follows from this

**The branching factor is large.** Roughly 60–65 per atomic ply from the opening, growing slightly per ply as the perft ratios show — an 8-ply naive search is on the order of 10^14 leaves before any pruning. That strengthens the case for designing for high-throughput search from the beginning; treat the argument in Section 21 below as underselling the problem if it still reads as hedged.

**Move generation dominates raw branching, not ability-pair combinatorics.** 64 of 68 first-ply actions are Move. The eligible-pair caps above (≤3 pairs per ability, ≤6 targets per `LaunchOption`) keep the number of ability options small, so the options themselves are a correctness/branching concern (Section 4, group B) and not what makes an enumeration expensive. Finding the pairs is another matter once it is repeated at every apply, as the turn-end availability check does (Section 22). Nor, as Task 5 then measured (Section 22), is building, allocating and sorting the `Action` list at high node volume, which this paragraph first expected: an enumeration's time at the opening goes into generating the Move destinations themselves.

**A fully naive baseline is already a reasonable place to start.** Millions of nodes/sec with zero optimization, zero reversibility, and a full state clone every node is a real, usable Stage-A number (Section 25), not a guess to beat later. Reversible apply/undo exists (Gate 1) because Section 4 and Section 9 call for it as an architectural foundation, not because it won a benchmark: Task 5 measured it against clone-and-`apply_action` at the standard opening (the `transition/` and `perft/` groups of `engine_throughput`) and the two come out within a few percent of each other there. A scenario-loaded state has no history for `clone` to copy, which flatters the clone path, so that is not the last word; what apply/undo adds beyond raw speed is no per-node position allocation, no history accumulation and a stable identity (Sections 4 and 9). Whether it earns its keep in a real search is still a question for when one exists to measure.

**Atomic-action depth and strategic-turn depth measurably diverge, not just in theory.** The special problem in Section 18 is not a hedge against a hypothetical; it is already visible from the opening position.

---

# 4. Complete concern and requirement inventory

The future implementation should explicitly account for all of the following.

## A. Correctness

1. AI can never create an illegal action.
2. Engine remains the sole authority for legality.
3. Search transitions produce exactly the same resulting positions as normal gameplay.
4. Undo/reversal restores the exact prior search state.
5. Search cannot corrupt normal game history.
6. Terminal outcomes are authoritative.
7. Turn-stage semantics are preserved.
8. Ruleset identity is respected.
9. Position identity is deterministic.
10. Search results are reproducible under deterministic configuration.

## B. Search complexity

11. Branching factor may be large — measured in Section 3; design for the measured number, not for an illustrative estimate.
12. Search depth is complicated by multi-stage turns.
13. Ability actions can create many candidate atomic actions, but the count per ability type is tightly bounded by the ruleset (≤3 eligible pairs; Section 3.2) — this is a correctness/enumeration concern, not an algorithmic-complexity one.
14. Jade Launch expands options across multiple targets, bounded at ≤6 per option (Section 3.2).
15. Some abilities examine piece pairs and board geometry.
16. A single strategic turn may span multiple atomic actions.
17. Raw action depth therefore cannot automatically be treated as ordinary "turn depth."
18. Transpositions are likely to matter.
19. Move ordering is likely to matter substantially.
20. Search reduction is more valuable than blindly maximizing raw node speed.

## C. State performance

21. Avoid allocating a complete `GameState` per search node if this becomes expensive — the naive-clone throughput measured in Section 3.2 (and tracked by the `amalgam-sim` benches) is the baseline to beat, not an assumption of expense.
22. Avoid copying authoritative history through the search tree.
23. Support reversible transitions.
24. Support incremental position hashing.
25. Keep search-local state separate from persistent gameplay state.
26. Make room for incremental evaluation data.
27. Avoid forcing high-level AI code to manipulate engine internals directly.
28. Avoid making the optimized search state a second rules engine.

## D. Action generation

29. `legal_actions()` remains the semantic source of truth.
30. Search should not reimplement movement or ability legality.
31. Repeated allocation/sorting of rich `Action` values was the suspected hotspot; profiling it (Task 5, Section 22) found movement destination generation dominating an enumeration instead, with building, allocating and sorting the `Action` list a small share.
32. The architecture must permit reusable action buffers.
33. The architecture must permit a compact search action representation if required.
34. Public/client `Action`, canonical notation, and internal search representation are three distinct granularities (see `AGENTS.md`, "State identity and replay") and must remain semantically equivalent where they overlap.
35. Conversion should be centralized rather than duplicated.

## E. Evaluation

36. Evaluation must be independent of search.
37. Evaluation must not mutate state.
38. Terminal scoring must dominate heuristic scoring.
39. Feature components should be independently testable.
40. Evaluation should eventually support incremental updates.
41. Evaluation should be replaceable without modifying search.
42. Evaluation diagnostics should expose feature contributions.

## F. Transposition/caching

43. Position keys must include all search-relevant state.
44. History must not affect position identity.
45. Ruleset identity must scope cached results.
46. Hash collisions must be treated as possible.
47. Entries need depth and bound information.
48. Best-action information should be available for ordering.
49. Table replacement policy should initially remain deterministic/simple.
50. Search should not depend on a cache for correctness.

## G. Determinism

51. Stable action ordering.
52. Stable tie-breaking.
53. Explicit random seeds if randomness is introduced (only ever at the bot/policy level — the ruleset itself has none; see `AGENTS.md`, "Purity, determinism, and AI readiness").
54. Reproducible scenario starts.
55. Reproducible search configuration.
56. Reproducible benchmark runs.

## H. LLM maintainability

57. Each layer should have one clear responsibility.
58. Dependencies should point downward.
59. A bug should be fixed at the lowest layer responsible for it.
60. Higher layers must not contain workarounds for lower-layer bugs.
61. Layers should have frozen/narrow contracts.
62. Each layer needs focused tests before higher layers depend on it.
63. Optimized implementations should have reference/oracle tests where practical.
64. Agents should receive small, bounded implementation tasks.
65. AI strategy must not leak into the engine.
66. Search improvements must not silently alter rules.
67. Evaluation changes must not require search changes.
68. Performance changes must not require gameplay changes unless the underlying engine contract is genuinely insufficient.
69. Invariants that are cheap to express in the type system should be, rather than documented and hoped for (Section 7).

## I. Future extensibility

70. The AI should support later stronger search without redesigning the player boundary.
71. A learned evaluator should eventually be replaceable for the classical evaluator.
72. Self-play should reuse the same headless simulation system.
73. Networked play should still use authoritative actions.
74. Future rulesets must not invalidate cached results silently.
75. Search configuration should be serializable/reproducible for benchmark records, via wrapper types owned outside `amalgam-engine` (see `AGENTS.md`, `amalgam-engine` purity).

## Where each group is addressed

This inventory is a checklist, not just a list — each group maps onto specific gates and sections so coverage can be audited rather than assumed:

```text
A. Correctness            -> Gate 1, Gate 2; Section 20 (reference implementations)
B. Search complexity      -> Section 18 (multi-stage turns); Gate 3
C. State performance      -> Section 9 (Layer 1); Gate 1
D. Action generation      -> Section 10 (Layer 2), Section 22; Gate 2
E. Evaluation             -> Section 12 (Layer 4); Gate 3, Gate 5
F. Transposition/caching  -> Section 14 (Layer 6); Gate 4
G. Determinism            -> Sections 9-11; Gate 1, Gate 3
H. LLM maintainability    -> Section 7, Section 30; all gates
I. Future extensibility   -> Section 31 (crate structure); Gate 5, Gate 6
```

If a task in Section 33 claims to close a gate, it should be checked against the relevant group above, not just against the gate's own short bullet list.

---

# 5. What should NOT be engineered

The architecture should remain intentionally small.

Do not create abstractions merely because they sound reusable.

The following are **not initial requirements**:

- custom allocator;
- SIMD evaluator;
- GPU search;
- distributed search;
- neural network;
- reinforcement-learning framework;
- plugin architecture for arbitrary search algorithms;
- lock-free transposition table;
- custom serialization protocol for internal search nodes;
- dozens of interchangeable strategy interfaces;
- generic game-engine framework;
- universal tree-search abstraction intended for other games;
- generic typestate machinery for turn/search state purely for type-safety's sake (Section 7 explains why this specific temptation is worth naming).

Amalgam is the target.

Generalize only where the abstraction materially improves Amalgam's architecture.

---

# 6. Core architectural principle

The AI should be a vertical stack of small, independently replaceable capabilities.

Conceptually:

```text
Player / Bot
      |
      v
Search Policy
      |
      v
Search Algorithm
      |
      +----------------+----------------+
      |                |                |
      v                v                v
 Move Ordering     Evaluation     Transposition Table
      |                |                |
      +----------------+----------------+
                       |
                       v
                Search Position
                       |
                       v
              Engine Search Boundary
                       |
                       v
                Authoritative Engine
```

The arrows represent dependency direction.

Higher layers consume lower-layer contracts.

Lower layers never know about higher-level strategy.

---

# 7. Compiler-enforced discipline for the search layer

Everything below this point is subject to one cross-cutting rule: **in this specific part of the codebase, prefer making an invariant impossible to violate over documenting it**, more aggressively than the rest of the project has needed to so far.

## 7.1 Why this layer specifically

Every other layer in this project has a cheap failure mode: a rules bug fails a test, a CLI bug is visibly wrong output, a GUI bug is a visibly broken frame. The search layer's failure modes are different in kind. A broken `undo` does not crash — it leaves the position subtly wrong for every node explored afterward, in a tree the developer never inspects node-by-node. A hash that drifts out of sync with the pieces it describes does not crash either — it corrupts transposition lookups silently, and the visible symptom, if there is one, is a bot that plays a bit worse for reasons nobody can point to. These bugs are also unusually hard to catch by review: they are frequently introduced by code whose whole purpose is a performance-motivated shortcut, which is exactly the code an agent (or a human) is least likely to re-derive from first principles on every pass. This combination — expensive to have, hard to notice, easy to reintroduce — is the reason to spend type-system effort here that would not be worth spending on, say, a CLI command handler.

This is not a new philosophy for the project; it is the existing one, applied harder. `GameState`'s `pub(crate)` fields plus its narrow `editor_*` escape hatch already make "you cannot mutate state except through the validated funnel" a compiler fact rather than a convention (`AGENTS.md`, `amalgam-engine`). `turn::apply_action`'s match over `Action` has no wildcard arm, so adding a variant is a forced compile error at every call site rather than a silent gap — preserve that specifically for `Action`, `TurnStage`, and any new search-facing enum. The search layer should do more of this, not something different.

## 7.2 Concrete techniques, in order of how cheaply they pay for themselves

**Unforgeable undo tokens.** Have the reversible-apply operation return a value that only the matching undo operation can consume, and mark it `#[must_use]` so that forgetting to undo is a compiler warning instead of a runtime hope. A lineage-and-generation check on undo (the token records which position issued it and that position's generation at creation; undo asserts both still match) turns "undo called out of order", or a token handed to the wrong position, from silent corruption into a loud, immediate panic — in every build, as `SearchPosition` does it — cheap to add, and it converts exactly the failure mode Section 7.1 describes into one that cannot pass unnoticed.

**A newtype for any dense board index.** If Section 23's board-geometry precomputation happens, give the dense index its own type, distinct from `Coord`. A raw `usize`/`u16` index and a graph coordinate should never be swappable at a call site by accident; a newtype makes that a type error instead of a logic bug that only manifests on specific inputs.

**Hash maintenance behind the same door as the mutation it describes.** If Layer 3's incremental hash exists, do not expose "mutate the pieces" and "update the hash" as two calls a caller could reorder or forget one of. One method does both, and the primitive that does only the first is not `pub` outside that method — the same shape `GameState` already uses for its own mutation funnel, extended one layer up.

**No wildcard arms on core enums.** Already true of `turn::Action` in the engine; keep it true of any new `SearchAction`, and of `TurnStage` if the search layer branches on it. This is close to free and converts "we added a variant and forgot a call site" from a runtime gap into a compile error everywhere that matters.

**One non-bypassable conversion path.** Layer 2 already requires one authoritative `Action`-to-`SearchAction` (and back) conversion. Reinforce it structurally: do not derive traits or expose constructors that let a `SearchAction` be assembled from raw parts anywhere else. If the only legal way to get one is through the conversion function, "did this action skip validation" is not a question that needs re-answering at every use site.

## 7.3 Where this stops

This cuts the other way too. Do not reach for elaborate generic typestate machinery — encoding `TurnStage::Start` / `PostPrimary` / `PostLaunch` as distinct marker types with generic transitions between them, for example — merely because it is more type-safe in principle. If enforcing one invariant that way means an unrelated small change now has to touch generic bounds across the layer, it has traded a correctness-drift risk for a maintenance-drift risk, and Section 30's Rule 6 ("keep diffs local") is the one actually in tension with it.

The test for any specific invariant is: **can this be made a compile error for close to zero added complexity?** If yes, type it — the four techniques above all clear that bar cheaply. If enforcing it properly would need real type-system machinery (associated-type state machines, phantom-type generics threaded through public APIs), that is a signal to fall back to a runtime assertion instead — a `debug_assert!` comparing an incremental hash against a fresh recompute (already called for in Section 11 and Section 20) is the right-sized tool for an invariant that doesn't clear the bar.

---

# 8. Layer 0 — Authoritative Engine

Existing `amalgam-engine`.

It owns:

- rules;
- legality;
- state semantics;
- turn sequencing;
- abilities;
- movement;
- attacks;
- wins;
- canonical actions;
- authoritative gameplay history.

AI does not own any of these.

**Invariant:**

> If the AI proposes an `Action`, the engine remains responsible for determining whether it is legal and for applying its authoritative consequences.

---

# 9. Layer 1 — Search Position / Reversible State

This is the first genuinely new foundation.

**Status: built.** `SearchPosition` (`amalgam_engine::search_position`) is this layer's contract: its module docs hold the full contract, and `AGENTS.md` ("amalgam-engine") records the rules a later change must not break. This section keeps the rationale.

Its purpose is:

> Provide a high-throughput, search-safe representation of an engine position.

It should support:

```text
position
    -> legal search actions
    -> apply
    -> undo
    -> position identity
```

### Required properties

- no persistent gameplay history in the hot path;
- reversible mutation;
- deterministic identity;
- equivalent semantics to `GameState`;
- efficient copying only where explicitly useful;
- no AI strategy.

### Important architectural decision

The search state will likely need cooperation from `amalgam-engine`, because the engine currently owns the private mutable fields required to perform authoritative state transitions.

Do **not** expose `GameState` internals publicly merely to make AI implementation easier.

Instead, introduce the smallest engine-owned search/reversible-state contract necessary.

Possible shape:

```text
Engine Position
    |
    +--> read position
    +--> generate legal actions
    +--> apply reversible transition
    +--> undo reversible transition
    +--> expose stable identity
```

The exact Rust API should be chosen during implementation, but the responsibility belongs conceptually at the engine boundary. When choosing it, apply Section 7.2's undo-token pattern: `apply` returning a `#[must_use]` token that only the corresponding `undo` accepts is a natural fit for exactly this API, and is cheap to add from the first version rather than retrofitted later.

This is an architectural foundation, not an AI heuristic.

---

# 10. Layer 2 — Action Generation

The engine remains responsible for semantic legality.

The search-facing action generator should eventually support efficient enumeration without requiring every node to construct unnecessary long-lived objects.

Start with a correctness-first implementation using existing engine actions where practical.

Then provide a path to:

```text
reusable action buffer
```

and, if profiling/search measurements justify it:

```text
compact SearchAction
```

### Important distinction

A compact search action is an optimization of representation.

It is **not** an independent legality system.

There must be one authoritative conversion/validation path (Section 7.2), and it is a third, distinct granularity alongside canonical notation (a complete turn) and `turn::Action` (one atomic action) — see `AGENTS.md`'s "State identity and replay" section for the full three-way distinction. Do not let `SearchAction` and `turn::Action` blur into "the same thing under two names"; the conversion function is what keeps them honestly separate.

### Enumeration pathway: built as `legal_actions_into`

**Status: built, without the compact action.** `SearchPosition::legal_actions_into(&mut Vec<Action>)` is the search-facing pathway: exactly `turn::legal_actions`' list, in the same canonical order, written into storage the caller keeps. The two run one implementation (`turn::legal_actions_core`, the shape `apply_action` has over `apply_action_core`), so there is nothing to reconcile between what a client is offered and what a search explores. `AGENTS.md` ("The search boundary") states the contract, and `search_position/enumeration_tests.rs` and `amalgam-scenarios/tests/search_position_equivalence.rs` pin it. A search lists with `SearchPosition::list_legal_actions` instead, the stamped form of the same pathway: the same list into an `ActionList`, which lets `apply_listed` skip the option re-check (Section 22). The compact `SearchAction` above is deliberately not built: Task 5's profile (Section 22) shows that the representation of `Action` is not where an enumeration's time goes, so it waits for a search that consumes it and a measurement that justifies it.

---

# 11. Layer 3 — Position Identity

Position identity should be independently testable.

The identity must include every property that can change future legal moves or outcomes.

At minimum, current architectural thinking requires:

- board pieces;
- side to move;
- turn stage;
- moved-coordinate context;
- setup state while setup is relevant;
- phase.

It should exclude:

- history;
- presentation;
- irrelevant round counters.

Ruleset identity must be scoped separately.

Conceptual TT key:

```text
(rules_id, position_identity)
```

### Incremental identity: built as `SearchKey`

**Status: built.** `SearchPosition::key()` returns a `SearchKey`, maintained incrementally at the mutation door and checked against a from-scratch recompute (`recompute_key()`). Its hot path covers `Phase::Playing` state only, and `GameState::position_hash()` stays the frozen, fully recomputed replay identity. `AGENTS.md` ("State identity and replay") states the contract, and `search_position/identity.rs` holds the definition. One deviation from the technique this section originally described: each key is derived on demand by a bijective mixer over tagged inputs rather than looked up in a precomputed random table, because a table needs a dense coordinate index shared across the engine, which does not exist yet as one type (Section 23 says what dense lookups there are). Replacing the derivation with a table later is an internal change behind `piece_key`, and it is not worth doing yet: a one-off release-build measurement (one core, standard opening) put `piece_key` at a few nanoseconds, and the whole identity upkeep (about four `piece_key` calls plus the small turn-context mix per `apply` and `undo`) at well under 1% of an `apply`+`key()`+`undo` cycle, which is itself a fraction of one `legal_actions` call. A table would recover a fraction of a percent while requiring the dense coordinate index (Section 23). Re-measure (time `piece_key` in a tight loop, and an `apply`+`key()`+`undo` cycle over the opening's legal actions) after the costs in Section 22 have shrunk by an order of magnitude, because identity's share only grows as those shrink.

Keep hash maintenance behind the same mutation entry point as the piece data it describes (Section 7.2) — never a second call a caller could forget to make alongside the first.

A full recomputation function should remain available for testing.

Tests should compare:

```text
incremental hash
==
freshly recomputed hash
```

after arbitrary legal transition sequences and undo sequences.

---

# 12. Layer 4 — Evaluation

Evaluation is a pure function:

```text
position + perspective -> score
```

It should not know about:

- alpha-beta;
- transposition tables;
- GUI;
- player policy;
- search depth.

Initial feature families may include:

- material;
- mobility;
- goal progress;
- tactical threats;
- immediate opportunities;
- ability availability;
- positional structure;
- turn-stage value.

Do not prematurely encode dozens of finely tuned weights.

Start with a small interpretable evaluator and preserve feature-level diagnostics.

### Grounding the feature families in Amalgam's actual rules

The list above is deliberately generic — designing the real evaluator is Gate 5 work, not now — but a few concrete, verified facts about the ruleset are worth having on hand before that work starts, since they change how naturally some of these features map onto real pieces:

- `Amalgam` is `wildcard_kind`: it is the one piece kind listed in every ability's `eligible_kinds` (Fire, Wave, Sap, and Launch each pair a gem kind with Amalgam), so a single Amalgam is simultaneously leverage for all four ability types. "Material" and "ability availability" should weight it distinctly from a gem piece rather than folding it into one generic "piece value" table.
- `Void` is `goal_kind`. The ReachedGoal win condition is: a side's Void occupies `Rules::goal_coord(side)`, which is a **fixed** coordinate — wherever the opponent's Amalgam started at setup (`Rules::goal_coord` derives it from `setup.fixed_pieces`, not from the Amalgam's current position). "Goal progress" is therefore a cheap, well-defined distance-to-a-fixed-point computation for exactly one piece per side, precomputable once per `Rules`, not a vague positional heuristic.
- Because eligible pairs per ability are capped at 3 (Section 3.2), "ability availability" as a feature has a small, enumerable domain per side per ability type — it does not need an open-ended search of the board to evaluate cheaply.

**Status: baseline built.** `BasicEvaluator` (`amalgam-ai/src/eval.rs`) is the Gate 3 evaluator: material by role -- a gem, the wildcard, the goal piece and an elimination-exempt piece weighed separately, found through `Rules` and never by matching on a kind -- plus how far each side's goal piece is from its goal, with a per-feature `Breakdown` for diagnostics. Its weights are unvalidated placeholders; tuning is Gate 5. The contract an evaluator must keep (pure, antisymmetric, independent of enumeration order, role-based) is in `AGENTS.md` ("amalgam-ai").

### Future optimization

The evaluator should be designed so that incremental feature maintenance can be introduced later without changing its public conceptual contract.

---

# 13. Layer 5 — Move Ordering

Move ordering answers only:

> In what order should these already-legal actions be searched?

It must not determine legality.

Initial ordering can use:

1. transposition-table best action;
2. obvious tactical wins;
3. strong tactical actions;
4. previous search information;
5. deterministic fallback order.

Ordering heuristics must never be required for correctness.

Built so far (Section 25, Stage C): killers and history -- item 4 -- which carry nearly all of the measured gain; the table's move (item 1) was measured once the table existed and left out (Section 14).

---

# 14. Layer 6 — Transposition Table

The transposition table answers:

> Have we already searched this position deeply enough to use that result?

Minimum entry:

```text
key
depth
score
bound
best_action
```

Bound types:

```text
Exact
Lower
Upper
```

Initial implementation should be simple and deterministic.

Do not build a sophisticated concurrent cache before single-threaded behavior is understood.

The table must be an optimization:

> A cache miss may make search slower; it must never make the result incorrect.

**Status: built** (`amalgam-ai/src/table.rs`; its durable rules are in `AGENTS.md`, "amalgam-ai"). It departs from the entry above in storing no `best_action`: on the ordered search, trying the stored move first visited 5% to 7% more positions at depths 4 to 6, and trying it after the killers made no difference. Try it again if ordering changes a great deal. The table lives inside one search, so it is not keyed by ruleset.

---

# 15. Layer 7 — Search Algorithm

Correctness comes before algorithm style. For the first reference implementation, prefer fixed-root-perspective minimax with max/min selected from `side_to_move()`. The production Gate 3 implementation should use alpha-beta and must be checked against that independent reference on shallow positions. If production uses side-to-move-relative negamax instead, it must negate the score and transform the alpha-beta window only when the resulting position changes sides; same-player continuation actions recurse without a sign flip.

Then, in the order Section 25 sets from what was measured:

```text
Move ordering (killers, history)
Iterative Deepening
```

Then, based on measured search behavior:

- stronger move ordering;
- principal variation tracking;
- aspiration windows;
- tactical extensions;
- selective reductions;
- additional pruning where game semantics justify it.

Do not import chess-specific pruning techniques automatically.

Every pruning technique must be proven safe for Amalgam's rules.

---

# 16. Layer 8 — Search Policy

The search algorithm should not decide how the bot is configured.

A policy layer can eventually specify:

```text
time budget
node budget
depth limit
evaluator
search mode
random seed
```

This lets the same search implementation serve:

- tests;
- benchmarks;
- weak/strong bot levels;
- analysis tools;
- self-play.

---

# 17. Layer 9 — Player/Bot boundary

The game-facing interface should be very small.

Conceptually:

```text
GameState
    |
    v
Bot
    |
    v
Action
    |
    v
Engine validation/application
```

The game/client should not know how the bot works.

Potential implementations:

```text
Human
RandomBot
SearchBot
FutureLearnedBot
```

All ultimately produce an engine action. Before substantial Gate 3 work, choose and document the smallest interface needed by both the search tests and the existing headless match runner. Keep the engine authoritative: a bot may choose from the root's canonical legal-action list or search through `SearchPosition`, but must return an action that maps back to a currently legal root action. Do not place AI strategy in `amalgam-engine`, and do not introduce GUI/client dependencies into the AI layer. If the existing `amalgam-sim::Player` trait is used directly, check the dependency direction deliberately; a thin adapter at a higher layer is also valid.

**Decided.** The interface is a plain function, `search`, and the adapter to `amalgam-sim`'s `Player` sits above both crates, so neither depends on the other: see `AGENTS.md` ("amalgam-ai"). `RandomBot` above remains a possible implementation, not a type that exists; Task 6 says why. A client that lets a person play the search has the same shape one level up: a driver above `amalgam-ai` and `amalgam-client`, with the search kept off `EngineClient` (`AGENTS.md`, same section). What the driver asks `amalgam-ai` for is a level, which is a Section 16 policy; and a client wants a bounded answer time, which Gate 4's budgets give it and a depth alone does not.

---

# 18. The special problem: multi-stage turns

This must be solved before advanced search tuning, and it is not hypothetical — Section 3.2's measurement already shows atomic-action chains of length 2 occurring from the opening position.

Amalgam does not have a simple:

```text
one action = one turn
```

model.

The current engine has stages such as:

```text
Start
PostPrimary
PostLaunch
```

and actions can lead to:

- another available action;
- a forced turn end;
- a win;
- an opponent turn.

Therefore the search tree must distinguish at least:

### Atomic action depth

One engine `Action`.

### Strategic turn depth

One completed player's turn / decision cycle.

Gate 3 should retain atomic `turn::Action`s as tree edges because that matches the engine boundary, but its recommended nominal depth unit is completed player turns, as specified below. Do not use the phrase 'atomic-action search' without distinguishing edge granularity from the depth unit. The current opening-position probe shows why the distinction matters: 68 root actions (64 `Move`, 4 `Swap`, no abilities) and a coarse, single-path sample in which 62 first actions completed the turn and 6 required a second atomic action. That sample is illustrative, not an exhaustive estimate of all positions or of how often chains occur in midgame.

This selectivity does **not** require a composite “whole-turn action” representation in Gate 3. Keep atomic engine actions as the tree edges; they preserve the shared authoritative rules and avoid introducing a second legality/enumeration model. The recommended nominal depth unit is a **completed player turn / side-to-move transition**, not an atomic action: actions that leave the same player with further choices keep the same remaining turn depth; decrement only when the engine actually changes `side_to_move()`. Return terminal scores before applying this rule, because a winning action does not end the final turn or change the side. This means a primary action plus optional follow-ups is searched as one player's turn, but without precomputing or packaging every possible sequence into a compound move. A root that starts mid-turn should have explicit semantics too (recommended: depth counts completed turn boundaries from that root, so it first completes the current partial turn). If an implementation instead chooses atomic-action depth, it must use and test an explicit turn-completion extension rather than silently evaluate mid-turn leaves. Compare both completed-turn counts and atomic-action/node counts in tests and benchmarks.

Move ordering is related but separate. Ordinary depth-first search already follows one branch before trying its siblings; ordering controls **which** branch alpha-beta sees first, and therefore how many cutoffs it may obtain. Prefer moves with evidence of value (a transposition-table or previous-iteration best move when available, immediate wins, forced defenses, captures/eliminations, and concrete goal progress). “Allows a longer same-turn chain” may be a useful tie-breaker or feature, but must not be treated as proof that a move is better or used to omit shorter branches. Gate 3 needs deterministic, correct baseline ordering; stronger ordering belongs with Gate 4 measurements.

However, benchmarks and bot configuration must not pretend that:

```text
depth 6
```

means the same thing as six ordinary board-game turns.

This needs explicit documentation and tests.

---

# 19. Search state and normal game state

Normal gameplay needs:

```text
GameState
+ authoritative history
+ replay semantics
```

Search needs:

```text
SearchPosition
+ reversible mutation
+ no persistent history
```

They must represent the same rules.

The goal is not two rule engines.

The goal is:

```text
same semantics
        |
   +----+----+
   |         |
normal     search
execution  execution
```

Where practical, the normal path remains the reference for correctness.

---

# 20. Reference implementations are encouraged

For performance-critical components, retain a simple oracle during development.

Examples:

```text
Reference transition
        vs
Optimized reversible transition
```

```text
Freshly recomputed hash
        vs
Incremental hash
```

```text
Reference action enumeration
        vs
Optimized enumeration
```

The optimized implementation can then be tested against the simple implementation.

`GameState::validate(&rules, &board)` already exists in the engine as a cheap sanity check (see `AGENTS.md`, "amalgam-engine") — reuse it in round-trip tests (apply a sequence, undo it, assert the result still validates and matches the start) rather than writing a second validator for search state specifically.

This is particularly important for LLM-assisted development because it gives future agents a concrete correctness target while optimizing internals.

---

# 21. Performance architecture: what is required now

The following should be considered architectural requirements rather than optional future optimizations:

### Required

- reversible transitions;
- search-local state;
- no history accumulation;
- incremental position identity;
- reusable action-generation pathway;
- ability to use compact search actions;
- incremental-evaluation-compatible design;
- deterministic ordering;
- transposition-table-compatible identity;
- headless simulation;
- search diagnostics;
- explicit search budgets.

### Not required immediately

- custom allocators;
- SIMD;
- multithreading;
- distributed search;
- GPU;
- lock-free structures;
- exotic memory packing.

This gives us a fast foundation without building machinery that we have no evidence we need.

---

# 22. Action-generation performance deserves special attention

This is where the engine side of a search spends its time, and it has been measured twice, with different answers that are worth keeping side by side. Task 5 profiled one enumeration at the standard opening and found the cost in generating each piece's movement destinations, not, as this section first expected, in building, allocating and sorting the `Action` list. A profile of whole searches then found the other half: most nodes of a fixed-depth search are horizon leaves, applied and evaluated and never enumerated, so in a depth-3 search applying an action costs about as much as listing the actions (and in the ordered prototype below still more than half as much), and the largest single cost was the standard library's default hasher. What that led to is built and described below. The same profiles say what is left and in what order, and the largest item is not where either measurement first looked: it is the check, at the end of every apply, for whether any ability is available. Ability-pair combinatorics are cheap inside one enumeration (Section 3.3); finding the pairs is not cheap once it is repeated at every apply.

The current engine's public `legal_actions()` builds rich `Action` values, including expanded launch targets, and sorts the result for deterministic output.

That is excellent for correctness and client behavior.

But search may call equivalent logic millions of times — at the naive clone-per-node rates measured in Section 3.2 (millions of nodes/sec), a search that also evaluates and orders at every node will call this path at a comparable rate.

The eventual architecture should therefore permit:

```text
SearchActionBuffer
```

rather than requiring:

```text
allocate Vec<Action>
construct rich options
clone nested option data
sort everything
discard
```

at every search node.

**Status: built, as an `ActionList`.** The reusable buffer exists, and so does the trusted way to apply from it. `SearchPosition::legal_actions_into` fills a caller-owned `Vec<Action>`, cleared and refilled in place with its capacity kept (Section 10). A search uses the stamped form of the same call: `list_legal_actions` fills an `ActionList`, which reads as a slice of the same canonical list and remembers which state of the position it was made in, and `apply_listed(&list, index)` applies one entry through the engine's own transition core, skipping only the re-check that the option is currently available, because the list is the proof that the position offered it (`AGENTS.md`, "The search boundary"). Nothing outside the module that owns `ActionList` can make a list say what the position did not offer, and `apply_listed` panics in every build on a list that is stale, foreign or never filled and on an index past its end; a debug build runs the skipped check anyway, so every test that applies from a list re-proves the claim that made the check unnecessary. A separate `SearchActionBuffer` type was not needed. What the fill still does is build the rich `Action` values, and the measurements below say that is not the part to remove.

**Where the cost sat first** (measured by Task 5, with the `enumeration_components` and `legal_actions*` groups of `amalgam-sim/benches/engine_throughput.rs`, before any of the changes described below; a release-build snapshot from one machine, so trust the proportions over the absolute times and re-measure before relying on them):

- **Movement dominates.** At the standard opening, `available_moves` is about 85% of one enumeration, and working out each own piece's destinations (`movement::legal_destinations`, which returns a fresh `HashSet<Coord>` per piece per call) is about 70% by itself: on the order of a microsecond or so per piece. The five ability queries together are under 10%; building the `Action` values, the final sort and the copy into the caller's list make up the rest, also under 10%. What inside `legal_destinations` the time went to was not separated then. The whole-search profile below did, at least to this extent: hashing, in its board and piece lookups and in the per-call set it builds, was most of it, and the dense lookups of Section 23 have since removed the lookup part.
- **The pathway is a small win, larger on small positions.** `legal_actions_into` against `legal_actions`, and against copying the position out to a `GameState` first, is indistinguishable at the standard opening, where movement swamps everything, a few percent faster (close to the noise) at `fire_basic_pair_standing`, and roughly 8-14% faster at the small mid-turn positions (`post_primary_stage`, `post_launch_stage`), where the per-call costs it removes are a larger share. That is the size to expect from dropping one list allocation and one state copy; it is not the speedup the work above is for.
- **The final sort is not the cost.** `legal_actions_core` still sorts once at the end, because the order it pushes in differs from `Action`'s derived `Ord` (Move, Swap, Fire, Wave, Sap, Launch, EndTurn against Move, Swap, Launch, Fire, Wave, Sap, EndTurn), but it is a small part of the remainder above, which is under a tenth of an opening enumeration in total. It was made an unstable sort (the same result, no scratch allocation) rather than restructured. Each `available_*` helper still allocates and sorts its own `Vec`; that cost is inside the movement and ability-query shares above, not separately visible.
- **Launch expansion** clones the whole `LaunchOption`, including its `targets: Vec<Coord>`, once per target: quadratic allocation for linear data. It is bounded small (at most 6 targets, Section 3.2) and does not show in the profile; leave it until something does.

**What whole searches showed.** The shape of the tree explains the profile. A depth-3 search from a position ten random plies into the standard opening (`3:10:1` in the notation of the `search_speed` example, below) visits 72,572 nodes, 66,525 of them horizon leaves. A leaf is applied and evaluated and never enumerated, so only the other 6,047 nodes are listed, while 72,571 applies reach every node but the root. One enumeration costs about as much as eleven and a half applies, and the search makes twelve applies for each enumeration: applying costs the search about as much as listing, and the evaluator, which runs once per leaf, is a sixth of the instructions. An outside review of the same code, on its own positions, found the same shape. What dominated both, before anything below, was the default hasher (SipHash) on `Coord` keys: over half of all the instructions, spent on "what stands here?" and "is this on the board?" and on the sets `legal_destinations` builds.

**What was built because of it.** Two engine changes, neither touching a public type, each held to the validating path by the reference-equivalence tests (`AGENTS.md`). The first is the stamped fast path above: skipping the re-check removes a second run of the option enumerators from every apply. The second is Section 23's dense lookups, for board membership and for the piece at a square. Measured on identical search trees (the same nodes, cutoffs and score, minimum of several alternating runs, one machine, the nine searches of the `search_speed` example's default corpus), the fast path alone made the search about 1.5 times faster and the two together about 2.1 times faster; counted in instructions on `3:10:1`, 2.17 times fewer. The two measures agree closely enough here that an instruction count, which does not drift, is a fair check on a change.

What they could not touch is whatever never depended on those lookups. The share of each line below is of all instructions, "Gate 3" is the code before these changes and "now" is the code after them:

```text
                                 Gate 3    now      now, ordered prototype
whole search (instructions)      3,479 M   1,607 M  1,302 M
enumeration                      34.8%     39.1%    43.4%
  movement destinations (1)      54.5%     25.6%    28.7%
apply                            55.8%     40.8%    27.2%
  ability check after apply      15.9%     31.4%    20.9%
    pair finding inside it        9.7%     20.8%    15.1%
evaluator                         7.4%     16.1%     8.4%
default hasher, all key types    57.5%     23.5%    21.3%
```

Shares are inclusive, so rows nest and overlap and do not add up. (1) In the Gate 3 column `legal_destinations` was also called from each apply of a Move, to re-check it. The first two data columns are one depth-3 alpha-beta search in canonical order from a ten-ply playout of the placeholder `standard` fixture (`3:10:1`), measured with `valgrind --tool=callgrind`, which counts instructions. The last column is a depth-4 search of the opening in a scratch prototype of Gate 4's ordered search (iterative deepening, an exact-depth table, the table's move, killers and history) that is not in the repository: the shape to expect once ordering exists, with the caveat that the prototype's own sort of the moves takes about 15% of its instructions, an artifact of how it sorts, which makes every other share in that column smaller than it would be without it. In absolute terms the ability check fell by under a tenth, the pair finding by under 2% and the evaluator not at all, which is why each is now a larger share of a smaller whole.

**What remains on the engine side, in order.** Every item waits for a profile of the *ordered* search, judged against the search benchmark (Section 27), because ordering (Section 25, Stage C) is worth some 300-fold in nodes at depth 4, summed over the positions measured (from about 3-fold to over 1,000-fold one position at a time), where no item here can be worth more than its share in the table, and because it changes the mix.

1. **The ability check after an apply** (`finish_action`: 31% of the leaf-heavy profile, 21% of the ordered one). After every Move, Swap or Launch the engine decides whether the turn ends by asking whether any of the four abilities is available (`any_ability_available`), and answers by building each ability's whole option list and discarding it. The pair finding inside it (`eligible_pairs`: 21%, 15%) scans every piece on the board once per ability, four times per apply, and the cost is that scanning, not allocation: preallocated buffers recovered about 1% here, and an outside prototype that put the pair list on the stack reported a few per cent. Two changes are expected to matter, both internal and both to be checked against the validating path: gather the mover's pieces of the four abilities' eligible kinds once per apply and share them across the abilities, and replace the option lists by an existence query that shares the option-building code through a visitor, so that there is still one copy of the rules. The first is expected to recover on the order of a tenth of all instructions; that is an estimate from the shape of the profile, not a measurement. A cheaper idea is a trap: skipping an ability's check when the piece that just moved could not take part in it. Each ability asks "did a member of the pair just move, or did an amplifier (a Void) land where the geometry makes it count?"; Launch alone asks a third question, whether the piece just beyond the pair's end -- the piece that would be launched, of any kind and either side -- is the one that moved (`abilities/launch.rs`). A guard on the moved piece's kind is therefore sound for Fire, Wave and Sap and wrong for Launch, and a test that only ever moves eligible pieces cannot tell.
2. **Movement destinations** (`legal_destinations`: 26%, 29%), still the largest part of an enumeration. What is left in it is mostly the per-call `HashSet<Coord>`: inserting into it and growing it are 9% of the leaf-heavy profile in hashing alone, before the allocation and the golden-line walking beside it. A prototype that returned a `Vec<Coord>` instead was worth about 6% on the leaf-heavy search and 15 to 20% on the ordered one, from one noisy measurement. `legal_destinations` is a public function that returns the set, so the change is a crate-private core that fills a reusable buffer with the public function a thin wrapper over it, the shape `legal_actions` has over `legal_actions_core`. It rewrites the movement core, so the movement tests and the enumeration corpora must stay exactly as they are.
3. **The small sets and maps a `Rules` carries** (about 10% of the leaf-heavy profile, in hashing alone). Asking which kinds are immune, restricted, exempt or amplified hashes a `PieceKind` (7.6%, from `legal_destinations`, `check_win`, `attack_targets`, `MovementRules::phase_rule_for` and `swap_options`), and asking a side's goal square hashes a `Side` (2.5%, from `reached_goal` and `Rules::goal_coord`). A crate-private table compiled once from a `Rules` and indexed by kind and side removes both without changing a public type.
4. **The evaluator** (16%, 8%). `BasicEvaluator` recomputes from the pieces at every leaf. Its share is large because a depth-3 search is nearly all leaves, and it was half as large in the ordered prototype. Section 24's incremental design is the way, when a profile of the ordered search says so.
5. **Smaller costs, each bounded.** `TurnContext::moved` is a `Vec<Coord>` allocated at each Move and copied into each undo snapshot, and `any_ability_available` clones it again; `Action::Launch` clones its whole option per target (at most 6); the golden-line neighbour table is still a `HashMap` (about 2% in a prototype); and `PieceMap` still writes its `HashMap` on every place and remove (about 3.6% in hashing), because `GameState::pieces()` returns it, so that one belongs with item 6. Take the others when a profile of the ordered search shows them.
6. **The hasher, which is the owner's decision.** Replacing the default hasher with a faster one across the engine's maps and sets removes most of the hashing above in one stroke: an outside prototype did, with a trusted apply and a stack-based pair list, and reached about 2.3 times the Gate 3 speed in the same sitting, where the changes built here reach about 2.1 times. It also changes the public type behind `GameState::pieces()` and the `Rules` set fields, which clients and scenarios read, and a fixed hasher makes a map's iteration order repeat from run to run, which removes some of the randomness that the order-independence tests lean on (`the_answer_does_not_depend_on_the_order_the_pieces_were_inserted_in`). Items 1 to 3 remove the same hashing without changing a type, but their total has not been measured.

**Measuring.** `cargo run --release -p amalgam-ai --example search_speed` prints a fixed corpus's nodes, cutoffs, score and time; a change that is only meant to be faster must leave the first three exactly as they were. Wall time means something only against another build timed in the same sitting: alternate the builds and keep each one's minimum, because a machine's speed drifts by more than most of the effects above. `valgrind --tool=callgrind` on one search gives instruction counts, which do not drift. The `criterion` benchmark of search is `amalgam-ai/benches/search_throughput.rs` (Section 27).

The optimization should be localized to the engine/search boundary.

Do not duplicate the ability rules in `amalgam-ai` to avoid this cost.

---

# 23. Board representation

The existing board is coordinate/graph based rather than a conventional dense chessboard: `Board` stores a `HashSet<Coord>` of valid coordinates and a `HashMap<Coord, Vec<Coord>>` of golden-line adjacency, both hidden behind accessor methods (`is_on_board`, `is_golden`, `golden_line_neighbors`) rather than exposed directly.

Do not prematurely replace the board with a completely different representation.

**Status: begun, privately, for the two lookups the rules make most.** A profile of a whole search (Section 22) found the standard library's default hasher (SipHash) on `Coord` keys to be about half of all instructions, so "is this square on the board, or golden?" and "what stands here?" now read flat tables. `Board` builds a dense flags grid over the bounding box of its own coordinate tables: it assumes nothing about the standard board's extent, and a board too large to tabulate is refused loudly. `PieceMap` keeps a dense copy of a window around the centre beside the `HashMap` that `GameState::pieces()` still returns (`AGENTS.md`, the `pieces` paragraph). Neither is a public type and no accessor changed. Neither is the `index_of(coord) -> Option<Index>` newtype this section first proposed, on purpose: a shared typed index would make the dense layout a public contract before anything needs one. Build it when something does (a Zobrist table for `SearchKey`, Section 11, or an incremental evaluator, Section 24), and then replace the two private index functions with it rather than adding a third.

Still hashed, with what each costs in Section 22: the golden-line neighbour table; the small sets and maps a `Rules` carries (which kinds are immune, golden-restricted or exempt from elimination, and which square is a side's goal), asked at every enumeration and every apply; and the `HashSet<Coord>` that `legal_destinations` returns for each piece at each call, which is a public type.

Precompute the rest of the geometry the same way once profiling supports it:

```text
coordinate -> neighbors
coordinate -> ray/line relationships
```

This is a stronger early optimization candidate than speculative low-level tricks because the geometry is known not to change during a game.

---

# 24. Incremental evaluation strategy

The first evaluator should remain simple.

However, the search-state architecture should make it possible to maintain:

```text
material
piece counts
positional aggregates
other cheap feature accumulators
```

incrementally.

Do not force the initial evaluator to use every cache.

The important decision is that search-state transitions can update and undo evaluation-relevant information without redesigning the whole search system later.

---

# 25. Search algorithm progression

Use this order. Stages A and B together are **Gate 3**; Stages C and D, plus stronger ordering and resource controls, are primarily **Gate 4**. This makes the stage sequence agree with Section 32: Gate 3 is not complete until alpha-beta and tactical correctness are present.

## Stage A — Reference correctness baseline

```text
legal actions
+
terminal scoring and simple evaluation
+
shallow exhaustive fixed-root-perspective minimax reference
```

A plain `GameState::clone()`-per-node implementation is acceptable for this small reference, not a shortcut to feel guilty about — Section 3.2 measured millions of nodes/sec before optimization. Keep the reference simple enough to validate production search results on shallow positions. This stage is a correctness oracle, not a standalone Gate 3 exit.

**Status: built.** `amalgam-ai/tests/common/reference.rs` recurses one whole turn per level over cloned `GameState`s, moving with `turn::apply_action`; it shares with the production search only the score convention and the evaluator (`AGENTS.md`, "amalgam-ai").

## Stage B — Gate 3 production baseline

```text
alpha-beta
+
deterministic baseline action order
+
tactical fixtures and root-restoration tests
```

The baseline may begin with canonical action order; add only a few obvious tactical priorities if they are simple and deterministic. The purpose is correctness and a reproducible strength/performance starting point, not sophisticated move ordering, pruning or elaborate heuristics. Gate 3 is incomplete without alpha-beta, deterministic results, an independent shallow reference, and a tactical fixture suite.

**Status: built.** `amalgam-ai/src/search.rs`. The baseline is its `MoveOrder::Canonical` setting, canonical action order with no extra ordering: ties go to the first action in that order, which is what makes the choice deterministic and comparable with the reference.

## Stage C — Order the moves (Gate 4, first)

```text
killer moves
+
history
+
(optionally) a one-ply static ordering where depth remains
```

Canonical order prunes little where the best line sits late in the list and a great deal where it sits early, so ordering is worth most exactly where the canonical search does worst. Two ablations, this project's and an outside review's on different positions, agree on where the gain is. Over six positions (the opening and five 20-ply playouts of the placeholder fixture), killer moves, history and a table move together cut the nodes visited about 22-fold at depth 3 and about 300-fold at depth 4 (roughly 10- to 25-fold and about 125-fold in time; sub-second times are noisy), with the same root value in every position; the review found about 30- to 50-fold on its own. Those are sums, and the positions where canonical order is worst dominate them: one position at a time the gain runs from about 1-fold to 70-fold at depth 3 and from about 3-fold to over 1,500-fold at depth 4, while an ordered depth-4 search came to between 32,000 and 39,000 nodes from every one of them, wherever the canonical search took between 100,000 and 53 million. Iterative deepening and a table *without* ordering information did nothing at depth 3 and, at depth 4, gave 8-fold in nodes summed (1.4-fold in the outside review), almost all of it from one position (14-fold there, 1.3- to 2.5-fold in the other five): that is what trying the previous iteration's best root move first buys, and few positions repeat this shallow, so a table has little to work with. A one-ply static ordering (apply every child, evaluate it, sort by the result) visits still fewer nodes but, done at every ply, costs more time than it saves, because it applies and evaluates every child (14-fold faster against about 125-fold for killers and history at depth 4); confined to nodes with two or more turns remaining it came out about level with killers and history, so it is optional. These are snapshots on the placeholder `standard` fixture and its playouts, so re-measure before relying on a ratio. Ordering lives in `amalgam-ai` and needs no engine change, so it came first.

**Status: built** (`amalgam-ai/src/order.rs`): two killers per atomic ply, then history keyed by the action's kind and two identifying squares, then canonical order, applied below the root only. The root tie-break was kept as *first best in canonical order* (`AGENTS.md`, "Choosing the action"). Not reordering the root makes that free; with the previous depth's best root action tried first, a prototype found keeping it cost under 1% more nodes than accepting any best action. On the search benchmark's six positions, depth 3 went from 12,000 to 650,000 nodes down to 800 to 11,000 (3.5- to 68-fold fewer, 2.7- to 49-fold faster) with the same score and action, and depth 4 takes 9,000 to 46,000. Measured on twenty positions and left out because they made no real difference: history kept per side, killers kept per turn and stage, one or three killers, other history bonuses, abilities first. Keeping no history for actions other than moves cost 3% to 5% more nodes.

## Stage D — Reuse work and budgets (Gate 4, after ordering)

```text
iterative deepening
+
principal variation
+
node/time budgets and diagnostics
+
transposition table
```

Iterative deepening earns its place as the way to budget time and to try the previous iteration's principal variation first, more than as a speed-up in itself. On a prototype of the ordered search, trying the previous depth's best root action first made the depth-4 search itself visit about a quarter fewer nodes (not counting the depth-3 pass that found it); Stage C says how to keep the root tie-break when doing so. Before the table, settle `Rules::id` uniqueness and verify key coverage of every rules-dependent search value. A terminal score carries its distance from the root of one search, so an entry must store it relative to its node and rebase it when read out (`AGENTS.md`, "amalgam-ai"); stored as it was found, a mate would come back at the wrong distance from a different root. Scores are also in the root's perspective, so a table must be cleared for each search or keyed by the root side. While an independent reference exists, use a table hit only at exactly the depth it was stored for: reusing a deeper entry changes the value, and the reference could then no longer say whether the search is right. Expect little from the table at today's depths, and re-measure when depth or evaluation cost grows.

**Status: built** -- iterative deepening, node and time budgets and per-depth diagnostics (`amalgam-ai/src/iterative.rs`), and the table (Section 14). The table was worth more than the paragraph above expected: against the ordered search without it, it visited 15% fewer positions at depth 4 and 36% fewer at depth 5 (the opening and playouts of the placeholder fixture), and 46% fewer at depth 6 (three positions), where it ran about two and a half times as fast. Trying the previous depth's best root action first saved a quarter to a third of the depth-4 walk's nodes on the benchmark's four start-of-turn positions, and all four walks together visit no more than one fixed depth-4 search there. Trying the rest of the previous principal variation first as well was measured and left out: at depths 4 and 5 it saved under 1% on five of the six benchmark positions and under 8% on the smallest, because the killer moves already hold that line. Nothing is taken from a depth the budget cuts short; whether that costs strength is a question for match results (Gate 5).

Move ordering should keep growing from measured evidence: previous-iteration/PV moves, wins/forced defenses, tactical consequences and other features shown to improve cutoffs. Chain length alone is not a strong ordering signal.

## Stage E — Tactical strength (Gate 5 work, where appropriate)

```text
better evaluation
+
tactical ordering
+
safe extensions/reductions
```

Introduce extensions and reductions only with correctness tests and paired-batch strength measurements; do not use them to conceal an unclear base depth policy.

## Stage F — Advanced performance

Only if warranted:

```text
parallel search
specialized pruning
compact memory structures
SIMD
```

The order matters because each stage gives the next stage a stable measurement baseline.

---

# 26. Evaluation of search quality

Do not judge the bot primarily by visual intuition.

Build a benchmark suite.

The project already has ability-focused scenario fixtures (`amalgam-scenarios/scenarios/fire_basic.json`, `fire_portal.json`, `launch.json`, `sap.json`, `swap.json`, `wave.json`) built for engine correctness testing. They are minimal, single-ability positions rather than tactical middlegames, but they are a real starting point and precedent for shape/format — extend this set rather than inventing a parallel fixture format from nothing.

**Status: started.** Gate 3 added seven `tactic_*` fixtures to the same registry and format -- an immediate win, a win that takes two actions of one turn and one that takes three, a forced defense, a capture that loses the piece back, goal progress with nothing to take, and a swap capture -- consumed by `amalgam-ai/tests/tactics.rs`, which says for each whether its result is forced or one of several equivalent best actions. Endgames, transpositions and positions with unusually high branching have no fixture yet (the table's tests generate their own positions); add them when something consumes them, not speculatively.

Categories should include:

- immediate wins;
- forced defenses;
- tactical eliminations;
- ability choices;
- multi-action turns;
- launch choices;
- portal/swap decisions;
- quiet positional positions;
- endgames;
- transpositions;
- positions with unusually high branching.

For each fixture, distinguish:

```text
known forced result
```

from:

```text
one preferred move among several equivalent moves
```

Do not make tests unnecessarily brittle.

**Measuring strength with games.** Fixtures show that a search finds a known idea; games show how a configuration plays, and they need care to mean anything. Deterministic players repeat one game from one position, so start from varied positions: a seeded random opening, the same openings for every configuration compared, each played from both sides (a paired batch, in Stage E's term). The engine has no repetition or draw rule, so a game can reach the match runner's action limit; count that as an outcome of its own, never as a draw, and read a high rate of it as a finding about the evaluator or the ruleset rather than noise. Whether repetition should end a game is the owner's rule to make. Beating `RandomPlayer` shows that the wiring works, not that the search is strong; compare configurations with one another, and record the openings, the seed and the number of games beside the result so it can be re-run.

---

# 27. Performance benchmarks

Track at minimum:

```text
legal actions / second
nodes / second
search depth
effective branching factor
transposition hit rate
cutoff rate
allocations
search time
```

Also benchmark:

```text
Start stage
PostPrimary
PostLaunch
```

because these can have very different branching characteristics.

A benchmark should record:

```text
scenario
rules_id
search configuration
seed
result
statistics
```

so performance changes are reproducible. The `criterion` benches live beside what they measure, and CI's `bench-check` job keeps them compiling. The enumeration and transition half (Task 5) is `amalgam-sim/benches/engine_throughput.rs`: `legal_actions_into` against `legal_actions` at each turn stage, the components of one enumeration, apply/undo against clone-and-apply, and a standing node-count benchmark by apply/undo (`perft/depth_3_from_standard_opening_search_position`), each also through the stamped fast path a search uses (`apply_listed`, Section 22). The search half (Task 12) is `amalgam-ai/benches/search_throughput.rs`, over frozen positions covering all three turn stages: for each, the nodes, cutoffs, the table's lookups, answers and stores, branching, allocations, score and chosen action, then the time and nodes per second. `amalgam-ai/examples/search_speed.rs` remains the quick manual probe, for any depth or playout position, with or without pruning, move ordering or the table. Profile the *ordered* search as well as the baseline: their shapes differ (Section 22), and a gain in one is not a gain in the other.

---

# 28. Headless simulation is a prerequisite

Before serious AI search:

```text
amalgam-engine
      ↓
headless simulation
      ↓
Random / scripted players
      ↓
automated games
```

The simulator should support:

- scenario start;
- two player implementations;
- maximum turn safety limit;
- deterministic seeds;
- game result;
- optional history;
- optional diagnostics;
- batches of games.

This is both an AI foundation and a future self-play foundation. It is a precondition for Gate 0 (Section 32), not a task inside the AI implementation sequence (Section 33) — Task 6 below is about wiring an AI-facing `RandomBot` into a simulator that already exists by that point, not building the simulator itself. If `amalgam-sim` does not exist yet when Section 33 is reached, stop and build it first; do not fold it into Task 6 as a smaller version of the same work.

**Status: done.** `amalgam-sim` exists, satisfying every bullet above (a `Player` trait rather than a concrete `RandomBot`; Task 6 records how the AI-facing boundary relates to it). Per Section 2, its durable rules are in `AGENTS.md` ("amalgam-sim"); the details live next to the code: `MatchConfig`'s doc comment for the measured `max_atomic_actions` default and the degenerate-cycle finding behind it, and `amalgam-sim/Cargo.toml` and `ci.yml` for the `criterion`/MSRV interaction.

---

# 29. Testing strategy

## Engine-level

Existing engine tests remain authoritative.

Do not weaken them for AI convenience.

## Search-state tests

For legal actions:

```text
S0
apply(A)
S1
undo(A)
S0
```

must restore the complete search state. `GameState::validate` (Section 20) is a ready-made cheap check to run at each of these points, not just an end-state assertion.

## Equivalence tests

Compare optimized search transitions with a reference path.

## Hash tests

After arbitrary sequences:

```text
incremental_hash == fresh_hash
```

## Legality tests

Every bot-selected action must be accepted by the authoritative engine.

## Determinism tests

Same:

```text
position
rules
search config
seed
```

must produce the same deterministic result.

## Tactical tests

Scenario fixtures become AI regression positions.

## Node-counting tests

Adopt a `perft`-style test (Section 3.1) as standard practice, not a one-off investigation tool: a known node count at a known depth from a known position is a strong regression check for both the action generator and the reversible-transition layer, and it is the same technique already used to produce this document's Section 3 numbers.

---

# 30. LLM-specific implementation discipline

This section is intentionally strict.

Future agents should work in small vertical steps.

## Rule 1 — One layer at a time

Do not implement:

```text
search + evaluation + TT + action optimization
```

in one task.

Implement and test the foundation first.

## Rule 2 — Do not fix upward

If the hash layer is wrong, fix the hash layer.

Do not add a workaround in the transposition table.

## Rule 3 — Do not fix downward accidentally

If search is weak, do not alter engine rules because the AI wants different semantics.

## Rule 4 — Preserve contracts

Once an interface is established, later agents should not modify it casually.

## Rule 5 — Every optimization gets a correctness test

No optimization should exist solely because it "should be faster."

## Rule 6 — Keep diffs local

An AI task should normally touch only its layer and directly related tests.

If a supposedly small AI change requires changes across many layers, stop and reassess the boundary.

## Rule 7 — No duplicated gameplay rules

The AI never reconstructs movement/ability legality independently.

## Rule 8 — No magic exceptions

Avoid code such as:

```text
if this particular ability...
```

inside generic search logic.

Game-specific behavior belongs in the engine or in an explicitly named evaluation/order heuristic.

## Rule 9 — Type the invariant before you document it

Before writing a comment that says an invariant must hold, check Section 7.2's list and this codebase's existing patterns (`pub(crate)` + accessors, exhaustive `Action` matches) for whether it can be a compile error instead. If it can, for close to zero added complexity, that is the default — see Section 7.3 for where this stops.

---

# 31. Suggested future crate structure

Do not create all of these crates in advance.

A plausible final structure, matching `AGENTS.md`'s dependency diagram:

```text
amalgam-engine
amalgam-scenarios
amalgam-replay
amalgam-sim
amalgam-ai
amalgam-client
amalgam-cli
amalgam-gui
amalgam-protocol
```

Near-term dependency direction:

```text
amalgam-ai
     |
     v
amalgam-engine

amalgam-sim
     |
     v
amalgam-engine
```

`amalgam-ai` and `amalgam-sim` are built in exactly this shape: siblings over the engine, with no edge between them in production (`AGENTS.md`, "amalgam-ai").

The AI should not depend on GUI/client code.

If search-state functionality must live in the engine because of private state ownership, keep it narrowly scoped to the engine's reusable transition/search boundary rather than importing AI strategy into the engine.

Replay/game-record functionality (Phase 3) currently lives inside `amalgam-scenarios` and `amalgam-cli`; `amalgam-replay` above is the future extraction point `AGENTS.md` already names if and when that is justified, not a crate this phase needs to create.

---

# 32. Implementation gates

## Gate 0 — Project ready

Before touching AI:

- scenario/replay foundations are stable;
- headless simulation exists or is being completed (Section 28);
- current engine tests pass;
- authoritative action semantics are stable;
- position identity tests pass.

**Status: met.** All five hold: scenario/replay foundations (Phases 2–3) and headless simulation (Section 28, above) are closed, and the engine test suite, action-semantics stability and position-identity tests pass.

## Gate 1 — Search foundation

Must have:

- search-state contract;
- reversible transition;
- no history accumulation;
- identity/hash contract;
- equivalence tests.

No strategic search yet.

**Status: met.** `SearchPosition` provides the search-state contract, the reversible transition and no history accumulation; `SearchKey` provides the identity/hash contract; equivalence tests check both against the reference path. See `AGENTS.md` ("amalgam-engine", "State identity and replay").

## Gate 2 — Action/search boundary

Must have:

- efficient legal-action enumeration pathway;
- deterministic action order;
- reusable action storage or a clear path to it;
- engine equivalence tests.

**Status: met.** `SearchPosition::legal_actions_into` enumerates straight from the position, with no `GameState` copy, into storage the caller owns, in the engine's canonical order, by the very implementation behind `turn::legal_actions` (`turn::legal_actions_core`), so the semantics cannot differ. The equivalence tests compare it with `legal_actions` on the authoritative state and with an independently assembled answer, at every node of exhaustive, sampled and playout walks and across the built-in scenarios and saved games. Its measured effect is modest (Section 22), which also says where the cost sat and what has since been done about it; the rest of that work is later (Task 16) and not part of this gate. See `AGENTS.md` ("The search boundary").

## Gate 3 — Baseline search

Must have:

- a declared score perspective and terminal-score convention;
- a simple, deterministic evaluator;
- completed-turn nominal depth while retaining atomic engine actions as tree edges;
- a shallow, independent minimax reference implementation;
- production alpha-beta search that agrees with the reference on shallow test positions (fixed-root-perspective minimax is preferred for the first production pass; side-aware negamax is acceptable only with side-change-aware score/window handling);
- tactical fixtures, including wins, forced defenses and multi-stage turns;
- deterministic root action selection and tests;
- root-position restoration after normal returns and alpha-beta cutoffs.

Do not add a transposition table, iterative deepening, time management, advanced pruning or elaborate evaluation in Gate 3. Those belong to Gate 4 or later. The engine's current no-legal-action behavior is not automatically a loss: search must follow an engine-reported terminal result and must not invent a win condition. Resolve any genuinely reachable no-legal-action case explicitly and test the chosen behavior.

**Status: met.** `amalgam-ai` provides each item: the root-side perspective and the terminal-score convention with its distance (`score.rs`); a simple deterministic evaluator (`eval.rs`); completed-turn depth over atomic-action edges and fixed-root-perspective alpha-beta (`search.rs`); an independent clone-based reference that the production search is compared with on value, chosen action and tree statistics; tactical fixtures covering wins, a forced defense and turns of two and three actions; a root choice that is the first best action in canonical order; and root restoration after every return path and cutoff. The no-legal-action case is decided -- a static evaluation, never a result -- and tested. See `AGENTS.md` ("amalgam-ai").

## Gate 4 — Efficient search

Must have:

- transposition table;
- iterative deepening;
- measured improvements to move ordering beyond Gate 3's deterministic baseline order;
- node/time budgets;
- diagnostics;
- benchmark suite.

**Status: met.** The benchmark suite (Section 27), move ordering (Section 25, Stage C), iterative deepening, budgets, diagnostics (Stage D) and the transposition table (Section 14) are in. The bot is connected to a client, so it can be tried (Section 33, Task 11). The stamped fast path (Section 22) and the dense lookups (Section 23) are in place, and Section 22 has what they measured.

## Gate 5 — Strength development

Must have:

- evaluation tuning framework;
- large self-play batches;
- regression suite;
- reproducible strength measurements.

## Gate 6 — Advanced AI

Only now consider:

- learned evaluation;
- policy networks;
- self-play training;
- advanced pruning;
- parallelism;
- other experimental approaches.

---

# 33. First implementation sequence

The recommended first implementation sequence is below (Tasks 1–3 are done, which is Gate 1; Tasks 4 and 5 are done, which is Gate 2; Task 6 is resolved by a decision, below; Tasks 7–10 are done, which is Gate 3; Tasks 11–14 are done; Tasks 15 onward are not started):

### Task 1
Define the search-state contract.

Do not implement the search algorithm. Apply Section 7's undo-token pattern to the `apply`/`undo` API shape from the start.

### Task 2
Implement reversible transitions.

Add exhaustive round-trip tests, including `GameState::validate` at each step (Section 20).

### Task 3
Add incremental position identity.

Zobrist-style hashing (Section 11); keep a fresh recomputation oracle; hot path covers `Phase::Playing` only.

### Task 4
Create the search-facing action enumeration pathway.

Initially preserve the engine's exact semantics.

**Done.** `SearchPosition::legal_actions_into` over `turn::legal_actions_core` (Section 10; `AGENTS.md`, "The search boundary").

### Task 5
Benchmark action generation and transitions.

At this point, measurements become useful because the architecture is already correct. Adopt the `perft`-style node count (Section 3.1, Section 29) as a standing benchmark here, not a one-off.

**Done.** `amalgam-sim/benches/engine_throughput.rs` (the findings are in Section 22; `perft/depth_3_from_standard_opening_search_position` is the standing node-count benchmark) and the `perft` example, which now cross-checks the two walks.

### Task 6
Implement a deterministic `RandomBot` and wire it into the headless simulator.

This assumes `amalgam-sim` already exists (Gate 0, Section 28); if it does not, that is a gap to close before this task, not part of it.

**Resolved by a decision, not by a new type.** The interface Section 17 asked to be chosen is chosen: the search is a function, and the adapter to the simulator's `Player` sits above both crates (`AGENTS.md`, "amalgam-ai"). `amalgam-sim`'s seeded `RandomPlayer` already is a deterministic random chooser wired into the headless simulator, and the path from a search to the simulator is exercised end to end by `amalgam-ai/tests/sim_players.rs` (legal, reproducible matches, and a bot that takes a win it is shown). An AI-layer `RandomBot` would be a second random chooser behind a second interface, and would put a seeded-RNG dependency in the search crate to build it. If something later needs a bot type of its own -- several bots behind one type in a self-play harness, say -- build it at the layer that needs it, over the same boundary.

### Task 7
Implement terminal scoring and a deliberately simple, deterministic evaluator.

Ground it in Section 12's concrete feature notes (Amalgam's wildcard status, Void's fixed goal coordinate) rather than starting from an entirely blank generic list. Terminal results must dominate heuristic values, and the score convention must be documented next to the evaluator.

**Done.** `amalgam-ai/src/score.rs` (the perspective, the two disjoint bands, the distance in atomic actions) and `eval.rs` (`Evaluator`, `BasicEvaluator`); the decisions are in `AGENTS.md` ("amalgam-ai").

### Task 8
Implement a shallow, independent, clone-based fixed-root-perspective minimax reference.

Use the authoritative `GameState` transition and legal-action path. The reference should be simple and slow enough to trust, not share the production search's recursion/sign-flip logic, and serve as an oracle for shallow production-search tests. Nominal depth counts completed side-to-move transitions; ensure terminal states are scored before a depth cutoff can hide the result.

**Done.** `amalgam-ai/tests/common/reference.rs`, itself checked against positions worked out by hand (`reference_oracle.rs`) before anything was compared with it.

### Task 9
Implement production alpha-beta search over `SearchPosition`.

Keep atomic `turn::Action`s as tree edges, but decrement nominal depth only when `side_to_move()` changes. Prefer fixed-root-perspective max/min recursion for the initial implementation. If implementing side-to-move-relative negamax instead, negate scores and transform the alpha-beta window only when the applied action changes sides. Same-side follow-up actions must not flip perspective. Ensure every applied action is undone on all return paths, including cutoffs, and test root state/key restoration.

**Done.** `amalgam-ai/src/search.rs`, held to the reference by `search_vs_reference.rs` and to its own invariants by `search_properties.rs` (restoration with undo tokens outstanding, determinism and independence of enumeration order, consistent statistics, the faster win, symmetry under a half-turn, and pruning traced by hand).

### Task 10
Add tactical scenario fixtures and deterministic search regression tests.

Extend the existing ability-named fixtures (Section 26) rather than starting a parallel format. Include at least one multi-stage-turn position and positions where the preferred result is an immediate win, a forced defense, and a non-terminal material/goal improvement. For small positions/depths, compare production alpha-beta values and selected action scores with the independent reference; avoid brittle assertions where multiple actions are equivalent.

**Done.** Seven `tactic_*` fixtures (Section 26) and `amalgam-ai/tests/tactics.rs`; `sim_players.rs` runs the search through the match runner.

### Task 11
Connect the bot to a client: a driver above `amalgam-ai` and `amalgam-client` (Section 17). The owner asked for this before Gate 4, so the bot can be tried.

**Done.** `amalgam-cli/src/driver.rs`, behind the `:bot` command.

### Task 12
Add the search benchmark (Section 27), so that every later change is judged against a number.

**Done.** `amalgam-ai/benches/search_throughput.rs`.

### Task 13
Improve move ordering (Section 25, Stage C). Settle the root tie-break contract first.

**Done.** `amalgam-ai/src/order.rs`; the tie-break was kept (Section 25, Stage C).

### Task 14
Add iterative deepening and search budgets (Section 25, Stage D).

**Done.** `amalgam-ai/src/iterative.rs`; `:bot` takes a depth or a time.

### Task 15
Add transposition table.

**Done.** `amalgam-ai/src/table.rs` (Section 14). `Rules::id` is held to its rules by an engine test (`AGENTS.md`, "State identity and replay").

### Task 16
Only now optimize action/state representations based on the observed hot paths.

This sequence deliberately combines **architectural performance planning up front** with **implementation-level measurement after the foundation is in place**.

---

# 34. What success looks like

A healthy final architecture should make it possible to say:

### "The evaluator is weak."

Change:

```text
evaluation layer
```

without modifying search.

### "The hash is slow."

Change:

```text
position identity layer
```

without modifying evaluation or search semantics.

### "Action generation allocates too much."

Change:

```text
search action-generation implementation
```

without modifying evaluation.

### "Alpha-beta is weak."

Change:

```text
search layer
```

without modifying the engine.

### "The engine's movement rule is wrong."

Fix:

```text
engine
```

and the AI automatically inherits the corrected rule.

### "We want a neural evaluator later."

Replace:

```text
Evaluator
```

without rewriting:

```text
Search
Transposition
Player
```

That is the architectural test we should continually apply.

---

# 35. Final recommendation

After reviewing the project again with both performance and maintainability in mind — and, this revision, against measured numbers rather than illustrative ones — the best path is **not**:

```text
build a simple AI
→ benchmark
→ discover everything is slow
→ rewrite it
```

Nor is it:

```text
build a gigantic hyper-optimized AI framework
→ hope it was the right architecture
```

The appropriate middle path is:

```text
                DESIGN FOR HIGH PERFORMANCE
                         NOW
                          |
                          v
             SMALL STABLE LAYER CONTRACTS
                          |
                          v
               REFERENCE-CORRECT BASE
                          |
                          v
                REVERSIBLE SEARCH STATE
                          |
                          v
            DETERMINISTIC ACTION GENERATION
                          |
                          v
                 BASELINE SEARCH
                          |
                          v
                  MEASURE REAL TREE
                          |
                          v
          OPTIMIZE THE ISOLATED HOT LAYERS
                          |
                          v
              ADVANCED SEARCH / LEARNING
```

The most important architectural decisions to make early are therefore:

1. **Search must have a reversible, history-free state path.**
2. **The engine remains the sole rules authority.**
3. **Position identity must support incremental maintenance** — Zobrist-style, `Playing`-phase-only on the hot path (Section 11).
4. **Action generation must have a path toward reusable/compact search storage.**
5. **Evaluation, ordering, caching, and search must be independent layers.**
6. **Atomic action depth and strategic turn depth must be treated explicitly** — this is measured, not speculative (Section 3).
7. **Headless simulation must exist before serious AI development,** as a precondition, not a task inside this sequence (Section 28).
8. **Every performance-critical optimized component should have a simple correctness oracle where practical.**
9. **The search layer specifically should prefer compile-time enforcement of its invariants over documentation of them** (Section 7) — it is the highest-consequence, hardest-to-review code in the project, and the previous eight points are exactly the invariants worth typing rather than hoping for.
10. **LLM agents should work layer-by-layer with bounded changes and explicit contracts.**
11. **Do not build speculative advanced infrastructure until the baseline demonstrates its value.**

This gives Amalgam an AI architecture that is simultaneously **fast enough to take the search problem seriously, simple enough to reason about, and modular enough that future LLM agents can work on one problem without turning the entire AI into an interconnected patchwork.**
