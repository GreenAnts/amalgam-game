//! Fixed-root-perspective alpha-beta over a [`SearchPosition`].
//!
//! The Gate 3 baseline (plan Section 25, Stage B) with the first of Gate 4's
//! speed-ups: below the root it tries likely cutoffs first ([`MoveOrder`]).
//! It has no transposition table, no iterative deepening and no time or node
//! budget yet. Each addition is held to the baseline, which is still here
//! ([`MoveOrder::Canonical`]), and to the independent reference.
//!
//! # The tree
//!
//! The edges are the engine's atomic [`Action`]s, enumerated by
//! `SearchPosition::list_legal_actions` and applied and undone with
//! `apply_listed`/`undo`: there is no second move generator and no composite
//! "whole turn" move. A turn can take several atomic actions (a move, then a
//! launch, then an ability) and the side to move changes only when the engine
//! ends the turn -- by an explicit `EndTurn`, by an ability, or automatically
//! because nothing further is available. So the search never assumes that an
//! action passes the move to the opponent: it **asks the resulting position**
//! whose turn it is.
//!
//! # Perspective
//!
//! Scores are from the root side's point of view (see [`crate::score`]), always.
//! A node whose side to move is the root's side maximizes and any other
//! minimizes, so nothing is negated and a same-side continuation needs no
//! special case; the alpha-beta window is in the same fixed perspective
//! throughout. (Side-to-move-relative negamax is also valid -- but only if it
//! flips sign and window when the side changes, not at every action -- and is
//! deliberately not used, because this form is the easiest to audit.)
//!
//! # Depth
//!
//! The nominal depth is counted in **completed turns**, not atomic actions
//! ([`Depth`]): it goes down by one exactly when an applied action changes the
//! side to move, and by nothing when the same side goes on to choose another
//! action. A depth of `1` searches the root side's whole turn, however many
//! atomic actions it takes, and evaluates where it ends up; `2` also searches
//! the opponent's whole reply; and so on. Two things follow, and both are
//! tested:
//!
//! * **Every horizon leaf is at a turn boundary** (`TurnStage::Start`), because a
//!   leaf is reached only by an action that ended a turn. The evaluator is
//!   therefore never asked to judge a position in which the side to move is in
//!   the middle of a turn, with a piece already moved and an ability pending.
//! * **A root that starts mid-turn** (`SearchPosition::new` accepts one: a bot is
//!   sometimes asked to choose a turn's *next* action) first finishes that
//!   turn: depth counts turn boundaries from the root, so depth `1` from the
//!   middle of a turn is the rest of that turn.
//!
//! Terminal results are scored **before** the depth rule is applied: an action
//! that wins leaves the side to move unchanged (and a win by a Launch can even
//! be the opponent's), so it never looks like a turn boundary and its result is
//! read from the finished position, never from the horizon.
//!
//! Termination rests on a guarantee of the engine's: every action either ends
//! the game, ends the turn, or advances the turn's stage (`Start`, then
//! `PostPrimary`, then `PostLaunch`, and never back), so only a bounded number
//! of actions can follow one another without the side changing, and the
//! recursion is at most that many times `depth` deep. The tests observe that
//! bound (`a_turn_never_takes_more_atomic_actions_than_the_stages_allow`).
//!
//! # Choosing the action
//!
//! Ties are broken by the engine's canonical action order: the chosen action
//! is the **first** one, in that order, whose value is the best. That is a
//! consequence of one comparison -- a child replaces the best so far only if it
//! is *strictly* better -- and of trying the root's actions in that order. It
//! makes the choice a function of the position alone, and it is exactly what
//! the reference oracle computes, so the two are compared on the action, not
//! only the value.
//!
//! # Move ordering
//!
//! Below the root the order actions are tried in is free: it changes what
//! alpha-beta leaves out and nothing else, because a node's value does not
//! depend on it and a root action's value is exact whenever it beats the best so
//! far. So [`MoveOrder`] changes the node counts and never the score or the
//! action. **The root itself is never reordered**, which is what keeps the rule
//! above. Something that does reorder it (the previous iteration's best first,
//! with iterative deepening) can keep the rule too, by searching an action
//! listed before the current best with a window one wider, so that a tie is
//! seen as one.
//!
//! # A position with no legal action
//!
//! A `Playing` position in which the side to move has no legal action is scored
//! by the **static evaluator**, exactly as a horizon leaf is -- it is not a
//! win or a loss, because the engine reports neither and a search must not
//! invent a result -- and it is not searched further. At the root the search
//! returns `best_action: None`. This can happen only at the first stage of a
//! turn: `EndTurn` is legal at every later stage, so a side that has moved
//! always has at least that.
//!
//! # Undo
//!
//! Every applied action is undone on every path, including alpha-beta cutoffs,
//! because there is no way to apply one without undoing it: `scoped_apply` is
//! the only place that applies an action, and it hands the position back before
//! returning whatever the closure computed. [`search`] then checks, on every
//! call and in every build, that the position's depth and key are what they
//! were; a position quietly left wrong would corrupt everything searched after
//! it, so a loud failure is the safe one.
//!
//! The same discipline is what keeps the fast apply sound. Each node lists its
//! actions into an `ActionList`, which the position stamps with the state it
//! listed them in, and applies from it with `apply_listed`, which does not check
//! them again. The list is good again after every undo, because the position is
//! then the state it listed -- and an apply that was not undone would make the
//! next one panic, in every build, instead of quietly applying an action to the
//! wrong position.
//!
//! # Resignation
//!
//! A search never resigns and never consumes a resignation. A finished game's
//! result is read with an exhaustive `match` on `WinMethod` whose `Resignation`
//! arm panics, so the day a new method is added, the compiler asks what it
//! means for a search.

