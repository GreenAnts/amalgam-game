use amalgam_client::{ActionIntent, ActionKind, EngineClient, EngineError, EngineMode, GamePhase};
use amalgam_engine::{Action, Coord, PieceKind, Side, TurnStage};
use amalgam_scenarios::{
    builtin_names, from_game_state, load_named, require_save_point, write_game_to_path,
    write_to_path, SavedGame, ScenarioDocument,
};
use std::path::Path;
use std::time::{Duration, Instant};

pub mod driver;

const MAX_INPUT_HISTORY: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CliEffect {
    #[default]
    None,
    ClearInteraction,
    SwitchMode(EngineMode),
    Quit,
}

#[derive(Debug, Clone, Default)]
pub struct CliResponse {
    pub messages: Vec<String>,
    pub effect: CliEffect,
}

impl CliResponse {
    pub fn message(mut self, message: impl Into<String>) -> Self {
        self.messages.push(message.into());
        self
    }

    pub fn with_effect(mut self, effect: CliEffect) -> Self {
        self.effect = effect;
        self
    }
}

#[derive(Debug, Clone, Default)]
pub struct CliSession {
    input_history: Vec<String>,
    scenario_name: String,
    initial_scenario: Option<ScenarioDocument>,
    history_anchor: usize,
    pending_notation: Option<String>,
    /// The planning bot, for `:bot plan`.
    planner: driver::Strategist,
}

impl CliSession {
    pub fn standard() -> Result<Self, String> {
        let initial_scenario = load_named("standard").map_err(|err| err.to_string())?;
        let scenario_name = initial_scenario.name.clone();
        Ok(Self {
            input_history: Vec::new(),
            scenario_name,
            initial_scenario: Some(initial_scenario),
            history_anchor: 0,
            pending_notation: None,
            planner: driver::Strategist::default(),
        })
    }

    pub fn setup() -> Self {
        Self {
            input_history: Vec::new(),
            scenario_name: "setup".to_owned(),
            initial_scenario: None,
            history_anchor: 0,
            pending_notation: None,
            planner: driver::Strategist::default(),
        }
    }

    pub fn input_history(&self) -> &[String] {
        &self.input_history
    }

    /// Whether the next line sent to `execute` will be interpreted as a
    /// y/n answer to a pending notation confirmation rather than as a
    /// new command. Exists so a caller with its own separate input
    /// surface -- the board in `amalgam-gui`, in particular -- can tell
    /// there's an unresolved prompt and hold off on anything that would
    /// let the two surfaces disagree about what's about to happen (see
    /// review finding C-11: before this existed, nothing outside this
    /// module could even ask).
    pub fn awaiting_confirmation(&self) -> bool {
        self.pending_notation.is_some()
    }

    pub fn execute(&mut self, raw: &str, engine: &mut dyn EngineClient) -> CliResponse {
        let line = raw.trim();
        if line.is_empty() {
            return CliResponse::default();
        }

        self.input_history.push(line.to_owned());
        if self.input_history.len() > MAX_INPUT_HISTORY {
            let excess = self.input_history.len() - MAX_INPUT_HISTORY;
            self.input_history.drain(..excess);
        }

        if self.pending_notation.is_some() {
            return self.execute_pending_notation(line, engine);
        }

        if let Some(command) = line.strip_prefix(':') {
            self.execute_command(command.trim(), engine)
        } else {
            self.execute_notation(line, engine)
        }
    }

    fn execute_pending_notation(
        &mut self,
        input: &str,
        engine: &mut dyn EngineClient,
    ) -> CliResponse {
        match input.to_ascii_lowercase().as_str() {
            "y" | "yes" => {
                let Some(record) = self.pending_notation.take() else {
                    return CliResponse::default().message("No notation is awaiting confirmation.");
                };
                match engine.submit_notation(&record) {
                    Ok(result) => {
                        let mut response = CliResponse::default()
                            .message(result.message)
                            .with_effect(CliEffect::ClearInteraction);
                        if engine.view().phase == GamePhase::GameOver {
                            response.messages.push("Game over.".to_owned());
                        }
                        response
                    }
                    Err(error) => {
                        CliResponse::default().message(format!("Engine rejected notation: {error}"))
                    }
                }
            }
            "n" | "no" => {
                self.pending_notation = None;
                CliResponse::default().message("Notation discarded; enter an amended turn record.")
            }
            _ => CliResponse::default()
                .message("Please answer y or n. The notation has not been applied."),
        }
    }

    fn execute_notation(&mut self, input: &str, engine: &mut dyn EngineClient) -> CliResponse {
        let view = engine.view();
        if view.phase != GamePhase::Playing {
            return CliResponse::default().message(
                "Game is in setup; use :scenario standard or complete setup with :place.",
            );
        }

        let side = match view.current_side {
            Side::Square => 'S',
            Side::Circle => 'C',
        };
        let record = format!("{}{}:{}", view.turn_number, side, input);

        match engine.preview_notation(&record) {
            Ok(preview) if preview.requires_confirmation() => {
                self.pending_notation = Some(record);
                let noun = if preview.unused_follow_up_actions == 1 {
                    "action"
                } else {
                    "actions"
                };
                CliResponse::default()
                    .message(format!(
                        "This notation leaves {} legal follow-up {noun} unused.",
                        preview.unused_follow_up_actions
                    ))
                    .message("End the turn anyway? [y/N]")
            }
            Ok(_) => match engine.submit_notation(&record) {
                Ok(result) => {
                    let mut response = CliResponse::default()
                        .message(result.message)
                        .with_effect(CliEffect::ClearInteraction);
                    if engine.view().phase == GamePhase::GameOver {
                        response.messages.push("Game over.".to_owned());
                    }
                    response
                }
                Err(error) => {
                    CliResponse::default().message(format!("Engine rejected notation: {error}"))
                }
            },
            Err(error) => {
                CliResponse::default().message(format!("Engine rejected notation: {error}"))
            }
        }
    }

