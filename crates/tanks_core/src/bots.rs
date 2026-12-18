//! Bot profiles and authority-side AI input generation.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::arena::{ArenaGrid, Tile};
use crate::components::{
    Direction, Owner, PowerUpDrop, PowerUpKind, Tank, TankInput, Team, WorldPos,
};
use crate::config::{ArenaEffects, Difficulty, GameMode, MatchConfig, MatchPhase, MatchState};
use crate::pathfinding::{adjacent_walkable, find_path, macro_cell_of, macro_center};
use crate::sim::{MatchRng, SIM_DT};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct BotProfile {
    pub version: u32,
    pub id: String,
    pub reaction_ticks: u32,
    pub repath_ticks: u32,
    pub shot_chance_percent: u8,
    pub powerup_seek_percent: u8,
}

impl BotProfile {
    pub fn validate(&self) -> Result<(), BotProfileError> {
        if self.version != 1 {
            return Err(BotProfileError::Version(self.version));
        }
        if self.id.trim().is_empty() {
            return Err(BotProfileError::Id);
        }
        if self.reaction_ticks == 0 || self.repath_ticks == 0 {
            return Err(BotProfileError::Timing);
        }
        if self.shot_chance_percent > 100 || self.powerup_seek_percent > 100 {
            return Err(BotProfileError::Percent);
        }
        Ok(())
    }

    pub fn reaction_seconds(&self) -> f32 {
        self.reaction_ticks as f32 * SIM_DT
    }

    /// Enemies must hold a firing solution for this long before pulling the
    /// trigger. This makes the difficulty reaction time meaningful instead of
    /// allowing an aligned bot to fire on the first simulation tick.
    pub fn fire_delay_seconds(&self) -> f32 {
        (self.reaction_seconds() * 0.5).max(SIM_DT)
    }

    pub fn repath_seconds(&self) -> f32 {
        self.repath_ticks as f32 * SIM_DT
    }

    pub fn for_difficulty(difficulty: Difficulty) -> Self {
        match difficulty {
            Difficulty::Easy => Self {
                version: 1,
                id: "easy".into(),
                reaction_ticks: 36,
                repath_ticks: 60,
                shot_chance_percent: 35,
                powerup_seek_percent: 30,
            },
            Difficulty::Normal => Self {
                version: 1,
                id: "normal".into(),
                reaction_ticks: 20,
                repath_ticks: 30,
                shot_chance_percent: 60,
                powerup_seek_percent: 60,
            },
            Difficulty::Hard => Self {
                version: 1,
                id: "hard".into(),
                reaction_ticks: 8,
                repath_ticks: 15,
                shot_chance_percent: 85,
                powerup_seek_percent: 90,
            },
        }
    }
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum BotProfileError {
    #[error("failed to parse bot profile: {0}")]
    Parse(String),
    #[error("unsupported bot profile version {0}")]
    Version(u32),
    #[error("bot profile id must not be empty")]
    Id,
    #[error("bot timings must be non-zero")]
    Timing,
    #[error("bot percentages must be 0..=100")]
    Percent,
}

pub fn parse_bot_profile(bytes: &[u8]) -> Result<BotProfile, BotProfileError> {
    let profile: BotProfile =
        ron::de::from_bytes(bytes).map_err(|e| BotProfileError::Parse(e.to_string()))?;
    profile.validate()?;
    Ok(profile)
}

#[derive(Resource, Debug, Clone)]
pub struct BotProfiles {
    pub easy: BotProfile,
    pub normal: BotProfile,
    pub hard: BotProfile,
}

impl Default for BotProfiles {
    fn default() -> Self {
        Self {
            easy: BotProfile::for_difficulty(Difficulty::Easy),
            normal: BotProfile::for_difficulty(Difficulty::Normal),
            hard: BotProfile::for_difficulty(Difficulty::Hard),
        }
    }
}

impl BotProfiles {
    pub fn get(&self, difficulty: Difficulty) -> &BotProfile {
        match difficulty {
            Difficulty::Easy => &self.easy,
            Difficulty::Normal => &self.normal,
            Difficulty::Hard => &self.hard,
        }
    }
}

#[derive(Component, Debug, Clone)]
pub struct BotBrain {
    pub difficulty: Difficulty,
    pub profile: BotProfile,
    pub path: Vec<bevy::math::IVec2>,
    pub path_index: usize,
    pub repath_timer: f32,
    pub decision_timer: f32,
    pub target_id: Option<u32>,
    pub target_powerup: Option<Entity>,
    pub target_cell: Option<bevy::math::IVec2>,
    pub last_pos: Vec2,
    pub stuck_timer: f32,
    pub alternate: bool,
    /// How long the current firing solution has been held.
    pub aim_timer: f32,
}

impl BotBrain {
    pub fn new(difficulty: Difficulty, profile: BotProfile) -> Self {
        Self {
            difficulty,
            profile,
            path: Vec::new(),
            path_index: 0,
            repath_timer: 0.0,
            decision_timer: 0.0,
            target_id: None,
            target_powerup: None,
            target_cell: None,
            last_pos: Vec2::ZERO,
            stuck_timer: 0.0,
            alternate: false,
            aim_timer: 0.0,
        }
    }
}

/// One hostile tank visible to the campaign autoplay controller.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AutoplayEnemy {
    pub player_id: u32,
    pub position: Vec2,
}