use std::fmt;
use std::num::NonZeroU32;

use amalgam_engine::{Action, ActionList, Phase, SearchPosition, Side, TurnStage, WinMethod};

use crate::eval::Evaluator;
use crate::order::{Memory, Picker};
use crate::score::Score;

/// How deep to search, in completed turns (see the module documentation): at
/// least one, because a search that looks at no turn has no action to return.
///
/// Not "plies" and not atomic actions: depth `6` is six completed turns, three
/// by each side, which can be many more atomic actions than that. Benchmarks
/// and bot configurations must not suggest that it is six ordinary board-game
/// moves' worth of anything else.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Depth(NonZeroU32);

impl Depth {
    /// `turns` completed turns, or `None` for zero.
    pub fn new(turns: u32) -> Option<Depth> {
        NonZeroU32::new(turns).map(Depth)
    }

    /// The number of completed turns.
    pub fn get(self) -> u32 {
        self.0.get()
    }
}

/// Whether the search cuts off branches that cannot change the result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Pruning {
    /// Alpha-beta. The default, and what a bot uses.
    #[default]
    AlphaBeta,
    /// No cutoffs: plain minimax over exactly the same tree. It returns the same
    /// score and action, slower, and visits every node a turn-bounded walk can
    /// reach -- which is what lets a test compare the tree walk itself (depth
    /// accounting, terminal handling, stage handling), node for node, against
    /// the independent reference, separately from the pruning. It is also the
    /// baseline for what alpha-beta saves.
    Off,
}

/// The order a node's actions are tried in below the root (see the module
/// documentation). It decides how much alpha-beta can leave out, never the score
/// or the action returned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MoveOrder {
    /// Killer moves, then history, then the engine's order. The default, and
    /// what a bot uses.
    #[default]
    KillersAndHistory,
    /// The engine's canonical order at every node: the Gate 3 search, which the
    /// ordered one is checked against.
    Canonical,
}

/// What to search for: how deep, whether to prune and in what order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchConfig {
    pub depth: Depth,
    pub pruning: Pruning,
    pub order: MoveOrder,
}

impl SearchConfig {
    /// Alpha-beta to `depth` completed turns, likely cutoffs first.
    pub fn new(depth: Depth) -> Self {
        SearchConfig {
            depth,
            pruning: Pruning::AlphaBeta,
            order: MoveOrder::KillersAndHistory,
        }
    }

