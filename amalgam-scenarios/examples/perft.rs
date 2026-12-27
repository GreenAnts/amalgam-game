// A perft-style probe against the real engine: no reimplemented rules,
// just repeated calls to `turn::legal_actions` / `turn::apply_action`.
// Produces the branching-factor numbers cited in
// AMALGAM_AI_IMPLEMENTATION_PLAN.md, Section 3.
//
// Usage: `cargo run --release --example perft -p amalgam-scenarios`
//
// A quick manual probe, not a fixture: nothing pins its output (the
// `standard` fixture it measures is a placeholder). The criterion-tracked,
// statistically sampled version of the same measurement is
// amalgam-sim/benches/engine_throughput.rs (same shape of perft function,
// duplicated rather than imported since examples aren't reusable library
// code across crates); a plain `Instant`-timed run here is still the
// fastest way to sanity-check a number by hand.
//
// Measures: (1) atomic-action branching factor from the standard
// opening at increasing depth: `perft(n)`, counted twice -- once by
// cloning the state per node (the naive baseline), once the way a search
// walks, by `SearchPosition` apply/undo with the position enumerating
// itself into a reused list per ply -- and asserted equal, so this probe
// also cross-checks the search pathway against the client-facing one;
// (2) a rough sample of how many atomic actions elapse before
// side-to-move actually changes (multi-stage turn chaining), and
// (3) real Launch-option fan-out against the ability-focused scenario
// fixtures.

use amalgam_engine::{turn, Action, Board, Phase, Rules, SearchPosition};
use amalgam_scenarios::load_named;
use std::time::Instant;

fn perft(state: &amalgam_engine::GameState, rules: &Rules, board: &Board, depth: u32) -> u64 {
    if depth == 0 {
        return 1;
    }
    if state.phase() != Phase::Playing {
        return 1;
    }
    let side = state.current_side();
    let actions = turn::legal_actions(state, rules, board, side);
    if depth == 1 {
        return actions.len() as u64;
    }
    let mut nodes = 0u64;
    for action in actions {
        let mut next = state.clone();
        if turn::apply_action(&mut next, rules, board, side, action).is_ok() {
            nodes += perft(&next, rules, board, depth - 1);
        }
    }
    nodes
}

// The same count as `perft`, walked the way a search walks: the position
// enumerates itself (`legal_actions_into`, no `GameState` copy) into one
// list per ply that is reused for every node at that ply, and each action
// is applied and undone instead of applied to a clone.
fn perft_search(
    position: &mut SearchPosition<'_>,
    depth: u32,
    lists: &mut Vec<Vec<Action>>,
) -> u64 {
    if depth == 0 || position.phase() != Phase::Playing {
        return 1;
    }
    let ply = position.depth();
    if lists.len() <= ply {
        lists.resize_with(ply + 1, Vec::new);
    }
    let mut actions = std::mem::take(&mut lists[ply]);
    position.legal_actions_into(&mut actions);
    let nodes = if depth == 1 {
        actions.len() as u64
    } else {
        let mut nodes = 0u64;
        for action in &actions {
            let token = position
                .apply(action)
                .expect("an enumerated action applies");
            nodes += perft_search(position, depth - 1, lists);
            position.undo(token);
        }
        nodes
    };
    lists[ply] = actions;
    nodes
}

// Count, for every legal first action from `state`, how many further
// atomic actions occur before the side-to-move actually changes (i.e.
// how many atomic actions make up one strategic turn along that line).
fn strategic_turn_lengths(state: &amalgam_engine::GameState, rules: &Rules, board: &Board) {
    let side = state.current_side();
    let actions = turn::legal_actions(state, rules, board, side);
    let mut histogram = std::collections::BTreeMap::new();
    for action in &actions {
        let mut chain_len = 0u32;
        let mut cur_side = side;
        let mut cur = state.clone();
        let mut first = true;
        loop {
            let acts = turn::legal_actions(&cur, rules, board, cur_side);
            let act = if first {
                action.clone()
            } else {
                // Just follow *an* arbitrary legal continuation (first
                // one) to measure chain length along *a* path, not
                // exhaustively -- this is only for a rough histogram.
                match acts.first() {
                    Some(a) => a.clone(),
                    None => break,
                }
            };
            if turn::apply_action(&mut cur, rules, board, cur_side, act).is_err() {
                break;
            }
            chain_len += 1;
            if cur.current_side() != side || cur.phase() != Phase::Playing {
                break;
            }
            cur_side = cur.current_side();
            first = false;
        }
        *histogram.entry(chain_len).or_insert(0) += 1;
    }
    println!("Atomic actions consumed per strategic turn, sampled along one continuation per first move (histogram: chain_len -> count of first-moves landing there):");
    for (len, count) in histogram {
        println!("  {len} atomic action(s): {count} first-moves");
    }
}

