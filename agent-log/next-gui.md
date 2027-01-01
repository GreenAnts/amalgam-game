# Next: the GUI

Updated 2027-01-01.

**Now:** hotseat is mostly usable (owner). The Dashboard's "Vs Computer" starts a game against the bot, not yet played by the owner. AI Lab and Replay have first versions, not yet tried by the owner. GUI tests and lint pass. Until the bot is in good shape, GUI work is only what the bot needs; other polish waits (owner).

In the Workshop, Sandbox, Replay and AI Lab are built. Scenario, Opening and Terminal are information panes. The working terminal is the tab beside a live game, in the Sandbox or against the computer.

AI Lab (model in `src/lab.rs`, tools in `src/ui/pages/lab.rs`) offers the standard opening, the built-in scenarios and the last game left, turn by turn. It holds these in memory only. Scenarios are read from the source tree, as `:scenario` reads them, so a copied program cannot load them.

Replay (model in `src/replay.rs`, tools in `src/ui/pages/replay.rs`) shows the last game left, one turn per step, from the positions the game recorded for undo. It holds them in memory only. A terminal command that changes the position restarts that record, so undo, Replay and AI Lab then start from there.

To see the GUI in a chat sandbox: build with `--release`, run it on `Xvfb` with `LIBGL_ALWAYS_SOFTWARE=1`, click with `xdotool` (`apt-get install xdotool`) and take screenshots with `import -window root`. The computer's turn is over in under a second, so record it with `ffmpeg -f x11grab`. It answers the same moves the same way, so a script of clicks rebuilds a game. `xdotool windowsize` resizes the window, and `xclip -o -selection clipboard` reads what a copy button put there.

## Tasks

Numbers are kept when a task is finished and removed.

### 1. Add the missing design documents (owner)

`amalgam-gui/README.md` names `amalgam-gui-spec.xlsx` and a "v19 mockup", and the code cites many of the spec's row IDs (`SAN-12`, `DEC-168`). Neither file is in the repository. Add them under `amalgam-gui/docs/`, or tell a session they are lost.

### 5. AI Lab: try other weights

The lab shows the heuristics but cannot change them, and correcting them is part of what the owner wants the Workshop for (root `README.md`). Let the weights be edited there and show what that does to the breakdown, the score and the choice. This is for looking: the computer's own weights change only with strength measurements (`amalgam-ai/src/eval.rs`). Needs the driver to search with a given evaluator (below).

When the Sandbox has a position editor, the lab should offer its position too (`SandboxPosition::try_into_game_state`).

## Waiting on the owner (do not decide these)

- Playing Circles, your pieces start at the top of the board. Should the board turn so that yours are at the bottom (`ViewOptions::board_rotation`)?
- The computer in the GUI plays at `:bot`'s default depth. Whether to raise it is asked in `next-ai.md`.

## Needs from the other track

- The evaluator the driver searches with, handed out (say `driver::evaluator()`). AI Lab assumes `BasicEvaluator::default()` for its breakdown; a test in `amalgam-gui/src/lab.rs` fails if the two part.
- For task 5, a form of `driver::choose_within` that takes an evaluator.
- No stop flag is needed yet: AI Lab gives each search a time limit.
- On your note about terminal lines and undo: a line that changes nothing now keeps the history. One that changes the position, `:bot` included, still restarts it.
