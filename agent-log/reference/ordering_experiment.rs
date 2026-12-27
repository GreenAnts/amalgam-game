//! A move-ordering ablation on the checked-in search API: an experiment, not production code.
//!
//! This is a port of the outside review's `xsearch_experiment.rs` onto `SearchPosition`'s listed
//! fast path (`list_legal_actions` / `apply_listed`), written to check that review's numbers and to
//! give Gate 4 reference node counts (plan Section 25, Stage C). It is kept here for reference and
//! is not compiled from this folder: copy it into `amalgam-ai/examples/` (it uses
//! `amalgam-scenarios` and `amalgam-sim`, which are dev-dependencies of `amalgam-ai`), do not
//! commit that copy, and run
//!
//! ```text
//! cargo run --release -p amalgam-ai --example ordering_experiment -- DEPTH [PLIES:SEED ...]
//! ```
//!
//! A position is `PLIES:SEED`, in the notation of `search_speed`: the standard opening after PLIES
//! atomic actions played by two seeded `RandomPlayer`s (PLIES 0 is the opening itself). With no
//! positions it runs `0:1 20:1 20:2 20:3 20:4 20:5`. The environment variable `CONFIGS`
//! (comma-separated configuration names) restricts what runs, and `SKIP_REFERENCE` skips the
//! production search (the ratios are then against the first configuration that runs).
//!
//! What the switches mean:
//!
//! - `id`: iterative deepening, trying the previous iteration's best move first at the root;
//! - `tt`: a table keyed by `SearchKey`, hits only at exactly the stored depth, bounds kept,
//!   terminal distances stored relative to the node and rebased on reading;
//! - `ttmove`: the table's best move first;
//! - `killers`: two killer moves per ply; `history`: a score per (from, to) of a Move (every other
//!   action shares one score), raised by the remaining depth squared on a cutoff;
//! - `static rem>=N`: a one-ply static ordering (apply every child, evaluate it, sort), at nodes
//!   with at least N turns remaining (`ord.apply` counts the extra applies it costs).
//!
//! Every configuration's root value is compared with the production `search` at the same depth;
//! the `mismatch` column counts positions where it differs and must be 0. The `x fewer` and
//! `x faster` columns are against the production search. The ordering visits an index
//! permutation of the listed actions and never reorders the list. Not production quality: the
//! table is a `HashMap` that is never bounded, and the features are runtime switches.

use amalgam_ai::{
    search, BasicEvaluator, Depth, Evaluator, Pruning, Score, ScoreKind, SearchConfig,
};
use amalgam_engine::{
    Action, ActionList, Board, GameState, Phase, Rules, SearchPosition, Side, WinMethod,
};
use amalgam_scenarios::load_named;
use amalgam_sim::{run_match, MatchConfig, MatchOutcome, RandomPlayer};
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::time::Instant;

const WIN: i32 = Score::WIN_BASE;
const THRESH: i32 = Score::WIN_BASE - Score::MAX_DISTANCE as i32;
const NEG_INF: i32 = i32::MIN + 1;
const POS_INF: i32 = i32::MAX - 1;

fn win_in(distance: u32) -> i32 {
    WIN - distance as i32
}
fn loss_in(distance: u32) -> i32 {
    -(WIN - distance as i32)
}
fn value_of(score: Score) -> i32 {
    match score.kind() {
        ScoreKind::Heuristic(e) => e.get(),
        ScoreKind::Win { in_actions } => win_in(in_actions),
        ScoreKind::Loss { in_actions } => loss_in(in_actions),
    }
}

#[derive(Default)]
struct IdHasher(u64);
impl Hasher for IdHasher {
    fn write(&mut self, _: &[u8]) {
        unreachable!()
    }
    fn write_u64(&mut self, v: u64) {
        self.0 = v;
    }
    fn finish(&self) -> u64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug)]
