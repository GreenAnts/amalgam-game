//! The Dashboard (SCR-02): the application's hub and root (NAV-02). Laid out
//! after the web client's dashboard: self-contained action cards with their
//! controls on them, one lobby, and a profile sidebar, with nothing else in
//! the way. Online and account panels are shown in their offline state, never
//! hidden (NAV-15).

use super::{frame, Env, Header};
use crate::theme::{with_alpha, FontRole};
use crate::ui::widgets::{button, divider, hit, muted, panel, spaced_text, ButtonStyle};
use crate::ui::ShellAction;
use eframe::egui::{pos2, vec2, Align2, Painter, Rect, Ui};

const GAP: f32 = 20.0;
const CARD_HEIGHT: f32 = 156.0;
const OFFLINE: &str = "Offline \u{2014} log in to access multiplayer features";
const PLANNED_BOT: &str = "Planned: the computer opponent has not been built yet";

pub fn show(ui: &Ui, rect: Rect, env: &Env, actions: &mut Vec<ShellAction>) {
    let body = frame(
        ui,
        rect,
        env,
        &Header {
            title: "Dashboard",
            subtitle: "Play, learn and build.",
            back: None,
        },
        actions,
    );
    let side_width = (body.width() * 0.28).clamp(240.0, 320.0);
    let main_width = body.width() - side_width - GAP;
    let card_width = (main_width - GAP) / 2.0;
    let origin = body.min;

    vs_computer(
        ui,
        Rect::from_min_size(origin, vec2(card_width, CARD_HEIGHT)),
        env,
    );
    sandbox(
        ui,
        Rect::from_min_size(
            origin + vec2(card_width + GAP, 0.0),
            vec2(card_width, CARD_HEIGHT),
        ),
        env,
        actions,
    );
    lobby(
        ui,
        Rect::from_min_max(
            pos2(origin.x, origin.y + CARD_HEIGHT + 30.0),
            pos2(origin.x + main_width, body.max.y),
        ),
        env,
    );

    let side_x = origin.x + main_width + GAP;
    profile(
        ui,
        Rect::from_min_size(pos2(side_x, origin.y), vec2(side_width, CARD_HEIGHT)),
        env,
    );
    online(
        ui,
        Rect::from_min_size(
            pos2(side_x, origin.y + CARD_HEIGHT + GAP),
            vec2(side_width, 190.0),
        ),
        env,
    );
}

/// Panel with a title and a one-line description; returns the area left for
/// controls.
fn card(painter: &Painter, rect: Rect, env: &Env, title: &str, subtitle: &str, dim: bool) -> Rect {
    let p = &env.theme.palette;
    panel(painter, rect, p.surface1, p.border_soft, 8.0);
    let ink = |c| if dim { muted(c) } else { c };
    painter.text(
        pos2(rect.min.x + 22.0, rect.min.y + 28.0),
        Align2::LEFT_CENTER,
        title,
        env.theme.font(FontRole::Title),
        ink(p.text),
    );
    painter.text(
        pos2(rect.min.x + 22.0, rect.min.y + 54.0),
        Align2::LEFT_CENTER,
        subtitle,
        env.theme.font(FontRole::Body),
        ink(p.text_dim),
    );
    Rect::from_min_max(
        pos2(rect.min.x + 22.0, rect.min.y + 76.0),
        pos2(rect.max.x - 22.0, rect.max.y - 22.0),
    )
}

/// The single-player card: a human against the computer. It stays inert until
/// the bot driver exists (AGENTS.md, "A front end drives a bot"); what a
/// person plays against, its levels and start layouts, is the owner's
/// decision, so nothing here picks a difficulty.
fn vs_computer(ui: &Ui, rect: Rect, env: &Env) {
    let painter = ui.painter();
    let p = &env.theme.palette;
    let controls = card(
        painter,
        rect,
        env,
        "Vs Computer",
        "Play against the engine.",
        true,
    );
    let gap = 10.0;
    let select = Rect::from_min_size(controls.min, vec2((controls.width() - gap) * 0.58, 36.0));
    let response = hit(ui, select, "difficulty", false);
    panel(
        painter,
        select,
        with_alpha(p.surface_deep, 110),
        with_alpha(p.border_soft, 90),
        6.0,
    );
    painter.text(
        pos2(select.min.x + 12.0, select.center().y),
        Align2::LEFT_CENTER,
        "Difficulty",
        env.theme.font(FontRole::Body),
        muted(p.text_faint),
    );
    response.on_hover_text(PLANNED_BOT);
    let start = Rect::from_min_max(
        pos2(select.max.x + gap, controls.min.y),
        pos2(controls.max.x, controls.min.y + 36.0),
    );
    button(
        ui,
        env.theme,
        start,
        "start-vs-computer",
        "Start Game",
        ButtonStyle::Primary,
        false,
        PLANNED_BOT,
    );
    spaced_text(
        painter,
        pos2(rect.max.x - 16.0, rect.min.y + 20.0),
        Align2::RIGHT_CENTER,
        "PLANNED",
        env.theme.font(FontRole::Micro),
        p.text_faint,
        1.0,
    );
}