    fn execute_command(
        &mut self,
        command_line: &str,
        engine: &mut dyn EngineClient,
    ) -> CliResponse {
        let mut parts = command_line.split_whitespace();
        let command = parts.next().unwrap_or_default().to_ascii_lowercase();

        match command.as_str() {
            "help" => self.help(),
            "mode" => self.mode(parts.next(), engine),
            "clear" => CliResponse::default().with_effect(CliEffect::ClearInteraction),
            "state" => self.state(engine),
            "legal" => self.legal(parts.next(), engine),
            "history" => self.history(engine),
            "input-history" => self.input_history_response(),
            "scenario" => self.scenario(parts.collect(), engine),
            "place" => self.place(parts.next(), parts.next(), parts.next(), engine),
            "setup" => self.simple_result(engine.begin_setup(), CliEffect::ClearInteraction),
            "end" => self.simple_result(engine.end_turn(), CliEffect::ClearInteraction),
            "bot" => self.bot(parts.collect(), engine),
            "reset" => self.reset(engine),
            "save" => self.save(parts.next(), engine),
            "savegame" => self.savegame(parts.next(), engine),
            "loadgame" => self.loadgame(parts.next(), engine),
            "replay" => self.replay(parts.next(), engine),
            "checkout" => self.checkout(parts.next(), engine),
            "quit" | "exit" => CliResponse::default().with_effect(CliEffect::Quit),
            _ => CliResponse::default()
                .message(format!("✗ Unknown command `:{command}`. Try :help.")),
        }
    }

    fn help(&self) -> CliResponse {
        let mut response = CliResponse::default();
        for line in [
            ":help                 show client commands",
            ":mode [live|sandbox]  show/request backend mode",
            ":state                show current board/status",
            ":legal [type]         show authoritative legal actions",
            ":history              show authoritative game history",
            ":input-history        show terminal input history",
            ":setup                start a fresh setup phase",
            ":scenario list|NAME   load a built-in or JSON scenario",
            ":place GEM X Y        place a setup gem",
            ":end                  end the current turn",
            ":bot [DEPTH | TIME]   let the bot finish this turn (turns deep, default 4; or e.g. 5s)",
            ":reset                reset the client position",
            ":save PATH            save the current position as JSON",
            ":savegame PATH        save initial position + history",
            ":loadgame PATH        load a saved game",
            ":replay [N]           show the first N turn records (read-only)",
            ":checkout N           load the position after N turn records (replaces session)",
            ":bot plan             let the planning bot play a whole turn, and say what it is after",
            ":clear                clear client-side interaction",
            ":quit                 exit the client",
        ] {
            response.messages.push(line.to_owned());
        }
        response.message(
            "Anything without ':' is action-only notation; the client supplies turn and side.",
        )
    }

    fn mode(&self, argument: Option<&str>, engine: &dyn EngineClient) -> CliResponse {
        match argument.map(str::to_ascii_lowercase).as_deref() {
            None => CliResponse::default().message(format!("Mode: {:?}", engine.mode())),
            Some("live") => CliResponse::default()
                .message("Requested live mode.")
                .with_effect(CliEffect::SwitchMode(EngineMode::Live)),
            Some("sandbox") => CliResponse::default()
                .message("Requested sandbox mode.")
                .with_effect(CliEffect::SwitchMode(EngineMode::Sandbox)),
            Some(other) => CliResponse::default()
                .message(format!("Unknown mode `{other}`. Use live or sandbox.")),
        }
    }

    fn state(&self, engine: &dyn EngineClient) -> CliResponse {
        let view = engine.view();
        let status = match view.phase {
            GamePhase::Setup => format!(
                "Setup · {:?} · step {}/{}",
                view.current_side, view.setup_step, view.total_setup_placements
            ),
            GamePhase::Playing => format!("Turn {} · {:?}", view.turn_number, view.current_side),
            GamePhase::GameOver => "Game over".to_owned(),
        };
        CliResponse::default().message(format!(
            "{} · {} piece(s) · scenario `{}`",
            status,
            view.pieces.len(),
            self.scenario_name
        ))
    }

