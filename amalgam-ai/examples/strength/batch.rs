//! Paired games and what they add up to.

use std::collections::HashSet;
use std::fmt;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use amalgam_engine::{Board, GameState, Rules, Side, WinMethod};
use amalgam_sim::{run_match, MatchConfig, MatchOutcome, Player};

use crate::bot::{Bot, Spec, Work};

/// How a game stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    Won {
        side: Side,
        method: WinMethod,
    },
    /// A position came up a second time. Each player chooses from the position
    /// alone, so the game would go round for ever.
    Repeats,
    /// The action limit.
    Limit,
    /// A side had no legal action.
    Stuck,
}

/// One game between players A and B.
#[derive(Debug, Clone, Copy)]
pub struct Game {
    /// The side A had.
    pub a_side: Side,
    pub end: End,
    /// Atomic actions, not turns.
    pub actions: u32,
    /// What A's decisions cost, then B's.
    pub work: [Work; 2],
}

impl Game {
    /// 0 if A won, 1 if B did, `None` if nobody has.
    pub fn winner(&self) -> Option<usize> {
        match self.end {
            End::Won { side, .. } => Some(usize::from(side != self.a_side)),
            End::Repeats | End::Limit | End::Stuck => None,
        }
    }
}

impl fmt::Display for Game {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let how = match self.end {
            End::Won { method, .. } => {
                let who = ["A", "B"][self.winner().expect("a won game has a winner")];
                format!("{who} by {} in", method_name(method))
            }
            End::Repeats => "repeats after".to_owned(),
            End::Limit => "unfinished at".to_owned(),
            End::Stuck => "stuck after".to_owned(),
        };
        // `pad`, so that a report can set games in columns.
        f.pad(&format!("{how} {}", self.actions))
    }
}

fn method_name(method: WinMethod) -> &'static str {
    match method {
        WinMethod::ReachedGoal => "goal",
        WinMethod::Elimination => "elimination",
        WinMethod::Resignation => unreachable!("no player in a match can resign"),
    }
}

/// Play one game from `start`, which must be in play. The match runner is asked
/// for one action at a time, so that a position seen before can end the game.
///
/// Ending it there is sound only while each player chooses from the position
/// alone, as [`Bot`] does. A player that remembers earlier positions, or runs
/// against a clock, has to be played out to the limit instead.
fn play(
    start: &GameState,
    rules: &Rules,
    board: &Board,
    square: &mut dyn Player,
    circle: &mut dyn Player,
    limit: u32,
) -> (End, u32) {
    let one_action = MatchConfig {
        max_atomic_actions: 1,
        record_history: false,
    };
    let mut state = start.clone();
    // The replay identity: pieces, side to move and how far into its turn.
    let mut seen = HashSet::new();
    let mut actions = 0;
    loop {
        if !seen.insert(state.position_hash()) {
            return (End::Repeats, actions);
        }
        if actions >= limit {
            return (End::Limit, actions);
        }
        let result = run_match(board, rules, state, square, circle, &one_action)
            .expect("a position in play");
        actions += result.atomic_actions_played;
        state = result.final_state;
        match result.outcome {
            MatchOutcome::AtomicActionLimitReached => {}
            MatchOutcome::NoLegalActions => return (End::Stuck, actions),
            MatchOutcome::Decisive(win) => {
                let end = End::Won {
                    side: win.winner,
                    method: win.method,
                };
                return (end, actions);
            }
        }
    }
}

/// Play both games from `start`: A as Square against B, then A as Circle. A
/// game still going after `limit` atomic actions is left unfinished.
pub fn play_pair(
    start: &GameState,
    rules: &Rules,
    board: &Board,
    [a, b]: [Spec; 2],
    limit: u32,
) -> [Game; 2] {
    [Side::Square, Side::Circle].map(|a_side| {
        let (mut first, mut second) = (Bot::new(a), Bot::new(b));
        let (square, circle) = match a_side {
            Side::Square => (&mut first, &mut second),
            Side::Circle => (&mut second, &mut first),
        };
        let (end, actions) = play(start, rules, board, square, circle, limit);
        Game {
            a_side,
            end,
            actions,
            work: [first.work, second.work],
        }
    })
}

/// Play a pair from each of `openings`, `threads` pairs at a time. `report`
/// gets each pair with its place in `openings`, in that order, as soon as it
/// and all those before it are done.
pub fn play_all(
    openings: &[GameState],
    rules: &Rules,
    board: &Board,
    players: [Spec; 2],
    limit: u32,
    threads: usize,
    report: impl FnMut(usize, &[Game; 2]) + Send,
) -> Tally {
    let next = AtomicUsize::new(0);
    // The pairs played, how many of them have been reported, and the report.
    let done = Mutex::new((vec![None; openings.len()], 0, report));
    std::thread::scope(|scope| {
        for _ in 0..threads.clamp(1, openings.len().max(1)) {
            scope.spawn(|| loop {
                let index = next.fetch_add(1, Ordering::Relaxed);
                let Some(start) = openings.get(index) else {
                    break;
                };
                let pair = play_pair(start, rules, board, players, limit);
                let mut done = done.lock().expect("no game panicked");
                let (pairs, reported, report) = &mut *done;
                pairs[index] = Some(pair);
                while let Some(Some(pair)) = pairs.get(*reported) {
                    report(*reported, pair);
                    *reported += 1;
                }
            });
        }
    });
    let (pairs, ..) = done.into_inner().expect("no game panicked");
    let mut tally = Tally::default();
    for pair in pairs.into_iter().flatten() {
        tally.add(&pair);
    }
    tally
}

