# Next: the GUI

Updated 2026-12-27.

**Now:** hotseat is mostly usable (owner). GUI tests and lint pass. Until the bot is in good shape, GUI work is only what the bot needs; other polish waits (owner).

In the Workshop, only Sandbox is built. Replay, Scenario, Opening, Terminal and AI Lab are information panes. The working terminal is the tab beside a Sandbox hotseat game.

## Tasks

### 1. Add the missing design documents (owner)

`amalgam-gui/README.md` names `amalgam-gui-spec.xlsx` and a "v19 mockup", and the code cites many of the spec's row IDs (`SAN-12`, `DEC-168`). Neither file is in the repository. Add them under `amalgam-gui/docs/`, or tell a session they are lost.

### 2. Play against the bot (needs bot task 1)

- Enable the Dashboard's "Vs Computer" card.
- After the person's turn ends, run the driver's choose step on a worker thread with a copy of the `GameState`, not on the UI thread.
- Apply each chosen action through `LiveSession`, so undo and animation keep working.
- Block board input and show that the bot is thinking.
- Setup: until the bot can place its own pieces, start from the standard opening.

### 3. AI Lab, first version

For the current position, show the evaluator's `Breakdown` and the search's score, nodes and chosen action. This is where the owner wants to inspect and correct heuristics (root `README.md`). A sandbox position becomes a `GameState` through `amalgam_client::SandboxPosition`.

### 4. Replay bot games

Step through a finished game against the bot in the Replay workbench.

## Needs from the other track

- Bot task 1 (the driver), with "choose" separate from "apply".
