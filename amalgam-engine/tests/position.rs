use amalgam_engine::{
    available_fires, available_launches, available_moves, available_saps, available_swaps,
    available_waves, legal_actions, resign, Action, Board, Coord, GameState, HistoryAction,
    HistoryEntry, Phase, Piece, PieceKind, PositionError, Rules, Side, TurnStage,
};

#[test]
fn position_constructor_creates_a_start_of_turn_playing_state() {
    let board = Board::standard();
    let state = GameState::from_position(
        &board,
        vec![(Coord::new(0, 0), Piece::new(PieceKind::Ruby, Side::Square))],
        Side::Square,
    )
    .unwrap();

    assert_eq!(state.phase(), amalgam_engine::Phase::Playing);
    assert_eq!(state.current_side(), Side::Square);
    assert_eq!(state.turn_number(), 1);
    assert!(matches!(
        state.turn().stage,
        amalgam_engine::TurnStage::Start
    ));
    assert!(state.history().is_empty());
}

#[test]
fn position_constructor_rejects_off_board_coordinates() {
    let board = Board::standard();
    let err = GameState::from_position(
        &board,
        vec![(
            Coord::new(999, 999),
            Piece::new(PieceKind::Ruby, Side::Square),
        )],
        Side::Square,
    )
    .unwrap_err();
    assert_eq!(err, PositionError::OffBoard(Coord::new(999, 999)));
}

#[test]
fn position_constructor_rejects_duplicate_coordinates() {
    let board = Board::standard();
    let err = GameState::from_position(
        &board,
        vec![
            (Coord::new(0, 0), Piece::new(PieceKind::Ruby, Side::Square)),
            (Coord::new(0, 0), Piece::new(PieceKind::Pearl, Side::Circle)),
        ],
        Side::Square,
    )
    .unwrap_err();
    assert_eq!(err, PositionError::DuplicateCoord(Coord::new(0, 0)));
}

#[test]
fn position_hash_ignores_history_but_changes_with_rules_state() {
    let board = Board::standard();
    let mut a = GameState::from_position(
        &board,
        vec![
            (Coord::new(0, 0), Piece::new(PieceKind::Ruby, Side::Square)),
            (Coord::new(1, 0), Piece::new(PieceKind::Ruby, Side::Square)),
        ],
        Side::Square,
    )
    .unwrap();
    let b = a.clone();
    assert_eq!(a.position_hash(), b.position_hash());

    let c = GameState::from_position(
        &board,
        vec![
            (Coord::new(1, 0), Piece::new(PieceKind::Ruby, Side::Square)),
            (Coord::new(0, 0), Piece::new(PieceKind::Ruby, Side::Square)),
        ],
        Side::Square,
    )
    .unwrap();
    assert_eq!(a.position_hash(), c.position_hash());

    a.editor_push_history(HistoryEntry::Action {
        turn_number: 1,
        side: Side::Square,
        action: HistoryAction::Move {
            kind: PieceKind::Ruby,
            from: Coord::new(0, 0),
            to: Coord::new(0, 1),
            eliminated: Vec::new(),
        },
    });
    assert_eq!(a.position_hash(), b.position_hash());

    a.editor_set_piece(Coord::new(0, 1), Piece::new(PieceKind::Ruby, Side::Square));
    a.editor_remove_piece(Coord::new(0, 0));
    assert_ne!(a.position_hash(), b.position_hash());
}

/// How a game ended is part of the replay identity: the same pieces, finished
/// by each side resigning, are three different positions to `position_hash` --
/// the live one and the two results. (Resignation is the one method no
/// arrangement of the pieces explains, so only the recorded result can tell
/// these apart.)
#[test]
fn position_hash_tells_a_resignation_from_the_position_it_ended_and_from_the_other_side_resigning()
{
    let board = Board::standard();
    let live = GameState::from_position(
        &board,
        vec![
            (Coord::new(0, 0), Piece::new(PieceKind::Ruby, Side::Square)),
            (Coord::new(4, 0), Piece::new(PieceKind::Pearl, Side::Circle)),
        ],
        Side::Square,
    )
    .unwrap();
    let mut square_resigned = live.clone();
    resign(&mut square_resigned, Side::Square).unwrap();
    let mut circle_resigned = live.clone();
    resign(&mut circle_resigned, Side::Circle).unwrap();

    assert_ne!(live.position_hash(), square_resigned.position_hash());
    assert_ne!(live.position_hash(), circle_resigned.position_hash());
    assert_ne!(
        square_resigned.position_hash(),
        circle_resigned.position_hash()
    );
}

