//! The search benchmark: how many positions a search visits, how long that
//! takes and how fast it goes, over a fixed set of positions (plan Section 27).
//! Gate 4's changes are judged against it.
//!
//! ```text
//! cargo bench -p amalgam-ai --bench search_throughput
//! cargo bench -p amalgam-ai --bench search_throughput -- --save-baseline before
//! cargo bench -p amalgam-ai --bench search_throughput -- --baseline before
//! ```
//!
//! Above each position's timings it prints what the search *did* there: nodes,
//! cutoffs, the transposition table's counts, branching, heap allocations, score
//! and chosen action. Read those first. All but the allocations are exact and do
//! not depend on the machine, so a change meant only to make the same search
//! faster must leave them alone. A change to ordering or the table shows in
//! nodes and cutoffs before it shows in any time, and must leave score and
//! action alone.
//!
//! The `deepening` row reaches the deepest of those depths one depth at a time,
//! as a bot does, and counts the positions of every walk. `--baseline` needs a
//! saved figure for every row: `--baseline-lenient` passes over a new one.
//!
//! Then criterion times each search, with throughput in *nodes per second*
//! (`Melem/s` is millions of nodes). A time means something only beside another
//! from the same machine and sitting. The rate differs a lot between positions,
//! because an interior node costs far more than a leaf, so no one of them is
//! "the speed of the search".
//!
//! The positions are in `positions/`, in the scenario format. They are frozen
//! copies, so replacing the placeholder `standard` fixture does not move them.
//! Nothing here is random, so there is no seed to record.
//!
//! Not here: legal actions per second, which is the engine's figure and is
//! measured by `amalgam-sim/benches/engine_throughput.rs`.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use amalgam_ai::{search, search_iterative, BasicEvaluator, Budget, Depth, SearchConfig};
use amalgam_engine::{
    format_history_since, turn, Action, Board, Coord, GameState, Rules, SearchPosition, TurnStage,
};
use amalgam_scenarios::ScenarioDocument;
use criterion::{black_box, criterion_group, criterion_main, Criterion, SamplingMode, Throughput};

/// The depths, in completed turns, that every position is searched to, with the
/// search a bot runs ([`SearchConfig::new`]).
const DEPTHS: [u32; 3] = [2, 3, 4];

/// A position to search. The scenario is the start of a turn and `taken` is
/// what has been played of that turn since, which is how a position in the
/// middle of one is written down.
struct BenchPosition {
    scenario: &'static str,
    taken: &'static [Taken],
    /// The stage `taken` must leave the turn at, so that a rules change cannot
    /// quietly turn a mid-turn case into something else.
    stage: TurnStage,
}

/// An action already taken, by the square a piece left and the one it reached.
#[derive(Debug, Clone, Copy)]
enum Taken {
    Move(Coord, Coord),
    Launch(Coord, Coord),
}

const POSITIONS: [BenchPosition; 6] = [
    BenchPosition {
        scenario: include_str!("positions/opening.json"),
        taken: &[],
        stage: TurnStage::Start,
    },
    BenchPosition {
        scenario: include_str!("positions/midgame_1.json"),
        taken: &[],
        stage: TurnStage::Start,
    },
    BenchPosition {
        scenario: include_str!("positions/midgame_2.json"),
        taken: &[],
        stage: TurnStage::Start,
    },
    BenchPosition {
        scenario: include_str!("positions/midgame_3.json"),
        taken: &[],
        stage: TurnStage::Start,
    },
    BenchPosition {
        scenario: include_str!("positions/post_primary.json"),
        taken: &[Taken::Move(Coord::new(-2, 9), Coord::new(-3, 9))],
        stage: TurnStage::PostPrimary,
    },
    BenchPosition {
        scenario: include_str!("positions/post_launch.json"),
        taken: &[Taken::Launch(Coord::new(-1, 0), Coord::new(3, 0))],
        stage: TurnStage::PostLaunch,
    },
];

impl BenchPosition {
    /// The position's name and state. Panics, naming the position, if it no
    /// longer loads or plays as written.
    fn load(&self, rules: &Rules, board: &Board) -> (String, GameState) {
        let document =
            ScenarioDocument::from_json_str(self.scenario).expect("a well-formed position file");
        let name = document.name.clone();
        // Not `to_game_state_with_rules`, which accepts an Amalgam only on its
        // starting square and so refuses most mid-game positions.
        let mut state = document
            .to_game_state(board)
            .unwrap_or_else(|err| panic!("{name}: {err}"));
        for &taken in self.taken {
            let side = state.current_side();
            let action = turn::legal_actions(&state, rules, board, side)
                .into_iter()
                .find(|action| match (taken, action) {
                    (Taken::Move(a, b), Action::Move { from, to }) => (a, b) == (*from, *to),
                    (Taken::Launch(a, b), Action::Launch { option, target }) => {
                        (a, b) == (option.launched_from, *target)
                    }
                    _ => false,
                })
                .unwrap_or_else(|| panic!("{name}: {taken:?} is not on offer"));
            turn::apply_action(&mut state, rules, board, side, action)
                .expect("a legal action applies");
        }
        assert_eq!(state.turn().stage, self.stage, "{name}: wrong turn stage");
        (name, state)
    }
}

