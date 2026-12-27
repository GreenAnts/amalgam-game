//! A history-free, reversible view of one engine position, for tree search.
//!
//! This is the engine's search boundary: the smallest engine-owned contract
//! that lets a search apply an action, look at the result, and take it back
//! -- without copying the game and without a second implementation of the
//! rules. It contains no search algorithm and no evaluation; the one thing it
//! keeps beyond the position itself is its search identity (item 8 below).
//!
//! # Contract
//!
//! 1. **One implementation of the rules.** [`SearchPosition::apply`] runs
//!    `turn::apply_action_core`, the very function `turn::apply_action`
//!    wraps, so validation, passive eliminations, abilities, win detection
//!    and turn sequencing are the engine's own rather than a copy that could
//!    drift. The position reached by `apply` is identical -- everything but
//!    history -- to the one `turn::apply_action` reaches on a clone of the
//!    same `GameState`.
//! 2. **Atomic actions.** One `apply` applies one [`Action`]. A turn can take
//!    several (a move, then a launch, then an ability) and
//!    [`side_to_move`](SearchPosition::side_to_move) changes only when the
//!    turn ends, so [`depth`](SearchPosition::depth) counts atomic applies,
//!    *not* turns. A search that wants depth measured in turns must count
//!    side changes itself; nothing here pretends the two are the same.
//! 3. **Exact, ordered undo.** `apply` returns an [`UndoToken`];
//!    [`undo`](SearchPosition::undo) restores the complete position -- pieces,
//!    phase, side to move, turn number, turn context, win state -- exactly.
//!    A token is good only for the position that issued it, and tokens are
//!    consumed most-recent-first; anything else panics (unconditionally, not
//!    only in debug builds): a position quietly left wrong corrupts every
//!    node explored after it, in a tree nobody inspects node by node, so a
//!    loud failure is the safe one.
//! 4. **No history.** The root is copied *without* history, and nothing here
//!    ever records any: a search node must not cost more the longer the real
//!    game has run. `turn::apply_action` remains the only writer of history.
//! 5. **Failure is atomic.** An `Err` from `apply` leaves the position
//!    exactly as it was.
//! 6. **Roots are `Phase::Playing`.** A `Setup` position has its own
//!    placement steps, which are not [`Action`]s, and a finished game has
//!    nothing left to search (the same reason `amalgam-sim`'s `run_match`
//!    refuses one). A `GameOver` position is still *reachable*: it is what
//!    `apply` produces when an action wins, and every later `apply` from it
//!    is rejected.
//! 7. **The engine's state stays private.** The inner `GameState` is never
//!    exposed; the read API is curated so the representation can change (a
//!    dense board, say) without breaking consumers.
//!    [`to_game_state`](SearchPosition::to_game_state) hands out a
//!    history-free copy for tests, oracles and interop. It is a full copy, so
//!    it is not for a hot path.
//!
//! 8. **A search identity, separate from the replay identity.**
//!    [`SearchPosition::key`] is a 64-bit [`SearchKey`] for the position's
//!    rules-relevant decision state -- the pieces, the side to move, the turn
//!    stage and moved coordinates, and once the game is over the winner --
//!    and nothing else: not history, not the shared turn counter. It is *not*
//!    `GameState::position_hash`, the frozen replay identity, and it is not
//!    scoped by ruleset: a table pairs it with `rules().id`. It is maintained
//!    incrementally at the same door every piece change already passes
//!    through, so no change to the board can skip it, and
//!    [`recompute_key`](SearchPosition::recompute_key) computes it from
//!    scratch as the oracle it must always agree with; debug builds check
//!    that on every apply and undo. The `identity` module documents exactly
//!    what is in and out, and why.
//! 9. **Enumeration is the clients' enumeration.**
//!    [`SearchPosition::legal_actions_into`] writes every atomic action the
//!    side to move can take into a buffer the caller owns, straight from the
//!    position -- no `GameState` copy and no second legality system. It is
//!    `turn::legal_actions` with a reusable output: the two run one
//!    implementation (`turn::legal_actions_core`), so what a client is offered
//!    and what a search explores cannot drift apart. The order is canonical --
//!    ascending by `Action`'s `Ord`, a function of the position alone -- and a
//!    finished game offers nothing. The buffer's contents are replaced, never
//!    appended to, and its capacity is kept, so a search holding one buffer
//!    per ply pays for that storage once rather than at every node. Reuse
//!    removes only that list's allocation: a fill still allocates inside the
//!    queries it is built from, and in the target lists that the Launch, Wave
//!    and Sap actions carry.
//! 10. **A fast path whose proof is a type.** `apply` re-validates what it is
//!     given, because it can be given anything: it re-runs the option
//!     enumerators for the action's kind, exactly as `turn::apply_action` does.
//!     A search applies only what the position enumerated a moment before, and
//!     repeating that enumeration was most of what an apply cost. So the
//!     position can list its actions into an [`ActionList`]
//!     ([`list_legal_actions`](SearchPosition::list_legal_actions): the same
//!     list as `legal_actions_into`, in the same order) and apply one of them by
//!     index ([`apply_listed`](SearchPosition::apply_listed)), which skips that
//!     one check and nothing else -- the same transition core, journal, key and
//!     [`UndoToken`], so the result is the one `apply` gives. What lets it
//!     skip is the list's stamp: the lineage, depth and top-frame generation of
//!     the position it was made for, which name one exact state of that
//!     position. `apply_listed` panics, in every build, unless the position is in
//!     that state now, so a stale list cannot apply an action the position did
//!     not offer; and a list's actions and stamp are private to its type, so
//!     nothing outside this module can make one say what the position did not.
//!     A debug build still runs the skipped check on every listed apply and
//!     panics if it fails, so the claim is re-proved by every test that uses the
//!     path.
//!
//! What is deliberately *not* here yet: a compact action representation. It is
//! an optimization to take only when measurement says it is worth it, checked
//! against the reference path like everything else here.

mod action_list;
mod identity;

pub use action_list::ActionList;
pub use identity::SearchKey;

use action_list::Stamp;

use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::board::Board;
use crate::coord::Coord;
use crate::history::HistoryAction;
use crate::mutation::MutationRecorder;
use crate::piece::{Piece, Side};
use crate::rules::Rules;
use crate::state::{GameState, Phase, StateError, TransitionSnapshot, TurnStage};
use crate::turn::{apply_action_core, legal_actions_core, Action, ActionOutcome, TurnError};
use crate::win::WinResult;

/// Hands out each `SearchPosition`'s lineage. The one piece of process-wide
/// state in this crate, and deliberately a bare counter: it only ever makes
/// numbers distinct, so that an `UndoToken` can be matched to the position
/// that issued it, and it never feeds a transition, a key or a result -- the
/// engine's determinism is untouched. `Relaxed` is enough: all that is needed
/// is that no two `fetch_add`s return the same value.
static NEXT_LINEAGE: AtomicU64 = AtomicU64::new(1);

/// Why a [`SearchPosition`] could not be built from a [`GameState`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchPositionError {
    /// Only a `Phase::Playing` position can be a search root. `Setup` has its
    /// own placement steps, and a finished game has nothing left to search.
    NotPlaying(Phase),
    /// The state failed `GameState::validate` against the given rules and
    /// board.
    Invalid(StateError),
}

/// A cell that changed during an `apply`, and what it held before: all an
/// undo needs, because undoing is just putting each cell back, last change
/// first.
#[derive(Debug, Clone, Copy)]
struct CellChange {
    coord: Coord,
    old: Option<Piece>,
}

/// What `apply` leaves behind for `undo`: where this transition's changes
/// start in the journal, and the non-piece state as it was before it.
struct Frame {
    journal_start: usize,
    generation: u64,
    snapshot: TransitionSnapshot,
}

