# 2026-12-30, GUI: play against the computer

Changed:

- The Dashboard's "Vs Computer" card has "Play Squares" and "Play Circles", each starting from the standard opening. `Page::Game` is that game; hotseat stays in the Sandbox.
- `game/computer.rs` runs the driver's `choose` on a worker thread. `GamePage` applies each action through `LiveSession` and animates it from the positions before and after (`Transition::between`), so the GUI does not map engine actions to intents.
- The board takes no moves on the computer's turn, undo and redo pass over its turns, and an untouched game can be left without asking.
- The player tags and turn console say "You", "Computer" and "Thinking".
- Finishes the half-done patch of 2026-12-28, on top of the AI track's move ordering.

Checked (chat sandbox, pinned compiler):

- `scripts/check.sh` `fmt`, `core` (392 tests), `gui` (143), `gui-lint`: passed. `msrv` not run: no library crate changed.
- The release build on a virtual display: both buttons, turns as either side, Undo, Redo, Leave Game with and without asking, and a Sandbox hotseat start. After moving onto the move ordering, one turn each.
- The tests for a stale search answer and for taking back a lost game fail when the code they guard is broken on purpose.

Not checked: a real screen and GPU, Windows or macOS, CI, a whole game played out by hand, or a computer turn of several actions on screen (a test covers one without animation).

Noticed, not changed: while a last action animates, the console can already show the next turn number beside "Computer is thinking…". Hotseat does the same beside "to play".

Left for later: `next-gui.md`.
