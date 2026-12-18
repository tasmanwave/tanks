# Content authoring

Maps are runtime data under `assets/`. The simulation parses and validates them before a match starts. Invalid maps never start a match.

## Campaign stages

File: `assets/stages/<id>.ron`

```ron
StageDef(
    version: 1,
    id: "stage-01",
    name: "Outskirts",
    tiles: [
        "..........................",
        // exactly 26 rows, each exactly 26 characters
    ],
    player_spawns: [(x: 8, y: 22), (x: 16, y: 22)],
    enemy_spawns: [(x: 0, y: 0), (x: 12, y: 0), (x: 24, y: 0)],
    enemy_roster: [
        "basic", "basic", "fast", "power", "basic",
        // exactly 20 entries
    ],
    theme: "fields",
)
```

Rules:

- `version` must be `1`.
- Exactly 26 rows of 26 characters.
- Tile symbols: `.` empty, `B` brick, `S` steel, `W` water, `F` forest, `I` ice, `E` base.
- A campaign stage has exactly one 2×2 eagle base made of four `E` tiles.
- `player_spawns`: exactly two, top-left corner of a 2×2 footprint, even coordinates.
- `enemy_spawns`: exactly three, same footprint/alignment rules.
- Spawns must be inside the arena and on passable terrain (not brick, steel, water, or base).
- `enemy_roster`: exactly 20 entries. Extra players add five entries by cycling this roster.
- At least one 2×2-tank route must connect each player spawn to a cell adjacent to the base. Brick counts as destructible/passable for this check; steel, water, and base do not.
- The solid outer boundary is enforced by the simulation; out-of-bounds is always blocked.
- A base brick ring is optional; if present around the base, Shovel fortification converts those bricks to steel and restores them later.

## PvP arenas

File: `assets/arenas/<id>.ron`

```ron
ArenaDef(
    version: 1,
    id: "arena-01",
    name: "Crossroads",
    tiles: [ /* 26 rows of 26 characters */ ],
    spawns: [
        (x: 0, y: 0),
        (x: 24, y: 0),
        (x: 0, y: 24),
        (x: 24, y: 24),
    ],
    theme: "arena",
)
```

Rules:

- Exactly four spawns. The first two are team 0's spawns and the last two are team 1's; free-for-all uses all four.
- No `E` base tiles.
- All spawns must be mutually reachable by a 2×2 tank, treating brick as destructible.
- Otherwise the same dimension, symbol, and 2×2 alignment rules apply.

## Bot profiles

File: `assets/bots/<difficulty>.ron`

```ron
BotProfile(
    version: 1,
    id: "normal",
    reaction_ticks: 20,
    repath_ticks: 30,
    shot_chance_percent: 60,
    powerup_seek_percent: 60,
)
```

- `reaction_ticks` and `repath_ticks` are simulation ticks (60 per second). Higher difficulty uses lower values.
- Percentages are `0..=100` and affect decisions only.
- Profiles intentionally have no speed, health, damage, or projectile-speed fields; adding one makes the profile fail to parse.
- The shipped values are:

| Difficulty | Reaction ticks | Fire-delay | Repath ticks | Shot chance | Power-up seek |
| --- | ---: | ---: | ---: | ---: | ---: |
| Easy | 36 (0.60 s) | 0.30 s | 60 | 35% | 30% |
| Normal | 20 (0.33 s) | 0.17 s | 30 | 60% | 60% |
| Hard | 8 (0.13 s) | 0.07 s | 15 | 85% | 90% |

Campaign enemies and PvP bots share the selected difficulty. Tank stats and weapon cooldowns never change with difficulty. A bot must hold a firing solution for its fire-delay before pulling the trigger; higher difficulty both reacts sooner and fires sooner.

## Current tuning

