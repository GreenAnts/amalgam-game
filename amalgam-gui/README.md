# Amalgam GUI

Thin `eframe`/`egui` visual client. It owns no rules: the engine decides, `amalgam-client`
is the only way in, and the embedded terminal is the same `CliSession` the standalone CLI
uses. Authoritative architecture lives in the repository-root `AGENTS.md`. Behavior is
specified by `amalgam-gui-spec.xlsx` (cite row IDs in code and tests); layout and visuals
follow the v19 mockup where the two differ (DEC-168). Neither file is in this repository yet
(`agent-log/next-gui.md`).

## Layout of the crate

| Path | Responsibility |
| --- | --- |
| `build.rs`, `verify_board_geometry.py`, `assets/` | Board geometry is generated from `Board.svg` at build time and cross-checked against the engine's board constants. |
| `src/board/` | The protected renderer: `transform` (the one source-space to screen mapping, rotation-ready), `assets` (textures), `paint` (sprites and semantic overlays). Knows nothing about game rules. |
| `src/game/` | `session` (engine client, per-state-change caches, turn-boundary undo/redo), `interaction` (pure state machine: what a click means), `areas` (Wave and Sap: one area per engine option, and the oriented box drawn and clicked for it), `plans` (auto setup from an opening), `anim` (presentation timeline), `computer` (the computer opponent's search, on a worker thread), `stats` (placeholder panel data), `GamePage` (applies `Command`s). No egui painting. |
| `src/lab.rs` | AI Lab's model: the positions it can show and what the bot makes of the one on screen (the breakdown from `amalgam-ai`, the choice from the CLI's bot driver). No egui. |
| `src/nav.rs`, `src/shell.rs` | Navigation. `Navigator` is pure: current `Page`, where Back goes, and the Workshop's selected `Workbench` (all six are always on the ribbon). `Shell` adds the optional live game (on the Game page, or inside the Workshop while its Sandbox runs hotseat) and the leave-confirmation, and is the only place a game is created or dropped. Tests cite NAV rows. |
| `src/ui/` | Painting only: `layout` (pure geometry), `stage` (board plus attached overlays), `chrome` (rails and top bar), `right_rail`, `notation` (the colour-coded log, with a contract test over real engine notation), `widgets`. Reports `Command`s / `ShellAction`s; never mutates game state. |
| `src/ui/chrome.rs` | Chrome shared across pages: board pages get a narrow icon strip whose Settings and Shortcuts buttons open a collapsible panel; hub pages get a top bar. |
| `src/ui/pages/` | Skeleton pages: Dashboard, Classroom, Profile, Settings and the Workshop. Placeholder content is data (`skeleton::Card` with an explicit `Availability`), replaced page by page. The Workshop reuses `GameLayout` and the shared `BoardPainter`; `lab.rs` there is AI Lab's tools. |
| `src/theme/` | `ThemeId` x `ColorMode` resolve to a `Theme`: palette, board-overlay roles, layout metrics, motion, fonts. |
| `src/keys.rs` | The single keybinding table (conflicts rejected, KEY-15). |
| `src/config.rs`, `src/openings.rs` | User settings live in a per-user config folder: `keys.conf` (one `action = key` line per binding, written by the shortcuts panel) and `openings.txt` (extra openings; the format is described at the top of `assets/openings.txt`). The opening book is the built-in file plus the user's, and an opening is offered only after the engine accepts a replay of it on a scratch client. |
| `src/terminal.rs` | Wrapper around `CliSession`. |

## Invariants worth protecting

- **One transform.** Every board draw and hit-test goes through `BoardTransform`
  (`board/transform.rs`). Its tests round-trip every board coordinate at several scales and
  rotations; a second mapping anywhere would silently break rotation and hit-testing.
- **No per-frame engine queries.** Legal actions and the view are read once per state change
  (`LiveSession::refresh`). `preview_action` runs only when the hovered *option* changes.
- **Commands, not callbacks.** Buttons, hotkeys and board clicks all produce a
  `game::Command`; `GamePage::dispatch` is the only place it is applied.
- **The computer is a player, not a second rules path.** The CLI's bot driver chooses, on a
  worker thread, from a copy of the position; an answer about any other position is dropped;
  and each action it picks goes through `LiveSession` like a person's.
- **No literal colours, sizes or timings in widgets.** They come from `Theme` (palette, `Roles`,
  `Metrics`, `Motion`, `FontRole`).
- **Unavailable is muted, not hidden** (DEC-169). Local and online share one layout.
- **One game, one host.** The game session exists exactly while the Game page is current or
  the Workshop's Sandbox is running hotseat (`Shell`), so leaving can never leave a stale
  selection or session behind (NAV-08). Leaving a game in progress asks first, in words that
  state the consequence (NAV-07).
- **An area is its box.** A Wave or Sap is aimed by pointing anywhere inside one box and fired
  by clicking it (ABL-13, ABL-16). The box is computed from the squares the client reports,
  and a test sweeps every area the engine can produce to prove the box holds exactly those
  squares.
- **Back only where there is a previous context** (Settings, Workshop); the Dashboard is the root
  and there is no browser-style history (NAV-02, NAV-04).
- **Fail loudly.** Engine rejections surface as toasts and resync state; nothing is swallowed.

## Verify

```
cargo fmt --all -- --check
cargo clippy -p amalgam-gui --all-targets --locked -- -D warnings
cargo test -p amalgam-gui --locked
python3 amalgam-gui/verify_board_geometry.py
```

Tests cite spec row IDs (`mov_07_...`, `abl_37_...`) and include real-engine flows driven
through `GamePage` using the CLI's built-in scenarios.

## Extending

- **A new page:** add a `Page` variant (`nav.rs`), a module under `ui/pages/`, an arm in
  `pages::show`, and an entry in `Page::NAV_ORDER` and `chrome::page_icon` if it belongs in the
  rail. Pages that need a board stage can reuse `GameLayout` and `BoardPainter` as the Workshop does.

- **New theme:** add a `ThemeId` variant and its two palettes in `theme/mod.rs`; the picker's
  reserved slot is in `ui/chrome.rs`.
- **Rotate the board:** set `ViewOptions::board_rotation` (`ui/mod.rs`); nothing else changes
  (DEC-171, FUT-019).
- **Rebind keys:** in the shortcuts panel, click a shortcut and press the new key; a key already
  in use is refused, and bindings are saved to `keys.conf`.
- **Wave and Sap** are aimed as areas, so nothing is blocked on the client any more. **Resign**
  is deliberately not offered: Leave Game abandons a game, and a `WinMethod::Resignation`
  result from elsewhere is still labelled. **Vs Computer** on the Dashboard starts from the
  standard opening, with the person on either side, at the one strength set in
  `game/computer.rs`; levels and other start layouts are the owner's decision (AGENTS.md).
