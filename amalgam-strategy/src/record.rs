//! Play a game turn by turn between two choosers, keeping what each side lost
//! and what it said it was doing.

use amalgam_ai::{search, BasicEvaluator, Depth, SearchConfig};
use amalgam_engine::{
    format_history, turn, Action, Board, GameState, Phase, Rules, SearchPosition, Side, TurnStage,
    WinMethod,
};

use crate::planner::{PlannerBot, PlannerConfig};
use crate::text::{actions_text, letter};

/// What a bot says about the turn it chose.
#[derive(Default, Clone)]
pub struct Intent {
    pub note: String,
}

/// Anything that can choose a whole turn.
pub trait TurnChooser {
    fn turn(&mut self, state: &GameState, rules: &Rules, board: &Board) -> (Vec<Action>, Intent);
}

/// `amalgam-ai`'s search with its own evaluator: the bot `:bot` plays, and the
/// yardstick the planning bot is measured against.
pub struct SearchBot {
    pub depth: u32,
}

impl TurnChooser for SearchBot {
    fn turn(&mut self, state: &GameState, rules: &Rules, board: &Board) -> (Vec<Action>, Intent) {
        let me = state.current_side();
        let mut now = state.clone();
        let mut actions = Vec::new();
        while now.phase() == Phase::Playing && now.current_side() == me {
            let Some(action) = search_action(&now, rules, board, self.depth) else {
                break;
            };
            turn::apply_action(&mut now, rules, board, me, action.clone()).expect("legal");
            actions.push(action);
        }
        (actions, Intent::default())
    }
}

/// The search's choice of one action.
fn search_action(state: &GameState, rules: &Rules, board: &Board, depth: u32) -> Option<Action> {
    let mut position = SearchPosition::new(state, rules, board).ok()?;
    let config = SearchConfig::new(Depth::new(depth)?);
    search(&mut position, &BasicEvaluator::default(), config)
        .ok()?
        .best_action
}

/// A bot by name: `planner`, `planner@N` (planning with an N-turn search) or
/// `dN` (the plain search at depth N).
pub fn bot(name: &str, seed: u64) -> Option<Box<dyn TurnChooser>> {
    if let Some(rest) = name.strip_prefix("planner") {
        let search = match rest.strip_prefix('@') {
            Some(depth) => depth.parse().ok()?,
            None if rest.is_empty() => 0,
            None => return None,
        };
        let config = PlannerConfig {
            search,
            ..PlannerConfig::default()
        };
        return Some(Box::new(PlannerBot::new(config, seed)));
    }
    let depth: u32 = name.strip_prefix('d')?.parse().ok()?;
    (depth > 0).then(|| Box::new(SearchBot { depth }) as Box<dyn TurnChooser>)
}

pub struct Ply {
    pub side: Side,
    pub text: String,
    /// Letters of the mover's opponent's pieces this turn removed, then the
    /// mover's own.
    pub lost: String,
    pub note: String,
}

pub struct Record {
    pub plies: Vec<Ply>,
    /// Canonical notation for the whole game, one record per turn.
    pub history: Vec<String>,
    /// `None` if the turn limit stopped it.
    pub winner: Option<(Side, WinMethod)>,
    pub end: GameState,
}

/// Play until the game ends, a side has nothing to play, or `max_turns` more
/// turns have been taken.
pub fn play(
    mut state: GameState,
    rules: &Rules,
    board: &Board,
    square: &mut dyn TurnChooser,
    circle: &mut dyn TurnChooser,
    max_turns: usize,
) -> Record {
    let mut plies = Vec::new();
    while plies.len() < max_turns && state.phase() == Phase::Playing {
        let side = state.current_side();
        debug_assert_eq!(state.turn().stage, TurnStage::Start);
        let (actions, intent) = match side {
            Side::Square => square.turn(&state, rules, board),
            Side::Circle => circle.turn(&state, rules, board),
        };
        if actions.is_empty() {
            break;
        }
        let mut lost = String::new();
        for action in &actions {
            let outcome = turn::apply_action(&mut state, rules, board, side, action.clone())
                .expect("a chosen action is legal");
            lost.extend(outcome.eliminated.iter().map(|&(_, piece)| letter(piece)));
        }
        plies.push(Ply {
            side,
            text: actions_text(&actions),
            lost,
            note: intent.note,
        });
    }
    Record {
        history: format_history(&state),
        winner: state.last_win().map(|w| (w.winner, w.method)),
        plies,
        end: state,
    }
}
