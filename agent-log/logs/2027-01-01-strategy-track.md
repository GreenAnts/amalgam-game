# 2027-01-01, strategy: start the track

Changed:
- New crate `amalgam-strategy`: the planning bot, fast opening setups and start files, a game review, `watch` and `arena`, and eight tactics puzzles.
- `:bot plan` in the terminal plays a whole turn with it, in the desktop app too (`driver::play_planned_turn`).
- `AGENTS.md`, `agent-log/README.md` and `next-ai.md`: the third track and its rules. New `next-strategy.md`.

Decided (owner): start a strategy track; the `standard` layout is obsolete for play and stays only as a fixture for code, rules and speed tests.

Checked, in a chat sandbox: `scripts/check.sh` fmt, core (433 tests), gui (174 tests), gui-lint and msrv pass. Two bot games, each played twice in separate runs, came out identical. `:bot plan` then `:history` worked in a release terminal. The app's opening loader accepts `amalgam-strategy/openings.txt` (a temporary test, not kept).

Not checked: CI on GitHub; the app window by hand (the same steps were run through the app's terminal in a test); no person has yet played the planning bot.

Left for later: everything under Tasks in `next-strategy.md`.