/// The recorder a search runs the transition core with. It does two jobs, both
/// at the one door every piece change passes through: keep the cell change (the
/// journal, so it can be undone) and fold it into the running piece key. The
/// history record is ignored -- and never even built, because the closure is
/// never called.
struct Journal<'a> {
    journal: &'a mut Vec<CellChange>,
    piece_key: &'a mut u64,
}

impl MutationRecorder for Journal<'_> {
    fn cell_changed(&mut self, coord: Coord, old: Option<Piece>, new: Option<Piece>) {
        self.journal.push(CellChange { coord, old });
        *self.piece_key ^= identity::cell_delta(coord, old, new);
    }

    fn action_applied(&mut self, _record: impl FnOnce() -> HistoryAction) {}
}

/// What `undo` replays the journal with: the same door and the same key
/// maintenance, but no journaling, because undoing must not record itself.
/// XOR is its own inverse, so putting each cell back folds in exactly the keys
/// the apply folded in, and the piece key returns to what it was -- by the
/// same arithmetic that changed it, not by a saved copy that could mask a
/// drift.
struct KeyOnly<'a>(&'a mut u64);

impl MutationRecorder for KeyOnly<'_> {
    fn cell_changed(&mut self, coord: Coord, old: Option<Piece>, new: Option<Piece>) {
        *self.0 ^= identity::cell_delta(coord, old, new);
    }

    fn action_applied(&mut self, _record: impl FnOnce() -> HistoryAction) {}
}

/// Proof that an [`apply`](SearchPosition::apply) happened, and the only way
/// to take it back.
///
/// Issued only by `apply` and consumed only by
/// [`undo`](SearchPosition::undo). It is neither `Clone` nor `Copy`, so one
/// apply can be undone at most once, and it has no public constructor, so it
/// cannot be assembled from parts.
///
/// Hand it back to the position that issued it. Every `SearchPosition` has a
/// lineage of its own and `undo` checks it first, so a token from another
/// position is refused however alike the two positions' histories are. It
/// then checks depth, generation and journal boundary, which catch
/// out-of-order use. Dropping a token instead of undoing it is allowed: the
/// position simply stays advanced, and no earlier token can be used until it
/// is unwound.
#[must_use = "an UndoToken must be handed back to SearchPosition::undo, or the position stays advanced"]
#[derive(Debug)]
pub struct UndoToken {
    /// Which `SearchPosition` issued this token: that position's lineage,
    /// unique to it for the life of the process.
    lineage: u64,
    /// Number of outstanding applies once this one was made (always >= 1).
    depth: usize,
    /// Which apply this was, counting every apply the position has ever
    /// made. Never decremented, so no two applies share a value.
    generation: u64,
    /// Length of the journal once this apply had finished.
    journal_end: usize,
}

/// A reversible, history-free position for tree search. See the module
/// documentation for the contract.
///
/// ```
/// use amalgam_engine::{
///     legal_actions, Board, Coord, GameState, Piece, PieceKind, Rules, SearchPosition, Side,
/// };
///
/// let rules = Rules::standard();
/// let board = Board::standard();
/// let mut root = GameState::from_position(&board, std::iter::empty(), Side::Square).unwrap();
/// root.editor_set_piece(Coord::new(0, 0), Piece::new(PieceKind::Amalgam, Side::Square));
/// root.editor_set_piece(Coord::new(2, 0), Piece::new(PieceKind::Amalgam, Side::Circle));
///
/// let mut position = SearchPosition::new(&root, &rules, &board).unwrap();
///
/// // One buffer, refilled at every node of a real search. It holds exactly the
/// // list `legal_actions` gives, without copying the position first.
/// let mut actions = Vec::new();
/// position.legal_actions_into(&mut actions);
/// assert_eq!(actions, legal_actions(&root, &rules, &board, Side::Square));
/// let action = actions.first().expect("a move is available");
///
/// let before = position.key();
/// let token = position.apply(action).unwrap();
/// assert_eq!(position.depth(), 1);
/// assert_ne!(position.key(), before); // a different position, so a different identity
///
/// position.undo(token); // hand the token back: exactly the position we started from
/// assert_eq!(position.depth(), 0);
/// assert_eq!(position.to_game_state(), root);
/// assert_eq!(position.key(), before);
/// ```
pub struct SearchPosition<'r> {
    /// Never exposed and never given history; every change to it goes through
    /// `apply` or `undo`.
    state: GameState,
    rules: &'r Rules,
    board: &'r Board,
    /// Cell changes of every outstanding apply, oldest first.
    journal: Vec<CellChange>,
    /// One per outstanding apply, oldest first.
    frames: Vec<Frame>,
    /// Applies made so far, ever; see `UndoToken::generation`.
    generation: u64,
    /// Distinct for every position built in this process and never changed;
    /// stamped into each token so `undo` can tell whose it is.
    lineage: u64,
    /// XOR of `identity::piece_key` over every piece on the board. Written by
    /// nothing but the two recorders above (and by `new`, once), so it can only
    /// change together with the pieces it describes.
    piece_key: u64,
}

impl<'r> SearchPosition<'r> {
    /// Build a search position from `root`, which must be a valid
    /// `Phase::Playing` position under `rules` and `board`. The root may be
    /// mid-turn (a move already made, a launch already used): a search is
    /// sometimes asked to choose a turn's next action.
    ///
    /// Copies `root` -- without its history -- so the cost is one clone.
    pub fn new(
        root: &GameState,
        rules: &'r Rules,
        board: &'r Board,
    ) -> Result<Self, SearchPositionError> {
        match root.phase {
            Phase::Playing => {}
            Phase::Setup | Phase::GameOver => {
                return Err(SearchPositionError::NotPlaying(root.phase));
            }
        }
        root.validate(rules, board)
            .map_err(SearchPositionError::Invalid)?;
        let state = root.clone_without_history();
        let piece_key = identity::pieces_key(&state);
        Ok(SearchPosition {
            state,
            rules,
            board,
            journal: Vec::new(),
            frames: Vec::new(),
            generation: 0,
            lineage: NEXT_LINEAGE.fetch_add(1, Ordering::Relaxed),
            piece_key,
        })
    }

    /// Write every atomic action the side to move can take into `out`,
    /// replacing whatever it held: exactly the list `turn::legal_actions`
    /// gives for this position, in the same order, without copying the
    /// position first. A finished game offers nothing.
    ///
    /// The order is the engine's canonical one -- ascending by `Action`'s
    /// `Ord` -- and depends on the position alone, so it is the same on every
    /// run and for however the position was reached. `out` is cleared even
    /// when the answer is empty, and its capacity is kept: a search that holds
    /// one buffer per ply pays for that storage once, not at every node.
    /// Indices into `out` mean something only until the next call that fills
    /// it.
    ///
    /// Read-only: the position, its key and its undo tokens are untouched, so
    /// this can be called between an `apply` and the `undo` that takes it back.
    pub fn legal_actions_into(&self, out: &mut Vec<Action>) {
        legal_actions_core(
            &self.state,
            self.rules,
            self.board,
            self.state.current_side,
            out,
        );
    }

    /// [`legal_actions_into`](Self::legal_actions_into) into an [`ActionList`]:
    /// the same actions, in the same canonical order, with the same rules for a
    /// finished game and for storage (the contents are replaced, never appended
    /// to, and the capacity is kept) -- and a stamp saying which state of this
    /// position they were listed in, which is what lets
    /// [`apply_listed`](Self::apply_listed) apply one of them without checking
    /// it again.
    ///
    /// Read-only, like `legal_actions_into`: the position, its key and its undo
    /// tokens are untouched, so this can be called between an `apply` and the
    /// `undo` that takes it back. The list stays good for exactly as long as
    /// the position stays in this state: after any apply it is stale, and after
    /// the matching undo it is good again.
    pub fn list_legal_actions(&self, list: &mut ActionList) {
        list.refill(self.stamp(), |actions| {
            legal_actions_core(
                &self.state,
                self.rules,
                self.board,
                self.state.current_side,
                actions,
            );
        });
    }

