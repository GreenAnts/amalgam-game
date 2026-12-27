use amalgam_engine::abilities::fire::fire_options;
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
fn fire_hits_first_enemy_in_range_and_passes_through_friendly() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(&mut state, Coord::new(0, 0), PieceKind::Ruby, Side::Square);
    place(&mut state, Coord::new(1, 0), PieceKind::Ruby, Side::Square);
    place(&mut state, Coord::new(2, 0), PieceKind::Amber, Side::Square); // friendly: passed through harmlessly
    place(&mut state, Coord::new(3, 0), PieceKind::Pearl, Side::Circle); // first enemy: hit

    let options = fire_options(&state, &rules, &board, Side::Square, None);
    let forward = options
        .iter()
        .find(|o| o.direction == (1, 0))
        .expect("forward shot should exist");
    assert_eq!(forward.target, Coord::new(3, 0));
    assert!(!forward.amplified);
}

#[test]
fn unamplified_fire_is_blocked_by_an_enemy_portal() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(&mut state, Coord::new(0, 0), PieceKind::Ruby, Side::Square);
    place(&mut state, Coord::new(1, 0), PieceKind::Ruby, Side::Square);
    place(
        &mut state,
        Coord::new(-2, 0),
        PieceKind::Portal,
        Side::Circle,
    ); // west of the pair

    let options = fire_options(&state, &rules, &board, Side::Square, None);
    assert!(
        !options.iter().any(|o| o.direction == (-1, 0)),
        "portal should block with no target, not be one"
    );
}

#[test]
fn amplified_fire_pierces_a_portal_and_reaches_further() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(&mut state, Coord::new(0, 0), PieceKind::Ruby, Side::Square);
    place(&mut state, Coord::new(1, 0), PieceKind::Ruby, Side::Square);
    place(&mut state, Coord::new(-1, 0), PieceKind::Void, Side::Square); // amplifies the westward shot
    place(
        &mut state,
        Coord::new(-2, 0),
        PieceKind::Portal,
        Side::Circle,
    );

    let options = fire_options(&state, &rules, &board, Side::Square, None);
    let backward = options
        .iter()
        .find(|o| o.direction == (-1, 0))
        .expect("amplified westward shot should exist");
    assert!(backward.amplified);
    assert_eq!(backward.target, Coord::new(-2, 0));
}

#[test]
fn an_enemy_void_still_amplifies_a_fire() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(&mut state, Coord::new(0, 0), PieceKind::Ruby, Side::Square);
    place(&mut state, Coord::new(1, 0), PieceKind::Ruby, Side::Square);
    // enemy void: still amplifies, per the reference implementation
    place(&mut state, Coord::new(-1, 0), PieceKind::Void, Side::Circle);
    place(
        &mut state,
        Coord::new(-2, 0),
        PieceKind::Portal,
        Side::Circle,
    );

    let options = fire_options(&state, &rules, &board, Side::Square, None);
    let backward = options
        .iter()
        .find(|o| o.direction == (-1, 0))
        .expect("shot amplified by the enemy void should exist");
    assert!(
        backward.amplified,
        "an enemy Void should still amplify a fire"
    );
}

#[test]
fn fire_is_not_offered_for_a_pair_unrelated_to_what_moved() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(&mut state, Coord::new(0, 0), PieceKind::Ruby, Side::Square);
    place(&mut state, Coord::new(1, 0), PieceKind::Ruby, Side::Square);
    place(&mut state, Coord::new(3, 0), PieceKind::Pearl, Side::Circle);
    place(&mut state, Coord::new(0, 5), PieceKind::Amber, Side::Square); // moved elsewhere, unrelated to the ruby pair

    let options = fire_options(&state, &rules, &board, Side::Square, Some(Coord::new(0, 5)));
    assert!(
        options.is_empty(),
        "a standing pair shouldn't be offered once something unrelated has moved"
    );
}
