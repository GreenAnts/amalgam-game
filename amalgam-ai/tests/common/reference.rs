//! The independent reference: a plain, slow minimax that the production search
//! is checked against (plan Section 25, Stage A; Section 33, Task 8).
//!
//! "Independent" is the whole point, so it is worth saying exactly what this
//! shares with the production search and what it does not.
//!
//! **Shared**, because they are what is being searched *for*, not how:
//! `Score` and its terminal convention, and the `Evaluator` (the reference
//! judges leaves with the same one, so that a disagreement is about the search
//! and not about the evaluation).
//!
//! **Not shared**:
//!
//! * *The transition and enumeration path.* The reference never touches a
//!   `SearchPosition` to move: it clones a `GameState` and calls
//!   `turn::apply_action` / `turn::legal_actions` -- the path every client
//!   uses, with history and everything -- where the search uses `apply`/`undo`
//!   and `legal_actions_into`. (It builds a `SearchPosition` only to hand a
//!   leaf to the evaluator, which takes one.)
//! * *The shape of the recursion.* The search recurses one atomic action at a
//!   time and counts depth by noticing a change of side. The reference
//!   recurses **one whole turn at a time**: [`Reference::completions`]
//!   enumerates every way the side to move can finish its turn (an inner walk
//!   over its same-side continuations), and the outer recursion treats each
//!   such completion as one move, so depth is structural -- one level per turn
//!   -- and no counter is ever decremented on a condition.
//! * *The perspective and the combining.* Every completion within a turn is the
//!   same player's, so a node is a plain `max` or `min` over its completions,
//!   chosen by whose turn it is, with no window, no sign and no cutoff.
//! * *Terminal handling.* A finished game is simply a kind of completion, scored
//!   from the engine's result and its distance when the line is built, so it
//!   cannot be hidden by a depth cutoff.
//!
//! It is deliberately simple enough to trust by reading, and slow: it clones a
//! state per node and keeps every completion of a turn alive at once.

use amalgam_ai::{Evaluator, Score};
use amalgam_engine::{turn, Action, Board, GameState, Phase, Rules, SearchPosition, Side};
use amalgam_engine::{WinMethod, WinResult};

/// What the walk visited, in the production search's own terms, counted
/// independently. For a search with no pruning every field must equal the
/// search's, because both walk exactly the same tree.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Counts {
    /// Atomic actions applied (every node but the root was reached by one).
    pub atomic_actions: u64,
    /// Applied actions that handed the move to the other side.
    pub completed_turns: u64,
    /// Positions where the engine had reported a winner.
    pub terminal_nodes: u64,
    /// Positions evaluated because the depth ran out.
    pub horizon_leaves: u64,
    /// Positions evaluated because the side to move had no legal action.
    pub no_action_nodes: u64,
}

impl Counts {
    /// Positions visited, the root included.
    pub fn nodes(&self) -> u64 {
        1 + self.atomic_actions
    }
}

/// The reference's answer for one root.
#[derive(Debug)]
pub struct Outcome {
    /// The minimax value of the root, from the root side's perspective.
    pub score: Score,
    /// The first root action, in canonical order, whose value is `score`; `None`
    /// only if the root has no legal action.
    pub best_action: Option<Action>,
    /// The exact minimax value of choosing each root action, in canonical
    /// order. (The search only reports the best; this is what lets a test say
    /// something about the others.)
    pub root_values: Vec<(Action, Score)>,
    pub counts: Counts,
}

/// One way for the side to move to finish its turn.
enum Completion {
    /// The game ended during the turn, `atomic_actions` into it.
    Won {
        result: WinResult,
        atomic_actions: u32,
    },
    /// The turn ended and play passed to the other side, in `state`.
    Boundary {
        state: GameState,
        atomic_actions: u32,
    },
}

/// A completion, with the first action of the line that reached it.
struct Line {
    first: Action,
    completion: Completion,
}

struct Reference<'a> {
    rules: &'a Rules,
    board: &'a Board,
    evaluator: &'a dyn Evaluator,
    root_side: Side,
    counts: Counts,
}

/// The minimax value of `state` searched to `turns` completed turns, from the
/// perspective of the side to move at `state`, by plain exhaustive minimax over
/// whole turns. `state` must be `Playing` (it may be mid-turn: its own turn is
/// then the first to be completed) and `turns` at least one.
pub fn minimax(
    state: &GameState,
    rules: &Rules,
    board: &Board,
    evaluator: &dyn Evaluator,
    turns: u32,
) -> Outcome {
    assert_eq!(state.phase(), Phase::Playing, "a root must be playing");
    assert!(turns >= 1, "a search looks at least one turn ahead");

    let mut reference = Reference {
        rules,
        board,
        evaluator,
        root_side: state.current_side(),
        counts: Counts::default(),
    };

    let lines = reference.completions(state);
    if lines.is_empty() {
        reference.counts.no_action_nodes += 1;
        return Outcome {
            score: reference.static_value(state),
            best_action: None,
            root_values: Vec::new(),
            counts: reference.counts,
        };
    }

    // The lines of one first action are contiguous (the walk is depth-first in
    // canonical order), and the root side maximizes over all of them.
    let mut root_values: Vec<(Action, Score)> = Vec::new();
    for line in &lines {
        let value = reference.line_value(line, turns, 0);
        match root_values.last_mut() {
            Some((first, best)) if *first == line.first => *best = (*best).max(value),
            _ => root_values.push((line.first.clone(), value)),
        }
    }

    let score = root_values
        .iter()
        .map(|(_, value)| *value)
        .max()
        .expect("there is at least one line");
    let best_action = root_values
        .iter()
        .find(|(_, value)| *value == score)
        .map(|(action, _)| action.clone());

    Outcome {
        score,
        best_action,
        root_values,
        counts: reference.counts,
    }
}

