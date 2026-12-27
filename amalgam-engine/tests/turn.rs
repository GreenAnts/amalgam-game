use amalgam_engine::abilities::swap::SwapOption;
use amalgam_engine::board::Board;
use amalgam_engine::coord::Coord;
use amalgam_engine::piece::{Piece, PieceKind, Side};
use amalgam_engine::rules::Rules;
use amalgam_engine::search_position::{SearchPosition, SearchPositionError};
use amalgam_engine::state::{GameState, Phase, TurnStage};
use amalgam_engine::turn::{
    apply_action, available_fires, available_launches, legal_actions, resign, Action, TurnError,
};
use amalgam_engine::win::{WinMethod, WinResult};
use amalgam_engine::{apply_notation_record, format_history};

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
fn a_move_with_no_follow_up_ability_auto_ends_the_turn() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(
        &mut state,
        Coord::new(0, 0),
        PieceKind::Amalgam,
        Side::Square,
    );
    place(
        &mut state,
        Coord::new(0, 6),
        PieceKind::Amalgam,
        Side::Circle,
    ); // opponent still has pieces

    let outcome = apply_action(
        &mut state,
        &rules,
        &board,
        Side::Square,
        Action::Move {
            from: Coord::new(0, 0),
            to: Coord::new(1, 0),
        },
    )
    .unwrap();

    assert!(outcome.win.is_none());
    assert_eq!(state.current_side(), Side::Circle);
    assert_eq!(state.turn().stage, TurnStage::Start);
    assert!(state.turn().moved.is_empty());
}

#[test]
fn a_move_that_forms_a_relevant_ability_pair_keeps_the_turn_open() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(&mut state, Coord::new(0, 0), PieceKind::Ruby, Side::Square);
    place(&mut state, Coord::new(2, 0), PieceKind::Ruby, Side::Square);
    place(&mut state, Coord::new(4, 0), PieceKind::Pearl, Side::Circle); // gives the resulting pair a target

    let outcome = apply_action(
        &mut state,
        &rules,
        &board,
        Side::Square,
        Action::Move {
            from: Coord::new(2, 0),
            to: Coord::new(1, 0),
        },
    )
    .unwrap();

    assert!(outcome.win.is_none());
    assert_eq!(
        state.current_side(),
        Side::Square,
        "turn should not have ended yet"
    );
    assert_eq!(state.turn().stage, TurnStage::PostPrimary);
}

#[test]
fn using_fire_ends_the_turn_immediately() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(&mut state, Coord::new(0, 0), PieceKind::Ruby, Side::Square);
    place(&mut state, Coord::new(2, 0), PieceKind::Ruby, Side::Square);
    place(&mut state, Coord::new(4, 0), PieceKind::Pearl, Side::Circle);
    place(
        &mut state,
        Coord::new(0, 6),
        PieceKind::Amalgam,
        Side::Circle,
    ); // survives the fire -- opponent still has pieces

    apply_action(
        &mut state,
        &rules,
        &board,
        Side::Square,
        Action::Move {
            from: Coord::new(2, 0),
            to: Coord::new(1, 0),
        },
    )
    .unwrap();

    let option = *available_fires(&state, &rules, &board, Side::Square)
        .first()
        .unwrap();
    let outcome = apply_action(
        &mut state,
        &rules,
        &board,
        Side::Square,
        Action::Fire(option),
    )
    .unwrap();

    assert_eq!(outcome.eliminated.len(), 1);
    assert_eq!(state.current_side(), Side::Circle);
    assert_eq!(state.turn().stage, TurnStage::Start);
}