/// A campaign power-up visible to the autoplay controller.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AutoplayPowerUp {
    pub position: Vec2,
    pub kind: PowerUpKind,
}

/// An incoming projectile used by the autoplay controller for simple dodging.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AutoplayProjectile {
    pub position: Vec2,
    pub direction: Direction,
    pub team: Team,
}

/// Everything the campaign autoplay controller needs for one decision.
#[derive(Debug, Clone, Copy)]
pub struct AutoplayContext<'a> {
    pub grid: &'a ArenaGrid,
    pub self_position: Vec2,
    pub self_facing: Direction,
    pub enemies: &'a [AutoplayEnemy],
    pub powerups: &'a [AutoplayPowerUp],
    pub projectiles: &'a [AutoplayProjectile],
    pub base: Option<Vec2>,
    /// Optional macro-cell override used by the tuning harness.
    pub guard: Option<bevy::math::IVec2>,
    /// Match elapsed time, used for a small defensive strafe.
    pub time: f32,
    /// Per-player offset from the shared guard cell (co-op spacing).
    pub guard_offset: bevy::math::IVec2,
    pub cooldown: f32,
    pub self_shield: f32,
    pub self_spawn_protection: f32,
}

/// Generates player-style inputs for a campaign defender. This is used by the
/// automated campaign soak/tuning harness and the debug `--autoplay` shortcut;
/// unlike enemy bots, it only targets hostiles and can collect power-ups.
pub fn campaign_autoplay_input(context: &AutoplayContext<'_>) -> TankInput {
    let mut input = TankInput::default();

    // Sidestep a projectile that is already lined up with this tank.
    if let Some(threat) = context.projectiles.iter().find(|projectile| {
        projectile.team == Team::ENEMIES
            && projectile_threatens(**projectile, context.self_position)
    }) {
        input.direction = Some(match threat.direction {
            Direction::Up | Direction::Down => {
                if context.self_position.x < threat.position.x {
                    Direction::Left
                } else {
                    Direction::Right
                }
            }
            Direction::Left | Direction::Right => {
                if context.self_position.y < threat.position.y {
                    Direction::Down
                } else {
                    Direction::Up
                }
            }
        });
        return input;
    }

    let target = context.enemies.iter().min_by(|a, b| {
        let a_threat = context
            .base
            .is_some_and(|base| a.position.distance_squared(base) < 200.0 * 200.0);
        let b_threat = context
            .base
            .is_some_and(|base| b.position.distance_squared(base) < 200.0 * 200.0);
        b_threat.cmp(&a_threat).then_with(|| {
            a.position
                .distance_squared(context.self_position)
                .total_cmp(&b.position.distance_squared(context.self_position))
        })
    });

    let safe_powerup = nearest_autoplay_powerup(
        context.grid,
        context.self_position,
        context.powerups.iter().copied(),
    )
    .filter(|powerup| {
        let distance = powerup.position.distance(context.self_position);
        let protected = context.self_shield > 0.0 || context.self_spawn_protection > 0.0;
        let enemy_distance = context
            .enemies
            .iter()
            .map(|enemy| enemy.position.distance(powerup.position))
            .fold(f32::INFINITY, f32::min);
        let high_value = matches!(
            powerup.kind,
            PowerUpKind::Tank
                | PowerUpKind::Helmet
                | PowerUpKind::Clock
                | PowerUpKind::Grenade
                | PowerUpKind::Star
        );
        protected
            || (distance < 80.0 && enemy_distance > 100.0)
            || (high_value && distance < 120.0 && enemy_distance > 140.0)
    });
    if let Some(powerup) = safe_powerup {
        input.direction = path_direction(
            context.grid,
            context.self_position,
            macro_cell_of(powerup.position),
        );
        fire_at_blocking_brick(&mut input, context.grid, context.self_position);
        return input;
    }

    if let Some(target) = target {
        let delta = target.position - context.self_position;
        let aligned = delta.x.abs() <= 10.0 || delta.y.abs() <= 10.0;
        if aligned
            && autoplay_line_clear(context.grid, context.self_position, target.position)
            && let Some(direction) = Direction::from_vector(delta)
            && direction.vector().dot(delta.normalize_or_zero()).abs() > 0.5
        {
            input.direction = Some(direction);
            input.fire = true;
            return input;
        }

        // Campaign defenders hold the lane in front of the base. Enemies path
        // toward the eagle and line up with this guard cell, which is far more
        // survivable than charging into the enemy spawn.
        let guard = context
            .guard
            .or_else(|| {
                context.base.and_then(|base| {
                    campaign_guard_cell(context.grid, macro_cell_of(base), context.self_position)
                })
            })
            .map(|guard| guard + context.guard_offset);
        if let Some(guard) = guard {
            {
                let guard_position = macro_center(guard);
                if context.self_position.distance(guard_position) > 2.0 {
                    input.direction = path_direction(context.grid, context.self_position, guard)
                        .or_else(|| Direction::from_vector(guard_position - context.self_position));
                }
                if input.direction.is_none() {
                    input.direction = Some(if (context.time * 4.0).sin() >= 0.0 {
                        Direction::Left
                    } else {
                        Direction::Right
                    });
                }
                fire_at_blocking_brick(&mut input, context.grid, context.self_position);
                return input;
            }
        }

        input.direction = path_direction(
            context.grid,
            context.self_position,
            macro_cell_of(target.position),
        );
        if input.direction.is_none() {
            input.direction = Direction::from_vector(delta);
        }
        fire_at_blocking_brick(&mut input, context.grid, context.self_position);
        return input;
    }

    // No enemies are active: collect a nearby power-up or wait near the base.
    if let Some(powerup) = nearest_autoplay_powerup(
        context.grid,
        context.self_position,
        context.powerups.iter().copied(),
    ) {
        input.direction = path_direction(
            context.grid,
            context.self_position,
            macro_cell_of(powerup.position),
        );
        fire_at_blocking_brick(&mut input, context.grid, context.self_position);
        return input;
    }
    if let Some(base) = context.base {
        let base_cell = macro_cell_of(base);
        let destination = adjacent_walkable(context.grid, base_cell)
            .into_iter()
            .min_by(|a, b| {
                macro_center(*a)
                    .distance_squared(context.self_position)
                    .total_cmp(&macro_center(*b).distance_squared(context.self_position))
            });
        if let Some(destination) = destination {
            input.direction = path_direction(context.grid, context.self_position, destination);
        }
    }
    fire_at_blocking_brick(&mut input, context.grid, context.self_position);
    input
}

