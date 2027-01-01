//! Piece worth and launch-lane geometry. Every number here is a hand-set
//! starting guess, not a tuned weight.

use std::collections::{HashMap, VecDeque};
use std::sync::OnceLock;

use amalgam_engine::coord::DIRECTIONS;
use amalgam_engine::{Board, Coord, Piece, PieceKind, Rules, Side};

/// What losing a piece costs.
pub fn value(kind: PieceKind) -> f32 {
    match kind {
        PieceKind::Void => 450.0,    // the goal piece, amplifier, kills Portals
        PieceKind::Amalgam => 320.0, // half of every ability pair
        PieceKind::Pearl => 180.0,   // Wave: the widest defence
        PieceKind::Jade => 170.0,    // launch carrier
        PieceKind::Amber => 130.0,   // Sap
        PieceKind::Ruby => 110.0,    // Fire
        PieceKind::Portal => 90.0,   // beacon and shield; never counts for elimination
    }
}

fn cheb(a: Coord, b: Coord) -> i32 {
    (a.x - b.x).abs().max((a.y - b.y).abs())
}

/// Portal steps between golden squares (adjacent golden or a golden line).
pub(crate) fn portal_steps(board: &Board) -> &'static HashMap<(Coord, Coord), u8> {
    static TABLE: OnceLock<HashMap<(Coord, Coord), u8>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let golden: Vec<Coord> = (-12..=12)
            .flat_map(|x| (-12..=12).map(move |y| Coord::new(x, y)))
            .filter(|&at| board.is_golden(at))
            .collect();
        let mut table = HashMap::new();
        for &from in &golden {
            let mut seen: HashMap<Coord, u8> = HashMap::from([(from, 0)]);
            let mut queue = VecDeque::from([from]);
            while let Some(at) = queue.pop_front() {
                let d = seen[&at];
                let near = DIRECTIONS
                    .iter()
                    .map(|&dir| at.step(dir))
                    .filter(|&n| board.is_golden(n))
                    .chain(board.golden_line_neighbors(at).iter().copied());
                for n in near {
                    seen.entry(n).or_insert_with(|| {
                        queue.push_back(n);
                        d + 1
                    });
                }
            }
            table.extend(seen.into_iter().map(|(to, d)| ((from, to), d)));
        }
        table
    })
}

/// One way to win: two carriers on the pad squares, the Void on the slot
/// (walked there, or swapped onto a Portal there), then launch onto the goal.
#[derive(Debug, Clone, Copy)]
pub struct Lane {
    /// Rough number of own turns before the launch can be fired. 0 = now.
    pub turns: f32,
    pub pad: (Coord, Coord),
    pub slot: Coord,
}

/// The best lane in each of the eight directions into `side`'s goal, plus
/// plain walking distance. Empty once the Void is gone.
pub fn lanes(
    pieces: &HashMap<Coord, Piece>,
    rules: &Rules,
    board: &Board,
    side: Side,
) -> (Vec<Lane>, Option<f32>) {
    let goal = rules.goal_coord(side).expect("goal");
    let mut void = None;
    let mut carriers = Vec::new();
    let mut portals = Vec::new();
    for (&at, &p) in pieces {
        if p.side != side {
            continue;
        }
        match p.kind {
            PieceKind::Void => void = Some(at),
            PieceKind::Jade | PieceKind::Amalgam => carriers.push(at),
            PieceKind::Portal => portals.push(at),
            _ => {}
        }
    }
    let Some(void) = void else {
        return (Vec::new(), None);
    };
    carriers.sort_unstable();
    portals.sort_unstable();
    let steps = portal_steps(board);
    // A carrier advances about 3 squares a turn (nexus jumps and launches).
    let reach = |from: Coord, to: Coord| (cheb(from, to) as f32 / 3.0).ceil();
    let clear = |at: Coord| match pieces.get(&at) {
        None => 0.0,
        Some(p) if p.side == side && matches!(p.kind, PieceKind::Jade | PieceKind::Amalgam) => 0.0,
        Some(_) => 1.0,
    };

    let mut best = Vec::new();
    for dir in DIRECTIONS {
        let mut lane: Option<Lane> = None;
        for k in 1..=4 {
            let back = |m: i32| Coord::new(goal.x - m * dir.0, goal.y - m * dir.1);
            let (p1, p2, slot) = (back(k), back(k + 1), back(k + 2));
            if !(board.is_on_board(p1) && board.is_on_board(p2) && board.is_on_board(slot)) {
                continue;
            }
            let mut pair = f32::INFINITY;
            for &a in &carriers {
                for &b in &carriers {
                    if a != b {
                        pair = pair.min(reach(a, p1) + reach(b, p2));
                    }
                }
            }
            if !pair.is_finite() {
                continue;
            }
            // Getting the Void onto the slot.
            let mut s = if void == slot {
                0.0
            } else if cheb(void, slot) == 1 {
                0.5 // step on and launch in the same turn
            } else {
                1.0 + cheb(void, slot) as f32 / 1.5
            };
            if board.is_golden(slot) {
                let not_golden = if board.is_golden(void) { 0.0 } else { 1.0 };
                for &o in &portals {
                    if let Some(&d) = steps.get(&(o, slot)) {
                        s = s.min(d as f32 + not_golden);
                    }
                }
                // A Portal can be swapped onto any own golden piece.
                if !portals.is_empty()
                    && pieces
                        .get(&slot)
                        .is_some_and(|p| p.side == side && p.kind != PieceKind::Portal)
                {
                    s = s.min(1.0 + not_golden);
                }
            }
            if pieces.get(&slot).is_some_and(|p| p.side != side) {
                s += 1.5;
            }
            let turns = pair + clear(p1) + clear(p2) + s;
            if lane.map_or(true, |l| turns < l.turns) {
                lane = Some(Lane {
                    turns,
                    pad: (p1, p2),
                    slot,
                });
            }
        }
        best.extend(lane);
    }
    let walk = cheb(void, goal) as f32 + if pieces.contains_key(&goal) { 1.0 } else { 0.0 };
    (best, Some(walk))
}

fn lane_weight(turns: f32) -> f32 {
    match turns {
        t if t <= 0.5 => 1.0,
        t if t <= 1.5 => 0.45,
        t if t <= 2.5 => 0.20,
        t if t <= 3.5 => 0.09,
        t if t <= 4.5 => 0.04,
        t if t <= 6.0 => 0.015,
        _ => 0.0,
    }
}

/// How well placed `side` is to win by reaching the goal. Several open lanes
/// count for more than one (they cannot all be stopped).
pub fn attack_score(
    pieces: &HashMap<Coord, Piece>,
    rules: &Rules,
    board: &Board,
    side: Side,
) -> f32 {
    let (lanes, walk) = lanes(pieces, rules, board, side);
    let Some(walk) = walk else { return 0.0 };
    let lane_sum: f32 = lanes.iter().map(|l| lane_weight(l.turns)).sum();
    let nearest = lanes.iter().map(|l| l.turns).fold(walk, f32::min);
    600.0 * lane_sum + 400.0 * lane_weight(walk) - 12.0 * nearest.min(30.0)
}