#[test]
fn rules_carry_a_stable_identity_for_scoping_a_position_hash() {
    // position_hash() is a *position* identity, not a *ruleset* identity
    // (see its doc comment). Rules::id is the other half: a search table
    // or replay comparison should key on (rules.id, state.position_hash()),
    // never position_hash() alone, once more than one ruleset exists.
    let rules = Rules::standard();
    assert_eq!(rules.id, "standard-v1");
    assert_eq!(
        rules.id,
        Rules::standard().id,
        "the identifier must be stable across construction"
    );
}

#[test]
fn legal_actions_is_the_complete_atomic_action_boundary() {
    let rules = Rules::standard();
    let board = Board::standard();
    let state = GameState::from_position(
        &board,
        vec![
            (Coord::new(0, 0), Piece::new(PieceKind::Ruby, Side::Square)),
            (Coord::new(1, 0), Piece::new(PieceKind::Ruby, Side::Square)),
            (
                Coord::new(0, 6),
                Piece::new(PieceKind::Amalgam, Side::Circle),
            ),
        ],
        Side::Square,
    )
    .unwrap();

    let actions = legal_actions(&state, &rules, &board, Side::Square);
    assert!(actions
        .iter()
        .any(|action| matches!(action, Action::Move { .. })));
    // Circle has a piece that can move, so what leaves its list empty is that
    // it is not Circle's turn -- not that Circle has nothing to move.
    assert!(!available_moves(&state, &rules, &board, Side::Circle).is_empty());
    assert!(legal_actions(&state, &rules, &board, Side::Circle).is_empty());
}

#[test]
fn position_hash_ignores_the_shared_turn_counter() {
    // The turn counter tracks how many rounds have elapsed, not a property
    // of the position itself -- two decision points with identical pieces,
    // side-to-move, and turn stage are "the same position" for replay and
    // transposition purposes even if they were reached on different turns.
    let board = Board::standard();
    let a = GameState::from_position(
        &board,
        vec![(Coord::new(0, 0), Piece::new(PieceKind::Ruby, Side::Square))],
        Side::Square,
    )
    .unwrap();
    let mut b = a.clone();
    b.editor_set_turn_number(a.turn_number() + 41);

    assert_ne!(a.turn_number(), b.turn_number());
    assert_eq!(a.position_hash(), b.position_hash());
}

#[test]
fn position_hash_agrees_regardless_of_how_a_playing_position_was_reached() {
    // A Playing-phase position loaded directly (e.g. from a saved
    // scenario) must hash identically to the same final position reached
    // by actually completing the setup phase move by move. Before this
    // fix, `setup.step`/`setup.placed` leaked into the hash unconditionally,
    // so these two equivalent positions hashed differently purely because
    // of which constructor produced them.
    let rules = Rules::standard();
    let board = Board::standard();

    let mut played = GameState::new(&rules);
    let square_region = rules.setup.placement_regions.get(&Side::Square).unwrap();
    let circle_region = rules.setup.placement_regions.get(&Side::Circle).unwrap();
    let mut sq = square_region.iter().copied();
    let mut ci = circle_region.iter().copied();
    for i in 0..16 {
        let side = played.current_side();
        let coord = if side == Side::Square {
            sq.next().unwrap()
        } else {
            ci.next().unwrap()
        };
        let kind = rules.pieces.gem_kinds[i / 4];
        amalgam_engine::setup::place_gem(&mut played, &rules, side, kind, coord).unwrap();
    }
    assert_eq!(
        played.phase(),
        Phase::Playing,
        "setup should have completed after 16 placements"
    );

    let loaded = GameState::from_position(
        &board,
        played
            .pieces()
            .iter()
            .map(|(&coord, &piece)| (coord, piece)),
        played.current_side(),
    )
    .unwrap();

    assert_eq!(
        played.position_hash(),
        loaded.position_hash(),
        "the same final position must hash the same whether it was played into or loaded directly"
    );
}

