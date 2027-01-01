//! The live game page: session + interaction + presentation state, and the
//! one place commands are applied. The UI reads this and emits [`Command`]s;
//! it never mutates game state itself.

mod anim;
mod areas;
mod command;
mod computer;
mod interaction;
mod plans;
mod session;

pub use anim::{resting_sprites, Transition};
pub use command::{piece_name, Ability, Command};
pub use computer::DEPTH as COMPUTER_DEPTH;
pub use interaction::{AbilityState, Facts, Interaction, Overlays};
pub use session::{LiveSession, MatchKind};

use crate::board::Sprite;
use crate::keys::{KeyAction, KeyMap};
use crate::openings::{Opening, OpeningBook};
use crate::terminal::{TerminalEffect, TerminalEnvironment};
use crate::theme::Theme;
use amalgam_client::{ActionIntent, EngineError, GamePhase};
use amalgam_engine::{Action, Coord, Side, WinResult};
use computer::{Computer, Step};
use eframe::egui::{self, Key};
use plans::SetupPlans;
use std::time::Duration;

const TOAST_SECONDS: f64 = 3.0;
/// How often to look for the computer's answer while it searches.
const COMPUTER_POLL: Duration = Duration::from_millis(50);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RailTab {
    Log,
    Chat,
    Terminal,
}

impl RailTab {
    /// Visible order; `Ctrl+n` selects the nth (KEY-12).
    pub const ALL: [RailTab; 3] = [RailTab::Log, RailTab::Chat, RailTab::Terminal];

    pub fn label(self) -> &'static str {
        match self {
            RailTab::Log => "Log",
            RailTab::Chat => "Chat",
            RailTab::Terminal => "Terminal",
        }
    }

    /// Chat needs another player; it stays visible but muted in local play.
    pub fn available(self, kind: MatchKind) -> bool {
        self != RailTab::Chat || kind == MatchKind::Online
    }
}

/// Borrows only the session, so callers can hold the facts while mutating
/// other fields of the page (e.g. the interaction).
fn facts_of(session: &LiveSession) -> Facts<'_> {
    let view = session.view();
    Facts {
        phase: view.phase,
        side: view.current_side,
        options: session.options(),
        areas: session.areas(),
        pieces: &view.pieces,
        setup_coords: session.setup_coords(),
        setup_remaining: session.setup_remaining(),
    }
}

#[derive(Debug, Clone)]
pub struct Toast {
    pub text: String,
    pub error: bool,
    expires: f64,
}

struct Running {
    transition: Transition,
    started: f64,
    side_before: Side,
}

/// Where the pointer is on the board, in the two ways the page cares about.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Pointer {
    /// The intersection under it, if it is on one.
    pub coord: Option<Coord>,
    /// Its position in grid space, wherever it is, so a Wave's or Sap's box
    /// can be pointed into anywhere inside it.
    pub grid: Option<(f32, f32)>,
}

/// Transient hover state. `preview_action` is only called when the hovered
/// *option* changes, never per frame (PREQ-02).
#[derive(Debug, Default)]
struct Hover {
    coord: Option<Coord>,
    intent: Option<ActionIntent>,
    eliminated: Vec<Coord>,
    sources: Vec<Coord>,
    /// The area being aimed at while a Wave or Sap is targeted: an index into
    /// `Overlays::areas`.
    area: Option<usize>,
    preview_unavailable: bool,
}

pub struct GamePage {
    pub session: LiveSession,
    pub interaction: Interaction,
    pub terminal: TerminalEnvironment,
    pub tab: RailTab,
    pub toast: Option<Toast>,
    pub quit_requested: bool,
    overlays: Overlays,
    overlays_valid: bool,
    hover: Hover,
    running: Option<Running>,
    now: f64,
    motion: crate::theme::Motion,
    openings: OpeningBook,
    plans: SetupPlans,
    notation: Vec<String>,
    cache_revision: u64,
    /// The opponent in a game against the computer; idle otherwise.
    computer: Computer,
    /// Whether the person has changed this game, which is what leaving a game
    /// against the computer would lose.
    touched: bool,
}

impl GamePage {
    /// A hotseat game, from the first placement.
    pub fn new(theme: &Theme, openings: OpeningBook) -> Self {
        Self::with_session(LiveSession::new_local(), theme, openings)
    }

    /// A game against the computer, which plays `computer`.
    pub fn against_computer(theme: &Theme, openings: OpeningBook, computer: Side) -> Self {
        Self::with_session(LiveSession::against_computer(computer), theme, openings)
    }

    fn with_session(session: LiveSession, theme: &Theme, openings: OpeningBook) -> Self {
        let interaction = Interaction::resting(session.phase());
        let mut page = Self {
            session,
            interaction,
            terminal: TerminalEnvironment::new(),
            tab: RailTab::Log,
            toast: None,
            quit_requested: false,
            overlays: Overlays::default(),
            overlays_valid: false,
            hover: Hover::default(),
            running: None,
            now: 0.0,
            motion: theme.motion,
            openings,
            plans: SetupPlans::default(),
            notation: Vec::new(),
            cache_revision: u64::MAX,
            computer: Computer::new(),
            touched: false,
        };
        page.refresh_caches();
        page
    }

    // ---- per-frame driving -------------------------------------------------

