//! Painting for the pages. Everything here *displays* state owned by the
//! game page or the navigator and reports intent as [`crate::game::Command`]s
//! or [`ShellAction`]s; nothing here decides game rules or mutates game state.

mod chrome;
mod layout;
mod notation;
mod pages;
mod right_rail;
mod stage;
mod widgets;

pub use chrome::{ChromeState, RailPanel};
pub use pages::show as show_page;

use crate::board::BoardAssets;
use crate::game::GamePage;
use crate::keys::{KeyAction, KeyMap};
use crate::lab::LabCommand;
use crate::nav::{Page, Workbench};
use crate::replay::ReplayCommand;
use crate::theme::{ColorMode, Theme, ThemeId};
use amalgam_engine::Side;
use eframe::egui::Ui;
use layout::GameLayout;

/// Requests that belong to the application shell rather than the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellAction {
    ToggleColorMode,
    SetColorMode(ColorMode),
    SelectTheme(ThemeId),
    /// Open the left rail's panel, or close it if it is already showing.
    TogglePanel(RailPanel),
    Go(Page),
    Back,
    SelectWorkbench(Workbench),
    /// Open the Workshop on its Sandbox workbench.
    OpenSandbox,
    /// Start a game on the live match page against the computer, which takes
    /// `computer`'s side.
    PlayComputer {
        computer: Side,
    },
    /// Start a hotseat game on the Sandbox's board (SAN-12).
    StartHotseat,
    /// Leave the Sandbox's hotseat game for its editor (SAN-16).
    EndHotseat,
    /// Something done on the AI Lab workbench.
    Lab(LabCommand),
    /// Something done on the Replay workbench.
    Replay(ReplayCommand),
    /// Take the position Replay is showing to the AI Lab.
    ReplayInLab,
    ConfirmLeave,
    CancelLeave,
    /// Start waiting for the key that should trigger this action.
    BeginRebind(KeyAction),
    CancelRebind,
    ResetKeyBindings,
}

/// View options that are not game state (rotation is planned: the board
/// transform already accepts it, so exposing it is a UI-only change).
#[derive(Debug, Clone, Copy, Default)]
pub struct ViewOptions {
    pub board_rotation: f32,
}

/// Progress and feedback of a keyboard rebinding in the settings UI.
#[derive(Debug, Default)]
pub struct RebindState {
    /// The action waiting for a key press.
    pub capturing: Option<KeyAction>,
    /// Feedback line: its text and whether it is an error.
    pub message: Option<(String, bool)>,
}

/// Everything a page needs to draw itself.
pub struct Env<'a> {
    pub theme: &'a Theme,
    pub assets: &'a BoardAssets,
    pub view: &'a ViewOptions,
    pub keys: &'a KeyMap,
    pub rebind: &'a RebindState,
    /// Problems found loading the user's settings files, shown in Settings.
    pub notices: &'a [String],
    /// How far the left rail's panel is open right now (it animates).
    pub rail_panel_width: f32,
}

/// Where a game's "Leave Game" button goes and what it says it will do. The
/// game's composition is the same wherever it is hosted; only the way out
/// differs.
#[derive(Debug, Clone, Copy)]
pub struct LeaveTo {
    pub action: ShellAction,
    pub tooltip: &'static str,
}

impl LeaveTo {
    /// The live match page: out to the Dashboard.
    pub const DASHBOARD: LeaveTo = LeaveTo {
        action: ShellAction::Go(Page::Dashboard),
        tooltip: "Return to the Dashboard",
    };
    /// A hotseat game inside the Workshop: back to the Sandbox's editor.
    pub const SANDBOX: LeaveTo = LeaveTo {
        action: ShellAction::EndHotseat,
        tooltip: "Return to the Sandbox editor",
    };
}

/// A board with a game on it: the live match page, or the Workshop while its
/// Sandbox runs a hotseat game. The same composition either way.
pub fn show_game_page(
    ui: &mut Ui,
    page: &mut GamePage,
    env: &Env,
    state: &mut ChromeState,
    leave: LeaveTo,
) -> Vec<ShellAction> {
    let layout = GameLayout::compute(ui.max_rect(), &env.theme.metrics, env.rail_panel_width);
    let mut actions = Vec::new();
    stage::show(ui, page, &layout, env, state);
    chrome::board_rail(ui, &layout, env, state, &mut actions);
    right_rail::show(ui, layout.right_rail, page, env, leave, &mut actions);
    actions
}