struct XConfig {
    depth: u32,
    iterative: bool,
    tt: bool,
    /// A TT hit is usable only when the stored depth equals the needed one (keeps value == fixed-depth minimax).
    tt_exact_depth: bool,
    tt_move: bool,
    /// 0 = off; else order children by a one-ply static evaluation when `remaining >=` this.
    static_order_min_remaining: u32,
    killers: bool,
    history: bool,
}

impl XConfig {
    fn base(depth: u32) -> Self {
        XConfig {
            depth,
            iterative: false,
            tt: false,
            tt_exact_depth: true,
            tt_move: false,
            static_order_min_remaining: 0,
            killers: false,
            history: false,
        }
    }
}

#[derive(Clone, Copy, Default, Debug)]
struct XStats {
    nodes: u64,
    ordering_applies: u64,
    tt_probes: u64,
    tt_hits: u64,
    tt_cutoffs: u64,
    cutoffs: u64,
}

#[derive(Clone, Copy)]
struct Entry {
    depth: u8,
    bound: u8, // 0 exact, 1 lower, 2 upper
    score: i32,
    best: u16, // canonical index + 1
}

struct XResult {
    score: i32,
    best: Option<Action>,
    stats: XStats,
}

struct X<'e, E: Evaluator + ?Sized> {
    ev: &'e E,
    cfg: XConfig,
    root_side: Side,
    root_depth: usize,
    stats: XStats,
    tt: HashMap<u64, Entry, BuildHasherDefault<IdHasher>>,
    lists: Vec<ActionList>,
    orders: Vec<Vec<u16>>,
    killers: Vec<[Option<Action>; 2]>,
    history: HashMap<(u16, u16), u32>,
    root_best: Option<Action>,
    root_hint: Option<Action>,
}

fn to_store(raw: i32, ply: i32) -> i32 {
    if raw >= THRESH {
        raw + ply
    } else if raw <= -THRESH {
        raw - ply
    } else {
        raw
    }
}
fn from_store(raw: i32, ply: i32) -> i32 {
    if raw >= THRESH {
        raw - ply
    } else if raw <= -THRESH {
        raw + ply
    } else {
        raw
    }
}

fn xsearch<E: Evaluator + ?Sized>(pos: &mut SearchPosition<'_>, ev: &E, cfg: XConfig) -> XResult {
    let mut x = X {
        ev,
        cfg,
        root_side: pos.side_to_move(),
        root_depth: pos.depth(),
        stats: XStats::default(),
        tt: HashMap::default(),
        lists: Vec::new(),
        orders: Vec::new(),
        killers: Vec::new(),
        history: HashMap::new(),
        root_best: None,
        root_hint: None,
    };
    let mut score = 0;
    let depths: Vec<u32> = if cfg.iterative {
        (1..=cfg.depth).collect()
    } else {
        vec![cfg.depth]
    };
    for d in depths {
        x.root_best = None;
        score = x.visit(pos, d, NEG_INF, POS_INF);
        x.root_hint = x.root_best.clone();
    }
    XResult {
        score,
        best: x.root_best,
        stats: x.stats,
    }
}

fn hkey(a: &Action) -> (u16, u16) {
    match a {
        Action::Move { from, to } => (
            ((from.x + 12) * 25 + from.y + 12) as u16,
            ((to.x + 12) * 25 + to.y + 12) as u16 + 1000,
        ),
        _ => (9999, 0),
    }
}