    /// Advances clocks, finishes animations, expires toasts and rebuilds the
    /// caches that depend on the state revision or interaction.
    pub fn tick(&mut self, ctx: &egui::Context, theme: &Theme) {
        self.now = ctx.input(|i| i.time);
        self.motion = theme.motion;
        if let Some(running) = &self.running {
            let t = (self.now - running.started) as f32;
            if running.transition.is_done(t) {
                self.running = None;
                self.invalidate();
            } else {
                ctx.request_repaint();
            }
        }
        if let Some(toast) = &self.toast {
            if self.now >= toast.expires {
                self.toast = None;
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(250));
            }
        }
        if let Some(delay) = self.advance_computer() {
            ctx.request_repaint_after(delay);
        }
        self.refresh_caches();
        self.advance_plans();
    }

    fn refresh_caches(&mut self) {
        if self.cache_revision != self.session.revision() {
            self.cache_revision = self.session.revision();
            self.notation = self.session.notation();
            self.overlays_valid = false;
        }
        if !self.overlays_valid {
            let facts = self.facts();
            self.overlays = self.interaction.overlays(&facts);
            self.overlays_valid = true;
        }
    }

    /// Keyboard commands. Suppressed while a text field has focus (KEY-02).
    pub fn handle_keys(&mut self, ctx: &egui::Context, keys: &KeyMap) {
        if ctx.wants_keyboard_input() {
            return;
        }
        for action in ctx.input(|i| keys.pressed(i)) {
            match action {
                KeyAction::Game(command) => self.dispatch(command),
                KeyAction::Tab(n) => {
                    if let Some(tab) = RailTab::ALL.get(n) {
                        self.select_tab(*tab);
                    }
                }
            }
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.dispatch(Command::Cancel);
        }
    }

    // ---- commands ------------------------------------------------------------

    pub fn dispatch(&mut self, command: Command) {
        if self.is_animating() {
            return; // MOV-12: input waits for the presentation to finish
        }
        // The board is the computer's until its turn ends. If it has stopped,
        // undoing is how the person gets the board back.
        if self.session.computer_to_move() && !(command == Command::Undo && self.computer_stopped())
        {
            return;
        }
        match command {
            Command::EndTurn => {
                if self.session.can_end_turn() {
                    let result = self.session.end_turn();
                    self.touched |= result.is_ok();
                    self.after_untransitioned(result.map(|_| ()));
                }
            }
            Command::Undo => {
                if self.session.can_undo() {
                    self.plans.clear(); // a plan must not redo what undo just took back
                    let result = self.session.undo();
                    self.after_untransitioned(result);
                }
            }
            Command::Redo => {
                if self.session.can_redo() {
                    self.plans.clear();
                    let result = self.session.redo();
                    self.after_untransitioned(result);
                }
            }
            Command::UseOpening(index) => self.use_opening(index),
            Command::CancelOpening => self.plans.clear(),
            board_command => {
                let facts = facts_of(&self.session);
                let before = self.interaction;
                let intent = self.interaction.handle(board_command, &facts);
                if let Some(intent) = intent {
                    self.commit(intent);
                } else if before != self.interaction {
                    self.invalidate();
                }
            }
        }
    }

    /// Applies `intent`; true if the engine accepted it.
    fn commit(&mut self, intent: ActionIntent) -> bool {
        let before = self.session.view().pieces.clone();
        let side_before = self.session.side();
        match self.session.apply(intent) {
            Ok(_) => {
                let transition =
                    Transition::new(&before, &self.session.view().pieces, intent, self.motion);
                self.touched = true;
                self.present(transition, side_before);
                true
            }
            Err(err) => {
                self.reject(&err);
                false
            }
        }
    }

    /// Shows an accepted action: a fresh interaction, and its animation.
    fn present(&mut self, transition: Transition, side_before: Side) {
        self.interaction = Interaction::resting(self.session.phase());
        if transition.duration() > 0.0 {
            self.running = Some(Running {
                transition,
                started: self.now,
                side_before,
            });
        }
        self.invalidate();
    }

    /// State changed without a visual transition (end turn, undo, redo).
    fn after_untransitioned(&mut self, result: Result<(), EngineError>) {
        self.running = None;
        self.interaction = Interaction::resting(self.session.phase());
        self.invalidate();
        if let Err(err) = result {
            self.reject(&err);
        }
    }

    /// The engine refused something the GUI had offered: say so, then adopt
    /// the authoritative state so the board cannot drift (MOV-18).
    fn reject(&mut self, err: &EngineError) {
        self.toast_error(format!("Action rejected: {err}"));
        if let Err(refresh_err) = self.session.refresh() {
            self.toast_error(format!("Could not refresh state: {refresh_err}"));
        }
        let facts = self.facts();
        self.interaction = self.interaction.revalidated(&facts);
        self.invalidate();
    }

    pub fn run_terminal_line(&mut self, line: &str) {
        let before = self.session.state().clone();
        let effect = self.terminal.execute(line, self.session.engine_mut());
        // The terminal drives the same engine; adopt whatever it did.
        if let Err(err) = self.session.resync() {
            self.terminal
                .push_line(format!("state refresh failed: {err}"));
        }
        self.touched |= *self.session.state() != before;
        self.running = None;
        self.plans.clear();
        self.interaction = Interaction::resting(self.session.phase());
        self.invalidate();
        match effect {
            TerminalEffect::Quit => self.quit_requested = true,
            TerminalEffect::SwitchMode(_) => self
                .terminal
                .push_line("Mode switching is not available from the game page yet."),
            TerminalEffect::None | TerminalEffect::ClearInteraction => {}
        }
    }

    // ---- saved openings (SET-07..10) -------------------------------------------

    /// Openings the side to move can follow right now: during setup, and only
    /// before that side has placed anything (an opening starts at its first
    /// gem).
    pub fn selectable_openings(&self) -> Vec<&Opening> {
        let view = self.session.view();
        if view.phase != GamePhase::Setup {
            return Vec::new();
        }
        let per_side = view.total_setup_placements / 2;
        let remaining: u32 = self.session.setup_remaining().iter().map(|(_, n)| *n).sum();
        if remaining != per_side {
            return Vec::new();
        }
        self.openings.for_side(self.session.side()).collect()
    }

    fn use_opening(&mut self, index: usize) {
        let Some(opening) = self.selectable_openings().get(index).map(|o| (*o).clone()) else {
            return;
        };
        self.plans.start(self.session.side(), &opening);
        self.invalidate();
    }

    /// The opening the side to move is following, if any. The auto-setup
    /// control belongs to the side to move, so the other side's plan (which
    /// runs on its own turn) is deliberately not reported here.
    pub fn active_opening(&self) -> Option<&str> {
        self.plans.active(self.session.side())
    }

    /// Applies the next planned placement for the side to move, once the
    /// previous action has finished presenting: one placement per turn.
    fn advance_plans(&mut self) {
        if self.session.phase() != GamePhase::Setup {
            self.plans.clear();
            return;
        }
        if self.is_animating() {
            return;
        }
        let Some((kind, coord)) = self.plans.next(self.session.side()) else {
            return;
        };
        if !self.commit(ActionIntent::SetupGem { kind, coord }) {
            self.plans.clear();
            self.toast_error("Opening stopped: a placement was rejected".to_owned());
        }
    }

    // ---- the computer opponent -------------------------------------------------

    /// Moves the computer's turn along without ever waiting for it: starts a
    /// search, or applies the action a search has found. Returns how soon to
    /// look again, while there is something to look for.
    fn advance_computer(&mut self) -> Option<Duration> {
        if self.is_animating() || !self.session.computer_to_move() {
            return None;
        }
        let revision = self.session.revision();
        match self
            .computer
            .step(revision, || self.session.state().clone())
        {
            Step::Wait => (!self.computer.gave_up(revision)).then_some(COMPUTER_POLL),
            Step::Play(action) => {
                self.play_computer(action);
                Some(Duration::ZERO)
            }
            Step::GiveUp(why) => {
                self.toast_error(format!("The computer stopped: {why}"));
                Some(Duration::ZERO)
            }
        }
    }

    /// Applies what the computer chose and shows it like any other action.
    fn play_computer(&mut self, action: Action) {
        let before = self.session.view().pieces.clone();
        let side_before = self.session.side();
        match self.session.apply_engine_action(action) {
            Ok(_) => {
                let transition =
                    Transition::between(&before, &self.session.view().pieces, self.motion);
                self.present(transition, side_before);
            }
            Err(err) => {
                // It came from a search of this very position, so this is a
                // fault. Stop, rather than choose the same action again.
                self.reject(&err);
                self.computer.give_up(self.session.revision());
            }
        }
    }

    /// The computer could not take its turn; the person can only undo.
    pub fn computer_stopped(&self) -> bool {
        self.session.computer_to_move() && self.computer.gave_up(self.session.revision())
    }

    /// Whether the turn on show is the computer's and it is at work on it: from
    /// when the person's last action has been shown until the computer's own
    /// have.
    pub fn computer_is_thinking(&self) -> bool {
        self.session.computer_side() == Some(self.presented_side())
            && (self.is_animating() || self.session.phase() == GamePhase::Playing)
            && !self.computer_stopped()
    }

    pub fn select_tab(&mut self, tab: RailTab) {
        if tab.available(self.session.kind()) {
            self.tab = tab;
        }
    }

    pub fn toast_error(&mut self, text: String) {
        self.toast = Some(Toast {
            text,
            error: true,
            expires: self.now + TOAST_SECONDS,
        });
    }

    pub fn toast_info(&mut self, text: impl Into<String>) {
        self.toast = Some(Toast {
            text: text.into(),
            error: false,
            expires: self.now + TOAST_SECONDS,
        });
    }

    fn invalidate(&mut self) {
        self.overlays_valid = false;
        self.hover = Hover::default();
    }

    // ---- hover ---------------------------------------------------------------

    pub fn update_hover(&mut self, pointer: Pointer) {
        if !self.takes_input() {
            self.hover = Hover::default();
            return;
        }
        // Borrows the session alone, so the hover fields stay assignable.
        let facts = facts_of(&self.session);
        let area = pointer
            .grid
            .and_then(|grid| self.interaction.hover_area(grid, &facts));
        if pointer.coord == self.hover.coord && area == self.hover.area {
            return;
        }
        self.hover.coord = pointer.coord;
        self.hover.area = area;
        let intent = self.interaction.hover_intent(pointer.coord, area, &facts);
        self.hover.sources = self.interaction.hover_sources(pointer.coord, area, &facts);
        if intent == self.hover.intent {
            return;
        }
        self.hover.intent = intent;
        self.hover.eliminated.clear();
        self.hover.preview_unavailable = false;
        if let Some(intent) = intent {
            match self.session.preview(intent) {
                Ok(pieces) => self.hover.eliminated = pieces.iter().map(|p| p.coord).collect(),
                // A backend that cannot preview says so; absence of a list is
                // never presented as "eliminates nothing".
                Err(_) => self.hover.preview_unavailable = true,
            }
        }
    }

    /// A click at `pointer`: inside the box of the Wave or Sap being aimed,
    /// which is the target (ABL-13), or else on an intersection.
    pub fn click(&mut self, pointer: Pointer) {
        let area = {
            let facts = facts_of(&self.session);
            pointer
                .grid
                .and_then(|grid| self.interaction.hover_area(grid, &facts))
        };
        match (area, pointer.coord) {
            (Some(index), _) => self.dispatch(Command::ClickArea(index)),
            (None, Some(coord)) => self.dispatch(Command::Click(coord)),
            (None, None) => {}
        }
    }

    // ---- read access for the UI ----------------------------------------------

    pub fn facts(&self) -> Facts<'_> {
        facts_of(&self.session)
    }

    pub fn overlays(&self) -> &Overlays {
        &self.overlays
    }

    pub fn hovered(&self) -> Option<Coord> {
        self.hover.coord
    }

    /// Pieces the hovered action would eliminate (consequence role).
    pub fn consequence(&self) -> &[Coord] {
        &self.hover.eliminated
    }

    pub fn hover_sources(&self) -> &[Coord] {
        &self.hover.sources
    }

    /// The Wave or Sap area under the pointer, as an index into
    /// `overlays().areas`; `None` when no area is being aimed or the pointer
    /// is outside all of them.
    pub fn focused_area(&self) -> Option<usize> {
        self.hover.area
    }

    pub fn preview_unavailable(&self) -> bool {
        self.hover.preview_unavailable
    }

    pub fn is_animating(&self) -> bool {
        self.running.is_some()
    }

    /// Whether the board takes the person's moves: not while an action is being
    /// shown (MOV-12), nor on the computer's turn.
    pub fn takes_input(&self) -> bool {
        !self.is_animating() && !self.session.computer_to_move()
    }

    /// The side the UI should show as active: during a presentation it is still
    /// the side that just acted (MOV-12).
    pub fn presented_side(&self) -> Side {
        self.running
            .as_ref()
            .map_or_else(|| self.session.side(), |r| r.side_before)
    }

    pub fn sprites(&self) -> Vec<Sprite> {
        match &self.running {
            Some(r) => r.transition.sprites((self.now - r.started) as f32),
            None => resting_sprites(&self.session.view().pieces),
        }
    }

    pub fn winner(&self) -> Option<WinResult> {
        (self.session.phase() == GamePhase::GameOver && !self.is_animating())
            .then(|| self.session.last_win())
            .flatten()
    }

    pub fn notation(&self) -> &[String] {
        &self.notation
    }

    /// True once leaving would throw away play: any placement made, or a
    /// position being played. A pristine setup or a finished game is not.
    /// A game against the computer starts in play, perhaps with the computer
    /// to move, and there only what the person has done counts.
    pub fn in_progress(&self) -> bool {
        match self.session.phase() {
            // `setup_step` is the 1-based number of the placement being made,
            // so the first placement is step 1 and nothing has been done yet.
            GamePhase::Setup => self.session.view().setup_step > 1,
            GamePhase::Playing => self.session.computer_side().is_none() || self.touched,
            GamePhase::GameOver => false,
        }
    }

    pub fn can_end_turn(&self) -> bool {
        self.takes_input() && self.session.can_end_turn()
    }

    pub fn can_undo(&self) -> bool {
        (self.takes_input() || (!self.is_animating() && self.computer_stopped()))
            && self.session.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.takes_input() && self.session.can_redo()
    }

    pub fn ability_state(&self, ability: Ability) -> AbilityState {
        self.facts().ability_state(ability)
    }
}

