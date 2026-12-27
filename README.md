### Introduction:

First and foremost, the goal is the ***board game***, not the software.

I designed this board game in 2014, back when I was still in high school. It started off as a redesign of "Pi Sho" (from the show Avatar: The Last Airbender), but in order to avoid any copyright issues I changed the name and pieces. Then, on and off over the years, I have done so many reworks of the game rules that it is practically an entirely different game than it was back in 2014.

At this point, this is just a "pet project" of mine. I have done numerous stints of telling myself I am going to "finish it" before abandoning it again.

Is the game actually any fun? Who knows, but I hope so. I have admittedly had limited play-tests, especially with people who have actually played multiple times (IE, become experienced enough to actually play the game effectively). Thankfully, I have had enough to make a handful of fine-tuning adjustments over the iterations which have helped balance gameplay. It is still very possible, if not likely, that if the game ever got enough traction to be played routinely by many people, additional adjustments to the rules would need to be made to correct overpowered or broken strategies that I have yet to discover.

### About the Repository:

As of writing this, this entire repository (other than this README.md) is AI-generated. My primary goal is not to have flawless and distributable software (although it would be nice, of course), but the software is simply a means to an end. I want to play the game, and I want others to as well.

I have tried (and occasionally keep reattempting) to find people to teach/play with in person, but I simply struggle to do so. Therefore, I have been making attempt after attempt to try and create a digital version. This repo is simply the latest attempt. I tried first, before AI really became a thing, and failed miserably, only to keep reattempting with increased success - admittedly only because AI has become better at agentic coding.

I don't expect this repository's code to be anywhere near perfect, and I am sure it will be riddled with errors, because I simply don't have enough coding knowledge to do it myself. My goal is that hopefully this time around I can at least keep the code clean and modular enough for the AI to finish the task of creating a usable piece of software. I don't pay for any AI models, and everything is done over the browser with the free versions, so it is definitely slow going and difficult to get this software actually finished - but hopefully we'll get there.

### Goals & Priorities for this Repository:

As I already mentioned, the goal is ultimately about the board game, and this software is a means to an end. Below is a list of my priorities for this software, in a loose order of priority (primarily in respect to what I assume will get finished first, rather than what I think is the most important):

1. **Single Player Hotseat**: This is simply the easiest thing to implement, and at the time of writing this, it is already implemented and working. This functionality helps me more easily test out rules, take screenshots to share the game with others, etc. Also, it is ultimately just the foundation of the software to make sure everything works for the next priorities.

2. **Single Player vs Bot**: This is one of my primary goals, because even if this game is never played by anyone but me, at least I can theoretically have a computer to play against. I can also test out strategies, and see what is or is not broken, if I am able to get a decent AI bot player developed. As of writing, this is the stage I am currently working to get implemented. It is a multistage process, and is difficult because I have no clue what I am doing and am hoping the AI agents are able to implement it effectively. I am trying to do this in small chunks and modularly, in the hopes that the AI agents are able to finish this successfully. I am also trying to create a "Workshop" area where you can troubleshoot and analyze AI simulations and such, in order to help this implementation go more smoothly, as well as visualize and make corrections as needed to heuristics. I am sceptical if I'll ever get AI agents (especially on free tiers) to accurately implement this without derailing, but we shall see.

3. **Online Multiplayer:** Self explanatory. But, as long as I am able to find people willing to play, having an online platform for people to queue up and play with others makes the game far more accessible.

4. **Inspire Others to Recreate the Project:** As I have said multiple times, this repository is a means to an end - a way for me to play the game, and share it with others. If I am successful in getting others interested in the game as well, then hopefully someone with more experience, skills, or money can recreate this project more effectively.

5. **Inspire others to create their own "House Rules"**: If the game actually does get enough traction to gain players, I would love for the community to actively collaborate to create their own versions of the rules. As mentioned, with limited playtesting, it is possible that my current ruleset is still not optimized or fair - or maybe it just simply isn't fun. I would love for others to create their own rule variations, and for the software to allow for players to load in their own rulesets/variations in "custom games" or something similar. If nothing else, it would be nice to get community input on ways to update the "traditional" or "core" (aka the current) rules. In short: it would be nice if players were engaged in organically iterating on the rules to improve the game.

### Licensing - OPEN SOURCE/COPY LEFT:

Officially, I am listing the repository under Affero General Public License v3 or later (**[AGPL-3.0-or-later](LICENSE)**) and the boardgame itself under Attribution-ShareAlike 4.0 International (**[CC BY-SA](LICENSE-CC-BY-SA-4.0)**).

I realize that things are probably a bit messy around the fact that this is AI-generated code, and that the licensing will probably default to whatever the legal entities decide AI code falls under. Also, when it comes to board games, I don't think you can actually license board game mechanics—only things like the name and graphics. Obviously, my board game is pretty much purely mechanics, so ... yeah.
But at the heart of it, I simply ask that if you are iterating on the board game, please *follow the spirit of copyleft licenses, in the name of paying it forward and for the betterment of the Commons.* Of course, selfishly, I would like credit for the designing of my board game - simply because I have put so much time and effort in designing it. But more so than my selfish reasons, I truly believe in the idea of the Commons, open source copyleft licensing, and the sharing of resources in a way that betters the majority rather than the select few. In short: I am not making this board game as a means to make money, and I hope it never becomes that. I want the game to be open, free, and accessible to anyone who is interested in playing it.

If you want to make the game better, please do! I don't know what I am doing, so if you do, please feel free to take the reigns. My only goal is to get my board game played. If you do any Neural Network/Machine Learning stuff, I would absolutely love to train a bot to play the game! Reach out if you have any questions, and please let me know if you iterate, as I would be super excited to follow progress and try it out :D

### ROBOTS:

See [`AGENTS.md`](AGENTS.md).