/// The sum of many pairs. Wherever there are two numbers, A's is first.
#[derive(Debug, Clone, Copy, Default)]
pub struct Tally {
    pub wins: [u32; 2],
    /// Nobody had won when the game was left, which is an outcome of its own,
    /// not a draw.
    pub unfinished: u32,
    /// Those of the unfinished that could never have finished.
    pub repeating: u32,
    pub by_goal: u32,
    pub by_elimination: u32,
    pub square_wins: u32,
    pub circle_wins: u32,
    /// Openings from which one player won more games than the other.
    pub ahead: [u32; 2],
    pub level: u32,
    pub work: [Work; 2],
}

impl Tally {
    pub fn add(&mut self, pair: &[Game; 2]) {
        let mut won = [0u32; 2];
        for game in pair {
            match game.end {
                End::Won { side, method } => {
                    match method {
                        WinMethod::ReachedGoal => self.by_goal += 1,
                        WinMethod::Elimination => self.by_elimination += 1,
                        WinMethod::Resignation => unreachable!("no player in a match can resign"),
                    }
                    match side {
                        Side::Square => self.square_wins += 1,
                        Side::Circle => self.circle_wins += 1,
                    }
                }
                End::Repeats => {
                    self.unfinished += 1;
                    self.repeating += 1;
                }
                End::Limit | End::Stuck => self.unfinished += 1,
            }
            if let Some(winner) = game.winner() {
                won[winner] += 1;
                self.wins[winner] += 1;
            }
            self.work[0].add(&game.work[0]);
            self.work[1].add(&game.work[1]);
        }
        match won[0].cmp(&won[1]) {
            std::cmp::Ordering::Greater => self.ahead[0] += 1,
            std::cmp::Ordering::Less => self.ahead[1] += 1,
            std::cmp::Ordering::Equal => self.level += 1,
        }
    }
}

impl fmt::Display for Tally {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [a, b] = self.wins;
        writeln!(
            f,
            "games: A won {a}, B won {b}, unfinished {} ({} of them repeating) | \
             wins by goal {}, by elimination {}; as Square {}, as Circle {}",
            self.unfinished,
            self.repeating,
            self.by_goal,
            self.by_elimination,
            self.square_wins,
            self.circle_wins
        )?;
        let [a, b] = self.ahead;
        let p = match sign_test(a, b) {
            p if p < 0.0001 => "p < 0.0001".to_owned(),
            p => format!("p = {p:.4}"),
        };
        writeln!(
            f,
            "openings: A ahead from {a}, B from {b}, level from {}; sign test {p}",
            self.level
        )?;
        for (name, work) in ["A", "B"].iter().zip(&self.work) {
            let decisions = work.decisions.max(1);
            writeln!(
                f,
                "{name}: {} actions chosen, {} positions and {:.1} ms each on average, \
                 {:.2} s at most",
                work.decisions,
                work.nodes / decisions,
                work.time.as_secs_f64() * 1000.0 / decisions as f64,
                work.slowest.as_secs_f64()
            )?;
        }
        Ok(())
    }
}

