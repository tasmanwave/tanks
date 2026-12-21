# Design

## Context

This is a greenfield repository: there is no Rust code, assets, or existing architecture. The OpenSpec project is initialized with the default `spec-driven` schema and no main specs. See `proposal.md` for motivation and the seven capability specs for behavioral requirements.

Fixed constraints that shape the implementation:

- Desktop game for Linux, Windows, and macOS; no web or mobile target.
- Rust with Bevy **0.20.1** and Lightyear **0.31** (the Lightyear release that targets Bevy 0.20). Bevy 0.20 requires Rust 1.97.1 or newer; the local toolchain is 1.100.1. The workspace uses edition 2024 and commits `Cargo.lock`.
- One executable that can play offline, host a game, or join a game. The host is always a player; there is no dedicated-server mode.
- Online play uses host-client topology over direct-IP UDP. There is no matchmaking, NAT traversal, account system, or mid-match join.
- Gameplay is a single-screen, top-down Battle City-style arena with a 26×26 tile grid and 2×2 tile tanks.

## Goals / Non-Goals

**Goals:**

- One authoritative simulation core shared by offline play, the host, headless tests, and (in a reduced prediction form) clients.
- A walking-skeleton network path early: host + client, replicated tanks, predicted local movement, before content volume grows.
- A maintainable separation between rules/AI, networking, and presentation so bot and simulation logic can be tested without a window or sockets.
- Data-driven stages, PvP arenas, bot tuning, and validated content.
- Incremental delivery in milestones, with every milestone leaving a runnable build and tests.

**Non-Goals:**

- Dedicated headless servers, server browser, matchmaking, NAT punch-through, Steam integration, or reconnect.
- Transport encryption, authenticated identities, or protection from a cheating host. Clients cannot author authoritative state, but the host is trusted.
- Full-world deterministic rollback or lockstep simulation. Only the local player's tank movement is predicted; everything else is replicated/interpolated.
- Physics-engine-based collision. The game uses a purpose-built tile/AABB model.
- Split-screen, gamepads, level editor, localization, or cloud saves.
- Final art/audio in the first implementation pass; placeholders come first, polish is the final milestone.

## Decisions

### 1. Cargo workspace with three crates

```
tanks/
├── Cargo.toml                 # virtual workspace, shared profiles
├── rust-toolchain.toml        # stable, ≥1.97.1
├── crates/
│   ├── tanks_core/            # rules, simulation, maps, bots, match state
│   ├── tanks_net/             # Lightyear protocol, lobby, replication, sessions
│   └── tanks_app/             # binary: Bevy app, UI, rendering, input, audio
├── assets/
│   ├── stages/*.ron
│   ├── arenas/*.ron
│   ├── bots/*.ron
│   ├── fonts/, sprites/, audio/, LICENSES.md
└── tests/                     # workspace-level integration/network tests
```

- **`tanks_core`** depends only on the Bevy subcrates needed for app/ECS/math/time/state/log, plus `serde`, `ron`, `rand_chacha`, and `sha2`. It exposes a `SimPlugin` and contains no rendering, UI, audio, filesystem, or Lightyear code. All simulation systems run in a fixed schedule and can be stepped in headless tests.
- **`tanks_net`** depends on `tanks_core` and Lightyear. It defines the wire protocol, lobby handshake, replication registration, terrain patch messages, and session lifecycle. It has no UI.
- **`tanks_app`** is the only binary. It composes plugins, owns Bevy states and presentation, loads assets, and chooses the session role.

**Why:** The split makes the authority testable and prevents networking concerns from leaking into combat rules. A single crate would be faster to start but would make headless simulation tests and later extraction much harder. Separate client/server binaries were rejected because the chosen host-client topology keeps one binary and avoids an operational deployment.

### 2. Runtime role selection with Lightyear plugins installed at startup

