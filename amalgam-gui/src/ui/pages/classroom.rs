//! The Classroom (SCR-04): rules, tutorials and guided practice.

use super::skeleton::{card_grid, Availability, Card};
use super::{frame, Env, Header};
use crate::icons::Icon;
use crate::nav::Page;
use crate::ui::ShellAction;
use eframe::egui::{Rect, Ui};

const CARDS: [Card; 4] = [
    Card {
        icon: Icon::Book,
        title: "Rules",
        body: "The shared rules reference: a full page here, a drawer during play.",
        availability: Availability::Planned,
        target: None,
        primary: false,
    },
    Card {
        icon: Icon::Play,
        title: "Tutorials",
        body: "Step-by-step lessons that teach movement and abilities.",
        availability: Availability::Planned,
        target: None,
        primary: false,
    },
    Card {
        icon: Icon::Dashboard,
        title: "Guided scenarios",
        body: "Hand-picked positions to practice a single idea.",
        availability: Availability::Planned,
        target: None,
        primary: false,
    },
    Card {
        icon: Icon::Workshop,
        title: "Workshop",
        body: "Build your own positions on the shared board.",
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
            title: "Classroom",
            subtitle: "Learn the rules and practice.",
            back: None,
        },
        actions,
    );
    card_grid(ui, body, env.theme, &CARDS, actions);
}