fn projectile_threatens(projectile: AutoplayProjectile, self_position: Vec2) -> bool {
    let to_self = self_position - projectile.position;
    let along = to_self.dot(projectile.direction.vector());
    if !(0.0..=112.0).contains(&along) {
        return false;
    }
    let lateral = (to_self - projectile.direction.vector() * along).length();
    lateral < 14.0
}

fn campaign_guard_cell(
    grid: &ArenaGrid,
    base_cell: bevy::math::IVec2,
    from: Vec2,
) -> Option<bevy::math::IVec2> {
    let mut best: Option<(i32, f32, bevy::math::IVec2)> = None;
    for dy in 1..=4 {
        for dx in -1..=1 {
            let cell = base_cell + bevy::math::IVec2::new(dx, dy);
            if !clear_macro_cell(grid, cell) || find_path(grid, macro_cell_of(from), cell).is_none()
            {
                continue;
            }
            let rank = (dy - 1) * 20 + dx.abs() * 4;
            let distance = macro_center(cell).distance_squared(from);
            let replace = best.is_none_or(|(best_rank, best_distance, _)| {
                rank < best_rank || (rank == best_rank && distance < best_distance)
            });
            if replace {
                best = Some((rank, distance, cell));
            }
        }
    }
    best.map(|(_, _, cell)| cell)
}

fn clear_macro_cell(grid: &ArenaGrid, cell: bevy::math::IVec2) -> bool {
    (0..2).all(|dy| {
        (0..2).all(|dx| {
            grid.tile(cell.x * 2 + dx, cell.y * 2 + dy)
                .is_some_and(|tile| matches!(tile, Tile::Empty | Tile::Forest | Tile::Ice))
        })
    })
}

fn autoplay_line_clear(grid: &ArenaGrid, from: Vec2, to: Vec2) -> bool {
    let delta = to - from;
    let steps = (delta.length() / 4.0).ceil().max(1.0) as i32;
    for step in 0..=steps {
        let point = from + delta * (step as f32 / steps as f32);
        match grid.tile_at_world(point) {
            Some((_, _, Tile::Steel | Tile::Base)) => return false,
            Some(_) => {}
            None => return false,
        }
    }
    true
}

