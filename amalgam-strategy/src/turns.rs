//! Whole turns: every position one turn can reach, and what a side can take
//! or threaten with one. All legality comes from the engine.

use std::collections::{HashMap, HashSet};

use amalgam_engine::{
    Action, ActionList, Board, Coord, GameState, Phase, Piece, PieceKind, Rules, SearchKey,
    SearchPosition, Side, WinResult,
};

use crate::text::c;

/// One complete turn: the actions and what they lead to.
#[derive(Clone)]
pub struct Turn {
    pub actions: Vec<Action>,
    pub pieces: Vec<(Coord, Piece)>,
    pub win: Option<WinResult>,
}

/// Every distinct position the side to move can reach with one whole turn.
pub fn enumerate_turns(pos: &mut SearchPosition<'_>) -> Vec<Turn> {
    collect_turns(pos, &|_| true)
}

/// Like [`enumerate_turns`], but only turns whose first action moves one of
/// the pieces now standing on `movers`.
pub fn enumerate_turns_of(pos: &mut SearchPosition<'_>, movers: &[Coord]) -> Vec<Turn> {
    collect_turns(pos, &|a| match a {
        Action::Move { from, .. } => movers.contains(from),
        Action::Swap(o) => movers.contains(&o.initiator) || movers.contains(&o.partner),
        Action::Launch { option, .. } => movers.contains(&option.launched_from),
        _ => true,
    })
}

fn collect_turns(pos: &mut SearchPosition<'_>, first: &dyn Fn(&Action) -> bool) -> Vec<Turn> {
    let mut out = Vec::new();
    let mut seen: HashSet<SearchKey> = HashSet::new();
    let side = pos.side_to_move();
    visit_turns_where(pos, side, first, &mut |pos, path| {
        if seen.insert(pos.key()) {
            out.push(Turn {
                actions: path.to_vec(),
                pieces: pos.pieces().collect(),
                win: pos.last_win(),
            });
        }
        true
    });
    out
}

