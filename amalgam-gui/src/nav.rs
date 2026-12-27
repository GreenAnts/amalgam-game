//! Application navigation: which page is showing and where Back goes.
//! Pure and egui-free so the spec's navigation rows (NAV-xx) are testable.
//! The Dashboard is the application root; there is no browser-style history
//! (NAV-02), and Back exists only where a previous logical context is
//! meaningful (NAV-04, DEC-134).

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Page {
    Dashboard,
    /// The live match (SCR-06): a human against the computer, reached from
    /// the Dashboard's Vs Computer card. Hotseat is not here: it is a
    /// Sandbox mode inside the Workshop. Labelled "Play" in navigation.
    ///
    /// Nothing navigates here until the bot driver exists (AGENTS.md, "A
    /// front end drives a bot"): the Dashboard's card is disabled until then.
    Game,
    Classroom,
    Workshop,
    Profile,
    Settings,
}

impl Page {
    #[cfg(test)]
    pub const ALL: [Page; 6] = [
        Page::Dashboard,
        Page::Game,
        Page::Classroom,
        Page::Workshop,
        Page::Profile,
        Page::Settings,
    ];

    /// The top bar's tabs. Play starts from the Dashboard and Settings is
    /// the gear, so neither is a tab.
    pub const TABS: [Page; 4] = [
        Page::Dashboard,
        Page::Classroom,
        Page::Workshop,
        Page::Profile,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Page::Dashboard => "Dashboard",
            Page::Game => "Play",
            Page::Classroom => "Classroom",
            Page::Workshop => "Workshop",
            Page::Profile => "Profile",
            Page::Settings => "Settings",
        }
    }
}

/// Workshop Workbenches (WRK-02..07). Replay is a Workbench, not a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Workbench {
    Sandbox,
    Replay,
    Scenario,
    Opening,
    Terminal,
    AiLab,
}

impl Workbench {
    /// Ribbon order.
    pub const ALL: [Workbench; 6] = [
        Workbench::Sandbox,
        Workbench::Replay,
        Workbench::Scenario,
        Workbench::Opening,
        Workbench::Terminal,
        Workbench::AiLab,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Workbench::Sandbox => "Sandbox",
            Workbench::Replay => "Replay",
            Workbench::Scenario => "Scenario",
            Workbench::Opening => "Opening",
            Workbench::Terminal => "Terminal",
            Workbench::AiLab => "AI Lab",
        }
    }
}

/// The result of asking to go somewhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Already there, or there is nowhere to go.
    Unchanged,
    Moved,
    /// Leaving would abandon an active game; the shell must ask first
    /// (NAV-07). Carries the destination to resume after confirmation.
    NeedsLeaveConfirmation(Page),
}

#[derive(Debug, Clone)]
pub struct Navigator {
    page: Page,
    /// Where Back returns to, for pages that have such a context.
    origin: Option<Page>,
    workbench: Workbench,
}

impl Navigator {
    /// Launch goes straight to the Dashboard (NAV-01, SCR-01).
    pub fn launch() -> Self {
        Self {
            page: Page::Dashboard,
            origin: None,
            workbench: Workbench::Sandbox,
        }
    }

    pub fn page(&self) -> Page {
        self.page
    }

    /// `game_in_progress` is whether the page being left hosts a game that
    /// leaving would throw away: the live match page, or the Workshop while
    /// its Sandbox is running a hotseat game. The navigator does not care
    /// which; only the shell knows where a game lives.
    pub fn request(&mut self, to: Page, game_in_progress: bool) -> Outcome {
        if to == self.page {
            return Outcome::Unchanged;
        }
        if game_in_progress {
            return Outcome::NeedsLeaveConfirmation(to);
        }
        self.move_to(to);
        Outcome::Moved
    }

    /// Moves without asking: used once the user has confirmed.
    pub fn move_to(&mut self, to: Page) {
        // Settings and Workshop remember where they were opened from. A game
        // is discarded on leaving, so it is never a place to come back to.
        self.origin = matches!(to, Page::Settings | Page::Workshop)
            .then_some(self.page)
            .filter(|from| *from != Page::Game);
        self.page = to;
    }

    /// Where Back goes from here; `None` on pages that have no Back.
    pub fn back_target(&self) -> Option<Page> {
        match self.page {
            Page::Settings | Page::Workshop => Some(self.origin.unwrap_or(Page::Dashboard)),
            _ => None,
        }
    }

