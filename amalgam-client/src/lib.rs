use amalgam_engine::{
    Coord, GameState, HistoryEntry, Piece, PieceKind, PositionError, RosterMismatch, Side,
    StateError,
};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineMode {
    Live,
    Sandbox,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ActionIntent {
    Move {
        from: Coord,
        to: Coord,
    },
    Swap {
        portal: Coord,
        target: Coord,
    },
    Fire {
        first: Coord,
        second: Coord,
        target: Coord,
        amplified: bool,
    },
    Wave {
        first: Coord,
        second: Coord,
        target: Coord,
        amplified: bool,
    },
    Sap {
        first: Coord,
        second: Coord,
        target: Coord,
        amplified: bool,
    },
    Launch {
        pair: (Coord, Coord),
        piece: Coord,
        to: Coord,
        amplified: bool,
    },
    SetupGem {
        kind: PieceKind,
        coord: Coord,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ActionKind {
    Move,
    Swap,
    Fire,
    Wave,
    Sap,
    Launch,
    SetupGem,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActionOption {
    pub action: ActionIntent,
    pub kind: ActionKind,
    pub target: Option<Coord>,
}

#[derive(Debug, Clone)]
pub struct ActionResult {
    pub message: String,
}

/// The authoritative extent of a Wave or Sap, from
/// [`EngineClient::ability_area`]: what a client draws as the ability's area
/// and tests the pointer against.
///
/// `covered` lists every on-board coordinate the effect reaches, each once,
/// in the engine's own traversal order -- the same order the option's targets
/// are listed in. It is geometry, not consequence: the empty squares, the
/// mover's own pieces and the immune ones inside the area are all there, so it
/// says nothing about what will be eliminated. That is `preview_action`'s
/// answer, and is always a subset of `covered`.
///
/// Deliberately nothing else. Where the pointer should focus among
/// overlapping areas is presentation, which a client derives from this set in
/// its own screen space. Which squares only an amplifier adds is not
/// supplied, and cannot be recovered from `covered` alone; a client that
/// needs it asks for it as a separate, additive method rather than having
/// this struct grow speculatively.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AbilityArea {
    pub covered: Vec<Coord>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PieceView {
    pub coord: Coord,
    pub kind: PieceKind,
    pub side: Side,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GamePhase {
    Setup,
    Playing,
    GameOver,
}

#[derive(Debug, Clone)]
pub struct GameView {
    pub phase: GamePhase,
    pub current_side: Side,
    pub turn_number: u32,
    pub setup_step: u32,
    pub total_setup_placements: u32,
    pub pieces: Vec<PieceView>,
}

impl GameView {
    pub fn piece_at(&self, coord: Coord) -> Option<PieceView> {
        self.pieces
            .iter()
            .find(|piece| piece.coord == coord)
            .copied()
    }
}

/// Build a client-facing snapshot of any `GameState`, independent of which
/// backend produced it. `DirectEngineClient` and the GUI's `SandboxEngine`
/// each wrap one `GameState` and used to duplicate this conversion;
/// pulling it out here means a caller that only has a `GameState` -- no
/// live engine, for example a read-only history/replay preview -- can get
/// the same view a live engine would show without loading that state into
/// anything.
pub fn game_view(state: &GameState, rules: &Rules) -> GameView {
    let mut pieces = state
        .pieces()
        .iter()
        .map(|(&coord, piece)| PieceView {
            coord,
            kind: piece.kind,
            side: piece.side,
        })
        .collect::<Vec<_>>();
    pieces.sort_by_key(|p| (p.coord.y, p.coord.x));
    GameView {
        phase: match state.phase() {
            Phase::Setup => GamePhase::Setup,
            Phase::Playing => GamePhase::Playing,
            Phase::GameOver => GamePhase::GameOver,
        },
        current_side: state.current_side(),
        turn_number: state.turn_number(),
        setup_step: state.setup().step,
        total_setup_placements: rules.total_setup_placements(),
        pieces,
    }
}

/// A position under construction -- not yet a `GameState`, so it can hold
/// anything a free-placement editor produces (an empty board, the wrong
/// piece counts, whatever a user's edits leave behind) without that draft
/// ever being the same Rust type as a real, playable `GameState`. Nothing
/// downstream of `GameState` (`EngineClient::apply`, notation replay,
/// search) can be handed a draft by a type error alone, not just by
/// discipline at the call site.
///
/// This is `AGENTS.md`'s "wrapper type that made sandbox editing
/// structurally distinct from a real `GameState`" (see its `editor_*`
/// note), which named the GUI rework as the moment to build it. It
/// mirrors `GameState`'s existing `editor_*` method group exactly --
/// `set_piece`/`remove_piece`/`set_current_side`/`set_turn_number`/
/// `push_history` here are the same five operations -- so this relocates
/// an already-reviewed capability rather than adding a new one.
/// `GameState::editor_*` is unchanged and keeps serving engine tests,
/// which `AGENTS.md` names as a separate, already-sanctioned use that
/// this type does not touch.
#[derive(Debug, Clone)]
pub struct SandboxPosition {
    pieces: HashMap<Coord, Piece>,
    current_side: Side,
    turn_number: u32,
    history: Vec<HistoryEntry>,
}

/// Why a [`SandboxPosition`] could not become the `GameState` its caller
/// asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SandboxError {
    /// A piece sits off-board, or two pieces share a coordinate.
    Position(PositionError),
    /// Structurally incoherent by `GameState::validate` -- see that
    /// method's own error for which check failed.
    Invalid(StateError),
    /// Structurally coherent, but doesn't have the starting roster `rules`
    /// describes.
    Roster(RosterMismatch),
}

impl Default for SandboxPosition {
    fn default() -> Self {
        Self::new()
    }
}

impl SandboxPosition {
    /// An empty board, `Side::Square` to move, turn 1 -- the same defaults
    /// `GameState::from_position` itself uses, so an unedited
    /// `SandboxPosition` and a fresh `GameState` agree.
    pub fn new() -> Self {
        Self {
            pieces: HashMap::new(),
            current_side: Side::Square,
            turn_number: 1,
            history: Vec::new(),
        }
    }

    pub fn set_piece(&mut self, coord: Coord, piece: Piece) -> Option<Piece> {
        self.pieces.insert(coord, piece)
    }

    pub fn remove_piece(&mut self, coord: Coord) -> Option<Piece> {
        self.pieces.remove(&coord)
    }

    pub fn piece_at(&self, coord: Coord) -> Option<Piece> {
        self.pieces.get(&coord).copied()
    }

    /// Every placed piece, in no particular order -- sort at the call site
    /// (as `game_view` does, by `(y, x)`) if a stable render or iteration
    /// order matters.
    pub fn pieces(&self) -> impl Iterator<Item = (Coord, Piece)> + '_ {
        self.pieces.iter().map(|(&coord, &piece)| (coord, piece))
    }

    pub fn current_side(&self) -> Side {
        self.current_side
    }

    pub fn set_current_side(&mut self, side: Side) {
        self.current_side = side;
    }

    pub fn turn_number(&self) -> u32 {
        self.turn_number
    }

    pub fn set_turn_number(&mut self, turn_number: u32) {
        self.turn_number = turn_number;
    }

    pub fn push_history(&mut self, entry: HistoryEntry) {
        self.history.push(entry);
    }

    /// Removes every piece. Side, turn number, and history are left as
    /// they are; call their setters too for a full reset to `new()`.
    pub fn clear(&mut self) {
        self.pieces.clear();
    }

    /// The cheaper of the two conversions out of Sandbox: accepts anything
    /// `GameState::validate` accepts, which does not include roster
    /// completeness -- an intentionally incomplete endgame puzzle
    /// validates fine, and should. Use this for "save this as a scenario";
    /// use `try_into_hotseat` for "start a game from this" (SAN-12).
    pub fn try_into_game_state(
        self,
        rules: &Rules,
        board: &Board,
    ) -> Result<GameState, SandboxError> {
        let mut state = GameState::from_position(board, self.pieces, self.current_side)
            .map_err(SandboxError::Position)?;
        state.editor_set_turn_number(self.turn_number);
        for entry in self.history {
            state.editor_push_history(entry);
        }
        state
            .validate(rules, board)
            .map_err(SandboxError::Invalid)?;
        Ok(state)
    }

    /// SAN-12 (GUI spec): the Editor-to-Hotseat transition.
    /// `try_into_game_state` plus a roster-completeness check, so a
    /// hand-edited position with the wrong material -- five Rubies, no
    /// Void -- is rejected before a game starts on top of it, not
    /// discovered mid-game.
    pub fn try_into_hotseat(self, rules: &Rules, board: &Board) -> Result<GameState, SandboxError> {
        let state = self.try_into_game_state(rules, board)?;
        if let Some(mismatch) = state.roster_mismatch(rules) {
            return Err(SandboxError::Roster(mismatch));
        }
        Ok(state)
    }
}

#[derive(Debug, Clone)]
pub enum EngineError {
    Unsupported { message: String },
    InvalidAction { message: String },
    Notation { message: String },
    Backend { message: String },
}

impl std::fmt::Display for EngineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported { message }
            | Self::InvalidAction { message }
            | Self::Notation { message }
            | Self::Backend { message } => f.write_str(message),
        }
    }
}

