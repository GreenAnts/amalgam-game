//! Chrome shared across pages. Board pages (the game and the Workshop) get a
//! narrow icon strip on the left whose Settings and Shortcuts buttons open a
//! collapsible panel in place (click the same button again to close it);
//! hub pages get a top bar instead, so content has the full width.

use super::layout::GameLayout;
use super::pages::{appearance, keyboard};
use super::widgets::{divider, hit, icon_button, muted, panel, spaced_text, strip_button};
use super::{Env, ShellAction};
use crate::icons::Icon;
use crate::nav::Page;
use crate::theme::{with_alpha, ColorMode, FontRole, ThemeId};
use eframe::egui::{self, pos2, vec2, Align2, Id, Order, Pos2, Rect, RichText, Ui};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RailPanel {
    Settings,
    Shortcuts,
}

impl RailPanel {
    fn title(self) -> &'static str {
        match self {
            RailPanel::Settings => "SETTINGS",
            RailPanel::Shortcuts => "KEYBOARD SHORTCUTS",
        }
    }
}

#[derive(Debug, Default)]
pub struct ChromeState {
    pub panel: Option<RailPanel>,
    pub theme_menu_open: bool,
    pub openings_menu_open: bool,
}

impl ChromeState {
    /// Pressing a panel's button again closes it; pressing the other one
    /// switches to it.
    pub fn toggle(&mut self, panel: RailPanel) {
        self.panel = if self.panel == Some(panel) {
            None
        } else {
            Some(panel)
        };
    }
}

const BUTTON: f32 = 36.0;

/// The left rail of a board page: the icon strip and, when open, its panel.
pub fn board_rail(
    ui: &Ui,
    layout: &GameLayout,
    env: &Env,
    state: &mut ChromeState,
    actions: &mut Vec<ShellAction>,
) {
    let (theme, painter) = (env.theme, ui.painter());
    let p = &theme.palette;
    panel(
        painter,
        layout.rail(),
        p.rail,
        p.border,
        theme.metrics.panel_radius,
    );
    let strip = layout.strip;
    let cx = strip.center().x;

    // The brand mark is Home (NAV-02).
    let home = Rect::from_center_size(pos2(cx, strip.min.y + 32.0), vec2(BUTTON, BUTTON));
    let response = hit(ui, home, "home", true);
    let fill = if response.hovered() {
        p.surface2
    } else {
        p.surface_deep
    };
    panel(painter, home, fill, p.brass_soft, 8.0);
    painter.text(
        home.center(),
        Align2::CENTER_CENTER,
        "A",
        theme.font(FontRole::Brand),
        p.brass_bright,
    );
    let clicked = response.clicked();
    response.on_hover_text("Home (Dashboard)");
    if clicked {
        actions.push(ShellAction::Go(Page::Dashboard));
    }
    divider(
        painter,
        pos2(strip.min.x + 10.0, strip.min.y + 62.0),
        pos2(strip.max.x - 10.0, strip.min.y + 62.0),
        p.border_soft,
    );

    let utilities = [
        (Icon::Gear, Some(RailPanel::Settings), "Settings"),
        (
            Icon::Keyboard,
            Some(RailPanel::Shortcuts),
            "Keyboard shortcuts",
        ),
        // Visible but unavailable: the rules reference is not built yet.
        (Icon::Book, None, "Rules (coming soon)"),
    ];
    for (i, (icon, target, tip)) in utilities.into_iter().enumerate() {
        let rect = Rect::from_center_size(
            pos2(cx, strip.min.y + 90.0 + i as f32 * 44.0),
            vec2(BUTTON, BUTTON),
        );
        let active = target.is_some() && state.panel == target;
        if strip_button(
            ui,
            theme,
            rect,
            ("strip", i),
            icon,
            active,
            target.is_some(),
            tip,
        ) {
            if let Some(panel_kind) = target {
                actions.push(ShellAction::TogglePanel(panel_kind));
            }
        }
    }

    // Light/dark is a mode toggle, independent of which theme is chosen.
    let caret = Rect::from_center_size(pos2(cx, strip.max.y - 24.0), vec2(BUTTON, 24.0));
    let mode = Rect::from_center_size(pos2(cx, strip.max.y - 62.0), vec2(BUTTON, BUTTON));
    let (icon, tip) = mode_icon(env);
    if strip_button(ui, theme, mode, "mode", icon, false, true, tip) {
        actions.push(ShellAction::ToggleColorMode);
    }
    if strip_button(
        ui,
        theme,
        caret,
        "theme-menu",
        Icon::ChevronDown,
        state.theme_menu_open,
        true,
        "Choose theme",
    ) {
        state.theme_menu_open = !state.theme_menu_open;
    }
    theme_menu(
        ui,
        env,
        pos2(strip.max.x + 6.0, caret.center().y),
        Align2::LEFT_BOTTOM,
        caret,
        state,
        actions,
    );

    // Content appears once the panel is fully open (it grows smoothly).
    let panel_rect = layout.panel;
    if panel_rect.width() >= theme.metrics.rail_panel - 1.0 {
        if let Some(kind) = state.panel {
            panel_view(ui, panel_rect, kind, env, actions);
        }
    }
}

