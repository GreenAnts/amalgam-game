# Amalgam Project Instructions and Architecture

This is the authoritative project instruction document for implementation work, including work performed by LLM agents. It records **durable architecture, invariants and decisions** -- what must stay true, and why -- not what changed in any one session.

Do not create new architecture, roadmap, review or changelog documents when a decision can be recorded here or, if it is local to one piece of code, in a code comment. When a decision genuinely changes, rewrite the affected text here and delete whatever it contradicts. See "Documentation discipline" below.

## Start here

1. `agent-log/README.md`: how a session runs, checks its work and delivers it.
2. `agent-log/next-ai.md`, `next-gui.md` or `next-strategy.md`: the task queue for your track.
3. This file. Always read the opening of "Non-negotiable architecture", "Documentation discipline", "Process and verification" and "Change discipline for future agents". Then the sections for what you touch:
   - bot or search: "`amalgam-engine`", "`amalgam-client`", "`amalgam-ai`", "Purity, determinism, and AI readiness", "State identity and replay", "Multi-stage search semantics", "Testing requirements", "Client command rules";
   - strategy: "`amalgam-strategy`", "`amalgam-ai`", "Testing requirements";
   - GUI: "`amalgam-client`", "`amalgam-cli`", "GUI", "GUI constraints", "Testing requirements".

## Mission

Build Amalgam as a small, deterministic, reusable rules system with thin clients around it.

The long-term goals are:

- a correct, authoritative game engine;
- a fast, lightweight development/automation client;
- reproducible scenarios and complete game records;
- deterministic headless simulation;
- highly efficient future AI search/training;
- an authoritative future network/server implementation;
- a GUI that presents and drives the same engine without duplicating rules.

The project should favor clean, composable, independently testable foundations over presentation polish or premature feature breadth.

## Why this project exists

This Rust workspace is a deliberate, separate effort from the original browser-based JS implementation of Amalgam. It is not a straight port, and it is not trying to preserve that version's "playable in any browser, no install" pitch. It exists because:

- an LLM can implement and verify Rust here far more reliably than it could in the JS codebase;
- Rust's performance headroom matters for the AI/search work this project is ultimately building toward;
- the near-term priority is a genuinely strong single-player AI opponent, since finding a live human opponent is expected to be slow going for a niche game with no existing player base yet;
- a small, pure, well-tested Rust engine is also valuable as a clean reference/foundation other future projects could extract from, even ones outside this specific game.

That last point matters for how contributions get judged: favor decisions that keep the engine extractable and its contracts explicit, even when the immediate consumer is only the CLI or GUI. If this line ever changes, update it here.

### Design for AI first, but not AI only

