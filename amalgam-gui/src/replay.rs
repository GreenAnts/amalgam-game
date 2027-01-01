//! The Replay workbench's model: the game most recently left, one turn at a
//! time. No egui: the workbench paints this and sends it [`ReplayCommand`]s.
//!
//! Nothing here plays or judges anything. The positions are the ones the game
//! recorded as it was played, and each turn's notation is the engine's.

use crate::board::Sprite;
use crate::game::{resting_sprites, Transition};
use crate::theme::Motion;
use amalgam_client::{game_view, PieceView};
use amalgam_engine::{format_history, format_history_since, Coord, GameState, Rules, Side};

/// How long playing rests on each turn, the turn's own animation included.
const STEP_SECONDS: f64 = 1.2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplayCommand {
    /// Jump to the position this many turns after the first.
    Show(usize),
    Back,
    /// Step forward, showing the turn happen.
    Forward,
    PlayPause,
}

/// A turn being shown happening.
#[derive(Debug)]
struct Running {
    transition: Transition,
    started: f64,
}

#[derive(Debug, Default)]
pub struct Replay {
    /// Where each turn of play began, then where the game stood when it was
    /// left. Empty until a game has been left.
    positions: Vec<GameState>,
    /// The side the computer played, in a game against it.
    computer: Option<Side>,
    /// The notation of the turn that led to each position after the first.
    turns: Vec<String>,
    /// The position on show.
    at: usize,
    /// Its pieces.
    pieces: Vec<PieceView>,
    /// The squares that pieces arrived on in the turn that led to it.
    arrivals: Vec<Coord>,
    running: Option<Running>,
    /// When the next turn is due, while playing.
    next_step: Option<f64>,
}

fn pieces_of(position: &GameState) -> Vec<PieceView> {
    game_view(position, &Rules::standard()).pieces
}

impl Replay {
    /// Takes on a game that is being left, and shows its start. One that never
    /// reached play has nothing to show, and leaves the one before it.
    pub fn keep(&mut self, positions: Vec<GameState>, computer: Option<Side>) {
        if positions.is_empty() {
            return;
        }
        let turns = positions
            .windows(2)
            .map(|pair| format_history_since(&pair[1], pair[0].history().len()).join(" "))
            .collect();
        *self = Replay {
            positions,
            computer,
            turns,
            ..Replay::default()
        };
        self.show(0);
    }

    pub fn apply(&mut self, command: ReplayCommand, now: f64, motion: Motion) {
        match command {
            ReplayCommand::Show(at) => {
                self.pause();
                self.show(at);
            }
            ReplayCommand::Back => {
                self.pause();
                self.show(self.at.saturating_sub(1));
            }
            ReplayCommand::Forward => {
                self.pause();
                self.step(now, motion);
            }
            ReplayCommand::PlayPause => self.play_or_pause(now, motion),
        }
    }

    /// Moves playing on, and ends an animation that has run its course.
    /// Returns how many seconds it can wait for its next frame, or `None` if
    /// nothing is moving.
    pub fn tick(&mut self, now: f64, motion: Motion) -> Option<f64> {
        if self
            .running
            .as_ref()
            .is_some_and(|r| r.transition.is_done((now - r.started) as f32))
        {
            self.running = None;
        }
        if self.next_step.is_some_and(|due| now >= due) {
            self.step(now, motion);
            self.next_step = self.can_go_forward().then_some(now + STEP_SECONDS);
        }
        if self.running.is_some() {
            Some(0.0)
        } else {
            self.next_step.map(|due| (due - now).max(0.0))
        }
    }

    pub fn pause(&mut self) {
        self.next_step = None;
    }

    pub fn is_playing(&self) -> bool {
        self.next_step.is_some()
    }

    /// The position on show; `None` until a game has been left.
    pub fn position(&self) -> Option<&GameState> {
        self.positions.get(self.at)
    }

    /// Which position is on show, counting turns from the first.
    pub fn at(&self) -> usize {
        self.at
    }

    /// The game's final position, or where it was left.
    pub fn end(&self) -> Option<&GameState> {
        self.positions.last()
    }

    pub fn computer_side(&self) -> Option<Side> {
        self.computer
    }

    /// The notation of each turn, in order: `turns()[n]` leads to position
    /// `n + 1`.
    pub fn turns(&self) -> &[String] {
        &self.turns
    }

