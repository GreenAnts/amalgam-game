/// Which side a piece belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    Square,
    Circle,
}

impl Side {
    pub fn opposite(self) -> Side {
        match self {
            Side::Square => Side::Circle,
            Side::Circle => Side::Square,
        }
    }
}

/// The kind of a piece, independent of side.
///
/// This is a fixed, closed set (adding a genuinely new kind of piece is a
/// real rule change, not a playtesting tweak) -- but which *role* each kind
/// plays (which kinds are gems, which one is the wildcard, which are
/// nexus-capable, which pair up for which ability, etc.) is never
/// hardcoded against these variants anywhere outside `Rules`. Every other
/// module asks `Rules` "does this kind play role X", it never matches on
/// `PieceKind::Amalgam` or `PieceKind::Portal` directly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PieceKind {
    Amalgam,
    Void,
    Portal,
    Ruby,
    Pearl,
    Amber,
    Jade,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Piece {
    pub kind: PieceKind,
    pub side: Side,
}

impl Piece {
    pub const fn new(kind: PieceKind, side: Side) -> Self {
        Piece { kind, side }
    }
}
