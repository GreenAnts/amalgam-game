use crate::board;
use crate::coord::Coord;
use crate::piece::{PieceKind, Side};
use std::collections::{HashMap, HashSet};

/// Whether `set` holds `value`, found by comparing the members rather than by
/// hashing `value`.
///
/// For the sets a `Rules` carries, which hold a few kinds at most and are asked
/// about for every piece and many a square: hashing with the standard
/// library's default hasher cost several times what comparing does (plan
/// Section 22). The answer is `set.contains(&value)`'s. Nothing is compiled out
/// of a `Rules` ahead of time, because its fields are public and can change.
#[inline]
pub(crate) fn set_has<T: Copy + PartialEq>(set: &HashSet<T>, value: T) -> bool {
    set.iter().any(|&member| member == value)
}

/// `map.get(&key)`, found the way [`set_has`] finds a member, for the same
/// reason and the maps of the same size.
#[inline]
fn map_get<K: Copy + PartialEq, V>(map: &HashMap<K, V>, key: K) -> Option<&V> {
    map.iter()
        .find_map(|(&candidate, value)| (candidate == key).then_some(value))
}

/// Which piece kinds play which special roles, independent of numbers or
/// geometry.
///
/// A field only belongs here if some piece of logic actually reads it. A
/// `portal_kind` field was deliberately *not* added: nothing would ever
/// ask "which kind is Portal" directly. Movement/attack/ability logic
/// instead asks "is this piece's kind a member of role-set X", which the
/// per-role `HashSet<PieceKind>` fields below (and similar ones in future
/// attack/ability configs) answer on their own -- and that's more
/// flexible besides, since a future piece could share *some* of Portal's
/// special behaviors without sharing all of them.
pub struct PieceRoster {
    /// The kinds placed during the setup phase (currently Ruby, Pearl,
    /// Amber, Jade). Order here is cosmetic only.
    pub gem_kinds: Vec<PieceKind>,
    /// The kind that can substitute for either half of *any* ability pair
    /// (currently Amalgam). Kept as a named field because every ability
    /// config will read it directly to build its own eligible-kinds list
    /// (`[gem_kind, wildcard_kind]`) -- one place to edit instead of four.
    pub wildcard_kind: PieceKind,
    /// The kind that wins the game by reaching the opponent's goal
    /// coordinate (currently Void). Read once, by the win-condition check
    /// -- kept as a field rather than hardcoded so that check never
    /// matches on a specific `PieceKind` literal.
    pub goal_kind: PieceKind,
}

pub struct SetupRules {
    /// How many of each gem kind each side places during setup (currently
    /// 2). Total setup placements is derived from this, not hardcoded --
    /// see `Rules::total_setup_placements`.
    pub count_per_gem_kind: u32,
    /// Pieces placed automatically at game start, before setup, per side.
    /// Stored per-side explicitly (rather than assumed mirror-symmetric)
    /// so an intentionally asymmetric variant is just different data, not
    /// a code change.
    pub fixed_pieces: HashMap<Side, Vec<(Coord, PieceKind)>>,
    /// Coordinates each side may place gems on during setup.
    pub placement_regions: HashMap<Side, HashSet<Coord>>,
    /// Which side places the first gem in setup (placements then strictly
    /// alternate).
    pub first_side: Side,
}

/// How a piece of a given kind phases through occupied coordinates while
/// moving: walking across a contiguous run of occupied coordinates
/// (starting immediately adjacent to the mover) and landing just past it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PhaseRule {
    /// Cannot phase-move at all.
    None,
    /// Can phase across a run of coordinates occupied by any of these
    /// kinds (any side).
    Through(HashSet<PieceKind>),
    /// Can phase across a run of coordinates occupied by anything at all
    /// (any kind, any side).
    ThroughAny,
}