    fn legal(&self, filter: Option<&str>, engine: &dyn EngineClient) -> CliResponse {
        let filter = filter.unwrap_or("summary").to_ascii_lowercase();
        let actions = match engine.legal_actions(None) {
            Ok(actions) => actions,
            Err(error) => {
                return CliResponse::default().message(format!("Engine rejected query: {error}"))
            }
        };

        let known_filter = matches!(
            filter.as_str(),
            "summary"
                | ""
                | "move"
                | "moves"
                | "swap"
                | "swaps"
                | "fire"
                | "fires"
                | "wave"
                | "waves"
                | "sap"
                | "saps"
                | "launch"
                | "launches"
        );

        if filter == "summary" || filter.is_empty() {
            return CliResponse::default().message(format!(
                "Legal · {} moves · {} swaps · {} fires · {} waves · {} saps · {} launches",
                actions_count(&actions, ActionKind::Move),
                actions_count(&actions, ActionKind::Swap),
                actions_count(&actions, ActionKind::Fire),
                actions_count(&actions, ActionKind::Wave),
                actions_count(&actions, ActionKind::Sap),
                actions_count(&actions, ActionKind::Launch),
            ));
        }

        if !known_filter {
            return CliResponse::default().message(
                "Unknown legal filter. Use moves, swaps, fire, wave, sap, launch, or nothing.",
            );
        }

        let selected = actions
            .into_iter()
            .filter(|action| match filter.as_str() {
                "move" | "moves" => action.kind == ActionKind::Move,
                "swap" | "swaps" => action.kind == ActionKind::Swap,
                "fire" | "fires" => action.kind == ActionKind::Fire,
                "wave" | "waves" => action.kind == ActionKind::Wave,
                "sap" | "saps" => action.kind == ActionKind::Sap,
                "launch" | "launches" => action.kind == ActionKind::Launch,
                _ => false,
            })
            .collect::<Vec<_>>();

        let mut response =
            CliResponse::default().message(format!("Legal actions: {}", selected.len()));
        for action in selected.iter().take(50) {
            response
                .messages
                .push(format!("  {:?} → {:?}", action.kind, action.target));
        }
        if selected.len() > 50 {
            response
                .messages
                .push(format!("  … and {} more", selected.len() - 50));
        }
        response
    }

    fn history(&self, engine: &dyn EngineClient) -> CliResponse {
        let history = engine.history();
        if history.is_empty() {
            CliResponse::default().message("No game history.")
        } else {
            CliResponse {
                messages: history,
                effect: CliEffect::None,
            }
        }
    }

    fn input_history_response(&self) -> CliResponse {
        if self.input_history.is_empty() {
            return CliResponse::default().message("No terminal input history.");
        }
        CliResponse {
            messages: self
                .input_history
                .iter()
                .enumerate()
                .map(|(index, input)| format!("{}: {}", index + 1, input))
                .collect(),
            effect: CliEffect::None,
        }
    }

    fn scenario(&mut self, args: Vec<&str>, engine: &mut dyn EngineClient) -> CliResponse {
        if args.is_empty() || args[0].eq_ignore_ascii_case("list") {
            return CliResponse::default()
                .message(format!(
                    "Built-in scenarios: {}",
                    builtin_names().join(", ")
                ))
                .message(
                    "Use :scenario validate PATH or :scenario PATH for a custom JSON position.",
                );
        }

        if args[0].eq_ignore_ascii_case("validate") {
            return match args.get(1) {
                Some(path) => match ScenarioDocument::from_path(path) {
                    Ok(document) => match document.to_game_state_with_rules(
                        &amalgam_engine::Board::standard(),
                        &amalgam_engine::Rules::standard(),
                    ) {
                        Ok(_) => CliResponse::default()
                            .message(format!("✓ Valid scenario `{}`.", document.name)),
                        Err(error) => {
                            CliResponse::default().message(format!("✗ Invalid scenario: {error}"))
                        }
                    },
                    Err(error) => CliResponse::default().message(format!("✗ {error}")),
                },
                None => CliResponse::default()
                    .message("Usage: :scenario validate path/to/scenario.json"),
            };
        }

        let target = args.join(" ");
        let document = if Path::new(&target).exists() {
            ScenarioDocument::from_path(&target).map_err(|error| error.to_string())
        } else {
            load_named(&target).map_err(|error| error.to_string())
        };

        match document {
            Ok(document) => match document.to_game_state_with_rules(
                &amalgam_engine::Board::standard(),
                &amalgam_engine::Rules::standard(),
            ) {
                Ok(state) => match engine.load_state(state) {
                    Ok(result) => {
                        self.scenario_name = document.name.clone();
                        self.initial_scenario = Some(document.clone());
                        self.history_anchor = engine.history().len();
                        let mut response = CliResponse::default()
                            .message(format!("✓ Loaded scenario `{}`.", document.name));
                        if !document.description.is_empty() {
                            response.messages.push(document.description);
                        }
                        response.messages.push(result.message);
                        response.effect = CliEffect::ClearInteraction;
                        response
                    }
                    Err(error) => CliResponse::default()
                        .message(format!("✗ Engine rejected scenario: {error}")),
                },
                Err(error) => {
                    CliResponse::default().message(format!("✗ Invalid scenario: {error}"))
                }
            },
            Err(error) => CliResponse::default().message(format!("✗ {error}")),
        }
    }

    fn place(
        &mut self,
        kind: Option<&str>,
        x: Option<&str>,
        y: Option<&str>,
        engine: &mut dyn EngineClient,
    ) -> CliResponse {
        let kind = kind.and_then(parse_piece_kind);
        let x = x.and_then(|value| value.parse::<i32>().ok());
        let y = y.and_then(|value| value.parse::<i32>().ok());

        match (kind, x, y) {
            (Some(kind), Some(x), Some(y)) => {
                let result = engine.apply(ActionIntent::SetupGem {
                    kind,
                    coord: Coord::new(x, y),
                });
                match result {
                    Ok(result) => {
                        if engine.view().phase == GamePhase::Playing
                            && self.initial_scenario.is_none()
                        {
                            let snapshot = engine.snapshot();
                            self.initial_scenario = Some(from_game_state(
                                &snapshot,
                                "setup-start",
                                "Position captured immediately after setup.",
                            ));
                            self.scenario_name = "setup-start".to_owned();
                            self.history_anchor = engine.history().len();
                        }
                        CliResponse::default()
                            .message(result.message)
                            .with_effect(CliEffect::ClearInteraction)
                    }
                    Err(error) => CliResponse::default().message(format!("✗ {error}")),
                }
            }
            _ => CliResponse::default().message("Usage: :place ruby 4 -8"),
        }
    }