#[test]
fn portal_swap_is_only_legal_as_the_turns_first_action() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(&mut state, Coord::new(0, 0), PieceKind::Ruby, Side::Square);
    place(&mut state, Coord::new(2, 0), PieceKind::Ruby, Side::Square);
    place(&mut state, Coord::new(4, 0), PieceKind::Pearl, Side::Circle); // keeps the turn open after the move
    place(
        &mut state,
        Coord::new(6, 6),
        PieceKind::Portal,
        Side::Square,
    );
    place(&mut state, Coord::new(0, 5), PieceKind::Amber, Side::Square); // golden, valid swap partner

    apply_action(
        &mut state,
        &rules,
        &board,
        Side::Square,
        Action::Move {
            from: Coord::new(2, 0),
            to: Coord::new(1, 0),
        },
    )
    .unwrap();
    assert_eq!(
        state.turn().stage,
        TurnStage::PostPrimary,
        "the newly formed ruby pair should keep the turn open"
    );

    let option = SwapOption {
        initiator: Coord::new(6, 6),
        partner: Coord::new(0, 5),
    };
    let result = apply_action(
        &mut state,
        &rules,
        &board,
        Side::Square,
        Action::Swap(option),
    );
    assert_eq!(result.unwrap_err(), TurnError::NotAPrimaryActionRightNow);
}

#[test]
fn launch_can_be_followed_by_a_newly_relevant_fire_which_then_ends_the_turn() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(&mut state, Coord::new(0, 0), PieceKind::Jade, Side::Square);
    place(&mut state, Coord::new(1, 0), PieceKind::Jade, Side::Square);
    place(&mut state, Coord::new(-1, 0), PieceKind::Ruby, Side::Square); // to be launched
    place(&mut state, Coord::new(4, 0), PieceKind::Ruby, Side::Square); // stationary, adjacent to the landing spot
    place(&mut state, Coord::new(5, 0), PieceKind::Pearl, Side::Circle); // target for the resulting pair
    place(
        &mut state,
        Coord::new(0, 6),
        PieceKind::Amalgam,
        Side::Circle,
    ); // survives the fire -- opponent still has pieces

    let launch = available_launches(&state, &rules, &board, Side::Square)
        .into_iter()
        .find(|o| o.launched_from == Coord::new(-1, 0) && o.targets.contains(&Coord::new(3, 0)))
        .expect("a launch to (3,0) should be available");

    apply_action(
        &mut state,
        &rules,
        &board,
        Side::Square,
        Action::Launch {
            option: launch,
            target: Coord::new(3, 0),
        },
    )
    .unwrap();

    assert_eq!(state.turn().stage, TurnStage::PostLaunch);
    assert_eq!(
        state.current_side(),
        Side::Square,
        "turn should still be open"
    );

    let fire = available_fires(&state, &rules, &board, Side::Square)
        .into_iter()
        .next()
        .expect("the newly formed pair's fire should be available");

    let outcome =
        apply_action(&mut state, &rules, &board, Side::Square, Action::Fire(fire)).unwrap();
    assert_eq!(outcome.eliminated.len(), 1);
    assert_eq!(state.current_side(), Side::Circle);
}

#[test]
fn launch_cannot_be_used_twice_in_one_turn() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(&mut state, Coord::new(0, 0), PieceKind::Jade, Side::Square);
    place(&mut state, Coord::new(1, 0), PieceKind::Jade, Side::Square);
    place(&mut state, Coord::new(-1, 0), PieceKind::Ruby, Side::Square);
    place(&mut state, Coord::new(4, 0), PieceKind::Ruby, Side::Square);
    place(&mut state, Coord::new(5, 0), PieceKind::Pearl, Side::Circle);

    let launch = available_launches(&state, &rules, &board, Side::Square)
        .into_iter()
        .find(|o| o.launched_from == Coord::new(-1, 0) && o.targets.contains(&Coord::new(3, 0)))
        .unwrap();
    apply_action(
        &mut state,
        &rules,
        &board,
        Side::Square,
        Action::Launch {
            option: launch,
            target: Coord::new(3, 0),
        },
    )
    .unwrap();

    assert_eq!(state.turn().stage, TurnStage::PostLaunch);
    assert!(
        available_launches(&state, &rules, &board, Side::Square).is_empty(),
        "no launches should be offered once one has been used this turn"
    );
}

