# 2027-01-01, GUI: replay

Changed:
- The Replay workbench replays the last game left (`src/replay.rs`, `src/ui/pages/replay.rs`): step, play, jump to a turn by its notation line, copy the game's notation, open the position in AI Lab. Pieces that the shown turn moved are ringed.
- A terminal command that changes nothing, such as `:help`, no longer throws away undo history. It used to, which also cut short what AI Lab and Replay are given.
- The corner caption of AI Lab and Replay widens to fit its line.

Checked, in a chat sandbox with Rust 1.97.1:
- `scripts/check.sh` `fmt`, `core` (421 tests), `gui` (174 tests), `gui-lint`: all pass, on top of the AI track's transposition table.
- The new test for `:help` fails with the fix taken out.
- By clicking through a release build on a virtual screen: a game against the bot left and replayed; jump; play, recorded to see the slides; copy, read back from the clipboard; open in AI Lab; a game won by Fire; the light color mode; the smallest window (960x600) with a list long enough to scroll.

Not checked:
- A real display (only software rendering on a virtual screen), Windows, macOS, high-DPI scaling.
- A Sandbox hotseat game in Replay by hand. A test covers keeping it.
- CI on GitHub. `msrv` was not run: only the GUI changed, which it does not cover.

Left for later:
- Only the last game is kept, in memory. No saved games, no list of games.
- No keyboard shortcuts, and no way into Replay from the game-over panel.
- A terminal command that changes the position (`:bot`, typed moves, `:scenario`) still restarts the record, so Replay starts from there. Keeping it across moves typed there means changing `LiveSession::resync`.
