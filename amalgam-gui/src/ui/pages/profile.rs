//! The Profile (SCR-05): identity, statistics and saved assets.

use super::skeleton::{card_grid, Availability, Card};
use super::{frame, Env, Header};
use crate::icons::Icon;
use crate::nav::Page;
use crate::ui::ShellAction;
use eframe::egui::{Rect, Ui};

const CARDS: [Card; 5] = [
    Card {
        icon: Icon::Person,
        title: "Identity",
        body: "Display name and avatar. Optional: play offline without one.",
        availability: Availability::Planned,
        target: None,
        primary: false,
    },
    Card {
        icon: Icon::History,
        title: "Statistics",
        body: "Results and ability usage across your games.",
        availability: Availability::Planned,
        target: None,
        primary: false,
    },
    Card {
        icon: Icon::Dashboard,
        title: "Saved openings",
        body: "Reusable setup sequences from the Opening workbench.",
        availability: Availability::Planned,
        target: None,
        primary: false,
    },
    Card {
        icon: Icon::Dashboard,
        title: "Saved scenarios",
        body: "Positions saved from the Scenario workbench.",
        availability: Availability::Planned,
        target: None,
        primary: false,
    },
    Card {
        icon: Icon::Workshop,
        title: "Workshop",
        body: "Create and edit openings and scenarios.",
        availability: Availability::Ready,
        target: Some(Page::Workshop),
        primary: false,
    },
];

pub fn show(ui: &Ui, rect: Rect, env: &Env, actions: &mut Vec<ShellAction>) {
    let body = frame(
        ui,
        rect,
        env,
        &Header {
            title: "Profile",
            subtitle: "You, your results and your saved work.",
            back: None,
        },
        actions,
    );
    card_grid(ui, body, env.theme, &CARDS, actions);
}
