//! The Workshop (SCR-07). It keeps the live game's composition (a left rail,
//! the board stage and a sidebar of tabs) and the *shared* board renderer;
//! each Workbench only swaps the tools around the board (WRK-01, WRK-10,
//! WRK-13). The shell owns Workbench selection and nothing else (WRK-01):
//! every Workbench owns its own interaction state. AI Lab (`lab.rs`) and Replay
//! (`replay.rs`) have tools of their own; the others are placeholders around an
//! empty board.

use super::{lab, replay, Env};
use crate::board::{BoardPainter, BoardTransform};
use crate::icons::{self, Icon};
use crate::lab::AiLab;
use crate::nav::{Navigator, Workbench};
use crate::replay::Replay;
use crate::theme::{with_alpha, FontRole, Theme};
use crate::ui::chrome::{board_rail, ChromeState};
use crate::ui::layout::GameLayout;
use crate::ui::widgets::{button, divider, hit, panel, spaced_text, ButtonStyle};
use crate::ui::ShellAction;
use eframe::egui::{pos2, vec2, Align2, Painter, Pos2, Rect, Stroke, Ui};

const TABS_HEIGHT: f32 = 40.0;
const BOTTOM_STRIP: f32 = 64.0;

/// Placeholder descriptions, from the spec's Workshop sheet (WRK-02..07).
struct WorkbenchInfo {
    purpose: &'static str,
    tools: &'static str,
    configurations: &'static str,
    cli: &'static str,
}

fn info(workbench: Workbench) -> WorkbenchInfo {
    match workbench {
        Workbench::Sandbox => WorkbenchInfo {
            purpose: "Free tabletop position editor; optionally toggle into Standard hotseat play for short test sequences.",
            tools: "Move, place and remove. In hotseat, the live game's tools.",
            configurations: "Scenario, history and terminal options appropriate to the Sandbox.",
            cli: "~/Sandbox",
        },
        Workbench::Replay => WorkbenchInfo {
            purpose: "Inspect recorded games, AI matches and, later, training matches.",
            tools: "Step back and forward, play and pause, jump, inspect the current position.",
            configurations: "Replay source, history and notation, playback controls, open the current state elsewhere.",
            cli: "~/Replay",
        },
        Workbench::Scenario => WorkbenchInfo {
            purpose: "Create, load and save scenario assets in the existing scenario format.",
            tools: "Load, edit and display a scenario position.",
            configurations: "Scenario list, save and load, metadata.",
            cli: "~/Scenario",
        },
        Workbench::Opening => WorkbenchInfo {
            purpose: "Create and edit ordered opening setup sequences.",
            tools: "Setup placement presentation while creating an opening.",
            configurations: "Opening list; create, edit, save and validate.",
            cli: "~/Opening",
        },
        Workbench::Terminal => WorkbenchInfo {
            purpose: "Expose the CLI's tools in the context of the active workbench.",
            tools: "Optional board-area tools stay workbench-specific.",
            configurations: "Terminal input and output; command help filtered by the active workbench.",
            cli: "Contextual (~/Sandbox, ~/Replay, ...)",
        },
        Workbench::AiLab => WorkbenchInfo {
            purpose: "Review and visualize simulations and bot matches; future simulation controls.",
            tools: "Run and inspect a selected simulation; visualize the current position.",
            configurations: "AI policy selection, result overview, deterministic seed access, replay and outlier selection.",
            cli: "~/AI",
        },
    }
}

