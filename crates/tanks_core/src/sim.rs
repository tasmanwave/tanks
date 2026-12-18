//! Fixed-tick simulation: match lifecycle, movement, combat, waves, power-ups,
//! respawns, and stage progression.

use bevy::math::IVec2;
use bevy::prelude::*;
use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::{Rng, SeedableRng};

use crate::arena::{ARENA_PX, ArenaGrid, ContentCatalog, GridPos, TANK_SIZE, TILE_SIZE, Tile};
use crate::bots::{BotBrain, BotProfile, BotProfiles, bot_inputs};
use crate::components::{
    BaseDestroyed, Direction, EffectKind, MatchEntity, Owner, PhaseChanged, PowerUpCollected,
    PowerUpDrop, PowerUpKind, Projectile, ShotFired, Tank, TankDestroyed, TankInput, TankKind,
    Team, TileDestroyed, VisualEffect, WorldPos,
};
use crate::config::{
    ArenaEffects, CampaignState, ConfigError, GameMode, MatchConfig, MatchOutcome, MatchPhase,
    MatchState, PendingRespawn, PendingRespawns, PlayerInfo, PlayerRegistry, PlayerSlot, PvpState,
    SimulationAuthority, SimulationPaused, build_player_slots,
};

pub const SIM_HZ: f32 = 60.0;
pub const SIM_DT: f32 = 1.0 / SIM_HZ;
pub const DEFAULT_PORT: u16 = 7777;
pub const MAX_ACTIVE_PROJECTILES: [usize; 4] = [1, 1, 2, 2];
pub const WEAPON_COOLDOWN: [f32; 4] = [0.60, 0.50, 0.40, 0.35];
pub const PLAYER_SPEED: f32 = 64.0;
pub const FAST_SPEED: f32 = 96.0;
pub const BULLET_SPEED: f32 = 256.0;
pub const FAST_BULLET_SPEED: f32 = 384.0;
pub const CAMPAIGN_SPAWN_INTERVAL: f32 = 3.0;
pub const CAMPAIGN_STAGE_COUNT: usize = 5;

#[derive(Resource, Debug)]
pub struct MatchRng(pub ChaCha8Rng);

impl MatchRng {
    pub fn new(seed: u64) -> Self {
        Self(ChaCha8Rng::seed_from_u64(seed))
    }

    pub fn next_u32(&mut self) -> u32 {
        self.0.next_u32()
    }

    pub fn chance(&mut self, percent: u8) -> bool {
        if percent == 0 {
            return false;
        }
        if percent >= 100 {
            return true;
        }
        self.next_u32() % 100 < u32::from(percent)
    }

    pub fn index(&mut self, len: usize) -> Option<usize> {
        (len > 0).then(|| self.next_u32() as usize % len)
    }
}

#[derive(Resource, Debug, Default, Clone, Copy)]
pub struct SimTick(pub u64);

#[derive(Resource, Debug, Default, Clone, Copy)]
pub struct StageLoadRequest(pub usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimSet {
    Timers,
    Inputs,
    Movement,
    Firing,
    Projectiles,
    PowerUps,
    Waves,
}

pub struct SimPlugin;

impl Plugin for SimPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Time::<Fixed>::from_hz(SIM_HZ as f64))
            .init_resource::<SimTick>()
            .init_resource::<SimulationPaused>()
            .init_resource::<SimulationAuthority>()
            .init_resource::<PendingRespawns>()
            .init_resource::<ArenaEffects>()
            .init_resource::<BotProfiles>()
            .add_message::<ShotFired>()
            .add_message::<TankDestroyed>()
            .add_message::<TileDestroyed>()
            .add_message::<PowerUpCollected>()
            .add_message::<BaseDestroyed>()
            .add_message::<crate::components::MatchEnded>()
            .add_message::<PhaseChanged>()
            .add_message::<VisualEffect>()
            .add_systems(
                FixedUpdate,
                (
                    tick_clock,
                    advance_phase,
                    cleanup_finished_bots,
                    apply_stage_load,
                    tick_tank_timers,
                    bot_inputs,
                    move_tanks,
                    fire_tanks,
                    move_projectiles,
                    collect_powerups,
                    update_effects_and_respawns,
                    spawn_campaign_waves,
                )
                    .chain()
                    .run_if(match_exists)
                    .run_if(not_paused)
                    .run_if(authoritative),
            );
    }
}

fn match_exists(state: Option<Res<MatchState>>) -> bool {
    state.is_some()
}

fn not_paused(paused: Res<SimulationPaused>) -> bool {
    !paused.0
}

fn authoritative(authority: Res<SimulationAuthority>) -> bool {
    authority.0
}

fn tick_clock(mut clock: ResMut<SimTick>, mut state: Option<ResMut<MatchState>>) {
    clock.0 = clock.0.wrapping_add(1);
    if let Some(state) = state.as_mut()
        && state.phase == MatchPhase::Playing
    {
        state.elapsed += SIM_DT;
        state.round_elapsed += SIM_DT;
    }
}

/// Starts a local campaign or PvP match. The content catalog must already be
/// inserted by the application or test harness.
pub fn begin_match(
    world: &mut World,
    config: MatchConfig,
    names: Vec<String>,
    seed: u64,
) -> Result<(), String> {
    begin_match_with_score(world, config, names, seed, 0)
}

pub fn begin_match_with_score(
    world: &mut World,
    config: MatchConfig,
    names: Vec<String>,
    seed: u64,
    initial_score: u64,
) -> Result<(), String> {
    config
        .validate_local()
        .map_err(|err: ConfigError| err.to_string())?;
    let slots = build_player_slots(&config, &names);
    begin_match_with_slots(world, config, slots, seed, initial_score)
}

/// Starts a match with an explicit roster. Used by the network host so that
/// remote players occupy the same authoritative simulation as the host.
pub fn begin_match_with_slots(
    world: &mut World,
    config: MatchConfig,
    slots: Vec<PlayerSlot>,
    seed: u64,
    initial_score: u64,
) -> Result<(), String> {
    let catalog = world
        .get_resource::<ContentCatalog>()
        .cloned()
        .ok_or_else(|| "content catalog is not loaded".to_string())?;
    if slots.len() > 4 {
        return Err("a match can have at most 4 player slots".into());
    }

    let (grid, stage_roster) = if config.mode == GameMode::Campaign {
        let stage = catalog
            .stage(config.stage_index)
            .ok_or_else(|| "campaign stage is missing".to_string())?;
        (stage.grid.clone(), Some(stage.def.enemy_roster.clone()))
    } else {
        let arena = catalog
            .arena(config.arena_index)
            .ok_or_else(|| "PvP arena is missing".to_string())?;
        (arena.grid.clone(), None)
    };

    // Resolve every spawn before touching the world so a failed start never
    // leaves a partially created match behind.
    let anchors = campaign_spawn_anchors(&grid);
    let mut occupied = Vec::with_capacity(slots.len());
    let mut spawn_positions = Vec::with_capacity(slots.len());
    for slot in &slots {
        let spawn = if config.mode == GameMode::Campaign {
            grid.free_spawn_with_fallback(&grid.player_spawns, &occupied, &anchors)
        } else {
            pvp_spawn_for_team(&grid, &config, slot.team, &occupied)
        };
        let Some(spawn) = spawn else {
            return Err("no free spawn point for a player".into());
        };
        occupied.push(spawn.center());
        spawn_positions.push(spawn);
    }

    cleanup_match_entities(world);

    let mut registry = PlayerRegistry::default();
    for slot in &slots {
        registry.add(slot);
    }
    let mut state = MatchState::new(&config, seed);
    state.score = initial_score;
    state.stage_start_score = initial_score;

    world.insert_resource(config.clone());
    world.insert_resource(registry.clone());
    world.insert_resource(state);
    world.insert_resource(grid.clone());
    world.insert_resource(MatchRng::new(seed));
    world.insert_resource(PendingRespawns::default());
    world.insert_resource(ArenaEffects::default());
    world.insert_resource(PvpState::default());
    world.insert_resource(CampaignState::default());
    world.insert_resource(SimulationPaused(false));
    world.insert_resource(SimulationAuthority(true));
    if world.get_resource::<BotProfiles>().is_none() {
        world.insert_resource(BotProfiles::default());
    }

    if let Some(roster) = stage_roster {
        let humans = registry.human_count().max(1);
        let total = 20 + 5 * humans.saturating_sub(1);
        let campaign_roster: Vec<TankKind> = (0..total)
            .map(|index| roster[index % roster.len()])
            .collect();
        let active_limit = (4 + humans.saturating_sub(1)).min(6);
        world.insert_resource(CampaignState {
            roster: campaign_roster,
            spawned: 0,
            destroyed: 0,
            spawn_timer: CAMPAIGN_SPAWN_INTERVAL,
            active_limit,
            player_count: humans,
            next_enemy_id: 1000,
        });
    }

    // Spawn human players (and PvP bots) at the precomputed spawn points.
    for (slot, spawn) in slots.iter().zip(spawn_positions) {
        spawn_tank_entity(
            world,
            slot,
            TankKind::Player,
            spawn.center(),
            slot.team,
            slot.local_slot,
            slot.is_bot,
            false,
            if slot.is_bot { 0 } else { 3 },
            config.difficulty,
        );
    }

    Ok(())
}

fn campaign_spawn_anchors(grid: &ArenaGrid) -> Vec<Vec2> {
    let mut anchors: Vec<Vec2> = grid
        .player_spawns
        .iter()
        .map(|spawn| spawn.center())
        .collect();
    if let Some(base) = grid.base_center() {
        anchors.push(base);
    }
    anchors
}

fn pvp_spawn_for_team(
    grid: &ArenaGrid,
    config: &MatchConfig,
    team: Team,
    occupied: &[Vec2],
) -> Option<GridPos> {
    let candidates: Vec<GridPos> = if config.mode == GameMode::PvpTeams {
        let start = usize::from(team.0.min(1)) * 2;
        grid.pvp_spawns
            .get(start..start + 2)
            .map(<[GridPos]>::to_vec)
            .unwrap_or_default()
    } else {
        grid.pvp_spawns.clone()
    };
    grid.free_spawn(&candidates, occupied)
}