pub struct MovementRules {
    /// Kinds that may only ever land on a golden coordinate, by any means
    /// of movement (plain adjacency, golden-line jump, phase move, or
    /// nexus move alike). Currently {Portal}.
    pub restricted_to_golden: HashSet<PieceKind>,
    /// Kinds that, in addition to plain adjacency, may also jump to any
    /// coordinate connected to them by a golden line. Currently {Portal}.
    pub uses_golden_line_movement: HashSet<PieceKind>,
    /// Phasing rule applied to a kind with no entry in
    /// `phase_rule_overrides`.
    pub default_phase_rule: PhaseRule,
    /// Per-kind exceptions to `default_phase_rule`.
    pub phase_rule_overrides: HashMap<PieceKind, PhaseRule>,
    /// Kinds that can participate in a nexus formation (any side). A
    /// nexus forms between two *adjacent* pieces whose kinds are both in
    /// this set and whose (kind, side) pair differs -- see
    /// `movement::legal_destinations` for the full rule, including the
    /// ownership-agnostic quirk (two different sides' pieces of the same
    /// kind DO form a nexus). Currently {Amber, Jade, Amalgam} (changed
    /// from {Pearl, Amber, Amalgam} -- Pearl is still Wave's eligible
    /// kind, unaffected by this; Jade is also Launch's eligible kind, so
    /// it now carries two independent mechanical roles, which is not a
    /// conflict -- `nexus_positions` and Launch's pair-eligibility check
    /// are unrelated HashSet membership tests, neither aware of the
    /// other. See `movement.rs`'s nexus tests for this rule exercised
    /// with the current kinds.
    pub nexus_capable: HashSet<PieceKind>,
}

impl MovementRules {
    pub fn phase_rule_for(&self, kind: PieceKind) -> PhaseRule {
        self.phase_rule(kind).clone()
    }

    /// [`phase_rule_for`](Self::phase_rule_for) without the copy. Movement asks
    /// for every piece it lists, and copying a `Through` rule copies its set.
    pub(crate) fn phase_rule(&self, kind: PieceKind) -> &PhaseRule {
        map_get(&self.phase_rule_overrides, kind).unwrap_or(&self.default_phase_rule)
    }
}

pub struct AttackRules {
    /// Kinds that eliminate every adjacent enemy, of any kind. Currently
    /// {Void}.
    pub omni_kinds: HashSet<PieceKind>,
    /// Kinds that only threaten enemies of their own exact kind -- both
    /// adjacent and via the golden-line graph. Currently {Portal}: portals
    /// only threaten other portals, but at golden-line range as well as
    /// plain adjacency.
    ///
    /// This set also defines the *default* attack tier by exclusion:
    /// any kind not in `omni_kinds` or this set hits adjacent enemies of
    /// any kind except those listed here (currently: anything that isn't
    /// Void or Portal hits adjacent non-Portal enemies only).
    pub reach_only_same_kind: HashSet<PieceKind>,
}

/// Config shared by Ruby Fire: a straight ray fired outward from each
/// end of an adjacent pair, stopping at (and eliminating) the first enemy
/// hit.
pub struct RayAbilityRules {
    /// Kinds (including the wildcard) whose pairs can fire. Currently
    /// [Ruby, Amalgam].
    pub eligible_kinds: Vec<PieceKind>,
    /// Kind whose presence immediately behind the firing piece amplifies
    /// the shot (longer range, can hit kinds in `blocked_unless_amplified`).
    /// Currently Void.
    pub amplifier_kind: PieceKind,
    /// Whether the amplifying piece must belong to the same side as the
    /// player firing. **False** in the reference implementation for
    /// Fire -- an *enemy* Void behind the firing piece still
    /// amplifies the shot. (Amber Sap requires a friendly Void; ported
    /// per-ability rather than assumed consistent -- see `SegmentAbilityRules`.)
    pub amplifier_must_be_friendly: bool,
    pub range_normal: u32,
    pub range_amplified: u32,
    /// Kinds that block an unamplified ray with no effect (the ray
    /// neither hits them nor reaches past them). Currently {Portal}.
    pub blocked_unless_amplified: HashSet<PieceKind>,
}

/// Config shared by Pearl Wave: a fan-shaped area extending outward
/// from each end of an adjacent pair, eliminating every enemy inside it.
pub struct AreaAbilityRules {
    pub eligible_kinds: Vec<PieceKind>,
    pub amplifier_kind: PieceKind,
    /// See `RayAbilityRules::amplifier_must_be_friendly` -- also false
    /// for Wave in the reference implementation.
    pub amplifier_must_be_friendly: bool,
    pub forward_normal: u32,
    pub forward_amplified: u32,
    pub sideways_normal: u32,
    pub sideways_amplified: u32,
    /// Kinds immune to an unamplified wave. Currently {Portal}.
    pub immune_unless_amplified: HashSet<PieceKind>,
}

