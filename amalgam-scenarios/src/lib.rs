//! Human-editable, client-facing Amalgam scenario and saved-game documents.
//!
//! The engine remains unaware of JSON or filesystem paths. This crate translates
//! human-editable documents into the engine's generic position/history APIs.

use amalgam_engine::{
    apply_notation_records, format_history_since, Board, Coord, GameState, Phase, Piece, PieceKind,
    PositionError, Side, TurnStage,
};
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScenarioDocument {
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub current_side: SideName,
    #[serde(default)]
    pub square: ScenarioSide,
    #[serde(default)]
    pub circle: ScenarioSide,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ScenarioSide {
    /// Each key maps a piece kind to zero or more coordinates. Missing keys
    /// mean zero pieces; an explicit empty array is also accepted.
    #[serde(flatten)]
    pub pieces: std::collections::BTreeMap<String, Vec<[i32; 2]>>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SideName {
    Square,
    Circle,
}

impl SideName {
    pub fn as_engine_side(self) -> Side {
        match self {
            Self::Square => Side::Square,
            Self::Circle => Side::Circle,
        }
    }
}

#[derive(Debug)]
pub enum ScenarioError {
    Io(std::io::Error),
    Json(serde_json::Error),
    UnknownPieceKind {
        side: Side,
        kind: String,
    },
    /// Two different raw JSON keys for one side normalized to the same
    /// `PieceKind` (for example `"ruby"` and `"Ruby"`). Rejected outright
    /// rather than silently merged, since merging would let a document
    /// smuggle more pieces past a per-kind inventory limit than any
    /// single key appears to declare. `keys` carries every colliding raw
    /// key so the error can name them, rather than just the normalized
    /// kind they share.
    DuplicatePieceKind {
        side: Side,
        kind: PieceKind,
        keys: Vec<String>,
    },
    DuplicateCoordinate(Coord),
    RulePieceCount {
        side: Side,
        kind: PieceKind,
        count: usize,
        max: usize,
    },
    Position(PositionError),
    Replay(String),
    NotAtSavePoint {
        phase: Phase,
        turn_stage: TurnStage,
    },
    /// A `SavedGame` was replayed under a different `Rules` than it was
    /// created with. `GameState::position_hash` (and setup/turn legality
    /// generally) are only meaningful when scoped to a single ruleset, so
    /// replaying under the wrong one is rejected rather than silently
    /// producing a state that merely happens to parse.
    RulesMismatch {
        expected: String,
        found: String,
    },
    /// A `SavedGame` replayed cleanly (every record was individually
    /// legal) but the resulting position doesn't match the identity
    /// recorded when it was saved. This is what actually catches a
    /// tampered or corrupted history: swapping one legal turn's record
    /// for a different legal turn's record still replays without a
    /// `Replay` error, but changes the final position.
    IntegrityMismatch {
        expected: u64,
        found: u64,
    },
    /// The wildcard kind (Amalgam under standard rules) sits at a
    /// coordinate `rules.setup.fixed_pieces` doesn't list for it under
    /// this side. Checked separately from `RulePieceCount`, which only
    /// verifies *how many* of a fixed kind exist, not *where*: getting
    /// the count right but the position wrong would pass that check
    /// while still silently breaking `Rules::goal_coord` (which reads
    /// `fixed_pieces` directly, not wherever a scenario actually placed
    /// the piece). Deliberately not checked for every fixed-kind piece --
    /// see `validate_for_rules`'s own doc comment for why Void and
    /// Portal are exempt.
    FixedPieceMisplaced {
        side: Side,
        kind: PieceKind,
        coord: Coord,
    },
}

impl std::fmt::Display for ScenarioError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(err) => write!(f, "I/O error: {err}"),
            Self::Json(err) => write!(f, "JSON error: {err}"),
            Self::UnknownPieceKind { side, kind } => {
                write!(f, "unknown {side:?} piece kind {kind:?}")
            }
            Self::DuplicatePieceKind { side, kind, keys } => write!(
                f,
                "{side:?} spells {} {} different ways ({}) -- use a single consistent key",
                piece_kind_name(*kind),
                keys.len(),
                keys.join(", ")
            ),
            Self::DuplicateCoordinate(coord) => {
                write!(f, "duplicate coordinate in scenario: {coord}")
            }
            Self::RulePieceCount {
                side,
                kind,
                count,
                max,
            } => write!(
                f,
                "invalid {side:?} {kind:?} count under selected rules: {count} (maximum {max})"
            ),
            Self::Position(err) => write!(f, "invalid scenario position: {err:?}"),
            Self::Replay(err) => write!(f, "replay error: {err}"),
            Self::NotAtSavePoint { phase, turn_stage } => write!(
                f,
                "cannot save: game is not at the start of a turn (phase {phase:?}, turn stage {turn_stage:?})"
            ),
            Self::RulesMismatch { expected, found } => write!(
                f,
                "saved game was created under rules {expected:?}, not the current {found:?}"
            ),
            Self::IntegrityMismatch { expected, found } => write!(
                f,
                "replayed position (hash {found:016x}) does not match the recorded final position (hash {expected:016x})"
            ),
            Self::FixedPieceMisplaced { side, kind, coord } => write!(
                f,
                "{side:?} {kind:?} at {coord} is not one of this ruleset's fixed positions for it -- \
                 check Rules::standard()'s fixed_pieces (or whichever Rules this scenario targets)"
            ),
        }
    }
}