Bevy plugins cannot be added after `App::run`, and the game chooses host/join from a menu. The app therefore installs `lightyear::prelude::client::ClientPlugins` and `lightyear::prelude::server::ServerPlugins` at startup, as Lightyear's lobby example does for apps that may become hosts. Session transitions spawn endpoint entities and use Lightyear's `Start` and `Connect` triggers at runtime; ending a session triggers `Stop`/`Disconnect` and despawns the endpoints.

- Offline play activates no network endpoint; the local simulation runs directly.
- Hosting starts a UDP server endpoint and a local client endpoint connected to it. Lightyear's `HostClient`/`HostServer` markers then identify in-process host mode.
- Joining spawns only a client endpoint to the remote address.

**Why:** It avoids restarting the process to change role and keeps the same gameplay/prediction code paths. Rebuilding the `App` per session was rejected as fragile with Bevy's one-time plugin setup. A separate server binary was rejected because dedicated hosting is out of scope.

### 3. Authority and prediction model

- The authority (offline local game, host, or server side of host-client) runs the full simulation at a fixed **60 Hz**. It owns movement results, projectile hits, damage, lives, power-ups, terrain changes, bot decisions, scoring, spawns, match phases, and all randomness.
- Clients send `TankInput` intentions only through Lightyear's native input pipeline (buffered in `FixedPreUpdate`). The server validates and applies them. Replication runs at **20 Hz**; interpolation delays remote state by roughly one send interval plus a small buffer.
- The local client's tank is predicted by re-running the shared movement/turning code. Remote tanks, projectiles, power-ups, bots, and match entities are interpolated. Reconciliation uses Lightyear's predicted-entity support; a large correction snaps, while small corrections are visually smoothed.
- Firing feedback is predicted: being allowed to fire triggers an immediate muzzle flash, sound, and a cosmetic local projectile. The authoritative projectile is spawned by the host and carries a `ShotId`; when it replicates, the client removes the cosmetic copy. If the host rejects the shot, the cosmetic copy disappears. Damage and hit registration are never predicted.
- Terrain is loaded locally from content on both host and clients, not replicated tile-by-tile. Terrain changes are sent on a reliable ordered channel and applied by both sides.
- In host-client mode, authority systems skip the locally predicted host tank where Lightyear expects the client prediction to apply, mirroring Lightyear's `simple_box` host-client pattern.

**Why:** Movement is the input where latency is most visible; hits are rare and should be authoritative to avoid disputes. Full deterministic rollback of projectiles/bots would add large complexity for little benefit in a casual game. Lightyear provides prediction, interpolation, input buffering, and world replication, so building custom netcode was rejected. Raw `bevy_replicon` was considered, but Lightyear supplies the input/prediction/interpolation layers this game needs.

### 4. Fixed-tick tile simulation with no physics engine

- Arena: 26×26 tiles, 16 px per tile (416×416 px arena). Tanks are 2×2 tiles (32×32 px). Tiles are aligned to a global grid; positions are `Vec2` in arena pixels.
- Tank lanes are aligned to the 2×2 footprint. Cardinal movement is axis-separated and collision-resolved against terrain and other tanks. A perpendicular turn snaps to a clear aligned turn position when one is available, otherwise the tank continues.
- Collision is custom AABB/tile queries. Projectiles are swept segments checked against tiles, tanks, and other projectiles in a deterministic order. No third-party physics engine is used.
- AI pathfinding uses a 13×13 macro-grid of 2×2 cells; a macro-cell is blocked by steel, water, base, or arena bounds, while brick is traversable at extra cost and may be shot when it blocks the bot's path.

Initial tuning (constants in `tanks_core`, adjustable during playtests):

| Value | Initial setting |
| --- | --- |
| Simulation rate | 60 Hz |
| Replication rate | 20 Hz |
| Player/Basic/Power/Armor speed | 64 px/s |
| Fast enemy speed | 96 px/s |
| PvP Speed power-up | +30% for 8 s |
| Standard projectile speed | 256 px/s |
| Faster projectile speed (tiers 2–4, Power enemies) | 384 px/s |
| Weapon cooldowns, tiers 1–4 | 0.60 / 0.50 / 0.40 / 0.35 s |
| Active projectiles, tiers 1–4 | 1 / 1 / 2 / 2 |
| Spawn protection | 2 s, ends on firing |
| Helmet shield | 10 s |
| PvP Shield | 5 s |
| Campaign enemy spawn interval | 3 s |
| Campaign carrier cadence | every 5th spawned enemy |

