use crate::board::Board;
use crate::coord::Coord;
use crate::history::HistoryEntry;
use crate::mutation::{MutationRecorder, NoRecorder};
use crate::piece::{Piece, PieceKind, Side};
use crate::rules::Rules;
use crate::win::WinResult;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Setup,
    Playing,
    GameOver,
}

/// How far through the current turn the active side is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TurnStage {
    /// No action has been taken yet this turn -- a Move, a Portal Swap,
    /// or any standing ability may be used.
    #[default]
    Start,
    /// A Move or Portal Swap has been made. Launch or a relevant
    /// ability may still follow; another Move or Swap may not.
    PostPrimary,
    /// A Launch has been used (at most once per turn). A relevant
    /// Fire/Wave/Sap may still follow.
    PostLaunch,
}

/// Per-turn state needed to gate which actions are legal right now and
/// which ability options are relevant (see `abilities::is_pair_relevant`
/// and friends). Reset every time a turn ends. A game that ends by a win
/// does not end its final turn, so a finished game keeps the context of
/// the action that won it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TurnContext {
    pub stage: TurnStage,
    /// Coordinate(s) that changed this turn, for ability-relevance
    /// checks. Empty at `TurnStage::Start`; one entry after a Move or
    /// Launch; two after a Swap (since a swap changes two coordinates at
    /// once -- see `turn::combined_fire_options` and its siblings).
    pub moved: Vec<Coord>,
}

impl TurnContext {
    /// Whether `moved` names each coordinate at most once. It is a set in
    /// everything but its storage: the search identity folds one key per
    /// coordinate in by XOR (`search_position::identity::context_key`), so a
    /// repeat would cancel itself out of the key, silently in a release
    /// build. Every write site in `turn.rs` keeps this true by construction,
    /// and `GameState::validate` checks it for a state that arrives from
    /// anywhere else.
    pub(crate) fn moved_is_distinct(&self) -> bool {
        self.moved
            .iter()
            .enumerate()
            .all(|(i, coord)| !self.moved[i + 1..].contains(coord))
    }
}

/// How far through the setup phase the game is.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SetupProgress {
    /// How many of each gem kind each side has placed so far.
    pub placed: HashMap<(Side, PieceKind), u32>,
    /// 1-based index of the next placement to make.
    pub step: u32,
}

mod piece_map;
pub(crate) use piece_map::PieceMap;

/// The single source of truth for a game in progress.
///
/// Every field here is `pub(crate)`: code inside `amalgam-engine` (movement,
/// attacks, abilities, setup, turn, notation) may read every field freely, and
/// write all of them directly, the way a rules engine has to -- except
/// `pieces`, which is only ever written through `place_piece` /
/// `remove_piece` so that every change to the board is reported to a
/// `MutationRecorder` (see `PieceMap`). Code outside this crate -- clients, the CLI,
/// the GUI, an eventual AI or network layer -- only ever reads state through
/// the accessors below, and only ever changes it by calling
/// `turn::apply_action` (or the setup/notation entry points that funnel
/// through it).
///
/// This matters beyond tidiness. A future host-authoritative multiplayer
/// setup, and an AI harness running large numbers of self-play games, both
/// rely on the same guarantee: state can *only* change through a validated,
/// recorded action. A field any downstream crate could poke directly would
/// quietly break that guarantee for both, in ways that are easy to write by
/// accident and hard to notice afterward (a stray direct mutation looks
/// exactly like a legal move in a debugger, but never passes through legality
/// checking or history recording). The one deliberate exception is the small
/// `editor_*` API below, for tools -- like the GUI's free-placement sandbox
/// mode -- that genuinely want to bypass the rules on purpose. That is an
/// explicit, visible escape hatch, not an accident of visibility.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameState {
    pub(crate) pieces: PieceMap,
    pub(crate) phase: Phase,
    pub(crate) current_side: Side,
    /// Shared turn number for a Square+Circle round, matching the
    /// notation's turn numbering (both sides' actions in one round share a
    /// number). Only meaningful once `phase == Phase::Playing`.
    pub(crate) turn_number: u32,
    pub(crate) setup: SetupProgress,
    pub(crate) turn: TurnContext,
    /// Set once `phase` becomes `GameOver`, so the result is still
    /// queryable without having captured it from the triggering action.
    pub(crate) last_win: Option<WinResult>,
    /// Authoritative structured history produced only by successful state
    /// mutations. `pub(crate)` rather than `pub`, on purpose -- see the
    /// struct-level doc comment above.
    pub(crate) history: Vec<HistoryEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PositionError {
    OffBoard(Coord),
    DuplicateCoord(Coord),
}

/// Reasons `GameState::validate` can reject a state. See that method's
/// doc comment for exactly what each check does and does not cover.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateError {
    /// A piece sits on a coordinate `board` doesn't recognize.
    OffBoard(Coord),
    /// `last_win` and `phase` disagree about whether the game has ended.
    WinPhaseMismatch,
    /// `turn.stage`/`turn.moved` don't match what `phase` allows (for
    /// example, a non-empty `moved` during `Phase::Setup`, a `moved`
    /// length that the stage rules out, or a `moved` that names one
    /// coordinate twice).
    InconsistentTurnContext,
    /// While `phase == Phase::Setup`, `setup.step`/`setup.placed` don't
    /// agree with each other, or a placed count exceeds what `rules`
    /// allows for that gem kind.
    InconsistentSetupProgress,
}