    /// The whole game in canonical notation, as the game's own log has it.
    pub fn notation(&self) -> Vec<String> {
        self.end().map(format_history).unwrap_or_default()
    }

    pub fn can_go_back(&self) -> bool {
        self.at > 0
    }

    pub fn can_go_forward(&self) -> bool {
        self.at + 1 < self.positions.len()
    }

    /// The pieces to draw at time `now`.
    pub fn sprites(&self, now: f64) -> Vec<Sprite> {
        match &self.running {
            Some(running) => running.transition.sprites((now - running.started) as f32),
            None => resting_sprites(&self.pieces),
        }
    }

    /// Where pieces arrived in the turn that led here, once it has been shown.
    pub fn arrivals(&self) -> &[Coord] {
        match self.running {
            Some(_) => &[],
            None => &self.arrivals,
        }
    }

    fn show(&mut self, at: usize) {
        let Some(last) = self.positions.len().checked_sub(1) else {
            return;
        };
        self.at = at.min(last);
        self.pieces = pieces_of(&self.positions[self.at]);
        self.arrivals = match self.at.checked_sub(1) {
            Some(earlier) => {
                let before = pieces_of(&self.positions[earlier]);
                self.pieces
                    .iter()
                    .filter(|p| !before.contains(p))
                    .map(|p| p.coord)
                    .collect()
            }
            None => Vec::new(),
        };
        self.running = None;
    }

    /// One turn forward, animated.
    fn step(&mut self, now: f64, motion: Motion) {
        if !self.can_go_forward() {
            return;
        }
        let before = std::mem::take(&mut self.pieces);
        self.show(self.at + 1);
        self.running = Some(Running {
            transition: Transition::between(&before, &self.pieces, motion),
            started: now,
        });
    }