fn main() {
    let board = Board::standard();
    let rules = Rules::standard();
    let doc = load_named("standard").expect("built-in standard scenario");
    let state = doc
        .to_game_state_with_rules(&board, &rules)
        .expect("valid standard position");

    println!(
        "phase = {:?}, side to move = {:?}",
        state.phase(),
        state.current_side()
    );
    println!("piece count = {}", state.pieces().len());
    println!("board coordinate count = {}", board.coord_count());
    println!("golden coordinate count = {}", board.golden_count());
    println!();

    let first_actions = turn::legal_actions(&state, &rules, &board, state.current_side());
    println!(
        "First-ply legal atomic actions from the standard opening: {}",
        first_actions.len()
    );
    let mut kind_counts = std::collections::BTreeMap::new();
    for a in &first_actions {
        let k = match a {
            turn::Action::Move { .. } => "Move",
            turn::Action::Swap(_) => "Swap",
            turn::Action::Launch { .. } => "Launch",
            turn::Action::Fire(_) => "Fire",
            turn::Action::Wave(_) => "Wave",
            turn::Action::Sap(_) => "Sap",
            turn::Action::EndTurn => "EndTurn",
        };
        *kind_counts.entry(k).or_insert(0) += 1;
    }
    for (k, c) in kind_counts {
        println!("  {k}: {c}");
    }
    println!();

    let mut position = SearchPosition::new(&state, &rules, &board).expect("a Playing position");
    let mut lists = Vec::new();
    for depth in 1..=4u32 {
        let start = Instant::now();
        let nodes = perft(&state, &rules, &board, depth);
        let elapsed = start.elapsed();
        println!(
            "perft({depth}) = {nodes} atomic-action leaves   [{:.3}s, {:.0} nodes/sec]",
            elapsed.as_secs_f64(),
            nodes as f64 / elapsed.as_secs_f64().max(1e-9)
        );

        let start = Instant::now();
        let searched = perft_search(&mut position, depth, &mut lists);
        let elapsed = start.elapsed();
        assert_eq!(
            searched, nodes,
            "SearchPosition apply/undo and clone-based perft disagree at depth {depth}"
        );
        println!(
            "         = {searched} by SearchPosition apply/undo   [{:.3}s, {:.0} nodes/sec]",
            elapsed.as_secs_f64(),
            searched as f64 / elapsed.as_secs_f64().max(1e-9)
        );
    }
    println!();
    strategic_turn_lengths(&state, &rules, &board);

    println!();
    println!("--- ability fixture scenarios: real option fan-out ---");
    for name in ["launch", "fire_basic", "fire_portal", "wave", "sap", "swap"] {
        let doc = load_named(name).expect("built-in scenario");
        let st = doc
            .to_game_state_with_rules(&board, &rules)
            .expect("valid position");
        let side = st.current_side();
        let actions = turn::legal_actions(&st, &rules, &board, side);
        println!("scenario '{name}': {} legal atomic actions", actions.len());
        // legal_actions() expands one Action per (option, target) pair; we
        // want per-option fan-out, so de-duplicate back down to options.
        let mut seen = std::collections::BTreeSet::new();
        for a in &actions {
            if let turn::Action::Launch { option, .. } = a {
                if seen.insert((option.launched_from, option.direction)) {
                    println!(
                        "    -> distinct LaunchOption: from {:?} dir {:?} amplified={} targets={}",
                        option.launched_from,
                        option.direction,
                        option.amplified,
                        option.targets.len()
                    );
                }
            }
        }
    }
}