    /// Have the planning bot play a whole turn (see [`driver::play_planned_turn`]).
    fn planned_bot(&mut self, engine: &mut dyn EngineClient) -> CliResponse {
        match engine.view().phase {
            GamePhase::Setup => {
                return CliResponse::default().message("✗ The bot cannot play during setup.")
            }
            GamePhase::GameOver => {
                return CliResponse::default().message("✗ The game is over.");
            }
            GamePhase::Playing => {}
        }
        if engine.snapshot().turn().stage != TurnStage::Start {
            return CliResponse::default().message(
                "✗ The planning bot plays whole turns. Finish this one first (End Turn, or :end).",
            );
        }

        let started = Instant::now();
        let choice = match driver::play_planned_turn(engine, &mut self.planner) {
            Ok(Some(choice)) => choice,
            Ok(None) => {
                return CliResponse::default()
                    .message("The bot has nothing to play: the side to move has no legal action.")
            }
            Err(error) => {
                return CliResponse::default()
                    .message(format!("✗ The bot could not play: {error}"))
                    .with_effect(CliEffect::ClearInteraction)
            }
        };
        let record = engine.history().pop().unwrap_or_default();
        let mut response = CliResponse::default()
            .message(format!("✓ Bot played. {record}"))
            .message(format!(
                "{} ({:.1} s)",
                choice.plan,
                started.elapsed().as_secs_f32()
            ))
            .with_effect(CliEffect::ClearInteraction);
        if engine.view().phase == GamePhase::GameOver {
            response.messages.push("Game over.".to_owned());
        }
        response
    }

    /// Have the bot play what is left of the current turn (see [`driver`]).
    fn bot(&mut self, args: Vec<&str>, engine: &mut dyn EngineClient) -> CliResponse {
        if matches!(args.as_slice(), [word] if word.eq_ignore_ascii_case("plan")) {
            return self.planned_bot(engine);
        }
        let limit = match args.as_slice() {
            [] => driver::Depth::new(driver::DEFAULT_DEPTH)
                .map(|depth| (depth, driver::Budget::default())),
            [text] => bot_limit(text),
            _ => None,
        };
        let Some((depth, budget)) = limit else {
            return CliResponse::default().message(
                "Usage: :bot [DEPTH | TIME], e.g. :bot 4 (turns deep) or :bot 5s (seconds per action).",
            );
        };

        match engine.view().phase {
            GamePhase::Setup => {
                return CliResponse::default().message("✗ The bot cannot play during setup.")
            }
            GamePhase::GameOver => {
                return CliResponse::default().message("✗ The game is over.");
            }
            GamePhase::Playing => {}
        }

        let started = Instant::now();
        let played = match driver::play_turn_within(engine, depth, budget) {
            Ok(played) => played,
            Err(error) => {
                return CliResponse::default()
                    .message(format!("✗ The bot could not play: {error}"))
                    .with_effect(CliEffect::ClearInteraction)
            }
        };
        if played.is_empty() {
            return CliResponse::default()
                .message("The bot has nothing to play: the side to move has no legal action.");
        }

        // Ending the turn adds nothing to the history, so the last record
        // would then be only what was already there.
        let record = match played.as_slice() {
            [only] if only.action == Action::EndTurn => None,
            _ => engine.history().pop(),
        };
        let mut response = CliResponse::default()
            .message(match record {
                Some(record) => format!("✓ Bot played. {record}"),
                None => "✓ Bot ended the turn.".to_owned(),
            })
            .message(search_summary(&played, started.elapsed()))
            .with_effect(CliEffect::ClearInteraction);
        if engine.view().phase == GamePhase::GameOver {
            response.messages.push("Game over.".to_owned());
        }
        response
    }

    fn reset(&mut self, engine: &mut dyn EngineClient) -> CliResponse {
        self.scenario_name = "setup".to_owned();
        self.initial_scenario = None;
        self.history_anchor = 0;
        self.simple_result(engine.reset(), CliEffect::ClearInteraction)
    }

    fn save(&self, path: Option<&str>, engine: &dyn EngineClient) -> CliResponse {
        let Some(path) = path else {
            return CliResponse::default().message("Usage: :save path/to/scenario.json");
        };
        let snapshot = engine.snapshot();
        if let Err(error) = require_save_point(&snapshot) {
            return CliResponse::default().message(format!("✗ {error}"));
        }
        let document = from_game_state(&snapshot, "custom", "Saved from Amalgam client.");
        match write_to_path(&document, Path::new(path)) {
            Ok(()) => CliResponse::default().message(format!("✓ Saved scenario to {path}.")),
            Err(error) => CliResponse::default().message(format!("✗ {error}")),
        }
    }

    fn savegame(&self, path: Option<&str>, engine: &dyn EngineClient) -> CliResponse {
        let Some(path) = path else {
            return CliResponse::default().message("Usage: :savegame path/to/game.json");
        };

        let snapshot = engine.snapshot();
        if let Err(error) = require_save_point(&snapshot) {
            return CliResponse::default().message(format!("✗ {error}"));
        }

        match self.initial_scenario.clone() {
            Some(initial) => {
                let history = engine
                    .history()
                    .into_iter()
                    .skip(self.history_anchor)
                    .collect::<Vec<_>>();
                let game = SavedGame::new(
                    initial,
                    history,
                    &amalgam_engine::Rules::standard(),
                    &snapshot,
                );
                match write_game_to_path(&game, Path::new(path)) {
                    Ok(()) => CliResponse::default().message(format!("✓ Saved game to {path}.")),
                    Err(error) => CliResponse::default().message(format!("✗ {error}")),
                }
            }
            None => CliResponse::default()
                .message("✗ No replayable start position is recorded for this session."),
        }
    }

