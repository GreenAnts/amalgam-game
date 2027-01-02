# 2027-01-02, AI: a strength harness, and what it shows about loops

Changed:
- Task 7, first part. `amalgam-ai/examples/strength/` plays two search configurations (a depth or a node budget, optionally other `Weights`) from seeded openings, each with both colours, through `amalgam-sim`'s match runner, and reports wins, unfinished games and an exact sign test. An opening is a random legal setup and two random turns a side; `--start` takes scenario files instead of random setups.
- A game ends at its first repeated position: these players choose from the position alone, so it would never finish.
- `amalgam-ai/Cargo.toml` runs the example's tests under `cargo test`. No dependency, lockfile or workspace change.
- Docs: `AGENTS.md` (one paragraph), `next-ai.md` (task 7 split; task 8, a repetition rule, proposed from what the owner asked for).

Checked, in a chat sandbox with Rust 1.97.1, one CPU:
- `scripts/check.sh` `fmt`, `core` (453 tests), `msrv`: all pass.
- A test plays a game stopped for repeating out to five times its length. By hand, 20 games run to 600 actions had the same single win as with the early stop.
- The same results with 1 and 4 threads, and `--from` repeats the later openings of a longer run.

Not checked: CI on GitHub; a machine with more than one CPU.

Results of `strength A B`, seed 1. Every unfinished game was a repeat:

| A | B | openings | A wins | B wins | unfinished |
|---|---|---|---|---|---|
| `d4` | `d2` | 100 | 1 | 0 | 199 |
| `d4` | `d2` | 50, from the five fast setups | 0 | 0 | 100 |
| `d3` | `d2` | 100 | 7 | 0 | 193 |
| `d1` | `d2` | 100 | 0 | 10 | 190 |
| `d2` | `d2:goal_progress_per_step=0` | 100 | 5 | 0 | 195 |
| `d2` | `d2` with its five values zeroed | 100 | 18 | 0 | 182 |

Depth 4 took about 50 ms an action from random setups (0.16 s at most) and 90 ms from the fast setups (0.45 s at most).

The shape of the loops and the repetition-rule test came from throwaway code; `next-ai.md` task 8 has the figures.
