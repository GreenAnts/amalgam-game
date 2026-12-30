//! The board stage: the board and everything attached to it, drawn as one
//! composition positioned by [`GameLayout`].

use super::chrome::ChromeState;
use super::layout::GameLayout;
use super::right_rail::side_name;
use super::widgets::{divider, hit, icon_button, muted, panel};
use super::Env;
use crate::board::{AreaEmphasis, BoardPainter, BoardTransform};
use crate::game::{piece_name, Ability, AbilityState, Command, GamePage, Pointer};
use crate::icons::{self, Icon};
use crate::keys::KeyAction;
use crate::theme::{with_alpha, FontRole, Theme};
use amalgam_client::GamePhase;
use amalgam_engine::{PieceKind, Side, WinMethod};
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CursorIcon, Id, Order, Rect, Sense, Stroke, Ui,
};

pub fn show(
    ui: &mut Ui,
    page: &mut GamePage,
    layout: &GameLayout,
    env: &Env,
    state: &mut ChromeState,
) {
    let xf = BoardTransform::new(layout.board, env.view.board_rotation);
    board_input(ui, page, layout, &xf);
    paint_board(ui, page, env, &xf);
    clusters(ui, page, layout, env.theme);
    if page.session.phase() == GamePhase::Setup {
        // Setup has no abilities and no turn to end, so those controls are
        // not shown at all; the picker and auto-setup take their places.
        setup_picker(ui, page, layout, env);
        auto_setup(ui, page, layout, env, state);
    } else {
        state.openings_menu_open = false;
        ability_dock(ui, page, layout, env);
        end_turn(ui, page, layout, env);
    }
    game_over(ui, page, layout, env.theme);
    toast(ui, page, layout, env.theme);
    // A backend that cannot preview an action says so; the board then shows
    // no consequence rather than implying the action eliminates nothing.
    if page.preview_unavailable() {
        ui.painter().text(
            pos2(layout.board.center().x, layout.board.max.y - 18.0),
            Align2::CENTER_CENTER,
            "Consequence preview unavailable",
            env.theme.font(FontRole::Caption),
            env.theme.palette.danger_text,
        );
    }
}

fn board_input(ui: &Ui, page: &mut GamePage, layout: &GameLayout, xf: &BoardTransform) {
    let response = ui.interact(layout.board, ui.id().with("board"), Sense::click());
    let at = |pos| Pointer {
        coord: xf.nearest_coord(pos),
        grid: Some(xf.screen_to_grid(pos)),
    };
    let hover = response.hover_pos().map(at).unwrap_or_default();
    page.update_hover(hover);
    if response.clicked() {
        if let Some(pos) = response.interact_pointer_pos() {
            page.click(at(pos));
        }
    }
    let on_a_target = hover
        .coord
        .is_some_and(|c| page.overlays().targets.contains(&c));
    if on_a_target || page.focused_area().is_some() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
}

/// Paint order: base, markers on empty squares, ghost, pieces, then rings
/// (which must sit above the pieces they surround).
fn paint_board(ui: &Ui, page: &GamePage, env: &Env, xf: &BoardTransform) {
    let board = BoardPainter::new(ui.painter(), *xf, env.theme, env.assets);
    let facts = page.facts();
    let overlays = page.overlays();
    let hovered = page.hovered();
    let occupied = |coord| facts.pieces.iter().any(|p| p.coord == coord);

    board.base();
    // Areas lie under everything else: pieces and markers sit on top.
    let focused = page.focused_area();
    let tint = page
        .interaction
        .active_ability()
        .and_then(Ability::gem)
        .map_or(env.theme.palette.brass, |gem| env.theme.palette.piece(gem));
    for (index, area) in overlays.areas.iter().enumerate() {
        let emphasis = match focused {
            None => AreaEmphasis::Equal,
            Some(f) if f == index => AreaEmphasis::Prominent,
            Some(_) => AreaEmphasis::Subdued,
        };
        board.area_box(area.corners(), tint, emphasis);
    }
    for &coord in &overlays.targets {
        if !occupied(coord) {
            board.available(coord, hovered == Some(coord));
        }
    }
    if let (Some(kind), Some(coord)) = (page.interaction.setup_kind(), hovered) {
        if facts.setup_coords.contains(&coord) {
            board.ghost(coord, kind, facts.side);
        }
    }
    for sprite in page.sprites() {
        board.sprite(&sprite);
    }
    for &coord in overlays.sources.iter().chain(page.hover_sources()) {
        board.source(coord);
    }
    if let Some(coord) = overlays.selected {
        board.selection(coord);
    }
    for &coord in &overlays.targets {
        if occupied(coord) {
            board.target_ring(coord, hovered == Some(coord));
        }
    }
    for &coord in page.consequence() {
        board.consequence(coord);
    }
}

