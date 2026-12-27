//! A quick, manual probe of search speed: how many positions a search visits
//! and how long it takes, by depth and starting position. It is to the search
//! what `amalgam-scenarios/examples/perft.rs` is to the engine -- a probe, not a
//! benchmark suite (plan Section 27 leaves search's `criterion` benchmarks to
//! Gate 4).
//!
//! ```text
//! cargo run --release -p amalgam-ai --example search_speed -- [DEPTH:PLIES:SEED[:off] ...]
//! ```
//!
//! Each argument names one search. `PLIES` random atomic actions are played
//! from the `standard` scenario first (two seeded `RandomPlayer`s, seeded `SEED`
//! and `SEED + 1`; `0` searches the start position itself), and the position
//! that leaves is searched to `DEPTH` completed turns with `BasicEvaluator`.
//! `:off` turns pruning off. With no arguments it runs a fixed corpus of
//! depth-3 searches from the opening and from playouts of different lengths.
//!
//! Reading the output:
//!
//! * `nodes`, `cutoffs` and `score` describe the tree that was walked and the
//!   answer it gave. A change meant only to make the *same* search faster must
//!   leave all three exactly as they were; if one moves, the search changed,
//!   whatever the time did.
//! * `time_s` is wall-clock time, and means something only against another
//!   build timed on the same machine in the same sitting. Alternate the builds
//!   and keep each one's minimum over several runs: a machine's speed drifts by
//!   more than the effects worth measuring.
//! * The `standard` scenario is a placeholder fixture, so these positions will
//!   change when it does. A figure from here is a property of this code on
//!   these positions, not of the game.

use std::process::exit;
use std::time::Instant;

use amalgam_ai::{search, BasicEvaluator, Depth, Pruning, SearchConfig};
use amalgam_engine::{Board, GameState, Rules, SearchPosition};
use amalgam_scenarios::load_named;
use amalgam_sim::{run_match, MatchConfig, MatchOutcome, RandomPlayer};

/// The searches run when no argument names one.
const DEFAULT_CORPUS: [&str; 9] = [
    "3:0:1", "3:10:1", "3:20:1", "3:30:1", "3:40:1", "3:60:1", "3:80:1", "3:10:2", "3:20:2",
];

/// One search to run, as an argument names it.
struct Spec {
    depth: Depth,
    plies: u32,
    seed: u64,
    pruning: Pruning,
}

fn parse(text: &str) -> Result<Spec, String> {
    let fields: Vec<&str> = text.split(':').collect();
    let pruning = match fields.as_slice() {
        [_, _, _] => Pruning::AlphaBeta,
        [_, _, _, "off"] => Pruning::Off,
        _ => return Err(format!("`{text}` is not DEPTH:PLIES:SEED[:off]")),
    };
    let bad = |what: &str| format!("`{text}`: the {what} is not a number");
    let depth: u32 = fields[0].parse().map_err(|_| bad("depth"))?;
    Ok(Spec {
        depth: Depth::new(depth)
            .ok_or_else(|| format!("`{text}`: the depth must be at least 1"))?,
        plies: fields[1].parse().map_err(|_| bad("number of plies"))?,
        seed: fields[2].parse().map_err(|_| bad("seed"))?,
        pruning,
    })
}

/// The position a spec starts from, or why there is none.
fn position_for(spec: &Spec, rules: &Rules, board: &Board) -> Result<GameState, String> {
    let start = load_named("standard")
        .map_err(|e| format!("the standard scenario does not load: {e:?}"))?
        .to_game_state_with_rules(board, rules)
        .map_err(|e| format!("the standard scenario is not a valid position: {e:?}"))?;
    if spec.plies == 0 {
        return Ok(start);
    }
    let mut square = RandomPlayer::new(spec.seed);
    let mut circle = RandomPlayer::new(spec.seed.wrapping_add(1));
    let config = MatchConfig {
        max_atomic_actions: spec.plies,
        record_history: false,
    };
    let result = run_match(board, rules, start, &mut square, &mut circle, &config)
        .map_err(|e| e.to_string())?;
    match result.outcome {
        MatchOutcome::AtomicActionLimitReached => Ok(result.final_state),
        other => Err(format!("the playout ended early ({other:?})")),
    }
}

fn main() {
    let mut texts: Vec<String> = std::env::args().skip(1).collect();
    if texts.is_empty() {
        texts = DEFAULT_CORPUS.iter().map(|s| s.to_string()).collect();
    }
    let rules = Rules::standard();
    let board = Board::standard();
    let evaluator = BasicEvaluator::default();

    let (mut ran, mut nodes, mut cutoffs, mut seconds) = (0u32, 0u64, 0u64, 0f64);
    for text in &texts {
        let spec = parse(text).unwrap_or_else(|why| {
            eprintln!("{why}");
            exit(2);
        });
        let state = match position_for(&spec, &rules, &board) {
            Ok(state) => state,
            Err(why) => {
                println!("skipped {text}: {why}");
                continue;
            }
        };
        let mut position = SearchPosition::new(&state, &rules, &board).expect("a playing position");
        let mut legal = Vec::new();
        position.legal_actions_into(&mut legal);
        let (side, stage) = (position.side_to_move(), position.turn_stage());

        let config = SearchConfig {
            depth: spec.depth,
            pruning: spec.pruning,
        };
        let began = Instant::now();
        let result = search(&mut position, &evaluator, config).expect("a searchable position");
        let secs = began.elapsed().as_secs_f64();

        let s = result.stats;
        println!(
            "depth={} plies={} seed={} pruning={:?} side={side:?} stage={stage:?} root_legal={} \
             nodes={} atomic={} turns={} terminal={} horizon={} cutoffs={} time_s={secs:.3} \
             nodes_per_s={:.0} score={:?}",
            spec.depth.get(),
            spec.plies,
            spec.seed,
            spec.pruning,
            legal.len(),
            s.nodes,
            s.atomic_actions,
            s.completed_turns,
            s.terminal_nodes,
            s.horizon_leaves,
            s.cutoffs,
            s.nodes as f64 / secs.max(1e-9),
            result.score,
        );
        ran += 1;
        nodes += s.nodes;
        cutoffs += s.cutoffs;
        seconds += secs;
    }
    if ran > 1 {
        println!(
            "total searches={ran} nodes={nodes} cutoffs={cutoffs} time_s={seconds:.3} \
             nodes_per_s={:.0}",
            nodes as f64 / seconds.max(1e-9),
        );
    }
}