fn mode_icon(env: &Env) -> (Icon, &'static str) {
    match env.theme.mode {
        ColorMode::Dark => (Icon::Sun, "Switch to light mode"),
        ColorMode::Light => (Icon::Moon, "Switch to dark mode"),
    }
}

fn panel_view(ui: &Ui, rect: Rect, kind: RailPanel, env: &Env, actions: &mut Vec<ShellAction>) {
    let (theme, painter) = (env.theme, ui.painter());
    let p = &theme.palette;
    divider(painter, rect.left_top(), rect.left_bottom(), p.border_soft);
    spaced_text(
        painter,
        pos2(rect.min.x + 16.0, rect.min.y + 22.0),
        Align2::LEFT_CENTER,
        kind.title(),
        theme.font(FontRole::Heading),
        p.text_faint,
        1.6,
    );
    let close =
        Rect::from_center_size(pos2(rect.max.x - 22.0, rect.min.y + 22.0), vec2(26.0, 26.0));
    if icon_button(ui, theme, close, "panel-close", Icon::Close, true, "Close") {
        actions.push(ShellAction::TogglePanel(kind));
    }
    divider(
        painter,
        pos2(rect.min.x, rect.min.y + 44.0),
        pos2(rect.max.x, rect.min.y + 44.0),
        p.border_soft,
    );
    let body = Rect::from_min_max(
        pos2(rect.min.x + 16.0, rect.min.y + 58.0),
        pos2(rect.max.x - 16.0, rect.max.y - 14.0),
    );
    match kind {
        RailPanel::Settings => {
            appearance(ui, body, env, actions);
        }
        RailPanel::Shortcuts => {
            keyboard(ui, body, env, actions);
        }
    }
}