#[test]
fn acting_out_of_turn_is_rejected() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(
        &mut state,
        Coord::new(0, 0),
        PieceKind::Amalgam,
        Side::Circle,
    );

    let result = apply_action(
        &mut state,
        &rules,
        &board,
        Side::Circle,
        Action::Move {
            from: Coord::new(0, 0),
            to: Coord::new(0, 1),
        },
    );
    assert_eq!(
        result.unwrap_err(),
        TurnError::NotYourTurn {
            expected: Side::Square
        }
    );
}

#[test]
fn an_illegal_move_is_rejected_without_changing_state() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(
        &mut state,
        Coord::new(0, 0),
        PieceKind::Amalgam,
        Side::Square,
    );

    let result = apply_action(
        &mut state,
        &rules,
        &board,
        Side::Square,
        Action::Move {
            from: Coord::new(0, 0),
            to: Coord::new(5, 5),
        }, // far away, illegal
    );
    assert_eq!(result.unwrap_err(), TurnError::IllegalDestination);
    assert!(
        state.piece_at(Coord::new(0, 0)).is_some(),
        "piece should not have moved"
    );
    assert_eq!(state.turn().stage, TurnStage::Start);
}

#[test]
fn reaching_the_goal_ends_the_game() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(&mut state, Coord::new(0, 5), PieceKind::Void, Side::Square);
    // (0,6) is Square's goal coordinate (Circle's Amalgam start)

    let outcome = apply_action(
        &mut state,
        &rules,
        &board,
        Side::Square,
        Action::Move {
            from: Coord::new(0, 5),
            to: Coord::new(0, 6),
        },
    )
    .unwrap();

    assert_eq!(
        outcome.win,
        Some(WinResult {
            winner: Side::Square,
            method: WinMethod::ReachedGoal
        })
    );
    assert_eq!(state.phase(), Phase::GameOver);
    assert_eq!(state.last_win(), outcome.win);
}

#[test]
fn turn_number_increments_only_when_wrapping_back_to_the_first_side() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(
        &mut state,
        Coord::new(0, 0),
        PieceKind::Amalgam,
        Side::Square,
    );
    place(
        &mut state,
        Coord::new(0, 6),
        PieceKind::Amalgam,
        Side::Circle,
    );

    assert_eq!(state.turn_number(), 1);

    apply_action(
        &mut state,
        &rules,
        &board,
        Side::Square,
        Action::Move {
            from: Coord::new(0, 0),
            to: Coord::new(0, 1),
        },
    )
    .unwrap();
    assert_eq!(
        state.turn_number(),
        1,
        "still turn 1 -- circle hasn't moved yet"
    );
    assert_eq!(state.current_side(), Side::Circle);

    apply_action(
        &mut state,
        &rules,
        &board,
        Side::Circle,
        Action::Move {
            from: Coord::new(0, 6),
            to: Coord::new(0, 7),
        },
    )
    .unwrap();
    assert_eq!(
        state.turn_number(),
        2,
        "wrapped back to square -- turn 2 begins"
    );
    assert_eq!(state.current_side(), Side::Square);
}

#[test]
fn end_turn_can_be_used_to_skip_an_available_ability() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(&mut state, Coord::new(0, 0), PieceKind::Ruby, Side::Square);
    place(&mut state, Coord::new(2, 0), PieceKind::Ruby, Side::Square);
    place(&mut state, Coord::new(4, 0), PieceKind::Pearl, Side::Circle);

    apply_action(
        &mut state,
        &rules,
        &board,
        Side::Square,
        Action::Move {
            from: Coord::new(2, 0),
            to: Coord::new(1, 0),
        },
    )
    .unwrap();
    assert_eq!(
        state.turn().stage,
        TurnStage::PostPrimary,
        "fire should be available but not forced"
    );

    apply_action(&mut state, &rules, &board, Side::Square, Action::EndTurn).unwrap();
    assert_eq!(state.current_side(), Side::Circle);
    assert_eq!(state.turn().stage, TurnStage::Start);
}

