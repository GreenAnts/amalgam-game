//! The interaction state machine: what a click, hotkey or hover *means* right
//! now. Pure: it reads [`Facts`] (a borrowed, already-fetched view of the
//! authoritative state) and never touches the engine or egui. The renderer
//! only displays what this layer decides; spec row IDs (SET-, MOV-, ABL-) are
//! cited by the tests below.

use super::areas::{AreaBox, AreaOption};
use super::command::{Ability, Command};
use amalgam_client::{ActionIntent, ActionKind, ActionOption, GamePhase, PieceView};
use amalgam_engine::{Coord, PieceKind, Side};

/// Everything the state machine may consult, fetched once per state change.
#[derive(Debug, Clone, Copy)]
pub struct Facts<'a> {
    pub phase: GamePhase,
    pub side: Side,
    /// Legal actions, in the engine's canonical order.
    pub options: &'a [ActionOption],
    /// Every Wave and Sap the player could fire, one per engine option
    /// rather than one per target (see `areas.rs`).
    pub areas: &'a [AreaOption],
    pub pieces: &'a [PieceView],
    pub setup_coords: &'a [Coord],
    pub setup_remaining: &'a [(PieceKind, u32)],
}

/// Why an ability control is (not) usable. Drives muted styling + tooltips.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbilityState {
    Available,
    /// The engine reports no option right now (ABL-18).
    NoOptions,
}