impl std::error::Error for ScenarioError {}

impl ScenarioDocument {
    pub fn from_json_str(input: &str) -> Result<Self, ScenarioError> {
        let doc: Self = serde_json::from_str(input).map_err(ScenarioError::Json)?;
        doc.validate()?;
        Ok(doc)
    }

    pub fn from_path(path: impl AsRef<Path>) -> Result<Self, ScenarioError> {
        let text = fs::read_to_string(path).map_err(ScenarioError::Io)?;
        Self::from_json_str(&text)
    }

    pub fn to_json_pretty(&self) -> Result<String, ScenarioError> {
        serde_json::to_string_pretty(self).map_err(ScenarioError::Json)
    }

    /// Structural validation: every piece-kind key parses, no two raw
    /// keys for one side normalize to the same `PieceKind` (so a document
    /// can't smuggle extra pieces past a later inventory check by
    /// spelling one kind two different ways -- see `parse_piece_kind`),
    /// and no coordinate repeats.
    pub fn validate(&self) -> Result<(), ScenarioError> {
        let mut occupied = std::collections::HashSet::new();
        for (side, scenario_side) in [(Side::Square, &self.square), (Side::Circle, &self.circle)] {
            // Group this side's raw keys by normalized PieceKind first,
            // rather than rejecting on the first collision seen. This
            // lets the error name every raw key that collided (see
            // `DuplicatePieceKind`), not just report that a collision
            // happened.
            let mut by_kind: std::collections::HashMap<PieceKind, Vec<&String>> =
                std::collections::HashMap::new();
            for kind_name in scenario_side.pieces.keys() {
                let kind =
                    parse_piece_kind(kind_name).ok_or_else(|| ScenarioError::UnknownPieceKind {
                        side,
                        kind: kind_name.clone(),
                    })?;
                by_kind.entry(kind).or_default().push(kind_name);
            }
            for (kind, keys) in &by_kind {
                if keys.len() > 1 {
                    return Err(ScenarioError::DuplicatePieceKind {
                        side,
                        kind: *kind,
                        keys: keys.iter().map(|s| s.to_string()).collect(),
                    });
                }
            }

            for coords in scenario_side.pieces.values() {
                for coord in coords {
                    let c = Coord::new(coord[0], coord[1]);
                    if !occupied.insert(c) {
                        return Err(ScenarioError::DuplicateCoordinate(c));
                    }
                }
            }
        }
        Ok(())
    }

    /// Validate inventory limits against the supplied rule set. This is
    /// intentionally separate from structural JSON validation so the same
    /// scenario format can be used with standard or alternate rules.
    ///
    /// Counts are aggregated by normalized `PieceKind` (not by raw JSON
    /// key) before comparing against `rules`. `validate()` above already
    /// rejects two raw keys for the same side that normalize to the same
    /// kind, so this aggregation is currently always over a single key --
    /// it stays in place as defense in depth so this check remains
    /// correct even if that structural rule ever loosens.
    ///
    /// Also checks, separately, that the wildcard kind (Amalgam under
    /// standard rules) sits at one of `rules.setup.fixed_pieces`'
    /// coordinates for its side -- see
    /// `ScenarioError::FixedPieceMisplaced`'s doc comment for why the
    /// count check above isn't enough on its own to catch this, and why
    /// only the wildcard kind gets this treatment: it's the only kind
    /// whose fixed position any gameplay logic (`Rules::goal_coord`)
    /// actually reads back out, rather than merely counting entries for.
    /// Void and Portal are exempt on purpose -- a synthetic test scenario
    /// is free to place either wherever the ability under test needs it
    /// (`swap.json` and this crate's own `goal_win.json` saved-game
    /// fixture both already do this deliberately), and nothing about
    /// their position is ever load-bearing once a scenario has placed
    /// them somewhere.
    pub fn validate_for_rules(&self, rules: &amalgam_engine::Rules) -> Result<(), ScenarioError> {
        self.validate()?;
        for (side, scenario_side) in [(Side::Square, &self.square), (Side::Circle, &self.circle)] {
            let mut counts: std::collections::HashMap<PieceKind, usize> =
                std::collections::HashMap::new();
            for (kind_name, coords) in &scenario_side.pieces {
                let kind = parse_piece_kind(kind_name).expect("validate() checked piece kind");
                *counts.entry(kind).or_insert(0) += coords.len();
            }
            for (kind, count) in counts {
                let max = if rules.pieces.gem_kinds.contains(&kind) {
                    rules.setup.count_per_gem_kind as usize
                } else {
                    rules
                        .setup
                        .fixed_pieces
                        .get(&side)
                        .map(|pieces| {
                            pieces
                                .iter()
                                .filter(|(_, fixed_kind)| *fixed_kind == kind)
                                .count()
                        })
                        .unwrap_or(0)
                };
                if count > max {
                    return Err(ScenarioError::RulePieceCount {
                        side,
                        kind,
                        count,
                        max,
                    });
                }
            }

            // Count-checking above can't catch the wildcard kind (Amalgam
            // under standard rules) sitting at the wrong coordinate (see
            // `FixedPieceMisplaced`'s own doc comment for why that
            // matters). Checked only for the wildcard kind, not every
            // fixed-kind piece: `Rules::goal_coord` is the only gameplay
            // logic that actually reads a `fixed_pieces` coordinate back
            // out rather than just counting entries -- and even
            // `Rules::validate` itself only singles out the wildcard
            // kind for this treatment (`WildcardCountWrong`), never Void
            // or Portal. Those two are structurally fixed in the sense of
            // "not flexibly placed during setup", but nothing about their
            // *position* is ever load-bearing once a scenario has already
            // placed them somewhere -- a synthetic test scenario is free
            // to put a Portal or Void wherever the ability under test
            // needs it (`swap.json` and this crate's own `goal_win.json`
            // saved-game fixture both do exactly this deliberately), and
            // checking their position here would reject that intentional,
            // pre-existing pattern instead of catching a real problem.
            let fixed_for_side = rules
                .setup
                .fixed_pieces
                .get(&side)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            for (kind_name, coords) in &scenario_side.pieces {
                let kind = parse_piece_kind(kind_name).expect("validate() checked piece kind");
                if kind != rules.pieces.wildcard_kind {
                    continue;
                }
                for [x, y] in coords {
                    let coord = Coord::new(*x, *y);
                    let at_a_fixed_position =
                        fixed_for_side.iter().any(|(fixed_coord, fixed_kind)| {
                            *fixed_coord == coord && *fixed_kind == kind
                        });
                    if !at_a_fixed_position {
                        return Err(ScenarioError::FixedPieceMisplaced { side, kind, coord });
                    }
                }
            }
        }
        Ok(())
    }

