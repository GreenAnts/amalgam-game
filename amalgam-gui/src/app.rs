//! The application: routes between pages, owns the theme and the user's
//! settings, and hosts the one modal (leave-confirmation). Navigation state
//! itself lives in [`crate::shell::Shell`].

use crate::board::BoardAssets;
use crate::config;
use crate::keys::{Binding, KeyAction, KeyMap, RebindError};
use crate::nav::{Page, Workbench};
use crate::openings::OpeningBook;
use crate::shell::Shell;
use crate::theme::{install_fonts, ColorMode, Theme, ThemeId};
use crate::ui::{self, ChromeState, Env, LeaveTo, RebindState, ShellAction, ViewOptions};
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, Frame, Id, Key, Order, Painter, Sense, ViewportCommand,
};
use std::f32::consts::TAU;
use std::path::PathBuf;
use std::time::Duration;

const KEYS_FILE: &str = "keys.conf";
const OPENINGS_FILE: &str = "openings.txt";

pub struct AmalgamApp {
    theme: Theme,
    assets: BoardAssets,
    shell: Shell,
    keys: KeyMap,
    view: ViewOptions,
    chrome: ChromeState,
    rebind: RebindState,
    /// Problems found loading the settings files; shown in Settings.
    notices: Vec<String>,
    config_dir: Option<PathBuf>,
    last_page: Page,
}