pub trait EngineClient {
    fn mode(&self) -> EngineMode;
    fn view(&self) -> GameView;
    fn snapshot(&self) -> GameState;
    fn legal_actions(&self, selection: Option<Coord>) -> Result<Vec<ActionOption>, EngineError>;
    fn apply(&mut self, action: ActionIntent) -> Result<ActionResult, EngineError>;
    fn submit_notation(&mut self, notation: &str) -> Result<ActionResult, EngineError>;
    fn preview_notation(
        &self,
        notation: &str,
    ) -> Result<amalgam_engine::NotationPreview, EngineError>;
    /// The pieces `action` would eliminate if it were committed now -- the complete
    /// consequence a hover preview needs (a Move's post-arrival attack, a Launch's
    /// landing elimination, a Swap's effects, an ability's targets) -- without
    /// committing it. Sorted by `(y, x)`, the same order `game_view` uses.
    ///
    /// Resolves `action` exactly as `apply` does and reports what the engine's own
    /// `apply_action` eliminates on a *copy* of the current state, so a preview
    /// cannot disagree with the commit that follows and no rule is restated here.
    /// An action `apply` would reject is rejected the same way. A setup placement
    /// eliminates nothing, so its preview is always empty (whether a placement is
    /// legal is `valid_setup_coords`' question, not this one's).
    ///
    /// Each call costs one copy of the game state plus one `apply_action`: call it
    /// when the hovered option *changes* and cache the result, not every frame.
    ///
    /// Provided rather than required, so a backend that has no attack resolution to
    /// preview keeps compiling; the default reports `Backend` ("unsupported")
    /// explicitly instead of returning a silently empty answer.
    fn preview_action(&self, _action: ActionIntent) -> Result<Vec<PieceView>, EngineError> {
        Err(EngineError::Backend {
            message: "this backend does not support action previews.".to_owned(),
        })
    }
    /// The area a Wave or Sap sweeps -- the geometry a client draws and hit-tests --
    /// without committing it. `action` must be a `Wave` or `Sap` intent; any other
    /// kind has no area and is rejected as `InvalidAction`.
    ///
    /// Resolves `action` exactly as `apply` and `preview_action` do, so the area
    /// belongs to the very option a commit would apply, and an intent that is no
    /// longer available is rejected the same way. Every intent that names the same
    /// option (the options list carries one per target) yields the same area.
    /// The area is computed by the engine and is never empty: an option with
    /// nothing to eliminate is never offered, so there is no area to draw for one.
    ///
    /// Each call re-enumerates the ability once: call it when the area-targeting
    /// state is entered or the position changes and cache the result, not every
    /// frame.
    ///
    /// Provided rather than required, like `preview_action`, so a backend with no
    /// area geometry keeps compiling; the default reports `Backend` ("unsupported")
    /// explicitly instead of returning a silently empty area, which would read as
    /// "this ability covers nothing".
    fn ability_area(&self, _action: ActionIntent) -> Result<AbilityArea, EngineError> {
        Err(EngineError::Backend {
            message: "this backend does not support ability areas.".to_owned(),
        })
    }
    /// End the game by `side` resigning: the opponent wins by
    /// `WinMethod::Resignation`, and the game is over (`GameState::last_win` carries
    /// the result, which is how a client reads it back).
    ///
    /// Either side may resign at any point in play, whoever is to move. Rejected as
    /// `InvalidAction` outside play (setup, or a game already over); a rejected
    /// resignation changes nothing. Undo works as for any other change: reload an
    /// earlier `snapshot`.
    ///
    /// A resignation is a result, not a recorded action: it adds nothing to
    /// `history`. Provided rather than required, like `preview_action`; the default
    /// reports `Backend` ("unsupported") rather than pretending the game ended.
    ///
    /// For human players only: a front end calls it on a human's request. A bot
    /// never resigns, and nothing that drives one may offer it a way to.
    fn resign(&mut self, _side: Side) -> Result<ActionResult, EngineError> {
        Err(EngineError::Backend {
            message: "this backend does not support resignation.".to_owned(),
        })
    }
    /// Apply an engine `Action` the caller already holds, for the side to move:
    /// what a bot's driver does with the action its search chose (`AGENTS.md`,
    /// "A front end drives a bot"). A person's input goes through `apply` or
    /// `submit_notation` instead.
    ///
    /// The engine's own `apply_action` checks it, as it checks whatever `apply`
    /// resolves, so an action that is not legal now is `InvalidAction` and
    /// changes nothing.
    ///
    /// Provided rather than required, like `preview_action`; the default reports
    /// `Backend` ("unsupported").
    fn apply_engine_action(&mut self, _action: Action) -> Result<ActionResult, EngineError> {
        Err(EngineError::Backend {
            message: "this backend does not support engine actions.".to_owned(),
        })
    }
    fn history(&self) -> Vec<String>;
    fn reset(&mut self) -> Result<ActionResult, EngineError>;
    fn begin_setup(&mut self) -> Result<ActionResult, EngineError>;
    fn load_state(&mut self, state: GameState) -> Result<ActionResult, EngineError>;
    fn end_turn(&mut self) -> Result<ActionResult, EngineError>;
    fn available_setup_gems(&self) -> Vec<PieceKind>;
    fn setup_gem_remaining(&self, kind: PieceKind, side: Side) -> u32;
    fn valid_setup_coords(&self) -> Vec<Coord>;
}

use amalgam_engine::{
    apply_action, apply_notation_record, available_fires, available_launches, available_saps,
    available_swaps, available_waves, format_history, legal_actions as engine_legal_actions,
    resign as engine_resign, setup::place_gem, Action, Board, Phase, Rules,
};

pub struct DirectEngineClient {
    rules: Rules,
    board: Board,
    state: GameState,
}

impl DirectEngineClient {
    pub fn standard() -> Self {
        let rules = Rules::standard();
        let board = Board::standard();
        let state = GameState::new(&rules);
        Self {
            rules,
            board,
            state,
        }
    }

    fn view_internal(&self) -> GameView {
        game_view(&self.state, &self.rules)
    }

    fn apply_engine(&mut self, action: Action) -> Result<ActionResult, EngineError> {
        let side = self.state.current_side();
        apply_action(&mut self.state, &self.rules, &self.board, side, action).map_err(|e| {
            EngineError::InvalidAction {
                message: format!("action rejected: {e:?}"),
            }
        })?;
        Ok(ActionResult {
            message: "Action applied.".to_owned(),
        })
    }

    /// Match a client-facing intent back to the engine `Action` it denotes on the
    /// *current* state, or report that it is no longer available. Never mutates.
    ///
    /// This is the one place an intent is resolved against the engine's option
    /// lists. `apply` (commit) and `preview_action` (hover) both go through it, so a
    /// preview cannot resolve an intent differently from the commit that follows.
    /// `SetupGem` is a setup placement rather than an engine `Action`, so it is not
    /// resolvable here.
    fn resolve_intent(&self, intent: ActionIntent) -> Result<Action, EngineError> {
        let side = self.state.current_side();
        match intent {
            ActionIntent::SetupGem { .. } => Err(EngineError::InvalidAction {
                message: "a setup placement is not an engine action.".to_owned(),
            }),
            ActionIntent::Move { from, to } => Ok(Action::Move { from, to }),
            ActionIntent::Swap { portal, target } => {
                let option = available_swaps(&self.state, &self.rules, &self.board, side)
                    .into_iter()
                    .find(|o| o.initiator == portal && o.partner == target)
                    .ok_or_else(|| EngineError::InvalidAction {
                        message: "Swap is no longer available.".to_owned(),
                    })?;
                Ok(Action::Swap(option))
            }
            ActionIntent::Fire {
                first,
                second,
                target,
                amplified,
            } => {
                let option = available_fires(&self.state, &self.rules, &self.board, side)
                    .into_iter()
                    .find(|o| {
                        unordered_pair(o.pair, (first, second))
                            && o.target == target
                            && o.amplified == amplified
                    })
                    .ok_or_else(|| EngineError::InvalidAction {
                        message: "Fire is no longer available.".to_owned(),
                    })?;
                Ok(Action::Fire(option))
            }
            ActionIntent::Wave {
                first,
                second,
                target,
                amplified,
            } => {
                let option = available_waves(&self.state, &self.rules, &self.board, side)
                    .into_iter()
                    .find(|o| {
                        unordered_pair(o.pair, (first, second))
                            && o.amplified == amplified
                            && o.targets.contains(&target)
                    })
                    .ok_or_else(|| EngineError::InvalidAction {
                        message: "Wave is no longer available.".to_owned(),
                    })?;
                Ok(Action::Wave(option))
            }
            ActionIntent::Sap {
                first,
                second,
                target,
                amplified,
            } => {
                let option = available_saps(&self.state, &self.rules, &self.board, side)
                    .into_iter()
                    .find(|o| {
                        unordered_pair(o.pair, (first, second))
                            && o.amplified == amplified
                            && o.targets.contains(&target)
                    })
                    .ok_or_else(|| EngineError::InvalidAction {
                        message: "Sap is no longer available.".to_owned(),
                    })?;
                Ok(Action::Sap(option))
            }
            ActionIntent::Launch {
                pair,
                piece,
                to,
                amplified,
            } => {
                let option = available_launches(&self.state, &self.rules, &self.board, side)
                    .into_iter()
                    .find(|o| {
                        unordered_pair(o.pair, pair)
                            && o.launched_from == piece
                            && o.amplified == amplified
                            && o.targets.contains(&to)
                    })
                    .ok_or_else(|| EngineError::InvalidAction {
                        message: "Launch is no longer available.".to_owned(),
                    })?;
                Ok(Action::Launch { option, target: to })
            }
        }
    }
}