    /// Apply the action at `index` of `list`, which this position listed in the
    /// state it is in now, and return the token that undoes it.
    ///
    /// The result is exactly what [`apply`](Self::apply) gives for that action
    /// -- the same transition, key and token -- without re-running the option
    /// enumerators to check an action the position itself enumerated. It cannot
    /// fail: an action this position listed always applies, and the only ways
    /// to get it wrong are misuse, which panics, in every build, before
    /// anything changes:
    ///
    /// * `list` was never filled, or was filled by a different `SearchPosition`;
    /// * the position is not in the state `list` was made for -- it has been
    ///   applied to (or undone) since, and not back to that state;
    /// * `index` is not in `list`.
    ///
    /// A debug build also re-checks, on every call, what the release build
    /// skips, and panics if the action turns out not to be on offer.
    pub fn apply_listed(&mut self, list: &ActionList, index: usize) -> UndoToken {
        self.apply_listed_reporting(list, index).0
    }

    /// [`apply_listed`](Self::apply_listed), also returning the engine's
    /// `ActionOutcome`, as `apply_reporting` does for `apply`.
    pub(crate) fn apply_listed_reporting(
        &mut self,
        list: &ActionList,
        index: usize,
    ) -> (UndoToken, ActionOutcome) {
        let here = self.stamp();
        let listed = list.stamp().unwrap_or_else(|| {
            panic!(
                "SearchPosition::apply_listed was given a list that has never been filled; \
                 fill it with list_legal_actions first"
            )
        });
        assert!(
            listed.lineage == here.lineage,
            "SearchPosition::apply_listed was given a list made by a different SearchPosition \
             (list lineage {}, this position's lineage {}); list a position's actions with \
             that position",
            listed.lineage,
            here.lineage
        );
        assert!(
            listed.depth == here.depth && listed.generation == here.generation,
            "SearchPosition::apply_listed was given a list made for another state of this \
             position (listed at depth {}, generation {}; the position is at depth {}, \
             generation {}); list its actions again after moving it",
            listed.depth,
            listed.generation,
            here.depth,
            here.generation
        );
        let action = list.get(index).unwrap_or_else(|| {
            panic!(
                "SearchPosition::apply_listed was given index {index}, which is out of range \
                 for a list of {} actions",
                list.len()
            )
        });
        self.apply_core::<false>(action)
            .expect("an action this position listed must apply cleanly")
    }

    /// Which state of which position this is: what a list is stamped with when
    /// it is made and compared with when it is applied from. See
    /// `action_list::Stamp` for why this names the state exactly.
    fn stamp(&self) -> Stamp {
        Stamp {
            lineage: self.lineage,
            depth: self.frames.len(),
            generation: self.frames.last().map_or(0, |frame| frame.generation),
        }
    }

    /// Apply one atomic action on behalf of the side to move, exactly as
    /// `turn::apply_action` would, and return the token that undoes it.
    ///
    /// Everything is validated first, so on `Err` the position is exactly as
    /// it was. Applying to a finished game is `Err(GameAlreadyOver)`.
    ///
    /// This re-runs the option enumerators to check the action, as it must for
    /// an action that may have come from anywhere. For an action this position
    /// itself listed, see [`apply_listed`](Self::apply_listed).
    pub fn apply(&mut self, action: &Action) -> Result<UndoToken, TurnError> {
        self.apply_reporting(action).map(|(token, _outcome)| token)
    }

    /// [`apply`](Self::apply), also returning the engine's `ActionOutcome`
    /// for the action. Crate-private so the public contract does not commit
    /// to that type's shape; the tests compare it against the reference path.
    pub(crate) fn apply_reporting(
        &mut self,
        action: &Action,
    ) -> Result<(UndoToken, ActionOutcome), TurnError> {
        self.apply_core::<true>(action)
    }

    /// The one apply, whichever door it came in by: `VERIFY` is whether the
    /// action is checked against the current options (see
    /// `turn::apply_action_core`). Everything else -- the snapshot, the
    /// journal, the key, the frame, the token -- is the same either way.
    fn apply_core<const VERIFY: bool>(
        &mut self,
        action: &Action,
    ) -> Result<(UndoToken, ActionOutcome), TurnError> {
        let side = self.state.current_side;
        let snapshot = self.state.snapshot_transition();
        let journal_start = self.journal.len();
        let piece_key_before = self.piece_key;
        let result = apply_action_core::<_, VERIFY>(
            &mut self.state,
            self.rules,
            self.board,
            side,
            action,
            &mut Journal {
                journal: &mut self.journal,
                piece_key: &mut self.piece_key,
            },
        );
        match result {
            Ok(outcome) => {
                debug_assert_eq!(
                    self.piece_key,
                    identity::pieces_key(&self.state),
                    "the incremental piece key drifted during apply"
                );
                self.generation += 1;
                self.frames.push(Frame {
                    journal_start,
                    generation: self.generation,
                    snapshot,
                });
                let token = UndoToken {
                    lineage: self.lineage,
                    depth: self.frames.len(),
                    generation: self.generation,
                    journal_end: self.journal.len(),
                };
                Ok((token, outcome))
            }
            Err(error) => {
                assert!(
                    self.journal.len() == journal_start && self.piece_key == piece_key_before,
                    "apply_action_core rejected an action after changing the board; \
                     it must validate everything before changing anything"
                );
                Err(error)
            }
        }
    }

    /// Take back the apply that `token` was issued for, restoring the
    /// position exactly. Panics -- in every build -- unless `token` was issued
    /// by this position for the most recent apply that has not been undone;
    /// a failed `undo` changes nothing.
    pub fn undo(&mut self, token: UndoToken) {
        assert!(
            token.lineage == self.lineage,
            "SearchPosition::undo was given a token issued by a different SearchPosition \
             (token lineage {}, this position's lineage {}); hand a token back to the \
             position that issued it",
            token.lineage,
            self.lineage
        );
        assert!(
            token.depth == self.frames.len(),
            "SearchPosition::undo called out of order: this token was issued at depth {} \
             but the position is at depth {} (undo tokens must be used most-recent-first)",
            token.depth,
            self.frames.len()
        );
        let top = self
            .frames
            .last()
            .expect("a token has depth >= 1, so a matching frame exists");
        assert!(
            token.generation == top.generation,
            "SearchPosition::undo was given a token that was not issued for the most recent \
             apply (token generation {}, position generation {})",
            token.generation,
            top.generation
        );
        assert!(
            token.journal_end == self.journal.len(),
            "SearchPosition::undo found the journal at length {} but the token expects {}: \
             the journal changed since this apply",
            self.journal.len(),
            token.journal_end
        );

        let frame = self.frames.pop().expect("checked just above");
        let mut restore = KeyOnly(&mut self.piece_key);
        while self.journal.len() > frame.journal_start {
            let change = self
                .journal
                .pop()
                .expect("the loop condition checked the length");
            match change.old {
                Some(piece) => {
                    self.state.place_piece(&mut restore, change.coord, piece);
                }
                None => {
                    self.state.remove_piece(&mut restore, change.coord);
                }
            }
        }
        self.state.restore_transition(frame.snapshot);
        debug_assert_eq!(
            self.piece_key,
            identity::pieces_key(&self.state),
            "the incremental piece key drifted during undo"
        );
    }

    /// Applies made and not yet undone. Atomic actions, not turns: see the
    /// module documentation.
    pub fn depth(&self) -> usize {
        self.frames.len()
    }

