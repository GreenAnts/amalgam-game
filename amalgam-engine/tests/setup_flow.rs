use amalgam_engine::board::{Board, CIRCLE_START_COORDS, SQUARE_START_COORDS};
use amalgam_engine::coord::Coord;
use amalgam_engine::piece::{PieceKind, Side};
use amalgam_engine::rules::Rules;
use amalgam_engine::setup::{place_gem, SetupError};
use amalgam_engine::state::{GameState, Phase};
use std::collections::HashSet;

#[test]
fn fixed_pieces_are_placed_at_game_start() {
    let rules = Rules::standard();
    let state = GameState::new(&rules);

    assert_eq!(state.pieces().len(), 8);
    assert_eq!(state.phase(), Phase::Setup);
    assert_eq!(state.current_side(), Side::Square);

    assert_eq!(
        state.piece_at(Coord::new(0, 6)).unwrap().kind,
        PieceKind::Amalgam
    );
    assert_eq!(state.piece_at(Coord::new(0, 6)).unwrap().side, Side::Circle);
    assert_eq!(
        state.piece_at(Coord::new(0, 12)).unwrap().kind,
        PieceKind::Void
    );
    assert_eq!(
        state.piece_at(Coord::new(6, 6)).unwrap().kind,
        PieceKind::Portal
    );
    assert_eq!(
        state.piece_at(Coord::new(-6, 6)).unwrap().kind,
        PieceKind::Portal
    );

    assert_eq!(
        state.piece_at(Coord::new(0, -6)).unwrap().kind,
        PieceKind::Amalgam
    );
    assert_eq!(
        state.piece_at(Coord::new(0, -6)).unwrap().side,
        Side::Square
    );
    assert_eq!(
        state.piece_at(Coord::new(0, -12)).unwrap().kind,
        PieceKind::Void
    );
    assert_eq!(
        state.piece_at(Coord::new(6, -6)).unwrap().kind,
        PieceKind::Portal
    );
    assert_eq!(
        state.piece_at(Coord::new(-6, -6)).unwrap().kind,
        PieceKind::Portal
    );
}

#[test]
fn goal_coords_are_the_opponents_amalgam_start() {
    let rules = Rules::standard();
    assert_eq!(rules.goal_coord(Side::Square), Some(Coord::new(0, 6)));
    assert_eq!(rules.goal_coord(Side::Circle), Some(Coord::new(0, -6)));
}

#[test]
fn setup_alternates_and_completes_after_16_placements() {
    let rules = Rules::standard();
    let mut state = GameState::new(&rules);

    let square_coords = [
        Coord::new(-1, -8),
        Coord::new(-1, -9),
        Coord::new(-1, -10),
        Coord::new(-1, -11),
        Coord::new(-2, -7),
        Coord::new(-2, -9),
        Coord::new(-2, -10),
        Coord::new(-2, -11),
    ];
    let circle_coords = [
        Coord::new(1, 8),
        Coord::new(1, 9),
        Coord::new(1, 10),
        Coord::new(1, 11),
        Coord::new(2, 7),
        Coord::new(2, 9),
        Coord::new(2, 10),
        Coord::new(2, 11),
    ];
    let kinds = [
        PieceKind::Ruby,
        PieceKind::Ruby,
        PieceKind::Pearl,
        PieceKind::Pearl,
        PieceKind::Amber,
        PieceKind::Amber,
        PieceKind::Jade,
        PieceKind::Jade,
    ];

    for i in 0..8 {
        place_gem(&mut state, &rules, Side::Square, kinds[i], square_coords[i]).unwrap();
        assert_eq!(state.phase(), Phase::Setup);
        assert_eq!(state.current_side(), Side::Circle);

        place_gem(&mut state, &rules, Side::Circle, kinds[i], circle_coords[i]).unwrap();
    }

    assert_eq!(state.phase(), Phase::Playing);
    assert_eq!(state.current_side(), Side::Square);
    assert_eq!(state.turn_number(), 1);
    assert_eq!(state.pieces().len(), 8 + 16);
}

#[test]
fn rejects_placement_out_of_turn() {
    let rules = Rules::standard();
    let mut state = GameState::new(&rules);

    let err = place_gem(
        &mut state,
        &rules,
        Side::Circle,
        PieceKind::Ruby,
        Coord::new(1, 8),
    )
    .unwrap_err();
    assert_eq!(
        err,
        SetupError::WrongSide {
            expected: Side::Square,
            got: Side::Circle
        }
    );
}

#[test]
fn rejects_a_third_placement_of_the_same_gem_kind() {
    let rules = Rules::standard();
    let mut state = GameState::new(&rules);

    place_gem(
        &mut state,
        &rules,
        Side::Square,
        PieceKind::Ruby,
        Coord::new(-1, -8),
    )
    .unwrap();
    place_gem(
        &mut state,
        &rules,
        Side::Circle,
        PieceKind::Ruby,
        Coord::new(1, 8),
    )
    .unwrap();
    place_gem(
        &mut state,
        &rules,
        Side::Square,
        PieceKind::Ruby,
        Coord::new(-1, -9),
    )
    .unwrap();
    place_gem(
        &mut state,
        &rules,
        Side::Circle,
        PieceKind::Ruby,
        Coord::new(1, 9),
    )
    .unwrap();

    let err = place_gem(
        &mut state,
        &rules,
        Side::Square,
        PieceKind::Ruby,
        Coord::new(-1, -10),
    )
    .unwrap_err();
    assert_eq!(
        err,
        SetupError::GemLimitReached {
            kind: PieceKind::Ruby,
            limit: 2
        }
    );
}