    pub fn to_game_state(&self, board: &Board) -> Result<GameState, ScenarioError> {
        self.validate()?;
        self.build_game_state(board)
    }

    pub fn to_game_state_with_rules(
        &self,
        board: &Board,
        rules: &amalgam_engine::Rules,
    ) -> Result<GameState, ScenarioError> {
        self.validate_for_rules(rules)?;
        self.build_game_state(board)
    }

    fn build_game_state(&self, board: &Board) -> Result<GameState, ScenarioError> {
        let mut pieces = Vec::new();
        add_side_pieces(&mut pieces, Side::Square, &self.square)?;
        add_side_pieces(&mut pieces, Side::Circle, &self.circle)?;
        GameState::from_position(board, pieces, self.current_side.as_engine_side())
            .map_err(ScenarioError::Position)
    }
}

fn parse_piece_kind(name: &str) -> Option<PieceKind> {
    match name.trim().to_ascii_lowercase().as_str() {
        "amalgam" => Some(PieceKind::Amalgam),
        "void" => Some(PieceKind::Void),
        "portal" => Some(PieceKind::Portal),
        "ruby" => Some(PieceKind::Ruby),
        "pearl" => Some(PieceKind::Pearl),
        "amber" => Some(PieceKind::Amber),
        "jade" => Some(PieceKind::Jade),
        _ => None,
    }
}

fn piece_kind_name(kind: PieceKind) -> &'static str {
    match kind {
        PieceKind::Amalgam => "amalgam",
        PieceKind::Void => "void",
        PieceKind::Portal => "portal",
        PieceKind::Ruby => "ruby",
        PieceKind::Pearl => "pearl",
        PieceKind::Amber => "amber",
        PieceKind::Jade => "jade",
    }
}