/// A way into the Sandbox, where two people can share one screen (hotseat)
/// and, later, set positions up freely.
fn sandbox(ui: &Ui, rect: Rect, env: &Env, actions: &mut Vec<ShellAction>) {
    let controls = card(
        ui.painter(),
        rect,
        env,
        "Sandbox",
        "Hotseat play, and a free board.",
        false,
    );
    let open = Rect::from_min_size(controls.min, vec2(controls.width(), 40.0));
    if button(
        ui,
        env.theme,
        open,
        "open-sandbox",
        "Open Sandbox",
        ButtonStyle::Secondary,
        true,
        "Two players on one screen, in the Workshop",
    ) {
        actions.push(ShellAction::OpenSandbox);
    }
}

fn lobby(ui: &Ui, rect: Rect, env: &Env) {
    let painter = ui.painter();
    let p = &env.theme.palette;
    painter.text(
        pos2(rect.min.x, rect.min.y + 14.0),
        Align2::LEFT_CENTER,
        "Casual Lobby",
        env.theme.font(FontRole::Title),
        p.text,
    );
    let create = Rect::from_min_size(pos2(rect.max.x - 150.0, rect.min.y), vec2(150.0, 30.0));
    button(
        ui,
        env.theme,
        create,
        "create-match",
        "+ Create Match",
        ButtonStyle::Secondary,
        false,
        OFFLINE,
    );

    let table = Rect::from_min_max(
        pos2(rect.min.x, rect.min.y + 44.0),
        pos2(rect.max.x, rect.min.y + 44.0 + 190.0),
    );
    panel(painter, table, p.surface1, p.border_soft, 8.0);
    let columns = [
        ("Player", 0.0),
        ("Variant", 0.32),
        ("Time", 0.52),
        ("Side", 0.70),
        ("Action", 0.86),
    ];
    for (label, at) in columns {
        spaced_text(
            painter,
            pos2(
                table.min.x + 20.0 + (table.width() - 40.0) * at,
                table.min.y + 20.0,
            ),
            Align2::LEFT_CENTER,
            &label.to_uppercase(),
            env.theme.font(FontRole::Micro),
            p.text_faint,
            1.0,
        );
    }
    divider(
        painter,
        pos2(table.min.x, table.min.y + 40.0),
        pos2(table.max.x, table.min.y + 40.0),
        p.border_soft,
    );
    painter.text(
        table.center() + vec2(0.0, 18.0),
        Align2::CENTER_CENTER,
        OFFLINE,
        env.theme.font(FontRole::Body),
        muted(p.text),
    );
    painter.text(
        table.center() + vec2(0.0, 42.0),
        Align2::CENTER_CENTER,
        "Open games will be listed here.",
        env.theme.font(FontRole::Caption),
        p.text_faint,
    );
}

/// Placeholder figures: no accounts or stored results exist yet (DEC-172).
fn profile(ui: &Ui, rect: Rect, env: &Env) {
    let painter = ui.painter();
    let p = &env.theme.palette;
    panel(painter, rect, p.surface1, p.border_soft, 8.0);
    painter.text(
        pos2(rect.min.x + 20.0, rect.min.y + 28.0),
        Align2::LEFT_CENTER,
        "Your Profile",
        env.theme.font(FontRole::Title),
        p.text,
    );
    let box_width = (rect.width() - 40.0 - 12.0) / 2.0;
    for (i, label) in ["Rating", "Games"].into_iter().enumerate() {
        let cell = Rect::from_min_size(
            pos2(
                rect.min.x + 20.0 + i as f32 * (box_width + 12.0),
                rect.min.y + 56.0,
            ),
            vec2(box_width, 76.0),
        );
        panel(painter, cell, p.surface_deep, p.border_soft, 6.0);
        painter.text(
            cell.center() + vec2(0.0, -16.0),
            Align2::CENTER_CENTER,
            label,
            env.theme.font(FontRole::Caption),
            p.text_faint,
        );
        painter.text(
            cell.center() + vec2(0.0, 12.0),
            Align2::CENTER_CENTER,
            "\u{2014}",
            env.theme.font(FontRole::Title),
            muted(p.text),
        );
    }
}

fn online(ui: &Ui, rect: Rect, env: &Env) {
    let painter = ui.painter();
    let p = &env.theme.palette;
    panel(painter, rect, p.surface1, p.border_soft, 8.0);
    painter.text(
        pos2(rect.min.x + 20.0, rect.min.y + 28.0),
        Align2::LEFT_CENTER,
        "Players Online",
        env.theme.font(FontRole::Title),
        p.text,
    );
    painter.text(
        rect.center() + vec2(0.0, 14.0),
        Align2::CENTER_CENTER,
        "Offline",
        env.theme.font(FontRole::Body),
        muted(p.text),
    );
    painter.text(
        rect.center() + vec2(0.0, 36.0),
        Align2::CENTER_CENTER,
        "Log in to see who is playing.",
        env.theme.font(FontRole::Caption),
        p.text_faint,
    );
}