/// The chance, if neither player were the stronger, of the openings that were
/// not level splitting at least this unevenly: an exact two-sided sign test.
/// A small value says the difference is not luck with these openings; it says
/// nothing about how large the difference is.
pub fn sign_test(a: u32, b: u32) -> f64 {
    let n = a + b;
    // The binomial terms for 0 to the smaller count, each from the one
    // before, in logarithms: the first alone can be too small for an `f64`.
    let mut ln_term = -f64::from(n) * std::f64::consts::LN_2;
    let mut tail = ln_term.exp();
    for i in 1..=a.min(b) {
        ln_term += (f64::from(n - i + 1) / f64::from(i)).ln();
        tail += ln_term.exp();
    }
    (2.0 * tail).min(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::openings::opening;
    use amalgam_scenarios::ScenarioDocument;

    fn game(a_side: Side, end: End) -> Game {
        Game {
            a_side,
            end,
            actions: 10,
            work: Default::default(),
        }
    }

    fn won(side: Side) -> End {
        End::Won {
            side,
            method: WinMethod::ReachedGoal,
        }
    }

    fn specs() -> [Spec; 2] {
        [Spec::parse("d1").unwrap(); 2]
    }

    #[test]
    fn the_sign_test_gives_the_exact_two_sided_chance() {
        for (a, b, expected) in [
            (0, 0, 1.0),
            (3, 3, 1.0),
            (5, 0, 2.0 / 32.0),
            (0, 6, 2.0 / 64.0),
            (8, 1, 2.0 * (1.0 + 9.0) / 512.0),
            (1, 8, 2.0 * (1.0 + 9.0) / 512.0),
        ] {
            let p: f64 = sign_test(a, b);
            assert!((p - expected).abs() < 1e-12, "{a} to {b}: {p}");
        }
        // Too many openings for the first term to be an `f64`.
        let p = sign_test(1100, 1000);
        assert!(p > 0.02 && p < 0.04, "{p}");
    }

    #[test]
    fn a_tally_keeps_players_sides_and_the_unfinished_apart() {
        let mut tally = Tally::default();
        // A wins once and the other game is unfinished: ahead from there.
        tally.add(&[
            game(Side::Square, won(Side::Square)),
            game(Side::Circle, End::Limit),
        ]);
        // Square wins both, so each player wins one: level.
        tally.add(&[
            game(Side::Square, won(Side::Square)),
            game(Side::Circle, won(Side::Square)),
        ]);
        // B wins both, once from each side.
        tally.add(&[
            game(Side::Square, won(Side::Circle)),
            game(Side::Circle, won(Side::Square)),
        ]);
        tally.add(&[
            game(Side::Square, End::Repeats),
            game(Side::Circle, End::Stuck),
        ]);
        assert_eq!(tally.wins, [2, 3]);
        assert_eq!(tally.ahead, [1, 1]);
        assert_eq!(tally.level, 2);
        assert_eq!((tally.unfinished, tally.repeating), (3, 1));
        assert_eq!((tally.square_wins, tally.circle_wins), (4, 1));
        assert_eq!((tally.by_goal, tally.by_elimination), (5, 0));
    }

    /// A real pair, from a position whose mover can win at once: whoever has
    /// Square wins, and the credit goes with the side.
    #[test]
    fn a_win_counts_for_whoever_had_the_winning_side() {
        let (rules, board) = (Rules::standard(), Board::standard());
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../amalgam-scenarios/scenarios/tactic_goal_step.json"
        );
        let start = ScenarioDocument::from_path(path)
            .unwrap()
            .to_game_state_with_rules(&board, &rules)
            .unwrap();
        let [square, circle] = play_pair(&start, &rules, &board, specs(), 10);
        assert_eq!(square.end, won(Side::Square));
        assert_eq!(circle.end, won(Side::Square));
        assert_eq!((square.winner(), circle.winner()), (Some(0), Some(1)));
        assert_eq!((square.actions, circle.actions), (1, 1));
        assert_eq!(square.to_string(), "A by goal in 1");
        assert_eq!(circle.to_string(), "B by goal in 1");
    }

    /// The early stop claims the game could never end. Play the same game in
    /// the match runner, far past the repeat, and see that it does not.
    #[test]
    fn a_game_stopped_for_repeating_does_not_end_when_played_out() {
        let (rules, board) = (Rules::standard(), Board::standard());
        let start = opening(&rules, &board, &[], 1, 0).unwrap();
        let [stopped, _] = play_pair(&start, &rules, &board, specs(), 600);
        assert_eq!(stopped.end, End::Repeats);

        let [a, b] = specs();
        let config = MatchConfig {
            max_atomic_actions: 5 * stopped.actions,
            record_history: false,
        };
        let played_out = run_match(
            &board,
            &rules,
            start,
            &mut Bot::new(a),
            &mut Bot::new(b),
            &config,
        )
        .unwrap();
        assert_eq!(played_out.outcome, MatchOutcome::AtomicActionLimitReached);
    }

    #[test]
    fn a_game_still_going_at_the_limit_is_left_there() {
        let (rules, board) = (Rules::standard(), Board::standard());
        let start = opening(&rules, &board, &[], 1, 0).unwrap();
        let pair = play_pair(&start, &rules, &board, specs(), 3);
        for game in pair {
            assert_eq!((game.end, game.actions), (End::Limit, 3));
            assert_eq!(game.work[0].decisions + game.work[1].decisions, 3);
        }
    }

    #[test]
    fn the_games_and_their_order_do_not_depend_on_the_threads() {
        let (rules, board) = (Rules::standard(), Board::standard());
        let openings: Vec<GameState> = (0..4)
            .map(|number| opening(&rules, &board, &[], 1, number).unwrap())
            .collect();
        let play = |threads| {
            let mut reported = Vec::new();
            let tally = play_all(
                &openings,
                &rules,
                &board,
                specs(),
                600,
                threads,
                |index, pair| {
                    reported.push((index, pair.map(|game| (game.end, game.actions))));
                },
            );
            (reported, tally.wins, tally.unfinished)
        };
        let alone = play(1);
        let indices: Vec<usize> = alone.0.iter().map(|(index, _)| *index).collect();
        assert_eq!(indices, [0, 1, 2, 3]);
        assert_eq!(play(3), alone);
    }
}