/// Calls `leaf` at the end of every whole turn of `side`; stops when it
/// returns false.
pub fn visit_turns<F>(pos: &mut SearchPosition<'_>, side: Side, leaf: &mut F) -> bool
where
    F: FnMut(&SearchPosition<'_>, &[Action]) -> bool,
{
    visit_turns_where(pos, side, &|_| true, leaf)
}

fn visit_turns_where<F>(
    pos: &mut SearchPosition<'_>,
    side: Side,
    first: &dyn Fn(&Action) -> bool,
    leaf: &mut F,
) -> bool
where
    F: FnMut(&SearchPosition<'_>, &[Action]) -> bool,
{
    fn rec<F>(
        pos: &mut SearchPosition<'_>,
        side: Side,
        first: &dyn Fn(&Action) -> bool,
        path: &mut Vec<Action>,
        leaf: &mut F,
    ) -> bool
    where
        F: FnMut(&SearchPosition<'_>, &[Action]) -> bool,
    {
        let mut list = ActionList::new();
        pos.list_legal_actions(&mut list);
        for i in 0..list.len() {
            if path.is_empty() && !first(&list[i]) {
                continue;
            }
            path.push(list[i].clone());
            let token = pos.apply_listed(&list, i);
            let go_on = if pos.phase() != Phase::Playing || pos.side_to_move() != side {
                leaf(pos, path)
            } else {
                rec(pos, side, first, path, leaf)
            };
            pos.undo(token);
            path.pop();
            if !go_on {
                return false;
            }
        }
        true
    }
    rec(pos, side, first, &mut Vec::new(), leaf)
}

/// What the side to move could do with one turn.
#[derive(Default, Clone)]
pub struct Threats {
    /// A winning turn, if there is one.
    pub win: Option<Vec<Action>>,
    /// Enemy squares that at least one turn eliminates.
    pub killable: HashMap<Coord, Piece>,
    /// The turn removing the most enemy pieces.
    pub best_multi: Vec<(Coord, Piece)>,
    pub best_multi_actions: Vec<Action>,
}

pub fn threats(state: &GameState, rules: &Rules, board: &Board, side: Side) -> Threats {
    let mut s = state.clone();
    s.editor_set_current_side(side);
    let before: HashMap<Coord, Piece> = s
        .pieces()
        .iter()
        .filter(|(_, p)| p.side != side)
        .map(|(a, p)| (*a, *p))
        .collect();
    let mut t = Threats::default();
    let Ok(mut pos) = SearchPosition::new(&s, rules, board) else {
        return t;
    };
    visit_turns(&mut pos, side, &mut |pos, path| {
        if let Some(w) = pos.last_win() {
            if w.winner == side && t.win.is_none() {
                t.win = Some(path.to_vec());
            }
        }
        // Enemy pieces gone from their squares. A launched enemy piece has
        // only moved, so compare by count of each kind.
        let mut after_count: HashMap<PieceKind, i32> = HashMap::new();
        for (_, p) in pos.pieces() {
            if p.side != side {
                *after_count.entry(p.kind).or_default() += 1;
            }
        }
        let mut gone: Vec<(Coord, Piece)> = before
            .iter()
            .filter(|(a, p)| pos.piece_at(**a) != Some(**p))
            .map(|(a, p)| (*a, *p))
            .collect();
        gone.retain(|(_, p)| {
            let had = before.values().filter(|q| q.kind == p.kind).count() as i32;
            had > *after_count.get(&p.kind).unwrap_or(&0)
        });
        for (a, p) in &gone {
            t.killable.insert(*a, *p);
        }
        if gone.len() > t.best_multi.len() {
            gone.sort_by_key(|(a, _)| (a.x, a.y));
            t.best_multi = gone;
            t.best_multi_actions = path.to_vec();
        }
        true
    });
    t
}

/// How a turn can remove a piece standing on a square.
pub const BY_CONTACT: u8 = 1; // moving or swapping next to it
pub const BY_LAUNCH: u8 = 2; // a launch landing on or next to it
pub const BY_FIRE: u8 = 4;
pub const BY_WAVE: u8 = 8;
pub const BY_SAP: u8 = 16;

/// For every empty square: could `attacker` remove an enemy `kind` standing
/// there with one turn? Found by trying it: put the piece there and ask the
/// engine for every turn.
pub fn danger_map(
    state: &GameState,
    rules: &Rules,
    board: &Board,
    attacker: Side,
    kind: PieceKind,
) -> HashMap<Coord, u8> {
    let mut out = HashMap::new();
    let victim = Piece::new(kind, attacker.opposite());
    for y in -12..=12 {
        for x in -12..=12 {
            let at = c(x, y);
            if !board.is_on_board(at) || !state.is_empty(at) {
                continue;
            }
            if kind == PieceKind::Portal && !board.is_golden(at) {
                continue;
            }
            let mut s = state.clone();
            s.editor_set_piece(at, victim);
            s.editor_set_current_side(attacker);
            let Ok(mut pos) = SearchPosition::new(&s, rules, board) else {
                continue;
            };
            let victims_before = pos.pieces().filter(|(_, p)| *p == victim).count();
            let mut how = 0u8;
            visit_turns(&mut pos, attacker, &mut |pos, path| {
                if pos.piece_at(at) == Some(victim) {
                    return true;
                }
                // Gone from the square: killed, or only launched elsewhere?
                if pos.pieces().filter(|(_, p)| *p == victim).count() < victims_before {
                    how |= match path.last() {
                        Some(Action::Fire(_)) => BY_FIRE,
                        Some(Action::Wave(_)) => BY_WAVE,
                        Some(Action::Sap(_)) => BY_SAP,
                        _ if path.iter().any(|a| matches!(a, Action::Launch { .. })) => BY_LAUNCH,
                        _ => BY_CONTACT,
                    };
                }
                true
            });
            if how != 0 {
                out.insert(at, how);
            }
        }
    }
    out
}