    fn loadgame(&mut self, path: Option<&str>, engine: &mut dyn EngineClient) -> CliResponse {
        let Some(path) = path else {
            return CliResponse::default().message("Usage: :loadgame path/to/game.json");
        };

        match SavedGame::from_path(path) {
            Ok(game) => match game.to_game_state(
                &amalgam_engine::Board::standard(),
                &amalgam_engine::Rules::standard(),
            ) {
                Ok(state) => match engine.load_state(state) {
                    Ok(result) => {
                        self.scenario_name = game.initial.name.clone();
                        self.initial_scenario = Some(game.initial);
                        self.history_anchor = 0;
                        CliResponse::default()
                            .message(format!("✓ Loaded game from {path}."))
                            .message(result.message)
                            .with_effect(CliEffect::ClearInteraction)
                    }
                    Err(error) => CliResponse::default().message(format!("✗ {error}")),
                },
                Err(error) => CliResponse::default().message(format!("✗ {error}")),
            },
            Err(error) => CliResponse::default().message(format!("✗ {error}")),
        }
    }

    /// Show what the position actually looked like after `count`
    /// canonical turn records, without touching the active session.
    /// Reconstructs the resulting position (phase/turn/side/piece count)
    /// via `SavedGame::to_game_state_at` and `amalgam_client::game_view`
    /// rather than only listing the raw notation records -- see
    /// `checkout` for the command that loads this position into the
    /// session instead of just previewing it. Because this crate's
    /// `SavedGame::to_game_state_at` checks `rules_id` (see C-04), a
    /// preview attempted under the wrong ruleset is rejected the same
    /// way a full load would be. It deliberately does not check
    /// `final_position_hash`: that full-history integrity guarantee
    /// belongs to `to_game_state`/`loadgame`, not to previewing a
    /// position after fewer than the full record count.
    fn replay(&self, count: Option<&str>, engine: &dyn EngineClient) -> CliResponse {
        let Some(initial) = self.initial_scenario.clone() else {
            return CliResponse::default()
                .message("✗ No replayable start position is recorded for this session.");
        };

        let records = engine
            .history()
            .into_iter()
            .skip(self.history_anchor)
            .collect::<Vec<_>>();
        let rules = amalgam_engine::Rules::standard();
        let game = SavedGame::new(initial, records, &rules, &engine.snapshot());
        let target = count
            .and_then(|value| value.parse::<usize>().ok())
            .unwrap_or(game.history.len());

        match game.to_game_state_at(&amalgam_engine::Board::standard(), &rules, target) {
            Ok(state) => {
                let view = amalgam_client::game_view(&state, &rules);
                let status = match view.phase {
                    GamePhase::Setup => format!(
                        "Setup · {:?} · step {}/{}",
                        view.current_side, view.setup_step, view.total_setup_placements
                    ),
                    GamePhase::Playing => {
                        format!("Turn {} · {:?}", view.turn_number, view.current_side)
                    }
                    GamePhase::GameOver => "Game over".to_owned(),
                };
                CliResponse::default().message(format!(
                    "After {} turn record{}: {status} · {} piece(s). (read-only preview -- the active session is unchanged. Use :checkout {} to actually load this position.)",
                    target.min(game.history.len()),
                    plural(target.min(game.history.len())),
                    view.pieces.len(),
                    target,
                ))
            }
            Err(error) => CliResponse::default().message(format!("✗ {error}")),
        }
    }

    /// Load the position after `count` canonical turn records into the
    /// active session, REPLACING whatever position was there. This is
    /// the mutating counterpart to the read-only `replay` above -- split
    /// into its own explicitly-named command so that inspecting history
    /// can never be confused with checking out into it (see C-05).
    fn checkout(&mut self, count: Option<&str>, engine: &mut dyn EngineClient) -> CliResponse {
        let Some(initial) = self.initial_scenario.clone() else {
            return CliResponse::default()
                .message("✗ No replayable start position is recorded for this session.");
        };

        let records = engine
            .history()
            .into_iter()
            .skip(self.history_anchor)
            .collect::<Vec<_>>();
        let game = SavedGame::new(
            initial,
            records,
            &amalgam_engine::Rules::standard(),
            &engine.snapshot(),
        );
        let target = count
            .and_then(|value| value.parse::<usize>().ok())
            .unwrap_or(game.history.len());

        match game.to_game_state_at(
            &amalgam_engine::Board::standard(),
            &amalgam_engine::Rules::standard(),
            target,
        ) {
            Ok(state) => match engine.load_state(state) {
                Ok(result) => {
                    self.history_anchor = 0;
                    CliResponse::default()
                        .message(format!(
                            "✓ Checked out {} turn record{} -- this replaced the active session position.",
                            target.min(game.history.len()),
                            plural(target.min(game.history.len()))
                        ))
                        .message(result.message)
                        .with_effect(CliEffect::ClearInteraction)
                }
                Err(error) => CliResponse::default().message(format!("✗ {error}")),
            },
            Err(error) => CliResponse::default().message(format!("✗ {error}")),
        }
    }

    fn simple_result(
        &self,
        result: Result<amalgam_client::ActionResult, EngineError>,
        effect: CliEffect,
    ) -> CliResponse {
        match result {
            Ok(result) => CliResponse::default()
                .message(result.message)
                .with_effect(effect),
            Err(error) => CliResponse::default().message(format!("✗ {error}")),
        }
    }
}

