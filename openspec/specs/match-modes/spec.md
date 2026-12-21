# match-modes Specification

## Purpose

Defines the available game modes, match configuration and lifecycle, player and bot slots, PvP respawn and scoring, and the rules shared by local and online sessions.

## Requirements

### Requirement: Available match modes

The game SHALL offer Campaign Co-op, PvP Free-for-All, and PvP Team Battle. Each mode SHALL be playable locally. Online sessions SHALL support campaign co-op and both PvP modes with at least two connected human players. Local campaign SHALL support one or two players, local PvP SHALL support one or two players plus bots, and every online match SHALL have at most four total player slots.

#### Scenario: Local campaign

- **WHEN** a local player selects Campaign Co-op
- **THEN** the match starts with one or two local players against campaign enemies

#### Scenario: Online PvP

- **WHEN** a host configures either PvP mode and at least one client joins
- **THEN** the match can start with both players in the same PvP session

#### Scenario: Local PvP with bots

- **WHEN** one local player starts a PvP match and enables bots
- **THEN** bots fill the remaining slots

#### Scenario: Online player minimum

- **WHEN** an online match is configured with only one connected human
- **THEN** the match does not start

### Requirement: Match configuration

The local player or network host SHALL configure the mode, campaign stage or PvP arena, bot count from zero to three, and bot difficulty. PvP configuration SHALL also include team format, friendly fire for team matches, a score limit from 1 to 50 with a default of 10, and a time limit from 1 to 30 minutes with a default of 5. Invalid configurations MUST be rejected with an explanation.

#### Scenario: Valid PvP configuration

- **WHEN** the host chooses an arena, four slots, two bots, Hard difficulty, and a 10-kill limit
- **THEN** the match can start with those settings

#### Scenario: Invalid limits

- **WHEN** a score or time limit outside the allowed range is entered
- **THEN** the game rejects the value and explains the allowed range

#### Scenario: Campaign configuration

- **WHEN** the player configures a campaign
- **THEN** the available settings are the starting stage, local player count, and network player roster

### Requirement: Player slots and teams

A match SHALL have at most four player slots, with human players taking slots before bots. In Team Battle, the two teams' slot counts SHALL differ by at most one at match start, and bots SHALL be assigned to balance the teams. Team assignments SHALL remain fixed for the duration of the match.

#### Scenario: Human and bot slots

- **WHEN** three humans and one bot fill four PvP slots
- **THEN** all four slots are active and the bot is assigned to the smaller team

#### Scenario: Team balance

- **WHEN** a Team Battle is configured with four slots and one human
- **THEN** the humans and bots are split as evenly as the configured team format allows

#### Scenario: No mid-match switching

- **WHEN** a Team Battle is in progress
- **THEN** players and bots cannot change teams

### Requirement: Match lifecycle

Every match SHALL pass through setup, a three-second countdown, playing, and results. The local authority or network host SHALL control transitions. Campaign SHALL transition between stages after a clear and end at victory or defeat; PvP SHALL end when its score or time limit is reached. Local matches MAY be paused; online matches MUST NOT be paused.

#### Scenario: Countdown before play

- **WHEN** a configured match is started
- **THEN** a three-second countdown runs before tanks can move or fire

#### Scenario: Local pause

- **WHEN** a local player pauses during play
- **THEN** the simulation freezes until the player resumes or ends the match

#### Scenario: Online pause unavailable

- **WHEN** a player in an online match requests pause
- **THEN** the game does not pause and explains that online play cannot be paused

#### Scenario: Rematch

- **WHEN** a PvP match reaches its results screen and the host chooses rematch
- **THEN** the session returns to setup with the previous configuration retained

### Requirement: PvP respawn

Destroyed PvP players SHALL respawn three seconds later at a free spawn point belonging to their team, or at a free neutral spawn point in free-for-all, with two seconds of spawn protection. PvP deaths SHALL NOT permanently eliminate a player.

#### Scenario: Standard respawn

- **WHEN** a PvP player is destroyed and a team spawn point is free
- **THEN** the player respawns after three seconds with spawn protection

#### Scenario: Blocked respawn

- **WHEN** every eligible spawn point is occupied when a respawn is due
- **THEN** the respawn waits until one becomes free

