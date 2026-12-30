//! Saved openings (DEC-039..042, SET-07..10): ordered setup-placement
//! sequences. They are stored as the engine's own setup notation
//! (`0S: aG(2,-7) ...`), so the engine's parser reads them, and each one is
//! validated by replaying a complete setup on a scratch engine. No placement
//! legality lives in the GUI: the engine is asked.

use amalgam_client::{ActionIntent, DirectEngineClient, EngineClient, GamePhase};
use amalgam_engine::{parse_record, Coord, NotationRecord, PieceKind, Side};

const BUILTIN: &str = include_str!("../assets/openings.txt");

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opening {
    pub name: String,
    pub side: Side,
    /// In the order they are placed.
    pub placements: Vec<(PieceKind, Coord)>,
}

fn other(side: Side) -> Side {
    match side {
        Side::Square => Side::Circle,
        Side::Circle => Side::Square,
    }
}

/// Parses book text. The most recent `# name` line names the setup line that
/// follows. Returns the openings and a warning for every unusable line.
pub fn parse_book(text: &str) -> (Vec<Opening>, Vec<String>) {
    let mut openings: Vec<Opening> = Vec::new();
    let mut warnings = Vec::new();
    let mut name: Option<String> = None;
    for (n, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(title) = line.strip_prefix('#') {
            name = Some(title.trim().to_owned());
            continue;
        }
        match parse_record(line) {
            Ok(NotationRecord::Setup { side, placements }) => {
                let name = name
                    .take()
                    .filter(|title| !title.is_empty())
                    .unwrap_or_else(|| format!("Opening {}", openings.len() + 1));
                openings.push(Opening {
                    name,
                    side,
                    placements,
                });
            }
            Ok(NotationRecord::Turn { .. }) => {
                warnings.push(format!(
                    "line {}: only setup lines (0S: / 0C:) are openings",
                    n + 1
                ));
            }
            Err(err) => warnings.push(format!("line {}: not valid notation ({err:?})", n + 1)),
        }
    }
    (openings, warnings)
}

/// Replays a whole setup on a scratch engine: `opening` for its own side and
/// `reference` (a known-good opening) for the other. Any placement the engine
/// refuses, or a sequence that is too short or too long, is an error.
pub fn validate(opening: &Opening, reference: &Opening) -> Result<(), String> {
    if reference.side != other(opening.side) {
        return Err("the reference opening must be for the other side".to_owned());
    }
    let mut client = DirectEngineClient::standard();
    let (mut used_own, mut used_reference) = (0usize, 0usize);
    loop {
        let view = client.view();
        if view.phase != GamePhase::Setup {
            break;
        }
        let (sequence, used) = if view.current_side == opening.side {
            (&opening.placements, &mut used_own)
        } else {
            (&reference.placements, &mut used_reference)
        };
        let Some(&(kind, coord)) = sequence.get(*used) else {
            return Err(format!(
                "ends after {} placements but setup needs more",
                *used
            ));
        };
        client
            .apply(ActionIntent::SetupGem { kind, coord })
            .map_err(|err| format!("placement {} is not legal: {err}", *used + 1))?;
        *used += 1;
    }
    if used_own != opening.placements.len() {
        return Err(format!(
            "has {} placements but setup uses {used_own}",
            opening.placements.len()
        ));
    }
    Ok(())
}

/// Plays a whole setup on `client`, each side following its built-in standard
/// opening (the first the built-in book lists for it). For a game that starts
/// without a setup phase of its own; the user's saved openings play no part.
pub fn play_standard_setup(client: &mut dyn EngineClient) -> Result<(), String> {
    let (builtin, _) = parse_book(BUILTIN);
    let placements = |side| {
        builtin
            .iter()
            .find(|o| o.side == side)
            .map(|o| o.placements.iter())
            .ok_or_else(|| format!("no built-in opening for {side:?}"))
    };
    let mut square = placements(Side::Square)?;
    let mut circle = placements(Side::Circle)?;
    loop {
        let view = client.view();
        if view.phase != GamePhase::Setup {
            return Ok(());
        }
        let next = match view.current_side {
            Side::Square => square.next(),
            Side::Circle => circle.next(),
        };
        let &(kind, coord) = next.ok_or("the standard openings end before setup does")?;
        client
            .apply(ActionIntent::SetupGem { kind, coord })
            .map_err(|err| format!("a standard placement is not legal: {err}"))?;
    }
}

/// The openings that passed validation, ready to offer.
#[derive(Debug, Clone, Default)]
pub struct OpeningBook {
    openings: Vec<Opening>,
}

impl OpeningBook {
    /// The built-in openings plus the user's (`user_text`, the contents of
    /// `openings.txt`), validated. A user opening replaces a built-in of the
    /// same name and side. Rejected lines come back as warnings.
    pub fn load(user_text: Option<&str>) -> (OpeningBook, Vec<String>) {
        let (builtin, mut warnings) = parse_book(BUILTIN);
        let mut book = OpeningBook::default();
        for opening in &builtin {
            book.consider(opening.clone(), &builtin, "built-in", &mut warnings);
        }
        if let Some(text) = user_text {
            let (user, user_warnings) = parse_book(text);
            warnings.extend(
                user_warnings
                    .into_iter()
                    .map(|w| format!("openings.txt {w}")),
            );
            for opening in user {
                book.consider(opening, &builtin, "saved", &mut warnings);
            }
        }
        (book, warnings)
    }

