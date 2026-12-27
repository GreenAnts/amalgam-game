//! Settings (SCR-03). The same pieces serve the full page and the board
//! pages' side panel (NAV-16), so the two cannot drift apart.

use super::{frame, Env, Header};
use crate::theme::{with_alpha, ColorMode, FontRole, ThemeId};
use crate::ui::widgets::{button, divider, hit, muted, panel, spaced_text, ButtonStyle};
use crate::ui::ShellAction;
use eframe::egui::{pos2, vec2, Align2, Pos2, Rect, Stroke, Ui};

const ROW_HEIGHT: f32 = 23.0;
const COLUMN_GAP: f32 = 40.0;
const BINDING_WIDTH: f32 = 104.0;

pub fn show(ui: &Ui, rect: Rect, env: &Env, actions: &mut Vec<ShellAction>) {
    let body = frame(
        ui,
        rect,
        env,
        &Header {
            title: "Settings",
            subtitle: "Appearance, shortcuts and preferences.",
            back: Some("Back"),
        },
        actions,
    );
    let width = (body.width() - COLUMN_GAP) / 2.0;
    let left = Rect::from_min_size(body.min, vec2(width, body.height()));
    let right = Rect::from_min_size(
        pos2(body.min.x + width + COLUMN_GAP, body.min.y),
        vec2(width, body.height()),
    );
    let below_appearance = appearance(ui, left, env, actions);
    preferences(
        ui,
        Rect::from_min_max(pos2(left.min.x, below_appearance + 26.0), left.max),
        env,
    );
    notices(
        ui,
        Rect::from_min_max(pos2(left.min.x, below_appearance + 26.0 + 150.0), left.max),
        env,
    );
    section_heading(ui, right.min, right.width(), "KEYBOARD SHORTCUTS", env);
    keyboard(
        ui,
        Rect::from_min_max(right.min + vec2(0.0, 34.0), right.max),
        env,
        actions,
    );
}

fn section_heading(ui: &Ui, origin: Pos2, width: f32, text: &str, env: &Env) {
    let p = &env.theme.palette;
    spaced_text(
        ui.painter(),
        origin + vec2(0.0, 8.0),
        Align2::LEFT_CENTER,
        text,
        env.theme.font(FontRole::Heading),
        p.text_faint,
        1.6,
    );
    divider(
        ui.painter(),
        origin + vec2(0.0, 22.0),
        origin + vec2(width, 22.0),
        p.border_soft,
    );
}

/// Theme and colour mode are separate choices (DEC-170): the theme picks the
/// look, the mode picks dark or light within it. Returns the y it ended at.
pub fn appearance(ui: &Ui, rect: Rect, env: &Env, actions: &mut Vec<ShellAction>) -> f32 {
    let painter = ui.painter();
    let (theme, p) = (env.theme, &env.theme.palette);
    section_heading(ui, rect.min, rect.width(), "APPEARANCE", env);

    let mut y = rect.min.y + 40.0;
    painter.text(
        pos2(rect.min.x, y + 10.0),
        Align2::LEFT_CENTER,
        "Theme",
        theme.font(FontRole::Body),
        p.text_dim,
    );
    y += 28.0;
    for (i, (label, selectable)) in [(ThemeId::Default.label(), true), ("Coming soon", false)]
        .into_iter()
        .enumerate()
    {
        let row = Rect::from_min_size(pos2(rect.min.x, y), vec2(rect.width(), 26.0));
        let selected = selectable && theme.id == ThemeId::Default;
        let response = hit(ui, row, ("theme-row", i), selectable);
        if selectable && response.hovered() {
            panel(painter, row, p.surface2, p.border_soft, 5.0);
        }
        let centre = pos2(row.min.x + 14.0, row.center().y);
        let ring = if selectable {
            p.text_dim
        } else {
            muted(p.text_faint)
        };
        painter.circle_stroke(centre, 6.0, Stroke::new(1.3_f32, ring));
        if selected {
            painter.circle_filled(centre, 3.2, p.brass_bright);
        }
        painter.text(
            pos2(row.min.x + 32.0, row.center().y),
            Align2::LEFT_CENTER,
            label,
            theme.font(FontRole::Body),
            if selectable {
                p.text
            } else {
                muted(p.text_faint)
            },
        );
        let clicked = selectable && response.clicked();
        if !selectable {
            response.on_hover_text("Another theme is planned");
        }
        if clicked {
            actions.push(ShellAction::SelectTheme(ThemeId::Default));
        }
        y += 28.0;
    }

    y += 12.0;
    painter.text(
        pos2(rect.min.x, y + 10.0),
        Align2::LEFT_CENTER,
        "Color mode",
        theme.font(FontRole::Body),
        p.text_dim,
    );
    y += 28.0;
    for (i, (label, mode)) in [("Dark", ColorMode::Dark), ("Light", ColorMode::Light)]
        .into_iter()
        .enumerate()
    {
        let segment = Rect::from_min_size(pos2(rect.min.x + i as f32 * 98.0, y), vec2(92.0, 30.0));
        let selected = theme.mode == mode;
        let response = hit(ui, segment, ("mode", i), true);
        let fill = if selected {
            with_alpha(p.brass, 60)
        } else if response.hovered() {
            p.surface2
        } else {
            p.surface1
        };
        panel(
            painter,
            segment,
            fill,
            if selected { p.brass } else { p.border_soft },
            6.0,
        );
        painter.text(
            segment.center(),
            Align2::CENTER_CENTER,
            label,
            theme.font(FontRole::Body),
            if selected { p.text } else { p.text_dim },
        );
        if response.clicked() {
            actions.push(ShellAction::SetColorMode(mode));
        }
    }
    y + 30.0
}

