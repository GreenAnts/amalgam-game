//! AI Lab's tools (WRK-07): which position is on show, what the evaluator
//! makes of it and what the search would play there. It paints [`AiLab`] and
//! sends it commands; the chosen action is marked on the board.

use super::Env;
use crate::board::BoardPainter;
use crate::game::{resting_sprites, COMPUTER_DEPTH};
use crate::lab::{AiLab, Findings, LabCommand, Status, MAX_DEPTH};
use crate::theme::{FontRole, Theme};
use crate::ui::right_rail::side_name;
use crate::ui::widgets::{button, divider, spaced_text, ButtonStyle};
use crate::ui::ShellAction;
use amalgam_ai::{Score, ScoreKind};
use amalgam_cli::driver::{Depth, Stop};
use amalgam_engine::{Side, WinMethod};
use eframe::egui::{
    pos2, vec2, Align2, Color32, ComboBox, Rect, RichText, ScrollArea, Sense, Ui, UiBuilder,
};
use std::time::Duration;

const ROW_HEIGHT: f32 = 18.0;
const BUTTON_HEIGHT: f32 = 28.0;
const BUTTON_GAP: f32 = 6.0;

/// The position on show, with the chosen action marked on it.
pub fn board(painter: &BoardPainter, lab: &AiLab) {
    let marks = match lab.status() {
        Status::Done(findings) => findings.best.as_ref().map(|best| &best.marks),
        _ => None,
    };
    if let Some((coord, piece)) = marks.and_then(|marks| marks.arrival) {
        painter.ghost(coord, piece.kind, piece.side);
    }
    for sprite in resting_sprites(&lab.view().pieces) {
        painter.sprite(&sprite);
    }
    let Some(marks) = marks else {
        return;
    };
    for &coord in &marks.sources {
        painter.source(coord);
    }
    for &coord in &marks.movers {
        painter.selection(coord);
    }
    for &coord in &marks.eliminated {
        painter.consequence(coord);
    }
}

/// Who moves here, or who won.
pub fn turn_line(lab: &AiLab) -> String {
    match lab.winner() {
        Some(win) => {
            let how = match win.method {
                WinMethod::ReachedGoal => "by reaching the goal",
                WinMethod::Elimination => "by elimination",
                WinMethod::Resignation => "by resignation",
            };
            format!("{} won {how}", side_name(win.winner))
        }
        None => format!("{} to move", side_name(lab.side_to_move())),
    }
}

/// The sidebar's tools, scrolling where the window is too short for them.
pub fn tools(ui: &mut Ui, rect: Rect, lab: &AiLab, env: &Env, actions: &mut Vec<ShellAction>) {
    ui.allocate_new_ui(UiBuilder::new().max_rect(rect), |ui| {
        ScrollArea::vertical()
            .id_salt("ai-lab")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // Keeps the figures clear of the scroll bar.
                ui.set_max_width(ui.available_width() - 10.0);
                ui.spacing_mut().item_spacing.y = 4.0;
                position(ui, lab, env.theme, actions);
                evaluation(ui, lab, env.theme);
                search(ui, lab, env.theme, actions);
            });
    });
}

fn position(ui: &mut Ui, lab: &AiLab, theme: &Theme, actions: &mut Vec<ShellAction>) {
    let p = &theme.palette;
    heading(ui, theme, "POSITION");
    ComboBox::from_id_salt("ai-lab-source")
        .width(ui.available_width())
        .selected_text(lab.source().label())
        .show_ui(ui, |ui| {
            for source in lab.sources() {
                let chosen = source == lab.source();
                if ui.selectable_label(chosen, source.label()).clicked() {
                    actions.push(ShellAction::Lab(LabCommand::Load(source)));
                }
            }
        });
    text(ui, theme, FontRole::Caption, p.text_faint, lab.note());
    if let Some(problem) = lab.problem() {
        text(ui, theme, FontRole::Caption, p.danger_text, problem);
    }

    let steps = [
        (
            "Back",
            LabCommand::Back,
            lab.can_go_back(),
            "Show the position before this one",
        ),
        (
            "Forward",
            LabCommand::Forward,
            lab.can_go_forward(),
            "Show the position after this one",
        ),
        (
            "Reset",
            LabCommand::Reset,
            lab.can_reset(),
            "Load this position afresh",
        ),
    ];
    let (row, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), BUTTON_HEIGHT), Sense::hover());
    let width = (row.width() - BUTTON_GAP * 2.0) / 3.0;
    for (i, (label, command, enabled, tooltip)) in steps.into_iter().enumerate() {
        let rect = Rect::from_min_size(
            row.min + vec2(i as f32 * (width + BUTTON_GAP), 0.0),
            vec2(width, BUTTON_HEIGHT),
        );
        if button(
            ui,
            theme,
            rect,
            ("ai-lab-step", i),
            label,
            ButtonStyle::Secondary,
            enabled,
            tooltip,
        ) {
            actions.push(ShellAction::Lab(command));
        }
    }
    text(ui, theme, FontRole::Body, p.text, &turn_line(lab));
}

