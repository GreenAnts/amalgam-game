//! Presentation of an accepted action (spec 14_ANIMATIONS).
//!
//! The engine has already applied the action; this only *shows* it. A
//! [`Transition`] is built from the position before, the position after and
//! the intent, then asked for the sprites to draw at any time `t`. Stages run
//! in sequence on one clock (no independent delays): movers slide, then
//! eliminated pieces fade. All durations come from [`Motion`].

use crate::board::{coord_to_source, Sprite};
use crate::theme::Motion;
use amalgam_client::{ActionIntent, PieceView};
use amalgam_engine::Coord;
use eframe::egui::{pos2, Pos2};

#[derive(Debug, Clone, Copy)]
struct Mover {
    piece: PieceView,
    from: Coord,
    to: Coord,
}

#[derive(Debug, Clone)]
pub struct Transition {
    after: Vec<PieceView>,
    movers: Vec<Mover>,
    vanishing: Vec<PieceView>,
    placed: Option<Coord>,
    motion: Motion,
}

fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn source(coord: Coord) -> Option<Pos2> {
    coord_to_source(coord).map(|(x, y)| pos2(x, y))
}

/// Sprites for a position at rest (no transition running).
pub fn resting_sprites(pieces: &[PieceView]) -> Vec<Sprite> {
    pieces
        .iter()
        .filter_map(|p| {
            source(p.coord).map(|at| Sprite {
                kind: p.kind,
                side: p.side,
                at,
                alpha: 1.0,
                scale: 1.0,
            })
        })
        .collect()
}

fn piece_at(pieces: &[PieceView], coord: Coord) -> Option<PieceView> {
    pieces.iter().copied().find(|p| p.coord == coord)
}

impl Transition {
    pub fn new(
        before: &[PieceView],
        after: &[PieceView],
        intent: ActionIntent,
        motion: Motion,
    ) -> Transition {
        let mut movers = Vec::new();
        let mut placed = None;
        let mut add = |from: Coord, to: Coord| {
            if let Some(piece) = piece_at(before, from) {
                movers.push(Mover { piece, from, to });
            }
        };
        match intent {
            ActionIntent::Move { from, to } => add(from, to),
            ActionIntent::Launch { piece, to, .. } => add(piece, to),
            ActionIntent::Swap { portal, target } => {
                add(portal, target);
                add(target, portal);
            }
            ActionIntent::SetupGem { coord, .. } => placed = Some(coord),
            ActionIntent::Fire { .. } | ActionIntent::Wave { .. } | ActionIntent::Sap { .. } => {}
        }
        // Whatever left the board and did not merely move is eliminated.
        let vanishing = before
            .iter()
            .copied()
            .filter(|p| !movers.iter().any(|m| m.from == p.coord) && !after.contains(p))
            .collect();
        Transition {
            after: after.to_vec(),
            movers,
            vanishing,
            placed,
            motion,
        }
    }

    /// The presentation of an action known only by what it did, as the
    /// computer's is: the GUI does not translate an engine `Action` into an
    /// intent (that mapping is the client's). A piece that left one square
    /// while one of its kind and side appeared on another has moved; any
    /// other departure is an elimination.
    pub fn between(before: &[PieceView], after: &[PieceView], motion: Motion) -> Transition {
        let mut arrivals: Vec<PieceView> = after
            .iter()
            .copied()
            .filter(|p| !before.contains(p))
            .collect();
        let mut movers = Vec::new();
        let mut vanishing = Vec::new();
        for piece in before.iter().copied().filter(|p| !after.contains(p)) {
            let arrival = arrivals
                .iter()
                .position(|a| a.kind == piece.kind && a.side == piece.side);
            match arrival {
                Some(i) => movers.push(Mover {
                    piece,
                    from: piece.coord,
                    to: arrivals.remove(i).coord,
                }),
                None => vanishing.push(piece),
            }
        }
        Transition {
            after: after.to_vec(),
            movers,
            vanishing,
            placed: None,
            motion,
        }
    }

    fn slide_s(&self) -> f32 {
        if self.movers.is_empty() {
            0.0
        } else {
            self.motion.slide_s
        }
    }

    fn consequence_s(&self) -> f32 {
        if self.vanishing.is_empty() {
            0.0
        } else {
            self.motion.consequence_s
        }
    }

    fn place_s(&self) -> f32 {
        if self.placed.is_some() {
            self.motion.place_s
        } else {
            0.0
        }
    }

    pub fn duration(&self) -> f32 {
        self.slide_s() + self.consequence_s() + self.place_s()
    }

    pub fn is_done(&self, t: f32) -> bool {
        t >= self.duration()
    }

