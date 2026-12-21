# tank-health-display Specification

## Purpose

Displays each living tank's remaining health as a compact color-coded bar above the tank, covering proportional fill, danger-band coloring, lifecycle visibility, and consistent presentation in local and online matches.

## Requirements

### Requirement: Health bar for every living tank

Every living tank in a match SHALL display a thin horizontal health bar above its hull, including local players, remote players, bots, and campaign enemies. The bar SHALL remain upright and anchored above the tank regardless of the tank's facing direction, and full-health tanks SHALL show a full bar.

#### Scenario: Full-health tank

- **WHEN** a tank enters play with HP equal to its maximum HP
- **THEN** a full horizontal health bar appears above the tank

#### Scenario: All tank categories

- **WHEN** a match contains local players, remote players, bots, or campaign enemies
- **THEN** every living tank has its own health bar

#### Scenario: Rotation independence

- **WHEN** a tank faces or turns to any cardinal direction
- **THEN** its health bar stays horizontal and anchored above the hull

### Requirement: Proportional health fill

The filled portion of each health bar SHALL represent current HP divided by maximum HP, clamped to 0-100%, over a dark backing track and contrasting outline. Fill length SHALL provide a color-independent indication of remaining health so partial bars remain legible on every arena tile.

#### Scenario: Partial health

- **WHEN** a tank with 4 maximum HP has 2 HP remaining
- **THEN** its bar is filled halfway from the left and the unfilled half shows the backing track

#### Scenario: Full health

- **WHEN** a tank has current HP equal to maximum HP
- **THEN** its bar fill spans the full bar width

#### Scenario: Clamped values

- **WHEN** current HP is negative or exceeds maximum HP
- **THEN** the displayed fill is clamped to 0% or 100% respectively instead of overflowing

#### Scenario: Contrast over terrain

- **WHEN** a health bar is drawn above any arena terrain tile
- **THEN** its outline and backing track keep the filled portion visually distinguishable from the tile

### Requirement: Five health color bands

The health bar color SHALL follow five health-percentage bands: 80% or more uses bluish green `#009E73`; 60% to below 80% uses yellow `#F0E442`; 40% to below 60% uses orange `#E69F00`; 20% to below 40% uses vermillion `#D55E00`; below 20% uses dark red `#A11D21`. A value exactly on a threshold SHALL belong to the higher band.

#### Scenario: Healthy band

- **WHEN** a tank's health is 80% or more
- **THEN** its bar fill is bluish green

#### Scenario: Wounded band

- **WHEN** a tank's health is at least 60% but below 80%
- **THEN** its bar fill is yellow

#### Scenario: Damaged band

- **WHEN** a tank's health is at least 40% but below 60%
- **THEN** its bar fill is orange

#### Scenario: Critical band

- **WHEN** a tank's health is at least 20% but below 40%
- **THEN** its bar fill is vermillion

#### Scenario: Near-destruction band

- **WHEN** a living tank's health is below 20%
- **THEN** its bar fill is dark red

#### Scenario: Exact thresholds

- **WHEN** health is exactly 80%, 60%, 40%, or 20%
- **THEN** the bar uses the higher band's color: bluish green, yellow, orange, or vermillion respectively

#### Scenario: Armor enemy progression

- **WHEN** an Armor enemy has 4, 3, 2, or 1 of its 4 HP remaining
- **THEN** its bar shows bluish green, yellow, orange, or vermillion respectively

### Requirement: Health bar lifecycle

A tank's health bar SHALL update whenever its authoritative HP changes from damage or healing. The bar SHALL be hidden whenever the tank is not alive or is awaiting respawn, and it MUST disappear with a destroyed or despawned tank without leaving stale visuals.

#### Scenario: Damage update

- **WHEN** a living tank loses HP
- **THEN** its bar fill and color update to reflect the new HP

#### Scenario: Healing update

- **WHEN** a living tank regains HP up to its maximum
- **THEN** its bar fill grows and its color moves toward the corresponding higher band

#### Scenario: Destroyed tank

- **WHEN** a tank is destroyed, despawned, or marked not alive
- **THEN** its health bar is hidden or removed and does not remain at its last position

#### Scenario: Respawn

- **WHEN** a tank respawns after a destruction delay
- **THEN** a full bluish-green health bar appears with the respawned tank

### Requirement: Online health bar consistency

In online matches, clients SHALL render health bars from the host-authoritative replicated tank HP and maximum HP, matching the host's fill and color band for the same state. Health bars MUST NOT add client-side health authority or require new network protocol fields.

#### Scenario: Remote damage replication

- **WHEN** the host applies damage to a replicated tank
- **THEN** every connected client shows the updated health bar matching the host's HP

#### Scenario: Prediction independence

- **WHEN** a client predicts local movement or firing
- **THEN** health bars continue to reflect authoritative HP rather than predicted damage

### Requirement: Health bars preserve team and accessibility cues

Health bar colors SHALL NOT be used as the sole carrier of team identity; existing team labels, icons, and tank variants SHALL remain. Fill length, backing track, and outline SHALL provide non-color cues for health state so color is not the only health signal.

#### Scenario: Team identity without health color

- **WHEN** health bar colors are ignored
- **THEN** players still distinguish teams and owners through existing labels, icons, and tank variants

#### Scenario: Same-band damage

- **WHEN** a tank loses HP without crossing a color threshold
- **THEN** its bar visibly shortens while retaining the same band color
