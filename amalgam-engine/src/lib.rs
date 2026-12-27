pub mod abilities;
pub mod attack;
pub mod board;
pub mod coord;
pub mod history;
pub mod movement;
mod mutation;
pub mod notation;
pub mod piece;
pub mod rules;
pub mod search_position;
pub mod setup;
pub mod state;
#[cfg(test)]
mod test_support;
pub mod turn;
pub mod win;

pub use attack::predict_attack;
pub use board::Board;
pub use coord::Coord;
pub use history::{HistoryAction, HistoryEntry};
pub use movement::{is_legal_destination, legal_destinations};
pub use notation::{
    apply_notation_record, apply_notation_records, format_history, format_history_since,
    parse_record, preview_notation_record, NotationAction, NotationElimination, NotationError,
    NotationPreview, NotationRecord,
};
pub use piece::{Piece, PieceKind, Side};
pub use rules::Rules;
pub use search_position::{ActionList, SearchKey, SearchPosition, SearchPositionError, UndoToken};
pub use state::{GameState, Phase, PositionError, RosterMismatch, StateError, TurnStage};
pub use turn::{
    apply_action, available_fires, available_launches, available_moves, available_saps,
    available_swaps, available_waves, legal_actions, Action, ActionOutcome, TurnError,
};
// For human players only: AI, search and simulation never resign (`AGENTS.md`,
// "Resignation is a result, not an action"), so this is kept apart from the
// names they use.
pub use turn::resign;
pub use win::{check_win, WinMethod, WinResult};