/// A single roster discrepancy found by [`GameState::roster_mismatch`]:
/// `side` has `actual` pieces of `kind` on the board where the starting
/// roster `rules` describes calls for `expected`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RosterMismatch {
    pub side: Side,
    pub kind: PieceKind,
    pub expected: u32,
    pub actual: u32,
}

struct Fnv64(u64);

impl Fnv64 {
    fn new() -> Self {
        Self(0xcbf29ce484222325)
    }
    fn write_u8(&mut self, value: u8) {
        self.0 ^= value as u64;
        self.0 = self.0.wrapping_mul(0x100000001b3);
    }
    fn write_u32(&mut self, value: u32) {
        for byte in value.to_le_bytes() {
            self.write_u8(byte);
        }
    }
    fn write_u64(&mut self, value: u64) {
        for byte in value.to_le_bytes() {
            self.write_u8(byte);
        }
    }
    fn write_coord(&mut self, coord: Coord) {
        self.write_u32(coord.x as u32);
        self.write_u32(coord.y as u32);
    }
    fn finish(self) -> u64 {
        self.0
    }
}

impl GameState {
    /// A fresh game: fixed pieces placed, setup phase about to begin.
    pub fn new(rules: &Rules) -> Self {
        let mut pieces = PieceMap::new();
        for (side, placements) in &rules.setup.fixed_pieces {
            for &(coord, kind) in placements {
                pieces.insert(coord, Piece::new(kind, *side));
            }
        }

        GameState {
            pieces,
            phase: Phase::Setup,
            current_side: rules.setup.first_side,
            turn_number: 1,
            setup: SetupProgress {
                placed: HashMap::new(),
                step: 1,
            },
            turn: TurnContext::default(),
            last_win: None,
            history: Vec::new(),
        }
    }

    /// Construct a playing position at the start of a turn after basic
    /// board/coordinate validation. The caller supplies the game rules
    /// separately when it needs rule-specific inventory or position checks.
    pub fn from_position(
        board: &Board,
        pieces: impl IntoIterator<Item = (Coord, Piece)>,
        current_side: Side,
    ) -> Result<Self, PositionError> {
        let mut board_pieces = PieceMap::new();
        for (coord, piece) in pieces {
            if !board.is_on_board(coord) {
                return Err(PositionError::OffBoard(coord));
            }
            if board_pieces.insert(coord, piece).is_some() {
                return Err(PositionError::DuplicateCoord(coord));
            }
        }

        Ok(GameState {
            pieces: board_pieces,
            phase: Phase::Playing,
            current_side,
            turn_number: 1,
            setup: SetupProgress::default(),
            turn: TurnContext::default(),
            last_win: None,
            history: Vec::new(),
        })
    }

    // `#[inline]` on both: these are the rules' per-square question, asked for
    // every candidate square of every enumeration, and a call that cannot be
    // inlined across the crate's code-generation units costs more than the
    // lookup it makes (see `PieceMap`).
    #[inline]
    pub fn piece_at(&self, coord: Coord) -> Option<&Piece> {
        self.pieces.at(coord)
    }

    #[inline]
    pub fn is_empty(&self, coord: Coord) -> bool {
        self.pieces.at(coord).is_none()
    }

