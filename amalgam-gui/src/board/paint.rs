//! Draws the board scene through the single [`BoardTransform`].
//!
//! The scene is composed on the GPU: the cached board texture, one textured
//! quad per piece, and vector overlays. Hover and selection are cheap
//! per-frame overlays; nothing here re-rasterizes the board or queries the
//! engine.

use super::assets::BoardAssets;
use super::geometry::{
    BOARD_COORD_SPACING, BOARD_SOURCE_HEIGHT, BOARD_SOURCE_WIDTH, PIECE_ARTBOARD_PX,
};
use super::transform::BoardTransform;
use crate::theme::Theme;
use amalgam_engine::{Coord, PieceKind, Side};
use eframe::egui::{
    epaint::{Mesh, Vertex},
    pos2, vec2, Color32, Painter, Pos2, Shape, Stroke, TextureId,
};
use std::f32::consts::TAU;

/// How strongly an area's box is drawn relative to the others being aimed at
/// (DEC-059, DEC-067): all alike while the pointer is in none of them, then
/// the one under it lit and any other quieted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AreaEmphasis {
    Equal,
    Prominent,
    Subdued,
}

/// One piece to draw, positioned in *source space* so animation can place it
/// between coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sprite {
    pub kind: PieceKind,
    pub side: Side,
    pub at: Pos2,
    pub alpha: f32,
    pub scale: f32,
}

pub struct BoardPainter<'a> {
    painter: &'a Painter,
    xf: BoardTransform,
    theme: &'a Theme,
    assets: &'a BoardAssets,
}

impl<'a> BoardPainter<'a> {
    pub fn new(
        painter: &'a Painter,
        xf: BoardTransform,
        theme: &'a Theme,
        assets: &'a BoardAssets,
    ) -> Self {
        Self {
            painter,
            xf,
            theme,
            assets,
        }
    }

    pub fn base(&self) {
        let half = vec2(BOARD_SOURCE_WIDTH, BOARD_SOURCE_HEIGHT) * 0.5;
        let centre = pos2(half.x, half.y);
        self.quad(self.assets.board(), centre, half.x, Color32::WHITE);
    }

    pub fn sprite(&self, sprite: &Sprite) {
        let Some(texture) = self.assets.piece(sprite.kind, sprite.side) else {
            return;
        };
        let half = self.piece_half_extent() * sprite.scale;
        let tint = Color32::from_white_alpha((sprite.alpha.clamp(0.0, 1.0) * 255.0) as u8);
        self.quad(texture, sprite.at, half, tint);
    }

    /// A translucent preview of a piece landing on `coord`.
    pub fn ghost(&self, coord: Coord, kind: PieceKind, side: Side) {
        let Some(at) = self.xf.coord_to_source(coord) else {
            return;
        };
        self.sprite(&Sprite {
            kind,
            side,
            at,
            alpha: 0.5,
            scale: 1.0,
        });
        if let Some(c) = self.xf.coord_to_screen(coord) {
            let r = self
                .xf
                .len(BOARD_COORD_SPACING * 0.62 * self.theme.metrics.piece_scale);
            self.painter
                .circle_filled(c, r, self.theme.roles.ghost_fill);
        }
        self.dashed_ring(coord, 0.62, self.theme.roles.ghost_stroke);
    }

    /// Primary selection ring around a piece.
    pub fn selection(&self, coord: Coord) {
        if let Some(c) = self.xf.coord_to_screen(coord) {
            let r = self
                .xf
                .len(PIECE_ARTBOARD_PX as f32 * 0.68 * self.theme.metrics.piece_scale);
            let width = self.xf.len(4.0).max(2.0);
            self.painter
                .circle_stroke(c, r, Stroke::new(width, self.theme.roles.selected));
        }
    }

    /// Subtle secondary highlight for the pieces that source an ability.
    pub fn source(&self, coord: Coord) {
        if let Some(c) = self.xf.coord_to_screen(coord) {
            let r = self
                .xf
                .len(PIECE_ARTBOARD_PX as f32 * 0.62 * self.theme.metrics.piece_scale);
            let width = self.xf.len(2.5).max(1.5);
            self.painter
                .circle_stroke(c, r, Stroke::new(width, self.theme.roles.source_secondary));
        }
    }

    /// An actionable coordinate (legal destination, valid placement, ...).
    pub fn available(&self, coord: Coord, hovered: bool) {
        let Some(c) = self.xf.coord_to_screen(coord) else {
            return;
        };
        let roles = &self.theme.roles;
        let (fill, stroke, radius, width) = if hovered {
            (roles.hovered_fill, roles.hovered_stroke, 0.40, 2.0_f32)
        } else {
            (roles.available_fill, roles.available_stroke, 0.30, 1.5_f32)
        };
        let r = self.xf.len(BOARD_COORD_SPACING * radius);
        self.painter.circle_filled(c, r, fill);
        self.painter.circle_stroke(c, r, Stroke::new(width, stroke));
    }