    pub fn back(&mut self, game_in_progress: bool) -> Outcome {
        match self.back_target() {
            Some(target) => self.request(target, game_in_progress),
            None => Outcome::Unchanged,
        }
    }

    pub fn workbench(&self) -> Workbench {
        self.workbench
    }

    /// Selects a workbench (NAV-10). Every workbench is always on the ribbon:
    /// there is no hidden tier of them.
    pub fn select_workbench(&mut self, workbench: Workbench) {
        self.workbench = workbench;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nav_01_02_launch_lands_on_the_dashboard_which_has_no_back() {
        let nav = Navigator::launch();
        assert_eq!(nav.page(), Page::Dashboard);
        assert_eq!(nav.back_target(), None);
    }

    #[test]
    fn nav_03_the_dashboard_reaches_every_destination() {
        for page in Page::ALL {
            let mut nav = Navigator::launch();
            let expected = if page == Page::Dashboard {
                Outcome::Unchanged
            } else {
                Outcome::Moved
            };
            assert_eq!(nav.request(page, false), expected, "{page:?}");
            assert_eq!(nav.page(), page);
        }
    }

    #[test]
    fn nav_04_back_returns_to_the_previous_logical_context() {
        let mut nav = Navigator::launch();
        nav.request(Page::Profile, false);
        nav.request(Page::Settings, false);
        assert_eq!(nav.back_target(), Some(Page::Profile));
        assert_eq!(nav.back(false), Outcome::Moved);
        assert_eq!(nav.page(), Page::Profile);
    }

    #[test]
    fn nav_04_back_falls_back_to_the_dashboard_and_is_not_forced_everywhere() {
        let mut nav = Navigator::launch();
        nav.request(Page::Workshop, false);
        assert_eq!(nav.back_target(), Some(Page::Dashboard));
        for page in [Page::Classroom, Page::Profile, Page::Game, Page::Dashboard] {
            nav.request(page, false);
            assert_eq!(nav.back_target(), None, "{page:?} has no Back");
        }
    }

    #[test]
    fn nav_07_leaving_an_active_game_asks_first_and_stays_put_until_confirmed() {
        let mut nav = Navigator::launch();
        nav.request(Page::Game, false);
        assert_eq!(
            nav.request(Page::Dashboard, true),
            Outcome::NeedsLeaveConfirmation(Page::Dashboard)
        );
        assert_eq!(nav.page(), Page::Game);
        nav.move_to(Page::Dashboard);
        assert_eq!(nav.page(), Page::Dashboard);
    }

    #[test]
    fn nav_07_a_finished_or_untouched_game_leaves_without_asking() {
        let mut nav = Navigator::launch();
        nav.request(Page::Game, false);
        assert_eq!(nav.request(Page::Dashboard, false), Outcome::Moved);
    }

    #[test]
    fn nav_07_leaving_the_workshop_asks_too_when_it_is_hosting_a_game() {
        let mut nav = Navigator::launch();
        nav.request(Page::Workshop, false);
        assert_eq!(
            nav.request(Page::Dashboard, true),
            Outcome::NeedsLeaveConfirmation(Page::Dashboard),
            "a hotseat game in the Sandbox is a game in progress too"
        );
        assert_eq!(
            nav.back(true),
            Outcome::NeedsLeaveConfirmation(Page::Dashboard)
        );
        assert_eq!(
            nav.page(),
            Page::Workshop,
            "nothing moves before confirming"
        );
    }

    #[test]
    fn a_game_is_never_a_back_target() {
        let mut nav = Navigator::launch();
        nav.request(Page::Game, false);
        nav.move_to(Page::Settings);
        assert_eq!(nav.back_target(), Some(Page::Dashboard));
    }

    /// Supersedes NAV-13 and WRK-08: there is no Developer mode, so AI Lab is
    /// an ordinary Workbench like the rest.
    #[test]
    fn every_workbench_including_ai_lab_is_selectable_with_nothing_to_unlock() {
        let mut nav = Navigator::launch();
        for workbench in Workbench::ALL {
            nav.select_workbench(workbench);
            assert_eq!(nav.workbench(), workbench);
        }
    }

    #[test]
    fn nav_10_workbench_selection_follows_ribbon_order() {
        assert_eq!(
            Workbench::ALL,
            [
                Workbench::Sandbox,
                Workbench::Replay,
                Workbench::Scenario,
                Workbench::Opening,
                Workbench::Terminal,
                Workbench::AiLab,
            ]
        );
    }
}
