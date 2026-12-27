use amalgam_engine::{
    apply_notation_record, format_history, parse_record, Action, Board, Coord, GameState,
    NotationAction, NotationError, NotationRecord, Piece, PieceKind, Rules, Side,
};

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
fn parses_reference_move_and_elimination_shape() {
    let record = parse_record("1S:A(0,0)~(1,0)!pG(2,0)").unwrap();
    assert_eq!(
        record,
        NotationRecord::Turn {
            turn_number: 1,
            side: Side::Square,
            actions: vec![NotationAction::Move {
                kind: PieceKind::Amalgam,
                from: Coord::new(0, 0),
                to: Coord::new(1, 0),
                eliminations: vec![amalgam_engine::notation::NotationElimination {
                    kind: PieceKind::Pearl,
                    coord: Coord::new(2, 0),
                }],
            }],
        }
    );
}

#[test]
fn applies_notation_through_authoritative_move_and_attack_path() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(
        &mut state,
        Coord::new(0, 0),
        PieceKind::Amalgam,
        Side::Square,
    );
    place(&mut state, Coord::new(2, 0), PieceKind::Pearl, Side::Circle);
    place(&mut state, Coord::new(5, 0), PieceKind::Ruby, Side::Circle);

    let outcome =
        apply_notation_record(&mut state, &rules, &board, "1S:A(0,0)~(1,0)!pG(2,0)").unwrap();

    assert_eq!(outcome.len(), 1);
    assert!(state.piece_at(Coord::new(0, 0)).is_none());
    assert_eq!(
        state.piece_at(Coord::new(1, 0)).unwrap().kind,
        PieceKind::Amalgam
    );
    assert!(state.piece_at(Coord::new(2, 0)).is_none());
    assert_eq!(state.current_side(), Side::Circle);
}

#[test]
fn rejected_elimination_leaves_state_and_history_unchanged() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(
        &mut state,
        Coord::new(0, 0),
        PieceKind::Amalgam,
        Side::Square,
    );
    place(&mut state, Coord::new(2, 0), PieceKind::Pearl, Side::Circle);
    place(&mut state, Coord::new(5, 0), PieceKind::Ruby, Side::Circle);
    let before = state.clone();

    let result = apply_notation_record(&mut state, &rules, &board, "1S:A(0,0)~(1,0)");
    assert_eq!(result, Err(NotationError::EliminationMismatch));
    assert_eq!(state.pieces(), before.pieces());
    assert_eq!(state.current_side(), before.current_side());
    assert_eq!(state.history(), before.history());
}

#[test]
fn fire_uses_elimination_to_resolve_direction() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(&mut state, Coord::new(0, 0), PieceKind::Ruby, Side::Square);
    place(&mut state, Coord::new(1, 0), PieceKind::Ruby, Side::Square);
    place(&mut state, Coord::new(3, 0), PieceKind::Pearl, Side::Circle);
    place(&mut state, Coord::new(5, 0), PieceKind::Ruby, Side::Circle);

    apply_notation_record(&mut state, &rules, &board, "1S:#F(0,0)(1,0)!pG(3,0)").unwrap();

    assert!(state.piece_at(Coord::new(3, 0)).is_none());
    assert_eq!(state.current_side(), Side::Circle);
}

#[test]
fn fire_without_elimination_is_rejected() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(&mut state, Coord::new(0, 0), PieceKind::Ruby, Side::Square);
    place(&mut state, Coord::new(1, 0), PieceKind::Ruby, Side::Square);
    place(&mut state, Coord::new(3, 0), PieceKind::Pearl, Side::Circle);
    place(&mut state, Coord::new(5, 0), PieceKind::Ruby, Side::Circle);

    let result = apply_notation_record(&mut state, &rules, &board, "1S:#F(0,0)(1,0)");
    assert_eq!(result, Err(NotationError::MissingRequiredEliminations));
}