#[cfg(test)]
mod tests {
    use super::interaction::Targeting;
    use super::*;
    use crate::theme::{ColorMode, Motion, ThemeId};
    use amalgam_cli::driver::Depth;
    use amalgam_client::{DirectEngineClient, EngineClient};
    use amalgam_engine::{Board, GameState, Piece, PieceKind};
    use std::time::Instant;

    fn instant_page() -> GamePage {
        let mut theme = Theme::resolve(ThemeId::Default, ColorMode::Dark);
        theme.motion = Motion::INSTANT;
        GamePage::new(&theme, OpeningBook::load(None).0)
    }

    /// Places every gem on the first valid coordinate until play begins.
    fn finish_setup(page: &mut GamePage) {
        let mut guard = 0;
        while page.session.phase() == GamePhase::Setup {
            guard += 1;
            assert!(guard < 200, "setup must terminate");
            let (kind, _) = *page
                .session
                .setup_remaining()
                .iter()
                .find(|(_, n)| *n > 0)
                .expect("a gem remains to place");
            page.dispatch(Command::Pick(kind));
            let coord = page.session.setup_coords()[0];
            page.dispatch(Command::Click(coord));
        }
    }

    #[test]
    fn setup_runs_end_to_end_through_commands_alone() {
        // SET-01..05, SET-12
        let mut page = instant_page();
        finish_setup(&mut page);
        assert_eq!(page.session.phase(), GamePhase::Playing);
        assert_eq!(page.interaction, Interaction::Idle);
    }

