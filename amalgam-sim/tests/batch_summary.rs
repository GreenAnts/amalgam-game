use amalgam_engine::{Board, GameState, Side, WinMethod, WinResult};
use amalgam_sim::{BatchSummary, MatchOutcome, MatchResult};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::Duration;

/// A finished match whose outcome is `winner` winning by `method`. The final
/// state is irrelevant to the tally, so any position will do.
fn decisive(winner: Side, method: WinMethod) -> MatchResult {
    MatchResult {
        outcome: MatchOutcome::Decisive(WinResult { winner, method }),
        final_state: GameState::from_position(&Board::standard(), std::iter::empty(), Side::Square)
            .expect("an empty position is always valid"),
        atomic_actions_played: 1,
        rounds_advanced: 0,
        duration: Duration::ZERO,
        history: None,
    }
}

/// Each way a played match can end under the rules has its own tally, and a
/// result is counted once under its method and once under its winner.
#[test]
fn each_win_method_is_tallied_under_its_own_name_and_its_winner() {
    let mut summary = BatchSummary::default();
    summary.record(&decisive(Side::Square, WinMethod::ReachedGoal));
    summary.record(&decisive(Side::Circle, WinMethod::Elimination));

    assert_eq!(summary.games_played, 2);
    assert_eq!((summary.square_wins, summary.circle_wins), (1, 1));
    assert_eq!((summary.wins_by_goal, summary.wins_by_elimination), (1, 1));
}

/// Resignation is for human players only (`AGENTS.md`, "Resignation is a
/// result, not an action"): no `Player` can resign, so a resignation did not
/// come from a simulation, and folding one into simulation statistics must be
/// refused -- not counted, not counted as another kind of win, and not
/// half-recorded.
#[test]
fn a_resignation_is_refused_and_changes_nothing() {
    let mut summary = BatchSummary::default();
    summary.record(&decisive(Side::Square, WinMethod::ReachedGoal));

    let refused = catch_unwind(AssertUnwindSafe(|| {
        summary.record(&decisive(Side::Circle, WinMethod::Resignation));
    }));

    let payload = refused.expect_err("a resignation must be refused, not recorded");
    let message = payload
        .downcast_ref::<&str>()
        .map(|s| (*s).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_default();
    assert!(
        message.contains("not a simulation result"),
        "unexpected panic message: {message}"
    );
    // Only the earlier, legitimate result is in the tallies.
    assert_eq!(summary.games_played, 1);
    assert_eq!((summary.square_wins, summary.circle_wins), (1, 0));
    assert_eq!((summary.wins_by_goal, summary.wins_by_elimination), (1, 0));
    assert_eq!(summary.total_atomic_actions, 1);
}
