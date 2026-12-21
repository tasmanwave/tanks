# tank-combat Specification

## Purpose

Defines how tanks move, aim, fire, take damage, use lives, respawn, and upgrade during local and online matches.

## Requirements

### Requirement: Cardinal tank movement

Tanks SHALL move only along the four cardinal directions. Holding a direction SHALL move the tank at the speed defined by the active mode and tank type until it is blocked or the input is released. Except on ice, releasing all movement input SHALL stop the tank immediately. A tank MUST NOT overlap blocking terrain, arena bounds, or another tank.

#### Scenario: Moving along a clear lane

- **WHEN** a player holds a direction in open terrain
- **THEN** the tank moves continuously in that direction at its defined speed

#### Scenario: Blocked by an obstacle

- **WHEN** a tank moves toward a wall, water, arena boundary, or another tank
- **THEN** the tank stops at the obstacle without overlapping it

#### Scenario: Releasing input

- **WHEN** a player releases all movement input while the tank is on non-ice terrain
- **THEN** the tank stops moving in that frame

### Requirement: Lane-constrained turning

Tank movement SHALL be constrained to 2-by-2 tank lanes aligned to the arena grid, and a tank's footprint MUST remain aligned to that grid while moving. When a perpendicular direction is requested, the tank SHALL snap to a clear aligned turn position when one is available; otherwise it SHALL continue in its current direction. A tank SHALL face the direction of its latest accepted movement input.

#### Scenario: Turning into a clear side lane

- **WHEN** a moving tank is given a perpendicular direction and a clear aligned lane exists for it
- **THEN** the tank aligns to that lane, faces the new direction, and proceeds

#### Scenario: Turning into a blocked lane

- **WHEN** a tank is given a perpendicular direction but no clear aligned lane allows the turn
- **THEN** the tank continues in its current direction and does not move through the obstacle

#### Scenario: Facing reflects accepted input

- **WHEN** a tank accepts a new movement direction
- **THEN** its hull and firing direction face that direction before it fires again

### Requirement: Firing and projectile cooldown

A tank SHALL fire one projectile in its facing direction when the fire input is pressed, subject to its weapon tier's cooldown and active-projectile limit. Holding fire SHALL repeat firing automatically at the tier's cadence. A projectile MUST NOT damage the tank that fired it.

#### Scenario: Single shot

- **WHEN** a player presses fire while no limit prevents firing
- **THEN** one projectile appears at the tank's muzzle and travels forward

#### Scenario: Fire rate limit

- **WHEN** a player presses fire again before the cooldown expires
- **THEN** no additional projectile is created for that press

#### Scenario: Active-projectile limit

- **WHEN** a tier limits a tank to two active projectiles and both are still in flight
- **THEN** further fire input does not create a third projectile until one is removed

#### Scenario: Held fire

- **WHEN** a player holds fire
- **THEN** the tank keeps firing at its tier's cadence while the active-projectile limit allows

#### Scenario: No self-damage

- **WHEN** a projectile overlaps the tank that fired it
- **THEN** the projectile does not damage that tank

### Requirement: Weapon tiers

Player tanks SHALL have four weapon tiers. Tier 1 fires one standard-speed projectile; tier 2 fires one faster projectile; tier 3 fires up to two faster projectiles; tier 4 keeps two faster projectiles and can destroy steel. A player tank's tier SHALL reset to tier 1 when it is destroyed.

#### Scenario: Tier progression

- **WHEN** a player tank receives a weapon upgrade at each tier from 1 through 3
- **THEN** it gains the next tier's projectile speed and capacity

#### Scenario: Tier 4 against steel

- **WHEN** a tier-4 projectile hits a steel tile
- **THEN** the steel tile is destroyed

#### Scenario: Lower tier against steel

- **WHEN** a projectile from tier 1, 2, or 3 hits a steel tile
- **THEN** the projectile is removed and the steel tile remains

#### Scenario: Upgrade lost on death

- **WHEN** an upgraded player tank is destroyed and respawns
- **THEN** its weapon tier is reset to tier 1

### Requirement: Projectile interactions