/// At match end bots stop acting and are removed; human tanks stay available
/// for the results presentation until the session is cleared.
fn cleanup_finished_bots(
    mut commands: Commands,
    state: Res<MatchState>,
    bots: Query<Entity, (With<MatchEntity>, With<BotBrain>)>,
) {
    if state.phase != MatchPhase::Results {
        return;
    }
    for entity in &bots {
        commands.entity(entity).despawn();
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_tank_entity(
    world: &mut World,
    slot: &PlayerSlot,
    kind: TankKind,
    pos: Vec2,
    team: Team,
    local_slot: Option<u8>,
    is_bot: bool,
    carrier: bool,
    lives: u8,
    difficulty: crate::config::Difficulty,
) -> Entity {
    let mut tank = Tank::new(kind);
    tank.is_bot = is_bot;
    tank.local_slot = local_slot;
    tank.carrier = carrier;
    tank.lives = lives;
    tank.spawn_protection = 2.0;
    let profile = world
        .get_resource::<BotProfiles>()
        .map(|profiles| profiles.get(difficulty).clone())
        .unwrap_or_else(|| BotProfile::for_difficulty(difficulty));
    let mut entity = world.spawn((
        MatchEntity,
        tank,
        TankInput::default(),
        WorldPos(pos),
        Owner {
            player_id: slot.id,
            team,
            name: slot.name.clone(),
        },
    ));
    if is_bot {
        entity.insert(BotBrain::new(difficulty, profile));
    }
    entity.id()
}

fn cleanup_match_entities(world: &mut World) {
    let entities: Vec<Entity> = {
        let mut query = world.query_filtered::<Entity, With<MatchEntity>>();
        query.iter(world).collect()
    };
    for entity in entities {
        world.despawn(entity);
    }
}

/// Remove a network player's tank and registry entry. The host keeps running
/// the match for the remaining players.
pub fn remove_network_player(world: &mut World, player_id: u32) {
    let entities: Vec<Entity> = {
        let mut query = world.query_filtered::<Entity, (With<MatchEntity>, With<Owner>)>();
        query
            .iter(world)
            .filter(|entity| {
                world
                    .get::<Owner>(*entity)
                    .is_some_and(|owner| owner.player_id == player_id)
            })
            .collect()
    };
    for entity in entities {
        world.despawn(entity);
    }
    if let Some(mut registry) = world.get_resource_mut::<PlayerRegistry>() {
        registry.remove(player_id);
    }
    if let Some(mut pending) = world.get_resource_mut::<PendingRespawns>() {
        pending.0.retain(|respawn| respawn.player_id != player_id);
    }
}

pub fn clear_match(world: &mut World) {
    cleanup_match_entities(world);
    world.remove_resource::<MatchState>();
    world.remove_resource::<MatchConfig>();
    world.remove_resource::<PlayerRegistry>();
    world.remove_resource::<CampaignState>();
    world.remove_resource::<PvpState>();
    world.remove_resource::<PendingRespawns>();
    world.remove_resource::<ArenaEffects>();
    world.remove_resource::<MatchRng>();
}

#[allow(clippy::too_many_arguments)]
fn advance_phase(
    mut commands: Commands,
    mut state: Option<ResMut<MatchState>>,
    config: Res<MatchConfig>,
    registry: Res<PlayerRegistry>,
    campaign: Res<CampaignState>,
    tanks: Query<(&Tank, &Owner)>,
    mut phase_events: MessageWriter<PhaseChanged>,
    mut end_events: MessageWriter<crate::components::MatchEnded>,
) {
    let Some(state) = state.as_mut() else {
        return;
    };
    match state.phase {
        MatchPhase::Countdown => {
            state.countdown -= SIM_DT;
            if state.countdown <= 0.0 {
                state.countdown = 0.0;
                state.phase = MatchPhase::Playing;
                state.round_elapsed = 0.0;
                phase_events.write(PhaseChanged);
            }
        }
        MatchPhase::Playing => {
            if state.base_destroyed && config.mode == GameMode::Campaign {
                state.phase = MatchPhase::Results;
                state.outcome = Some(MatchOutcome::Defeat);
                end_events.write(crate::components::MatchEnded);
                phase_events.write(PhaseChanged);
                return;
            }

            if config.mode == GameMode::Campaign {
                if campaign.destroyed as usize >= campaign.roster.len()
                    && campaign.spawned as usize >= campaign.roster.len()
                {
                    let bonus = 1000 * (state.stage_index as u64 + 1);
                    state.score += bonus;
                    state.stages_cleared += 1;
                    let next = state.stage_index + 1;
                    state.pending_stage_advance = Some(next);
                    state.phase = MatchPhase::StageTransition;
                    state.transition_timer = 3.0;
                    phase_events.write(PhaseChanged);
                    return;
                }
                let any_human = registry
                    .players
                    .iter()
                    .any(|p| !p.is_bot && !p.is_campaign_enemy);
                let any_can_continue = registry
                    .players
                    .iter()
                    .filter(|p| !p.is_bot && !p.is_campaign_enemy)
                    .any(|p| !p.eliminated && p.lives > 0);
                let any_alive = tanks
                    .iter()
                    .any(|(tank, owner)| tank.alive && owner.team == Team::DEFENDERS);
                if !any_can_continue && !any_alive && any_human {
                    state.phase = MatchPhase::Results;
                    state.outcome = Some(MatchOutcome::Defeat);
                    end_events.write(crate::components::MatchEnded);
                    phase_events.write(PhaseChanged);
                }
            } else {
                if state.round_elapsed >= config.time_limit_seconds() {
                    state.outcome = Some(pvp_time_outcome(&config, state, &registry));
                    state.phase = MatchPhase::Results;
                    end_events.write(crate::components::MatchEnded);
                    phase_events.write(PhaseChanged);
                }
            }
        }
        MatchPhase::StageTransition => {
            state.transition_timer -= SIM_DT;
            if state.transition_timer <= 0.0 {
                state.transition_timer = 0.0;
                if let Some(next) = state.pending_stage_advance.take() {
                    if next >= CAMPAIGN_STAGE_COUNT {
                        state.phase = MatchPhase::Results;
                        state.outcome = Some(MatchOutcome::Victory);
                        end_events.write(crate::components::MatchEnded);
                        phase_events.write(PhaseChanged);
                    } else {
                        commands.insert_resource(StageLoadRequest(next));
                    }
                }
            }
        }
        MatchPhase::Results | MatchPhase::Lobby => {}
    }
}

fn pvp_time_outcome(
    config: &MatchConfig,
    state: &MatchState,
    registry: &PlayerRegistry,
) -> MatchOutcome {
    if config.mode == GameMode::PvpTeams {
        match state.team_scores[0].cmp(&state.team_scores[1]) {
            std::cmp::Ordering::Greater => MatchOutcome::TeamWin(0),
            std::cmp::Ordering::Less => MatchOutcome::TeamWin(1),
            std::cmp::Ordering::Equal => MatchOutcome::Draw,
        }
    } else {
        let mut best: Option<&PlayerInfo> = None;
        let mut tied = false;
        for player in registry.displayed() {
            match best {
                None => best = Some(player),
                Some(current) if player.score > current.score => {
                    best = Some(player);
                    tied = false;
                }
                Some(current) if player.score == current.score => tied = true,
                _ => {}
            }
        }
        match (best, tied) {
            (Some(player), false) => MatchOutcome::Winner(player.id),
            _ => MatchOutcome::Draw,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_stage_load(
    mut commands: Commands,
    request: Option<Res<StageLoadRequest>>,
    catalog: Option<Res<ContentCatalog>>,
    config: Option<Res<MatchConfig>>,
    profiles: Res<BotProfiles>,
    mut state: Option<ResMut<MatchState>>,
    mut registry: Option<ResMut<PlayerRegistry>>,
    mut grid: Option<ResMut<ArenaGrid>>,
    mut campaign: Option<ResMut<CampaignState>>,
    mut effects: Option<ResMut<ArenaEffects>>,
    mut pending: Option<ResMut<PendingRespawns>>,
    entities: Query<Entity, With<MatchEntity>>,
    mut phase_events: MessageWriter<PhaseChanged>,
) {
    let (Some(request), Some(catalog), Some(config), Some(state), Some(registry), Some(grid)) = (
        request,
        catalog,
        config,
        state.as_mut(),
        registry.as_mut(),
        grid.as_mut(),
    ) else {
        return;
    };
    let stage = match catalog.stage(request.0) {
        Some(stage) => stage,
        None => return,
    };

    for entity in &entities {
        commands.entity(entity).despawn();
    }
    registry.players.retain(|player| !player.is_campaign_enemy);
    registry.reset_campaign_stage();
    if let Some(pending) = pending.as_mut() {
        pending.0.clear();
    }
    if let Some(effects) = effects.as_mut() {
        **effects = ArenaEffects::default();
    }
    if let Some(campaign) = campaign.as_mut() {
        let humans = registry.human_count().max(1);
        let total = 20 + 5 * humans.saturating_sub(1);
        let roster = (0..total)
            .map(|index| stage.def.enemy_roster[index % stage.def.enemy_roster.len()])
            .collect();
        **campaign = CampaignState {
            roster,
            spawned: 0,
            destroyed: 0,
            spawn_timer: CAMPAIGN_SPAWN_INTERVAL,
            active_limit: (4 + humans.saturating_sub(1)).min(6),
            player_count: humans,
            next_enemy_id: 1000,
        };
    }
    **grid = stage.grid.clone();
    state.stage_index = request.0;
    state.stage_start_score = state.score;
    state.phase = MatchPhase::Countdown;
    state.countdown = 3.0;
    state.round_elapsed = 0.0;
    state.base_destroyed = false;
    state.pending_stage_advance = None;
    state.transition_timer = 0.0;
    commands.remove_resource::<StageLoadRequest>();

    let mut occupied: Vec<Vec2> = Vec::new();
    let anchors = campaign_spawn_anchors(grid);
    for player in registry.players.iter().filter(|p| !p.is_campaign_enemy) {
        let preferred = player
            .local_slot
            .and_then(|slot| grid.player_spawns.get(usize::from(slot)).copied())
            .filter(|spawn| {
                !occupied
                    .iter()
                    .any(|occupied| occupied.distance(spawn.center()) < 1.0)
            });
        let spawn = preferred
            .or_else(|| grid.free_spawn_with_fallback(&grid.player_spawns, &occupied, &anchors));
        let Some(spawn) = spawn else {
            continue;
        };
        occupied.push(spawn.center());
        let slot = PlayerSlot {
            id: player.id,
            name: player.name.clone(),
            team: player.team,
            is_bot: player.is_bot,
            local_slot: player.local_slot,
        };
        spawn_tank_commands(
            &mut commands,
            &slot,
            TankKind::Player,
            spawn.center(),
            player.team,
            player.local_slot,
            player.is_bot,
            false,
            player.lives.max(1),
            config.difficulty,
            profiles.get(config.difficulty).clone(),
        );
    }
    phase_events.write(PhaseChanged);
}

#[allow(clippy::too_many_arguments)]
fn spawn_tank_commands(
    commands: &mut Commands,
    slot: &PlayerSlot,
    kind: TankKind,
    pos: Vec2,
    team: Team,
    local_slot: Option<u8>,
    is_bot: bool,
    carrier: bool,
    lives: u8,
    difficulty: crate::config::Difficulty,
    profile: BotProfile,
) {
    let mut tank = Tank::new(kind);
    tank.is_bot = is_bot;
    tank.local_slot = local_slot;
    tank.carrier = carrier;
    tank.lives = lives;
    tank.spawn_protection = 2.0;
    let mut entity = commands.spawn((
        MatchEntity,
        tank,
        TankInput::default(),
        WorldPos(pos),
        Owner {
            player_id: slot.id,
            team,
            name: slot.name.clone(),
        },
    ));
    if is_bot {
        entity.insert(BotBrain::new(difficulty, profile));
    }
}

fn tick_tank_timers(mut tanks: Query<&mut Tank>, state: Res<MatchState>) {
    if state.phase != MatchPhase::Playing {
        return;
    }
    for mut tank in &mut tanks {
        if !tank.alive {
            continue;
        }
        tank.cooldown = (tank.cooldown - SIM_DT).max(0.0);
        tank.spawn_protection = (tank.spawn_protection - SIM_DT).max(0.0);
        tank.shield = (tank.shield - SIM_DT).max(0.0);
        tank.speed_boost = (tank.speed_boost - SIM_DT).max(0.0);
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn move_tanks(
    mut set: ParamSet<(
        Query<(Entity, &mut Tank, &mut WorldPos, &TankInput, &Owner)>,
        Query<(Entity, &Tank, &WorldPos)>,
    )>,
    grid: Res<ArenaGrid>,
    config: Res<MatchConfig>,
    effects: Res<ArenaEffects>,
    state: Res<MatchState>,
) {
    if state.phase != MatchPhase::Playing {
        return;
    }
    let mut snapshot: Vec<(Entity, Vec2)> = set
        .p1()
        .iter()
        .filter(|(_, tank, _)| tank.alive)
        .map(|(entity, _, pos)| (entity, pos.0))
        .collect();

    for (entity, mut tank, mut pos, input, owner) in &mut set.p0() {
        if !tank.alive {
            continue;
        }
        if config.mode == GameMode::Campaign
            && owner.team == Team::ENEMIES
            && effects.clock_timer > 0.0
        {
            tank.velocity = Vec2::ZERO;
            continue;
        }
        let on_ice = grid.is_on_ice(pos.0);
        let speed = tank.speed * if tank.speed_boost > 0.0 { 1.3 } else { 1.0 };

        let Some(direction) = input.direction else {
            if on_ice {
                let decel = 300.0 * SIM_DT;
                tank.velocity = move_towards(tank.velocity, Vec2::ZERO, decel);
            } else {
                tank.velocity = Vec2::ZERO;
            }
            apply_tank_motion(&mut tank, &mut pos, &snapshot, entity, &grid);
            update_snapshot(&mut snapshot, entity, pos.0);
            continue;
        };

        let same_axis = direction == tank.facing || direction == tank.facing.opposite();
        let mut accepted = same_axis;
        let mut moving_direction = tank.facing;
        if direction != tank.facing && direction.is_perpendicular(tank.facing) {
            let mut candidate = pos.0;
            if direction == Direction::Left || direction == Direction::Right {
                let lane = snap_lane(pos.0.y);
                if (pos.0.y - lane).abs() <= 16.0 + 0.01 {
                    candidate.y = lane;
                }
            } else {
                let lane = snap_lane(pos.0.x);
                if (pos.0.x - lane).abs() <= 16.0 + 0.01 {
                    candidate.x = lane;
                }
            }
            let blocked = grid.tank_blocked(candidate)
                || snapshot.iter().any(|(other, other_pos)| {
                    *other != entity && tanks_overlap(candidate, *other_pos)
                });
            if !blocked {
                pos.0 = candidate;
                accepted = true;
                moving_direction = direction;
            }
        } else if direction == tank.facing.opposite() || direction == tank.facing {
            moving_direction = direction;
        }

        if accepted {
            tank.facing = moving_direction;
        }

        if on_ice {
            let target = moving_direction.vector() * speed;
            let accel = 450.0 * SIM_DT;
            tank.velocity = move_towards(tank.velocity, target, accel);
        } else {
            tank.velocity = moving_direction.vector() * speed;
        }
        apply_tank_motion(&mut tank, &mut pos, &snapshot, entity, &grid);
        update_snapshot(&mut snapshot, entity, pos.0);
    }
}

fn update_snapshot(snapshot: &mut [(Entity, Vec2)], entity: Entity, pos: Vec2) {
    if let Some(entry) = snapshot.iter_mut().find(|(e, _)| *e == entity) {
        entry.1 = pos;
    }
}

fn apply_tank_motion(
    tank: &mut Tank,
    pos: &mut WorldPos,
    snapshot: &[(Entity, Vec2)],
    entity: Entity,
    grid: &ArenaGrid,
) {
    if tank.velocity == Vec2::ZERO {
        return;
    }
    let next = pos.0 + tank.velocity * SIM_DT;
    let blocked = grid.tank_blocked(next)
        || snapshot
            .iter()
            .any(|(other, other_pos)| *other != entity && tanks_overlap(next, *other_pos));
    if blocked {
        tank.velocity = Vec2::ZERO;
        return;
    }
    pos.0 = next;
}

fn tanks_overlap(a: Vec2, b: Vec2) -> bool {
    let half = TANK_SIZE - 0.01;
    (a.x - b.x).abs() < half && (a.y - b.y).abs() < half
}

fn snap_lane(value: f32) -> f32 {
    ((value - TILE_SIZE) / (TILE_SIZE * 2.0)).round() * (TILE_SIZE * 2.0) + TILE_SIZE
}

fn move_towards(current: Vec2, target: Vec2, max_delta: f32) -> Vec2 {
    let delta = target - current;
    let len = delta.length();
    if len <= max_delta || len == 0.0 {
        target
    } else {
        current + delta / len * max_delta
    }
}

#[allow(clippy::too_many_arguments)]
fn fire_tanks(
    mut commands: Commands,
    mut tanks: Query<(&mut Tank, &TankInput, &Owner, &WorldPos)>,
    projectiles: Query<&Projectile>,
    config: Res<MatchConfig>,
    effects: Res<ArenaEffects>,
    state: Res<MatchState>,
    mut shots: MessageWriter<ShotFired>,
    mut visuals: MessageWriter<VisualEffect>,
) {
    if state.phase != MatchPhase::Playing {
        return;
    }
    let mut active: Vec<(u32, usize)> = Vec::new();
    for projectile in &projectiles {
        if !projectile.cosmetic {
            if let Some(entry) = active.iter_mut().find(|(id, _)| *id == projectile.owner_id) {
                entry.1 += 1;
            } else {
                active.push((projectile.owner_id, 1));
            }
        }
    }

    for (mut tank, input, owner, pos) in &mut tanks {
        if !tank.alive || !input.fire {
            continue;
        }
        if config.mode == GameMode::Campaign
            && owner.team == Team::ENEMIES
            && effects.clock_timer > 0.0
        {
            continue;
        }
        if tank.cooldown > 0.0 {
            continue;
        }
        let limit = if tank.kind == TankKind::Player {
            MAX_ACTIVE_PROJECTILES[usize::from(tank.tier.saturating_sub(1).min(3))]
        } else {
            1
        };
        let active_count = active
            .iter()
            .find(|(id, _)| *id == owner.player_id)
            .map_or(0, |(_, count)| *count);
        if active_count >= limit {
            continue;
        }
        let can_break_steel = tank.kind == TankKind::Player && tank.tier >= 4;
        let speed = match tank.kind {
            TankKind::Player if tank.tier >= 2 => FAST_BULLET_SPEED,
            TankKind::Power => FAST_BULLET_SPEED,
            _ => BULLET_SPEED,
        };
        let cooldown = if tank.kind == TankKind::Player {
            WEAPON_COOLDOWN[usize::from(tank.tier.saturating_sub(1).min(3))]
        } else {
            match tank.kind {
                TankKind::Power => 0.40,
                TankKind::Armor => 0.75,
                TankKind::Fast => 0.95,
                _ => 0.85,
            }
        };
        tank.shot_seq = tank.shot_seq.wrapping_add(1);
        tank.cooldown = cooldown;
        tank.spawn_protection = 0.0;
        let muzzle = pos.0 + tank.facing.vector() * (TANK_SIZE * 0.5 + 4.0);
        commands.spawn((
            MatchEntity,
            Projectile {
                owner_id: owner.player_id,
                team: owner.team,
                damage: 1,
                speed,
                direction: tank.facing,
                can_break_steel,
                shot_seq: tank.shot_seq,
                cosmetic: false,
            },
            WorldPos(muzzle),
        ));
        if let Some(entry) = active.iter_mut().find(|(id, _)| *id == owner.player_id) {
            entry.1 += 1;
        } else {
            active.push((owner.player_id, 1));
        }
        shots.write(ShotFired {
            position: muzzle,
            direction: tank.facing,
            owner_id: owner.player_id,
            shot_seq: tank.shot_seq,
        });
        visuals.write(VisualEffect {
            kind: EffectKind::MuzzleFlash,
            position: muzzle,
        });
    }
}

#[derive(Debug, Clone)]
struct ProjectileSnapshot {
    entity: Entity,
    old: Vec2,
    new: Vec2,
    owner_id: u32,
    team: Team,
    damage: i32,
    can_break_steel: bool,
}

#[allow(clippy::too_many_arguments)]
#[allow(clippy::type_complexity)]
fn move_projectiles(
    mut commands: Commands,
    mut projectiles_and_tanks: ParamSet<(
        Query<(Entity, &mut Projectile, &mut WorldPos)>,
        Query<(Entity, &mut Tank, &Owner, &WorldPos)>,
    )>,
    drops: Query<(Entity, &PowerUpDrop)>,
    mut grid: ResMut<ArenaGrid>,
    mut state: ResMut<MatchState>,
    mut registry: ResMut<PlayerRegistry>,
    mut pending: ResMut<PendingRespawns>,
    mut campaign: ResMut<CampaignState>,
    mut rng: ResMut<MatchRng>,
    config: Res<MatchConfig>,
    mut destroyed_events: MessageWriter<TankDestroyed>,
    mut tile_events: MessageWriter<TileDestroyed>,
    mut base_events: MessageWriter<BaseDestroyed>,
    mut visual_events: MessageWriter<VisualEffect>,
    mut end_events: MessageWriter<crate::components::MatchEnded>,
) {
    if state.phase != MatchPhase::Playing {
        return;
    }
    let mut shots = Vec::new();
    for (entity, projectile, mut pos) in &mut projectiles_and_tanks.p0() {
        if projectile.cosmetic {
            continue;
        }
        let old = pos.0;
        let new = old + projectile.direction.vector() * projectile.speed * SIM_DT;
        pos.0 = new;
        shots.push(ProjectileSnapshot {
            entity,
            old,
            new,
            owner_id: projectile.owner_id,
            team: projectile.team,
            damage: projectile.damage,
            can_break_steel: projectile.can_break_steel,
        });
    }
    shots.sort_by_key(|shot| shot.entity.to_bits());
    let mut removed: Vec<Entity> = Vec::new();

    // Opposing projectiles cancel before terrain or tank hits.
    for i in 0..shots.len() {
        if removed.contains(&shots[i].entity) {
            continue;
        }
        for j in (i + 1)..shots.len() {
            if removed.contains(&shots[j].entity) {
                continue;
            }
            if shots[i].owner_id != shots[j].owner_id && shots[i].new.distance(shots[j].new) < 16.0
            {
                removed.push(shots[i].entity);
                removed.push(shots[j].entity);
                break;
            }
        }
    }

    let occupied: Vec<Vec2> = projectiles_and_tanks
        .p1()
        .iter()
        .filter(|(_, tank, _, _)| tank.alive)
        .map(|(_, _, _, pos)| pos.0)
        .collect();
    let mut powerup_exists = !drops.is_empty();

    for shot in &shots {
        if removed.contains(&shot.entity) {
            continue;
        }
        let delta = shot.new - shot.old;
        let steps = (delta.length() / 4.0).ceil().max(1.0) as i32;
        let mut hit = false;
        for step in 1..=steps {
            let point = shot.old + delta * (step as f32 / steps as f32);
            // Tanks first: damage only the first tank reached.
            let mut hit_tank: Option<(Entity, u32, Team, TankKind, Vec2, bool, bool)> = None;
            for (entity, tank, owner, pos) in projectiles_and_tanks.p1().iter() {
                if !tank.alive || owner.player_id == shot.owner_id {
                    continue;
                }
                let same_team = owner.team == shot.team;
                let campaign_enemy_pair = config.mode == GameMode::Campaign
                    && owner.team == Team::ENEMIES
                    && shot.team == Team::ENEMIES;
                if same_team && (!config.friendly_fire || campaign_enemy_pair) {
                    continue;
                }
                if (point.x - pos.0.x).abs() < TANK_SIZE * 0.5
                    && (point.y - pos.0.y).abs() < TANK_SIZE * 0.5
                {
                    hit_tank = Some((
                        entity,
                        owner.player_id,
                        owner.team,
                        tank.kind,
                        pos.0,
                        tank.spawn_protection > 0.0 || tank.shield > 0.0,
                        tank.carrier,
                    ));
                    break;
                }
            }
            if let Some((
                entity,
                victim_id,
                victim_team,
                victim_kind,
                victim_pos,
                shielded,
                carrier,
            )) = hit_tank
            {
                if shielded {
                    removed.push(shot.entity);
                    visual_events.write(VisualEffect {
                        kind: EffectKind::HitSpark,
                        position: point,
                    });
                    hit = true;
                    break;
                }
                let destroyed = {
                    if let Ok((_, mut tank, _, _)) = projectiles_and_tanks.p1().get_mut(entity) {
                        tank.hp -= shot.damage;
                        tank.hp <= 0
                    } else {
                        false
                    }
                };
                if destroyed {
                    if let Ok((_, mut tank, _, _)) = projectiles_and_tanks.p1().get_mut(entity) {
                        tank.alive = false;
                    }
                    handle_tank_destroyed(
                        &mut commands,
                        &mut registry,
                        &mut state,
                        &mut pending,
                        &mut campaign,
                        &mut rng,
                        &config,
                        &grid,
                        &mut destroyed_events,
                        &mut visual_events,
                        &mut end_events,
                        victim_id,
                        victim_team,
                        victim_kind,
                        victim_pos,
                        Some(shot.owner_id),
                        carrier,
                        &occupied,
                        &mut powerup_exists,
                    );
                    commands.entity(entity).despawn();
                }
                removed.push(shot.entity);
                visual_events.write(VisualEffect {
                    kind: EffectKind::HitSpark,
                    position: point,
                });
                hit = true;
                break;
            }
            // Terrain.
            let Some((x, y, tile)) = grid.tile_at_world(point) else {
                removed.push(shot.entity);
                hit = true;
                break;
            };
            match tile {
                Tile::Brick => {
                    grid.set_tile(x, y, Tile::Empty);
                    tile_events.write(TileDestroyed {
                        position: IVec2::new(x, y),
                        tile,
                    });
                    removed.push(shot.entity);
                    hit = true;
                    break;
                }
                Tile::Steel => {
                    if shot.can_break_steel {
                        grid.set_tile(x, y, Tile::Empty);
                        tile_events.write(TileDestroyed {
                            position: IVec2::new(x, y),
                            tile,
                        });
                    }
                    removed.push(shot.entity);
                    hit = true;
                    break;
                }
                Tile::Base => {
                    destroy_base(&mut grid, &mut state, &mut base_events, &mut end_events);
                    removed.push(shot.entity);
                    hit = true;
                    break;
                }
                _ => {}
            }
        }
        if !hit
            && (shot.new.x < 0.0
                || shot.new.y < 0.0
                || shot.new.x > ARENA_PX
                || shot.new.y > ARENA_PX)
        {
            removed.push(shot.entity);
        }
    }

    for entity in removed {
        commands.entity(entity).despawn();
    }
}

fn destroy_base(
    grid: &mut ArenaGrid,
    state: &mut MatchState,
    base_events: &mut MessageWriter<BaseDestroyed>,
    end_events: &mut MessageWriter<crate::components::MatchEnded>,
) {
    if grid.base_destroyed {
        return;
    }
    grid.base_destroyed = true;
    state.base_destroyed = true;
    if let Some(anchor) = grid.base_anchor {
        for dy in 0..2 {
            for dx in 0..2 {
                grid.set_tile(anchor.x + dx, anchor.y + dy, Tile::Empty);
            }
        }
    }
    base_events.write(BaseDestroyed);
    if state.mode == GameMode::Campaign {
        state.phase = MatchPhase::Results;
        state.outcome = Some(MatchOutcome::Defeat);
        end_events.write(crate::components::MatchEnded);
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_tank_destroyed(
    commands: &mut Commands,
    registry: &mut PlayerRegistry,
    state: &mut MatchState,
    pending: &mut PendingRespawns,
    campaign: &mut CampaignState,
    rng: &mut MatchRng,
    config: &MatchConfig,
    grid: &ArenaGrid,
    destroyed_events: &mut MessageWriter<TankDestroyed>,
    visual_events: &mut MessageWriter<VisualEffect>,
    end_events: &mut MessageWriter<crate::components::MatchEnded>,
    victim_id: u32,
    victim_team: Team,
    victim_kind: TankKind,
    victim_pos: Vec2,
    killer_id: Option<u32>,
    carrier: bool,
    occupied: &[Vec2],
    powerup_exists: &mut bool,
) {
    destroyed_events.write(TankDestroyed {
        position: victim_pos,
        kind: victim_kind,
        owner_id: victim_id,
        killer_id,
    });
    visual_events.write(VisualEffect {
        kind: EffectKind::Explosion,
        position: victim_pos,
    });
    let (is_enemy, is_human) = {
        let Some(victim) = registry.get_mut(victim_id) else {
            return;
        };
        victim.deaths = victim.deaths.saturating_add(1);
        (
            victim.is_campaign_enemy,
            !victim.is_bot && !victim.is_campaign_enemy,
        )
    };
    if let Some(killer_id) = killer_id.filter(|id| *id != victim_id)
        && let Some(killer) = registry.get_mut(killer_id)
    {
        killer.kills = killer.kills.saturating_add(1);
        if config.mode.is_pvp() {
            if config.mode == GameMode::PvpTeams {
                // A teamkill never awards a point to the killer's team.
                if killer.team != victim_team {
                    killer.score = killer.score.saturating_add(1);
                    let index = usize::from(killer.team.0.min(1));
                    state.team_scores[index] = state.team_scores[index].saturating_add(1);
                }
            } else {
                killer.score = killer.score.saturating_add(1);
            }
        }
    }

    if is_enemy {
        state.enemies_destroyed += 1;
        campaign.destroyed += 1;
        state.score = state.score.saturating_add(victim_kind.points());
        if carrier && !*powerup_exists {
            maybe_drop_powerup(commands, grid, occupied, rng);
            *powerup_exists = true;
        }
    } else if is_human && config.mode == GameMode::Campaign {
        if let Some(info) = registry.get_mut(victim_id) {
            if info.lives > 0 {
                info.lives -= 1;
            }
            if info.lives == 0 {
                info.eliminated = true;
            }
        }
        let should_respawn = registry.get(victim_id).is_some_and(|info| !info.eliminated);
        if should_respawn {
            pending.0.push(PendingRespawn {
                player_id: victim_id,
                timer: 2.0,
                pvp: false,
            });
        }
    } else if config.mode.is_pvp() {
        pending.0.push(PendingRespawn {
            player_id: victim_id,
            timer: 3.0,
            pvp: true,
        });
    }

    if config.mode.is_pvp() {
        if config.mode == GameMode::PvpFfa {
            if let Some(killer_id) = killer_id
                && let Some(killer) = registry.get(killer_id)
                && killer.score >= u64::from(config.score_limit)
            {
                state.phase = MatchPhase::Results;
                state.outcome = Some(MatchOutcome::Winner(killer_id));
                end_events.write(crate::components::MatchEnded);
            }
        } else if config.mode == GameMode::PvpTeams {
            for team in 0..2 {
                if state.team_scores[team] >= config.score_limit {
                    state.phase = MatchPhase::Results;
                    state.outcome = Some(MatchOutcome::TeamWin(team as u8));
                    end_events.write(crate::components::MatchEnded);
                    break;
                }
            }
        }
    }

    // The caller despawns the tank entity after this function. The registry
    // survives so respawns can recreate it.
}

fn maybe_drop_powerup(
    commands: &mut Commands,
    grid: &ArenaGrid,
    occupied: &[Vec2],
    rng: &mut MatchRng,
) {
    let candidates = grid.powerup_spawn_cells(
        |tile| matches!(tile, Tile::Empty | Tile::Forest | Tile::Ice),
        occupied,
    );
    let Some(index) = rng.index(candidates.len()) else {
        return;
    };
    let kind = PowerUpKind::CAMPAIGN[rng.index(PowerUpKind::CAMPAIGN.len()).unwrap_or(0)];
    commands.spawn((
        MatchEntity,
        PowerUpDrop {
            kind,
            expires_in: None,
            warning: false,
        },
        WorldPos(candidates[index].center()),
    ));
}

#[allow(clippy::too_many_arguments)]
fn collect_powerups(
    mut commands: Commands,
    drops: Query<(Entity, &PowerUpDrop, &WorldPos)>,
    mut tanks: Query<(Entity, &mut Tank, &Owner, &WorldPos)>,
    mut registry: ResMut<PlayerRegistry>,
    mut grid: ResMut<ArenaGrid>,
    mut state: ResMut<MatchState>,
    mut effects: ResMut<ArenaEffects>,
    mut campaign: ResMut<CampaignState>,
    mut rng: ResMut<MatchRng>,
    mut events: MessageWriter<PowerUpCollected>,
    mut visuals: MessageWriter<VisualEffect>,
    mut destroyed_events: MessageWriter<TankDestroyed>,
) {
    if state.phase != MatchPhase::Playing {
        return;
    }
    for (drop_entity, drop, drop_pos) in &drops {
        let collector = tanks
            .iter()
            .find(|(_, tank, owner, pos)| {
                tank.alive
                    && registry
                        .get(owner.player_id)
                        .is_some_and(|info| !info.is_campaign_enemy)
                    && pos.0.distance(drop_pos.0) < TANK_SIZE * 0.75
            })
            .map(|(entity, _, owner, _)| (entity, owner.player_id));
        let Some((collector_entity, player_id)) = collector else {
            continue;
        };
        let uncollected_after_pickup = drops.iter().any(|(entity, _, _)| entity != drop_entity);
        let mut grenade = false;
        {
            let Ok((_, mut tank, _, _)) = tanks.get_mut(collector_entity) else {
                continue;
            };
            match drop.kind {
                PowerUpKind::Star => {
                    tank.upgrade_tier();
                }
                PowerUpKind::Helmet => tank.shield = tank.shield.max(10.0),
                PowerUpKind::Shovel => {
                    if !effects.shovel_active {
                        effects.shovel_timer = grid.apply_shovel();
                        effects.shovel_active = true;
                    } else {
                        effects.shovel_timer = 15.0;
                    }
                    effects.shovel_warning = effects.shovel_timer <= 3.0;
                }
                PowerUpKind::Tank => {
                    let lives = registry
                        .get_mut(player_id)
                        .map(|info| {
                            info.lives = (info.lives + 1).min(9);
                            info.lives
                        })
                        .unwrap_or(tank.lives);
                    tank.lives = lives;
                }
                PowerUpKind::Clock => effects.clock_timer = 8.0,
                PowerUpKind::Shield => tank.shield = tank.shield.max(5.0),
                PowerUpKind::Speed => tank.speed_boost = 8.0,
                PowerUpKind::Grenade => grenade = true,
            }
        }
        if grenade {
            let occupied: Vec<Vec2> = tanks.iter().map(|(_, _, _, pos)| pos.0).collect();
            let victims: Vec<(Entity, u32, TankKind, Vec2, bool)> = tanks
                .iter()
                .filter(|(_, tank, owner, _)| tank.alive && owner.team == Team::ENEMIES)
                .map(|(entity, tank, owner, pos)| {
                    (entity, owner.player_id, tank.kind, pos.0, tank.carrier)
                })
                .collect();
            let mut powerup_exists = uncollected_after_pickup;
            for (entity, id, kind, pos, carrier) in victims {
                if let Some(info) = registry.get_mut(id) {
                    info.deaths = info.deaths.saturating_add(1);
                }
                campaign.destroyed += 1;
                state.enemies_destroyed += 1;
                state.score = state.score.saturating_add(kind.points());
                if let Some(info) = registry.get_mut(player_id) {
                    info.score = info.score.saturating_add(kind.points());
                }
                if carrier && !powerup_exists {
                    maybe_drop_powerup(&mut commands, &grid, &occupied, &mut rng);
                    powerup_exists = true;
                }
                destroyed_events.write(TankDestroyed {
                    position: pos,
                    kind,
                    owner_id: id,
                    killer_id: Some(player_id),
                });
                visuals.write(VisualEffect {
                    kind: EffectKind::Explosion,
                    position: pos,
                });
                commands.entity(entity).despawn();
            }
        }
        commands.entity(drop_entity).despawn();
        events.write(PowerUpCollected {
            position: drop_pos.0,
            kind: drop.kind,
            player_id,
        });
        visuals.write(VisualEffect {
            kind: EffectKind::Pickup,
            position: drop_pos.0,
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn update_effects_and_respawns(
    mut commands: Commands,
    mut effects: ResMut<ArenaEffects>,
    mut grid: ResMut<ArenaGrid>,
    mut pvp: ResMut<PvpState>,
    mut pending: ResMut<PendingRespawns>,
    state: Res<MatchState>,
    config: Res<MatchConfig>,
    profiles: Res<BotProfiles>,
    registry: Res<PlayerRegistry>,
    mut rng: ResMut<MatchRng>,
    mut drops: Query<(Entity, &mut PowerUpDrop, &WorldPos)>,
    tanks: Query<(&Tank, &Owner, &WorldPos)>,
    mut spawn_events: MessageWriter<VisualEffect>,
) {
    if state.phase != MatchPhase::Playing {
        return;
    }
    if effects.shovel_active {
        effects.shovel_timer -= SIM_DT;
        if effects.shovel_timer <= 0.0 {
            effects.shovel_timer = 0.0;
            effects.shovel_active = false;
            effects.shovel_warning = false;
            grid.restore_shovel_walls();
        } else {
            effects.shovel_warning = effects.shovel_timer <= 3.0;
        }
    } else {
        effects.shovel_warning = false;
    }
    effects.clock_timer = (effects.clock_timer - SIM_DT).max(0.0);

    // PvP power-up cadence and expiry.
    if config.mode.is_pvp() {
        let mut present = false;
        for (entity, mut drop, _) in &mut drops {
            present = true;
            if let Some(expires) = drop.expires_in.as_mut() {
                *expires -= SIM_DT;
                if *expires <= 0.0 {
                    commands.entity(entity).despawn();
                    pvp.powerup_timer = 15.0;
                }
            }
        }
        if present {
            pvp.powerup_timer = pvp.powerup_timer.max(0.0);
        } else {
            pvp.powerup_timer -= SIM_DT;
            if pvp.powerup_timer <= 0.0 {
                let occupied: Vec<Vec2> = tanks.iter().map(|(_, _, pos)| pos.0).collect();
                let positions = grid
                    .powerup_spawn_cells(|tile| matches!(tile, Tile::Empty | Tile::Ice), &occupied);
                if let Some(index) = rng.index(positions.len()) {
                    let kind = PowerUpKind::PVP[rng.index(PowerUpKind::PVP.len()).unwrap_or(0)];
                    commands.spawn((
                        MatchEntity,
                        PowerUpDrop {
                            kind,
                            expires_in: Some(20.0),
                            warning: false,
                        },
                        WorldPos(positions[index].center()),
                    ));
                    pvp.powerup_timer = 15.0;
                    pvp.matched = true;
                }
            }
        }
    }

    // Respawns wait for free spawn points.
    if !pending.0.is_empty() {
        let mut remaining = Vec::new();
        let respawn_anchors = campaign_spawn_anchors(&grid);
        let mut occupied: Vec<Vec2> = tanks
            .iter()
            .filter(|(tank, _, _)| tank.alive)
            .map(|(_, _, p)| p.0)
            .collect();
        for mut respawn in pending.0.drain(..) {
            respawn.timer -= SIM_DT;
            if respawn.timer > 0.0 {
                remaining.push(respawn);
                continue;
            }
            let Some(info) = registry.get(respawn.player_id).cloned() else {
                continue;
            };
            let spawn = if config.mode == GameMode::Campaign {
                grid.free_spawn_with_fallback(&grid.player_spawns, &occupied, &respawn_anchors)
            } else {
                pvp_spawn_for_team(&grid, &config, info.team, &occupied)
            };
            let Some(spawn) = spawn else {
                remaining.push(respawn);
                continue;
            };
            let slot = PlayerSlot {
                id: info.id,
                name: info.name.clone(),
                team: info.team,
                is_bot: info.is_bot,
                local_slot: info.local_slot,
            };
            let kind = TankKind::Player;
            spawn_tank_commands(
                &mut commands,
                &slot,
                kind,
                spawn.center(),
                info.team,
                info.local_slot,
                info.is_bot,
                false,
                if config.mode == GameMode::Campaign {
                    info.lives.max(1)
                } else {
                    0
                },
                config.difficulty,
                profiles.get(config.difficulty).clone(),
            );
            occupied.push(spawn.center());
            spawn_events.write(VisualEffect {
                kind: EffectKind::Spawn,
                position: spawn.center(),
            });
        }
        pending.0 = remaining;
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_campaign_waves(
    mut commands: Commands,
    state: Res<MatchState>,
    config: Res<MatchConfig>,
    profiles: Res<BotProfiles>,
    mut campaign: ResMut<CampaignState>,
    grid: Res<ArenaGrid>,
    tanks: Query<(&Tank, &Owner, &WorldPos)>,
    mut registry: ResMut<PlayerRegistry>,
    mut rng: ResMut<MatchRng>,
) {
    if config.mode != GameMode::Campaign || state.phase != MatchPhase::Playing {
        return;
    }
    if campaign.spawned as usize >= campaign.roster.len() {
        return;
    }
    campaign.spawn_timer -= SIM_DT;
    if campaign.spawn_timer > 0.0 {
        return;
    }
    let active = tanks
        .iter()
        .filter(|(tank, owner, _)| tank.alive && owner.team == Team::ENEMIES)
        .count();
    if active >= campaign.active_limit {
        return;
    }
    let occupied: Vec<Vec2> = tanks
        .iter()
        .filter(|(tank, _, _)| tank.alive)
        .map(|(_, _, pos)| pos.0)
        .collect();
    let free: Vec<GridPos> = grid
        .enemy_spawns
        .iter()
        .copied()
        .filter(|spawn| {
            !occupied
                .iter()
                .any(|pos| pos.distance(spawn.center()) < TANK_SIZE)
        })
        .collect();
    let Some(index) = rng.index(free.len()) else {
        return;
    };
    let ordinal = campaign.spawned + 1;
    let kind = campaign.roster[campaign.spawned as usize];
    let id = campaign.next_enemy_id;
    campaign.next_enemy_id += 1;
    campaign.spawned += 1;
    campaign.spawn_timer = CAMPAIGN_SPAWN_INTERVAL;
    let name = format!("{} #{}", kind.display_name(), ordinal);
    registry.add_campaign_enemy(id, name.clone());
    let slot = PlayerSlot {
        id,
        name,
        team: Team::ENEMIES,
        is_bot: true,
        local_slot: None,
    };
    spawn_tank_commands(
        &mut commands,
        &slot,
        kind,
        free[index].center(),
        Team::ENEMIES,
        None,
        true,
        ordinal.is_multiple_of(5),
        0,
        config.difficulty,
        profiles.get(config.difficulty).clone(),
    );
}

// A helper retained for tests and future PvP drop logic.
pub fn projectile_owner_is_opponent(owner_team: Team, attacker_team: Team) -> bool {
    owner_team != attacker_team
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bots::BotProfiles;
    use crate::config::Difficulty;
    use crate::content::load_catalog;
    use std::path::Path;

    fn assets() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets")
    }

    fn app_with_catalog() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        let catalog = load_catalog(&assets()).expect("content must load");
        app.insert_resource(catalog);
        app.add_plugins(SimPlugin);
        app
    }

    fn run(app: &mut App, ticks: u32) {
        for _ in 0..ticks {
            app.world_mut().run_schedule(FixedUpdate);
        }
    }

    fn message_len<T: Message>(app: &App) -> usize {
        app.world().resource::<Messages<T>>().len()
    }

    fn clear_messages<T: Message>(app: &mut App) {
        app.world_mut().resource_mut::<Messages<T>>().clear();
    }

    fn visual_effects(app: &App) -> Vec<EffectKind> {
        app.world()
            .resource::<Messages<VisualEffect>>()
            .iter_current_update_messages()
            .map(|effect| effect.kind.clone())
            .collect()
    }

    fn campaign_slots(count: u32) -> Vec<PlayerSlot> {
        (0..count)
            .map(|index| PlayerSlot {
                id: index + 1,
                name: format!("P{}", index + 1),
                team: Team::DEFENDERS,
                is_bot: false,
                local_slot: (index < 2).then_some(index as u8),
            })
            .collect()
    }

    fn start_campaign_slots(slots: Vec<PlayerSlot>, stage_index: usize, seed: u64) -> App {
        let mut app = app_with_catalog();
        let config = MatchConfig {
            mode: GameMode::Campaign,
            local_players: slots.len().min(2) as u8,
            stage_index,
            ..Default::default()
        };
        begin_match_with_slots(app.world_mut(), config, slots, seed, 0).unwrap();
        app
    }

    fn pvp_slots(teams: &[u8]) -> Vec<PlayerSlot> {
        teams
            .iter()
            .enumerate()
            .map(|(index, team)| PlayerSlot {
                id: index as u32 + 1,
                name: format!("P{}", index + 1),
                team: Team(*team),
                is_bot: false,
                local_slot: (index < 2).then_some(index as u8),
            })
            .collect()
    }

    fn start_pvp(mode: GameMode, arena_index: usize, teams: &[u8], seed: u64) -> App {
        let mut app = app_with_catalog();
        let config = MatchConfig {
            mode,
            local_players: 1,
            arena_index,
            score_limit: 10,
            time_limit_secs: 5,
            ..Default::default()
        };
        let slots = pvp_slots(teams);
        begin_match_with_slots(app.world_mut(), config, slots, seed, 0).unwrap();
        app
    }

    fn tank_entity(app: &mut App, player_id: u32) -> Option<Entity> {
        let mut query = app.world_mut().query::<(Entity, &Owner)>();
        query
            .iter(app.world())
            .find(|(_, owner)| owner.player_id == player_id)
            .map(|(entity, _)| entity)
    }

    fn with_tank(app: &mut App, player_id: u32, apply: impl FnOnce(&mut Tank)) {
        let Some(entity) = tank_entity(app, player_id) else {
            return;
        };
        if let Ok(mut entity) = app.world_mut().get_entity_mut(entity)
            && let Some(mut tank) = entity.get_mut::<Tank>()
        {
            apply(&mut tank);
        }
    }

    fn tank_position(app: &mut App, player_id: u32) -> Option<Vec2> {
        let entity = tank_entity(app, player_id)?;
        app.world()
            .get::<WorldPos>(entity)
            .map(|position| position.0)
    }

    fn set_input(app: &mut App, player_id: u32, input: TankInput) {
        let Some(entity) = tank_entity(app, player_id) else {
            return;
        };
        if let Ok(mut entity) = app.world_mut().get_entity_mut(entity)
            && let Some(mut current) = entity.get_mut::<TankInput>()
        {
            *current = input;
        }
    }

    fn spawn_drop(app: &mut App, kind: PowerUpKind, pos: Vec2) -> Entity {
        app.world_mut()
            .spawn((
                MatchEntity,
                PowerUpDrop {
                    kind,
                    expires_in: None,
                    warning: false,
                },
                WorldPos(pos),
            ))
            .id()
    }

    fn add_enemy(app: &mut App, id: u32, kind: TankKind, pos: Vec2, carrier: bool) -> Entity {
        app.world_mut()
            .resource_mut::<PlayerRegistry>()
            .add_campaign_enemy(id, format!("Enemy {id}"));
        let mut tank = Tank::new(kind);
        tank.spawn_protection = 0.0;
        tank.carrier = carrier;
        tank.is_bot = true;
        app.world_mut()
            .spawn((
                MatchEntity,
                tank,
                TankInput::default(),
                WorldPos(pos),
                Owner {
                    player_id: id,
                    team: Team::ENEMIES,
                    name: format!("Enemy {id}"),
                },
            ))
            .id()
    }

    fn clear_projectiles(app: &mut App) {
        let entities: Vec<Entity> = {
            let mut query = app.world_mut().query_filtered::<Entity, With<Projectile>>();
            query.iter(app.world()).collect()
        };
        for entity in entities {
            app.world_mut().despawn(entity);
        }
    }

    fn tank_count(app: &mut App) -> usize {
        let mut query = app.world_mut().query::<(&Tank, &Owner)>();
        query
            .iter(app.world())
            .filter(|(tank, _)| tank.alive)
            .count()
    }

    fn enemy_count(app: &mut App) -> usize {
        let mut query = app.world_mut().query::<(&Tank, &Owner)>();
        query
            .iter(app.world())
            .filter(|(tank, owner)| tank.alive && owner.team == Team::ENEMIES)
            .count()
    }

    #[test]
    fn match_starts_with_three_lives_and_countdown() {
        let mut app = app_with_catalog();
        let config = MatchConfig {
            mode: GameMode::Campaign,
            local_players: 1,
            ..Default::default()
        };
        begin_match(app.world_mut(), config, vec!["P1".into()], 42).unwrap();
        let state = app.world().resource::<MatchState>();
        assert_eq!(state.phase, MatchPhase::Countdown);
        let registry = app.world().resource::<PlayerRegistry>();
        assert_eq!(registry.players[0].lives, 3);
        run(&mut app, 181);
        assert_eq!(
            app.world().resource::<MatchState>().phase,
            MatchPhase::Playing
        );
    }

    #[test]
    fn pause_stops_simulation_ticks_and_timers() {
        let mut app = app_with_catalog();
        let config = MatchConfig {
            mode: GameMode::Campaign,
            local_players: 1,
            ..Default::default()
        };
        begin_match(app.world_mut(), config, vec!["P1".into()], 42).unwrap();
        run(&mut app, 181);
        let tick_before = app.world().resource::<SimTick>().0;
        let elapsed_before = app.world().resource::<MatchState>().elapsed;

        app.world_mut().resource_mut::<SimulationPaused>().0 = true;
        run(&mut app, 60);
        assert_eq!(app.world().resource::<SimTick>().0, tick_before);
        assert_eq!(app.world().resource::<MatchState>().elapsed, elapsed_before);

        app.world_mut().resource_mut::<SimulationPaused>().0 = false;
        run(&mut app, 1);
        assert!(app.world().resource::<SimTick>().0 > tick_before);
    }

    #[test]
    fn online_players_without_local_slots_spawn_at_distinct_points() {
        let mut app = app_with_catalog();
        let config = MatchConfig {
            mode: GameMode::Campaign,
            local_players: 1,
            ..Default::default()
        };
        let slots = vec![
            PlayerSlot {
                id: 1,
                name: "Host".into(),
                team: Team::DEFENDERS,
                is_bot: false,
                local_slot: Some(0),
            },
            PlayerSlot {
                id: 2,
                name: "Client".into(),
                team: Team::DEFENDERS,
                is_bot: false,
                local_slot: None,
            },
        ];
        begin_match_with_slots(app.world_mut(), config, slots, 42, 0).unwrap();
        let mut query = app.world_mut().query::<(&Owner, &WorldPos)>();
        let positions: Vec<(u32, Vec2)> = query
            .iter(app.world())
            .map(|(owner, pos)| (owner.player_id, pos.0))
            .collect();
        assert_eq!(positions.len(), 2);
        assert!(positions[0].1.distance(positions[1].1) >= TILE_SIZE);
    }

    #[test]
    fn projectile_destroys_brick() {
        let mut app = app_with_catalog();
        let config = MatchConfig {
            mode: GameMode::Campaign,
            local_players: 1,
            ..Default::default()
        };
        begin_match(app.world_mut(), config, vec!["P1".into()], 1).unwrap();
        run(&mut app, 181);
        // Destroy a known brick by placing a projectile in front of one.
        let grid = app.world().resource::<ArenaGrid>().clone();
        let (x, y) = (0..26)
            .flat_map(|y| (0..26).map(move |x| (x, y)))
            .find(|(x, y)| grid.tile(*x, *y) == Some(Tile::Brick))
            .unwrap();
        let pos = Vec2::new(x as f32 * TILE_SIZE + 8.0, y as f32 * TILE_SIZE + 8.0);
        app.world_mut().spawn((
            MatchEntity,
            Projectile {
                owner_id: 1,
                team: Team::DEFENDERS,
                damage: 1,
                speed: BULLET_SPEED,
                direction: Direction::Right,
                can_break_steel: false,
                shot_seq: 1,
                cosmetic: false,
            },
            WorldPos(pos - Vec2::new(6.0, 0.0)),
        ));
        run(&mut app, 2);
        assert_eq!(
            app.world().resource::<ArenaGrid>().tile(x, y),
            Some(Tile::Empty)
        );
    }

    #[test]
    fn stage_clear_bonus_and_victory() {
        let mut app = app_with_catalog();
        let config = MatchConfig {
            mode: GameMode::Campaign,
            local_players: 1,
            stage_index: 4,
            ..Default::default()
        };
        begin_match(app.world_mut(), config, vec!["P1".into()], 7).unwrap();
        // Force all enemies to count as destroyed.
        {
            let mut state = app.world_mut().resource_mut::<MatchState>();
            state.phase = MatchPhase::Playing;
            state.score = 100;
            let mut campaign = app.world_mut().resource_mut::<CampaignState>();
            campaign.destroyed = campaign.roster.len() as u32;
            campaign.spawned = campaign.roster.len() as u32;
        }
        run(&mut app, 2);
        let state = app.world().resource::<MatchState>();
        assert_eq!(state.phase, MatchPhase::StageTransition);
        assert_eq!(state.stages_cleared, 1);
        run(&mut app, 181);
        let state = app.world().resource::<MatchState>();
        assert_eq!(state.phase, MatchPhase::Results);
        assert_eq!(state.outcome, Some(MatchOutcome::Victory));
    }

    #[test]
    fn bot_profiles_are_registered() {
        let app = app_with_catalog();
        assert!(app.world().get_resource::<BotProfiles>().is_some());
    }

    #[test]
    fn bot_spawns_use_the_loaded_profile_resource() {
        let mut app = app_with_catalog();
        let mut profiles = BotProfiles::default();
        profiles.normal.reaction_ticks = 77;
        app.insert_resource(profiles);
        let config = MatchConfig {
            mode: GameMode::Campaign,
            local_players: 1,
            stage_index: 0,
            difficulty: Difficulty::Normal,
            ..Default::default()
        };
        begin_match_with_slots(app.world_mut(), config, campaign_slots(1), 41, 0).unwrap();
        run(&mut app, 362);
        let mut query = app.world_mut().query::<(&Owner, &BotBrain)>();
        let brain = query
            .iter(app.world())
            .find(|(owner, _)| owner.team == Team::ENEMIES)
            .map(|(_, brain)| brain)
            .expect("a campaign enemy must have spawned");
        assert_eq!(brain.profile.reaction_ticks, 77);
    }

    #[test]
    fn clear_match_removes_state() {
        let mut app = app_with_catalog();
        let config = MatchConfig::default();
        begin_match(app.world_mut(), config, vec![], 1).unwrap();
        clear_match(app.world_mut());
        assert!(app.world().get_resource::<MatchState>().is_none());
    }
    fn play_pvp(bots: u8) -> App {
        let mut app = app_with_catalog();
        let config = MatchConfig {
            mode: GameMode::PvpFfa,
            local_players: 1,
            bots,
            ..Default::default()
        };
        begin_match(app.world_mut(), config, vec!["P1".into()], 99).unwrap();
        run(&mut app, 181);
        app
    }

    fn open_center(app: &App) -> Vec2 {
        let grid = app.world().resource::<ArenaGrid>();
        for cy in 1..12 {
            for cx in 1..12 {
                let cell = IVec2::new(cx, cy);
                if crate::pathfinding::walkable_macro(grid, cell) {
                    let p = crate::pathfinding::macro_center(cell);
                    if !grid.tank_blocked(p) {
                        return p;
                    }
                }
            }
        }
        Vec2::splat(208.0)
    }

    fn add_target(app: &mut App, id: u32, team: Team, kind: TankKind, pos: Vec2) -> Entity {
        let mut tank = Tank::new(kind);
        tank.spawn_protection = 0.0;
        tank.is_bot = true;
        app.world_mut()
            .resource_mut::<PlayerRegistry>()
            .players
            .push(PlayerInfo {
                id,
                name: format!("Target {id}"),
                team,
                is_bot: true,
                is_campaign_enemy: false,
                local_slot: None,
                lives: 0,
                eliminated: false,
                score: 0,
                kills: 0,
                deaths: 0,
            });
        app.world_mut()
            .spawn((
                MatchEntity,
                tank,
                TankInput::default(),
                WorldPos(pos),
                Owner {
                    player_id: id,
                    team,
                    name: format!("Target {id}"),
                },
            ))
            .id()
    }

    fn fire_at(app: &mut App, owner: u32, team: Team, pos: Vec2, direction: Direction) -> Entity {
        app.world_mut()
            .spawn((
                MatchEntity,
                Projectile {
                    owner_id: owner,
                    team,
                    damage: 1,
                    speed: BULLET_SPEED,
                    direction,
                    can_break_steel: false,
                    shot_seq: 1,
                    cosmetic: false,
                },
                WorldPos(pos),
            ))
            .id()
    }

    #[test]
    fn friendly_fire_off_does_not_damage_teammate() {
        let mut app = play_pvp(0);
        let pos = open_center(&app);
        let target = add_target(&mut app, 50, Team::DEFENDERS, TankKind::Player, pos);
        fire_at(&mut app, 1, Team::DEFENDERS, pos, Direction::Right);
        run(&mut app, 2);
        assert!(app.world().get_entity(target).is_ok());
    }

    #[test]
    fn friendly_fire_on_damages_teammate() {
        let mut app = play_pvp(0);
        app.world_mut().resource_mut::<MatchConfig>().friendly_fire = true;
        let pos = open_center(&app);
        let target = add_target(&mut app, 50, Team::DEFENDERS, TankKind::Player, pos);
        fire_at(&mut app, 1, Team::DEFENDERS, pos, Direction::Right);
        run(&mut app, 2);
        assert!(app.world().get_entity(target).is_err());
    }

    #[test]
    fn opposing_projectiles_cancel() {
        let mut app = play_pvp(0);
        let pos = open_center(&app);
        let a = fire_at(&mut app, 1, Team::DEFENDERS, pos, Direction::Right);
        let b = fire_at(&mut app, 2, Team::ENEMIES, pos, Direction::Left);
        run(&mut app, 1);
        assert!(app.world().get_entity(a).is_err());
        assert!(app.world().get_entity(b).is_err());
    }

    #[test]
    fn armor_requires_four_hits() {
        let mut app = play_pvp(0);
        let pos = open_center(&app);
        let target = add_target(&mut app, 51, Team::ENEMIES, TankKind::Armor, pos);
        for hit in 0..4 {
            fire_at(&mut app, 1, Team::DEFENDERS, pos, Direction::Right);
            run(&mut app, 2);
            if hit < 3 {
                assert!(
                    app.world().get_entity(target).is_ok(),
                    "armor died at hit {hit}"
                );
            }
        }
        assert!(app.world().get_entity(target).is_err());
    }

    #[test]
    fn shield_absorbs_a_hit() {
        let mut app = play_pvp(0);
        let pos = open_center(&app);
        let target = add_target(&mut app, 52, Team::ENEMIES, TankKind::Player, pos);
        if let Ok(mut entity) = app.world_mut().get_entity_mut(target) {
            entity.get_mut::<Tank>().unwrap().shield = 5.0;
        }
        fire_at(&mut app, 1, Team::DEFENDERS, pos, Direction::Right);
        run(&mut app, 2);
        assert!(app.world().get_entity(target).is_ok());
    }

    #[test]
    fn lower_tier_bullet_leaves_steel_intact() {
        let mut app = play_pvp(0);
        let pos = open_center(&app);
        let (x, y) = (pos.x as i32 / 16, pos.y as i32 / 16);
        app.world_mut()
            .resource_mut::<ArenaGrid>()
            .set_tile(x, y, Tile::Steel);
        fire_at(&mut app, 1, Team::DEFENDERS, pos, Direction::Right);
        run(&mut app, 2);
        assert_eq!(
            app.world().resource::<ArenaGrid>().tile(x, y),
            Some(Tile::Steel)
        );
    }

    #[test]
    fn tier_four_bullet_destroys_steel() {
        let mut app = play_pvp(0);
        let pos = open_center(&app);
        let (x, y) = (pos.x as i32 / 16, pos.y as i32 / 16);
        app.world_mut()
            .resource_mut::<ArenaGrid>()
            .set_tile(x, y, Tile::Steel);
        let entity = fire_at(&mut app, 1, Team::DEFENDERS, pos, Direction::Right);
        app.world_mut()
            .get_entity_mut(entity)
            .unwrap()
            .get_mut::<Projectile>()
            .unwrap()
            .can_break_steel = true;
        run(&mut app, 2);
        assert_eq!(
            app.world().resource::<ArenaGrid>().tile(x, y),
            Some(Tile::Empty)
        );
    }

    #[test]
    fn pvp_score_limit_ends_match() {
        let mut app = play_pvp(0);
        let pos = open_center(&app);
        let target = add_target(&mut app, 53, Team::ENEMIES, TankKind::Player, pos);
        if let Some(killer) = app.world_mut().resource_mut::<PlayerRegistry>().get_mut(1) {
            killer.score = 9;
        }
        fire_at(&mut app, 1, Team::DEFENDERS, pos, Direction::Right);
        run(&mut app, 2);
        let state = app.world().resource::<MatchState>();
        assert_eq!(state.phase, MatchPhase::Results);
        assert_eq!(state.outcome, Some(MatchOutcome::Winner(1)));
        assert!(app.world().get_entity(target).is_err());
    }

    #[test]
    fn pvp_time_limit_ends_match() {
        let mut app = play_pvp(0);
        app.world_mut().resource_mut::<MatchState>().round_elapsed = 299.99;
        run(&mut app, 2);
        let state = app.world().resource::<MatchState>();
        assert_eq!(state.phase, MatchPhase::Results);
    }

    #[test]
    fn pvp_time_limit_with_equal_scores_is_a_draw() {
        let mut app = play_pvp(1);
        app.world_mut().resource_mut::<MatchState>().round_elapsed = 299.99;
        run(&mut app, 2);
        let state = app.world().resource::<MatchState>();
        assert_eq!(state.phase, MatchPhase::Results);
        assert_eq!(state.outcome, Some(MatchOutcome::Draw));
    }

    #[test]
    fn campaign_player_respawns_after_two_seconds() {
        let mut app = app_with_catalog();
        let config = MatchConfig {
            mode: GameMode::Campaign,
            local_players: 1,
            ..Default::default()
        };
        begin_match(app.world_mut(), config, vec!["P1".into()], 5).unwrap();
        run(&mut app, 181);
        app.world_mut().resource_mut::<CampaignState>().spawn_timer = 999.0;
        let player = app
            .world()
            .resource::<PlayerRegistry>()
            .players
            .iter()
            .find(|p| !p.is_bot)
            .map(|p| p.id)
            .unwrap();
        let player_pos = {
            let mut query = app.world_mut().query::<(&Owner, &WorldPos, &mut Tank)>();
            let mut result = None;
            for (owner, pos, mut tank) in query.iter_mut(app.world_mut()) {
                if owner.player_id == player {
                    tank.spawn_protection = 0.0;
                    result = Some(pos.0);
                }
            }
            result.unwrap()
        };
        fire_at(&mut app, 900, Team::ENEMIES, player_pos, Direction::Right);
        run(&mut app, 2);
        assert_eq!(
            app.world()
                .resource::<PlayerRegistry>()
                .get(player)
                .unwrap()
                .lives,
            2
        );
        assert!(!app.world().resource::<PendingRespawns>().0.is_empty());
        run(&mut app, 125);
        let mut query = app.world_mut().query::<(&Tank, &Owner)>();
        let alive = query
            .iter(app.world())
            .any(|(tank, owner)| owner.player_id == player && tank.alive);
        assert!(alive);
    }

    #[test]
    fn base_hit_ends_campaign() {
        let mut app = app_with_catalog();
        let config = MatchConfig {
            mode: GameMode::Campaign,
            local_players: 1,
            ..Default::default()
        };
        begin_match(app.world_mut(), config, vec!["P1".into()], 5).unwrap();
        run(&mut app, 181);
        let base = app.world().resource::<ArenaGrid>().base_center().unwrap();
        fire_at(&mut app, 900, Team::ENEMIES, base, Direction::Right);
        run(&mut app, 2);
        let state = app.world().resource::<MatchState>();
        assert_eq!(state.phase, MatchPhase::Results);
        assert_eq!(state.outcome, Some(MatchOutcome::Defeat));
    }

    #[test]
    fn fire_spawns_facing_aligned_projectile_and_events() {
        let mut app = start_campaign_slots(campaign_slots(1), 0, 7);
        run(&mut app, 181);
        with_tank(&mut app, 1, |tank| {
            tank.facing = Direction::Left;
            tank.cooldown = 0.0;
            tank.spawn_protection = 2.0;
        });
        set_input(
            &mut app,
            1,
            TankInput {
                direction: None,
                fire: true,
                shot_seq: 0,
            },
        );
        clear_messages::<ShotFired>(&mut app);
        clear_messages::<VisualEffect>(&mut app);
        run(&mut app, 1);

        let mut query = app.world_mut().query::<(&Projectile, &WorldPos)>();
        let projectiles: Vec<(&Projectile, &WorldPos)> = query.iter(app.world()).collect();
        assert_eq!(projectiles.len(), 1);
        assert_eq!(projectiles[0].0.owner_id, 1);
        assert_eq!(projectiles[0].0.direction, Direction::Left);
        assert_eq!(projectiles[0].0.speed, BULLET_SPEED);
        assert_eq!(message_len::<ShotFired>(&app), 1);
        assert!(
            visual_effects(&app)
                .iter()
                .any(|kind| matches!(kind, EffectKind::MuzzleFlash))
        );
        with_tank(&mut app, 1, |tank| {
            assert_eq!(tank.spawn_protection, 0.0);
            assert!(tank.cooldown > 0.0);
        });
    }

    #[test]
    fn held_fire_respects_tier_cooldown_and_faster_projectile() {
        let mut app = start_pvp(GameMode::PvpFfa, 0, &[2], 11);
        run(&mut app, 181);
        with_tank(&mut app, 1, |tank| {
            tank.tier = 1;
            tank.cooldown = 0.0;
            tank.facing = Direction::Right;
        });
        set_input(
            &mut app,
            1,
            TankInput {
                direction: None,
                fire: true,
                shot_seq: 0,
            },
        );
        run(&mut app, 1);
        assert_eq!(message_len::<ShotFired>(&app), 1);
        clear_projectiles(&mut app);
        clear_messages::<ShotFired>(&mut app);
        set_input(&mut app, 1, TankInput::default());
        run(&mut app, 30);
        set_input(
            &mut app,
            1,
            TankInput {
                direction: None,
                fire: true,
                shot_seq: 0,
            },
        );
        run(&mut app, 1);
        assert_eq!(message_len::<ShotFired>(&app), 0, "shot fired early");
        run(&mut app, 10);
        assert_eq!(message_len::<ShotFired>(&app), 1);

        clear_projectiles(&mut app);
        clear_messages::<ShotFired>(&mut app);
        with_tank(&mut app, 1, |tank| {
            tank.tier = 3;
            tank.cooldown = 0.0;
        });
        run(&mut app, 1);
        let mut query = app.world_mut().query::<&Projectile>();
        let projectiles: Vec<&Projectile> = query.iter(app.world()).collect();
        assert_eq!(projectiles.len(), 1);
        assert_eq!(projectiles[0].speed, FAST_BULLET_SPEED);
        assert_eq!(projectiles[0].owner_id, 1);
        with_tank(&mut app, 1, |tank| {
            assert!((tank.cooldown - WEAPON_COOLDOWN[2]).abs() < 0.001);
        });
    }

    #[test]
    fn active_projectile_limit_blocks_extra_shots() {
        let mut app = start_pvp(GameMode::PvpFfa, 0, &[2], 13);
        run(&mut app, 181);
        with_tank(&mut app, 1, |tank| {
            tank.tier = 3;
            tank.cooldown = 0.0;
            tank.facing = Direction::Right;
        });
        let pos = open_center(&app);
        fire_at(&mut app, 1, Team(2), pos, Direction::Up);
        fire_at(
            &mut app,
            1,
            Team(2),
            pos + Vec2::new(32.0, 0.0),
            Direction::Up,
        );
        set_input(
            &mut app,
            1,
            TankInput {
                direction: None,
                fire: true,
                shot_seq: 0,
            },
        );
        clear_messages::<ShotFired>(&mut app);
        run(&mut app, 1);
        assert_eq!(message_len::<ShotFired>(&app), 0);
        clear_projectiles(&mut app);
        fire_at(&mut app, 1, Team(2), pos, Direction::Up);
        run(&mut app, 1);
        assert_eq!(message_len::<ShotFired>(&app), 1);
    }

    #[test]
    fn projectiles_stop_at_walls_leave_bounds_and_cross_soft_terrain() {
        let mut app = start_pvp(GameMode::PvpFfa, 0, &[2], 17);
        run(&mut app, 181);
        let pos = open_center(&app);
        // Water and forest do not stop the projectile.
        let entity = fire_at(&mut app, 900, Team::ENEMIES, pos, Direction::Right);
        for x in 1..4 {
            app.world_mut().resource_mut::<ArenaGrid>().set_tile(
                (pos.x as i32 / 16) + x,
                pos.y as i32 / 16,
                if x % 2 == 0 {
                    Tile::Water
                } else {
                    Tile::Forest
                },
            );
        }
        run(&mut app, 4);
        assert!(app.world().get_entity(entity).is_ok());
        app.world_mut().despawn(entity);

        // Steel stops and survives.
        let steel_x = (pos.x as i32 / 16) + 2;
        let steel_y = pos.y as i32 / 16;
        app.world_mut()
            .resource_mut::<ArenaGrid>()
            .set_tile(steel_x, steel_y, Tile::Steel);
        let entity = fire_at(&mut app, 900, Team::ENEMIES, pos, Direction::Right);
        run(&mut app, 10);
        assert!(app.world().get_entity(entity).is_err());
        assert_eq!(
            app.world().resource::<ArenaGrid>().tile(steel_x, steel_y),
            Some(Tile::Steel)
        );

        // Leaving the arena removes the projectile.
        let entity = fire_at(
            &mut app,
            900,
            Team::ENEMIES,
            Vec2::new(ARENA_PX - 4.0, 208.0),
            Direction::Right,
        );
        run(&mut app, 5);
        assert!(app.world().get_entity(entity).is_err());
    }

    #[test]
    fn projectile_does_not_damage_its_owner() {
        let mut app = start_pvp(GameMode::PvpFfa, 0, &[2], 19);
        run(&mut app, 181);
        let pos = tank_position(&mut app, 1).unwrap();
        with_tank(&mut app, 1, |tank| tank.spawn_protection = 0.0);
        let entity = fire_at(&mut app, 1, Team(2), pos, Direction::Right);
        run(&mut app, 2);
        assert!(tank_entity(&mut app, 1).is_some());
        assert!(app.world().get_entity(entity).is_ok());
    }

    #[test]
    fn spawn_protection_expires_after_two_seconds() {
        let mut app = start_pvp(GameMode::PvpFfa, 0, &[2], 23);
        run(&mut app, 181);
        let pos = tank_position(&mut app, 1).unwrap();
        fire_at(&mut app, 900, Team::ENEMIES, pos, Direction::Right);
        run(&mut app, 2);
        assert!(tank_entity(&mut app, 1).is_some());
        run(&mut app, 121);
        fire_at(&mut app, 900, Team::ENEMIES, pos, Direction::Right);
        run(&mut app, 2);
        assert!(tank_entity(&mut app, 1).is_none());
    }

    #[test]
    fn shield_expires_and_then_damage_applies() {
        let mut app = start_pvp(GameMode::PvpFfa, 0, &[2], 29);
        run(&mut app, 181);
        let pos = open_center(&app);
        let target = add_target(&mut app, 60, Team::ENEMIES, TankKind::Player, pos);
        if let Ok(mut entity) = app.world_mut().get_entity_mut(target) {
            entity.get_mut::<Tank>().unwrap().shield = 0.02;
        }
        fire_at(&mut app, 1, Team(2), pos, Direction::Right);
        run(&mut app, 1);
        assert!(app.world().get_entity(target).is_ok());
        run(&mut app, 2);
        fire_at(&mut app, 1, Team(2), pos, Direction::Right);
        run(&mut app, 2);
        assert!(app.world().get_entity(target).is_err());
    }

    #[test]
    fn campaign_loses_life_then_eliminates_player() {
        let mut app = start_campaign_slots(campaign_slots(1), 0, 41);
        run(&mut app, 181);
        app.world_mut().resource_mut::<CampaignState>().spawn_timer = 9_999.0;
        let pos = tank_position(&mut app, 1).unwrap();
        with_tank(&mut app, 1, |tank| tank.spawn_protection = 0.0);
        app.world_mut()
            .resource_mut::<PlayerRegistry>()
            .get_mut(1)
            .unwrap()
            .lives = 1;
        fire_at(&mut app, 900, Team::ENEMIES, pos, Direction::Right);
        run(&mut app, 1);

        let registry = app.world().resource::<PlayerRegistry>();
        assert_eq!(registry.get(1).unwrap().lives, 0);
        assert!(registry.get(1).unwrap().eliminated);
        assert!(app.world().resource::<PendingRespawns>().0.is_empty());
        assert_eq!(
            app.world().resource::<MatchState>().phase,
            MatchPhase::Playing
        );
        run(&mut app, 1);
        let state = app.world().resource::<MatchState>();
        assert_eq!(state.phase, MatchPhase::Results);
        assert_eq!(state.outcome, Some(MatchOutcome::Defeat));
    }

    #[test]
    fn co_op_continues_after_one_player_is_eliminated() {
        let mut app = start_campaign_slots(campaign_slots(2), 0, 43);
        run(&mut app, 181);
        app.world_mut().resource_mut::<CampaignState>().spawn_timer = 9_999.0;
        for player in [1, 2] {
            with_tank(&mut app, player, |tank| tank.spawn_protection = 0.0);
        }
        app.world_mut()
            .resource_mut::<PlayerRegistry>()
            .get_mut(1)
            .unwrap()
            .lives = 1;
        let p1_pos = tank_position(&mut app, 1).unwrap();
        fire_at(&mut app, 900, Team::ENEMIES, p1_pos, Direction::Right);
        run(&mut app, 2);
        assert!(
            app.world()
                .resource::<PlayerRegistry>()
                .get(1)
                .unwrap()
                .eliminated
        );
        assert_eq!(
            app.world().resource::<MatchState>().phase,
            MatchPhase::Playing
        );
        assert!(tank_entity(&mut app, 2).is_some());

        app.world_mut()
            .resource_mut::<PlayerRegistry>()
            .get_mut(2)
            .unwrap()
            .lives = 1;
        let p2_pos = tank_position(&mut app, 2).unwrap();
        fire_at(&mut app, 900, Team::ENEMIES, p2_pos, Direction::Right);
        run(&mut app, 2);
        let state = app.world().resource::<MatchState>();
        assert_eq!(state.phase, MatchPhase::Results);
        assert_eq!(state.outcome, Some(MatchOutcome::Defeat));
    }

    #[test]
    fn pvp_player_respawns_after_three_seconds_with_protection() {
        let mut app = start_pvp(GameMode::PvpTeams, 0, &[0, 1], 47);
        run(&mut app, 181);
        let pos = tank_position(&mut app, 1).unwrap();
        with_tank(&mut app, 1, |tank| tank.spawn_protection = 0.0);
        fire_at(&mut app, 900, Team::ENEMIES, pos, Direction::Right);
        run(&mut app, 2);
        assert!(tank_entity(&mut app, 1).is_none());
        run(&mut app, 170);
        assert!(tank_entity(&mut app, 1).is_none());
        run(&mut app, 12);
        assert!(tank_entity(&mut app, 1).is_some());
        with_tank(&mut app, 1, |tank| {
            assert!(tank.spawn_protection > 1.8);
        });
    }

    #[test]
    fn pvp_ffa_respawns_at_a_free_neutral_spawn() {
        let mut app = start_pvp(GameMode::PvpFfa, 0, &[2, 3], 49);
        run(&mut app, 181);
        let spawns = app.world().resource::<ArenaGrid>().pvp_spawns.clone();
        let pos = tank_position(&mut app, 1).unwrap();
        with_tank(&mut app, 1, |tank| tank.spawn_protection = 0.0);
        fire_at(&mut app, 900, Team::ENEMIES, pos, Direction::Right);
        run(&mut app, 2);
        assert!(tank_entity(&mut app, 1).is_none());
        run(&mut app, 181);
        let respawn = tank_position(&mut app, 1).unwrap();
        assert!(
            spawns
                .iter()
                .any(|spawn| spawn.center().distance(respawn) < 1.0)
        );
        with_tank(&mut app, 1, |tank| {
            assert!(tank.spawn_protection > 1.8);
        });
    }

    #[test]
    fn pvp_respawn_waits_for_an_occupied_spawn_to_free() {
        let mut app = start_pvp(GameMode::PvpTeams, 0, &[0, 0, 1, 1], 53);
        run(&mut app, 181);
        let old_pos = tank_position(&mut app, 1).unwrap();
        with_tank(&mut app, 1, |tank| tank.spawn_protection = 0.0);
        fire_at(&mut app, 900, Team::ENEMIES, old_pos, Direction::Right);
        run(&mut app, 2);
        assert!(tank_entity(&mut app, 1).is_none());

        let mut blocker = Tank::new(TankKind::Player);
        blocker.spawn_protection = 0.0;
        let blocker = app
            .world_mut()
            .spawn((
                MatchEntity,
                blocker,
                TankInput::default(),
                WorldPos(old_pos),
                Owner {
                    player_id: 99,
                    team: Team(0),
                    name: "Blocker".into(),
                },
            ))
            .id();
        run(&mut app, 181);
        assert!(
            tank_entity(&mut app, 1).is_none(),
            "respawn must wait while both team spawns are occupied"
        );
        assert!(!app.world().resource::<PendingRespawns>().0.is_empty());

        app.world_mut().despawn(blocker);
        run(&mut app, 1);
        assert!(tank_entity(&mut app, 1).is_some());
        with_tank(&mut app, 1, |tank| {
            assert!(tank.spawn_protection > 1.8);
        });
    }

    #[test]
    fn respawn_emits_spawn_visual_effect() {
        let mut app = start_campaign_slots(campaign_slots(1), 0, 59);
        run(&mut app, 181);
        app.world_mut().resource_mut::<CampaignState>().spawn_timer = 9_999.0;
        let pos = tank_position(&mut app, 1).unwrap();
        with_tank(&mut app, 1, |tank| tank.spawn_protection = 0.0);
        fire_at(&mut app, 900, Team::ENEMIES, pos, Direction::Right);
        run(&mut app, 2);
        clear_messages::<VisualEffect>(&mut app);
        run(&mut app, 121);
        assert!(
            visual_effects(&app)
                .iter()
                .any(|kind| matches!(kind, EffectKind::Spawn))
        );
        assert!(tank_entity(&mut app, 1).is_some());
    }

    #[test]
    fn campaign_wave_roster_and_active_limits_scale_with_players() {
        let expected = [(20, 4), (25, 5), (30, 6), (35, 6)];
        for (index, (roster_len, active_limit)) in expected.into_iter().enumerate() {
            let players = index as u32 + 1;
            let mut app = start_campaign_slots(campaign_slots(players), 0, 61 + index as u64);
            let campaign = app.world().resource::<CampaignState>();
            assert_eq!(campaign.roster.len(), roster_len);
            assert_eq!(campaign.active_limit, active_limit);
            assert_eq!(campaign.player_count, players as usize);
            let alive = {
                let mut query = app.world_mut().query::<(&Tank, &Owner)>();
                query
                    .iter(app.world())
                    .filter(|(tank, _)| tank.alive)
                    .count()
            };
            assert!(alive >= players as usize);
        }
    }

    #[test]
    fn campaign_spawns_an_enemy_every_three_seconds() {
        let mut app = start_campaign_slots(campaign_slots(1), 0, 71);
        run(&mut app, 181);
        app.world_mut().resource_mut::<ArenaEffects>().clock_timer = 9_999.0;
        app.world_mut().resource_mut::<CampaignState>().spawn_timer = 0.0;
        run(&mut app, 1);
        assert_eq!(enemy_count(&mut app), 1);
        {
            let mut query = app.world_mut().query::<(&Tank, &Owner)>();
            let enemies: Vec<&Tank> = query
                .iter(app.world())
                .filter(|(_, owner)| owner.team == Team::ENEMIES)
                .map(|(tank, _)| tank)
                .collect();
            assert_eq!(enemies.len(), 1);
            assert_eq!(enemies[0].spawn_protection, 2.0);
        }
        assert!((app.world().resource::<CampaignState>().spawn_timer - 3.0).abs() < 0.02);
        run(&mut app, 150);
        assert_eq!(enemy_count(&mut app), 1);
        run(&mut app, 40);
        assert_eq!(enemy_count(&mut app), 2);
    }

    #[test]
    fn campaign_waits_for_a_free_enemy_spawn_point() {
        let mut app = start_campaign_slots(campaign_slots(1), 0, 73);
        run(&mut app, 181);
        app.world_mut().resource_mut::<ArenaEffects>().clock_timer = 9_999.0;
        let spawns = app.world().resource::<ArenaGrid>().enemy_spawns.clone();
        let mut blockers = Vec::new();
        for (index, spawn) in spawns.iter().enumerate() {
            let mut tank = Tank::new(TankKind::Basic);
            tank.spawn_protection = 0.0;
            blockers.push(
                app.world_mut()
                    .spawn((
                        MatchEntity,
                        tank,
                        TankInput::default(),
                        WorldPos(spawn.center()),
                        Owner {
                            player_id: 800 + index as u32,
                            team: Team::ENEMIES,
                            name: "Blocker".into(),
                        },
                    ))
                    .id(),
            );
        }
        app.world_mut().resource_mut::<CampaignState>().spawn_timer = 0.0;
        run(&mut app, 2);
        assert_eq!(enemy_count(&mut app), 3);
        assert_eq!(app.world().resource::<CampaignState>().spawned, 0);

        app.world_mut().despawn(blockers[0]);
        run(&mut app, 1);
        assert_eq!(enemy_count(&mut app), 3);
        assert_eq!(app.world().resource::<CampaignState>().spawned, 1);
    }

    #[test]
    fn campaign_roster_exhaustion_stops_spawning() {
        let mut app = start_campaign_slots(campaign_slots(1), 0, 79);
        run(&mut app, 181);
        let roster_len = app.world().resource::<CampaignState>().roster.len() as u32;
        {
            let mut campaign = app.world_mut().resource_mut::<CampaignState>();
            campaign.spawned = roster_len;
            campaign.spawn_timer = 0.0;
        }
        let before = enemy_count(&mut app);
        run(&mut app, 200);
        assert_eq!(enemy_count(&mut app), before);
    }

    #[test]
    fn every_fifth_campaign_enemy_is_a_carrier() {
        let mut app = start_campaign_slots(campaign_slots(1), 0, 83);
        run(&mut app, 181);
        app.world_mut().resource_mut::<ArenaEffects>().clock_timer = 9_999.0;
        app.world_mut().resource_mut::<CampaignState>().active_limit = 20;
        let mut carriers = Vec::new();
        for _ in 0..5 {
            app.world_mut().resource_mut::<CampaignState>().spawn_timer = 0.0;
            run(&mut app, 1);
            let mut query = app.world_mut().query::<(&Tank, &Owner)>();
            let spawned: Vec<(&Tank, &Owner)> = query
                .iter(app.world())
                .filter(|(tank, owner)| tank.alive && owner.team == Team::ENEMIES)
                .collect();
            assert_eq!(spawned.len(), 1);
            carriers.push(spawned[0].0.carrier);
            let entity = {
                let mut query = app
                    .world_mut()
                    .query_filtered::<Entity, (With<Tank>, With<Owner>)>();
                query
                    .iter(app.world())
                    .find(|entity| {
                        app.world()
                            .get::<Owner>(*entity)
                            .is_some_and(|owner| owner.team == Team::ENEMIES)
                    })
                    .unwrap()
            };
            app.world_mut().despawn(entity);
        }
        assert_eq!(carriers, [false, false, false, false, true]);
    }

    #[test]
    fn campaign_powerups_apply_and_expire() {
        let mut app = start_campaign_slots(campaign_slots(1), 0, 89);
        run(&mut app, 181);
        app.world_mut().resource_mut::<CampaignState>().spawn_timer = 9_999.0;
        let pos = tank_position(&mut app, 1).unwrap();

        with_tank(&mut app, 1, |tank| tank.tier = 3);
        spawn_drop(&mut app, PowerUpKind::Star, pos);
        run(&mut app, 1);
        with_tank(&mut app, 1, |tank| assert_eq!(tank.tier, 4));
        spawn_drop(&mut app, PowerUpKind::Star, pos);
        run(&mut app, 1);
        with_tank(&mut app, 1, |tank| {
            assert_eq!(tank.tier, 4, "tier must stay capped at four");
        });

        spawn_drop(&mut app, PowerUpKind::Helmet, pos);
        run(&mut app, 1);
        with_tank(&mut app, 1, |tank| assert_eq!(tank.shield, 10.0));

        spawn_drop(&mut app, PowerUpKind::Tank, pos);
        run(&mut app, 1);
        assert_eq!(
            app.world()
                .resource::<PlayerRegistry>()
                .get(1)
                .unwrap()
                .lives,
            4
        );
        with_tank(&mut app, 1, |tank| assert_eq!(tank.lives, 4));

        {
            let mut registry = app.world_mut().resource_mut::<PlayerRegistry>();
            registry.get_mut(1).unwrap().lives = 9;
        }
        with_tank(&mut app, 1, |tank| tank.lives = 9);
        spawn_drop(&mut app, PowerUpKind::Tank, pos);
        run(&mut app, 1);
        assert_eq!(
            app.world()
                .resource::<PlayerRegistry>()
                .get(1)
                .unwrap()
                .lives,
            9
        );
        with_tank(&mut app, 1, |tank| assert_eq!(tank.lives, 9));

        spawn_drop(&mut app, PowerUpKind::Clock, pos);
        run(&mut app, 1);
        let clock = app.world().resource::<ArenaEffects>().clock_timer;
        assert!(clock > 7.9 && clock <= 8.0);

        spawn_drop(&mut app, PowerUpKind::Speed, pos);
        run(&mut app, 1);
        with_tank(&mut app, 1, |tank| assert_eq!(tank.speed_boost, 8.0));

        run(&mut app, 601);
        with_tank(&mut app, 1, |tank| {
            assert_eq!(tank.shield, 0.0, "helmet shield must expire");
            assert_eq!(tank.speed_boost, 0.0, "speed boost must expire");
        });
        assert_eq!(app.world().resource::<ArenaEffects>().clock_timer, 0.0);
    }

    #[test]
    fn pvp_shield_powerup_grants_five_seconds() {
        let mut app = start_pvp(GameMode::PvpFfa, 0, &[2], 97);
        run(&mut app, 181);
        let pos = tank_position(&mut app, 1).unwrap();
        spawn_drop(&mut app, PowerUpKind::Shield, pos);
        run(&mut app, 1);
        with_tank(&mut app, 1, |tank| assert_eq!(tank.shield, 5.0));
    }

    #[test]
    fn shovel_fortifies_warns_and_restores() {
        let mut app = start_campaign_slots(campaign_slots(1), 0, 101);
        run(&mut app, 181);
        let walls = app.world().resource::<ArenaGrid>().base_walls.clone();
        assert!(!walls.is_empty());
        let pos = tank_position(&mut app, 1).unwrap();
        spawn_drop(&mut app, PowerUpKind::Shovel, pos);
        run(&mut app, 1);
        let effects = app.world().resource::<ArenaEffects>();
        assert!(effects.shovel_active);
        assert!(effects.shovel_timer > 14.9);
        assert!(!effects.shovel_warning);
        {
            let grid = app.world().resource::<ArenaGrid>();
            assert!(
                walls
                    .iter()
                    .all(|wall| grid.tile(wall.x, wall.y) == Some(Tile::Steel))
            );
        }

        app.world_mut().resource_mut::<ArenaEffects>().shovel_timer = 3.0;
        run(&mut app, 1);
        assert!(app.world().resource::<ArenaEffects>().shovel_warning);

        app.world_mut().resource_mut::<ArenaEffects>().shovel_timer = 0.01;
        run(&mut app, 1);
        let effects = app.world().resource::<ArenaEffects>();
        assert!(!effects.shovel_active);
        assert!(!effects.shovel_warning);
        let grid = app.world().resource::<ArenaGrid>();
        assert!(
            walls
                .iter()
                .all(|wall| grid.tile(wall.x, wall.y) == Some(wall.original))
        );
    }

    #[test]
    fn grenade_destroys_active_enemies_and_awards_points() {
        let mut app = start_campaign_slots(campaign_slots(1), 0, 103);
        run(&mut app, 181);
        app.world_mut().resource_mut::<CampaignState>().spawn_timer = 9_999.0;
        let pos = tank_position(&mut app, 1).unwrap();
        let basic_pos = open_center(&app);
        let armor_pos = basic_pos + Vec2::new(40.0, 0.0);
        let basic = add_enemy(&mut app, 1_001, TankKind::Basic, basic_pos, false);
        let armor = add_enemy(&mut app, 1_002, TankKind::Armor, armor_pos, false);
        clear_messages::<TankDestroyed>(&mut app);
        clear_messages::<VisualEffect>(&mut app);
        spawn_drop(&mut app, PowerUpKind::Grenade, pos);
        run(&mut app, 1);

        assert!(app.world().get_entity(basic).is_err());
        assert!(app.world().get_entity(armor).is_err());
        let state = app.world().resource::<MatchState>();
        assert_eq!(state.score, 500);
        assert_eq!(state.enemies_destroyed, 2);
        assert_eq!(app.world().resource::<CampaignState>().destroyed, 2);
        assert_eq!(
            app.world()
                .resource::<PlayerRegistry>()
                .get(1)
                .unwrap()
                .score,
            500
        );
        assert_eq!(message_len::<TankDestroyed>(&app), 2);
        assert_eq!(
            visual_effects(&app)
                .iter()
                .filter(|kind| matches!(kind, EffectKind::Explosion))
                .count(),
            2
        );
    }

    #[test]
    fn grenade_carrier_drops_a_single_powerup() {
        let mut app = start_campaign_slots(campaign_slots(1), 0, 107);
        run(&mut app, 181);
        app.world_mut().resource_mut::<CampaignState>().spawn_timer = 9_999.0;
        let pos = tank_position(&mut app, 1).unwrap();
        let enemy_pos = open_center(&app);
        add_enemy(&mut app, 1_003, TankKind::Basic, enemy_pos, true);
        spawn_drop(&mut app, PowerUpKind::Grenade, pos);
        run(&mut app, 1);

        let mut query = app.world_mut().query::<&PowerUpDrop>();
        assert_eq!(query.iter(app.world()).count(), 1);

        // A second carrier killed while a drop exists must not add another.
        add_enemy(&mut app, 1_004, TankKind::Basic, enemy_pos, true);
        spawn_drop(&mut app, PowerUpKind::Grenade, pos);
        run(&mut app, 1);
        assert_eq!(query.iter(app.world()).count(), 1);
    }

    #[test]
    fn campaign_enemies_ignore_powerups_and_drops_persist() {
        let mut app = start_campaign_slots(campaign_slots(1), 0, 109);
        run(&mut app, 181);
        app.world_mut().resource_mut::<CampaignState>().spawn_timer = 9_999.0;
        let enemy_pos = open_center(&app);
        add_enemy(&mut app, 1_005, TankKind::Basic, enemy_pos, false);
        let drop = spawn_drop(&mut app, PowerUpKind::Tank, enemy_pos);
        run(&mut app, 240);
        assert!(app.world().get_entity(drop).is_ok());
    }

    #[test]
    fn clock_freezes_enemy_movement_and_firing() {
        let mut app = start_campaign_slots(campaign_slots(1), 0, 113);
        run(&mut app, 181);
        app.world_mut().resource_mut::<CampaignState>().spawn_timer = 9_999.0;
        let pos = open_center(&app);
        let enemy = add_enemy(&mut app, 1_006, TankKind::Basic, pos, false);
        if let Ok(mut entity) = app.world_mut().get_entity_mut(enemy) {
            *entity.get_mut::<TankInput>().unwrap() = TankInput {
                direction: Some(Direction::Right),
                fire: true,
                shot_seq: 0,
            };
        }
        app.world_mut().resource_mut::<ArenaEffects>().clock_timer = 8.0;
        run(&mut app, 10);
        assert_eq!(app.world().get::<WorldPos>(enemy).unwrap().0, pos);
        assert_eq!(message_len::<ShotFired>(&app), 0);

        app.world_mut().resource_mut::<ArenaEffects>().clock_timer = 0.0;
        run(&mut app, 1);
        assert_eq!(message_len::<ShotFired>(&app), 1);
        assert_ne!(app.world().get::<WorldPos>(enemy).unwrap().0, pos);
    }

    #[test]
    fn speed_boost_moves_thirty_percent_faster() {
        let mut app = start_pvp(GameMode::PvpFfa, 0, &[2], 127);
        run(&mut app, 181);
        let start = open_center(&app);
        let player = tank_entity(&mut app, 1).unwrap();
        if let Ok(mut entity) = app.world_mut().get_entity_mut(player) {
            *entity.get_mut::<WorldPos>().unwrap() = WorldPos(start);
            entity.get_mut::<Tank>().unwrap().facing = Direction::Right;
        }
        set_input(
            &mut app,
            1,
            TankInput {
                direction: Some(Direction::Right),
                fire: false,
                shot_seq: 0,
            },
        );
        run(&mut app, 1);
        let base_delta = tank_position(&mut app, 1).unwrap().distance(start);

        let pos = tank_position(&mut app, 1).unwrap();
        spawn_drop(&mut app, PowerUpKind::Speed, pos);
        run(&mut app, 1);
        let boosted_start = tank_position(&mut app, 1).unwrap();
        run(&mut app, 1);
        let boosted_delta = tank_position(&mut app, 1).unwrap().distance(boosted_start);
        assert!(
            boosted_delta > base_delta * 1.2,
            "boosted {boosted_delta} vs base {base_delta}"
        );
    }

    #[test]
    fn campaign_shared_score_and_stage_bonus_carry_over() {
        let mut app = start_campaign_slots(campaign_slots(1), 0, 131);
        run(&mut app, 181);
        {
            let roster_len = app.world().resource::<CampaignState>().roster.len() as u32;
            let mut state = app.world_mut().resource_mut::<MatchState>();
            state.score = 500;
            let mut campaign = app.world_mut().resource_mut::<CampaignState>();
            campaign.spawned = roster_len;
            campaign.destroyed = roster_len;
        }
        run(&mut app, 2);
        assert_eq!(
            app.world().resource::<MatchState>().phase,
            MatchPhase::StageTransition
        );
        run(&mut app, 400);
        let state = app.world().resource::<MatchState>();
        assert_eq!(state.stage_index, 1);
        assert_eq!(state.score, 1_500);
        assert_eq!(state.stage_start_score, 1_500);
    }

    #[test]
    fn campaign_enemy_points_are_awarded() {
        let mut app = start_campaign_slots(campaign_slots(1), 0, 137);
        run(&mut app, 181);
        app.world_mut().resource_mut::<CampaignState>().spawn_timer = 9_999.0;
        let pos = open_center(&app);
        let enemy = add_enemy(&mut app, 1_100, TankKind::Armor, pos, false);
        for hit in 0..4 {
            fire_at(&mut app, 1, Team::DEFENDERS, pos, Direction::Right);
            run(&mut app, 2);
            if hit < 3 {
                assert!(app.world().get_entity(enemy).is_ok());
            }
        }
        let state = app.world().resource::<MatchState>();
        assert_eq!(state.score, TankKind::Armor.points());
        assert_eq!(state.enemies_destroyed, 1);
        assert_eq!(app.world().resource::<CampaignState>().destroyed, 1);
    }

    #[test]
    fn stage_start_score_snapshot_is_preserved() {
        let mut app = app_with_catalog();
        let config = MatchConfig {
            mode: GameMode::Campaign,
            local_players: 1,
            ..Default::default()
        };
        begin_match_with_score(app.world_mut(), config, vec!["P1".into()], 3, 777).unwrap();
        let state = app.world().resource::<MatchState>();
        assert_eq!(state.score, 777);
        assert_eq!(state.stage_start_score, 777);
    }

    #[test]
    fn four_slot_matches_start_on_each_shipped_arena() {
        for arena_index in 0..2 {
            for (mode, teams) in [
                (GameMode::PvpFfa, &[2u8, 3, 4, 5][..]),
                (GameMode::PvpTeams, &[0u8, 0, 1, 1][..]),
            ] {
                let mut app = start_pvp(mode, arena_index, teams, 139 + arena_index as u64);
                assert_eq!(tank_count(&mut app), 4);
                let mut query = app.world_mut().query::<(&Owner, &WorldPos, &Tank)>();
                let tanks: Vec<(u32, Vec2, Team)> = query
                    .iter(app.world())
                    .map(|(owner, pos, _)| (owner.player_id, pos.0, owner.team))
                    .collect();
                for (index, (_, pos, _)) in tanks.iter().enumerate() {
                    for (_, other, _) in tanks.iter().skip(index + 1) {
                        assert!(
                            pos.distance(*other) >= TANK_SIZE,
                            "spawns overlap on arena {arena_index}"
                        );
                    }
                }
                if mode == GameMode::PvpTeams {
                    let team_of = |id: u32| {
                        tanks
                            .iter()
                            .find(|(player_id, _, _)| *player_id == id)
                            .unwrap()
                            .2
                    };
                    assert_eq!(team_of(1), team_of(2));
                    assert_eq!(team_of(3), team_of(4));
                    assert_ne!(team_of(1), team_of(3));
                }
                run(&mut app, 181);
                assert_eq!(
                    app.world().resource::<MatchState>().phase,
                    MatchPhase::Playing
                );
                assert_eq!(tank_count(&mut app), 4);
                for id in 1..=4 {
                    with_tank(&mut app, id, |tank| {
                        assert!(tank.spawn_protection > 1.8);
                    });
                }
            }
        }
    }

    #[test]
    fn pvp_bots_fill_slots_spawn_with_brains_and_respawn() {
        let config = MatchConfig {
            mode: GameMode::PvpFfa,
            local_players: 1,
            bots: 3,
            difficulty: Difficulty::Normal,
            ..Default::default()
        };
        let slots = build_player_slots(&config, &["P1".into()]);
        assert_eq!(slots.len(), 4);
        let mut app = app_with_catalog();
        begin_match_with_slots(app.world_mut(), config, slots, 149, 0).unwrap();
        assert_eq!(tank_count(&mut app), 4);
        {
            let mut query = app.world_mut().query::<&BotBrain>();
            assert_eq!(query.iter(app.world()).count(), 3);
        }
        with_tank(&mut app, 1, |tank| assert!(!tank.is_bot));
        with_tank(&mut app, 2, |tank| {
            assert!(tank.is_bot);
            assert_eq!(tank.spawn_protection, 2.0);
        });
        run(&mut app, 181);

        let pos = tank_position(&mut app, 2).unwrap();
        with_tank(&mut app, 2, |tank| tank.spawn_protection = 0.0);
        fire_at(&mut app, 900, Team::ENEMIES, pos, Direction::Right);
        run(&mut app, 2);
        assert!(tank_entity(&mut app, 2).is_none());
        run(&mut app, 181);
        assert!(tank_entity(&mut app, 2).is_some());
        let bot = tank_entity(&mut app, 2).unwrap();
        assert!(app.world().get::<BotBrain>(bot).is_some());

        app.world_mut().resource_mut::<MatchState>().phase = MatchPhase::Results;
        run(&mut app, 1);
        let mut query = app.world_mut().query::<&BotBrain>();
        assert_eq!(query.iter(app.world()).count(), 0);
        assert!(app.world().resource::<PlayerRegistry>().get(1).is_some());
    }

    #[test]
    fn campaign_enemies_do_not_respawn() {
        let mut app = start_campaign_slots(campaign_slots(1), 0, 151);
        run(&mut app, 181);
        app.world_mut().resource_mut::<CampaignState>().spawn_timer = 9_999.0;
        let pos = open_center(&app);
        add_enemy(&mut app, 1_200, TankKind::Basic, pos, false);
        fire_at(&mut app, 1, Team::DEFENDERS, pos, Direction::Right);
        run(&mut app, 2);
        assert!(tank_entity(&mut app, 1_200).is_none());
        assert!(app.world().resource::<PendingRespawns>().0.is_empty());
        run(&mut app, 240);
        assert!(tank_entity(&mut app, 1_200).is_none());
    }

    #[test]
    fn kill_attribution_credits_bots_and_skips_base_destruction() {
        let mut app = start_pvp(GameMode::PvpFfa, 0, &[2], 31);
        run(&mut app, 181);
        let player_pos = tank_position(&mut app, 1).unwrap();
        with_tank(&mut app, 1, |tank| tank.spawn_protection = 0.0);
        let target_pos = open_center(&app);
        add_target(&mut app, 60, Team::ENEMIES, TankKind::Power, target_pos);
        fire_at(&mut app, 60, Team::ENEMIES, player_pos, Direction::Right);
        run(&mut app, 2);
        let registry = app.world().resource::<PlayerRegistry>();
        assert_eq!(registry.get(60).unwrap().kills, 1);
        assert_eq!(registry.get(60).unwrap().score, 1);
        assert_eq!(registry.get(1).unwrap().deaths, 1);

        let mut campaign = start_campaign_slots(campaign_slots(1), 0, 33);
        run(&mut campaign, 181);
        let base = campaign
            .world()
            .resource::<ArenaGrid>()
            .base_center()
            .unwrap();
        clear_messages::<TankDestroyed>(&mut campaign);
        fire_at(&mut campaign, 900, Team::ENEMIES, base, Direction::Right);
        run(&mut campaign, 2);
        assert_eq!(
            campaign.world().resource::<MatchState>().outcome,
            Some(MatchOutcome::Defeat)
        );
        assert_eq!(message_len::<TankDestroyed>(&campaign), 0);
        let registry = campaign.world().resource::<PlayerRegistry>();
        assert!(registry.players.iter().all(|player| player.kills == 0));
    }

    #[test]
    fn tank_destruction_emits_explosion_and_destroyed_event() {
        let mut app = start_pvp(GameMode::PvpFfa, 0, &[2], 37);
        run(&mut app, 181);
        let pos = open_center(&app);
        let target = add_target(&mut app, 61, Team::ENEMIES, TankKind::Basic, pos);
        clear_messages::<TankDestroyed>(&mut app);
        clear_messages::<VisualEffect>(&mut app);
        fire_at(&mut app, 1, Team(2), pos, Direction::Right);
        run(&mut app, 2);
        assert!(app.world().get_entity(target).is_err());
        assert_eq!(message_len::<TankDestroyed>(&app), 1);
        assert!(
            visual_effects(&app)
                .iter()
                .any(|kind| matches!(kind, EffectKind::Explosion))
        );
        assert!(
            visual_effects(&app)
                .iter()
                .any(|kind| matches!(kind, EffectKind::HitSpark))
        );
    }

    #[test]
    fn campaign_spawns_three_and_four_players_without_overlap() {
        for count in [3, 4] {
            let mut app = start_campaign_slots(campaign_slots(count), 0, 157 + count as u64);
            assert_eq!(tank_count(&mut app), count as usize);
            let mut query = app.world_mut().query::<(&Owner, &WorldPos)>();
            let positions: Vec<Vec2> = query.iter(app.world()).map(|(_, pos)| pos.0).collect();
            assert_eq!(positions.len(), count as usize);
            let grid = app.world().resource::<ArenaGrid>().clone();
            for (index, pos) in positions.iter().enumerate() {
                assert!(!grid.tank_blocked(*pos));
                for other in positions.iter().skip(index + 1) {
                    assert!(pos.distance(*other) >= TANK_SIZE);
                }
            }
            run(&mut app, 181);
            assert_eq!(
                app.world().resource::<MatchState>().phase,
                MatchPhase::Playing
            );
            assert_eq!(tank_count(&mut app), count as usize);
        }
    }

    #[test]
    fn stage_transition_respawns_all_three_or_four_players() {
        for count in [3, 4] {
            let mut app = start_campaign_slots(campaign_slots(count), 0, 161 + count as u64);
            run(&mut app, 181);
            let roster_len = app.world().resource::<CampaignState>().roster.len() as u32;
            {
                let mut state = app.world_mut().resource_mut::<MatchState>();
                state.score = 0;
                let mut campaign = app.world_mut().resource_mut::<CampaignState>();
                campaign.spawned = roster_len;
                campaign.destroyed = roster_len;
            }
            run(&mut app, 2);
            assert_eq!(
                app.world().resource::<MatchState>().phase,
                MatchPhase::StageTransition
            );
            run(&mut app, 365);
            assert_eq!(app.world().resource::<MatchState>().stage_index, 1);
            assert_eq!(
                app.world().resource::<MatchState>().phase,
                MatchPhase::Playing
            );
            assert_eq!(tank_count(&mut app), count as usize);
            let mut query = app.world_mut().query::<(&Owner, &WorldPos)>();
            let positions: Vec<Vec2> = query.iter(app.world()).map(|(_, pos)| pos.0).collect();
            for (index, pos) in positions.iter().enumerate() {
                for other in positions.iter().skip(index + 1) {
                    assert!(pos.distance(*other) >= TANK_SIZE);
                }
            }
        }
    }

    #[test]
    fn failed_start_leaves_no_partial_match() {
        let mut app = app_with_catalog();
        let config = MatchConfig {
            mode: GameMode::Campaign,
            local_players: 1,
            stage_index: 99,
            ..Default::default()
        };
        assert!(begin_match_with_slots(app.world_mut(), config, campaign_slots(1), 1, 0).is_err());
        assert!(app.world().get_resource::<MatchState>().is_none());
        assert!(app.world().get_resource::<PlayerRegistry>().is_none());
        assert_eq!(tank_count(&mut app), 0);

        // A team battle that cannot place every slot must also fail before
        // inserting any match state or tanks.
        let mut app = app_with_catalog();
        let config = MatchConfig {
            mode: GameMode::PvpTeams,
            local_players: 1,
            arena_index: 0,
            ..Default::default()
        };
        assert!(
            begin_match_with_slots(app.world_mut(), config, pvp_slots(&[0, 0, 0]), 1, 0,).is_err()
        );
        assert!(app.world().get_resource::<MatchState>().is_none());
        assert!(app.world().get_resource::<PlayerRegistry>().is_none());
        assert_eq!(tank_count(&mut app), 0);
    }

    #[test]
    fn team_battle_scores_only_opposing_kills() {
        let mut app = start_pvp(GameMode::PvpTeams, 0, &[0, 0, 1, 1], 163);
        run(&mut app, 181);
        let target_pos = tank_position(&mut app, 3).unwrap();
        with_tank(&mut app, 3, |tank| tank.spawn_protection = 0.0);
        fire_at(&mut app, 1, Team(0), target_pos, Direction::Right);
        run(&mut app, 2);
        let state = app.world().resource::<MatchState>();
        assert_eq!(state.team_scores, [1, 0]);
        let registry = app.world().resource::<PlayerRegistry>();
        assert_eq!(registry.get(1).unwrap().kills, 1);
        assert_eq!(registry.get(3).unwrap().deaths, 1);
    }

    #[test]
    fn team_battle_friendly_fire_defaults_off() {
        let mut app = start_pvp(GameMode::PvpTeams, 0, &[0, 0, 1, 1], 167);
        run(&mut app, 181);
        assert!(!app.world().resource::<MatchConfig>().friendly_fire);
        let target_pos = tank_position(&mut app, 2).unwrap();
        with_tank(&mut app, 2, |tank| tank.spawn_protection = 0.0);
        fire_at(&mut app, 1, Team(0), target_pos, Direction::Right);
        run(&mut app, 2);
        assert!(tank_entity(&mut app, 2).is_some());
        assert_eq!(app.world().resource::<MatchState>().team_scores, [0, 0]);
    }

    #[test]
    fn team_battle_friendly_fire_teamkill_awards_no_team_point() {
        let mut app = start_pvp(GameMode::PvpTeams, 0, &[0, 0, 1, 1], 173);
        app.world_mut().resource_mut::<MatchConfig>().friendly_fire = true;
        run(&mut app, 181);
        let target_pos = tank_position(&mut app, 2).unwrap();
        with_tank(&mut app, 2, |tank| tank.spawn_protection = 0.0);
        fire_at(&mut app, 1, Team(0), target_pos, Direction::Right);
        run(&mut app, 2);
        assert!(tank_entity(&mut app, 2).is_none());
        let state = app.world().resource::<MatchState>();
        assert_eq!(state.team_scores, [0, 0]);
        let registry = app.world().resource::<PlayerRegistry>();
        assert_eq!(registry.get(1).unwrap().kills, 1);
        assert_eq!(registry.get(2).unwrap().deaths, 1);
    }

    #[test]
    fn team_battle_time_limit_and_draw_outcomes() {
        let mut app = start_pvp(GameMode::PvpTeams, 0, &[0, 0, 1, 1], 179);
        run(&mut app, 181);
        {
            let limit = app.world().resource::<MatchConfig>().time_limit_seconds();
            let mut state = app.world_mut().resource_mut::<MatchState>();
            state.team_scores = [2, 1];
            state.round_elapsed = limit - 0.01;
        }
        run(&mut app, 2);
        let state = app.world().resource::<MatchState>();
        assert_eq!(state.phase, MatchPhase::Results);
        assert_eq!(state.outcome, Some(MatchOutcome::TeamWin(0)));

        let mut app = start_pvp(GameMode::PvpTeams, 1, &[0, 0, 1, 1], 181);
        run(&mut app, 181);
        {
            let limit = app.world().resource::<MatchConfig>().time_limit_seconds();
            let mut state = app.world_mut().resource_mut::<MatchState>();
            state.team_scores = [1, 1];
            state.round_elapsed = limit - 0.01;
        }
        run(&mut app, 2);
        let state = app.world().resource::<MatchState>();
        assert_eq!(state.phase, MatchPhase::Results);
        assert_eq!(state.outcome, Some(MatchOutcome::Draw));
    }

    #[test]
    fn team_battle_score_limit_ends_match() {
        let mut app = start_pvp(GameMode::PvpTeams, 0, &[0, 0, 1, 1], 191);
        run(&mut app, 181);
        app.world_mut().resource_mut::<MatchState>().team_scores = [9, 0];
        let target_pos = tank_position(&mut app, 3).unwrap();
        with_tank(&mut app, 3, |tank| tank.spawn_protection = 0.0);
        fire_at(&mut app, 1, Team(0), target_pos, Direction::Right);
        run(&mut app, 2);
        let state = app.world().resource::<MatchState>();
        assert_eq!(state.phase, MatchPhase::Results);
        assert_eq!(state.outcome, Some(MatchOutcome::TeamWin(0)));
    }

    #[test]
    fn upgraded_player_tier_resets_on_death_and_respawn() {
        let mut app = start_campaign_slots(campaign_slots(1), 0, 197);
        run(&mut app, 181);
        app.world_mut().resource_mut::<CampaignState>().spawn_timer = 9_999.0;
        let pos = tank_position(&mut app, 1).unwrap();
        with_tank(&mut app, 1, |tank| {
            tank.tier = 4;
            tank.spawn_protection = 0.0;
        });
        fire_at(&mut app, 900, Team::ENEMIES, pos, Direction::Right);
        run(&mut app, 2);
        assert!(tank_entity(&mut app, 1).is_none());
        run(&mut app, 121);
        assert!(tank_entity(&mut app, 1).is_some());
        with_tank(&mut app, 1, |tank| assert_eq!(tank.tier, 1));
    }

    #[test]
    fn enemy_archetype_projectile_speeds_differ() {
        let mut app = start_pvp(GameMode::PvpFfa, 0, &[2], 199);
        run(&mut app, 181);
        let pos = open_center(&app);
        add_target(&mut app, 70, Team::ENEMIES, TankKind::Power, pos);
        add_target(
            &mut app,
            71,
            Team::ENEMIES,
            TankKind::Basic,
            pos + Vec2::new(64.0, 0.0),
        );
        for id in [70, 71] {
            let entity = tank_entity(&mut app, id).unwrap();
            if let Ok(mut entity) = app.world_mut().get_entity_mut(entity) {
                *entity.get_mut::<TankInput>().unwrap() = TankInput {
                    direction: None,
                    fire: true,
                    shot_seq: 0,
                };
            }
        }
        run(&mut app, 1);
        let mut query = app.world_mut().query::<&Projectile>();
        let shots: Vec<&Projectile> = query.iter(app.world()).collect();
        let power = shots.iter().find(|shot| shot.owner_id == 70).unwrap();
        let basic = shots.iter().find(|shot| shot.owner_id == 71).unwrap();
        assert_eq!(power.speed, FAST_BULLET_SPEED);
        assert_eq!(basic.speed, BULLET_SPEED);
    }

    #[test]
    fn weapon_tier_projectile_stats_capacity_and_steel_break() {
        let mut app = start_pvp(GameMode::PvpFfa, 0, &[2], 223);
        run(&mut app, 181);
        let pos = open_center(&app);
        for tier in 1..=4u8 {
            clear_projectiles(&mut app);
            let preexisting = MAX_ACTIVE_PROJECTILES[usize::from(tier - 1)] - 1;
            for index in 0..preexisting {
                fire_at(
                    &mut app,
                    1,
                    Team(2),
                    pos + Vec2::new(index as f32 * 32.0, 0.0),
                    Direction::Up,
                );
            }
            with_tank(&mut app, 1, |tank| {
                tank.tier = tier;
                tank.cooldown = 0.0;
                tank.facing = Direction::Right;
                tank.spawn_protection = 0.0;
            });
            set_input(
                &mut app,
                1,
                TankInput {
                    direction: None,
                    fire: true,
                    shot_seq: 0,
                },
            );
            clear_messages::<ShotFired>(&mut app);
            run(&mut app, 1);
            assert_eq!(message_len::<ShotFired>(&app), 1, "tier {tier}");
            let expected_speed = if tier >= 2 {
                FAST_BULLET_SPEED
            } else {
                BULLET_SPEED
            };
            let mut query = app.world_mut().query::<&Projectile>();
            assert!(
                query.iter(app.world()).any(|shot| shot.owner_id == 1
                    && shot.speed == expected_speed
                    && shot.can_break_steel == (tier == 4)),
                "tier {tier} projectile stats"
            );
            with_tank(&mut app, 1, |tank| {
                assert_eq!(tank.cooldown, WEAPON_COOLDOWN[usize::from(tier - 1)]);
            });

            let victim = {
                let mut query = app.world_mut().query_filtered::<Entity, With<Projectile>>();
                query.iter(app.world()).next().unwrap()
            };
            app.world_mut().despawn(victim);
            with_tank(&mut app, 1, |tank| tank.cooldown = 0.0);
            clear_messages::<ShotFired>(&mut app);
            run(&mut app, 1);
            assert_eq!(
                message_len::<ShotFired>(&app),
                1,
                "tier {tier} may fire once a projectile slot frees"
            );

            // At the capacity limit, another shot must be rejected.
            with_tank(&mut app, 1, |tank| tank.cooldown = 0.0);
            clear_messages::<ShotFired>(&mut app);
            run(&mut app, 1);
            assert_eq!(
                message_len::<ShotFired>(&app),
                0,
                "tier {tier} active-projectile limit"
            );
        }

        // A fired tier-4 projectile destroys steel; lower tiers do not.
        clear_projectiles(&mut app);
        with_tank(&mut app, 1, |tank| {
            tank.tier = 4;
            tank.cooldown = 0.0;
            tank.facing = Direction::Right;
        });
        let player_entity = tank_entity(&mut app, 1).unwrap();
        if let Ok(mut entity) = app.world_mut().get_entity_mut(player_entity) {
            *entity.get_mut::<WorldPos>().unwrap() = WorldPos(pos);
        }
        let steel_x = pos.x as i32 / 16 + 2;
        let steel_y = pos.y as i32 / 16;
        app.world_mut()
            .resource_mut::<ArenaGrid>()
            .set_tile(steel_x, steel_y, Tile::Steel);
        set_input(
            &mut app,
            1,
            TankInput {
                direction: None,
                fire: true,
                shot_seq: 0,
            },
        );
        run(&mut app, 10);
        assert_eq!(
            app.world().resource::<ArenaGrid>().tile(steel_x, steel_y),
            Some(Tile::Empty)
        );
    }

    #[test]
    fn pvp_powerup_cadence_and_expiry() {
        let mut app = start_pvp(GameMode::PvpFfa, 0, &[2], 211);
        run(&mut app, 181);
        app.world_mut().resource_mut::<PvpState>().powerup_timer = 0.0;
        run(&mut app, 1);
        let (drop_entity, kind, expires) = {
            let mut query = app.world_mut().query::<(Entity, &PowerUpDrop)>();
            let drops: Vec<(Entity, &PowerUpDrop)> = query.iter(app.world()).collect();
            assert_eq!(drops.len(), 1);
            (drops[0].0, drops[0].1.kind, drops[0].1.expires_in)
        };
        assert!(PowerUpKind::PVP.contains(&kind));
        assert_eq!(expires, Some(20.0));
        assert!((app.world().resource::<PvpState>().powerup_timer - 15.0).abs() < 0.001);

        app.world_mut().resource_mut::<PvpState>().powerup_timer = 0.0;
        run(&mut app, 1);
        let mut query = app.world_mut().query::<&PowerUpDrop>();
        assert_eq!(
            query.iter(app.world()).count(),
            1,
            "only one PvP power-up may exist"
        );

        if let Ok(mut entity) = app.world_mut().get_entity_mut(drop_entity) {
            entity.get_mut::<PowerUpDrop>().unwrap().expires_in = Some(0.01);
        }
        run(&mut app, 1);
        let mut query = app.world_mut().query::<&PowerUpDrop>();
        assert_eq!(query.iter(app.world()).count(), 0);
        assert!((app.world().resource::<PvpState>().powerup_timer - 15.0).abs() < 0.001);
    }
}