fn add_side_pieces(
    pieces: &mut Vec<(Coord, Piece)>,
    side: Side,
    scenario: &ScenarioSide,
) -> Result<(), ScenarioError> {
    for (kind_name, coords) in &scenario.pieces {
        let kind = parse_piece_kind(kind_name).ok_or_else(|| ScenarioError::UnknownPieceKind {
            side,
            kind: kind_name.clone(),
        })?;
        for coord in coords {
            pieces.push((Coord::new(coord[0], coord[1]), Piece::new(kind, side)));
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedGame {
    pub version: u32,
    /// `Rules::id` this game was created under. Checked against the
    /// current rules before replaying (see `to_game_state`) so a save
    /// from one ruleset can't be silently misinterpreted under another.
    pub rules_id: String,
    pub initial: ScenarioDocument,
    #[serde(default)]
    pub history: Vec<String>,
    /// `GameState::position_hash()` of the exact position this game was
    /// saved from. `to_game_state` recomputes this after replaying
    /// `history` and rejects a mismatch -- see "State identity and
    /// replay" in AGENTS.md. Without this, a valid turn record could be
    /// swapped for a different valid turn record (or the history
    /// truncated or extended) and the file would still load without
    /// error, just at a different, silently wrong, position.
    pub final_position_hash: u64,
}

impl SavedGame {
    pub const CURRENT_VERSION: u32 = 2;

    /// Build a `SavedGame` from the exact final state it needs to
    /// reproduce. This is the only constructor, and it is checked in the
    /// sense that matters most: `rules_id` and `final_position_hash` are
    /// captured directly from `rules`/`final_state`, so a `SavedGame`
    /// can never claim a final identity that doesn't match the state it
    /// was actually built from. It does *not* independently verify that
    /// `history` replays from `initial` to `final_state` (that would mean
    /// doing the replay twice, once here and once on load) -- callers
    /// are expected to pass the same `rules`/`board` they used to reach
    /// `final_state` in the first place. `to_game_state` is what proves
    /// the saved file is actually self-consistent, on load.
    pub fn new(
        initial: ScenarioDocument,
        history: Vec<String>,
        rules: &amalgam_engine::Rules,
        final_state: &GameState,
    ) -> Self {
        Self {
            version: Self::CURRENT_VERSION,
            rules_id: rules.id.to_owned(),
            initial,
            history,
            final_position_hash: final_state.position_hash(),
        }
    }

    pub fn from_json_str(input: &str) -> Result<Self, ScenarioError> {
        let game: Self = serde_json::from_str(input).map_err(ScenarioError::Json)?;
        if game.version != Self::CURRENT_VERSION {
            return Err(ScenarioError::Replay(format!(
                "unsupported saved-game version {}",
                game.version
            )));
        }
        game.initial.validate()?;
        Ok(game)
    }

    pub fn from_path(path: impl AsRef<Path>) -> Result<Self, ScenarioError> {
        let text = fs::read_to_string(path).map_err(ScenarioError::Io)?;
        Self::from_json_str(&text)
    }

    pub fn to_json_pretty(&self) -> Result<String, ScenarioError> {
        serde_json::to_string_pretty(self).map_err(ScenarioError::Json)
    }

    /// Replay the full saved history and return the resulting state.
    /// Checked against both halves of this save's recorded identity:
    /// `rules.id` must match `rules_id`, and the replayed position's hash
    /// must match `final_position_hash`. Either mismatch is a hard error
    /// rather than a best-effort partial load.
    pub fn to_game_state(
        &self,
        board: &Board,
        rules: &amalgam_engine::Rules,
    ) -> Result<GameState, ScenarioError> {
        if self.version != Self::CURRENT_VERSION {
            return Err(ScenarioError::Replay(format!(
                "unsupported saved-game version {}",
                self.version
            )));
        }
        if rules.id != self.rules_id {
            return Err(ScenarioError::RulesMismatch {
                expected: self.rules_id.clone(),
                found: rules.id.to_owned(),
            });
        }
        let mut state = self.initial.to_game_state_with_rules(board, rules)?;
        let records = self.history.iter().map(String::as_str).collect::<Vec<_>>();
        apply_notation_records(&mut state, rules, board, &records)
            .map_err(|err| ScenarioError::Replay(format!("{err:?}")))?;
        let found = state.position_hash();
        if found != self.final_position_hash {
            return Err(ScenarioError::IntegrityMismatch {
                expected: self.final_position_hash,
                found,
            });
        }
        Ok(state)
    }

    /// Reconstruct the position after at most `record_count` canonical
    /// turn records. Unlike `to_game_state`, this does not (and cannot)
    /// check `final_position_hash`, since it deliberately stops short of
    /// the end for `record_count < history.len()`; `rules_id` is still
    /// checked.
    pub fn to_game_state_at(
        &self,
        board: &Board,
        rules: &amalgam_engine::Rules,
        record_count: usize,
    ) -> Result<GameState, ScenarioError> {
        if self.version != Self::CURRENT_VERSION {
            return Err(ScenarioError::Replay(format!(
                "unsupported saved-game version {}",
                self.version
            )));
        }
        if rules.id != self.rules_id {
            return Err(ScenarioError::RulesMismatch {
                expected: self.rules_id.clone(),
                found: rules.id.to_owned(),
            });
        }
        let mut state = self.initial.to_game_state_with_rules(board, rules)?;
        let records = self
            .history
            .iter()
            .take(record_count)
            .map(String::as_str)
            .collect::<Vec<_>>();
        apply_notation_records(&mut state, rules, board, &records)
            .map_err(|err| ScenarioError::Replay(format!("{err:?}")))?;
        Ok(state)
    }
}

pub fn builtin_names() -> Vec<&'static str> {
    vec![
        "standard",
        "fire_basic",
        "fire_portal",
        "launch",
        "sap",
        "swap",
        "wave",
        // Tactical positions with a known best action, for the search's
        // regression tests (`amalgam-ai/tests/tactics.rs`, which says what is
        // true of each and why).
        "tactic_goal_step",
        "tactic_fire_win",
        "tactic_launch_chain",
        "tactic_forced_defense",
        "tactic_poisoned_capture",
        "tactic_goal_progress",
        "tactic_swap_capture",
    ]
}

pub fn load_named(name: &str) -> Result<ScenarioDocument, ScenarioError> {
    let normalized = name.trim().trim_end_matches(".json");
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("scenarios")
        .join(format!("{normalized}.json"));
    ScenarioDocument::from_path(path)
}

/// Complete-game regression fixtures committed under `saved_games/`. See
/// `examples/gen_fixtures.rs` for how each was produced (driving the real
/// engine, not hand-typed); `tests/regression_fixtures.rs` exercises them
/// as committed files, not just as in-memory round trips.
pub fn builtin_saved_game_names() -> Vec<&'static str> {
    vec!["goal_win", "elimination_win", "midgame_save"]
}

/// Mirrors `load_named`, one persistence format up: loads a committed
/// `SavedGame` fixture by name instead of a `ScenarioDocument`.
pub fn load_saved_game_named(name: &str) -> Result<SavedGame, ScenarioError> {
    let normalized = name.trim().trim_end_matches(".json");
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("saved_games")
        .join(format!("{normalized}.json"));
    SavedGame::from_path(path)
}

/// Write `contents` to `path` without ever leaving a half-written file at
/// `path` itself: write to a temp file in the same directory first, then
/// rename it into place. A rename within one directory is atomic on the
/// filesystems this project targets, so a reader can only ever see the
/// old complete file or the new complete file, never a partial one --
/// unlike a direct `fs::write`, which truncates `path` before writing and
/// leaves a corrupt, half-written file behind if the process is
/// interrupted or the write fails partway through.
///
/// Known limit: the temp file's name embeds the process id, so two
/// *processes* writing the same path cannot collide on it, but two
/// threads in one process writing the same path could (same id, same
/// temp name). No caller does that today. Revisit it if a multi-threaded
/// caller (a server loop, parallel self-play sharing an output path)
/// ever needs to.
fn write_atomically(path: &Path, contents: &str) -> Result<(), ScenarioError> {
    let dir = path.parent().filter(|p| !p.as_os_str().is_empty());
    let dir = dir.unwrap_or_else(|| Path::new("."));
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "saved".to_owned());
    let tmp_path = dir.join(format!(".{file_name}.tmp-{}", std::process::id()));

    fs::write(&tmp_path, contents).map_err(ScenarioError::Io)?;
    fs::rename(&tmp_path, path).map_err(|err| {
        let _ = fs::remove_file(&tmp_path);
        ScenarioError::Io(err)
    })
}

