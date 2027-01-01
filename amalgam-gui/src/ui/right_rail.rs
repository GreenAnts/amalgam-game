//! The right sidebar: tabs (Log, Chat, Terminal), their content and the
//! Turn / Match console.

use super::notation::{lex, TokenKind};
use super::widgets::{button, divider, hit, icon_button, muted, panel, spaced_text, ButtonStyle};
use super::{Env, LeaveTo, ShellAction};
use crate::game::{Command, GamePage, RailTab};
use crate::icons::Icon;
use crate::keys::KeyAction;
use crate::theme::{with_alpha, FontRole, Theme};
use amalgam_client::GamePhase;
use amalgam_engine::{Side, WinMethod, WinResult};
use eframe::egui::{
    self, pos2,
    text::{LayoutJob, TextFormat},
    vec2, Align, Align2, Key, Rect, RichText, ScrollArea, Stroke, Ui,
};

const TABS_H: f32 = 40.0;
const CONSOLE_H: f32 = 112.0;

pub fn side_name(side: Side) -> &'static str {
    match side {
        Side::Square => "Squares",
        Side::Circle => "Circles",
    }
}

/// Who moves in a position, or who won it.
pub fn standing_line(winner: Option<WinResult>, to_move: Side) -> String {
    match winner {
        Some(win) => {
            let how = match win.method {
                WinMethod::ReachedGoal => "by reaching the goal",
                WinMethod::Elimination => "by elimination",
                WinMethod::Resignation => "by resignation",
            };
            format!("{} won {how}", side_name(win.winner))
        }
        None => format!("{} to move", side_name(to_move)),
    }
}

pub fn show(
    ui: &mut Ui,
    rect: Rect,
    page: &mut GamePage,
    env: &Env,
    leave: LeaveTo,
    actions: &mut Vec<ShellAction>,
) {
    let theme = env.theme;
    let p = &theme.palette;
    panel(
        ui.painter(),
        rect,
        p.rail,
        p.border,
        theme.metrics.panel_radius,
    );
    tabs(ui, rect, page, theme);
    let content = Rect::from_min_max(
        pos2(rect.min.x, rect.min.y + TABS_H + 1.0),
        pos2(rect.max.x, rect.max.y - CONSOLE_H),
    );
    match page.tab {
        RailTab::Log => log(ui, content, page, theme),
        RailTab::Chat => chat(ui, content, theme),
        RailTab::Terminal => terminal(ui, content, page, theme),
    }
    let console_rect = Rect::from_min_max(pos2(rect.min.x, rect.max.y - CONSOLE_H), rect.max);
    console(ui, console_rect, page, env, leave, actions);
}

fn tabs(ui: &Ui, rect: Rect, page: &mut GamePage, theme: &Theme) {
    let painter = ui.painter();
    let p = &theme.palette;
    let strip = Rect::from_min_size(rect.min, vec2(rect.width(), TABS_H));
    divider(
        painter,
        strip.left_bottom(),
        strip.right_bottom(),
        p.border_soft,
    );
    let width = strip.width() / RailTab::ALL.len() as f32;
    for (i, tab) in RailTab::ALL.into_iter().enumerate() {
        let r = Rect::from_min_size(strip.min + vec2(i as f32 * width, 0.0), vec2(width, TABS_H));
        let available = tab.available(page.session.kind());
        let response = hit(ui, r, ("tab", i), available);
        let active = page.tab == tab;
        let color = if !available {
            muted(p.text_faint)
        } else if active || response.hovered() {
            p.text
        } else {
            p.text_dim
        };
        painter.text(
            r.center(),
            Align2::CENTER_CENTER,
            tab.label(),
            theme.font(FontRole::Body),
            color,
        );
        if active {
            painter.line_segment(
                [pos2(r.min.x + 10.0, r.max.y), pos2(r.max.x - 10.0, r.max.y)],
                Stroke::new(2.0_f32, p.brass),
            );
        }
        let clicked = available && response.clicked();
        if !available {
            response.on_hover_text("Chat is available in online matches");
        }
        if clicked {
            page.select_tab(tab);
        }
    }
}