fn actions_count(actions: &[amalgam_client::ActionOption], kind: ActionKind) -> usize {
    actions.iter().filter(|action| action.kind == kind).count()
}

fn parse_piece_kind(value: &str) -> Option<PieceKind> {
    match value.to_ascii_lowercase().as_str() {
        "amalgam" | "a" => Some(PieceKind::Amalgam),
        "void" | "v" => Some(PieceKind::Void),
        "portal" | "p" => Some(PieceKind::Portal),
        "ruby" | "rg" => Some(PieceKind::Ruby),
        "pearl" | "pg" => Some(PieceKind::Pearl),
        "amber" | "ag" => Some(PieceKind::Amber),
        "jade" | "jg" => Some(PieceKind::Jade),
        _ => None,
    }
}

fn plural(count: usize) -> &'static str {
    if count == 1 {
        ""
    } else {
        "s"
    }
}

/// What `:bot`'s argument asks for: `4` is a depth in turns, and `5s` is a time
/// for each action, searched as deep as it allows.
fn bot_limit(text: &str) -> Option<(driver::Depth, driver::Budget)> {
    let mut budget = driver::Budget::default();
    let depth = match text.strip_suffix('s') {
        Some(seconds) => {
            // Refuses negative and unrepresentable numbers.
            let time = Duration::try_from_secs_f64(seconds.parse().ok()?).ok()?;
            if time.is_zero() {
                return None;
            }
            budget.time = Some(time);
            driver::Depth::OPEN_ENDED
        }
        None => driver::Depth::new(text.parse().ok()?)?,
    };
    Some((depth, budget))
}