pub fn write_to_path(doc: &ScenarioDocument, path: &Path) -> Result<(), ScenarioError> {
    write_atomically(path, &doc.to_json_pretty()?)
}

pub fn write_game_to_path(game: &SavedGame, path: &Path) -> Result<(), ScenarioError> {
    write_atomically(path, &game.to_json_pretty()?)
}

pub fn from_game_state(
    state: &GameState,
    name: impl Into<String>,
    description: impl Into<String>,
) -> ScenarioDocument {
    let mut square: std::collections::BTreeMap<String, Vec<[i32; 2]>> =
        std::collections::BTreeMap::new();
    let mut circle: std::collections::BTreeMap<String, Vec<[i32; 2]>> =
        std::collections::BTreeMap::new();
    for (&coord, piece) in state.pieces() {
        let target = if piece.side == Side::Square {
            &mut square
        } else {
            &mut circle
        };
        target
            .entry(piece_kind_name(piece.kind).to_owned())
            .or_default()
            .push([coord.x, coord.y]);
    }
    for map in [&mut square, &mut circle] {
        for coords in map.values_mut() {
            coords.sort_unstable_by_key(|c| (c[1], c[0]));
        }
    }
    ScenarioDocument {
        name: name.into(),
        description: description.into(),
        current_side: match state.current_side() {
            Side::Square => SideName::Square,
            Side::Circle => SideName::Circle,
        },
        square: ScenarioSide { pieces: square },
        circle: ScenarioSide { pieces: circle },
    }
}

/// A game can only be saved -- as a plain scenario or as a replayable
/// saved game -- at a genuine decision point: `phase == Playing` and
/// `turn_stage == Start`. Anywhere else (mid-setup, mid-turn with a
/// pending follow-up ability, or after the game has ended) would either
/// lose information silently on reload or resurrect a finished game as an
/// ordinary in-progress position. Both `save`-style commands in a client
/// should call this rather than re-deriving the same check by hand.
pub fn require_save_point(state: &GameState) -> Result<(), ScenarioError> {
    if state.phase() != Phase::Playing || state.turn().stage != TurnStage::Start {
        return Err(ScenarioError::NotAtSavePoint {
            phase: state.phase(),
            turn_stage: state.turn().stage,
        });
    }
    Ok(())
}

