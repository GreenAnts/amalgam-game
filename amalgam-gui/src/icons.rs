//! Line icons drawn from primitives. egui's bundled fonts cover few symbol
//! glyphs reliably, so icons are geometry: they scale, tint with the theme and
//! never render as missing-glyph boxes.

use eframe::egui::{pos2, vec2, Color32, Painter, Pos2, Rect, Shape, Stroke};
use std::f32::consts::{PI, TAU};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Gear,
    Book,
    Keyboard,
    Sun,
    Moon,
    ChevronDown,
    Undo,
    Redo,
    Swap,
    Copy,
    Dashboard,
    Play,
    Workshop,
    Person,
    History,
    Back,
    Close,
}

pub fn paint(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let s = rect.width().min(rect.height());
    let c = rect.center();
    let stroke = Stroke::new((s * 0.085).max(1.2), color);
    let p = |x: f32, y: f32| pos2(c.x + x * s, c.y + y * s);
    match icon {
        Icon::Gear => {
            painter.circle_stroke(c, 0.26 * s, stroke);
            painter.circle_stroke(c, 0.10 * s, stroke);
            rays(
                painter,
                c,
                0.26 * s,
                0.40 * s,
                8,
                Stroke::new(stroke.width * 1.7, color),
            );
        }
        Icon::Sun => {
            painter.circle_stroke(c, 0.17 * s, stroke);
            rays(painter, c, 0.27 * s, 0.40 * s, 8, stroke);
        }
        Icon::Moon => {
            painter.add(Shape::line(crescent(c, s), stroke));
        }
        Icon::Book => {
            painter.rect_stroke(
                Rect::from_two_pos(p(-0.30, -0.36), p(0.30, 0.36)),
                2.0,
                stroke,
            );
            painter.line_segment([p(-0.17, -0.36), p(-0.17, 0.36)], stroke);
            painter.line_segment([p(-0.05, -0.14), p(0.20, -0.14)], stroke);
            painter.line_segment([p(-0.05, 0.04), p(0.20, 0.04)], stroke);
        }
        Icon::Keyboard => {
            painter.rect_stroke(
                Rect::from_two_pos(p(-0.42, -0.25), p(0.42, 0.25)),
                2.5,
                stroke,
            );
            for row in [-0.10_f32, 0.03] {
                for col in [-0.27_f32, -0.09, 0.09, 0.27] {
                    painter.circle_filled(p(col, row), stroke.width * 0.55, color);
                }
            }
            painter.line_segment([p(-0.2, 0.15), p(0.2, 0.15)], stroke);
        }
        Icon::ChevronDown => {
            painter.add(Shape::line(
                vec![p(-0.20, -0.08), p(0.0, 0.12), p(0.20, -0.08)],
                stroke,
            ));
        }
        Icon::Undo => circular_arrow(painter, c, s, stroke, false),
        Icon::Redo => circular_arrow(painter, c, s, stroke, true),
        Icon::Swap => {
            painter.line_segment([p(-0.30, 0.0), p(0.30, 0.0)], stroke);
            arrow_head(painter, p(0.40, 0.0), vec2(1.0, 0.0), 0.26 * s, color);
            arrow_head(painter, p(-0.40, 0.0), vec2(-1.0, 0.0), 0.26 * s, color);
        }
        Icon::Dashboard => {
            for (x, y) in [
                (-0.30_f32, -0.30_f32),
                (0.04, -0.30),
                (-0.30, 0.04),
                (0.04, 0.04),
            ] {
                painter.rect_stroke(
                    Rect::from_min_size(p(x, y), vec2(0.26 * s, 0.26 * s)),
                    1.5,
                    stroke,
                );
            }
        }
        Icon::Play => {
            painter.add(Shape::closed_line(
                vec![p(-0.18, -0.30), p(0.30, 0.0), p(-0.18, 0.30)],
                stroke,
            ));
        }
        Icon::Workshop => {
            // Crossed tools. Screwdriver: thick handle bottom-left, thin
            // shaft, flat tip. Wrench: handle bottom-right, open ring head.
            painter.line_segment(
                [p(-0.34, 0.34), p(-0.16, 0.16)],
                Stroke::new(stroke.width * 2.4, color),
            );
            painter.line_segment([p(-0.16, 0.16), p(0.22, -0.22)], stroke);
            painter.line_segment([p(0.18, -0.30), p(0.30, -0.18)], stroke);
            painter.line_segment(
                [p(0.34, 0.34), p(-0.06, -0.06)],
                Stroke::new(stroke.width * 1.6, color),
            );
            painter.circle_stroke(p(-0.17, -0.17), 0.13 * s, stroke);
        }
        Icon::Person => {
            painter.circle_stroke(p(0.0, -0.14), 0.14 * s, stroke);
            let shoulders: Vec<Pos2> = (0..=14)
                .map(|i| {
                    let a = PI + PI * i as f32 / 14.0;
                    p(0.30 * a.cos(), 0.36 + 0.30 * a.sin())
                })
                .collect();
            painter.add(Shape::line(shoulders, stroke));
        }
        Icon::History => {
            painter.circle_stroke(c, 0.32 * s, stroke);
            painter.line_segment([c, p(0.0, -0.20)], stroke);
            painter.line_segment([c, p(0.15, 0.08)], stroke);
        }
        Icon::Back => {
            painter.line_segment([p(0.30, 0.0), p(-0.24, 0.0)], stroke);
            arrow_head(painter, p(-0.34, 0.0), vec2(-1.0, 0.0), 0.26 * s, color);
        }
        Icon::Close => {
            painter.line_segment([p(-0.22, -0.22), p(0.22, 0.22)], stroke);
            painter.line_segment([p(-0.22, 0.22), p(0.22, -0.22)], stroke);
        }
        Icon::Copy => {
            painter.rect_stroke(
                Rect::from_two_pos(p(-0.34, -0.14), p(0.14, 0.34)),
                2.0,
                stroke,
            );
            painter.rect_stroke(
                Rect::from_two_pos(p(-0.14, -0.34), p(0.34, 0.14)),
                2.0,
                stroke,
            );
        }
    }
}

