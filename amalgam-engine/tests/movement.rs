use amalgam_engine::board::Board;
use amalgam_engine::coord::{Coord, DIRECTIONS};
use amalgam_engine::movement::{is_legal_destination, legal_destinations};
use amalgam_engine::piece::{Piece, PieceKind, Side};
use amalgam_engine::rules::Rules;
use amalgam_engine::state::GameState;

fn empty_state() -> GameState {
    GameState::from_position(
        &amalgam_engine::Board::standard(),
        std::iter::empty(),
        Side::Square,
    )
    .expect("an empty position is always valid")
}

fn place(state: &mut GameState, coord: Coord, kind: PieceKind, side: Side) {
    state.editor_set_piece(coord, Piece::new(kind, side));
}

#[test]
fn no_piece_at_from_has_no_destinations() {
    let rules = Rules::standard();
    let board = Board::standard();
    let state = empty_state();

    let dest = legal_destinations(&state, &rules, &board, Coord::new(0, 0));
    assert!(dest.is_empty());
}

#[test]
fn non_portal_moves_to_every_adjacent_empty_coordinate() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(
        &mut state,
        Coord::new(0, 0),
        PieceKind::Amalgam,
        Side::Square,
    );

    let dest = legal_destinations(&state, &rules, &board, Coord::new(0, 0));

    for &dir in DIRECTIONS.iter() {
        assert!(
            dest.contains(&Coord::new(0, 0).step(dir)),
            "missing {:?}",
            dir
        );
    }
    assert_eq!(dest.len(), 8);
}

#[test]
fn non_portal_cannot_move_onto_an_occupied_coordinate() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(
        &mut state,
        Coord::new(0, 0),
        PieceKind::Amalgam,
        Side::Square,
    );
    place(&mut state, Coord::new(1, 0), PieceKind::Ruby, Side::Square);

    let dest = legal_destinations(&state, &rules, &board, Coord::new(0, 0));
    assert!(!dest.contains(&Coord::new(1, 0)));
    assert_eq!(dest.len(), 7);
}

#[test]
fn portal_reaches_expected_destinations_from_6_6() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(
        &mut state,
        Coord::new(6, 6),
        PieceKind::Portal,
        Side::Circle,
    );

    let dest = legal_destinations(&state, &rules, &board, Coord::new(6, 6));

    // plain-adjacent golden neighbors: included
    assert!(dest.contains(&Coord::new(5, 6)));
    assert!(dest.contains(&Coord::new(6, 5)));
    assert!(dest.contains(&Coord::new(5, 5)));
    // plain-adjacent standard neighbors: excluded (portal is golden-restricted)
    assert!(!dest.contains(&Coord::new(7, 6)));
    assert!(!dest.contains(&Coord::new(7, 7)));
    assert!(!dest.contains(&Coord::new(6, 7)));
    // golden-line jump targets: included
    assert!(dest.contains(&Coord::new(8, 9)));
    assert!(dest.contains(&Coord::new(9, 8)));
    // every returned destination is golden, with no exceptions
    for &d in dest.iter() {
        assert!(board.is_golden(d), "{} is not golden", d);
    }
}

#[test]
fn non_portal_phases_through_a_run_of_portals() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(&mut state, Coord::new(1, -6), PieceKind::Ruby, Side::Square);
    place(
        &mut state,
        Coord::new(1, -5),
        PieceKind::Portal,
        Side::Circle,
    );
    // (1,-4) left empty: expected phase landing. Standard (not golden),
    // which is fine -- no golden restriction applies to a non-portal mover.

    let dest = legal_destinations(&state, &rules, &board, Coord::new(1, -6));

    assert!(dest.contains(&Coord::new(1, -4)));
    assert!(
        !dest.contains(&Coord::new(1, -5)),
        "cannot land on the portal itself"
    );
}

#[test]
fn non_portal_cannot_phase_through_a_non_portal_piece() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(&mut state, Coord::new(1, -6), PieceKind::Ruby, Side::Square);
    place(
        &mut state,
        Coord::new(1, -5),
        PieceKind::Pearl,
        Side::Circle,
    ); // not a Portal

    let dest = legal_destinations(&state, &rules, &board, Coord::new(1, -6));

    assert!(!dest.contains(&Coord::new(1, -5)));
    assert!(
        !dest.contains(&Coord::new(1, -4)),
        "no phase move without a portal to phase through"
    );
}

