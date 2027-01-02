# Next: strategy

Updated 2027-01-02.

**Goal (owner):** learn how the game is actually won, across many strategies, and turn that into an opponent that plays it, something the bot can be measured against and later learn from, and a watch for rules that are broken. The owner rates their own play as weak: do not wait to be told which ideas are good.

**Owner, after the first game against the bot:** it is already more than a match for them. What is missing now is variety: one strategy gets dull, and stronger players will need harder opponents.

**Now:** `amalgam-strategy` has the planning bot, a game review and tactics puzzles. The bot picks plans (`src/planner.rs`) and lets `amalgam-ai`'s search, four turns deep, choose the moves. The owner plays it with `:bot plan` (`agent-log/README.md`, "Play the planning bot"). Their games go in `games/`.

**Measured** (2027-01-01, a small sample): `arena planner@4 d4 4 200` went 5 to 1 to the planning bot with 2 games unfinished at 200 turns. Every decided game ended by reaching the goal. A turn takes about a second in a release build.

**First owner game** (`games/2027-01-01-owner.txt`, setup 1, resigned after turn 36): the bot led with Rush on all 36 turns and never completed it. Its gains came from the search: an Amber sacrifice launch that took the Amalgam (turn 15), a Sap (25), Portal strikes (29, 35) and Waves (31, 32). `review` flagged only the owner's turns, but it looks no deeper than the bot does, so that says little about the bot.

**Known weaknesses**, from watching it:

- Nearly every game is run on one idea: Jades and the Amalgam up the board, then the Void swapped onto a Portal and launched at the goal. The other plans rarely lead. Two causes in `planner.rs`: a stalled rush is set aside one lane at a time (`family`), so the bot moves to another lane (turns 12, 22, 29 and 36 of the owner's game); and a rush is worth 1000 against a few hundred for a Wave or Sap, which also count for nothing when more than five turns off, so they seldom outrank it.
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

Add the game to `games/` with a header saying who played which side. Run `review`, then draw the positions around what it flags (`--at`). It judges only pieces and wins, so also look for where the bot's plan stopped making sense. Sort each loss: a tactic it did not see deep enough (tell the AI track), a wrong aim or judgement (fix it here), or a line with no defence (the watch list below). Turn each thing fixed into a puzzle.

The owner proposed carrying on until they can no longer beat the bot. Treat that as the first milestone, not the finish: matches and puzzles still have to show that the bot keeps getting better.

### 2. Variety, measured by a style league

The owner's main ask. First try setting all rush lanes aside together when one stalls, so another attack can lead. Then let the bot be told which plan family to lead with (rush, wave, fire, sap, outposts, march, hunt), play each against the others from varied openings, and choose among the ones that hold up, per game, so games differ. The league also shows which plans are badly written and what looks too strong. Add a puzzle for whatever decides those games.

### 3. Ideas the owner has seen that the bot does not use

- Portals secured on the outer choke points early, then an Amber sap from behind them.
- Rubies stationed to stop a rushed launch into goal.
- The nexus cluster going up with a Pearl to clear what is in its way.
- Amalgam, Jade and Amber chained forward, ending in a launch that gives up a piece to get the Amber in.

Each needs a plan, and a puzzle or a matchup that shows when it pays. The search found the last one by itself on turns 13 to 15 of the owner's first game.

### 4. Give the bot a reason to press

Games that go nowhere teach nothing. Repetition has no rule (an owner question, `next-ai.md`), so the fix here is in what the bot values.

### 5. Challengers

Tune copies of the bot against the current one from many openings, and keep a change only if it also holds up against `d4` and the puzzles. Tuned against a single opponent, weights learn that opponent.

### 6. Opening setups

A different opening each game is the cheapest variety. The five in `openings.txt` were picked for how fast pieces get moving. Rank them, and others, by what happens in matches, and count safety as well as speed.

## For the owner to judge (balance)

Nothing is established yet. To watch:

- Delivering the Void by swapping it onto a forward Portal and launching it is far quicker than walking it (the owner agrees it is strong). Whether it can be reliably stopped is not known.
- Whether moving first helps or hurts. The match above leaned to the second player, on too few games to mean anything.

## Waiting on the owner (do not decide these)

- Which setup players get by default. The standard layout is obsolete for play; a replacement has not been picked.
- Which squares are the outer choke points the owner means.

## Needs from the other tracks

- **GUI, first (the owner asked, 2027-01-01):** let "Vs Computer" play the planning bot, so nothing has to be typed and Undo works as it already does there. `game/computer.rs` asks `driver::choose` for one action at a time; the planning bot is `driver::Strategist::choose_turn`, which takes about a second and returns a whole turn. Keep one `Strategist` per game, play its actions in order, and drop any still waiting if the position changes some other way (it rewinds its own memory). Start from one of the fast setups in `amalgam-strategy/openings.txt`, a different one each game, placed through setup actions as the standard one is now, so copied notation records it.
- **GUI:** keep Undo working across a terminal line that changes the position (`:bot plan`). The owner hit this in the Sandbox and had no visible way back.
- **GUI:** replace the built-in "Standard" opening (the old layout) with the fast setups.
- **AI:** nothing needed. Note that `driver::play_planned_turn` and `:bot plan` live in `amalgam-cli`, which is the AI track's.
