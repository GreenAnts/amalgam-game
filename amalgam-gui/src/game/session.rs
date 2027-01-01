//! The live game session: one engine client plus everything the page needs to
//! know about its current state, refreshed **once per state change** (never
//! per frame). Undo/redo is built here on the client's `snapshot`/`load_state`.

use super::areas::{group_areas, AreaOption};
use crate::openings;
use amalgam_client::{
    ActionIntent, ActionOption, ActionResult, DirectEngineClient, EngineClient, EngineError,
    GamePhase, GameView, PieceView,
};
use amalgam_engine::{Action, Coord, GameState, Phase, PieceKind, Side, TurnStage, WinResult};

/// Who is at the board: two people, a person and the computer, or two people
/// over a network. This changes which controls are *available* (enabled vs.
/// muted), never the layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchKind {
    LocalHotseat,
    /// A person against the computer, which plays `computer`.
    VsComputer {
        computer: Side,
    },
    #[allow(dead_code)] // constructed once the online session layer exists
    Online,
}

/// Turn-start snapshots with a cursor (DEC-167, INT-069/070).
///
/// `entries[cursor]` is the start of the *current* turn. Mid-turn progress is
/// not stored: undoing mid-turn reloads `entries[cursor]`; undoing at a turn
/// start steps the cursor back. Committing any new action discards redo.
///
/// Undo and redo only stop on entries that `rest` accepts, passing over the
/// others.
#[derive(Debug, Clone)]
pub struct TurnHistory<T> {
    entries: Vec<T>,
    cursor: usize,
}

impl<T: Clone> TurnHistory<T> {
    pub fn new(baseline: T) -> Self {
        Self {
            entries: vec![baseline],
            cursor: 0,
        }
    }

    /// A new action was committed: anything ahead of the cursor is stale.
    pub fn truncate_redo(&mut self) {
        self.entries.truncate(self.cursor + 1);
    }

    /// The position just reached is the start of a new turn.
    pub fn record_turn_start(&mut self, snapshot: T) {
        self.truncate_redo();
        self.entries.push(snapshot);
        self.cursor += 1;
    }

    pub fn can_undo(&self, mid_turn: bool, rest: impl Fn(&T) -> bool) -> bool {
        self.undo_target(mid_turn, rest).is_some()
    }

    pub fn can_redo(&self, mid_turn: bool, rest: impl Fn(&T) -> bool) -> bool {
        !mid_turn && self.redo_target(rest).is_some()
    }

    /// The entries up to the cursor that `wanted` accepts, oldest first:
    /// what has not been undone.
    pub fn reached(&self, wanted: impl Fn(&T) -> bool) -> Vec<T> {
        self.entries[..=self.cursor]
            .iter()
            .filter(|entry| wanted(entry))
            .cloned()
            .collect()
    }

    /// The snapshot to load for an undo, moving the cursor if needed.
    pub fn undo(&mut self, mid_turn: bool, rest: impl Fn(&T) -> bool) -> Option<T> {
        self.cursor = self.undo_target(mid_turn, rest)?;
        Some(self.entries[self.cursor].clone())
    }

    pub fn redo(&mut self, rest: impl Fn(&T) -> bool) -> Option<T> {
        self.cursor = self.redo_target(rest)?;
        Some(self.entries[self.cursor].clone())
    }

    /// Mid-turn this turn's own start counts; at a turn start only earlier
    /// ones do.
    fn undo_target(&self, mid_turn: bool, rest: impl Fn(&T) -> bool) -> Option<usize> {
        let end = self.cursor + usize::from(mid_turn);
        self.entries[..end].iter().rposition(rest)
    }

    fn redo_target(&self, rest: impl Fn(&T) -> bool) -> Option<usize> {
        let from = self.cursor + 1;
        self.entries[from..].iter().position(rest).map(|i| from + i)
    }
}

