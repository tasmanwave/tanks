# Proposal

## Why

This repository currently contains no game code. The goal is a complete, playable tribute to the Dendy-era *TANKS* (*Battle City*): top-down tank combat with destructible terrain, base defense, power-ups, and enemy waves, playable solo or with friends and bots. Building it in Rust with Bevy gives a single codebase for a local game and a server-authoritative online game, with room to grow the simulation, AI, and content over time.

## What Changes

- Create a greenfield Cargo workspace for a desktop 2D game using **Bevy 0.20** and **Lightyear 0.31**, split into shared simulation, networking, and application crates.
- Implement Battle City-style combat: four-direction tank movement, forward firing, projectile and tank collisions, destructible brick and steel, water/forest/ice terrain, an eagle base, weapon tiers, lives, respawns, scoring, and six classic power-ups.
- Ship a five-stage campaign with data-driven maps, four enemy tank types, escalating waves, co-op scaling, stage transitions, and victory/defeat flows. Local play supports one or two players sharing one screen; enemies are bots.
- Implement host-authoritative online play for two to four players over direct IP, using a host-client topology. Include lobbies, ready/start flow, client-side prediction for the local tank, interpolation for remote tanks, version checks, host kick, and clear handling of disconnects. Online play supports campaign co-op and PvP.
- Implement PvP free-for-all and team modes with respawns, score/time limits, symmetric arenas, periodic power-ups, and optional bot filling with selectable difficulty.
- Implement bots for campaign enemies and PvP slots: grid pathfinding, target selection, obstacle-aware firing, power-up pickup, and Easy/Normal/Hard profiles that obey the same movement and firing rules as human players.
- Add the full game shell: main menu, local setup, host/join screens, lobby, HUD, pause (local only), results, settings with persistent key bindings and player name, and a persistent local campaign high-score table.
- Start with clearly distinguishable placeholder shapes and minimal effects so gameplay can be validated before art production; finish with a polish milestone for pixel-art sprites, animation, and sound effects.
- Include automated tests for simulation rules, match flows, and in-process network sessions, plus a manual LAN playtest checklist.

**Out of scope for this change:** gamepads, split-screen, level editor, central matchmaking/NAT traversal/Steam integration, accounts or cloud persistence, reconnection after disconnect, web/mobile targets, and dedicated-server hosting. Internet play assumes direct address entry and manual port forwarding.

## Capabilities

### New Capabilities
- `tank-combat`: Tank driving, firing, projectile interactions, weapon tiers, damage, lives, respawns, and friendly-fire rules.
- `destructible-arena`: Tile-based arenas, collisions, destructible and special terrain, base/eagle behavior, stage and PvP map loading, and map validation.
- `battle-city-campaign`: Campaign match flow, enemy waves and types, co-op scaling, power-up drops and effects, stage progression, scoring, and victory/defeat conditions.
- `bot-opponents`: Campaign enemy AI and PvP bot players, including pathfinding, combat behavior, difficulty profiles, and bot slot filling.
- `match-modes`: Mode selection and match lifecycle shared by local and online play, including co-op, free-for-all, team battles, roster/team assignment, respawn rules, and PvP win conditions.
- `networked-play`: Hosting and joining over direct IP, lobby and connection handling, authoritative state replication, prediction/interpolation, disconnect/kick behavior, and network validation.
- `game-shell`: Menus, local setup, HUD, pause, results screens, settings, persistent preferences, and local high scores.

### Modified Capabilities

None; this is a new project with no existing specs.

## Impact

- **New code:** Cargo workspace with `tanks_core` (simulation, rules, maps, bots), `tanks_net` (Lightyear protocol and sessions), and `tanks_app` (Bevy application, rendering, UI, input, audio). Cargo workspace metadata, build profiles, README, and CI.
- **Dependencies:** Bevy 0.20.1, Lightyear 0.31, Serde/RON, a seeded RNG, and a small number of supporting crates for configuration persistence and testing. No external physics engine; collision and pathfinding are purpose-built for the tile grid.
- **Assets and content:** Five campaign stages, two symmetric PvP arenas, bot difficulty presets, and placeholder-then-final visuals/audio. Any bundled third-party asset requires license attribution.
- **Runtime surface:** Desktop on Linux, Windows, and macOS; local single-player/two-player; host-client networking over UDP with a documented default port; no server deployment or account system.
- **Quality:** Unit tests for map rules, collision, damage, scoring, power-ups, and bot decisions; headless match tests; in-process network integration tests; manual LAN and simulated-latency validation.