impl Facts<'_> {
    fn piece_at(&self, coord: Coord) -> Option<PieceView> {
        self.pieces.iter().copied().find(|p| p.coord == coord)
    }

    fn of_kind(&self, kind: ActionKind) -> impl Iterator<Item = &ActionOption> {
        self.options.iter().filter(move |o| o.kind == kind)
    }

    pub fn ability_state(&self, ability: Ability) -> AbilityState {
        let has_option = match ability {
            // An area ability is usable when there is an area to aim at: a
            // lit chip that could offer nothing to click must not exist.
            Ability::Wave | Ability::Sap => areas_of(self, ability).next().is_some(),
            _ => self.of_kind(ability.action_kind()).next().is_some(),
        };
        if self.phase == GamePhase::Playing && has_option {
            AbilityState::Available
        } else {
            AbilityState::NoOptions
        }
    }

    pub fn setup_remaining_of(&self, kind: PieceKind) -> u32 {
        self.setup_remaining
            .iter()
            .find(|(k, _)| *k == kind)
            .map_or(0, |&(_, n)| n)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Targeting {
    /// Choose the enemy piece to burn (ABL-08..10, 22, 23).
    FireTarget,
    /// Choose which piece to launch (ABL-03/04).
    LaunchSource,
    /// Choose where `piece` lands (ABL-04..07).
    LaunchLanding { piece: Coord },
    /// Choose the first swap participant (ABL-02, 37, 41).
    SwapFirst,
    /// Choose the partner for `first` (ABL-42/43/45).
    SwapSecond { first: Coord },
    /// Choose which Wave or Sap to fire (ABL-11..16, ABL-24..26). The area is
    /// the target, not a piece inside it. Only ever holds `Ability::Wave` or
    /// `Ability::Sap`.
    Area(Ability),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Interaction {
    Idle,
    /// Setup phase; `Some` once a gem is chosen (SET-01).
    Setup(Option<PieceKind>),
    /// A piece is selected (MOV-01).
    Selected(Coord),
    Targeting(Targeting),
}

/// What the board should currently highlight, independent of hover.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Overlays {
    pub selected: Option<Coord>,
    /// Secondary highlights for the pieces sourcing an ability.
    pub sources: Vec<Coord>,
    /// Actionable coordinates (destinations, placements, targets).
    pub targets: Vec<Coord>,
    /// While a Wave or Sap is being aimed: the box of every area that can be
    /// picked, in the engine's order. Which one the pointer is in is
    /// `GamePage::focused_area`, an index into this list.
    pub areas: Vec<AreaBox>,
}

fn push_unique(list: &mut Vec<Coord>, coord: Coord) {
    if !list.contains(&coord) {
        list.push(coord);
    }
}

impl Interaction {
    /// The resting interaction for a phase.
    pub fn resting(phase: GamePhase) -> Interaction {
        match phase {
            GamePhase::Setup => Interaction::Setup(None),
            GamePhase::Playing | GamePhase::GameOver => Interaction::Idle,
        }
    }

    /// The ability whose targeting is in progress, if any.
    pub fn active_ability(self) -> Option<Ability> {
        match self {
            Interaction::Targeting(Targeting::FireTarget) => Some(Ability::Fire),
            Interaction::Targeting(Targeting::LaunchSource | Targeting::LaunchLanding { .. }) => {
                Some(Ability::Launch)
            }
            Interaction::Targeting(Targeting::SwapFirst | Targeting::SwapSecond { .. }) => {
                Some(Ability::Swap)
            }
            Interaction::Targeting(Targeting::Area(ability)) => Some(ability),
            _ => None,
        }
    }

    /// The gem chosen for placement, if any.
    pub fn setup_kind(self) -> Option<PieceKind> {
        match self {
            Interaction::Setup(kind) => kind,
            _ => None,
        }
    }

    /// Drops a stale selection after the authoritative state changed
    /// (MOV-18) or the phase moved on (SET-12).
    pub fn revalidated(self, facts: &Facts) -> Interaction {
        let still_valid = match self {
            Interaction::Idle => facts.phase != GamePhase::Setup,
            Interaction::Setup(_) => facts.phase == GamePhase::Setup,
            Interaction::Selected(at) => {
                facts.phase == GamePhase::Playing
                    && facts.piece_at(at).is_some_and(|p| p.side == facts.side)
            }
            Interaction::Targeting(_) => {
                facts.phase == GamePhase::Playing
                    && self
                        .active_ability()
                        .is_some_and(|a| facts.ability_state(a) == AbilityState::Available)
            }
        };
        if still_valid {
            self
        } else {
            Interaction::resting(facts.phase)
        }
    }

    /// Applies a board-related command. Returns the action to commit, if the
    /// command completes one. `EndTurn`/`Undo`/`Redo` are the page's business.
    pub fn handle(&mut self, command: Command, facts: &Facts) -> Option<ActionIntent> {
        match command {
            Command::Pick(kind) => {
                self.pick(kind, facts);
                None
            }
            Command::Ability(ability) => {
                self.activate(ability, facts);
                None
            }
            Command::Cancel => {
                self.cancel();
                None
            }
            Command::Click(coord) => self.click(coord, facts),
            Command::ClickArea(index) => self.click_area(index, facts),
            Command::EndTurn
            | Command::Undo
            | Command::Redo
            | Command::UseOpening(_)
            | Command::CancelOpening => None,
        }
    }

    fn pick(&mut self, kind: PieceKind, facts: &Facts) {
        let Interaction::Setup(current) = *self else {
            return;
        };
        if facts.phase != GamePhase::Setup || facts.setup_remaining_of(kind) == 0 {
            return;
        }
        // Choosing the selected gem again clears it (mirrors MOV-02).
        *self = Interaction::Setup((current != Some(kind)).then_some(kind));
    }

    fn cancel(&mut self) {
        *self = match *self {
            Interaction::Selected(_) | Interaction::Targeting(_) => Interaction::Idle, // MOV-14, ABL-17
            Interaction::Setup(Some(_)) => Interaction::Setup(None),
            other => other,
        };
    }

    fn activate(&mut self, ability: Ability, facts: &Facts) {
        // Activating the active ability again cancels it (ABL-17, ABL-44).
        if self.active_ability() == Some(ability) {
            *self = Interaction::Idle;
            return;
        }
        if facts.ability_state(ability) != AbilityState::Available {
            return;
        }
        if !matches!(
            *self,
            Interaction::Idle | Interaction::Selected(_) | Interaction::Targeting(_)
        ) {
            return;
        }
        *self = match ability {
            Ability::Fire => Interaction::Targeting(Targeting::FireTarget),
            Ability::Launch => {
                let mut sources = Vec::new();
                for piece in launch_sources(facts) {
                    push_unique(&mut sources, piece);
                }
                match sources.as_slice() {
                    // One unambiguous source: skip straight to landings (ABL-07).
                    [only] => Interaction::Targeting(Targeting::LaunchLanding { piece: *only }),
                    _ => Interaction::Targeting(Targeting::LaunchSource),
                }
            }
            Ability::Swap => match *self {
                // A selected participant skips the first stage (ABL-37).
                Interaction::Selected(at) if swap_partners(facts, at).next().is_some() => {
                    Interaction::Targeting(Targeting::SwapSecond { first: at })
                }
                _ => Interaction::Targeting(Targeting::SwapFirst),
            },
            // Always aimed, even when only one area exists (ABL-29): firing
            // is a click on the area, never a side effect of choosing it.
            Ability::Wave | Ability::Sap => Interaction::Targeting(Targeting::Area(ability)),
        };
    }

    fn click(&mut self, coord: Coord, facts: &Facts) -> Option<ActionIntent> {
        match *self {
            Interaction::Setup(Some(kind)) => {
                // Valid placement commits (SET-05); anything else keeps the
                // selection without a message (SET-06).
                facts
                    .setup_coords
                    .contains(&coord)
                    .then_some(ActionIntent::SetupGem { kind, coord })
            }
            Interaction::Setup(None) => None,
            Interaction::Idle => {
                if facts.phase == GamePhase::Playing
                    && facts.piece_at(coord).is_some_and(|p| p.side == facts.side)
                {
                    *self = Interaction::Selected(coord); // MOV-01, MOV-04
                }
                None
            }
            Interaction::Selected(at) => self.click_selected(at, coord, facts),
            Interaction::Targeting(targeting) => self.click_targeting(targeting, coord, facts),
        }
    }

    fn click_selected(&mut self, at: Coord, coord: Coord, facts: &Facts) -> Option<ActionIntent> {
        if coord == at {
            *self = Interaction::Idle; // MOV-02
            return None;
        }
        if let Some(intent) = move_intent(facts, at, coord) {
            return Some(intent); // MOV-07, MOV-11
        }
        if facts.piece_at(coord).is_some_and(|p| p.side == facts.side) {
            *self = Interaction::Selected(coord); // MOV-03
        }
        None // MOV-08, MOV-09
    }

    fn click_targeting(
        &mut self,
        targeting: Targeting,
        coord: Coord,
        facts: &Facts,
    ) -> Option<ActionIntent> {
        match targeting {
            Targeting::FireTarget => fire_intent(facts, coord), // ABL-10, ABL-23
            Targeting::LaunchSource => {
                if launch_sources(facts).any(|p| p == coord) {
                    *self = Interaction::Targeting(Targeting::LaunchLanding { piece: coord });
                }
                None
            }
            Targeting::LaunchLanding { piece } => {
                if let Some(intent) = launch_intent(facts, piece, coord) {
                    return Some(intent); // ABL-06
                }
                if launch_sources(facts).any(|p| p == coord) {
                    *self = Interaction::Targeting(Targeting::LaunchLanding { piece: coord });
                }
                None
            }
            Targeting::SwapFirst => {
                if swap_partners(facts, coord).next().is_some() {
                    *self = Interaction::Targeting(Targeting::SwapSecond { first: coord });
                    // ABL-42
                }
                None
            }
            Targeting::SwapSecond { first } => swap_intent(facts, first, coord), // ABL-43
            // An area is aimed at by pointing into its box, which is
            // `click_area`; a click on an intersection means nothing here.
            Targeting::Area(_) => None,
        }
    }

    /// A click inside the `index`th box of the ability being aimed (ABL-13,
    /// ABL-16, ABL-25): fires that area. The box, not any intersection or
    /// piece within it, is the target.
    fn click_area(&mut self, index: usize, facts: &Facts) -> Option<ActionIntent> {
        let Interaction::Targeting(Targeting::Area(ability)) = *self else {
            return None;
        };
        areas_of(facts, ability).nth(index).map(|area| area.intent)
    }

    /// The highlights for this interaction, ignoring hover.
    pub fn overlays(&self, facts: &Facts) -> Overlays {
        let mut out = Overlays::default();
        match *self {
            Interaction::Idle => {}
            Interaction::Setup(Some(_)) => out.targets = facts.setup_coords.to_vec(),
            Interaction::Setup(None) => {}
            Interaction::Selected(at) => {
                out.selected = Some(at);
                for o in facts.of_kind(ActionKind::Move) {
                    if let ActionIntent::Move { from, to } = o.action {
                        if from == at {
                            push_unique(&mut out.targets, to);
                        }
                    }
                }
            }
            Interaction::Targeting(Targeting::FireTarget) => {
                for o in facts.of_kind(ActionKind::Fire) {
                    if let ActionIntent::Fire { target, .. } = o.action {
                        push_unique(&mut out.targets, target);
                    }
                }
            }
            Interaction::Targeting(Targeting::LaunchSource) => {
                for piece in launch_sources(facts) {
                    push_unique(&mut out.targets, piece);
                }
            }
            Interaction::Targeting(Targeting::LaunchLanding { piece }) => {
                out.selected = Some(piece);
                for o in facts.of_kind(ActionKind::Launch) {
                    if let ActionIntent::Launch {
                        pair, piece: p, to, ..
                    } = o.action
                    {
                        if p == piece {
                            push_unique(&mut out.sources, pair.0);
                            push_unique(&mut out.sources, pair.1);
                            push_unique(&mut out.targets, to);
                        }
                    }
                }
            }
            Interaction::Targeting(Targeting::SwapFirst) => {
                for o in facts.of_kind(ActionKind::Swap) {
                    if let ActionIntent::Swap { portal, target } = o.action {
                        push_unique(&mut out.targets, portal);
                        push_unique(&mut out.targets, target);
                    }
                }
            }
            Interaction::Targeting(Targeting::SwapSecond { first }) => {
                out.selected = Some(first);
                for partner in swap_partners(facts, first) {
                    push_unique(&mut out.targets, partner);
                }
            }
            Interaction::Targeting(Targeting::Area(ability)) => {
                out.areas = areas_of(facts, ability).map(|area| area.bbox).collect();
            }
        }
        out
    }

    /// The exact action that a click at the pointer would commit right now,
    /// used for previews (MOV-05/10, ABL-05/09/22/45, ABL-12/15). `coord` is
    /// the intersection under the pointer and `area` the box it is in (see
    /// [`Self::hover_area`]); which of them counts depends on how the
    /// interaction is being aimed. `None` when a click would not complete an
    /// action.
    pub fn hover_intent(
        &self,
        coord: Option<Coord>,
        area: Option<usize>,
        facts: &Facts,
    ) -> Option<ActionIntent> {
        let mut probe = *self;
        match *self {
            Interaction::Targeting(Targeting::Area(_)) => probe.click_area(area?, facts),
            _ => probe.click(coord?, facts),
        }
    }

    /// Which of the boxes in [`Overlays::areas`] the pointer is aiming at, if
    /// any: where a click would fire, and what to emphasise. `point` is the
    /// pointer's position in grid space, so a box is hit anywhere inside it,
    /// not only on an intersection (ABL-16: the rendered area is the hitbox).
    pub fn hover_area(&self, point: (f32, f32), facts: &Facts) -> Option<usize> {
        match *self {
            Interaction::Targeting(Targeting::Area(ability)) => {
                focused_area(facts, ability, point).map(|(index, _)| index)
            }
            _ => None,
        }
    }

    /// Source pairs to highlight subtly while the pointer is on `coord` or in
    /// box `area` (ABL-09, ABL-23: every contributing Fire pair, not one
    /// picked early; ABL-12: the pair behind the area under the pointer).
    pub fn hover_sources(
        &self,
        coord: Option<Coord>,
        area: Option<usize>,
        facts: &Facts,
    ) -> Vec<Coord> {
        let mut sources = Vec::new();
        if let (Interaction::Targeting(Targeting::Area(ability)), Some(index)) = (*self, area) {
            if let Some(area) = areas_of(facts, ability).nth(index) {
                push_unique(&mut sources, area.sources.0);
                push_unique(&mut sources, area.sources.1);
            }
        }
        if let (Interaction::Targeting(Targeting::FireTarget), Some(coord)) = (*self, coord) {
            for o in facts.of_kind(ActionKind::Fire) {
                if let ActionIntent::Fire {
                    first,
                    second,
                    target,
                    ..
                } = o.action
                {
                    if target == coord {
                        push_unique(&mut sources, first);
                        push_unique(&mut sources, second);
                    }
                }
            }
        }
        sources
    }
}

/// The areas of one ability, in the engine's order. The index into this
/// sequence is what `Overlays::areas` and `Interaction::hover_area` share.
fn areas_of<'a>(facts: &'a Facts, ability: Ability) -> impl Iterator<Item = &'a AreaOption> + 'a {
    facts.areas.iter().filter(move |a| a.ability == ability)
}