Projectiles SHALL travel in a straight line until they hit a tank, terrain, another projectile, or leave the arena. Opposing projectiles that collide SHALL cancel each other without damaging either tank. A projectile SHALL damage only the first tank it hits and then be removed.

#### Scenario: Projectile hits a tank

- **WHEN** a projectile reaches an opposing tank before any other collision
- **THEN** that tank takes the projectile's damage and the projectile is removed

#### Scenario: Projectile-versus-projectile

- **WHEN** projectiles from opposing tanks collide in flight
- **THEN** both projectiles are removed and neither tank takes damage

#### Scenario: Projectile leaves the arena

- **WHEN** a projectile crosses the arena boundary without hitting anything
- **THEN** it is removed

### Requirement: Damage and destruction

An unshielded player tank SHALL be destroyed by one damaging projectile. An Armor enemy tank SHALL require four damaging hits, with its appearance showing damage after each hit. A shielded tank SHALL ignore damage for the shield's duration. Destroyed tanks SHALL leave the arena immediately.

#### Scenario: Player tank hit

- **WHEN** an unshielded player tank is hit by a damaging projectile
- **THEN** the tank is destroyed

#### Scenario: Armor tank hit

- **WHEN** an Armor enemy tank is hit by the first, second, or third damaging projectile
- **THEN** it survives and visibly shows the accumulated damage

#### Scenario: Armor tank destroyed

- **WHEN** an Armor enemy tank receives its fourth damaging hit
- **THEN** it is destroyed

#### Scenario: Shield absorbs damage

- **WHEN** a shielded tank is hit by a damaging projectile
- **THEN** the tank takes no damage and the projectile is removed

### Requirement: Lives and campaign respawn

Each player SHALL start a campaign match with three lives. Destroying a player tank SHALL consume one life. A player with lives remaining SHALL respawn after a two-second delay at an available friendly spawn point. A player with no lives remaining SHALL be eliminated for the current stage.

#### Scenario: Losing a life

- **WHEN** a player tank with lives remaining is destroyed
- **THEN** that player's life count decreases by one

#### Scenario: Respawning

- **WHEN** the two-second respawn delay ends and a friendly spawn point is free
- **THEN** the player's tank reappears at that spawn point

#### Scenario: Final life lost

- **WHEN** a player tank is destroyed with no lives remaining
- **THEN** the player becomes a spectator for the rest of the stage and does not respawn

### Requirement: Spawn protection

A newly spawned tank SHALL be invulnerable for two seconds and SHALL flash for the duration. Spawn protection SHALL end early when the tank fires its weapon.

#### Scenario: Spawn shield active

- **WHEN** a projectile hits a tank during its spawn protection
- **THEN** the tank takes no damage

#### Scenario: Spawn shield ends on firing

- **WHEN** a protected tank fires
- **THEN** its spawn protection ends immediately

### Requirement: Friendly fire

Projectiles SHALL always damage opposing tanks. A projectile MUST NOT damage a teammate unless the active match has friendly fire enabled. Projectiles SHALL damage the campaign base regardless of friendly-fire settings.

#### Scenario: Friendly fire disabled

- **WHEN** a projectile from one player hits a teammate in a match with friendly fire disabled
- **THEN** the teammate takes no damage

#### Scenario: Friendly fire enabled

- **WHEN** a projectile from one player hits a teammate in a match with friendly fire enabled
- **THEN** the teammate takes damage normally

#### Scenario: Base is always vulnerable

- **WHEN** a player projectile reaches the base while friendly fire is disabled
- **THEN** the base is destroyed

### Requirement: Kill attribution

When a projectile destroys a tank, the player or bot that fired the projectile SHALL receive the kill and any mode-specific score. A tank destroyed by its own base or by non-tank terrain SHALL NOT award a kill to any player.

#### Scenario: Kill credited

- **WHEN** a player's projectile destroys an enemy tank
- **THEN** that player's kill count increases and campaign or PvP score is awarded

#### Scenario: Bot kill credited

- **WHEN** a bot's projectile destroys a player tank
- **THEN** the bot receives the kill under the same rules as a human player

#### Scenario: No attribution for base defeat

- **WHEN** the base is destroyed and the match ends in defeat
- **THEN** no player receives a tank kill for the base
