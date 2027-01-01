//! AI Lab's model: a position, and what the bot makes of it. No egui: the
//! Workshop's AI Lab workbench paints this and sends it [`LabCommand`]s.
//!
//! It is a place to look, not another way to play. The search is the driver's
//! (`amalgam_cli::driver`), so the action shown is the one the computer would
//! play at that depth. Playing it here changes only this module's own copies
//! of positions, through the client.

use crate::game::COMPUTER_DEPTH;
use crate::openings;
use amalgam_ai::{BasicEvaluator, Breakdown, Score, Weights};
use amalgam_cli::driver::{self, Budget, Depth, Stop};
use amalgam_client::{game_view, DirectEngineClient, EngineClient, GameView};
use amalgam_engine::{
    format_history_since, Action, Board, Coord, GameState, HistoryAction, HistoryEntry, Phase,
    Piece, Rules, SearchPosition, Side, WinResult,
};
use amalgam_scenarios::{builtin_names, load_named};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

/// The deepest search on offer: each turn further costs many times the one
/// before.
pub const MAX_DEPTH: u32 = 5;

/// The longest a search may take before it settles for the turns it has
/// finished. Nothing can cancel a search, so this is also how long one that is
/// no longer wanted can go on running.
const SEARCH_LIMIT: Duration = Duration::from_secs(30);

/// Where the positions on show were loaded from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// Setup played out with the built-in standard openings.
    StandardOpening,
    /// One of the built-in scenarios.
    Scenario(&'static str),
    /// The game most recently left.
    LastGame,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Source::StandardOpening => "Standard opening",
            Source::Scenario(name) => name,
            Source::LastGame => "Your last game",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LabCommand {
    Load(Source),
    SetDepth(Depth),
    /// Play the action the search chose.
    PlayBest,
    /// Show the position before this one.
    Back,
    /// Show the position after this one again.
    Forward,
    /// Load the same source afresh.
    Reset,
}

/// What a search of the position on show found.
#[derive(Debug, Clone)]
pub struct Findings {
    /// From the side to move.
    pub score: Score,
    /// How far it looked, in completed turns. Less than was asked for when
    /// looking further could not change who wins, or took too long.
    pub depth: Depth,
    /// Which of those it was.
    pub stopped: Stop,
    /// Positions visited.
    pub nodes: u64,
    pub elapsed: Duration,
    /// `None` if the side to move has nothing it can do.
    pub best: Option<Best>,
}

/// The action the search chose, and what it would do.
#[derive(Debug, Clone)]
pub struct Best {
    pub action: Action,
    /// The engine's notation for it; `None` for ending the turn, which has none.
    pub record: Option<String>,
    pub marks: Marks,
}

/// Where on the board an action shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Marks {
    /// The pieces that change square: the one moved or launched, or both
    /// halves of a swap.
    pub movers: Vec<Coord>,
    /// The pair whose ability it is.
    pub sources: Vec<Coord>,
    /// The piece that would arrive on an empty square.
    pub arrival: Option<(Coord, Piece)>,
    /// Pieces the action would eliminate.
    pub eliminated: Vec<Coord>,
}