/// Turn one engine-level `Action` into every client-facing `ActionOption`
/// it corresponds to.
///
/// This is the one place that needs to know the mapping between the
/// engine's atomic action space and the richer, UI-facing `ActionIntent`
/// shape -- everything else in this client calls `legal_actions` (below)
/// rather than re-deriving "what's currently on offer" by calling each
/// `available_*` function itself. `Wave`/`Sap` are expanded into one
/// option per target because any of those squares is an equally valid
/// click to confirm the *same* multi-elimination action; `Move`/`Swap`/
/// `Fire` are already one engine action per option; `Launch` and
/// `EndTurn` are handled by the caller (see `legal_actions` below).
fn action_to_options(action: &Action) -> Vec<ActionOption> {
    match action {
        Action::Move { from, to } => vec![ActionOption {
            action: ActionIntent::Move {
                from: *from,
                to: *to,
            },
            kind: ActionKind::Move,
            target: Some(*to),
        }],
        Action::Swap(o) => vec![ActionOption {
            action: ActionIntent::Swap {
                portal: o.initiator,
                target: o.partner,
            },
            kind: ActionKind::Swap,
            target: Some(o.partner),
        }],
        Action::Fire(o) => vec![ActionOption {
            action: ActionIntent::Fire {
                first: o.pair.0,
                second: o.pair.1,
                target: o.target,
                amplified: o.amplified,
            },
            kind: ActionKind::Fire,
            target: Some(o.target),
        }],
        Action::Wave(o) => o
            .targets
            .iter()
            .copied()
            .map(|target| ActionOption {
                action: ActionIntent::Wave {
                    first: o.pair.0,
                    second: o.pair.1,
                    target,
                    amplified: o.amplified,
                },
                kind: ActionKind::Wave,
                target: Some(target),
            })
            .collect(),
        Action::Sap(o) => o
            .targets
            .iter()
            .copied()
            .map(|target| ActionOption {
                action: ActionIntent::Sap {
                    first: o.pair.0,
                    second: o.pair.1,
                    target,
                    amplified: o.amplified,
                },
                kind: ActionKind::Sap,
                target: Some(target),
            })
            .collect(),
        Action::Launch { option, target } => vec![ActionOption {
            action: ActionIntent::Launch {
                pair: option.pair,
                piece: option.launched_from,
                to: *target,
                amplified: option.amplified,
            },
            kind: ActionKind::Launch,
            target: Some(*target),
        }],
        // `EndTurn` is surfaced through `EngineClient::end_turn`, not through
        // the option list -- preserved here to keep this match exhaustive
        // so a future Action variant can't be forgotten silently.
        Action::EndTurn => Vec::new(),
    }
}

impl EngineClient for DirectEngineClient {
    fn mode(&self) -> EngineMode {
        EngineMode::Live
    }

    fn view(&self) -> GameView {
        self.view_internal()
    }

    fn snapshot(&self) -> GameState {
        self.state.clone()
    }

    fn legal_actions(&self, selection: Option<Coord>) -> Result<Vec<ActionOption>, EngineError> {
        let side = self.state.current_side();
        let mut out: Vec<ActionOption> =
            engine_legal_actions(&self.state, &self.rules, &self.board, side)
                .iter()
                .flat_map(action_to_options)
                .collect();
        if let Some(selection) = selection {
            out.retain(|option| intent_involves(option.action, selection));
        }
        Ok(out)
    }

    fn apply(&mut self, action: ActionIntent) -> Result<ActionResult, EngineError> {
        match action {
            ActionIntent::SetupGem { kind, coord } => {
                let side = self.state.current_side();
                place_gem(&mut self.state, &self.rules, side, kind, coord).map_err(|e| {
                    EngineError::InvalidAction {
                        message: format!("setup placement rejected: {e:?}"),
                    }
                })?;
                Ok(ActionResult {
                    message: format!("Placed {kind:?} at {coord}."),
                })
            }
            intent => {
                let engine_action = self.resolve_intent(intent)?;
                self.apply_engine(engine_action)
            }
        }
    }

    fn submit_notation(&mut self, notation: &str) -> Result<ActionResult, EngineError> {
        let notation = notation.trim();
        if notation.is_empty() {
            return Err(EngineError::Notation {
                message: "Notation cannot be empty.".to_owned(),
            });
        }
        let before = self.state.history().len();
        apply_notation_record(&mut self.state, &self.rules, &self.board, notation).map_err(
            |e| EngineError::Notation {
                message: format!("notation rejected: {e:?}"),
            },
        )?;
        Ok(ActionResult {
            message: format!(
                "Notation applied ({} action(s)).",
                self.state.history().len().saturating_sub(before)
            ),
        })
    }

    fn preview_notation(
        &self,
        notation: &str,
    ) -> Result<amalgam_engine::NotationPreview, EngineError> {
        let notation = notation.trim();
        if notation.is_empty() {
            return Err(EngineError::Notation {
                message: "Notation cannot be empty.".to_owned(),
            });
        }
        amalgam_engine::preview_notation_record(&self.state, &self.rules, &self.board, notation)
            .map_err(|e| EngineError::Notation {
                message: format!("notation rejected: {e:?}"),
            })
    }

    fn preview_action(&self, action: ActionIntent) -> Result<Vec<PieceView>, EngineError> {
        if matches!(action, ActionIntent::SetupGem { .. }) {
            return Ok(Vec::new());
        }
        let engine_action = self.resolve_intent(action)?;
        let mut scratch = self.state.clone();
        let side = scratch.current_side();
        let outcome = apply_action(&mut scratch, &self.rules, &self.board, side, engine_action)
            .map_err(|e| EngineError::InvalidAction {
                message: format!("action rejected: {e:?}"),
            })?;
        let mut eliminated: Vec<PieceView> = outcome
            .eliminated
            .into_iter()
            .map(|(coord, piece)| PieceView {
                coord,
                kind: piece.kind,
                side: piece.side,
            })
            .collect();
        eliminated.sort_by_key(|p| (p.coord.y, p.coord.x));
        Ok(eliminated)
    }

    fn ability_area(&self, action: ActionIntent) -> Result<AbilityArea, EngineError> {
        let covered = match self.resolve_intent(action)? {
            Action::Wave(option) => option.area(&self.rules, &self.board),
            Action::Sap(option) => option.area(&self.rules, &self.board),
            _ => {
                return Err(EngineError::InvalidAction {
                    message: "only a Wave or a Sap has an effect area.".to_owned(),
                })
            }
        };
        Ok(AbilityArea { covered })
    }

    fn apply_engine_action(&mut self, action: Action) -> Result<ActionResult, EngineError> {
        self.apply_engine(action)
    }

    fn resign(&mut self, side: Side) -> Result<ActionResult, EngineError> {
        let win = engine_resign(&mut self.state, side).map_err(|e| EngineError::InvalidAction {
            message: format!("resignation rejected: {e:?}"),
        })?;
        Ok(ActionResult {
            message: format!("{side:?} resigned; {:?} wins.", win.winner),
        })
    }

    fn history(&self) -> Vec<String> {
        format_history(&self.state)
    }

    fn reset(&mut self) -> Result<ActionResult, EngineError> {
        *self = Self::standard();
        Ok(ActionResult {
            message: "Live engine reset.".to_owned(),
        })
    }

    fn begin_setup(&mut self) -> Result<ActionResult, EngineError> {
        self.state = GameState::new(&self.rules);
        Ok(ActionResult {
            message: "Setup started.".to_owned(),
        })
    }

