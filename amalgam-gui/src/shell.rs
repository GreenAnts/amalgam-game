//! The application's navigational state: the navigator, the live game (if
//! any) and a pending leave-confirmation. Pure (no egui) so that "leaving
//! drops every trace of the game" is testable.

use crate::game::GamePage;
use crate::lab::AiLab;
use crate::nav::{Navigator, Outcome, Page, Workbench};
use crate::openings::OpeningBook;
use crate::replay::Replay;
use crate::theme::{Motion, Theme};
use amalgam_client::GamePhase;
use amalgam_engine::Side;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confirm {
    /// Leaving would end the game in progress (NAV-07). Carries where the
    /// user was headed.
    LeaveGame { to: Page },
    /// Leaving the Sandbox's hotseat game for its editor would end it.
    EndHotseat,
}

pub struct Shell {
    nav: Navigator,
    pub game: Option<GamePage>,
    pub confirm: Option<Confirm>,
    /// The AI Lab workbench's position. It is not a game, and it keeps its
    /// place while other pages are on screen.
    pub lab: AiLab,
    /// The Replay workbench's game, which likewise outlives its page.
    pub replay: Replay,
    openings: OpeningBook,
    /// The side the computer takes in the game on the live match page.
    computer_side: Side,
}

impl Shell {
    pub fn launch(openings: OpeningBook) -> Self {
        Self {
            nav: Navigator::launch(),
            game: None,
            confirm: None,
            lab: AiLab::new(),
            replay: Replay::default(),
            openings,
            computer_side: Side::Circle,
        }
    }

    /// Read-only view of navigation. All changes go through the shell so the
    /// game's lifetime can never disagree with the current page.
    pub fn nav(&self) -> &Navigator {
        &self.nav
    }

    pub fn page(&self) -> Page {
        self.nav.page()
    }

    /// Switching workbench is refused while the Sandbox is running a hotseat
    /// game: the game owns the Workshop's board until it is left.
    pub fn select_workbench(&mut self, workbench: Workbench) {
        if !self.hotseat_active() {
            self.nav.select_workbench(workbench);
        }
    }

    /// The Sandbox is running a hotseat game (SAN-12..16, WRK-11). The game
    /// lives inside the Workshop page; it is not a page of its own.
    pub fn hotseat_active(&self) -> bool {
        self.nav.page() == Page::Workshop && self.game.is_some()
    }

    /// Opens the Workshop on its Sandbox workbench, from anywhere that has a
    /// shortcut to it.
    pub fn open_sandbox(&mut self, theme: &Theme) {
        self.go(Page::Workshop, theme);
        if self.nav.page() == Page::Workshop {
            self.select_workbench(Workbench::Sandbox);
        }
    }

    /// Opens the live match page on a new game against the computer, which
    /// takes `computer`'s side.
    pub fn play_computer(&mut self, computer: Side, theme: &Theme) {
        self.computer_side = computer;
        self.go(Page::Game, theme);
    }

    /// Starts a fresh standard-rules hotseat game on the Sandbox's board.
    /// There is no editor yet to supply a position, so it starts at setup.
    pub fn start_hotseat(&mut self, theme: &Theme) {
        let in_sandbox =
            self.nav.page() == Page::Workshop && self.nav.workbench() == Workbench::Sandbox;
        if in_sandbox && self.game.is_none() {
            self.game = Some(GamePage::new(theme, self.openings.clone()));
        }
    }

    /// Back to the Sandbox's editor. A game in progress asks first.
    pub fn end_hotseat(&mut self) {
        if !self.hotseat_active() {
            return;
        }
        if self.game_in_progress() {
            self.confirm = Some(Confirm::EndHotseat);
        } else {
            self.drop_game();
        }
    }

    /// Ends the game being hosted. Its positions go to Replay and the AI Lab;
    /// nothing else of it survives (NAV-08).
    fn drop_game(&mut self) {
        let Some(game) = self.game.take() else {
            return;
        };
        // A game nothing was done in is no reason to lose the one before it.
        if game.in_progress() || game.session.phase() == GamePhase::GameOver {
            let positions = game.session.positions_played();
            self.replay
                .keep(positions.clone(), game.session.computer_side());
            self.lab.keep_last_game(positions);
        }
    }

