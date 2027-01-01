//! `arena A B [PAIRS] [MAXTURNS] [--save DIR]`: A against B. Each opening (two
//! fast setups and two random safe turns each) is played with both colours, so
//! neither bot gets the better side of it. Bots: `planner`, `planner@N`, `dN`.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use amalgam_engine::{turn, Action, Board, GameState, Rules, SearchPosition, Side, WinMethod};
use amalgam_scenarios::from_game_state;
use amalgam_strategy::record::{bot, play, Intent, TurnChooser};
use amalgam_strategy::review::game_file_text;
use amalgam_strategy::setups::fast_start;
use amalgam_strategy::turns::{enumerate_turns, threats};

/// Plays the given turns first, then hands over to the bot.
struct Opened<'a> {
    opening: std::vec::IntoIter<Vec<Action>>,
    then: &'a mut dyn TurnChooser,
}

impl TurnChooser for Opened<'_> {
    fn turn(&mut self, state: &GameState, rules: &Rules, board: &Board) -> (Vec<Action>, Intent) {
        match self.opening.next() {
            Some(actions) => (actions, Intent::default()),
            None => self.then.turn(state, rules, board),
        }
    }
}

type Turns = Vec<Vec<Action>>;

/// Two random turns for each side that give nothing away, for Square and then
/// for Circle.
fn opening(start: &GameState, rules: &Rules, board: &Board, seed: u64) -> (Turns, Turns) {
    let mut state = start.clone();
    let mut rng = seed.wrapping_mul(0x2545_F491_4F6C_DD1D) | 1;
    let (mut square, mut circle) = (Vec::new(), Vec::new());
    for _ in 0..4 {
        let side = state.current_side();
        let mut position = SearchPosition::new(&state, rules, board).expect("playing");
        let turns = enumerate_turns(&mut position);
        loop {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            let pick = &turns[(rng % turns.len() as u64) as usize];
            let mut next = state.clone();
            for action in &pick.actions {
                turn::apply_action(&mut next, rules, board, side, action.clone()).expect("legal");
            }
            let reply = threats(&next, rules, board, side.opposite());
            if reply.killable.is_empty() && reply.win.is_none() {
                state = next;
                match side {
                    Side::Square => square.push(pick.actions.clone()),
                    Side::Circle => circle.push(pick.actions.clone()),
                }
                break;
            }
        }
    }
    (square, circle)
}

#[derive(Default)]
struct Tally {
    a: u32,
    b: u32,
    unfinished: u32,
    by_goal: u32,
    by_elimination: u32,
    square: u32,
    circle: u32,
}

fn run() -> Result<(), String> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let save = match args.iter().position(|a| a == "--save") {
        Some(i) if i + 1 < args.len() => {
            let dir = args[i + 1].clone();
            args.drain(i..=i + 1);
            std::fs::create_dir_all(&dir).map_err(|e| format!("{dir}: {e}"))?;
            Some(dir)
        }
        _ => None,
    };
    let usage = "usage: arena A B [PAIRS] [MAXTURNS] [--save DIR]";
    let (Some(a), Some(b)) = (args.first().cloned(), args.get(1).cloned()) else {
        return Err(usage.to_owned());
    };
    for name in [&a, &b] {
        bot(name, 1).ok_or_else(|| format!("unknown bot {name}"))?;
    }
    let number = |i: usize, or: usize| match args.get(i) {
        Some(n) => n.parse().map_err(|_| usage.to_owned()),
        None => Ok(or),
    };
    let (pairs, max_turns) = (number(2, 4)?, number(3, 200)?);

    let next = AtomicUsize::new(0);
    let tally = Mutex::new(Tally::default());
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().map_or(2, |n| n.get()) {
            scope.spawn(|| loop {
                let game = next.fetch_add(1, Ordering::SeqCst);
                if game >= pairs * 2 {
                    break;
                }
                let (rules, board) = (Rules::standard(), Board::standard());
                let seed = 1000 + (game / 2) as u64;
                let start = fast_start(&board, (game / 2) % 5, (game / 2 * 3 + 1) % 5);
                let (square_turns, circle_turns) = opening(&start, &rules, &board, seed);
                let a_is_square = game % 2 == 0;
                let mut first = bot(&a, seed).expect("checked");
                let mut second = bot(&b, seed + 77).expect("checked");
                let (square, circle) = if a_is_square {
                    (&mut first, &mut second)
                } else {
                    (&mut second, &mut first)
                };
                let mut square = Opened {
                    opening: square_turns.into_iter(),
                    then: square.as_mut(),
                };
                let mut circle = Opened {
                    opening: circle_turns.into_iter(),
                    then: circle.as_mut(),
                };
                let record = play(
                    start.clone(),
                    &rules,
                    &board,
                    &mut square,
                    &mut circle,
                    max_turns,
                );
                let count = |side: Side| {
                    record
                        .end
                        .pieces()
                        .values()
                        .filter(|p| p.side == side)
                        .count()
                };
                let (mine, theirs) = if a_is_square {
                    (Side::Square, Side::Circle)
                } else {
                    (Side::Circle, Side::Square)
                };
                let mut total = tally.lock().expect("tally");
                let result = match record.winner {
                    Some((winner, method)) => {
                        let a_won = winner == mine;
                        *(if a_won { &mut total.a } else { &mut total.b }) += 1;
                        if method == WinMethod::ReachedGoal {
                            total.by_goal += 1;
                        } else {
                            total.by_elimination += 1;
                        }
                        match winner {
                            Side::Square => total.square += 1,
                            Side::Circle => total.circle += 1,
                        }
                        format!("{} wins ({method:?})", if a_won { &a } else { &b })
                    }
                    None => {
                        total.unfinished += 1;
                        "unfinished".to_owned()
                    }
                };
                println!(
                    "game {game:>2}, {a} as {mine:?}: {result} after {} turns, pieces {}-{}",
                    record.plies.len(),
                    count(mine),
                    count(theirs)
                );
                if let Some(dir) = &save {
                    let name = format!("{a} vs {b}, game {game}");
                    let document = from_game_state(&start, name, "arena");
                    let text =
                        game_file_text(Some(&document), &record.history).expect("serialises");
                    std::fs::write(format!("{dir}/game-{game}.txt"), text).expect("write");
                }
            });
        }
    });
    let t = tally.into_inner().expect("tally");
    println!(
        "== {a} {} - {} {b}, {} unfinished | by goal {}, by elimination {} | Square {}, Circle {}",
        t.a, t.b, t.unfinished, t.by_goal, t.by_elimination, t.square, t.circle
    );
    Ok(())
}

fn main() {
    if let Err(message) = run() {
        eprintln!("{message}");
        std::process::exit(1);
    }
}
