use amalgam_cli::{CliEffect, CliSession};
use amalgam_client::{DirectEngineClient, EngineClient};
use amalgam_engine::Board;
use amalgam_scenarios::load_named;
use std::io::{self, BufRead, Write};

fn main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let mut engine = DirectEngineClient::standard();
    let mut session = if args.iter().any(|arg| arg == "--setup") {
        CliSession::setup()
    } else {
        let session = CliSession::standard().unwrap_or_else(|_| CliSession::setup());
        if let Ok(document) = load_named("standard") {
            if let Ok(state) = document
                .to_game_state_with_rules(&Board::standard(), &amalgam_engine::Rules::standard())
            {
                let _ = engine.load_state(state);
            }
        }
        session
    };

    println!("AMALGAM");
    println!("Type :help for commands.");
    print!("> ");
    let _ = io::stdout().flush();

    for line in io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let response = session.execute(&line, &mut engine);
        for message in response.messages {
            println!("{message}");
        }
        if response.effect == CliEffect::Quit {
            break;
        }
        print!("> ");
        let _ = io::stdout().flush();
    }
}