    #[test]
    fn selecting_and_moving_a_piece_changes_the_authoritative_position() {
        // MOV-01, MOV-07
        let mut page = instant_page();
        finish_setup(&mut page);
        let facts = page.facts();
        let (from, to) = facts
            .options
            .iter()
            .find_map(|o| match o.action {
                ActionIntent::Move { from, to } => Some((from, to)),
                _ => None,
            })
            .expect("a legal move exists after setup");
        let side = page.session.side();
        page.dispatch(Command::Click(from));
        assert_eq!(page.interaction, Interaction::Selected(from));
        page.dispatch(Command::Click(to));
        assert!(
            page.session.view().piece_at(to).is_some(),
            "the piece arrived"
        );
        assert!(page.session.view().piece_at(from).is_none());
        assert_eq!(page.interaction, Interaction::Idle, "selection clears");
        assert!(page.session.can_undo());
        assert!(
            page.session.can_end_turn() || page.session.side() != side,
            "a primary action either leaves End Turn available or already passed play"
        );
    }

    #[test]
    fn undo_restores_the_position_before_a_move() {
        // INT-069
        let mut page = instant_page();
        finish_setup(&mut page);
        let before = page.session.view().pieces.clone();
        let (from, to) = page
            .facts()
            .options
            .iter()
            .find_map(|o| match o.action {
                ActionIntent::Move { from, to } => Some((from, to)),
                _ => None,
            })
            .unwrap();
        page.dispatch(Command::Click(from));
        page.dispatch(Command::Click(to));
        page.dispatch(Command::Undo);
        assert_eq!(page.session.view().pieces, before);
    }

    fn load_scenario(page: &mut GamePage, name: &str) {
        page.run_terminal_line(&format!(":scenario {name}"));
        assert_eq!(
            page.session.phase(),
            GamePhase::Playing,
            "scenario `{name}` should load a playing position"
        );
    }

    /// Currently highlighted actionable coordinates (what the board would
    /// mark), computed without a frame tick.
    fn targets(page: &GamePage) -> Vec<Coord> {
        page.interaction.overlays(&page.facts()).targets
    }

    #[test]
    fn fire_flow_against_the_real_engine_previews_then_eliminates() {
        // ABL-08..10, ABL-22/23, PREQ-02
        let mut page = instant_page();
        load_scenario(&mut page, "fire_basic");
        assert_eq!(page.ability_state(Ability::Fire), AbilityState::Available);
        page.dispatch(Command::Ability(Ability::Fire));
        assert_eq!(page.interaction.active_ability(), Some(Ability::Fire));
        let target = *targets(&page).first().expect("a fire target exists");
        page.update_hover(at_coord(target));
        assert_eq!(
            page.consequence(),
            &[target],
            "hover previews the elimination"
        );
        assert!(
            !page.hover_sources().is_empty(),
            "contributing pair is shown"
        );
        page.dispatch(Command::Click(target));
        assert!(page.session.view().piece_at(target).is_none());
        assert!(page.winner().is_some(), "eliminating the last enemy wins");
    }