#[test]
fn rejects_placement_outside_the_sides_region() {
    let rules = Rules::standard();
    let mut state = GameState::new(&rules);

    // (1,8) is a Circle coordinate; Square may not place there.
    let err = place_gem(
        &mut state,
        &rules,
        Side::Square,
        PieceKind::Ruby,
        Coord::new(1, 8),
    )
    .unwrap_err();
    assert_eq!(err, SetupError::OutsidePlacementRegion);
}

#[test]
fn rejects_placement_on_an_occupied_coordinate() {
    let rules = Rules::standard();
    let mut state = GameState::new(&rules);

    place_gem(
        &mut state,
        &rules,
        Side::Square,
        PieceKind::Ruby,
        Coord::new(-1, -8),
    )
    .unwrap();
    place_gem(
        &mut state,
        &rules,
        Side::Circle,
        PieceKind::Ruby,
        Coord::new(1, 8),
    )
    .unwrap();

    let err = place_gem(
        &mut state,
        &rules,
        Side::Square,
        PieceKind::Pearl,
        Coord::new(-1, -8),
    )
    .unwrap_err();
    assert_eq!(err, SetupError::CoordOccupied);
}

#[test]
fn rejects_placement_once_setup_is_complete() {
    let rules = Rules::standard();
    let mut state = GameState::new(&rules);

    let square_coords = [
        Coord::new(-1, -8),
        Coord::new(-1, -9),
        Coord::new(-1, -10),
        Coord::new(-1, -11),
        Coord::new(-2, -7),
        Coord::new(-2, -9),
        Coord::new(-2, -10),
        Coord::new(-2, -11),
    ];
    let circle_coords = [
        Coord::new(1, 8),
        Coord::new(1, 9),
        Coord::new(1, 10),
        Coord::new(1, 11),
        Coord::new(2, 7),
        Coord::new(2, 9),
        Coord::new(2, 10),
        Coord::new(2, 11),
    ];
    let kinds = [
        PieceKind::Ruby,
        PieceKind::Ruby,
        PieceKind::Pearl,
        PieceKind::Pearl,
        PieceKind::Amber,
        PieceKind::Amber,
        PieceKind::Jade,
        PieceKind::Jade,
    ];
    for i in 0..8 {
        place_gem(&mut state, &rules, Side::Square, kinds[i], square_coords[i]).unwrap();
        place_gem(&mut state, &rules, Side::Circle, kinds[i], circle_coords[i]).unwrap();
    }

    let err = place_gem(
        &mut state,
        &rules,
        Side::Square,
        PieceKind::Ruby,
        Coord::new(-3, -7),
    )
    .unwrap_err();
    assert_eq!(err, SetupError::NotSetupPhase);
}

#[test]
fn board_data_is_internally_consistent() {
    let board = Board::standard();

    assert_eq!(board.coord_count(), 457);
    assert_eq!(board.golden_count(), 165);

    // every golden-line edge is symmetric, every node and neighbor in the
    // graph is itself a valid golden coordinate, and no node lists itself
    // or a duplicate as a neighbor (REDTEAM-004: previously unchecked)
    for (&from, tos) in board.golden_line_entries() {
        assert!(
            board.is_on_board(from),
            "{} is a golden-line node but not on the board",
            from
        );
        assert!(
            board.is_golden(from),
            "{} is a golden-line node but not golden",
            from
        );
        assert!(
            !tos.contains(&from),
            "{} lists itself as a golden-line neighbor",
            from
        );
        let unique: HashSet<&Coord> = tos.iter().collect();
        assert_eq!(
            unique.len(),
            tos.len(),
            "{} lists a duplicate golden-line neighbor: {:?}",
            from,
            tos
        );
        for &to in tos {
            assert!(
                board.is_on_board(to),
                "{}'s neighbor {} is not on the board",
                from,
                to
            );
            assert!(
                board.is_golden(to),
                "{}'s neighbor {} is not golden",
                from,
                to
            );
            assert!(
                board.golden_line_neighbors(to).contains(&from),
                "missing reverse edge {}->{}",
                to,
                from
            );
        }
    }

    // known landmarks
    assert!(board.is_on_board(Coord::new(0, 0)));
    assert!(board.is_golden(Coord::new(0, 0)));
    assert!(board.is_on_board(Coord::new(0, -6)));
    assert!(!board.is_on_board(Coord::new(100, 100)));

    // the two sides' starting placement regions never overlap
    // (REDTEAM-004: previously unchecked)
    let circle_starts: HashSet<Coord> = CIRCLE_START_COORDS
        .iter()
        .map(|&(x, y)| Coord::new(x, y))
        .collect();
    let square_starts: HashSet<Coord> = SQUARE_START_COORDS
        .iter()
        .map(|&(x, y)| Coord::new(x, y))
        .collect();
    assert!(
        circle_starts.is_disjoint(&square_starts),
        "a coordinate is in both sides' starting placement regions"
    );
}
