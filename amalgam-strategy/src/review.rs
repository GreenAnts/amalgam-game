//! Recorded games: the file format, and a pass over one that points at where it
//! turned. It flags a win that was missed, a win that was handed over, and
//! material a search shows was thrown away or left behind. It judges pieces and
//! wins only, never plans or position, so a quiet game that drifts into a bad
//! shape gets no flag.

use amalgam_ai::{search, BasicEvaluator, Depth, Score, ScoreKind, SearchConfig, Weights};
use amalgam_engine::{
    apply_notation_record, apply_notation_records, turn, Action, Board, GameState, Phase, Piece,
    Rules, SearchPosition, Side,
};
use amalgam_scenarios::ScenarioDocument;

use crate::text::{actions_text, letter};
use crate::turns::enumerate_turns;
use crate::wins::winning_turn;

/// A turn that ends up this much material behind the best one is flagged. A gem
/// is worth 100.
const FAR_WORSE: i64 = 80;

/// Pieces and wins only. The Void's walk to goal is left out: a search that
/// counts it prefers pulling the Void forward to almost anything else.
fn judge_of_material() -> BasicEvaluator {
    BasicEvaluator::new(Weights {
        goal_progress_per_step: 0,
        ..Weights::default()
    })
}

/// A game as text: the scenario it started from, if it did not start at setup,
/// then one canonical record a line. `:history PATH` writes this.
pub fn game_file_text(
    start: Option<&ScenarioDocument>,
    records: &[String],
) -> Result<String, String> {
    let mut text = String::new();
    let from_setup = records
        .iter()
        .any(|r| r.starts_with("0S:") || r.starts_with("0C:"));
    if let (Some(start), false) = (start, from_setup) {
        text.push_str(&start.to_json_pretty().map_err(|e| e.to_string())?);
        text.push('\n');
    }
    for record in records {
        text.push_str(record);
        text.push('\n');
    }
    Ok(text)
}

/// A recorded game: where play began, and one record for each turn since.
pub struct GameFile {
    pub start: GameState,
    pub turns: Vec<String>,
}

fn is_record(line: &str) -> bool {
    let rest = line.trim_start_matches(|c: char| c.is_ascii_digit());
    rest.len() < line.len() && (rest.starts_with("S:") || rest.starts_with("C:"))
}

impl GameFile {
    /// Reads [`game_file_text`], or text pasted from a terminal or the Replay
    /// workbench: lines that are neither a record nor part of the scenario are
    /// ignored. `start` is the position to use if the text gives none.
    pub fn parse(
        text: &str,
        start: Option<GameState>,
        rules: &Rules,
        board: &Board,
    ) -> Result<GameFile, String> {
        let mut setup = Vec::new();
        let mut turns = Vec::new();
        let mut scenario = String::new();
        let mut in_scenario = false;
        for line in text.lines() {
            // A pasted terminal line may still carry its prompt.
            let bare = line.trim_start_matches(['>', ' ']).trim_end();
            if bare.starts_with("0S:") || bare.starts_with("0C:") {
                setup.push(bare);
                in_scenario = false;
            } else if is_record(bare) {
                turns.push(bare.to_owned());
                in_scenario = false;
            } else {
                in_scenario |= scenario.is_empty() && bare.starts_with('{');
                if in_scenario {
                    scenario.push_str(line);
                    scenario.push('\n');
                }
            }
        }
        let start = if !setup.is_empty() {
            let mut state = GameState::new(rules);
            apply_notation_records(&mut state, rules, board, &setup)
                .map_err(|e| format!("setup records: {e:?}"))?;
            state
        } else if !scenario.is_empty() {
            ScenarioDocument::from_json_str(&scenario)
                .and_then(|doc| doc.to_game_state_with_rules(board, rules))
                .map_err(|e| format!("start position: {e}"))?
        } else {
            start.ok_or("no start position: neither setup records nor a scenario")?
        };
        Ok(GameFile { start, turns })
    }

    /// The position after the first `count` turns.
    pub fn position_after(
        &self,
        count: usize,
        rules: &Rules,
        board: &Board,
    ) -> Result<GameState, String> {
        let mut state = self.start.clone();
        for (n, record) in self.turns.iter().take(count).enumerate() {
            apply_notation_record(&mut state, rules, board, record)
                .map_err(|e| format!("turn record {} ({record}): {e:?}", n + 1))?;
        }
        Ok(state)
    }
}

#[derive(Debug, Clone)]
pub struct Finding {
    /// Which turn record, counting from 1.
    pub turn: usize,
    pub side: Side,
    pub record: String,
    pub what: String,
}

#[derive(Debug, Clone)]
pub struct Review {
    pub turns: usize,
    pub result: String,
    /// One line for each turn that removed pieces.
    pub captures: Vec<String>,
    pub findings: Vec<Finding>,
}