/// The area the pointer at `point` (grid space) is aiming at, with its index
/// among `areas_of`. Where several boxes overlap there, the one whose centre
/// is nearest the pointer wins (ABL-26), and an exact tie goes to the earlier
/// one in the engine's order, so the choice is always the same for the same
/// position. Distances in grid space compare the same as on screen, whatever
/// the board's rotation or scale.
fn focused_area<'a>(
    facts: &'a Facts,
    ability: Ability,
    point: (f32, f32),
) -> Option<(usize, &'a AreaOption)> {
    let mut under = areas_of(facts, ability)
        .enumerate()
        .filter(|(_, area)| area.bbox.contains(point));
    let first = under.next()?;
    let Some(second) = under.next() else {
        return Some(first);
    };
    let distance = |area: &AreaOption| {
        let centre = area.bbox.center();
        (centre.0 - point.0).powi(2) + (centre.1 - point.1).powi(2)
    };
    [first, second]
        .into_iter()
        .chain(under)
        .min_by(|a, b| distance(a.1).total_cmp(&distance(b.1)))
}

fn move_intent(facts: &Facts, from: Coord, to: Coord) -> Option<ActionIntent> {
    facts
        .of_kind(ActionKind::Move)
        .map(|o| o.action)
        .find(|a| matches!(a, ActionIntent::Move { from: f, to: t } if *f == from && *t == to))
}