pub fn show(
    ui: &mut Ui,
    nav: &Navigator,
    ai_lab: &AiLab,
    recorded: &Replay,
    env: &Env,
    state: &mut ChromeState,
    actions: &mut Vec<ShellAction>,
) {
    let layout = GameLayout::compute(ui.max_rect(), &env.theme.metrics, env.rail_panel_width);

    // The shared board renderer, through the same single transform the live
    // game uses (so rotation, hit-testing and overlays will carry over).
    let xf = BoardTransform::new(layout.board, env.view.board_rotation);
    let board = BoardPainter::new(ui.painter(), xf, env.theme, env.assets);
    board.base();
    let workbench = nav.workbench();
    match workbench {
        Workbench::AiLab => {
            lab::board(&board, ai_lab);
            let line = lab::turn_line(ai_lab);
            corner_caption(ui.painter(), &layout, "AI Lab", &line, env.theme);
        }
        Workbench::Replay => {
            replay::board(&board, recorded, ui.input(|i| i.time));
            let line = replay::turn_line(recorded);
            corner_caption(ui.painter(), &layout, "Replay", &line, env.theme);
        }
        _ => stage_caption(ui.painter(), &layout, workbench, env.theme),
    }

    board_rail(ui, &layout, env, state, actions);
    ribbon(ui, layout.right_rail, nav, env.theme, actions);
    let rail = layout.right_rail;
    let body = Rect::from_min_max(
        pos2(rail.min.x + 16.0, rail.min.y + TABS_HEIGHT + 4.0),
        pos2(rail.max.x - 6.0, rail.max.y - BOTTOM_STRIP - 4.0),
    );
    match workbench {
        Workbench::AiLab => lab::tools(ui, body, ai_lab, env, actions),
        Workbench::Replay => replay::tools(ui, body, recorded, env, actions),
        _ => {}
    }
}

/// A workbench's name and where its position stands, in the corner the board's
/// circle leaves free.
fn corner_caption(painter: &Painter, layout: &GameLayout, title: &str, line: &str, theme: &Theme) {
    let p = &theme.palette;
    let line = painter.layout_no_wrap(line.to_owned(), theme.font(FontRole::Caption), p.text_dim);
    let width = (line.size().x + 24.0).max(220.0);
    let rect = Rect::from_min_size(layout.opponent.min, vec2(width, 46.0));
    panel(painter, rect, with_alpha(p.rail, 240), p.border_soft, 8.0);
    painter.text(
        rect.min + vec2(12.0, 15.0),
        Align2::LEFT_CENTER,
        title,
        theme.font(FontRole::Title),
        p.text,
    );
    let at = pos2(rect.min.x + 12.0, rect.min.y + 33.0 - line.size().y / 2.0);
    painter.galley(at, line, p.text_dim);
}

fn stage_caption(painter: &Painter, layout: &GameLayout, workbench: Workbench, theme: &Theme) {
    let p = &theme.palette;
    let rect = Rect::from_center_size(
        pos2(
            layout.board.center().x,
            layout.board.min.y + layout.board.height() * 0.07,
        ),
        vec2(300.0, 46.0),
    );
    panel(painter, rect, with_alpha(p.rail, 240), p.border_soft, 8.0);
    painter.text(
        rect.center() + vec2(0.0, -8.0),
        Align2::CENTER_CENTER,
        format!("{} workbench", workbench.label()),
        theme.font(FontRole::Title),
        p.text,
    );
    painter.text(
        rect.center() + vec2(0.0, 12.0),
        Align2::CENTER_CENTER,
        "Placeholder: tools arrive per workbench",
        theme.font(FontRole::Caption),
        p.text_faint,
    );
}