#[test]
fn legal_actions_output_is_deterministic_regardless_of_construction_order() {
    let rules = Rules::standard();
    let board = Board::standard();

    let forward = vec![
        (Coord::new(0, 0), Piece::new(PieceKind::Ruby, Side::Square)),
        (Coord::new(1, 0), Piece::new(PieceKind::Ruby, Side::Square)),
        (Coord::new(3, 0), Piece::new(PieceKind::Pearl, Side::Circle)),
    ];
    let mut reversed = forward.clone();
    reversed.reverse();

    let a = GameState::from_position(&board, forward, Side::Square).unwrap();
    let b = GameState::from_position(&board, reversed, Side::Square).unwrap();

    let actions_a = legal_actions(&a, &rules, &board, Side::Square);
    let actions_b = legal_actions(&b, &rules, &board, Side::Square);
    assert_eq!(
        actions_a, actions_b,
        "the identical position, built by inserting the same pieces in a different order, must produce an identical action list in the same order"
    );

    // A repeated query of the same unchanged state must agree with itself too.
    assert_eq!(actions_a, legal_actions(&a, &rules, &board, Side::Square));
}

#[test]
fn legal_actions_count_matches_the_sum_of_every_available_category() {
    fn assert_matches_sum(state: &GameState, rules: &Rules, board: &Board, side: Side) {
        let moves = available_moves(state, rules, board, side).len();
        let swaps = available_swaps(state, rules, board, side).len();
        let fires = available_fires(state, rules, board, side).len();
        let waves = available_waves(state, rules, board, side).len();
        let saps = available_saps(state, rules, board, side).len();
        let launch_targets: usize = available_launches(state, rules, board, side)
            .iter()
            .map(|option| option.targets.len())
            .sum();
        let end_turn = if state.phase() == Phase::Playing
            && state.current_side() == side
            && !matches!(state.turn().stage, TurnStage::Start)
        {
            1
        } else {
            0
        };

        let expected = moves + swaps + fires + waves + saps + launch_targets + end_turn;
        let actual = legal_actions(state, rules, board, side).len();
        assert_eq!(
            actual, expected,
            "legal_actions() must equal the sum of every available_* category, with Launch expanded per target"
        );
    }

    let rules = Rules::standard();
    let board = Board::standard();

    // A quiet position: only ordinary moves are on offer.
    let quiet = GameState::from_position(
        &board,
        vec![
            (Coord::new(0, 0), Piece::new(PieceKind::Ruby, Side::Square)),
            (Coord::new(3, 0), Piece::new(PieceKind::Pearl, Side::Circle)),
        ],
        Side::Square,
    )
    .unwrap();
    assert_matches_sum(&quiet, &rules, &board, Side::Square);

    // Two adjacent rubies form a live fire pair, so Fire is also on
    // offer alongside ordinary moves -- this exercises an ability branch
    // that the original completeness test never touched.
    let with_fire = GameState::from_position(
        &board,
        vec![
            (Coord::new(0, 0), Piece::new(PieceKind::Ruby, Side::Square)),
            (Coord::new(1, 0), Piece::new(PieceKind::Ruby, Side::Square)),
            (Coord::new(4, 0), Piece::new(PieceKind::Pearl, Side::Circle)),
        ],
        Side::Square,
    )
    .unwrap();
    assert!(
        !available_fires(&with_fire, &rules, &board, Side::Square).is_empty(),
        "expected this position to actually exercise the fire branch"
    );
    assert_matches_sum(&with_fire, &rules, &board, Side::Square);
}