    #[test]
    fn launch_flow_against_the_real_engine_reaches_a_landing_and_commits() {
        // ABL-03..07
        let mut page = instant_page();
        load_scenario(&mut page, "launch");
        page.dispatch(Command::Ability(Ability::Launch));
        assert_eq!(page.interaction.active_ability(), Some(Ability::Launch));
        let before = page.session.view().pieces.clone();
        // Source stage (if any) then landing stage: always click the first
        // highlighted coordinate until the action commits.
        for _ in 0..3 {
            if page.interaction == Interaction::Idle {
                break;
            }
            let target = *targets(&page).first().expect("something to click");
            page.dispatch(Command::Click(target));
        }
        assert_eq!(page.interaction, Interaction::Idle, "launch committed");
        assert_ne!(page.session.view().pieces, before, "the position changed");
    }

    #[test]
    fn swap_flow_against_the_real_engine_exchanges_two_pieces() {
        // ABL-37, ABL-42, ABL-43
        let mut page = instant_page();
        load_scenario(&mut page, "swap");
        page.dispatch(Command::Ability(Ability::Swap));
        let first = *targets(&page).first().expect("a swap participant exists");
        page.dispatch(Command::Click(first));
        let second = *targets(&page).first().expect("a partner exists");
        let (a, b) = (
            page.session.view().piece_at(first).expect("piece"),
            page.session.view().piece_at(second).expect("piece"),
        );
        page.dispatch(Command::Click(second));
        let view = page.session.view();
        assert_eq!(view.piece_at(first).map(|p| p.kind), Some(b.kind));
        assert_eq!(view.piece_at(second).map(|p| p.kind), Some(a.kind));
    }

    /// The pointer on an intersection, as the stage reports it.
    fn at_coord(coord: Coord) -> Pointer {
        Pointer {
            coord: Some(coord),
            grid: Some((coord.x as f32, coord.y as f32)),
        }
    }

    /// The pointer at a grid position that is not on any intersection.
    fn at_grid(x: f32, y: f32) -> Pointer {
        Pointer {
            coord: None,
            grid: Some((x, y)),
        }
    }

    #[test]
    fn wave_and_sap_flow_against_the_real_engine_aims_a_box_previews_then_fires() {
        // ABL-11..16, ABL-24, ABL-29, PREQ-03
        for (scenario, ability) in [("wave", Ability::Wave), ("sap", Ability::Sap)] {
            let mut page = instant_page();
            load_scenario(&mut page, scenario);
            assert_eq!(
                page.ability_state(ability),
                AbilityState::Available,
                "{scenario}"
            );

            page.dispatch(Command::Ability(ability));
            assert_eq!(
                page.interaction,
                Interaction::Targeting(Targeting::Area(ability)),
                "{scenario}: choosing the ability only starts aiming (ABL-29)"
            );
            page.refresh_caches();
            let boxes = page.overlays().areas.clone();
            assert!(!boxes.is_empty(), "{scenario}: something to aim at");
            assert_eq!(page.session.phase(), GamePhase::Playing);
            let before = page.session.view().pieces.clone();

            // Pointing anywhere in the box, between intersections included,
            // focuses it and previews exactly what the engine says firing it
            // eliminates.
            let (cx, cy) = boxes[0].center();
            let aim = at_grid(cx + 0.25, cy + 0.25);
            page.update_hover(aim);
            assert_eq!(page.focused_area(), Some(0), "{scenario}");
            let doomed: Vec<Coord> = page.consequence().to_vec();
            assert!(!doomed.is_empty(), "{scenario}: consequence is previewed");
            assert!(
                !page.hover_sources().is_empty(),
                "{scenario}: the firing pair is shown (ABL-12)"
            );
            for coord in &doomed {
                assert!(
                    boxes[0].contains((coord.x as f32, coord.y as f32)),
                    "{scenario}: {coord} is inside the box that eliminates it"
                );
            }

            // Outside every box nothing is focused, nothing is previewed and
            // a click does nothing, whether or not it lands on an intersection.
            let far_off = Coord::new(-11, 0);
            assert!(
                boxes.iter().all(|b| !b.contains((-11.0, 0.0))),
                "{scenario}"
            );
            page.update_hover(at_coord(far_off));
            assert_eq!(page.focused_area(), None, "{scenario}");
            assert!(page.consequence().is_empty(), "{scenario}");
            page.click(at_coord(far_off));
            page.click(at_grid(-30.0, -30.0));
            assert_eq!(
                page.interaction,
                Interaction::Targeting(Targeting::Area(ability)),
                "{scenario}: still aiming"
            );
            assert_eq!(page.session.view().pieces, before, "{scenario}");

            // Clicking inside the box commits it: every previewed piece is gone.
            page.update_hover(aim);
            page.click(aim);
            let after = page.session.view().pieces.clone();
            for coord in &doomed {
                assert!(
                    after.iter().all(|p| p.coord != *coord),
                    "{scenario}: {coord} was eliminated"
                );
            }
            assert_ne!(after, before, "{scenario}: the position changed");
            assert_eq!(page.interaction, Interaction::Idle, "{scenario}");
        }
    }

    #[test]
    fn a_click_on_a_piece_inside_the_box_fires_the_area_like_any_other_point_in_it() {
        // ABL-13: the box is the target, not the piece or the intersection in
        // it. A piece about to be eliminated sits on an intersection inside
        // the box, so clicking it is just clicking the box.
        let mut page = instant_page();
        load_scenario(&mut page, "wave");
        page.dispatch(Command::Ability(Ability::Wave));
        page.refresh_caches();
        let (cx, cy) = page.overlays().areas[0].center();
        page.update_hover(at_grid(cx, cy));
        let victim = page.consequence()[0];
        let before = page.session.view().pieces.clone();
        page.update_hover(at_coord(victim));
        assert_eq!(page.focused_area(), Some(0));
        page.click(at_coord(victim));
        let after = page.session.view().pieces.clone();
        assert_ne!(after, before);
        assert!(after.iter().all(|p| p.coord != victim), "it was eliminated");
    }

