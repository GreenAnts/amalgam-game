//! The protected board renderer: one source-space scene, one final screen
//! transform, cached textures, transient hover overlays, no engine queries.
//! See AGENTS.md "GUI constraints".

mod assets;
mod geometry;
mod paint;
mod transform;

pub use assets::BoardAssets;
pub use geometry::coord_to_source;
pub use paint::{AreaEmphasis, BoardPainter, Sprite};
pub use transform::BoardTransform;