fn clusters(ui: &Ui, page: &GamePage, layout: &GameLayout, theme: &Theme) {
    cluster(
        ui,
        theme,
        page,
        Side::Circle,
        layout.opponent,
        layout.opponent_clock,
    );
    cluster(
        ui,
        theme,
        page,
        Side::Square,
        layout.player,
        layout.player_clock,
    );
}

/// Who a player tag names: the side, or in a game against the computer the
/// person and the computer (the tag's glyph still says which side is which).
fn player_name(page: &GamePage, side: Side) -> &'static str {
    match page.session.computer_side() {
        None => side_name(side),
        Some(computer) if computer != side => "You",
        Some(_) if page.computer_is_thinking() => "Thinking\u{2026}",
        Some(_) => "Computer",
    }
}

/// A player's identity tag and clock. Ratings and the connection indicator
/// are online-only decorations and are simply not drawn in local play.
fn cluster(ui: &Ui, theme: &Theme, page: &GamePage, side: Side, ident: Rect, clock: Rect) {
    let painter = ui.painter();
    let p = &theme.palette;
    let active = page.session.phase() != GamePhase::GameOver && page.presented_side() == side;

    panel(painter, clock, with_alpha(p.rail, 235), p.border_soft, 5.0);
    painter.text(
        clock.center(),
        Align2::CENTER_CENTER,
        "--:--",
        theme.font(FontRole::Clock),
        muted(p.text_faint),
    );
    hit(ui, clock, ("clock", side as u8), false).on_hover_text("No clock in this match");

    let border = if active { p.brass } else { p.border_soft };
    panel(painter, ident, with_alpha(p.rail, 240), border, 6.0);
    let glyph_color = if active { p.brass_bright } else { p.text_dim };
    let glyph = pos2(ident.min.x + 15.0, ident.center().y);
    match side {
        Side::Square => {
            painter.rect_stroke(
                Rect::from_center_size(glyph, vec2(10.0, 10.0)),
                1.5,
                Stroke::new(1.4_f32, glyph_color),
            );
        }
        Side::Circle => {
            painter.circle_stroke(glyph, 5.5, Stroke::new(1.4_f32, glyph_color));
        }
    }
    painter.text(
        pos2(ident.min.x + 30.0, ident.center().y),
        Align2::LEFT_CENTER,
        player_name(page, side),
        theme.font(FontRole::PlayerName),
        if active { p.text } else { p.text_dim },
    );
}

fn ability_dock(ui: &Ui, page: &mut GamePage, layout: &GameLayout, env: &Env) {
    let m = &env.theme.metrics;
    let p = &env.theme.palette;
    let dock = layout.ability_dock;
    let mut y = dock.min.y;
    for ability in [Ability::Fire, Ability::Wave, Ability::Sap, Ability::Launch] {
        let rect = Rect::from_min_size(
            pos2(dock.min.x, y),
            vec2(dock.width(), m.ability_chip_height),
        );
        ability_chip(ui, page, env, rect, ability);
        y += m.ability_chip_height + m.ability_chip_gap;
    }
    divider(
        ui.painter(),
        pos2(dock.min.x + 8.0, y + 6.0),
        pos2(dock.max.x - 8.0, y + 6.0),
        p.border_soft,
    );
    let swap = Rect::from_min_max(pos2(dock.min.x, dock.max.y - 37.0), dock.max);
    ability_chip(ui, page, env, swap, Ability::Swap);
}

/// A diagonal strike across `rect`: the mark of something that cannot be used.
fn strike(ui: &Ui, rect: Rect, theme: &Theme) {
    ui.painter().line_segment(
        [
            rect.left_bottom() + vec2(2.0, -2.0),
            rect.right_top() + vec2(-2.0, 2.0),
        ],
        Stroke::new(1.4_f32, with_alpha(theme.palette.text_faint, 110)),
    );
}