    fn load_state(&mut self, state: GameState) -> Result<ActionResult, EngineError> {
        state
            .validate(&self.rules, &self.board)
            .map_err(|err| EngineError::InvalidAction {
                message: format!("cannot load position: {err:?}"),
            })?;
        self.state = state;
        Ok(ActionResult {
            message: "Position loaded.".to_owned(),
        })
    }

    fn end_turn(&mut self) -> Result<ActionResult, EngineError> {
        let side = self.state.current_side();
        apply_action(
            &mut self.state,
            &self.rules,
            &self.board,
            side,
            Action::EndTurn,
        )
        .map_err(|e| EngineError::InvalidAction {
            message: format!("end turn rejected: {e:?}"),
        })?;
        Ok(ActionResult {
            message: "Turn ended.".to_owned(),
        })
    }

    fn available_setup_gems(&self) -> Vec<PieceKind> {
        self.rules.pieces.gem_kinds.clone()
    }

    fn setup_gem_remaining(&self, kind: PieceKind, side: Side) -> u32 {
        // Reuses `state.setup().placed`, the same bookkeeping
        // `setup::place_gem`'s own legality check reads, rather than
        // independently re-deriving "how many has this side placed" by
        // scanning board pieces. The two agree under standard rules
        // (nothing else puts a gem-kind piece on the board during
        // Setup), but would silently diverge under a custom ruleset with
        // a gem kind among `fixed_pieces` -- see C-12.
        let placed = *self.state.setup().placed.get(&(side, kind)).unwrap_or(&0);
        self.rules.setup.count_per_gem_kind.saturating_sub(placed)
    }

    fn valid_setup_coords(&self) -> Vec<Coord> {
        if self.state.phase() != Phase::Setup {
            return Vec::new();
        }
        let mut coords: Vec<Coord> = self
            .rules
            .setup
            .placement_regions
            .get(&self.state.current_side())
            .into_iter()
            .flat_map(|s| s.iter().copied())
            .filter(|c| self.state.is_empty(*c))
            .collect();
        // `placement_regions` is built from `HashSet`s (see rules.rs), so
        // unsorted output order depends on the process's randomized hasher
        // rather than the position itself -- see AGENTS.md's "every
        // `available_*` function return[s] a sorted, deterministic order."
        coords.sort_unstable();
        coords
    }
}

fn intent_involves(intent: ActionIntent, selection: Coord) -> bool {
    match intent {
        ActionIntent::Move { from, .. } => from == selection,
        ActionIntent::Swap { portal, target } => portal == selection || target == selection,
        ActionIntent::Fire { first, second, .. }
        | ActionIntent::Wave { first, second, .. }
        | ActionIntent::Sap { first, second, .. } => first == selection || second == selection,
        ActionIntent::Launch { pair, piece, .. } => {
            pair.0 == selection || pair.1 == selection || piece == selection
        }
        ActionIntent::SetupGem { coord, .. } => coord == selection,
    }
}