/// Where undo and redo may stop. Against the computer not on a turn of its
/// own: stopped there, it would at once play the same reply again.
fn resting_point(computer: Option<Side>) -> impl Fn(&GameState) -> bool {
    move |state| state.phase() != Phase::Playing || computer != Some(state.current_side())
}

pub struct LiveSession {
    client: Box<dyn EngineClient>,
    kind: MatchKind,
    view: GameView,
    state: GameState,
    options: Vec<ActionOption>,
    areas: Vec<AreaOption>,
    setup_coords: Vec<Coord>,
    setup_remaining: Vec<(PieceKind, u32)>,
    history: TurnHistory<GameState>,
    revision: u64,
}

impl LiveSession {
    /// A game against the computer, which plays `computer`. It starts where
    /// setup ends, both sides having followed the built-in standard opening,
    /// because the computer cannot place its own gems yet. The placements are
    /// in the record but not in the undo history.
    pub fn against_computer(computer: Side) -> Self {
        let mut session = Self::new_local();
        openings::play_standard_setup(session.client.as_mut())
            .expect("the built-in openings are validated by a test");
        session.kind = MatchKind::VsComputer { computer };
        session
            .resync()
            .expect("a set-up position must report its legal actions");
        session
    }

    pub fn new_local() -> Self {
        let client: Box<dyn EngineClient> = Box::new(DirectEngineClient::standard());
        let state = client.snapshot();
        let mut session = Self {
            view: client.view(),
            client,
            kind: MatchKind::LocalHotseat,
            options: Vec::new(),
            areas: Vec::new(),
            setup_coords: Vec::new(),
            setup_remaining: Vec::new(),
            history: TurnHistory::new(state.clone()),
            state,
            revision: 0,
        };
        // A fresh engine always has a consistent position; a failure here
        // would be an engine defect, so it surfaces rather than hides.
        session
            .refresh()
            .expect("a fresh engine must report its legal actions");
        session
    }

    /// Re-reads everything derived from the engine. Called after every
    /// committed change; the only place legality is queried.
    pub fn refresh(&mut self) -> Result<(), EngineError> {
        self.view = self.client.view();
        self.state = self.client.snapshot();
        self.revision += 1;
        self.setup_coords = self.client.valid_setup_coords();
        let side = self.view.current_side;
        self.setup_remaining = self
            .client
            .available_setup_gems()
            .into_iter()
            .map(|kind| (kind, self.client.setup_gem_remaining(kind, side)))
            .collect();
        self.areas.clear();
        match self.client.legal_actions(None) {
            Ok(options) => {
                self.options = options;
                // Wave and Sap are aimed as areas, which the engine
                // describes; ask once here, with the options, never per frame.
                // A failure surfaces instead of leaving the ability looking
                // like it covers nothing.
                self.areas = group_areas(&self.options, |intent| self.client.ability_area(intent))?;
                Ok(())
            }
            Err(err) => {
                self.options.clear();
                Err(err)
            }
        }
    }

    fn after_commit(&mut self) -> Result<(), EngineError> {
        let refreshed = self.refresh();
        // Setup placements and finished turns are decision boundaries.
        if self.view.phase == GamePhase::Setup || self.stage() == TurnStage::Start {
            self.history.record_turn_start(self.state.clone());
        }
        refreshed
    }

    pub fn apply(&mut self, intent: ActionIntent) -> Result<ActionResult, EngineError> {
        self.history.truncate_redo();
        let result = self.client.apply(intent)?;
        self.after_commit()?;
        Ok(result)
    }

    /// The computer's action: the engine's own `Action`, checked by the same
    /// engine and recorded for undo the same way as a person's.
    pub fn apply_engine_action(&mut self, action: Action) -> Result<ActionResult, EngineError> {
        self.history.truncate_redo();
        let result = self.client.apply_engine_action(action)?;
        self.after_commit()?;
        Ok(result)
    }

    pub fn end_turn(&mut self) -> Result<ActionResult, EngineError> {
        self.history.truncate_redo();
        let result = self.client.end_turn()?;
        self.after_commit()?;
        Ok(result)
    }

