# 2027-01-01, AI: transposition table

Changed:
- New `amalgam-ai/src/table.rs`: a transposition table inside each `search` or `search_iterative` call, on by default (`SearchConfig::table`, `TableSize`, 2^18 entries). A value is used only at exactly its depth, and win and loss distances are stored from the node. `SearchStats` counts lookups, answers and stores.
- Engine: a test holds `Rules::standard()` to the id `"standard-v1"` through a digest of every rule. A change to the standard rules now fails it until the rules get a new id, which saved games record.
- `search_speed` takes a `no-table` mode, and its `canonical` mode now has no table either (the Gate 3 search). The benchmark prints the table's counts.
- Gate 4 is met. Docs: `AGENTS.md`, AI plan, `next-ai.md`. The Gate 4 reference files are deleted; plan Section 22 already held what task 6 needs from them.

Decided here:
- `Rules::id` uniqueness is that test, plus a table that cannot outlive the `Rules` it was filled under. No content-derived identity in the engine: nothing would use it.
- No best move in the table. Tried first it visited 5% to 7% more positions at depths 4 to 6; tried after the killers it made no difference.

Checked, in a chat sandbox with Rust 1.97.1:
- `scripts/check.sh` `fmt`, `core` (421 tests), `gui` (163 tests), `gui-lint`, `msrv`: all pass, after rebasing onto the GUI track's AI Lab workbench. So does `cargo doc` without the GUI, with warnings denied.
- With the table on, off, tiny, and kept through deepening, scores and actions match the reference or the table-less search.
- `search/table_audit.rs` checks every entry left behind against a fresh search, for a full search and for one a node budget stopped halfway.
- Broke it on purpose: distances not restated; bounds swapped, all exact, taken from the narrowed window or from the mover's side; a bound compared with the wrong end of the window; an unfinished node stored; other depths accepted; the key ignored; a table left on without pruning, growth misplacing entries. Each failed a test; some only the audit. Looking up the root failed nothing at first, and got a test.
- Benchmark: scores and actions identical in every row before and after. Its times moved by up to half either way between the two sittings, so the times below come from alternating the two builds.

Not checked: CI on GitHub; `:bot` by hand in the GUI window.

Positions visited (exact) and `search_speed` times, best of alternating runs:

| depth | positions | before | with the table | time |
|---|---|---|---|---|
| 4 | 9 | 589,504 | 501,218 | 1.87 s to 1.46 s |
| 5 | 5 | 4,883,491 | 3,116,804 | 10.6 s to 7.2 s |
| 6 | 3 | 7,738,722 | 4,150,476 | 31 s to 12 s (one run) |

Cases, as `search_speed`'s `PLIES:SEED`: depth 4 is `0:1 10:1 10:2 20:1 20:2 20:3 30:2 40:1 40:2`, depth 5 is `0:1 10:1 20:1 20:2 40:2`, depth 6 is `0:1 10:1 20:1`.

Left for later: keeping the table between the bot's actions of one turn (`next-ai.md`, Optional).