    /// All pieces currently on the board, keyed by coordinate.
    pub fn pieces(&self) -> &HashMap<Coord, Piece> {
        &self.pieces
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn current_side(&self) -> Side {
        self.current_side
    }

    pub fn turn_number(&self) -> u32 {
        self.turn_number
    }

    pub fn setup(&self) -> &SetupProgress {
        &self.setup
    }

    pub fn turn(&self) -> &TurnContext {
        &self.turn
    }

    pub fn last_win(&self) -> Option<WinResult> {
        self.last_win
    }

    pub fn history(&self) -> &[HistoryEntry] {
        &self.history
    }

    /// Check that this state is internally consistent and consistent
    /// with `rules`: every piece sits on the board, `phase`/`last_win`
    /// agree with each other, the turn context is coherent (fresh during
    /// setup; otherwise a stage that matches its `moved` coordinates, each
    /// named once -- including in a finished game, which keeps the context
    /// of the action that finished it), and -- while
    /// `phase == Phase::Setup` -- the setup bookkeeping is exactly what
    /// `step` claims it should be.
    ///
    /// This does not re-derive every rule of the game (there's no
    /// attempt, for example, to confirm every piece sits somewhere
    /// `legal_actions` could actually have produced) -- it catches state
    /// shapes that are incoherent regardless of how play got there,
    /// which is what a loader accepting a `GameState` from outside this
    /// crate most needs (see `DirectEngineClient::load_state`). States
    /// produced by this crate's own constructors and by
    /// `turn::apply_action` always pass; call this before trusting one
    /// that didn't come from either.
    pub fn validate(&self, rules: &Rules, board: &Board) -> Result<(), StateError> {
        for &coord in self.pieces.keys() {
            if !board.is_on_board(coord) {
                return Err(StateError::OffBoard(coord));
            }
        }

        let win_is_coherent = match self.phase {
            Phase::GameOver => self.last_win.is_some(),
            Phase::Setup | Phase::Playing => self.last_win.is_none(),
        };
        if !win_is_coherent {
            return Err(StateError::WinPhaseMismatch);
        }

        // Setup has no turn in progress, so its context must be fresh. A
        // finished game is held to the same shape rules as one in progress:
        // winning does not *end* the final turn (ending a turn is what
        // resets the context), so the context of the action that won is
        // still there -- and `position_hash`, and the saved games that pin
        // it, include that context.
        let turn_is_coherent = match self.phase {
            Phase::Setup => self.turn.stage == TurnStage::Start && self.turn.moved.is_empty(),
            Phase::Playing | Phase::GameOver => match self.turn.stage {
                TurnStage::Start => self.turn.moved.is_empty(),
                TurnStage::PostPrimary => matches!(self.turn.moved.len(), 1 | 2),
                TurnStage::PostLaunch => self.turn.moved.len() == 1,
            },
        };
        // The stage rules above constrain only how many coordinates `moved`
        // has; it must also be a set (see `TurnContext::moved_is_distinct`).
        if !turn_is_coherent || !self.turn.moved_is_distinct() {
            return Err(StateError::InconsistentTurnContext);
        }

        if self.phase == Phase::Setup {
            for (&(_, kind), &count) in &self.setup.placed {
                if !rules.pieces.gem_kinds.contains(&kind) || count > rules.setup.count_per_gem_kind
                {
                    return Err(StateError::InconsistentSetupProgress);
                }
            }
            let total_placed: u32 = self.setup.placed.values().sum();
            let setup_is_coherent = self.setup.step == 1 + total_placed
                && self.setup.step <= rules.total_setup_placements();
            if !setup_is_coherent {
                return Err(StateError::InconsistentSetupProgress);
            }
        }

        Ok(())
    }

    /// Regression check for PREQ-01 (GUI spec `20_PREREQUISITES`): reports
    /// the first side/kind whose on-board count does not match the
    /// *starting* roster `rules` describes -- `rules.setup.count_per_gem_kind`
    /// of each `rules.pieces.gem_kinds` (what setup places), plus exactly the
    /// pieces `rules.setup.fixed_pieces` lists for that side (what is placed
    /// automatically before setup) -- or `None` if every side matches exactly.
    ///
    /// The wildcard and goal kinds are *not* counted separately: those
    /// fields name roles, and the pieces filling them are already entries in
    /// `fixed_pieces` (`Rules::validate` enforces exactly one wildcard per
    /// side by counting within `fixed_pieces`). Adding them on top would
    /// double count.
    ///
    /// This is deliberately not folded into [`GameState::validate`]:
    /// `validate` accepts any internally-coherent state, including an
    /// in-progress game with pieces already eliminated, and must keep doing
    /// so. This method instead asks a narrower, start-of-game-specific
    /// question -- does this position have exactly the roster a fresh game
    /// would start with -- for a caller that specifically needs that (for
    /// example, the GUI spec's SAN-12: Sandbox's Editor-to-Hotseat
    /// transition, which must reject a hand-edited position with, say, five
    /// Rubies rather than silently starting a game with the wrong material).
    ///
    /// Every piece sitting on a distinct, on-board coordinate is already
    /// guaranteed by `pieces`' own `Coord`-keyed representation plus
    /// `validate`'s `OffBoard` check -- call `validate` first; this method
    /// does not repeat that check.
    ///
    /// The kinds checked, and their order, come from `rules` itself (gem
    /// kinds, then each side's fixed pieces, each in the order `rules`
    /// already lists them, then any kind present on the board that `rules`
    /// does not mention) rather than a second, hardcoded description of the
    /// standard roster, so this keeps working unchanged if
    /// `Rules::standard()`'s own counts ever change, and applies as-is to a
    /// future non-standard `Rules` value.
    pub fn roster_mismatch(&self, rules: &Rules) -> Option<RosterMismatch> {
        fn push_new(order: &mut Vec<PieceKind>, kind: PieceKind) {
            if !order.contains(&kind) {
                order.push(kind);
            }
        }

        for side in [Side::Circle, Side::Square] {
            let mut expected: HashMap<PieceKind, u32> = HashMap::new();
            let mut order: Vec<PieceKind> = Vec::new();

            for &kind in &rules.pieces.gem_kinds {
                *expected.entry(kind).or_insert(0) += rules.setup.count_per_gem_kind;
                push_new(&mut order, kind);
            }
            if let Some(fixed) = rules.setup.fixed_pieces.get(&side) {
                for &(_, kind) in fixed {
                    *expected.entry(kind).or_insert(0) += 1;
                    push_new(&mut order, kind);
                }
            }

            let mut actual: HashMap<PieceKind, u32> = HashMap::new();
            for piece in self.pieces.values().filter(|p| p.side == side) {
                *actual.entry(piece.kind).or_insert(0) += 1;
                push_new(&mut order, piece.kind);
            }

            for kind in order {
                let want = expected.get(&kind).copied().unwrap_or(0);
                let have = actual.get(&kind).copied().unwrap_or(0);
                if want != have {
                    return Some(RosterMismatch {
                        side,
                        kind,
                        expected: want,
                        actual: have,
                    });
                }
            }
        }
        None
    }

    /// Unconditionally place a piece, bypassing every rule (adjacency,
    /// ownership, turn order, board legality). For board-editor / sandbox
    /// tooling only -- normal play must go through `turn::apply_action`.
    /// Returns whatever piece previously occupied `coord`, if any.
    pub fn editor_set_piece(&mut self, coord: Coord, piece: Piece) -> Option<Piece> {
        self.place_piece(&mut NoRecorder, coord, piece)
    }

    /// Unconditionally remove whatever piece occupies `coord`, bypassing
    /// every rule. For board-editor / sandbox tooling only.
    pub fn editor_remove_piece(&mut self, coord: Coord) -> Option<Piece> {
        self.remove_piece(&mut NoRecorder, coord)
    }

    /// Force whose turn it is, bypassing normal turn sequencing. For
    /// board-editor / sandbox tooling only.
    pub fn editor_set_current_side(&mut self, side: Side) {
        self.current_side = side;
    }

    /// Force the turn counter to a specific value, bypassing normal turn
    /// sequencing. For board-editor / sandbox tooling only.
    pub fn editor_set_turn_number(&mut self, turn_number: u32) {
        self.turn_number = turn_number;
    }

    /// Append a history entry without going through `turn::apply_action`.
    /// For tests and tooling that need to construct a specific history
    /// shape directly (for example, to prove some other function is
    /// independent of history content) -- normal play must never call
    /// this, since it does not validate or execute anything.
    pub fn editor_push_history(&mut self, entry: HistoryEntry) {
        self.history.push(entry);
    }

    /// Stable, deterministic 64-bit identity for the rules-relevant state.
    ///
    /// History, presentation data, client selections, and the shared turn
    /// counter are intentionally excluded: the turn counter tracks *how many
    /// rounds have elapsed*, not a property of the position itself, so two
    /// otherwise-identical positions reached after a different number of
    /// rounds still count as "the same position" here. Setup-phase
    /// bookkeeping (`setup.step` / `setup.placed`) is only mixed in while
    /// `phase == Phase::Setup`, since it stops being meaningful the moment
    /// play begins -- without that guard, a `Playing` position loaded
    /// directly from a scenario and the *identical* position reached by
    /// actually completing setup would hash differently, purely because of
    /// how each one happened to be constructed.
    ///
    /// This key is suitable for replay verification and future AI
    /// transposition tables; collisions are still possible, as with any
    /// fixed-width hash. It is a *position* identity, not a *ruleset*
    /// identity -- values computed under different `Rules` configurations
    /// are not comparable and must be scoped separately, for example by
    /// keying a transposition table on `(rules_id, position_hash())` rather
    /// than `position_hash()` alone.
    pub fn position_hash(&self) -> u64 {
        let mut hasher = Fnv64::new();
        hasher.write_u8(match self.phase {
            Phase::Setup => 0,
            Phase::Playing => 1,
            Phase::GameOver => 2,
        });
        hasher.write_u8(match self.current_side {
            Side::Square => 0,
            Side::Circle => 1,
        });
        hasher.write_u8(match self.turn.stage {
            TurnStage::Start => 0,
            TurnStage::PostPrimary => 1,
            TurnStage::PostLaunch => 2,
        });

        let mut moved = self.turn.moved.clone();
        moved.sort_unstable();
        hasher.write_u64(moved.len() as u64);
        for coord in moved {
            hasher.write_coord(coord);
        }

        let mut pieces: Vec<_> = self.pieces.iter().collect();
        pieces.sort_unstable_by_key(|(coord, _)| **coord);
        hasher.write_u64(pieces.len() as u64);
        for (coord, piece) in pieces {
            hasher.write_coord(*coord);
            hasher.write_u8(match piece.kind {
                PieceKind::Amalgam => 0,
                PieceKind::Void => 1,
                PieceKind::Portal => 2,
                PieceKind::Ruby => 3,
                PieceKind::Pearl => 4,
                PieceKind::Amber => 5,
                PieceKind::Jade => 6,
            });
            hasher.write_u8(match piece.side {
                Side::Square => 0,
                Side::Circle => 1,
            });
        }

        if self.phase == Phase::Setup {
            hasher.write_u32(self.setup.step);
            let mut placed: Vec<_> = self
                .setup
                .placed
                .iter()
                .map(|(&(side, kind), &count)| (side, kind, count))
                .collect();
            placed.sort_unstable_by_key(|(side, kind, count)| {
                (
                    match side {
                        Side::Square => 0,
                        Side::Circle => 1,
                    },
                    match kind {
                        PieceKind::Amalgam => 0,
                        PieceKind::Void => 1,
                        PieceKind::Portal => 2,
                        PieceKind::Ruby => 3,
                        PieceKind::Pearl => 4,
                        PieceKind::Amber => 5,
                        PieceKind::Jade => 6,
                    },
                    *count,
                )
            });
            hasher.write_u64(placed.len() as u64);
            for (side, kind, count) in placed {
                hasher.write_u8(match side {
                    Side::Square => 0,
                    Side::Circle => 1,
                });
                hasher.write_u8(match kind {
                    PieceKind::Amalgam => 0,
                    PieceKind::Void => 1,
                    PieceKind::Portal => 2,
                    PieceKind::Ruby => 3,
                    PieceKind::Pearl => 4,
                    PieceKind::Amber => 5,
                    PieceKind::Jade => 6,
                });
                hasher.write_u32(count);
            }
        }

        let last_win_tag: u8 = match self.last_win {
            None => 0,
            Some(WinResult { winner, method }) => {
                hasher.write_u8(match winner {
                    Side::Square => 0,
                    Side::Circle => 1,
                });
                hasher.write_u8(match method {
                    crate::win::WinMethod::ReachedGoal => 0,
                    crate::win::WinMethod::Elimination => 1,
                    crate::win::WinMethod::Resignation => 2,
                });
                1
            }
        };
        hasher.write_u8(last_win_tag);
        hasher.finish()
    }
}

/// Everything a transition can change in a `GameState` other than `pieces`
/// (which a `MutationRecorder` is told about cell by cell) and `history`
/// (which a search never keeps): the small remainder, snapshotted before an
/// action and put back to undo it.
///
/// Built and consumed only through exhaustive struct patterns (`snapshot_transition`,
/// `restore_transition`), so adding a field to `GameState` is a compile error
/// in those two functions until someone decides, on purpose, whether it
/// belongs here. An undo that quietly forgets a newly added field is the
/// failure this exists to rule out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TransitionSnapshot {
    phase: Phase,
    current_side: Side,
    turn_number: u32,
    turn: TurnContext,
    last_win: Option<WinResult>,
}

