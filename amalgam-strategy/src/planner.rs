//! A bot that decides what it is building before it moves.
//!
//! A plan is a target formation: a few roles, each a set of squares and the
//! pieces that may fill it. Every turn all plans are re-scored against the
//! board and the bot keeps a main (attacking) plan, one side job, and any
//! finished defence. A win it can take or force is taken first. Otherwise,
//! with `search` above 0, `amalgam-ai`'s alpha-beta chooses the moves and
//! `eval.rs` scores its leaves by how far its plans and the opponent's have
//! got.
//!
//! With `search` at 0, or when the searched turn would repeat a position a
//! third time, the hand-written look ahead chooses: several of its own turns
//! with the opponent standing still, then a check of the first turn against
//! what the real opponent can do.
//!
//! Every number here is a hand-set starting guess.

use std::collections::{HashMap, HashSet};

use amalgam_ai::{search, Depth, SearchConfig};
use amalgam_engine::abilities::wave::WaveOption;
use amalgam_engine::coord::DIRECTIONS;
use amalgam_engine::{
    turn, Action, Board, Coord, GameState, Phase, Piece, PieceKind, Rules, SearchPosition, Side,
};

use crate::eval::{Goal, PlanEval};
use crate::knowledge::{attack_score, portal_steps, value};
use crate::record::{Intent, TurnChooser};
use crate::text::{c, fmt_c, letter};
use crate::turns::{danger_map, enumerate_turns, enumerate_turns_of, threats};
use crate::wins::{best_blow, forced_win_in_two, state_of, winning_turn};

use PieceKind::{Amalgam, Amber, Jade, Pearl, Portal, Ruby, Void};

const CARRIER: &[PieceKind] = &[Jade, Amalgam];
const BEACON: &[PieceKind] = &[Portal];
const GOAL_PIECE: &[PieceKind] = &[Void];
const WAVER: &[PieceKind] = &[Pearl, Amalgam];
const SAPPER: &[PieceKind] = &[Amber, Amalgam];
const GUNNER: &[PieceKind] = &[Ruby, Amalgam];
const RUBY: &[PieceKind] = &[Ruby];
const PEARL: &[PieceKind] = &[Pearl];
const AMBER: &[PieceKind] = &[Amber];
const HUNTER: &[PieceKind] = &[Ruby, Pearl, Amber, Jade, Amalgam];

/// Squares a piece covers in a turn when others help it along.
const PACE: f32 = 3.0;
/// The main plan is kept unless another beats it by this factor.
const COMMIT: f32 = 1.5;
/// Worth of a line that ends with a launch ready to fire.
const LAUNCH_READY: f32 = 200.0;
/// Turns without getting closer before a main plan is set aside, and for how
/// many turns it then stays out of favour.
const PATIENCE: u32 = 6;
const COOLING: u32 = 16;

/// Where pieces stand, readable without hashing: the search asks millions of
/// times.
#[derive(Clone)]
pub(crate) struct Grid([Option<Piece>; 625]);

impl Grid {
    pub(crate) fn new(pieces: &[(Coord, Piece)]) -> Self {
        let mut grid = Grid([None; 625]);
        for &(at, p) in pieces {
            grid.0[((at.x + 12) * 25 + at.y + 12) as usize] = Some(p);
        }
        grid
    }

    pub(crate) fn get(&self, at: Coord) -> Option<Piece> {
        if at.x.abs() > 12 || at.y.abs() > 12 {
            None
        } else {
            self.0[((at.x + 12) * 25 + at.y + 12) as usize]
        }
    }
}

fn mine_of(pieces: &[(Coord, Piece)], me: Side) -> Vec<(Coord, PieceKind)> {
    let mut mine: Vec<(Coord, PieceKind)> = pieces
        .iter()
        .filter(|(_, p)| p.side == me)
        .map(|(a, p)| (*a, p.kind))
        .collect();
    mine.sort_unstable_by_key(|(at, _)| *at);
    mine
}

fn material(pieces: &[(Coord, Piece)], me: Side) -> f32 {
    pieces
        .iter()
        .map(|(_, p)| {
            if p.side == me {
                value(p.kind)
            } else {
                -value(p.kind)
            }
        })
        .sum()
}

fn cheb(a: Coord, b: Coord) -> i32 {
    (a.x - b.x).abs().max((a.y - b.y).abs())
}

fn squares(board: &Board) -> impl Iterator<Item = Coord> + '_ {
    (-12..=12)
        .flat_map(|x| (-12..=12).map(move |y| c(x, y)))
        .filter(|&at| board.is_on_board(at))
}

#[derive(Clone)]
pub struct Role {
    pub kinds: &'static [PieceKind],
    pub spots: Vec<Coord>,
    /// How much the distance still to go counts. Below 1 the role is a helper,
    /// and the plan goes ahead without it if no piece is left to fill it.
    pub weight: f32,
    /// Moves with the group rather than holding a fixed post.
    pub travels: bool,
}

fn post(kinds: &'static [PieceKind], spots: Vec<Coord>) -> Role {
    Role {
        kinds,
        spots,
        weight: 1.0,
        travels: false,
    }
}

fn traveller(kinds: &'static [PieceKind], spots: Vec<Coord>) -> Role {
    Role {
        kinds,
        spots,
        weight: 1.0,
        travels: true,
    }
}