    /// The rules this position was built under.
    pub fn rules(&self) -> &'r Rules {
        self.rules
    }

    /// The board this position was built on.
    pub fn board(&self) -> &'r Board {
        self.board
    }

    /// Whose action comes next. Changes only when a turn ends -- not on
    /// every `apply`, and not when an action wins.
    pub fn side_to_move(&self) -> Side {
        self.state.current_side
    }

    /// `Playing`, or `GameOver` once an action has won. Never `Setup`.
    pub fn phase(&self) -> Phase {
        self.state.phase
    }

    /// The winner and how they won, once the game is over.
    pub fn last_win(&self) -> Option<WinResult> {
        self.state.last_win
    }

    /// Where the current turn stands: nothing done yet, a primary action
    /// taken, or a launch used. It decides which follow-up abilities exist.
    pub fn turn_stage(&self) -> TurnStage {
        self.state.turn.stage
    }

    /// The coordinates moved so far this turn, which is what makes an
    /// ability pair relevant as a follow-up.
    pub fn moved(&self) -> &[Coord] {
        &self.state.turn.moved
    }

    /// The piece at `coord`, if any.
    #[inline]
    pub fn piece_at(&self, coord: Coord) -> Option<Piece> {
        self.state.pieces.at(coord).copied()
    }

    /// Every piece on the board. The order is unspecified -- it follows a
    /// hash map -- so anything that must be deterministic has to aggregate
    /// or sort rather than depend on it.
    pub fn pieces(&self) -> impl Iterator<Item = (Coord, Piece)> + '_ {
        self.state
            .pieces
            .iter()
            .map(|(&coord, &piece)| (coord, piece))
    }

    /// A full, history-free copy of the current position as a `GameState`.
    /// For tests, oracles and interop; it clones everything, so it does not
    /// belong on a hot path.
    pub fn to_game_state(&self) -> GameState {
        self.state.clone_without_history()
    }

    /// The search identity of the current position: equal for positions that
    /// are the same to a search, however they were reached, and different
    /// otherwise (up to the collisions any 64-bit hash allows). See
    /// [`SearchKey`] for what is in it and what is not.
    ///
    /// Not scoped by ruleset: pair it with `rules().id`. Cheap to read -- the
    /// piece part is maintained as pieces change and the turn context is a
    /// handful of mixes -- so it can be asked for at every node.
    pub fn key(&self) -> SearchKey {
        SearchKey::new(self.piece_key ^ identity::context_key(&self.state))
    }

    /// [`key`](Self::key), recomputed from scratch from the position itself.
    /// The oracle the incremental maintenance must always agree with: for
    /// tests and audits (it walks every piece), not for a hot path. Debug
    /// builds check the piece part of that agreement on every apply and undo.
    pub fn recompute_key(&self) -> SearchKey {
        SearchKey::new(identity::fresh_key(&self.state))
    }
}

impl fmt::Debug for SearchPosition<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SearchPosition")
            .field("side_to_move", &self.state.current_side)
            .field("phase", &self.state.phase)
            .field("turn_stage", &self.state.turn.stage)
            .field("pieces", &self.state.pieces.len())
            .field("depth", &self.frames.len())
            .field("key", &self.key())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod enumeration_tests;