**Why:** A tile/AABB model is simpler, faster, and easier to test than a physics engine for a grid game, and it avoids nondeterminism and dependency-version churn. Avian2D was rejected as unnecessary for cardinal tank movement and brick destruction.

### 5. Simulation data model and ordering

`tanks_core` uses custom domain components rather than render components:

- `ArenaGrid` resource: dimensions, tile array, validation state, base anchor, spawn lists.
- Entities: `Tank` (+ `TankKind`), `TankOwner { PlayerId, Team }`, `WorldPos`, `Facing`, `WeaponTier`, `HitPoints`, `Shield`, `Lives`, `TankInput`, `Bot`, `Projectile { owner, damage, shot_id }`, `PowerUp { kind }`, `Base`, `SpawnPoint`.
- Singleton match entity: `MatchState { phase, stage, timer, remaining_enemies }`, `TeamScores`, and `RoundRules`.
- Per-player `PlayerStats { score, kills, deaths, eliminated }`.

Fixed-update order:

1. Buffer/generate inputs (client input, bot decisions, local keyboard).
2. Validate and apply movement/turning and tank collisions.
3. Apply firing/cooldowns and spawn projectiles.
4. Integrate and resolve projectile collisions, bullet cancellation, damage, destruction.
5. Apply power-up pickups/effects and base fortification timers.
6. Advance enemy waves and match/phase timers.
7. Emit domain events (`TankDestroyed`, `TileDestroyed`, `PowerUpCollected`, `BaseDestroyed`, `PhaseChanged`) for presentation and networking.

The authority uses one seeded `ChaCha8Rng`; no wall-clock time or unordered iteration affects outcomes. Random choices are limited to power-up spawn type/position and non-gameplay effects. Client-predicted movement never consumes RNG.

**Why:** Explicit ordering keeps headless tests reproducible and makes the server's authority boundaries obvious. Bevy's fixed schedule plus run conditions (`OnAuthority`, `Paused`) provides the timing guarantees.

### 6. Data-driven maps, bots, and content hashing

Maps live in `assets/stages/*.ron` and `assets/arenas/*.ron` and are validated at load. Sketch:

```ron
StageDef(
    id: "stage-01",
    name: "Outskirts",
    tiles: [
        "..........................",
        // 26 strings of 26 characters
        "..........................",
    ],
    player_spawns: [(x: 8, y: 24), (x: 16, y: 24)],
    enemy_spawns: [(x: 0, y: 0), (x: 12, y: 0), (x: 24, y: 0)],
    enemy_roster: ["basic", "basic", "fast", "power", /* 20 total */],
    theme: "forest",
)
```

- Tile symbols: `.` empty, `B` brick, `S` steel, `W` water, `F` forest, `I` ice, `E` base. The base consists of four `E` tiles forming a 2×2 block. Spawn coordinates are the top-left of a 2×2 footprint and are checked for validity.
- A stage ships a 20-entry base roster; extra players add entries by cycling the same roster. Every fifth spawned enemy is a carrier.
- PvP arenas use the same tile symbols plus four spawn coordinates and team spawn grouping; no `E` is allowed.
- Bot profiles live in `assets/bots/*.ron` with reaction ticks, repath interval, fire decision chance, and power-up priority. Difficulty changes behavior parameters only, never tank stats.
- Each stage/arena file's raw bytes are hashed (SHA-256) into a content hash. `StartMatch` carries the map id and hash; clients load the same local file and reject a mismatch with a clear error, preventing desyncs from content differences.
- Shovel snapshots the brick tiles in the 4×4 ring around the base, replaces them with steel for 15 s, then restores the original brick layout, including bricks destroyed before the pickup.
- Tests parse every shipped file and assert the validation rules, so bad content fails CI rather than a match.