/// A wave's or sap's elimination list is written, and must be read back, in
/// the order the ability's area is walked -- not sorted, and not in the order
/// the pieces were placed. For a wave the list is what picks the option out of
/// a pair's two directions, so a saved game stops replaying if the walk order
/// ever changes. Both positions are built so the walk order differs from
/// coordinate order, which an accidental sort or reversal would restore.
#[test]
fn wave_and_sap_elimination_lists_follow_the_order_their_area_is_walked() {
    let rules = Rules::standard();
    let board = Board::standard();

    // A wave fired west from (0,0): rows run away from the pair, and within a
    // row the squares run from y=+2 down to y=-2. So the nearer (-2,0) comes
    // first, then (-3,1) before (-3,-1).
    let mut wave = empty_state();
    place(&mut wave, Coord::new(0, 0), PieceKind::Pearl, Side::Square);
    place(&mut wave, Coord::new(1, 0), PieceKind::Pearl, Side::Square);
    place(
        &mut wave,
        Coord::new(-3, -1),
        PieceKind::Amber,
        Side::Circle,
    );
    place(&mut wave, Coord::new(-3, 1), PieceKind::Ruby, Side::Circle);
    place(&mut wave, Coord::new(-2, 0), PieceKind::Pearl, Side::Circle);

    // A sap along x=0 amplified by the Void between its Ambers: the segment
    // first -- (0,3) -- then the flanking squares, each segment point's west
    // neighbour before its east one: (1,1), then (-1,2).
    let mut sap = empty_state();
    place(&mut sap, Coord::new(0, 0), PieceKind::Amber, Side::Square);
    place(&mut sap, Coord::new(0, 4), PieceKind::Amber, Side::Square);
    place(&mut sap, Coord::new(0, 2), PieceKind::Void, Side::Square);
    place(&mut sap, Coord::new(-1, 2), PieceKind::Amber, Side::Circle);
    place(&mut sap, Coord::new(0, 3), PieceKind::Ruby, Side::Circle);
    place(&mut sap, Coord::new(1, 1), PieceKind::Pearl, Side::Circle);

    let cases = [
        (
            wave,
            "1S:#W(0,0)(1,0)!pG(-2,0)rG(-3,1)aG(-3,-1)",
            "1S:#W(0,0)(1,0)!rG(-3,1)aG(-3,-1)pG(-2,0)",
            "1S:#W(0,0)(1,0)!aG(-3,-1)rG(-3,1)pG(-2,0)",
        ),
        (
            sap,
            "1S:#S+(0,0)(0,4)!rG(0,3)pG(1,1)aG(-1,2)",
            "1S:#S+(0,0)(0,4)!pG(1,1)aG(-1,2)rG(0,3)",
            "1S:#S+(0,0)(0,4)!aG(-1,2)rG(0,3)pG(1,1)",
        ),
    ];
    for (position, walked, flanks_or_rows_first, coordinate_order) in cases {
        // The engine writes the list in walk order...
        let mut played = position.clone();
        let action = match walked.contains("#W") {
            true => Action::Wave(
                amalgam_engine::available_waves(&played, &rules, &board, Side::Square)
                    .into_iter()
                    .next()
                    .expect("the position offers a wave"),
            ),
            false => Action::Sap(
                amalgam_engine::available_saps(&played, &rules, &board, Side::Square)
                    .into_iter()
                    .next()
                    .expect("the position offers a sap"),
            ),
        };
        amalgam_engine::apply_action(&mut played, &rules, &board, Side::Square, action).unwrap();
        assert_eq!(format_history(&played), vec![walked.to_string()]);

        // ...and reads that same record back to the same position.
        let mut replayed = position.clone();
        apply_notation_record(&mut replayed, &rules, &board, walked).unwrap();
        assert_eq!(replayed.pieces(), played.pieces());

        // The same pieces in any other order are not that record.
        for reordered in [flanks_or_rows_first, coordinate_order] {
            let mut state = position.clone();
            let result = apply_notation_record(&mut state, &rules, &board, reordered);
            assert_eq!(
                result,
                Err(NotationError::EliminationMismatch),
                "{reordered} must not replay"
            );
            assert_eq!(
                state.pieces(),
                position.pieces(),
                "a rejected record changes nothing"
            );
            assert_eq!(state.history(), position.history());
        }
    }
}

#[test]
fn canonical_history_round_trips_for_actions() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut first = empty_state();
    place(
        &mut first,
        Coord::new(0, 0),
        PieceKind::Amalgam,
        Side::Square,
    );
    place(&mut first, Coord::new(2, 0), PieceKind::Pearl, Side::Circle);
    place(&mut first, Coord::new(5, 0), PieceKind::Ruby, Side::Circle);

    let mut second = first.clone();

    amalgam_engine::apply_action(
        &mut first,
        &rules,
        &board,
        Side::Square,
        Action::Move {
            from: Coord::new(0, 0),
            to: Coord::new(1, 0),
        },
    )
    .unwrap();
    let history = format_history(&first);
    assert_eq!(history, vec!["1S:A(0,0)~(1,0)!pG(2,0)".to_string()]);

    apply_notation_record(&mut second, &rules, &board, &history[0]).unwrap();
    assert_eq!(first.pieces(), second.pieces());
    assert_eq!(first.current_side(), second.current_side());
    assert_eq!(first.turn_number(), second.turn_number());
    assert_eq!(format_history(&second), history);
}

#[test]
fn setup_history_formats_grouped_like_reference() {
    let rules = Rules::standard();
    let mut state = GameState::new(&rules);
    let square_region = rules.setup.placement_regions.get(&Side::Square).unwrap();
    let circle_region = rules.setup.placement_regions.get(&Side::Circle).unwrap();
    let mut sq = square_region.iter().copied().take(8);
    let mut ci = circle_region.iter().copied().take(8);
    for i in 0..16 {
        let side = state.current_side();
        let coord = if side == Side::Square {
            sq.next().unwrap()
        } else {
            ci.next().unwrap()
        };
        let kind = rules.pieces.gem_kinds[i / 4];
        amalgam_engine::setup::place_gem(&mut state, &rules, side, kind, coord).unwrap();
    }
    let history = format_history(&state);
    assert_eq!(history.len(), 2);
    assert!(history[0].starts_with("0S:"));
    assert!(history[1].starts_with("0C:"));
}

