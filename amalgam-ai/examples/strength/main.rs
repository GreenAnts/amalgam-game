//! Which of two players is the stronger: paired games from varied openings.
//!
//! ```text
//! cargo run --release -p amalgam-ai --example strength -- A B
//!     [--openings N] [--from K] [--seed S] [--limit ACTIONS] [--threads T]
//!     [--start SCENARIO.json]...
//! ```
//!
//! `A` and `B` are players: `dN` looks N completed turns ahead, as `:bot N`
//! does, and `nN` deepens until it has visited N positions; either takes
//! changed weights, as in `d4:goal_progress_per_step=40` (see [`Spec`]).
//!
//! An opening is a random setup and a few random turns; with `--start`, the
//! given scenario files are used in turn instead of random setups. Opening
//! number K of a seed is always the same position, and each is played twice
//! with the players changing sides, so neither gets the better side of it.
//! Apart from what it says about time, a run prints the same text every time,
//! however many games it plays at once. `--from` continues a series: 100
//! openings in two sittings are `--openings 50` and then
//! `--openings 50 --from 50`.
//!
//! Nothing in the rules ends a game that goes round in circles, so one can be
//! left unfinished: at a repeated position, which these players would follow
//! round for ever, or at the action limit. That is counted on its own; many
//! such games say something about the evaluator or the rules (plan Section 26).
//!
//! This sits above `amalgam-ai` and `amalgam-sim`, which do not depend on each
//! other: as an example it may use both.

mod batch;
mod bot;
mod openings;
#[path = "../../tests/common/rng.rs"]
#[allow(dead_code)]
mod rng;

use amalgam_engine::{Board, GameState, Phase, Rules};
use amalgam_scenarios::ScenarioDocument;

use bot::Spec;

const USAGE: &str = "usage: strength A B [--openings N] [--from K] [--seed S] \
                     [--limit ACTIONS] [--threads T] [--start FILE]...\n  \
                     A, B: dN or nN, optionally with weights, as \
                     d4:goal_progress_per_step=40";

/// What to run.
#[derive(Debug, Clone)]
struct Plan {
    names: [String; 2],
    players: [Spec; 2],
    openings: u32,
    from: u32,
    seed: u64,
    limit: u32,
    threads: usize,
    starts: Vec<String>,
}

impl Plan {
    fn parse(args: impl IntoIterator<Item = String>) -> Result<Plan, String> {
        let mut args = args.into_iter();
        let mut names = Vec::new();
        let mut openings: u32 = 20;
        let mut from: u32 = 0;
        let mut seed: u64 = 1;
        let mut limit: u32 = 600;
        let mut threads = std::thread::available_parallelism().map_or(1, |n| n.get());
        let mut starts = Vec::new();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--openings" => openings = number(&arg, args.next())?,
                "--from" => from = number(&arg, args.next())?,
                "--seed" => seed = number(&arg, args.next())?,
                "--limit" => limit = number(&arg, args.next())?,
                "--threads" => threads = number::<usize>(&arg, args.next())?.max(1),
                "--start" => starts.push(args.next().ok_or("--start needs a scenario file")?),
                _ if arg.starts_with("--") => {
                    return Err(format!("unknown option {arg}\n{USAGE}"));
                }
                _ => names.push(arg),
            }
        }
        let names: [String; 2] = names.try_into().map_err(|_| USAGE.to_owned())?;
        let players = [Spec::parse(&names[0])?, Spec::parse(&names[1])?];
        if from.checked_add(openings).is_none() {
            return Err("--from and --openings are too large together".to_owned());
        }
        Ok(Plan {
            names,
            players,
            openings,
            from,
            seed,
            limit,
            threads,
            starts,
        })
    }

    /// The openings of this run, all made before any game is played.
    fn openings(
        &self,
        rules: &Rules,
        board: &Board,
        starts: &[GameState],
    ) -> Result<Vec<GameState>, String> {
        (self.from..self.from + self.openings)
            .map(|number| {
                openings::opening(rules, board, starts, self.seed, number).ok_or_else(|| {
                    format!("opening {number}: no random turns from its start spare every piece")
                })
            })
            .collect()
    }
}

