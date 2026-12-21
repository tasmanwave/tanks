# battle-city-campaign Specification

## Purpose

Defines the campaign experience: enemy waves, tank archetypes, power-ups, stage progression, scoring, and victory or defeat for solo and co-op play.

## Requirements

### Requirement: Campaign setup

A campaign SHALL support one or two local players and two to four network players on the same team. The host or local player SHALL choose a starting stage from the five shipped stages, and every player SHALL begin the campaign with three lives.

#### Scenario: Starting a local campaign

- **WHEN** one or two local players choose a starting stage and begin
- **THEN** the campaign starts on that stage with three lives per player

#### Scenario: Starting a network campaign

- **WHEN** a network host starts a campaign with two to four connected players
- **THEN** all players join the same defending team and start with three lives each

#### Scenario: Invalid player count

- **WHEN** fewer than two players are present for a network campaign, or more than two local players are requested
- **THEN** the campaign does not start and the game explains the player limit

### Requirement: Enemy roster and waves

Each stage SHALL define an ordered roster of enemy types. A one-player campaign SHALL face 20 enemies, with five additional enemies for each extra player. At most four enemies SHALL be active at once, plus one per extra player, up to a maximum of six. Enemies SHALL spawn at the stage's enemy spawn points, one every three seconds, only while a spawn point is free.

#### Scenario: Wave size scales with players

- **WHEN** a campaign starts with three players
- **THEN** the stage roster contains 30 enemies and at most six are active at once

#### Scenario: Spawn interval

- **WHEN** an enemy spawn is due and fewer than the active limit are present
- **THEN** one enemy appears at a free enemy spawn point after the three-second interval

#### Scenario: Spawn point occupied

- **WHEN** an enemy spawn is due but every enemy spawn point is occupied
- **THEN** spawning waits until a point becomes free

#### Scenario: Roster exhausted

- **WHEN** every enemy in the roster has been spawned and destroyed
- **THEN** no further enemies spawn

### Requirement: Enemy archetypes

The campaign SHALL include four enemy types. Basic enemies use standard speed, one hit point, standard projectiles, and award 100 points. Fast enemies use higher speed, one hit point, standard projectiles, and award 200 points. Power enemies use standard speed, one hit point, faster projectiles, and award 300 points. Armor enemies use standard speed, four hit points, standard projectiles, and award 400 points.

#### Scenario: Basic and Fast enemies

- **WHEN** a Basic enemy and a Fast enemy are present
- **THEN** the Fast enemy moves faster and both are destroyed by one damaging hit

#### Scenario: Power enemy fire

- **WHEN** a Power enemy fires
- **THEN** its projectile travels faster than a Basic enemy projectile

#### Scenario: Armor enemy durability

- **WHEN** an Armor enemy is hit by damaging projectiles
- **THEN** it survives the first three hits and is destroyed by the fourth

### Requirement: Carrier enemies

Every fifth enemy spawned in a campaign SHALL be a flashing carrier. Destroying a carrier SHALL drop one power-up at a random passable tile that is not occupied by a tank or the base. At most one uncollected power-up SHALL exist at a time, and it SHALL remain until collected or the stage ends.

#### Scenario: Carrier appears

- **WHEN** the fifth, tenth, and subsequent fifth enemies spawn
- **THEN** each is visibly flashing

#### Scenario: Carrier destroyed

- **WHEN** a flashing carrier is destroyed and no power-up is on the field
- **THEN** a power-up appears on a valid tile

#### Scenario: Power-up limit

- **WHEN** a carrier is destroyed while an uncollected power-up already exists
- **THEN** no additional power-up appears

#### Scenario: Collecting a power-up

- **WHEN** a player tank drives over a power-up
- **THEN** the power-up is removed and its effect applies

### Requirement: Offensive and defensive power-ups

Campaign power-ups SHALL include Star, Helmet, and Grenade. Star SHALL raise the collector's weapon tier by one, up to tier 4, and has no effect beyond tier 4. Helmet SHALL shield the collector for 10 seconds. Grenade SHALL destroy every enemy tank currently active and award the collector each enemy's normal score.

#### Scenario: Star upgrade

- **WHEN** a tier-3 player collects a Star
- **THEN** the player reaches tier 4

#### Scenario: Star at maximum tier

- **WHEN** a tier-4 player collects a Star
- **THEN** the power-up is consumed and the weapon tier remains tier 4

