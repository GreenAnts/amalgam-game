use amalgam_cli::{CliEffect, CliSession};
use amalgam_client::{EngineClient, EngineMode};

const MAX_OUTPUT_LINES: usize = 2000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalEffect {
    None,
    ClearInteraction,
    SwitchMode(EngineMode),
    Quit,
}

#[derive(Debug)]
pub struct TerminalEnvironment {
    session: CliSession,
    input: String,
    lines: Vec<String>,
    history_cursor: Option<usize>,
}

impl Default for TerminalEnvironment {
    fn default() -> Self {
        Self::new()
    }
}

impl TerminalEnvironment {
    pub fn new() -> Self {
        Self {
            session: CliSession::setup(),
            input: String::new(),
            lines: Vec::new(),
            history_cursor: None,
        }
    }
    pub fn input_mut(&mut self) -> &mut String {
        &mut self.input
    }
    pub fn take_input(&mut self) -> String {
        std::mem::take(&mut self.input)
    }
    pub fn lines(&self) -> &[String] {
        &self.lines
    }
    pub fn push_line(&mut self, line: impl Into<String>) {
        self.lines.push(line.into());
        if self.lines.len() > MAX_OUTPUT_LINES {
            let excess = self.lines.len() - MAX_OUTPUT_LINES;
            self.lines.drain(..excess);
        }
    }
    pub fn awaiting_confirmation(&self) -> bool {
        self.session.awaiting_confirmation()
    }
    pub fn navigate_up(&mut self) {
        let history = self.session.input_history();
        if history.is_empty() {
            return;
        }
        let next = match self.history_cursor {
            None => history.len() - 1,
            Some(0) => 0,
            Some(index) => index - 1,
        };
        self.history_cursor = Some(next);
        self.input = history[next].clone();
    }
    pub fn navigate_down(&mut self) {
        let Some(index) = self.history_cursor else {
            return;
        };
        let history = self.session.input_history();
        if index + 1 < history.len() {
            self.history_cursor = Some(index + 1);
            self.input = history[index + 1].clone();
        } else {
            self.history_cursor = None;
            self.input.clear();
        }
    }
    pub fn execute(&mut self, raw: &str, engine: &mut dyn EngineClient) -> TerminalEffect {
        let line = raw.trim();
        if line.is_empty() {
            return TerminalEffect::None;
        }
        self.push_line(format!("> {line}"));
        let response = self.session.execute(line, engine);
        for message in response.messages {
            self.push_line(message)
        }
        match response.effect {
            CliEffect::None => TerminalEffect::None,
            CliEffect::ClearInteraction => TerminalEffect::ClearInteraction,
            CliEffect::SwitchMode(mode) => TerminalEffect::SwitchMode(mode),
            CliEffect::Quit => TerminalEffect::Quit,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use amalgam_client::DirectEngineClient;

    /// Regression test for C-11: before `awaiting_confirmation` existed,
    /// nothing outside `amalgam-cli` could tell a notation confirmation
    /// was pending. Exercised through `TerminalEnvironment` itself
    /// (rather than `CliSession` directly, which has its own test) to
    /// confirm the passthrough actually reaches the GUI-facing type.
    #[test]
    fn awaiting_confirmation_reflects_a_pending_notation_prompt() {
        let mut terminal = TerminalEnvironment::new();
        let mut engine = DirectEngineClient::standard();
        terminal.execute(":scenario standard", &mut engine);
        assert!(!terminal.awaiting_confirmation());

        terminal.execute("rG(4,-8)~(5,-9)", &mut engine);
        assert!(
            terminal.awaiting_confirmation(),
            "a pending follow-up notation should be reflected immediately"
        );

        terminal.execute("n", &mut engine);
        assert!(
            !terminal.awaiting_confirmation(),
            "declining should clear the pending prompt"
        );
    }
}
