use amalgam_engine::abilities::wave::wave_options;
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
fn unamplified_wave_does_not_touch_a_portal_in_the_area() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(&mut state, Coord::new(0, 0), PieceKind::Pearl, Side::Square);
    place(&mut state, Coord::new(1, 0), PieceKind::Pearl, Side::Square);
    place(
        &mut state,
        Coord::new(3, -1),
        PieceKind::Portal,
        Side::Circle,
    ); // in the fan: excluded
    place(
        &mut state,
        Coord::new(4, -2),
        PieceKind::Amber,
        Side::Circle,
    ); // in the fan: keeps the wave non-empty

    let options = wave_options(&state, &rules, &board, Side::Square, None);
    let forward = options
        .iter()
        .find(|o| o.direction == (1, 0))
        .expect("eastward wave should exist");
    assert!(!forward.targets.contains(&Coord::new(3, -1)));
    assert!(forward.targets.contains(&Coord::new(4, -2)));
}

#[test]
fn amplified_wave_reaches_a_portal_in_the_area() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(&mut state, Coord::new(0, 0), PieceKind::Pearl, Side::Square);
    place(&mut state, Coord::new(1, 0), PieceKind::Pearl, Side::Square);
    place(&mut state, Coord::new(2, 0), PieceKind::Void, Side::Square); // amplifies the eastward wave
    place(
        &mut state,
        Coord::new(3, -1),
        PieceKind::Portal,
        Side::Circle,
    );

    let options = wave_options(&state, &rules, &board, Side::Square, None);
    let forward = options
        .iter()
        .find(|o| o.direction == (1, 0))
        .expect("amplified eastward wave should exist");
    assert!(forward.amplified);
    assert!(forward.targets.contains(&Coord::new(3, -1)));
}
