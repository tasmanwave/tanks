# game-shell Specification

## Purpose

Defines the game's menus, setup and lobby screens, in-match HUD, pause and results flows, controls, persistent preferences, audio feedback, and local campaign high scores.

## Requirements

### Requirement: Main menu

The game SHALL open to a main menu offering Campaign, Local PvP, Host Game, Join Game, High Scores, Settings, and Quit. The menu SHALL be navigable by mouse and keyboard, and Escape SHALL move back from submenus without starting a match.

#### Scenario: Startup

- **WHEN** the game launches without an override that starts a match
- **THEN** the main menu is shown

#### Scenario: Starting a mode

- **WHEN** the player chooses a mode or network action
- **THEN** the corresponding setup screen opens

#### Scenario: Back navigation

- **WHEN** the player presses Escape on a setup screen
- **THEN** the game returns to the previous screen

#### Scenario: Quit

- **WHEN** the player chooses Quit and confirms
- **THEN** the application closes

### Requirement: Match setup screens

The Campaign setup screen SHALL offer stages 1 through 5, one or two local players, and enemy difficulty of Easy, Normal, or Hard. The Local PvP setup screen SHALL offer free-for-all or team battle, the available arenas, one or two local players, zero to three bots, bot difficulty, score and time limits, and friendly fire for team battles. The Join screen SHALL accept a host address and port and SHALL report connection errors without leaving the screen.

#### Scenario: Campaign setup

- **WHEN** the player opens Campaign setup
- **THEN** the screen shows the five stages, player count, and enemy difficulty

#### Scenario: Local PvP setup

- **WHEN** the player opens Local PvP setup
- **THEN** the screen shows mode, arena, local players, bots, difficulty, limits, and friendly fire

#### Scenario: Host setup

- **WHEN** the player opens Host Game
- **THEN** the screen collects the same mode and match settings as the corresponding local mode

#### Scenario: Join failure

- **WHEN** a join attempt fails
- **THEN** the Join screen remains open and displays the failure reason

### Requirement: Lobby presentation

The network lobby SHALL show the host, every connected player's name and ready state, team assignment, selected mode, stage or arena, match limits, and the host address and port. The host SHALL see start and kick controls, while clients SHALL see a ready toggle and a waiting message. Lobby information SHALL update whenever the roster or configuration changes.

#### Scenario: Host view

- **WHEN** the host is in the lobby
- **THEN** the host sees the roster, settings, address, start control, and kick controls

#### Scenario: Client view

- **WHEN** a client joins the lobby
- **THEN** the client sees the roster, settings, ready toggle, and waiting status

#### Scenario: Configuration update

- **WHEN** the host changes the mode, arena, stage, or limits
- **THEN** every client sees the updated configuration

### Requirement: In-match HUD

The HUD SHALL show the mode and stage or arena, campaign enemies remaining or PvP time and score, each player's lives or kills and deaths, weapon tier, active shield and status effects, base status in campaign, and team scores in Team Battle. Online matches SHALL also show connection status and round-trip latency. Team identity SHALL be conveyed by text or icon, not color alone. The HUD SHALL remain legible at 1280 by 720 and at larger window sizes without covering the central playfield.

#### Scenario: Campaign HUD

- **WHEN** a campaign is in progress
- **THEN** the HUD shows the stage, enemies remaining, score, lives, weapon tier, and base status

#### Scenario: PvP HUD

- **WHEN** a PvP match is in progress
- **THEN** the HUD shows the time, score limit, per-player score and deaths, and team scores when applicable

#### Scenario: Online HUD

- **WHEN** an online match is in progress
- **THEN** the HUD shows connection status and current round-trip latency

#### Scenario: Status effects

- **WHEN** a player has a shield, speed boost, or freeze effect active
- **THEN** the HUD shows the effect and its remaining duration for that player

#### Scenario: Window scaling

- **WHEN** the window is resized between 1280 by 720 and 1920 by 1080
- **THEN** HUD elements remain legible and the central arena remains unobstructed

### Requirement: Pause and leave flow

A local match SHALL pause when the player presses Escape, freezing simulation and timers. The pause menu SHALL offer Resume, Restart Stage or Match, Settings, and Quit to Main Menu, with restart and quit requiring confirmation. In an online match, Escape SHALL explain that the game cannot be paused and SHALL offer Leave Match; leaving SHALL return the client to the main menu, and a host leaving SHALL end the session.