    pub fn undo(&mut self) -> Result<(), EngineError> {
        let mid_turn = self.is_mid_turn();
        let rest = resting_point(self.computer_side());
        match self.history.undo(mid_turn, rest) {
            Some(snapshot) => self.load(snapshot),
            None => Ok(()),
        }
    }

    pub fn redo(&mut self) -> Result<(), EngineError> {
        let rest = resting_point(self.computer_side());
        match self.history.redo(rest) {
            Some(snapshot) => self.load(snapshot),
            None => Ok(()),
        }
    }

    fn load(&mut self, snapshot: GameState) -> Result<(), EngineError> {
        self.client.load_state(snapshot)?;
        self.refresh()
    }

    /// The terminal (or any other client of the engine) may have changed state
    /// behind our back: adopt it. A changed position restarts undo history from
    /// here; one that is as it was, as after `:help`, keeps the turns played.
    pub fn resync(&mut self) -> Result<(), EngineError> {
        let changed = self.client.snapshot() != self.state;
        let refreshed = self.refresh();
        if changed {
            self.history = TurnHistory::new(self.state.clone());
        }
        refreshed
    }

    pub fn preview(&self, intent: ActionIntent) -> Result<Vec<PieceView>, EngineError> {
        self.client.preview_action(intent)
    }

    /// The engine client, for the embedded terminal (which must drive the same
    /// state the board shows).
    pub fn engine_mut(&mut self) -> &mut dyn EngineClient {
        self.client.as_mut()
    }

    pub fn kind(&self) -> MatchKind {
        self.kind
    }

    /// The side the computer plays, in a game against it.
    pub fn computer_side(&self) -> Option<Side> {
        match self.kind {
            MatchKind::VsComputer { computer } => Some(computer),
            MatchKind::LocalHotseat | MatchKind::Online => None,
        }
    }

    pub fn computer_to_move(&self) -> bool {
        self.view.phase == GamePhase::Playing
            && self.computer_side() == Some(self.view.current_side)
    }

    /// The authoritative state, as of the last refresh.
    pub fn state(&self) -> &GameState {
        &self.state
    }

    pub fn view(&self) -> &GameView {
        &self.view
    }

    /// This game as the AI Lab steps through it: where each turn of play
    /// began, then where the game stands. Undone turns are left out, and so
    /// is setup, which the bot has no part in.
    pub fn positions_played(&self) -> Vec<GameState> {
        let mut positions = self
            .history
            .reached(|state| state.phase() == Phase::Playing);
        if self.view.phase != GamePhase::Setup && positions.last() != Some(&self.state) {
            positions.push(self.state.clone());
        }
        positions
    }

    pub fn options(&self) -> &[ActionOption] {
        &self.options
    }

    /// The Wave and Sap options as areas (see `areas.rs`).
    pub fn areas(&self) -> &[AreaOption] {
        &self.areas
    }

    pub fn setup_coords(&self) -> &[Coord] {
        &self.setup_coords
    }

    pub fn setup_remaining(&self) -> &[(PieceKind, u32)] {
        &self.setup_remaining
    }

    pub fn phase(&self) -> GamePhase {
        self.view.phase
    }

    pub fn side(&self) -> Side {
        self.view.current_side
    }

    pub fn stage(&self) -> TurnStage {
        self.state.turn().stage
    }

    pub fn last_win(&self) -> Option<WinResult> {
        self.state.last_win()
    }

