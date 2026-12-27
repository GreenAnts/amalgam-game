//! Observing the effects of one engine transition as it happens.
//!
//! Every rule that changes the board -- a move, a swap, a launch, an
//! ability, a passive elimination -- funnels through the same two
//! `GameState` primitives (`place_piece` / `remove_piece`), and each of
//! those reports what it just did to a [`MutationRecorder`]. That is what lets two
//! very different callers share *one* implementation of the rules instead
//! of each carrying its own copy:
//!
//! - `turn::apply_action` (authoritative play) keeps the structured
//!   history record and ignores the per-cell detail;
//! - `SearchPosition` (tree search) keeps an undo journal of the per-cell
//!   detail and discards the history record entirely.
//!
//! The important property is what this makes *impossible*: there is no way
//! to change a piece on the board without the recorder being told, because
//! the map's mutators are visible only to the `state` module (see
//! `PieceMap`). An undo journal built on this cannot silently miss a case --
//! including one a future rule change adds -- and the same door is where
//! incremental hash or evaluation maintenance belongs, never as a second
//! call a caller could forget.
//!
//! `pub(crate)` on purpose: this is the engine's internal seam, not part of
//! its public API.

use crate::coord::Coord;
use crate::history::HistoryAction;
use crate::piece::Piece;

pub(crate) trait MutationRecorder {
    /// The occupant of `coord` changed from `old` to `new` (either may be
    /// `None`). Reported once per *actual* change: removing from an empty
    /// coordinate reports nothing.
    fn cell_changed(&mut self, coord: Coord, old: Option<Piece>, new: Option<Piece>);

    /// The action being applied has been validated and its board effects
    /// are done; `record` builds the authoritative history record for it.
    /// A closure so that a recorder that does not want history (search)
    /// never pays to construct it. Called at most once per transition,
    /// and never for one that returns an error.
    fn action_applied(&mut self, record: impl FnOnce() -> HistoryAction);
}

/// Records nothing. For callers that deliberately change pieces outside
/// any recorded transition: setup placement, and the `editor_*` escape
/// hatches. Naming it at the call site keeps that choice visible.
pub(crate) struct NoRecorder;

impl MutationRecorder for NoRecorder {
    fn cell_changed(&mut self, _coord: Coord, _old: Option<Piece>, _new: Option<Piece>) {}

    fn action_applied(&mut self, _record: impl FnOnce() -> HistoryAction) {}
}

#[cfg(test)]
mod tests {
    //! These tests establish the premise an undo journal is built on: that
    //! the changes reported to a `MutationRecorder` are a *complete and
    //! exact* description of what a transition did to the board, and that a
    //! rejected action reports nothing because it changed nothing.
    use super::*;
    use crate::board::Board;
    use crate::rules::Rules;
    use crate::state::{GameState, Phase, TurnStage};
    use crate::test_support::{
        assert_pieces_coherent, assert_same_except_history, kind_name, launch_then_fire_position,
        pick_ability_biased, random_position, Rng,
    };
    use crate::turn::{apply_action, apply_action_core, legal_actions, Action};
    use crate::win::WinMethod;
    use std::collections::BTreeMap;