impl<E: Evaluator + ?Sized> X<'_, E> {
    fn static_value(&self, pos: &SearchPosition<'_>) -> i32 {
        if pos.phase() == Phase::GameOver {
            let r = pos.last_win().unwrap();
            if r.winner == self.root_side {
                9_000_000
            } else {
                -9_000_000
            }
        } else {
            self.ev.evaluate(pos, self.root_side).get()
        }
    }

    fn visit(
        &mut self,
        pos: &mut SearchPosition<'_>,
        remaining: u32,
        mut alpha: i32,
        mut beta: i32,
    ) -> i32 {
        self.stats.nodes += 1;
        let ply = pos.depth() - self.root_depth;
        if pos.phase() == Phase::GameOver {
            let r = pos.last_win().unwrap();
            assert!(!matches!(r.method, WinMethod::Resignation));
            let d = ply as u32;
            return if r.winner == self.root_side {
                win_in(d)
            } else {
                loss_in(d)
            };
        }
        if remaining == 0 {
            return self.ev.evaluate(pos, self.root_side).get();
        }
        let alpha0 = alpha;
        let beta0 = beta;
        let key = pos.key().as_u64();
        let mut tt_move: Option<u16> = None;
        if self.cfg.tt {
            self.stats.tt_probes += 1;
            if let Some(e) = self.tt.get(&key).copied() {
                self.stats.tt_hits += 1;
                tt_move = if e.best > 0 { Some(e.best - 1) } else { None };
                let usable = if self.cfg.tt_exact_depth {
                    e.depth as u32 == remaining
                } else {
                    e.depth as u32 >= remaining
                };
                if usable {
                    let sc = from_store(e.score, ply as i32);
                    match e.bound {
                        0 => {
                            if ply > 0 {
                                self.stats.tt_cutoffs += 1;
                                return sc;
                            }
                        }
                        1 => {
                            if sc > alpha {
                                alpha = sc;
                            }
                        }
                        _ => {
                            if sc < beta {
                                beta = sc;
                            }
                        }
                    }
                    if alpha >= beta && ply > 0 {
                        self.stats.tt_cutoffs += 1;
                        return sc;
                    }
                }
            }
        }

        if self.lists.len() <= ply {
            self.lists.resize_with(ply + 1, ActionList::new);
            self.orders.resize_with(ply + 1, Vec::new);
            self.killers.resize_with(ply + 1, || [None, None]);
        }
        let mut actions = std::mem::take(&mut self.lists[ply]);
        let mut order = std::mem::take(&mut self.orders[ply]);
        pos.list_legal_actions(&mut actions);
        let score;
        if actions.is_empty() {
            score = self.ev.evaluate(pos, self.root_side).get();
        } else {
            let mover = pos.side_to_move();
            let maximizing = mover == self.root_side;
            order.clear();
            order.extend(0..actions.len() as u16);
            // --- ordering ---
            let mut front: Vec<u16> = Vec::new();
            if self.cfg.tt_move {
                if let Some(i) = tt_move {
                    if (i as usize) < actions.len() {
                        front.push(i);
                    }
                }
            }
            if ply == 0 {
                if let Some(h) = &self.root_hint {
                    if let Some(i) = actions.iter().position(|a| a == h) {
                        if !front.contains(&(i as u16)) {
                            front.insert(0, i as u16);
                        }
                    }
                }
            }
            if self.cfg.static_order_min_remaining > 0
                && remaining >= self.cfg.static_order_min_remaining
            {
                let mut keyed: Vec<(i32, u16)> = Vec::with_capacity(actions.len());
                for i in 0..actions.len() {
                    let t = pos.apply_listed(&actions, i);
                    self.stats.ordering_applies += 1;
                    let v = self.static_value(pos);
                    pos.undo(t);
                    keyed.push((if maximizing { -v } else { v }, i as u16));
                }
                keyed.sort_by_key(|&(k, i)| (k, i)); // stable by canonical index
                order.clear();
                order.extend(keyed.iter().map(|&(_, i)| i));
            }
            if self.cfg.killers && self.killers.len() > ply {
                for k in self.killers[ply].clone().iter().flatten() {
                    if let Some(i) = actions.iter().position(|a| a == k) {
                        if !front.contains(&(i as u16)) {
                            front.push(i as u16);
                        }
                    }
                }
            }
            if self.cfg.history {
                // stable sort by history score (desc) over the current order
                let hist = &self.history;
                let acts = &actions;
                order.sort_by_key(|&i| {
                    std::cmp::Reverse(hist.get(&hkey(&acts[i as usize])).copied().unwrap_or(0))
                });
            }
            if !front.is_empty() {
                order.retain(|i| !front.contains(i));
                let mut o2 = front.clone();
                o2.extend(order.iter().copied());
                order = o2;
            }

            let mut best = if maximizing { NEG_INF } else { POS_INF };
            let mut best_idx: u16 = 0;
            for n in 0..order.len() {
                let ci = order[n];
                let t = pos.apply_listed(&actions, ci as usize);
                let child_rem = if pos.side_to_move() == mover {
                    remaining
                } else {
                    remaining - 1
                };
                let v = self.visit(pos, child_rem, alpha, beta);
                pos.undo(t);
                let action = &actions[ci as usize];
                if maximizing {
                    if v > best {
                        best = v;
                        best_idx = ci;
                        if ply == 0 {
                            self.root_best = Some(action.clone());
                        }
                    }
                    if best > alpha {
                        alpha = best;
                    }
                } else {
                    if v < best {
                        best = v;
                        best_idx = ci;
                        if ply == 0 {
                            self.root_best = Some(action.clone());
                        }
                    }
                    if best < beta {
                        beta = best;
                    }
                }
                if alpha >= beta {
                    if n + 1 < order.len() {
                        self.stats.cutoffs += 1;
                    }
                    if self.cfg.killers {
                        let k = &mut self.killers[ply];
                        if k[0].as_ref() != Some(action) {
                            k[1] = k[0].take();
                            k[0] = Some(action.clone());
                        }
                    }
                    if self.cfg.history {
                        *self.history.entry(hkey(action)).or_insert(0) += remaining * remaining;
                    }
                    break;
                }
            }
            score = best;
            if self.cfg.tt {
                let bound = if score <= alpha0 {
                    2
                } else if score >= beta0 {
                    1
                } else {
                    0
                };
                self.tt.insert(
                    key,
                    Entry {
                        depth: remaining as u8,
                        bound,
                        score: to_store(score, ply as i32),
                        best: best_idx + 1,
                    },
                );
            }
        }
        self.lists[ply] = actions;
        self.orders[ply] = order;
        score
    }
}