/// The search, as far as the position on show is concerned.
#[derive(Debug)]
pub enum Status<'a> {
    /// The game is over here, so there is nothing to search.
    Over,
    Searching,
    Done(&'a Findings),
    Failed(&'a str),
}

/// What loading a source gives.
struct Loaded {
    /// The positions that can be stepped through, oldest first. Never empty.
    line: Vec<GameState>,
    /// The one to show first.
    at: usize,
    /// What is worth saying about them.
    note: String,
}

impl Loaded {
    fn one(position: GameState, note: impl Into<String>) -> Self {
        Loaded {
            line: vec![position],
            at: 0,
            note: note.into(),
        }
    }
}

type Answer = Result<Findings, String>;

#[derive(Debug)]
pub struct AiLab {
    source: Source,
    /// What is worth saying about what was loaded.
    note: String,
    /// The positions that can be stepped through, oldest first. Never empty.
    line: Vec<GameState>,
    /// Which of them is on show.
    at: usize,
    /// Which was on show when the source was loaded.
    loaded_at: usize,
    /// Whether playing an action here has replaced any of what was loaded.
    branched: bool,
    view: GameView,
    breakdown: Option<Breakdown>,
    depth: Depth,
    /// The search under way for this position at this depth. Replacing or
    /// dropping it is what discards an answer that is no longer wanted.
    pending: Option<Receiver<Answer>>,
    answer: Option<Answer>,
    /// The positions of the game most recently left.
    last_game: Option<Vec<GameState>>,
    /// Why the last load did not happen.
    problem: Option<String>,
}

impl AiLab {
    pub fn new() -> Self {
        let Loaded { line, at, note } = load_standard_opening();
        let mut lab = Self {
            source: Source::StandardOpening,
            note,
            view: game_view(&line[at], &Rules::standard()),
            line,
            at,
            loaded_at: at,
            branched: false,
            breakdown: None,
            depth: Depth::new(COMPUTER_DEPTH).expect("the computer's depth is not zero"),
            pending: None,
            answer: None,
            last_game: None,
            problem: None,
        };
        lab.position_changed();
        lab
    }

    /// The positions that can be loaded, in the order they are offered.
    pub fn sources(&self) -> Vec<Source> {
        let mut sources = Vec::new();
        if self.last_game.is_some() {
            sources.push(Source::LastGame);
        }
        sources.push(Source::StandardOpening);
        // The `standard` scenario is the standard opening again.
        sources.extend(
            builtin_names()
                .into_iter()
                .filter(|name| *name != "standard")
                .map(Source::Scenario),
        );
        sources
    }

    pub fn apply(&mut self, command: LabCommand) {
        match command {
            LabCommand::Load(source) => self.load(source),
            LabCommand::SetDepth(depth) => {
                if depth != self.depth {
                    self.depth = depth;
                    self.forget_search();
                }
            }
            LabCommand::PlayBest => self.play_best(),
            LabCommand::Back => {
                if self.can_go_back() {
                    self.at -= 1;
                    self.position_changed();
                }
            }
            LabCommand::Forward => {
                if self.can_go_forward() {
                    self.at += 1;
                    self.position_changed();
                }
            }
            LabCommand::Reset => {
                if self.can_reset() {
                    self.load(self.source);
                }
            }
        }
    }

    /// Keeps the positions of a game that is being left, oldest first and
    /// ending where it stood, and shows it: it is what there is to look into.
    pub fn keep_last_game(&mut self, positions: Vec<GameState>) {
        if positions.is_empty() {
            return;
        }
        self.last_game = Some(positions);
        self.load(Source::LastGame);
    }

    /// Shows the last game as it stood `turns` turns after its first
    /// position, as the Replay workbench asks.
    pub fn show_last_game(&mut self, turns: usize) {
        self.load(Source::LastGame);
        if self.problem.is_none() {
            self.at = turns.min(self.line.len() - 1);
            self.note = "Opened from Replay.".to_owned();
            self.position_changed();
        }
    }

    /// Starts the search the position on show needs, or collects its answer.
    /// Called while AI Lab is on screen; true while there is an answer to wait
    /// for. Never blocks.
    pub fn tick(&mut self) -> bool {
        if self.answer.is_some() || self.position().phase() != Phase::Playing {
            return false;
        }
        let Some(pending) = &self.pending else {
            self.pending = Some(start(self.position().clone(), self.depth));
            return true;
        };
        let answer = match pending.try_recv() {
            Err(TryRecvError::Empty) => return true,
            Ok(answer) => answer,
            Err(TryRecvError::Disconnected) => Err("the search failed".to_owned()),
        };
        self.pending = None;
        self.answer = Some(answer);
        false
    }

    pub fn status(&self) -> Status<'_> {
        if self.position().phase() != Phase::Playing {
            return Status::Over;
        }
        match &self.answer {
            None => Status::Searching,
            Some(Ok(findings)) => Status::Done(findings),
            Some(Err(why)) => Status::Failed(why),
        }
    }

    pub fn source(&self) -> Source {
        self.source
    }

    pub fn note(&self) -> &str {
        &self.note
    }

    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    /// The position on show.
    pub fn position(&self) -> &GameState {
        &self.line[self.at]
    }

    pub fn view(&self) -> &GameView {
        &self.view
    }

    pub fn side_to_move(&self) -> Side {
        self.position().current_side()
    }

    /// The result, once the position on show is a finished game.
    pub fn winner(&self) -> Option<WinResult> {
        self.position().last_win()
    }

    /// The evaluator's view of the position as it stands, from the side to
    /// move. `None` for a finished game, which has a result and not a value.
    pub fn breakdown(&self) -> Option<Breakdown> {
        self.breakdown
    }

    /// The numbers behind [`AiLab::breakdown`].
    pub fn weights(&self) -> Weights {
        *evaluator().weights()
    }

    pub fn depth(&self) -> Depth {
        self.depth
    }

    pub fn can_go_back(&self) -> bool {
        self.at > 0
    }

    pub fn can_go_forward(&self) -> bool {
        self.at + 1 < self.line.len()
    }

    /// Whether what is on show is no longer what loading gave.
    pub fn can_reset(&self) -> bool {
        self.branched || self.at != self.loaded_at
    }

    /// Whether there is a chosen action to play.
    pub fn can_play_best(&self) -> bool {
        matches!(self.status(), Status::Done(findings) if findings.best.is_some())
    }

    fn load(&mut self, source: Source) {
        let loaded = match source {
            Source::StandardOpening => Ok(load_standard_opening()),
            Source::Scenario(name) => load_scenario(name),
            Source::LastGame => self
                .last_game
                .as_deref()
                .map(load_game)
                .ok_or_else(|| "no game has been left yet".to_owned()),
        };
        match loaded {
            Ok(Loaded { line, at, note }) => {
                self.source = source;
                self.note = note;
                self.problem = None;
                self.line = line;
                self.at = at;
                self.loaded_at = at;
                self.branched = false;
                self.position_changed();
            }
            Err(why) => {
                self.problem = Some(format!("Could not load {}: {why}", source.label()));
            }
        }
    }

    fn play_best(&mut self) {
        let Status::Done(Findings {
            best: Some(best), ..
        }) = self.status()
        else {
            return;
        };
        match after(self.position(), best.action.clone()) {
            Ok(next) => {
                self.branched |= self.can_go_forward();
                self.line.truncate(self.at + 1);
                self.line.push(next);
                self.at += 1;
                self.position_changed();
            }
            Err(why) => self.answer = Some(Err(why)),
        }
    }

    fn position_changed(&mut self) {
        self.view = game_view(self.position(), &Rules::standard());
        self.breakdown = breakdown_of(self.position());
        self.forget_search();
    }

    fn forget_search(&mut self) {
        self.pending = None;
        self.answer = None;
    }
}