/// The whole number given to `option`.
fn number<T: std::str::FromStr>(option: &str, value: Option<String>) -> Result<T, String> {
    value
        .and_then(|value| value.parse().ok())
        .ok_or_else(|| format!("{option} needs a whole number\n{USAGE}"))
}

/// A scenario file to start games from.
fn load_start(path: &str, rules: &Rules, board: &Board) -> Result<GameState, String> {
    let state = ScenarioDocument::from_path(path)
        .and_then(|document| document.to_game_state_with_rules(board, rules))
        .map_err(|why| format!("{path}: {why}"))?;
    if state.phase() != Phase::Playing {
        return Err(format!("{path}: not a position in play"));
    }
    Ok(state)
}

fn run(args: impl IntoIterator<Item = String>) -> Result<(), String> {
    let plan = Plan::parse(args)?;
    let (rules, board) = (Rules::standard(), Board::standard());
    let starts = plan
        .starts
        .iter()
        .map(|path| load_start(path, &rules, &board))
        .collect::<Result<Vec<_>, _>>()?;
    let openings = plan.openings(&rules, &board, &starts)?;

    let starts_from = match plan.starts.as_slice() {
        [] => "random setups".to_owned(),
        files => files.join(" "),
    };
    println!(
        "A = {}, B = {} | {}, seed {}, openings {} from {}, {} random turns each, \
         at most {} actions a game\nstarting from {starts_from}",
        plan.names[0],
        plan.names[1],
        rules.id,
        plan.seed,
        plan.openings,
        plan.from,
        openings::RANDOM_TURNS_EACH,
        plan.limit,
    );
    let tally = batch::play_all(
        &openings,
        &rules,
        &board,
        plan.players,
        plan.limit,
        plan.threads,
        |index, [square, circle]| {
            let number = plan.from as usize + index;
            println!("opening {number:>4} | A as Square: {square:<28} | A as Circle: {circle}");
        },
    );
    print!("{tally}");
    println!(
        "times were measured with --threads {}, each thread playing one pair at a time",
        plan.threads
    );
    Ok(())
}

fn main() {
    if let Err(message) = run(std::env::args().skip(1)) {
        eprintln!("{message}");
        std::process::exit(2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> Result<Plan, String> {
        Plan::parse(line.split_whitespace().map(str::to_owned))
    }

    #[test]
    fn a_command_line_is_two_players_and_options() {
        let plan = parse("d2 n500").unwrap();
        assert_eq!(plan.names, ["d2", "n500"]);
        assert_eq!(
            (plan.openings, plan.from, plan.seed, plan.limit),
            (20, 0, 1, 600)
        );
        assert!(plan.threads >= 1 && plan.starts.is_empty());

        let plan = parse(
            "--openings 5 d1 --from 7 --seed 9 --limit 50 --threads 0 d2 --start a --start b",
        )
        .unwrap();
        assert_eq!(plan.names, ["d1", "d2"]);
        assert_eq!(
            (plan.openings, plan.from, plan.seed, plan.limit),
            (5, 7, 9, 50)
        );
        assert_eq!(plan.threads, 1);
        assert_eq!(plan.starts, ["a", "b"]);
    }

    #[test]
    fn a_command_line_that_means_nothing_is_refused() {
        for line in [
            "",
            "d1",
            "d1 d2 d3",
            "d1 x2",
            "d1 d2 --openings",
            "d1 d2 --openings many",
            "d1 d2 --openings -1",
            "d1 d2 --start",
            "d1 d2 --depth 3",
            "d1 d2 --from 4294967295 --openings 2",
        ] {
            assert!(parse(line).is_err(), "{line:?} was accepted");
        }
    }

    /// What `--from` promises.
    #[test]
    fn a_series_continued_is_the_series() {
        let (rules, board) = (Rules::standard(), Board::standard());
        let openings = |line: &str| {
            let plan = parse(line).unwrap();
            plan.openings(&rules, &board, &[]).unwrap()
        };
        let whole = openings("d1 d1 --openings 4");
        let mut parts = openings("d1 d1 --openings 2");
        parts.extend(openings("d1 d1 --openings 2 --from 2"));
        assert_eq!(parts, whole);
        assert_ne!(openings("d1 d1 --openings 4 --seed 2"), whole);
    }
}