#[test]
fn parses_portal_move_as_move_not_swap() {
    let record = parse_record("1S:P(0,0)~(1,0)").unwrap();
    match record {
        NotationRecord::Turn { actions, .. } => assert!(matches!(
            actions.as_slice(),
            [NotationAction::Move {
                kind: PieceKind::Portal,
                ..
            }]
        )),
        _ => panic!("expected turn record"),
    }
}

#[test]
fn grouped_setup_records_replay_through_place_gem() {
    let rules = Rules::standard();
    let mut source = GameState::new(&rules);
    let mut sq = rules
        .setup
        .placement_regions
        .get(&Side::Square)
        .unwrap()
        .iter()
        .copied();
    let mut ci = rules
        .setup
        .placement_regions
        .get(&Side::Circle)
        .unwrap()
        .iter()
        .copied();
    for i in 0..16 {
        let side = source.current_side();
        let coord = if side == Side::Square {
            sq.next().unwrap()
        } else {
            ci.next().unwrap()
        };
        let kind = rules.pieces.gem_kinds[i / 4];
        amalgam_engine::setup::place_gem(&mut source, &rules, side, kind, coord).unwrap();
    }
    let notation = format_history(&source);
    let mut replay = GameState::new(&rules);
    let lines = notation.iter().map(String::as_str).collect::<Vec<_>>();
    amalgam_engine::apply_notation_records(&mut replay, &rules, &Board::standard(), &lines)
        .unwrap();
    assert_eq!(source.pieces(), replay.pieces());
    assert_eq!(source.phase(), replay.phase());
    assert_eq!(source.current_side(), replay.current_side());
    assert_eq!(format_history(&replay), notation);
}

#[test]
fn parses_all_canonical_ability_symbols_and_concatenation() {
    let record = parse_record(
        "1S:#F(0,0)(1,0)!pG(3,0)#W(2,0)(2,1)!rG(4,4)#S+(3,0)(3,2)!V(3,1)#LjG(4,0)~(5,0)!P(5,0)",
    )
    .unwrap();
    match record {
        NotationRecord::Turn { actions, .. } => {
            assert!(matches!(
                actions[0],
                NotationAction::Fire {
                    amplified: false,
                    ..
                }
            ));
            assert!(matches!(
                actions[1],
                NotationAction::Wave {
                    amplified: false,
                    ..
                }
            ));
            assert!(matches!(
                actions[2],
                NotationAction::Sap {
                    amplified: true,
                    ..
                }
            ));
            assert!(matches!(
                actions[3],
                NotationAction::Launch {
                    kind: PieceKind::Jade,
                    amplified: false,
                    ..
                }
            ));
        }
        _ => panic!("expected turn record"),
    }
}

#[test]
fn action_history_can_be_formatted_from_a_save_anchor() {
    use amalgam_engine::{format_history_since, Board, GameState, Rules, Side};
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = GameState::from_position(
        &board,
        [
            (
                amalgam_engine::Coord::new(0, 0),
                amalgam_engine::Piece::new(amalgam_engine::PieceKind::Ruby, Side::Square),
            ),
            (
                amalgam_engine::Coord::new(1, 0),
                amalgam_engine::Piece::new(amalgam_engine::PieceKind::Ruby, Side::Square),
            ),
            (
                amalgam_engine::Coord::new(3, 0),
                amalgam_engine::Piece::new(amalgam_engine::PieceKind::Pearl, Side::Circle),
            ),
        ],
        Side::Square,
    )
    .unwrap();
    let anchor = state.history().len();
    amalgam_engine::apply_notation_record(&mut state, &rules, &board, "1S:#F(0,0)(1,0)!pG(3,0)")
        .unwrap();
    let records = format_history_since(&state, anchor);
    assert_eq!(records, vec!["1S:#F(0,0)(1,0)!pG(3,0)".to_owned()]);
}

#[test]
fn notation_record_ends_turn_when_optional_follow_up_is_unused() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut state = empty_state();
    place(&mut state, Coord::new(0, 0), PieceKind::Ruby, Side::Square);
    place(&mut state, Coord::new(2, 0), PieceKind::Ruby, Side::Square);
    place(&mut state, Coord::new(4, 0), PieceKind::Pearl, Side::Circle);

    let preview =
        amalgam_engine::preview_notation_record(&state, &rules, &board, "1S:rG(2,0)~(1,0)")
            .unwrap();
    assert!(preview.requires_confirmation());
    assert!(preview.unused_follow_up_actions > 0);

    let mut applied = state.clone();
    amalgam_engine::apply_notation_record(&mut applied, &rules, &board, "1S:rG(2,0)~(1,0)")
        .unwrap();
    assert_eq!(applied.current_side(), Side::Circle);
    assert_eq!(applied.turn().stage, amalgam_engine::TurnStage::Start);
}