    /// Plain minimax to `depth` completed turns: see [`Pruning::Off`]. With no
    /// cutoffs there is nothing to order by, so it walks in the engine's order.
    pub fn unpruned(depth: Depth) -> Self {
        SearchConfig {
            depth,
            pruning: Pruning::Off,
            order: MoveOrder::Canonical,
        }
    }
}

/// What a search did, counted three ways that must not be confused (plan
/// Section 18; `AGENTS.md`, "Multi-stage search semantics"): positions, atomic
/// actions and completed turns are different quantities, and a benchmark that
/// quoted one as another would misstate the work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SearchStats {
    /// Positions visited, the root included.
    pub nodes: u64,
    /// Atomic actions applied: every visited position but the root was reached
    /// by exactly one, so this is always `nodes - 1`.
    pub atomic_actions: u64,
    /// Applied actions that changed the side to move: the turn boundaries
    /// crossed, which is what [`Depth`] counts along any one line.
    pub completed_turns: u64,
    /// Positions where the engine had reported a winner.
    pub terminal_nodes: u64,
    /// Positions evaluated because the depth ran out (always at the first stage
    /// of a turn).
    pub horizon_leaves: u64,
    /// Positions evaluated because the side to move had no legal action.
    pub no_action_nodes: u64,
    /// Nodes at which alpha-beta left actions unsearched, because they could not
    /// change the result. Zero without pruning -- and with it, nonzero exactly
    /// when the search visited fewer positions than the same search without
    /// (the tree it walks is the unpruned one with subtrees left out, and a cutoff
    /// at the last action a node tried leaves nothing out, so it is not counted).
    pub cutoffs: u64,
}

/// The outcome of a search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchResult {
    /// The action to play: always one of the root's legal actions, as
    /// `SearchPosition::legal_actions_into` and `list_legal_actions` list them,
    /// and the first in that order among those of equal best value. `None` only
    /// if the side to move at the root has no legal action.
    pub best_action: Option<Action>,
    /// The value of the root, from the root side's perspective: exact (it is the
    /// minimax value to the searched depth, pruned or not).
    pub score: Score,
    pub stats: SearchStats,
}

/// Why a search could not be run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchError {
    /// The position given is not `Playing`: a finished game has a result and
    /// nothing left to search (and a search never reads a resignation). A
    /// position reached by `apply` is finished when the action won.
    NotPlaying(Phase),
}

impl fmt::Display for SearchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SearchError::NotPlaying(phase) => write!(
                f,
                "cannot search a position in {phase:?}: only a Phase::Playing position has \
                 anything to search"
            ),
        }
    }
}

impl std::error::Error for SearchError {}

/// Search `position` to `config.depth` completed turns and return the best
/// action for its side to move.
///
/// `position` is the root: it may be in the middle of a turn, and need not be a
/// fresh position (the search measures everything from where it finds it). It
/// is handed back exactly as it was -- same depth, same key, same pieces --
/// whatever the search did to it in between, and that is checked.
///
/// The result is a function of the position, the evaluator and the
/// configuration, and of nothing else: the same inputs give the same action,
/// score and statistics on every run.
pub fn search<E: Evaluator + ?Sized>(
    position: &mut SearchPosition<'_>,
    evaluator: &E,
    config: SearchConfig,
) -> Result<SearchResult, SearchError> {
    if position.phase() != Phase::Playing {
        return Err(SearchError::NotPlaying(position.phase()));
    }

    let depth_before = position.depth();
    let key_before = position.key();

    let mut searcher = Searcher {
        evaluator,
        root_side: position.side_to_move(),
        root_depth: depth_before,
        pruning: config.pruning,
        order: config.order,
        stats: SearchStats::default(),
        plies: Vec::new(),
        memory: Memory::default(),
        best_root_action: None,
    };
    let score = searcher.visit(
        position,
        config.depth.get(),
        Score::NEG_INFINITY,
        Score::INFINITY,
    );

    // Always checked, in every build: see "Undo" in the module documentation.
    assert!(
        position.depth() == depth_before,
        "the search left its root {} actions deep, from {depth_before}",
        position.depth()
    );
    assert!(
        position.key() == key_before,
        "the search left its root position changed"
    );

    Ok(SearchResult {
        best_action: searcher.best_root_action,
        score,
        stats: searcher.stats,
    })
}

