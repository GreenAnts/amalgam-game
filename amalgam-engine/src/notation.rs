//! Canonical Amalgam notation parsing and serialization.
//!
//! Grammar (matching the web `MatchHistoryTracker`):
//!
//! ```text
//! setup = "0" side ":" (" " gem_code coord)+
//! turn  = number side ":" primary? elimination? ability*
//! primary = piece_code coord "~" coord
//!         | "P" coord "@" piece_code coord
//! elimination = "!" (piece_code coord)+
//! ability = "#F" ["+"] coord coord elimination?
//!         | "#W" ["+"] coord coord elimination?
//!         | "#S" ["+"] coord coord elimination?
//!         | "#L" ["+"] piece_code coord "~" coord elimination?
//! coord = "(" signed_integer "," signed_integer ")"
//! ```
//!
//! The Fire/Wave record contains two anchors but no direction. The recorded
//! elimination list is therefore used to select exactly one legal option.
//! Launch similarly omits its pair; its encoded `from`, `to`, and amplification
//! must select exactly one currently legal option. Setup notation is grouped by
//! side in the reference, while the authoritative engine setup API alternates
//! sides; `apply_notation_records` is the history-level bridge that replays the
//! grouped setup records through `setup::place_gem` in authoritative order.

use crate::abilities::fire::FireOption;
use crate::abilities::launch::LaunchOption;
use crate::abilities::sap::SapOption;
use crate::abilities::swap::SwapOption;
use crate::abilities::wave::WaveOption;
use crate::board::Board;
use crate::coord::Coord;
use crate::history::{HistoryAction, HistoryEntry};
use crate::piece::{Piece, PieceKind, Side};
use crate::rules::Rules;
use crate::setup::{place_gem, SetupError};
use crate::state::{GameState, Phase};
use crate::turn::{
    apply_action, available_fires, available_launches, available_saps, available_swaps,
    available_waves, Action, ActionOutcome, TurnError,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotationError {
    Syntax(String),
    SideOrTurnMismatch,
    EmptyTurn,
    NoMatchingOption,
    AmbiguousOption,
    MissingRequiredEliminations,
    EliminationMismatch,
    PieceMismatch,
    UnsupportedSetupRecord,
    SetupRecordsMissingSide(Side),
    SetupRecordsHaveDuplicateSide(Side),
    Setup(SetupError),
    Turn(TurnError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotationElimination {
    pub kind: PieceKind,
    pub coord: Coord,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotationAction {
    Move {
        kind: PieceKind,
        from: Coord,
        to: Coord,
        eliminations: Vec<NotationElimination>,
    },
    Swap {
        portal: Coord,
        target_kind: PieceKind,
        target: Coord,
        eliminations: Vec<NotationElimination>,
    },
    Fire {
        first: Coord,
        second: Coord,
        amplified: bool,
        eliminations: Vec<NotationElimination>,
    },
    Wave {
        first: Coord,
        second: Coord,
        amplified: bool,
        eliminations: Vec<NotationElimination>,
    },
    Sap {
        first: Coord,
        second: Coord,
        amplified: bool,
        eliminations: Vec<NotationElimination>,
    },
    Launch {
        kind: PieceKind,
        from: Coord,
        to: Coord,
        amplified: bool,
        eliminations: Vec<NotationElimination>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotationRecord {
    Setup {
        side: Side,
        placements: Vec<(PieceKind, Coord)>,
    },
    Turn {
        turn_number: u32,
        side: Side,
        actions: Vec<NotationAction>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotationPreview {
    pub action_count: usize,
    pub unused_follow_up_actions: usize,
    pub game_over: bool,
}

impl NotationPreview {
    pub fn requires_confirmation(&self) -> bool {
        self.unused_follow_up_actions > 0 && !self.game_over
    }
}

/// Parse one canonical notation line without touching game state.
pub fn parse_record(input: &str) -> Result<NotationRecord, NotationError> {
    let input = input.trim_end_matches(['\r', '\n']);
    let mut p = Parser::new(input);
    let number = p.parse_u32()?;
    let side = p.parse_side()?;
    p.expect(':')?;

    if number == 0 {
        let mut placements = Vec::new();
        while !p.eof() {
            p.skip_setup_space()?;
            if p.eof() {
                break;
            }
            let kind = p.parse_piece_code()?;
            let coord = p.parse_coord()?;
            placements.push((kind, coord));
        }
        if placements.is_empty() {
            return Err(NotationError::Syntax(
                "setup record must contain at least one placement".into(),
            ));
        }
        return Ok(NotationRecord::Setup { side, placements });
    }

    let mut actions = Vec::new();
    let mut primary_seen = false;
    while !p.eof() {
        match p.peek() {
            Some('#') => actions.push(p.parse_ability()?),
            Some('!') => {
                return Err(NotationError::Syntax(
                    "a turn-level elimination must immediately follow its action".into(),
                ));
            }
            Some(c) if !primary_seen && actions.is_empty() && is_piece_code_start(c) => {
                let kind = p.parse_piece_code()?;
                let first_coord = p.parse_coord()?;
                match p.peek() {
                    Some('~') => {
                        p.bump();
                        let to = p.parse_coord()?;
                        let eliminations = p.parse_optional_eliminations()?;
                        actions.push(NotationAction::Move {
                            kind,
                            from: first_coord,
                            to,
                            eliminations,
                        });
                        primary_seen = true;
                    }
                    Some('@') => {
                        if kind != PieceKind::Portal {
                            return Err(NotationError::Syntax(
                                "only a Portal can be the swap initiator".into(),
                            ));
                        }
                        p.bump();
                        let target_kind = p.parse_piece_code()?;
                        let target = p.parse_coord()?;
                        let eliminations = p.parse_optional_eliminations()?;
                        actions.push(NotationAction::Swap {
                            portal: first_coord,
                            target_kind,
                            target,
                            eliminations,
                        });
                        primary_seen = true;
                    }
                    Some(other) => {
                        return Err(NotationError::Syntax(format!(
                            "expected '~' or '@' after coordinate, found '{other}'"
                        )))
                    }
                    None => return Err(NotationError::Syntax("incomplete primary action".into())),
                }
            }
            Some(c) => {
                return Err(NotationError::Syntax(format!(
                    "unexpected '{c}' at byte {}",
                    p.pos
                )))
            }
            None => break,
        }
    }

    if actions.is_empty() {
        return Err(NotationError::EmptyTurn);
    }
    Ok(NotationRecord::Turn {
        turn_number: number,
        side,
        actions,
    })
}

/// Parse and apply one canonical turn record through the authoritative action API.
/// Grouped setup records must be replayed with `apply_notation_records`.
pub fn apply_notation_record(
    state: &mut GameState,
    rules: &Rules,
    board: &Board,
    record: &str,
) -> Result<Vec<ActionOutcome>, NotationError> {
    let parsed = parse_record(record)?;
    let NotationRecord::Turn {
        turn_number,
        side,
        actions,
    } = parsed
    else {
        return Err(NotationError::UnsupportedSetupRecord);
    };
    apply_turn_record_internal(state, rules, board, turn_number, side, &actions, true)
}

/// Validate and simulate one canonical turn record without mutating the state.
/// A client can use this to warn when the record intentionally ends the turn
/// while optional follow-up abilities remain available.
pub fn preview_notation_record(
    state: &GameState,
    rules: &Rules,
    board: &Board,
    record: &str,
) -> Result<NotationPreview, NotationError> {
    let parsed = parse_record(record)?;
    let NotationRecord::Turn {
        turn_number,
        side,
        actions,
    } = parsed
    else {
        return Err(NotationError::UnsupportedSetupRecord);
    };

    let mut working = state.clone();
    let outcomes = apply_turn_record_internal(
        &mut working,
        rules,
        board,
        turn_number,
        side,
        &actions,
        false,
    )?;
    let unused_follow_up_actions =
        if working.phase == Phase::Playing && working.current_side == side {
            follow_up_action_count(&working, rules, board, side)
        } else {
            0
        };

    Ok(NotationPreview {
        action_count: outcomes.len(),
        unused_follow_up_actions,
        game_over: working.phase == Phase::GameOver,
    })
}

/// Apply a canonical notation history. This additionally supports the web
/// reference's two grouped setup records (`0S:` and `0C:`), interleaving their
/// placements according to the engine's authoritative alternating setup turns.
pub fn apply_notation_records(
    state: &mut GameState,
    rules: &Rules,
    board: &Board,
    records: &[&str],
) -> Result<Vec<ActionOutcome>, NotationError> {
    let mut working = state.clone();
    let mut parsed = records
        .iter()
        .map(|record| parse_record(record))
        .collect::<Result<Vec<_>, _>>()?;
    let mut outcomes = Vec::new();

    if working.phase == Phase::Setup {
        let mut grouped: [Option<Vec<(PieceKind, Coord)>>; 2] = [None, None];
        let mut remaining = Vec::new();
        for rec in parsed.drain(..) {
            match rec {
                NotationRecord::Setup { side, placements } => {
                    let idx = side_index(side);
                    if grouped[idx].is_some() {
                        return Err(NotationError::SetupRecordsHaveDuplicateSide(side));
                    }
                    grouped[idx] = Some(placements);
                }
                other => remaining.push(other),
            }
        }

        let square = grouped[0]
            .take()
            .ok_or(NotationError::SetupRecordsMissingSide(Side::Square))?;
        let circle = grouped[1]
            .take()
            .ok_or(NotationError::SetupRecordsMissingSide(Side::Circle))?;
        if square.len() != circle.len() || square.len() as u32 != rules.total_setup_placements() / 2
        {
            return Err(NotationError::Syntax(
                "setup records do not contain the complete reference setup".into(),
            ));
        }

        let mut per_side = [square.into_iter(), circle.into_iter()];
        while working.phase == Phase::Setup {
            let side = working.current_side;
            let idx = side_index(side);
            let next = per_side[idx].next().ok_or_else(|| {
                NotationError::Syntax("setup placement count does not match setup state".into())
            })?;
            place_gem(&mut working, rules, side, next.0, next.1).map_err(NotationError::Setup)?;
        }
        if per_side[0].next().is_some() || per_side[1].next().is_some() {
            return Err(NotationError::Syntax(
                "setup records contain extra placements".into(),
            ));
        }
        parsed = remaining;
    } else if parsed
        .iter()
        .any(|r| matches!(r, NotationRecord::Setup { .. }))
    {
        return Err(NotationError::UnsupportedSetupRecord);
    }

    for rec in parsed {
        let NotationRecord::Turn {
            turn_number,
            side,
            actions,
        } = rec
        else {
            return Err(NotationError::UnsupportedSetupRecord);
        };
        outcomes.extend(apply_turn_record_internal(
            &mut working,
            rules,
            board,
            turn_number,
            side,
            &actions,
            true,
        )?);
    }
    *state = working;
    Ok(outcomes)
}

fn apply_turn_record_internal(
    state: &mut GameState,
    rules: &Rules,
    board: &Board,
    turn_number: u32,
    side: Side,
    actions: &[NotationAction],
    finalize_turn: bool,
) -> Result<Vec<ActionOutcome>, NotationError> {
    if state.phase != Phase::Playing
        || state.turn_number != turn_number
        || state.current_side != side
    {
        return Err(NotationError::SideOrTurnMismatch);
    }

    let mut working = state.clone();
    let mut outcomes = Vec::with_capacity(actions.len());
    for action in actions {
        let (engine_action, expected) = resolve_action(&working, rules, board, side, action)?;
        let before_len = working.history.len();
        let outcome = apply_action(&mut working, rules, board, side, engine_action)
            .map_err(NotationError::Turn)?;
        let history_entry = working.history.get(before_len).ok_or_else(|| {
            NotationError::Syntax("authoritative action did not append history".into())
        })?;
        verify_history_action(history_entry, expected, &outcome)?;
        outcomes.push(outcome);
    }
    if finalize_turn && working.phase == Phase::Playing && working.current_side == side {
        apply_action(&mut working, rules, board, side, Action::EndTurn)
            .map_err(NotationError::Turn)?;
    }
    *state = working;
    Ok(outcomes)
}

fn follow_up_action_count(state: &GameState, rules: &Rules, board: &Board, side: Side) -> usize {
    let mut count = 0;
    if state.turn.stage != crate::state::TurnStage::PostLaunch {
        count += available_launches(state, rules, board, side).len();
    }
    count += available_fires(state, rules, board, side).len();
    count += available_waves(state, rules, board, side).len();
    count += available_saps(state, rules, board, side).len();
    count
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ExpectedAction {
    Move {
        kind: PieceKind,
        from: Coord,
        to: Coord,
        eliminations: Vec<NotationElimination>,
    },
    Swap {
        portal: Coord,
        target_kind: PieceKind,
        target: Coord,
        eliminations: Vec<NotationElimination>,
    },
    Fire {
        first: Coord,
        second: Coord,
        amplified: bool,
        eliminations: Vec<NotationElimination>,
    },
    Wave {
        first: Coord,
        second: Coord,
        amplified: bool,
        eliminations: Vec<NotationElimination>,
    },
    Sap {
        first: Coord,
        second: Coord,
        amplified: bool,
        eliminations: Vec<NotationElimination>,
    },
    Launch {
        kind: PieceKind,
        from: Coord,
        to: Coord,
        amplified: bool,
        eliminations: Vec<NotationElimination>,
    },
}

fn resolve_action(
    state: &GameState,
    rules: &Rules,
    board: &Board,
    side: Side,
    notation: &NotationAction,
) -> Result<(Action, ExpectedAction), NotationError> {
    match notation {
        NotationAction::Move {
            kind,
            from,
            to,
            eliminations,
        } => {
            let actual = state.piece_at(*from).ok_or(NotationError::PieceMismatch)?;
            if actual.side != side || actual.kind != *kind {
                return Err(NotationError::PieceMismatch);
            }
            Ok((
                Action::Move {
                    from: *from,
                    to: *to,
                },
                ExpectedAction::Move {
                    kind: *kind,
                    from: *from,
                    to: *to,
                    eliminations: eliminations.clone(),
                },
            ))
        }
        NotationAction::Swap {
            portal,
            target_kind,
            target,
            eliminations,
        } => {
            let portal_piece = state
                .piece_at(*portal)
                .ok_or(NotationError::PieceMismatch)?;
            let target_piece = state
                .piece_at(*target)
                .ok_or(NotationError::PieceMismatch)?;
            if portal_piece.side != side
                || target_piece.side != side
                || target_piece.kind != *target_kind
            {
                return Err(NotationError::PieceMismatch);
            }
            let option = SwapOption {
                initiator: *portal,
                partner: *target,
            };
            if !available_swaps(state, rules, board, side).contains(&option) {
                return Err(NotationError::NoMatchingOption);
            }
            Ok((
                Action::Swap(option),
                ExpectedAction::Swap {
                    portal: *portal,
                    target_kind: *target_kind,
                    target: *target,
                    eliminations: eliminations.clone(),
                },
            ))
        }
        NotationAction::Fire {
            first,
            second,
            amplified,
            eliminations,
        } => {
            let options = available_fires(state, rules, board, side);
            let candidates = options
                .iter()
                .filter(|o| pair_eq(o.pair, (*first, *second)) && o.amplified == *amplified)
                .cloned()
                .collect::<Vec<FireOption>>();
            if candidates.is_empty() {
                return if eliminations.is_empty() {
                    Err(NotationError::MissingRequiredEliminations)
                } else {
                    Err(NotationError::NoMatchingOption)
                };
            }
            let matches = candidates
                .iter()
                .filter(|o| elimination_coords_match(&[o.target], eliminations))
                .cloned()
                .collect::<Vec<FireOption>>();
            if matches.is_empty() {
                return if eliminations.is_empty() {
                    Err(NotationError::MissingRequiredEliminations)
                } else {
                    Err(NotationError::EliminationMismatch)
                };
            }
            let option = unique_option(matches)?;
            Ok((
                Action::Fire(option),
                ExpectedAction::Fire {
                    first: *first,
                    second: *second,
                    amplified: *amplified,
                    eliminations: eliminations.clone(),
                },
            ))
        }
        NotationAction::Wave {
            first,
            second,
            amplified,
            eliminations,
        } => {
            let options = available_waves(state, rules, board, side);
            let candidates = options
                .iter()
                .filter(|o| pair_eq(o.pair, (*first, *second)) && o.amplified == *amplified)
                .cloned()
                .collect::<Vec<WaveOption>>();
            if candidates.is_empty() {
                return if eliminations.is_empty() {
                    Err(NotationError::MissingRequiredEliminations)
                } else {
                    Err(NotationError::NoMatchingOption)
                };
            }
            let matches = candidates
                .iter()
                .filter(|o| elimination_coords_match(&o.targets, eliminations))
                .cloned()
                .collect::<Vec<WaveOption>>();
            if matches.is_empty() {
                return if eliminations.is_empty() {
                    Err(NotationError::MissingRequiredEliminations)
                } else {
                    Err(NotationError::EliminationMismatch)
                };
            }
            let option = unique_option(matches)?;
            Ok((
                Action::Wave(option),
                ExpectedAction::Wave {
                    first: *first,
                    second: *second,
                    amplified: *amplified,
                    eliminations: eliminations.clone(),
                },
            ))
        }
        NotationAction::Sap {
            first,
            second,
            amplified,
            eliminations,
        } => {
            let options = available_saps(state, rules, board, side);
            let matches = options
                .iter()
                .filter(|o| pair_eq(o.pair, (*first, *second)) && o.amplified == *amplified)
                .cloned()
                .collect::<Vec<SapOption>>();
            let option = unique_option(matches)?;
            Ok((
                Action::Sap(option),
                ExpectedAction::Sap {
                    first: *first,
                    second: *second,
                    amplified: *amplified,
                    eliminations: eliminations.clone(),
                },
            ))
        }
        NotationAction::Launch {
            kind,
            from,
            to,
            amplified,
            eliminations,
        } => {
            let options = available_launches(state, rules, board, side);
            let matches = options
                .iter()
                .filter(|o| {
                    o.launched_from == *from
                        && o.amplified == *amplified
                        && o.targets.contains(to)
                        && state.piece_at(o.launched_from).map(|p| p.kind) == Some(*kind)
                })
                .cloned()
                .collect::<Vec<LaunchOption>>();
            let option = unique_option(matches)?;
            Ok((
                Action::Launch {
                    option,
                    target: *to,
                },
                ExpectedAction::Launch {
                    kind: *kind,
                    from: *from,
                    to: *to,
                    amplified: *amplified,
                    eliminations: eliminations.clone(),
                },
            ))
        }
    }
}

fn unique_option<T>(matches: Vec<T>) -> Result<T, NotationError> {
    match matches.len() {
        0 => Err(NotationError::NoMatchingOption),
        1 => Ok(matches.into_iter().next().expect("length checked")),
        _ => Err(NotationError::AmbiguousOption),
    }
}

fn verify_history_action(
    entry: &HistoryEntry,
    expected: ExpectedAction,
    outcome: &ActionOutcome,
) -> Result<(), NotationError> {
    let HistoryEntry::Action { action, .. } = entry else {
        return Err(NotationError::Syntax(
            "unexpected setup history entry during turn".into(),
        ));
    };
    let actual_elims = outcome
        .eliminated
        .iter()
        .map(|(coord, piece)| NotationElimination {
            kind: piece.kind,
            coord: *coord,
        })
        .collect::<Vec<_>>();
    let expected_elims = match &expected {
        ExpectedAction::Move { eliminations, .. }
        | ExpectedAction::Swap { eliminations, .. }
        | ExpectedAction::Fire { eliminations, .. }
        | ExpectedAction::Wave { eliminations, .. }
        | ExpectedAction::Sap { eliminations, .. }
        | ExpectedAction::Launch { eliminations, .. } => eliminations,
    };
    if actual_elims != *expected_elims {
        return Err(NotationError::EliminationMismatch);
    }
    if matches_history(action, &expected) {
        Ok(())
    } else {
        Err(NotationError::Syntax(
            "authoritative history does not match notation action".into(),
        ))
    }
}

fn matches_history(action: &HistoryAction, expected: &ExpectedAction) -> bool {
    match (action, expected) {
        (
            HistoryAction::Move { kind, from, to, .. },
            ExpectedAction::Move {
                kind: ek,
                from: ef,
                to: et,
                ..
            },
        ) => kind == ek && from == ef && to == et,
        (
            HistoryAction::Swap {
                portal,
                target,
                target_kind,
                ..
            },
            ExpectedAction::Swap {
                portal: ep,
                target: et,
                target_kind: ek,
                ..
            },
        ) => portal == ep && target == et && target_kind == ek,
        (
            HistoryAction::Fire {
                first,
                second,
                amplified,
                ..
            },
            ExpectedAction::Fire {
                first: ef,
                second: es,
                amplified: ea,
                ..
            },
        ) => pair_eq((*first, *second), (*ef, *es)) && amplified == ea,
        (
            HistoryAction::Wave {
                first,
                second,
                amplified,
                ..
            },
            ExpectedAction::Wave {
                first: ef,
                second: es,
                amplified: ea,
                ..
            },
        ) => pair_eq((*first, *second), (*ef, *es)) && amplified == ea,
        (
            HistoryAction::Sap {
                first,
                second,
                amplified,
                ..
            },
            ExpectedAction::Sap {
                first: ef,
                second: es,
                amplified: ea,
                ..
            },
        ) => pair_eq((*first, *second), (*ef, *es)) && amplified == ea,
        (
            HistoryAction::Launch {
                kind,
                from,
                to,
                amplified,
                ..
            },
            ExpectedAction::Launch {
                kind: ek,
                from: ef,
                to: et,
                amplified: ea,
                ..
            },
        ) => kind == ek && from == ef && to == et && amplified == ea,
        _ => false,
    }
}

fn pair_eq(a: (Coord, Coord), b: (Coord, Coord)) -> bool {
    (a.0 == b.0 && a.1 == b.1) || (a.0 == b.1 && a.1 == b.0)
}

fn elimination_coords_match(actual: &[Coord], expected: &[NotationElimination]) -> bool {
    actual.iter().copied().eq(expected.iter().map(|e| e.coord))
}

/// Format the state's authoritative structured history into canonical notation.
pub fn format_history(state: &GameState) -> Vec<String> {
    format_history_entries(&state.history)
}

/// Format canonical notation from a suffix of authoritative history.
/// This is useful for saved games whose initial position is itself a
/// start-of-turn scenario, so setup entries that preceded the save anchor
/// are not replayed a second time.
pub fn format_history_since(state: &GameState, start_index: usize) -> Vec<String> {
    let start = start_index.min(state.history.len());
    format_history_entries(&state.history[start..])
}

fn format_history_entries(entries: &[HistoryEntry]) -> Vec<String> {
    let mut out = Vec::new();
    let mut setup: [Vec<(PieceKind, Coord)>; 2] = [Vec::new(), Vec::new()];
    for entry in entries {
        if let HistoryEntry::SetupPlacement { side, kind, coord } = entry {
            setup[side_index(*side)].push((*kind, *coord));
        }
    }
    for side in [Side::Square, Side::Circle] {
        let placements = &setup[side_index(side)];
        if !placements.is_empty() {
            let mut line = format!("0{}:", side_code(side));
            for (kind, coord) in placements {
                line.push(' ');
                line.push_str(piece_code(*kind));
                line.push_str(&coord.to_string());
            }
            out.push(line);
        }
    }

    let mut current_key: Option<(u32, Side)> = None;
    let mut current = String::new();
    for entry in entries {
        let HistoryEntry::Action {
            turn_number,
            side,
            action,
        } = entry
        else {
            continue;
        };
        let key = (*turn_number, *side);
        if current_key != Some(key) {
            if !current.is_empty() {
                out.push(current);
            }
            current_key = Some(key);
            current = format!("{}{}:", turn_number, side_code(*side));
        }
        append_history_action(&mut current, action);
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

fn append_history_action(out: &mut String, action: &HistoryAction) {
    match action {
        HistoryAction::Move {
            kind,
            from,
            to,
            eliminated,
        } => {
            out.push_str(piece_code(*kind));
            out.push_str(&from.to_string());
            out.push('~');
            out.push_str(&to.to_string());
            append_elims(out, eliminated);
        }
        HistoryAction::Swap {
            portal,
            target,
            target_kind,
            eliminated,
        } => {
            out.push('P');
            out.push_str(&portal.to_string());
            out.push('@');
            out.push_str(piece_code(*target_kind));
            out.push_str(&target.to_string());
            append_elims(out, eliminated);
        }
        HistoryAction::Fire {
            first,
            second,
            amplified,
            eliminated,
        } => {
            out.push_str("#F");
            if *amplified {
                out.push('+');
            }
            out.push_str(&first.to_string());
            out.push_str(&second.to_string());
            append_elims(out, eliminated);
        }
        HistoryAction::Wave {
            first,
            second,
            amplified,
            eliminated,
        } => {
            out.push_str("#W");
            if *amplified {
                out.push('+');
            }
            out.push_str(&first.to_string());
            out.push_str(&second.to_string());
            append_elims(out, eliminated);
        }
        HistoryAction::Sap {
            first,
            second,
            amplified,
            eliminated,
        } => {
            out.push_str("#S");
            if *amplified {
                out.push('+');
            }
            out.push_str(&first.to_string());
            out.push_str(&second.to_string());
            append_elims(out, eliminated);
        }
        HistoryAction::Launch {
            kind,
            from,
            to,
            amplified,
            eliminated,
        } => {
            out.push_str("#L");
            if *amplified {
                out.push('+');
            }
            out.push_str(piece_code(*kind));
            out.push_str(&from.to_string());
            out.push('~');
            out.push_str(&to.to_string());
            append_elims(out, eliminated);
        }
    }
}

fn append_elims(out: &mut String, eliminated: &[(Coord, Piece)]) {
    if eliminated.is_empty() {
        return;
    }
    out.push('!');
    for (coord, piece) in eliminated {
        out.push_str(piece_code(piece.kind));
        out.push_str(&coord.to_string());
    }
}

fn side_code(side: Side) -> char {
    match side {
        Side::Square => 'S',
        Side::Circle => 'C',
    }
}
fn side_index(side: Side) -> usize {
    match side {
        Side::Square => 0,
        Side::Circle => 1,
    }
}

fn piece_code(kind: PieceKind) -> &'static str {
    match kind {
        PieceKind::Amalgam => "A",
        PieceKind::Void => "V",
        PieceKind::Portal => "P",
        PieceKind::Ruby => "rG",
        PieceKind::Pearl => "pG",
        PieceKind::Amber => "aG",
        PieceKind::Jade => "jG",
    }
}

fn is_piece_code_start(c: char) -> bool {
    matches!(c, 'A' | 'V' | 'P' | 'r' | 'p' | 'a' | 'j')
}

struct Parser<'a> {
    input: &'a str,
    pos: usize,
}
impl<'a> Parser<'a> {
    fn new(input: &'a str) -> Self {
        Self { input, pos: 0 }
    }
    fn eof(&self) -> bool {
        self.pos >= self.input.len()
    }
    fn peek(&self) -> Option<char> {
        self.input[self.pos..].chars().next()
    }
    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += c.len_utf8();
        Some(c)
    }
    fn expect(&mut self, c: char) -> Result<(), NotationError> {
        if self.bump() == Some(c) {
            Ok(())
        } else {
            Err(NotationError::Syntax(format!(
                "expected '{c}' at byte {}",
                self.pos
            )))
        }
    }
    fn parse_u32(&mut self) -> Result<u32, NotationError> {
        let start = self.pos;
        while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
            self.bump();
        }
        if self.pos == start {
            return Err(NotationError::Syntax(format!(
                "expected turn number at byte {start}"
            )));
        }
        self.input[start..self.pos]
            .parse()
            .map_err(|_| NotationError::Syntax("invalid turn number".into()))
    }
    fn parse_side(&mut self) -> Result<Side, NotationError> {
        match self.bump() {
            Some('S') => Ok(Side::Square),
            Some('C') => Ok(Side::Circle),
            _ => Err(NotationError::Syntax("expected S or C".into())),
        }
    }
    fn skip_setup_space(&mut self) -> Result<(), NotationError> {
        if self.bump() != Some(' ') {
            return Err(NotationError::Syntax(
                "expected a single space before setup placement".into(),
            ));
        }
        while self.peek() == Some(' ') {
            self.bump();
        }
        Ok(())
    }
    fn parse_piece_code(&mut self) -> Result<PieceKind, NotationError> {
        match self.bump() {
            Some('A') => Ok(PieceKind::Amalgam),
            Some('V') => Ok(PieceKind::Void),
            Some('P') => Ok(PieceKind::Portal),
            Some('r') => {
                self.expect('G')?;
                Ok(PieceKind::Ruby)
            }
            Some('p') => {
                self.expect('G')?;
                Ok(PieceKind::Pearl)
            }
            Some('a') => {
                self.expect('G')?;
                Ok(PieceKind::Amber)
            }
            Some('j') => {
                self.expect('G')?;
                Ok(PieceKind::Jade)
            }
            _ => Err(NotationError::Syntax(format!(
                "invalid piece code at byte {}",
                self.pos
            ))),
        }
    }
    fn parse_signed_i32(&mut self) -> Result<i32, NotationError> {
        let start = self.pos;
        if matches!(self.peek(), Some('-')) {
            self.bump();
        }
        let digits = self.pos;
        while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
            self.bump();
        }
        if self.pos == digits {
            return Err(NotationError::Syntax(format!(
                "expected integer at byte {start}"
            )));
        }
        self.input[start..self.pos]
            .parse()
            .map_err(|_| NotationError::Syntax("invalid coordinate integer".into()))
    }
    fn parse_coord(&mut self) -> Result<Coord, NotationError> {
        self.expect('(')?;
        let x = self.parse_signed_i32()?;
        self.expect(',')?;
        let y = self.parse_signed_i32()?;
        self.expect(')')?;
        Ok(Coord::new(x, y))
    }
    fn parse_optional_eliminations(&mut self) -> Result<Vec<NotationElimination>, NotationError> {
        if self.peek() != Some('!') {
            return Ok(Vec::new());
        }
        self.bump();
        let mut result = Vec::new();
        while let Some(c) = self.peek() {
            if !is_piece_code_start(c) {
                break;
            }
            result.push(NotationElimination {
                kind: self.parse_piece_code()?,
                coord: self.parse_coord()?,
            });
        }
        if result.is_empty() {
            return Err(NotationError::Syntax(
                "'!' must be followed by at least one elimination".into(),
            ));
        }
        Ok(result)
    }
    fn parse_ability(&mut self) -> Result<NotationAction, NotationError> {
        self.expect('#')?;
        let code = self
            .bump()
            .ok_or_else(|| NotationError::Syntax("missing ability code".into()))?;
        let amplified = if self.peek() == Some('+') {
            self.bump();
            true
        } else {
            false
        };
        match code {
            'F' => {
                let first = self.parse_coord()?;
                let second = self.parse_coord()?;
                let eliminations = self.parse_optional_eliminations()?;
                Ok(NotationAction::Fire {
                    first,
                    second,
                    amplified,
                    eliminations,
                })
            }
            'W' => {
                let first = self.parse_coord()?;
                let second = self.parse_coord()?;
                let eliminations = self.parse_optional_eliminations()?;
                Ok(NotationAction::Wave {
                    first,
                    second,
                    amplified,
                    eliminations,
                })
            }
            'S' => {
                let first = self.parse_coord()?;
                let second = self.parse_coord()?;
                let eliminations = self.parse_optional_eliminations()?;
                Ok(NotationAction::Sap {
                    first,
                    second,
                    amplified,
                    eliminations,
                })
            }
            'L' => {
                let kind = self.parse_piece_code()?;
                let from = self.parse_coord()?;
                self.expect('~')?;
                let to = self.parse_coord()?;
                let eliminations = self.parse_optional_eliminations()?;
                Ok(NotationAction::Launch {
                    kind,
                    from,
                    to,
                    amplified,
                    eliminations,
                })
            }
            _ => Err(NotationError::Syntax(format!("unknown ability '#{code}'"))),
        }
    }
}