fn evaluation(ui: &mut Ui, lab: &AiLab, theme: &Theme) {
    let p = &theme.palette;
    heading(ui, theme, "EVALUATION · AS IT STANDS");
    let Some(breakdown) = lab.breakdown() else {
        text(
            ui,
            theme,
            FontRole::Body,
            p.text_dim,
            "A finished game has a result, not a value.",
        );
        return;
    };
    let side = side_name(lab.side_to_move());
    text(
        ui,
        theme,
        FontRole::Caption,
        p.text_faint,
        &format!("Weighted differences. Plus favours {side}."),
    );
    let weights = lab.weights();
    for (name, weight, value) in [
        (
            "Gems",
            format!("{} each", weights.standard_piece),
            breakdown.standard_material,
        ),
        (
            "Amalgam",
            format!("{} each", weights.wildcard_piece),
            breakdown.wildcard_material,
        ),
        (
            "Void",
            format!("{} each", weights.goal_piece),
            breakdown.goal_piece_material,
        ),
        (
            "Portals",
            format!("{} each", weights.exempt_piece),
            breakdown.exempt_material,
        ),
        (
            "Void's way to goal",
            format!("{} a step", weights.goal_progress_per_step),
            breakdown.goal_progress,
        ),
    ] {
        row(ui, theme, name, &weight, &signed(value), p.text_dim);
    }
    let total = i64::from(breakdown.total().get());
    row(ui, theme, "Total", "", &signed(total), p.text);
}

fn search(ui: &mut Ui, lab: &AiLab, theme: &Theme, actions: &mut Vec<ShellAction>) {
    let p = &theme.palette;
    heading(ui, theme, "SEARCH · LOOKING AHEAD");
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Turns ahead")
                .font(theme.font(FontRole::Body))
                .color(p.text_dim),
        );
        for depth in (1..=MAX_DEPTH).filter_map(Depth::new) {
            let chosen = depth == lab.depth();
            if ui
                .selectable_label(chosen, format!(" {} ", depth.get()))
                .clicked()
            {
                actions.push(ShellAction::Lab(LabCommand::SetDepth(depth)));
            }
        }
    });
    text(
        ui,
        theme,
        FontRole::Caption,
        p.text_faint,
        &format!("The computer plays at {COMPUTER_DEPTH}."),
    );
    match lab.status() {
        Status::Over => text(
            ui,
            theme,
            FontRole::Body,
            p.text_dim,
            "The game is over: nothing to search.",
        ),
        Status::Searching => text(ui, theme, FontRole::Body, p.text_dim, "Searching…"),
        Status::Failed(why) => text(ui, theme, FontRole::Body, p.danger_text, why),
        Status::Done(findings) => found(ui, lab, findings, theme),
    }

    let (rect, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), BUTTON_HEIGHT + 4.0),
        Sense::hover(),
    );
    if button(
        ui,
        theme,
        rect,
        "ai-lab-play",
        "Play this action",
        ButtonStyle::Primary,
        lab.can_play_best(),
        "Play it here, to see what the bot would do next",
    ) {
        actions.push(ShellAction::Lab(LabCommand::PlayBest));
    }
}