Single-player against a strong bot is the priority to build toward next. Multiplayer is a real, intended future goal (see the roadmap's Phase 7), not a maybe -- it is just expected to arrive later. Do not let "AI is next" turn into architecture that would make networking awkward to add afterward. Concretely:

- prefer designs where the authoritative `GameState` could live on a host/server and be driven by actions arriving from either a local AI or a remote peer, without the engine itself needing to know or care which one it is;
- prefer action representations that are easy to send over a wire later -- the existing notation grammar already doubles as a reasonable transport sketch (send a notation string, call `apply_notation_record` on the receiving end), not just a save-file format;
- keep `GameState` mutation funneled through `turn::apply_action` and the setup/notation entry points that call it, plus `turn::resign`, the one way to end a game that is not an action (see the encapsulation note and "Resignation is a result, not an action" under `amalgam-engine` below). A network peer, like an AI, must never be able to fabricate history or state -- both rely on the same guarantee, that state changes only through one of those validated doors, and that history grows only with a validated action;
- treat determinism (see "State identity and replay" below) as serving both goals equally: an AI needs reproducible search, and two networked peers replaying the same action list need to land in the same state.

## Sources of truth

Use the existing Rust engine source and tests as the primary source of truth for current gameplay behavior. The reference web game may be consulted for notation shape and other explicitly referenced compatibility details, but do not copy its architecture or treat client JavaScript as authority over already-established Rust rules.

When a reference is ambiguous, document the ambiguity and intended resolution in this file before implementing a new interpretation. Do not silently invent grammar or gameplay behavior.

## Non-negotiable architecture

Dependency direction is toward simpler, more authoritative layers:

```text
amalgam-engine
      |
      +--> amalgam-scenarios
      +--> amalgam-replay        (when justified by implementation)
      +--> amalgam-sim
      +--> amalgam-ai
      +--> amalgam-protocol      (future)
      |
      +--> amalgam-client
                |
                +--> amalgam-cli
                +--> amalgam-gui
```

`amalgam-sim` and `amalgam-ai` each depend only on `amalgam-engine` in production, exactly as diagrammed, and are siblings: neither depends on the other. `amalgam-scenarios` is a dev-dependency of their tests/benches only, not a second production edge into either, and `amalgam-ai`'s tests also use `amalgam-sim` (see `amalgam-ai` below). Whatever needs two branches of the diagram sits above both of them: a self-play harness that plays a search bot through the match runner needs `amalgam-sim` and `amalgam-ai`, and the driver that lets a front end play a bot (described under `amalgam-ai`) needs `amalgam-ai` and `amalgam-client`. `amalgam-strategy` needs `amalgam-ai` and `amalgam-scenarios`, and `amalgam-cli` uses it.

The exact future crate split can evolve, but these ownership rules do not.

### `amalgam-engine`

The engine is the single source of truth for gameplay.

It owns:

- board geometry relevant to rules;
- game state and turn context;
- setup rules;
- movement;
- attacks;
- abilities;
- action legality and application;
- turn sequencing;
- win/game-over detection;
- authoritative action outcomes;
- canonical notation parsing/application;
- structured authoritative history where it is part of the current game model;
- the search-facing reversible position (`SearchPosition`): a history-free view of a `Phase::Playing` position that shares the engine's own transition and enumeration cores, with no search algorithm or evaluation in it (its identity is a `SearchKey`; see "State identity and replay").

It must remain independent of GUI, CLI, files, stdin/stdout, JSON/YAML/TOML, AI strategy, networking, and other client concerns. This extends to serialization: the engine has no dependency on `serde` or any other serialization crate today, on purpose, and adding one merely to make AI benchmark logging or search-config persistence convenient would be the same kind of purity violation this paragraph already rules out for JSON. A future AI/simulation crate that needs to serialize an engine-defined value (an `Action`, a position) should do it via a wrapper/mirror type it owns, not by adding derives to the engine's own types. The engine also holds exactly one piece of process-wide state: `SearchPosition`'s lineage counter, a bare `AtomicU64` that makes undo tokens position-specific and never feeds a transition, a key or a result. Do not add another.

**Do not edit the engine lightly.** Existing rules and tests are the primary source of truth. Before changing engine behavior, identify the concrete correctness or API reason, add/adjust focused tests, and avoid refactors that merely make a client easier to integrate.

Do not duplicate a rule in a notation parser, CLI, GUI, scenario loader, AI, or network layer.

`GameState`'s fields are `pub(crate)`, not `pub`: code inside this crate reads them freely and writes them directly -- except `pieces`, see below -- but no downstream crate can mutate state directly. Read access outside the crate goes through accessor methods (`pieces()`, `phase()`, `current_side()`, `turn_number()`, `setup()`, `turn()`, `last_win()`, `history()`); the only ways to change state from outside the crate are `turn::apply_action` (or the setup/notation entry points built on it) and `turn::resign`. This is deliberate and load-bearing for both AI and multiplayer (see "Design for AI first, but not AI only" above) -- a caller that can poke state directly can silently desync a replay, corrupt a transposition-table key, or (on a future network peer) cheat. The per-ability `apply_*` functions and `attack::resolve_attack` are `pub(crate)` for the same reason: they mutate without re-validating.

The one sanctioned exception is a small `editor_*` method group on `GameState` (`editor_set_piece`, `editor_remove_piece`, `editor_set_current_side`, `editor_set_turn_number`, `editor_push_history`) for tools that genuinely need to bypass the rules on purpose -- currently `amalgam_client::SandboxPosition` and engine tests that need to construct a specific state shape directly. Every use of `editor_*` should be visibly intentional at the call site; if a new call site reaches for one to work around a legality check it doesn't like, that is a sign the actual action/legality model needs a look, not that the editor API needs a new capability. Free-placement editing in a client goes through `SandboxPosition`, a draft type distinct from a real `GameState` that becomes one only through `try_into_game_state` or `try_into_hotseat`.

**`pieces` has exactly two writers: `GameState::place_piece` and `GameState::remove_piece`,** and each reports every change to a `MutationRecorder` (`amalgam-engine/src/mutation.rs`, crate-private). The field is a `PieceMap` (`state/piece_map.rs`): it reads exactly like the `HashMap` it wraps (it derefs to it, so `pieces()` is unchanged), but its mutators are visible only to the `state` module and it deliberately has no `DerefMut`, so a write that bypasses the funnel does not compile. That is what lets normal play and search share *one* implementation of the rules instead of each carrying a copy: `turn::apply_action` is a thin wrapper that keeps the history record around `turn::apply_action_core`, the single crate-private implementation, which takes a recorder and never touches history. `SearchPosition` (`search_position.rs`) is the search-side caller: its recorder keeps the cell changes as an undo journal, folds each one into the running search key, and drops the history record. `apply_action_core` is an implementation seam, not a second public rules API -- `apply_action` stays the only authoritative entry point. `setup::place_gem` and the `editor_*` methods pass `NoRecorder`, so that choice is visible where it is made.

A `PieceMap` also keeps a flat copy of the squares around the centre, which `GameState::piece_at` and `is_empty` read instead of hashing the coordinate. The copy cannot drift from the map, because both halves are private fields written only by `PieceMap`'s own `insert` and `remove`, each of which updates both. It is a speed choice, not a limit: a piece on any coordinate (the `editor_*` methods accept any) is still held by the map and read through it. `PieceMap::mirror_matches_map` states the invariant as a check, and the corpus walkers assert it after their transitions and undos. They have to, because a comparison with the clone-and-`apply_action` reference reads the same `PieceMap` and so cannot see a stale copy. Do not add a third writer, do not give `PieceMap` a `DerefMut` or a public mutator, do not let either half be written apart from the other, and do not make the recorder trait public or generic beyond what the two current callers need.

**Validation.** `GameState::validate(&rules, &board)` is the canonical check for a state that did not come from this crate's own constructors or `apply_action`; `DirectEngineClient::load_state` calls it. Every state `apply_action` produces passes it, including a finished game, which keeps the turn context of the action that finished it (winning does not end the final turn, so nothing resets it). That was reconciled in `validate`'s contract, not in the transition, because changing the transition would change `position_hash()` for finished games and break the saved-game fixtures that pin it. `Rules::validate()` checks a ruleset for internal contradictions; call it wherever a `Rules` is built from anything other than `Rules::standard()`. Its scope is the whole value, not only the setup/gem/placement-region checks it started with -- an ability-config field the engine only implements correctly for one value (`abilities.sap.parallel_offset`, rejected unless `1`) belongs here for the same reason a duplicate fixed-piece coordinate does.

**Ability areas.** A Wave's fan and a Sap's region are each defined in exactly one place: a private traversal (`for_each_area_coord` in `abilities/wave.rs` and in `abilities/sap.rs`) that visits every square the ability sweeps. An option's `targets` -- what it eliminates -- are the eliminable enemies met on that walk, by the one predicate Wave and Sap share (`abilities::is_eliminable_enemy`); `WaveOption::area` and `SapOption::area` -- the whole on-board region, whether or not anything stands in it -- are the other consumer of the same walk. A client that draws an ability's reach therefore cannot drift from what the ability does, and nothing carries a second copy of the geometry. This moves no responsibility into the engine: which squares an ability sweeps is the rule that decides what it eliminates, so it was already the engine's, walked to build `targets`; `area` only reads it out, and the presentation of it (where to focus, how to shade) stays in the client. The area is computed on demand from `(option, rules, board)` and deliberately not stored on the option: options are built for every eligible pair at every node of a search, and whatever they carry is paid for there. A Wave's firing end is derived the same way (`WaveOption::origin`, crate-private: nothing outside the engine needs it). The walk's order is a contract, not an implementation detail: `targets` is in that order, a notation record's elimination list is compared in that order (for a Wave it is what selects between a pair's two directions), and so changing the order stops saved games from replaying. `wave_and_sap_elimination_lists_follow_the_order_their_area_is_walked` pins it at the notation layer, the wave and sap unit tests pin the geometry itself, and each ability's randomized test checks its `targets` against its `area`.

**Asking whether an ability is open.** After a Move, Swap or Launch the turn ends unless an ability can follow, and the engine asks that with a yes-or-no query per ability (`has_fire_option` and its siblings) that runs the same walk as the option list. What an ability offers is decided in that walk, never in one of its two callers, and `turn/ability_query_tests.rs` states the move-relevance rules a second time: change the two together.

**Resignation is a result, not an action.** `turn::resign(&mut GameState, Side)` ends a game in `Playing`: the opponent of the resigning side wins by `WinMethod::Resignation`. Either side may resign at any point, whoever is to move and whatever stage the turn has reached, because giving up is not a move; it is rejected, with the state untouched, in `Setup` and once the game is over. It is deliberately not a `turn::Action`. Every `Action` is something `legal_actions` enumerates and a search explores, so a resignation there would be offered at every node of every search, would change `Action`'s canonical order, and would need a notation form, which is a grammar decision this file has not made. So it appears in none of `legal_actions`, `SearchPosition` (a search never resigns), canonical notation or `GameState::history`: the result is recorded in `last_win` and nowhere else, and the pieces and turn context are left as they were, as when an action wins, so `validate` still accepts the state. The consequences are real and accepted: a resigned game's notation ends at its last real action (partway through a turn, if the resignation cut one short), replaying it reconstructs the pieces as they stood then -- with that turn closed, as any canonical record closes its turn -- rather than the result, and `require_save_point` already refuses finished games, so there is no saved-game form of a resignation. How a finished game's result is kept belongs to whatever layer stores matches, not to the engine. The intended shape is the owner's: a match's history shows its turn records followed by the result -- winner and method, for example `C: VICTORY(RESIGNATION)` -- so that a replay of a game that stops abruptly knows how and why it stopped. That result is data beside the turn records, read from `GameState::last_win`; its exact display and storage form is not decided. If the engine itself is ever to record a resignation -- a history entry, a notation form, a saved-game field -- decide the grammar here first. `WinMethod::Resignation` is not a board consequence and `check_win` never returns it; code that matches `WinMethod` exhaustively must handle it.

**Resignation is for human players only.** AI, search, simulation and training never produce, request or consume one, and that is not something to relax without the owner. It holds structurally, not by convention: a `Player` returns an index into the legal actions, which do not include it; `SearchPosition` has no door for it and its roots must be `Playing`, so a resigned game can never be searched; `run_match` and `run_batch` refuse a start that is not `Playing`, and `BatchSummary::record` refuses a resignation result instead of counting it; and `amalgam-sim` does not depend on `amalgam-client`, where a front end is offered `resign`. A bot or player interface added later must not offer a way to resign. `a_resigned_game_offers_nothing_and_accepts_nothing`, `a_resigned_game_cannot_be_searched`, `a_resigned_game_is_not_a_place_to_start_a_match_or_a_batch` and `a_resignation_is_refused_and_changes_nothing` pin the enforcement points. A game that ended by resignation is not training or evaluation data -- it says nothing about the position's value -- so anything that reads recorded human games must skip or set aside `WinMethod::Resignation` results.

**The search boundary.** `amalgam_engine::search_position::SearchPosition` is a history-free, reversible view of a `Phase::Playing` position; its full contract is in the module docs. The parts a later change must not casually break: it runs the engine's own `apply_action_core`, so there is never a second copy of the rules; the inner `GameState` is never exposed (a curated read API, plus `to_game_state()` for tests and interop); `apply` is atomic (an `Err` leaves the position untouched) and returns a `#[must_use]`, non-`Clone` `UndoToken`; `undo` panics in every build unless the token was issued by that position for its most recent unmatched apply (a token carries its position's lineage, its depth, a never-decremented generation and the journal boundary); `depth()` counts atomic applies, not turns; roots must be `Playing` and are copied without history. Enumeration is the same door twice: `SearchPosition::legal_actions_into(&mut Vec<Action>)` fills a buffer the caller owns straight from the position, with no `GameState` copy, and `turn::legal_actions` is a thin wrapper over the same crate-private `turn::legal_actions_core` -- the shape `apply_action` has over `apply_action_core` -- so what a client is offered and what a search explores cannot drift apart. The buffer is cleared first, even when nothing is legal (a finished game offers nothing), and keeps its capacity; the order is canonical, ascending `Action` order, a function of the position alone. `legal_actions_core` is an implementation seam, not a second public enumeration API: a caller holding a `GameState` uses `legal_actions`, one holding a `SearchPosition` uses `legal_actions_into` (or `list_legal_actions`, below, when it will apply from the list), and search never carries legality code of its own. The pathway is pinned by `search_position/enumeration_tests.rs` (every node of exhaustive and sampled walks, and whole playouts unwound again, against the clone-and-`apply_action` reference and an independently assembled by-category answer) and, through the public API, by `amalgam-scenarios/tests/search_position_equivalence.rs`. `apply` re-validates exactly as `apply_action` does, by re-running the option enumerators, because it can be handed anything. A search applies only what the position enumerated moments before, so there is a second door for that, and its proof is a type, not the caller's care: `SearchPosition::list_legal_actions(&mut ActionList)` writes the same canonical list as `legal_actions_into` and stamps it with the lineage, depth and most recent apply's generation of the position state it was made in, and `apply_listed(&list, index)` applies one entry through the same `apply_action_core`, journal, key and `UndoToken`, skipping only the option re-check. An `ActionList`'s actions and stamp are private to `search_position/action_list.rs` and it reads as a slice, so nothing outside that module can make a list say what the position did not offer, and `apply_listed` panics in every build unless the position is in exactly the state the list was made in (a stale, foreign or never-filled list, or an index past its end, all refuse). A debug build runs the skipped check anyway -- `apply_action_core` takes a `VERIFY` constant and what it means is decided in one place, `confirm` in `turn.rs` -- so every test that applies a listed action re-proves the claim that made the check unnecessary. `search_position/listed_tests.rs` and, through the public API, `amalgam-scenarios/tests/search_position_equivalence.rs` hold the path to the validating `apply` and the clone-and-`apply_action` reference at every node they walk; any further fast path needs the same.

### `amalgam-client`

Shared human-client boundary and direct adapter over the engine.

It may translate engine concepts into stable client-facing action/view types. It must not invent legality.

Every `ActionIntent` variant that resolves to an engine option built from a pair of pieces (`Fire`, `Wave`, `Sap`, `Launch`) carries that pair explicitly, not just the derived values (target/amplified/launched piece) that happen to usually be unique. `Launch` needs it because, with only three jade-family pieces per side, two different pairs can produce options that collapse to the same derived values; without the pair, the client would silently apply whichever the engine happened to enumerate first. If a new ability is added with the same "pick one of several source pairs" shape, give its `ActionIntent` the pair too rather than assuming the derived values will always be unique enough to disambiguate.

A client gets what it needs to present an option from the engine instead of deriving it. Three provided methods on `EngineClient` do that: `preview_action` (the pieces an action would eliminate), `ability_area` (the squares a Wave or Sap covers: the engine's own `area`, one answer per option however many per-target intents name it, and never empty, because an option with nothing to eliminate is never offered) and `resign`. They are provided rather than required so a backend that lacks one keeps compiling, and each default returns `EngineError::Backend` -- unsupported -- rather than an empty or successful answer that a client would read as a fact about the game. Intents resolve to engine options in the one place `DirectEngineClient::resolve_intent` does it, so a stale intent is rejected the same way by `apply`, `preview_action` and `ability_area`. `ability_area` supplies geometry only: not a focus or centre point (presentation, which a client derives from the covered squares) and not a split of the squares an amplifier adds. If a client needs either, add it as a separate provided method rather than growing `AbilityArea` speculatively.

A fourth provided method, `apply_engine_action`, takes an engine `Action` instead of an intent, for the bot's driver (see "`amalgam-ai`"). It goes through the same `apply_action` as a resolved intent, so it is not a way around any check, and its default reports unsupported too. A person's input goes through `apply` or `submit_notation`.

### `amalgam-cli`

The CLI is the primary lightweight development/control client.

It owns:

- commands beginning with `:`;
- stdin/stdout;
- client/session state;
- client-facing messages/presentation;
- file operations for scenarios/saved games/replays;
- orchestration of the shared scenario/replay systems.

The standalone executable should remain a thin shell around the reusable `CliSession`.

### GUI

The GUI is a visual client, not a second rules engine and not a second CLI implementation.

The GUI terminal embeds the **same `CliSession` implementation** used by the standalone CLI. The GUI owns only the terminal widget/input/output presentation and GUI-local effects. A new CLI command must not require a second command implementation in the GUI.

The board client and terminal client both communicate through shared client/engine APIs.

The GUI should receive authoritative state/results and display them. It must not reimplement movement, ability, win, notation, or other gameplay rules.

The Workshop's AI Lab shows what the bot makes of a position, so the GUI also depends on `amalgam-ai`, for the evaluator's breakdown and the score convention, and on `amalgam-scenarios`, for positions to look at. It is a view of the bot, not a second one: it searches through the driver, so at a given depth it shows the computer's choice, and anything it plays goes through the client.

### `amalgam-scenarios`

Owns human-editable scenario documents and saved-game/replay persistence formats.

The scenario format describes a **start-of-turn position**:

- side to move;
- piece kind -> zero or more coordinates;
- optional human-facing name/description.

Piece counts are intentionally not encoded as fixed slots. Omitted piece kinds mean zero; explicit empty arrays are also valid.

Scenario structure is independent of today's inventory limits. Structural validation belongs here; ruleset-dependent legality/inventory validation uses engine rules.

The scenario document format should remain stable, compact, easy for humans/LLMs to generate, and extensible to alternate/sandbox rules without requiring schema changes for every ruleset change.

### `amalgam-sim`

Headless match running for bulk simulation and, later, search bots. In production it depends only on `amalgam-engine`. A `Player` chooses an *index* into the `&[turn::Action]` slice the match runner computed with `turn::legal_actions`; it never calls that function itself and never constructs an `Action`, which keeps the crate to one call site of the engine's enumeration boundary. `run_match` requires a `Phase::Playing` start and bounds a game by *atomic actions*, not turns: the engine has no repetition or draw rule, so two deterministic policies can cycle forever (a test pins that `FirstLegalPlayer` against itself does), and one turn can chain several abilities before a turn-based limit was ever checked. Seeded randomness uses `ChaCha8Rng`, not `StdRng`, whose algorithm is not guaranteed stable across `rand` releases and would silently break seed reproducibility. Determinism tests compare explicit fields, never wall-clock time.

### `amalgam-ai`

Baseline game-tree search over `SearchPosition`. In production it depends only on `amalgam-engine`; its tests and examples also use `amalgam-scenarios` (the tactical fixtures) and `amalgam-sim` (the match runner). It owns three things -- a score convention, an evaluator and a fixed-root-perspective alpha-beta search with move ordering, a transposition table and iterative deepening -- and carries no rules of its own: it lists a position's actions with `SearchPosition::list_legal_actions`, moves with `apply_listed`/`undo`, takes a winner from the engine's own result, and, like the engine, never matches on a `PieceKind` variant (the evaluator asks `Rules` what a kind is for). It deliberately has no pruning other than alpha-beta yet; that belongs to a later gate. Ordering, the table and anything added later are held to the baseline search (`MoveOrder::Canonical` with `TableSize::Off`) and the reference.

**The bot interface is a function, and the adapter sits above both crates.** `search` -- a `SearchPosition`, an `Evaluator` and a `SearchConfig` in, a `SearchResult` out -- is the whole interface: the smallest one that the search tests and the match runner both need (plan Section 17). `search_iterative` is the same search, run depth by depth under a `Budget`, for a caller that has to answer in time. There is deliberately no `Bot` trait and no `amalgam_sim::Player` implementation here, because either would make one of two sibling crates depend on the other. A `Player` answers with an index into the legal actions the runner computed, and `SearchResult::best_action` is always one of the root's listed actions, so a layer above both adapts one to the other by finding the action in that list -- never by constructing one -- as the test-local `SearchPlayer` in `amalgam-ai/tests/sim_players.rs` does. Plan Task 6's `RandomBot` is resolved by this decision, not by a second type: `amalgam-sim`'s seeded `RandomPlayer` already is the deterministic random chooser wired into the headless simulator, and an AI-layer one would repeat it behind another interface. A `Bot` trait is for when something must hold several bots behind one type; add it at the layer that needs it. Nothing here can resign (see "Resignation is for human players only"): `search` refuses a finished game, and its terminal scoring panics on a `Resignation` result instead of valuing it.

**A front end drives a bot; it does not contain one.** Letting a person play the search is a driver above `amalgam-ai` and `amalgam-client`, the one place that knows both: it takes the client's `snapshot()`, searches a `SearchPosition` built from it, and plays the chosen action back through the client, so a bot's move meets the checks a person's does. The search never runs through `EngineClient`: the client's options are the presentation shape, not the engine's (a Wave or a Sap is one option per target, and `EndTurn` is none, because the client offers it through `end_turn`), a search would pay that translation at every node, and `search` already runs on the engine's own `Action`s through a `SearchPosition`. The mapping between an engine `Action` and the client's intents belongs to the client (`action_to_options` and `resolve_intent` are its two directions), and the driver does not carry a second copy of it. How strongly to play -- the evaluator, the budget and, later, named levels -- is policy and stays in `amalgam-ai` (plan Section 16); the driver asks for a level and never decides what one means. It starts as a public module of `amalgam-cli`, which the CLI and the GUI's embedded terminal already share, and becomes a crate of its own only when something outside both needs it (a server hosting a bot opponent, say). Like any bot interface it offers the bot no way to resign (see "Resignation is for human players only"). `EngineClient` and `CliSession` do not learn how the bot chooses, and `amalgam-ai` learns nothing about clients.

**Scores** are from one fixed point of view, the side to move at the root, whoever is to move at the node. A node maximizes when its side to move is the root's side and minimizes otherwise; nothing is negated, the alpha-beta window is in the same perspective, and a turn of several atomic actions needs no special case. A score is either a heuristic `Evaluation` or a terminal result, in disjoint bands of one integer line: `Evaluation` saturates into its band, so no evaluator -- however badly tuned, whatever a learned one outputs -- can outrank a result, which is a property of the type and not of anyone's care. A terminal score carries its distance in *atomic actions* from the root (a nearer win beats a farther one, and a farther loss beats a nearer one), and the winner is the engine's result, never inferred from whose turn it was: a win leaves the side to move unchanged, and a Launch can win for the other side. Because the distance is relative to one search's root, the transposition table stores terminal scores relative to the node and rebases them when reading them out. The details are in `score.rs`.

**Depth** is in completed turns, as "Multi-stage search semantics" prefers, and the points that section leaves open are decided here. `Depth` is non-zero, since a search that looks at no turn has no action to return. It goes down when the *resulting position's* `side_to_move()` differs from the mover's -- asked of the position, never inferred from the action's kind, so an automatic turn end counts as much as `EndTurn` -- and terminal results are read before that rule. A root in the middle of a turn finishes that turn first: depth 1 from there is the rest of the turn. Every horizon leaf is therefore at `TurnStage::Start`, and the evaluator is never asked to judge a position with a turn half-played (`the_evaluator_is_only_asked_about_turn_boundaries_from_the_roots_side_once_per_leaf`). Termination rests on the engine's stage order (`Start`, `PostPrimary`, `PostLaunch`, never back), which bounds a turn at three atomic actions (`a_turn_never_takes_more_atomic_actions_than_the_stages_allow`); an engine change that let a turn run on without advancing its stage would break it. `SearchStats` counts positions, atomic actions and completed turns separately, and a benchmark or a bot configuration must not quote one as another.

**A position with no legal action** is valued by the static evaluator, exactly as a horizon leaf is, and is not searched further; at the root the search returns `best_action: None`. It is not a win or a loss, because the engine reports neither and a search must not invent a result, and it is not a pass, because that is a rule the engine does not have. It can arise only at the first stage of a turn (`EndTurn` is legal at every later one). If the engine ever turns the situation into a result, the search follows the engine. `a_side_with_nothing_to_play_is_valued_where_it_stands` pins it, with the hand-worked numbers of `a_root_with_no_legal_action_is_an_evaluation_not_a_result` and `a_side_to_move_with_nothing_to_do_mid_tree_is_valued_by_the_evaluator`.

**Choosing the action.** The chosen action is the first, in the engine's canonical order, of those with the best value. At the root an action takes over from the best so far only if it is strictly better, or as good and listed earlier, so the choice is a function of the position alone -- the iteration order of the position's hash map never reaches it (`the_answer_does_not_depend_on_the_order_the_pieces_were_inserted_in`) -- and it is what the reference computes, so the two are compared on the action as well as the value. Gate 4 **kept** this rule rather than weakening it to "any best action". Move ordering leaves the root alone, and below the root neither the order nor the table can change the choice, since a node's value does not depend on them. Iterative deepening does reorder the root, trying the previous depth's choice first, and keeps the rule by searching each action listed before the best so far with a window one wider, so that a tie is seen as one. Anything else that reorders the root must do the same.

**Move ordering** (`amalgam-ai/src/order.rs`) is killers, then history, then canonical order, learned afresh by each call (an iterative search keeps it from one depth to the next) and applied below the root. It only picks which index is applied next: an `ActionList` is never reordered. `MoveOrder::Canonical` turns it off, which with `TableSize::Off` is the Gate 3 search and, with the reference, what a change to ordering is checked against: the same score and action, in a different number of nodes.

**The transposition table** (`amalgam-ai/src/table.rs`) lives inside one search call, so one `Rules`, board, evaluator and root side fill and read it; a table that outlived a call would have to be scoped by all of them. A stored value or bound answers a node only with **exactly** the turns left that it was searched with, since a deeper search finds a different value, and the root is never answered from it. It changes the work and never the score or the action. It keeps no best move to order by, which was measured not to help (the module has the figures). It takes a position to be worth the same however it was reached, which a repetition rule would end. Besides the reference, every entry it leaves is checked by itself against a fresh search (`amalgam-ai/src/search/table_audit.rs`).

**Iterative deepening** (`search_iterative`, in `iterative.rs`) searches one turn ahead, then two, under a `Budget` of nodes, time or both. Each depth answers with the action and score `search` gives at that depth (`amalgam-ai/tests/search_iterative.rs`); what the shallower ones leave behind, a move to try first and the ordering memory, only saves work, and the benchmark's `deepening` row shows how much. A depth that the budget cuts short is dropped whole, so an answer is always a fixed-depth one, and the first depth is never cut short, so there is always an answer. It also stops once the result is a proven win or loss, or there is nothing to play. With a time budget the depth reached depends on the machine: tests and benchmarks use node budgets or fixed depths. A budget is checked where an action is about to be applied, never between an apply and its undo.

**Undo.** `scoped_apply` is the one place the search applies an action (with `apply_listed`), and it undoes before returning whatever its closure computed, so no `return`, `break` or `?` between the two can carry a cutoff past an undo. A list is good again after an apply that was undone, and an apply that was not undone makes the next `apply_listed` from that list panic, in every build, instead of applying to the wrong position. Both searches also assert, in every build, that the root's depth and key are as they found them. A second apply site, or an early exit between an apply and its undo, defeats this and deserves the scrutiny a third writer to `pieces` would.

**The evaluator** is a pure function of a position and a perspective: read-only, exactly antisymmetric (`evaluate(p, s) == -evaluate(p, s.opposite())`), independent of the order a position lists its pieces in, and role-based. `BasicEvaluator`'s weights are placeholders with sensible relative sizes, validated against nothing: tuning is Gate 5 work, and changing a weight is a strength question, not a tidy-up. The contract is checked over corpora, for the production weights and for deliberately lopsided ones, in `amalgam-ai/tests/evaluator.rs`.

**The reference** (`amalgam-ai/tests/common/reference.rs`) is an independent minimax. It shares only what is being searched *for* -- the score convention and the evaluator -- and none of how: it clones a `GameState` and moves with `turn::apply_action` and `turn::legal_actions`, the path every client uses, and it recurses one whole turn at a time rather than one atomic action, so depth is structural and no counter is decremented on a condition. The production search is held to it, in both move orders and with and without a table, on value, chosen action and, unpruned, the statistics of the whole tree, across hand-worked positions, random positions, every built-in scenario and playouts from each, mid-turn roots and every stage of a three-action turn (`amalgam-ai/tests/search_vs_reference.rs`). `Pruning::Off` is a measuring mode, not a way to search: it walks exactly the tree alpha-beta walks, with no cutoffs, which is what lets the tree walk itself -- depth accounting, terminal handling, stage handling -- be compared node for node apart from the pruning, and it is the baseline for what alpha-beta saves. Any later stage (a table, deepening, further ordering) is checked against both.

**The search benchmark** is `amalgam-ai/benches/search_throughput.rs`, beside what it measures, so the two siblings gain no edge. Its positions are its own frozen scenario files (`benches/positions/`), not the built-ins, so that replacing the `standard` placeholder moves none of its figures. Read a change's exact counts there before its times.

**Tactical fixtures** are the `tactic_*` scenarios in `amalgam-scenarios/scenarios/`, each hand-authored and minimal so that a failure points at one idea: an immediate win, a win that takes two or three actions of one turn, a forced defense, a capture that loses the piece back, goal progress with nothing to take, and a swap no step can reach. `amalgam-ai/tests/tactics.rs` states what is true of each -- a forced position has one best action, an equivalent one a set of them, pinned exactly -- and never pins a heuristic value, which moves with the weights. They are in `builtin_names()`, so `amalgam-scenarios/tests/search_position_equivalence.rs` walks them like every built-in, and `every_tactical_fixture_has_a_test_and_every_test_a_fixture` keeps the registered `tactic_*` set and the tests' set the same.

**The strength harness** (`cargo run --release -p amalgam-ai --example strength -- A B`) plays two search configurations against each other from a seeded series of openings, each opening with both colours, through the match runner. It ends a game as unfinished when a position repeats, which is sound only while its players choose from the position alone: a player that remembers earlier positions, or runs against a clock, has to be played to the action limit.

### `amalgam-strategy`

The planning bot and the strategy track's tools: watching and matching bots, reviewing recorded games, tactics puzzles. Its purpose is to find out how the game is won, play that, and show the owner where a rule looks broken.

- **Judgement is this crate's; search is `amalgam-ai`'s.** It decides what to aim for and what a position is worth for those aims, and `amalgam-ai`'s search picks the moves through the `Evaluator` trait. It asks the engine every rules question.
- **A claim about strategy is something that runs.** An idea is a plan in the code; a tactic is a puzzle in `puzzles/`; "stronger" means the bot wins more in `arena` from varied openings and still solves every puzzle. Prose alone establishes nothing, so there is no strategy document.
- **Bots share blind spots**, so matches between them do not show that a strategy is good. Games against the owner are the outside check: each one the bot loses becomes a puzzle, or a logged reason why not.
- **It opens from `openings.txt`**, which holds setups picked to get pieces moving. By the owner's decision the `standard` layout, chosen for older rules, is not a basis for judging strategy; it remains a fixture for code, rules and speed tests.
- **Deterministic**: asked the same positions in the same order, it chooses the same turns.

## Canonical notation vs player input

Canonical notation represents a **complete turn record** and is used for history/replay/persistence.

A human client may accept action-only input such as:

```text
rG(4,-8)~(5,-9)
```

and supply the current turn/side before passing the resulting canonical record to the engine.

The canonical engine grammar remains strict. Do not weaken it to support convenience shortcuts.

A future shorthand/alias parser may sit above canonical notation if it proves useful, especially for faster keyboard play, but it must normalize into the same authoritative engine actions/notation path.

When notation contains only a subset of optional follow-up actions, the client may preview the record and ask whether to end the turn anyway. The engine itself does not own the prompt.

## Scenarios and saved games

Scenarios are start-of-turn positions. They do not encode `PostPrimary`, `PostLaunch`, or other transient mid-turn stages.

Saved games are complete-game records consisting of an initial start position plus completed canonical turn records. A saved game must never silently capture a partial turn. A game that ended by resignation has no record of it: resignation is not a turn record (see "Resignation is a result, not an action" under `amalgam-engine`) and `require_save_point` refuses finished games.

Replay must reconstruct the game through the same authoritative action/notation path used by normal clients.

Saved games carry the `rules_id` and `final_position_hash` they were produced under, captured from a real `Rules`/`GameState` in their one constructor; loading hard-fails on a mismatch rather than loading something silently wrong. `require_save_point` is the one place that decides whether a state may be persisted (`Playing` at `TurnStage::Start` only), and every save path calls it rather than re-deriving the check. Scenario and saved-game writes go through `write_atomically` (temp file plus rename); its known limits are in that function's doc comment. The `saved_games/` fixtures are produced by `examples/gen_fixtures.rs` driving the real engine -- regenerate them, do not hand-edit. Growing the fixture set into a broader teaching/tactical library is AI-evaluation-driven work (plan Section 26, Task 10): add positions when something consumes them, not speculatively.

## Purity, determinism, and AI readiness

The engine should be designed so its core transitions are deterministic and cheap.

Amalgam itself has no hidden information and no randomness: `amalgam-engine` has zero external dependencies today, on purpose, which also means there is no RNG reachable from rules code. Every action's legality and consequences are fully determined by the visible board. This is the fact that licenses treating future search as a classical adversarial two-player perfect-information problem (minimax/negamax-family search); if a future ruleset variant ever introduces hidden information or randomness into the rules themselves, that invalidates this assumption and needs to be revisited explicitly here, not patched around in a search layer built for a different kind of game.

Future AI search may explore enormous numbers of branches. Therefore, without embedding an AI algorithm into the engine, the core should remain friendly to:

- cheap legal-action generation;
- compact action representations;
- deterministic action/state identity;
- efficient state copying or reversible apply/undo;
- minimal unnecessary allocation in hot paths;
- optional/low-overhead instrumentation;
- transposition-table-friendly state hashing;
- headless simulation.

Do not prematurely replace clear data structures solely on speculation. Performance changes should be driven by representative benchmarks and profiling. However, do not introduce architecture that would make later apply/undo, compact state identity, or search-oriented representations impossible.

History/persistence bookkeeping should not become an unavoidable cost for every temporary search node. When the engine model evolves, prefer optional/external recording for high-volume simulation while preserving authoritative history for normal play/replay.

AI must consume the engine rather than duplicate its rules. `amalgam-ai` may later optimize search aggressively, including parallelism and specialized memory structures, without adding AI-specific branches throughout the engine.

In the search layer, lean on Rust's type system for its invariants more heavily than the rest of this codebase has needed to. Mistakes there are unusually expensive: a broken `undo` or a hash left out of sync with the pieces it describes does not crash, it silently corrupts every node above it in the tree, and the visible symptom is a bot that plays worse rather than a test failure. Prefer making the invariant impossible to violate over documenting it -- an undo step that returns a value consumable only by the matching undo call; a newtype for any dense board index that search introduces, distinct from `Coord`; incremental-hash maintenance kept behind the same mutation entry point as the piece data it hashes, never a second call a caller could forget to make. This is the same instinct `GameState`'s `pub(crate)` fields and `editor_*` escape hatch already apply at the engine layer, applied harder in the highest-consequence code in the project. It cuts the other way too: do not reach for elaborate generic typestate machinery (encoding `TurnStage` as a family of marker types, say) merely because it is more type-safe in principle -- if enforcing one invariant that way makes an unrelated small change touch generic bounds across the layer, it has traded one drift risk for another. The test for any invariant is whether it can be made a compile error for close to zero added complexity; if yes, type it; if it would take real type-system machinery, a runtime assertion checked in tests (an incrementally maintained hash against a fresh recompute, for example) is the better trade.

## State identity and replay

There are two identities, with two different jobs.

**`GameState::position_hash()` is the replay identity**: a deterministic 64-bit hash of rules-relevant state, used for replay verification and saved-game integrity. It excludes history text, client/UI state, and the shared turn counter (`turn_number` tracks how many rounds have elapsed, not a property of the position -- see the doc comment on `position_hash` for the reasoning). It includes `TurnStage`/`moved` turn context, and includes setup bookkeeping (`setup.step`/`setup.placed`) only while `phase == Setup`, since a `Playing` position loaded directly (from a scenario) and the identical position reached by actually completing setup must hash the same. It is frozen -- saved games pin its values -- and stays a full recompute; a new `WinMethod` takes the next code and no existing code changes. Normal hash-collision handling still applies.

**`SearchPosition::key()` (a `SearchKey`) is the search identity**: an opaque 64-bit identity for the rules-relevant decision state -- the pieces, side to move, turn stage, the moved coordinates as a set and, once the game is over, the winner -- excluding history, the turn counter, setup bookkeeping and, for a finished game, the stale turn context a win leaves behind. It is a distinct type so it cannot be confused with `position_hash()`, and it is maintained incrementally at the engine's one mutation door, with `recompute_key()` as the from-scratch oracle. What it covers and excludes, how it is derived and why, and its numeric codes are in the module docs of `search_position/identity.rs`. The rule for changing it: the key function is a contract. Every tag, mixing constant and numeric code is part of the identity, codes are never renumbered (a new variant takes the next number), and the tests pin actual key values, so a change can only be deliberate. Deriving each key on demand, instead of from the plan's precomputed random table, is a documented deviation: a table needs the dense coordinate index and, when measured, would have saved well under 1% of an apply/undo cycle. Revisit only if apply and enumeration costs fall by an order of magnitude (plan Section 11). For `Playing` positions the two identities carry the same information and partition positions identically, which the tests check; for a finished game the search key is deliberately coarser -- it records the winner, not how the game was won, so with the same pieces and the same winner a win on the board and a win by resignation are one search identity but two replay identities.

**Neither identity is scoped by ruleset.** What was computed under one set of rules does not hold under another, so whatever keeps results by key must either live inside one borrow of a `Rules`, as the search's transposition table does, or be scoped by the rules as well as the key -- never by a hash alone. `Rules::id` (a short, manually-bumped identifier like `"standard-v1"`) names the configuration a constructor builds, and an engine test holds each constructor to an id of its own and to exactly the rules that id names (`each_constructor_has_an_id_that_names_exactly_its_rules`). It does not identify a value whose public fields were changed after it was built, so a table that outlives one search needs more than the id.

Replay identity and search identity are different concerns and should not be conflated.

The same caution applies to actions, not just state. Three different granularities all reasonably get called "an action" in this project: canonical notation (a complete turn -- history/replay/persistence, and the sketched future network transport; see "Design for AI first, but not AI only"); `turn::Action` (one atomic engine action -- what `legal_actions()` enumerates and `apply_action` consumes); and a future search-internal compact action representation (see `AMALGAM_AI_IMPLEMENTATION_PLAN.md`). The last must convert to/from `turn::Action` through one authoritative path rather than being treated as interchangeable with it under a different name. It does not exist yet, on purpose: the search pathway enumerates `turn::Action` itself, which is `Eq + Ord` and canonically ordered, and a compact form waits for a search that consumes it and a measurement showing that the representation, rather than movement generation, is where the time goes (the `enumeration_components` group in `amalgam-sim/benches/engine_throughput.rs` is where that is read).

`turn::legal_actions(...)` is the canonical complete atomic action-enumeration boundary and is the one function client code should call to answer "what can this side do right now" -- do not re-derive the same answer by calling the individual `available_*` functions and unioning the results by hand (`amalgam-client`'s `DirectEngineClient` calls `legal_actions` and maps each `Action` to the richer client-facing shape it needs). Specialized `available_*` functions may still be called directly for a narrower, categorized query, but the complete-enumeration answer should only be computed in one place. A search that holds a `SearchPosition` does not copy it into a `GameState` to call this: `SearchPosition::legal_actions_into` (and `list_legal_actions`, its stamped form) runs the same implementation on the position's own state into a caller-owned buffer (see "The search boundary" under `amalgam-engine`), so it is not a second implementation to keep in step.

`legal_actions()` and every `available_*` function return a sorted, deterministic order. This matters beyond cosmetics: `state.pieces` is a `HashMap`, so without an explicit sort, both the order of the returned list *and* which coordinate of an unordered ability pair gets labeled "first" internally depend on the process's randomized hasher rather than the position itself -- two logically identical positions built by inserting the same pieces in a different order could otherwise produce different-looking (and non-`Eq`) action lists. If a new ability or query function is added, give its result the same treatment (`eligible_pairs` in `abilities.rs` already canonicalizes its pair ordering for exactly this reason; a new function built on it inherits that for free).

`legal_actions` sorts once, at the end, ascending by `Action`'s derived `Ord`, so the kinds come in the order Move, Swap, Launch, Fire, Wave, Sap, EndTurn. That order is what "canonical" means here: anything that takes the first legal action or breaks a tie by index depends on it, so reordering `Action`'s variants is a behavior change, not a tidy-up (`the_kinds_of_action_sort_in_the_documented_order` pins it). The sort is unstable on purpose: two actions compare equal only if they are equal, so the result is exactly what a stable sort would give, without the scratch space a stable sort may allocate.

## Multi-stage search semantics

An atomic `turn::Action` is not necessarily a turn boundary. `Move`/`Swap` may be followed by `Launch` or an ability, `Launch` may be followed by an ability, and the side to move changes only when the engine actually ends the turn. Search perspective must therefore follow `SearchPosition::side_to_move()`, not blindly alternate at every action. A textbook negamax recurrence that negates every child score and flips `alpha`/`beta` after every atomic action is incorrect here. For the first correct implementation, prefer fixed-root-perspective minimax/alpha-beta (max when the current side is the root side, min otherwise) because its score convention is easiest to audit. Side-to-move-relative negamax is also valid, but it must change sign and swap/negate the alpha-beta window **only when the side to move changes** after applying an action. Automatic turn completion counts just as much as an explicit `Action::EndTurn`; detect it from the resulting position, not from the action variant alone.

Search depth needs an explicit unit. **Prefer completed-turn depth for the nominal search limit while retaining atomic `turn::Action`s as the tree edges.** Decrement remaining search depth only when the transition changes `side_to_move()`; actions that leave the same side choosing another action consume nodes/action plies but not a completed-turn unit. Handle terminal results before this transition rule, because a winning action does not change the side to move. This aligns leaves to a comparable strategic horizon without inventing composite turn actions or a second move generator. If an implementation instead chooses atomic-action depth, it must define and test a turn-completion extension so it does not silently evaluate a temporary mid-turn state. Report completed turns, atomic actions, and nodes separately. `SearchPosition::new` deliberately accepts mid-turn roots, so tests must cover them. Do not infer strategic value from continuation length alone: longer chains are a search-ordering clue at most, not a proxy for move quality.

The search has a simple independent minimax oracle for shallow test positions, and what “no legal actions” means for search is decided; both are described under `amalgam-ai`. Every candidate path and alpha-beta cutoff must undo its `UndoToken`; after search, the root position, search depth, and key must be restored exactly.

## Testing requirements

For every gameplay feature, prefer tests of the form:

```text
legal action
 -> state transition
 -> elimination/outcome
 -> next turn or game-over
```

For notation:

```text
canonical record
 -> parse
 -> authoritative actions
 -> state
```

For persistence/replay:

```text
starting position + history
 -> replay
 -> identical states/outcomes
```

When useful, assert exact state equality or a deterministic state identity.

Scenario fixtures should be reusable as regression and future AI benchmark positions.

Further rules for tests:

- Do not depend on the layout of the `standard` scenario fixture: it is a placeholder that will be replaced by hand-authored fixtures. Assert composition instead of coordinates, discover moves through `legal_actions`, or build a minimal position; and do not pin fixture-dependent counts (perft included) -- compare apply/undo against the clone-based reference relatively, or pin a count on a hand-authored position inside the test.
- Every optimized or search-side path is checked against the reference path (a clone plus `apply_action`) and, for identity, against the from-scratch oracle (`recompute_key`), over enough real positions to matter. A pinned count that a deliberate rules change moves is re-measured against an independent implementation, not loosened. A reference proves nothing about a structure it shares with the path under test, so an optimization that adds a second copy of some state (the dense half of `PieceMap`, say) is also checked by asserting that structure's own invariant directly, wherever the corpora walk.
- A test that samples a corpus asserts its own coverage (that it actually reached the rule under test), so a corpus that stops reaching that rule fails instead of passing vacuously.
- A test is only proven live if it fails when the code it guards is deliberately broken. For code where a silent bug is the expensive kind (identity, undo, the mutation funnel), break it on purpose once and confirm.

## Client command rules

CLI commands use a `:` prefix and belong to the client layer.

Examples include:

```text
:help
:state
:legal
:history
:scenario ...
:save ...
:savegame ...
:loadgame ...
:replay ...
:reset
:end
```

Do not move filesystem/stdin/stdout responsibilities into the engine.

The standalone CLI and GUI embedded terminal must use the same command/session implementation.

## GUI constraints

Keep the GUI usable, but defer broad visual polish unless it materially improves testing or exposes a real usability defect.

The board renderer is a protected subsystem. Preserve:

- one coherent source-space board scene;
- one final screen transform;
- cached scene composition;
- transient hover overlays instead of rebuilding the full scene every mouse move;
- no duplicate coordinate transforms;
- no per-frame engine legality queries.

Small usability fixes are appropriate when encountered (for example, an inaccessible End Turn control), but do not redesign the GUI merely to make development tools more convenient. Existing GUI interaction behavior is not automatically authoritative; when UX is intentionally redesigned, specify the intended behavior explicitly rather than inferring it from legacy implementation.

## Documentation discipline

There are only a few documents, each with one job. Keep it that way.

- **Root `README.md`**: the project owner's own introduction, goals and licensing statement, in the owner's voice. It is not an agent-maintained document: change it only when the owner asks.
- **`AGENTS.md`** (this file): durable architecture, invariants and decisions.
- **`AMALGAM_AI_IMPLEMENTATION_PLAN.md`**: sequencing, rationale and technique for the AI phases. It is subordinate to this file and must not establish conflicting architecture; if the two disagree, the plan is wrong and gets corrected. It is planning, not history: when a step ships, move any durable conclusion here and delete or mark done the plan's step. It is expected to shrink.
- **Package `README.md`s**: one concise package-purpose statement each. They never establish architecture.
- **`agent-log/`**: what changes from session to session: a task queue per track, one dated log per session, and reference material for unfinished work. `agent-log/README.md` has the rules. It never establishes architecture: a decision that lasts moves into this file.
- **Code comments**: local rationale, the reason for a non-obvious choice, and any measured figure, next to the code it justifies. When a change closes a specific review finding, tie it to a doc comment on the regression test that pins it down (`/// Regression test for <finding-id>: ...`) rather than tracking fixes in a separate findings document -- the id scheme itself may vary between review rounds; what matters is that a future reader can tell, from the code alone, which finding a given test closes.

Do not add handoff, review or status documents anywhere else. What the next session needs goes in its track's `agent-log/next-*.md`; what this session did goes in its log. Fold what is durable -- a decision, an invariant or a constraint, with its reason -- into this file, once, where a future reader will look for it.

Outside `agent-log/`, do not write changelogs or status narratives ("this pass fixed ..."): version control records what changed. Do not put volatile figures in this file -- test counts, node counts, throughput, fixture-dependent measurements, line numbers -- because they go stale silently; name the test or command that produces them instead. Do not refer to a document or section that does not exist, and when you rename or remove a section, fix everything that points at it (code comments and CI included).

## Licensing

The code is under the GNU AGPL v3 or any later version (`LICENSE`; the SPDX identifier is the workspace manifest's `license`, which every crate inherits with `license.workspace = true`), and the game itself -- its rules and design -- is under CC BY-SA 4.0 (`LICENSE-CC-BY-SA-4.0`). The owner's own statement of both, with the reasons, is in the root `README.md`. Both license files are the licenses' unmodified texts: do not edit them. A new dependency must be compatible with the AGPL v3, and a new crate takes the workspace's license rather than choosing its own.

## Process and verification

CI (`.github/workflows/ci.yml`) is the gate, and the reasons behind individual jobs are in that file's comments. It runs `cargo fmt --check`; clippy with `-D warnings`; build and test on one pinned Rust version; a plain `cargo check` on the declared MSRV (Rust 1.75) for every crate except `amalgam-gui`, which declares its own higher `rust-version`; a compile check of `amalgam-sim`'s and `amalgam-ai`'s benches; the GUI's own jobs; and a script that cross-checks `Board.svg` against the engine's board constants. Every cargo invocation uses `--locked`, and `Cargo.lock` is committed. `scripts/check.sh` runs the same checks locally, and `scripts/setup-toolchain.sh` installs the pinned compiler in a fresh chat sandbox.

Never describe untested work as tested. An earlier session did -- it reported passing tests for code that did not compile, and only a later review with a compiler noticed. If you are working in an environment without `cargo`, say so plainly and flag the change as unverified; the next reader should not have to guess which claims in a summary were actually checked.

## Current roadmap

### Phases 1–4 — closed

Foundation hardening (crate boundaries, `GameState` encapsulation, validation, canonical `legal_actions`, CI), scenario/position infrastructure (`amalgam-scenarios`), replay/game records (saved games, `:replay`/`:checkout`, regression fixtures) and headless simulation (`amalgam-sim`) are done. Their durable rules are stated in the sections above; what changed and when is in version control, not here.

### Phase 5 — AI foundations

Sequencing, rationale and technique live in `AMALGAM_AI_IMPLEMENTATION_PLAN.md`; the measured figures there are snapshots, re-measured with the `perft` example and the `amalgam-sim` benches.

- canonical legal-action enumeration -- done: `turn::legal_actions` for clients and `SearchPosition::legal_actions_into` / `list_legal_actions` for search are one implementation behind its doors. What remains is making the work inside it cheaper (the plan's Section 22 records where the time goes), not re-deriving legality;
- efficient state/action identity -- done for *positions* (`SearchPosition::key()`); for actions, `turn::Action` (`Eq + Ord`, canonically ordered) is what search enumerates, and a compact `SearchAction` waits for a consumer and a measurement;
- apply/undo -- done (`SearchPosition`), as a checked door (`apply`) and the stamped fast door a search uses (`apply_listed`), both benchmarked against clone-and-`apply_action` by the `transition/` and `perft/` groups of `amalgam-sim/benches/engine_throughput.rs`; read the current ratios there rather than from a figure here;
- baseline search -- done: `amalgam-ai`'s fixed-root-perspective alpha-beta over `SearchPosition`, held to an independent reference and a tactical fixture suite (see `amalgam-ai`). What it deliberately leaves out is Gate 4's work (plan Section 32);
- board geometry precomputed for search -- begun, inside the engine: `Board`'s membership and golden-square tests read a dense grid built from the board tables, and `GameState`'s point lookups read the dense copy inside `PieceMap`, each behind accessors that did not change. The golden-line neighbor tables are still hashed (plan Sections 22 and 23 say what that costs); the small sets a `Rules` carries are searched instead. Extend that pattern -- internal structures behind unchanged accessors, each checked against the structure it mirrors -- rather than exposing them;
- transposition support -- done: a table keyed on `SearchKey`, inside one search (see `amalgam-ai` and "State identity and replay");
- search statistics -- done (`SearchStats` counts positions, atomic actions and completed turns separately); optional traces remain;
- bot/player interface -- decided: `search` is a function, and the adapter to `amalgam-sim`'s `Player` sits above both crates (see `amalgam-ai`);
- bot in a client -- done: `:bot`, in the standalone CLI and the GUI's terminal, through a driver above `amalgam-ai` and `amalgam-client`, not a bot inside either (see `amalgam-ai`). What a person plays against -- the levels, the start layouts, and whether a repeated position ends or draws a game, which the engine has no rule for -- is the owner's decision, not an agent's;
- this phase assumes `amalgam-sim`'s headless match runner and scripted/random players already exist -- they are a precondition here, not a Phase 5 deliverable.

**Status.** Gates 1 to 4 are complete: `SearchPosition` apply/undo and `SearchKey` (Gate 1), the action-enumeration pathway with its equivalence tests and benchmarks (Gate 2, plan Tasks 4 and 5), the baseline search (Gate 3, plan Tasks 7-10: score convention, simple evaluator, independent reference, alpha-beta over `SearchPosition`, tactical fixtures) and efficient search (Gate 4: move ordering, iterative deepening with budgets and the transposition table; plan Section 32). Plan Task 6, the AI-facing `RandomBot`, is resolved by the bot-interface decision under `amalgam-ai` rather than by a new type. The bot can be tried from a client (`:bot`). The owner's first milestone is a bot that plays reasonably well, which still needs Gate 5 (judging positions better, and measuring that it does). The engine-side speed work is in place (the stamped fast path, the dense lookups above, and what a profile of the ordered search then showed, plan Section 22); anything further waits for a new profile, judged against the search benchmark.

**Roadmap phases and AI gates are different levels of planning, not two consecutive checklists.** The phases in this file describe broad project workstreams; Gates 0–6 in `AMALGAM_AI_IMPLEMENTATION_PLAN.md` are narrower exit criteria for AI implementation. The mapping is not one-to-one: Gates 0–4 primarily complete Phase 5 (AI foundations and usable search); Gate 5 primarily belongs to Phase 6 (strength evaluation and self-play); Gate 6 may span Phase 6 and later advanced-AI work. Do not finish every gate and only then return to the phases. Update this roadmap, the gate status, and durable architecture rules as each milestone lands; close a phase when its scope is complete, not merely because a gate number was reached.

### Phase 6 — AI training/evaluation

- self-play;
- replay corpus;
- training-data derivation;
- deterministic benchmark scenarios;
- evaluation suites.

The strategy track (`amalgam-strategy`) runs alongside: its bot is a baseline to beat, and its games and puzzles start the corpus and the suites.

### Phase 7 — Networking

- serialized action protocol;
- authoritative server loop;
- state synchronization and state identities;
- desync detection/recovery.

### Later

- richer CLI/TUI presentation;
- GUI scenario/developer tooling;
- GUI polish;
- player setup presets;
- replay UI.

## Change discipline for future agents

Before making a change, answer:

1. Which layer owns this responsibility?
2. Can it be implemented without duplicating rules?
3. Does it change a public contract? If so, why is the change necessary?
4. Does it preserve deterministic/replayable behavior?
5. Does it make a future AI/search implementation easier or harder?
6. Can the change be isolated and tested independently?
7. Is there existing documentation here that should be updated rather than creating a new document?

When uncertain, prefer the smallest coherent change that preserves intentional public contracts. Existing implementation is evidence, not automatically the specification: if code is incorrect, obsolete, or conflicts with the intended architecture, fix or replace it at the layer that owns the concept rather than preserving it with adapters, flags, compatibility logic, or special cases.

Implement at the root: identify the layer that owns the behavior and put the requirement there instead of accumulating patches around the current implementation.

Do not use GUI convenience, CLI convenience, or speculative AI needs as a reason to move responsibilities into the core engine.

If a change alters rules behavior, re-measure any empirical figure quoted in a comment (for example the measured game-length range behind `MatchConfig`'s default) rather than assuming it still holds.
