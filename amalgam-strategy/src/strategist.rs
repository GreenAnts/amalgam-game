//! The planning bot as a front end uses it: whole turns, for either side, with
//! each side's plans remembered from turn to turn.

use amalgam_engine::{Action, Board, GameState, Phase, Rules, Side, TurnStage};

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
    sides: [Option<PlannerBot>; 2],
    /// How long the history was when last asked, to notice another game.
    seen: usize,
}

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
            seen: 0,
        }
    }

    /// The turn for the side to move in `state`. It plays whole turns only, so
    /// a position that is not at the start of a turn gets an empty choice.
    pub fn choose_turn(&mut self, state: &GameState, rules: &Rules, board: &Board) -> TurnChoice {
        if state.phase() != Phase::Playing || state.turn().stage != TurnStage::Start {
            return TurnChoice::default();
        }
        // A shorter history means another game, or a rewind: the old plans
        // are not about this position.
        if state.history().len() < self.seen {
            self.sides = [None, None];
        }
        self.seen = state.history().len();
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
