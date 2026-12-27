use amalgam_engine::abilities::launch::launch_options;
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
fn launch_offers_every_empty_square_in_range_not_just_the_first() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(&mut state, Coord::new(0, 0), PieceKind::Jade, Side::Square);
    place(&mut state, Coord::new(1, 0), PieceKind::Jade, Side::Square);
    place(&mut state, Coord::new(-1, 0), PieceKind::Ruby, Side::Square); // the backward launch piece

    let options = launch_options(&state, &rules, &board, Side::Square, None);
    let backward = options
        .iter()
        .find(|o| o.launched_from == Coord::new(-1, 0))
        .expect("backward launch should exist");

    assert_eq!(backward.direction, (1, 0));
    for x in 2..=5 {
        assert!(
            backward.targets.contains(&Coord::new(x, 0)),
            "missing target ({},0)",
            x
        );
    }
}

#[test]
fn launch_can_leap_over_an_intervening_piece() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(&mut state, Coord::new(0, 0), PieceKind::Jade, Side::Square);
    place(&mut state, Coord::new(1, 0), PieceKind::Jade, Side::Square);
    place(&mut state, Coord::new(-1, 0), PieceKind::Ruby, Side::Square);
    place(&mut state, Coord::new(3, 0), PieceKind::Pearl, Side::Square); // friendly obstacle in the way

    let options = launch_options(&state, &rules, &board, Side::Square, None);
    let backward = options
        .iter()
        .find(|o| o.launched_from == Coord::new(-1, 0))
        .unwrap();

    assert!(
        !backward.targets.contains(&Coord::new(3, 0)),
        "occupied by a friendly piece: not landable"
    );
    // still reachable beyond the obstacle -- launch doesn't stop at the
    // first obstruction the way a ray-based ability does
    assert!(backward.targets.contains(&Coord::new(2, 0)));
    assert!(backward.targets.contains(&Coord::new(4, 0)));
}

/// The specific behavior confirmed this chunk: the piece being launched
/// can belong to *either* side, not just the jade pair's owner -- ported
/// exactly as implemented, since the reference implementation never
/// checks ownership of the launched piece.
#[test]
fn the_launched_piece_can_belong_to_the_opponent() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(&mut state, Coord::new(0, 0), PieceKind::Jade, Side::Square);
    place(&mut state, Coord::new(1, 0), PieceKind::Jade, Side::Square);
    // an enemy Portal sitting in the launch slot -- reachable in real play
    // since Portal/non-Portal pairs are mutually attack-immune
    place(
        &mut state,
        Coord::new(-1, 0),
        PieceKind::Portal,
        Side::Circle,
    );

    let options = launch_options(&state, &rules, &board, Side::Square, None);
    let backward = options
        .iter()
        .find(|o| o.launched_from == Coord::new(-1, 0));
    assert!(
        backward.is_some(),
        "an enemy piece sitting in the launch slot should still be launchable"
    );

    let backward = backward.unwrap();
    // launched piece is a Portal: must land on a golden coordinate. All
    // of (2,0)..(5,0) are golden and empty, so all should be offered.
    for x in 2..=5 {
        assert!(backward.targets.contains(&Coord::new(x, 0)));
    }
}

#[test]
fn an_enemy_void_still_amplifies_a_launch() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(&mut state, Coord::new(0, 0), PieceKind::Jade, Side::Square);
    place(&mut state, Coord::new(1, 0), PieceKind::Jade, Side::Square);
    place(&mut state, Coord::new(-1, 0), PieceKind::Ruby, Side::Square);
    // enemy void immediately beyond j2: per the reference implementation,
    // still amplifies (unlike Amber Sap's amplifier)
    place(&mut state, Coord::new(2, 0), PieceKind::Void, Side::Circle);

    let options = launch_options(&state, &rules, &board, Side::Square, None);
    let backward = options
        .iter()
        .find(|o| o.launched_from == Coord::new(-1, 0))
        .unwrap();
    assert!(
        backward.amplified,
        "an enemy Void should still amplify a launch"
    );
}