    /// The box of a Wave or Sap (ABL-11, ABL-14): one translucent rectangle
    /// around the whole area, whatever stands inside it, which is also where
    /// it can be clicked. `corners` are in grid space, so the box lies where
    /// the intersections do under any scale or rotation of the view. It is
    /// drawn beneath the pieces, which still read on top of it.
    pub fn area_box(&self, corners: [(f32, f32); 4], tint: Color32, emphasis: AreaEmphasis) {
        let (fill_alpha, stroke_alpha, width) = match emphasis {
            AreaEmphasis::Equal => (34, 175, 2.0_f32),
            AreaEmphasis::Prominent => (82, 255, 3.0),
            AreaEmphasis::Subdued => (14, 80, 1.5),
        };
        let points = corners
            .iter()
            .map(|&(gx, gy)| self.xf.grid_to_screen(gx, gy))
            .collect();
        self.painter.add(Shape::convex_polygon(
            points,
            crate::theme::with_alpha(tint, fill_alpha),
            Stroke::new(
                self.xf.len(width).max(1.0),
                crate::theme::with_alpha(tint, stroke_alpha),
            ),
        ));
    }

    /// An actionable *piece* (fire target, launch source, swap participant):
    /// a ring drawn above the sprite, since a marker beneath it would be hidden.
    pub fn target_ring(&self, coord: Coord, hovered: bool) {
        let Some(c) = self.xf.coord_to_screen(coord) else {
            return;
        };
        let roles = &self.theme.roles;
        let (color, width) = if hovered {
            (roles.hovered_stroke, 4.5)
        } else {
            (roles.available_stroke, 3.0)
        };
        let r = self
            .xf
            .len(PIECE_ARTBOARD_PX as f32 * 0.66 * self.theme.metrics.piece_scale);
        self.painter
            .circle_stroke(c, r, Stroke::new(self.xf.len(width).max(1.5), color));
    }

    /// A piece that the previewed action would eliminate.
    pub fn consequence(&self, coord: Coord) {
        if let Some(c) = self.xf.coord_to_screen(coord) {
            let r = self
                .xf
                .len(BOARD_COORD_SPACING * 0.62 * self.theme.metrics.piece_scale);
            self.painter
                .circle_filled(c, r, self.theme.roles.consequence_fill);
        }
        self.dashed_ring(coord, 0.62, self.theme.roles.consequence_stroke);
    }

    fn piece_half_extent(&self) -> f32 {
        PIECE_ARTBOARD_PX as f32 * self.theme.metrics.piece_scale * 0.5
    }

    fn dashed_ring(&self, coord: Coord, spacings: f32, color: Color32) {
        let Some(centre) = self.xf.coord_to_screen(coord) else {
            return;
        };
        const SEGMENTS: usize = 48;
        let radius = self
            .xf
            .len(BOARD_COORD_SPACING * spacings * self.theme.metrics.piece_scale);
        let points: Vec<Pos2> = (0..=SEGMENTS)
            .map(|i| {
                let angle = TAU * i as f32 / SEGMENTS as f32;
                centre + radius * vec2(angle.cos(), angle.sin())
            })
            .collect();
        let stroke = Stroke::new(self.xf.len(2.0).max(1.25), color);
        self.painter.extend(Shape::dashed_line(
            &points,
            stroke,
            radius * 0.3,
            radius * 0.2,
        ));
    }

    /// A textured square, `half` source units from its centre, drawn with the
    /// transform applied to each corner (so rotation carries the sprite).
    fn quad(&self, texture: TextureId, centre: Pos2, half: f32, tint: Color32) {
        let corners = [
            pos2(centre.x - half, centre.y - half),
            pos2(centre.x + half, centre.y - half),
            pos2(centre.x + half, centre.y + half),
            pos2(centre.x - half, centre.y + half),
        ];
        let uvs = [
            pos2(0.0, 0.0),
            pos2(1.0, 0.0),
            pos2(1.0, 1.0),
            pos2(0.0, 1.0),
        ];
        let mut mesh = Mesh::with_texture(texture);
        for (corner, uv) in corners.into_iter().zip(uvs) {
            mesh.vertices.push(Vertex {
                pos: self.xf.source_to_screen(corner),
                uv,
                color: tint,
            });
        }
        mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
        self.painter.add(Shape::mesh(mesh));
    }
}
