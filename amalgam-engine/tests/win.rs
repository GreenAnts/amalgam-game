use amalgam_engine::coord::Coord;
use amalgam_engine::piece::{Piece, PieceKind, Side};
use amalgam_engine::rules::Rules;
use amalgam_engine::state::GameState;
use amalgam_engine::win::{check_win, WinMethod, WinResult};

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
fn square_wins_when_its_void_reaches_circles_amalgam_start() {
    let rules = Rules::standard();
    let mut state = empty_state();
    place(&mut state, Coord::new(0, 6), PieceKind::Void, Side::Square);
    place(
        &mut state,
        Coord::new(0, -6),
        PieceKind::Amalgam,
        Side::Circle,
    ); // opponent still has pieces

    let result = check_win(&state, &rules);
    assert_eq!(
        result,
        Some(WinResult {
            winner: Side::Square,
            method: WinMethod::ReachedGoal
        })
    );
}

#[test]
fn circle_wins_when_its_void_reaches_squares_amalgam_start() {
    let rules = Rules::standard();
    let mut state = empty_state();
    place(&mut state, Coord::new(0, -6), PieceKind::Void, Side::Circle);
    place(
        &mut state,
        Coord::new(0, 6),
        PieceKind::Amalgam,
        Side::Square,
    );

    let result = check_win(&state, &rules);
    assert_eq!(
        result,
        Some(WinResult {
            winner: Side::Circle,
            method: WinMethod::ReachedGoal
        })
    );
}

#[test]
fn a_void_of_the_wrong_side_at_the_goal_coordinate_does_not_win() {
    let rules = Rules::standard();
    let mut state = empty_state();
    // Circle's void sitting on SQUARE's goal coordinate -- not a win for
    // either side (it isn't Square's own void there, and it isn't
    // Circle's own goal coordinate).
    place(&mut state, Coord::new(0, 6), PieceKind::Void, Side::Circle);
    place(
        &mut state,
        Coord::new(0, -6),
        PieceKind::Amalgam,
        Side::Circle,
    );
    place(
        &mut state,
        Coord::new(1, 6),
        PieceKind::Amalgam,
        Side::Square,
    );

    assert_eq!(check_win(&state, &rules), None);
}

#[test]
fn a_side_wins_by_elimination_when_the_opponent_has_only_portals_left() {
    let rules = Rules::standard();
    let mut state = empty_state();
    place(&mut state, Coord::new(0, 0), PieceKind::Ruby, Side::Square);
    place(
        &mut state,
        Coord::new(6, 6),
        PieceKind::Portal,
        Side::Circle,
    );
    place(
        &mut state,
        Coord::new(-6, 6),
        PieceKind::Portal,
        Side::Circle,
    );
    // Circle has nothing but portals left: Square wins by elimination.

    let result = check_win(&state, &rules);
    assert_eq!(
        result,
        Some(WinResult {
            winner: Side::Square,
            method: WinMethod::Elimination
        })
    );
}

#[test]
fn no_win_while_both_sides_have_non_exempt_pieces_and_neither_void_is_home() {
    let rules = Rules::standard();
    let mut state = empty_state();
    place(&mut state, Coord::new(0, 0), PieceKind::Ruby, Side::Square);
    place(&mut state, Coord::new(1, 1), PieceKind::Pearl, Side::Circle);

    assert_eq!(check_win(&state, &rules), None);
}

#[test]
fn elimination_check_treats_a_side_with_zero_pieces_as_eliminated() {
    let rules = Rules::standard();
    let mut state = empty_state();
    place(&mut state, Coord::new(0, 0), PieceKind::Ruby, Side::Square);
    // Circle has placed nothing at all: same as being fully eliminated
    // for the purposes of this check. Not a state a real game reaches
    // before Circle's fixed pieces are placed, but confirms the check
    // degrades sensibly rather than panicking on an empty side.
    let result = check_win(&state, &rules);
    assert_eq!(
        result,
        Some(WinResult {
            winner: Side::Square,
            method: WinMethod::Elimination
        })
    );
}