#[cfg(test)]
mod listed_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::piece::PieceKind;
    use crate::test_support::{
        assert_pieces_coherent, assert_same_except_history, finished_game, kind_name,
        launch_then_fire_position, pick_ability_biased, random_position, the_fire, the_launch, Rng,
    };
    use crate::turn::{apply_action, legal_actions};
    use crate::win::WinMethod;
    use std::collections::{BTreeMap, BTreeSet, HashMap};
    use std::panic::{catch_unwind, AssertUnwindSafe};

    fn fixtures() -> (Rules, Board) {
        (Rules::standard(), Board::standard())
    }

    // ---- construction ----------------------------------------------------

    #[test]
    fn construction_rejects_positions_that_are_not_playing() {
        let (rules, board) = fixtures();
        assert_eq!(
            SearchPosition::new(&GameState::new(&rules), &rules, &board).unwrap_err(),
            SearchPositionError::NotPlaying(Phase::Setup)
        );
        assert_eq!(
            SearchPosition::new(&finished_game(&rules, &board), &rules, &board).unwrap_err(),
            SearchPositionError::NotPlaying(Phase::GameOver)
        );
    }

    #[test]
    fn construction_rejects_an_invalid_state() {
        let (rules, board) = fixtures();
        let mut state = launch_then_fire_position(&board, true);
        state.editor_set_piece(
            Coord::new(999, 999),
            Piece::new(PieceKind::Ruby, Side::Square),
        );
        assert_eq!(
            SearchPosition::new(&state, &rules, &board).unwrap_err(),
            SearchPositionError::Invalid(StateError::OffBoard(Coord::new(999, 999)))
        );
    }

    /// The search key folds `moved` in as a set, and the assertion that
    /// guards that inside the key function exists only in debug builds. The
    /// root door is what holds in a release build, so it is pinned here, in
    /// whichever profile the tests run under.
    #[test]
    fn construction_rejects_a_moved_list_that_repeats_a_coordinate() {
        let (rules, board) = fixtures();
        let mut state = launch_then_fire_position(&board, true);
        state.turn.stage = TurnStage::PostPrimary;
        state.turn.moved = vec![Coord::new(0, 0), Coord::new(0, 0)];
        // Not `unwrap_err`: if the door ever let this through, that would
        // format the position it built, and formatting it asks for the very
        // key the repeat breaks -- an abort instead of a failed assertion.
        let attempt = SearchPosition::new(&state, &rules, &board);
        assert_eq!(
            attempt.as_ref().err(),
            Some(&SearchPositionError::Invalid(
                StateError::InconsistentTurnContext
            ))
        );
    }

    #[test]
    fn construction_accepts_a_root_in_the_middle_of_a_turn() {
        let (rules, board) = fixtures();

        // PostLaunch, from the hand-authored position.
        let mut state = launch_then_fire_position(&board, true);
        let launch = the_launch(&state, &rules, &board);
        apply_action(&mut state, &rules, &board, Side::Square, launch).unwrap();
        assert_eq!(state.turn().stage, TurnStage::PostLaunch);
        let mut position = SearchPosition::new(&state, &rules, &board).expect("mid-turn root");
        assert_eq!(position.turn_stage(), TurnStage::PostLaunch);
        assert_eq!(position.moved(), state.turn().moved.as_slice());
        assert_eq!(position.side_to_move(), Side::Square);
        // ...and it is playable: the follow-up fire applies, ends the turn, and undoes.
        let fire = the_fire(&position.to_game_state(), &rules, &board);
        let token = position.apply(&fire).unwrap();
        assert_eq!(position.side_to_move(), Side::Circle);
        position.undo(token);
        assert_eq!(position.turn_stage(), TurnStage::PostLaunch);

        // PostPrimary, from a real move in a random position.
        let mut rng = Rng::new(7);
        let mut found = false;
        'search: for _ in 0..50 {
            let start = random_position(&mut rng, &board);
            for action in legal_actions(&start, &rules, &board, start.current_side()) {
                let mut next = start.clone();
                if apply_action(&mut next, &rules, &board, start.current_side(), action).is_ok()
                    && next.phase() == Phase::Playing
                    && next.turn().stage == TurnStage::PostPrimary
                {
                    let position = SearchPosition::new(&next, &rules, &board).expect("mid-turn");
                    assert_eq!(position.turn_stage(), TurnStage::PostPrimary);
                    assert!(!position.moved().is_empty());
                    found = true;
                    break 'search;
                }
            }
        }
        assert!(found, "the corpus never produced a PostPrimary position");
    }

    #[test]
    fn construction_copies_the_root_without_its_history() {
        let (rules, board) = fixtures();
        let mut state = launch_then_fire_position(&board, true);
        let launch = the_launch(&state, &rules, &board);
        apply_action(&mut state, &rules, &board, Side::Square, launch).unwrap();
        assert!(
            !state.history().is_empty(),
            "the root has a history to leave behind"
        );

        let position = SearchPosition::new(&state, &rules, &board).unwrap();
        assert!(position.state.history.is_empty());
        assert!(position.to_game_state().history().is_empty());
        assert_same_except_history(&position.to_game_state(), &state, "the copied root");
    }

    #[test]
    fn the_read_api_mirrors_the_position() {
        let (rules, board) = fixtures();
        let mut rng = Rng::new(3);
        for _ in 0..20 {
            let state = random_position(&mut rng, &board);
            let position = SearchPosition::new(&state, &rules, &board).unwrap();

            let mut got: Vec<_> = position.pieces().collect();
            got.sort_by_key(|(coord, _)| *coord);
            let mut want: Vec<_> = state.pieces().iter().map(|(c, p)| (*c, *p)).collect();
            want.sort_by_key(|(coord, _)| *coord);
            assert_eq!(got, want);
            for (coord, piece) in &want {
                assert_eq!(position.piece_at(*coord), Some(*piece));
            }
            assert_eq!(position.piece_at(Coord::new(999, 999)), None);

            assert_eq!(position.side_to_move(), state.current_side());
            assert_eq!(position.phase(), Phase::Playing);
            assert_eq!(position.last_win(), None);
            assert_eq!(position.turn_stage(), TurnStage::Start);
            assert!(position.moved().is_empty());
            assert_eq!(position.depth(), 0);
            assert!(std::ptr::eq(position.rules(), &rules));
            assert!(std::ptr::eq(position.board(), &board));
        }
    }

    #[test]
    fn a_root_is_keyed_from_scratch_and_equal_states_share_a_key() {
        let (rules, board) = fixtures();
        let mut rng = Rng::new(11);
        for _ in 0..20 {
            let state = random_position(&mut rng, &board);
            let a = SearchPosition::new(&state, &rules, &board).unwrap();
            let b = SearchPosition::new(&state.clone(), &rules, &board).unwrap();
            assert_eq!(a.key(), b.key());
            assert_eq!(a.key(), a.recompute_key());
            assert_eq!(a.key().as_u64(), identity::fresh_key(&state));
        }
    }

    // ---- what a turn looks like -----------------------------------------------

    #[test]
    fn a_turn_can_span_several_applies_and_depth_counts_applies_not_turns() {
        let (rules, board) = fixtures();
        let root = launch_then_fire_position(&board, true);
        let mut position = SearchPosition::new(&root, &rules, &board).unwrap();
        let mut reference = root.clone();
        let mut snapshots = vec![position.to_game_state()];
        let mut tokens = Vec::new();

        // Square's turn: a launch, then a fire. The launch leaves the turn open...
        let launch = the_launch(&root, &rules, &board);
        apply_action(&mut reference, &rules, &board, Side::Square, launch.clone()).unwrap();
        tokens.push(position.apply(&launch).unwrap());
        assert_eq!(position.side_to_move(), Side::Square);
        assert_eq!(position.turn_stage(), TurnStage::PostLaunch);
        assert_eq!(position.depth(), 1);
        snapshots.push(position.to_game_state());

        // ...the fire uses the last ability, so the turn ends by itself.
        let fire = the_fire(&position.to_game_state(), &rules, &board);
        apply_action(&mut reference, &rules, &board, Side::Square, fire.clone()).unwrap();
        tokens.push(position.apply(&fire).unwrap());
        assert_eq!(position.side_to_move(), Side::Circle);
        assert_eq!(position.turn_stage(), TurnStage::Start);
        assert!(position.moved().is_empty());
        assert_eq!(position.depth(), 2);
        snapshots.push(position.to_game_state());

        // Circle's lone piece has no ability to follow up with, so its one move
        // ends its turn, which completes the round.
        let reply = legal_actions(&position.to_game_state(), &rules, &board, Side::Circle)
            .into_iter()
            .next()
            .expect("Circle can move");
        apply_action(&mut reference, &rules, &board, Side::Circle, reply.clone()).unwrap();
        tokens.push(position.apply(&reply).unwrap());
        assert_eq!(position.side_to_move(), Side::Square);
        assert_eq!(position.depth(), 3, "three applies, two turns");
        snapshots.push(position.to_game_state());
        assert_same_except_history(&position.to_game_state(), &reference, "after the round");
        assert_ne!(
            snapshots.first().unwrap().turn_number(),
            snapshots.last().unwrap().turn_number(),
            "a full round elapsed, so the shared turn counter must have advanced"
        );

        // Undo in reverse, checking the complete state -- the turn counter included --
        // at every level.
        while let Some(token) = tokens.pop() {
            snapshots.pop();
            position.undo(token);
            assert_eq!(&position.to_game_state(), snapshots.last().unwrap());
        }
        assert_eq!(position.to_game_state(), root);
    }

    // ---- failure and terminal positions -----------------------------------------

    #[test]
    fn a_rejected_action_leaves_the_position_untouched() {
        let (rules, board) = fixtures();
        let root = launch_then_fire_position(&board, true);
        let mut position = SearchPosition::new(&root, &rules, &board).unwrap();
        let before = position.to_game_state();
        let key_before = position.key();

        for action in [
            Action::EndTurn, // not allowed before a primary action
            Action::Move {
                from: Coord::new(999, 999),
                to: Coord::new(998, 998),
            },
        ] {
            let mut reference = before.clone();
            let expected = apply_action(
                &mut reference,
                &rules,
                &board,
                before.current_side(),
                action.clone(),
            )
            .unwrap_err();
            assert_eq!(position.apply(&action).unwrap_err(), expected);
            assert_eq!(position.to_game_state(), before);
            assert_eq!(position.depth(), 0);
            assert!(position.journal.is_empty() && position.frames.is_empty());
            assert_eq!(position.generation, 0, "a rejected apply is not an apply");
            assert_eq!(
                position.key(),
                key_before,
                "a rejected apply must not disturb the key"
            );
        }
    }

    #[test]
    fn winning_ends_the_game_and_undoing_the_win_reopens_it() {
        let (rules, board) = fixtures();
        let root = launch_then_fire_position(&board, false);
        let mut position = SearchPosition::new(&root, &rules, &board).unwrap();

        let launch = the_launch(&root, &rules, &board);
        let launch_token = position.apply(&launch).unwrap();
        let before_win = position.to_game_state();
        let key_before_win = position.key();
        let fire = the_fire(&before_win, &rules, &board);
        let win_token = position.apply(&fire).unwrap();

        assert_eq!(position.phase(), Phase::GameOver);
        assert_eq!(position.key(), position.recompute_key());
        assert_ne!(
            position.key(),
            key_before_win,
            "a finished game is a different position"
        );
        assert_eq!(
            position.key().as_u64(),
            identity::fresh_key(&finished_game(&rules, &board)),
            "the incremental key of the finished game is that of the same game reached by the reference path"
        );
        let win = position.last_win().expect("the fire won the game");
        assert_eq!(
            (win.winner, win.method),
            (Side::Square, WinMethod::Elimination)
        );
        assert_eq!(
            position.side_to_move(),
            Side::Square,
            "winning does not end the turn, so the side to move does not change"
        );

        // A finished game is a valid position, and nothing more can be applied to it.
        let finished = position.to_game_state();
        assert_eq!(finished.validate(&rules, &board), Ok(()));
        assert_eq!(
            position.apply(&Action::EndTurn).unwrap_err(),
            TurnError::GameAlreadyOver
        );
        assert_eq!(position.to_game_state(), finished);

        position.undo(win_token);
        assert_eq!(
            position.key(),
            key_before_win,
            "undoing the win restores the key"
        );
        assert_eq!(position.phase(), Phase::Playing);
        assert_eq!(position.last_win(), None);
        assert_eq!(position.to_game_state(), before_win);
        position.undo(launch_token);
        assert_eq!(position.to_game_state(), root);
    }

    // ---- undo misuse ------------------------------------------------------------

    /// Two applies in a row: the launch, then the fire.
    fn two_applies<'r>(
        position: &mut SearchPosition<'r>,
        rules: &Rules,
        board: &Board,
    ) -> (UndoToken, UndoToken) {
        let launch = the_launch(&position.to_game_state(), rules, board);
        let first = position.apply(&launch).unwrap();
        let fire = the_fire(&position.to_game_state(), rules, board);
        let second = position.apply(&fire).unwrap();
        (first, second)
    }

    #[test]
    #[should_panic(expected = "out of order")]
    fn undoing_an_older_token_before_a_newer_one_panics() {
        let (rules, board) = fixtures();
        let root = launch_then_fire_position(&board, true);
        let mut position = SearchPosition::new(&root, &rules, &board).unwrap();
        let (older, _newer) = two_applies(&mut position, &rules, &board);
        position.undo(older);
    }

    // ---- a token belongs to the position that issued it -------------------------

    /// Same root and same action, so the same depth, generation and journal
    /// length: only the position's identity tells the two tokens apart.
    #[test]
    #[should_panic(expected = "different SearchPosition")]
    fn undo_rejects_a_token_from_another_position_with_an_identical_history() {
        let (rules, board) = fixtures();
        let root = launch_then_fire_position(&board, true);
        let launch = the_launch(&root, &rules, &board);
        let mut a = SearchPosition::new(&root, &rules, &board).unwrap();
        let mut b = SearchPosition::new(&root, &rules, &board).unwrap();
        let _own = a.apply(&launch).unwrap();
        let foreign = b.apply(&launch).unwrap();
        a.undo(foreign);
    }

    /// The collision is not limited to identical histories: any two different
    /// actions that change the same number of cells (every quiet move changes
    /// two) issue tokens that agree on depth, generation and journal length.
    #[test]
    fn a_refused_foreign_token_changes_nothing_and_the_positions_own_token_still_works() {
        let (rules, board) = fixtures();
        let mut rng = Rng::new(11);
        let mut exercised = false;
        for _ in 0..50 {
            let root = random_position(&mut rng, &board);
            let actions = legal_actions(&root, &rules, &board, root.current_side());
            let mut by_shape: BTreeMap<usize, Vec<&Action>> = BTreeMap::new();
            for action in &actions {
                let mut probe = SearchPosition::new(&root, &rules, &board).unwrap();
                if let Ok(token) = probe.apply(action) {
                    by_shape
                        .entry(probe.journal.len())
                        .or_default()
                        .push(action);
                    probe.undo(token);
                }
            }
            let Some(pair) = by_shape.values().find(|group| group.len() >= 2) else {
                continue;
            };
            let (x, y) = (pair[0], pair[1]);
            assert_ne!(
                x, y,
                "the two actions must differ for this to mean anything"
            );

            let mut a = SearchPosition::new(&root, &rules, &board).unwrap();
            let mut b = SearchPosition::new(&root, &rules, &board).unwrap();
            let own = a.apply(x).unwrap();
            let foreign = b.apply(y).unwrap();
            let before = a.to_game_state();

            let attempt = catch_unwind(AssertUnwindSafe(|| a.undo(foreign)));
            assert!(
                attempt.is_err(),
                "a token from another position must be refused"
            );
            assert_eq!(a.depth(), 1, "a refused undo must change nothing");
            assert_eq!(a.to_game_state(), before);

            a.undo(own);
            assert_eq!(a.to_game_state(), root.clone_without_history());
            exercised = true;
            break;
        }
        assert!(
            exercised,
            "no random root offered two different actions that change the same number of cells"
        );
    }

    /// A token that is this position's own -- right lineage, right depth --
    /// yet disagrees with its top frame. Safe code cannot make one (a token is
    /// consumed by the undo it could have matched, and frames are popped only
    /// by `undo`), so the two checks below guard against an internal
    /// inconsistency rather than a caller's mistake. A test has to forge one
    /// to prove each check is really there.
    fn copy_of(real: &UndoToken) -> UndoToken {
        UndoToken {
            lineage: real.lineage,
            depth: real.depth,
            generation: real.generation,
            journal_end: real.journal_end,
        }
    }

    #[test]
    #[should_panic(expected = "generation")]
    fn undo_checks_the_generation_of_the_top_frame() {
        let (rules, board) = fixtures();
        let root = launch_then_fire_position(&board, true);
        let mut position = SearchPosition::new(&root, &rules, &board).unwrap();
        let real = position.apply(&the_launch(&root, &rules, &board)).unwrap();
        position.undo(UndoToken {
            generation: real.generation + 1,
            ..copy_of(&real)
        });
    }

    /// Generations are never handed back: undoing an apply does not free its
    /// number, so a token can only ever match the apply it was issued for. The
    /// forged-token test above shows `undo` compares generations; this shows
    /// the numbers it compares are distinct, which is what makes the
    /// comparison mean anything.
    #[test]
    fn a_generation_is_never_reused_after_an_undo() {
        let (rules, board) = fixtures();
        let root = launch_then_fire_position(&board, true);
        let launch = the_launch(&root, &rules, &board);
        let mut position = SearchPosition::new(&root, &rules, &board).unwrap();

        let first = position.apply(&launch).unwrap();
        let first_generation = first.generation;
        position.undo(first);
        let second = position.apply(&launch).unwrap();
        assert!(
            second.generation > first_generation,
            "the same action applied again after an undo is a new apply: \
             generation {} then {}",
            first_generation,
            second.generation
        );
        position.undo(second);
    }

    #[test]
    #[should_panic(expected = "journal")]
    fn undo_checks_the_journal_boundary() {
        let (rules, board) = fixtures();
        let root = launch_then_fire_position(&board, true);
        let mut position = SearchPosition::new(&root, &rules, &board).unwrap();
        let real = position.apply(&the_launch(&root, &rules, &board)).unwrap();
        position.undo(UndoToken {
            journal_end: real.journal_end + 1,
            ..copy_of(&real)
        });
    }

    #[test]
    fn dropping_a_token_commits_the_apply_and_a_failed_undo_changes_nothing() {
        let (rules, board) = fixtures();
        let root = launch_then_fire_position(&board, true);
        let mut position = SearchPosition::new(&root, &rules, &board).unwrap();
        let (older, newer) = two_applies(&mut position, &rules, &board);
        drop(newer); // deliberately not undone: the position stays advanced
        assert_eq!(position.depth(), 2);

        let before = position.to_game_state();
        let attempt = catch_unwind(AssertUnwindSafe(|| position.undo(older)));
        assert!(attempt.is_err(), "the older token must no longer be usable");
        assert_eq!(position.depth(), 2, "a failed undo must change nothing");
        assert_eq!(position.to_game_state(), before);
    }

    // ---- a specific correctness regression ---------------------------------------

    /// Regression for review finding COR-004: a launch that eliminates
    /// whatever occupies its landing square touches that one coordinate
    /// twice within a single `apply_reporting` call -- first the landing
    /// elimination (removing the occupant), then placing the launched piece
    /// there. The journal is an append-only `Vec` replayed last-change-first
    /// (see `Journal`/`undo` above), so this is safe by construction; this
    /// pins the guarantee down as a hand-authored, fixture-independent test
    /// rather than relying on the exploratory corpus below to happen to hit
    /// it (which COR-005 now separately asserts it does).
    #[test]
    fn a_launch_that_eliminates_its_landing_square_undoes_exactly() {
        let (rules, board) = fixtures();
        let mut root = GameState::from_position(&board, std::iter::empty(), Side::Square)
            .expect("an empty position is always valid");
        for (x, y, kind, side) in [
            (0, 0, PieceKind::Jade, Side::Square),
            (1, 0, PieceKind::Jade, Side::Square),
            (-1, 0, PieceKind::Ruby, Side::Square), // launched
            (3, 0, PieceKind::Pearl, Side::Circle), // the only reachable landing square
        ] {
            root.editor_set_piece(Coord::new(x, y), Piece::new(kind, side));
        }

        let action = legal_actions(&root, &rules, &board, Side::Square)
            .into_iter()
            .find(|a| {
                matches!(a, Action::Launch { option, target }
                    if option.launched_from == Coord::new(-1, 0) && *target == Coord::new(3, 0))
            })
            .expect("the launch onto the occupied square is available");

        let mut position = SearchPosition::new(&root, &rules, &board).unwrap();
        let before = position.to_game_state();
        let key_before = position.key();

        let (token, outcome) = position.apply_reporting(&action).unwrap();
        assert_eq!(
            outcome.eliminated,
            vec![(Coord::new(3, 0), Piece::new(PieceKind::Pearl, Side::Circle))],
            "landing on the Pearl must eliminate exactly it, nothing more"
        );
        let after = position.to_game_state();
        assert_eq!(
            after.piece_at(Coord::new(3, 0)),
            Some(&Piece::new(PieceKind::Ruby, Side::Square)),
            "the launched piece must now occupy the square it eliminated into"
        );

        position.undo(token);
        assert_eq!(
            position.to_game_state(),
            before,
            "undo must restore the eliminated Pearl and remove the launched Ruby exactly"
        );
        assert_eq!(position.depth(), 0);
        assert_eq!(position.key(), key_before);
        assert_eq!(position.key(), position.recompute_key());
    }

    // ---- the big ones -----------------------------------------------------------

    #[derive(Default)]
    struct Coverage {
        transitions: u64,
        chains: BTreeSet<String>,
        by_kind: BTreeMap<&'static str, u32>,
        launch_landing_eliminations: u32,
        turn_number_bumps: u32,
        wins: u32,
        ledger: Ledger,
    }

    /// Every position the exploration reaches, seen through both identities.
    #[derive(Default)]
    struct Ledger {
        replay_to_key: HashMap<u64, SearchKey>,
        key_to_replay: HashMap<SearchKey, u64>,
        observations: u64,
        revisits: u64,
    }

    impl Ledger {
        fn observe(&mut self, state: &GameState, key: SearchKey, context: &str) {
            self.observations += 1;
            let replay = state.position_hash();
            // One replay identity is one search identity, always: the search
            // key is a function of information the replay identity carries too.
            if let Some(previous) = self.replay_to_key.insert(replay, key) {
                assert_eq!(
                    previous, key,
                    "{context}: one replay identity, two search identities"
                );
                self.revisits += 1;
            }
            // For a Playing position the converse holds as well -- the two
            // identities carry the same information, so they partition
            // positions identically. (A finished game's search key is
            // deliberately coarser, so no converse there.)
            if state.phase() == Phase::Playing {
                if let Some(previous) = self.key_to_replay.insert(key, replay) {
                    assert_eq!(
                        previous, replay,
                        "{context}: one search identity, two replay identities"
                    );
                }
            }
        }
    }

    impl Coverage {
        fn assert_exercised(&self) {
            for kind in ["Move", "Swap", "Launch", "Fire", "Wave", "Sap", "EndTurn"] {
                assert!(
                    self.by_kind.get(kind).copied().unwrap_or(0) > 0,
                    "corpus never applied a {kind}: {:?}",
                    self.by_kind
                );
            }
            assert!(
                self.launch_landing_eliminations > 0,
                "no launch landing elimination"
            );
            let sample: Vec<_> = self.chains.iter().take(40).collect();
            let any = |wanted: &dyn Fn(&str) -> bool| self.chains.iter().any(|c| wanted(c));
            assert!(
                any(&|c| c.starts_with("Move>Launch")),
                "no move-then-launch turn; some chains: {sample:?}"
            );
            assert!(
                any(&|c| ["Move>Fire", "Move>Wave", "Move>Sap"]
                    .iter()
                    .any(|p| c.starts_with(p))),
                "no move-then-ability turn; some chains: {sample:?}"
            );
            assert!(
                any(&|c| ["Launch>Fire", "Launch>Wave", "Launch>Sap"]
                    .iter()
                    .any(|p| c.starts_with(p))),
                "no launch-then-ability turn; some chains: {sample:?}"
            );
            assert!(
                any(&|c| c.contains('>') && c.ends_with("#win")),
                "no multi-action turn that ends the game; some chains: {sample:?}"
            );
            assert!(self.wins > 0, "no win");
            assert!(
                self.turn_number_bumps > 0,
                "the turn counter never advanced"
            );
            assert!(
                self.ledger.revisits > 100,
                "too few transpositions to mean anything: {} revisits in {} observations",
                self.ledger.revisits,
                self.ledger.observations
            );
            assert!(
                self.ledger.replay_to_key.len() > 1_000,
                "too few distinct positions"
            );
        }
    }

    /// Depth-first exploration with real, nested apply/undo. At every
    /// transition: the search position must equal the reference path
    /// (`clone` + `apply_action`) on everything but history, must validate,
    /// and must never have grown a history; after the undo, the *complete*
    /// position must be back exactly. `chain` is the run of action kinds
    /// already taken in the current turn.
    fn explore(
        pos: &mut SearchPosition<'_>,
        reference: &GameState,
        depth: u32,
        budget: &mut usize,
        chain: &[&'static str],
        cov: &mut Coverage,
    ) {
        if depth == 0 || pos.phase() != Phase::Playing {
            return;
        }
        let (rules, board) = (pos.rules(), pos.board());
        let before = pos.to_game_state();
        let side = pos.side_to_move();
        let key_before = pos.key();
        for action in legal_actions(&before, rules, board, side) {
            if *budget == 0 {
                return;
            }
            *budget -= 1;
            cov.transitions += 1;
            let context = format!(
                "{} at hash {:016x}",
                kind_name(&action),
                before.position_hash()
            );

            let mut expected = reference.clone();
            let expected_outcome = apply_action(&mut expected, rules, board, side, action.clone())
                .unwrap_or_else(|e| {
                    panic!("{context}: the reference rejected a legal action: {e:?}")
                });

            let depth_before = pos.depth();
            let (token, outcome) = pos
                .apply_reporting(&action)
                .unwrap_or_else(|e| panic!("{context}: apply rejected a legal action: {e:?}"));
            assert_eq!(pos.depth(), depth_before + 1, "{context}: depth");
            assert_eq!(
                outcome.eliminated, expected_outcome.eliminated,
                "{context}: eliminated"
            );
            assert_eq!(outcome.win, expected_outcome.win, "{context}: win");

            let after = pos.to_game_state();
            assert_same_except_history(&after, &expected, &context);
            assert!(
                after.history().is_empty() && pos.state.history.is_empty(),
                "{context}: a search position must never grow a history"
            );
            assert_eq!(after.validate(rules, board), Ok(()), "{context}: validate");

            // The incremental key, the position's own fresh recompute, and the
            // fresh key of the state the *reference* path produced must agree.
            assert_eq!(pos.key(), pos.recompute_key(), "{context}: incremental key");
            assert_eq!(
                pos.key().as_u64(),
                identity::fresh_key(&expected),
                "{context}: key of the reference state"
            );
            cov.ledger.observe(&after, pos.key(), &context);

            let mut this_chain = chain.to_vec();
            this_chain.push(kind_name(&action));
            let terminal = after.phase() == Phase::GameOver;
            cov.chains.insert(format!(
                "{}{}",
                this_chain.join(">"),
                if terminal { "#win" } else { "" }
            ));
            *cov.by_kind.entry(kind_name(&action)).or_default() += 1;
            if let Action::Launch { target, .. } = &action {
                if before.piece_at(*target).is_some() {
                    cov.launch_landing_eliminations += 1;
                }
            }
            cov.turn_number_bumps += u32::from(after.turn_number() != before.turn_number());
            cov.wins += u32::from(terminal);
            let next_chain: Vec<&'static str> = if after.current_side() != side || terminal {
                Vec::new()
            } else {
                this_chain
            };

            explore(pos, &expected, depth - 1, budget, &next_chain, cov);

            pos.undo(token);
            assert_eq!(
                pos.to_game_state(),
                before,
                "{context}: undo must restore the complete position"
            );
            assert_eq!(pos.depth(), depth_before, "{context}: depth after undo");
            assert_eq!(
                pos.key(),
                key_before,
                "{context}: undo must restore the key"
            );
            assert_eq!(pos.key(), pos.recompute_key(), "{context}: key after undo");
            assert_pieces_coherent(&pos.state, &format!("{context}: after undo"));
        }
    }

    fn explore_from(root: &GameState, depth: u32, budget: usize, cov: &mut Coverage) {
        let (rules, board) = fixtures();
        assert_eq!(root.validate(&rules, &board), Ok(()), "the root validates");
        let mut position = SearchPosition::new(root, &rules, &board).expect("a Playing root");
        assert_eq!(
            position.key().as_u64(),
            identity::fresh_key(root),
            "the root's key"
        );
        cov.ledger.observe(root, position.key(), "root");
        let mut budget = budget;
        explore(&mut position, root, depth, &mut budget, &[], cov);
        assert_eq!(position.depth(), 0);
        assert!(
            position.journal.is_empty() && position.frames.is_empty(),
            "everything applied has been undone, so nothing may be left behind"
        );
        assert_eq!(&position.to_game_state(), root);
    }

    #[test]
    fn every_transition_matches_the_reference_and_every_undo_restores_the_position() {
        let (_, board) = fixtures();
        let mut cov = Coverage::default();
        // The hand-authored positions are explored *exhaustively* to depth 3:
        // a budgeted walk would spend itself on the (sorted-first) plain moves
        // and never reach the launch and the abilities that follow it.
        for circle_survives in [true, false] {
            let root = launch_then_fire_position(&board, circle_survives);
            explore_from(&root, 3, usize::MAX, &mut cov);
        }
        let mut rng = Rng::new(0x005E_A2C4);
        for _ in 0..40 {
            explore_from(&random_position(&mut rng, &board), 3, 300, &mut cov);
        }
        eprintln!(
            "transitions={} kinds={:?} wins={} turn_number_bumps={} chains={} launch_landing_eliminations={}",
            cov.transitions,
            cov.by_kind,
            cov.wins,
            cov.turn_number_bumps,
            cov.chains.len(),
            cov.launch_landing_eliminations
        );
        cov.assert_exercised();
    }

    #[test]
    fn deep_sequences_unwind_exactly_and_never_accumulate_history() {
        let (rules, board) = fixtures();
        let mut rng = Rng::new(0x00D3_3F01);
        let mut deepest = 0;
        for _ in 0..60 {
            let root = random_position(&mut rng, &board);
            let mut position = SearchPosition::new(&root, &rules, &board).unwrap();
            let mut reference = root.clone();
            let mut snapshots = vec![position.to_game_state()];
            let mut keys = vec![position.key()];
            let mut tokens = Vec::new();

            for _ in 0..60 {
                if position.phase() != Phase::Playing {
                    break;
                }
                let side = position.side_to_move();
                let actions = legal_actions(&position.state, &rules, &board, side);
                if actions.is_empty() {
                    break;
                }
                let action = pick_ability_biased(&actions, &mut rng).clone();
                apply_action(&mut reference, &rules, &board, side, action.clone()).unwrap();
                tokens.push(position.apply(&action).unwrap());
                let now = position.to_game_state();
                assert_same_except_history(&now, &reference, "deep sequence");
                assert_eq!(now.validate(&rules, &board), Ok(()));
                assert!(position.state.history.is_empty());
                assert_eq!(position.key(), position.recompute_key());
                assert_eq!(position.key().as_u64(), identity::fresh_key(&reference));
                keys.push(position.key());
                snapshots.push(now);
            }
            deepest = deepest.max(tokens.len());

            while let Some(token) = tokens.pop() {
                snapshots.pop();
                keys.pop();
                position.undo(token);
                assert_eq!(&position.to_game_state(), snapshots.last().unwrap());
                assert_pieces_coherent(&position.state, "unwinding a playout");
                assert_eq!(
                    position.key(),
                    *keys.last().unwrap(),
                    "unwinding restores the key"
                );
            }
            assert_eq!(position.to_game_state(), root);
            assert!(position.journal.is_empty() && position.frames.is_empty());
        }
        assert!(
            deepest >= 30,
            "the playouts never got deep (deepest: {deepest})"
        );
    }

    // ---- node counting ------------------------------------------------------------

    fn perft_reference(state: &GameState, rules: &Rules, board: &Board, depth: u32) -> u64 {
        if depth == 0 || state.phase() != Phase::Playing {
            return 1;
        }
        let side = state.current_side();
        let actions = legal_actions(state, rules, board, side);
        if depth == 1 {
            return actions.len() as u64;
        }
        let mut nodes = 0;
        for action in actions {
            let mut next = state.clone();
            apply_action(&mut next, rules, board, side, action).unwrap();
            nodes += perft_reference(&next, rules, board, depth - 1);
        }
        nodes
    }

    fn perft_search(
        position: &mut SearchPosition<'_>,
        depth: u32,
        lists: &mut Vec<Vec<Action>>,
    ) -> u64 {
        if depth == 0 || position.phase() != Phase::Playing {
            return 1;
        }
        // The pathway a search uses: the position enumerates itself, with no
        // copy per node, into this ply's reused list.
        let ply = position.depth();
        if lists.len() <= ply {
            lists.resize_with(ply + 1, Vec::new);
        }
        let mut actions = std::mem::take(&mut lists[ply]);
        position.legal_actions_into(&mut actions);
        let nodes = if depth == 1 {
            actions.len() as u64
        } else {
            let mut nodes = 0;
            for action in &actions {
                let token = position.apply(action).unwrap();
                nodes += perft_search(position, depth - 1, lists);
                position.undo(token);
            }
            nodes
        };
        lists[ply] = actions;
        nodes
    }

    #[test]
    fn perft_by_apply_and_undo_matches_the_clone_based_reference() {
        let (rules, board) = fixtures();
        let root = launch_then_fire_position(&board, true);
        let mut position = SearchPosition::new(&root, &rules, &board).unwrap();
        let mut lists = Vec::new();
        let mut counts = Vec::new();
        for depth in 1..=3 {
            let reference = perft_reference(&root, &rules, &board, depth);
            let searched = perft_search(&mut position, depth, &mut lists);
            assert_eq!(searched, reference, "perft({depth})");
            assert_eq!(position.depth(), 0);
            assert_eq!(
                position.to_game_state(),
                root,
                "the tree walk must end where it began"
            );
            counts.push(searched);
        }
        // Pinned from the current rules, after two independent implementations
        // (the clone-based reference and apply/undo) agreed. A deliberate rules
        // change that moves these must re-measure them, not loosen this.
        assert_eq!(
            counts,
            [30, 405, 10_958],
            "perft(1..=3), launch-then-fire position"
        );
    }
}
