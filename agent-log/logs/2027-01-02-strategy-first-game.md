# 2027-01-02, strategy: the owner's first game

Changed:
- `amalgam-strategy/games/2027-01-01-owner.txt`: the owner's first game against the bot. `tests/games.rs` keeps two tactics the bot found in it.
- `Strategist` now takes back what it remembered about turns that are taken back. Before, a position asked for a third time got a different answer (`tests/rewind.rs`).
- `next-strategy.md`: variety first, why the bot runs one plan, and what the app needs. `agent-log/README.md`: `:checkout` to take turns back.

Decided (owner): the bot is strong enough for them; variety matters more now. It should be playable in "Vs Computer" without typing.

Checked, in a chat sandbox: `scripts/check.sh` fmt, core (436 tests), msrv, gui (174 tests) and gui-lint pass. All 36 of the bot's turns in the owner's game replay exactly. `:checkout` worked twice after board moves in the app's terminal (a temporary test, not kept).

Not checked: CI on GitHub; the app window by hand.

Left for later: variety (task 2); the "Vs Computer" change (GUI track).