**Why:** External content enables the five stages and two arenas without recompiling. Local loading plus reliable patches avoids replicating hundreds of static tiles and makes client prediction collision queries local and cheap. Replicating every terrain entity was considered; it is simpler in one way but adds initial-snapshot load and prediction ambiguity when tiles roll back. The content hash mitigates local-load desync.

### 7. Network protocol and session flow

Lightyear registers the following:

- **Input:** `TankInput { direction: Option<Direction>, fire: bool, shot_seq: u32 }` on the native input channel. `shot_seq` enables cosmetic projectile reconciliation.
- **Replicated components/entities:** player and bot tanks, projectiles, power-ups, match state, per-player stats, shield/effect timers, base state. Player tanks use prediction for their owner and interpolation for everyone else. Bots and projectiles are server-spawned and interpolated.
- **Reliable messages:** `ClientJoin { protocol_version, name }`, `JoinAccepted { player_id }`, `JoinRejected { reason }`, `LobbySnapshot`, `SetReady`, `UpdateConfig`, `Kick`, `StartMatch { config, seed, map_id, content_hash }`, `StageStart`, `TerrainPatch`, `MatchEvent`, `Ping`, `Pong`.
- **Unreliable messages:** cosmetic effects that can be dropped (`Explosion`, `MuzzleFlash`, `PickupEffect`, `HitSpark`). Damage/score/terrain changes never use this channel.

Session flow:

1. Host starts a UDP endpoint on the configured port (default 7777), then starts a local client endpoint to loopback and becomes `HostClient`. The server has a lobby resource with host player id 0.
2. A joining client connects with Lightyear and sends `ClientJoin`. The server checks protocol version, name validity, lobby/phase state, and human capacity (max four). It either accepts with a player id and broadcasts a lobby snapshot, or replies with a rejection reason and disconnects. Handshake/join has a 5 s timeout.
3. Clients toggle ready and the host edits configuration. The host can start only when every connected client is ready. Start sends `StartMatch`, loads the stage/arena, spawns replicated entities, and runs a 3 s countdown.
4. Match phases and transitions are driven by the authority. Results return to a lobby/rematch screen; a host leaving stops the endpoint and clients observe disconnection and return to the menu.
5. Kick sends a `Kick` message, removes the client's player entity, and disconnects the link. Client disconnects remove the tank and continue the match while at least one human remains. No reconnect or mid-match join exists.

Validation on the host:

- Reject input ticks that are missing, duplicated, or too far in the future.
- Clamp movement to the current allowed speed (including Speed power-up) and reject paths through blocking tiles or out of bounds.
- Respect weapon cooldowns, active-projectile limits, tier, and shot sequence.
- Ignore any client-sent damage, score, spawn, or inventory claims; those are derived only from authoritative simulation.
- Sanitize display names to printable characters, trim, and fall back to `Player`; cap incoming message sizes and per-second request rates.

**UDP is unencrypted and unauthenticated beyond Lightyear's link/session state.** This is acceptable for direct-IP play with friends, but the host machine is trusted and the host can cheat. Hosting must document port forwarding. A future version can add Lightyear's netcode feature or a relay service without changing the simulation boundaries.

**Why:** Direct IP and a host player keep the operational surface minimal. Lightyear's world replication and input handling remove hundreds of lines of custom snapshot code. Full ECS/network framework alternatives (Renet, raw UDP, Steam) either lack the same prediction ergonomics or add deployment dependencies out of scope.

### 8. Application states, UI, and input

`AppState` (Bevy `States`): `Boot`, `MainMenu`, `CampaignSetup`, `PvpSetup`, `HostSetup`, `Join`, `Lobby`, `InMatch`, `Results`, `Settings`, `HighScores`.