    #[test]
    fn escape_and_the_same_hotkey_cancel_aiming_a_wave_without_firing() {
        // ABL-17, ABL-44
        let mut page = instant_page();
        load_scenario(&mut page, "wave");
        let before = page.session.view().pieces.clone();
        page.dispatch(Command::Ability(Ability::Wave));
        page.dispatch(Command::Cancel);
        assert_eq!(page.interaction, Interaction::Idle);
        page.dispatch(Command::Ability(Ability::Wave));
        page.dispatch(Command::Ability(Ability::Wave));
        assert_eq!(page.interaction, Interaction::Idle);
        assert_eq!(page.session.view().pieces, before);
    }

    #[test]
    fn terminal_commands_resync_the_board_and_reset_interaction() {
        // The terminal and the board are one authoritative state.
        let mut page = instant_page();
        finish_setup(&mut page);
        page.dispatch(Command::Click(
            page.facts()
                .pieces
                .iter()
                .find(|p| p.side == page.session.side())
                .map(|p| p.coord)
                .expect("own piece"),
        ));
        assert!(matches!(page.interaction, Interaction::Selected(_)));
        page.run_terminal_line(":scenario fire_basic");
        assert_eq!(
            page.interaction,
            Interaction::Idle,
            "stale selection dropped"
        );
        assert_eq!(page.session.view().pieces.len(), 3);
        assert!(
            !page.session.can_undo(),
            "undo history restarts from the load"
        );
    }

    fn standard_position(page: &GamePage) -> Vec<String> {
        let mut pieces: Vec<String> = page
            .session
            .view()
            .pieces
            .iter()
            .map(|p| format!("{p:?}"))
            .collect();
        pieces.sort();
        pieces
    }

    #[test]
    fn set_07_09_an_opening_places_one_gem_per_turn_for_its_own_side_only() {
        let mut page = instant_page();
        assert_eq!(
            page.selectable_openings().len(),
            1,
            "Squares' standard opening"
        );
        page.dispatch(Command::UseOpening(0));
        assert_eq!(page.active_opening(), Some("Standard (SETUP-001)"));
        let before = page.session.view().pieces.len();
        page.advance_plans();
        assert_eq!(
            page.session.view().pieces.len(),
            before + 1,
            "one placement"
        );
        assert_eq!(
            page.session.side(),
            Side::Circle,
            "then it is the other side's turn"
        );
        page.advance_plans();
        assert_eq!(
            page.session.view().pieces.len(),
            before + 1,
            "Circles has no plan"
        );
    }

    #[test]
    fn two_openings_play_the_whole_setup_and_reproduce_the_standard_position() {
        let mut page = instant_page();
        page.dispatch(Command::UseOpening(0));
        page.advance_plans(); // Squares place their first gem
        page.dispatch(Command::UseOpening(0)); // now Circles choose theirs
        for _ in 0..40 {
            page.advance_plans();
        }
        assert_eq!(page.session.phase(), GamePhase::Playing);
        assert_eq!(page.active_opening(), None, "plans are spent");
        let mut reference = instant_page();
        reference.run_terminal_line(":scenario standard");
        assert_eq!(standard_position(&page), standard_position(&reference));
    }

    #[test]
    fn the_other_side_can_still_choose_an_opening_while_one_side_is_following_theirs() {
        let mut page = instant_page();
        page.dispatch(Command::UseOpening(0)); // Squares follow an opening
        page.advance_plans(); // ...which places a gem and hands over to Circles
        assert_eq!(page.session.side(), Side::Circle);
        assert_eq!(
            page.active_opening(),
            None,
            "the control shows Circles' state"
        );
        assert_eq!(
            page.selectable_openings().len(),
            1,
            "so Circles can choose too"
        );
    }

    #[test]
    fn set_10_cancelling_stops_future_placements_without_undoing_any() {
        let mut page = instant_page();
        page.dispatch(Command::UseOpening(0));
        page.advance_plans();
        let placed = page.session.view().pieces.len();
        page.dispatch(Command::CancelOpening);
        assert_eq!(page.active_opening(), None);
        for _ in 0..5 {
            page.advance_plans();
        }
        assert_eq!(
            page.session.view().pieces.len(),
            placed,
            "nothing more, nothing reverted"
        );
    }

    #[test]
    fn an_opening_is_only_offered_before_the_side_has_placed_anything() {
        let mut page = instant_page();
        let (kind, _) = page.session.setup_remaining()[0];
        page.dispatch(Command::Pick(kind));
        let coord = page.session.setup_coords()[0];
        page.dispatch(Command::Click(coord)); // Squares place manually
        assert_eq!(page.session.side(), Side::Circle);
        assert_eq!(page.selectable_openings().len(), 1, "Circles are untouched");
        let (kind, _) = page.session.setup_remaining()[0];
        page.dispatch(Command::Pick(kind));
        let coord = page.session.setup_coords()[0];
        page.dispatch(Command::Click(coord)); // Circles place manually
        assert_eq!(page.session.side(), Side::Square);
        assert!(
            page.selectable_openings().is_empty(),
            "Squares have started"
        );
    }

    #[test]
    fn undo_cancels_a_plan_so_it_cannot_redo_what_was_taken_back() {
        let mut page = instant_page();
        page.dispatch(Command::UseOpening(0));
        page.advance_plans();
        page.dispatch(Command::UseOpening(0)); // Circles' plan, then Squares continue
        page.dispatch(Command::Undo);
        assert_eq!(page.active_opening(), None);
        let after_undo = page.session.view().pieces.len();
        page.advance_plans();
        assert_eq!(page.session.view().pieces.len(), after_undo);
    }

