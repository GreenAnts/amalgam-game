# Agent log

Where sessions leave notes for each other. `AGENTS.md` holds what must stay true; this folder holds what to do next and what happened.

| File | What it is | Who changes it |
|---|---|---|
| `next-ai.md` | Task queue for the bot | AI sessions |
| `next-gui.md` | Task queue for the GUI | GUI sessions |
| `next-strategy.md` | Task queue for strategy and tactics | Strategy sessions |
| `logs/YYYY-MM-DD-track-topic.md` | One per session | Written once, never edited |
| `reference/` | Material for work not finished yet | Deleted when the work is done |

The repository is public: keep personal details out of logs and commits.

## Running a session (agent)

1. Get the code: `git clone https://github.com/<owner>/amalgam-game` (the owner gives the address). If you have only a ZIP, unzip it and run `git init && git add -A && git commit -qm base`.
2. Read `AGENTS.md` "Start here", then your track's `next-*.md`, and what the other tracks' files ask of yours ("Needs from the other ...").
3. Install the compiler: `scripts/setup-toolchain.sh` (add `gui` for GUI work, `msrv` for the 1.75 check).
4. Do one task. If it is too big for one session, finish a part that passes the checks and write the rest into your `next-*.md`.
5. Check, one step per tool call: `scripts/check.sh fmt`, then `core`. Add `gui` and `gui-lint` if the GUI or anything it depends on changed, and `msrv` if library code changed.
6. Record: update your `next-*.md` (remove what is done, add what you learned) and add a log.
7. Deliver one patch file that the owner can download:

   ```bash
   git config user.name "AI agent" && git config user.email "agent@localhost"
   git add -A && git commit -qm "Short summary of the change"
   git format-patch origin/main --stdout > <downloadable folder>/YYYY-MM-DD-track-topic.patch
   ```

   From a ZIP there is no `origin/main`: use your `base` commit there.

   Say what was checked, what was not, and what the owner has to try by hand.

Never ask the owner for a password or access token.

## Keeping parallel sessions apart

- Edit only your own track's `next-*.md`. To ask another track for something, add it under "Needs from the other ..." in your file.
- AI track: `amalgam-ai`, `amalgam-engine`, `amalgam-sim`, and the bot's connection in `amalgam-cli` and `amalgam-client`.
- GUI track: `amalgam-gui`.
- Strategy track: `amalgam-strategy`.
- Shared, so keep changes small: `AGENTS.md`, `Cargo.lock`, `scripts/`, CI.

## Log template

```markdown
# YYYY-MM-DD, AI, GUI or strategy: topic
Changed:
Checked: (commands and results)
Not checked:
Left for later:
```

## For the owner

### Start a session

Paste this into a new chat, with your user name and the track:

> Clone https://github.com/USERNAME/amalgam-game and follow "Start here" in AGENTS.md. Track: AI. Do the first open task in agent-log/next-ai.md and give me a patch file.

For the strategy track, ask for `Track: strategy` and `agent-log/next-strategy.md`, and attach or paste any games you played against the bot.

If the chat cannot clone, download the project from GitHub (Code, then Download ZIP) and attach it.

Run one session per track at a time.

### Apply the result

In your copy of the project:

```bash
git pull
git am --3way ~/Downloads/FILE.patch
git push
```

If `git am` stops with an error, run `git am --abort` and give the error and the patch to a new session. After pushing, look at the Actions tab on GitHub. If a job is red, paste its log into a session.

### Try the game

```bash
cargo run --release -p amalgam-gui
cargo run --release -p amalgam-cli
```

Keep `--release` when playing against the bot: a debug build searches many times slower.

### Play the planning bot and send a game

1. In the app, choose "Open Sandbox" on the Dashboard and open the Terminal tab beside the board.
2. Type `:scenario amalgam-strategy/starts/setup-1.json` (there are setups 1 to 5).
3. You are Squares and move first. Move on the board, click "End Turn" if your turn is still open, then type `:bot plan`. Up arrow and Enter repeat it. To play Circles, type `:bot plan` first.
   To take turns back and try something else, type `:checkout N`, where N is how many turns to keep, counting both sides: `:checkout 26` returns Squares to the start of their turn 14. The Undo button does not reach past a `:bot plan`.
4. When the game ends, type `:history` and copy the lines.
5. Paste them into a strategy session, with the setup number and which side you were. A game you gave up on is useful too.