fn ability_chip(ui: &Ui, page: &mut GamePage, env: &Env, rect: Rect, ability: Ability) {
    let (theme, painter) = (env.theme, ui.painter());
    let p = &theme.palette;
    let state = page.ability_state(ability);
    let usable = state == AbilityState::Available && page.takes_input();
    let active = page.interaction.active_ability() == Some(ability);
    let response = hit(ui, rect, ("ability", ability as u8), usable);
    let hovered = usable && response.hovered();

    // Available chips are lit and bordered; unavailable ones are flat, dark and
    // struck through, so the two can never be confused.
    let (fill, border, cap_fill, cap_border, glyph) = if active {
        (
            with_alpha(p.brass, 90),
            p.brass_bright,
            p.surface1,
            p.brass_bright,
            p.brass_bright,
        )
    } else if usable {
        (
            p.surface2,
            if hovered {
                p.brass_bright
            } else {
                p.brass_soft
            },
            p.surface1,
            p.brass,
            p.text,
        )
    } else {
        (
            with_alpha(p.surface_deep, 110),
            with_alpha(p.border_soft, 60),
            Color32::TRANSPARENT,
            Color32::TRANSPARENT,
            with_alpha(p.text_faint, 75),
        )
    };
    panel(painter, rect, fill, border, 7.0);
    let cap = Rect::from_center_size(rect.center(), vec2(28.0, 28.0));
    panel(painter, cap, cap_fill, cap_border, 5.0);
    if ability == Ability::Swap {
        icons::paint(painter, cap.shrink(4.5), Icon::Swap, glyph);
    } else {
        painter.text(
            cap.center(),
            Align2::CENTER_CENTER,
            ability.glyph(),
            theme.font(FontRole::Keycap),
            glyph,
        );
    }
    if !usable {
        strike(ui, cap, theme);
    }

    let key = env
        .keys
        .label(KeyAction::Game(Command::Ability(ability)))
        .unwrap_or_default();
    let tooltip = match state {
        _ if page.session.computer_to_move() => {
            format!("{}: it is the computer's turn ({key})", ability.label())
        }
        AbilityState::Available => format!("{} ({key})", ability.label()),
        AbilityState::NoOptions => format!("{} has no option right now ({key})", ability.label()),
    };
    let clicked = usable && response.clicked();
    response.on_hover_text(tooltip);
    if clicked {
        page.dispatch(Command::Ability(ability));
    }
}

/// Shown only while a turn can be ended (UI-21); otherwise it does not exist,
/// rather than sitting there disabled. Words and the hotkey, no icon.
fn end_turn(ui: &Ui, page: &mut GamePage, layout: &GameLayout, env: &Env) {
    if !page.can_end_turn() {
        return;
    }
    let (theme, painter) = (env.theme, ui.painter());
    let p = &theme.palette;
    let rect = layout.corner_control;
    let response = hit(ui, rect, "end-turn", true);
    let hovered = response.hovered();
    panel(
        painter,
        rect,
        p.surface2,
        if hovered {
            p.brass_bright
        } else {
            p.brass_soft
        },
        7.0,
    );
    painter.text(
        pos2(rect.min.x + 18.0, rect.center().y),
        Align2::LEFT_CENTER,
        "End Turn",
        theme.font(FontRole::Clock),
        p.text,
    );
    let key = env
        .keys
        .label(KeyAction::Game(Command::EndTurn))
        .unwrap_or_default();
    let cap = Rect::from_center_size(pos2(rect.max.x - 22.0, rect.center().y), vec2(24.0, 22.0));
    panel(painter, cap, p.surface1, p.brass, 4.0);
    painter.text(
        cap.center(),
        Align2::CENTER_CENTER,
        &key,
        theme.font(FontRole::Caption),
        p.brass_bright,
    );
    let clicked = response.clicked();
    response.on_hover_text(format!("End your turn ({key})"));
    if clicked {
        page.dispatch(Command::EndTurn);
    }
}

