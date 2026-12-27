//! The vocabulary shared by every input source. Buttons, hotkeys and board
//! clicks all produce a [`Command`]; the page applies it. This is what keeps
//! "click the Fire chip" and "press F" from drifting apart.

use amalgam_client::ActionKind;
use amalgam_engine::{Coord, PieceKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Ability {
    Fire,
    Wave,
    Sap,
    Launch,
    Swap,
}

impl Ability {
    /// The gem an ability is shown in: its area takes that gem's colour, as
    /// the log's ability markers do (`ui/notation.rs`). Swap has none.
    pub fn gem(self) -> Option<PieceKind> {
        match self {
            Ability::Fire => Some(PieceKind::Ruby),
            Ability::Wave => Some(PieceKind::Pearl),
            Ability::Sap => Some(PieceKind::Amber),
            Ability::Launch => Some(PieceKind::Jade),
            Ability::Swap => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Ability::Fire => "Fire",
            Ability::Wave => "Wave",
            Ability::Sap => "Sap",
            Ability::Launch => "Launch",
            Ability::Swap => "Swap",
        }
    }

    /// The glyph shown on the dock's keycap.
    pub fn glyph(self) -> &'static str {
        match self {
            Ability::Fire => "F",
            Ability::Wave => "W",
            Ability::Sap => "S",
            Ability::Launch => "L",
            Ability::Swap => "\u{2194}",
        }
    }

    /// The client action kind whose options this ability offers.
    pub fn action_kind(self) -> ActionKind {
        match self {
            Ability::Fire => ActionKind::Fire,
            Ability::Wave => ActionKind::Wave,
            Ability::Sap => ActionKind::Sap,
            Ability::Launch => ActionKind::Launch,
            Ability::Swap => ActionKind::Swap,
        }
    }
}

/// Display name of a piece kind (tooltips, shortcut lists).
pub fn piece_name(kind: PieceKind) -> &'static str {
    match kind {
        PieceKind::Ruby => "Ruby",
        PieceKind::Pearl => "Pearl",
        PieceKind::Amber => "Amber",
        PieceKind::Jade => "Jade",
        PieceKind::Portal => "Portal",
        PieceKind::Void => "Void",
        PieceKind::Amalgam => "Amalgam",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// Choose a gem to place during setup (SET-01/02).
    Pick(PieceKind),
    /// Activate (or, if already active, cancel) an ability (ABL-01/17).
    Ability(Ability),
    EndTurn,
    /// Escape / contextual cancel (KEY-10).
    Cancel,
    Undo,
    Redo,
    /// Follow the nth opening on offer to the side to move (SET-07).
    UseOpening(usize),
    /// Stop following any opening; nothing already placed is undone (SET-10).
    CancelOpening,
    /// A click on a board coordinate.
    Click(Coord),
    /// A click inside the nth box of the Wave or Sap being aimed (ABL-13).
    /// The page works out which box the pointer is in; the interaction only
    /// decides what that means.
    ClickArea(usize),
}
