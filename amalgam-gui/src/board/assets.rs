//! Board and piece textures, loaded once at startup.

use super::geometry::{BOARD_SOURCE_HEIGHT, BOARD_SOURCE_WIDTH, PIECE_ARTBOARD_PX};
use amalgam_engine::{PieceKind, Side};
use eframe::egui::{self, TextureHandle, TextureId, TextureOptions};
use image::imageops;
use std::collections::HashMap;

/// Pieces are pre-sized to twice their on-board artboard so the GPU's
/// bilinear minification stays gentle across the usual board sizes.
const PIECE_TEXTURE_PX: u32 = PIECE_ARTBOARD_PX * 2;

macro_rules! piece {
    ($kind:ident, $side:ident, $file:literal) => {
        (
            PieceKind::$kind,
            Side::$side,
            include_bytes!(concat!("../../assets/pieces/", $file)).as_slice(),
        )
    };
}

const PIECE_FILES: [(PieceKind, Side, &[u8]); 14] = [
    piece!(Ruby, Circle, "ruby_circle.png"),
    piece!(Ruby, Square, "ruby_square.png"),
    piece!(Pearl, Circle, "pearl_circle.png"),
    piece!(Pearl, Square, "pearl_square.png"),
    piece!(Amber, Circle, "amber_circle.png"),
    piece!(Amber, Square, "amber_square.png"),
    piece!(Jade, Circle, "jade_circle.png"),
    piece!(Jade, Square, "jade_square.png"),
    piece!(Void, Circle, "void_circle.png"),
    piece!(Void, Square, "void_square.png"),
    piece!(Portal, Circle, "portal_circle.png"),
    piece!(Portal, Square, "portal_square.png"),
    piece!(Amalgam, Circle, "amalgam_circle.png"),
    piece!(Amalgam, Square, "amalgam_square.png"),
];

pub struct BoardAssets {
    board: TextureHandle,
    pieces: HashMap<(PieceKind, Side), TextureHandle>,
}

impl BoardAssets {
    /// Decodes the bundled artwork. The assets are compiled in, so a decode
    /// failure or a size mismatch is a build defect, not a runtime condition:
    /// it fails loudly at startup.
    pub fn load(ctx: &egui::Context) -> Self {
        let board = image::load_from_memory(include_bytes!("../../assets/Board.png"))
            .expect("bundled Board.png must be a valid PNG")
            .to_rgba8();
        assert!(
            board.width() == BOARD_SOURCE_WIDTH.round() as u32
                && board.height() == BOARD_SOURCE_HEIGHT.round() as u32,
            "Board.png ({}x{}) does not match the Board.svg viewBox ({}x{}); \
             regenerate the raster board after editing the SVG",
            board.width(),
            board.height(),
            BOARD_SOURCE_WIDTH,
            BOARD_SOURCE_HEIGHT
        );
        let board = ctx.load_texture("board", color_image(&board), TextureOptions::LINEAR);

        let pieces = PIECE_FILES
            .iter()
            .map(|&(kind, side, bytes)| {
                let decoded = image::load_from_memory(bytes)
                    .expect("bundled piece PNG must be valid")
                    .to_rgba8();
                let sized = imageops::resize(
                    &decoded,
                    PIECE_TEXTURE_PX,
                    PIECE_TEXTURE_PX,
                    imageops::FilterType::Lanczos3,
                );
                let name = format!("piece-{kind:?}-{side:?}");
                let handle = ctx.load_texture(name, color_image(&sized), TextureOptions::LINEAR);
                ((kind, side), handle)
            })
            .collect();
        Self { board, pieces }
    }

    pub fn board(&self) -> TextureId {
        self.board.id()
    }

    pub fn piece(&self, kind: PieceKind, side: Side) -> Option<TextureId> {
        self.pieces.get(&(kind, side)).map(TextureHandle::id)
    }
}

fn color_image(image: &image::RgbaImage) -> egui::ColorImage {
    egui::ColorImage::from_rgba_unmultiplied(
        [image.width() as usize, image.height() as usize],
        image.as_raw(),
    )
}
