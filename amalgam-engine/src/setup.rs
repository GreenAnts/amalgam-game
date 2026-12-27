use crate::coord::Coord;
use crate::history::HistoryEntry;
use crate::mutation::NoRecorder;
use crate::piece::{Piece, PieceKind, Side};
use crate::rules::Rules;
use crate::state::{GameState, Phase};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupError {
    /// The game isn't in the setup phase (either not started or setup has
    /// already finished).
    NotSetupPhase,
    /// It isn't this side's placement turn.
    WrongSide { expected: Side, got: Side },
    /// `kind` isn't one of `Rules::pieces.gem_kinds`.
    NotAGemKind(PieceKind),
    /// This side has already placed the maximum number of this gem kind.
    GemLimitReached { kind: PieceKind, limit: u32 },
    /// `coord` isn't in this side's placement region.
    OutsidePlacementRegion,
    /// `coord` is already occupied.
    CoordOccupied,
    /// `state.setup.step` is 0, which no valid Setup-phase state should
    /// ever reach (see `Rules::side_for_setup_step`).
    InvalidSetupStep,
}

/// Validate and apply a single gem placement. Advances setup by one step
/// and, on the final placement, transitions the game into `Phase::Playing`.
pub fn place_gem(
    state: &mut GameState,
    rules: &Rules,
    side: Side,
    kind: PieceKind,
    coord: Coord,
) -> Result<(), SetupError> {
    if state.phase != Phase::Setup {
        return Err(SetupError::NotSetupPhase);
    }

    let expected_side = rules
        .side_for_setup_step(state.setup.step)
        .ok_or(SetupError::InvalidSetupStep)?;
    if side != expected_side {
        return Err(SetupError::WrongSide {
            expected: expected_side,
            got: side,
        });
    }

    if !rules.pieces.gem_kinds.contains(&kind) {
        return Err(SetupError::NotAGemKind(kind));
    }

    let placed_so_far = *state.setup.placed.get(&(side, kind)).unwrap_or(&0);
    if placed_so_far >= rules.setup.count_per_gem_kind {
        return Err(SetupError::GemLimitReached {
            kind,
            limit: rules.setup.count_per_gem_kind,
        });
    }

    let region_ok = rules
        .setup
        .placement_regions
        .get(&side)
        .is_some_and(|region| region.contains(&coord));
    if !region_ok {
        return Err(SetupError::OutsidePlacementRegion);
    }

    if !state.is_empty(coord) {
        return Err(SetupError::CoordOccupied);
    }

    state.place_piece(&mut NoRecorder, coord, Piece::new(kind, side));
    state
        .history
        .push(HistoryEntry::SetupPlacement { side, kind, coord });
    *state.setup.placed.entry((side, kind)).or_insert(0) += 1;
    state.setup.step += 1;

    if state.setup.step > rules.total_setup_placements() {
        state.phase = Phase::Playing;
        state.current_side = rules.play_first_side;
        state.turn_number = 1;
    } else {
        state.current_side = rules
            .side_for_setup_step(state.setup.step)
            .expect("step only grows from a value already confirmed positive above");
    }

    Ok(())
}
