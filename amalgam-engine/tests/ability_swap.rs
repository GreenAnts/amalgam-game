use amalgam_engine::abilities::swap::swap_options;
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
fn swap_has_no_distance_restriction() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(
        &mut state,
        Coord::new(6, 6),
        PieceKind::Portal,
        Side::Square,
    );
    place(&mut state, Coord::new(0, 0), PieceKind::Ruby, Side::Square); // far away, still golden

    let options = swap_options(&state, &rules, &board, Side::Square);
    assert!(options
        .iter()
        .any(|o| o.initiator == Coord::new(6, 6) && o.partner == Coord::new(0, 0)));
}

#[test]
fn swap_partner_must_be_on_a_golden_coordinate() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(
        &mut state,
        Coord::new(6, 6),
        PieceKind::Portal,
        Side::Square,
    );
    place(&mut state, Coord::new(7, 6), PieceKind::Ruby, Side::Square); // standard, not golden

    let options = swap_options(&state, &rules, &board, Side::Square);
    assert!(options.is_empty());
}

#[test]
fn swap_partner_cannot_itself_be_a_portal() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(
        &mut state,
        Coord::new(6, 6),
        PieceKind::Portal,
        Side::Square,
    );
    place(
        &mut state,
        Coord::new(-6, 6),
        PieceKind::Portal,
        Side::Square,
    ); // golden, but also a portal

    let options = swap_options(&state, &rules, &board, Side::Square);
    assert!(options.is_empty());
}