#[test]
fn end_turn_is_rejected_at_the_very_start_of_a_turn() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(
        &mut state,
        Coord::new(0, 0),
        PieceKind::Amalgam,
        Side::Square,
    );

    let result = apply_action(&mut state, &rules, &board, Side::Square, Action::EndTurn);
    assert_eq!(result.unwrap_err(), TurnError::NotAPrimaryActionRightNow);
}

// ---- Resignation -----------------------------------------------------------

/// A playable position with material on both sides and Square to move.
fn resignable_position() -> GameState {
    let mut state = empty_state();
    place(&mut state, Coord::new(0, 0), PieceKind::Ruby, Side::Square);
    place(&mut state, Coord::new(2, 0), PieceKind::Ruby, Side::Square);
    place(&mut state, Coord::new(4, 0), PieceKind::Pearl, Side::Circle);
    state
}

/// Regression test for PREQ-04 (GUI spec `20_PREREQUISITES`): the engine had
/// no way for a game to end by resignation, only by `ReachedGoal` or
/// `Elimination`.
#[test]
fn either_side_may_resign_and_its_opponent_wins() {
    let rules = Rules::standard();
    let board = Board::standard();
    for resigning in [Side::Square, Side::Circle] {
        let mut state = resignable_position();
        let before = state.clone();

        let win = resign(&mut state, resigning).unwrap();

        assert_eq!(
            win,
            WinResult {
                winner: resigning.opposite(),
                method: WinMethod::Resignation
            }
        );
        assert_eq!(state.phase(), Phase::GameOver);
        assert_eq!(state.last_win(), Some(win));
        // Nothing else changes: the pieces, whose turn it was, the turn
        // context and the record of play all stay as they were.
        assert_eq!(state.pieces(), before.pieces());
        assert_eq!(state.current_side(), before.current_side());
        assert_eq!(state.turn_number(), before.turn_number());
        assert_eq!(state.turn(), before.turn());
        assert_eq!(state.history().len(), before.history().len());
        // And it is a state every loader accepts.
        assert_eq!(state.validate(&rules, &board), Ok(()));
    }
}

#[test]
fn a_side_may_resign_when_it_is_not_its_turn() {
    let mut state = resignable_position();
    assert_eq!(state.current_side(), Side::Square);

    let win = resign(&mut state, Side::Circle).unwrap();

    assert_eq!(win.winner, Side::Square);
    assert_eq!(
        state.current_side(),
        Side::Square,
        "resigning is not a move: it does not pass the turn"
    );
}

#[test]
fn resigning_mid_turn_keeps_the_turn_context_and_the_state_still_validates() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = resignable_position();
    apply_action(
        &mut state,
        &rules,
        &board,
        Side::Square,
        Action::Move {
            from: Coord::new(2, 0),
            to: Coord::new(1, 0),
        },
    )
    .unwrap();
    assert_eq!(
        state.turn().stage,
        TurnStage::PostPrimary,
        "this test leans on the turn staying open after the move"
    );
    let context = state.turn().clone();

    resign(&mut state, Side::Square).unwrap();

    assert_eq!(state.turn(), &context);
    assert_eq!(state.validate(&rules, &board), Ok(()));
}

#[test]
fn a_resigned_game_offers_nothing_and_accepts_nothing() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = resignable_position();
    let win = resign(&mut state, Side::Circle).unwrap();

    for side in [Side::Square, Side::Circle] {
        assert!(legal_actions(&state, &rules, &board, side).is_empty());
        assert_eq!(
            apply_action(&mut state, &rules, &board, side, Action::EndTurn).unwrap_err(),
            TurnError::GameAlreadyOver
        );
        assert_eq!(
            resign(&mut state, side).unwrap_err(),
            TurnError::GameAlreadyOver
        );
    }
    // The first result stands: resigning back cannot flip the winner.
    assert_eq!(state.last_win(), Some(win));
}