fn unordered_pair(a: (Coord, Coord), b: (Coord, Coord)) -> bool {
    (a.0 == b.0 && a.1 == b.1) || (a.0 == b.1 && a.1 == b.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use amalgam_engine::{Board, Piece, PieceKind as Kind, Side, WinMethod, WinResult};

    fn client_with(pieces: Vec<(Coord, Piece)>, side: Side) -> DirectEngineClient {
        let mut client = DirectEngineClient::standard();
        let state = GameState::from_position(&Board::standard(), pieces, side).unwrap();
        client.load_state(state).unwrap();
        client
    }

    #[test]
    fn fresh_game_starts_in_setup_with_no_legal_actions() {
        let client = DirectEngineClient::standard();
        assert_eq!(client.view().phase, GamePhase::Setup);
        assert_eq!(client.legal_actions(None).unwrap(), Vec::new());
    }

    #[test]
    fn legal_actions_surfaces_moves_and_abilities_via_the_canonical_engine_function() {
        // Two adjacent rubies form a live fire pair, so both ordinary
        // moves and a Fire option should be on offer -- this is the exact
        // path that used to be hand-rolled by calling six `available_*`
        // functions directly instead of the engine's `legal_actions`.
        let client = client_with(
            vec![
                (Coord::new(0, 0), Piece::new(Kind::Ruby, Side::Square)),
                (Coord::new(1, 0), Piece::new(Kind::Ruby, Side::Square)),
                (Coord::new(4, 0), Piece::new(Kind::Pearl, Side::Circle)),
            ],
            Side::Square,
        );

        let options = client.legal_actions(None).unwrap();
        assert!(
            options.iter().any(|o| o.kind == ActionKind::Move),
            "expected at least one Move option"
        );
        assert!(
            options.iter().any(|o| o.kind == ActionKind::Fire),
            "expected the live fire pair to produce a Fire option"
        );
        assert!(
            !options
                .iter()
                .any(|o| matches!(o.action, ActionIntent::SetupGem { .. })),
            "no setup options once play has begun"
        );
    }

    #[test]
    fn legal_actions_selection_filter_only_returns_options_touching_that_coordinate() {
        let client = client_with(
            vec![
                (Coord::new(0, 0), Piece::new(Kind::Ruby, Side::Square)),
                (Coord::new(0, 2), Piece::new(Kind::Pearl, Side::Square)),
                (Coord::new(0, -2), Piece::new(Kind::Pearl, Side::Circle)),
            ],
            Side::Square,
        );

        let filtered = client.legal_actions(Some(Coord::new(0, 0))).unwrap();
        assert!(!filtered.is_empty());
        assert!(filtered
            .iter()
            .all(|o| intent_involves(o.action, Coord::new(0, 0))));
    }

    #[test]
    fn apply_move_updates_the_board_and_switches_the_turn_stage() {
        let mut client = client_with(
            vec![
                (Coord::new(0, 0), Piece::new(Kind::Ruby, Side::Square)),
                (Coord::new(5, 5), Piece::new(Kind::Pearl, Side::Circle)),
            ],
            Side::Square,
        );

        client
            .apply(ActionIntent::Move {
                from: Coord::new(0, 0),
                to: Coord::new(0, 1),
            })
            .unwrap();

        let view = client.view();
        assert!(view.piece_at(Coord::new(0, 1)).is_some());
        assert!(view.piece_at(Coord::new(0, 0)).is_none());
    }

    #[test]
    fn apply_rejects_a_stale_option_that_is_no_longer_available() {
        let mut client = client_with(
            vec![(Coord::new(0, 0), Piece::new(Kind::Ruby, Side::Square))],
            Side::Square,
        );
        let result = client.apply(ActionIntent::Swap {
            portal: Coord::new(0, 0),
            target: Coord::new(1, 1),
        });
        assert!(result.is_err());
    }

    #[test]
    fn launch_intent_carries_and_requires_the_correct_jade_pair() {
        // Two jades at (0,0)/(1,0); a ruby at (-1,0) launches backward.
        // `ActionIntent::Launch` used to identify a launch only by
        // (launched piece, amplified, target) -- if a second jade pair
        // happened to produce an option with the same three values, the
        // client would silently apply whichever engine option its
        // internal order returned first. It now also carries the pair,
        // so a stale or mismatched pair is rejected explicitly.
        let client = client_with(
            vec![
                (Coord::new(0, 0), Piece::new(Kind::Jade, Side::Square)),
                (Coord::new(1, 0), Piece::new(Kind::Jade, Side::Square)),
                (Coord::new(-1, 0), Piece::new(Kind::Ruby, Side::Square)),
            ],
            Side::Square,
        );

        let options = client.legal_actions(None).unwrap();
        let launch = options
            .iter()
            .find(|o| o.kind == ActionKind::Launch)
            .expect("expected a launch option");
        let ActionIntent::Launch {
            pair,
            piece,
            to,
            amplified,
        } = launch.action
        else {
            unreachable!("kind was Launch");
        };
        assert_eq!(piece, Coord::new(-1, 0));
        assert!(
            pair == (Coord::new(0, 0), Coord::new(1, 0))
                || pair == (Coord::new(1, 0), Coord::new(0, 0))
        );

        let mut client = client;
        // The correct pair applies cleanly.
        assert!(client
            .apply(ActionIntent::Launch {
                pair,
                piece,
                to,
                amplified
            })
            .is_ok());
    }

    #[test]
    fn launch_intent_with_a_fabricated_pair_is_rejected() {
        let mut client = client_with(
            vec![
                (Coord::new(0, 0), Piece::new(Kind::Jade, Side::Square)),
                (Coord::new(1, 0), Piece::new(Kind::Jade, Side::Square)),
                (Coord::new(-1, 0), Piece::new(Kind::Ruby, Side::Square)),
            ],
            Side::Square,
        );

        let result = client.apply(ActionIntent::Launch {
            pair: (Coord::new(5, 5), Coord::new(5, 6)), // no such jade pair exists
            piece: Coord::new(-1, 0),
            to: Coord::new(2, 0),
            amplified: false,
        });
        assert!(
            result.is_err(),
            "a launch naming a nonexistent pair must not silently fall back to a different one"
        );
    }

    /// Regression test for C-02: `load_state` used to accept any
    /// `GameState` unconditionally. An off-board piece (unreachable
    /// through this crate's own API, but exactly what an external
    /// caller -- a save file, a network peer -- could hand in) is now
    /// rejected instead of silently becoming the live position.
    #[test]
    fn load_state_rejects_an_invalid_position() {
        let mut client = DirectEngineClient::standard();
        let mut state =
            GameState::from_position(&Board::standard(), Vec::new(), Side::Square).unwrap();
        state.editor_set_piece(
            Coord::new(1_000, 1_000),
            Piece::new(Kind::Ruby, Side::Square),
        );

        let result = client.load_state(state);
        assert!(result.is_err(), "an off-board piece must be rejected");
    }

    /// Regression test for C-12: `setup_gem_remaining` now reads the
    /// engine's own setup bookkeeping instead of re-counting board
    /// pieces, and should still track ordinary placement correctly.
    #[test]
    fn setup_gem_remaining_decreases_as_gems_are_placed() {
        let mut client = DirectEngineClient::standard();
        let side = client.view().current_side;
        let kind = client.available_setup_gems()[0];
        let before = client.setup_gem_remaining(kind, side);
        let coord = client.valid_setup_coords()[0];

        client
            .apply(ActionIntent::SetupGem { kind, coord })
            .unwrap();

        let after = client.setup_gem_remaining(kind, side);
        assert_eq!(after, before - 1);
    }

    /// Regression test for REDTEAM2-004: `valid_setup_coords()` must
    /// return a sorted, deterministic order like every other
    /// `available_*`-style query (see AGENTS.md's "Purity, determinism,
    /// and AI readiness"), not a `HashSet`'s raw iteration order, which
    /// varies from process to process even for the same position.
    #[test]
    fn valid_setup_coords_is_sorted() {
        let client = DirectEngineClient::standard();
        let coords = client.valid_setup_coords();

        assert!(!coords.is_empty(), "the standard setup region isn't empty");
        assert!(
            coords.windows(2).all(|w| w[0] < w[1]),
            "valid_setup_coords() must be sorted with no duplicates: {coords:?}"
        );
    }

    // ---- PREQ-02: `preview_action` --------------------------------------

    fn piece_view(x: i32, y: i32, kind: Kind, side: Side) -> PieceView {
        PieceView {
            coord: Coord::new(x, y),
            kind,
            side,
        }
    }

    /// A Square ruby that can step next to a Circle pearl: the Move's
    /// post-arrival attack is the only thing that eliminates it.
    fn move_attack_position() -> DirectEngineClient {
        client_with(
            vec![
                (Coord::new(0, 0), Piece::new(Kind::Ruby, Side::Square)),
                (Coord::new(0, 2), Piece::new(Kind::Pearl, Side::Circle)),
            ],
            Side::Square,
        )
    }

    /// Two jades at (0,0)/(1,0) and a ruby at (-1,0) that launches over
    /// them; `enemy_at` optionally puts a Circle pearl on a landing square.
    fn launch_position(enemy_at: Option<Coord>) -> DirectEngineClient {
        let mut pieces = vec![
            (Coord::new(0, 0), Piece::new(Kind::Jade, Side::Square)),
            (Coord::new(1, 0), Piece::new(Kind::Jade, Side::Square)),
            (Coord::new(-1, 0), Piece::new(Kind::Ruby, Side::Square)),
        ];
        if let Some(coord) = enemy_at {
            pieces.push((coord, Piece::new(Kind::Pearl, Side::Circle)));
        }
        client_with(pieces, Side::Square)
    }

    /// A Square Portal on one golden square swaps with a Square ruby on
    /// another. The swap puts the ruby on the Portal's old square, where its
    /// arrival attack hits the Circle pearl placed next to it. Returns the
    /// client plus that pearl's coordinate.
    fn swap_position() -> (DirectEngineClient, Coord) {
        let board = Board::standard();
        let portal = Coord::new(6, -6);
        let ruby = Coord::new(-6, -6);
        assert!(
            board.is_golden(portal) && board.is_golden(ruby),
            "this test leans on both squares being golden"
        );
        let enemy = [
            (0, 1),
            (1, 0),
            (0, -1),
            (-1, 0),
            (1, 1),
            (1, -1),
            (-1, 1),
            (-1, -1),
        ]
        .into_iter()
        .map(|(dx, dy)| portal.offset(dx, dy))
        .find(|&c| board.is_on_board(c) && c != ruby)
        .expect("an on-board square next to the portal");
        assert!(portal.is_adjacent(enemy));
        let client = client_with(
            vec![
                (portal, Piece::new(Kind::Portal, Side::Square)),
                (ruby, Piece::new(Kind::Ruby, Side::Square)),
                (enemy, Piece::new(Kind::Pearl, Side::Circle)),
            ],
            Side::Square,
        );
        (client, enemy)
    }

    /// For every option `client` offers: preview it, then commit it on a
    /// fresh copy, and check the two agree. The reference path is a real
    /// `apply`, not the preview's own machinery: a commit removes exactly the
    /// pieces the preview names (relocations never change the piece count),
    /// each previewed piece really stands where the preview says, and the
    /// list is sorted. Returns `(options checked, options with a non-empty
    /// preview)` per kind, so the caller can assert the sample actually
    /// reached the rule it is meant to exercise.
    fn check_previews_match_commits(
        client: &DirectEngineClient,
    ) -> std::collections::HashMap<ActionKind, (usize, usize)> {
        let before = client.snapshot();
        let mut coverage = std::collections::HashMap::new();
        for option in client.legal_actions(None).unwrap() {
            let preview = client.preview_action(option.action).unwrap();
            assert!(
                preview
                    .windows(2)
                    .all(|w| (w[0].coord.y, w[0].coord.x) <= (w[1].coord.y, w[1].coord.x)),
                "preview must be sorted by (y, x): {preview:?}"
            );
            for eliminated in &preview {
                assert_eq!(
                    before
                        .pieces()
                        .get(&eliminated.coord)
                        .map(|p| (p.kind, p.side)),
                    Some((eliminated.kind, eliminated.side)),
                    "{:?} previewed {eliminated:?}, which is not on the board",
                    option.action
                );
            }
            let mut committed = DirectEngineClient::standard();
            committed.load_state(before.clone()).unwrap();
            committed.apply(option.action).unwrap();
            assert_eq!(
                before.pieces().len() - committed.snapshot().pieces().len(),
                preview.len(),
                "{:?} previewed {preview:?}, but committing it removed a different number of pieces",
                option.action
            );
            let entry = coverage.entry(option.kind).or_insert((0, 0));
            entry.0 += 1;
            if !preview.is_empty() {
                entry.1 += 1;
            }
        }
        coverage
    }

    #[test]
    fn preview_reports_a_moves_post_arrival_elimination_and_the_commit_agrees() {
        let mut client = move_attack_position();
        assert!(
            Coord::new(0, 1).is_adjacent(Coord::new(0, 2)),
            "this test leans on (0,1) being next to the pearl"
        );
        let step = ActionIntent::Move {
            from: Coord::new(0, 0),
            to: Coord::new(0, 1),
        };

        assert_eq!(
            client.preview_action(step).unwrap(),
            vec![piece_view(0, 2, Kind::Pearl, Side::Circle)]
        );

        client.apply(step).unwrap();
        assert!(
            client.view().piece_at(Coord::new(0, 2)).is_none(),
            "committing the move must remove exactly the piece the preview named"
        );
    }

    /// The client documents its preview as sorted by `(y, x)`. The engine's own
    /// elimination order is the order it visits `DIRECTIONS` in, which is not
    /// that order, so a preview that leaked it would be an unstable, engine-
    /// internal ordering. This position has two enemies flanking the landing
    /// square, one east and one west, which the engine visits east first.
    #[test]
    fn preview_lists_several_eliminations_sorted_by_y_then_x() {
        let client = client_with(
            vec![
                (Coord::new(0, 1), Piece::new(Kind::Ruby, Side::Square)),
                (Coord::new(1, 0), Piece::new(Kind::Pearl, Side::Circle)),
                (Coord::new(-1, 0), Piece::new(Kind::Pearl, Side::Circle)),
            ],
            Side::Square,
        );
        let from = Coord::new(0, 1);
        let to = Coord::new(0, 0);
        let step = ActionIntent::Move { from, to };
        assert!(
            client
                .legal_actions(None)
                .unwrap()
                .iter()
                .any(|o| o.action == step),
            "this test leans on the step being on offer"
        );

        // Premise: the engine's own order really is not sorted. If this ever
        // fails, the assertion below no longer pins the client's sort.
        let mut scratch = client.snapshot();
        let native = apply_action(
            &mut scratch,
            &Rules::standard(),
            &Board::standard(),
            Side::Square,
            Action::Move { from, to },
        )
        .unwrap()
        .eliminated;
        assert_eq!(
            native.iter().map(|(c, _)| *c).collect::<Vec<_>>(),
            vec![Coord::new(1, 0), Coord::new(-1, 0)],
            "premise: the engine reports the east enemy before the west one"
        );

        assert_eq!(
            client.preview_action(step).unwrap(),
            vec![
                piece_view(-1, 0, Kind::Pearl, Side::Circle),
                piece_view(1, 0, Kind::Pearl, Side::Circle),
            ]
        );
    }

    #[test]
    fn preview_reports_a_launchs_landing_elimination() {
        let landing = launch_position(None)
            .legal_actions(None)
            .unwrap()
            .into_iter()
            .find_map(|o| match o.action {
                ActionIntent::Launch { to, .. } => Some(to),
                _ => None,
            })
            .expect("the launch position offers a launch");

        let client = launch_position(Some(landing));
        let launch = client
            .legal_actions(None)
            .unwrap()
            .into_iter()
            .find(|o| matches!(o.action, ActionIntent::Launch { to, .. } if to == landing))
            .expect("a launch may land on an occupied enemy square");

        assert_eq!(
            client.preview_action(launch.action).unwrap(),
            vec![piece_view(landing.x, landing.y, Kind::Pearl, Side::Circle)]
        );
    }

    #[test]
    fn preview_reports_a_swaps_post_swap_elimination() {
        let (client, enemy) = swap_position();
        let swap = client
            .legal_actions(None)
            .unwrap()
            .into_iter()
            .find(|o| o.kind == ActionKind::Swap)
            .expect("a portal and a golden-standing ruby offer a swap");

        assert_eq!(
            client.preview_action(swap.action).unwrap(),
            vec![piece_view(enemy.x, enemy.y, Kind::Pearl, Side::Circle)]
        );
    }

    #[test]
    fn preview_agrees_with_a_real_commit_for_every_option() {
        let (swap_client, _) = swap_position();
        let landing = launch_position(None)
            .legal_actions(None)
            .unwrap()
            .into_iter()
            .find_map(|o| match o.action {
                ActionIntent::Launch { to, .. } => Some(to),
                _ => None,
            })
            .unwrap();
        let positions = [
            move_attack_position(),
            // A live fire pair with a target in line, plus ordinary moves.
            client_with(
                vec![
                    (Coord::new(0, 0), Piece::new(Kind::Ruby, Side::Square)),
                    (Coord::new(1, 0), Piece::new(Kind::Ruby, Side::Square)),
                    (Coord::new(4, 0), Piece::new(Kind::Pearl, Side::Circle)),
                ],
                Side::Square,
            ),
            launch_position(Some(landing)),
            swap_client,
        ];

        let mut totals: std::collections::HashMap<ActionKind, (usize, usize)> =
            std::collections::HashMap::new();
        for client in &positions {
            for (kind, (checked, non_empty)) in check_previews_match_commits(client) {
                let entry = totals.entry(kind).or_insert((0, 0));
                entry.0 += checked;
                entry.1 += non_empty;
            }
        }

        // The sample must actually reach each rule, or this passes vacuously.
        for kind in [
            ActionKind::Move,
            ActionKind::Fire,
            ActionKind::Launch,
            ActionKind::Swap,
        ] {
            let (checked, non_empty) = totals.get(&kind).copied().unwrap_or((0, 0));
            assert!(checked > 0, "no {kind:?} option was ever checked");
            assert!(
                non_empty > 0,
                "no {kind:?} option ever previewed an elimination, so the sample never \
                 tested the case that matters"
            );
        }
    }

    #[test]
    fn preview_rejects_what_apply_rejects() {
        let client = client_with(
            vec![
                (Coord::new(0, 0), Piece::new(Kind::Jade, Side::Square)),
                (Coord::new(1, 0), Piece::new(Kind::Jade, Side::Square)),
                (Coord::new(-1, 0), Piece::new(Kind::Ruby, Side::Square)),
            ],
            Side::Square,
        );
        for stale in [
            // No portal exists.
            ActionIntent::Swap {
                portal: Coord::new(0, 0),
                target: Coord::new(1, 1),
            },
            // A launch naming a jade pair that does not exist.
            ActionIntent::Launch {
                pair: (Coord::new(5, 5), Coord::new(5, 6)),
                piece: Coord::new(-1, 0),
                to: Coord::new(2, 0),
                amplified: false,
            },
            // A move nothing could make.
            ActionIntent::Move {
                from: Coord::new(0, 0),
                to: Coord::new(9, 9),
            },
        ] {
            assert!(
                matches!(
                    client.preview_action(stale),
                    Err(EngineError::InvalidAction { .. })
                ),
                "{stale:?} must be rejected by preview exactly as apply rejects it"
            );
        }
    }

    #[test]
    fn preview_of_a_setup_placement_is_empty() {
        let client = DirectEngineClient::standard();
        let placement = ActionIntent::SetupGem {
            kind: client.available_setup_gems()[0],
            coord: client.valid_setup_coords()[0],
        };
        assert_eq!(client.preview_action(placement).unwrap(), Vec::new());
    }

    /// A backend that implements only what `EngineClient` requires: none of the
    /// provided methods (`preview_action`, `ability_area`,
    /// `apply_engine_action`, `resign`).
    struct BareBackend;
    impl EngineClient for BareBackend {
        fn mode(&self) -> EngineMode {
            EngineMode::Sandbox
        }
        fn view(&self) -> GameView {
            unimplemented!()
        }
        fn snapshot(&self) -> GameState {
            unimplemented!()
        }
        fn legal_actions(&self, _: Option<Coord>) -> Result<Vec<ActionOption>, EngineError> {
            unimplemented!()
        }
        fn apply(&mut self, _: ActionIntent) -> Result<ActionResult, EngineError> {
            unimplemented!()
        }
        fn submit_notation(&mut self, _: &str) -> Result<ActionResult, EngineError> {
            unimplemented!()
        }
        fn preview_notation(
            &self,
            _: &str,
        ) -> Result<amalgam_engine::NotationPreview, EngineError> {
            unimplemented!()
        }
        fn history(&self) -> Vec<String> {
            unimplemented!()
        }
        fn reset(&mut self) -> Result<ActionResult, EngineError> {
            unimplemented!()
        }
        fn begin_setup(&mut self) -> Result<ActionResult, EngineError> {
            unimplemented!()
        }
        fn load_state(&mut self, _: GameState) -> Result<ActionResult, EngineError> {
            unimplemented!()
        }
        fn end_turn(&mut self) -> Result<ActionResult, EngineError> {
            unimplemented!()
        }
        fn available_setup_gems(&self) -> Vec<PieceKind> {
            unimplemented!()
        }
        fn setup_gem_remaining(&self, _: PieceKind, _: Side) -> u32 {
            unimplemented!()
        }
        fn valid_setup_coords(&self) -> Vec<Coord> {
            unimplemented!()
        }
    }

    /// A backend that never overrides `preview_action` must say so out loud
    /// rather than return a silently empty answer: an empty preview reads as
    /// "this eliminates nothing", which would be a lie.
    #[test]
    fn a_backend_without_previews_reports_unsupported_not_empty() {
        let result = BareBackend.preview_action(ActionIntent::Move {
            from: Coord::new(0, 0),
            to: Coord::new(0, 1),
        });
        assert!(matches!(result, Err(EngineError::Backend { .. })));
    }

    // ---- PREQ-03: `ability_area` -----------------------------------------

    /// Square pearls at (0,0)/(1,0) with two Circle pieces in the eastward
    /// fan and one in the westward fan: two waves from one pair, the eastward
    /// one offered once per target.
    fn two_way_wave_position() -> DirectEngineClient {
        client_with(
            vec![
                (Coord::new(0, 0), Piece::new(Kind::Pearl, Side::Square)),
                (Coord::new(1, 0), Piece::new(Kind::Pearl, Side::Square)),
                (Coord::new(4, 1), Piece::new(Kind::Ruby, Side::Circle)),
                (Coord::new(3, -1), Piece::new(Kind::Amber, Side::Circle)),
                (Coord::new(-3, 1), Piece::new(Kind::Ruby, Side::Circle)),
            ],
            Side::Square,
        )
    }

    /// An amplified Sap along column 0 -- a Void on the segment -- with an
    /// enemy on the segment and another on a flanking line.
    fn amplified_sap_position() -> DirectEngineClient {
        client_with(
            vec![
                (Coord::new(0, 1), Piece::new(Kind::Amber, Side::Square)),
                (Coord::new(0, 5), Piece::new(Kind::Amber, Side::Square)),
                (Coord::new(0, 2), Piece::new(Kind::Void, Side::Square)),
                (Coord::new(0, 3), Piece::new(Kind::Ruby, Side::Circle)),
                (Coord::new(1, 4), Piece::new(Kind::Pearl, Side::Circle)),
            ],
            Side::Square,
        )
    }

    fn options_of(client: &DirectEngineClient, kind: ActionKind) -> Vec<ActionOption> {
        client
            .legal_actions(None)
            .unwrap()
            .into_iter()
            .filter(|o| o.kind == kind)
            .collect()
    }

    /// The engine's own answer for the one Wave or Sap option containing
    /// `target`, for the plumbing tests to hold the client to.
    fn engine_area_containing(
        client: &DirectEngineClient,
        kind: ActionKind,
        target: Coord,
    ) -> Vec<Coord> {
        let (state, rules, board) = (client.snapshot(), Rules::standard(), Board::standard());
        let side = state.current_side();
        match kind {
            ActionKind::Wave => amalgam_engine::available_waves(&state, &rules, &board, side)
                .into_iter()
                .find(|o| o.targets.contains(&target))
                .expect("a wave containing that target")
                .area(&rules, &board),
            ActionKind::Sap => amalgam_engine::available_saps(&state, &rules, &board, side)
                .into_iter()
                .find(|o| o.targets.contains(&target))
                .expect("a sap containing that target")
                .area(&rules, &board),
            other => panic!("{other:?} has no area"),
        }
    }

    #[test]
    fn a_waves_area_is_the_engines_fan_and_covers_every_elimination_the_preview_reports() {
        let client = two_way_wave_position();
        let waves = options_of(&client, ActionKind::Wave);
        assert_eq!(waves.len(), 3, "two targets eastward, one westward");

        for option in &waves {
            let target = option.target.expect("an area option names a target");
            let area = client.ability_area(option.action).unwrap();
            // What the client reports is what the engine computed for that
            // option -- not a restatement of the fan.
            assert_eq!(
                area.covered,
                engine_area_containing(&client, ActionKind::Wave, target)
            );

            let mut distinct = area.covered.clone();
            distinct.sort();
            distinct.dedup();
            assert_eq!(distinct.len(), area.covered.len(), "a square listed twice");

            // Geometry, not consequence: the eliminations lie inside the area,
            // which is wider than they are.
            let eliminated = client.preview_action(option.action).unwrap();
            assert!(!eliminated.is_empty());
            for piece in &eliminated {
                assert!(
                    area.covered.contains(&piece.coord),
                    "{piece:?} is eliminated but outside the area it is eliminated in"
                );
            }
            assert!(area.covered.len() > eliminated.len());
        }
    }

    /// The options list carries one intent per target, so a client choosing an
    /// area meets the same one several times: it must come out identical each
    /// time, and distinct from the other direction's.
    #[test]
    fn every_intent_naming_one_wave_yields_the_same_area_and_each_direction_its_own() {
        let client = two_way_wave_position();
        let area_of = |target: Coord| {
            let option = options_of(&client, ActionKind::Wave)
                .into_iter()
                .find(|o| o.target == Some(target))
                .expect("a wave option for that target");
            client.ability_area(option.action).unwrap()
        };

        let east = area_of(Coord::new(4, 1));
        assert_eq!(east, area_of(Coord::new(3, -1)));
        let west = area_of(Coord::new(-3, 1));
        assert_ne!(east, west);
        assert!(
            east.covered.iter().all(|c| !west.covered.contains(c)),
            "the two directions of one pair sweep different sides of it"
        );
    }

    #[test]
    fn a_saps_area_covers_the_segment_and_the_flanks_an_amplifier_adds() {
        let client = amplified_sap_position();
        let saps = options_of(&client, ActionKind::Sap);
        assert_eq!(saps.len(), 2, "one option per target");

        for option in &saps {
            let target = option.target.expect("an area option names a target");
            let area = client.ability_area(option.action).unwrap();
            assert_eq!(
                area.covered,
                engine_area_containing(&client, ActionKind::Sap, target)
            );
            // The Void's own square and an empty one belong to the area; the
            // Ambers that fire it do not.
            for covered in [Coord::new(0, 2), Coord::new(0, 4)] {
                assert!(
                    area.covered.contains(&covered),
                    "{covered} should be covered"
                );
            }
            for outside in [Coord::new(0, 1), Coord::new(0, 5)] {
                assert!(!area.covered.contains(&outside), "{outside} should not be");
            }
            // Amplified: the flank holding the second enemy is covered too.
            assert!(area.covered.contains(&Coord::new(1, 4)));
            for piece in client.preview_action(option.action).unwrap() {
                assert!(area.covered.contains(&piece.coord));
            }
        }
    }

    #[test]
    fn ability_area_rejects_an_intent_with_no_area_or_that_is_no_longer_available() {
        let client = two_way_wave_position();
        for no_area in [
            // A move has no area...
            ActionIntent::Move {
                from: Coord::new(0, 0),
                to: Coord::new(0, 1),
            },
            // ...nor does a setup placement.
            ActionIntent::SetupGem {
                kind: Kind::Ruby,
                coord: Coord::new(0, 0),
            },
            // A wave naming a pair that does not exist is stale, exactly as
            // `apply` and `preview_action` find it.
            ActionIntent::Wave {
                first: Coord::new(5, 5),
                second: Coord::new(5, 6),
                target: Coord::new(4, 1),
                amplified: false,
            },
            // A Sap where there is none.
            ActionIntent::Sap {
                first: Coord::new(0, 0),
                second: Coord::new(0, 4),
                target: Coord::new(0, 2),
                amplified: false,
            },
        ] {
            assert!(
                matches!(
                    client.ability_area(no_area),
                    Err(EngineError::InvalidAction { .. })
                ),
                "{no_area:?} must be rejected"
            );
        }

        // A real Fire is a real action, but not an area one.
        let fire_client = client_with(
            vec![
                (Coord::new(0, 0), Piece::new(Kind::Ruby, Side::Square)),
                (Coord::new(1, 0), Piece::new(Kind::Ruby, Side::Square)),
                (Coord::new(4, 0), Piece::new(Kind::Pearl, Side::Circle)),
            ],
            Side::Square,
        );
        let fire = options_of(&fire_client, ActionKind::Fire)
            .into_iter()
            .next()
            .expect("a fire option");
        assert!(matches!(
            fire_client.ability_area(fire.action),
            Err(EngineError::InvalidAction { .. })
        ));
    }

    #[test]
    fn asking_for_an_area_changes_nothing() {
        let client = two_way_wave_position();
        let before = client.snapshot();
        for option in options_of(&client, ActionKind::Wave) {
            client.ability_area(option.action).unwrap();
        }
        let after = client.snapshot();
        assert_eq!(before.position_hash(), after.position_hash());
        assert_eq!(before.history().len(), after.history().len());
    }

    // ---- PREQ-04: `resign` -----------------------------------------------

    #[test]
    fn resigning_ends_the_game_for_either_side_and_the_opponent_wins() {
        for resigning in [Side::Square, Side::Circle] {
            // Square is to move, so Circle resigning is out of turn.
            let mut client = move_attack_position();
            assert_eq!(client.view().current_side, Side::Square);
            let history_before = client.history();

            let result = client.resign(resigning).unwrap();

            assert!(
                result.message.contains("resigned"),
                "unexpected message: {}",
                result.message
            );
            assert_eq!(client.view().phase, GamePhase::GameOver);
            assert_eq!(
                client.snapshot().last_win(),
                Some(WinResult {
                    winner: resigning.opposite(),
                    method: WinMethod::Resignation
                })
            );
            // Nothing is on offer any more, and the record of play is as it was.
            assert_eq!(client.legal_actions(None).unwrap(), Vec::new());
            assert_eq!(client.history(), history_before);
        }
    }

    #[test]
    fn a_finished_game_rejects_further_actions_and_further_resignations() {
        let mut client = move_attack_position();
        let step = ActionIntent::Move {
            from: Coord::new(0, 0),
            to: Coord::new(0, 1),
        };
        client.resign(Side::Square).unwrap();

        assert!(matches!(
            client.apply(step),
            Err(EngineError::InvalidAction { .. })
        ));
        assert!(matches!(
            client.resign(Side::Circle),
            Err(EngineError::InvalidAction { .. })
        ));
        assert_eq!(
            client.snapshot().last_win().map(|w| w.winner),
            Some(Side::Circle),
            "the first resignation stands"
        );
    }

    #[test]
    fn resigning_during_setup_is_rejected_and_changes_nothing() {
        let mut client = DirectEngineClient::standard();
        assert_eq!(client.view().phase, GamePhase::Setup);

        assert!(matches!(
            client.resign(Side::Square),
            Err(EngineError::InvalidAction { .. })
        ));
        assert_eq!(client.view().phase, GamePhase::Setup);
        assert_eq!(client.snapshot().last_win(), None);
    }

    /// A resignation is undone the way every other change is: reload an
    /// earlier snapshot. The resigned state itself must also load, so a
    /// finished game can be handed around like any other.
    #[test]
    fn a_resignation_can_be_undone_by_reloading_a_snapshot_and_the_result_loads() {
        let mut client = move_attack_position();
        let before = client.snapshot();
        client.resign(Side::Square).unwrap();
        let resigned = client.snapshot();

        let mut elsewhere = DirectEngineClient::standard();
        elsewhere.load_state(resigned.clone()).unwrap();
        assert_eq!(elsewhere.snapshot().last_win(), resigned.last_win());
        assert_eq!(elsewhere.view().phase, GamePhase::GameOver);

        client.load_state(before).unwrap();
        assert_eq!(client.view().phase, GamePhase::Playing);
        assert!(!client.legal_actions(None).unwrap().is_empty());
        assert!(client
            .apply(ActionIntent::Move {
                from: Coord::new(0, 0),
                to: Coord::new(0, 1),
            })
            .is_ok());
    }

    /// Like previews, a backend that cannot supply an area or a resignation
    /// must say so: an empty area reads as "this ability covers nothing", and
    /// an `Ok` resignation would claim a game ended that did not.
    #[test]
    fn a_backend_without_areas_or_resignation_reports_unsupported_not_a_result() {
        let wave = ActionIntent::Wave {
            first: Coord::new(0, 0),
            second: Coord::new(1, 0),
            target: Coord::new(4, 1),
            amplified: false,
        };
        assert!(matches!(
            BareBackend.ability_area(wave),
            Err(EngineError::Backend { .. })
        ));
        assert!(matches!(
            BareBackend.resign(Side::Square),
            Err(EngineError::Backend { .. })
        ));
    }

    // ---- `apply_engine_action` -------------------------------------------

    /// The bot's way in: the same engine checks as an intent, the same result.
    #[test]
    fn an_engine_action_is_checked_and_applied_like_the_intent_that_names_it() {
        let from = Coord::new(0, 0);
        let to = Coord::new(0, 1);
        let mut by_intent = move_attack_position();
        by_intent.apply(ActionIntent::Move { from, to }).unwrap();

        let mut client = move_attack_position();
        let before = client.snapshot();
        // Nothing stands where this one moves from.
        let illegal = Action::Move {
            from: Coord::new(5, 5),
            to: Coord::new(5, 6),
        };
        assert!(matches!(
            client.apply_engine_action(illegal),
            Err(EngineError::InvalidAction { .. })
        ));
        assert_eq!(client.snapshot(), before);

        client
            .apply_engine_action(Action::Move { from, to })
            .unwrap();
        assert_eq!(client.snapshot(), by_intent.snapshot());
    }

    #[test]
    fn a_backend_without_engine_actions_reports_unsupported_not_success() {
        assert!(matches!(
            BareBackend.apply_engine_action(Action::EndTurn),
            Err(EngineError::Backend { .. })
        ));
    }

    // ---- SandboxPosition -------------------------------------------------

    /// A full, valid standard roster, built the same way
    /// `amalgam-engine`'s own `roster_mismatch` tests build one -- from
    /// `rules.pieces`/`rules.setup` directly, not a hardcoded piece list.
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
                    pieces.push((coords.next().unwrap(), Piece::new(kind, side)));
                }
            }
            for &(coord, kind) in &rules.setup.fixed_pieces[&side] {
                pieces.push((coord, Piece::new(kind, side)));
            }
        }
        pieces
    }

    #[test]
    fn a_fresh_sandbox_position_converts_to_an_empty_playing_state() {
        let rules = Rules::standard();
        let board = Board::standard();
        let state = SandboxPosition::new()
            .try_into_game_state(&rules, &board)
            .unwrap();
        assert_eq!(state.current_side(), Side::Square);
        assert_eq!(state.turn_number(), 1);
        assert!(state.pieces().is_empty());
    }

    #[test]
    fn editing_operations_all_carry_through_the_conversion() {
        let rules = Rules::standard();
        let board = Board::standard();
        let mut sandbox = SandboxPosition::new();
        sandbox.set_piece(Coord::new(0, 0), Piece::new(Kind::Ruby, Side::Square));
        let overwritten =
            sandbox.set_piece(Coord::new(0, 0), Piece::new(Kind::Pearl, Side::Circle));
        sandbox.set_piece(Coord::new(1, 1), Piece::new(Kind::Void, Side::Square));
        let removed = sandbox.remove_piece(Coord::new(1, 1));
        sandbox.set_current_side(Side::Circle);
        sandbox.set_turn_number(7);
        sandbox.push_history(HistoryEntry::SetupPlacement {
            side: Side::Square,
            kind: Kind::Ruby,
            coord: Coord::new(0, 0),
        });

        assert_eq!(overwritten, Some(Piece::new(Kind::Ruby, Side::Square)));
        assert_eq!(removed, Some(Piece::new(Kind::Void, Side::Square)));
        assert_eq!(sandbox.piece_at(Coord::new(1, 1)), None);
        assert_eq!(
            sandbox.pieces().collect::<Vec<_>>(),
            vec![(Coord::new(0, 0), Piece::new(Kind::Pearl, Side::Circle))]
        );

        let state = sandbox.try_into_game_state(&rules, &board).unwrap();
        assert_eq!(state.current_side(), Side::Circle);
        assert_eq!(state.turn_number(), 7);
        assert_eq!(
            state.piece_at(Coord::new(0, 0)).copied(),
            Some(Piece::new(Kind::Pearl, Side::Circle))
        );
        assert!(
            !amalgam_engine::format_history(&state).is_empty(),
            "the pushed history entry must reach the resulting GameState"
        );
    }

    #[test]
    fn clear_removes_every_piece_but_leaves_side_and_turn_alone() {
        let mut sandbox = SandboxPosition::new();
        sandbox.set_piece(Coord::new(0, 0), Piece::new(Kind::Ruby, Side::Square));
        sandbox.set_current_side(Side::Circle);
        sandbox.set_turn_number(3);

        sandbox.clear();

        assert_eq!(sandbox.pieces().collect::<Vec<_>>(), Vec::new());
        assert_eq!(sandbox.current_side(), Side::Circle);
        assert_eq!(sandbox.turn_number(), 3);
    }

    #[test]
    fn an_off_board_piece_is_reported_as_a_position_error() {
        let rules = Rules::standard();
        let board = Board::standard();
        let mut sandbox = SandboxPosition::new();
        let off_board = Coord::new(1000, 1000);
        assert!(
            !board.is_on_board(off_board),
            "premise: this coordinate is off board"
        );
        sandbox.set_piece(off_board, Piece::new(Kind::Ruby, Side::Square));

        assert_eq!(
            sandbox.try_into_game_state(&rules, &board),
            Err(SandboxError::Position(PositionError::OffBoard(off_board)))
        );
    }

    #[test]
    fn an_incomplete_roster_saves_as_a_scenario_but_cannot_start_hotseat() {
        let rules = Rules::standard();
        let board = Board::standard();
        let mut sandbox = SandboxPosition::new();
        // A three-piece endgame puzzle: structurally fine to save, but not
        // a startable game.
        sandbox.set_piece(Coord::new(0, 6), Piece::new(Kind::Amalgam, Side::Square));
        sandbox.set_piece(Coord::new(0, -6), Piece::new(Kind::Amalgam, Side::Circle));
        sandbox.set_piece(Coord::new(3, 0), Piece::new(Kind::Ruby, Side::Square));

        let saved = sandbox
            .clone()
            .try_into_game_state(&rules, &board)
            .expect("an incomplete but structurally coherent position must still be saveable");
        assert_eq!(saved.pieces().len(), 3);

        assert_eq!(
            sandbox.try_into_hotseat(&rules, &board),
            Err(SandboxError::Roster(RosterMismatch {
                side: Side::Circle,
                kind: Kind::Ruby,
                expected: rules.setup.count_per_gem_kind,
                actual: 0,
            }))
        );
    }

    #[test]
    fn the_full_standard_roster_can_start_hotseat() {
        let rules = Rules::standard();
        let board = Board::standard();
        let mut sandbox = SandboxPosition::new();
        for (coord, piece) in full_standard_roster(&rules) {
            sandbox.set_piece(coord, piece);
        }

        let state = sandbox.try_into_hotseat(&rules, &board).unwrap();
        assert_eq!(state.roster_mismatch(&rules), None);
    }
}