impl GameState {
    /// Set the occupant of `coord`, reporting the change to `rec`, and
    /// return whatever occupied it before. One of only two writers of
    /// `pieces` (the other is `remove_piece`); see `PieceMap`.
    pub(crate) fn place_piece<R: MutationRecorder>(
        &mut self,
        rec: &mut R,
        coord: Coord,
        piece: Piece,
    ) -> Option<Piece> {
        let old = self.pieces.insert(coord, piece);
        rec.cell_changed(coord, old, Some(piece));
        old
    }

    /// Clear `coord`, reporting the change to `rec` (only if something was
    /// actually there), and return what was removed. The other of the two
    /// writers of `pieces`.
    pub(crate) fn remove_piece<R: MutationRecorder>(
        &mut self,
        rec: &mut R,
        coord: Coord,
    ) -> Option<Piece> {
        let old = self.pieces.remove(coord);
        if old.is_some() {
            rec.cell_changed(coord, old, None);
        }
        old
    }

    /// Snapshot the parts of the state a transition can change besides
    /// `pieces` and `history`. Paired with `restore_transition`.
    pub(crate) fn snapshot_transition(&self) -> TransitionSnapshot {
        let GameState {
            pieces: _,
            phase,
            current_side,
            turn_number,
            // Only `setup::place_gem` writes this, and only during
            // `Phase::Setup`; no transition of a Playing/GameOver state
            // touches it.
            setup: _,
            turn,
            last_win,
            history: _,
        } = self;
        TransitionSnapshot {
            phase: *phase,
            current_side: *current_side,
            turn_number: *turn_number,
            turn: turn.clone(),
            last_win: *last_win,
        }
    }