    fn play_or_pause(&mut self, now: f64, motion: Motion) {
        if self.next_step.take().is_some() || self.positions.len() < 2 {
            return;
        }
        if self.can_go_forward() {
            self.step(now, motion);
        } else {
            // From the top, with a moment to take in where it starts.
            self.show(0);
        }
        self.next_step = self.can_go_forward().then_some(now + STEP_SECONDS);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::LiveSession;
    use amalgam_cli::driver::{self, Depth};
    use amalgam_client::GamePhase;

    /// The start of play and `turns` turns after it, as a game against the
    /// computer records them.
    fn a_game(turns: usize) -> Vec<GameState> {
        let depth = Depth::new(1).expect("one is not zero");
        let mut session = LiveSession::against_computer(Side::Circle);
        for _ in 0..turns {
            let side = session.side();
            while session.side() == side && session.phase() == GamePhase::Playing {
                let action = driver::choose(session.state(), depth)
                    .expect("searchable")
                    .expect("an action");
                session.apply_engine_action(action).expect("it is legal");
            }
        }
        let positions = session.positions_played();
        assert_eq!(positions.len(), turns + 1);
        positions
    }

    fn replay_of(positions: &[GameState]) -> Replay {
        let mut replay = Replay::default();
        replay.keep(positions.to_vec(), Some(Side::Circle));
        replay
    }

    fn command(replay: &mut Replay, command: ReplayCommand) {
        replay.apply(command, 0.0, Motion::INSTANT);
    }

    #[test]
    fn a_game_opens_paused_at_its_start_with_every_turn_written_down() {
        let positions = a_game(3);
        let replay = replay_of(&positions);
        assert!(replay.position() == Some(&positions[0]));
        assert!(!replay.is_playing() && !replay.can_go_back() && replay.can_go_forward());
        let prefixes: Vec<&str> = replay.turns().iter().map(|line| &line[..3]).collect();
        assert_eq!(prefixes, ["1S:", "1C:", "2S:"]);
        let record = replay.notation();
        assert_eq!(record, format_history(&positions[3]));
        assert!(record.ends_with(replay.turns()), "the same lines");
    }

    #[test]
    fn stepping_and_jumping_move_through_the_turns() {
        let positions = a_game(3);
        let mut replay = replay_of(&positions);
        command(&mut replay, ReplayCommand::Back);
        assert_eq!(replay.at(), 0, "nothing earlier");
        command(&mut replay, ReplayCommand::Forward);
        assert!(replay.position() == Some(&positions[1]));
        command(&mut replay, ReplayCommand::Show(99));
        assert!(replay.position() == Some(&positions[3]));
        assert!(!replay.can_go_forward());
        command(&mut replay, ReplayCommand::Forward);
        assert_eq!(replay.at(), 3);
        command(&mut replay, ReplayCommand::Back);
        assert!(replay.position() == Some(&positions[2]));
    }

    #[test]
    fn playing_takes_a_turn_at_a_time_and_stops_at_the_end() {
        let mut replay = replay_of(&a_game(3));
        command(&mut replay, ReplayCommand::PlayPause);
        assert_eq!(replay.at(), 1, "the first turn at once");
        assert_eq!(replay.tick(0.5, Motion::INSTANT), Some(STEP_SECONDS - 0.5));
        assert_eq!(replay.at(), 1, "not due yet");
        replay.tick(STEP_SECONDS, Motion::INSTANT);
        assert_eq!(replay.at(), 2);
        replay.tick(2.0 * STEP_SECONDS, Motion::INSTANT);
        assert_eq!(replay.at(), 3);
        assert!(!replay.is_playing());
        assert_eq!(replay.tick(100.0, Motion::INSTANT), None);

        // Played again it starts over, resting on the start first.
        command(&mut replay, ReplayCommand::PlayPause);
        assert_eq!(replay.at(), 0);
        assert!(replay.is_playing());
        command(&mut replay, ReplayCommand::PlayPause);
        assert!(!replay.is_playing());
        assert_eq!(replay.tick(100.0, Motion::INSTANT), None);
        assert_eq!(replay.at(), 0);
    }

    #[test]
    fn stepping_by_hand_stops_the_playing() {
        let mut replay = replay_of(&a_game(3));
        for by_hand in [
            ReplayCommand::Forward,
            ReplayCommand::Back,
            ReplayCommand::Show(1),
        ] {
            command(&mut replay, ReplayCommand::Show(0));
            command(&mut replay, ReplayCommand::PlayPause);
            assert!(replay.is_playing());
            command(&mut replay, by_hand);
            assert!(!replay.is_playing(), "{by_hand:?}");
        }
    }

    #[test]
    fn a_step_forward_is_animated_and_a_jump_is_not() {
        let mut replay = replay_of(&a_game(1));
        let drawn = |replay: &Replay, now: f64| {
            let mut sprites: Vec<String> = replay
                .sprites(now)
                .iter()
                .map(|s| format!("{s:?}"))
                .collect();
            sprites.sort();
            sprites
        };
        let start = drawn(&replay, 0.0);

        replay.apply(ReplayCommand::Forward, 10.0, Motion::STANDARD);
        assert_eq!(replay.tick(10.0, Motion::STANDARD), Some(0.0));
        assert_eq!(drawn(&replay, 10.0), start, "it sets out from where it was");
        assert!(replay.arrivals().is_empty(), "nothing has arrived yet");
        assert_eq!(replay.tick(11.0, Motion::STANDARD), None, "over");
        assert_ne!(drawn(&replay, 11.0), start);
        assert!(!replay.arrivals().is_empty());

        replay.apply(ReplayCommand::Back, 20.0, Motion::STANDARD);
        assert_eq!(replay.tick(20.0, Motion::STANDARD), None);
        assert_eq!(drawn(&replay, 20.0), start);
        replay.apply(ReplayCommand::Show(1), 30.0, Motion::STANDARD);
        assert_eq!(replay.tick(30.0, Motion::STANDARD), None);
    }

    #[test]
    fn a_game_with_nothing_in_it_leaves_the_one_before() {
        let mut replay = Replay::default();
        assert!(replay.position().is_none() && replay.notation().is_empty());
        command(&mut replay, ReplayCommand::PlayPause);
        command(&mut replay, ReplayCommand::Forward);
        assert!(!replay.is_playing() && !replay.can_go_forward());

        let positions = a_game(1);
        replay.keep(positions.clone(), None);
        replay.keep(Vec::new(), Some(Side::Square));
        assert!(replay.end() == positions.last());
        assert_eq!(replay.computer_side(), None);
    }

    #[test]
    fn a_game_left_before_any_turn_has_only_its_start() {
        let mut replay = replay_of(&a_game(0));
        assert!(replay.turns().is_empty());
        command(&mut replay, ReplayCommand::PlayPause);
        assert!(!replay.is_playing() && replay.at() == 0);
    }
}