/// The line under a bot's move: the depth and score of the search that chose its
/// first action, and the positions and time the turn took.
fn search_summary(played: &[driver::Played], elapsed: Duration) -> String {
    let first = played[0].search.deepest();
    let turns = first.depth.get();
    let positions: u64 = played.iter().map(|one| one.search.stats.nodes).sum();
    format!(
        "  Searched {turns} turn{} deep ({}): {positions} positions in {:.1} s.",
        plural(turns as usize),
        first.result.score,
        elapsed.as_secs_f64(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use amalgam_client::{DirectEngineClient, SandboxPosition};
    use amalgam_engine::{Board, Piece, Rules};

    #[test]
    fn shared_session_executes_without_standalone_io() {
        let mut engine = DirectEngineClient::standard();
        let mut session = CliSession::setup();
        let response = session.execute(":state", &mut engine);
        assert!(response
            .messages
            .iter()
            .any(|message| message.contains("Setup")));
    }

    #[test]
    fn shared_session_records_input_history_once() {
        let mut engine = DirectEngineClient::standard();
        let mut session = CliSession::setup();
        let _ = session.execute(":help", &mut engine);
        assert_eq!(session.input_history(), &[":help"]);
    }

    #[test]
    fn notation_prompt_allows_declining_and_amending() {
        let mut engine = DirectEngineClient::standard();
        let mut session = CliSession::standard().unwrap();
        let response = session.execute(":scenario standard", &mut engine);
        assert!(response
            .messages
            .iter()
            .any(|m| m.contains("Loaded scenario")));

        let before = engine.snapshot();
        let response = session.execute("rG(4,-8)~(5,-9)", &mut engine);
        assert!(response.messages.iter().any(|m| m.contains("follow-up")));
        assert!(response.messages.iter().any(|m| m.contains("[y/N]")));
        assert_eq!(engine.snapshot(), before);

        let response = session.execute("n", &mut engine);
        assert!(response.messages.iter().any(|m| m.contains("discarded")));
        assert_eq!(engine.snapshot(), before);
    }

    #[test]
    fn savegame_rejects_mid_turn_partial_history() {
        let mut engine = DirectEngineClient::standard();
        let mut session = CliSession::standard().unwrap();
        let _ = session.execute(":scenario standard", &mut engine);

        // Needs a move that leaves the turn open (some ability still
        // available, rather than auto-ending at Start) -- discovered
        // dynamically rather than hardcoding a specific coordinate move,
        // since which move that is isn't load-bearing and standard's
        // layout is exactly the kind of thing expected to change (it is
        // a placeholder; see "Testing requirements" in AGENTS.md).
        // Restores the snapshot between attempts so a move that
        // *doesn't* have the property doesn't corrupt the search.
        let side_before = engine.view().current_side;
        let snapshot = engine.snapshot();
        let candidates: Vec<_> = engine
            .legal_actions(None)
            .unwrap()
            .into_iter()
            .filter(|option| option.kind == ActionKind::Move)
            .collect();
        let mut left_open = false;
        for option in candidates {
            engine.apply(option.action).unwrap();
            let view = engine.view();
            let turn_still_open = view.phase == GamePhase::Playing
                && view.current_side == side_before
                && engine
                    .legal_actions(None)
                    .unwrap()
                    .iter()
                    .any(|o| o.kind != ActionKind::Move);
            if turn_still_open {
                left_open = true;
                break;
            }
            engine.load_state(snapshot.clone()).unwrap();
        }
        assert!(
            left_open,
            "standard's opening has no move that leaves the turn open -- \
             this test needs one to exist somewhere in the position"
        );

        let response = session.execute(":savegame /tmp/amalgam-test-game.json", &mut engine);
        assert!(response
            .messages
            .iter()
            .any(|m| m.contains("start of a turn")));
    }

    #[test]
    fn save_and_savegame_reject_a_game_that_just_ended() {
        // `fire_basic` has exactly one Circle piece in range, so firing
        // the ability as Square's very first action of the game both wins
        // and ends the game -- and does so *without* a preceding Move, so
        // `turn_stage` is left at `Start` when `phase` becomes `GameOver`.
        // A save check that only looks at `turn_stage` (as this command
        // used to) would miss exactly this path.
        let mut engine = DirectEngineClient::standard();
        let mut session = CliSession::standard().unwrap();
        let _ = session.execute(":scenario fire_basic", &mut engine);

        let outcome = engine.apply(ActionIntent::Fire {
            first: Coord::new(0, 0),
            second: Coord::new(1, 0),
            target: Coord::new(3, 0),
            amplified: false,
        });
        assert!(
            outcome.is_ok(),
            "the opening shot should be legal: {outcome:?}"
        );
        assert_eq!(engine.view().phase, GamePhase::GameOver);

        let save_response = session.execute(":save /tmp/amalgam-test-finished.json", &mut engine);
        assert!(save_response
            .messages
            .iter()
            .any(|m| m.contains("not at the start of a turn") || m.contains("GameOver")));

        let savegame_response = session.execute(
            ":savegame /tmp/amalgam-test-finished-game.json",
            &mut engine,
        );
        assert!(savegame_response
            .messages
            .iter()
            .any(|m| m.contains("not at the start of a turn") || m.contains("GameOver")));
    }

    #[test]
    fn replay_is_read_only_and_checkout_mutates_the_session() {
        let mut engine = DirectEngineClient::standard();
        let mut session = CliSession::standard().unwrap();
        let _ = session.execute(":scenario standard", &mut engine);

        // Any legal move gets to the one history entry this test needs --
        // discovered dynamically rather than hardcoding a coordinate tied
        // to standard's current layout (a placeholder; see "Testing
        // requirements" in AGENTS.md) -- but whether that move auto-ends
        // the turn or leaves it open isn't something to assume either
        // way: `end_turn()` only succeeds when something's actually
        // pending, so it's only called if the move didn't already
        // conclude the turn on its own.
        let side_before = engine.view().current_side;
        let first_move = engine
            .legal_actions(None)
            .unwrap()
            .into_iter()
            .find(|option| option.kind == ActionKind::Move)
            .expect("standard's opening always has at least one legal move")
            .action;
        let outcome = engine.apply(first_move);
        assert!(outcome.is_ok(), "opening move should be legal: {outcome:?}");
        if engine.view().current_side == side_before {
            engine.end_turn().unwrap();
        }
        assert_eq!(engine.history().len(), 1);

        let before = engine.snapshot();

        let response = session.execute(":replay 1", &mut engine);
        assert!(response.messages.iter().any(|m| m.contains("read-only")));
        assert_eq!(
            engine.snapshot(),
            before,
            ":replay must not mutate the active session"
        );

        let response = session.execute(":checkout 0", &mut engine);
        assert!(response.messages.iter().any(|m| m.contains("Checked out")));
        assert_ne!(
            engine.snapshot(),
            before,
            ":checkout 0 should roll the session back to the initial position"
        );
    }

    #[test]
    fn awaiting_confirmation_tracks_the_pending_notation_prompt() {
        let mut engine = DirectEngineClient::standard();
        let mut session = CliSession::standard().unwrap();
        let _ = session.execute(":scenario standard", &mut engine);
        assert!(!session.awaiting_confirmation());

        let response = session.execute("rG(4,-8)~(5,-9)", &mut engine);
        assert!(response.messages.iter().any(|m| m.contains("[y/N]")));
        assert!(
            session.awaiting_confirmation(),
            "a pending follow-up notation should be reflected immediately"
        );

        let _ = session.execute("n", &mut engine);
        assert!(
            !session.awaiting_confirmation(),
            "declining should clear the pending prompt"
        );
    }

    /// A session and engine with the built-in scenario `name` loaded.
    fn loaded(name: &str) -> (CliSession, DirectEngineClient) {
        let mut engine = DirectEngineClient::standard();
        let mut session = CliSession::standard().unwrap();
        let response = session.execute(&format!(":scenario {name}"), &mut engine);
        assert!(says(&response, "Loaded scenario"), "{response:?}");
        (session, engine)
    }

    fn says(response: &CliResponse, text: &str) -> bool {
        response.messages.iter().any(|m| m.contains(text))
    }

    fn winner(engine: &DirectEngineClient) -> Option<Side> {
        engine.snapshot().last_win().map(|win| win.winner)
    }

    #[test]
    fn bot_takes_the_win_that_is_there() {
        let (mut session, mut engine) = loaded("tactic_fire_win");
        let response = session.execute(":bot", &mut engine);
        assert!(says(&response, "Game over."), "{response:?}");
        assert_eq!(response.effect, CliEffect::ClearInteraction);
        assert_eq!(winner(&engine), Some(Side::Square));
    }

    #[test]
    fn bot_plays_one_turn_and_hands_over() {
        let (mut session, mut engine) = loaded("standard");
        let side = engine.view().current_side;
        let response = session.execute(":bot", &mut engine);
        assert!(says(&response, "Bot played"), "{response:?}");
        assert_eq!(response.effect, CliEffect::ClearInteraction);
        assert_eq!(engine.view().current_side, side.opposite());
        assert_eq!(engine.history().len(), 1);
    }

    #[test]
    fn bot_finishes_a_turn_that_is_already_under_way() {
        let (mut session, mut engine) = loaded("tactic_fire_win");
        // The step that opens the Fire. The turn is still Square's.
        engine
            .apply(ActionIntent::Move {
                from: Coord::new(1, 0),
                to: Coord::new(1, 1),
            })
            .unwrap();
        assert_eq!(engine.view().current_side, Side::Square);

        let response = session.execute(":bot 1", &mut engine);
        assert!(says(&response, "Game over."), "{response:?}");
        assert_eq!(winner(&engine), Some(Side::Square));
    }

    #[test]
    fn bot_is_refused_during_setup() {
        let mut engine = DirectEngineClient::standard();
        let mut session = CliSession::setup();
        let before = engine.snapshot();
        let response = session.execute(":bot", &mut engine);
        assert!(says(&response, "during setup"), "{response:?}");
        assert_eq!(engine.snapshot(), before);
    }

    #[test]
    fn bot_is_refused_once_the_game_is_over() {
        let (mut session, mut engine) = loaded("tactic_fire_win");
        let _ = session.execute(":bot", &mut engine);
        let finished = engine.snapshot();
        let response = session.execute(":bot", &mut engine);
        assert!(says(&response, "game is over"), "{response:?}");
        assert_eq!(engine.snapshot(), finished);
    }

    #[test]
    fn bot_reports_nothing_to_play() {
        // Circle is to move and has no pieces.
        let mut sandbox = SandboxPosition::new();
        sandbox.set_piece(Coord::new(0, 0), Piece::new(PieceKind::Ruby, Side::Square));
        sandbox.set_current_side(Side::Circle);
        let state = sandbox
            .try_into_game_state(&Rules::standard(), &Board::standard())
            .unwrap();
        let mut engine = DirectEngineClient::standard();
        engine.load_state(state.clone()).unwrap();

        let response = CliSession::setup().execute(":bot", &mut engine);
        assert!(says(&response, "nothing to play"), "{response:?}");
        assert_eq!(engine.snapshot(), state);
    }

    #[test]
    fn bot_takes_a_time_instead_of_a_depth() {
        let (mut session, mut engine) = loaded("standard");
        let side = engine.view().current_side;
        let response = session.execute(":bot 0.2s", &mut engine);
        assert!(says(&response, "Bot played"), "{response:?}");
        assert!(says(&response, "Searched "), "{response:?}");
        assert_eq!(engine.view().current_side, side.opposite());
    }

    #[test]
    fn bot_says_how_far_it_looked() {
        let (mut session, mut engine) = loaded("standard");
        let response = session.execute(":bot 1", &mut engine);
        assert!(says(&response, "Searched 1 turn deep ("), "{response:?}");
    }

    #[test]
    fn bot_does_not_wait_out_the_time_once_the_win_is_certain() {
        let (mut session, mut engine) = loaded("tactic_fire_win");
        let response = session.execute(":bot 60s", &mut engine);
        assert!(says(&response, "Game over."), "{response:?}");
        // Had it kept looking, the depth would be greater.
        assert!(
            says(&response, "Searched 1 turn deep (win in "),
            "{response:?}"
        );
    }

    #[test]
    fn bot_refuses_a_limit_it_cannot_use() {
        let (mut session, mut engine) = loaded("standard");
        let before = engine.snapshot();
        for command in [
            ":bot 0",
            ":bot -1",
            ":bot two",
            ":bot 2 3",
            ":bot s",
            ":bot 0s",
            ":bot -1s",
            ":bot nans",
            ":bot infs",
            ":bot 1e30s",
            ":bot 500ms",
        ] {
            let response = session.execute(command, &mut engine);
            assert!(says(&response, "Usage: :bot"), "{command}: {response:?}");
            assert_eq!(engine.snapshot(), before, "{command}");
        }
    }

    #[test]
    fn the_planning_bot_plays_a_whole_turn() {
        let mut engine = DirectEngineClient::standard();
        let mut session = CliSession::setup();
        let start = amalgam_strategy::setups::fast_start(&Board::standard(), 0, 0);
        engine.load_state(start).unwrap();

        for side in [Side::Square, Side::Circle] {
            assert_eq!(engine.view().current_side, side);
            let response = session.execute(":bot plan", &mut engine);
            assert!(
                response.messages[0].starts_with("✓ Bot played. 1"),
                "{response:?}"
            );
            assert!(response.messages[1].contains(" s)"), "{response:?}");
        }
        assert_eq!(engine.history().len(), 2);
        assert_eq!(engine.view().current_side, Side::Square);
    }

    #[test]
    fn the_planning_bot_leaves_a_turn_under_way_alone() {
        let mut engine = DirectEngineClient::standard();
        let mut session = CliSession::setup();
        let start = amalgam_strategy::setups::fast_start(&Board::standard(), 0, 0);
        engine.load_state(start.clone()).unwrap();
        // A first action that leaves the turn open.
        let (rules, board) = (Rules::standard(), Board::standard());
        let open = amalgam_engine::turn::legal_actions(&start, &rules, &board, Side::Square)
            .into_iter()
            .find(|action| {
                let mut trial = DirectEngineClient::standard();
                trial.load_state(start.clone()).unwrap();
                trial.apply_engine_action(action.clone()).is_ok()
                    && trial.view().current_side == Side::Square
            })
            .expect("some action leaves a follow-up");
        engine.apply_engine_action(open).unwrap();
        let before = engine.snapshot();

        let response = session.execute(":bot plan", &mut engine);
        assert!(response.messages[0].starts_with("✗"), "{response:?}");
        assert_eq!(engine.snapshot(), before);
    }
}