    /// One reported change, exactly as the funnel reported it.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    struct Change {
        coord: Coord,
        old: Option<Piece>,
        new: Option<Piece>,
    }

    /// Keeps everything the funnel reports -- the shape of recorder an undo
    /// journal will be.
    #[derive(Default)]
    struct CellLog {
        changes: Vec<Change>,
        actions_applied: u32,
    }

    impl MutationRecorder for CellLog {
        fn cell_changed(&mut self, coord: Coord, old: Option<Piece>, new: Option<Piece>) {
            self.changes.push(Change { coord, old, new });
        }

        fn action_applied(&mut self, record: impl FnOnce() -> HistoryAction) {
            self.actions_applied += 1;
            // Build the record, to prove the closure is sound even when
            // nobody keeps the result.
            let _ = record();
        }
    }

    fn set_cell(state: &mut GameState, coord: Coord, occupant: Option<Piece>) {
        match occupant {
            Some(piece) => {
                state.place_piece(&mut NoRecorder, coord, piece);
            }
            None => {
                state.remove_piece(&mut NoRecorder, coord);
            }
        }
    }

    /// What the corpus actually exercised.
    #[derive(Default)]
    struct Coverage {
        by_kind: BTreeMap<&'static str, u32>,
        launch_landing_eliminations: u32,
        multi_eliminations: u32,
        post_launch_states: u32,
        elimination_wins: u32,
        turn_ended: u32,
        turn_kept: u32,
    }

    impl Coverage {
        fn assert_exercised(&self) {
            for kind in ["Move", "Swap", "Launch", "Fire", "Wave", "Sap", "EndTurn"] {
                assert!(
                    self.by_kind.get(kind).copied().unwrap_or(0) > 0,
                    "corpus never applied a {kind}; coverage: {:?}",
                    self.by_kind
                );
            }
            assert!(
                self.launch_landing_eliminations > 0,
                "no launch landing elimination"
            );
            assert!(
                self.multi_eliminations > 0,
                "no multi-elimination transition"
            );
            assert!(self.post_launch_states > 0, "no PostLaunch state reached");
            assert!(self.elimination_wins > 0, "no elimination win");
            assert!(
                self.turn_ended > 0 && self.turn_kept > 0,
                "need both turn-ending and turn-continuing actions"
            );
        }
    }

    /// Apply `action` at `pos` through the shared core with a `CellLog`, and
    /// check the log against everything it should agree with. Returns the
    /// post-state so a caller can keep exploring from it.
    fn check_transition(
        pos: &GameState,
        action: &Action,
        rules: &Rules,
        board: &Board,
        cov: &mut Coverage,
    ) -> GameState {
        let side = pos.current_side();
        let pre = pos.clone();
        let context = format!("{} at hash {:016x}", kind_name(action), pre.position_hash());

        let mut post = pos.clone();
        let mut log = CellLog::default();
        let outcome = apply_action_core::<_, true>(&mut post, rules, board, side, action, &mut log)
            .unwrap_or_else(|e| panic!("{context}: a legal action was rejected: {e:?}"));

        // Reversing the log restores the pre-state's pieces exactly, and
        // each entry's `new` is what was really on the board at that point.
        let mut undone = post.clone();
        for change in log.changes.iter().rev() {
            assert_eq!(
                undone.piece_at(change.coord).copied(),
                change.new,
                "{context}: reverse replay"
            );
            set_cell(&mut undone, change.coord, change.old);
        }
        assert_eq!(
            undone.pieces, pre.pieces,
            "{context}: reversing the log must restore the board"
        );
        assert_pieces_coherent(&undone, &format!("{context}: after reversing the log"));

        // Replaying the log forward reproduces the post-state's pieces, and
        // each entry's `old` is what was really on the board at that point.
        let mut replay = pre.clone();
        for change in &log.changes {
            assert_eq!(
                replay.piece_at(change.coord).copied(),
                change.old,
                "{context}: forward replay"
            );
            set_cell(&mut replay, change.coord, change.new);
        }
        assert_eq!(
            replay.pieces, post.pieces,
            "{context}: replaying the log must reproduce the board"
        );
        assert_pieces_coherent(&replay, &format!("{context}: after replaying the log"));

        // One history record per action, except EndTurn, which has none.
        let expected_records = u32::from(!matches!(action, Action::EndTurn));
        assert_eq!(
            log.actions_applied, expected_records,
            "{context}: history record count"
        );

        // The core never keeps history or touches setup progress; the
        // caller decides about the first, and nothing here owns the second.
        assert_eq!(
            post.history, pre.history,
            "{context}: core must not touch history"
        );
        assert_eq!(
            post.setup, pre.setup,
            "{context}: a transition must not touch setup"
        );

        // Which recorder is in use must not change the transition: the
        // public path (history recorder) and this one agree on everything
        // except history itself.
        let mut reference = pos.clone();
        let reference_outcome = apply_action(&mut reference, rules, board, side, action.clone())
            .unwrap_or_else(|e| panic!("{context}: the public path rejected it: {e:?}"));
        assert_eq!(
            outcome.eliminated, reference_outcome.eliminated,
            "{context}: eliminated"
        );
        assert_eq!(outcome.win, reference_outcome.win, "{context}: win");
        assert_same_except_history(&post, &reference, &context);
        assert_eq!(
            reference.history.len(),
            pre.history.len() + expected_records as usize,
            "{context}: public path history growth"
        );

        // Every state the public path produces -- a finished game included --
        // passes `validate`, exactly as its documentation promises.
        assert_eq!(
            reference.validate(rules, board),
            Ok(()),
            "{context}: validate"
        );
        assert_eq!(
            post.validate(rules, board),
            Ok(()),
            "{context}: validate (core)"
        );

        // Coverage bookkeeping.
        *cov.by_kind.entry(kind_name(action)).or_default() += 1;
        if let Action::Launch { target, .. } = action {
            if pre.piece_at(*target).is_some() {
                cov.launch_landing_eliminations += 1;
            }
        }
        if outcome.eliminated.len() >= 2 {
            cov.multi_eliminations += 1;
        }
        if post.turn.stage == TurnStage::PostLaunch && post.phase == Phase::Playing {
            cov.post_launch_states += 1;
        }
        if outcome
            .win
            .is_some_and(|w| w.method == WinMethod::Elimination)
        {
            cov.elimination_wins += 1;
        }
        if post.current_side == pre.current_side {
            cov.turn_kept += 1;
        } else {
            cov.turn_ended += 1;
        }
        post
    }

    fn explore(
        pos: &GameState,
        depth: u32,
        budget: &mut usize,
        rules: &Rules,
        board: &Board,
        cov: &mut Coverage,
    ) {
        if depth == 0 || pos.phase != Phase::Playing {
            return;
        }
        for action in legal_actions(pos, rules, board, pos.current_side) {
            if *budget == 0 {
                return;
            }
            *budget -= 1;
            let post = check_transition(pos, &action, rules, board, cov);
            explore(&post, depth - 1, budget, rules, board, cov);
        }
    }

    /// A random playout that prefers anything but a plain move (three steps
    /// in four, when one exists), so that the deep multi-stage turns --
    /// move, then launch, then an ability -- are reached instead of being
    /// drowned out by the far more numerous moves. Exhaustive search alone
    /// almost never gets there.
    fn ability_biased_playout(
        start: &GameState,
        steps: usize,
        rng: &mut Rng,
        rules: &Rules,
        board: &Board,
        cov: &mut Coverage,
    ) {
        let mut pos = start.clone();
        for _ in 0..steps {
            if pos.phase != Phase::Playing {
                return;
            }
            let actions = legal_actions(&pos, rules, board, pos.current_side);
            if actions.is_empty() {
                return;
            }
            let pick = pick_ability_biased(&actions, rng);
            pos = check_transition(&pos, pick, rules, board, cov);
        }
    }

    #[test]
    fn recorded_changes_are_a_complete_and_exact_description_of_every_transition() {
        let rules = Rules::standard();
        let board = Board::standard();
        let mut rng = Rng::new(0x00A1_6A11);
        let mut cov = Coverage::default();
        for _ in 0..40 {
            let position = random_position(&mut rng, &board);
            let mut budget = 400;
            explore(&position, 3, &mut budget, &rules, &board, &mut cov);
        }
        let mut budget = 2_000;
        explore(
            &launch_then_fire_position(&board, true),
            4,
            &mut budget,
            &rules,
            &board,
            &mut cov,
        );
        for _ in 0..80 {
            let position = random_position(&mut rng, &board);
            ability_biased_playout(&position, 60, &mut rng, &rules, &board, &mut cov);
        }
        eprintln!("coverage: {:?} landing_elims={} multi_elims={} post_launch={} elim_wins={} ended={} kept={}",
            cov.by_kind, cov.launch_landing_eliminations, cov.multi_eliminations,
            cov.post_launch_states, cov.elimination_wins, cov.turn_ended, cov.turn_kept);
        cov.assert_exercised();
    }

    /// Positions at both turn stages, so that offering one position's
    /// actions to another triggers every way the engine can say no.
    fn mixed_stage_pool(rng: &mut Rng, rules: &Rules, board: &Board) -> Vec<GameState> {
        let mut pool = Vec::new();
        for _ in 0..30 {
            let start = random_position(rng, board);
            for action in legal_actions(&start, rules, board, start.current_side) {
                let mut next = start.clone();
                if apply_action(&mut next, rules, board, start.current_side, action).is_ok()
                    && next.phase == Phase::Playing
                    && next.turn.stage != TurnStage::Start
                {
                    pool.push(next);
                    break;
                }
            }
            pool.push(start);
        }
        pool
    }

    #[test]
    fn rejected_actions_change_nothing_and_notify_nobody() {
        let rules = Rules::standard();
        let board = Board::standard();
        let mut rng = Rng::new(0x00BA_DACC);
        let pool = mixed_stage_pool(&mut rng, &rules, &board);
        let mut rejected_by: BTreeMap<String, u32> = BTreeMap::new();

        for source in &pool {
            let offered = legal_actions(source, &rules, &board, source.current_side);
            for action in offered.iter().take(40) {
                for _ in 0..6 {
                    let target = &pool[rng.below(pool.len())];
                    for side in [target.current_side, target.current_side.opposite()] {
                        let mut state = target.clone();
                        let before = state.clone();
                        let mut log = CellLog::default();
                        if let Err(error) = apply_action_core::<_, true>(
                            &mut state, &rules, &board, side, action, &mut log,
                        ) {
                            let name = format!("{error:?}");
                            let name = name
                                .split(|c: char| !c.is_alphanumeric())
                                .next()
                                .unwrap_or_default()
                                .to_string();
                            *rejected_by.entry(name).or_default() += 1;
                            assert_eq!(state, before, "an Err must leave the state untouched");
                            assert!(
                                log.changes.is_empty() && log.actions_applied == 0,
                                "an Err must notify nobody"
                            );
                        }
                    }
                }
            }
        }
        eprintln!("rejections observed: {rejected_by:?}");
        for expected in [
            "NotYourTurn",
            "NotAPrimaryActionRightNow",
            "IllegalDestination",
            "OptionNotCurrentlyAvailable",
        ] {
            assert!(
                rejected_by.get(expected).copied().unwrap_or(0) > 0,
                "corpus never produced a {expected} rejection; saw {rejected_by:?}"
            );
        }
    }
}