- `GameSession` resource records role (offline/host/client), mode, match config, local player ids, map id, and seed.
- `MatchPhase` resource: `Lobby`, `Countdown`, `Playing`, `StageTransition`, `Results`; the authority drives it, local pause gates the fixed simulation only.
- Local matches construct an in-process authority without starting Lightyear. Network matches start endpoints and use the replicated path.
- UI uses `bevy_ui`. The layout targets a virtual 1280×720 canvas: the 416×416 arena is integer-scaled and centered, with HUD panels around it. Placeholder rendering uses colored quads (`Sprite::from_color`) with distinct shapes/patterns per terrain and team so gameplay is testable before art. Menu text uses a bundled font in the polish milestone; Bevy's default font is acceptable initially.
- Input uses a custom action map with per-player bindings. Defaults: Player 1 `WASD` + `Space`; Player 2 arrow keys + `Enter`. The last pressed cardinal direction wins when multiple directions are held. Menu navigation supports keyboard and mouse. Local pause is Escape; online Escape opens a leave-only overlay.
- Presentation listens to domain events: tile destroyed -> remove tile visual and spawn debris; tank destroyed -> explosion effect/audio; pickup -> effect/audio; phase change -> HUD/results.
- Pixel-art polish replaces the quads with a 16 px tileset, 32 px tank sprites with track/turret animation, explosions, a pixel font, and CC0 sound effects. Rendering uses nearest-neighbor sampling and integer scaling.

**Why:** A single state machine keeps local and online flows aligned and gives pause/results a clear home. Separating simulation components from render components prevents network replication of sprites and simplifies headless tests.

### 9. Bots as authority-side input producers

- Campaign enemies and PvP bots are ordinary tanks with `Bot` components. Each fixed tick, the bot system writes the same `TankInput` a human would produce; movement, collisions, cooldowns, and damage flow through the standard systems.
- Navigation: A* on the 13×13 macro-grid, with a repath when the target changes macro-cell, a blocker appears, terrain on the route changes, or two seconds pass without progress. Brick on the route is shot when the bot is aligned; water/steel/base are avoided.
- Campaign targeting: choose the base or nearest reachable player by distance and current state; fire only when aligned and the projectile path is clear. PvP targeting: nearest opposing tank; divert to an available power-up when no opponent is within immediate firing range.
- Difficulty profiles adjust decision intervals, reaction delay, shot likelihood, and repath frequency. All profiles share tank stats and cooldowns.
- Bots are spawned only by the authority and are replicated like other tanks. PvP bot slots are assigned at match start to balance teams; campaign enemies never consume human slots.

**Why:** Reusing the input path prevents bots from bypassing collision/cooldown rules and makes them replayable in tests. Separate bot-only movement/damage code was rejected as a source of cheating-like bugs and divergence.

### 10. Persistence and settings

- `directories` supplies the platform config directory. Files: `settings.ron` and `highscores.ron`, each with a schema `version` field.
- Writes go to a temporary file in the same directory and are renamed into place. Reads validate shape/ranges; missing, unreadable, or invalid files fall back to defaults, keep the corrupt file as `.bak`, and show a warning.
- Settings: display name, master/effects volume, display mode, UI scale, and per-player key bindings (P1/P2 movement and fire). Duplicate bindings for one player are rejected before saving.
- High scores: top ten campaign entries with score, stage reached, date, and participants. Captured at campaign end. The campaign stores a stage-start score/lives snapshot so retrying a failed stage restores the spec-defined values.

**Why:** Local files are sufficient and match the offline-first design. A database or cloud service adds no value for one-machine settings and scores. Atomic rename avoids truncated files after a crash.

### 11. Testing and CI