    /// Put back a snapshot taken by `snapshot_transition`.
    pub(crate) fn restore_transition(&mut self, snapshot: TransitionSnapshot) {
        let GameState {
            pieces: _,
            phase,
            current_side,
            turn_number,
            setup: _,
            turn,
            last_win,
            history: _,
        } = self;
        let TransitionSnapshot {
            phase: saved_phase,
            current_side: saved_current_side,
            turn_number: saved_turn_number,
            turn: saved_turn,
            last_win: saved_last_win,
        } = snapshot;
        *phase = saved_phase;
        *current_side = saved_current_side;
        *turn_number = saved_turn_number;
        *turn = saved_turn;
        *last_win = saved_last_win;
    }

    /// A copy of this state with an empty history: everything a position
    /// *is*, none of how play got there. What a search starts from -- a
    /// search node has no use for a game's worth of history text, and
    /// carrying it would make every temporary position cost more the
    /// longer the real game has run.
    pub(crate) fn clone_without_history(&self) -> GameState {
        let GameState {
            pieces,
            phase,
            current_side,
            turn_number,
            setup,
            turn,
            last_win,
            history: _,
        } = self;
        GameState {
            pieces: pieces.clone(),
            phase: *phase,
            current_side: *current_side,
            turn_number: *turn_number,
            setup: setup.clone(),
            turn: turn.clone(),
            last_win: *last_win,
            history: Vec::new(),
        }
    }
}

#[cfg(test)]
mod validate_tests {
    use super::*;

    #[test]
    fn fresh_setup_state_validates() {
        let rules = Rules::standard();
        let board = Board::standard();
        let state = GameState::new(&rules);
        assert_eq!(state.validate(&rules, &board), Ok(()));
    }

    #[test]
    fn fresh_playing_state_validates() {
        let rules = Rules::standard();
        let board = Board::standard();
        let state = GameState::from_position(&board, std::iter::empty(), Side::Square).unwrap();
        assert_eq!(state.validate(&rules, &board), Ok(()));
    }