fn path_direction(grid: &ArenaGrid, from: Vec2, goal: bevy::math::IVec2) -> Option<Direction> {
    let start = macro_cell_of(from);
    let path = find_path(grid, start, goal)?;
    let next = path.iter().copied().find(|cell| *cell != start)?;
    Direction::from_vector(macro_center(next) - from)
}

fn nearest_autoplay_powerup(
    grid: &ArenaGrid,
    from: Vec2,
    powerups: impl Iterator<Item = AutoplayPowerUp>,
) -> Option<AutoplayPowerUp> {
    powerups
        .filter(|powerup| {
            find_path(grid, macro_cell_of(from), macro_cell_of(powerup.position)).is_some()
        })
        .min_by(|a, b| {
            a.position
                .distance_squared(from)
                .total_cmp(&b.position.distance_squared(from))
        })
}

fn fire_at_blocking_brick(input: &mut TankInput, grid: &ArenaGrid, from: Vec2) {
    let Some(direction) = input.direction else {
        return;
    };
    let ahead = from + direction.vector() * 24.0;
    if grid
        .tile_at_world(ahead)
        .is_some_and(|(_, _, tile)| tile == Tile::Brick)
    {
        input.fire = true;
    }
}

#[derive(Debug, Clone, Copy)]
struct TankView {
    player_id: u32,
    team: Team,
    pos: Vec2,
    alive: bool,
}

/// A deterministic, hashable bot objective. Keeping target choice in this form
/// makes the decision testable without an ECS and stable across repaths.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum BotTarget {
    Tank {
        player_id: u32,
        cell: bevy::math::IVec2,
    },
    PowerUp {
        entity: Entity,
        cell: bevy::math::IVec2,
    },
    Base,
}

const PVP_THREAT_RANGE: f32 = 4.0 * crate::arena::TILE_SIZE * 2.0;

fn reachable_cell(grid: &ArenaGrid, from: Vec2, to: Vec2) -> Option<bevy::math::IVec2> {
    let goal = macro_cell_of(to);
    find_path(grid, macro_cell_of(from), goal).map(|_| goal)
}

fn nearest_reachable_tank<'a>(
    self_pos: Vec2,
    tanks: &'a [TankView],
    grid: &ArenaGrid,
    predicate: impl Fn(&TankView) -> bool,
) -> Option<&'a TankView> {
    tanks
        .iter()
        .filter(|other| other.alive && predicate(other))
        .filter(|other| reachable_cell(grid, self_pos, other.pos).is_some())
        .min_by(|a, b| {
            a.pos
                .distance_squared(self_pos)
                .total_cmp(&b.pos.distance_squared(self_pos))
        })
}

fn nearest_reachable_powerup(
    self_pos: Vec2,
    powerups: &[(Entity, Vec2)],
    grid: &ArenaGrid,
) -> Option<(Entity, Vec2)> {
    powerups
        .iter()
        .copied()
        .filter(|(_, pos)| reachable_cell(grid, self_pos, *pos).is_some())
        .min_by(|(_, a), (_, b)| {
            a.distance_squared(self_pos)
                .total_cmp(&b.distance_squared(self_pos))
        })
}

fn choose_campaign_target(self_pos: Vec2, tanks: &[TankView], grid: &ArenaGrid) -> BotTarget {
    nearest_reachable_tank(self_pos, tanks, grid, |other| other.team == Team::DEFENDERS)
        .map(|other| BotTarget::Tank {
            player_id: other.player_id,
            cell: macro_cell_of(other.pos),
        })
        .unwrap_or(BotTarget::Base)
}

fn choose_pvp_target(
    self_pos: Vec2,
    self_team: Team,
    tanks: &[TankView],
    powerups: &[(Entity, Vec2)],
    grid: &ArenaGrid,
    seek_powerup: bool,
) -> Option<BotTarget> {
    let opponent = nearest_reachable_tank(self_pos, tanks, grid, |other| other.team != self_team);
    let enemy_close = opponent.is_some_and(|enemy| enemy.pos.distance(self_pos) < PVP_THREAT_RANGE);
    if !enemy_close
        && seek_powerup
        && let Some((entity, pos)) = nearest_reachable_powerup(self_pos, powerups, grid)
    {
        return Some(BotTarget::PowerUp {
            entity,
            cell: macro_cell_of(pos),
        });
    }
    opponent.map(|other| BotTarget::Tank {
        player_id: other.player_id,
        cell: macro_cell_of(other.pos),
    })
}