/// Placement tiles. The hotkey is a keycap at the top, the piece sits on a
/// plate, and the quantity left reads as "x2" beneath it, so the two numbers
/// can never be confused.
fn setup_picker(ui: &Ui, page: &mut GamePage, layout: &GameLayout, env: &Env) {
    let (theme, painter) = (env.theme, ui.painter());
    let (m, p) = (&theme.metrics, &theme.palette);
    let side = page.session.side();
    let kinds = [
        PieceKind::Ruby,
        PieceKind::Pearl,
        PieceKind::Amber,
        PieceKind::Jade,
    ];
    for (i, kind) in kinds.into_iter().enumerate() {
        let rect = Rect::from_min_size(
            pos2(
                layout.setup_picker.min.x,
                layout.setup_picker.min.y + i as f32 * (m.picker_tile_height + 8.0),
            ),
            vec2(layout.setup_picker.width(), m.picker_tile_height),
        );
        let remaining = page.facts().setup_remaining_of(kind);
        let selected = page.interaction.setup_kind() == Some(kind);
        let enabled = remaining > 0 && !page.is_animating();
        let response = hit(ui, rect, ("pick", kind as u8), enabled);
        let hovered = enabled && response.hovered();

        let (fill, border) = if selected {
            (with_alpha(p.brass, 90), p.brass_bright)
        } else if enabled {
            (
                p.surface2,
                if hovered {
                    p.brass_bright
                } else {
                    p.brass_soft
                },
            )
        } else {
            (
                with_alpha(p.surface_deep, 110),
                with_alpha(p.border_soft, 60),
            )
        };
        panel(painter, rect, fill, border, 8.0);
        let cx = rect.center().x;
        let dim = with_alpha(p.text_faint, 75);

        let key = env
            .keys
            .label(KeyAction::Game(Command::Pick(kind)))
            .unwrap_or_default();
        let cap = Rect::from_center_size(pos2(cx, rect.min.y + 14.0), vec2(22.0, 18.0));
        if enabled {
            panel(painter, cap, p.surface1, p.brass, 4.0);
        }
        painter.text(
            cap.center(),
            Align2::CENTER_CENTER,
            &key,
            theme.font(FontRole::Micro),
            if enabled { p.brass_bright } else { dim },
        );

        let plate = Rect::from_center_size(pos2(cx, rect.min.y + 42.0), vec2(36.0, 36.0));
        let plate_fill = if enabled {
            theme.roles.piece_plate
        } else {
            with_alpha(theme.roles.piece_plate, 70)
        };
        panel(
            painter,
            plate,
            plate_fill,
            if enabled {
                p.border_soft
            } else {
                Color32::TRANSPARENT
            },
            6.0,
        );
        if let Some(texture) = env.assets.piece(kind, side) {
            let tint = if enabled {
                Color32::WHITE
            } else {
                Color32::from_white_alpha(55)
            };
            painter.image(
                texture,
                plate.shrink(3.0),
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                tint,
            );
        }
        if !enabled {
            strike(ui, plate, theme);
        }
        painter.text(
            pos2(cx, rect.max.y - 11.0),
            Align2::CENTER_CENTER,
            format!("\u{d7}{remaining}"),
            theme.font(FontRole::Clock),
            if enabled { p.text } else { dim },
        );

        let clicked = enabled && response.clicked();
        response.on_hover_text(format!("{}: {remaining} left ({key})", piece_name(kind)));
        if clicked {
            page.dispatch(Command::Pick(kind));
        }
    }
}