fn position(plies: u32, seed: u64, rules: &Rules, board: &Board) -> GameState {
    let start = load_named("standard")
        .expect("standard loads")
        .to_game_state_with_rules(board, rules)
        .expect("standard is valid");
    if plies == 0 {
        return start;
    }
    let mut square = RandomPlayer::new(seed);
    let mut circle = RandomPlayer::new(seed.wrapping_add(1));
    let config = MatchConfig {
        max_atomic_actions: plies,
        record_history: false,
    };
    let result =
        run_match(board, rules, start, &mut square, &mut circle, &config).expect("playing start");
    match result.outcome {
        MatchOutcome::AtomicActionLimitReached => result.final_state,
        other => panic!("playout {plies}:{seed} ended early: {other:?}"),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let Some(depth) = args.get(1).and_then(|a| a.parse::<u32>().ok()) else {
        eprintln!("usage: ordering_experiment DEPTH [PLIES:SEED ...]");
        return;
    };
    let mut specs: Vec<(u32, u64)> = args[2..]
        .iter()
        .map(|s| {
            let (p, sd) = s.split_once(':').expect("PLIES:SEED");
            (p.parse().unwrap(), sd.parse().unwrap())
        })
        .collect();
    if specs.is_empty() {
        specs = vec![(0, 1), (20, 1), (20, 2), (20, 3), (20, 4), (20, 5)];
    }
    let only: Option<Vec<String>> = std::env::var("CONFIGS")
        .ok()
        .map(|v| v.split(',').map(str::to_owned).collect());

    let rules = Rules::standard();
    let board = Board::standard();
    let evaluator = BasicEvaluator::default();
    let states: Vec<GameState> = specs
        .iter()
        .map(|&(p, s)| position(p, s, &rules, &board))
        .collect();

    let b = XConfig::base(depth);
    let configs: Vec<(&str, XConfig)> = vec![
        ("current (no features)", b),
        (
            "id",
            XConfig {
                iterative: true,
                ..b
            },
        ),
        (
            "id+tt",
            XConfig {
                iterative: true,
                tt: true,
                ..b
            },
        ),
        (
            "id+tt+ttmove",
            XConfig {
                iterative: true,
                tt: true,
                tt_move: true,
                ..b
            },
        ),
        (
            "id+tt+ttmove+killers",
            XConfig {
                iterative: true,
                tt: true,
                tt_move: true,
                killers: true,
                ..b
            },
        ),
        (
            "id+tt+ttmove+killers+history",
            XConfig {
                iterative: true,
                tt: true,
                tt_move: true,
                killers: true,
                history: true,
                ..b
            },
        ),
        ("killers only", XConfig { killers: true, ..b }),
        (
            "killers+history only",
            XConfig {
                killers: true,
                history: true,
                ..b
            },
        ),
        (
            "static rem>=2 only",
            XConfig {
                static_order_min_remaining: 2,
                ..b
            },
        ),
        (
            "static all plies only",
            XConfig {
                static_order_min_remaining: 1,
                ..b
            },
        ),
        (
            "static rem>=2 +id+tt+ttmove+killers+history",
            XConfig {
                iterative: true,
                tt: true,
                tt_move: true,
                killers: true,
                history: true,
                static_order_min_remaining: 2,
                ..b
            },
        ),
    ];

    // The production search's value at this depth, once per position.
    let mut reference: Vec<(i32, u64, f64)> = Vec::new();
    let began = Instant::now();
    let skip_reference = std::env::var("SKIP_REFERENCE").is_ok();
    for state in &states {
        if skip_reference {
            reference.push((i32::MIN, 0, 0.0));
            continue;
        }
        let mut position = SearchPosition::new(state, &rules, &board).expect("playing position");
        let t = Instant::now();
        let result = search(
            &mut position,
            &evaluator,
            SearchConfig {
                depth: Depth::new(depth).expect("depth >= 1"),
                pruning: Pruning::AlphaBeta,
            },
        )
        .expect("searchable");
        reference.push((
            value_of(result.score),
            result.stats.nodes,
            t.elapsed().as_secs_f64(),
        ));
    }
    let ref_nodes: u64 = reference.iter().map(|r| r.1).sum();
    let ref_time: f64 = reference.iter().map(|r| r.2).sum();
    println!(
        "depth {depth}, {} positions; production alpha-beta: {ref_nodes} nodes, {ref_time:.2}s (reference built in {:.1}s)",
        states.len(),
        began.elapsed().as_secs_f64()
    );
    println!(
        "{:<46} {:>12} {:>8} {:>10} {:>9} {:>9} {:>9}",
        "configuration", "nodes", "x fewer", "ord.apply", "time_s", "x faster", "mismatch"
    );

    let mut base_nodes = if skip_reference { 0 } else { ref_nodes };
    let mut base_time = if skip_reference { 0.0 } else { ref_time };
    for (name, cfg) in &configs {
        if let Some(only) = &only {
            if !only.iter().any(|n| n == name) {
                continue;
            }
        }
        let (mut nodes, mut applies, mut mismatches) = (0u64, 0u64, 0u32);
        let t = Instant::now();
        for (i, state) in states.iter().enumerate() {
            let mut position =
                SearchPosition::new(state, &rules, &board).expect("playing position");
            let result = xsearch(&mut position, &evaluator, *cfg);
            nodes += result.stats.nodes;
            applies += result.stats.ordering_applies;
            if !skip_reference && result.score != reference[i].0 {
                mismatches += 1;
            }
            assert_eq!(position.depth(), 0, "the search must unwind");
            let _ = result.best;
        }
        let secs = t.elapsed().as_secs_f64();
        if base_nodes == 0 {
            base_nodes = nodes;
            base_time = secs;
        }
        println!(
            "{:<46} {:>12} {:>8.1} {:>10} {:>9.2} {:>9.1} {:>9}",
            name,
            nodes,
            base_nodes as f64 / nodes as f64,
            applies,
            secs,
            base_time / secs,
            mismatches
        );
    }
}