/// The system allocator, counting requests while `COUNTING` is set, so that a
/// search's heap allocations can be recorded. It is unset while criterion times
/// anything, where all this adds to an allocation is one load.
struct CountingAllocator;

static COUNTING: AtomicBool = AtomicBool::new(false);
static ALLOCATIONS: AtomicU64 = AtomicU64::new(0);

fn count_one() {
    if COUNTING.load(Ordering::Relaxed) {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
    }
}

// SAFETY: every request is handed to `System` unchanged, and counting neither
// allocates nor touches the caller's memory.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count_one();
        System.alloc(layout)
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count_one();
        System.alloc_zeroed(layout)
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        count_one();
        System.realloc(ptr, layout, new_size)
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout)
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

/// What `work` returns, and how many times it asked for heap memory.
fn counting_allocations<T>(work: impl FnOnce() -> T) -> (T, u64) {
    ALLOCATIONS.store(0, Ordering::Relaxed);
    COUNTING.store(true, Ordering::Relaxed);
    let value = work();
    COUNTING.store(false, Ordering::Relaxed);
    (value, ALLOCATIONS.load(Ordering::Relaxed))
}

/// `action`, played from `state`, in canonical notation: far shorter than its
/// `Debug` form.
fn notation(state: &GameState, rules: &Rules, board: &Board, action: Action) -> String {
    let mut next = state.clone();
    turn::apply_action(&mut next, rules, board, state.current_side(), action)
        .expect("the search chooses a legal action");
    format_history_since(&next, state.history().len()).join(" ")
}

fn search_fixed_positions(c: &mut Criterion) {
    let board = Board::standard();
    let rules = Rules::standard();
    let evaluator = BasicEvaluator::default();

    println!(
        "rules {}, BasicEvaluator (default weights), alpha-beta, depth in completed turns",
        rules.id
    );
    for position in &POSITIONS {
        let (name, state) = position.load(&rules, &board);
        let mut root = SearchPosition::new(&state, &rules, &board).expect("a Playing position");
        let mut legal = Vec::new();
        root.legal_actions_into(&mut legal);
        println!(
            "\n{name}: {:?} stage, {:?} to move, {} legal actions",
            root.turn_stage(),
            root.side_to_move(),
            legal.len()
        );

        let mut group = c.benchmark_group(format!("search/{name}"));
        group.sampling_mode(SamplingMode::Flat);
        for depth in DEPTHS {
            let config = SearchConfig::new(Depth::new(depth).expect("a non-zero depth"));

            let (result, allocations) =
                counting_allocations(|| search(&mut root, &evaluator, config));
            let result = result.expect("a searchable position");
            let s = result.stats;
            // The nodes that listed their actions and searched them.
            let interior =
                s.nodes - s.horizon_leaves - s.terminal_nodes - s.no_action_nodes - s.table_hits;
            println!(
                "  depth {depth}: nodes {}, atomic actions {}, completed turns {}, \
                 horizon leaves {}, terminal {}\n    \
                 cutoffs {} ({:.1}% of interior nodes), branching {:.1} per turn, \
                 {:.2} allocations per node\n    \
                 table lookups {}, answered {}, stored {}\n    \
                 score {:?}, best {}",
                s.nodes,
                s.atomic_actions,
                s.completed_turns,
                s.horizon_leaves,
                s.terminal_nodes,
                s.cutoffs,
                100.0 * s.cutoffs as f64 / interior as f64,
                (s.nodes as f64).powf(1.0 / f64::from(depth)),
                allocations as f64 / s.nodes as f64,
                s.table_probes,
                s.table_hits,
                s.table_stores,
                result.score,
                result
                    .best_action
                    .map_or("none".to_string(), |a| notation(&state, &rules, &board, a)),
            );

            group.throughput(Throughput::Elements(s.nodes));
            group.bench_function(format!("depth_{depth}"), |b| {
                b.iter(|| search(black_box(&mut root), &evaluator, config))
            });
        }

        let depth = DEPTHS[DEPTHS.len() - 1];
        let config = SearchConfig::new(Depth::new(depth).expect("a non-zero depth"));
        let mut deepen =
            || search_iterative(black_box(&mut root), &evaluator, config, Budget::default());
        let (found, allocations) = counting_allocations(&mut deepen);
        let found = found.expect("a searchable position");
        let walks: Vec<u64> = found
            .iterations
            .iter()
            .map(|walk| walk.result.stats.nodes)
            .collect();
        println!(
            "  deepening to {depth}: nodes {} over walks of {walks:?}, \
             {} answered by the table, {:.2} allocations per node",
            found.stats.nodes,
            found.stats.table_hits,
            allocations as f64 / found.stats.nodes as f64,
        );
        group.throughput(Throughput::Elements(found.stats.nodes));
        group.bench_function(format!("deepening_{depth}"), |b| b.iter(&mut deepen));
        group.finish();
    }
}

criterion_group! {
    name = benches;
    // A search takes from under a millisecond to a fifth of a second: few
    // samples, and time enough for the slowest to fill them. Two runs of one
    // build have differed by over 4%, so criterion's default threshold of 1%
    // would call noise an improvement or a regression.
    config = Criterion::default()
        .sample_size(10)
        .warm_up_time(Duration::from_secs(1))
        .measurement_time(Duration::from_secs(3))
        .noise_threshold(0.05);
    targets = search_fixed_positions
}
criterion_main!(benches);