/// Config for Portal Swap: an `initiator_kinds` piece may swap places
/// with any other piece of its own side that (a) isn't itself an
/// `initiator_kinds` piece and (b) is standing on a golden coordinate --
/// at any distance, with no path or adjacency requirement.
pub struct SwapAbilityRules {
    pub initiator_kinds: HashSet<PieceKind>,
}

/// Config for Amber Sap: eliminates enemies on the segment between two
/// aligned (not necessarily adjacent) pieces.
pub struct SegmentAbilityRules {
    pub eligible_kinds: Vec<PieceKind>,
    pub amplifier_kind: PieceKind,
    /// **True** for Amber Sap, unlike the other three abilities' analogous
    /// flag: a legal position can have an *enemy* Void sitting on the
    /// segment between two friendly ambers (it isn't adjacent to
    /// anything, so nothing would have attacked it), and that Void must
    /// not count as an amplifier. It's still an eliminable target in its
    /// own right, just not an amplifying one.
    pub amplifier_must_be_friendly: bool,
    /// How far the two parallel lines sit from the main segment when
    /// amplified. Currently 1 -- the diagonal-case interpolation in
    /// `sap::for_each_parallel_coord` is only verified correct for this
    /// value, since the reference implementation never uses another.
    pub parallel_offset: i32,
    /// Kinds immune on the main segment unless amplified. Currently
    /// {Portal}.
    pub immune_unless_amplified: HashSet<PieceKind>,
}

/// Config for Launch: catapults whichever piece sits immediately
/// beyond one end of an adjacent pair, through the pair, out the other
/// side.
pub struct LaunchAbilityRules {
    pub eligible_kinds: Vec<PieceKind>,
    pub amplifier_kind: PieceKind,
    /// **False**, matching Fire/Wave: an *enemy* Void
    /// immediately beyond the exit jade still amplifies the launch.
    pub amplifier_must_be_friendly: bool,
    pub range_normal: u32,
    pub range_amplified: u32,
    /// Kinds that (a) may only be launched to land on a golden
    /// coordinate, and (b) when landing on an occupied coordinate, may
    /// only land on -- and eliminate -- an enemy of that same kind,
    /// unless the specific (launched, occupant) pair is listed in
    /// `landing_restriction_exceptions` below. Currently {Portal}. The
    /// reference implementation ties (a) and (b) to a single "is this
    /// piece a Portal" check, so they're represented here as one set
    /// rather than two independently configurable ones.
    ///
    /// The piece being launched can belong to *either* side -- including
    /// the opponent's, if it happens to be sitting in a launchable spot.
    /// That's preserved exactly as implemented, not narrowed to
    /// "friendly pieces only".
    pub golden_restricted_landing_kinds: HashSet<PieceKind>,
    /// Specific `(launched kind, occupant kind)` pairs exempt from the
    /// "must match on `golden_restricted_landing_kinds`" rule above.
    /// Currently `{(Void, Portal)}`: Void can eliminate anything -- that
    /// is its defining trait -- so a Portal's landing-restriction (which
    /// exists to protect it from ordinary pieces, not from Void
    /// specifically) does not apply when Void is what's landing on it.
    /// Void itself is not in `golden_restricted_landing_kinds` and this
    /// does not add it there: Void still lands on non-golden squares
    /// freely, and this exception governs only landing on an *occupied*
    /// Portal square.
    pub landing_restriction_exceptions: HashSet<(PieceKind, PieceKind)>,
}

pub struct AbilityRules {
    pub fire: RayAbilityRules,
    pub wave: AreaAbilityRules,
    pub swap: SwapAbilityRules,
    pub sap: SegmentAbilityRules,
    pub launch: LaunchAbilityRules,
}

/// Config for win detection.
pub struct WinRules {
    /// Kinds exempt from the elimination-loss check -- a side surviving
    /// with only these kinds left still counts as eliminated. Currently
    /// {Portal}.
    pub elimination_exempt_kinds: HashSet<PieceKind>,
}