#### Scenario: Pausing locally

- **WHEN** a local player presses Escape during play
- **THEN** the simulation and all timers freeze and the pause menu opens

#### Scenario: Resuming

- **WHEN** the player chooses Resume
- **THEN** the match continues from the frozen state

#### Scenario: Restart confirmation

- **WHEN** the player chooses Restart Stage or Match
- **THEN** the game asks for confirmation before resetting the match

#### Scenario: Online pause attempt

- **WHEN** a player presses Escape during an online match
- **THEN** the game explains that online play cannot be paused and offers Leave Match

#### Scenario: Leaving online

- **WHEN** a client confirms Leave Match
- **THEN** the client returns to the main menu

### Requirement: Results screens

Campaign results SHALL show the outcome, total score, stages cleared, enemies destroyed, and elapsed time, with retry or new campaign and main-menu actions as defined by campaign rules. PvP results SHALL show the outcome, each player's score, kills, and deaths, and team totals where applicable, with rematch and main-menu actions. The results screen SHALL indicate victory, defeat, or draw.

#### Scenario: Campaign results

- **WHEN** a campaign ends
- **THEN** the results screen shows the campaign statistics and the allowed next actions

#### Scenario: PvP results

- **WHEN** a PvP match ends
- **THEN** the results screen shows the score table and the winner or draw

#### Scenario: Rematch

- **WHEN** the host or local player chooses Rematch
- **THEN** the next match starts from the setup or lobby with the previous configuration

### Requirement: Controls and settings

The game SHALL provide default keyboard controls for two local players and SHALL allow each player's movement and fire actions to be rebound. Settings SHALL include display name, master volume, effects volume, window mode, UI scale, and key bindings. Changes SHALL apply immediately, duplicate bindings MUST be rejected with an explanation, and a Reset to Defaults action SHALL restore every setting.

#### Scenario: Default controls

- **WHEN** the game runs with default settings
- **THEN** Player 1 and Player 2 each have working movement and fire bindings

#### Scenario: Rebinding a control

- **WHEN** a player assigns a new key to an action
- **THEN** that action uses the new key immediately

#### Scenario: Duplicate binding

- **WHEN** a player assigns a key already used by another action for the same player
- **THEN** the game rejects the assignment and explains the conflict

#### Scenario: Reset defaults

- **WHEN** the player chooses Reset to Defaults
- **THEN** every setting returns to its default value

### Requirement: Persistent preferences

Player name, volumes, window mode, UI scale, and key bindings SHALL persist across application launches. If stored preferences are missing, unreadable, or invalid, the game SHALL start with defaults and inform the player that defaults were restored.

#### Scenario: Settings survive restart

- **WHEN** a player changes settings, quits, and relaunches the game
- **THEN** the saved settings are applied

#### Scenario: Corrupt preferences

- **WHEN** the preferences file is invalid
- **THEN** the game starts with defaults and shows a warning

### Requirement: Campaign high scores

The game SHALL keep a local top-ten campaign high-score table containing score, stage reached, date, and participant names. A campaign SHALL add or update its entry automatically when it ends in victory or defeat. The table SHALL be sorted by descending score, and the player SHALL be able to clear it after confirmation.

#### Scenario: Recording a score

- **WHEN** a campaign ends
- **THEN** its score is inserted into the top-ten table if it qualifies

#### Scenario: Displaying scores

- **WHEN** the player opens High Scores
- **THEN** qualifying entries appear in descending score order

#### Scenario: Clearing scores

- **WHEN** the player confirms clearing high scores
- **THEN** the table becomes empty

### Requirement: Audio feedback

The game SHALL play sound effects for firing, explosions, power-up pickup, base destruction, stage start, and menu actions. Master and effects volume settings SHALL control these sounds, and setting them to zero SHALL mute the corresponding output.

#### Scenario: Combat audio

- **WHEN** a tank fires and a projectile explodes
- **THEN** the corresponding firing and explosion sounds play

#### Scenario: Pickup audio

- **WHEN** a player collects a power-up
- **THEN** a pickup sound plays

#### Scenario: Muting effects

- **WHEN** the effects volume is set to zero
- **THEN** sound effects are silent while other audio remains at its configured level