    #[test]
    fn off_board_piece_is_rejected() {
        let rules = Rules::standard();
        let board = Board::standard();
        let mut state = GameState::from_position(&board, std::iter::empty(), Side::Square).unwrap();
        let off_board = Coord::new(1_000, 1_000);
        state.editor_set_piece(off_board, Piece::new(PieceKind::Ruby, Side::Square));
        assert_eq!(
            state.validate(&rules, &board),
            Err(StateError::OffBoard(off_board))
        );
    }

    #[test]
    fn game_over_without_last_win_is_rejected() {
        let rules = Rules::standard();
        let board = Board::standard();
        let mut state = GameState::from_position(&board, std::iter::empty(), Side::Square).unwrap();
        state.phase = Phase::GameOver;
        assert_eq!(
            state.validate(&rules, &board),
            Err(StateError::WinPhaseMismatch)
        );
    }

    #[test]
    fn nonzero_moved_outside_playing_is_rejected() {
        let rules = Rules::standard();
        let board = Board::standard();
        let mut state = GameState::new(&rules); // Phase::Setup
        state.turn.moved.push(Coord::new(0, 0));
        assert_eq!(
            state.validate(&rules, &board),
            Err(StateError::InconsistentTurnContext)
        );
    }

    #[test]
    fn setup_phase_must_have_a_fresh_turn_context() {
        let rules = Rules::standard();
        let board = Board::standard();
        let mut state = GameState::new(&rules);
        state.turn.stage = TurnStage::PostPrimary; // `moved` left empty
        assert_eq!(
            state.validate(&rules, &board),
            Err(StateError::InconsistentTurnContext)
        );
    }

    /// `validate`'s documentation promises that states produced by
    /// `turn::apply_action` always pass. A game-ending action is the case
    /// that once did not: winning leaves the final action's turn context in
    /// place (nothing ends the turn), and `validate` used to demand a fresh
    /// one from every non-`Playing` phase.
    #[test]
    fn a_finished_game_validates_with_the_context_of_its_final_action() {
        use crate::turn::{apply_action, available_fires, available_launches, Action};
        let rules = Rules::standard();
        let board = Board::standard();
        let mut state = GameState::from_position(&board, std::iter::empty(), Side::Square).unwrap();
        for (x, y, kind, side) in [
            (0, 0, PieceKind::Jade, Side::Square),
            (1, 0, PieceKind::Jade, Side::Square),
            (-1, 0, PieceKind::Ruby, Side::Square), // launched
            (4, 0, PieceKind::Ruby, Side::Square),  // beside the landing square
            (5, 0, PieceKind::Pearl, Side::Circle), // Circle's only piece
        ] {
            state.editor_set_piece(Coord::new(x, y), Piece::new(kind, side));
        }
        let launch = available_launches(&state, &rules, &board, Side::Square)
            .into_iter()
            .find(|o| o.launched_from == Coord::new(-1, 0) && o.targets.contains(&Coord::new(3, 0)))
            .expect("a launch to (3,0) should be available");
        let action = Action::Launch {
            option: launch,
            target: Coord::new(3, 0),
        };
        apply_action(&mut state, &rules, &board, Side::Square, action).unwrap();
        let fire = available_fires(&state, &rules, &board, Side::Square)
            .into_iter()
            .next()
            .expect("the newly formed pair can fire");
        apply_action(&mut state, &rules, &board, Side::Square, Action::Fire(fire)).unwrap();

        assert_eq!(state.phase(), Phase::GameOver);
        // The context of the winning action is still there...
        assert_eq!(state.turn().stage, TurnStage::PostLaunch);
        assert_eq!(state.turn().moved, vec![Coord::new(3, 0)]);
        // ...and this state came straight from `apply_action`, so it must pass.
        assert_eq!(state.validate(&rules, &board), Ok(()));
    }

    #[test]
    fn a_finished_game_with_an_incoherent_context_is_still_rejected() {
        use crate::win::{WinMethod, WinResult};
        let rules = Rules::standard();
        let board = Board::standard();
        let mut state = GameState::from_position(&board, std::iter::empty(), Side::Square).unwrap();
        state.phase = Phase::GameOver;
        state.last_win = Some(WinResult {
            winner: Side::Square,
            method: WinMethod::Elimination,
        });
        assert_eq!(
            state.validate(&rules, &board),
            Ok(()),
            "a fresh context is fine"
        );

        state.turn.moved.push(Coord::new(0, 0)); // Start stage with a moved coordinate
        assert_eq!(
            state.validate(&rules, &board),
            Err(StateError::InconsistentTurnContext)
        );

        state.turn.stage = TurnStage::PostLaunch;
        state.turn.moved.push(Coord::new(1, 0)); // PostLaunch names exactly one
        assert_eq!(
            state.validate(&rules, &board),
            Err(StateError::InconsistentTurnContext)
        );

        state.turn.stage = TurnStage::PostPrimary;
        state.turn.moved.clear(); // PostPrimary names one or two
        assert_eq!(
            state.validate(&rules, &board),
            Err(StateError::InconsistentTurnContext)
        );
    }