/// One notation line as coloured text (see `notation` for the token classes):
/// gems and the abilities that share their colour stand out, coordinates and
/// the turn prefix recede.
pub fn notation_job(line: &str, theme: &Theme, width: f32) -> LayoutJob {
    let p = &theme.palette;
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    for (kind, text) in lex(line) {
        let color = match kind {
            TokenKind::Meta => p.text_dim,
            TokenKind::Coord => p.text_faint,
            TokenKind::Symbol | TokenKind::Space => p.text,
            TokenKind::Piece(k) | TokenKind::Ability(k) => p.piece(k),
        };
        job.append(
            text,
            0.0,
            TextFormat {
                font_id: theme.font(FontRole::Mono),
                color,
                line_height: Some(18.0),
                ..TextFormat::default()
            },
        );
    }
    job
}

fn log(ui: &mut Ui, rect: Rect, page: &mut GamePage, theme: &Theme) {
    let p = &theme.palette;
    let painter = ui.painter().clone();
    let header = Rect::from_min_size(rect.min, vec2(rect.width(), 34.0));
    spaced_text(
        &painter,
        pos2(rect.min.x + 14.0, header.center().y),
        Align2::LEFT_CENTER,
        "NOTATION",
        theme.font(FontRole::Heading),
        p.text_faint,
        1.4,
    );
    let copy = Rect::from_center_size(pos2(rect.max.x - 22.0, header.center().y), vec2(26.0, 26.0));
    let has_lines = !page.notation().is_empty();
    if icon_button(
        ui,
        theme,
        copy,
        "copy-notation",
        Icon::Copy,
        has_lines,
        "Copy notation",
    ) {
        ui.ctx().copy_text(page.notation().join("\n"));
        page.toast_info("Notation copied");
    }
    divider(
        &painter,
        header.left_bottom(),
        header.right_bottom(),
        p.border_soft,
    );

    let body =
        Rect::from_min_max(pos2(rect.min.x, header.max.y), rect.max).shrink2(vec2(14.0, 2.0));
    let width = body.width();
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(body), |ui| {
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .stick_to_bottom(true)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if !has_lines {
                    ui.add_space(8.0);
                    ui.label(RichText::new("No moves yet.").color(muted(p.text_faint)));
                }
                for line in page.notation() {
                    ui.add_space(6.0);
                    ui.add(egui::Label::new(notation_job(line, theme, width)));
                    ui.add_space(6.0);
                    let (rule, _) = ui.allocate_exact_size(vec2(width, 1.0), egui::Sense::hover());
                    ui.painter()
                        .rect_filled(rule, 0.0, with_alpha(p.border_soft, 150));
                }
            });
    });
}

fn chat(ui: &Ui, rect: Rect, theme: &Theme) {
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        "Chat is available in online matches.",
        theme.font(FontRole::Body),
        muted(theme.palette.text_faint),
    );
}

fn terminal(ui: &mut Ui, rect: Rect, page: &mut GamePage, theme: &Theme) {
    let p = &theme.palette;
    let input_h = 28.0;
    let output = Rect::from_min_max(
        rect.min + vec2(8.0, 6.0),
        pos2(rect.max.x - 8.0, rect.max.y - input_h - 12.0),
    );
    let input = Rect::from_min_max(
        pos2(rect.min.x + 8.0, rect.max.y - input_h - 6.0),
        pos2(rect.max.x - 8.0, rect.max.y - 6.0),
    );
    panel(ui.painter(), output, p.surface_deep, p.border_soft, 5.0);
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(output.shrink(6.0)), |ui| {
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .stick_to_bottom(true)
            .show(ui, |ui| {
                for line in page.terminal.lines() {
                    ui.label(
                        RichText::new(line.as_str())
                            .font(theme.font(FontRole::Mono))
                            .color(p.text_dim),
                    );
                }
            });
    });

    let hint = if page.terminal.awaiting_confirmation() {
        "Confirm (yes / no)"
    } else {
        // Commands carry a colon; bare text is read as move notation.
        "Type a command or move (:help)"
    };
    let mut submitted = None;
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(input), |ui| {
        // One line tall, with the text centred in the box.
        let edit = egui::TextEdit::singleline(page.terminal.input_mut())
            .font(theme.font(FontRole::Mono))
            .hint_text(hint)
            .vertical_align(Align::Center)
            .margin(vec2(8.0, 0.0));
        let response = ui.add_sized(input.size(), edit);
        if response.has_focus() {
            if ui.input(|i| i.key_pressed(Key::ArrowUp)) {
                page.terminal.navigate_up();
            }
            if ui.input(|i| i.key_pressed(Key::ArrowDown)) {
                page.terminal.navigate_down();
            }
        }
        if response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            submitted = Some(page.terminal.take_input());
            response.request_focus();
        }
    });
    if let Some(line) = submitted {
        page.run_terminal_line(&line);
    }
}

