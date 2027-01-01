//! `watch SQUARE CIRCLE [TURNS] [--setup I,J] [--save FILE]`: one game between
//! two bots from two of the fast setups, turn by turn. Bots: `planner`,
//! `planner@N`, `dN`.

use amalgam_engine::{Board, Rules};
use amalgam_scenarios::from_game_state;
use amalgam_strategy::record::{bot, play};
use amalgam_strategy::review::game_file_text;
use amalgam_strategy::setups::fast_start;

fn run() -> Result<(), String> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut option = |name: &str| -> Option<String> {
        let i = args.iter().position(|a| a == name)?;
        let value = args.get(i + 1)?.clone();
        args.drain(i..=i + 1);
        Some(value)
    };
    let setup = option("--setup").unwrap_or_else(|| "1,1".to_owned());
    let save = option("--save");
    let usage = "usage: watch SQUARE CIRCLE [TURNS] [--setup I,J] [--save FILE]";
    let (Some(square), Some(circle)) = (args.first(), args.get(1)) else {
        return Err(usage.to_owned());
    };
    let turns: usize = match args.get(2) {
        Some(n) => n.parse().map_err(|_| usage.to_owned())?,
        None => 40,
    };
    let numbers: Vec<usize> = setup
        .split(',')
        .filter_map(|n| n.trim().parse().ok())
        .collect();
    let (&[i, j], true) = (numbers.as_slice(), numbers.iter().all(|&n| n > 0)) else {
        return Err("--setup takes two setup numbers from 1, e.g. 1,3".to_owned());
    };
    let (rules, board) = (Rules::standard(), Board::standard());
    let start = fast_start(&board, i - 1, j - 1);
    let mut first = bot(square, 1).ok_or_else(|| format!("unknown bot {square}"))?;
    let mut second = bot(circle, 2).ok_or_else(|| format!("unknown bot {circle}"))?;

    let record = play(
        start.clone(),
        &rules,
        &board,
        first.as_mut(),
        second.as_mut(),
        turns,
    );
    for (n, ply) in record.plies.iter().enumerate() {
        let lost = if ply.lost.is_empty() {
            String::new()
        } else {
            format!(" x[{}]", ply.lost)
        };
        println!(
            "{:>3} {:?}: {}{lost}  {}",
            n + 1,
            ply.side,
            ply.text,
            ply.note
        );
    }
    match record.winner {
        Some((side, method)) => println!("{side:?} wins ({method:?})"),
        None => println!("unfinished"),
    }
    if let Some(path) = save {
        let document = from_game_state(&start, format!("{square} vs {circle}"), "fast setups");
        let text = game_file_text(Some(&document), &record.history)?;
        std::fs::write(&path, text).map_err(|e| format!("{path}: {e}"))?;
        println!("saved to {path}");
    }
    Ok(())
}

fn main() {
    if let Err(message) = run() {
        eprintln!("{message}");
        std::process::exit(1);
    }
}
