//! Replay's tools (WRK-03): the game most recently left, turn by turn. It
//! paints [`Replay`] and sends it commands.

use super::lab::{heading, text};
use super::Env;
use crate::board::BoardPainter;
use crate::icons::Icon;
use crate::replay::{Replay, ReplayCommand};
use crate::theme::{FontRole, Theme};
use crate::ui::right_rail::{notation_job, side_name, standing_line};
use crate::ui::widgets::{button, icon_button, panel, ButtonStyle};
use crate::ui::ShellAction;
use amalgam_engine::{GameState, Phase, Side};
use eframe::egui::{pos2, vec2, Align2, CursorIcon, Id, Rect, ScrollArea, Sense, Ui, UiBuilder};
use std::time::Duration;

const BUTTON_HEIGHT: f32 = 28.0;
const BUTTON_GAP: f32 = 6.0;
/// The button under the list of turns, and the space above it.
const FOOT_HEIGHT: f32 = 32.0;
const FOOT_GAP: f32 = 8.0;
/// How long "Copied" stays up, in seconds.
const COPIED_FOR: f64 = 2.0;

/// The position on show, or the turn on its way to it, with the pieces that
/// turn moved ringed.
pub fn board(painter: &BoardPainter, replay: &Replay, now: f64) {
    for sprite in replay.sprites(now) {
        painter.sprite(&sprite);
    }
    for &coord in replay.arrivals() {
        painter.source(coord);
    }
}

/// The turn on show and who moves there, or who won.
pub fn turn_line(replay: &Replay) -> String {
    match replay.position() {
        Some(position) => format!(
            "Turn {} \u{b7} {}",
            position.turn_number(),
            standing_line(position.last_win(), position.current_side())
        ),
        None => "No game yet".to_owned(),
    }
}

fn who_played(computer: Option<Side>) -> String {
    match computer {
        Some(computer) => format!(
            "You played {} against the computer.",
            side_name(computer.opposite())
        ),
        None => "A game between two players.".to_owned(),
    }
}

fn how_it_ended(end: &GameState) -> String {
    match end.phase() {
        Phase::GameOver => format!("{}.", standing_line(end.last_win(), end.current_side())),
        Phase::Setup | Phase::Playing => "Left before it was over.".to_owned(),
    }
}

/// The sidebar's tools: what the game was, the step controls and every turn.
pub fn tools(ui: &mut Ui, rect: Rect, replay: &Replay, env: &Env, actions: &mut Vec<ShellAction>) {
    let theme = env.theme;
    let p = &theme.palette;
    // Keeps clear of the sidebar's edge, as the other tools do.
    let rect = rect.with_max_x(rect.max.x - 10.0);
    ui.allocate_new_ui(UiBuilder::new().max_rect(rect), |ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        heading(ui, theme, "GAME");
        let Some(end) = replay.end() else {
            text(
                ui,
                theme,
                FontRole::Body,
                p.text_dim,
                "No game to replay yet.",
            );
            text(
                ui,
                theme,
                FontRole::Caption,
                p.text_faint,
                "Leave a game once you have played in it, against the computer \
                 or in the Sandbox, and it appears here.",
            );
            return;
        };
        text(
            ui,
            theme,
            FontRole::Body,
            p.text,
            &who_played(replay.computer_side()),
        );
        text(
            ui,
            theme,
            FontRole::Caption,
            p.text_faint,
            &how_it_ended(end),
        );
        controls(ui, replay, theme, actions);
        turns_heading(ui, replay, theme);

        let foot = Rect::from_min_max(pos2(rect.min.x, rect.max.y - FOOT_HEIGHT), rect.max);
        let list = Rect::from_min_max(ui.cursor().min, pos2(rect.max.x, foot.min.y - FOOT_GAP));
        ui.allocate_new_ui(UiBuilder::new().max_rect(list), |ui| {
            turns(ui, replay, theme, actions);
        });
        if button(
            ui,
            theme,
            foot,
            "replay-to-lab",
            "Open in AI Lab",
            ButtonStyle::Primary,
            true,
            "See what the bot makes of this position",
        ) {
            actions.push(ShellAction::ReplayInLab);
        }
    });
}