/// Build a `SavedGame` from a live position.
///
/// See `require_save_point` for exactly when this is allowed to succeed.
pub fn saved_game_from_state(
    state: &GameState,
    rules: &amalgam_engine::Rules,
    initial: ScenarioDocument,
    history_start: usize,
) -> Result<SavedGame, ScenarioError> {
    require_save_point(state)?;
    Ok(SavedGame::new(
        initial,
        format_history_since(state, history_start),
        rules,
        state,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use amalgam_engine::{Board, PieceKind, Rules, Side};
    use std::collections::BTreeMap;

    #[test]
    fn standard_builtin_loads_to_a_playable_position() {
        let doc = load_named("standard").unwrap();
        let rules = Rules::standard();
        let state = doc
            .to_game_state_with_rules(&Board::standard(), &rules)
            .unwrap();
        assert_eq!(state.phase(), amalgam_engine::Phase::Playing);
        assert_eq!(state.current_side(), Side::Square);
        assert_eq!(state.pieces().len(), 24);

        // Checks composition (how many of each kind), not a specific
        // coordinate, so this keeps testing "standard loads to a
        // complete, correctly-typed position" no matter how its layout
        // is edited later (it is a placeholder due to be replaced; see
        // "Testing requirements" in AGENTS.md) -- a hardcoded "Ruby is
        // at (4,-8)" assertion would silently start testing last week's
        // layout instead of this week's the moment that changed.
        let count_of = |kind: PieceKind| state.pieces().values().filter(|p| p.kind == kind).count();
        assert_eq!(count_of(PieceKind::Ruby), 4);
        assert_eq!(count_of(PieceKind::Pearl), 4);
        assert_eq!(count_of(PieceKind::Amber), 4);
        assert_eq!(count_of(PieceKind::Jade), 4);
        assert_eq!(count_of(PieceKind::Amalgam), 2);
        assert_eq!(count_of(PieceKind::Void), 2);
        assert_eq!(count_of(PieceKind::Portal), 4);
    }

    #[test]
    fn every_builtin_scenario_name_has_a_loadable_backing_file() {
        // `builtin_names()` is a hand-maintained list, not a directory
        // scan (see its own definition) -- exactly the kind of two things
        // that can silently drift apart the moment a scenario file gets
        // renamed or removed without updating the list to match, or vice
        // versa. Guards the same gap `builtin_saved_game_names_all_have_a_
        // backing_file` (in tests/regression_fixtures.rs) guards for saved
        // games, just one persistence format down -- added here rather
        // than left as a hazard for whoever starts hand-authoring a
        // replacement scenario set next, since this is exactly the moment
        // that list is about to see real churn for the first time.
        for name in builtin_names() {
            load_named(name).unwrap_or_else(|err| {
                panic!("{name} is listed in builtin_names but failed to load: {err}")
            });
        }
    }

    #[test]
    fn omitted_and_empty_piece_entries_both_mean_zero() {
        let doc = ScenarioDocument::from_json_str(
            r#"{
            "name":"empty", "current_side":"circle",
            "square":{"ruby":[]}, "circle":{}
        }"#,
        )
        .unwrap();
        let state = doc.to_game_state(&Board::standard()).unwrap();
        assert!(state.pieces().is_empty());
        assert_eq!(state.current_side(), Side::Circle);
    }

    #[test]
    fn arbitrary_piece_counts_are_supported_structurally() {
        let doc = ScenarioDocument::from_json_str(
            r#"{
            "name":"many-pearls", "current_side":"square",
            "square":{"pearl":[[0,0],[1,0],[2,0],[3,0],[4,0]]}, "circle":{}
        }"#,
        )
        .unwrap();
        let state = doc.to_game_state(&Board::standard()).unwrap();
        assert_eq!(state.pieces().len(), 5);
        assert_eq!(
            state.piece_at(Coord::new(4, 0)).unwrap().kind,
            PieceKind::Pearl
        );
    }

    #[test]
    fn alternate_rules_can_accept_more_gems_without_changing_the_format() {
        let doc = ScenarioDocument::from_json_str(
            r#"{
            "name":"many-pearls", "current_side":"square",
            "square":{"pearl":[[0,0],[1,0],[2,0],[3,0],[4,0]]}, "circle":{}
        }"#,
        )
        .unwrap();
        let mut rules = Rules::standard();
        rules.setup.count_per_gem_kind = 5;
        let state = doc
            .to_game_state_with_rules(&Board::standard(), &rules)
            .unwrap();
        assert_eq!(state.pieces().len(), 5);
    }

    #[test]
    fn standard_rules_can_reject_an_extra_gem_without_changing_the_format() {
        let doc = ScenarioDocument::from_json_str(
            r#"{
            "name":"too-many-pearls", "current_side":"square",
            "square":{"pearl":[[0,0],[1,0],[2,0]]}, "circle":{}
        }"#,
        )
        .unwrap();
        let err = doc.validate_for_rules(&Rules::standard()).unwrap_err();
        assert!(matches!(
            err,
            ScenarioError::RulePieceCount {
                kind: PieceKind::Pearl,
                ..
            }
        ));
    }

    #[test]
    fn malformed_coordinate_shape_is_rejected() {
        let err = ScenarioDocument::from_json_str(
            r#"{
            "name":"bad", "current_side":"square",
            "square":{"ruby":[[0,0,1]]}, "circle":{}
        }"#,
        )
        .unwrap_err();
        assert!(matches!(err, ScenarioError::Json(_)));
    }

    #[test]
    fn duplicate_coordinates_are_rejected() {
        let err = ScenarioDocument::from_json_str(
            r#"{
            "name":"bad", "current_side":"square",
            "square":{"ruby":[[0,0]], "pearl":[[0,0]]}, "circle":{}
        }"#,
        )
        .unwrap_err();
        assert!(matches!(
            err,
            ScenarioError::DuplicateCoordinate(Coord { .. })
        ));
    }

    #[test]
    fn unknown_piece_kind_is_rejected() {
        let err = ScenarioDocument::from_json_str(
            r#"{
            "name":"bad", "current_side":"square",
            "square":{"crystal":[[0,0]]}, "circle":{}
        }"#,
        )
        .unwrap_err();
        assert!(matches!(err, ScenarioError::UnknownPieceKind { .. }));
    }

    #[test]
    fn scenario_round_trip_preserves_position() {
        let doc = load_named("fire_portal").unwrap();
        let state = doc.to_game_state(&Board::standard()).unwrap();
        let saved = from_game_state(&state, "saved", "");
        let restored = saved.to_game_state(&Board::standard()).unwrap();
        assert_eq!(restored.pieces(), state.pieces());
        assert_eq!(restored.current_side(), state.current_side());
    }

    #[test]
    fn serialized_scenario_omits_zero_count_piece_kinds() {
        let doc = load_named("swap").unwrap();
        let json = doc.to_json_pretty().unwrap();
        assert!(json.contains("\"portal\""));
        assert!(!json.contains("\"pearl\""));
    }

    #[test]
    fn saved_game_round_trips_after_actions() {
        let rules = Rules::standard();
        let board = Board::standard();
        // A custom position rather than the shipped `fire_basic`
        // scenario: that one has a single Circle piece, so firing at it
        // ends the game by elimination, which is exactly the state
        // `saved_game_from_state` must now refuse to save (see the
        // dedicated test below). This scenario keeps a second, unrelated
        // Circle piece alive so the save-point invariant still holds
        // after the shot.
        let initial = ScenarioDocument::from_json_str(
            r#"{
            "name": "fire-survivable", "current_side": "square",
            "square": {"ruby": [[0, 0], [1, 0]]},
            "circle": {"pearl": [[3, 0], [0, 3]]}
        }"#,
        )
        .unwrap();
        let mut state = initial.to_game_state_with_rules(&board, &rules).unwrap();
        let record = "1S:#F(0,0)(1,0)!pG(3,0)";
        amalgam_engine::apply_notation_record(&mut state, &rules, &board, record).unwrap();
        assert_eq!(
            state.phase(),
            Phase::Playing,
            "the shot should not have ended the game"
        );

        let game = saved_game_from_state(&state, &rules, initial, 0).unwrap();
        let restored = game.to_game_state(&board, &rules).unwrap();
        assert_eq!(restored.pieces(), state.pieces());
        assert_eq!(restored.current_side(), state.current_side());
        assert_eq!(restored.turn_number(), state.turn_number());
    }

    #[test]
    fn saved_game_from_state_rejects_a_finished_game() {
        // `fire_basic` has exactly one Circle piece, so this shot both
        // wins and ends the game. Saving it as an ordinary scenario would
        // silently discard that fact -- `to_game_state` would happily
        // reload it as phase `Playing` with a side to move, as if the
        // game were still going.
        let rules = Rules::standard();
        let board = Board::standard();
        let initial = load_named("fire_basic").unwrap();
        let mut state = initial.to_game_state_with_rules(&board, &rules).unwrap();
        let record = "1S:#F(0,0)(1,0)!pG(3,0)";
        amalgam_engine::apply_notation_record(&mut state, &rules, &board, record).unwrap();
        assert_eq!(
            state.phase(),
            Phase::GameOver,
            "this scenario is designed to end in one shot"
        );

        let err = saved_game_from_state(&state, &rules, initial, 0).unwrap_err();
        assert!(matches!(
            err,
            ScenarioError::NotAtSavePoint {
                phase: Phase::GameOver,
                ..
            }
        ));
    }

    /// Regression test for C-03: a document that spells one piece kind
    /// two different ways for one side used to pass `validate_for_rules`
    /// (each raw key individually stayed within the per-kind limit) while
    /// the normalized piece count silently exceeded it once built.
    #[test]
    fn duplicate_case_insensitive_piece_kind_is_rejected() {
        let mut square = ScenarioSide {
            pieces: std::collections::BTreeMap::new(),
        };
        square
            .pieces
            .insert("ruby".to_owned(), vec![[0, 0], [1, 0]]);
        square
            .pieces
            .insert("Ruby".to_owned(), vec![[2, 0], [3, 0]]);
        let doc = ScenarioDocument {
            name: "dup-case".to_owned(),
            description: String::new(),
            current_side: SideName::Square,
            square,
            circle: ScenarioSide {
                pieces: std::collections::BTreeMap::new(),
            },
        };

        let err = doc.validate().unwrap_err();
        match err {
            ScenarioError::DuplicatePieceKind { side, kind, keys } => {
                assert_eq!(side, Side::Square);
                assert_eq!(kind, PieceKind::Ruby);
                assert_eq!(keys.len(), 2, "expected both colliding raw keys: {keys:?}");
                assert!(keys.contains(&"ruby".to_owned()));
                assert!(keys.contains(&"Ruby".to_owned()));
            }
            other => panic!("expected DuplicatePieceKind, got {other:?}"),
        }
        // validate_for_rules calls validate() first, so it's rejected
        // the same way; this also confirms the aggregation fix would
        // independently catch it if the structural check ever loosened.
        assert!(doc.validate_for_rules(&Rules::standard()).is_err());
    }

    /// A wildcard piece (Amalgam) away from the coordinate its side's
    /// `fixed_pieces` entry names is rejected, not quietly accepted.
    #[test]
    fn to_game_state_rejects_a_misplaced_wildcard_piece() {
        // Amalgam (the wildcard kind) at a coordinate that isn't one of
        // Square's `fixed_pieces` entries -- (0, -6) is Square's actual
        // fixed Amalgam position under `Rules::standard()`; this uses a
        // different one on purpose. Confirms `FixedPieceMisplaced` is
        // actually reachable, not just that nothing regressed -- the
        // fixture-scan tests above only prove existing fixtures don't
        // trip this, not that the check does anything at all.
        let mut pieces = BTreeMap::new();
        pieces.insert("amalgam".to_owned(), vec![[1, -6]]);
        let doc = ScenarioDocument {
            name: "misplaced_wildcard".to_owned(),
            description: String::new(),
            current_side: SideName::Square,
            square: ScenarioSide { pieces },
            circle: ScenarioSide::default(),
        };

        let err = doc
            .to_game_state_with_rules(&Board::standard(), &Rules::standard())
            .unwrap_err();
        assert!(matches!(
            err,
            ScenarioError::FixedPieceMisplaced {
                side: Side::Square,
                kind: PieceKind::Amalgam,
                coord: Coord { x: 1, y: -6 },
            }
        ));
    }

    #[test]
    fn to_game_state_accepts_a_void_or_portal_away_from_their_fixed_position() {
        // The exact negative-space check for the test above: Void and
        // Portal are deliberately exempt from the position check (see
        // `validate_for_rules`'s doc comment), so placing either away
        // from their own `fixed_pieces` coordinate must still validate
        // cleanly -- this is the existing, intentional pattern
        // `swap.json` and `goal_win.json` both already rely on, pinned
        // down directly rather than only via those fixtures happening to
        // keep passing.
        let mut pieces = BTreeMap::new();
        pieces.insert("void".to_owned(), vec![[2, -6]]); // not Square's fixed (0, -12)
        pieces.insert("portal".to_owned(), vec![[3, -6]]); // not either Square fixed portal
        let doc = ScenarioDocument {
            name: "relocated_void_and_portal".to_owned(),
            description: String::new(),
            current_side: SideName::Square,
            square: ScenarioSide { pieces },
            circle: ScenarioSide::default(),
        };

        doc.to_game_state_with_rules(&Board::standard(), &Rules::standard())
            .expect("Void and Portal should be free to sit anywhere legal");
    }

    /// Regression test for C-04: replaying a `SavedGame` under a
    /// different ruleset than it was created with is rejected outright
    /// rather than producing a state that merely happens to parse.
    #[test]
    fn to_game_state_rejects_a_rules_mismatch() {
        let rules = Rules::standard();
        let board = Board::standard();
        let initial = load_named("standard").unwrap();
        let state = initial.to_game_state_with_rules(&board, &rules).unwrap();
        let game = SavedGame::new(initial, Vec::new(), &rules, &state);

        let mut other_rules = Rules::standard();
        other_rules.id = "not-standard";

        let err = game.to_game_state(&board, &other_rules).unwrap_err();
        assert!(matches!(err, ScenarioError::RulesMismatch { .. }));
    }

    /// Regression test for REDTEAM2-002: a `SavedGame` with an unsupported
    /// `version` is rejected by `to_game_state` itself, not only by
    /// `from_json_str`'s gate -- closing the bypass a caller hits by
    /// constructing a `SavedGame` some other way (`serde_json::from_str`
    /// directly is a completely ordinary thing to do with a public,
    /// `Deserialize`-deriving type, and every field here is `pub`).
    #[test]
    fn to_game_state_rejects_an_unsupported_version() {
        let rules = Rules::standard();
        let board = Board::standard();
        let initial = load_named("standard").unwrap();
        let state = initial.to_game_state_with_rules(&board, &rules).unwrap();
        let mut game = SavedGame::new(initial, Vec::new(), &rules, &state);

        game.version = 9999;

        let err = game.to_game_state(&board, &rules).unwrap_err();
        assert!(matches!(err, ScenarioError::Replay(_)));
    }

    /// Regression test for REDTEAM2-002: same bypass, `to_game_state_at`'s
    /// own copy of the check.
    #[test]
    fn to_game_state_at_rejects_an_unsupported_version() {
        let rules = Rules::standard();
        let board = Board::standard();
        let initial = load_named("standard").unwrap();
        let state = initial.to_game_state_with_rules(&board, &rules).unwrap();
        let mut game = SavedGame::new(initial, Vec::new(), &rules, &state);

        game.version = 9999;

        let err = game.to_game_state_at(&board, &rules, 0).unwrap_err();
        assert!(matches!(err, ScenarioError::Replay(_)));
    }

    /// Regression test for C-04: if `history` is replaced with a
    /// different (individually legal) history, or the file is otherwise
    /// tampered with, the recorded `final_position_hash` no longer
    /// matches what replay actually produces, and loading fails instead
    /// of silently returning the wrong position.
    #[test]
    fn to_game_state_rejects_a_tampered_final_hash() {
        let rules = Rules::standard();
        let board = Board::standard();
        let initial = load_named("standard").unwrap();
        let state = initial.to_game_state_with_rules(&board, &rules).unwrap();
        let mut game = SavedGame::new(initial, Vec::new(), &rules, &state);

        game.final_position_hash ^= 1;

        let err = game.to_game_state(&board, &rules).unwrap_err();
        assert!(matches!(err, ScenarioError::IntegrityMismatch { .. }));
    }

    /// Regression test for C-18: a successful save leaves exactly the
    /// target file behind, with no leftover temp file from the
    /// write-then-rename sequence.
    #[test]
    fn write_to_path_leaves_no_temp_file_behind() {
        let dir = std::env::temp_dir().join(format!(
            "amalgam-scenarios-test-{}-{:?}",
            std::process::id(),
            std::time::Instant::now()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("scenario.json");

        let doc = load_named("standard").unwrap();
        write_to_path(&doc, &path).unwrap();

        let entries: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(
            entries,
            vec![std::ffi::OsString::from("scenario.json")],
            "no temp file should be left behind after a successful write"
        );

        let reloaded = ScenarioDocument::from_path(&path).unwrap();
        assert_eq!(reloaded.name, doc.name);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