fn fire_intent(facts: &Facts, target: Coord) -> Option<ActionIntent> {
    // Options arrive in the engine's canonical order; the first one that
    // reaches the target is the deterministic choice (ABL-10).
    facts
        .of_kind(ActionKind::Fire)
        .map(|o| o.action)
        .find(|a| matches!(a, ActionIntent::Fire { target: t, .. } if *t == target))
}

fn launch_sources<'a>(facts: &'a Facts) -> impl Iterator<Item = Coord> + 'a {
    facts
        .of_kind(ActionKind::Launch)
        .filter_map(|o| match o.action {
            ActionIntent::Launch { piece, .. } => Some(piece),
            _ => None,
        })
}

fn launch_intent(facts: &Facts, piece: Coord, to: Coord) -> Option<ActionIntent> {
    facts.of_kind(ActionKind::Launch).map(|o| o.action).find(
        |a| matches!(a, ActionIntent::Launch { piece: p, to: t, .. } if *p == piece && *t == to),
    )
}

/// The coordinates that can be swapped with `participant`.
fn swap_partners<'a>(facts: &'a Facts, participant: Coord) -> impl Iterator<Item = Coord> + 'a {
    facts
        .of_kind(ActionKind::Swap)
        .filter_map(move |o| match o.action {
            ActionIntent::Swap { portal, target } if portal == participant => Some(target),
            ActionIntent::Swap { portal, target } if target == participant => Some(portal),
            _ => None,
        })
}