    #[test]
    fn a_plan_the_engine_refuses_cancels_itself_loudly() {
        let mut page = instant_page();
        let bad = Opening {
            name: "Bad".to_owned(),
            side: Side::Square,
            placements: vec![(PieceKind::Ruby, Coord::new(0, 0))],
        };
        page.plans.start(Side::Square, &bad);
        let before = page.session.view().pieces.len();
        page.advance_plans();
        assert_eq!(
            page.session.view().pieces.len(),
            before,
            "nothing was placed"
        );
        assert_eq!(page.active_opening(), None, "the plan is gone");
        assert!(
            page.toast.as_ref().is_some_and(|t| t.error),
            "and the user is told"
        );
    }

    #[test]
    fn chat_is_muted_in_local_play_but_still_listed() {
        // One interface for local and online: unavailable, not absent.
        assert!(RailTab::ALL.contains(&RailTab::Chat));
        assert!(!RailTab::Chat.available(MatchKind::LocalHotseat));
        assert!(RailTab::Chat.available(MatchKind::Online));
    }

    // ---- the computer opponent -------------------------------------------------

    /// A game against the computer, searching one turn ahead so that a debug
    /// build answers quickly.
    fn computer_page(computer: Side, motion: Motion) -> GamePage {
        let mut theme = Theme::resolve(ThemeId::Default, ColorMode::Dark);
        theme.motion = motion;
        let mut page = GamePage::against_computer(&theme, OpeningBook::load(None).0, computer);
        page.computer.depth = Depth::new(1).expect("one is not zero");
        page
    }