pub struct Rules {
    /// A short, stable identifier for this rules configuration (for
    /// example `"standard-v1"`). `GameState::position_hash()` and a
    /// `SearchKey` are only comparable between states evaluated under
    /// the *same* `Rules` -- this is the other half of that key (see
    /// "State identity and replay" in AGENTS.md). It is a name, bumped by
    /// hand, which saved games record, and not a hash of the rules.
    ///
    /// A test holds each constructor of `Rules` to an id of its own and to
    /// the rules that id names, so a changed rule fails until it has a new
    /// id. The fields are public, though: a value changed after it was built
    /// keeps its id, so an id does not identify every `Rules`. Whatever keeps
    /// computed results beyond one borrow of a `Rules` has to allow for that.
    /// The search's transposition table does not need to: it lives inside one
    /// search, which borrows the rules.
    pub id: &'static str,
    pub pieces: PieceRoster,
    pub setup: SetupRules,
    pub movement: MovementRules,
    pub attack: AttackRules,
    pub abilities: AbilityRules,
    pub win: WinRules,
    /// Which side takes the first turn once setup ends. Kept separate from
    /// `setup.first_side` even though they currently match -- nothing
    /// requires whoever places last in setup to also move second.
    pub play_first_side: Side,
}

impl Rules {
    /// The current game's rules, as extracted from the reference
    /// implementation.
    pub fn standard() -> Self {
        use PieceKind::*;
        use Side::*;

        let mut fixed_pieces: HashMap<Side, Vec<(Coord, PieceKind)>> = HashMap::new();
        fixed_pieces.insert(
            Circle,
            vec![
                (Coord::new(0, 6), Amalgam),
                (Coord::new(0, 12), Void),
                (Coord::new(6, 6), Portal),
                (Coord::new(-6, 6), Portal),
            ],
        );
        fixed_pieces.insert(
            Square,
            vec![
                (Coord::new(0, -6), Amalgam),
                (Coord::new(0, -12), Void),
                (Coord::new(6, -6), Portal),
                (Coord::new(-6, -6), Portal),
            ],
        );

        let mut placement_regions: HashMap<Side, HashSet<Coord>> = HashMap::new();
        placement_regions.insert(
            Circle,
            board::CIRCLE_START_COORDS
                .iter()
                .map(|&(x, y)| Coord::new(x, y))
                .collect::<HashSet<Coord>>(),
        );
        placement_regions.insert(
            Square,
            board::SQUARE_START_COORDS
                .iter()
                .map(|&(x, y)| Coord::new(x, y))
                .collect::<HashSet<Coord>>(),
        );

        let mut phase_rule_overrides: HashMap<PieceKind, PhaseRule> = HashMap::new();
        phase_rule_overrides.insert(Portal, PhaseRule::ThroughAny);

        Rules {
            id: "standard-v1",
            pieces: PieceRoster {
                gem_kinds: vec![Ruby, Pearl, Amber, Jade],
                wildcard_kind: Amalgam,
                goal_kind: Void,
            },
            setup: SetupRules {
                count_per_gem_kind: 2,
                fixed_pieces,
                placement_regions,
                first_side: Square,
            },
            movement: MovementRules {
                restricted_to_golden: HashSet::from([Portal]),
                uses_golden_line_movement: HashSet::from([Portal]),
                default_phase_rule: PhaseRule::Through(HashSet::from([Portal])),
                phase_rule_overrides,
                nexus_capable: HashSet::from([Amber, Jade, Amalgam]),
            },
            attack: AttackRules {
                omni_kinds: HashSet::from([Void]),
                reach_only_same_kind: HashSet::from([Portal]),
            },
            abilities: AbilityRules {
                fire: RayAbilityRules {
                    eligible_kinds: vec![Ruby, Amalgam],
                    amplifier_kind: Void,
                    amplifier_must_be_friendly: false,
                    range_normal: 6,
                    range_amplified: 9,
                    blocked_unless_amplified: HashSet::from([Portal]),
                },
                wave: AreaAbilityRules {
                    eligible_kinds: vec![Pearl, Amalgam],
                    amplifier_kind: Void,
                    amplifier_must_be_friendly: false,
                    forward_normal: 4,
                    forward_amplified: 5,
                    sideways_normal: 2,
                    sideways_amplified: 3,
                    immune_unless_amplified: HashSet::from([Portal]),
                },
                swap: SwapAbilityRules {
                    initiator_kinds: HashSet::from([Portal]),
                },
                sap: SegmentAbilityRules {
                    eligible_kinds: vec![Amber, Amalgam],
                    amplifier_kind: Void,
                    amplifier_must_be_friendly: true,
                    parallel_offset: 1,
                    immune_unless_amplified: HashSet::from([Portal]),
                },
                launch: LaunchAbilityRules {
                    eligible_kinds: vec![Jade, Amalgam],
                    amplifier_kind: Void,
                    amplifier_must_be_friendly: false,
                    range_normal: 4,
                    range_amplified: 6,
                    golden_restricted_landing_kinds: HashSet::from([Portal]),
                    landing_restriction_exceptions: HashSet::from([(Void, Portal)]),
                },
            },
            win: WinRules {
                elimination_exempt_kinds: HashSet::from([Portal]),
            },
            play_first_side: Square,
        }
    }