fn controls(ui: &mut Ui, replay: &Replay, theme: &Theme, actions: &mut Vec<ShellAction>) {
    let last = replay.turns().len();
    let play = if replay.is_playing() { "Pause" } else { "Play" };
    let steps = [
        (
            "Start",
            ReplayCommand::Show(0),
            replay.can_go_back(),
            "Go to the start",
        ),
        (
            "Back",
            ReplayCommand::Back,
            replay.can_go_back(),
            "The turn before",
        ),
        (
            play,
            ReplayCommand::PlayPause,
            last > 0,
            "Play the game through, turn by turn",
        ),
        (
            "Next",
            ReplayCommand::Forward,
            replay.can_go_forward(),
            "The next turn",
        ),
        (
            "End",
            ReplayCommand::Show(last),
            replay.can_go_forward(),
            "Go to the end",
        ),
    ];
    let (row, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), BUTTON_HEIGHT), Sense::hover());
    let count = steps.len() as f32;
    let width = (row.width() - BUTTON_GAP * (count - 1.0)) / count;
    for (i, (label, command, enabled, tooltip)) in steps.into_iter().enumerate() {
        let rect = Rect::from_min_size(
            row.min + vec2(i as f32 * (width + BUTTON_GAP), 0.0),
            vec2(width, BUTTON_HEIGHT),
        );
        if button(
            ui,
            theme,
            rect,
            ("replay-step", i),
            label,
            ButtonStyle::Secondary,
            enabled,
            tooltip,
        ) {
            actions.push(ShellAction::Replay(command));
        }
    }
}

/// "TURNS", with a button that copies the game's whole record.
fn turns_heading(ui: &mut Ui, replay: &Replay, theme: &Theme) {
    let top = ui.cursor().min.y;
    let right = ui.max_rect().max.x;
    heading(ui, theme, "TURNS");
    let copy = Rect::from_min_size(pos2(right - 24.0, top + 4.0), vec2(24.0, 24.0));
    let now = ui.input(|i| i.time);
    let copied_at = Id::new("replay-copied");
    if icon_button(
        ui,
        theme,
        copy,
        "replay-copy",
        Icon::Copy,
        true,
        "Copy the game's notation",
    ) {
        ui.ctx().copy_text(replay.notation().join("\n"));
        ui.data_mut(|d| d.insert_temp(copied_at, now));
    }
    let since = ui.data(|d| d.get_temp::<f64>(copied_at)).map(|at| now - at);
    if let Some(since) = since.filter(|since| *since < COPIED_FOR) {
        ui.painter().text(
            pos2(copy.min.x - 6.0, copy.center().y),
            Align2::RIGHT_CENTER,
            "Copied",
            theme.font(FontRole::Caption),
            theme.palette.text_dim,
        );
        ui.ctx()
            .request_repaint_after(Duration::from_secs_f64(COPIED_FOR - since));
    }
}

/// Every turn's notation, the one that led to the position on show marked.
/// Clicking a line shows the position after it.
fn turns(ui: &mut Ui, replay: &Replay, theme: &Theme, actions: &mut Vec<ShellAction>) {
    let p = &theme.palette;
    // The list follows the position when that changes, and otherwise stays
    // where the reader has scrolled it.
    let followed = Id::new("replay-followed");
    let moved = ui.data(|d| d.get_temp::<usize>(followed)) != Some(replay.at());
    ui.data_mut(|d| d.insert_temp(followed, replay.at()));

    ScrollArea::vertical()
        .id_salt("replay-turns")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            let width = ui.available_width() - 10.0;
            let lines = std::iter::once("Start").chain(replay.turns().iter().map(String::as_str));
            for (i, line) in lines.enumerate() {
                let job = notation_job(line, theme, width - 16.0);
                let galley = ui.fonts(|f| f.layout_job(job));
                let size = vec2(width, galley.size().y + 6.0);
                let (row, response) = ui.allocate_exact_size(size, Sense::click());
                let current = i == replay.at();
                if current {
                    panel(ui.painter(), row, p.surface2, p.brass_soft, 4.0);
                } else if response.hovered() {
                    ui.painter().rect_filled(row, 4.0, p.surface1);
                }
                ui.painter()
                    .galley(row.min + vec2(8.0, 3.0), galley, p.text);
                if current && moved {
                    response.scroll_to_me(None);
                }
                if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    actions.push(ShellAction::Replay(ReplayCommand::Show(i)));
                }
            }
        });
}
