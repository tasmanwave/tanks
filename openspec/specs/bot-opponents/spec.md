# bot-opponents Specification

## Purpose

Defines the behavior, navigation, difficulty, and match participation of AI-controlled tanks in campaign and PvP play.

## Requirements

### Requirement: Bot participation and parity

Bots SHALL control campaign enemies and MAY fill empty PvP slots. Bots SHALL use the same movement, collision, firing, damage, respawn, and power-up rules as human players, except that campaign enemies ignore power-ups and do not damage each other. Bots MUST NOT teleport, bypass cooldowns, or fire through blocking terrain.

#### Scenario: PvP bot fills a slot

- **WHEN** a PvP match starts with fewer humans than slots and bots are enabled
- **THEN** each bot occupies a slot with the same tank rules as a human player

#### Scenario: Bots respect cooldowns

- **WHEN** a bot's weapon cooldown or active-projectile limit is reached
- **THEN** the bot cannot fire until the normal limit clears

#### Scenario: No firing through walls

- **WHEN** a bot's target is behind steel, brick, water, or the arena boundary
- **THEN** the bot does not fire directly through the blocking tile

#### Scenario: Campaign enemies ignore each other's fire

- **WHEN** a campaign enemy projectile overlaps another campaign enemy
- **THEN** the projectile passes through without damaging that enemy

### Requirement: Bot navigation

Bots SHALL navigate paths that keep their 2-by-2 footprint clear of blocking terrain, arena bounds, and other tanks. A bot SHALL recalculate its route when blocked by another tank, when its target moves to a different tile, or when terrain on its route changes. A bot that makes no progress for two seconds SHALL choose an alternate route or target.

#### Scenario: Navigating around water

- **WHEN** a bot's direct route to its target crosses water or steel
- **THEN** it follows a path around the obstacle

#### Scenario: Blocked by another tank

- **WHEN** another tank blocks a bot's path
- **THEN** the bot waits briefly or selects an alternate route

#### Scenario: Terrain opens

- **WHEN** a brick on the bot's route is destroyed
- **THEN** the bot may recalculate and use the newly opened route

#### Scenario: Stuck bot recovery

- **WHEN** a bot has made no progress toward its target for two seconds
- **THEN** the bot selects an alternate route or target instead of remaining stuck

### Requirement: Campaign enemy behavior

Campaign bots SHALL advance toward the base or the nearest reachable player and SHALL engage a player when their facing direction gives a clear projectile path. They SHALL ignore power-ups and MUST NOT deliberately target other enemies.

#### Scenario: Advancing on the base

- **WHEN** a campaign enemy has no closer player target
- **THEN** it advances along a route toward the base

#### Scenario: Firing at an aligned player

- **WHEN** a player is in front of a campaign enemy with a clear projectile path
- **THEN** the enemy turns and fires subject to its difficulty and cooldown

#### Scenario: Ignoring power-ups

- **WHEN** a power-up lies on a campaign enemy's path
- **THEN** the enemy drives past it without collecting it

### Requirement: PvP bot behavior

PvP bots SHALL target the nearest reachable opposing tank. When a power-up is available and no enemy is immediately threatening, a bot SHALL pursue and collect the power-up, then return to combat once the power-up is collected or no longer available.

#### Scenario: Engaging the nearest opponent

- **WHEN** a PvP bot has multiple reachable opponents
- **THEN** it pursues the nearest one

#### Scenario: Collecting a power-up

- **WHEN** a power-up is available and no opposing tank is within immediate firing range
- **THEN** the bot routes to and collects the power-up

#### Scenario: Returning to combat

- **WHEN** a PvP bot finishes collecting a power-up or the power-up disappears
- **THEN** it resumes pursuing the nearest opponent

#### Scenario: Bot respawn

- **WHEN** a PvP bot is destroyed and its respawn timer ends
- **THEN** it respawns with the same protection and rules as a human player

### Requirement: Bot difficulty profiles

Bots SHALL use one of three difficulty profiles: Easy, Normal, or Hard. Higher difficulty SHALL reduce reaction delay and increase the frequency of deliberate shots and target reevaluation. Difficulty MUST NOT change tank speed, health, projectile damage, or projectile speed, and every profile SHALL obey normal weapon cooldowns.

#### Scenario: Easy reaction

- **WHEN** an Easy bot and a Hard bot face the same new target
- **THEN** the Hard bot reacts sooner

#### Scenario: Hard aggression

- **WHEN** an Easy bot and a Hard bot have the same firing opportunity
- **THEN** the Hard bot takes the shot more often

#### Scenario: No stat advantage

- **WHEN** bots of different difficulties use the same tank type
- **THEN** their speed, health, projectile damage, and projectile speed are identical

### Requirement: Bot slot filling

Up to three bots SHALL be able to fill empty PvP slots, and the local player or host SHALL choose the bot count from zero to three and the difficulty. Bots SHALL be assigned so that team sizes differ by at most one player. Campaign enemies SHALL NOT count as player slots.

#### Scenario: Solo PvP with bots

- **WHEN** one human starts a four-slot PvP match with three bots
- **THEN** all four slots are active and the match follows normal PvP rules

#### Scenario: Balanced teams

- **WHEN** a team PvP match is configured with bots
- **THEN** bot assignment produces teams whose sizes differ by at most one

#### Scenario: Campaign slots

- **WHEN** a campaign starts with bots among its enemies
- **THEN** those enemies do not consume the player slot limit

### Requirement: Bot spawn and lifecycle

Bots SHALL spawn only at map-defined spawn points with the same spawn protection as players. A bot whose spawn is due at an occupied point SHALL wait for a free point. Bots SHALL be removed at match end or when eliminated under campaign rules.

#### Scenario: Occupied spawn point

- **WHEN** a bot respawn is due but every eligible spawn point is occupied
- **THEN** the bot waits until a point becomes free

#### Scenario: Campaign elimination

- **WHEN** an enemy bot is destroyed and removed from the active roster
- **THEN** it does not respawn during that stage

#### Scenario: Match end cleanup

- **WHEN** a match ends
- **THEN** all remaining bots stop acting and are removed with the match
