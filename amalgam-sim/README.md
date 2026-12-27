# amalgam-sim

Headless match runner over `amalgam-engine`: a `Player` trait, deterministic seeded/scripted players, single-match and batch self-play, and `criterion` performance benchmarks. Exists so bulk simulation and search/AI work never has to touch `turn::legal_actions`/`turn::apply_action` directly or re-derive game-loop plumbing of their own.

See the repository-root `AGENTS.md` for authoritative architecture and development instructions, and `AMALGAM_AI_IMPLEMENTATION_PLAN.md` Section 28 for why this crate exists before any AI code does.
