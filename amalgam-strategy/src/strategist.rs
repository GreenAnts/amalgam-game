//! The planning bot as a front end uses it: whole turns, for either side, with
//! each side's plans remembered from turn to turn.

use amalgam_engine::{Action, Board, GameState, HistoryEntry, Phase, Rules, Side, TurnStage};

use crate::planner::{PlannerBot, PlannerConfig};

/// How many completed turns the planning bot's search looks ahead unless told
/// otherwise. Even numbers judge better: an odd one ends on the bot's own turn
/// and so overrates its last capture.
pub const DEFAULT_SEARCH: u32 = 4;

/// One turn the bot chose, and why.
#[derive(Debug, Clone, Default)]
pub struct TurnChoice {
    /// The whole turn, in order. Empty if the bot cannot play this position.
    pub actions: Vec<Action>,
    /// The plans behind it, in words.
    pub plan: String,
}

#[derive(Debug, Clone)]
pub struct Strategist {
    search: u32,
    sides: Sides,
    /// The history when last asked.
    line: Vec<HistoryEntry>,
    /// What the bots remembered before each question along that history, so
    /// that going back rewinds them too and the same line gets the same
    /// replies. Each entry is (history length, memory).
    past: Vec<(usize, Sides)>,
}

type Sides = [Option<PlannerBot>; 2];

impl Default for Strategist {
    fn default() -> Self {
        Self::new(DEFAULT_SEARCH)
    }
}

impl Strategist {
    pub fn new(search: u32) -> Self {
        Strategist {
            search,
            sides: [None, None],
            line: Vec::new(),
            past: Vec::new(),
        }
    }

    /// Unless `history` goes further along the line followed so far, takes
    /// back what was remembered since the two parted (an earlier turn, the
    /// same turn again, or another game). Then notes the question about to be
    /// answered.
    fn rewind_to(&mut self, history: &[HistoryEntry]) {
        let further = history.len() > self.line.len() && history.starts_with(&self.line);
        if !further {
            let shared = self
                .line
                .iter()
                .zip(history)
                .take_while(|(a, b)| a == b)
                .count();
            if let Some(first) = self.past.iter().position(|(at, _)| *at >= shared) {
                self.sides = self.past[first].1.clone();
                self.past.truncate(first);
            }
        }
        self.past.push((history.len(), self.sides.clone()));
        self.line = history.to_vec();
    }

    /// The turn for the side to move in `state`. It plays whole turns only, so
    /// a position that is not at the start of a turn gets an empty choice.
    pub fn choose_turn(&mut self, state: &GameState, rules: &Rules, board: &Board) -> TurnChoice {
        if state.phase() != Phase::Playing || state.turn().stage != TurnStage::Start {
            return TurnChoice::default();
        }
        self.rewind_to(state.history());
        let side = state.current_side();
        let slot = match side {
            Side::Square => 0,
            Side::Circle => 1,
        };
        let search = self.search;
        let bot = self.sides[slot].get_or_insert_with(|| {
            let config = PlannerConfig {
                search,
                ..PlannerConfig::default()
            };
            PlannerBot::new(config, slot as u64 + 1)
        });
        let (actions, intent) = bot.choose_turn(state, rules, board);
        TurnChoice {
            actions,
            plan: intent.note,
        }
    }
}