    /// Bumps on every state change; caches key off it.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    fn is_mid_turn(&self) -> bool {
        self.view.phase != GamePhase::Setup && self.stage() != TurnStage::Start
    }

    pub fn can_undo(&self) -> bool {
        let rest = resting_point(self.computer_side());
        self.history.can_undo(self.is_mid_turn(), rest)
    }

    pub fn can_redo(&self) -> bool {
        let rest = resting_point(self.computer_side());
        self.history.can_redo(self.is_mid_turn(), rest)
    }

    /// A voluntary end of turn is offered only once a primary action or
    /// launch has happened (KEY-11, `TurnStage`).
    pub fn can_end_turn(&self) -> bool {
        self.view.phase == GamePhase::Playing && self.stage() != TurnStage::Start
    }

    pub fn notation(&self) -> Vec<String> {
        self.client.history()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A history that may stop anywhere, as in hotseat.
    fn any(_: &i32) -> bool {
        true
    }

    #[test]
    fn undo_mid_turn_reloads_this_turns_start_without_moving_the_cursor() {
        // INT-069
        let mut h = TurnHistory::new(0);
        h.record_turn_start(1);
        assert_eq!(h.undo(true, any), Some(1));
        assert_eq!(h.undo(true, any), Some(1), "repeatable, same turn");
    }

    #[test]
    fn undo_at_turn_start_steps_back_and_redo_steps_forward() {
        // INT-069/070
        let mut h = TurnHistory::new(0);
        h.record_turn_start(1);
        h.record_turn_start(2);
        assert_eq!(h.undo(false, any), Some(1));
        assert_eq!(h.undo(false, any), Some(0));
        assert_eq!(h.undo(false, any), None, "nothing before the baseline");
        assert_eq!(h.redo(any), Some(1));
        assert_eq!(h.redo(any), Some(2));
        assert_eq!(h.redo(any), None);
    }

    #[test]
    fn a_new_action_discards_redo() {
        // INT-070: like any editor's undo stack
        let mut h = TurnHistory::new(0);
        h.record_turn_start(1);
        assert_eq!(h.undo(false, any), Some(0));
        assert!(h.can_redo(false, any));
        h.truncate_redo();
        assert!(!h.can_redo(false, any));
    }

    #[test]
    fn redo_is_only_offered_at_a_turn_start() {
        let mut h = TurnHistory::new(0);
        h.record_turn_start(1);
        h.undo(false, any);
        assert!(h.can_redo(false, any));
        assert!(!h.can_redo(true, any));
    }

    #[test]
    fn undo_and_redo_pass_over_the_turns_they_may_not_stop_on() {
        // Even numbers stand for the person's turn starts, odd for the computer's.
        let even = |n: &i32| n % 2 == 0;
        let mut h = TurnHistory::new(1);
        for turn in 2..=4 {
            h.record_turn_start(turn);
        }
        assert_eq!(h.undo(false, even), Some(2), "over the 3");
        assert!(!h.can_undo(false, even), "only the computer's 1 is earlier");
        assert_eq!(h.undo(false, even), None);
        assert_eq!(h.redo(even), Some(4));
        assert_eq!(h.redo(even), None);
        h.record_turn_start(5);
        assert_eq!(h.undo(true, even), Some(4), "mid-turn on an odd entry");
    }

    #[test]
    fn a_fresh_session_starts_in_setup_with_placements_available() {
        let session = LiveSession::new_local();
        assert_eq!(session.phase(), GamePhase::Setup);
        assert!(!session.setup_coords().is_empty());
        assert!(session.setup_remaining().iter().all(|&(_, n)| n > 0));
        assert!(!session.can_undo() && !session.can_redo());
    }

    #[test]
    fn setup_placements_are_undoable_and_redoable() {
        // SET-11
        let mut session = LiveSession::new_local();
        let (kind, _) = session.setup_remaining()[0];
        let coord = session.setup_coords()[0];
        let before = session.view().pieces.len();
        session
            .apply(ActionIntent::SetupGem { kind, coord })
            .expect("a listed placement is legal");
        assert_eq!(session.view().pieces.len(), before + 1);
        assert!(session.can_undo());
        session.undo().unwrap();
        assert_eq!(session.view().pieces.len(), before);
        assert!(session.can_redo());
        session.redo().unwrap();
        assert_eq!(session.view().pieces.len(), before + 1);
    }
}