fn ribbon(ui: &Ui, rect: Rect, nav: &Navigator, theme: &Theme, actions: &mut Vec<ShellAction>) {
    let painter = ui.painter();
    let p = &theme.palette;
    panel(painter, rect, p.rail, p.border, theme.metrics.panel_radius);

    // Workbench ribbon tabs (WRK-01); Ctrl+n selects the nth (KEY-12).
    let tabs = Workbench::ALL;
    let width = rect.width() / tabs.len() as f32;
    for (i, workbench) in tabs.iter().enumerate() {
        let tab = Rect::from_min_size(
            rect.min + vec2(i as f32 * width, 0.0),
            vec2(width, TABS_HEIGHT),
        );
        let response = hit(ui, tab, ("workbench", i), true);
        let active = *workbench == nav.workbench();
        let ink = if active || response.hovered() {
            p.text
        } else {
            p.text_dim
        };
        painter.text(
            tab.center(),
            Align2::CENTER_CENTER,
            workbench.label(),
            theme.font(FontRole::Caption),
            ink,
        );
        if active {
            painter.line_segment(
                [
                    pos2(tab.min.x + 6.0, tab.max.y),
                    pos2(tab.max.x - 6.0, tab.max.y),
                ],
                Stroke::new(2.0_f32, p.brass),
            );
        }
        if response.clicked() {
            actions.push(ShellAction::SelectWorkbench(*workbench));
        }
    }
    divider(
        painter,
        pos2(rect.min.x, rect.min.y + TABS_HEIGHT),
        pos2(rect.max.x, rect.min.y + TABS_HEIGHT),
        p.border_soft,
    );

    // AI Lab and Replay draw their own tools here; the rest say what is to come.
    if !matches!(nav.workbench(), Workbench::AiLab | Workbench::Replay) {
        let details = info(nav.workbench());
        let (x, width) = (rect.min.x + 16.0, rect.width() - 32.0);
        let mut y = rect.min.y + TABS_HEIGHT + 18.0;
        for (heading, text, mono) in [
            ("PURPOSE", details.purpose, false),
            ("TOOLS", details.tools, false),
            ("CONFIGURATIONS", details.configurations, false),
            ("CLI CONTEXT", details.cli, true),
        ] {
            y = section(painter, theme, pos2(x, y), width, heading, text, mono);
        }
    }

    // Hotseat is a Sandbox mode (SAN-12): the one control that is not a tab.
    if nav.workbench() == Workbench::Sandbox {
        let start = Rect::from_min_size(
            pos2(rect.min.x + 16.0, rect.max.y - BOTTOM_STRIP - 52.0),
            vec2(rect.width() - 32.0, 36.0),
        );
        if button(
            ui,
            theme,
            start,
            "start-hotseat",
            "Start hotseat game",
            ButtonStyle::Primary,
            true,
            "Two players, one screen, on this board",
        ) {
            actions.push(ShellAction::StartHotseat);
        }
    }
    bottom_strip(ui, rect, theme, actions);
}

fn section(
    painter: &Painter,
    theme: &Theme,
    origin: Pos2,
    width: f32,
    heading: &str,
    text: &str,
    mono: bool,
) -> f32 {
    let p = &theme.palette;
    spaced_text(
        painter,
        origin + vec2(0.0, 6.0),
        Align2::LEFT_CENTER,
        heading,
        theme.font(FontRole::Heading),
        p.text_faint,
        1.4,
    );
    let font = theme.font(if mono { FontRole::Mono } else { FontRole::Body });
    let galley = painter.layout(text.to_owned(), font, p.text_dim, width);
    let height = galley.size().y;
    painter.galley(origin + vec2(0.0, 20.0), galley, p.text_dim);
    origin.y + 20.0 + height + 18.0
}

/// Exit (NAV-14) lives at the foot of the sidebar.
fn bottom_strip(ui: &Ui, rect: Rect, theme: &Theme, actions: &mut Vec<ShellAction>) {
    let painter = ui.painter();
    let p = &theme.palette;
    let strip = Rect::from_min_max(pos2(rect.min.x, rect.max.y - BOTTOM_STRIP), rect.max);
    divider(painter, strip.left_top(), strip.right_top(), p.border_soft);

    let exit = Rect::from_min_size(
        pos2(strip.min.x + 16.0, strip.min.y + 16.0),
        vec2(strip.width() - 32.0, 32.0),
    );
    let response = hit(ui, exit, "exit-workshop", true);
    panel(
        painter,
        exit,
        if response.hovered() {
            p.surface2
        } else {
            p.surface1
        },
        p.border_soft,
        6.0,
    );
    icons::paint(
        painter,
        Rect::from_center_size(pos2(exit.min.x + 22.0, exit.center().y), vec2(16.0, 16.0)),
        Icon::Back,
        p.text_dim,
    );
    painter.text(
        pos2(exit.min.x + 42.0, exit.center().y),
        Align2::LEFT_CENTER,
        "Exit Workshop",
        theme.font(FontRole::Body),
        p.text,
    );
    if response.clicked() {
        actions.push(ShellAction::Back);
    }
}