    /// Total number of gem placements across both sides for a full setup
    /// phase (currently 2 sides x 4 gem kinds x 2 each = 16).
    pub fn total_setup_placements(&self) -> u32 {
        2 * self.pieces.gem_kinds.len() as u32 * self.setup.count_per_gem_kind
    }

    /// Which side places the gem at 1-based setup step `step` (placements
    /// alternate strictly, starting with `setup.first_side`).
    ///
    /// `step` is 1-based; `None` for the out-of-domain input `step == 0`
    /// rather than underflowing `step - 1` (which panicked in debug builds
    /// and silently wrapped in release).
    pub fn side_for_setup_step(&self, step: u32) -> Option<Side> {
        let zero_based = step.checked_sub(1)?;
        Some(if zero_based % 2 == 0 {
            self.setup.first_side
        } else {
            self.setup.first_side.opposite()
        })
    }

    /// The coordinate `side`'s goal-kind piece must reach to win by
    /// reaching the goal: wherever the *opposite* side's wildcard-kind
    /// piece starts. Derived from `fixed_pieces` rather than stored
    /// separately, so there is exactly one place the two goal coordinates
    /// are ever written down.
    pub fn goal_coord(&self, side: Side) -> Option<Coord> {
        let opponent_pieces = map_get(&self.setup.fixed_pieces, side.opposite())?;
        for &(coord, kind) in opponent_pieces {
            if kind == self.pieces.wildcard_kind {
                return Some(coord);
            }
        }
        None
    }

    /// Check this configuration for internal contradictions that nothing
    /// else in the engine guards against at construction time. This is
    /// independent of any `GameState` -- see `GameState::validate` for
    /// checks that need a specific position.
    ///
    /// Call this once, whenever a `Rules` value is built from anything
    /// other than `Rules::standard()` (a future scenario-supplied or
    /// server-supplied ruleset), before using it anywhere else.
    pub fn validate(&self) -> Result<(), RulesError> {
        if self.pieces.gem_kinds.is_empty() {
            return Err(RulesError::NoGemKinds);
        }
        let mut seen_gem_kinds = HashSet::new();
        for &kind in &self.pieces.gem_kinds {
            if !seen_gem_kinds.insert(kind) {
                return Err(RulesError::DuplicateGemKind(kind));
            }
        }
        if self.setup.count_per_gem_kind == 0 {
            return Err(RulesError::ZeroGemCount);
        }
        if self.pieces.wildcard_kind == self.pieces.goal_kind {
            return Err(RulesError::WildcardIsGoalKind);
        }

        let mut fixed_coords = HashSet::new();
        for placements in self.setup.fixed_pieces.values() {
            for &(coord, _) in placements {
                if !fixed_coords.insert(coord) {
                    return Err(RulesError::DuplicateFixedPieceCoord(coord));
                }
            }
        }
        for region in self.setup.placement_regions.values() {
            for &coord in region {
                if fixed_coords.contains(&coord) {
                    return Err(RulesError::FixedPieceInPlacementRegion(coord));
                }
            }
        }

        let needed = self.pieces.gem_kinds.len() as u32 * self.setup.count_per_gem_kind;
        for &side in &[Side::Square, Side::Circle] {
            let found = self
                .setup
                .placement_regions
                .get(&side)
                .map(|region| region.len() as u32)
                .unwrap_or(0);
            if found < needed {
                return Err(RulesError::PlacementRegionTooSmall {
                    side,
                    needed,
                    found,
                });
            }

            let wildcard_count = self
                .setup
                .fixed_pieces
                .get(&side)
                .map(|placements| {
                    placements
                        .iter()
                        .filter(|&&(_, kind)| kind == self.pieces.wildcard_kind)
                        .count()
                })
                .unwrap_or(0);
            if wildcard_count != 1 {
                return Err(RulesError::WildcardCountWrong {
                    side,
                    count: wildcard_count,
                });
            }
        }

        if self.abilities.sap.parallel_offset != 1 {
            return Err(RulesError::UnsupportedParallelOffset(
                self.abilities.sap.parallel_offset,
            ));
        }

        Ok(())
    }
}