- Simulation: 60 Hz.
- Player/Basic/Power/Armor speed: 64 px/s; Fast: 96 px/s.
- Standard bullet: 256 px/s; upgraded/Power bullet: 384 px/s.
- Player weapon cooldowns: 0.60 / 0.50 / 0.40 / 0.35 s for tiers 1–4.
- Active projectiles: 1 / 1 / 2 / 2 for tiers 1–4.
- Campaign enemy spawn interval: 3 s; every fifth spawned enemy is a carrier.
- Campaign roster: 20 + 5 per extra human; active cap 4 + one per extra human, maximum 6.
- Spawn protection: 2 s; firing ends it early for every tank.
- Campaign stage clear bonus: 1,000 × stage number.
- Shovel duration: 15 s, with a visible warning during the final 3 s; PvP power-up spawn cadence: 15 s; uncollected PvP power-ups expire after 20 s.
- PvP respawn delay: 3 s; campaign respawn delay: 2 s; spawn protection: 2 s (ends early when firing).
- Team Battle friendly fire defaults off; team points are awarded only for opposing-team kills.
- PvP arenas must be 180-degree rotationally symmetric, contain no base tiles, keep team spawns grouped (first two vs last two), and make every spawn reachable from every other spawn.

## Shipped campaign tuning

The five stages use a deliberately gentle ramp so every shipped stage is clearable solo with three lives. The QA guard coordinates are runtime macro cells (the map is vertically flipped at load); they are used by the autoplay soak and the `--guard-list` test shortcut, not by human players.

| Stage | Theme | Roster | QA guard | Solo soak clear |
| --- | --- | --- | --- | --- |
| 1 | Outskirts | 20 Basic | `(3,5)` | cleared, 67 s, 3 lives |
| 2 | River Crossing | 16 Basic + 4 Fast | `(5,2)` | cleared, 67 s, 3 lives |
| 3 | Forest Trail | 18 Basic + 1 Fast + 1 Power | `(6,2)` | cleared, 70 s, 4 lives |
| 4 | Steelworks | 18 Basic + 2 Fast | `(6,3)` | cleared, 69 s, 3 lives |
| 5 | Last Stand | 18 Basic + 1 Fast + 1 Armor | `(10,2)` | cleared, 81 s, 1 life |

Stage-clear bonuses remain 1,000 × stage number. The first full normal-rules verification run used seed 0 on Easy, no debug stage skip, and finished with **VICTORY**, 5/5 stages, 100 enemies, 26,300 points, 6 deaths, and 352.8 s of play. The later stages add the Fast, Power, and Armor archetypes and use the authored terrain features; the QA guard list is `3,5;5,2;6,2;6,3;10,2`.

Base-layout tuning added brick shoulders/funnels near the bottom of stages 2–5 (authored rows 12–15 for stage 2 and rows 20–21 for stages 3–5). They narrow the approach lanes without blocking player spawns, enemy spawns, or the 2×2 spawn-to-base reachability check.

## Validation

```bash
cargo test -p tanks_core shipped_content_is_valid
```

The test parses all shipped stages/arenas, checks counts, dimensions, base shape, spawn clearance, reachability, roster constraints, and computes a SHA-256 content hash for each file.

## Campaign soak and tuning

`crates/tanks_core/examples/campaign_soak.rs` runs the real fixed-tick simulation headlessly with a defender autoplay controller:

```bash
# Every stage, three seeds per stage
cargo run -p tanks_core --example campaign_soak -- --seeds 3

# One stage, five seeds, hard bots, ten lives for a stress test
cargo run -p tanks_core --example campaign_soak -- --stage 4 --seeds 5 --difficulty hard --lives 10

# Try a specific defensive macro cell (x,y)
cargo run -p tanks_core --example campaign_soak -- --stage 4 --seeds 1 --guard 6,10
```

Each row reports stage, seed, clear/defeat/timeout, simulated seconds, score, remaining lives, kills, and the termination reason. The harness injects `TankInput` directly, so it exercises the same movement, firing, wave, power-up, and stage-transition code as the game without rendering. The `--lives` and `--guard` switches are tuning aids; they do not change the shipped defaults.