/// Apply the action at `index` of `list`, run `inside` on the resulting
/// position, and undo the action before returning what `inside` returned.
///
/// This is the one place the search applies an action. Pairing the apply with
/// its undo in one function makes "every applied action is undone on every
/// path" something the search cannot get wrong: there is no `return`, `break`
/// or `?` between the two for a cutoff to take, because the only code that runs
/// between them is the closure, and whatever it returns, the position is handed
/// back first. (A panic inside `inside` unwinds past the undo; the position is
/// then not to be used again, as after any panic.)
///
/// `list` must be the one this position listed in the state it is in, which is
/// what every caller holds: it is filled at the top of the node, and everything
/// applied inside is undone before the next action is taken from it. If that
/// were ever not so, `apply_listed` panics rather than apply an action the
/// position did not offer.
fn scoped_apply<'r, R>(
    position: &mut SearchPosition<'r>,
    list: &ActionList,
    index: usize,
    inside: impl FnOnce(&mut SearchPosition<'r>) -> R,
) -> R {
    let token = position.apply_listed(list, index);
    let result = inside(position);
    position.undo(token);
    result
}

/// What the nodes of one atomic ply reuse, one after another: their list of
/// legal actions and the order it is tried in. So the search allocates these
/// once per ply rather than at every node.
#[derive(Default)]
struct Ply {
    actions: ActionList,
    picker: Picker,
}

/// One search's state: the root it is measuring from, what it has counted and
/// learned, and the per-ply buffers it reuses.
struct Searcher<'e, E: Evaluator + ?Sized> {
    evaluator: &'e E,
    /// The side to move at the root: whose perspective every score is from.
    root_side: Side,
    /// `position.depth()` at the root: the root may be a position that already
    /// has applies outstanding, and every distance is measured from it.
    root_depth: usize,
    pruning: Pruning,
    order: MoveOrder,
    stats: SearchStats,
    plies: Vec<Ply>,
    /// The cutoffs seen so far, which [`MoveOrder::KillersAndHistory`] orders by.
    memory: Memory,
    /// The first action, in canonical order, to reach the best root value.
    best_root_action: Option<Action>,
}