/// The evaluator the driver plays with, which the driver does not hand out:
/// keep this in step with `amalgam_cli::driver`.
fn evaluator() -> BasicEvaluator {
    BasicEvaluator::default()
}

fn load_standard_opening() -> Loaded {
    let mut client = DirectEngineClient::standard();
    openings::play_standard_setup(&mut client)
        .expect("the built-in openings are validated by a test");
    Loaded::one(
        client.snapshot(),
        "Where a game against the computer starts.",
    )
}

fn load_scenario(name: &str) -> Result<Loaded, String> {
    let document = load_named(name).map_err(|error| error.to_string())?;
    let position = document
        .to_game_state_with_rules(&Board::standard(), &Rules::standard())
        .map_err(|error| error.to_string())?;
    Ok(Loaded::one(position, document.description))
}

/// A game opens where it was left; a finished one where its final turn began,
/// which is its last position with anything to search.
fn load_game(positions: &[GameState]) -> Loaded {
    let last = positions.len() - 1;
    let finished = positions[last].phase() == Phase::GameOver;
    let (at, note) = if !finished {
        (
            last,
            "As you left it. Back steps through its earlier turns.",
        )
    } else if last > 0 {
        (
            last - 1,
            "Over. This is where its final turn began; Forward shows the end.",
        )
    } else {
        (last, "Over.")
    };
    Loaded {
        line: positions.to_vec(),
        at,
        note: note.to_owned(),
    }
}