/// Structural problems with a `Rules` configuration, independent of any
/// `GameState`. Returned by `Rules::validate`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RulesError {
    /// `pieces.gem_kinds` is empty -- setup would have nothing to place.
    NoGemKinds,
    /// The same kind appears twice in `pieces.gem_kinds`.
    DuplicateGemKind(PieceKind),
    /// `setup.count_per_gem_kind` is 0 -- setup would place nothing.
    ZeroGemCount,
    /// `pieces.wildcard_kind` and `pieces.goal_kind` are the same kind.
    WildcardIsGoalKind,
    /// The same coordinate appears in `setup.fixed_pieces` more than once,
    /// within one side's list or across both.
    DuplicateFixedPieceCoord(Coord),
    /// A `setup.fixed_pieces` coordinate also appears in a
    /// `setup.placement_regions` set, so that region advertises a square
    /// setup could never actually place into (it's already occupied).
    FixedPieceInPlacementRegion(Coord),
    /// `side` has no entry in `setup.placement_regions`, or the entry is
    /// smaller than `pieces.gem_kinds.len() * setup.count_per_gem_kind`
    /// distinct squares, so setup could never place everything this side
    /// owes.
    PlacementRegionTooSmall { side: Side, needed: u32, found: u32 },
    /// `side`'s `setup.fixed_pieces` does not contain exactly one
    /// `pieces.wildcard_kind` piece, so `Rules::goal_coord` for the
    /// opposing side is either undefined or picks arbitrarily among
    /// duplicates.
    WildcardCountWrong { side: Side, count: usize },
    /// `abilities.sap.parallel_offset` is not `1` -- the diagonal-case
    /// interpolation in `sap::for_each_parallel_coord` is only verified
    /// correct for that value (see the field's own doc comment).
    UnsupportedParallelOffset(i32),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_rules_validate() {
        assert_eq!(Rules::standard().validate(), Ok(()));
    }

    #[test]
    fn side_for_setup_step_rejects_zero() {
        assert_eq!(Rules::standard().side_for_setup_step(0), None);
    }

    #[test]
    fn side_for_setup_step_alternates_from_one() {
        let rules = Rules::standard();
        assert_eq!(rules.side_for_setup_step(1), Some(Side::Square));
        assert_eq!(rules.side_for_setup_step(2), Some(Side::Circle));
        assert_eq!(rules.side_for_setup_step(3), Some(Side::Square));
    }

    #[test]
    fn validate_rejects_empty_gem_kinds() {
        let mut rules = Rules::standard();
        rules.pieces.gem_kinds.clear();
        assert_eq!(rules.validate(), Err(RulesError::NoGemKinds));
    }

    #[test]
    fn validate_rejects_wildcard_equal_to_goal() {
        let mut rules = Rules::standard();
        rules.pieces.goal_kind = rules.pieces.wildcard_kind;
        assert_eq!(rules.validate(), Err(RulesError::WildcardIsGoalKind));
    }

    #[test]
    fn validate_rejects_zero_gem_count() {
        let mut rules = Rules::standard();
        rules.setup.count_per_gem_kind = 0;
        assert_eq!(rules.validate(), Err(RulesError::ZeroGemCount));
    }

    #[test]
    fn validate_rejects_undersized_placement_region() {
        let mut rules = Rules::standard();
        rules
            .setup
            .placement_regions
            .get_mut(&Side::Square)
            .unwrap()
            .clear();
        assert_eq!(
            rules.validate(),
            Err(RulesError::PlacementRegionTooSmall {
                side: Side::Square,
                needed: 8,
                found: 0,
            })
        );
    }

    #[test]
    fn validate_rejects_duplicate_fixed_coord() {
        let mut rules = Rules::standard();
        let dup = rules.setup.fixed_pieces.get(&Side::Square).unwrap()[0];
        rules
            .setup
            .fixed_pieces
            .get_mut(&Side::Circle)
            .unwrap()
            .push(dup);
        assert_eq!(
            rules.validate(),
            Err(RulesError::DuplicateFixedPieceCoord(dup.0))
        );
    }

    #[test]
    fn validate_rejects_missing_wildcard() {
        let mut rules = Rules::standard();
        rules
            .setup
            .fixed_pieces
            .get_mut(&Side::Square)
            .unwrap()
            .retain(|&(_, kind)| kind != rules.pieces.wildcard_kind);
        assert_eq!(
            rules.validate(),
            Err(RulesError::WildcardCountWrong {
                side: Side::Square,
                count: 0,
            })
        );
    }

    #[test]
    fn validate_rejects_non_unit_parallel_offset() {
        let mut rules = Rules::standard();
        rules.abilities.sap.parallel_offset = 2;
        assert_eq!(
            rules.validate(),
            Err(RulesError::UnsupportedParallelOffset(2))
        );
    }

    /// Every rule a `Rules` holds, its id apart, written out in one order. Sets,
    /// maps and lists are sorted, since the order they are held in is not a
    /// rule. Each struct is taken apart without `..`, so that a rule added later
    /// does not compile until it is written out here.
    fn written_out(rules: &Rules) -> String {
        fn sorted<T: std::fmt::Debug>(items: impl IntoIterator<Item = T>) -> String {
            let mut written: Vec<String> =
                items.into_iter().map(|item| format!("{item:?}")).collect();
            written.sort();
            written.join(", ")
        }
        fn one(value: impl std::fmt::Debug) -> String {
            format!("{value:?}")
        }
        fn phase(rule: &PhaseRule) -> String {
            match rule {
                PhaseRule::None => "None".to_string(),
                PhaseRule::ThroughAny => "ThroughAny".to_string(),
                PhaseRule::Through(kinds) => format!("Through({})", sorted(kinds)),
            }
        }

        let Rules {
            id: _,
            pieces,
            setup,
            movement,
            attack,
            abilities,
            win,
            play_first_side,
        } = rules;
        let PieceRoster {
            gem_kinds,
            wildcard_kind,
            goal_kind,
        } = pieces;
        let SetupRules {
            count_per_gem_kind,
            fixed_pieces,
            placement_regions,
            first_side,
        } = setup;
        let MovementRules {
            restricted_to_golden,
            uses_golden_line_movement,
            default_phase_rule,
            phase_rule_overrides,
            nexus_capable,
        } = movement;
        let AttackRules {
            omni_kinds,
            reach_only_same_kind,
        } = attack;
        let AbilityRules {
            fire,
            wave,
            swap,
            sap,
            launch,
        } = abilities;
        let RayAbilityRules {
            eligible_kinds: fire_kinds,
            amplifier_kind: fire_amplifier,
            amplifier_must_be_friendly: fire_friendly,
            range_normal: fire_range,
            range_amplified: fire_range_amplified,
            blocked_unless_amplified,
        } = fire;
        let AreaAbilityRules {
            eligible_kinds: wave_kinds,
            amplifier_kind: wave_amplifier,
            amplifier_must_be_friendly: wave_friendly,
            forward_normal,
            forward_amplified,
            sideways_normal,
            sideways_amplified,
            immune_unless_amplified: wave_immune,
        } = wave;
        let SwapAbilityRules { initiator_kinds } = swap;
        let SegmentAbilityRules {
            eligible_kinds: sap_kinds,
            amplifier_kind: sap_amplifier,
            amplifier_must_be_friendly: sap_friendly,
            parallel_offset,
            immune_unless_amplified: sap_immune,
        } = sap;
        let LaunchAbilityRules {
            eligible_kinds: launch_kinds,
            amplifier_kind: launch_amplifier,
            amplifier_must_be_friendly: launch_friendly,
            range_normal: launch_range,
            range_amplified: launch_range_amplified,
            golden_restricted_landing_kinds,
            landing_restriction_exceptions,
        } = launch;
        let WinRules {
            elimination_exempt_kinds,
        } = win;

        let lines = [
            ("gem_kinds", sorted(gem_kinds)),
            ("wildcard_kind", one(wildcard_kind)),
            ("goal_kind", one(goal_kind)),
            ("count_per_gem_kind", one(count_per_gem_kind)),
            (
                "fixed_pieces",
                sorted(fixed_pieces.iter().map(|(side, list)| (side, sorted(list)))),
            ),
            (
                "placement_regions",
                sorted(
                    placement_regions
                        .iter()
                        .map(|(side, set)| (side, sorted(set))),
                ),
            ),
            ("first_side", one(first_side)),
            ("restricted_to_golden", sorted(restricted_to_golden)),
            (
                "uses_golden_line_movement",
                sorted(uses_golden_line_movement),
            ),
            ("default_phase_rule", phase(default_phase_rule)),
            (
                "phase_rule_overrides",
                sorted(
                    phase_rule_overrides
                        .iter()
                        .map(|(kind, rule)| (kind, phase(rule))),
                ),
            ),
            ("nexus_capable", sorted(nexus_capable)),
            ("omni_kinds", sorted(omni_kinds)),
            ("reach_only_same_kind", sorted(reach_only_same_kind)),
            ("fire", sorted(fire_kinds)),
            (
                "fire",
                one((
                    fire_amplifier,
                    fire_friendly,
                    fire_range,
                    fire_range_amplified,
                )),
            ),
            ("fire", sorted(blocked_unless_amplified)),
            ("wave", sorted(wave_kinds)),
            ("wave", one((wave_amplifier, wave_friendly))),
            ("wave", one((forward_normal, forward_amplified))),
            ("wave", one((sideways_normal, sideways_amplified))),
            ("wave", sorted(wave_immune)),
            ("swap", sorted(initiator_kinds)),
            ("sap", sorted(sap_kinds)),
            ("sap", one((sap_amplifier, sap_friendly, parallel_offset))),
            ("sap", sorted(sap_immune)),
            ("launch", sorted(launch_kinds)),
            (
                "launch",
                one((
                    launch_amplifier,
                    launch_friendly,
                    launch_range,
                    launch_range_amplified,
                )),
            ),
            ("launch", sorted(golden_restricted_landing_kinds)),
            ("launch", sorted(landing_restriction_exceptions)),
            ("elimination_exempt_kinds", sorted(elimination_exempt_kinds)),
            ("play_first_side", one(play_first_side)),
        ];
        lines
            .iter()
            .map(|(name, value)| format!("{name}: {value}\n"))
            .collect()
    }

    /// FNV-1a of [`written_out`]: a digest that does not depend on the standard
    /// library's hasher, so that it can be pinned.
    fn digest(rules: &Rules) -> u64 {
        written_out(rules)
            .bytes()
            .fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
                (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
            })
    }

    /// `Rules::id` names one configuration: every constructor of `Rules` has a
    /// line here, with an id of its own and the rules that id names. Changing a
    /// rule of the standard game fails this until the change has a new id, which
    /// saved games record.
    #[test]
    fn each_constructor_has_an_id_that_names_exactly_its_rules() {
        let standard = Rules::standard();
        assert_eq!(
            (standard.id, digest(&standard)),
            ("standard-v1", 0x628d_91ab_3145_7004),
            "the rules of {} changed: give them a new id and pin its digest; they are now\n{}",
            standard.id,
            written_out(&standard)
        );
    }

    #[test]
    fn the_digest_sees_a_changed_rule_and_not_the_order_a_set_is_held_in() {
        let standard = digest(&Rules::standard());
        // Every construction holds its sets and maps in an order of its own.
        for _ in 0..8 {
            assert_eq!(digest(&Rules::standard()), standard);
        }
        for change in [
            (|rules: &mut Rules| rules.abilities.fire.range_normal += 1) as fn(&mut Rules),
            |rules| rules.abilities.launch.amplifier_must_be_friendly ^= true,
            |rules| {
                rules.movement.restricted_to_golden.clear();
            },
            |rules| rules.play_first_side = rules.play_first_side.opposite(),
        ] {
            let mut rules = Rules::standard();
            change(&mut rules);
            assert_ne!(digest(&rules), standard, "{}", written_out(&rules));
        }
    }
}