fn rays(painter: &Painter, c: Pos2, r0: f32, r1: f32, n: usize, stroke: Stroke) {
    for k in 0..n {
        let a = TAU * k as f32 / n as f32;
        let d = vec2(a.cos(), a.sin());
        painter.line_segment([c + d * r0, c + d * r1], stroke);
    }
}

/// A filled triangular head whose tip is at `tip`, pointing along `dir`.
fn arrow_head(painter: &Painter, tip: Pos2, dir: eframe::egui::Vec2, size: f32, color: Color32) {
    let d = dir.normalized();
    let n = vec2(-d.y, d.x);
    painter.add(Shape::convex_polygon(
        vec![
            tip,
            tip - d * size + n * size * 0.5,
            tip - d * size - n * size * 0.5,
        ],
        color,
        Stroke::NONE,
    ));
}

/// A three-quarter arc with an arrow head at its end. The head follows the
/// arc's real end tangent, so it always sits on the path; `redo` mirrors it.
fn circular_arrow(painter: &Painter, c: Pos2, s: f32, stroke: Stroke, redo: bool) {
    let r = 0.30 * s;
    let sx = if redo { -1.0 } else { 1.0 };
    let at = |angle: f32| pos2(c.x + sx * r * angle.cos(), c.y + r * angle.sin());
    let (start, end) = (-0.5_f32, -0.5 - 4.2);
    let steps = 32;
    let points: Vec<Pos2> = (0..=steps)
        .map(|i| at(start + (end - start) * i as f32 / steps as f32))
        .collect();
    painter.add(Shape::line(points, stroke));
    let tip = at(end);
    let heading = (tip - at(end + 0.12)).normalized();
    arrow_head(
        painter,
        tip + heading * (0.12 * s),
        heading,
        0.26 * s,
        stroke.color,
    );
}

/// Outline of a crescent: the part of a disc outside a smaller, offset disc.
fn crescent(c: Pos2, s: f32) -> Vec<Pos2> {
    let big_r = 0.34 * s;
    let cut_r = 0.28 * s;
    let cut_c = c + vec2(0.17 * s, -0.12 * s);
    let n = 40;
    let in_cut = |p: Pos2| (p - cut_c).length() < cut_r;
    let outer: Vec<Pos2> = (0..n)
        .map(|i| {
            let a = TAU * i as f32 / n as f32;
            c + vec2(a.cos(), a.sin()) * big_r
        })
        .collect();
    let Some(first_out) = (0..n).find(|&i| in_cut(outer[(i + n - 1) % n]) && !in_cut(outer[i]))
    else {
        return outer;
    };
    let mut pts: Vec<Pos2> = (0..n)
        .map(|k| outer[(first_out + k) % n])
        .take_while(|p| !in_cut(*p))
        .collect();
    // Close along the cut circle, through the inside of the big disc.
    let (a0, a1) = match (pts.last(), pts.first()) {
        (Some(l), Some(f)) => ((*l - cut_c).angle(), (*f - cut_c).angle()),
        _ => return pts,
    };
    let toward_c = (c - cut_c).angle();
    let norm = |a: f32| a.rem_euclid(TAU);
    let sweep_ccw = norm(a1 - a0);
    let via_ccw = norm(toward_c - a0) <= sweep_ccw;
    let sweep = if via_ccw { sweep_ccw } else { sweep_ccw - TAU };
    let m = 24;
    for i in 1..m {
        let a = a0 + sweep * i as f32 / m as f32;
        pts.push(cut_c + vec2(a.cos(), a.sin()) * cut_r);
    }
    pts.push(pts[0]);
    pts
}
