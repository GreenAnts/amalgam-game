//! A player built from a short piece of text: how far to search, and with
//! which weights.

use std::time::{Duration, Instant};

use amalgam_ai::{search_iterative, BasicEvaluator, Budget, Depth, SearchConfig, Weights};
use amalgam_engine::{Action, Board, GameState, Rules, SearchPosition};
use amalgam_sim::Player;

/// What a player is, as the command line says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spec {
    pub depth: Depth,
    pub budget: Budget,
    pub weights: Weights,
}

impl Spec {
    /// `dN`, looking N completed turns ahead, or `nN`, deepening until N
    /// positions have been visited; then, optionally, `:name=value,...` to
    /// change fields of [`Weights`]. There is no time budget: it would make a
    /// game depend on the machine it was played on.
    pub fn parse(text: &str) -> Result<Spec, String> {
        let (search, changes) = match text.split_once(':') {
            Some((search, changes)) => (search, Some(changes)),
            None => (text, None),
        };
        let bad = || format!("{text}: expected dN or nN, such as d4 or n20000");
        let (depth, budget) = if let Some(turns) = search.strip_prefix('d') {
            let turns = turns.parse().map_err(|_| bad())?;
            (Depth::new(turns).ok_or_else(bad)?, Budget::default())
        } else if let Some(nodes) = search.strip_prefix('n') {
            let budget = Budget {
                nodes: Some(nodes.parse().map_err(|_| bad())?),
                ..Budget::default()
            };
            (Depth::OPEN_ENDED, budget)
        } else {
            return Err(bad());
        };
        let mut weights = Weights::default();
        for change in changes.into_iter().flat_map(|all| all.split(',')) {
            set(&mut weights, change).map_err(|why| format!("{text}: {why}"))?;
        }
        Ok(Spec {
            depth,
            budget,
            weights,
        })
    }
}

/// Apply one `name=value` to `weights`.
fn set(weights: &mut Weights, change: &str) -> Result<(), String> {
    // Taken apart so that a new weight cannot be left out.
    let Weights {
        standard_piece,
        wildcard_piece,
        goal_piece,
        exempt_piece,
        goal_progress_per_step,
        goal_range,
    } = weights;
    let mut fields = [
        ("standard_piece", standard_piece),
        ("wildcard_piece", wildcard_piece),
        ("goal_piece", goal_piece),
        ("exempt_piece", exempt_piece),
        ("goal_progress_per_step", goal_progress_per_step),
        ("goal_range", goal_range),
    ];
    let (name, value) = change
        .split_once('=')
        .ok_or_else(|| format!("expected name=value, not {change:?}"))?;
    let Some((_, field)) = fields.iter_mut().find(|(known, _)| *known == name) else {
        let known: Vec<&str> = fields.iter().map(|(known, _)| *known).collect();
        return Err(format!(
            "no weight {name:?}; there are {}",
            known.join(", ")
        ));
    };
    **field = value
        .parse()
        .map_err(|_| format!("{name} needs a whole number, not {value:?}"))?;
    Ok(())
}

/// What a player's decisions cost. The times are the only part of a run that
/// differs between two runs of it.
#[derive(Debug, Clone, Copy, Default)]
pub struct Work {
    pub decisions: u64,
    pub nodes: u64,
    pub time: Duration,
    pub slowest: Duration,
}

impl Work {
    pub fn add(&mut self, other: &Work) {
        self.decisions += other.decisions;
        self.nodes += other.nodes;
        self.time += other.time;
        self.slowest = self.slowest.max(other.slowest);
    }
}

/// The search as a player in the match runner. It searches the way a front
/// end's bot does (`search_iterative`, a fresh position for every action), so
/// `d4` plays as `:bot 4` would.
pub struct Bot {
    spec: Spec,
    pub work: Work,
}

impl Bot {
    pub fn new(spec: Spec) -> Self {
        Bot {
            spec,
            work: Work::default(),
        }
    }
}

impl Player for Bot {
    fn choose_action(
        &mut self,
        state: &GameState,
        rules: &Rules,
        board: &Board,
        legal_actions: &[Action],
    ) -> usize {
        let started = Instant::now();
        let mut position = SearchPosition::new(state, rules, board)
            .expect("the runner only asks about positions that are being played");
        let found = search_iterative(
            &mut position,
            &BasicEvaluator::new(self.spec.weights),
            SearchConfig::new(self.spec.depth),
            self.spec.budget,
        )
        .expect("a playing position can be searched");
        let took = started.elapsed();
        self.work.add(&Work {
            decisions: 1,
            nodes: found.stats.nodes,
            time: took,
            slowest: took,
        });
        let best = found
            .deepest()
            .result
            .best_action
            .as_ref()
            .expect("the runner only asks when something is legal");
        legal_actions
            .iter()
            .position(|action| action == best)
            .expect("the search chooses among the engine's legal actions")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spec_says_how_far_to_search() {
        let spec = Spec::parse("d3").unwrap();
        assert_eq!(spec.depth, Depth::new(3).unwrap());
        assert_eq!(spec.budget, Budget::default());
        assert_eq!(spec.weights, Weights::default());

        let spec = Spec::parse("n500").unwrap();
        assert_eq!(spec.depth, Depth::OPEN_ENDED);
        assert_eq!(spec.budget.nodes, Some(500));
        assert_eq!(spec.budget.time, None);
    }

    #[test]
    fn a_spec_changes_only_the_weights_it_names() {
        let spec = Spec::parse("d2:goal_progress_per_step=40,exempt_piece=-5").unwrap();
        let expected = Weights {
            goal_progress_per_step: 40,
            exempt_piece: -5,
            ..Weights::default()
        };
        assert_eq!(spec.weights, expected);
    }

    #[test]
    fn a_spec_that_means_nothing_is_refused() {
        for text in [
            "",
            "4",
            "d",
            "d0",
            "dx",
            "n",
            "t5s",
            "d2:",
            "d2:step=1",
            "d2:goal_piece",
            "d2:goal_piece=high",
        ] {
            assert!(Spec::parse(text).is_err(), "{text:?} was accepted");
        }
    }
}