fn lost_pieces(before: &GameState, after: &GameState) -> String {
    let mut left: Vec<Piece> = after.pieces().values().copied().collect();
    let mut lost = Vec::new();
    for piece in before.pieces().values() {
        match left.iter().position(|p| p == piece) {
            Some(i) => {
                left.swap_remove(i);
            }
            None => lost.push(letter(*piece)),
        }
    }
    lost.sort_unstable();
    lost.into_iter().collect()
}

/// The search's score of a position, for the side to move there, and the
/// action it would play.
fn searched(
    state: &GameState,
    rules: &Rules,
    board: &Board,
    depth: u32,
) -> Option<(Score, Option<Action>)> {
    let mut position = SearchPosition::new(state, rules, board).ok()?;
    let config = SearchConfig::new(Depth::new(depth)?);
    let found = search(&mut position, &judge_of_material(), config).ok()?;
    Some((found.score, found.best_action))
}

fn value(state: &GameState, rules: &Rules, board: &Board, depth: u32) -> Option<i64> {
    let (score, _) = searched(state, rules, board, depth)?;
    Some(match score.kind() {
        ScoreKind::Heuristic(e) => i64::from(e.get()),
        ScoreKind::Win { in_actions } => 10_000_000 - i64::from(in_actions),
        ScoreKind::Loss { in_actions } => i64::from(in_actions) - 10_000_000,
    })
}

/// The whole turn the search would play.
fn best_turn(state: &GameState, rules: &Rules, board: &Board, depth: u32) -> Vec<Action> {
    let side = state.current_side();
    let mut now = state.clone();
    let mut actions = Vec::new();
    while now.phase() == Phase::Playing && now.current_side() == side {
        let Some(action) = searched(&now, rules, board, depth).and_then(|(_, a)| a) else {
            break;
        };
        if turn::apply_action(&mut now, rules, board, side, action.clone()).is_err() {
            break;
        }
        actions.push(action);
    }
    actions
}

/// What, if anything, was wrong with going from `before` to `after`.
fn judge(
    before: &GameState,
    after: &GameState,
    rules: &Rules,
    board: &Board,
    depth: u32,
) -> Option<String> {
    let side = before.current_side();
    if after.last_win().is_some_and(|w| w.winner == side) {
        return None;
    }
    if let Some(win) = winning_turn(before, rules, board) {
        return Some(format!("missed a win: {}", actions_text(&win)));
    }
    if after.phase() != Phase::Playing {
        return Some("handed the game to the opponent".to_owned());
    }
    if winning_turn(after, rules, board).is_some() {
        let mut position = SearchPosition::new(before, rules, board).ok()?;
        let turns = enumerate_turns(&mut position);
        let safe: Vec<_> = turns
            .iter()
            .filter(|t| match t.win {
                Some(w) => w.winner == side,
                None => GameState::from_position(board, t.pieces.iter().copied(), side.opposite())
                    .is_ok_and(|s| winning_turn(&s, rules, board).is_none()),
            })
            .collect();
        return Some(match safe.first() {
            Some(t) => format!(
                "allowed a win; {} of {} turns would have stopped it, e.g. {}",
                safe.len(),
                turns.len(),
                actions_text(&t.actions)
            ),
            None => "could no longer stop a win".to_owned(),
        });
    }
    if depth < 2 {
        return None;
    }
    let best = value(before, rules, board, depth)?;
    let played = -value(after, rules, board, depth - 1)?;
    (best - played >= FAR_WORSE).then(|| {
        let better = actions_text(&best_turn(before, rules, board, depth));
        let size = if best > 1_000_000 {
            "gave up a forced win".to_owned()
        } else if played < -1_000_000 {
            "walked into a forced loss".to_owned()
        } else {
            format!("cost material ({} points, a gem is 100)", best - played)
        };
        format!("{size} (search prefers {better})")
    })
}

/// Go through `game` with a search `depth` completed turns deep.
pub fn review(game: &GameFile, rules: &Rules, board: &Board, depth: u32) -> Result<Review, String> {
    let mut state = game.start.clone();
    let mut captures = Vec::new();
    let mut findings = Vec::new();
    for (n, record) in game.turns.iter().enumerate() {
        let before = state.clone();
        let side = before.current_side();
        apply_notation_record(&mut state, rules, board, record)
            .map_err(|e| format!("turn record {} ({record}): {e:?}", n + 1))?;
        let lost = lost_pieces(&before, &state);
        if !lost.is_empty() {
            captures.push(format!("turn {} {side:?}: removed {lost}", n + 1));
        }
        if let Some(what) = judge(&before, &state, rules, board, depth) {
            findings.push(Finding {
                turn: n + 1,
                side,
                record: record.clone(),
                what,
            });
        }
    }
    let result = match state.last_win() {
        Some(w) => format!("{:?} won ({:?})", w.winner, w.method),
        None => "unfinished".to_owned(),
    };
    Ok(Review {
        turns: game.turns.len(),
        result,
        captures,
        findings,
    })
}