    /// Lets the AI Lab search while it is on screen. True while there is an
    /// answer to wait for.
    pub fn tick_lab(&mut self) -> bool {
        self.nav.page() == Page::Workshop
            && self.nav.workbench() == Workbench::AiLab
            && self.lab.tick()
    }

    /// Plays the replay while it is on screen, and holds it otherwise. Returns
    /// how many seconds it can wait for its next frame, if it needs one.
    pub fn tick_replay(&mut self, now: f64, motion: Motion) -> Option<f64> {
        if self.nav.page() == Page::Workshop && self.nav.workbench() == Workbench::Replay {
            self.replay.tick(now, motion)
        } else {
            self.replay.pause();
            None
        }
    }

    /// Takes the position the replay is showing to the AI Lab.
    pub fn open_replay_in_lab(&mut self) {
        if self.replay.position().is_some() {
            self.lab.show_last_game(self.replay.at());
            self.select_workbench(Workbench::AiLab);
        }
    }

    fn game_in_progress(&self) -> bool {
        self.game.as_ref().is_some_and(GamePage::in_progress)
    }

    pub fn go(&mut self, to: Page, theme: &Theme) {
        let in_progress = self.game_in_progress();
        let outcome = self.nav.request(to, in_progress);
        self.apply(outcome, theme);
    }

    pub fn back(&mut self, theme: &Theme) {
        let in_progress = self.game_in_progress();
        let outcome = self.nav.back(in_progress);
        self.apply(outcome, theme);
    }

    fn apply(&mut self, outcome: Outcome, theme: &Theme) {
        match outcome {
            Outcome::Unchanged => {}
            Outcome::NeedsLeaveConfirmation(to) => self.confirm = Some(Confirm::LeaveGame { to }),
            Outcome::Moved => self.arrived(theme),
        }
    }

    pub fn confirm_leave(&mut self, theme: &Theme) {
        match self.confirm.take() {
            Some(Confirm::LeaveGame { to }) => {
                self.nav.move_to(to);
                self.arrived(theme);
            }
            Some(Confirm::EndHotseat) => self.drop_game(),
            None => {}
        }
    }

    pub fn cancel_leave(&mut self) {
        self.confirm = None;
    }

