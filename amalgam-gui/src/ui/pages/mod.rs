//! Pages other than the live game. Each is a thin page: it establishes the
//! layout and its place in navigation, with placeholder content drawn from
//! the spec where the real thing is not built yet, and is replaced page by
//! page as real content lands.

mod classroom;
mod dashboard;
mod lab;
mod profile;
mod replay;
mod settings;
mod skeleton;
mod workshop;

pub use settings::{appearance, keyboard};

use super::chrome::{top_bar, ChromeState};
use super::layout::HubLayout;
use super::widgets::{hit, panel};
use super::{Env, ShellAction};
use crate::icons::{self, Icon};
use crate::lab::AiLab;
use crate::nav::{Navigator, Page};
use crate::replay::Replay;
use crate::theme::FontRole;
use eframe::egui::{pos2, vec2, Align2, Rect, Ui};

struct Header<'a> {
    title: &'a str,
    subtitle: &'a str,
    /// Label of the Back button, on pages that have one (NAV-04).
    back: Option<&'a str>,
}

/// Widest the page body grows, so content stays readable on large windows.
const BODY_MAX_WIDTH: f32 = 1180.0;

/// The page header, centred over a bounded-width column. Returns the body
/// rectangle beneath it.
fn frame(ui: &Ui, rect: Rect, env: &Env, header: &Header, actions: &mut Vec<ShellAction>) -> Rect {
    let painter = ui.painter();
    let p = &env.theme.palette;
    let width = (rect.width() - 48.0).min(BODY_MAX_WIDTH);
    let left = rect.center().x - width / 2.0;
    let top = rect.min.y + 22.0;

    let mut x = left;
    if let Some(label) = header.back {
        let button = Rect::from_min_size(pos2(left, top + 2.0), vec2(88.0, 30.0));
        let response = hit(ui, button, "page-back", true);
        let fill = if response.hovered() {
            p.surface2
        } else {
            p.surface1
        };
        panel(painter, button, fill, p.border_soft, 6.0);
        icons::paint(
            painter,
            Rect::from_center_size(
                pos2(button.min.x + 17.0, button.center().y),
                vec2(16.0, 16.0),
            ),
            Icon::Back,
            p.text_dim,
        );
        painter.text(
            pos2(button.min.x + 34.0, button.center().y),
            Align2::LEFT_CENTER,
            label,
            env.theme.font(FontRole::Body),
            p.text_dim,
        );
        if response.clicked() {
            actions.push(ShellAction::Back);
        }
        x = button.max.x + 20.0;
    }
    painter.text(
        pos2(x, top + 12.0),
        Align2::LEFT_CENTER,
        header.title,
        env.theme.font(FontRole::PageTitle),
        p.text,
    );
    painter.text(
        pos2(x, top + 40.0),
        Align2::LEFT_CENTER,
        header.subtitle,
        env.theme.font(FontRole::Body),
        p.text_faint,
    );
    Rect::from_min_max(
        pos2(left, top + 78.0),
        pos2(left + width, rect.max.y - 24.0),
    )
}

/// Draws every page except the live game (which has its own entry point).
pub fn show(
    ui: &mut Ui,
    page: Page,
    nav: &Navigator,
    lab: &AiLab,
    recorded: &Replay,
    env: &Env,
    state: &mut ChromeState,
) -> Vec<ShellAction> {
    let mut actions = Vec::new();
    if page == Page::Workshop {
        workshop::show(ui, nav, lab, recorded, env, state, &mut actions);
        return actions;
    }
    let layout = HubLayout::compute(ui.max_rect(), &env.theme.metrics);
    top_bar(ui, layout.top_bar, env, page, state, &mut actions);
    match page {
        Page::Dashboard => dashboard::show(ui, layout.content, env, &mut actions),
        Page::Classroom => classroom::show(ui, layout.content, env, &mut actions),
        Page::Profile => profile::show(ui, layout.content, env, &mut actions),
        Page::Settings => settings::show(ui, layout.content, env, &mut actions),
        Page::Game | Page::Workshop => {
            unreachable!("the game and the workshop have their own entry points")
        }
    }
    actions
}