- **Unit tests:** map parsing/validation, lane movement/turning, AABB collision, projectile sweeps, bullet cancellation, tier damage, power-up effects and timers, scoring, spawn selection, bot target/path decisions, name sanitization.
- **Headless simulation tests:** build a `MinimalPlugins` app with `SimPlugin`, step fixed ticks, and assert campaign/PvP outcomes (stage clear, base defeat, score limits, respawn timing, power-up behavior).
- **Network integration tests:** use Lightyear's crossbeam/in-process link where available (fallback: UDP loopback on ephemeral ports with bounded polling) to test join/reject, readiness gating, countdown, replication convergence, terrain patches, kick/disconnect, and prediction reconciliation. Avoid real internet or fixed ports in CI.
- **Content tests:** validate all five stages and two arenas, roster sizes, spawn counts, reachability, and the content hashes.
- **Manual QA:** two local players; every stage; all power-ups; bot difficulties; local PvP with bots; LAN host/client; 100 ms simulated latency; host migration-free disconnect behavior; kick; setting persistence; corrupt preference files; 1280×720 and 1920×1080 windows.
- **CI:** `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, and `openspec validate --strict`. Linux is the primary CI target; Windows/macOS checks and release builds follow once the core is stable.

Developer conveniences (not user-facing requirements): `--host [port]`, `--connect <addr:port>`, `--local`, `--seed`, and `--simulate-latency <ms>` startup flags, plus a debug overlay for tick, RTT, and entity counts.

### 12. Milestones and rollback

Implementation is ordered to de-risk networking and keep builds runnable:

1. Workspace, app shell, states, CI, placeholder rendering.
2. Arena grid, map loader/validation, movement, collision, local tank rendering.
3. Combat, lives/respawn, campaign waves/power-ups, HUD basics.
4. Bots and local campaign/PvP playable.
5. Network walking skeleton (host/client, join, replicate tanks, prediction).
6. Full online lobby, campaign co-op, PvP, disconnect/kick, validation.
7. Settings, persistence, high scores, results/pause polish.
8. Art/audio polish and release hardening.

There is no data migration: the project is greenfield. Each milestone is a revertible set of commits; map/settings schemas carry version fields for later changes. A milestone is not considered complete unless its demo runs locally and its tests pass.

## Risks / Trade-offs

- **[Lightyear 0.31 API churn / host-client edge cases]** → Pin Bevy 0.20.1 and Lightyear 0.31 exactly, isolate all Lightyear calls in `tanks_net`, build the network walking skeleton before content, and mirror the `simple_box` host-client patterns. Keep a manual two-process LAN test.
- **[Prediction divergence or perceived projectile delay]** → Predict only movement plus cosmetic firing; keep damage authoritative; reconcile via Lightyear; test at 100 ms RTT. If playtests show projectile lag is unacceptable, extend cosmetic prediction without changing the authority model.
- **[Local map loading drifts from the host]** → Include a SHA-256 content hash in `StartMatch`, validate map dimensions/tiles on both sides, and reject mismatched content. No mid-match join limits the window for divergence.
- **[Custom collision/pathfinding bugs]** → Use deterministic headless tests for lane turns, corners, spawn blocking, and A* around water/steel; stage validation runs in CI.
- **[Host cheating and unencrypted traffic]** → State clearly that the host is trusted and direct-IP play is for friends; validate client input and never accept client-authored state. Add netcode/relay only as a later change.
- **[Large scope]** → Deliver in the milestone order above; art/audio polish is isolated; do not start networking-dependent polish before the walking skeleton works.
- **[Cross-platform f32 prediction differences]** → Server reconciliation is the source of truth; avoid RNG in predicted systems; test Linux/Windows builds before release.
- **[Asset licensing]** → Track every bundled font/sprite/sound in `assets/LICENSES.md`; prefer CC0 assets; placeholders have no external dependencies.
- **[Network tests are slow/flaky]** → Prefer in-process crossbeam links; use ephemeral ports and bounded polling; keep real-network checks manual.

## Migration Plan

Greenfield: no production data, APIs, or users to migrate. Initialize git and the Cargo workspace first, then land milestones as small commits. Rollback is a revert of the affected milestone; content/schema versions are stored in map and settings files so later format changes can be migrated explicitly. The first release is a local/desktop build; no server deployment or database migration is required.

## Open Questions

- Final pixel-art style, font, and sound-effect set (polish milestone; does not change the architecture).
- Exact bot tuning values and replication send rate beyond the initial table (playtest and data-driven; specs define behavior, not numbers).
- Whether a future release adds Lightyear netcode or a relay for untrusted internet play (explicitly out of scope now).