fn apply_target(brain: &mut BotBrain, target: Option<BotTarget>) {
    brain.target_id = None;
    brain.target_powerup = None;
    brain.target_cell = None;
    match target {
        Some(BotTarget::Tank { player_id, cell }) => {
            brain.target_id = Some(player_id);
            brain.target_cell = Some(cell);
        }
        Some(BotTarget::PowerUp { entity, cell }) => {
            brain.target_powerup = Some(entity);
            brain.target_cell = Some(cell);
        }
        Some(BotTarget::Base) | None => {}
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn bot_inputs(
    mut set: ParamSet<(
        Query<
            (&mut TankInput, &mut BotBrain, &mut Tank, &Owner, &WorldPos),
            Without<crate::components::Projectile>,
        >,
        Query<(Entity, &Owner, &WorldPos, &Tank)>,
    )>,
    powerups: Query<(Entity, &WorldPos, &PowerUpDrop)>,
    mut rng: ResMut<MatchRng>,
    grid: Res<ArenaGrid>,
    config: Res<MatchConfig>,
    state: Res<MatchState>,
    effects: Res<ArenaEffects>,
) {
    if state.phase != MatchPhase::Playing {
        return;
    }
    if set.p0().is_empty() {
        return;
    }
    let powerup_views: Vec<(Entity, Vec2)> = powerups
        .iter()
        .map(|(entity, pos, _)| (entity, pos.0))
        .collect();
    let views: Vec<TankView> = set
        .p1()
        .iter()
        .map(|(_, owner, pos, tank)| TankView {
            player_id: owner.player_id,
            team: owner.team,
            pos: pos.0,
            alive: tank.alive,
        })
        .collect();
    let enemies_frozen = effects.clock_timer > 0.0;

    for (mut input, mut brain, mut tank, owner, pos) in &mut set.p0() {
        if !tank.alive {
            continue;
        }
        if config.mode == GameMode::Campaign && owner.team == Team::ENEMIES && enemies_frozen {
            input.direction = None;
            input.fire = false;
            continue;
        }

        let moved = pos.0.distance(brain.last_pos);
        if moved > 3.0 {
            brain.last_pos = pos.0;
            brain.stuck_timer = 0.0;
        } else {
            brain.stuck_timer += SIM_DT;
        }
        brain.repath_timer -= SIM_DT;
        brain.decision_timer -= SIM_DT;

        // A collected or expired power-up must not keep the bot walking to an
        // empty cell; retarget immediately so it returns to combat.
        if brain
            .target_powerup
            .is_some_and(|powerup| !powerup_views.iter().any(|(entity, _)| *entity == powerup))
        {
            brain.target_powerup = None;
            brain.target_cell = None;
            brain.decision_timer = 0.0;
            brain.path.clear();
            brain.repath_timer = 0.0;
        }

        if brain.decision_timer <= 0.0 {
            choose_target(
                &mut brain,
                pos.0,
                owner,
                &views,
                &powerup_views,
                &config,
                &grid,
                &mut rng,
            );
            brain.decision_timer = brain.profile.reaction_seconds().max(0.1);
        }

        if brain.stuck_timer >= 2.0 || brain.repath_timer <= 0.0 {
            repath(&mut brain, &grid, pos.0, &config);
            brain.repath_timer = brain.profile.repath_seconds().max(0.1);
            brain.stuck_timer = 0.0;
        }

        let mut desired: Option<Direction> = None;
        if brain.path_index < brain.path.len() {
            let target = macro_center(brain.path[brain.path_index]);
            let delta = target - pos.0;
            if delta.length() < 5.0 {
                brain.path_index += 1;
            }
            if brain.path_index < brain.path.len() {
                let target = macro_center(brain.path[brain.path_index]);
                let delta = target - pos.0;
                if delta.x.abs() > delta.y.abs() {
                    desired = Some(if delta.x > 0.0 {
                        Direction::Right
                    } else {
                        Direction::Left
                    });
                } else if delta.y.abs() > 0.5 {
                    desired = Some(if delta.y > 0.0 {
                        Direction::Up
                    } else {
                        Direction::Down
                    });
                }
            }
        }
        input.direction = desired;

        input.fire = false;
        let mut aim_point: Option<Vec2> = None;
        let mut aim_is_base = false;
        if brain.target_powerup.is_none() {
            if let Some(target_id) = brain.target_id {
                if let Some(view) = views
                    .iter()
                    .find(|view| view.player_id == target_id && view.alive)
                {
                    aim_point = Some(view.pos);
                }
            } else if config.mode == GameMode::Campaign
                && owner.team == Team::ENEMIES
                && let Some(center) = grid.base_center()
            {
                aim_point = Some(center);
                aim_is_base = true;
            }
        }
        if let Some(aim) = aim_point {
            let aligned = (pos.0.x - aim.x).abs() < 10.0 || (pos.0.y - aim.y).abs() < 10.0;
            let dx = aim.x - pos.0.x;
            let dy = aim.y - pos.0.y;
            let direction = if dx.abs() > dy.abs() {
                if dx > 0.0 {
                    Direction::Right
                } else {
                    Direction::Left
                }
            } else if dy > 0.0 {
                Direction::Up
            } else {
                Direction::Down
            };
            let toward = direction.vector().dot((aim - pos.0).normalize_or_zero()) > 0.5;
            let line_clear = if aim_is_base {
                grid.base_attack_line_clear(pos.0, aim)
            } else {
                grid.bot_line_clear(pos.0, aim)
            };
            if aligned && toward && line_clear {
                brain.aim_timer += SIM_DT;
                if brain.aim_timer >= brain.profile.fire_delay_seconds() {
                    input.direction = Some(direction);
                    if rng.chance(brain.profile.shot_chance_percent) {
                        input.fire = true;
                        brain.aim_timer = 0.0;
                    }
                }
            } else {
                brain.aim_timer = 0.0;
            }
        } else {
            brain.aim_timer = 0.0;
        }

        if !input.fire {
            let ahead = pos.0 + tank.facing.vector() * 22.0;
            if grid
                .tile_at_world(ahead)
                .is_some_and(|(_, _, tile)| tile == crate::arena::Tile::Brick)
                && (brain.path_index < brain.path.len() || brain.target_id.is_none())
            {
                input.fire = true;
                input.direction = Some(tank.facing);
            }
        }

        if !tank.is_bot {
            tank.is_bot = true;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn choose_target(
    brain: &mut BotBrain,
    self_pos: Vec2,
    owner: &Owner,
    tanks: &[TankView],
    powerups: &[(Entity, Vec2)],
    config: &MatchConfig,
    grid: &ArenaGrid,
    rng: &mut MatchRng,
) {
    let target = if config.mode.is_pvp() {
        let seek = rng.chance(brain.profile.powerup_seek_percent);
        choose_pvp_target(self_pos, owner.team, tanks, powerups, grid, seek)
    } else {
        Some(choose_campaign_target(self_pos, tanks, grid))
    };
    apply_target(brain, target);
}

fn repath(brain: &mut BotBrain, grid: &ArenaGrid, self_pos: Vec2, config: &MatchConfig) {
    let start = macro_cell_of(self_pos);
    let mut candidates = Vec::new();
    if let Some(goal) = brain.target_cell {
        candidates.push(goal);
    }
    if config.mode == GameMode::Campaign
        && let Some(base) = grid.base_anchor
    {
        let base_cell = bevy::math::IVec2::new(base.x / 2, base.y / 2);
        candidates.extend(adjacent_walkable(grid, base_cell));
    }
    if candidates.is_empty() {
        brain.path.clear();
        return;
    }
    if brain.alternate {
        candidates.rotate_left(1);
    }
    brain.alternate = !brain.alternate;
    for goal in candidates {
        if let Some(path) = find_path(grid, start, goal) {
            brain.path = path;
            brain.path_index = if brain.path.first() == Some(&start) {
                1.min(brain.path.len())
            } else {
                0
            };
            return;
        }
    }
    brain.path.clear();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arena::{ArenaDef, CONTENT_VERSION, GRID_H, GRID_W, GridPos, load_arena};

    fn open_grid() -> ArenaGrid {
        let def = ArenaDef {
            version: CONTENT_VERSION,
            id: "bot-test".into(),
            name: "Bot Test".into(),
            tiles: vec![".".repeat(GRID_W); GRID_H],
            spawns: vec![
                GridPos::new(8, 0),
                GridPos::new(16, 0),
                GridPos::new(8, 24),
                GridPos::new(16, 24),
            ],
            theme: "test".into(),
        };
        load_arena(ron::ser::to_string(&def).unwrap().as_bytes())
            .unwrap()
            .grid
    }

    fn wall_macro_cell(grid: &mut ArenaGrid, cell: bevy::math::IVec2) {
        for dy in 0..2 {
            for dx in 0..2 {
                grid.set_tile(cell.x * 2 + dx, cell.y * 2 + dy, crate::arena::Tile::Steel);
            }
        }
    }

    fn view(id: u32, team: Team, pos: Vec2) -> TankView {
        TankView {
            player_id: id,
            team,
            pos,
            alive: true,
        }
    }

    #[test]
    fn profiles_parse_and_validate() {
        for difficulty in Difficulty::ALL {
            let profile = BotProfile::for_difficulty(difficulty);
            let encoded = ron::ser::to_string(&profile).unwrap();
            assert_eq!(parse_bot_profile(encoded.as_bytes()).unwrap(), profile);
        }
    }

    #[test]
    fn profile_rejects_stat_fields() {
        let tampered = r#"BotProfile(version: 1, id: "normal", reaction_ticks: 20, repath_ticks: 30, shot_chance_percent: 60, powerup_seek_percent: 60, speed: 999)"#;
        assert!(matches!(
            parse_bot_profile(tampered.as_bytes()),
            Err(BotProfileError::Parse(_))
        ));
    }

    #[test]
    fn campaign_autoplay_fires_at_an_aligned_enemy() {
        let grid = open_grid();
        let input = campaign_autoplay_input(&AutoplayContext {
            grid: &grid,
            self_position: Vec2::new(48.0, 48.0),
            self_facing: Direction::Up,
            enemies: &[AutoplayEnemy {
                player_id: 1000,
                position: Vec2::new(48.0, 120.0),
            }],
            powerups: &[],
            projectiles: &[],
            base: None,
            guard: None,
            time: 0.0,
            guard_offset: bevy::math::IVec2::ZERO,
            cooldown: 0.0,
            self_shield: 0.0,
            self_spawn_protection: 0.0,
        });
        assert_eq!(input.direction, Some(Direction::Up));
        assert!(input.fire);
    }

    #[test]
    fn campaign_autoplay_dodges_an_incoming_projectile() {
        let grid = open_grid();
        let input = campaign_autoplay_input(&AutoplayContext {
            grid: &grid,
            self_position: Vec2::new(48.0, 48.0),
            self_facing: Direction::Up,
            enemies: &[],
            powerups: &[],
            projectiles: &[AutoplayProjectile {
                position: Vec2::new(48.0, 120.0),
                direction: Direction::Down,
                team: Team::ENEMIES,
            }],
            base: None,
            guard: None,
            time: 0.0,
            guard_offset: bevy::math::IVec2::ZERO,
            cooldown: 0.0,
            self_shield: 0.0,
            self_spawn_protection: 0.0,
        });
        assert_eq!(input.direction, Some(Direction::Right));
        assert!(!input.fire);
    }

    #[test]
    fn campaign_autoplay_path_direction_does_not_oscillate_on_the_start_cell() {
        let grid = open_grid();
        let context = AutoplayContext {
            grid: &grid,
            self_position: Vec2::new(48.0, 48.0),
            self_facing: Direction::Up,
            enemies: &[AutoplayEnemy {
                player_id: 1000,
                position: Vec2::new(200.0, 200.0),
            }],
            powerups: &[],
            projectiles: &[],
            base: None,
            guard: None,
            time: 0.0,
            guard_offset: bevy::math::IVec2::ZERO,
            cooldown: 0.0,
            self_shield: 0.0,
            self_spawn_protection: 0.0,
        };
        let first = campaign_autoplay_input(&context);
        let second = campaign_autoplay_input(&context);
        assert_eq!(first.direction, Some(Direction::Up));
        assert_eq!(second.direction, first.direction);
        assert!(!first.fire);
    }

    #[test]
    fn campaign_autoplay_seeks_powerups_when_no_enemy_is_active() {
        let grid = open_grid();
        let input = campaign_autoplay_input(&AutoplayContext {
            grid: &grid,
            self_position: Vec2::new(48.0, 48.0),
            self_facing: Direction::Up,
            enemies: &[],
            powerups: &[AutoplayPowerUp {
                position: Vec2::new(200.0, 200.0),
                kind: PowerUpKind::Star,
            }],
            projectiles: &[],
            base: None,
            guard: None,
            time: 0.0,
            guard_offset: bevy::math::IVec2::ZERO,
            cooldown: 0.0,
            self_shield: 0.0,
            self_spawn_protection: 0.0,
        });
        assert!(input.direction.is_some());
    }

    #[test]
    fn autoplay_shots_cross_water_but_not_steel() {
        let mut grid = open_grid();
        let from = Vec2::new(48.0, 48.0);
        let to = Vec2::new(48.0, 120.0);
        grid.set_tile(3, 4, Tile::Water);
        assert!(autoplay_line_clear(&grid, from, to));
        grid.set_tile(3, 4, Tile::Steel);
        assert!(!autoplay_line_clear(&grid, from, to));
    }

    #[test]
    fn autoplay_collects_a_safe_powerup() {
        let grid = open_grid();
        let input = campaign_autoplay_input(&AutoplayContext {
            grid: &grid,
            self_position: Vec2::new(48.0, 48.0),
            self_facing: Direction::Up,
            enemies: &[],
            powerups: &[AutoplayPowerUp {
                position: Vec2::new(200.0, 200.0),
                kind: PowerUpKind::Star,
            }],
            projectiles: &[],
            base: None,
            guard: None,
            time: 0.0,
            guard_offset: bevy::math::IVec2::ZERO,
            cooldown: 0.0,
            self_shield: 0.0,
            self_spawn_protection: 0.0,
        });
        assert!(input.direction.is_some());
    }

    #[test]
    fn fire_delay_scales_with_difficulty() {
        let easy = BotProfile::for_difficulty(Difficulty::Easy).fire_delay_seconds();
        let normal = BotProfile::for_difficulty(Difficulty::Normal).fire_delay_seconds();
        let hard = BotProfile::for_difficulty(Difficulty::Hard).fire_delay_seconds();
        assert!(easy > normal);
        assert!(normal > hard);
    }

    #[test]
    fn harder_profiles_react_and_repath_faster() {
        let easy = BotProfile::for_difficulty(Difficulty::Easy);
        let hard = BotProfile::for_difficulty(Difficulty::Hard);
        assert!(hard.reaction_ticks < easy.reaction_ticks);
        assert!(hard.repath_ticks < easy.repath_ticks);
        assert!(hard.shot_chance_percent > easy.shot_chance_percent);
    }

    #[test]
    fn invalid_percentages_are_rejected() {
        let mut profile = BotProfile::for_difficulty(Difficulty::Normal);
        profile.shot_chance_percent = 101;
        assert_eq!(profile.validate(), Err(BotProfileError::Percent));
    }

    #[test]
    fn unreachable_near_target_loses_to_reachable_far_target() {
        let mut grid = open_grid();
        let self_cell = bevy::math::IVec2::new(1, 1);
        let near_cell = bevy::math::IVec2::new(1, 3);
        let far_cell = bevy::math::IVec2::new(10, 10);
        // Isolate the nearby target's macro cell with steel.
        for (dx, dy) in [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)] {
            wall_macro_cell(&mut grid, near_cell + bevy::math::IVec2::new(dx, dy));
        }
        let self_pos = macro_center(self_cell);
        let near = view(10, Team::DEFENDERS, macro_center(near_cell));
        let far = view(11, Team::DEFENDERS, macro_center(far_cell));
        let tanks = [near, far];

        assert_eq!(
            choose_campaign_target(self_pos, &tanks, &grid),
            BotTarget::Tank {
                player_id: 11,
                cell: far_cell
            }
        );
        assert_eq!(
            choose_pvp_target(self_pos, Team::ENEMIES, &tanks, &[], &grid, false),
            Some(BotTarget::Tank {
                player_id: 11,
                cell: far_cell
            })
        );
    }

    #[test]
    fn campaign_targets_base_when_no_player_is_reachable() {
        let mut grid = open_grid();
        let self_cell = bevy::math::IVec2::new(1, 1);
        let near_cell = bevy::math::IVec2::new(1, 3);
        for (dx, dy) in [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)] {
            wall_macro_cell(&mut grid, near_cell + bevy::math::IVec2::new(dx, dy));
        }
        let tanks = [view(10, Team::DEFENDERS, macro_center(near_cell))];
        assert_eq!(
            choose_campaign_target(macro_center(self_cell), &tanks, &grid),
            BotTarget::Base
        );
    }

    #[test]
    fn pvp_bot_detours_for_powerup_only_when_safe() {
        let grid = open_grid();
        let self_cell = bevy::math::IVec2::new(1, 1);
        let self_pos = macro_center(self_cell);
        let far = view(
            11,
            Team::ENEMIES,
            macro_center(bevy::math::IVec2::new(12, 12)),
        );
        let powerup_entity = Entity::from_raw_u32(77).unwrap();
        let powerups = [(powerup_entity, macro_center(bevy::math::IVec2::new(5, 1)))];
        let tanks = [far];

        assert_eq!(
            choose_pvp_target(self_pos, Team::DEFENDERS, &tanks, &powerups, &grid, true),
            Some(BotTarget::PowerUp {
                entity: powerup_entity,
                cell: bevy::math::IVec2::new(5, 1)
            })
        );
        assert_eq!(
            choose_pvp_target(self_pos, Team::DEFENDERS, &tanks, &powerups, &grid, false),
            Some(BotTarget::Tank {
                player_id: 11,
                cell: bevy::math::IVec2::new(12, 12)
            })
        );
    }

    #[test]
    fn pvp_bot_returns_to_combat_when_powerup_disappears() {
        let grid = open_grid();
        let self_cell = bevy::math::IVec2::new(1, 1);
        let self_pos = macro_center(self_cell);
        let far = view(
            11,
            Team::ENEMIES,
            macro_center(bevy::math::IVec2::new(12, 12)),
        );
        let powerup_entity = Entity::from_raw_u32(77).unwrap();
        let powerups = [(powerup_entity, macro_center(bevy::math::IVec2::new(5, 1)))];
        let tanks = [far];

        assert!(matches!(
            choose_pvp_target(self_pos, Team::DEFENDERS, &tanks, &powerups, &grid, true),
            Some(BotTarget::PowerUp { .. })
        ));
        assert_eq!(
            choose_pvp_target(self_pos, Team::DEFENDERS, &tanks, &[], &grid, true),
            Some(BotTarget::Tank {
                player_id: 11,
                cell: bevy::math::IVec2::new(12, 12)
            })
        );
    }
}