impl AmalgamApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        install_fonts(&cc.egui_ctx);
        let theme = Theme::resolve(ThemeId::default(), ColorMode::default());
        theme.apply(&cc.egui_ctx);

        let config_dir = config::config_dir();
        let mut notices = Vec::new();
        let mut read = |name: &str| match &config_dir {
            Some(dir) => config::read_text(dir, name).unwrap_or_else(|err| {
                notices.push(err);
                None
            }),
            None => None,
        };
        let (keys_text, openings_text) = (read(KEYS_FILE), read(OPENINGS_FILE));
        let mut keys = KeyMap::standard();
        if let Some(text) = keys_text {
            notices.extend(keys.apply_config(&text));
        }
        let (book, warnings) = OpeningBook::load(openings_text.as_deref());
        notices.extend(warnings);

        Self {
            assets: BoardAssets::load(&cc.egui_ctx),
            shell: Shell::launch(book),
            keys,
            view: ViewOptions::default(),
            chrome: ChromeState::default(),
            rebind: RebindState::default(),
            notices,
            config_dir,
            last_page: Page::Dashboard,
            theme,
        }
    }

    fn set_theme(&mut self, ctx: &egui::Context, id: ThemeId, mode: ColorMode) {
        self.theme = Theme::resolve(id, mode);
        self.theme.apply(ctx);
    }

    fn apply(&mut self, ctx: &egui::Context, action: ShellAction) {
        match action {
            ShellAction::ToggleColorMode => {
                self.set_theme(ctx, self.theme.id, self.theme.mode.toggled());
            }
            ShellAction::SetColorMode(mode) => self.set_theme(ctx, self.theme.id, mode),
            ShellAction::SelectTheme(id) => self.set_theme(ctx, id, self.theme.mode),
            ShellAction::TogglePanel(panel) => self.chrome.toggle(panel),
            ShellAction::Go(page) => self.shell.go(page, &self.theme),
            ShellAction::Back => self.shell.back(&self.theme),
            ShellAction::SelectWorkbench(workbench) => self.shell.select_workbench(workbench),
            ShellAction::OpenSandbox => self.shell.open_sandbox(&self.theme),
            ShellAction::PlayComputer { computer } => {
                self.shell.play_computer(computer, &self.theme);
            }
            ShellAction::StartHotseat => self.shell.start_hotseat(&self.theme),
            ShellAction::EndHotseat => self.shell.end_hotseat(),
            ShellAction::Lab(command) => {
                self.shell.lab.apply(command);
                // Show what changed, and start on it, without waiting for input.
                ctx.request_repaint();
            }
            ShellAction::Replay(command) => {
                let now = ctx.input(|i| i.time);
                self.shell.replay.apply(command, now, self.theme.motion);
                ctx.request_repaint();
            }
            ShellAction::ReplayInLab => {
                self.shell.open_replay_in_lab();
                ctx.request_repaint();
            }
            ShellAction::ConfirmLeave => self.shell.confirm_leave(&self.theme),
            ShellAction::CancelLeave => self.shell.cancel_leave(),
            ShellAction::BeginRebind(action) => {
                self.rebind.capturing = Some(action);
                self.rebind.message = None;
            }
            ShellAction::CancelRebind => self.rebind.capturing = None,
            ShellAction::ResetKeyBindings => {
                self.keys.reset();
                self.rebind.capturing = None;
                self.save_keys("Shortcuts reset to the defaults");
            }
        }
    }

    /// Saves the bindings and reports the outcome in the keyboard section.
    fn save_keys(&mut self, done: &str) {
        let text = self.keys.to_config();
        self.rebind.message = Some(match &self.config_dir {
            Some(dir) => match config::write_text(dir, KEYS_FILE, &text) {
                Ok(()) => (format!("{done}."), false),
                Err(err) => (format!("{done}, but it could not be saved: {err}"), true),
            },
            None => (
                format!("{done}; no settings folder was found, so this lasts for this session."),
                true,
            ),
        });
    }

    /// While waiting for a new key, the next key press becomes the binding.
    /// Escape cancels; a key another action uses is refused (KEY-15).
    fn capture_key(&mut self, ctx: &egui::Context) {
        let Some(action) = self.rebind.capturing else {
            return;
        };
        let pressed = ctx.input(|i| {
            i.events.iter().find_map(|event| match event {
                egui::Event::Key {
                    key,
                    pressed: true,
                    repeat: false,
                    modifiers,
                    ..
                } => Some((*key, *modifiers)),
                _ => None,
            })
        });
        let Some((key, modifiers)) = pressed else {
            return;
        };
        self.rebind.capturing = None;
        if key == Key::Escape {
            return;
        }
        if modifiers.alt {
            self.rebind.message = Some(("Alt combinations are not supported.".to_owned(), true));
            return;
        }
        let binding = Binding {
            key,
            command: modifiers.command,
            shift: modifiers.shift,
        };
        match self.keys.rebind(action, binding) {
            Ok(()) => {
                let done = format!("{} is now {}", action.describe(), binding.label());
                self.save_keys(&done);
            }
            Err(RebindError::Conflict { with }) => {
                self.rebind.message = Some((
                    format!(
                        "{} is already used by {}.",
                        binding.label(),
                        with.describe()
                    ),
                    true,
                ));
            }
        }
    }

    /// Escape closes the top-most thing first: the question, then the panel
    /// (KEY-10). Returns true if it used the key.
    fn handle_escape(&mut self, ctx: &egui::Context) -> bool {
        if !ctx.input(|i| i.key_pressed(Key::Escape)) {
            return false;
        }
        if self.shell.confirm.is_some() {
            self.shell.cancel_leave();
            return true;
        }
        if self.chrome.panel.is_some() {
            self.chrome.panel = None;
            return true;
        }
        false
    }

    fn handle_workshop_keys(&mut self, ctx: &egui::Context) {
        // A hotseat game takes the keyboard for itself, Ctrl+n included.
        if self.shell.page() != Page::Workshop
            || self.shell.hotseat_active()
            || ctx.wants_keyboard_input()
        {
            return;
        }
        for action in ctx.input(|i| self.keys.pressed(i)) {
            if let KeyAction::Tab(n) = action {
                if let Some(workbench) = Workbench::ALL.get(n).copied() {
                    self.shell.select_workbench(workbench);
                }
            }
        }
    }

    /// The one modal: leaving a game in progress (NAV-07).
    fn confirm_dialog(&self, ctx: &egui::Context) -> Vec<ShellAction> {
        let mut actions = Vec::new();
        if self.shell.confirm.is_none() {
            return actions;
        }
        // Dim everything and swallow input while the question is open.
        let screen = ctx.screen_rect();
        egui::Area::new(Id::new("confirm-dim"))
            .order(Order::Middle)
            .fixed_pos(screen.min)
            .interactable(true)
            .show(ctx, |ui| {
                ui.allocate_rect(screen, Sense::click_and_drag());
                ui.painter()
                    .rect_filled(screen, 0.0, Color32::from_black_alpha(150));
            });
        // The text states the real consequence: leaving ends the game and
        // nothing is saved.
        egui::Window::new("Leave game?")
            .order(Order::Foreground)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label("The game in progress will end. It is not saved.");
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button("Leave game").clicked() {
                        actions.push(ShellAction::ConfirmLeave);
                    }
                    if ui.button("Stay").clicked() {
                        actions.push(ShellAction::CancelLeave);
                    }
                });
            });
        actions
    }
}