#### Scenario: Unlimited respawns

- **WHEN** a PvP player has been destroyed multiple times
- **THEN** the player still respawns under the same timer

### Requirement: Free-for-all scoring

In PvP Free-for-All, every other tank SHALL be an opponent. A kill SHALL award one point to the killer and record one death for the victim. The match SHALL end immediately when a player reaches the score limit or when the time limit expires. At time expiry, the highest score SHALL win, and equal scores SHALL produce a draw.

#### Scenario: Score limit reached

- **WHEN** a player reaches the configured kill limit
- **THEN** the match ends immediately and that player wins

#### Scenario: Time limit reached

- **WHEN** the time limit expires with different scores
- **THEN** the player with the highest score wins

#### Scenario: Tied score

- **WHEN** the time limit expires with equal top scores
- **THEN** the match ends in a draw

#### Scenario: Bot scores

- **WHEN** a bot destroys a player
- **THEN** the bot receives one point and the victim receives one death

### Requirement: Team battle scoring

Team Battle SHALL use two teams. A tank destroyed by the opposing team SHALL award one point to the killer's team, and friendly fire SHALL be disabled by default. The match SHALL end when a team reaches the score limit or time expires; the higher team score SHALL win, and equal scores SHALL produce a draw.

#### Scenario: Team kill score

- **WHEN** a player destroys an opponent in Team Battle
- **THEN** that player's team gains one point

#### Scenario: Friendly fire disabled

- **WHEN** a projectile hits a teammate in a default Team Battle
- **THEN** the teammate takes no damage

#### Scenario: Team time limit

- **WHEN** the time limit expires with different team scores
- **THEN** the team with the higher score wins

#### Scenario: Team draw

- **WHEN** the time limit expires with equal team scores
- **THEN** the match ends in a draw

### Requirement: PvP power-ups

PvP arenas SHALL spawn at most one power-up at a time, no more often than every 15 seconds, on a random passable tile not occupied by a tank. PvP power-ups SHALL be Star, Shield, or Speed. Star raises one weapon tier up to tier 4, Shield grants five seconds of protection, and Speed grants eight seconds of 30 percent faster movement. An uncollected PvP power-up SHALL disappear after 20 seconds.

#### Scenario: Periodic spawn

- **WHEN** no PvP power-up is present and 15 seconds have elapsed since the last spawn
- **THEN** one power-up appears on a valid tile

#### Scenario: Star in PvP

- **WHEN** a tier-2 player collects a PvP Star
- **THEN** the player becomes tier 3

#### Scenario: Shield in PvP

- **WHEN** a player collects a PvP Shield
- **THEN** the player ignores damage for five seconds

#### Scenario: Speed in PvP

- **WHEN** a player collects a PvP Speed
- **THEN** the player moves 30 percent faster for eight seconds

#### Scenario: Power-up expiry

- **WHEN** a PvP power-up remains uncollected for 20 seconds
- **THEN** it disappears and the next spawn timer begins

### Requirement: Local multiplayer

Local matches SHALL support one or two human players sharing one arena and one camera without split-screen. Player 1 and player 2 SHALL use separately configurable control bindings. A local match SHALL run its authoritative simulation in the current process and MAY be paused.

#### Scenario: Two local players

- **WHEN** two local players join a match
- **THEN** both tanks share the same arena view and respond to their own controls

#### Scenario: Single local player

- **WHEN** only one local player joins
- **THEN** the match runs with one human and any configured bots

#### Scenario: Local pause freezes both players

- **WHEN** a local match is paused
- **THEN** both players' tanks, projectiles, and timers stop until resumed

### Requirement: Online rule parity

Online matches SHALL apply the same movement, combat, scoring, respawn, and power-up rules as local matches of the same mode. Online matches MUST NOT be paused, and online campaign co-op SHALL require at least two connected humans.

#### Scenario: Same PvP rules

- **WHEN** a PvP match is played online instead of locally
- **THEN** score limits, respawn timing, power-ups, and win conditions are unchanged

#### Scenario: Online campaign minimum

- **WHEN** only one human is connected to an online campaign
- **THEN** the host cannot start the match

#### Scenario: No online pause

- **WHEN** an online match is in progress
- **THEN** no player action freezes the simulation
