//! Board squares, pieces and actions as short text, for the strategy tools.

use std::collections::HashMap;

use amalgam_engine::{Action, Board, Coord, Piece, PieceKind, Side};

pub fn letter(p: Piece) -> char {
    let c = match p.kind {
        PieceKind::Amalgam => 'M',
        PieceKind::Void => 'V',
        PieceKind::Portal => 'O',
        PieceKind::Ruby => 'R',
        PieceKind::Pearl => 'P',
        PieceKind::Amber => 'A',
        PieceKind::Jade => 'J',
    };
    if p.side == Side::Square {
        c
    } else {
        c.to_ascii_lowercase()
    }
}

pub fn c(x: i32, y: i32) -> Coord {
    Coord::new(x, y)
}

pub fn fmt_c(at: Coord) -> String {
    format!("{},{}", at.x, at.y)
}

/// The board as text. Square is upper case, Circle lower case, `:` golden,
/// `.` standard. `marks` overrides the character drawn on a square.
pub fn render<I>(board: &Board, pieces: I, marks: &HashMap<Coord, char>) -> String
where
    I: IntoIterator<Item = (Coord, Piece)>,
{
    let pieces: HashMap<Coord, Piece> = pieces.into_iter().collect();
    let rows: Vec<i32> = (-12..=12)
        .rev()
        .filter(|&y| (-12..=12).any(|x| board.is_on_board(c(x, y))))
        .collect();
    let mut out = String::new();
    out.push_str("     ");
    for x in -12..=12i32 {
        out.push_str(if x < 0 { "- " } else { "  " });
    }
    out.push('\n');
    out.push_str("     ");
    for x in -12..=12i32 {
        out.push_str(&format!("{:<2}", x.abs() % 10));
    }
    out.push('\n');
    for y in rows {
        out.push_str(&format!("{y:>4} "));
        for x in -12..=12 {
            let at = c(x, y);
            let ch = if let Some(&m) = marks.get(&at) {
                m
            } else if let Some(&p) = pieces.get(&at) {
                letter(p)
            } else if !board.is_on_board(at) {
                ' '
            } else if board.is_golden(at) {
                ':'
            } else {
                '.'
            };
            out.push(ch);
            out.push(' ');
        }
        out.push('\n');
    }
    out
}

pub fn piece_list<I: IntoIterator<Item = (Coord, Piece)>>(pieces: I) -> String {
    let mut all: Vec<(Coord, Piece)> = pieces.into_iter().collect();
    all.sort_by_key(|(at, p)| (letter(*p), at.x, at.y));
    let side = |s: Side| {
        all.iter()
            .filter(|(_, p)| p.side == s)
            .map(|(at, p)| format!("{}{}", letter(*p), fmt_c(*at)))
            .collect::<Vec<_>>()
            .join(" ")
    };
    format!(
        "Square: {}\nCircle: {}\n",
        side(Side::Square),
        side(Side::Circle)
    )
}

pub fn kills_text(k: &[(Coord, Piece)]) -> String {
    if k.is_empty() {
        String::new()
    } else {
        let v: Vec<String> = k
            .iter()
            .map(|(at, p)| format!("{}{}", letter(*p), fmt_c(*at)))
            .collect();
        format!("  x[{}]", v.join(" "))
    }
}

/// The short text that names one atomic action; `do` matches against it.
pub fn action_key(a: &Action) -> String {
    match a {
        Action::Move { from, to } => format!("mv {}>{}", fmt_c(*from), fmt_c(*to)),
        Action::Swap(o) => format!("sw {}<>{}", fmt_c(o.initiator), fmt_c(o.partner)),
        Action::Launch { option, target } => format!(
            "ln {}>{} via {}+{}",
            fmt_c(option.launched_from),
            fmt_c(*target),
            fmt_c(option.pair.0),
            fmt_c(option.pair.1)
        ),
        Action::Fire(o) => format!(
            "fi {}+{} @{}",
            fmt_c(o.pair.0),
            fmt_c(o.pair.1),
            fmt_c(o.target)
        ),
        Action::Wave(o) => format!(
            "wv {}+{} d{},{}",
            fmt_c(o.pair.0),
            fmt_c(o.pair.1),
            o.direction.0,
            o.direction.1
        ),
        Action::Sap(o) => format!("sp {}+{}", fmt_c(o.pair.0), fmt_c(o.pair.1)),
        Action::EndTurn => "end".to_string(),
    }
}

pub fn actions_text(a: &[Action]) -> String {
    a.iter().map(action_key).collect::<Vec<_>>().join("; ")
}
