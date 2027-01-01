//! Tactics the planning bot must keep finding. Each file in `puzzles/` is a
//! scenario named `NN-GOAL-slug.json`; the side to move must:
//!
//! - `win`: win at once;
//! - `win2`: leave a position where it wins next turn whatever the reply;
//! - `win3`: the same, one turn further off;
//! - `stop`: leave the opponent no immediate win;
//! - `stop2`: leave the opponent neither that nor a forced win in two;
//! - `gain`: come out furthest ahead on material after the best reply.
//!
//! A game lost to the owner becomes a puzzle here, so it is not lost twice.

use std::path::{Path, PathBuf};

use amalgam_engine::{
    turn, Board, Coord, GameState, Piece, PieceKind, Rules, SearchPosition, Side,
};
use amalgam_scenarios::ScenarioDocument;
use amalgam_strategy::knowledge::value;
use amalgam_strategy::turns::{enumerate_turns, Turn};
use amalgam_strategy::wins::{forced_win_in_two, winning_turn};
use amalgam_strategy::Strategist;

type Pieces = Vec<(Coord, Piece)>;

fn sorted(mut pieces: Pieces) -> Pieces {
    pieces.sort_by_key(|(at, _)| (at.x, at.y));
    pieces
}

struct Puzzle {
    name: String,
    goal: String,
    state: GameState,
}

fn puzzles(rules: &Rules, board: &Board) -> Vec<Puzzle> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("puzzles");
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder)
        .expect("puzzles")
        .map(|entry| entry.expect("entry").path())
        .collect();
    files.sort();
    files
        .into_iter()
        .map(|path| {
            let name = path
                .file_stem()
                .expect("name")
                .to_string_lossy()
                .into_owned();
            let goal = name.split('-').nth(1).expect("NN-GOAL-slug").to_owned();
            let state = ScenarioDocument::from_path(&path)
                .and_then(|doc| doc.to_game_state_with_rules(board, rules))
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            Puzzle { name, goal, state }
        })
        .collect()
}

/// Two enemy pieces no real game can leave like this. A piece removes the
/// enemies beside it when it arrives (only a Void or a Portal can remove a
/// Portal), and a Portal removes enemy Portals along golden lines.
fn impossible_pair(board: &Board, pieces: &[(Coord, Piece)]) -> Option<(Coord, Coord)> {
    let portal = |p: &Piece| p.kind == PieceKind::Portal;
    for (i, (a, p)) in pieces.iter().enumerate() {
        for (b, q) in &pieces[i + 1..] {
            if p.side == q.side || portal(p) != portal(q) {
                continue;
            }
            let adjacent = (a.x - b.x).abs() <= 1 && (a.y - b.y).abs() <= 1;
            if adjacent || (portal(p) && board.golden_line_neighbors(*a).contains(b)) {
                return Some((*a, *b));
            }
        }
    }
    None
}

fn turns_of(state: &GameState, rules: &Rules, board: &Board) -> Vec<Turn> {
    let mut position = SearchPosition::new(state, rules, board).expect("playable");
    enumerate_turns(&mut position)
}

fn after(board: &Board, turn: &Turn, to_move: Side) -> GameState {
    GameState::from_position(board, turn.pieces.iter().copied(), to_move).expect("legal")
}

/// Whatever the reply, I then win at once, or (`more`) force it a turn later.
fn forces(turn: &Turn, me: Side, more: bool, rules: &Rules, board: &Board) -> bool {
    if let Some(win) = turn.win {
        return win.winner == me;
    }
    let theirs = after(board, turn, me.opposite());
    let mut replies = turns_of(&theirs, rules, board);
    replies.sort_by_key(|r| r.pieces.len());
    replies.iter().all(|reply| match reply.win {
        Some(win) => win.winner == me,
        None => {
            let mine = after(board, reply, me);
            winning_turn(&mine, rules, board).is_some()
                || (more && forced_win_in_two(&mine, rules, board).is_some())
        }
    })
}

fn stops(turn: &Turn, me: Side, deeper: bool, rules: &Rules, board: &Board) -> bool {
    if let Some(win) = turn.win {
        return win.winner == me;
    }
    let theirs = after(board, turn, me.opposite());
    winning_turn(&theirs, rules, board).is_none()
        && (!deeper || forced_win_in_two(&theirs, rules, board).is_none())
}

fn worth(pieces: &[(Coord, Piece)], side: Side) -> f32 {
    pieces
        .iter()
        .filter(|(_, p)| p.side == side)
        .map(|(_, p)| value(p.kind))
        .sum()
}

/// Enemy material this turn removes, less the most they can remove back.
fn net_gain(turn: &Turn, start: &[(Coord, Piece)], me: Side, rules: &Rules, board: &Board) -> f32 {
    if let Some(win) = turn.win {
        return if win.winner == me { 1.0e6 } else { -1.0e6 };
    }
    let took = worth(start, me.opposite()) - worth(&turn.pieces, me.opposite());
    let lost = worth(start, me) - worth(&turn.pieces, me);
    let theirs = after(board, turn, me.opposite());
    let reply = turns_of(&theirs, rules, board)
        .iter()
        .map(|r| match r.win {
            Some(win) if win.winner != me => 1.0e6,
            _ => worth(&turn.pieces, me) - worth(&r.pieces, me),
        })
        .fold(0.0f32, f32::max);
    took - lost - reply
}

#[test]
fn every_puzzle_position_could_happen_in_a_game() {
    let (rules, board) = (Rules::standard(), Board::standard());
    for puzzle in puzzles(&rules, &board) {
        let pieces: Pieces = puzzle
            .state
            .pieces()
            .iter()
            .map(|(a, p)| (*a, *p))
            .collect();
        assert_eq!(
            impossible_pair(&board, &pieces),
            None,
            "{}: these enemies cannot stand side by side",
            puzzle.name
        );
    }
}

#[test]
fn the_planning_bot_solves_every_puzzle() {
    let (rules, board) = (Rules::standard(), Board::standard());
    for Puzzle { name, goal, state } in puzzles(&rules, &board) {
        let me = state.current_side();
        let start: Pieces = state.pieces().iter().map(|(a, p)| (*a, *p)).collect();

        let choice = Strategist::default().choose_turn(&state, &rules, &board);
        let mut played = state.clone();
        for action in &choice.actions {
            turn::apply_action(&mut played, &rules, &board, me, action.clone()).expect("legal");
        }
        let reached = sorted(played.pieces().iter().map(|(a, p)| (*a, *p)).collect());

        let turns = turns_of(&state, &rules, &board);
        let mine = turns
            .iter()
            .find(|t| sorted(t.pieces.clone()) == reached)
            .unwrap_or_else(|| panic!("{name}: the bot's turn is a turn"));
        let solved = match goal.as_str() {
            "win" => mine.win.is_some_and(|w| w.winner == me),
            "win2" => forces(mine, me, false, &rules, &board),
            "win3" => forces(mine, me, true, &rules, &board),
            "stop" => stops(mine, me, false, &rules, &board),
            "stop2" => stops(mine, me, true, &rules, &board),
            "gain" => {
                let got = net_gain(mine, &start, me, &rules, &board);
                turns
                    .iter()
                    .all(|t| net_gain(t, &start, me, &rules, &board) <= got)
            }
            other => panic!("{name}: unknown goal {other}"),
        };
        assert!(solved, "{name}: played {:?}", choice.actions);
    }
}