fn breakdown_of(position: &GameState) -> Option<Breakdown> {
    let (rules, board) = (Rules::standard(), Board::standard());
    let position = SearchPosition::new(position, &rules, &board).ok()?;
    Some(evaluator().breakdown(&position, position.side_to_move()))
}

/// Searches on its own thread. An answer that is no longer wanted is simply not
/// read.
fn start(position: GameState, depth: Depth) -> Receiver<Answer> {
    let (send, receive) = mpsc::channel();
    thread::spawn(move || {
        // Fails only if AI Lab has stopped listening.
        let _ = send.send(examine(&position, depth, SEARCH_LIMIT));
    });
    receive
}

fn examine(position: &GameState, depth: Depth, limit: Duration) -> Answer {
    let started = Instant::now();
    let budget = Budget {
        time: Some(limit),
        ..Budget::default()
    };
    let found = driver::choose_within(position, depth, budget)
        .map_err(|error| format!("it cannot search this position ({error:?})"))?;
    let elapsed = started.elapsed();
    let deepest = found.deepest();
    let best = deepest
        .result
        .best_action
        .clone()
        .map(|action| describe(position, action))
        .transpose()?;
    Ok(Findings {
        score: deepest.result.score,
        depth: deepest.depth,
        stopped: found.stopped,
        nodes: found.stats.nodes,
        elapsed,
        best,
    })
}

/// `position` with `action` played on it, checked by the engine like any other.
fn after(position: &GameState, action: Action) -> Result<GameState, String> {
    let mut client = DirectEngineClient::standard();
    client
        .load_state(position.clone())
        .map_err(|error| error.to_string())?;
    client
        .apply_engine_action(action)
        .map_err(|error| error.to_string())?;
    Ok(client.snapshot())
}

fn describe(position: &GameState, action: Action) -> Result<Best, String> {
    let next = after(position, action.clone())?;
    let played = position.history().len();
    let mut marks = marks(position, &action);
    // What was lost is the engine's own record of it, so no rule about any
    // ability is worked out here. Ending the turn leaves no record.
    if let Some(HistoryEntry::Action { action, .. }) = next.history().get(played) {
        marks.eliminated = eliminated_by(action);
    }
    Ok(Best {
        record: format_history_since(&next, played).pop(),
        marks,
        action,
    })
}

/// Who would act and where to, as the action says it.
fn marks(position: &GameState, action: &Action) -> Marks {
    let arriving = |from: &Coord, to: Coord| position.pieces().get(from).map(|&piece| (to, piece));
    let ability = |pair: (Coord, Coord)| Marks {
        sources: vec![pair.0, pair.1],
        ..Marks::default()
    };
    match action {
        Action::Move { from, to } => Marks {
            movers: vec![*from],
            arrival: arriving(from, *to),
            ..Marks::default()
        },
        Action::Swap(swap) => Marks {
            movers: vec![swap.initiator, swap.partner],
            ..Marks::default()
        },
        Action::Launch { option, target } => Marks {
            movers: vec![option.launched_from],
            arrival: arriving(&option.launched_from, *target),
            ..ability(option.pair)
        },
        Action::Fire(fire) => ability(fire.pair),
        Action::Wave(wave) => ability(wave.pair),
        Action::Sap(sap) => ability(sap.pair),
        Action::EndTurn => Marks::default(),
    }
}