impl eframe::App for AmalgamApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // A page's open panels and menus do not follow you to another page.
        let page = self.shell.page();
        let page_changed = page != self.last_page;
        if page_changed {
            self.chrome = ChromeState::default();
            self.rebind.capturing = None;
            self.last_page = page;
        }

        self.capture_key(ctx);
        let escape_used = self.handle_escape(ctx);
        let blocked =
            self.shell.confirm.is_some() || self.rebind.capturing.is_some() || escape_used;

        let mut quit = false;
        if let Some(game) = self.shell.game.as_mut() {
            game.tick(ctx, &self.theme);
            if !blocked {
                game.handle_keys(ctx, &self.keys);
            }
            quit = game.quit_requested;
        }
        if !blocked {
            self.handle_workshop_keys(ctx);
        }
        if self.shell.tick_lab() {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        let now = ctx.input(|i| i.time);
        if let Some(wait) = self.shell.tick_replay(now, self.theme.motion) {
            ctx.request_repaint_after(Duration::from_secs_f64(wait));
        }

        let panel_target = if self.chrome.panel.is_some() {
            self.theme.metrics.rail_panel
        } else {
            0.0
        };
        let panel_width = ctx.animate_value_with_time(
            Id::new("rail-panel-width"),
            panel_target,
            if page_changed { 0.0 } else { 0.12 },
        );

        let mut actions = Vec::new();
        egui::CentralPanel::default()
            .frame(Frame::none().fill(self.theme.palette.bg0))
            .show(ctx, |ui| {
                backdrop(ui.painter(), ui.max_rect(), &self.theme);
                let env = Env {
                    theme: &self.theme,
                    assets: &self.assets,
                    view: &self.view,
                    keys: &self.keys,
                    rebind: &self.rebind,
                    notices: &self.notices,
                    rail_panel_width: panel_width,
                };
                // A game is drawn the same way wherever it is hosted: on the
                // live match page, or inside the Workshop while its Sandbox
                // runs hotseat. Only the way out differs.
                actions = match self.shell.game.as_mut() {
                    Some(game) => {
                        let leave = if page == Page::Game {
                            LeaveTo::DASHBOARD
                        } else {
                            LeaveTo::SANDBOX
                        };
                        ui::show_game_page(ui, game, &env, &mut self.chrome, leave)
                    }
                    None => {
                        debug_assert_ne!(
                            page,
                            Page::Game,
                            "Shell creates the game whenever the Game page is entered"
                        );
                        ui::show_page(
                            ui,
                            page,
                            self.shell.nav(),
                            &self.shell.lab,
                            &self.shell.replay,
                            &env,
                            &mut self.chrome,
                        )
                    }
                };
            });
        actions.extend(self.confirm_dialog(ctx));
        for action in actions {
            self.apply(ctx, action);
        }

        if quit {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
}

/// The window's radial backdrop (mockup `body` gradient): a soft glow behind
/// the content fading to the base colour.
fn backdrop(painter: &Painter, rect: egui::Rect, theme: &Theme) {
    const SEGMENTS: usize = 48;
    let p = &theme.palette;
    painter.rect_filled(rect, 0.0, p.bg0);
    let centre = pos2(rect.center().x, rect.min.y + rect.height() * 0.46);
    let reach = rect.size().length() * 0.5;
    let rings = [(0.38_f32, p.bg1), (0.78, p.bg0)];

    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(centre, p.glow);
    for (fraction, color) in rings {
        for i in 0..SEGMENTS {
            let angle = TAU * i as f32 / SEGMENTS as f32;
            let offset = vec2(angle.cos(), angle.sin()) * reach * fraction;
            mesh.colored_vertex(centre + offset, color);
        }
    }
    let ring = |r: usize, i: usize| (1 + r * SEGMENTS + i % SEGMENTS) as u32;
    for i in 0..SEGMENTS {
        mesh.add_triangle(0, ring(0, i), ring(0, i + 1));
        mesh.add_triangle(ring(0, i), ring(1, i), ring(1, i + 1));
        mesh.add_triangle(ring(0, i), ring(1, i + 1), ring(0, i + 1));
    }
    painter.add(egui::Shape::mesh(mesh));
}