    /// Entering the game page starts a fresh game against the computer;
    /// leaving any page drops its game entirely, so no selection, highlight or
    /// session can go stale (NAV-08, INT-022). A hotseat game is started on
    /// purpose, never on arrival.
    fn arrived(&mut self, theme: &Theme) {
        if self.nav.page() == Page::Game {
            if self.game.is_none() {
                self.game = Some(GamePage::against_computer(
                    theme,
                    self.openings.clone(),
                    self.computer_side,
                ));
            }
        } else {
            self.drop_game();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{Command, Interaction};
    use crate::lab::{LabCommand, Source};
    use crate::replay::ReplayCommand;
    use crate::theme::{ColorMode, ThemeId};
    use amalgam_client::{ActionIntent, GamePhase};

    fn theme() -> Theme {
        let mut theme = Theme::resolve(ThemeId::Default, ColorMode::Dark);
        theme.motion = Motion::INSTANT;
        theme
    }

    fn place_one_gem(page: &mut GamePage) {
        let (kind, _) = page.session.setup_remaining()[0];
        page.dispatch(Command::Pick(kind));
        let coord = page.session.setup_coords()[0];
        page.dispatch(Command::Click(coord));
    }

    fn make_a_move(page: &mut GamePage) {
        let (from, to) = page
            .facts()
            .options
            .iter()
            .find_map(|o| match o.action {
                ActionIntent::Move { from, to } => Some((from, to)),
                _ => None,
            })
            .expect("a move is on offer");
        page.dispatch(Command::Click(from));
        page.dispatch(Command::Click(to));
    }

    #[test]
    fn nav_01_launch_shows_the_dashboard_with_no_game() {
        let shell = Shell::launch(OpeningBook::load(None).0);
        assert_eq!(shell.page(), Page::Dashboard);
        assert!(shell.game.is_none());
    }

    #[test]
    fn entering_play_starts_a_game_and_an_untouched_one_leaves_silently() {
        let t = theme();
        let mut shell = Shell::launch(OpeningBook::load(None).0);
        // Whichever side the computer takes, even before it has moved.
        for computer in [Side::Square, Side::Circle] {
            shell.play_computer(computer, &t);
            assert_eq!(shell.page(), Page::Game);
            let game = shell.game.as_ref().expect("a game");
            assert_eq!(game.session.computer_side(), Some(computer));
            shell.go(Page::Dashboard, &t);
            assert!(shell.confirm.is_none());
            assert!(shell.game.is_none());
        }
    }

    #[test]
    fn nav_07_08_leaving_a_game_in_progress_confirms_then_drops_it_entirely() {
        let t = theme();
        let mut shell = Shell::launch(OpeningBook::load(None).0);
        shell.play_computer(Side::Circle, &t);
        make_a_move(shell.game.as_mut().unwrap());

        shell.go(Page::Dashboard, &t);
        assert_eq!(
            shell.confirm,
            Some(Confirm::LeaveGame {
                to: Page::Dashboard
            })
        );
        assert_eq!(shell.page(), Page::Game, "nothing moves before confirming");

        shell.cancel_leave();
        assert!(shell.confirm.is_none() && shell.game.is_some());

        shell.go(Page::Dashboard, &t);
        shell.confirm_leave(&t);
        assert_eq!(shell.page(), Page::Dashboard);
        assert!(
            shell.game.is_none(),
            "no stale selection or session survives"
        );

        // Coming back starts from scratch.
        shell.play_computer(Side::Circle, &t);
        let game = shell.game.as_ref().unwrap();
        assert_eq!(game.session.phase(), GamePhase::Playing);
        assert_eq!(game.session.view().turn_number, 1);
        assert!(!game.session.can_undo() && !game.in_progress());
        assert_eq!(game.interaction, Interaction::Idle);
    }

    #[test]
    fn nav_07_a_finished_game_leaves_without_asking() {
        let t = theme();
        let mut shell = Shell::launch(OpeningBook::load(None).0);
        shell.play_computer(Side::Circle, &t);
        let game = shell.game.as_mut().unwrap();
        game.run_terminal_line(":scenario fire_basic");
        game.dispatch(Command::Ability(crate::game::Ability::Fire));
        let target = game
            .interaction
            .overlays(&game.facts())
            .targets
            .first()
            .copied()
            .expect("a fire target");
        game.dispatch(Command::Click(target));
        assert_eq!(game.session.phase(), GamePhase::GameOver);
        shell.go(Page::Workshop, &t);
        assert!(shell.confirm.is_none());
        assert_eq!(shell.page(), Page::Workshop);
    }

    // ---- the AI Lab ----------------------------------------------------

    #[test]
    fn a_game_that_is_left_can_be_looked_into_in_the_ai_lab() {
        let t = theme();
        let mut shell = Shell::launch(OpeningBook::load(None).0);
        shell.play_computer(Side::Circle, &t);
        let start = shell.game.as_ref().unwrap().session.state().clone();
        make_a_move(shell.game.as_mut().unwrap());
        let left = shell.game.as_ref().unwrap().session.state().clone();

        shell.go(Page::Workshop, &t);
        shell.confirm_leave(&t);
        assert_eq!(shell.lab.source(), Source::LastGame);
        assert!(*shell.lab.position() == left, "as it stood");
        shell.lab.apply(LabCommand::Back);
        assert!(*shell.lab.position() == start, "and where it began");

        // A game nothing was done in does not take its place.
        shell.play_computer(Side::Circle, &t);
        shell.go(Page::Workshop, &t);
        shell.lab.apply(LabCommand::Load(Source::LastGame));
        assert!(*shell.lab.position() == left);
    }

    #[test]
    fn a_finished_game_gives_the_ai_lab_the_position_before_the_end() {
        let t = theme();
        let mut shell = Shell::launch(OpeningBook::load(None).0);
        shell.play_computer(Side::Circle, &t);
        let game = shell.game.as_mut().unwrap();
        game.run_terminal_line(":scenario fire_basic");
        game.dispatch(Command::Ability(crate::game::Ability::Fire));
        let target = game.interaction.overlays(&game.facts()).targets[0];
        game.dispatch(Command::Click(target));
        assert_eq!(game.session.phase(), GamePhase::GameOver);

        shell.go(Page::Workshop, &t);
        assert_eq!(shell.lab.source(), Source::LastGame);
        assert_eq!(
            shell.lab.winner(),
            None,
            "there is still a choice to look at"
        );
        assert!(shell.lab.can_go_forward(), "and then how it ended");
    }

    #[test]
    fn a_hotseat_game_that_is_ended_goes_to_replay_and_the_ai_lab_once_play_has_begun() {
        let t = theme();
        let mut shell = sandbox(&t);
        shell.start_hotseat(&t);
        place_one_gem(shell.game.as_mut().unwrap());
        shell.end_hotseat();
        shell.confirm_leave(&t);
        assert!(
            !shell.lab.sources().contains(&Source::LastGame),
            "left during setup: nothing the bot could search"
        );
        assert!(shell.replay.position().is_none(), "nor anything to replay");

        shell.start_hotseat(&t);
        let game = shell.game.as_mut().unwrap();
        game.run_terminal_line(":scenario tactic_goal_progress");
        make_a_move(game);
        let left = game.session.state().clone();
        shell.end_hotseat();
        shell.confirm_leave(&t);
        assert_eq!(shell.lab.source(), Source::LastGame);
        assert!(*shell.lab.position() == left);
        assert!(shell.lab.can_go_back(), "and where it began");
        assert!(shell.replay.end() == Some(&left));
        assert_eq!(shell.replay.computer_side(), None);
    }

    #[test]
    fn the_ai_lab_searches_only_while_it_is_on_screen() {
        let t = theme();
        let mut shell = Shell::launch(OpeningBook::load(None).0);
        assert!(!shell.tick_lab(), "not on the Dashboard");
        shell.go(Page::Workshop, &t);
        assert!(!shell.tick_lab(), "not on another workbench");
        shell.select_workbench(Workbench::AiLab);
        assert!(shell.tick_lab());
    }

    // ---- Replay ----------------------------------------------------------

    #[test]
    fn a_game_that_is_left_can_be_replayed_and_taken_to_the_ai_lab() {
        let t = theme();
        let mut shell = Shell::launch(OpeningBook::load(None).0);
        shell.play_computer(Side::Circle, &t);
        let start = shell.game.as_ref().unwrap().session.state().clone();
        make_a_move(shell.game.as_mut().unwrap());
        let left = shell.game.as_ref().unwrap().session.state().clone();
        shell.go(Page::Workshop, &t);
        shell.confirm_leave(&t);

        assert_eq!(shell.replay.computer_side(), Some(Side::Circle));
        assert!(shell.replay.position() == Some(&start), "from the start");
        assert!(shell.replay.end() == Some(&left));
        assert_eq!(shell.replay.turns().len(), 1);

        shell.select_workbench(Workbench::Replay);
        shell.open_replay_in_lab();
        assert_eq!(shell.nav().workbench(), Workbench::AiLab);
        assert_eq!(shell.lab.source(), Source::LastGame);
        assert!(*shell.lab.position() == start, "the position replay was on");
        shell.lab.apply(LabCommand::Forward);
        assert!(*shell.lab.position() == left, "with the turns after it");
    }

    #[test]
    fn a_replay_plays_only_while_it_is_on_screen() {
        let t = theme();
        let mut shell = Shell::launch(OpeningBook::load(None).0);
        shell.play_computer(Side::Circle, &t);
        make_a_move(shell.game.as_mut().unwrap());
        shell.go(Page::Workshop, &t);
        shell.confirm_leave(&t);
        shell.select_workbench(Workbench::Replay);
        shell
            .replay
            .apply(ReplayCommand::Show(1), 0.0, Motion::INSTANT);
        shell
            .replay
            .apply(ReplayCommand::PlayPause, 0.0, Motion::INSTANT);
        assert!(shell.tick_replay(0.0, Motion::INSTANT).is_some());

        shell.select_workbench(Workbench::Sandbox);
        assert_eq!(shell.tick_replay(100.0, Motion::INSTANT), None);
        assert!(!shell.replay.is_playing() && shell.replay.at() == 0);
    }

    // ---- the Sandbox's hotseat game (SAN-12..16, WRK-11) ----------------

    fn sandbox(t: &Theme) -> Shell {
        let mut shell = Shell::launch(OpeningBook::load(None).0);
        shell.go(Page::Workshop, t);
        shell
    }

    #[test]
    fn hotseat_is_a_sandbox_mode_and_starts_nowhere_else() {
        let t = theme();
        let mut shell = Shell::launch(OpeningBook::load(None).0);
        shell.start_hotseat(&t);
        assert!(shell.game.is_none(), "not on the Workshop at all");

        shell.go(Page::Workshop, &t);
        shell.select_workbench(Workbench::Replay);
        shell.start_hotseat(&t);
        assert!(shell.game.is_none(), "only the Sandbox plays hotseat");
        assert!(!shell.hotseat_active());

        shell.select_workbench(Workbench::Sandbox);
        shell.start_hotseat(&t);
        assert!(shell.hotseat_active());
        assert_eq!(
            shell.page(),
            Page::Workshop,
            "inside the Workshop, not a page"
        );
    }

    #[test]
    fn a_hotseat_game_owns_the_workshop_until_it_is_left() {
        let t = theme();
        let mut shell = sandbox(&t);
        shell.start_hotseat(&t);
        shell.select_workbench(Workbench::AiLab);
        assert_eq!(shell.nav().workbench(), Workbench::Sandbox);

        shell.end_hotseat();
        assert!(!shell.hotseat_active());
        shell.select_workbench(Workbench::AiLab);
        assert_eq!(shell.nav().workbench(), Workbench::AiLab);
    }

    #[test]
    fn san_16_leaving_an_untouched_hotseat_game_asks_nothing() {
        let t = theme();
        let mut shell = sandbox(&t);
        shell.start_hotseat(&t);
        shell.end_hotseat();
        assert!(shell.confirm.is_none() && shell.game.is_none());
        assert_eq!(shell.page(), Page::Workshop);
    }

    #[test]
    fn san_16_leaving_a_hotseat_game_in_progress_confirms_then_stays_in_the_workshop() {
        let t = theme();
        let mut shell = sandbox(&t);
        shell.start_hotseat(&t);
        place_one_gem(shell.game.as_mut().unwrap());

        shell.end_hotseat();
        assert_eq!(shell.confirm, Some(Confirm::EndHotseat));
        assert!(shell.game.is_some(), "nothing is dropped before confirming");

        shell.cancel_leave();
        assert!(shell.confirm.is_none() && shell.game.is_some());

        shell.end_hotseat();
        shell.confirm_leave(&t);
        assert!(shell.game.is_none());
        assert_eq!(
            shell.page(),
            Page::Workshop,
            "the editor, not the Dashboard"
        );
    }

    #[test]
    fn nav_07_08_leaving_the_workshop_mid_hotseat_confirms_then_drops_the_game() {
        let t = theme();
        let mut shell = sandbox(&t);
        shell.start_hotseat(&t);
        place_one_gem(shell.game.as_mut().unwrap());

        shell.back(&t);
        assert_eq!(
            shell.confirm,
            Some(Confirm::LeaveGame {
                to: Page::Dashboard
            })
        );
        assert_eq!(shell.page(), Page::Workshop);

        shell.confirm_leave(&t);
        assert_eq!(shell.page(), Page::Dashboard);
        assert!(shell.game.is_none(), "no hotseat game outlives its page");

        // Coming back finds the editor, not the old game.
        shell.go(Page::Workshop, &t);
        assert!(shell.game.is_none());
    }

    #[test]
    fn the_dashboards_sandbox_shortcut_lands_on_the_sandbox_even_after_another_workbench() {
        let t = theme();
        let mut shell = sandbox(&t);
        shell.select_workbench(Workbench::Replay);
        shell.go(Page::Dashboard, &t);
        shell.open_sandbox(&t);
        assert_eq!(shell.page(), Page::Workshop);
        assert_eq!(shell.nav().workbench(), Workbench::Sandbox);
    }

    #[test]
    fn back_from_settings_opened_on_the_dashboard_returns_there() {
        let t = theme();
        let mut shell = Shell::launch(OpeningBook::load(None).0);
        shell.go(Page::Settings, &t);
        shell.back(&t);
        assert_eq!(shell.page(), Page::Dashboard);
    }
}