/// The console's line about whose turn it is during play.
fn to_play(page: &GamePage) -> String {
    let side = side_name(page.presented_side());
    if page.session.computer_side().is_none() {
        format!("{side} to play")
    } else if page.computer_stopped() {
        "The computer stopped".to_owned()
    } else if page.computer_is_thinking() {
        "Computer is thinking\u{2026}".to_owned()
    } else {
        format!("Your turn \u{b7} {side}")
    }
}

fn console(
    ui: &mut Ui,
    rect: Rect,
    page: &mut GamePage,
    env: &Env,
    leave: LeaveTo,
    actions: &mut Vec<ShellAction>,
) {
    let theme = env.theme;
    let painter = ui.painter().clone();
    let p = &theme.palette;
    divider(&painter, rect.left_top(), rect.right_top(), p.border_soft);
    spaced_text(
        &painter,
        pos2(rect.min.x + 14.0, rect.min.y + 15.0),
        Align2::LEFT_CENTER,
        "TURN / MATCH",
        theme.font(FontRole::Heading),
        p.text_faint,
        1.6,
    );

    let row1 = rect.min.y + 28.0;
    let undo = Rect::from_min_size(pos2(rect.min.x + 12.0, row1), vec2(34.0, 34.0));
    let redo = Rect::from_min_size(pos2(rect.max.x - 46.0, row1), vec2(34.0, 34.0));
    let key = |command| env.keys.label(KeyAction::Game(command)).unwrap_or_default();
    let undo_tip = format!("Undo ({})", key(Command::Undo));
    let redo_tip = format!("Redo ({})", key(Command::Redo));
    let (can_undo, can_redo) = (page.can_undo(), page.can_redo());
    if icon_button(ui, theme, undo, "undo", Icon::Undo, can_undo, &undo_tip) {
        page.dispatch(Command::Undo);
    }
    if icon_button(ui, theme, redo, "redo", Icon::Redo, can_redo, &redo_tip) {
        page.dispatch(Command::Redo);
    }

    let view = page.session.view();
    let (title, caption) = match view.phase {
        GamePhase::Setup => (
            "SETUP".to_owned(),
            format!(
                "{} to place \u{b7} {} of {}",
                side_name(view.current_side),
                view.setup_step,
                view.total_setup_placements
            ),
        ),
        GamePhase::Playing => (format!("TURN {}", view.turn_number), to_play(page)),
        GamePhase::GameOver => ("GAME OVER".to_owned(), "Undo to continue".to_owned()),
    };
    let mid = pos2(rect.center().x, row1 + 17.0);
    painter.text(
        mid + vec2(0.0, -7.0),
        Align2::CENTER_CENTER,
        title,
        theme.font(FontRole::Clock),
        p.text,
    );
    painter.text(
        mid + vec2(0.0, 9.0),
        Align2::CENTER_CENTER,
        caption,
        theme.font(FontRole::Caption),
        p.text_dim,
    );

    // There is no resignation or draw offer; the one way out is to leave,
    // which asks first if a game is in progress (NAV-07). Where it leads
    // belongs to whoever hosts the game.
    let button_rect = Rect::from_min_size(
        pos2(rect.min.x + 12.0, rect.min.y + 70.0),
        vec2(rect.width() - 24.0, 32.0),
    );
    if button(
        ui,
        theme,
        button_rect,
        "leave-game",
        "Leave Game",
        ButtonStyle::Danger,
        true,
        leave.tooltip,
    ) {
        actions.push(leave.action);
    }
}