/// The auto-setup control (SET-07..10), in the corner End Turn uses while
/// playing: choose a saved opening for the side to move, or stop following the
/// one in use. Offered only while it can still apply.
fn auto_setup(
    ui: &Ui,
    page: &mut GamePage,
    layout: &GameLayout,
    env: &Env,
    state: &mut ChromeState,
) {
    let (theme, painter) = (env.theme, ui.painter());
    let p = &theme.palette;
    let slot = layout.corner_control;

    if let Some(name) = page.active_opening().map(str::to_owned) {
        state.openings_menu_open = false;
        let rect = Rect::from_min_size(slot.min, vec2(250.0, slot.height()));
        panel(painter, rect, with_alpha(p.rail, 240), p.brass_soft, 7.0);
        painter.text(
            pos2(rect.min.x + 14.0, rect.center().y),
            Align2::LEFT_CENTER,
            format!("Auto setup: {name}"),
            theme.font(FontRole::Caption),
            p.text,
        );
        let stop =
            Rect::from_center_size(pos2(rect.max.x - 20.0, rect.center().y), vec2(26.0, 26.0));
        if icon_button(
            ui,
            theme,
            stop,
            "stop-opening",
            Icon::Close,
            true,
            "Stop auto setup",
        ) {
            page.dispatch(Command::CancelOpening);
        }
        return;
    }

    let names: Vec<String> = page
        .selectable_openings()
        .iter()
        .map(|o| o.name.clone())
        .collect();
    if names.is_empty() {
        state.openings_menu_open = false;
        return;
    }
    let rect = Rect::from_min_size(slot.min, vec2(slot.width().max(150.0), slot.height()));
    let response = hit(ui, rect, "auto-setup", true);
    let hovered = response.hovered();
    panel(
        painter,
        rect,
        p.surface2,
        if hovered || state.openings_menu_open {
            p.brass_bright
        } else {
            p.brass_soft
        },
        7.0,
    );
    painter.text(
        pos2(rect.min.x + 18.0, rect.center().y),
        Align2::LEFT_CENTER,
        "Auto setup",
        theme.font(FontRole::Clock),
        p.text,
    );
    icons::paint(
        painter,
        Rect::from_center_size(pos2(rect.max.x - 20.0, rect.center().y), vec2(16.0, 16.0)),
        Icon::ChevronDown,
        p.brass_bright,
    );
    let clicked = response.clicked();
    response.on_hover_text("Place this side's gems from a saved opening");
    if clicked {
        state.openings_menu_open = !state.openings_menu_open;
    }
    if !state.openings_menu_open {
        return;
    }

    let mut chosen = None;
    let area = egui::Area::new(Id::new("openings-menu"))
        .order(Order::Foreground)
        .pivot(Align2::LEFT_BOTTOM)
        .fixed_pos(pos2(rect.min.x, rect.min.y - 6.0))
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_min_width(220.0);
                ui.label(
                    egui::RichText::new(format!(
                        "SAVED OPENINGS \u{b7} {}",
                        side_name(page.session.side()).to_uppercase()
                    ))
                    .font(theme.font(FontRole::Micro))
                    .color(p.text_faint),
                );
                for (i, name) in names.iter().enumerate() {
                    if ui.add(egui::SelectableLabel::new(false, name)).clicked() {
                        chosen = Some(i);
                    }
                }
            });
        });
    let outside_press = ui.input(|i| i.pointer.any_pressed())
        && !area.response.contains_pointer()
        && !ui.rect_contains_pointer(rect);
    if let Some(index) = chosen {
        state.openings_menu_open = false;
        page.dispatch(Command::UseOpening(index));
    } else if outside_press {
        state.openings_menu_open = false;
    }
}

fn game_over(ui: &Ui, page: &GamePage, layout: &GameLayout, theme: &Theme) {
    let Some(win) = page.winner() else {
        return;
    };
    let painter = ui.painter();
    let p = &theme.palette;
    let how = match win.method {
        WinMethod::ReachedGoal => "by reaching the goal",
        WinMethod::Elimination => "by elimination",
        // Not a board consequence: the loser gave up. The GUI never asks the
        // engine to resign (Leave Game just abandons the game), but a result
        // can still arrive from the embedded terminal or a later online
        // session, and the match must say how it ended.
        WinMethod::Resignation => "by resignation",
    };
    let rect = Rect::from_center_size(
        pos2(
            layout.board.center().x,
            layout.board.min.y + layout.board.height() * 0.2,
        ),
        vec2(240.0, 54.0),
    );
    panel(painter, rect, with_alpha(p.rail, 245), p.brass, 8.0);
    painter.text(
        rect.center() + vec2(0.0, -8.0),
        Align2::CENTER_CENTER,
        format!("{} win", side_name(win.winner)),
        theme.font(FontRole::Title),
        p.brass_bright,
    );
    painter.text(
        rect.center() + vec2(0.0, 13.0),
        Align2::CENTER_CENTER,
        how,
        theme.font(FontRole::Caption),
        p.text_dim,
    );
}

fn toast(ui: &Ui, page: &GamePage, layout: &GameLayout, theme: &Theme) {
    let Some(toast) = &page.toast else {
        return;
    };
    let painter = ui.painter();
    let p = &theme.palette;
    let galley = painter.layout_no_wrap(toast.text.clone(), theme.font(FontRole::Caption), p.text);
    let size = galley.size() + vec2(24.0, 14.0);
    let rect = Rect::from_min_size(
        pos2(layout.toast_right_top.x - size.x, layout.toast_right_top.y),
        size,
    );
    panel(
        painter,
        rect,
        p.surface1,
        if toast.error { p.ruby } else { p.brass_soft },
        6.0,
    );
    painter.galley(rect.min + vec2(12.0, 7.0), galley, p.text);
}
