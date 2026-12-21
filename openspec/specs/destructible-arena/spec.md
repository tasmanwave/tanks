# destructible-arena Specification

## Purpose

Defines tile-based arenas, terrain collision and destruction, the campaign base, spawn points, and validated map content.

## Requirements

### Requirement: Fixed tile arenas

All playable arenas SHALL use a 26-by-26 tile grid with a solid outer boundary. Tanks SHALL occupy a 2-by-2 tile footprint. No tank or projectile SHALL exist outside the arena.

#### Scenario: Arena boundary blocks a tank

- **WHEN** a tank drives toward the outer edge of the arena
- **THEN** it stops at the boundary and remains inside the grid

#### Scenario: Tank footprint

- **WHEN** a tank occupies space in the arena
- **THEN** its solid footprint covers a 2-by-2 tile area

### Requirement: Brick destruction

A projectile that hits a brick tile SHALL remove that tile and be removed. Intact brick SHALL block tanks. Destroyed brick SHALL remain passable for the rest of the stage.

#### Scenario: Shooting brick

- **WHEN** any projectile hits an intact brick tile
- **THEN** the brick tile is removed and the projectile disappears

#### Scenario: Driving through destroyed brick

- **WHEN** a tank moves through a tile whose brick was destroyed
- **THEN** the tank passes through without collision

### Requirement: Steel blocking and destruction

Steel SHALL block tanks and projectiles. A tier-4 projectile SHALL destroy a steel tile; any lower-tier projectile SHALL be removed and leave the steel intact.

#### Scenario: Lower-tier projectile hits steel

- **WHEN** a tier-1, tier-2, or tier-3 projectile hits steel
- **THEN** the projectile is removed and the steel remains

#### Scenario: Tier-4 projectile hits steel

- **WHEN** a tier-4 projectile hits steel
- **THEN** the steel tile is destroyed

### Requirement: Water

Water SHALL block tanks and bot navigation but SHALL NOT block projectiles.

#### Scenario: Tank blocked by water

- **WHEN** a tank attempts to drive into a water tile
- **THEN** the tank is stopped

#### Scenario: Projectile crosses water

- **WHEN** a projectile crosses a water tile
- **THEN** it continues without being removed

### Requirement: Forest concealment

Forest SHALL be passable by tanks and projectiles. Forest SHALL be rendered above tanks so that a tank inside forest is partially concealed from players.

#### Scenario: Tank enters forest

- **WHEN** a tank drives into a forest tile
- **THEN** it is drawn partially behind the forest canopy

#### Scenario: Projectile crosses forest

- **WHEN** a projectile crosses a forest tile
- **THEN** it continues without being removed

### Requirement: Ice traction

Ice SHALL be passable and SHALL reduce traction. On ice, tanks SHALL accelerate gradually and SHALL continue sliding briefly after movement input stops. Projectiles SHALL pass over ice unchanged.

#### Scenario: Sliding on ice

- **WHEN** a moving tank on ice releases its movement input
- **THEN** it continues in its previous direction and decelerates instead of stopping immediately

#### Scenario: Projectile crosses ice

- **WHEN** a projectile crosses an ice tile
- **THEN** it continues at its normal speed

### Requirement: Base eagle

Campaign arenas SHALL contain exactly one 2-by-2 eagle base. The base SHALL block tanks, SHALL be destroyed by any projectile that hits it, and SHALL end the match in defeat for the defending players. PvP arenas MUST NOT contain a base.

#### Scenario: Base destroyed

- **WHEN** a projectile hits the campaign base
- **THEN** the base is destroyed and the campaign ends in defeat

#### Scenario: Base blocks a tank

- **WHEN** a tank drives into the base
- **THEN** the tank is stopped

#### Scenario: No base in PvP

- **WHEN** a PvP arena is loaded
- **THEN** the arena contains no base tile and no base-related win condition

### Requirement: Spawn points

Campaign maps SHALL define two player spawn points and three enemy spawn points. PvP maps SHALL define four spawn points. Spawn points MUST be placed on passable terrain, and a tank MUST NOT spawn at a point occupied by another tank.

#### Scenario: Occupied spawn waits

- **WHEN** a respawn or enemy spawn is due at an occupied spawn point
- **THEN** spawning waits until that point becomes free

#### Scenario: Spawn selection

- **WHEN** multiple spawn points are free
- **THEN** the game selects one of the free points defined by the map

### Requirement: External map loading

Campaign stages and PvP arenas SHALL be defined in external data files loaded at runtime, not hard-coded into simulation logic. The game SHALL ship at least five campaign stages and two PvP arenas.

#### Scenario: Loading shipped content

- **WHEN** the game starts a campaign or PvP match
- **THEN** it loads the selected stage or arena from external content data

#### Scenario: Missing content

- **WHEN** a selected stage or arena file is missing or unreadable
- **THEN** the game reports the problem and does not start the match

### Requirement: Map validation

A map SHALL be rejected before play when it has wrong dimensions, unknown tiles, a missing or extra base where one is required, wrong spawn counts, spawns on blocking terrain, or no tank-passable route between required spawn and base points. The rejection SHALL identify the map and the failed rule, and the match MUST NOT start.

#### Scenario: Unknown tile symbol

- **WHEN** a map contains a tile symbol the game does not recognize
- **THEN** validation fails and names the map and symbol

#### Scenario: Missing base

- **WHEN** a campaign map does not contain exactly one base
- **THEN** validation fails and the match does not start

#### Scenario: Unreachable base

- **WHEN** no tank-passable route connects the player spawns to the base, treating brick as destructible
- **THEN** validation fails and the match does not start

#### Scenario: Valid map starts

- **WHEN** a map passes every validation rule
- **THEN** the match starts using that map

### Requirement: Terrain persistence

Terrain destroyed during a stage SHALL remain destroyed until that stage ends. Restarting the stage or advancing to another stage SHALL restore the original terrain layout.

#### Scenario: Destruction persists

- **WHEN** a brick or steel tile is destroyed during a stage
- **THEN** the empty tile remains for the rest of that stage

#### Scenario: Stage reset restores terrain

- **WHEN** a stage is restarted or the next stage begins
- **THEN** the arena displays the original terrain from its data file