fn found(ui: &mut Ui, lab: &AiLab, findings: &Findings, theme: &Theme) {
    let p = &theme.palette;
    let score = score_text(findings.score, lab.side_to_move());
    row(ui, theme, "Score", "", &score, p.text);
    row(ui, theme, "Nodes", "", &grouped(findings.nodes), p.text_dim);
    row(ui, theme, "Time", "", &took(findings.elapsed), p.text_dim);
    if findings.depth < lab.depth() {
        let looked = findings.depth.get();
        let s = if looked == 1 { "" } else { "s" };
        let why = if findings.stopped == Stop::Time {
            "looking further would take too long"
        } else {
            "the result is already decided"
        };
        text(
            ui,
            theme,
            FontRole::Caption,
            p.text_faint,
            &format!("Stopped after {looked} turn{s}: {why}."),
        );
    }
    let choice = match &findings.best {
        Some(best) => best.record.as_deref().unwrap_or("End the turn"),
        None => "Nothing it can do.",
    };
    text(ui, theme, FontRole::Caption, p.text_faint, "Chooses");
    text(ui, theme, FontRole::Mono, p.brass_bright, choice);
}

/// A score as words. A heuristic one is for the side to move, like the
/// evaluation above it; a decided one names the winner.
fn score_text(score: Score, mover: Side) -> String {
    let (winner, actions) = match score.kind() {
        ScoreKind::Heuristic(value) => return signed(i64::from(value.get())),
        ScoreKind::Win { in_actions } => (mover, in_actions),
        ScoreKind::Loss { in_actions } => (mover.opposite(), in_actions),
    };
    let s = if actions == 1 { "" } else { "s" };
    format!("{} win in {actions} action{s}", side_name(winner))
}

fn signed(value: i64) -> String {
    if value == 0 {
        "0".to_owned()
    } else {
        format!("{value:+}")
    }
}

/// With thousands separated.
fn grouped(count: u64) -> String {
    let mut digits = count.to_string();
    let mut at = digits.len();
    while at > 3 {
        at -= 3;
        digits.insert(at, ',');
    }
    digits
}

fn took(time: Duration) -> String {
    if time < Duration::from_secs(1) {
        format!("{} ms", time.as_millis())
    } else {
        format!("{:.1} s", time.as_secs_f32())
    }
}

fn heading(ui: &mut Ui, theme: &Theme, title: &str) {
    let p = &theme.palette;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
    spaced_text(
        ui.painter(),
        pos2(rect.min.x, rect.max.y - 12.0),
        Align2::LEFT_CENTER,
        title,
        theme.font(FontRole::Heading),
        p.text_faint,
        1.4,
    );
    divider(
        ui.painter(),
        pos2(rect.min.x, rect.max.y - 2.0),
        pos2(rect.max.x, rect.max.y - 2.0),
        p.border_soft,
    );
}

fn text(ui: &mut Ui, theme: &Theme, role: FontRole, color: Color32, words: &str) {
    ui.label(RichText::new(words).font(theme.font(role)).color(color));
}

/// A name, a note beside it, and a figure against the right edge.
fn row(ui: &mut Ui, theme: &Theme, name: &str, note: &str, figure: &str, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::hover());
    let painter = ui.painter();
    painter.text(
        rect.left_center(),
        Align2::LEFT_CENTER,
        name,
        theme.font(FontRole::Body),
        color,
    );
    painter.text(
        pos2(rect.min.x + rect.width() * 0.48, rect.center().y),
        Align2::LEFT_CENTER,
        note,
        theme.font(FontRole::Caption),
        theme.palette.text_faint,
    );
    painter.text(
        rect.right_center(),
        Align2::RIGHT_CENTER,
        figure,
        theme.font(FontRole::Mono),
        color,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn figures_read_as_a_person_would_write_them() {
        assert_eq!(grouped(7), "7");
        assert_eq!(grouped(1234), "1,234");
        assert_eq!(grouped(1_234_567), "1,234,567");
        assert_eq!(signed(0), "0");
        assert_eq!(signed(30), "+30");
        assert_eq!(signed(-20), "-20");
        assert_eq!(took(Duration::from_millis(35)), "35 ms");
        assert_eq!(took(Duration::from_millis(1540)), "1.5 s");
    }
}