    /// `moved` is a set: the search key folds one key per coordinate in by
    /// XOR, so a repeated coordinate would cancel itself out of the identity
    /// -- silently in a release build, where the assertion inside
    /// `context_key` is compiled out. Nothing in the engine writes one, so
    /// only a state assembled by hand can show it, and `validate` is what
    /// stands between such a state and a `SearchPosition` root.
    #[test]
    fn a_moved_list_that_repeats_a_coordinate_is_rejected() {
        let rules = Rules::standard();
        let board = Board::standard();
        let mut state = GameState::from_position(&board, std::iter::empty(), Side::Square).unwrap();
        state.turn.stage = TurnStage::PostPrimary;

        state.turn.moved = vec![Coord::new(0, 0), Coord::new(1, 0)];
        assert_eq!(
            state.validate(&rules, &board),
            Ok(()),
            "a Swap leaves two distinct coordinates"
        );

        state.turn.moved = vec![Coord::new(0, 0), Coord::new(0, 0)];
        assert_eq!(
            state.validate(&rules, &board),
            Err(StateError::InconsistentTurnContext)
        );
    }

    #[test]
    fn setup_step_must_match_placed_count() {
        let rules = Rules::standard();
        let board = Board::standard();
        let mut state = GameState::new(&rules);
        state.setup.step = 5; // no placements actually recorded
        assert_eq!(
            state.validate(&rules, &board),
            Err(StateError::InconsistentSetupProgress)
        );
    }

    #[test]
    fn setup_placed_count_over_the_limit_is_rejected() {
        let rules = Rules::standard();
        let board = Board::standard();
        let mut state = GameState::new(&rules);
        let over_limit = rules.setup.count_per_gem_kind + 1;
        state
            .setup
            .placed
            .insert((Side::Square, PieceKind::Ruby), over_limit);
        state.setup.step = 1 + over_limit;
        assert_eq!(
            state.validate(&rules, &board),
            Err(StateError::InconsistentSetupProgress)
        );
    }
}

#[cfg(test)]
mod roster_mismatch_tests {
    use super::*;

    /// Builds a complete, valid starting roster straight from `rules`
    /// (gem kinds placed into that side's `placement_regions`, plus
    /// `fixed_pieces` verbatim) rather than a hardcoded piece list, so this
    /// stays correct if `Rules::standard()`'s own counts ever change -- see
    /// `AGENTS.md`'s "Do not depend on the layout of the standard scenario
    /// fixture" testing rule.
    fn full_standard_roster(rules: &Rules) -> Vec<(Coord, Piece)> {
        let mut pieces = Vec::new();
        for side in [Side::Circle, Side::Square] {
            let mut coords: Vec<Coord> = rules.setup.placement_regions[&side]
                .iter()
                .copied()
                .collect();
            coords.sort_unstable();
            let mut coords = coords.into_iter();
            for &kind in &rules.pieces.gem_kinds {
                for _ in 0..rules.setup.count_per_gem_kind {
                    let coord = coords
                        .next()
                        .expect("enough placement coordinates for the standard roster");
                    pieces.push((coord, Piece::new(kind, side)));
                }
            }
            for &(coord, kind) in &rules.setup.fixed_pieces[&side] {
                pieces.push((coord, Piece::new(kind, side)));
            }
        }
        pieces
    }

    #[test]
    fn standard_starting_roster_has_no_mismatch() {
        let rules = Rules::standard();
        let board = Board::standard();
        let state =
            GameState::from_position(&board, full_standard_roster(&rules), Side::Square).unwrap();
        assert_eq!(state.roster_mismatch(&rules), None);
    }

    #[test]
    fn empty_board_reports_the_first_missing_kind() {
        let rules = Rules::standard();
        let board = Board::standard();
        let state = GameState::from_position(&board, std::iter::empty(), Side::Square).unwrap();
        // `validate()` alone accepts this (see `fresh_playing_state_validates`
        // above) -- this is exactly the gap PREQ-01 exists to close.
        assert_eq!(
            state.roster_mismatch(&rules),
            Some(RosterMismatch {
                side: Side::Circle,
                kind: PieceKind::Ruby,
                expected: rules.setup.count_per_gem_kind,
                actual: 0,
            })
        );
    }

    #[test]
    fn an_extra_wildcard_piece_is_reported_by_kind_and_count() {
        let rules = Rules::standard();
        let board = Board::standard();
        let mut pieces = full_standard_roster(&rules);
        let occupied: std::collections::HashSet<Coord> =
            pieces.iter().map(|&(coord, _)| coord).collect();
        let extra_coord = *rules.setup.placement_regions[&Side::Square]
            .iter()
            .find(|coord| !occupied.contains(coord))
            .expect("an unused Square placement coordinate exists");
        pieces.push((extra_coord, Piece::new(PieceKind::Amalgam, Side::Square)));
        let state = GameState::from_position(&board, pieces, Side::Square).unwrap();
        assert_eq!(
            state.roster_mismatch(&rules),
            Some(RosterMismatch {
                side: Side::Square,
                kind: PieceKind::Amalgam,
                expected: 1,
                actual: 2,
            })
        );
    }

