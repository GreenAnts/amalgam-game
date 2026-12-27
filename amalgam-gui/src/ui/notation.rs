//! Colour-coding for notation lines, modelled on the web client's log. It is
//! purely lexical: it classifies the engine's own text and never re-derives
//! its meaning, and a contract test below runs real engine output through it
//! so any drift in the notation shows up as a failing test.
//!
//! Grammar (engine `notation.rs`): `0S:` / `12C:` turn prefix, piece codes
//! `rG pG aG jG A V P`, ability markers `#F #W #S #L`, coordinates `(x,y)`,
//! and the symbols `~ @ ! +`.

use amalgam_engine::PieceKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    /// The `0S:` turn and side prefix.
    Meta,
    Piece(PieceKind),
    /// `#F`, `#W`, `#S`, `#L`, carrying the gem whose colour it borrows
    /// (Fire is Ruby's, Wave Pearl's, Sap Amber's, Launch Jade's).
    Ability(PieceKind),
    Coord,
    Symbol,
    Space,
}

fn ability_gem(letter: u8) -> Option<PieceKind> {
    match letter {
        b'F' => Some(PieceKind::Ruby),
        b'W' => Some(PieceKind::Pearl),
        b'S' => Some(PieceKind::Amber),
        b'L' => Some(PieceKind::Jade),
        _ => None,
    }
}

fn gem_piece(letter: u8) -> Option<PieceKind> {
    match letter {
        b'r' => Some(PieceKind::Ruby),
        b'p' => Some(PieceKind::Pearl),
        b'a' => Some(PieceKind::Amber),
        b'j' => Some(PieceKind::Jade),
        _ => None,
    }
}

pub fn lex(line: &str) -> Vec<(TokenKind, &str)> {
    let bytes = line.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0;

    let digits = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
    if digits > 0
        && matches!(bytes.get(digits), Some(b'S' | b'C'))
        && bytes.get(digits + 1) == Some(&b':')
    {
        tokens.push((TokenKind::Meta, &line[..digits + 2]));
        i = digits + 2;
    }

    while i < bytes.len() {
        let (kind, len) = match bytes[i] {
            b' ' => (
                TokenKind::Space,
                bytes[i..].iter().take_while(|b| **b == b' ').count(),
            ),
            b'(' => match line[i..].find(')') {
                Some(close) => (TokenKind::Coord, close + 1),
                None => (TokenKind::Symbol, 1),
            },
            b'#' if bytes.get(i + 1).copied().and_then(ability_gem).is_some() => {
                let gem = ability_gem(bytes[i + 1]).expect("checked above");
                (TokenKind::Ability(gem), 2)
            }
            letter if bytes.get(i + 1) == Some(&b'G') && gem_piece(letter).is_some() => (
                TokenKind::Piece(gem_piece(letter).expect("checked above")),
                2,
            ),
            b'A' => (TokenKind::Piece(PieceKind::Amalgam), 1),
            b'V' => (TokenKind::Piece(PieceKind::Void), 1),
            b'P' => (TokenKind::Piece(PieceKind::Portal), 1),
            _ => {
                // Anything else is a symbol; step by whole characters.
                let width = line[i..].chars().next().map_or(1, char::len_utf8);
                (TokenKind::Symbol, width)
            }
        };
        tokens.push((kind, &line[i..i + len]));
        i += len;
    }
    tokens
}

#[cfg(test)]
mod tests {
    use super::*;
    use TokenKind::*;

    fn kinds(line: &str) -> Vec<TokenKind> {
        lex(line)
            .into_iter()
            .filter(|(k, _)| *k != Space)
            .map(|(k, _)| k)
            .collect()
    }

    #[test]
    fn a_setup_line_is_a_prefix_then_gems_and_coordinates() {
        let line = "0S: aG(2,-7) jG(3,-7) pG(6,-7) rG(4,-8)";
        let tokens = lex(line);
        assert_eq!(tokens[0], (Meta, "0S:"));
        assert_eq!(
            kinds(line),
            vec![
                Meta,
                Piece(PieceKind::Amber),
                Coord,
                Piece(PieceKind::Jade),
                Coord,
                Piece(PieceKind::Pearl),
                Coord,
                Piece(PieceKind::Ruby),
                Coord,
            ]
        );
        assert_eq!(
            tokens.iter().map(|(_, t)| *t).collect::<String>(),
            line,
            "lexing loses nothing"
        );
    }

    #[test]
    fn ability_markers_borrow_their_gems_colour_and_symbols_are_kept() {
        let line = "12C: pG(1,2)~(3,4) #F+ (5,6) (7,8) !aG(9,9) #L";
        let k = kinds(line);
        assert_eq!(k[0], Meta);
        assert!(k.contains(&Ability(PieceKind::Ruby)), "{k:?}");
        assert!(k.contains(&Ability(PieceKind::Jade)), "{k:?}");
        assert_eq!(k.iter().filter(|t| **t == Symbol).count(), 3, "~ + !");
        assert_eq!(k.iter().filter(|t| **t == Coord).count(), 5);
    }

    #[test]
    fn other_piece_codes_and_odd_text_never_panic_or_lose_characters() {
        for line in [
            "1S: P(1,1)@V(2,2)",
            "3C: A(0,0)~(1,0)",
            "(",
            "é~",
            "",
            "S:",
            "0S:",
        ] {
            let rebuilt: String = lex(line).iter().map(|(_, t)| *t).collect();
            assert_eq!(rebuilt, line);
        }
        assert_eq!(
            kinds("1S: P(1,1)@V(2,2)"),
            vec![
                Meta,
                Piece(PieceKind::Portal),
                Coord,
                Symbol,
                Piece(PieceKind::Void),
                Coord
            ]
        );
    }

    #[test]
    fn contract_real_engine_setup_lines_are_fully_classified() {
        // If the engine's notation ever changes shape, this fails.
        use amalgam_client::EngineClient;
        let mut client = amalgam_client::DirectEngineClient::standard();
        while client.view().phase == amalgam_client::GamePhase::Setup {
            let side = client.view().current_side;
            let kind = client
                .available_setup_gems()
                .into_iter()
                .find(|k| client.setup_gem_remaining(*k, side) > 0)
                .expect("a gem remains");
            let coord = client.valid_setup_coords()[0];
            client
                .apply(amalgam_client::ActionIntent::SetupGem { kind, coord })
                .unwrap();
        }
        let lines = client.history();
        assert_eq!(lines.len(), 2, "one setup line per side: {lines:?}");
        for line in &lines {
            let k = kinds(line);
            assert_eq!(k[0], Meta, "{line}");
            assert_eq!(
                k.iter().filter(|t| matches!(t, Piece(_))).count(),
                8,
                "{line}"
            );
            assert_eq!(k.iter().filter(|t| **t == Coord).count(), 8, "{line}");
            assert_eq!(k.iter().filter(|t| **t == Symbol).count(), 0, "{line}");
        }
    }
}
