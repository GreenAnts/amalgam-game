//! `review FILE [--depth N] [--at TURN] [--setup I,J]`: where a recorded game
//! turned. `--at` draws the position after that many turns instead. `--setup`
//! names the fast setups a game began from, if the file does not say.

use std::collections::HashMap;

use amalgam_engine::{Board, Rules};
use amalgam_strategy::review::{review, GameFile};
use amalgam_strategy::setups::fast_start;
use amalgam_strategy::text::{piece_list, render};

fn run() -> Result<(), String> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut option = |name: &str| -> Result<Option<usize>, String> {
        let Some(i) = args.iter().position(|a| a == name) else {
            return Ok(None);
        };
        let number = args.get(i + 1).and_then(|n| n.parse().ok());
        let number = number.ok_or_else(|| format!("{name} needs a number"))?;
        args.drain(i..=i + 1);
        Ok(Some(number))
    };
    let depth = option("--depth")?.unwrap_or(4) as u32;
    let at = option("--at")?;
    let setup = match args.iter().position(|a| a == "--setup") {
        Some(i) => {
            let given = args.get(i + 1).cloned().unwrap_or_default();
            let numbers: Vec<usize> = given.split(',').filter_map(|n| n.parse().ok()).collect();
            let (&[square, circle], true) = (numbers.as_slice(), numbers.iter().all(|&n| n > 0))
            else {
                return Err("--setup takes two setup numbers from 1, e.g. 1,1".to_owned());
            };
            args.drain(i..=i + 1);
            Some((square - 1, circle - 1))
        }
        None => None,
    };
    let [path] = args.as_slice() else {
        return Err("usage: review FILE [--depth N] [--at TURN] [--setup I,J]".to_owned());
    };
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let (rules, board) = (Rules::standard(), Board::standard());
    let start = setup.map(|(square, circle)| fast_start(&board, square, circle));
    let game = GameFile::parse(&text, start, &rules, &board)?;

    if let Some(count) = at {
        let state = game.position_after(count, &rules, &board)?;
        let pieces = || state.pieces().iter().map(|(c, p)| (*c, *p));
        println!("{}", render(&board, pieces(), &HashMap::new()));
        print!("{}", piece_list(pieces()));
        println!("{:?} to move", state.current_side());
        return Ok(());
    }

    let found = review(&game, &rules, &board, depth)?;
    println!("{} turns: {}", found.turns, found.result);
    println!("\nRemovals");
    for line in &found.captures {
        println!("  {line}");
    }
    println!("\nTurning points (pieces and wins, {depth} turns deep)");
    for f in &found.findings {
        println!(
            "  turn {} {:?}  {}\n      {}",
            f.turn, f.side, f.record, f.what
        );
    }
    if found.findings.is_empty() {
        println!("  none found");
    }
    Ok(())
}

fn main() {
    if let Err(message) = run() {
        eprintln!("{message}");
        std::process::exit(1);
    }
}
