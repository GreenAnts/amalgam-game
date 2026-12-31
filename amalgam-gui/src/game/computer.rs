//! The computer opponent: the board's half of "a front end drives a bot"
//! (AGENTS.md). The choosing is `amalgam_cli::driver::choose`, run on a worker
//! thread with a copy of the position so the window never waits for a search.
//! What it chooses is applied by the page, through `LiveSession`, like any
//! other action.

use amalgam_cli::driver::{self, Depth};
use amalgam_engine::{Action, GameState, SearchPositionError};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

/// How far ahead it looks, in completed turns: the same as `:bot`'s default.
/// Named levels are the owner's decision and belong in `amalgam-ai`.
pub const DEPTH: u32 = driver::DEFAULT_DEPTH;

type Chosen = Result<Option<Action>, SearchPositionError>;

/// What the page should do next about the computer's turn.
#[derive(Debug)]
pub enum Step {
    /// Nothing yet: it is searching, or it has already given up.
    Wait,
    /// Apply this action.
    Play(Action),
    /// It cannot go on. Said once; the text says why.
    GiveUp(String),
}

/// At most one search at a time, each answer tied to the position it was asked
/// about. A position is named by the session's revision.
#[derive(Debug)]
pub struct Computer {
    pub(super) depth: Depth,
    search: Option<(u64, Receiver<Chosen>)>,
    /// The position it gave up on, so that a failure is reported once rather
    /// than searched again every frame.
    gave_up_at: Option<u64>,
}

impl Computer {
    pub fn new() -> Self {
        Self {
            depth: Depth::new(DEPTH).expect("the depth is not zero"),
            search: None,
            gave_up_at: None,
        }
    }

    pub fn gave_up(&self, revision: u64) -> bool {
        self.gave_up_at == Some(revision)
    }

    pub fn give_up(&mut self, revision: u64) {
        self.search = None;
        self.gave_up_at = Some(revision);
    }

    /// One step of a turn that is the computer's, without ever blocking.
    /// `position` is read only when a new search starts. An answer about an
    /// earlier position is dropped with its search: the board has moved on.
    pub fn step(&mut self, revision: u64, position: impl FnOnce() -> GameState) -> Step {
        if self.gave_up(revision) {
            return Step::Wait;
        }
        let answer = match &self.search {
            Some((asked, answer)) if *asked == revision => answer,
            _ => {
                self.search = Some((revision, search(position(), self.depth)));
                return Step::Wait;
            }
        };
        let why = match answer.try_recv() {
            Err(TryRecvError::Empty) => return Step::Wait,
            Ok(Ok(Some(action))) => {
                self.search = None;
                return Step::Play(action);
            }
            Ok(Ok(None)) => "it has no legal action".to_owned(),
            Ok(Err(error)) => format!("it cannot search this position ({error:?})"),
            Err(TryRecvError::Disconnected) => "its search failed".to_owned(),
        };
        self.give_up(revision);
        Step::GiveUp(why)
    }
}

/// Starts the search on its own thread. Nothing stops it early: an answer that
/// is no longer wanted is simply not read.
fn search(position: GameState, depth: Depth) -> Receiver<Chosen> {
    let (send, receive) = mpsc::channel();
    thread::spawn(move || {
        // Fails only if the page has stopped listening.
        let _ = send.send(driver::choose(&position, depth));
    });
    receive
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::openings;
    use amalgam_client::{DirectEngineClient, EngineClient};
    use std::time::{Duration, Instant};

    /// The terminal can change the position while a search is running.
    #[test]
    fn an_answer_about_an_earlier_position_is_never_played() {
        let mut engine = DirectEngineClient::standard();
        openings::play_standard_setup(&mut engine).expect("the standard opening");
        let squares_to_move = engine.snapshot();
        driver::play_turn(&mut engine, Depth::new(1).expect("not zero")).expect("a turn");
        let circles_to_move = engine.snapshot();

        let mut computer = Computer::new();
        computer.depth = Depth::new(1).expect("not zero");
        assert!(matches!(computer.step(1, || squares_to_move), Step::Wait));
        // Long enough that the first search has certainly answered.
        thread::sleep(Duration::from_secs(2));

        let started = Instant::now();
        let action = loop {
            match computer.step(2, || circles_to_move.clone()) {
                Step::Play(action) => break action,
                Step::Wait => thread::sleep(Duration::from_millis(1)),
                Step::GiveUp(why) => panic!("gave up: {why}"),
            }
            assert!(started.elapsed() < Duration::from_secs(120));
        };
        engine
            .apply_engine_action(action)
            .expect("it is about the position asked about last");
    }
}