#### Scenario: Helmet shield

- **WHEN** a player collects a Helmet
- **THEN** the player ignores damage for 10 seconds

#### Scenario: Grenade

- **WHEN** a player collects a Grenade
- **THEN** all active enemies are destroyed and the collector receives their point values

### Requirement: Utility power-ups

Campaign power-ups SHALL include Shovel, Tank, and Clock. Shovel SHALL turn the base walls into steel for 15 seconds and then restore them to brick, with a visible warning during the final three seconds. Tank SHALL grant the collector one extra life, up to nine. Clock SHALL freeze all enemy movement and firing for eight seconds.

#### Scenario: Shovel fortification

- **WHEN** a player collects a Shovel
- **THEN** the base walls become steel and remain steel for 15 seconds

#### Scenario: Shovel warning and expiry

- **WHEN** the Shovel effect has three seconds remaining
- **THEN** the base walls flash, and when the timer ends they become brick again

#### Scenario: Extra life

- **WHEN** a player with fewer than nine lives collects a Tank
- **THEN** that player's life count increases by one

#### Scenario: Extra life cap

- **WHEN** a player with nine lives collects a Tank
- **THEN** the power-up is consumed and the life count remains nine

#### Scenario: Clock freeze

- **WHEN** a player collects a Clock
- **THEN** enemy tanks stop moving and firing for eight seconds while projectiles already in flight continue

### Requirement: Stage clear and progression

A stage SHALL be cleared when every enemy in its roster has been destroyed and no enemy remains active. After a three-second transition, the campaign SHALL advance to the next stage. Each player SHALL gain one life, up to the three-life maximum, and players eliminated during the stage SHALL return with one life. Clearing the fifth stage SHALL end the campaign in victory.

#### Scenario: Clearing a stage

- **WHEN** the final enemy of a stage is destroyed
- **THEN** the stage-clear sequence begins and advances after three seconds

#### Scenario: Life recovery between stages

- **WHEN** a player finishes a stage alive with one life
- **THEN** that player begins the next stage with two lives

#### Scenario: Eliminated player returns

- **WHEN** a player was eliminated during a cleared stage
- **THEN** that player rejoins at the next stage with one life

#### Scenario: Final stage victory

- **WHEN** the fifth stage is cleared
- **THEN** the campaign ends in victory instead of starting another stage

### Requirement: Campaign defeat

A campaign SHALL end in defeat when the base is destroyed or when every player has no lives remaining and no player tank is active. A single eliminated player SHALL NOT end the campaign while another player can continue.

#### Scenario: Base destroyed

- **WHEN** the base is hit by a projectile
- **THEN** the campaign immediately ends in defeat

#### Scenario: One player eliminated

- **WHEN** one player loses all lives while another player has lives remaining
- **THEN** the campaign continues with the remaining player

#### Scenario: All players eliminated

- **WHEN** every player has lost all lives and no player tank is active
- **THEN** the campaign ends in defeat

### Requirement: Campaign scoring

Campaign score SHALL be shared by the team. Destroying an enemy SHALL award its type's point value to the team, and clearing a stage SHALL award a bonus of 1,000 points multiplied by the stage number. Score SHALL carry across stages in the same campaign.

#### Scenario: Kill score

- **WHEN** the team destroys an Armor enemy
- **THEN** the shared campaign score increases by 400 points

#### Scenario: Stage bonus

- **WHEN** the team clears stage 3
- **THEN** the shared score gains a 3,000-point clear bonus

#### Scenario: Score persists

- **WHEN** the campaign advances to a new stage
- **THEN** the score from previous stages is retained

### Requirement: Campaign results and retry

At the end of a campaign, the game SHALL present the outcome, total score, stages cleared, enemies destroyed, and elapsed time. After a defeat, the player SHALL be able to retry the failed stage with three lives per player and the score recorded at the start of that stage, or return to the main menu. After victory, the player SHALL be able to start a new campaign or return to the main menu.

#### Scenario: Defeat results

- **WHEN** a campaign ends in defeat
- **THEN** the results show defeat and offer retry or main menu

#### Scenario: Retrying a failed stage

- **WHEN** the player chooses to retry the failed stage
- **THEN** that stage restarts with three lives per player and the score from the start of that stage

#### Scenario: Victory results

- **WHEN** the campaign ends in victory
- **THEN** the results show victory and offer a new campaign or main menu