impl<E: Evaluator + ?Sized> Searcher<'_, E> {
    /// The value of `position`, from the root side's perspective, with `remaining`
    /// completed turns left to search. `alpha` and `beta` are the usual window,
    /// in that same fixed perspective: the best the maximizing side can already
    /// guarantee, and the best the minimizing side can.
    fn visit(
        &mut self,
        position: &mut SearchPosition<'_>,
        remaining: u32,
        mut alpha: Score,
        mut beta: Score,
    ) -> Score {
        self.stats.nodes += 1;

        // A finished game comes first, before anything about depth: winning does
        // not change the side to move, so such a position never looks like a turn
        // boundary and must not be mistaken for the horizon or searched on.
        if position.phase() == Phase::GameOver {
            self.stats.terminal_nodes += 1;
            return self.terminal_score(position);
        }

        // The horizon. `remaining` reaches zero only when an applied action ended
        // a turn (it is what decrements it), so a leaf is always where a turn
        // begins.
        if remaining == 0 {
            debug_assert_eq!(
                position.turn_stage(),
                TurnStage::Start,
                "a horizon leaf must be at a turn boundary"
            );
            self.stats.horizon_leaves += 1;
            return self.static_score(position);
        }

        let ply = position.depth() - self.root_depth;
        if self.plies.len() <= ply {
            self.plies.resize_with(ply + 1, Ply::default);
        }
        // Taken out so the loop below can borrow `self` for the recursion; put
        // back below on the one path out.
        let Ply {
            mut actions,
            mut picker,
        } = std::mem::take(&mut self.plies[ply]);
        position.list_legal_actions(&mut actions);

        let score = if actions.is_empty() {
            // See "A position with no legal action" in the module documentation:
            // an evaluation, never a result. `EndTurn` is legal at every stage
            // after the first, so this can only be the first.
            debug_assert_eq!(
                position.turn_stage(),
                TurnStage::Start,
                "only the first stage of a turn can offer no action at all"
            );
            self.stats.no_action_nodes += 1;
            self.static_score(position)
        } else {
            let mover = position.side_to_move();
            let maximizing = mover == self.root_side;
            let mut best = if maximizing {
                Score::NEG_INFINITY
            } else {
                Score::INFINITY
            };

            // The root is tried in the engine's order, which is what makes the
            // first best action the chosen one.
            let ranked = self.order == MoveOrder::KillersAndHistory && ply > 0;
            picker.start(&actions, ranked.then_some((&self.memory, ply)));
            let mut tried = 0;
            while let Some(index) = picker.next(&actions, &self.memory) {
                tried += 1;
                let value = scoped_apply(position, &actions, index, |child| {
                    self.stats.atomic_actions += 1;
                    // Asked of the position that resulted, never inferred from the
                    // kind of action: an automatic end of turn counts as much as
                    // `EndTurn`, and a winning action (which leaves the side
                    // alone) is handled by the finished-game check above.
                    let child_remaining = if child.side_to_move() == mover {
                        remaining
                    } else {
                        self.stats.completed_turns += 1;
                        remaining - 1
                    };
                    self.visit(child, child_remaining, alpha, beta)
                });

                if maximizing {
                    // Strictly better, so among equals the first in canonical
                    // order stays the choice.
                    if value > best {
                        best = value;
                        if ply == 0 {
                            self.best_root_action = Some(actions[index].clone());
                        }
                    }
                    if best > alpha {
                        alpha = best;
                    }
                } else {
                    if value < best {
                        best = value;
                    }
                    if best < beta {
                        beta = best;
                    }
                }

                if self.pruning == Pruning::AlphaBeta && alpha >= beta {
                    // Nothing after this action can change the node's value or the
                    // window it was given: the other side already has a better
                    // alternative higher up, or this side has found all it needs.
                    if tried < actions.len() {
                        self.stats.cutoffs += 1;
                    }
                    if ranked {
                        self.memory.note_cutoff(ply, &actions[index], remaining);
                    }
                    break;
                }
            }
            best
        };

        self.plies[ply] = Ply { actions, picker };
        score
    }

    /// The heuristic value of a position nobody has won, from the root's side.
    fn static_score(&self, position: &SearchPosition<'_>) -> Score {
        Score::from(self.evaluator.evaluate(position, self.root_side))
    }

    /// The value of a finished game, from the root's side, read from the
    /// engine's own result: who won as the engine says, and how many atomic
    /// actions from the root it took.
    fn terminal_score(&self, position: &SearchPosition<'_>) -> Score {
        let result = position
            .last_win()
            .expect("a finished position carries its result");
        match result.method {
            WinMethod::ReachedGoal | WinMethod::Elimination => {}
            WinMethod::Resignation => unreachable!(
                "a search never produces or consumes a resignation (AGENTS.md, \"Resignation is \
                 for human players only\")"
            ),
        }
        let distance = u32::try_from(position.depth() - self.root_depth)
            .expect("a search is nowhere near u32::MAX actions deep");
        if result.winner == self.root_side {
            Score::win_in(distance)
        } else {
            Score::loss_in(distance)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_must_look_at_least_one_turn_ahead() {
        assert_eq!(Depth::new(0), None);
        assert_eq!(Depth::new(1).map(Depth::get), Some(1));
        assert_eq!(Depth::new(u32::MAX).map(Depth::get), Some(u32::MAX));
    }

    #[test]
    fn alpha_beta_with_ordering_is_the_default_and_the_rest_is_explicit() {
        let depth = Depth::new(2).unwrap();
        assert_eq!(Pruning::default(), Pruning::AlphaBeta);
        assert_eq!(MoveOrder::default(), MoveOrder::KillersAndHistory);
        assert_eq!(SearchConfig::new(depth).pruning, Pruning::AlphaBeta);
        assert_eq!(SearchConfig::new(depth).order, MoveOrder::default());
        assert_eq!(SearchConfig::unpruned(depth).pruning, Pruning::Off);
        assert_eq!(SearchConfig::unpruned(depth).order, MoveOrder::Canonical);
        assert_eq!(SearchConfig::unpruned(depth).depth, depth);
    }
}
