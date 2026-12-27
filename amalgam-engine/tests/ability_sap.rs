use amalgam_engine::abilities::sap::sap_options;
use amalgam_engine::board::Board;
use amalgam_engine::coord::Coord;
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
fn sap_eliminates_enemies_on_the_segment_between_non_adjacent_ambers() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(&mut state, Coord::new(0, 1), PieceKind::Amber, Side::Square);
    place(&mut state, Coord::new(0, 5), PieceKind::Amber, Side::Square); // distance 4, not adjacent -- still a valid pair
    place(&mut state, Coord::new(0, 3), PieceKind::Ruby, Side::Circle); // on the segment: eliminated

    let options = sap_options(&state, &rules, &board, Side::Square, None);
    let option = options.first().expect("a sap option should exist");
    assert!(option.targets.contains(&Coord::new(0, 3)));
    assert!(!option.amplified);
}

#[test]
fn unamplified_sap_does_not_touch_a_portal_on_the_segment() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(&mut state, Coord::new(0, 1), PieceKind::Amber, Side::Square);
    place(&mut state, Coord::new(0, 5), PieceKind::Amber, Side::Square);
    place(&mut state, Coord::new(0, 2), PieceKind::Ruby, Side::Circle); // keeps the sap non-empty
    place(
        &mut state,
        Coord::new(0, 3),
        PieceKind::Portal,
        Side::Circle,
    ); // should survive unamplified

    let options = sap_options(&state, &rules, &board, Side::Square, None);
    let option = options.first().expect("a sap option should exist");
    assert!(!option.targets.contains(&Coord::new(0, 3)));
    assert!(option.targets.contains(&Coord::new(0, 2)));
}

#[test]
fn a_friendly_void_on_the_segment_amplifies_sap() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(&mut state, Coord::new(0, 1), PieceKind::Amber, Side::Square);
    place(&mut state, Coord::new(0, 5), PieceKind::Amber, Side::Square);
    place(&mut state, Coord::new(0, 2), PieceKind::Void, Side::Square); // friendly void: amplifies
    place(
        &mut state,
        Coord::new(0, 3),
        PieceKind::Portal,
        Side::Circle,
    ); // now reachable

    let options = sap_options(&state, &rules, &board, Side::Square, None);
    let option = options.first().expect("a sap option should exist");
    assert!(option.amplified);
    assert!(option.targets.contains(&Coord::new(0, 3)));
}

/// The specific behavior confirmed this chunk: Amber Sap's amplifying
/// Void *must* be friendly, unlike Fire/Wave/Launch, since
/// a legal position can have an enemy Void sitting on the segment between
/// two friendly ambers without ever having been attacked (it need not be
/// adjacent to anything).
#[test]
fn an_enemy_void_on_the_segment_does_not_amplify_sap_but_is_still_eliminated() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(&mut state, Coord::new(0, 1), PieceKind::Amber, Side::Square);
    place(&mut state, Coord::new(0, 5), PieceKind::Amber, Side::Square);
    place(&mut state, Coord::new(0, 2), PieceKind::Void, Side::Circle); // ENEMY void: must not amplify
    place(
        &mut state,
        Coord::new(0, 3),
        PieceKind::Portal,
        Side::Circle,
    ); // must stay unreachable

    let options = sap_options(&state, &rules, &board, Side::Square, None);
    let option = options
        .first()
        .expect("a sap option should exist -- the enemy void itself is a valid non-portal target");

    assert!(
        !option.amplified,
        "an enemy Void must not amplify Amber Sap"
    );
    assert!(
        option.targets.contains(&Coord::new(0, 2)),
        "the enemy void is still an eliminable non-portal target in its own right"
    );
    assert!(
        !option.targets.contains(&Coord::new(0, 3)),
        "the portal must stay immune since amplification never triggered"
    );
}
