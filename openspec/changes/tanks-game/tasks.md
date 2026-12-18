# Tasks

## 1. Workspace and application foundation

- [x] 1.1 Initialize git, the virtual Cargo workspace, `rust-toolchain.toml` (stable ≥1.97.1), edition 2024, and the `tanks_core`, `tanks_net`, and `tanks_app` crates; verify `cargo check --workspace` succeeds and `target/` is ignored.
- [x] 1.2 Pin Bevy 0.20.1 and Lightyear 0.31, add Serde/RON, seeded RNG, hashing, and config-directory dependencies, and configure dev/release profiles for fast iterative builds; verify `cargo tree -p tanks_app` shows the pinned versions and `cargo check --workspace` passes.
- [x] 1.3 Boot a Bevy window from `tanks_app` with a placeholder camera, background color, and FPS/tick diagnostic overlay; verify by running the binary and resizing/closing the window.
- [x] 1.4 Add the `AppState` skeleton (`Boot`, `MainMenu`, setup screens, `Lobby`, `InMatch`, `Results`, `Settings`, `HighScores`) with temporary debug transitions; verify navigating each state with keyboard shortcuts in a running build.
- [x] 1.5 Add CI for `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, and `openspec validate --strict`; verify every command passes locally and the workflow file matches those commands.
- [x] 1.6 Write the root `README.md` with build/run commands and the crate/role overview; verify a clean checkout can follow it to launch the window, and link the design/spec directories.

## 2. Arena, content, movement, and local input

- [x] 2.1 Implement `tanks_core` arena types, tile enum, `StageDef`/`ArenaDef` RON schema, spawn/base metadata, and a parser that loads content bytes; verify unit tests parse a valid sample and reject malformed RON.
- [x] 2.2 Implement map validation for dimensions, tile symbols, base shape/count, spawn counts and clearance, and tank-passable reachability (brick destructible; steel/water/base blocking); verify tests cover each `destructible-arena` validation scenario.
- [x] 2.3 Author five campaign stage RON files and two symmetric PvP arena RON files, including rosters, player/enemy/PvP spawns, and themes; verify a content test validates every shipped map and computes a stable content hash.
- [x] 2.4 Implement the fixed 60 Hz `SimPlugin`, domain components (`Tank`, `TankOwner`, `WorldPos`, `Facing`, `TankInput`, etc.), match tick resource, and ordered authority/prediction system sets; verify a headless app advances exactly one tick per fixed step.
- [x] 2.5 Implement cardinal lane-constrained movement, turning/snapping, terrain and tank collision, arena bounds, and ice traction/sliding; verify unit/headless tests cover clear movement, blocked movement, valid/invalid turns, tank blocking, and ice deceleration.
- [x] 2.6 Render the arena, terrain, base, and tanks with placeholder shapes from the simulation state, using a fixed camera and integer-scaled letterboxing; verify visually that movement and terrain match the grid and remain centered at 1280×720.
- [x] 2.7 Implement the action-mapped keyboard input layer for two local players with default P1/P2 controls, last-pressed direction resolution, fire hold, and a headless input source for tests; verify unit tests for each binding and a manual two-keyboard check.
- [x] 2.8 Document the map RON format, tile legend, spawn/base rules, and validation command in `docs/content-authoring.md`; verify the documented example passes the map validator. Document controls in `docs/controls.md` and verify the defaults match the implementation.

## 3. Combat, damage, and lives

- [x] 3.1 Implement projectile spawning, facing-aligned travel, weapon cooldown, active-projectile limits, and swept collision against terrain/tanks/arena bounds; verify tests for fire cadence, two-projectile tier limit, self-hit immunity, and wall stops.
- [x] 3.2 Implement damage and destruction for 1-HP player tanks and 4-HP Armor enemies, shield/spawn protection, destruction cleanup, and shooter kill attribution; verify headless tests for each `tank-combat` damage scenario.
- [x] 3.3 Implement opposing-projectile cancellation, friendly-fire configuration, teammate filtering, and base vulnerability regardless of friendly fire; verify tests cover cancellation, friendly fire on/off, and base hits.
- [x] 3.4 Implement campaign lives, two-second respawn delay with spawn protection, elimination, and spectator state; verify headless tests for losing lives, blocked respawns, final-life elimination, and co-op continuation.
- [x] 3.5 Implement weapon-tier state, faster/two-projectile behavior, tier-4 steel destruction, tier reset on death, and the tier upgrade API used by power-ups; verify tests for tiers 1–4 and reset behavior.
- [x] 3.6 Add placeholder combat feedback: muzzle flash, hit spark, tank destruction burst, and spawn-shield flashing, driven by domain events rather than network messages; verify manually that each event is visible and no rendering state leaks into `tanks_core`.
- [x] 3.7 Add a debug overlay showing tick, phase, entity counts, and tank state; verify it toggles in a debug build and does not appear in a release build.

## 4. Campaign match framework and power-ups

- [x] 4.1 Implement shared match configuration, roster/slot state, phase machine (`Lobby`/`Countdown`/`Playing`/`StageTransition`/`Results`), three-second countdown, reset/restart, and authority-controlled transitions; verify unit/headless tests for phase ordering and countdown gating.
- [x] 4.2 Implement campaign enemy rosters, wave spawning every three seconds, active limits, spawn-point occupancy, player-count scaling, roster exhaustion, and every-fifth carrier marking; verify headless tests for the `battle-city-campaign` wave scenarios.
- [x] 4.3 Implement the four enemy archetypes (Basic, Fast, Power, Armor) with their speeds, HP, projectile properties, point values, and score events; verify tests for stats, score awards, and armor survival through three hits.
- [x] 4.4 Implement power-up drops, one-at-a-time limit, valid-tile selection, pickup, persistence, and the six effects (Star, Helmet, Grenade, Shovel, Tank, Clock), including timers, caps, warnings, and base-wall restoration; verify tests for every effect and edge case in the campaign spec.
- [x] 4.5 Implement campaign stage-clear detection, three-second transition, life recovery, eliminated-player return, campaign score carry-over, and stage-5 victory; verify headless tests for clear, recovery, return, and victory scenarios.
- [x] 4.6 Implement defeat by base or all-players-eliminated, shared scoring with enemy values and stage bonus, the stage-start score/lives snapshot for retry, and campaign result data; verify headless tests for defeat conditions, scoring, and retry restoration.
- [x] 4.7 Play through all five stages with a debug stage-select/skip helper and tune enemy rosters, spawn pressure, base layouts, and power-up timing so each stage is completable and distinct; verify a manual completion of each shipped stage and record the tuning values in `docs/content-authoring.md`.

## 5. Bots

- [x] 5.1 Implement the 13×13 macro-grid A* pathfinder with 2×2 clearance, brick cost handling, dynamic repath on target/terrain change, and stuck recovery; verify unit tests for water/steel avoidance, opened routes, blocked paths, and the two-second recovery rule.
- [x] 5.2 Implement campaign enemy targeting (base or nearest reachable player), advancing, obstacle shooting, aligned firing, collision/cooldown use, ignoring power-ups, and no enemy-friendly fire; verify headless tests cover each `bot-opponents` campaign scenario.
- [x] 5.3 Implement PvP bot nearest-opponent targeting, power-up pursuit when safe, return to combat, and respawn participation; verify headless bot-match tests for target choice, pickup detour, and respawn.
- [x] 5.4 Implement Easy/Normal/Hard bot profile loading, reaction/repath/shot-chance behavior, and difficulty selection; verify tests that higher difficulty reacts/shoots more while tank stats and cooldowns remain identical.
- [x] 5.5 Implement PvP bot slot filling (zero to three), team assignment/balance, and bot score/death participation; verify tests for solo-with-bots, 3-human 1-bot balance, and campaign enemies not consuming player slots.
- [x] 5.6 Implement bot spawn/lifecycle through map spawn points, occupancy waiting, spawn protection, campaign non-respawn, and match-end cleanup; verify headless tests and a manual local match with bots on each difficulty.
- [x] 5.7 Document the bot profile schema, tuning fields, and how campaign/PvP select difficulty in `docs/content-authoring.md`; verify the documented profile parses and a test proves a stat change is rejected/ignored by the profile loader.

## 6. PvP modes and local multiplayer

- [x] 6.1 Implement mode availability, PvP configuration validation, player/bot slot allocation, fixed team assignment, and human-before-bot ordering; verify unit tests for every valid/invalid configuration and team-balance rule.
- [x] 6.2 Implement free-for-all scoring, score/time win conditions, draws, kill/death tracking, and bot scoring; verify headless matches for score-limit, time-limit, tie, and bot-kill scenarios.
- [x] 6.3 Implement team battle scoring, friendly fire default, team totals, time/score endings, and draws; verify headless tests for team kills, friendly-fire damage, team time limit, and team draw.
- [x] 6.4 Implement PvP respawn (three seconds, team/neutral spawns, spawn protection, occupied-spawn waiting) and PvP power-ups (Star/Shield/Speed, 15-second spawn cadence, one-at-a-time, 20-second expiry); verify tests for each respawn and power-up scenario.
- [x] 6.5 Validate the two PvP arenas for team spawn grouping, symmetry, no base tiles, and reachability; verify the content test and a headless four-slot match on each arena.
- [x] 6.6 Implement local two-player spawning and shared-camera play, local simulation as authority, and pause gating of both players' simulation/timers; verify a manual local two-player FFA/campaign session and a headless pause test.
- [x] 6.7 Run local PvP with bots on all difficulties and refine respawn/power-up pacing; verify a manual match to a score/time conclusion on both arenas and document final tuning in `docs/content-authoring.md`.
- [x] 6.8 Update `README.md` with local mode descriptions, player counts, and two-player controls; verify the instructions match the running build.

## 7. Game shell: menus, HUD, pause, and results

- [x] 7.1 Implement the main menu, keyboard/mouse navigation, back behavior, quit confirmation, and the High Scores/Settings entry points; verify all menu actions in a running build and Escape navigation from each submenu.
- [x] 7.2 Implement Campaign and Local PvP setup screens with stage/arena, player count, bots, difficulty, limits, and friendly-fire controls plus invalid-value feedback; verify each setting reaches the match config and invalid values are blocked.
- [x] 7.3 Implement the Host Game and Join Game setup screens (mode/config and address/port forms) with the network action deferred to the network milestone; verify navigation, validation messages, and retained values.
- [x] 7.4 Implement the full in-match HUD: mode/map, campaign enemies or PvP time/score, player lives/kills/deaths, tier, shields/effects, base status, team scores, and placeholder RTT; verify the HUD against campaign/PvP states and a headless HUD-state test.
- [x] 7.5 Implement the local pause menu with freeze, resume, restart confirmation, settings entry, and quit-to-menu; verify the simulation and timers stop and no duplicate/queued inputs apply on resume.
- [x] 7.6 Implement campaign and PvP results screens with outcome, statistics, retry/rematch, and main-menu actions; verify each action transitions to the correct state and preserves the prior configuration where specified.
- [x] 7.7 Verify HUD and menu readability at 1280×720 and 1920×1080, including UI scaling and non-color-only team identification; record the check in the QA checklist.
- [x] 7.8 Update `docs/controls.md` and the README with menu navigation, HUD legend, pause limitations, and results actions; verify documented behavior against the build.

## 8. Network walking skeleton

- [x] 8.1 Define the Lightyear protocol registration, protocol version, `TankInput`/`ShotId`, replicated components, reliable/unreliable channels, and lobby/match message types; verify serialization round-trip tests and a protocol-version test.
- [x] 8.2 Install client/server Lightyear plugins at startup and implement runtime endpoint start/stop for host, join, and return-to-menu; verify two processes can start a host endpoint and connect a client, with connection state shown in the debug overlay.
- [x] 8.3 Implement the minimal join handshake and server-side player entity spawning, and replicate tanks/projectiles/power-ups/match state to connected clients; verify a headless/in-process session and a manual two-process session show the same match entities.
- [x] 8.4 Wire client input to Lightyear, run shared movement prediction/reconciliation, and configure interpolation for remote tanks; verify at `--simulate-latency 100` that local movement is immediate, remote movement is smooth, and positions converge.
- [x] 8.5 Implement `shot_seq` cosmetic projectiles and reconcile them with authoritative replicated projectiles, including rejection cleanup; verify a manual latency test shows immediate fire feedback and no duplicate projectiles.
- [x] 8.6 Build the network test harness using Lightyear's crossbeam/in-process link (or bounded UDP loopback fallback) with helper apps that can host, join, tick, and assert convergence; verify CI runs a connect-and-replicate test without fixed ports.
- [x] 8.7 Document development networking: running two instances, `--host`/`--connect`, ports, latency simulation, and the no-encryption/host-trusted limitation in `docs/networking.md`; verify the documented commands launch a working session.

## 9. Online sessions, lobby, and authority

- [x] 9.1 Implement the full join handshake: protocol/version check, name sanitization/fallback, capacity, five-second timeout, in-progress rejection, acceptance/rejection messages, and roster creation; verify integration tests for each acceptance/rejection path.
- [x] 9.2 Implement lobby snapshots, ready toggles, host configuration updates, start-only-when-ready, team/roster display data, and pre-match chat-free state sync; verify tests for readiness gating, config broadcasts, and late joins.
- [x] 9.3 Implement the network lobby UI for host and client with roster, ready state, teams, mode/settings, address/port, start, and kick controls; verify two processes show synchronized updates and host-only controls.
- [x] 9.4 Implement `StartMatch` with map id/content hash, seed, mode config, map loading, countdown, phase replication, and stage transitions; verify matching-content clients load the same map and mismatched content is rejected with a clear message.
- [x] 9.5 Implement reliable terrain patches (including shovel changes), replicated power-ups/scores/effects, and match results synchronization; verify clients observe brick destruction, fortification/restoration, power-up pickup, score changes, and results identically.
- [x] 9.6 Complete online campaign co-op and online PvP flows with bots, host authority, respawn, scoring, and end-of-match behavior; verify headless network tests and a manual LAN session for both modes.
- [x] 9.7 Implement and test host validation: input tick sanity, speed/lane enforcement, cooldown/active-projectile limits, forged damage/score rejection, message size/rate limits, and host-only randomness; verify malicious/edge-case test inputs cannot change authoritative state.
- [x] 9.8 Implement client disconnect, kick, host departure, no-reconnect/mid-match-join rejection, session cleanup, and client return-to-menu messages; verify integration tests and a manual two-process disconnect/kick run.
- [x] 9.9 Add connection status and RTT to the HUD from Lightyear link stats or a ping/pong fallback, and finish `docs/networking.md` with port forwarding, host-trust, firewall, and troubleshooting sections; verify the HUD values change under simulated latency and the documented troubleshooting steps accurately describe tested failures.

## 10. Settings, persistence, high scores, and audio

- [x] 10.1 Implement the settings model with defaults, range/name validation, display/window/UI-scale options, per-player key bindings, duplicate-binding rejection, and reset-to-defaults; verify unit tests for every validation and reset rule.
- [x] 10.2 Implement versioned atomic settings and high-score file persistence with missing/corrupt-file fallback, `.bak` preservation, and warning reporting; verify tests in a temporary directory for save/load, crash-style truncation, and invalid content.
- [x] 10.3 Implement the Settings UI with immediate application, rebinding flow, conflict explanations, and reset; verify manual changes affect gameplay/display immediately and survive a relaunch.
- [x] 10.4 Implement campaign high-score recording at match end, top-ten sorting/display, participant/stage/date fields, and confirmed clearing; verify unit tests for qualification/sorting/reset and a manual campaign entry.
- [x] 10.5 Implement audio event mapping for firing, explosions, pickups, base destruction, stage start, and UI actions with master/effects volume controls; verify sounds trigger from the documented events, volume zero mutes correctly, and missing audio files do not crash the game.
- [x] 10.6 Update the player documentation with settings, rebinding, persistence locations, high scores, and audio behavior; verify every documented path/action matches the implementation.

## 11. Presentation polish and release hardening

- [x] 11.1 Replace placeholder terrain/tank/projectile/power-up shapes with the pixel-art tileset, tank sprites with track/turret animation, and explosion/pickup animation; verify all entities remain visually distinct in campaign and PvP at both supported window sizes.
- [x] 11.2 Add the pixel font, UI theme, team icons/labels, and a colorblind-safe palette; verify the HUD remains readable without relying on color alone and that UI layout still passes the 1280×720 check.
- [x] 11.3 Finalize sound effects, add any background music, and record every asset's source/license in `assets/LICENSES.md`; verify the license file covers every bundled asset and no unlicensed file is shipped.
- [x] 11.4 Profile a representative four-player PvP and a late campaign stage, fix frame-time spikes, and verify stable 60 FPS on the target machine with `cargo clippy --workspace --all-targets -- -D warnings` clean.
- [x] 11.5 Add cross-platform build checks (Linux primary; Windows/macOS check or CI matrix) and document platform prerequisites; verify each supported target compiles and a release build launches on Linux.
- [x] 11.6 Execute the integration QA matrix: local 1P/2P campaign, all five stages, all six power-ups, local PvP with bots, LAN campaign/PvP, 100 ms simulated latency, kick, client disconnect, host departure, corrupt settings, and both window sizes; record pass/fail evidence in `docs/qa-checklist.md`.
- [x] 11.7 Finalize `README.md` with install/build, controls, hosting/joining, port forwarding, known limitations (no reconnect, no encryption, host trusted), and troubleshooting; verify a fresh checkout follows the instructions to host and join a match.
- [x] 11.8 Run the full quality gate — `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, content validation, and `openspec validate --strict` — and fix every failure before declaring the change complete.

## Workflow follow-up

- After implementation and review, archive the `tanks-game` change with the project's archive workflow.
- Verify the archived change produces the intended main specs and no delta files remain active.