    /// Moves the computer's turn along until `done`, as frames would.
    fn drive_computer(page: &mut GamePage, done: impl Fn(&GamePage) -> bool) {
        let started = Instant::now();
        while !done(page) {
            assert!(
                started.elapsed() < Duration::from_secs(120),
                "the computer is taking too long"
            );
            assert!(
                page.advance_computer().is_some(),
                "nothing left to wait for"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn let_computer_play(page: &mut GamePage) {
        drive_computer(page, |page| !page.session.computer_to_move());
    }

    /// The first move on offer, clicked, and the turn ended if it is still
    /// the mover's.
    fn take_a_turn(page: &mut GamePage) {
        let side = page.session.side();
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
        if page.session.side() == side && page.session.phase() == GamePhase::Playing {
            page.dispatch(Command::EndTurn);
        }
    }

    #[test]
    fn a_game_against_the_computer_starts_in_play_from_the_standard_opening() {
        let page = computer_page(Side::Circle, Motion::INSTANT);
        assert_eq!(page.session.phase(), GamePhase::Playing);
        assert_eq!(page.session.side(), Side::Square, "Squares move first");
        let mut reference = instant_page();
        reference.run_terminal_line(":scenario standard");
        assert_eq!(standard_position(&page), standard_position(&reference));
        assert!(
            !page.session.can_undo(),
            "setup is not the person's to undo"
        );
        assert!(page.takes_input() && !page.computer_is_thinking());
    }

    #[test]
    fn the_computer_moves_first_when_it_plays_squares_and_hands_over() {
        let mut page = computer_page(Side::Square, Motion::INSTANT);
        assert!(page.computer_is_thinking() && !page.takes_input());
        let_computer_play(&mut page);
        assert_eq!(page.session.side(), Side::Circle);
        assert!(page.takes_input() && !page.computer_is_thinking());
        assert!(
            !page.session.can_undo(),
            "there is no turn of the person's to go back to"
        );
        assert!(
            !page.in_progress(),
            "its opening move is not theirs to lose"
        );
        take_a_turn(&mut page);
        assert!(page.in_progress());
    }

    #[test]
    fn the_board_takes_no_input_on_the_computers_turn() {
        let mut page = computer_page(Side::Square, Motion::INSTANT);
        let before = page.session.view().pieces.clone();
        // Everything that would act for the computer, or look at its options.
        let own = before
            .iter()
            .find(|p| p.side == Side::Square)
            .expect("a piece")
            .coord;
        page.dispatch(Command::Click(own));
        assert_eq!(page.interaction, Interaction::Idle);
        page.dispatch(Command::Ability(Ability::Swap));
        assert_eq!(page.interaction, Interaction::Idle);
        page.dispatch(Command::EndTurn);
        page.dispatch(Command::Undo);
        page.dispatch(Command::Redo);
        page.update_hover(at_coord(own));
        assert_eq!(page.hovered(), None);
        assert!(!page.can_end_turn() && !page.can_undo() && !page.can_redo());
        assert_eq!(page.session.view().pieces, before);
        assert_eq!(page.session.side(), Side::Square);
    }

    #[test]
    fn the_computer_answers_a_turn_and_undo_and_redo_pass_over_the_answer() {
        let mut page = computer_page(Side::Circle, Motion::INSTANT);
        let start = standard_position(&page);
        take_a_turn(&mut page);
        assert_eq!(page.session.side(), Side::Circle);
        let after_mine = standard_position(&page);
        assert!(!page.can_undo(), "not while it is thinking");

        let_computer_play(&mut page);
        assert_eq!(page.session.side(), Side::Square);
        assert_eq!(page.session.view().turn_number, 2);
        let answered = standard_position(&page);
        assert_ne!(answered, after_mine, "the computer moved");

        page.dispatch(Command::Undo);
        assert_eq!(standard_position(&page), start, "both turns are taken back");
        assert!(page.takes_input() && !page.can_undo());
        page.dispatch(Command::Redo);
        assert_eq!(standard_position(&page), answered, "the same answer");
        assert!(!page.can_redo() && page.takes_input());
    }

    #[test]
    fn the_computers_action_is_shown_before_it_is_the_persons_turn() {
        let mut page = computer_page(Side::Square, Motion::STANDARD);
        drive_computer(&mut page, GamePage::is_animating);
        assert_eq!(page.presented_side(), Side::Square);
        assert!(page.computer_is_thinking() && !page.takes_input());
        assert_eq!(page.advance_computer(), None, "one action at a time");
    }

    #[test]
    fn a_computer_that_has_stopped_leaves_the_person_only_undo() {
        let mut page = computer_page(Side::Circle, Motion::INSTANT);
        let start = standard_position(&page);
        take_a_turn(&mut page);
        page.computer.give_up(page.session.revision());
        assert!(page.computer_stopped() && !page.computer_is_thinking());
        assert_eq!(page.advance_computer(), None, "it does not try again");
        page.dispatch(Command::EndTurn);
        assert_eq!(page.session.side(), Side::Circle, "not the person's to end");
        assert!(page.can_undo());
        page.dispatch(Command::Undo);
        assert_eq!(standard_position(&page), start);
        assert!(!page.computer_stopped() && page.takes_input());
    }

    #[test]
    fn a_computer_with_nothing_to_play_says_so() {
        let mut page = computer_page(Side::Circle, Motion::INSTANT);
        // Circles to move with no piece on the board.
        let lone = (Coord::new(0, 0), Piece::new(PieceKind::Ruby, Side::Square));
        let state = GameState::from_position(&Board::standard(), [lone], Side::Circle)
            .expect("a legal position");
        page.session
            .engine_mut()
            .load_state(state)
            .expect("it loads");
        page.session.resync().expect("it reports its actions");
        drive_computer(&mut page, GamePage::computer_stopped);
        assert!(page.toast.as_ref().is_some_and(|t| t.error));
        assert_eq!(page.advance_computer(), None);
    }

    /// A win leaves the winner as the side to move, so a game the computer has
    /// won must not be mistaken for one that is still on its turn.
    #[test]
    fn a_game_the_computer_wins_stops_it_and_can_be_taken_back() {
        let mut page = computer_page(Side::Square, Motion::INSTANT);
        // Squares can take the only pearl in two actions. A portal does not
        // count for elimination, so moving it saves nothing.
        let portal = Coord::new(-6, 6);
        let pieces = [
            (Coord::new(0, 0), Piece::new(PieceKind::Ruby, Side::Square)),
            (Coord::new(1, 0), Piece::new(PieceKind::Ruby, Side::Square)),
            (Coord::new(3, 3), Piece::new(PieceKind::Pearl, Side::Circle)),
            (portal, Piece::new(PieceKind::Portal, Side::Circle)),
        ];
        let state = GameState::from_position(&Board::standard(), pieces, Side::Circle)
            .expect("a legal position");
        page.session
            .engine_mut()
            .load_state(state.clone())
            .expect("it loads");
        page.session.resync().expect("it reports its actions");

        let to = page
            .facts()
            .options
            .iter()
            .find_map(|o| match o.action {
                ActionIntent::Move { from, to } if from == portal => Some(to),
                _ => None,
            })
            .expect("the portal can move");
        page.dispatch(Command::Click(portal));
        page.dispatch(Command::Click(to));
        if page.session.side() == Side::Circle {
            page.dispatch(Command::EndTurn);
        }
        let_computer_play(&mut page);

        let winner = |page: &GamePage| page.winner().map(|w| w.winner);
        assert_eq!(winner(&page), Some(Side::Square));
        assert!(page.takes_input() && !page.in_progress());
        assert_eq!(page.advance_computer(), None);
        page.dispatch(Command::Undo);
        assert_eq!(page.session.state(), &state);
        // Back on the person's turn, where it stays. As in hotseat, redo does
        // not reach into a turn that a win cut short.
        assert_eq!(page.advance_computer(), None);
        assert!(!page.can_redo());
    }

    #[test]
    fn a_terminal_command_that_changes_the_game_counts_as_the_persons_doing() {
        let mut page = computer_page(Side::Circle, Motion::INSTANT);
        page.run_terminal_line(":state");
        assert!(!page.in_progress());
        page.run_terminal_line(":bot 1");
        assert!(page.in_progress());
    }

    /// Replay and the AI Lab are fed from the undo history, so asking the
    /// terminal a question must not throw the game's turns away.
    #[test]
    fn a_terminal_command_that_changes_nothing_keeps_the_turns_played() {
        let mut page = computer_page(Side::Circle, Motion::INSTANT);
        take_a_turn(&mut page);
        let_computer_play(&mut page);
        let played = page.session.positions_played();
        assert_eq!(played.len(), 3, "the start and two turns");
        page.run_terminal_line(":help");
        page.run_terminal_line(":state");
        assert!(page.session.positions_played() == played);
        assert!(page.can_undo());
    }

    /// The computer's actions are drawn from the positions alone. For each
    /// action on offer in these positions that has to come out the same as
    /// drawing it from the intent.
    #[test]
    fn drawing_an_action_from_the_positions_matches_drawing_it_from_the_intent() {
        let drawn = |transition: &Transition, t: f32| {
            let mut sprites: Vec<String> = transition
                .sprites(t)
                .iter()
                .map(|s| format!("{s:?}"))
                .collect();
            sprites.sort();
            sprites
        };
        let mut compared = 0;
        for scenario in [
            "standard",
            "fire_basic",
            "fire_portal",
            "launch",
            "sap",
            "swap",
            "wave",
            "tactic_launch_chain",
            "tactic_swap_capture",
        ] {
            let mut page = instant_page();
            load_scenario(&mut page, scenario);
            let before = page.session.view().pieces.clone();
            for option in page.session.options() {
                let mut engine = DirectEngineClient::standard();
                engine
                    .load_state(page.session.state().clone())
                    .expect("it loads");
                engine.apply(option.action).expect("an offered action");
                let after = engine.view().pieces;
                let motion = Motion::STANDARD;
                let by_intent = Transition::new(&before, &after, option.action, motion);
                let by_positions = Transition::between(&before, &after, motion);
                assert_eq!(by_intent.duration(), by_positions.duration());
                for t in [0.0, motion.slide_s / 2.0, by_intent.duration()] {
                    assert_eq!(
                        drawn(&by_intent, t),
                        drawn(&by_positions, t),
                        "{scenario}: {:?} at {t}",
                        option.action
                    );
                }
                compared += 1;
            }
        }
        assert!(compared > 100, "only {compared} actions compared");
    }
}