/// A search never resigns and never starts from a resigned game: a root must be
/// `Playing`, and a resignation leaves the game over (`AGENTS.md`,
/// "Resignation is for human players only").
#[test]
fn a_resigned_game_cannot_be_searched() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = resignable_position();
    // The same position is searchable until it is resigned, so the refusal
    // below is the resignation's doing, not the fixture's.
    assert!(SearchPosition::new(&state, &rules, &board).is_ok());

    resign(&mut state, Side::Square).unwrap();

    assert_eq!(
        SearchPosition::new(&state, &rules, &board).unwrap_err(),
        SearchPositionError::NotPlaying(Phase::GameOver)
    );
}

#[test]
fn a_game_won_on_the_board_cannot_be_resigned_over() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(&mut state, Coord::new(0, 5), PieceKind::Void, Side::Square);
    apply_action(
        &mut state,
        &rules,
        &board,
        Side::Square,
        Action::Move {
            from: Coord::new(0, 5),
            to: Coord::new(0, 6),
        }, // Square's goal
    )
    .unwrap();
    let win = state.last_win().expect("reaching the goal won the game");
    assert_eq!(win.method, WinMethod::ReachedGoal);

    assert_eq!(
        resign(&mut state, Side::Circle).unwrap_err(),
        TurnError::GameAlreadyOver
    );
    assert_eq!(
        state.last_win(),
        Some(win),
        "the board result is not overwritten"
    );
}

#[test]
fn resigning_before_play_begins_is_rejected_and_changes_nothing() {
    let rules = Rules::standard();
    let mut state = GameState::new(&rules);
    assert_eq!(state.phase(), Phase::Setup);

    assert_eq!(
        resign(&mut state, Side::Square).unwrap_err(),
        TurnError::GameNotInPlayPhase
    );
    assert_eq!(state.phase(), Phase::Setup);
    assert_eq!(state.last_win(), None);
}

/// A resignation is a result, like a win, not a recorded action: no history
/// entry, no notation. This pins that decision -- if resignation ever gains a
/// notation form, that is a grammar change to make on purpose, and this test
/// is where it will announce itself.
#[test]
fn a_resignation_is_a_result_not_a_recorded_action() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = resignable_position();
    apply_action(
        &mut state,
        &rules,
        &board,
        Side::Square,
        Action::Move {
            from: Coord::new(2, 0),
            to: Coord::new(1, 0),
        },
    )
    .unwrap();
    let notation_before = format_history(&state);
    let entries_before = state.history().len();
    assert!(
        entries_before > 0,
        "this test needs some history to preserve"
    );

    resign(&mut state, Side::Circle).unwrap();

    assert_eq!(state.history().len(), entries_before);
    assert_eq!(
        format_history(&state),
        notation_before,
        "the notation of a resigned game ends at its last real action"
    );
}

/// What replaying a game resigned partway through a turn gets: the same pieces,
/// with the turn closed as every canonical record closes its turn -- neither
/// the result nor the exact position the resignation left. Pinned because
/// `AGENTS.md` ("Resignation is a result, not an action") states it, and
/// because a mid-turn resignation is the ordinary case, not a corner.
#[test]
fn replaying_a_game_resigned_mid_turn_reaches_the_same_pieces_with_the_turn_closed() {
    let rules = Rules::standard();
    let board = Board::standard();
    let start = resignable_position();
    let mut played = start.clone();
    apply_action(
        &mut played,
        &rules,
        &board,
        Side::Square,
        Action::Move {
            from: Coord::new(2, 0),
            to: Coord::new(1, 0),
        },
    )
    .unwrap();
    assert_eq!(
        played.turn().stage,
        TurnStage::PostPrimary,
        "this test leans on the turn staying open after the move"
    );
    resign(&mut played, Side::Square).unwrap();

    let mut replayed = start;
    for record in format_history(&played) {
        apply_notation_record(&mut replayed, &rules, &board, &record).unwrap();
    }

    assert_eq!(replayed.pieces(), played.pieces());
    assert_eq!(
        replayed.phase(),
        Phase::Playing,
        "the result is not replayed"
    );
    assert_eq!(replayed.last_win(), None);
    assert_eq!(
        replayed.current_side(),
        Side::Circle,
        "the turn the resignation cut short is closed by the replay"
    );
    assert_ne!(replayed.position_hash(), played.position_hash());
}