    /// Adds `opening` if the engine accepts it, validating against the
    /// built-in opening of the other side; otherwise records why not.
    fn consider(
        &mut self,
        opening: Opening,
        references: &[Opening],
        source: &str,
        warnings: &mut Vec<String>,
    ) {
        let verdict = match references.iter().find(|o| o.side == other(opening.side)) {
            Some(reference) => validate(&opening, reference),
            None => Err("no built-in opening exists to validate against".to_owned()),
        };
        match verdict {
            Ok(()) => self.add(opening),
            Err(why) => warnings.push(format!(
                "{source} opening \"{}\" ({:?}) rejected: {why}",
                opening.name, opening.side
            )),
        }
    }

    fn add(&mut self, opening: Opening) {
        match self
            .openings
            .iter_mut()
            .find(|o| o.name == opening.name && o.side == opening.side)
        {
            Some(existing) => *existing = opening,
            None => self.openings.push(opening),
        }
    }

    pub fn for_side(&self, side: Side) -> impl Iterator<Item = &Opening> {
        self.openings.iter().filter(move |o| o.side == side)
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.openings.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::TerminalEnvironment;

    fn standard(side: Side) -> Opening {
        let (book, warnings) = OpeningBook::load(None);
        assert!(warnings.is_empty(), "{warnings:?}");
        let found = book
            .for_side(side)
            .next()
            .expect("a standard opening")
            .clone();
        found
    }

    #[test]
    fn the_built_in_openings_parse_and_validate_against_each_other() {
        // SET-08: only engine-valid openings are offered.
        let (book, warnings) = OpeningBook::load(None);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(book.len(), 2);
        for side in [Side::Square, Side::Circle] {
            let o = book.for_side(side).next().expect("one per side");
            assert_eq!(o.name, "Standard (SETUP-001)");
            assert_eq!(o.placements.len(), 8);
        }
    }

    #[test]
    fn replaying_both_standard_openings_reproduces_the_engine_standard_scenario() {
        // The shipped data must be the engine's own reference setup, in an
        // order the engine accepts.
        let (square, circle) = (standard(Side::Square), standard(Side::Circle));
        let mut played = DirectEngineClient::standard();
        let (mut s, mut c) = (0, 0);
        while played.view().phase == GamePhase::Setup {
            let (list, i) = if played.view().current_side == Side::Square {
                (&square.placements, &mut s)
            } else {
                (&circle.placements, &mut c)
            };
            let (kind, coord) = list[*i];
            played
                .apply(ActionIntent::SetupGem { kind, coord })
                .unwrap();
            *i += 1;
        }
        let mut reference = DirectEngineClient::standard();
        TerminalEnvironment::new().execute(":scenario standard", &mut reference);
        let normalize = |client: &DirectEngineClient| {
            let mut pieces: Vec<String> = client
                .view()
                .pieces
                .iter()
                .map(|p| format!("{p:?}"))
                .collect();
            pieces.sort();
            pieces
        };
        assert_eq!(normalize(&played), normalize(&reference));
    }

    #[test]
    fn parse_book_names_openings_and_reports_unusable_lines() {
        let (parsed, warnings) =
            parse_book("# My setup\n0S: rG(4,-8)\n\n0C: aG(-2,7)\n1S: rG(0,0)~(1,0)\nnonsense\n");
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].name, "My setup");
        assert_eq!(parsed[1].name, "Opening 2", "unnamed lines get a default");
        assert_eq!(warnings.len(), 2, "{warnings:?}");
    }

    #[test]
    fn an_incomplete_an_illegal_and_an_overlong_opening_are_all_rejected() {
        let reference = standard(Side::Circle);
        let ok = standard(Side::Square);
        assert_eq!(validate(&ok, &reference), Ok(()));

        let mut short = ok.clone();
        short.placements.truncate(7);
        assert!(validate(&short, &reference)
            .unwrap_err()
            .contains("setup needs more"));

        let mut illegal = ok.clone();
        illegal.placements[0].1 = Coord::new(0, 0);
        assert!(validate(&illegal, &reference)
            .unwrap_err()
            .contains("not legal"));

        let mut long = ok.clone();
        long.placements.push((PieceKind::Ruby, Coord::new(6, -8)));
        assert!(validate(&long, &reference)
            .unwrap_err()
            .contains("has 9 placements"));

        assert!(
            validate(&ok, &ok).is_err(),
            "the reference must be the other side"
        );
    }

    #[test]
    fn a_saved_opening_is_validated_and_can_replace_a_built_in_of_the_same_name() {
        let valid = "# Standard (SETUP-001)\n0S: pG(1,-8) aG(2,-7) pG(3,-8) aG(2,-9) jG(5,-7) jG(5,-8) rG(4,-8) rG(4,-9)\n";
        let (book, warnings) = OpeningBook::load(Some(valid));
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(book.len(), 2, "replaced, not added");
        let first = book.for_side(Side::Square).next().unwrap();
        assert_eq!(first.placements[0].0, PieceKind::Pearl);

        let (book, warnings) = OpeningBook::load(Some("# Bad\n0S: rG(0,0)\n"));
        assert_eq!(book.len(), 2, "the bad one is not offered");
        assert!(
            warnings.iter().any(|w| w.contains("rejected")),
            "{warnings:?}"
        );
    }
}