#[test]
fn portal_phase_move_succeeds_when_landing_is_golden() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(
        &mut state,
        Coord::new(0, 0),
        PieceKind::Portal,
        Side::Square,
    );
    place(&mut state, Coord::new(1, 0), PieceKind::Ruby, Side::Circle);
    // (2,0) is golden and empty: portal phases through the Ruby (portals
    // phase through anything, not just other portals) and lands there.

    let dest = legal_destinations(&state, &rules, &board, Coord::new(0, 0));
    assert!(dest.contains(&Coord::new(2, 0)));
}

#[test]
fn portal_phase_move_blocked_when_landing_would_be_non_golden() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(
        &mut state,
        Coord::new(1, -6),
        PieceKind::Portal,
        Side::Square,
    );
    place(&mut state, Coord::new(1, -5), PieceKind::Ruby, Side::Square);
    // (1,-4) is on the board but standard, not golden -- the phase chain
    // reaches it, but the portal must not be allowed to land there.

    let dest = legal_destinations(&state, &rules, &board, Coord::new(1, -6));
    assert!(!dest.contains(&Coord::new(1, -4)));
}

#[test]
fn nexus_move_unlocks_a_destination_unreachable_by_any_other_means() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(&mut state, Coord::new(0, 0), PieceKind::Ruby, Side::Square);
    place(&mut state, Coord::new(1, 0), PieceKind::Jade, Side::Square);
    place(&mut state, Coord::new(2, 0), PieceKind::Amber, Side::Square); // different kind: forms a nexus with the Jade

    let dest = legal_destinations(&state, &rules, &board, Coord::new(0, 0));

    // (3,0) is distance 3 from (0,0) (not adjacent) and reachable by
    // neither golden-line jump (Ruby doesn't have that) nor a phase move
    // (neither Jade nor Amber is a Portal) -- only the Jade+Amber nexus
    // can produce it.
    assert!(dest.contains(&Coord::new(3, 0)));
}

#[test]
fn nexus_does_not_form_between_two_pieces_of_the_same_kind_and_side() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(&mut state, Coord::new(0, 0), PieceKind::Ruby, Side::Square);
    place(&mut state, Coord::new(1, 0), PieceKind::Jade, Side::Square);
    place(&mut state, Coord::new(2, 0), PieceKind::Jade, Side::Square); // same kind and side: no nexus,
                                                                        // even though Jade alone is
                                                                        // nexus-capable -- this
                                                                        // specifically exercises the
                                                                        // identity exclusion, not just
                                                                        // "not nexus-capable at all"

    let dest = legal_destinations(&state, &rules, &board, Coord::new(0, 0));
    assert!(!dest.contains(&Coord::new(3, 0)));
}

#[test]
fn nexus_forms_between_same_kind_pieces_of_different_sides() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(&mut state, Coord::new(0, 0), PieceKind::Ruby, Side::Square);
    place(&mut state, Coord::new(1, 0), PieceKind::Jade, Side::Square);
    place(&mut state, Coord::new(2, 0), PieceKind::Jade, Side::Circle); // same kind, different side:
                                                                        // matches the reference
                                                                        // implementation's ownership-
                                                                        // agnostic identity check

    let dest = legal_destinations(&state, &rules, &board, Coord::new(0, 0));
    assert!(dest.contains(&Coord::new(3, 0)));
}

#[test]
fn is_legal_destination_agrees_with_legal_destinations() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(
        &mut state,
        Coord::new(0, 0),
        PieceKind::Amalgam,
        Side::Square,
    );

    assert!(is_legal_destination(
        &state,
        &rules,
        &board,
        Coord::new(0, 0),
        Coord::new(1, 0)
    ));
    assert!(!is_legal_destination(
        &state,
        &rules,
        &board,
        Coord::new(0, 0),
        Coord::new(50, 50)
    ));
}