fn eliminated_by(record: &HistoryAction) -> Vec<Coord> {
    let (HistoryAction::Move { eliminated, .. }
    | HistoryAction::Swap { eliminated, .. }
    | HistoryAction::Fire { eliminated, .. }
    | HistoryAction::Wave { eliminated, .. }
    | HistoryAction::Sap { eliminated, .. }
    | HistoryAction::Launch { eliminated, .. }) = record;
    eliminated.iter().map(|&(at, _)| at).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use amalgam_ai::{Evaluator, ScoreKind, SearchConfig};

    fn depth(turns: u32) -> Depth {
        Depth::new(turns).expect("not zero")
    }

    fn lab_at(source: Source, turns: u32) -> AiLab {
        let mut lab = AiLab::new();
        lab.apply(LabCommand::SetDepth(depth(turns)));
        lab.apply(LabCommand::Load(source));
        assert_eq!(lab.problem(), None);
        lab
    }

    /// Waits for the search, as the frames of the running app would.
    fn finish(lab: &mut AiLab) -> Findings {
        let started = Instant::now();
        while lab.tick() {
            assert!(started.elapsed() < Duration::from_secs(120));
            thread::sleep(Duration::from_millis(1));
        }
        match lab.status() {
            Status::Done(findings) => findings.clone(),
            other => panic!("no findings: {other:?}"),
        }
    }

    fn chosen(lab: &mut AiLab) -> Best {
        finish(lab).best.expect("an action")
    }

    #[test]
    fn it_opens_on_the_standard_opening_at_the_computers_depth() {
        let lab = AiLab::new();
        assert_eq!(lab.source(), Source::StandardOpening);
        assert_eq!(lab.depth().get(), COMPUTER_DEPTH);
        assert_eq!(lab.position().phase(), Phase::Playing);
        assert!(!lab.can_go_back() && !lab.can_go_forward());
        assert!(!lab.can_reset() && !lab.can_play_best());
        assert!(matches!(lab.status(), Status::Searching));
        assert!(!lab.sources().contains(&Source::LastGame), "none left yet");
    }

    #[test]
    fn every_position_on_offer_loads() {
        let mut lab = AiLab::new();
        let sources = lab.sources();
        assert!(sources.len() > 5, "the built-in scenarios are offered");
        for source in sources {
            lab.apply(LabCommand::Load(source));
            assert_eq!(lab.problem(), None, "{source:?}");
            assert_eq!(lab.source(), source);
            assert!(lab.breakdown().is_some(), "{source:?}");
        }
    }

    #[test]
    fn the_breakdown_is_the_evaluators_from_the_side_to_move() {
        let lab = lab_at(Source::Scenario("tactic_goal_progress"), 1);
        let (rules, board) = (Rules::standard(), Board::standard());
        let position = SearchPosition::new(lab.position(), &rules, &board).unwrap();
        assert_eq!(
            lab.breakdown().unwrap().total(),
            BasicEvaluator::default().evaluate(&position, lab.side_to_move())
        );
    }

    /// The breakdown on screen has to come from the evaluator the computer
    /// plays with, which the driver does not hand out. If this fails, the
    /// driver's has changed and [`evaluator`] must follow it.
    #[test]
    fn the_breakdowns_evaluator_is_the_one_the_driver_searches_with() {
        let (rules, board) = (Rules::standard(), Board::standard());
        for name in [
            "tactic_goal_progress",
            "tactic_poisoned_capture",
            "tactic_launch_chain",
            "tactic_forced_defense",
        ] {
            let lab = lab_at(Source::Scenario(name), 1);
            let mut position = SearchPosition::new(lab.position(), &rules, &board).unwrap();
            let config = SearchConfig::new(depth(1));
            let ours = amalgam_ai::search(&mut position, &evaluator(), config).unwrap();
            let drivers =
                driver::choose_within(lab.position(), depth(1), Budget::default()).unwrap();
            assert_eq!(ours.score, drivers.deepest().result.score, "{name}");
        }
    }

    /// The point of the workbench: what it shows is what the computer does.
    #[test]
    fn its_chosen_action_is_the_one_the_computer_would_play() {
        for source in [
            Source::StandardOpening,
            Source::Scenario("tactic_forced_defense"),
            Source::Scenario("tactic_launch_chain"),
            Source::Scenario("tactic_poisoned_capture"),
        ] {
            for turns in [1, 2] {
                let mut lab = lab_at(source, turns);
                let computers = driver::choose(lab.position(), depth(turns)).unwrap();
                assert_eq!(
                    Some(chosen(&mut lab).action),
                    computers,
                    "{source:?} at {turns}"
                );
            }
        }
    }

    #[test]
    fn the_chosen_action_can_be_played_stepped_back_over_and_reset() {
        let mut lab = lab_at(Source::StandardOpening, 1);
        let loaded = lab.position().clone();
        let findings = finish(&mut lab);
        assert!(findings.nodes > 1);
        let best = findings.best.expect("an action");
        assert!(lab.can_play_best());

        lab.apply(LabCommand::PlayBest);
        let played = lab.position().clone();
        assert!(played != loaded);
        assert_eq!(
            format_history_since(&played, loaded.history().len()),
            best.record.into_iter().collect::<Vec<_>>(),
            "the notation shown is what was played"
        );
        assert!(!lab.can_play_best(), "a new search");

        lab.apply(LabCommand::Back);
        assert!(*lab.position() == loaded);
        assert!(!lab.can_go_back() && lab.can_go_forward());
        lab.apply(LabCommand::Forward);
        assert!(*lab.position() == played);

        lab.apply(LabCommand::Reset);
        assert!(*lab.position() == loaded);
        assert!(!lab.can_reset() && !lab.can_go_forward());
    }

    #[test]
    fn an_answer_about_an_earlier_position_or_depth_is_dropped() {
        let mut lab = lab_at(Source::StandardOpening, 1);
        assert!(lab.tick(), "a search is under way");
        lab.apply(LabCommand::Load(Source::Scenario("tactic_goal_step")));
        assert!(matches!(lab.status(), Status::Searching));
        let computers = driver::choose(lab.position(), depth(1)).unwrap();
        assert_eq!(Some(chosen(&mut lab).action), computers);

        lab.apply(LabCommand::SetDepth(depth(2)));
        assert!(matches!(lab.status(), Status::Searching));
        lab.apply(LabCommand::SetDepth(depth(2)));
        finish(&mut lab);
        lab.apply(LabCommand::SetDepth(depth(2)));
        assert!(lab.can_play_best(), "the same depth asks nothing new");
    }

    #[test]
    fn a_search_out_of_time_answers_with_the_turns_it_finished() {
        let found = examine(&standard_opening(), depth(3), Duration::ZERO).expect("searchable");
        assert_eq!(found.stopped, Stop::Time);
        assert_eq!(found.depth, depth(1), "the first turn is always searched");
        assert!(found.best.is_some());
    }

    #[test]
    fn a_win_is_shown_as_one_and_playing_it_ends_the_game() {
        let mut lab = lab_at(Source::Scenario("tactic_goal_step"), 3);
        let mover = lab.side_to_move();
        assert!(matches!(
            finish(&mut lab).score.kind(),
            ScoreKind::Win { in_actions: 1 }
        ));
        assert_eq!(finish(&mut lab).depth, depth(1), "decided: no deeper");
        lab.apply(LabCommand::PlayBest);
        assert!(matches!(lab.status(), Status::Over));
        assert_eq!(lab.winner().map(|win| win.winner), Some(mover));
        assert_eq!(lab.breakdown(), None);
        assert!(!lab.tick(), "nothing to search");
        lab.apply(LabCommand::Back);
        assert!(lab.breakdown().is_some());
    }

    #[test]
    fn a_move_marks_who_moves_and_where_to_and_eliminates_nothing() {
        let mut lab = lab_at(Source::Scenario("tactic_goal_step"), 1);
        let best = chosen(&mut lab);
        let Action::Move { from, to } = best.action else {
            panic!("the win is a step: {:?}", best.action);
        };
        assert_eq!(best.marks.movers, vec![from]);
        assert_eq!(best.marks.arrival.map(|(at, _)| at), Some(to));
        assert!(best.marks.sources.is_empty() && best.marks.eliminated.is_empty());
    }

    #[test]
    fn an_ability_marks_its_pair_and_what_it_takes() {
        let mut lab = lab_at(Source::Scenario("tactic_fire_win"), 1);
        // The win is a step into place and then a Fire.
        lab.apply(LabCommand::PlayBest);
        assert!(!lab.can_go_back(), "nothing to play before the answer");
        finish(&mut lab);
        lab.apply(LabCommand::PlayBest);
        let best = chosen(&mut lab);
        assert!(matches!(best.action, Action::Fire(_)), "{:?}", best.action);
        assert_eq!(best.marks.sources.len(), 2);
        assert!(best.marks.movers.is_empty() && best.marks.arrival.is_none());
        assert_eq!(best.marks.eliminated.len(), 1);
        assert!(
            best.record.expect("a fire is written down").contains("#F"),
            "only the action itself is shown"
        );
    }

    /// Three positions of one game, the last with Square's Void on its goal.
    fn a_won_game() -> Vec<GameState> {
        let start = lab_at(Source::Scenario("tactic_goal_step"), 1)
            .position()
            .clone();
        let win = driver::choose(&start, depth(1)).unwrap().expect("a win");
        let end = after(&start, win).unwrap();
        assert_eq!(end.phase(), Phase::GameOver);
        vec![standard_opening(), start, end]
    }

    fn standard_opening() -> GameState {
        load_standard_opening().line.remove(0)
    }

    #[test]
    fn a_game_that_is_left_opens_where_it_stood() {
        let mut positions = a_won_game();
        positions.truncate(2);
        let mut lab = AiLab::new();
        lab.keep_last_game(positions.clone());
        assert_eq!(lab.source(), Source::LastGame);
        assert!(*lab.position() == positions[1]);
        assert!(lab.can_go_back() && !lab.can_go_forward());
        assert_eq!(lab.sources().first(), Some(&Source::LastGame));

        lab.apply(LabCommand::Back);
        assert!(*lab.position() == positions[0]);

        // It can be returned to after looking at something else.
        lab.apply(LabCommand::Load(Source::StandardOpening));
        lab.apply(LabCommand::Load(Source::LastGame));
        assert!(*lab.position() == positions[1]);
    }

    #[test]
    fn a_finished_game_opens_where_its_final_turn_began() {
        let positions = a_won_game();
        let mut lab = AiLab::new();
        lab.keep_last_game(positions.clone());
        assert!(*lab.position() == positions[1]);
        lab.apply(LabCommand::Forward);
        assert!(matches!(lab.status(), Status::Over));
        assert!(lab.can_reset());
    }

    #[test]
    fn playing_from_an_earlier_turn_replaces_the_rest_until_reset() {
        let positions = a_won_game();
        let mut lab = AiLab::new();
        lab.apply(LabCommand::SetDepth(depth(1)));
        lab.keep_last_game(positions.clone());
        lab.apply(LabCommand::Back);
        finish(&mut lab);
        lab.apply(LabCommand::PlayBest);
        assert!(!lab.can_go_forward(), "the game's later turns are gone");
        lab.apply(LabCommand::Back);
        lab.apply(LabCommand::Forward);
        assert!(lab.can_reset());

        lab.apply(LabCommand::Reset);
        assert!(*lab.position() == positions[1]);
        lab.apply(LabCommand::Forward);
        assert!(*lab.position() == positions[2], "all of it is back");
    }

    #[test]
    fn replay_opens_the_last_game_at_the_turn_it_was_showing() {
        let positions = a_won_game();
        let mut lab = AiLab::new();
        lab.keep_last_game(positions.clone());
        lab.apply(LabCommand::Load(Source::StandardOpening));
        lab.show_last_game(0);
        assert_eq!(lab.source(), Source::LastGame);
        assert!(*lab.position() == positions[0]);
        lab.apply(LabCommand::Forward);
        assert!(*lab.position() == positions[1]);
    }

    #[test]
    fn a_game_with_nothing_in_it_leaves_the_one_before() {
        let positions = a_won_game();
        let mut lab = AiLab::new();
        lab.keep_last_game(positions.clone());
        lab.apply(LabCommand::Load(Source::StandardOpening));
        lab.keep_last_game(Vec::new());
        assert_eq!(lab.source(), Source::StandardOpening);
        lab.apply(LabCommand::Load(Source::LastGame));
        assert!(*lab.position() == positions[1]);
    }
}