fn preferences(ui: &Ui, rect: Rect, env: &Env) {
    let painter = ui.painter();
    let (theme, p) = (env.theme, &env.theme.palette);
    section_heading(ui, rect.min, rect.width(), "PREFERENCES", env);
    for (i, name) in ["Gameplay", "Audio", "Display", "Accessibility"]
        .into_iter()
        .enumerate()
    {
        let y = rect.min.y + 40.0 + i as f32 * 24.0;
        painter.text(
            pos2(rect.min.x + 2.0, y),
            Align2::LEFT_CENTER,
            name,
            theme.font(FontRole::Body),
            muted(p.text_dim),
        );
        spaced_text(
            painter,
            pos2(rect.max.x - 2.0, y),
            Align2::RIGHT_CENTER,
            "PLANNED",
            theme.font(FontRole::Micro),
            p.text_faint,
            1.0,
        );
    }
}

/// Anything wrong with the user's settings files, so a bad file is never
/// silently ignored.
fn notices(ui: &Ui, rect: Rect, env: &Env) {
    if env.notices.is_empty() {
        return;
    }
    let (theme, painter) = (env.theme, ui.painter());
    section_heading(ui, rect.min, rect.width(), "NOTICES", env);
    let mut y = rect.min.y + 34.0;
    for note in env.notices {
        let galley = painter.layout(
            note.clone(),
            theme.font(FontRole::Caption),
            theme.palette.danger_text,
            rect.width(),
        );
        let height = galley.size().y;
        painter.galley(pos2(rect.min.x, y), galley, theme.palette.danger_text);
        y += height + 6.0;
    }
}

/// The shortcut list with rebinding: click a shortcut, then press its new key
/// (Esc cancels). A key another action already uses is refused with a message
/// (KEY-15). Returns the y it ended at.
pub fn keyboard(ui: &Ui, rect: Rect, env: &Env, actions: &mut Vec<ShellAction>) -> f32 {
    let painter = ui.painter();
    let (theme, p) = (env.theme, &env.theme.palette);

    let hint = painter.layout(
        "Click a shortcut, then press its new key. Esc cancels.".to_owned(),
        theme.font(FontRole::Caption),
        p.text_faint,
        rect.width(),
    );
    let mut y = rect.min.y + hint.size().y + 10.0;
    painter.galley(rect.min + vec2(0.0, 2.0), hint, p.text_faint);

    for (i, (action, binding)) in env.keys.entries().iter().enumerate() {
        let row = Rect::from_min_size(pos2(rect.min.x, y), vec2(rect.width(), ROW_HEIGHT));
        let capturing = env.rebind.capturing == Some(*action);
        painter.text(
            pos2(row.min.x + 2.0, row.center().y),
            Align2::LEFT_CENTER,
            action.describe(),
            theme.font(FontRole::Caption),
            p.text_dim,
        );
        let key_box = Rect::from_min_size(
            pos2(row.max.x - BINDING_WIDTH, row.min.y + 1.0),
            vec2(BINDING_WIDTH, ROW_HEIGHT - 2.0),
        );
        let response = hit(ui, key_box, ("rebind", i), true);
        let (fill, border) = if capturing {
            (with_alpha(p.brass, 70), p.brass)
        } else if response.hovered() {
            (p.surface2, p.brass_soft)
        } else {
            (p.surface_deep, p.border_soft)
        };
        panel(painter, key_box, fill, border, 4.0);
        let (text, font, ink) = if capturing {
            (
                "Press a key\u{2026}".to_owned(),
                theme.font(FontRole::Caption),
                p.text,
            )
        } else {
            (binding.label(), theme.font(FontRole::Mono), p.brass_bright)
        };
        painter.text(key_box.center(), Align2::CENTER_CENTER, text, font, ink);
        if response.clicked() {
            actions.push(if capturing {
                ShellAction::CancelRebind
            } else {
                ShellAction::BeginRebind(*action)
            });
        }
        y += ROW_HEIGHT;
    }

    y += 6.0;
    if let Some((text, is_error)) = &env.rebind.message {
        let ink = if *is_error {
            p.danger_text
        } else {
            p.text_faint
        };
        let galley = painter.layout(
            text.clone(),
            theme.font(FontRole::Caption),
            ink,
            rect.width(),
        );
        let height = galley.size().y;
        painter.galley(pos2(rect.min.x, y), galley, ink);
        y += height + 8.0;
    }
    let reset = Rect::from_min_size(pos2(rect.min.x, y), vec2(150.0, 28.0));
    if button(
        ui,
        theme,
        reset,
        "reset-keys",
        "Reset to defaults",
        ButtonStyle::Secondary,
        true,
        "",
    ) {
        actions.push(ShellAction::ResetKeyBindings);
    }
    reset.max.y
}