    #[test]
    fn a_kind_the_rules_never_mention_is_reported_as_unexpected() {
        let board = Board::standard();
        let roster_source = Rules::standard();
        // A ruleset with no Jade in its roster, checked against a position
        // that still has two Jades per side: the mismatch is a kind that is
        // on the board but that `rules` gives no count for at all.
        let mut rules = Rules::standard();
        rules
            .pieces
            .gem_kinds
            .retain(|kind| *kind != PieceKind::Jade);
        let state =
            GameState::from_position(&board, full_standard_roster(&roster_source), Side::Square)
                .unwrap();
        assert_eq!(
            state.roster_mismatch(&rules),
            Some(RosterMismatch {
                side: Side::Circle,
                kind: PieceKind::Jade,
                expected: 0,
                actual: roster_source.setup.count_per_gem_kind,
            })
        );
    }

    #[test]
    fn a_missing_goal_piece_is_reported() {
        let rules = Rules::standard();
        let board = Board::standard();
        let pieces: Vec<(Coord, Piece)> = full_standard_roster(&rules)
            .into_iter()
            .filter(|&(_, piece)| !(piece.kind == PieceKind::Void && piece.side == Side::Circle))
            .collect();
        let state = GameState::from_position(&board, pieces, Side::Square).unwrap();
        assert_eq!(
            state.roster_mismatch(&rules),
            Some(RosterMismatch {
                side: Side::Circle,
                kind: PieceKind::Void,
                expected: 1,
                actual: 0,
            })
        );
    }
}

#[cfg(test)]
mod piece_lookup_tests {
    use super::*;

    /// Every square of a box a little larger than the board, and a few far
    /// outside it, including the extremes of `i32`.
    fn probe_coords() -> Vec<Coord> {
        let mut coords: Vec<Coord> = (-16..=16)
            .flat_map(|x| (-16..=16).map(move |y| Coord::new(x, y)))
            .collect();
        for &(x, y) in &[
            (1_000, 1_000),
            (-1_000, 5),
            (i32::MAX, 0),
            (0, i32::MIN),
            (i32::MIN, i32::MAX),
        ] {
            coords.push(Coord::new(x, y));
        }
        coords
    }

    /// `piece_at` and `is_empty` are the dense lookup in front of the map;
    /// the map's own answer is the specification.
    fn assert_reads_like_the_map(state: &GameState, context: &str) {
        for coord in probe_coords() {
            assert_eq!(
                state.piece_at(coord),
                state.pieces().get(&coord),
                "{context}: piece_at({coord})"
            );
            assert_eq!(
                state.is_empty(coord),
                !state.pieces().contains_key(&coord),
                "{context}: is_empty({coord})"
            );
        }
        assert!(
            state.pieces.mirror_matches_map(),
            "{context}: the dense copy has drifted from the map"
        );
    }

    #[test]
    fn a_fresh_game_and_a_loaded_position_read_like_their_maps() {
        let rules = Rules::standard();
        let board = Board::standard();

        let fresh = GameState::new(&rules);
        assert!(!fresh.pieces().is_empty(), "the fixed pieces are placed");
        assert_reads_like_the_map(&fresh, "a fresh game");

        let on_board: Vec<(Coord, Piece)> = rules
            .setup
            .fixed_pieces
            .iter()
            .flat_map(|(&side, placements)| {
                placements
                    .iter()
                    .map(move |&(coord, kind)| (coord, Piece::new(kind, side)))
            })
            .collect();
        let loaded =
            GameState::from_position(&board, on_board.clone(), Side::Circle).expect("on the board");
        assert_eq!(loaded.pieces(), fresh.pieces());
        assert_reads_like_the_map(&loaded, "a loaded position");
        assert_reads_like_the_map(&loaded.clone_without_history(), "a copy of it");
        assert_reads_like_the_map(&loaded.clone(), "a clone of it");
    }

    #[test]
    fn a_piece_the_editor_puts_anywhere_is_read_back_and_taken_away_again() {
        let board = Board::standard();
        let mut state = GameState::from_position(&board, std::iter::empty(), Side::Square).unwrap();
        let ruby = Piece::new(PieceKind::Ruby, Side::Square);
        let jade = Piece::new(PieceKind::Jade, Side::Circle);

        // On the window's edge, just off the board, and nowhere near it: the
        // dense copy covers the first and the map alone serves the others.
        let places = [
            Coord::new(12, -12),
            Coord::new(13, 0),
            Coord::new(1_000, 1_000),
            Coord::new(i32::MIN, i32::MAX),
        ];
        for &coord in &places {
            assert!(state.is_empty(coord));
            assert_eq!(state.editor_set_piece(coord, ruby), None);
            assert_eq!(state.piece_at(coord), Some(&ruby), "{coord} after placing");
            assert!(!state.is_empty(coord));
            assert_eq!(state.editor_set_piece(coord, jade), Some(ruby), "{coord}");
            assert_eq!(
                state.piece_at(coord),
                Some(&jade),
                "{coord} after replacing"
            );
            assert_reads_like_the_map(&state, "after placing");
        }
        for &coord in &places {
            assert_eq!(state.editor_remove_piece(coord), Some(jade));
            assert_eq!(state.editor_remove_piece(coord), None, "{coord} twice");
            assert_eq!(state.piece_at(coord), None);
            assert!(state.is_empty(coord));
            assert_reads_like_the_map(&state, "after removing");
        }
        assert!(state.pieces().is_empty());
    }
}