/// The hub pages' top bar: brand (Home), page tabs, and the utilities.
pub fn top_bar(
    ui: &Ui,
    rect: Rect,
    env: &Env,
    current: Page,
    state: &mut ChromeState,
    actions: &mut Vec<ShellAction>,
) {
    let (theme, painter) = (env.theme, ui.painter());
    let p = &theme.palette;
    panel(painter, rect, p.rail, p.border, theme.metrics.panel_radius);
    let cy = rect.center().y;

    let home = Rect::from_min_size(rect.min + vec2(8.0, 7.0), vec2(168.0, rect.height() - 14.0));
    let response = hit(ui, home, "home", true);
    if response.hovered() {
        panel(
            painter,
            home,
            with_alpha(p.surface2, 170),
            p.border_soft,
            6.0,
        );
    }
    let mark = Rect::from_center_size(pos2(home.min.x + 24.0, cy), vec2(32.0, 32.0));
    panel(painter, mark, p.surface_deep, p.brass_soft, 6.0);
    painter.text(
        mark.center(),
        Align2::CENTER_CENTER,
        "A",
        theme.font(FontRole::Brand),
        p.brass_bright,
    );
    spaced_text(
        painter,
        pos2(mark.max.x + 12.0, cy),
        Align2::LEFT_CENTER,
        "AMALGAM",
        theme.font(FontRole::Brand),
        p.text,
        2.0,
    );
    let clicked = response.clicked();
    response.on_hover_text("Home (Dashboard)");
    if clicked {
        actions.push(ShellAction::Go(Page::Dashboard));
    }

    let mut x = home.max.x + 24.0;
    for (i, page) in Page::TABS.into_iter().enumerate() {
        let active = page == current;
        let font = theme.font(FontRole::Body);
        let width = painter
            .layout_no_wrap(page.label().to_owned(), font.clone(), p.text)
            .size()
            .x
            + 28.0;
        let tab = Rect::from_min_size(pos2(x, rect.min.y), vec2(width, rect.height()));
        let response = hit(ui, tab, ("tab", i), true);
        let ink = if active || response.hovered() {
            p.text
        } else {
            p.text_dim
        };
        painter.text(tab.center(), Align2::CENTER_CENTER, page.label(), font, ink);
        if active {
            painter.line_segment(
                [
                    pos2(tab.min.x + 8.0, rect.max.y - 1.0),
                    pos2(tab.max.x - 8.0, rect.max.y - 1.0),
                ],
                egui::Stroke::new(2.0_f32, p.brass),
            );
        }
        if response.clicked() {
            actions.push(ShellAction::Go(page));
        }
        x += width + 4.0;
    }

    // Right-hand utilities, laid out from the edge inwards.
    let right = rect.max.x - 14.0;
    let gear = Rect::from_center_size(pos2(right - 16.0, cy), vec2(32.0, 32.0));
    if strip_button(
        ui,
        theme,
        gear,
        "settings",
        Icon::Gear,
        current == Page::Settings,
        true,
        "Settings",
    ) {
        actions.push(ShellAction::Go(Page::Settings));
    }
    let (icon, tip) = mode_icon(env);
    let mode = Rect::from_center_size(pos2(gear.min.x - 24.0, cy), vec2(32.0, 32.0));
    if strip_button(ui, theme, mode, "mode", icon, false, true, tip) {
        actions.push(ShellAction::ToggleColorMode);
    }
    let caret = Rect::from_center_size(pos2(mode.min.x - 14.0, cy), vec2(24.0, 32.0));
    if strip_button(
        ui,
        theme,
        caret,
        "theme-menu",
        Icon::ChevronDown,
        state.theme_menu_open,
        true,
        "Choose theme",
    ) {
        state.theme_menu_open = !state.theme_menu_open;
    }
    // The account chip is a placeholder until accounts exist (DEC-169: offline
    // state is shown, not hidden).
    let chip = Rect::from_center_size(pos2(caret.min.x - 60.0, cy), vec2(108.0, 30.0));
    panel(painter, chip, p.surface_deep, p.border_soft, 15.0);
    painter.circle_filled(pos2(chip.min.x + 16.0, cy), 9.0, p.surface2);
    painter.text(
        pos2(chip.min.x + 16.0, cy),
        Align2::CENTER_CENTER,
        "G",
        theme.font(FontRole::Caption),
        p.text_dim,
    );
    painter.text(
        pos2(chip.min.x + 33.0, cy),
        Align2::LEFT_CENTER,
        "Guest",
        theme.font(FontRole::Body),
        muted(p.text),
    );
    theme_menu(
        ui,
        env,
        pos2(caret.center().x + 40.0, rect.max.y + 6.0),
        Align2::RIGHT_TOP,
        caret,
        state,
        actions,
    );
}

/// The theme picker: "Default" plus a reserved, disabled slot (DEC-170).
fn theme_menu(
    ui: &Ui,
    env: &Env,
    anchor: Pos2,
    pivot: Align2,
    trigger: Rect,
    state: &mut ChromeState,
    actions: &mut Vec<ShellAction>,
) {
    if !state.theme_menu_open {
        return;
    }
    let theme = env.theme;
    let area = egui::Area::new(Id::new("theme-menu-popup"))
        .order(Order::Foreground)
        .pivot(pivot)
        .fixed_pos(anchor)
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_min_width(150.0);
                ui.label(
                    RichText::new("THEME")
                        .font(theme.font(FontRole::Micro))
                        .color(theme.palette.text_faint),
                );
                let default_selected = theme.id == ThemeId::Default;
                if ui
                    .add(egui::SelectableLabel::new(
                        default_selected,
                        ThemeId::Default.label(),
                    ))
                    .clicked()
                {
                    actions.push(ShellAction::SelectTheme(ThemeId::Default));
                    state.theme_menu_open = false;
                }
                ui.add_enabled(false, egui::SelectableLabel::new(false, "Coming soon"));
            });
        });
    let outside_press = ui.input(|i| i.pointer.any_pressed())
        && !area.response.contains_pointer()
        && !ui.rect_contains_pointer(trigger);
    if outside_press {
        state.theme_menu_open = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pressing_a_panel_button_again_closes_it_and_the_other_one_switches() {
        let mut state = ChromeState::default();
        state.toggle(RailPanel::Settings);
        assert_eq!(state.panel, Some(RailPanel::Settings));
        state.toggle(RailPanel::Shortcuts);
        assert_eq!(state.panel, Some(RailPanel::Shortcuts), "switches");
        state.toggle(RailPanel::Shortcuts);
        assert_eq!(state.panel, None, "toggles closed");
    }
}
