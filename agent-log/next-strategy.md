# Next: strategy

Updated 2027-01-01.

**Goal (owner):** learn how the game is actually won, across many strategies, and turn that into an opponent that plays it, something the bot can be measured against and later learn from, and a watch for rules that are broken. The owner rates their own play as weak: do not wait to be told which ideas are good.

**Now:** `amalgam-strategy` has the planning bot, a game review and tactics puzzles. The bot picks plans (`src/planner.rs`) and lets `amalgam-ai`'s search, four turns deep, choose the moves. The owner plays it with `:bot plan` (`agent-log/README.md`, "Play the planning bot").

**Measured** (2027-01-01, a small sample): `arena planner@4 d4 4 200` went 5 to 1 to the planning bot with 2 games unfinished at 200 turns. Every decided game ended by reaching the goal. A turn takes about a second in a release build.

**Known weaknesses**, from watching it:

- Nearly every game is run on one idea: Jades and the Amalgam up the board, then the Void swapped onto a Portal and launched at the goal. The other plans rarely lead.
- Games can drift for hundreds of turns, with pieces shuffling and little or nothing taken.
- The Outposts plan never leads, and its squares are a guess at the choke points.
- Every weight is hand-set. None has been tuned.

**Commands:**

```bash
cargo run --release -p amalgam-strategy --bin watch -- planner@4 d4 --setup 1,2
cargo run --release -p amalgam-strategy --bin arena -- planner@4 d4 4 200 --save games
cargo run --release -p amalgam-strategy --bin review -- game.txt            # add --setup 1,1 if it began with :scenario
cargo run --release -p amalgam-strategy --bin review -- game.txt --at 40    # draw the position after turn 40
```

Bots: `planner@N` searches N turns deep under its plans, `planner` uses only its hand-written look ahead, `dN` is the plain search of `:bot`.

## Tasks

Do them in order, except that a game from the owner always comes first. Numbers are kept when a task is finished and removed.

### 1. Review the owner's games, each time one is attached

Run `review`, then draw the positions around what it flags (`--at`). It judges only pieces and wins, so also look for where the bot's plan stopped making sense. Sort each loss: a tactic it did not see deep enough (tell the AI track), a wrong aim or judgement (fix it here), or a line with no defence (the watch list below). Turn each thing fixed into a puzzle.

The owner proposed carrying on until they can no longer beat the bot. Treat that as the first milestone, not the finish: matches and puzzles still have to show that the bot keeps getting better.

### 2. Style league

Let the bot be told to lead with one plan family (rush, wave, fire, sap, outposts, march, hunt) and play each against the others from varied openings. This shows which ideas work, which plans are badly written, and what looks too strong. Add a puzzle for whatever decides those games.

### 3. Ideas the owner has seen that the bot does not use

- Portals secured on the outer choke points early, then an Amber sap from behind them.
- Rubies stationed to stop a rushed launch into goal.
- The nexus cluster going up with a Pearl to clear what is in its way.
- Amalgam, Jade and Amber chained forward, ending in a launch that gives up a piece to get the Amber in.

Each needs a plan, and a puzzle or a matchup that shows when it pays.

### 4. Give the bot a reason to press

Games that go nowhere teach nothing. Repetition has no rule (an owner question, `next-ai.md`), so the fix here is in what the bot values.

### 5. Challengers

Tune copies of the bot against the current one from many openings, and keep a change only if it also holds up against `d4` and the puzzles. Tuned against a single opponent, weights learn that opponent.

### 6. Opening setups

The five in `openings.txt` were picked for how fast pieces get moving. Rank them, and others, by what happens in matches, and count safety as well as speed.

## For the owner to judge (balance)

Nothing is established yet. To watch:

- Delivering the Void by swapping it onto a forward Portal and launching it is far quicker than walking it (the owner agrees it is strong). Whether it can be reliably stopped is not known.
- Whether moving first helps or hurts. The match above leaned to the second player, on too few games to mean anything.

## Waiting on the owner (do not decide these)

- Which setup players get by default. The standard layout is obsolete for play; a replacement has not been picked.
- Which squares are the outer choke points the owner means.

## Needs from the other tracks

- **GUI:** replace the built-in "Standard" opening (the old layout) with the fast setups in `amalgam-strategy/openings.txt`, and start "Vs Computer" from one of them.
- **GUI:** let "Vs Computer" use the planning bot (`driver::Strategist`, `choose_turn`, off the UI thread like the search), so the owner can play it without typing.
- **AI:** nothing needed. Note that `driver::play_planned_turn` and `:bot plan` live in `amalgam-cli`, which is the AI track's.
