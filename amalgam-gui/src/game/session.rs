//! The live game session: one engine client plus everything the page needs to
//! know about its current state, refreshed **once per state change** (never
//! per frame). Undo/redo is built here on the client's `snapshot`/`load_state`.

use super::areas::{group_areas, AreaOption};
use amalgam_client::{
    ActionIntent, ActionOption, ActionResult, DirectEngineClient, EngineClient, EngineError,
    GamePhase, GameView, PieceView,
};
use amalgam_engine::{Coord, GameState, PieceKind, Side, TurnStage, WinResult};

/// Local hotseat or networked. This changes which controls are *available*
/// (enabled vs. muted), never the layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchKind {
    LocalHotseat,
    #[allow(dead_code)] // constructed once the online session layer exists
    Online,
}

/// Turn-start snapshots with a cursor (DEC-167, INT-069/070).
///
/// `entries[cursor]` is the start of the *current* turn. Mid-turn progress is
/// not stored: undoing mid-turn reloads `entries[cursor]`; undoing at a turn
/// start steps the cursor back. Committing any new action discards redo.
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

    pub fn can_undo(&self, mid_turn: bool) -> bool {
        mid_turn || self.cursor > 0
    }

    pub fn can_redo(&self, mid_turn: bool) -> bool {
        !mid_turn && self.cursor + 1 < self.entries.len()
    }

    /// The snapshot to load for an undo, moving the cursor if needed.
    pub fn undo(&mut self, mid_turn: bool) -> Option<T> {
        if mid_turn {
            return Some(self.entries[self.cursor].clone());
        }
        if self.cursor == 0 {
            return None;
        }
        self.cursor -= 1;
        Some(self.entries[self.cursor].clone())
    }

    pub fn redo(&mut self) -> Option<T> {
        if self.cursor + 1 >= self.entries.len() {
            return None;
        }
        self.cursor += 1;
        Some(self.entries[self.cursor].clone())
    }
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

    pub fn end_turn(&mut self) -> Result<ActionResult, EngineError> {
        self.history.truncate_redo();
        let result = self.client.end_turn()?;
        self.after_commit()?;
        Ok(result)
    }

    pub fn undo(&mut self) -> Result<(), EngineError> {
        let mid_turn = self.is_mid_turn();
        match self.history.undo(mid_turn) {
            Some(snapshot) => self.load(snapshot),
            None => Ok(()),
        }
    }

    pub fn redo(&mut self) -> Result<(), EngineError> {
        match self.history.redo() {
            Some(snapshot) => self.load(snapshot),
            None => Ok(()),
        }
    }

    fn load(&mut self, snapshot: GameState) -> Result<(), EngineError> {
        self.client.load_state(snapshot)?;
        self.refresh()
    }

    /// The terminal (or any other client of the engine) changed state behind
    /// our back: adopt it and restart undo history from here.
    pub fn resync(&mut self) -> Result<(), EngineError> {
        let refreshed = self.refresh();
        self.history = TurnHistory::new(self.state.clone());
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

    pub fn view(&self) -> &GameView {
        &self.view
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
        self.history.can_undo(self.is_mid_turn())
    }

    pub fn can_redo(&self) -> bool {
        self.history.can_redo(self.is_mid_turn())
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

    #[test]
    fn undo_mid_turn_reloads_this_turns_start_without_moving_the_cursor() {
        // INT-069
        let mut h = TurnHistory::new(0);
        h.record_turn_start(1);
        assert_eq!(h.undo(true), Some(1));
        assert_eq!(h.undo(true), Some(1), "repeatable, same turn");
    }

    #[test]
    fn undo_at_turn_start_steps_back_and_redo_steps_forward() {
        // INT-069/070
        let mut h = TurnHistory::new(0);
        h.record_turn_start(1);
        h.record_turn_start(2);
        assert_eq!(h.undo(false), Some(1));
        assert_eq!(h.undo(false), Some(0));
        assert_eq!(h.undo(false), None, "nothing before the baseline");
        assert_eq!(h.redo(), Some(1));
        assert_eq!(h.redo(), Some(2));
        assert_eq!(h.redo(), None);
    }

    #[test]
    fn a_new_action_discards_redo() {
        // INT-070: like any editor's undo stack
        let mut h = TurnHistory::new(0);
        h.record_turn_start(1);
        assert_eq!(h.undo(false), Some(0));
        assert!(h.can_redo(false));
        h.truncate_redo();
        assert!(!h.can_redo(false));
    }

    #[test]
    fn redo_is_only_offered_at_a_turn_start() {
        let mut h = TurnHistory::new(0);
        h.record_turn_start(1);
        h.undo(false);
        assert!(h.can_redo(false));
        assert!(!h.can_redo(true));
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