/// Helpers that travel with a plan. Pieces leapfrog by two launchers throwing
/// a third past them, and two Jades need a piece of another kind to form a
/// nexus, so a lone piece only crawls.
fn helpers(board: &Board, near: Coord) -> [Role; 2] {
    let spots: Vec<Coord> = squares(board)
        .filter(|&at| at != near && cheb(at, near) <= 3)
        .collect();
    [CARRIER, AMBER].map(|kinds| Role {
        kinds,
        spots: spots.clone(),
        weight: 0.3,
        travels: true,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Aim {
    Rush,
    Wave,
    Sap,
    Fire,
    Guard,
    Outpost,
    /// No launch possible any more: walk the Void in.
    March,
    /// Stand beside one enemy piece, which removes it.
    Hunt,
}

impl Aim {
    /// Defences and outposts are side jobs; the rest can lead.
    fn attacks(self) -> bool {
        !matches!(self, Aim::Guard | Aim::Outpost)
    }
}

#[derive(Clone)]
pub struct Plan {
    pub aim: Aim,
    pub roles: Vec<Role>,
    pub worth: f32,
    pub text: String,
    /// Enough to recognise the same plan next turn.
    pub key: (Aim, Coord, Coord),
}

impl Plan {
    /// What counts as "the same idea" when judging whether it is getting
    /// anywhere: shots and hunts move with their targets.
    fn family(&self) -> (Aim, Coord, Coord) {
        match self.aim {
            Aim::Rush => self.key,
            aim => (aim, c(0, 0), c(0, 0)),
        }
    }
}

/// How a plan stands: the piece chosen for each role and its target.
#[derive(Clone, Default)]
pub struct Fit {
    /// Squares still to cover, plus one for every role not yet filled.
    pub far: f32,
    /// (role number, piece now at, target square).
    pub places: Vec<(usize, Coord, Coord)>,
}

impl Fit {
    pub fn turns(&self) -> f32 {
        (self.far / PACE).ceil()
    }
}

pub(crate) fn distance(board: &Board, kind: PieceKind, from: Coord, to: Coord) -> f32 {
    if from == to {
        0.0
    } else if kind == Portal {
        portal_steps(board)
            .get(&(from, to))
            .map_or(14.0, |&s| (2.0 * f32::from(s)).min(14.0))
    } else {
        cheb(from, to) as f32
    }
}

/// A piece and the three squares of a role it would most like.
type Choice = (Coord, [(f32, Coord); 3]);

fn assign(
    roles: &[Role],
    choices: &[Vec<Choice>],
    role: usize,
    far: f32,
    places: &mut Vec<(usize, Coord, Coord)>,
    best: &mut Option<Fit>,
) {
    if best.as_ref().is_some_and(|b| far >= b.far) {
        return;
    }
    if role == roles.len() {
        *best = Some(Fit {
            far,
            places: places.clone(),
        });
        return;
    }
    let mut filled = false;
    for (at, near) in &choices[role] {
        if places.iter().any(|p| p.1 == *at) {
            continue;
        }
        let free = near
            .iter()
            .find(|(d, to)| d.is_finite() && !places.iter().any(|p| p.2 == *to));
        let Some(&(d, to)) = free else { continue };
        filled = true;
        places.push((role, *at, to));
        assign(roles, choices, role + 1, far + d, places, best);
        places.pop();
    }
    if !filled && roles[role].weight < 1.0 {
        assign(roles, choices, role + 1, far, places, best);
    }
}

/// The cheapest way to hand the plan's roles to different pieces.
fn fit(
    board: &Board,
    plan: &Plan,
    grid: &Grid,
    mine: &[(Coord, PieceKind)],
    me: Side,
    taken: &[Coord],
) -> Option<Fit> {
    let choices: Vec<Vec<Choice>> = plan
        .roles
        .iter()
        .map(|role| {
            mine.iter()
                .filter(|(at, kind)| role.kinds.contains(kind) && !taken.contains(at))
                .map(|&(at, kind)| {
                    let mut near = [(f32::INFINITY, at); 3];
                    for &to in &role.spots {
                        let mut d = distance(board, kind, at, to);
                        if d > 0.0 {
                            d += 1.0
                                + match grid.get(to) {
                                    Some(p) if p.side != me => 3.0,
                                    Some(_) => 1.0,
                                    None => 0.0,
                                };
                        }
                        d *= role.weight;
                        if d < near[2].0 {
                            near[2] = (d, to);
                            if near[2].0 < near[1].0 {
                                near.swap(1, 2);
                            }
                            if near[1].0 < near[0].0 {
                                near.swap(0, 1);
                            }
                        }
                    }
                    (at, near)
                })
                .collect()
        })
        .collect();
    let mut best = None;
    assign(&plan.roles, &choices, 0, 0.0, &mut Vec::new(), &mut best);
    best
}

/// Two carriers on a launch pad into the goal and a Portal waiting on the slot
/// behind them for the Void to swap with.
fn rush_plans(rules: &Rules, board: &Board, me: Side) -> Vec<Plan> {
    let goal = rules.goal_coord(me).expect("goal");
    let golden: Vec<Coord> = squares(board).filter(|&at| board.is_golden(at)).collect();
    let mut out = Vec::new();
    for dir in DIRECTIONS {
        for k in 1..=4 {
            let back = |m: i32| c(goal.x - m * dir.0, goal.y - m * dir.1);
            let (near, far, slot) = (back(k), back(k + 1), back(k + 2));
            let on = [near, far, slot].iter().all(|&at| board.is_on_board(at));
            if !on || !board.is_golden(slot) {
                continue;
            }
            let mut roles = vec![
                traveller(CARRIER, vec![far]),
                traveller(CARRIER, vec![near]),
                post(BEACON, vec![slot]),
                post(GOAL_PIECE, golden.clone()),
            ];
            roles.extend(helpers(board, far));
            out.push(Plan {
                aim: Aim::Rush,
                roles,
                worth: 1000.0,
                text: format!(
                    "Rush: launchers to {} and {}, a Portal to {}, then swap the Void in and launch at the goal",
                    fmt_c(far),
                    fmt_c(near),
                    fmt_c(slot)
                ),
                key: (Aim::Rush, far, slot),
            });
        }
    }
    out
}

/// Formations that would remove enemy pieces where they stand now.
fn strike_plans(
    pieces: &[(Coord, Piece)],
    grid: &Grid,
    rules: &Rules,
    board: &Board,
    me: Side,
) -> Vec<Plan> {
    let home = rules.goal_coord(me.opposite()).expect("goal");
    let mut enemy: Vec<(Coord, PieceKind)> = pieces
        .iter()
        .filter(|(_, p)| p.side != me && p.kind != Portal)
        .map(|(a, p)| (*a, p.kind))
        .collect();
    enemy.sort_unstable_by_key(|(at, _)| *at);
    let foe = |at: Coord| grid.get(at).filter(|p| p.side != me && p.kind != Portal);
    let mut out = Vec::new();
    // Wave: a fan in front of an adjacent Pearl/Amalgam pair.
    // Fire: the first enemy on a ray from an adjacent Ruby/Amalgam pair.
    for origin in squares(board) {
        for direction in DIRECTIONS {
            let behind = c(origin.x - direction.0, origin.y - direction.1);
            if !board.is_on_board(behind) || foe(origin).is_some() || foe(behind).is_some() {
                continue;
            }
            let wave = WaveOption {
                pair: (behind, origin),
                direction,
                amplified: false,
                targets: Vec::new(),
            };
            let hit: Vec<Piece> = wave
                .area(rules, board)
                .into_iter()
                .filter_map(foe)
                .collect();
            let worth: f32 = hit.iter().map(|p| value(p.kind)).sum();
            if worth >= 240.0 {
                let mut roles = vec![
                    traveller(WAVER, vec![behind]),
                    traveller(WAVER, vec![origin]),
                ];
                roles.extend(helpers(board, origin));
                out.push(Plan {
                    aim: Aim::Wave,
                    roles,
                    worth,
                    text: format!(
                        "Wave: Pearls to {} and {} to clear {} pieces",
                        fmt_c(behind),
                        fmt_c(origin),
                        hit.len()
                    ),
                    key: (Aim::Wave, behind, origin),
                });
            }
            let mut at = origin;
            for _ in 0..6 {
                at = c(at.x + direction.0, at.y + direction.1);
                if !board.is_on_board(at) {
                    break;
                }
                let Some(p) = grid.get(at) else { continue };
                if p.side == me {
                    continue;
                }
                if p.kind != Portal && value(p.kind) >= 300.0 {
                    out.push(Plan {
                        aim: Aim::Fire,
                        roles: vec![post(GUNNER, vec![behind]), post(GUNNER, vec![origin])],
                        worth: 0.8 * value(p.kind),
                        text: format!(
                            "Fire: Rubies to {} and {}, aimed at {}{}",
                            fmt_c(behind),
                            fmt_c(origin),
                            letter(p),
                            fmt_c(at)
                        ),
                        key: (Aim::Fire, behind, origin),
                    });
                }
                break;
            }
        }
    }
    // Sap: an Amber and its partner on one line, enemies between them.
    for axis in [(1, 0), (0, 1), (1, 1), (1, -1)] {
        let line_of = |at: Coord| match axis {
            (1, 0) => at.y,
            (0, 1) => at.x,
            (1, 1) => at.x - at.y,
            _ => at.x + at.y,
        };
        let along = |at: Coord| if axis == (0, 1) { at.y } else { at.x };
        let square_at = |line: i32, t: i32| match axis {
            (1, 0) => c(t, line),
            (0, 1) => c(line, t),
            (1, 1) => c(t, t - line),
            _ => c(t, line - t),
        };
        let mut lines: Vec<i32> = enemy.iter().map(|e| line_of(e.0)).collect();
        lines.sort_unstable();
        lines.dedup();
        for line in lines {
            let on_line = || enemy.iter().filter(|e| line_of(e.0) == line);
            let total: f32 = on_line().map(|e| value(e.1)).sum();
            if total < 240.0 {
                continue;
            }
            let first = on_line().map(|e| along(e.0)).min().unwrap_or(0);
            let last = on_line().map(|e| along(e.0)).max().unwrap_or(0);
            let side = |range: std::ops::Range<i32>| -> Vec<Coord> {
                range
                    .map(|t| square_at(line, t))
                    .filter(|&at| board.is_on_board(at) && foe(at).is_none())
                    .collect()
            };
            let (low, high) = (side(-12..first), side(last + 1..13));
            if low.is_empty() || high.is_empty() {
                continue;
            }
            // The end further from home has to be travelled to.
            let entry = |spots: &[Coord]| {
                *spots
                    .iter()
                    .min_by_key(|&&at| cheb(at, home))
                    .unwrap_or(&home)
            };
            let (deep, back) = if cheb(entry(&low), home) > cheb(entry(&high), home) {
                (low, high)
            } else {
                (high, low)
            };
            let target = entry(&deep);
            let mut roles = vec![traveller(SAPPER, deep), post(SAPPER, back)];
            roles.extend(helpers(board, target));
            out.push(Plan {
                aim: Aim::Sap,
                roles,
                worth: total - 65.0,
                text: format!(
                    "Sap: an Amber and a partner either side of {}..{} ({} pieces between)",
                    fmt_c(square_at(line, first)),
                    fmt_c(square_at(line, last)),
                    on_line().count()
                ),
                key: (Aim::Sap, c(axis.0, axis.1), c(line, 0)),
            });
        }
    }
    out
}

/// The plans for when pieces are running out.
fn endgame_plans(pieces: &[(Coord, Piece)], rules: &Rules, board: &Board, me: Side) -> Vec<Plan> {
    let goal = rules.goal_coord(me).expect("goal");
    let carriers = pieces
        .iter()
        .filter(|(_, p)| p.side == me && CARRIER.contains(&p.kind))
        .count();
    let mut enemy: Vec<(Coord, PieceKind)> = pieces
        .iter()
        .filter(|(_, p)| p.side != me && p.kind != Portal)
        .map(|(a, p)| (*a, p.kind))
        .collect();
    enemy.sort_unstable_by_key(|(at, _)| *at);
    let mut out = Vec::new();
    if carriers < 2 {
        let near: Vec<Coord> = squares(board)
            .filter(|&at| board.is_golden(at) && at != goal && cheb(at, goal) <= 3)
            .collect();
        let mut roles = vec![traveller(GOAL_PIECE, vec![goal]), post(BEACON, near)];
        roles.extend(helpers(board, goal));
        out.push(Plan {
            aim: Aim::March,
            roles,
            worth: 900.0,
            text: "March: walk the Void to the goal with an escort, a Portal ahead to swap with"
                .to_owned(),
            key: (Aim::March, goal, goal),
        });
    }
    // Early on hunting is only a fallback; it matters once a launch is gone or
    // the enemy is thin enough to be wiped out.
    let keen = if carriers < 2 || enemy.len() <= 6 {
        1.0
    } else {
        0.4
    };
    for &(at, kind) in &enemy {
        let beside: Vec<Coord> = DIRECTIONS
            .iter()
            .map(|&d| at.step(d))
            .filter(|&s| board.is_on_board(s))
            .collect();
        let mut roles = vec![traveller(HUNTER, beside)];
        roles.extend(helpers(board, at));
        out.push(Plan {
            aim: Aim::Hunt,
            roles,
            worth: keen * value(kind),
            text: format!("Hunt: get a piece beside the {kind:?} on {}", fmt_c(at)),
            key: (Aim::Hunt, at, at),
        });
    }
    out
}

/// Adjacent pairs near my home whose lines of fire cross the most of the
/// squares an enemy needs for a launch.
fn guard_posts(rules: &Rules, board: &Board, me: Side) -> Vec<(Coord, Coord)> {
    let home = rules.goal_coord(me.opposite()).expect("goal");
    let mut needed = HashSet::new();
    for dir in DIRECTIONS {
        for m in 1..=4 {
            needed.insert(c(home.x - m * dir.0, home.y - m * dir.1));
        }
    }
    let near: Vec<Coord> = squares(board)
        .filter(|&at| at != home && cheb(at, home) <= 5)
        .collect();
    let covered = |from: Coord, seen: &mut HashSet<Coord>| {
        for dir in DIRECTIONS {
            for m in 1..=6 {
                let at = c(from.x + m * dir.0, from.y + m * dir.1);
                if needed.contains(&at) {
                    seen.insert(at);
                }
            }
        }
    };
    let mut posts = Vec::new();
    for &a in &near {
        for &b in &near {
            if a < b && a.is_adjacent(b) {
                let mut seen = HashSet::new();
                covered(a, &mut seen);
                covered(b, &mut seen);
                posts.push((seen.len(), a, b));
            }
        }
    }
    posts.sort_by(|x, y| y.0.cmp(&x.0).then((x.1, x.2).cmp(&(y.1, y.2))));
    posts.into_iter().take(12).map(|p| (p.1, p.2)).collect()
}

fn side_jobs(
    pieces: &[(Coord, Piece)],
    rules: &Rules,
    board: &Board,
    me: Side,
    posts: &[(Coord, Coord)],
) -> Vec<Plan> {
    let map: HashMap<Coord, Piece> = pieces.iter().copied().collect();
    let urgency = (attack_score(&map, rules, board, me.opposite()) / 600.0).clamp(0.0, 1.0);
    let mut out = Vec::new();
    for &(a, b) in posts {
        for (kinds, name) in [(RUBY, "Rubies"), (PEARL, "Pearls")] {
            out.push(Plan {
                aim: Aim::Guard,
                roles: vec![post(kinds, vec![a]), post(kinds, vec![b])],
                worth: 220.0 + 400.0 * urgency,
                text: format!(
                    "Guard: {name} to {} and {} to cover my goal",
                    fmt_c(a),
                    fmt_c(b)
                ),
                key: (Aim::Guard, a, b),
            });
        }
    }
    // Portals on the outer choke points of the far half.
    let up = if me == Side::Square { 1 } else { -1 };
    let flank = |x: i32| vec![c(8 * x, 3 * up), c(9 * x, 8 * up), c(11 * x, 5 * up)];
    out.push(Plan {
        aim: Aim::Outpost,
        roles: vec![post(BEACON, flank(-1)), post(BEACON, flank(1))],
        worth: 320.0,
        text: "Outposts: a Portal to the choke points on each flank".to_owned(),
        key: (Aim::Outpost, c(0, 0), c(0, up)),
    });
    out
}

/// How far each travelling piece has strayed from the rest of its group.
pub(crate) fn straggle(group: &[Coord]) -> f32 {
    group
        .iter()
        .map(|&a| {
            group
                .iter()
                .filter(|&&b| b != a)
                .map(|&b| (cheb(a, b) - 1).max(0))
                .min()
                .unwrap_or(0) as f32
        })
        .sum()
}

/// How many squares nearer `to` a nexus jump from `at` would get right now.
pub(crate) fn nexus_reach(grid: &Grid, board: &Board, at: Coord, to: Coord) -> f32 {
    let link = |a: Coord| {
        grid.get(a)
            .filter(|p| matches!(p.kind, Jade | Amber | Amalgam))
    };
    let mut best = cheb(at, to);
    for first in DIRECTIONS {
        let one = at.step(first);
        let Some(p) = link(one) else { continue };
        for second in DIRECTIONS {
            let two = one.step(second);
            if two == at || link(two).map_or(true, |q| q == p) {
                continue;
            }
            for from in [one, two] {
                for third in DIRECTIONS {
                    let landing = from.step(third);
                    if board.is_on_board(landing) && grid.get(landing).is_none() {
                        best = best.min(cheb(landing, to));
                    }
                }
            }
        }
    }
    (cheb(at, to) - best) as f32
}

#[derive(Debug, Clone, Copy)]
pub struct PlannerConfig {
    /// My own turns looked ahead.
    pub depth: u32,
    /// Lines kept at each step.
    pub width: usize,
    /// How much of the opponent's best immediate capture is subtracted.
    pub hanging: f32,
    /// Turns for amalgam-ai's search to look ahead under the plan. 0 leaves
    /// the moves to the hand-written checks.
    pub search: u32,
}

impl Default for PlannerConfig {
    fn default() -> Self {
        PlannerConfig {
            depth: 6,
            width: 48,
            hanging: 0.9,
            search: 0,
        }
    }
}

/// Squares where the opponent could take a piece next turn.
struct Danger {
    pieces: HashSet<Coord>,
    portals: HashSet<Coord>,
}

impl Danger {
    fn holds(&self, kind: PieceKind, at: Coord) -> bool {
        if kind == Portal {
            self.portals.contains(&at)
        } else {
            self.pieces.contains(&at)
        }
    }
}

/// A line of the hand-written look ahead: its score, the turn that started it
/// and the position it has reached.
type Line = (f32, usize, Vec<(Coord, Piece)>);

struct Chosen {
    plan: Plan,
    fit: Fit,
    weight: f32,
}

#[derive(Debug, Clone)]
pub struct PlannerBot {
    pub config: PlannerConfig,
    rng: u64,
    seen: HashMap<Vec<(Coord, Piece)>, u32>,
    posts: Option<Vec<(Coord, Coord)>>,
    main: Option<(Aim, Coord, Coord)>,
    side: Option<(Aim, Coord, Coord)>,
    /// Closest the main plan's family has come, turns since it last got
    /// closer, and which family that is.
    progress: (f32, u32, Option<(Aim, Coord, Coord)>),
    /// Plans that stalled, with the turns left before they count fully again.
    cooling: HashMap<(Aim, Coord, Coord), u32>,
    /// Picks the plans the opponent is taken to be following.
    shadow: Option<Box<PlannerBot>>,
}

impl PlannerBot {
    pub fn new(config: PlannerConfig, seed: u64) -> Self {
        PlannerBot {
            config,
            rng: seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1,
            seen: HashMap::new(),
            posts: None,
            main: None,
            side: None,
            progress: (f32::INFINITY, 0, None),
            cooling: HashMap::new(),
            shadow: None,
        }
    }

    fn jitter(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng % 1000) as f32 / 1000.0 * 3.0
    }

    /// The main plan (first, if there is one), a side job, and any finished
    /// defence worth holding.
    fn choose_plans(
        &mut self,
        pieces: &[(Coord, Piece)],
        rules: &Rules,
        board: &Board,
        me: Side,
        danger: &Danger,
    ) -> Vec<Chosen> {
        let posts = self
            .posts
            .get_or_insert_with(|| guard_posts(rules, board, me))
            .clone();
        let grid = Grid::new(pieces);
        let mine = mine_of(pieces, me);
        let mut plans = rush_plans(rules, board, me);
        plans.extend(strike_plans(pieces, &grid, rules, board, me));
        plans.extend(side_jobs(pieces, rules, board, me, &posts));
        plans.extend(endgame_plans(pieces, rules, board, me));

        self.cooling.retain(|_, left| {
            *left -= 1;
            *left > 0
        });
        let cooling: HashSet<(Aim, Coord, Coord)> = self.cooling.keys().copied().collect();
        // What a plan is worth, given how long it takes and how exposed it is.
        let rate = |plan: &Plan, f: &Fit, kept: bool| {
            let turns = f.turns();
            // Danger seen now says much about next turn, little about later.
            let penalty = if turns <= 2.0 { 0.45 } else { 0.85 };
            let safety: f32 = f
                .places
                .iter()
                .filter(|p| danger.holds(plan.roles[p.0].kinds[0], p.2))
                .map(|_| penalty)
                .product();
            let fade: f32 = match plan.aim {
                // The enemy will not stand still to be shot.
                Aim::Wave | Aim::Sap | Aim::Fire if turns > 5.0 => 0.0,
                Aim::Wave | Aim::Sap | Aim::Fire => 0.74,
                Aim::Hunt => 0.8,
                _ => 0.86,
            };
            let stalled = if cooling.contains(&plan.family()) {
                0.3
            } else {
                1.0
            };
            plan.worth * safety * stalled * fade.powf(turns) * if kept { 1.35 } else { 1.0 }
        };

        let mut chosen: Vec<Chosen> = Vec::new();
        let mut taken: Vec<Coord> = Vec::new();
        // Finished defences and outposts stay put.
        let mut used: Vec<Aim> = Vec::new();
        for plan in plans.iter().filter(|p| !p.aim.attacks()) {
            if used.contains(&plan.aim) {
                continue;
            }
            if let Some(f) = fit(board, plan, &grid, &mine, me, &taken) {
                if f.far == 0.0 {
                    used.push(plan.aim);
                    taken.extend(f.places.iter().map(|p| p.1));
                    chosen.push(Chosen {
                        plan: plan.clone(),
                        fit: f,
                        weight: 0.5,
                    });
                }
            }
        }
        for leading in [true, false] {
            let (previous, stick) = if leading {
                (self.main, COMMIT)
            } else {
                (self.side, 1.35)
            };
            let mut best: Option<(f32, usize, Fit)> = None;
            for (i, plan) in plans.iter().enumerate() {
                if used.contains(&plan.aim) || (leading && !plan.aim.attacks()) {
                    continue;
                }
                let Some(f) = fit(board, plan, &grid, &mine, me, &taken) else {
                    continue;
                };
                // A formation already in place has nothing left to build.
                if f.far == 0.0 || (!leading && plan.aim.attacks() && f.turns() > 2.0) {
                    continue;
                }
                let kept = previous == Some(plan.key);
                let score = rate(plan, &f, false) * if kept { stick } else { 1.0 };
                if score > 0.0 && best.as_ref().map_or(true, |b| score > b.0) {
                    best = Some((score, i, f));
                }
            }
            let key = best.as_ref().map(|b| plans[b.1].key);
            if leading {
                self.main = key;
            } else {
                self.side = key;
            }
            let Some((_, i, f)) = best else { continue };
            // A cheap side job is worth a turn as much as the main plan is.
            let weight = if leading {
                1.0
            } else if f.turns() <= 3.0 {
                0.8
            } else {
                0.5
            };
            if leading {
                let family = plans[i].family();
                if self.progress.2 != Some(family) || f.far < self.progress.0 - 2.0 {
                    self.progress = (f.far, 0, Some(family));
                } else {
                    self.progress.1 += 1;
                    if self.progress.1 >= PATIENCE {
                        self.cooling.insert(family, COOLING);
                        self.main = None;
                        self.progress = (f32::INFINITY, 0, None);
                    }
                }
            }
            used.push(plans[i].aim);
            taken.extend(f.places.iter().map(|p| p.1));
            chosen.push(Chosen {
                plan: plans[i].clone(),
                fit: f,
                weight,
            });
        }
        // The main plan goes first: the deep search is for it.
        chosen.sort_by(|a, b| {
            b.plan
                .aim
                .attacks()
                .cmp(&a.plan.aim.attacks())
                .then(b.weight.total_cmp(&a.weight))
        });
        chosen
    }

    /// The whole turn for the side to move, with what it is for.
    pub fn choose_turn(
        &mut self,
        state: &GameState,
        rules: &Rules,
        board: &Board,
    ) -> (Vec<Action>, Intent) {
        let me = state.current_side();
        let note = |text: &str| Intent {
            note: text.to_owned(),
        };
        if let Some(win) = winning_turn(state, rules, board) {
            return (win, note("wins now"));
        }
        if let Some(turn) = forced_win_in_two(state, rules, board) {
            return (turn, note("forced win in two"));
        }
        // The state keeps its pieces in a hash map; sorted, the same position
        // always gets the same turn.
        let mut pieces: Vec<(Coord, Piece)> =
            state.pieces().iter().map(|(a, p)| (*a, *p)).collect();
        pieces.sort_by_key(|(at, _)| (at.x, at.y));
        let under_attack = threats(state, rules, board, me.opposite()).killable;
        let reachable = |kind| -> HashSet<Coord> {
            danger_map(state, rules, board, me.opposite(), kind)
                .into_keys()
                .chain(under_attack.keys().copied())
                .collect()
        };
        let danger = Danger {
            pieces: reachable(Jade),
            portals: reachable(Portal),
        };
        let chosen = self.choose_plans(&pieces, rules, board, me, &danger);
        if self.config.search > 0 {
            if let Some(turn) = self.search_turn(state, rules, board, &pieces, &chosen) {
                return (turn, intent_of(&chosen));
            }
        }
        let start = material(&pieces, me);

        // How far along one plan a position is.
        let advance =
            |grid: &Grid, mine: &[(Coord, PieceKind)], x: &Chosen, taken: &mut Vec<Coord>| -> f32 {
                let Some(f) = fit(board, &x.plan, grid, mine, me, taken) else {
                    return -x.weight * 400.0;
                };
                let mut score = -x.weight * 12.0 * f.far;
                let mut group = Vec::with_capacity(f.places.len());
                for &(r, at, to) in &f.places {
                    let role = &x.plan.roles[r];
                    if role.travels {
                        group.push(at);
                        if at != to {
                            score += x.weight
                                * role.weight
                                * 5.0
                                * nexus_reach(grid, board, at, to).min(4.0);
                        }
                    }
                    taken.push(at);
                }
                if f.far > 0.0 {
                    score -= x.weight * 7.0 * straggle(&group);
                }
                score
            };
        // What a position wins or risks, whatever the plan.
        let exposed = |after: &[(Coord, Piece)], mine: &[(Coord, PieceKind)], depth: u32| -> f32 {
            let gain = material(after, me) - start;
            // Pieces taken later in a line may well have moved by then.
            let mut score = if depth == 1 { gain } else { 0.4 * gain };
            let caution = if depth == 1 { 0.4 } else { 0.15 };
            for &(at, kind) in mine {
                if danger.holds(kind, at) {
                    score -= caution * value(kind);
                }
            }
            score
        };

        let Ok(mut pos) = SearchPosition::new(state, rules, board) else {
            return (Vec::new(), note("no turn"));
        };
        let turns = enumerate_turns(&mut pos);
        let mut best: Vec<f32> = Vec::with_capacity(turns.len());
        // What each first turn does for the other plans, carried down its line.
        let mut aside: Vec<f32> = Vec::with_capacity(turns.len());
        let mut beam: Vec<Line> = Vec::new();
        for (i, turn) in turns.iter().enumerate() {
            let grid = Grid::new(&turn.pieces);
            let mine = mine_of(&turn.pieces, me);
            let mut taken = Vec::new();
            let mut scores = chosen.iter().map(|x| advance(&grid, &mine, x, &mut taken));
            let main = scores.next().unwrap_or(0.0);
            let others: f32 = scores.sum();
            let score = match turn.win {
                Some(w) if w.winner == me => 6000.0,
                Some(_) => -1.0e6,
                None => main + others + exposed(&turn.pieces, &mine, 1),
            };
            best.push(score);
            aside.push(others);
            if turn.win.is_none() {
                beam.push((score, i, turn.pieces.clone()));
            }
        }
        for depth in 2..=self.config.depth {
            let Some(x) = chosen.first().filter(|x| x.plan.aim.attacks()) else {
                break;
            };
            beam.sort_by(|a, b| b.0.total_cmp(&a.0));
            let mut per_first: HashMap<usize, usize> = HashMap::new();
            beam.retain(|(_, first, _)| {
                let n = per_first.entry(*first).or_default();
                *n += 1;
                *n <= 4
            });
            beam.truncate(self.config.width);
            let mut next = Vec::new();
            for (_, first, at) in &beam {
                let grid = Grid::new(at);
                let mine = mine_of(at, me);
                // Only the main plan's pieces and the launchers move from here.
                let mut movers: Vec<Coord> = fit(board, &x.plan, &grid, &mine, me, &[])
                    .map_or_else(Vec::new, |f| f.places.iter().map(|p| p.1).collect());
                movers.extend(
                    mine.iter()
                        .filter(|(_, k)| matches!(k, Jade | Amber | Amalgam))
                        .map(|p| p.0),
                );
                let again =
                    GameState::from_position(board, at.iter().copied(), me).expect("position");
                let Ok(mut pos) = SearchPosition::new(&again, rules, board) else {
                    continue;
                };
                for turn in enumerate_turns_of(&mut pos, &movers) {
                    let finished = match turn.win {
                        // Holding the opponent still, a win here only means the
                        // formation works if nobody answers it. They will.
                        Some(w) if w.winner == me => true,
                        Some(_) => continue,
                        None => false,
                    };
                    let grid = Grid::new(&turn.pieces);
                    let mine = mine_of(&turn.pieces, me);
                    let score = advance(&grid, &mine, x, &mut Vec::new())
                        + aside[*first]
                        + exposed(&turn.pieces, &mine, depth)
                        - 6.0 * (depth - 1) as f32
                        + if finished {
                            LAUNCH_READY * 0.7f32.powi(depth as i32 - 2)
                        } else {
                            0.0
                        };
                    best[*first] = best[*first].max(score);
                    if !finished {
                        next.push((score, *first, turn.pieces));
                    }
                }
            }
            beam = next;
        }

        // Now let the real opponent answer the most promising first turns.
        let mut order: Vec<usize> = (0..turns.len()).collect();
        order.sort_by(|&a, &b| best[b].total_cmp(&best[a]));
        // A threatened piece or launch must be answered, however little the
        // answer does for the plan: then every turn is a candidate.
        let theirs = GameState::from_position(board, pieces.iter().copied(), me.opposite())
            .expect("position");
        let threatened = winning_turn(&theirs, rules, board).is_some();
        if !threatened && under_attack.is_empty() {
            order.truncate(30);
        }
        let home = rules.goal_coord(me.opposite()).expect("goal");
        let mut scored: Vec<Line> = Vec::new();
        for i in order {
            let turn = &turns[i];
            let after: HashMap<Coord, Piece> = turn.pieces.iter().copied().collect();
            let (risk, loses) = if turn.win.is_some() {
                (0.0, false)
            } else {
                best_blow(&state_of(board, turn, me.opposite()), rules, board)
            };
            let mut key = turn.pieces.clone();
            key.sort_by_key(|(at, _)| (at.x, at.y));
            let repeats = *self.seen.get(&key).unwrap_or(&0) as f32;
            let guarded = after.get(&home).is_some_and(|p| p.side == me);
            let score = best[i]
                - self.config.hanging * risk
                - 0.5 * attack_score(&after, rules, board, me.opposite()).max(0.0)
                + if guarded { 40.0 } else { 0.0 }
                - 90.0 * repeats
                + self.jitter()
                - if loses { 1.0e6 } else { 0.0 };
            scored.push((score, i, key));
        }
        scored.sort_by(|a, b| b.0.total_cmp(&a.0));
        let exposes = |i: usize| {
            forced_win_in_two(&state_of(board, &turns[i], me.opposite()), rules, board).is_some()
        };
        let mut picked = (0..scored.len())
            .find(|&n| scored[n].0 > -5.0e5 && !exposes(scored[n].1))
            .map(|n| scored[n].1);
        if picked.is_none() {
            // Every candidate gives the game away: go through the rest.
            let mut rest: Vec<usize> = (0..turns.len())
                .filter(|&i| turns[i].win.is_none() && !scored.iter().any(|s| s.1 == i))
                .collect();
            rest.sort_by(|&a, &b| best[b].total_cmp(&best[a]));
            picked = rest.into_iter().find(|&i| {
                winning_turn(&state_of(board, &turns[i], me.opposite()), rules, board).is_none()
                    && !exposes(i)
            });
        }
        let Some(i) = picked.or_else(|| scored.first().map(|s| s.1)) else {
            return (Vec::new(), note("no turn"));
        };
        let mut key = turns[i].pieces.clone();
        key.sort_by_key(|(at, _)| (at.x, at.y));
        *self.seen.entry(key).or_insert(0) += 1;

        (turns[i].actions.clone(), intent_of(&chosen))
    }

    /// The turn amalgam-ai's search picks when the leaves are scored by the
    /// plans. None if it would repeat a position for the third time, so that
    /// the hand-written choice (which avoids repeats) takes over.
    fn search_turn(
        &mut self,
        state: &GameState,
        rules: &Rules,
        board: &Board,
        pieces: &[(Coord, Piece)],
        chosen: &[Chosen],
    ) -> Option<Vec<Action>> {
        let me = state.current_side();
        let under_attack = threats(state, rules, board, me).killable;
        let reachable = |kind| -> HashSet<Coord> {
            danger_map(state, rules, board, me, kind)
                .into_keys()
                .chain(under_attack.keys().copied())
                .collect()
        };
        let danger = Danger {
            pieces: reachable(Jade),
            portals: reachable(Portal),
        };
        let config = self.config;
        let shadow = self
            .shadow
            .get_or_insert_with(|| Box::new(PlannerBot::new(config, 0)));
        let theirs = shadow.choose_plans(pieces, rules, board, me.opposite(), &danger);
        let eval = PlanEval {
            me,
            mine: goals_of(chosen),
            theirs: goals_of(&theirs),
        };

        let depth = Depth::new(self.config.search)?;
        let mut now = state.clone();
        let mut actions = Vec::new();
        while now.phase() == Phase::Playing && now.current_side() == me {
            let mut pos = SearchPosition::new(&now, rules, board).ok()?;
            let action = search(&mut pos, &eval, SearchConfig::new(depth))
                .ok()?
                .best_action?;
            turn::apply_action(&mut now, rules, board, me, action.clone()).ok()?;
            actions.push(action);
        }
        let mut key: Vec<(Coord, Piece)> = now.pieces().iter().map(|(a, p)| (*a, *p)).collect();
        key.sort_by_key(|(at, _)| (at.x, at.y));
        let times = self.seen.entry(key).or_insert(0);
        if *times >= 2 {
            return None;
        }
        *times += 1;
        Some(actions)
    }
}

/// The squares the chosen plans want filled, heaviest first.
fn goals_of(chosen: &[Chosen]) -> Vec<Vec<Goal>> {
    chosen
        .iter()
        .map(|x| {
            let mut goals: Vec<Goal> = x
                .fit
                .places
                .iter()
                .map(|&(r, _, spot)| {
                    let role = &x.plan.roles[r];
                    Goal {
                        kinds: role.kinds,
                        spot,
                        weight: x.weight * role.weight,
                        travels: role.travels,
                    }
                })
                .collect();
            goals.sort_by(|a, b| b.weight.total_cmp(&a.weight));
            goals
        })
        .collect()
}

/// What the plans say, and how far off each is.
fn intent_of(chosen: &[Chosen]) -> Intent {
    let parts: Vec<String> = chosen
        .iter()
        .map(|x| {
            let done = x.fit.far == 0.0;
            let label = if done {
                "holding"
            } else if x.weight >= 1.0 {
                "PLAN"
            } else {
                "also"
            };
            let about = if done {
                String::new()
            } else {
                format!(" (~{} turns)", x.fit.turns())
            };
            format!("{label} {}{about}", x.plan.text)
        })
        .collect();
    Intent {
        note: parts.join(" | "),
    }
}

impl TurnChooser for PlannerBot {
    fn turn(&mut self, state: &GameState, rules: &Rules, board: &Board) -> (Vec<Action>, Intent) {
        self.choose_turn(state, rules, board)
    }
}