impl Reference<'_> {
    /// Every way the side to move at `state` can finish its turn, in the
    /// canonical order of the actions that make the lines up.
    fn completions(&mut self, state: &GameState) -> Vec<Line> {
        let mut lines = Vec::new();
        self.extend(state, 0, None, &mut lines);
        lines
    }

    /// Walk every continuation of the turn in progress at `state`, which is
    /// `used` atomic actions into it, adding each finished line to `out`.
    fn extend(
        &mut self,
        state: &GameState,
        used: u32,
        first: Option<&Action>,
        out: &mut Vec<Line>,
    ) {
        let side = state.current_side();
        let actions = turn::legal_actions(state, self.rules, self.board, side);
        // A turn already under way can always be ended, so a line that began can
        // always finish; were it otherwise, the branch would silently vanish
        // from the minimax instead of being a counted no-action node.
        assert!(
            used == 0 || !actions.is_empty(),
            "a turn in progress must offer at least EndTurn"
        );
        for action in actions {
            let mut child = state.clone();
            turn::apply_action(&mut child, self.rules, self.board, side, action.clone())
                .expect("an action from legal_actions applies");
            self.counts.atomic_actions += 1;
            let first_action = first.cloned().unwrap_or_else(|| action.clone());
            let used = used + 1;

            if child.phase() == Phase::GameOver {
                self.counts.terminal_nodes += 1;
                out.push(Line {
                    first: first_action,
                    completion: Completion::Won {
                        result: child.last_win().expect("a finished game has a result"),
                        atomic_actions: used,
                    },
                });
            } else if child.current_side() != side {
                self.counts.completed_turns += 1;
                out.push(Line {
                    first: first_action,
                    completion: Completion::Boundary {
                        state: child,
                        atomic_actions: used,
                    },
                });
            } else {
                // The same side still has the move: the turn goes on.
                self.extend(&child, used, Some(&first_action), out);
            }
        }
    }

    /// The value of one completed turn: a result as scored, or the position the
    /// turn ended in, `turns_left` turns from the horizon and `atomic_so_far`
    /// atomic actions from the root before this turn began.
    fn line_value(&mut self, line: &Line, turns_left: u32, atomic_so_far: u32) -> Score {
        match &line.completion {
            Completion::Won {
                result,
                atomic_actions,
            } => self.terminal_value(result, atomic_so_far + atomic_actions),
            Completion::Boundary {
                state,
                atomic_actions,
            } => {
                if turns_left == 1 {
                    self.counts.horizon_leaves += 1;
                    self.static_value(state)
                } else {
                    self.value(state, turns_left - 1, atomic_so_far + atomic_actions)
                }
            }
        }
    }

    /// The value of the start of a turn (`state`, a turn boundary) with
    /// `turns_left` turns still to search.
    fn value(&mut self, state: &GameState, turns_left: u32, atomic_so_far: u32) -> Score {
        let lines = self.completions(state);
        if lines.is_empty() {
            // Nothing to play and no result: an evaluation, not a win or a loss.
            self.counts.no_action_nodes += 1;
            return self.static_value(state);
        }
        let maximizing = state.current_side() == self.root_side;
        let mut best: Option<Score> = None;
        for line in &lines {
            let value = self.line_value(line, turns_left, atomic_so_far);
            best = Some(match best {
                None => value,
                Some(so_far) if maximizing => so_far.max(value),
                Some(so_far) => so_far.min(value),
            });
        }
        best.expect("there is at least one line")
    }

    fn static_value(&self, state: &GameState) -> Score {
        let position = SearchPosition::new(state, self.rules, self.board)
            .expect("a playing position can be evaluated");
        Score::from(self.evaluator.evaluate(&position, self.root_side))
    }

    fn terminal_value(&self, result: &WinResult, distance: u32) -> Score {
        match result.method {
            WinMethod::ReachedGoal | WinMethod::Elimination => {}
            WinMethod::Resignation => unreachable!("no line of play resigns"),
        }
        if result.winner == self.root_side {
            Score::win_in(distance)
        } else {
            Score::loss_in(distance)
        }
    }
}