    /// The sprites to draw `t` seconds in: fading pieces first, then pieces
    /// at rest, then movers on top.
    pub fn sprites(&self, t: f32) -> Vec<Sprite> {
        let slide = self.slide_s();
        let mut out = Vec::new();

        let fade = if self.consequence_s() > 0.0 {
            smoothstep((t - slide) / self.consequence_s())
        } else {
            1.0
        };
        for p in &self.vanishing {
            if let Some(at) = source(p.coord) {
                out.push(Sprite {
                    kind: p.kind,
                    side: p.side,
                    at,
                    alpha: 1.0 - fade,
                    scale: 1.0 - 0.15 * fade,
                });
            }
        }

        let pop = if self.place_s() > 0.0 {
            smoothstep(t / self.place_s())
        } else {
            1.0
        };
        for p in &self.after {
            let is_mover = self
                .movers
                .iter()
                .any(|m| m.to == p.coord && m.piece.kind == p.kind && m.piece.side == p.side);
            if is_mover {
                continue;
            }
            if let Some(at) = source(p.coord) {
                let scale = if self.placed == Some(p.coord) {
                    0.6 + 0.4 * pop
                } else {
                    1.0
                };
                out.push(Sprite {
                    kind: p.kind,
                    side: p.side,
                    at,
                    alpha: if self.placed == Some(p.coord) {
                        pop
                    } else {
                        1.0
                    },
                    scale,
                });
            }
        }

        let progress = if slide > 0.0 {
            smoothstep(t / slide)
        } else {
            1.0
        };
        for m in &self.movers {
            if let (Some(a), Some(b)) = (source(m.from), source(m.to)) {
                out.push(Sprite {
                    kind: m.piece.kind,
                    side: m.piece.side,
                    at: a + (b - a) * progress,
                    alpha: 1.0,
                    scale: 1.0,
                });
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use amalgam_engine::{PieceKind, Side};

    fn pv(x: i32, y: i32, kind: PieceKind, side: Side) -> PieceView {
        PieceView {
            coord: Coord::new(x, y),
            kind,
            side,
        }
    }

    #[test]
    fn a_move_slides_the_piece_from_origin_to_destination() {
        // MOV-07/12
        let ruby = pv(0, 0, PieceKind::Ruby, Side::Square);
        let moved = pv(1, 0, PieceKind::Ruby, Side::Square);
        let tr = Transition::new(
            &[ruby],
            &[moved],
            ActionIntent::Move {
                from: ruby.coord,
                to: moved.coord,
            },
            Motion::STANDARD,
        );
        let start = tr.sprites(0.0);
        let end = tr.sprites(tr.duration());
        assert_eq!(start.len(), 1);
        assert_eq!(start[0].at, source(ruby.coord).unwrap());
        assert_eq!(end[0].at, source(moved.coord).unwrap());
        assert!(tr.is_done(tr.duration()) && !tr.is_done(0.0));
    }

    #[test]
    fn eliminated_pieces_stay_through_the_slide_then_fade() {
        // MOV-10/11: move and consequence are one presented action.
        let ruby = pv(0, 0, PieceKind::Ruby, Side::Square);
        let victim = pv(3, 3, PieceKind::Pearl, Side::Circle);
        let moved = pv(1, 0, PieceKind::Ruby, Side::Square);
        let tr = Transition::new(
            &[ruby, victim],
            &[moved],
            ActionIntent::Move {
                from: ruby.coord,
                to: moved.coord,
            },
            Motion::STANDARD,
        );
        let victim_alpha = |t: f32| {
            tr.sprites(t)
                .iter()
                .find(|s| s.kind == PieceKind::Pearl)
                .map(|s| s.alpha)
        };
        assert_eq!(victim_alpha(0.0), Some(1.0));
        assert_eq!(victim_alpha(Motion::STANDARD.slide_s), Some(1.0));
        assert_eq!(victim_alpha(tr.duration()), Some(0.0));
    }

    #[test]
    fn instant_motion_finishes_immediately_with_the_final_position() {
        let ruby = pv(0, 0, PieceKind::Ruby, Side::Square);
        let moved = pv(1, 0, PieceKind::Ruby, Side::Square);
        let tr = Transition::new(
            &[ruby],
            &[moved],
            ActionIntent::Move {
                from: ruby.coord,
                to: moved.coord,
            },
            Motion::INSTANT,
        );
        assert!(tr.is_done(0.0));
        assert_eq!(tr.sprites(0.0)[0].at, source(moved.coord).unwrap());
    }

    #[test]
    fn a_placement_pops_the_new_piece_in() {
        // SET-05
        let gem = pv(2, 2, PieceKind::Jade, Side::Square);
        let tr = Transition::new(
            &[],
            &[gem],
            ActionIntent::SetupGem {
                kind: PieceKind::Jade,
                coord: gem.coord,
            },
            Motion::STANDARD,
        );
        assert!(tr.sprites(0.0)[0].alpha < 0.1);
        assert_eq!(tr.sprites(tr.duration())[0].alpha, 1.0);
    }
}
