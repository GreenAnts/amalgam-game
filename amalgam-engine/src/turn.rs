use crate::abilities::fire::{apply_fire, fire_options, FireOption};
use crate::abilities::launch::{apply_launch, launch_options, LaunchOption};
use crate::abilities::sap::{apply_sap, sap_options, SapOption};
use crate::abilities::swap::{apply_swap, swap_options, SwapOption};
use crate::abilities::wave::{apply_wave, wave_options, WaveOption};
use crate::attack::resolve_attack;
use crate::board::Board;
use crate::coord::Coord;
use crate::history::{HistoryAction, HistoryEntry};
use crate::movement::legal_destinations;
use crate::mutation::MutationRecorder;
use crate::piece::{Piece, Side};
use crate::rules::Rules;
use crate::state::{GameState, Phase, TurnStage};
use crate::win::{check_win, WinMethod, WinResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnError {
    GameNotInPlayPhase,
    GameAlreadyOver,
    NotYourTurn {
        expected: Side,
    },
    /// A Move or Swap was attempted outside `TurnStage::Start`, or a
    /// Launch was attempted while already `TurnStage::PostLaunch`, or
    /// EndTurn was attempted at `TurnStage::Start`.
    NotAPrimaryActionRightNow,
    NoPieceThere,
    NotYourPiece,
    IllegalDestination,
    IllegalSwapOption,
    LaunchAlreadyUsedThisTurn,
    /// The given option isn't currently on offer (either it never was, or
    /// the board has changed since it was computed).
    OptionNotCurrentlyAvailable,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ActionOutcome {
    pub eliminated: Vec<(Coord, Piece)>,
    pub win: Option<WinResult>,
}

/// One atomic engine action: what `legal_actions` enumerates and
/// `apply_action` consumes.
///
/// The derived `Ord` is the canonical enumeration order, so the order the
/// variants are declared in is part of the contract, not a detail to tidy:
/// `legal_actions` sorts by it, and anything that takes the first legal
/// action or breaks a tie by index inherits it. Add a variant where it
/// should sort; `the_kinds_of_action_sort_in_the_documented_order` pins the
/// current order.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Action {
    Move {
        from: Coord,
        to: Coord,
    },
    Swap(SwapOption),
    Launch {
        option: LaunchOption,
        target: Coord,
    },
    Fire(FireOption),
    Wave(WaveOption),
    Sap(SapOption),
    /// Voluntarily end the turn without using an available ability.
    /// Illegal at `TurnStage::Start` -- matches the reference
    /// implementation, which never offers a "pass" at the very start of
    /// a turn.
    EndTurn,
}

/// Apply one action on `side`'s behalf: enforces whose turn it is and
/// which actions are legal given the current turn stage, then advances
/// the turn -- checking for a win, and if there isn't one, auto-ending
/// the turn once nothing further is available.
pub fn apply_action(
    state: &mut GameState,
    rules: &Rules,
    board: &Board,
    side: Side,
    action: Action,
) -> Result<ActionOutcome, TurnError> {
    // The history entry is stamped with the turn number in effect when the
    // action was *taken*: finishing the action can end the turn and advance
    // the counter, and the entry must not see that.
    let turn_number = state.turn_number;
    let mut capture = HistoryCapture::default();
    let outcome = apply_action_core::<_, true>(state, rules, board, side, &action, &mut capture)?;
    if let Some(record) = capture.record {
        state.history.push(HistoryEntry::Action {
            turn_number,
            side,
            action: record,
        });
    }
    Ok(outcome)
}

/// Collects the history record of a completed action so that
/// `apply_action` can stamp and store it once the transition is done.
#[derive(Default)]
struct HistoryCapture {
    record: Option<HistoryAction>,
}

impl MutationRecorder for HistoryCapture {
    fn cell_changed(&mut self, _coord: Coord, _old: Option<Piece>, _new: Option<Piece>) {}

    fn action_applied(&mut self, record: impl FnOnce() -> HistoryAction) {
        self.record = Some(record());
    }
}

/// The one implementation of "apply an action". `apply_action` runs it with
/// a recorder that keeps the history record; a caller that needs the same
/// transition without history (a search) runs it with a recorder that keeps
/// the cell changes instead. Either way the rules are these rules -- there
/// is deliberately no second copy to drift out of step.
///
/// This is an implementation seam, not a second public API: crate-private,
/// and `apply_action` remains the only authoritative entry point.
///
/// Every check happens before any change, so an `Err` return leaves `state`
/// untouched and `rec` un-notified.
///
/// `VERIFY` says whether the action is checked against the options currently on
/// offer, which is the one check that re-runs an enumeration. It is `true` for
/// everything that takes an action from outside -- `apply_action` and
/// `SearchPosition::apply` -- and `false` only for
/// `SearchPosition::apply_listed`, whose action is one that this very position
/// enumerated, in a list that is stamped as made for its present state (see
/// `ActionList`). For that caller every such check would only repeat the
/// enumeration the action came out of, which is what dominated the cost of a
/// search before this existed. The cheap checks -- whose turn it is, the stage,
/// that a piece is where the action says -- are kept either way, and the skipped
/// ones are not removed from debug builds: see [`confirm`]. The two variants are
/// one function, so what an action does cannot differ between them.
pub(crate) fn apply_action_core<R: MutationRecorder, const VERIFY: bool>(
    state: &mut GameState,
    rules: &Rules,
    board: &Board,
    side: Side,
    action: &Action,
    rec: &mut R,
) -> Result<ActionOutcome, TurnError> {
    if state.phase == Phase::GameOver {
        return Err(TurnError::GameAlreadyOver);
    }
    if state.phase != Phase::Playing {
        return Err(TurnError::GameNotInPlayPhase);
    }
    if state.current_side != side {
        return Err(TurnError::NotYourTurn {
            expected: state.current_side,
        });
    }

    match action {
        Action::Move { from, to } => {
            apply_move::<R, VERIFY>(state, rules, board, side, *from, *to, rec)
        }
        Action::Swap(option) => {
            apply_swap_action::<R, VERIFY>(state, rules, board, side, option, rec)
        }
        Action::Launch { option, target } => {
            apply_launch_action::<R, VERIFY>(state, rules, board, side, option, *target, rec)
        }
        Action::Fire(option) => {
            apply_fire_action::<R, VERIFY>(state, rules, board, side, option, rec)
        }
        Action::Wave(option) => {
            apply_wave_action::<R, VERIFY>(state, rules, board, side, option, rec)
        }
        Action::Sap(option) => {
            apply_sap_action::<R, VERIFY>(state, rules, board, side, option, rec)
        }
        Action::EndTurn => {
            if state.turn.stage == TurnStage::Start {
                return Err(TurnError::NotAPrimaryActionRightNow);
            }
            end_turn(state, rules);
            Ok(ActionOutcome {
                eliminated: Vec::new(),
                win: None,
            })
        }
    }
}

/// End the game by resignation: `side` gives up and its opponent wins by
/// [`WinMethod::Resignation`]. Either side may resign at any point in play,
/// whoever is to move and whatever stage the turn has reached -- giving up is
/// not a move, so it is not held to turn order. The pieces and the turn
/// context are left exactly as they were, as when an action wins the game.
///
/// This is deliberately not an [`Action`]. Every `Action` is something
/// `legal_actions` enumerates and a search explores, so a resignation there
/// would be offered at every node of every search, change `Action`'s
/// canonical order, and need a notation form -- a grammar decision. It is
/// instead a result, like a win: it is recorded in `last_win` and in nothing
/// else, `GameState::history` gains no entry, and so the notation of a
/// resigned game ends at its last real action -- partway through a turn, if
/// the resignation cut one short. Replaying that history reaches the same
/// pieces, with that turn closed as every canonical record closes its turn;
/// it does not reach the result.
///
/// Like `apply_action`, this validates before it changes anything, so an `Err`
/// leaves `state` untouched.
///
/// For human players only. `SearchPosition` has no counterpart -- a search
/// never resigns -- and no AI, search, simulation or training code may call
/// this or consume its result (`AGENTS.md`, "Resignation is a result, not an
/// action").
pub fn resign(state: &mut GameState, side: Side) -> Result<WinResult, TurnError> {
    match state.phase {
        Phase::GameOver => return Err(TurnError::GameAlreadyOver),
        Phase::Setup => return Err(TurnError::GameNotInPlayPhase),
        Phase::Playing => {}
    }
    let win = WinResult {
        winner: side.opposite(),
        method: WinMethod::Resignation,
    };
    end_game(state, win);
    Ok(win)
}

/// Enter `Phase::GameOver` with `win` recorded. The one place the two are set
/// together, so a finished game always carries its result -- the pairing
/// `GameState::validate` insists on.
fn end_game(state: &mut GameState, win: WinResult) {
    state.phase = Phase::GameOver;
    state.last_win = Some(win);
}

/// The check that an action is among the options on offer right now, in the
/// one place that decides what a trusted caller gets instead.
///
/// With `VERIFY` it is the check itself: `holds` is run and a `false` is
/// `error`. Without it, `holds` is not run in a release build -- the position
/// enumerated this action itself, moments ago, and a stamped `ActionList` is
/// the proof it is still the same position (see `apply_action_core`). A debug
/// build runs it anyway and panics if it fails, so every test that applies a
/// listed action also re-checks the claim that made the check unnecessary.
#[inline(always)]
fn confirm<const VERIFY: bool>(
    holds: impl FnOnce() -> bool,
    error: TurnError,
) -> Result<(), TurnError> {
    if VERIFY {
        if holds() {
            Ok(())
        } else {
            Err(error)
        }
    } else {
        debug_assert!(
            holds(),
            "a listed action failed the check that listing it was meant to make unnecessary: \
             {error:?}"
        );
        Ok(())
    }
}

fn apply_move<R: MutationRecorder, const VERIFY: bool>(
    state: &mut GameState,
    rules: &Rules,
    board: &Board,
    side: Side,
    from: Coord,
    to: Coord,
    rec: &mut R,
) -> Result<ActionOutcome, TurnError> {
    if state.turn.stage != TurnStage::Start {
        return Err(TurnError::NotAPrimaryActionRightNow);
    }
    let piece_side = match state.piece_at(from) {
        Some(p) => p.side,
        None => return Err(TurnError::NoPieceThere),
    };
    if piece_side != side {
        return Err(TurnError::NotYourPiece);
    }
    confirm::<VERIFY>(
        || legal_destinations(state, rules, board, from).contains(&to),
        TurnError::IllegalDestination,
    )?;

    let moved_piece = state
        .remove_piece(rec, from)
        .expect("presence checked above");
    let moved_kind = moved_piece.kind;
    state.place_piece(rec, to, moved_piece);
    let eliminated = resolve_attack(state, rules, board, to, rec);

    state.turn.stage = TurnStage::PostPrimary;
    state.turn.moved = vec![to];
    rec.action_applied(|| HistoryAction::Move {
        kind: moved_kind,
        from,
        to,
        eliminated: eliminated.clone(),
    });

    Ok(finish_action(state, rules, board, side, eliminated))
}

fn apply_swap_action<R: MutationRecorder, const VERIFY: bool>(
    state: &mut GameState,
    rules: &Rules,
    board: &Board,
    side: Side,
    option: &SwapOption,
    rec: &mut R,
) -> Result<ActionOutcome, TurnError> {
    if state.turn.stage != TurnStage::Start {
        return Err(TurnError::NotAPrimaryActionRightNow);
    }
    confirm::<VERIFY>(
        || swap_options(state, rules, board, side).contains(option),
        TurnError::IllegalSwapOption,
    )?;

    let target_kind = state
        .piece_at(option.partner)
        .map(|p| p.kind)
        .unwrap_or_else(|| {
            state
                .piece_at(option.initiator)
                .expect("valid swap initiator")
                .kind
        });
    let result = apply_swap(state, rules, board, option, rec);
    let mut eliminated = result.from_initiator_square;
    eliminated.extend(result.from_partner_square);

    state.turn.stage = TurnStage::PostPrimary;
    state.turn.moved = vec![option.initiator, option.partner];
    rec.action_applied(|| HistoryAction::Swap {
        portal: option.initiator,
        target: option.partner,
        target_kind,
        eliminated: eliminated.clone(),
    });

    Ok(finish_action(state, rules, board, side, eliminated))
}

fn apply_launch_action<R: MutationRecorder, const VERIFY: bool>(
    state: &mut GameState,
    rules: &Rules,
    board: &Board,
    side: Side,
    option: &LaunchOption,
    target: Coord,
    rec: &mut R,
) -> Result<ActionOutcome, TurnError> {
    if state.turn.stage == TurnStage::PostLaunch {
        return Err(TurnError::LaunchAlreadyUsedThisTurn);
    }
    confirm::<VERIFY>(
        || combined_launch_options(state, rules, board, side, &state.turn.moved).contains(option),
        TurnError::OptionNotCurrentlyAvailable,
    )?;

    let launched_kind = state
        .piece_at(option.launched_from)
        .map(|p| p.kind)
        .ok_or(TurnError::OptionNotCurrentlyAvailable)?;
    let result = match apply_launch(state, rules, board, option, target, rec) {
        Some(r) => r,
        None => return Err(TurnError::OptionNotCurrentlyAvailable),
    };
    let mut eliminated = Vec::new();
    if let Some(landing) = result.landing_elimination {
        eliminated.push(landing);
    }
    eliminated.extend(result.attack_eliminations);

    state.turn.stage = TurnStage::PostLaunch;
    state.turn.moved = vec![target];
    rec.action_applied(|| HistoryAction::Launch {
        kind: launched_kind,
        from: option.launched_from,
        to: target,
        amplified: option.amplified,
        eliminated: eliminated.clone(),
    });

    Ok(finish_action(state, rules, board, side, eliminated))
}

fn apply_fire_action<R: MutationRecorder, const VERIFY: bool>(
    state: &mut GameState,
    rules: &Rules,
    board: &Board,
    side: Side,
    option: &FireOption,
    rec: &mut R,
) -> Result<ActionOutcome, TurnError> {
    confirm::<VERIFY>(
        || combined_fire_options(state, rules, board, side, &state.turn.moved).contains(option),
        TurnError::OptionNotCurrentlyAvailable,
    )?;
    let eliminated = match apply_fire(state, option, rec) {
        Some(e) => vec![e],
        None => return Err(TurnError::OptionNotCurrentlyAvailable),
    };

    rec.action_applied(|| HistoryAction::Fire {
        first: canonical_pair(option.pair).0,
        second: canonical_pair(option.pair).1,
        amplified: option.amplified,
        eliminated: eliminated.clone(),
    });

    // Fire, Wave, and Sap always end the turn immediately once
    // resolved -- unlike Move, Swap, or Launch, they never lead into
    // a further ability.
    Ok(finish_and_end_turn(state, rules, eliminated))
}

fn apply_wave_action<R: MutationRecorder, const VERIFY: bool>(
    state: &mut GameState,
    rules: &Rules,
    board: &Board,
    side: Side,
    option: &WaveOption,
    rec: &mut R,
) -> Result<ActionOutcome, TurnError> {
    confirm::<VERIFY>(
        || combined_wave_options(state, rules, board, side, &state.turn.moved).contains(option),
        TurnError::OptionNotCurrentlyAvailable,
    )?;
    let eliminated = apply_wave(state, option, rec);
    rec.action_applied(|| HistoryAction::Wave {
        first: canonical_pair(option.pair).0,
        second: canonical_pair(option.pair).1,
        amplified: option.amplified,
        eliminated: eliminated.clone(),
    });
    Ok(finish_and_end_turn(state, rules, eliminated))
}

fn apply_sap_action<R: MutationRecorder, const VERIFY: bool>(
    state: &mut GameState,
    rules: &Rules,
    board: &Board,
    side: Side,
    option: &SapOption,
    rec: &mut R,
) -> Result<ActionOutcome, TurnError> {
    confirm::<VERIFY>(
        || combined_sap_options(state, rules, board, side, &state.turn.moved).contains(option),
        TurnError::OptionNotCurrentlyAvailable,
    )?;
    let eliminated = apply_sap(state, option, rec);
    rec.action_applied(|| HistoryAction::Sap {
        first: canonical_pair(option.pair).0,
        second: canonical_pair(option.pair).1,
        amplified: option.amplified,
        eliminated: eliminated.clone(),
    });
    Ok(finish_and_end_turn(state, rules, eliminated))
}

fn canonical_pair(pair: (Coord, Coord)) -> (Coord, Coord) {
    if pair.0 <= pair.1 {
        pair
    } else {
        (pair.1, pair.0)
    }
}

fn finish_action(
    state: &mut GameState,
    rules: &Rules,
    board: &Board,
    side: Side,
    eliminated: Vec<(Coord, Piece)>,
) -> ActionOutcome {
    if let Some(win) = check_win(state, rules) {
        end_game(state, win);
        return ActionOutcome {
            eliminated,
            win: Some(win),
        };
    }
    if !any_ability_available(state, rules, board, side) {
        end_turn(state, rules);
    }
    ActionOutcome {
        eliminated,
        win: None,
    }
}

/// Shared tail for Fire/Wave/Sap: check for a win, and if there
/// isn't one, end the turn unconditionally.
fn finish_and_end_turn(
    state: &mut GameState,
    rules: &Rules,
    eliminated: Vec<(Coord, Piece)>,
) -> ActionOutcome {
    if let Some(win) = check_win(state, rules) {
        end_game(state, win);
        return ActionOutcome {
            eliminated,
            win: Some(win),
        };
    }
    end_turn(state, rules);
    ActionOutcome {
        eliminated,
        win: None,
    }
}

fn end_turn(state: &mut GameState, rules: &Rules) {
    let ending_side = state.current_side;
    state.current_side = ending_side.opposite();
    if state.current_side == rules.play_first_side {
        state.turn_number += 1;
    }
    state.turn = Default::default();
}

fn any_ability_available(state: &GameState, rules: &Rules, board: &Board, side: Side) -> bool {
    let moved = state.turn.moved.clone();
    if state.turn.stage != TurnStage::PostLaunch
        && !combined_launch_options(state, rules, board, side, &moved).is_empty()
    {
        return true;
    }
    !combined_fire_options(state, rules, board, side, &moved).is_empty()
        || !combined_wave_options(state, rules, board, side, &moved).is_empty()
        || !combined_sap_options(state, rules, board, side, &moved).is_empty()
}

// --- combined_* helpers ---------------------------------------------
//
// A swap changes two coordinates at once, but each ability's relevance
// check only reasons about one "what just moved" coordinate at a time.
// These helpers check every coordinate that changed this turn and take
// the union. That's provably equivalent to the reference implementation's
// behavior today: a Portal -- which is what one of a swap's two changed
// coordinates always ends up holding -- can never itself satisfy any of
// these four abilities' relevance conditions (none of their eligible
// kinds include Portal, and a Portal is never a Void), so only the other
// changed coordinate can ever matter in practice. Checking both stays
// correct even if that stops being true under a future rule change,
// rather than silently depending on it.

fn combined_fire_options(
    state: &GameState,
    rules: &Rules,
    board: &Board,
    side: Side,
    moved: &[Coord],
) -> Vec<FireOption> {
    if moved.is_empty() {
        return fire_options(state, rules, board, side, None);
    }
    let mut combined = Vec::new();
    for &m in moved {
        for opt in fire_options(state, rules, board, side, Some(m)) {
            if !combined.contains(&opt) {
                combined.push(opt);
            }
        }
    }
    combined
}

fn combined_wave_options(
    state: &GameState,
    rules: &Rules,
    board: &Board,
    side: Side,
    moved: &[Coord],
) -> Vec<WaveOption> {
    if moved.is_empty() {
        return wave_options(state, rules, board, side, None);
    }
    let mut combined = Vec::new();
    for &m in moved {
        for opt in wave_options(state, rules, board, side, Some(m)) {
            if !combined.contains(&opt) {
                combined.push(opt);
            }
        }
    }
    combined
}

fn combined_sap_options(
    state: &GameState,
    rules: &Rules,
    board: &Board,
    side: Side,
    moved: &[Coord],
) -> Vec<SapOption> {
    if moved.is_empty() {
        return sap_options(state, rules, board, side, None);
    }
    let mut combined = Vec::new();
    for &m in moved {
        for opt in sap_options(state, rules, board, side, Some(m)) {
            if !combined.contains(&opt) {
                combined.push(opt);
            }
        }
    }
    combined
}

fn combined_launch_options(
    state: &GameState,
    rules: &Rules,
    board: &Board,
    side: Side,
    moved: &[Coord],
) -> Vec<LaunchOption> {
    if moved.is_empty() {
        return launch_options(state, rules, board, side, None);
    }
    let mut combined = Vec::new();
    for &m in moved {
        for opt in launch_options(state, rules, board, side, Some(m)) {
            if !combined.contains(&opt) {
                combined.push(opt);
            }
        }
    }
    combined
}

// --- public "what's available right now" queries ---------------------
//
// For a caller (the notation layer, or a CLI) that wants to show options
// before the player picks one, without needing to know about
// `state.turn.moved` or `state.turn.stage` itself.

/// Enumerate every atomic action that is currently legal for `side`.
///
/// This is the canonical action-generation boundary for clients and for any
/// caller that holds a `GameState`. Specialized `available_*` queries remain
/// available for clients that need categorized options, but callers that need
/// the complete action space should use this function so new action types
/// have one place to be added.
///
/// A search that holds a `SearchPosition` does not copy it into a `GameState`
/// to call this: it uses `SearchPosition::legal_actions_into`, which runs the
/// same implementation into a buffer the caller keeps.
///
/// The list is sorted ascending by `Action`'s `Ord`, so it depends on the
/// position alone (see `legal_actions_core`).
pub fn legal_actions(state: &GameState, rules: &Rules, board: &Board, side: Side) -> Vec<Action> {
    let mut actions = Vec::new();
    legal_actions_core(state, rules, board, side, &mut actions);
    actions
}

/// The one implementation of [`legal_actions`]: fill `out` with every atomic
/// action legal for `side` right now, replacing whatever it held, in
/// ascending `Action` order.
///
/// `legal_actions` runs it into a fresh `Vec`; `SearchPosition`'s
/// `legal_actions_into` runs it on the position's own state into a buffer the
/// caller keeps. The client boundary and the search boundary are therefore one
/// function, not two that have to be kept in step -- the same shape as
/// `apply_action` over `apply_action_core`. Like that one it is an
/// implementation seam, not a second public API.
///
/// `out` is cleared first, even when nothing is legal, so a buffer reused from
/// node to node can never carry the previous node's actions into this one; its
/// capacity is kept.
pub(crate) fn legal_actions_core(
    state: &GameState,
    rules: &Rules,
    board: &Board,
    side: Side,
    out: &mut Vec<Action>,
) {
    out.clear();
    if state.phase != Phase::Playing || state.current_side != side {
        return;
    }

    for (from, to) in available_moves(state, rules, board, side) {
        out.push(Action::Move { from, to });
    }

    for option in available_swaps(state, rules, board, side) {
        out.push(Action::Swap(option));
    }

    for option in available_fires(state, rules, board, side) {
        out.push(Action::Fire(option));
    }

    for option in available_waves(state, rules, board, side) {
        out.push(Action::Wave(option));
    }

    for option in available_saps(state, rules, board, side) {
        out.push(Action::Sap(option));
    }

    for option in available_launches(state, rules, board, side) {
        for target in option.targets.iter().copied() {
            out.push(Action::Launch {
                option: option.clone(),
                target,
            });
        }
    }

    if state.turn.stage != TurnStage::Start {
        out.push(Action::EndTurn);
    }

    // `available_moves`/`available_swaps`/etc. walk `state.pieces`, a
    // HashMap, so their raw output order depends on Rust's per-instance
    // randomized hasher rather than anything about the position itself --
    // the same position can otherwise yield a different-looking action
    // list on every call. `Action` derives `Ord` precisely so this sort is
    // possible; sorting here makes this function's output reproducible
    // across runs, which replay verification and self-play tooling can
    // both rely on without each having to re-sort defensively.
    //
    // Unstable is safe: `Action`'s `Ord` is derived field by field, so two
    // actions compare equal only if they are identical, and the order among
    // identical values cannot be observed -- an unstable sort gives the same
    // sequence a stable one would. It is preferred because a stable sort may
    // allocate scratch space, and a buffer meant to be reused should not pick
    // up an allocation per call from its own sort.
    out.sort_unstable();
}

pub fn available_moves(
    state: &GameState,
    rules: &Rules,
    board: &Board,
    side: Side,
) -> Vec<(Coord, Coord)> {
    if state.turn.stage != TurnStage::Start {
        return Vec::new();
    }
    let mut moves = Vec::new();
    for (&from, &piece) in state.pieces.iter() {
        if piece.side != side {
            continue;
        }
        for to in legal_destinations(state, rules, board, from) {
            moves.push((from, to));
        }
    }
    // `state.pieces` is a HashMap, so unsorted output order depends on the
    // process's randomized hasher rather than the position itself.
    moves.sort_unstable();
    moves
}

pub fn available_swaps(
    state: &GameState,
    rules: &Rules,
    board: &Board,
    side: Side,
) -> Vec<SwapOption> {
    if state.turn.stage != TurnStage::Start {
        return Vec::new();
    }
    let mut options = swap_options(state, rules, board, side);
    options.sort_unstable();
    options
}

pub fn available_launches(
    state: &GameState,
    rules: &Rules,
    board: &Board,
    side: Side,
) -> Vec<LaunchOption> {
    if state.turn.stage == TurnStage::PostLaunch {
        return Vec::new();
    }
    let mut options = combined_launch_options(state, rules, board, side, &state.turn.moved);
    options.sort_unstable();
    options
}

pub fn available_fires(
    state: &GameState,
    rules: &Rules,
    board: &Board,
    side: Side,
) -> Vec<FireOption> {
    let mut options = combined_fire_options(state, rules, board, side, &state.turn.moved);
    options.sort_unstable();
    options
}

pub fn available_waves(
    state: &GameState,
    rules: &Rules,
    board: &Board,
    side: Side,
) -> Vec<WaveOption> {
    let mut options = combined_wave_options(state, rules, board, side, &state.turn.moved);
    options.sort_unstable();
    options
}

pub fn available_saps(
    state: &GameState,
    rules: &Rules,
    board: &Board,
    side: Side,
) -> Vec<SapOption> {
    let mut options = combined_sap_options(state, rules, board, side, &state.turn.moved);
    options.sort_unstable();
    options
}
