# 2026-12-31, AI: default depth 4

Changed:
- `driver::DEFAULT_DEPTH` 2 -> 4, with the `:bot` help text. The GUI's computer
  and AI Lab follow it. The owner asked for this if the search was fast enough.

Checked: `cargo test -p amalgam-cli -p amalgam-gui` pass.

Not fixed by this: with `BasicEvaluator`, depth 4 against itself settles into
moving one Portal back and forth. Depth helps tactics only.
