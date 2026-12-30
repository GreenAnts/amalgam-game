# Next: the GUI

Updated 2026-12-30.

**Now:** hotseat is mostly usable (owner). The Dashboard's "Vs Computer" starts a game against the bot, not yet played by the owner. GUI tests and lint pass. Until the bot is in good shape, GUI work is only what the bot needs; other polish waits (owner).

In the Workshop, only Sandbox is built. Replay, Scenario, Opening, Terminal and AI Lab are information panes. The working terminal is the tab beside a live game, in the Sandbox or against the computer.

To see the GUI in a chat sandbox: build with `--release`, run it on `Xvfb` with `LIBGL_ALWAYS_SOFTWARE=1`, click with `xdotool` (`apt-get install xdotool`) and take screenshots with `import -window root`. The computer's turn is over in under a second, so record it with `ffmpeg -f x11grab`.

## Tasks

Numbers are kept when a task is finished and removed.

### 1. Add the missing design documents (owner)

`amalgam-gui/README.md` names `amalgam-gui-spec.xlsx` and a "v19 mockup", and the code cites many of the spec's row IDs (`SAN-12`, `DEC-168`). Neither file is in the repository. Add them under `amalgam-gui/docs/`, or tell a session they are lost.

### 3. AI Lab, first version

For the current position, show the evaluator's `Breakdown` and the search's score, nodes and chosen action. This is where the owner wants to inspect and correct heuristics (root `README.md`). A sandbox position becomes a `GameState` through `amalgam_client::SandboxPosition`.

### 4. Replay bot games

Step through a finished game against the bot in the Replay workbench.

## Waiting on the owner (do not decide these)

- Playing Circles, your pieces start at the top of the board. Should the board turn so that yours are at the bottom (`ViewOptions::board_rotation`)?
- The computer in the GUI plays at `:bot`'s default depth. Whether to raise it is asked in `next-ai.md`.

## Needs from the other track

- The default depth (later, levels) exported by the driver or `amalgam-ai`, so that `game/computer.rs` does not keep its own copy of the CLI's 2.
- Before any level searches for seconds: a time limit or a way to stop a search (your task 4). Leaving a game does not stop one.
- GUI task 2 is done, so your note that it is unblocked can go.