fn swap_intent(facts: &Facts, first: Coord, second: Coord) -> Option<ActionIntent> {
    facts.of_kind(ActionKind::Swap).map(|o| o.action).find(|a| {
        matches!(a, ActionIntent::Swap { portal, target }
            if (*portal == first && *target == second) || (*portal == second && *target == first))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::areas::axis_of;

    const C: fn(i32, i32) -> Coord = Coord::new;

    struct World {
        options: Vec<ActionOption>,
        areas: Vec<AreaOption>,
        pieces: Vec<PieceView>,
        setup_coords: Vec<Coord>,
        remaining: Vec<(PieceKind, u32)>,
        phase: GamePhase,
    }

    impl World {
        fn playing() -> Self {
            World {
                options: Vec::new(),
                areas: Vec::new(),
                pieces: Vec::new(),
                setup_coords: Vec::new(),
                remaining: Vec::new(),
                phase: GamePhase::Playing,
            }
        }
        fn piece(mut self, x: i32, y: i32, kind: PieceKind, side: Side) -> Self {
            self.pieces.push(PieceView {
                coord: C(x, y),
                kind,
                side,
            });
            self
        }
        fn option(mut self, action: ActionIntent, kind: ActionKind, target: Option<Coord>) -> Self {
            self.options.push(ActionOption {
                action,
                kind,
                target,
            });
            self
        }
        /// A Wave or Sap over `covered`, fired by `pair`, eliminating
        /// `targets`. Like the real client, it lists one option per target and
        /// one area for them all.
        fn area(
            mut self,
            ability: Ability,
            pair: ((i32, i32), (i32, i32)),
            covered: &[(i32, i32)],
            targets: &[(i32, i32)],
        ) -> Self {
            let sources = (C(pair.0 .0, pair.0 .1), C(pair.1 .0, pair.1 .1));
            let targets: Vec<Coord> = targets.iter().map(|&(x, y)| C(x, y)).collect();
            let intent_for = |target| match ability {
                Ability::Sap => ActionIntent::Sap {
                    first: sources.0,
                    second: sources.1,
                    target,
                    amplified: false,
                },
                _ => ActionIntent::Wave {
                    first: sources.0,
                    second: sources.1,
                    target,
                    amplified: false,
                },
            };
            for &target in &targets {
                self.options.push(ActionOption {
                    action: intent_for(target),
                    kind: ability.action_kind(),
                    target: Some(target),
                });
            }
            let covered: Vec<Coord> = covered.iter().map(|&(x, y)| C(x, y)).collect();
            let bbox = AreaBox::around(&covered, axis_of(sources.0, sources.1))
                .expect("a test area covers something");
            self.areas.push(AreaOption {
                ability,
                intent: intent_for(targets[0]),
                sources,
                covered,
                targets,
                bbox,
            });
            self
        }
        fn mv(self, from: (i32, i32), to: (i32, i32)) -> Self {
            let (f, t) = (C(from.0, from.1), C(to.0, to.1));
            self.option(
                ActionIntent::Move { from: f, to: t },
                ActionKind::Move,
                Some(t),
            )
        }
        fn facts(&self) -> Facts<'_> {
            Facts {
                phase: self.phase,
                side: Side::Square,
                options: &self.options,
                areas: &self.areas,
                pieces: &self.pieces,
                setup_coords: &self.setup_coords,
                setup_remaining: &self.remaining,
            }
        }
    }

    fn base() -> World {
        World::playing()
            .piece(0, 0, PieceKind::Ruby, Side::Square)
            .piece(0, 2, PieceKind::Pearl, Side::Square)
            .piece(5, 5, PieceKind::Amber, Side::Circle)
            .mv((0, 0), (1, 0))
            .mv((0, 0), (0, 1))
    }

    #[test]
    fn mov_01_click_own_piece_selects_it_and_offers_its_destinations() {
        let w = base();
        let mut i = Interaction::Idle;
        assert_eq!(i.handle(Command::Click(C(0, 0)), &w.facts()), None);
        assert_eq!(i, Interaction::Selected(C(0, 0)));
        let o = i.overlays(&w.facts());
        assert_eq!(o.selected, Some(C(0, 0)));
        assert_eq!(o.targets, vec![C(1, 0), C(0, 1)]);
    }

    #[test]
    fn mov_04_a_piece_with_no_moves_is_still_selectable() {
        let w = base();
        let mut i = Interaction::Idle;
        i.handle(Command::Click(C(0, 2)), &w.facts());
        assert_eq!(i, Interaction::Selected(C(0, 2)));
        assert!(i.overlays(&w.facts()).targets.is_empty());
    }

    #[test]
    fn mov_02_clicking_the_selected_piece_clears_selection() {
        let w = base();
        let mut i = Interaction::Selected(C(0, 0));
        i.handle(Command::Click(C(0, 0)), &w.facts());
        assert_eq!(i, Interaction::Idle);
    }

    #[test]
    fn mov_03_clicking_another_own_piece_replaces_selection() {
        let w = base();
        let mut i = Interaction::Selected(C(0, 0));
        i.handle(Command::Click(C(0, 2)), &w.facts());
        assert_eq!(i, Interaction::Selected(C(0, 2)));
    }

    #[test]
    fn mov_07_clicking_a_legal_destination_commits_exactly_that_move() {
        let w = base();
        let mut i = Interaction::Selected(C(0, 0));
        let got = i.handle(Command::Click(C(1, 0)), &w.facts());
        assert_eq!(
            got,
            Some(ActionIntent::Move {
                from: C(0, 0),
                to: C(1, 0)
            })
        );
    }

    #[test]
    fn mov_08_09_invalid_and_enemy_clicks_change_nothing() {
        let w = base();
        let mut i = Interaction::Selected(C(0, 0));
        assert_eq!(i.handle(Command::Click(C(9, 9)), &w.facts()), None);
        assert_eq!(i.handle(Command::Click(C(5, 5)), &w.facts()), None);
        assert_eq!(i, Interaction::Selected(C(0, 0)));
    }

    #[test]
    fn mov_14_escape_clears_selection() {
        let w = base();
        let mut i = Interaction::Selected(C(0, 0));
        i.handle(Command::Cancel, &w.facts());
        assert_eq!(i, Interaction::Idle);
    }

    #[test]
    fn mov_05_hovering_a_destination_yields_the_exact_action_to_preview() {
        let w = base();
        let i = Interaction::Selected(C(0, 0));
        assert_eq!(
            i.hover_intent(Some(C(0, 1)), None, &w.facts()),
            Some(ActionIntent::Move {
                from: C(0, 0),
                to: C(0, 1)
            })
        );
        assert_eq!(i.hover_intent(Some(C(9, 9)), None, &w.facts()), None);
    }

    #[test]
    fn mov_18_a_selection_that_is_no_longer_valid_is_dropped() {
        let w = World::playing().piece(5, 5, PieceKind::Amber, Side::Circle);
        let i = Interaction::Selected(C(0, 0));
        assert_eq!(i.revalidated(&w.facts()), Interaction::Idle);
    }

    fn setup_world() -> World {
        let mut w = World::playing();
        w.phase = GamePhase::Setup;
        w.setup_coords = vec![C(0, 5), C(1, 5)];
        w.remaining = vec![(PieceKind::Ruby, 2), (PieceKind::Pearl, 0)];
        w
    }

    #[test]
    fn set_01_picking_a_gem_selects_it_and_set_03_empty_gems_cannot_be_picked() {
        let w = setup_world();
        let mut i = Interaction::resting(GamePhase::Setup);
        i.handle(Command::Pick(PieceKind::Pearl), &w.facts());
        assert_eq!(i, Interaction::Setup(None), "zero remaining is disabled");
        i.handle(Command::Pick(PieceKind::Ruby), &w.facts());
        assert_eq!(i, Interaction::Setup(Some(PieceKind::Ruby)));
    }

    #[test]
    fn set_05_06_valid_placement_commits_and_invalid_keeps_selection() {
        let w = setup_world();
        let mut i = Interaction::Setup(Some(PieceKind::Ruby));
        assert_eq!(i.handle(Command::Click(C(9, 9)), &w.facts()), None);
        assert_eq!(i, Interaction::Setup(Some(PieceKind::Ruby)));
        assert_eq!(
            i.handle(Command::Click(C(1, 5)), &w.facts()),
            Some(ActionIntent::SetupGem {
                kind: PieceKind::Ruby,
                coord: C(1, 5)
            })
        );
    }

    #[test]
    fn set_12_a_setup_interaction_does_not_survive_into_play() {
        let w = base();
        let i = Interaction::Setup(Some(PieceKind::Ruby));
        assert_eq!(i.revalidated(&w.facts()), Interaction::Idle);
    }

    fn fire(
        first: (i32, i32),
        second: (i32, i32),
        target: (i32, i32),
    ) -> (ActionIntent, ActionKind, Option<Coord>) {
        let t = C(target.0, target.1);
        (
            ActionIntent::Fire {
                first: C(first.0, first.1),
                second: C(second.0, second.1),
                target: t,
                amplified: false,
            },
            ActionKind::Fire,
            Some(t),
        )
    }

    #[test]
    fn abl_10_23_fire_with_two_options_for_one_target_commits_the_first_and_shows_both_sources() {
        let (a, k, t) = fire((0, 0), (1, 0), (5, 5));
        let (b, _, _) = fire((1, 0), (2, 0), (5, 5));
        let w = World::playing()
            .piece(5, 5, PieceKind::Amber, Side::Circle)
            .option(a, k, t)
            .option(b, k, t);
        let mut i = Interaction::Idle;
        i.handle(Command::Ability(Ability::Fire), &w.facts());
        assert_eq!(i, Interaction::Targeting(Targeting::FireTarget));
        assert_eq!(i.hover_intent(Some(C(5, 5)), None, &w.facts()), Some(a));
        let mut sources = i.hover_sources(Some(C(5, 5)), None, &w.facts());
        sources.sort();
        assert_eq!(
            sources,
            vec![C(0, 0), C(1, 0), C(2, 0)],
            "one connected cluster"
        );
        assert_eq!(i.handle(Command::Click(C(5, 5)), &w.facts()), Some(a));
    }

    fn launch(
        pair: ((i32, i32), (i32, i32)),
        piece: (i32, i32),
        to: (i32, i32),
    ) -> (ActionIntent, ActionKind, Option<Coord>) {
        let t = C(to.0, to.1);
        (
            ActionIntent::Launch {
                pair: (C(pair.0 .0, pair.0 .1), C(pair.1 .0, pair.1 .1)),
                piece: C(piece.0, piece.1),
                to: t,
                amplified: false,
            },
            ActionKind::Launch,
            Some(t),
        )
    }

    #[test]
    fn abl_07_a_single_launch_source_skips_straight_to_landing_selection() {
        let (a, k, t) = launch(((0, 0), (1, 0)), (2, 2), (4, 4));
        let (b, _, t2) = launch(((0, 0), (1, 0)), (2, 2), (5, 5));
        let w = World::playing().option(a, k, t).option(b, k, t2);
        let mut i = Interaction::Idle;
        i.handle(Command::Ability(Ability::Launch), &w.facts());
        assert_eq!(
            i,
            Interaction::Targeting(Targeting::LaunchLanding { piece: C(2, 2) })
        );
        let o = i.overlays(&w.facts());
        assert_eq!(o.targets, vec![C(4, 4), C(5, 5)]);
        assert_eq!(
            o.sources,
            vec![C(0, 0), C(1, 0)],
            "ABL-04: source pair is secondary"
        );
    }

    #[test]
    fn abl_03_04_06_multiple_launch_sources_stage_source_then_landing_then_commit() {
        let (a, k, t) = launch(((0, 0), (1, 0)), (2, 2), (4, 4));
        let (b, _, t2) = launch(((0, 0), (1, 0)), (3, 3), (6, 6));
        let w = World::playing().option(a, k, t).option(b, k, t2);
        let mut i = Interaction::Idle;
        i.handle(Command::Ability(Ability::Launch), &w.facts());
        assert_eq!(i, Interaction::Targeting(Targeting::LaunchSource));
        assert_eq!(i.overlays(&w.facts()).targets, vec![C(2, 2), C(3, 3)]);
        i.handle(Command::Click(C(3, 3)), &w.facts());
        assert_eq!(
            i,
            Interaction::Targeting(Targeting::LaunchLanding { piece: C(3, 3) })
        );
        assert_eq!(i.handle(Command::Click(C(6, 6)), &w.facts()), Some(b));
    }

    fn swap(portal: (i32, i32), target: (i32, i32)) -> (ActionIntent, ActionKind, Option<Coord>) {
        (
            ActionIntent::Swap {
                portal: C(portal.0, portal.1),
                target: C(target.0, target.1),
            },
            ActionKind::Swap,
            Some(C(target.0, target.1)),
        )
    }

    #[test]
    fn abl_37_42_43_swap_stages_first_participant_then_partner_then_commits() {
        let (a, k, t) = swap((0, 0), (3, 3));
        let w = World::playing().option(a, k, t);
        let mut i = Interaction::Idle;
        i.handle(Command::Ability(Ability::Swap), &w.facts());
        assert_eq!(i, Interaction::Targeting(Targeting::SwapFirst));
        assert_eq!(i.overlays(&w.facts()).targets, vec![C(0, 0), C(3, 3)]);
        // Either end can be chosen first.
        i.handle(Command::Click(C(3, 3)), &w.facts());
        assert_eq!(
            i,
            Interaction::Targeting(Targeting::SwapSecond { first: C(3, 3) })
        );
        assert_eq!(i.handle(Command::Click(C(0, 0)), &w.facts()), Some(a));
    }

    #[test]
    fn abl_37_a_selected_swap_participant_skips_the_first_stage() {
        let (a, k, t) = swap((0, 0), (3, 3));
        let w = World::playing()
            .piece(0, 0, PieceKind::Portal, Side::Square)
            .option(a, k, t);
        let mut i = Interaction::Selected(C(0, 0));
        i.handle(Command::Ability(Ability::Swap), &w.facts());
        assert_eq!(
            i,
            Interaction::Targeting(Targeting::SwapSecond { first: C(0, 0) })
        );
    }

    #[test]
    fn abl_17_44_escape_and_reactivation_both_cancel_targeting() {
        let (a, k, t) = fire((0, 0), (1, 0), (5, 5));
        let w = World::playing().option(a, k, t);
        let mut i = Interaction::Idle;
        i.handle(Command::Ability(Ability::Fire), &w.facts());
        i.handle(Command::Cancel, &w.facts());
        assert_eq!(i, Interaction::Idle);
        i.handle(Command::Ability(Ability::Fire), &w.facts());
        i.handle(Command::Ability(Ability::Fire), &w.facts());
        assert_eq!(i, Interaction::Idle);
    }

    #[test]
    fn abl_18_an_ability_with_no_options_cannot_be_entered() {
        let w = base();
        let mut i = Interaction::Idle;
        i.handle(Command::Ability(Ability::Fire), &w.facts());
        assert_eq!(i, Interaction::Idle);
        assert_eq!(
            w.facts().ability_state(Ability::Fire),
            AbilityState::NoOptions
        );
    }

    /// A Wave over a 4 by 5 block of squares east of its pair, as the engine's
    /// `wave` scenario sweeps one, and a Sap along a column: the two shapes
    /// the abilities have.
    fn wave_world() -> World {
        let block: Vec<(i32, i32)> = (2..=5)
            .flat_map(|x| (-2..=2).map(move |y| (x, y)))
            .collect();
        World::playing()
            .piece(3, 1, PieceKind::Ruby, Side::Circle)
            .area(Ability::Wave, ((0, 0), (1, 0)), &block, &[(3, 1), (4, -2)])
            .area(
                Ability::Sap,
                ((10, 0), (10, 4)),
                &[(10, 1), (10, 2), (10, 3)],
                &[(10, 2)],
            )
    }

    #[test]
    fn abl_11_29_choosing_wave_or_sap_aims_even_when_there_is_only_one_area() {
        let w = wave_world();
        assert_eq!(
            w.facts().ability_state(Ability::Wave),
            AbilityState::Available
        );
        let mut i = Interaction::Idle;
        assert_eq!(i.handle(Command::Ability(Ability::Wave), &w.facts()), None);
        assert_eq!(
            i,
            Interaction::Targeting(Targeting::Area(Ability::Wave)),
            "never fires on activation"
        );
        assert_eq!(i.active_ability(), Some(Ability::Wave));

        let mut i = Interaction::Idle;
        i.handle(Command::Ability(Ability::Sap), &w.facts());
        assert_eq!(i, Interaction::Targeting(Targeting::Area(Ability::Sap)));
    }

    #[test]
    fn abl_11_the_overlay_lists_only_the_boxes_of_the_ability_being_aimed() {
        let w = wave_world();
        let mut i = Interaction::Idle;
        i.handle(Command::Ability(Ability::Wave), &w.facts());
        let o = i.overlays(&w.facts());
        assert_eq!(o.areas, vec![w.areas[0].bbox]);
        assert!(o.targets.is_empty(), "no piece is the target: the area is");

        let mut i = Interaction::Idle;
        i.handle(Command::Ability(Ability::Sap), &w.facts());
        assert_eq!(i.overlays(&w.facts()).areas, vec![w.areas[1].bbox]);
    }

    #[test]
    fn abl_13_clicking_a_box_fires_that_area_and_nothing_else_does() {
        let w = wave_world();
        let wave = w.areas[0].intent;
        let mut i = Interaction::Targeting(Targeting::Area(Ability::Wave));
        assert_eq!(i.handle(Command::ClickArea(0), &w.facts()), Some(wave));

        // Only the box counts: not an intersection, not a piece in it, not a
        // box that does not exist.
        assert_eq!(i.handle(Command::Click(C(3, 1)), &w.facts()), None);
        assert_eq!(i.handle(Command::Click(C(9, 9)), &w.facts()), None);
        assert_eq!(i.handle(Command::ClickArea(1), &w.facts()), None);
        assert_eq!(
            i,
            Interaction::Targeting(Targeting::Area(Ability::Wave)),
            "a miss keeps aiming"
        );

        // And nothing fires unless a Wave or Sap is being aimed.
        let mut idle = Interaction::Idle;
        assert_eq!(idle.handle(Command::ClickArea(0), &w.facts()), None);
    }

    #[test]
    fn abl_16_the_box_is_the_hitbox_between_intersections_too() {
        // The block's squares run x = 2..=5 and y = -2..=2, so its box runs
        // half a cell past them: x from 1.5 to 5.5 and y from -2.5 to 2.5.
        let w = wave_world();
        let i = Interaction::Targeting(Targeting::Area(Ability::Wave));
        let hover = |x, y| i.hover_area((x, y), &w.facts());
        assert_eq!(hover(3.5, 0.5), Some(0), "between four intersections");
        assert_eq!(hover(1.55, -2.45), Some(0), "just inside a corner");
        assert_eq!(hover(5.45, 2.45), Some(0), "just inside the other corner");
        assert_eq!(hover(1.45, 0.0), None, "just outside the near edge");
        assert_eq!(hover(5.55, 0.0), None, "just outside the far edge");
        assert_eq!(hover(3.5, 2.55), None, "just outside a side");
        // The Sap's box is not the Wave's, and only the aimed ability's count.
        assert_eq!(hover(10.0, 2.0), None);
        assert_eq!(
            Interaction::Idle.hover_area((3.5, 0.5), &w.facts()),
            None,
            "hover means nothing unless an area is being aimed"
        );
    }

    #[test]
    fn abl_12_hovering_a_box_names_it_and_shows_the_pair_behind_it() {
        let w = wave_world();
        let i = Interaction::Targeting(Targeting::Area(Ability::Wave));
        assert_eq!(
            i.hover_intent(None, Some(0), &w.facts()),
            Some(w.areas[0].intent)
        );
        let mut sources = i.hover_sources(None, Some(0), &w.facts());
        sources.sort();
        assert_eq!(sources, vec![C(0, 0), C(1, 0)]);

        // Outside every box nothing is previewed; an intersection under the
        // pointer means nothing while a box is being aimed.
        assert_eq!(i.hover_intent(None, None, &w.facts()), None);
        assert_eq!(i.hover_intent(Some(C(3, 1)), None, &w.facts()), None);
        assert!(i.hover_sources(Some(C(3, 1)), None, &w.facts()).is_empty());
    }

    #[test]
    fn abl_26_overlapping_boxes_go_to_the_nearest_centre_whatever_their_order() {
        // A long area along the row y = 0 and a short one at its far end share
        // the stretch x = 8.5..=10.5; only the short one's centre is near there.
        let long: Vec<(i32, i32)> = (0..=10).map(|x| (x, 0)).collect();
        let short = [(9, 0), (10, 0), (11, 0)];
        for short_first in [false, true] {
            let mut specs = vec![
                (((-2, 0), (-1, 0)), long.clone()),
                (((12, 0), (13, 0)), short.to_vec()),
            ];
            if short_first {
                specs.reverse();
            }
            let mut w = World::playing();
            for (pair, covered) in specs {
                w = w.area(Ability::Wave, pair, &covered, &[(5, 0)]);
            }
            let (short_index, long_index) = if short_first { (0, 1) } else { (1, 0) };
            let i = Interaction::Targeting(Targeting::Area(Ability::Wave));
            assert_eq!(
                i.hover_area((9.9, 0.0), &w.facts()),
                Some(short_index),
                "in both, nearest centre wins (short_first = {short_first})"
            );
            assert_eq!(
                i.hover_area((6.0, 0.0), &w.facts()),
                Some(long_index),
                "inside only the long one"
            );
            assert_eq!(
                i.hover_area((11.4, 0.0), &w.facts()),
                Some(short_index),
                "inside only the short one"
            );
            assert_eq!(i.hover_area((12.0, 0.0), &w.facts()), None);
        }
    }

    #[test]
    fn abl_26_an_exact_tie_goes_to_the_earlier_area_in_the_engines_order() {
        let covered = [(-1, 0), (0, 0), (1, 0)];
        let w = World::playing()
            .area(Ability::Wave, ((0, 3), (1, 3)), &covered, &[(0, 0)])
            .area(Ability::Wave, ((5, 3), (6, 3)), &covered, &[(0, 0)]);
        let i = Interaction::Targeting(Targeting::Area(Ability::Wave));
        assert_eq!(i.hover_area((0.0, 0.0), &w.facts()), Some(0));
    }

    #[test]
    fn abl_18_wave_with_no_area_cannot_be_aimed() {
        let w = base();
        assert_eq!(
            w.facts().ability_state(Ability::Wave),
            AbilityState::NoOptions
        );
        let mut i = Interaction::Idle;
        i.handle(Command::Ability(Ability::Wave), &w.facts());
        assert_eq!(i, Interaction::Idle);
    }

    #[test]
    fn aiming_ends_when_the_area_it_was_aiming_at_is_gone() {
        // MOV-18 for areas: a state change that removes every Wave drops it.
        let w = wave_world();
        let i = Interaction::Targeting(Targeting::Area(Ability::Wave));
        assert_eq!(i.revalidated(&w.facts()), i);
        let gone = World::playing();
        assert_eq!(i.revalidated(&gone.facts()), Interaction::Idle);
    }

    #[test]
    fn mov_15_nothing_is_selectable_once_the_game_is_over() {
        let mut w = base();
        w.phase = GamePhase::GameOver;
        let mut i = Interaction::resting(GamePhase::GameOver);
        i.handle(Command::Click(C(0, 0)), &w.facts());
        assert_eq!(i, Interaction::Idle);
    }
}
