//! Sprite rendering for the arena, tanks, projectiles, power-ups, and effects.

use std::collections::HashMap;

use bevy::math::Rect;
use bevy::prelude::*;
use bevy::sprite::Text2dShadow;
use tanks_core::{
    ARENA_PX, ArenaGrid, BaseDestroyed, Direction, EffectKind, GameMode, Owner, PowerUpDrop,
    PowerUpKind, Projectile, TILE_SIZE, Tank, TankDestroyed, TankKind, Team, VisualEffect,
    WorldPos,
};

use crate::states::AppState;

pub const RENDER_SCALE: f32 = 1.5;
pub const ARENA_CENTER: f32 = ARENA_PX * 0.5;

/// Number of frames in each generated tank hull strip.
pub const TRACK_FRAME_COUNT: usize = 3;
/// Size of one tank/explosion/pickup animation cell in pixels.
pub const SPRITE_FRAME_SIZE: f32 = 32.0;
/// Number of cells in the pickup flash strip.
pub const PICKUP_FRAME_COUNT: usize = 3;
/// The bundled bitmap font atlas, in glyph order.
pub const PIXEL_FONT_GLYPHS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789 -:!?./+*";
pub const PIXEL_FONT_COLUMNS: usize = 16;
pub const PIXEL_FONT_CELL: f32 = 8.0;

// ---------------------------------------------------------------------------
// Theme and team identity
// ---------------------------------------------------------------------------

/// A colourblind-friendly palette based on Okabe-Ito.
///
/// Team identity never relies on colour alone: every team also has a distinct
/// icon shape and a text label supplied by [`TeamIdentity`].
#[derive(Debug, Clone)]
pub struct Palette {
    pub players: [Color; 4],
    pub defender: Color,
    pub enemy: Color,
    pub damage_tint: Color,
    pub shield_tint: Color,
    pub effect_muzzle: Color,
    pub effect_hit: Color,
    pub effect_explosion: Color,
    pub effect_pickup: Color,
    pub effect_spawn: Color,
    pub effect_base: Color,
    pub text: Color,
    pub text_shadow: Color,
}

impl Default for Palette {
    fn default() -> Self {
        Self {
            players: [
                Color::srgb_u8(0, 158, 115),   // bluish green (P1)
                Color::srgb_u8(230, 159, 0),   // orange (P2)
                Color::srgb_u8(0, 114, 178),   // blue (P3)
                Color::srgb_u8(204, 121, 167), // reddish purple (P4)
            ],
            defender: Color::srgb_u8(0, 158, 115),
            enemy: Color::srgb_u8(213, 94, 0),
            damage_tint: Color::srgb_u8(255, 170, 145),
            shield_tint: Color::srgb_u8(166, 230, 255),
            effect_muzzle: Color::srgb_u8(240, 228, 66),
            effect_hit: Color::srgb_u8(230, 159, 0),
            effect_explosion: Color::srgb_u8(213, 94, 0),
            effect_pickup: Color::srgb_u8(0, 158, 115),
            effect_spawn: Color::srgb_u8(86, 180, 233),
            effect_base: Color::srgb_u8(213, 94, 0),
            text: Color::srgb_u8(255, 255, 244),
            text_shadow: Color::srgb_u8(13, 17, 23),
        }
    }
}

/// Presentation theme shared by the arena renderer and future UI/HUD work.
#[derive(Resource, Debug, Clone, Default)]
pub struct Theme {
    pub palette: Palette,
}

impl Theme {
    pub fn team_identity(&self, owner: &Owner, mode: GameMode) -> TeamIdentity {
        self.palette.team_identity(owner, mode)
    }
}

/// Shape-based team icon. The variants deliberately differ in silhouette, not
/// just in their palette colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TeamIcon {
    Player(u8),
    Defender,
    Enemy,
}

impl TeamIcon {
    pub const ALL: [TeamIcon; 6] = [
        TeamIcon::Player(0),
        TeamIcon::Player(1),
        TeamIcon::Player(2),
        TeamIcon::Player(3),
        TeamIcon::Defender,
        TeamIcon::Enemy,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Player(0) => "P1",
            Self::Player(1) => "P2",
            Self::Player(2) => "P3",
            Self::Player(3) => "P4",
            Self::Defender => "DEF",
            Self::Enemy => "ENEMY",
            Self::Player(_) => "P?",
        }
    }

    pub fn sprite_path(self) -> &'static str {
        match self {
            Self::Player(0) => "sprites/team_p1.png",
            Self::Player(1) => "sprites/team_p2.png",
            Self::Player(2) => "sprites/team_p3.png",
            Self::Player(3) => "sprites/team_p4.png",
            Self::Defender => "sprites/team_defender.png",
            Self::Enemy => "sprites/team_enemy.png",
            Self::Player(_) => "sprites/team_p1.png",
        }
    }

    pub fn index(self) -> usize {
        match self {
            Self::Player(index) => usize::from(index.min(3)),
            Self::Defender => 4,
            Self::Enemy => 5,
        }
    }
}

/// Everything a HUD/nameplate needs to identify a team without colour alone.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TeamIdentity {
    pub variant: u8,
    pub icon: TeamIcon,
    pub team_label: &'static str,
    pub player_label: &'static str,
    pub color: Color,
}

impl Palette {
    pub fn team_identity(&self, owner: &Owner, mode: GameMode) -> TeamIdentity {
        let variant = player_variant_index(mode, owner);
        let player_label = player_label(owner.player_id);
        match mode {
            GameMode::Campaign if owner.team == Team::ENEMIES => TeamIdentity {
                variant: 0,
                icon: TeamIcon::Enemy,
                team_label: "ENEMY",
                player_label: "E",
                color: self.enemy,
            },
            GameMode::Campaign => TeamIdentity {
                variant,
                icon: TeamIcon::Player(variant),
                team_label: "DEFENDERS",
                player_label,
                color: self.players[usize::from(variant)],
            },
            GameMode::PvpTeams => {
                let team_index = (owner.team.0 % 2).min(1);
                TeamIdentity {
                    variant: team_index,
                    icon: TeamIcon::Player(team_index),
                    team_label: if team_index == 0 { "TEAM A" } else { "TEAM B" },
                    player_label,
                    color: self.players[usize::from(team_index)],
                }
            }
            GameMode::PvpFfa => TeamIdentity {
                variant,
                icon: TeamIcon::Player(variant),
                team_label: player_label,
                player_label,
                color: self.players[usize::from(variant)],
            },
        }
    }
}

/// Pick one of four distinct player tank variants by owner/team.
pub fn player_variant_index(mode: GameMode, owner: &Owner) -> u8 {
    match mode {
        GameMode::PvpTeams => owner.team.0 % 2,
        GameMode::Campaign | GameMode::PvpFfa => ((owner.player_id.saturating_sub(1)) % 4) as u8,
    }
}

fn player_label(player_id: u32) -> &'static str {
    match player_id {
        1 => "P1",
        2 => "P2",
        3 => "P3",
        4 => "P4",
        _ => "P?",
    }
}

/// The tank sprite family selected for an entity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TankVisualKey {
    Player(u8),
    Enemy(TankKind),
}

pub fn tank_visual_key(tank: &Tank, owner: &Owner, mode: GameMode) -> TankVisualKey {
    match tank.kind {
        TankKind::Player => TankVisualKey::Player(player_variant_index(mode, owner)),
        kind => TankVisualKey::Enemy(kind),
    }
}

#[derive(Debug, Clone)]
pub struct TankVisualSet {
    pub hull: Handle<Image>,
    pub turret: Option<Handle<Image>>,
}

#[derive(Resource, Clone)]
pub struct SpriteAssets {
    pub brick: Handle<Image>,
    pub steel: Handle<Image>,
    pub water: Handle<Image>,
    pub forest: Handle<Image>,
    pub ice: Handle<Image>,
    pub empty: Handle<Image>,
    pub eagle: Handle<Image>,
    pub projectile: Handle<Image>,
    pub explosion: Handle<Image>,
    pub pickup_effect: Handle<Image>,
    pub tank_p1: Handle<Image>,
    pub tank_p2: Handle<Image>,
    pub tank_p3: Handle<Image>,
    pub tank_p4: Handle<Image>,
    pub tank_visuals: HashMap<TankVisualKey, TankVisualSet>,
    pub tanks: HashMap<TankKind, Handle<Image>>,
    pub powerups: HashMap<PowerUpKind, Handle<Image>>,
    pub team_icons: HashMap<TeamIcon, Handle<Image>>,
    pub pixel_font: Handle<Image>,
}

impl SpriteAssets {
    pub fn load(asset_server: &AssetServer) -> Self {
        let load = |path: &str| asset_server.load(path.to_string());
        let mut tanks = HashMap::new();
        tanks.insert(TankKind::Basic, load("sprites/tank_enemy_basic.png"));
        tanks.insert(TankKind::Fast, load("sprites/tank_enemy_fast.png"));
        tanks.insert(TankKind::Power, load("sprites/tank_enemy_power.png"));
        tanks.insert(TankKind::Armor, load("sprites/tank_enemy_armor.png"));
        let mut powerups = HashMap::new();
        for (kind, file) in [
            (PowerUpKind::Star, "powerup_star.png"),
            (PowerUpKind::Helmet, "powerup_helmet.png"),
            (PowerUpKind::Grenade, "powerup_grenade.png"),
            (PowerUpKind::Shovel, "powerup_shovel.png"),
            (PowerUpKind::Tank, "powerup_tank.png"),
            (PowerUpKind::Clock, "powerup_clock.png"),
            (PowerUpKind::Shield, "powerup_shield.png"),
            (PowerUpKind::Speed, "powerup_speed.png"),
        ] {
            powerups.insert(kind, load(&format!("sprites/{file}")));
        }

        let mut tank_visuals = HashMap::new();
        for (index, base) in [
            "tank_p1",
            "tank_p2",
            "tank_enemy_basic",
            "tank_enemy_fast",
            "tank_enemy_power",
            "tank_enemy_armor",
            "tank_p3",
            "tank_p4",
        ]
        .into_iter()
        .enumerate()
        {
            let key = match index {
                0 => TankVisualKey::Player(0),
                1 => TankVisualKey::Player(1),
                6 => TankVisualKey::Player(2),
                7 => TankVisualKey::Player(3),
                2 => TankVisualKey::Enemy(TankKind::Basic),
                3 => TankVisualKey::Enemy(TankKind::Fast),
                4 => TankVisualKey::Enemy(TankKind::Power),
                _ => TankVisualKey::Enemy(TankKind::Armor),
            };
            tank_visuals.insert(
                key,
                TankVisualSet {
                    hull: load(&format!("sprites/{base}_hull.png")),
                    turret: Some(load(&format!("sprites/{base}_turret.png"))),
                },
            );
        }

        let mut team_icons = HashMap::new();
        for icon in TeamIcon::ALL {
            team_icons.insert(icon, load(icon.sprite_path()));
        }

        Self {
            brick: load("sprites/brick.png"),
            steel: load("sprites/steel.png"),
            water: load("sprites/water.png"),
            forest: load("sprites/forest.png"),
            ice: load("sprites/ice.png"),
            empty: load("sprites/empty.png"),
            eagle: load("sprites/eagle.png"),
            projectile: load("sprites/projectile.png"),
            explosion: load("sprites/explosion.png"),
            pickup_effect: load("sprites/pickup_effect.png"),
            tank_p1: load("sprites/tank_p1.png"),
            tank_p2: load("sprites/tank_p2.png"),
            tank_p3: load("sprites/tank_p3.png"),
            tank_p4: load("sprites/tank_p4.png"),
            tank_visuals,
            tanks,
            powerups,
            team_icons,
            pixel_font: load("fonts/pixel_font.png"),
        }
    }

    /// Resolve a tank family, falling back to the original static sprite when a
    /// newer generated asset is unavailable.
    pub fn tank_set(&self, key: TankVisualKey) -> TankVisualSet {
        if let Some(set) = self.tank_visuals.get(&key) {
            return set.clone();
        }
        let hull = match key {
            TankVisualKey::Player(index) => match index {
                0 => self.tank_p1.clone(),
                1 => self.tank_p2.clone(),
                2 => self.tank_p3.clone(),
                _ => self.tank_p4.clone(),
            },
            TankVisualKey::Enemy(kind) => self
                .tanks
                .get(&kind)
                .cloned()
                .unwrap_or_else(|| self.tank_p1.clone()),
        };
        TankVisualSet { hull, turret: None }
    }

    pub fn team_icon(&self, icon: TeamIcon) -> Option<&Handle<Image>> {
        self.team_icons.get(&icon)
    }

    fn tile_handle(&self, tile: tanks_core::Tile) -> Option<&Handle<Image>> {
        match tile {
            tanks_core::Tile::Brick => Some(&self.brick),
            tanks_core::Tile::Steel => Some(&self.steel),
            tanks_core::Tile::Water => Some(&self.water),
            tanks_core::Tile::Forest => Some(&self.forest),
            tanks_core::Tile::Ice => Some(&self.ice),
            tanks_core::Tile::Empty | tanks_core::Tile::Base => None,
        }
    }
}

// ---------------------------------------------------------------------------
// Pure animation/sprite selection helpers
// ---------------------------------------------------------------------------

/// Select an animation frame from the fraction of a lifetime that has elapsed.
pub fn animation_frame(elapsed: f32, lifetime: f32, frame_count: usize) -> usize {
    if frame_count == 0 {
        return 0;
    }
    if !lifetime.is_finite() || lifetime <= f32::EPSILON {
        return 0;
    }
    let progress = (elapsed / lifetime).clamp(0.0, 1.0);
    ((progress * frame_count as f32).floor() as usize).min(frame_count - 1)
}

/// Bounds-checked rectangle for one cell of a horizontal sprite strip.
pub fn strip_frame_rect(frame: usize, frame_size: f32, frame_count: usize) -> Rect {
    let frame = if frame_count == 0 {
        0
    } else {
        frame % frame_count
    };
    let x = frame as f32 * frame_size;
    Rect::new(x, 0.0, x + frame_size, frame_size)
}

/// Pick the tread frame; stationary tanks stay on frame zero.
pub fn track_frame_index(moving: bool, elapsed: f32) -> usize {
    if !moving {
        return 0;
    }
    ((elapsed.max(0.0) * 10.0) as usize) % TRACK_FRAME_COUNT
}

/// Rectangle of a glyph in the bundled bitmap-font atlas.
pub fn pixel_glyph_rect(character: char) -> Option<Rect> {
    let character = character.to_ascii_uppercase();
    let index = PIXEL_FONT_GLYPHS
        .chars()
        .position(|candidate| candidate == character)?;
    let column = index % PIXEL_FONT_COLUMNS;
    let row = index / PIXEL_FONT_COLUMNS;
    let x = column as f32 * PIXEL_FONT_CELL;
    let y = row as f32 * PIXEL_FONT_CELL;
    Some(Rect::new(x, y, x + PIXEL_FONT_CELL, y + PIXEL_FONT_CELL))
}

fn asset_failed(asset_server: &AssetServer, handle: &Handle<Image>) -> bool {
    asset_server
        .get_load_state(handle.id())
        .is_some_and(|state| state.is_failed())
}

// ---------------------------------------------------------------------------
// Components and systems
// ---------------------------------------------------------------------------

#[derive(Component)]
pub struct CameraMarker;

#[derive(Component)]
pub struct FloorVisual;

#[derive(Component, Clone, Copy)]
pub struct TileVisual {
    x: i32,
    y: i32,
    tile: tanks_core::Tile,
}

#[derive(Component)]
struct BaseVisual;

#[derive(Component)]
struct TankVisual {
    frame: usize,
}

/// A child visual that keeps a fixed world-space size and upright orientation
/// even though its tank parent rotates.
#[derive(Component)]
struct TankDecoration {
    offset: Vec2,
    z: f32,
}

#[derive(Component)]
struct TankTurretVisual;

#[derive(Component)]
pub struct ProjectileVisual;

#[derive(Component)]
pub struct EffectVisual {
    timer: f32,
    total: f32,
    color: Color,
    animation: Option<EffectAnimation>,
}

#[derive(Debug, Clone, Copy)]
struct EffectAnimation {
    frame_count: usize,
    frame_width: f32,
}

#[derive(Resource, Default)]
pub struct LastTileRevision {
    revision: u64,
    map_id: String,
    floor: Option<Entity>,
    base: Option<Entity>,
}

pub struct GameRenderPlugin;

impl Plugin for GameRenderPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LastTileRevision>()
            .init_resource::<Theme>()
            .add_systems(Startup, setup_camera)
            .add_systems(OnEnter(AppState::MainMenu), cleanup_arena_visuals)
            .add_systems(
                Update,
                (
                    sync_tile_visuals,
                    attach_tank_visuals,
                    sync_tank_visuals,
                    sync_tank_decorations,
                    attach_projectile_visuals,
                    sync_projectile_visuals,
                    attach_powerup_visuals,
                    sync_powerup_visuals,
                    spawn_effects,
                    tick_effects,
                )
                    .chain()
                    .run_if(in_match_or_results),
            )
            .add_systems(Update, hide_arena_outside_match);
    }
}

fn in_match_or_results(state: Res<State<AppState>>) -> bool {
    state.get().is_match_like()
}

fn setup_camera(mut commands: Commands) {
    commands.spawn((
        Camera2d,
        Msaa::Off,
        CameraMarker,
        Transform::from_xyz(ARENA_CENTER, ARENA_CENTER, 1000.0),
    ));
}

fn world_pos(core: Vec2) -> Vec2 {
    let center = Vec2::splat(ARENA_CENTER);
    center + (core - center) * RENDER_SCALE
}

fn spawn_floor(commands: &mut Commands, assets: &SpriteAssets) -> Entity {
    commands
        .spawn((
            FloorVisual,
            Sprite {
                image: assets.empty.clone(),
                custom_size: Some(Vec2::splat(ARENA_PX * RENDER_SCALE + 4.0)),
                ..default()
            },
            Transform::from_xyz(ARENA_CENTER, ARENA_CENTER, -10.0),
        ))
        .id()
}

fn cleanup_arena_visuals(
    mut commands: Commands,
    mut last: ResMut<LastTileRevision>,
    tiles: Query<Entity, With<TileVisual>>,
    floors: Query<Entity, With<FloorVisual>>,
    bases: Query<Entity, With<BaseVisual>>,
    effects: Query<Entity, With<EffectVisual>>,
) {
    for entity in &tiles {
        commands.entity(entity).despawn();
    }
    for entity in &floors {
        commands.entity(entity).despawn();
    }
    for entity in &bases {
        commands.entity(entity).despawn();
    }
    for entity in &effects {
        commands.entity(entity).despawn();
    }
    *last = LastTileRevision::default();
}

fn hide_arena_outside_match(
    mut commands: Commands,
    mut last: ResMut<LastTileRevision>,
    state: Res<State<AppState>>,
    tiles: Query<Entity, With<TileVisual>>,
    floors: Query<Entity, With<FloorVisual>>,
    bases: Query<Entity, With<BaseVisual>>,
) {
    if state.get().is_match_like() {
        return;
    }
    for entity in &tiles {
        commands.entity(entity).despawn();
    }
    for entity in &floors {
        commands.entity(entity).despawn();
    }
    for entity in &bases {
        commands.entity(entity).despawn();
    }
    *last = LastTileRevision::default();
}

fn tile_transform(x: i32, y: i32, tile: tanks_core::Tile) -> Transform {
    let pos = world_pos(Vec2::new(
        x as f32 * TILE_SIZE + TILE_SIZE * 0.5,
        y as f32 * TILE_SIZE + TILE_SIZE * 0.5,
    ));
    let z = if tile == tanks_core::Tile::Forest {
        3.0
    } else {
        0.0
    };
    Transform::from_translation(pos.extend(z)).with_scale(Vec3::splat(RENDER_SCALE))
}

fn base_transform(anchor: tanks_core::GridPos) -> Transform {
    let pos = world_pos(Vec2::new(
        (anchor.x as f32 + 1.0) * TILE_SIZE,
        (anchor.y as f32 + 1.0) * TILE_SIZE,
    ));
    Transform::from_translation(pos.extend(0.5)).with_scale(Vec3::splat(RENDER_SCALE))
}

/// Rebuilds the arena when the map changes, then applies only changed cells
/// when a projectile destroys a brick or Shovel fortifies/restores the base.
/// A full arena rebuild on every brick hit caused visible frame-time spikes
/// and leaked one floor sprite per hit.
#[allow(clippy::too_many_arguments)]
fn sync_tile_visuals(
    mut commands: Commands,
    grid: Option<Res<ArenaGrid>>,
    assets: Res<SpriteAssets>,
    mut last: ResMut<LastTileRevision>,
    existing: Query<(Entity, &TileVisual)>,
    base_visuals: Query<Entity, With<BaseVisual>>,
) {
    let Some(grid) = grid else {
        return;
    };
    let map_changed = grid.map_id != last.map_id;
    let floor_missing = last.floor.is_none();
    if !map_changed && !floor_missing && grid.revision == last.revision {
        return;
    }

    if map_changed || floor_missing {
        for (entity, _) in &existing {
            commands.entity(entity).despawn();
        }
        for entity in &base_visuals {
            commands.entity(entity).despawn();
        }
        if let Some(floor) = last.floor.take() {
            commands.entity(floor).despawn();
        }
        last.floor = Some(spawn_floor(&mut commands, &assets));
        last.base = None;
        last.map_id.clone_from(&grid.map_id);
        for y in 0..26 {
            for x in 0..26 {
                let Some(tile) = grid.tile(x, y) else {
                    continue;
                };
                let Some(handle) = assets.tile_handle(tile) else {
                    continue;
                };
                commands.spawn((
                    TileVisual { x, y, tile },
                    Sprite::from_image(handle.clone()),
                    tile_transform(x, y, tile),
                ));
            }
        }
    } else if grid.revision != last.revision {
        let mut current: HashMap<(i32, i32), (Entity, tanks_core::Tile)> = existing
            .iter()
            .map(|(entity, visual)| ((visual.x, visual.y), (entity, visual.tile)))
            .collect();
        for y in 0..26 {
            for x in 0..26 {
                let Some(tile) = grid.tile(x, y) else {
                    continue;
                };
                let Some(handle) = assets.tile_handle(tile) else {
                    if let Some((entity, _)) = current.remove(&(x, y)) {
                        commands.entity(entity).despawn();
                    }
                    continue;
                };
                match current.remove(&(x, y)) {
                    Some((_entity, old_tile)) if old_tile == tile => {}
                    Some((entity, _)) => {
                        commands.entity(entity).insert((
                            Sprite::from_image(handle.clone()),
                            TileVisual { x, y, tile },
                        ));
                    }
                    None => {
                        commands.spawn((
                            TileVisual { x, y, tile },
                            Sprite::from_image(handle.clone()),
                            tile_transform(x, y, tile),
                        ));
                    }
                }
            }
        }
        for (_, (entity, _)) in current {
            commands.entity(entity).despawn();
        }
    }

    let expected_base = (!grid.base_destroyed).then_some(grid.base_anchor).flatten();
    let base_exists = last
        .base
        .is_some_and(|base| base_visuals.iter().any(|entity| entity == base));
    match (expected_base, base_exists) {
        (Some(anchor), true) => {
            if map_changed && let Some(base) = last.base {
                commands.entity(base).insert((
                    Sprite::from_image(assets.eagle.clone()),
                    base_transform(anchor),
                ));
            }
        }
        (Some(anchor), false) => {
            last.base = Some(
                commands
                    .spawn((
                        BaseVisual,
                        Sprite::from_image(assets.eagle.clone()),
                        base_transform(anchor),
                    ))
                    .id(),
            );
        }
        (None, true) => {
            if let Some(base) = last.base.take() {
                commands.entity(base).despawn();
            }
        }
        (None, false) => {
            last.base = None;
        }
    }

    last.revision = grid.revision;
}

fn attach_tank_visuals(
    mut commands: Commands,
    assets: Res<SpriteAssets>,
    theme: Res<Theme>,
    asset_server: Res<AssetServer>,
    state: Option<Res<tanks_core::MatchState>>,
    tanks: Query<(Entity, &Tank, &Owner), Without<Sprite>>,
) {
    let mode = state
        .as_ref()
        .map_or(GameMode::Campaign, |state| state.mode);
    for (entity, tank, owner) in &tanks {
        let key = tank_visual_key(tank, owner, mode);
        let set = assets.tank_set(key);
        let identity = theme.team_identity(owner, mode);
        let hull_failed = asset_failed(&asset_server, &set.hull);
        let sprite = if hull_failed {
            Sprite::from_color(identity.color, Vec2::splat(SPRITE_FRAME_SIZE))
        } else {
            Sprite {
                image: set.hull.clone(),
                rect: Some(strip_frame_rect(0, SPRITE_FRAME_SIZE, TRACK_FRAME_COUNT)),
                custom_size: Some(Vec2::splat(SPRITE_FRAME_SIZE)),
                ..default()
            }
        };
        commands.entity(entity).insert((
            sprite,
            Transform::from_xyz(0.0, 0.0, 2.0).with_scale(Vec3::splat(RENDER_SCALE)),
            TankVisual { frame: 0 },
        ));

        if !hull_failed
            && let Some(turret) = set.turret
            && !asset_failed(&asset_server, &turret)
        {
            // The turret is a child of the hull so it inherits the tank's
            // facing rotation while the tread strip animates underneath.
            commands.entity(entity).with_children(|parent| {
                parent.spawn((
                    TankTurretVisual,
                    Sprite {
                        image: turret,
                        custom_size: Some(Vec2::splat(SPRITE_FRAME_SIZE)),
                        ..default()
                    },
                    Transform::from_xyz(0.0, 0.0, 0.1),
                ));
            });
        }

        if tank.kind == TankKind::Player {
            let label = identity.player_label;
            let label_width = label.chars().count() as f32 * PIXEL_FONT_CELL;
            let font_failed = asset_failed(&asset_server, &assets.pixel_font);
            commands.entity(entity).with_children(|parent| {
                let mut label_root = parent.spawn((
                    TankDecoration {
                        offset: Vec2::new(0.0, 30.0 / RENDER_SCALE),
                        z: 0.6,
                    },
                    Transform::from_xyz(0.0, 30.0 / RENDER_SCALE, 0.6),
                    Visibility::default(),
                ));
                if font_failed {
                    label_root.insert((
                        Text2d::new(label),
                        TextFont {
                            font_size: FontSize::Px(8.0),
                            ..default()
                        },
                        TextColor(identity.color),
                        Text2dShadow {
                            offset: Vec2::new(1.0, -1.0),
                            color: theme.palette.text_shadow,
                        },
                    ));
                } else {
                    label_root.with_children(|text| {
                        for (index, character) in label.chars().enumerate() {
                            let Some(rect) = pixel_glyph_rect(character) else {
                                continue;
                            };
                            text.spawn((
                                Sprite {
                                    image: assets.pixel_font.clone(),
                                    rect: Some(rect),
                                    color: identity.color,
                                    custom_size: Some(Vec2::splat(PIXEL_FONT_CELL)),
                                    ..default()
                                },
                                Transform::from_xyz(
                                    index as f32 * PIXEL_FONT_CELL - label_width * 0.5
                                        + PIXEL_FONT_CELL * 0.5,
                                    0.0,
                                    0.0,
                                ),
                            ));
                        }
                    });
                }

                if let Some(icon) = assets.team_icon(identity.icon)
                    && !asset_failed(&asset_server, icon)
                {
                    parent.spawn((
                        TankDecoration {
                            offset: Vec2::new(0.0, 44.0 / RENDER_SCALE),
                            z: 0.6,
                        },
                        Sprite {
                            image: icon.clone(),
                            custom_size: Some(Vec2::splat(12.0)),
                            ..default()
                        },
                        Transform::from_xyz(0.0, 44.0 / RENDER_SCALE, 0.6),
                    ));
                }
            });
        }
    }
}

fn sync_tank_visuals(
    time: Res<Time>,
    theme: Res<Theme>,
    mut tanks: Query<(
        &Tank,
        &WorldPos,
        &mut Transform,
        &mut Sprite,
        &mut Visibility,
        &mut TankVisual,
    )>,
) {
    let phase = time.elapsed_secs() * 6.0;
    for (tank, pos, mut transform, mut sprite, mut visibility, mut visual) in &mut tanks {
        if !tank.alive {
            *visibility = Visibility::Hidden;
            continue;
        }
        *visibility = Visibility::Visible;
        let p = world_pos(pos.0);
        transform.translation = p.extend(2.0);
        transform.scale = Vec3::splat(RENDER_SCALE);
        transform.rotation = Quat::from_rotation_z(match tank.facing {
            Direction::Up => 0.0,
            Direction::Left => std::f32::consts::FRAC_PI_2,
            Direction::Down => std::f32::consts::PI,
            Direction::Right => -std::f32::consts::FRAC_PI_2,
        });

        let moving = tank.velocity.length_squared() > 1.0;
        let frame = track_frame_index(moving, time.elapsed_secs());
        visual.frame = frame;
        if let Some(rect) = sprite.rect.as_mut() {
            let next = strip_frame_rect(frame, SPRITE_FRAME_SIZE, TRACK_FRAME_COUNT);
            *rect = next;
        }

        let mut color = if tank.hp < tank.max_hp {
            theme.palette.damage_tint
        } else {
            Color::WHITE
        };
        if tank.carrier {
            let alpha = 0.55 + 0.45 * (phase.sin() * 0.5 + 0.5);
            color = color.with_alpha(alpha);
        }
        if tank.spawn_protection > 0.0 {
            // Spawn protection flashes; collected shields are a steady tint.
            let blink = 0.35 + 0.65 * (phase.sin() * 0.5 + 0.5);
            color = theme.palette.shield_tint.with_alpha(blink);
        } else if tank.shield > 0.0 {
            color = theme.palette.shield_tint.with_alpha(color.alpha());
        }
        sprite.color = color;
    }
}

fn sync_tank_decorations(
    mut decorations: Query<(&ChildOf, &TankDecoration, &mut Transform)>,
    tanks: Query<&Transform, (With<TankVisual>, Without<TankDecoration>)>,
) {
    for (parent, decoration, mut transform) in &mut decorations {
        let Ok(parent_transform) = tanks.get(parent.0) else {
            continue;
        };
        transform.translation = decoration.offset.extend(decoration.z);
        transform.rotation = parent_transform.rotation.inverse();
        transform.scale = Vec3::ONE;
    }
}

fn attach_projectile_visuals(
    mut commands: Commands,
    assets: Res<SpriteAssets>,
    projectiles: Query<Entity, (With<Projectile>, Without<Sprite>)>,
) {
    // This includes client-predicted cosmetic shots. `Without<Sprite>` keeps
    // the attachment idempotent, so each predicted/authoritative entity gets
    // exactly one visual; the network layer removes the predicted entity when
    // the authoritative shot arrives.
    for entity in &projectiles {
        commands.entity(entity).insert((
            ProjectileVisual,
            Sprite::from_image(assets.projectile.clone()),
            Transform::from_xyz(0.0, 0.0, 4.0).with_scale(Vec3::splat(RENDER_SCALE)),
        ));
    }
}

fn sync_projectile_visuals(mut projectiles: Query<(&Projectile, &WorldPos, &mut Transform)>) {
    for (projectile, pos, mut transform) in &mut projectiles {
        let p = world_pos(pos.0);
        transform.translation = p.extend(4.0);
        transform.rotation = Quat::from_rotation_z(match projectile.direction {
            Direction::Up => 0.0,
            Direction::Left => std::f32::consts::FRAC_PI_2,
            Direction::Down => std::f32::consts::PI,
            Direction::Right => -std::f32::consts::FRAC_PI_2,
        });
    }
}

fn attach_powerup_visuals(
    mut commands: Commands,
    assets: Res<SpriteAssets>,
    drops: Query<(Entity, &PowerUpDrop), Without<Sprite>>,
) {
    for (entity, drop) in &drops {
        let handle = assets
            .powerups
            .get(&drop.kind)
            .cloned()
            .unwrap_or_else(|| assets.explosion.clone());
        commands.entity(entity).insert((
            Sprite::from_image(handle),
            Transform::from_xyz(0.0, 0.0, 2.5).with_scale(Vec3::splat(RENDER_SCALE)),
        ));
    }
}

fn sync_powerup_visuals(
    time: Res<Time>,
    mut drops: Query<(&PowerUpDrop, &WorldPos, &mut Transform, &mut Sprite)>,
) {
    let phase = time.elapsed_secs() * 4.0;
    for (drop, pos, mut transform, mut sprite) in &mut drops {
        let p = world_pos(pos.0);
        let pulse = 1.0 + 0.08 * (phase + p.x * 0.05).sin();
        transform.translation = p.extend(2.5);
        transform.scale = Vec3::splat(RENDER_SCALE * pulse);
        if drop.expires_in.is_some_and(|t| t < 3.0) {
            sprite.color = Color::srgb(1.0, 0.8, 0.5);
        }
    }
}

struct AnimatedEffectSpec {
    image: Handle<Image>,
    size: f32,
    lifetime: f32,
    frame_count: usize,
    fallback: Color,
}

fn spawn_effects(
    mut commands: Commands,
    assets: Res<SpriteAssets>,
    theme: Res<Theme>,
    asset_server: Res<AssetServer>,
    mut visuals: MessageReader<VisualEffect>,
    mut destroyed: MessageReader<TankDestroyed>,
    mut bases: MessageReader<BaseDestroyed>,
) {
    for event in visuals.read() {
        match event.kind {
            EffectKind::MuzzleFlash => spawn_effect(
                &mut commands,
                event.position,
                10.0,
                theme.palette.effect_muzzle,
                0.08,
            ),
            EffectKind::HitSpark => spawn_effect(
                &mut commands,
                event.position,
                12.0,
                theme.palette.effect_hit,
                0.15,
            ),
            EffectKind::Explosion => spawn_animated_effect(
                &mut commands,
                &asset_server,
                event.position,
                AnimatedEffectSpec {
                    image: assets.explosion.clone(),
                    size: 52.0,
                    lifetime: 0.45,
                    frame_count: 3,
                    fallback: theme.palette.effect_explosion,
                },
            ),
            EffectKind::Pickup => spawn_animated_effect(
                &mut commands,
                &asset_server,
                event.position,
                AnimatedEffectSpec {
                    image: assets.pickup_effect.clone(),
                    size: 32.0,
                    lifetime: 0.4,
                    frame_count: PICKUP_FRAME_COUNT,
                    fallback: theme.palette.effect_pickup,
                },
            ),
            EffectKind::Spawn => spawn_effect(
                &mut commands,
                event.position,
                44.0,
                theme.palette.effect_spawn,
                0.3,
            ),
        }
    }
    for event in destroyed.read() {
        spawn_animated_effect(
            &mut commands,
            &asset_server,
            event.position,
            AnimatedEffectSpec {
                image: assets.explosion.clone(),
                size: 64.0,
                lifetime: 0.55,
                frame_count: 3,
                fallback: theme.palette.effect_explosion,
            },
        );
    }
    for _ in bases.read() {
        for offset in 0..4 {
            spawn_animated_effect(
                &mut commands,
                &asset_server,
                Vec2::new(ARENA_CENTER + offset as f32 * 16.0, ARENA_CENTER - 64.0),
                AnimatedEffectSpec {
                    image: assets.explosion.clone(),
                    size: 70.0,
                    lifetime: 0.8,
                    frame_count: 3,
                    fallback: theme.palette.effect_base,
                },
            );
        }
    }
}

fn spawn_effect(commands: &mut Commands, pos: Vec2, size: f32, color: Color, lifetime: f32) {
    let p = world_pos(pos);
    commands.spawn((
        EffectVisual {
            timer: lifetime,
            total: lifetime,
            color,
            animation: None,
        },
        Sprite::from_color(color, Vec2::splat(size)),
        Transform::from_translation(p.extend(5.0)),
    ));
}

fn spawn_animated_effect(
    commands: &mut Commands,
    asset_server: &AssetServer,
    pos: Vec2,
    spec: AnimatedEffectSpec,
) {
    if asset_failed(asset_server, &spec.image) {
        spawn_effect(commands, pos, spec.size, spec.fallback, spec.lifetime);
        return;
    }
    let p = world_pos(pos);
    commands.spawn((
        EffectVisual {
            timer: spec.lifetime,
            total: spec.lifetime,
            color: Color::WHITE,
            animation: Some(EffectAnimation {
                frame_count: spec.frame_count,
                frame_width: SPRITE_FRAME_SIZE,
            }),
        },
        Sprite {
            image: spec.image,
            rect: Some(strip_frame_rect(0, SPRITE_FRAME_SIZE, spec.frame_count)),
            custom_size: Some(Vec2::splat(spec.size)),
            ..default()
        },
        Transform::from_translation(p.extend(5.0)),
    ));
}

fn tick_effects(
    mut commands: Commands,
    time: Res<Time>,
    mut effects: Query<(Entity, &mut EffectVisual, &mut Sprite, &mut Transform)>,
) {
    for (entity, mut effect, mut sprite, mut transform) in &mut effects {
        effect.timer -= time.delta_secs();
        if effect.timer <= 0.0 {
            commands.entity(entity).despawn();
            continue;
        }
        let elapsed = effect.total - effect.timer;
        if let Some(animation) = effect.animation
            && let Some(rect) = sprite.rect.as_mut()
        {
            let frame = animation_frame(elapsed, effect.total, animation.frame_count);
            let next = strip_frame_rect(frame, animation.frame_width, animation.frame_count);
            *rect = next;
        }
        let t = (effect.timer / effect.total).clamp(0.0, 1.0);
        sprite.color = effect.color.with_alpha(t);
        transform.scale = Vec3::splat(0.5 + (1.0 - t) * 0.8);
    }
}

pub fn camera_world_pos() -> Vec3 {
    Vec3::new(ARENA_CENTER, ARENA_CENTER, 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn owner(id: u32, team: u8) -> Owner {
        Owner {
            player_id: id,
            team: Team(team),
            name: format!("P{id}"),
        }
    }

    fn player_tank() -> Tank {
        Tank::new(TankKind::Player)
    }

    fn test_image_handle() -> Handle<Image> {
        Handle::Uuid(bevy::asset::uuid::Uuid::nil(), std::marker::PhantomData)
    }

    fn test_sprite_assets() -> SpriteAssets {
        SpriteAssets {
            brick: test_image_handle(),
            steel: test_image_handle(),
            water: test_image_handle(),
            forest: test_image_handle(),
            ice: test_image_handle(),
            empty: test_image_handle(),
            eagle: test_image_handle(),
            projectile: test_image_handle(),
            explosion: test_image_handle(),
            pickup_effect: test_image_handle(),
            tank_p1: test_image_handle(),
            tank_p2: test_image_handle(),
            tank_p3: test_image_handle(),
            tank_p4: test_image_handle(),
            tank_visuals: HashMap::new(),
            tanks: HashMap::new(),
            powerups: HashMap::new(),
            team_icons: HashMap::new(),
            pixel_font: test_image_handle(),
        }
    }

    fn visual_count(world: &mut World, floor: bool) -> usize {
        if floor {
            let mut query = world.query_filtered::<Entity, With<FloorVisual>>();
            query.iter(world).count()
        } else {
            let mut query = world.query_filtered::<Entity, With<TileVisual>>();
            query.iter(world).count()
        }
    }

    #[test]
    fn tile_visuals_patch_changed_cells_without_leaking_floor() {
        use bevy::ecs::system::RunSystemOnce;

        let assets = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let catalog = tanks_core::load_catalog(&assets).expect("shipped content");
        let mut world = World::new();
        world.insert_resource(catalog.stages[0].grid.clone());
        world.insert_resource(test_sprite_assets());
        world.init_resource::<LastTileRevision>();

        world
            .run_system_once(sync_tile_visuals)
            .expect("initial tile sync");
        let tiles_before = visual_count(&mut world, false);
        assert!(tiles_before > 0);
        assert_eq!(visual_count(&mut world, true), 1);

        let (x, y) = {
            let grid = world.resource::<ArenaGrid>();
            (0..26)
                .flat_map(|y| (0..26).map(move |x| (x, y)))
                .find(|(x, y)| grid.tile(*x, *y) == Some(tanks_core::Tile::Brick))
                .expect("a shipped stage must contain brick")
        };
        world
            .resource_mut::<ArenaGrid>()
            .set_tile(x, y, tanks_core::Tile::Empty);
        world
            .run_system_once(sync_tile_visuals)
            .expect("incremental tile sync");

        assert_eq!(visual_count(&mut world, true), 1);
        assert_eq!(visual_count(&mut world, false), tiles_before - 1);
    }

    #[test]
    fn four_ffa_players_get_four_distinct_variants() {
        let owners: Vec<Owner> = (1..=4).map(|id| owner(id, id as u8 + 1)).collect();
        let variants: Vec<u8> = owners
            .iter()
            .map(|owner| player_variant_index(GameMode::PvpFfa, owner))
            .collect();
        assert_eq!(variants, vec![0, 1, 2, 3]);
        let keys: HashSet<TankVisualKey> = owners
            .iter()
            .map(|owner| tank_visual_key(&player_tank(), owner, GameMode::PvpFfa))
            .collect();
        assert_eq!(keys.len(), 4);
    }

    #[test]
    fn campaign_local_players_are_distinct_despite_sharing_a_team() {
        let p1 = owner(1, Team::DEFENDERS.0);
        let p2 = owner(2, Team::DEFENDERS.0);
        assert_eq!(player_variant_index(GameMode::Campaign, &p1), 0);
        assert_eq!(player_variant_index(GameMode::Campaign, &p2), 1);
        assert_ne!(
            tank_visual_key(&player_tank(), &p1, GameMode::Campaign),
            tank_visual_key(&player_tank(), &p2, GameMode::Campaign)
        );
    }

    #[test]
    fn pvp_teams_share_a_variant_within_the_team() {
        let blue = owner(1, 0);
        let blue_two = owner(2, 0);
        let red = owner(3, 1);
        assert_eq!(
            player_variant_index(GameMode::PvpTeams, &blue),
            player_variant_index(GameMode::PvpTeams, &blue_two)
        );
        assert_ne!(
            player_variant_index(GameMode::PvpTeams, &blue),
            player_variant_index(GameMode::PvpTeams, &red)
        );
    }

    #[test]
    fn enemy_kinds_select_distinct_visual_keys() {
        let owner = owner(1000, Team::ENEMIES.0);
        let keys: HashSet<TankVisualKey> = [
            TankKind::Basic,
            TankKind::Fast,
            TankKind::Power,
            TankKind::Armor,
        ]
        .into_iter()
        .map(|kind| {
            let tank = Tank::new(kind);
            tank_visual_key(&tank, &owner, GameMode::Campaign)
        })
        .collect();
        assert_eq!(keys.len(), 4);
    }

    #[test]
    fn team_identity_is_not_colour_only() {
        let theme = Theme::default();
        let identities: Vec<TeamIdentity> = (1..=4)
            .map(|id| {
                let owner = owner(id, id as u8 + 1);
                theme.team_identity(&owner, GameMode::PvpFfa)
            })
            .collect();

        let icons: HashSet<TeamIcon> = identities.iter().map(|identity| identity.icon).collect();
        let labels: HashSet<&'static str> = identities
            .iter()
            .map(|identity| identity.player_label)
            .collect();
        let team_labels: HashSet<&'static str> = identities
            .iter()
            .map(|identity| identity.team_label)
            .collect();
        let icon_paths: HashSet<&'static str> = identities
            .iter()
            .map(|identity| identity.icon.sprite_path())
            .collect();

        assert_eq!(icons.len(), 4);
        assert_eq!(labels.len(), 4);
        assert_eq!(team_labels.len(), 4);
        assert_eq!(icon_paths.len(), 4);
    }

    #[test]
    fn campaign_players_have_distinct_icons_and_labels() {
        let theme = Theme::default();
        let p1 = theme.team_identity(&owner(1, 0), GameMode::Campaign);
        let p2 = theme.team_identity(&owner(2, 0), GameMode::Campaign);
        assert_eq!(p1.team_label, p2.team_label);
        assert_ne!(p1.icon, p2.icon);
        assert_ne!(p1.player_label, p2.player_label);
        assert_ne!(p1.color, p2.color);
    }

    #[test]
    fn team_mode_icons_differ_by_team() {
        let theme = Theme::default();
        let blue = theme.team_identity(&owner(1, 0), GameMode::PvpTeams);
        let red = theme.team_identity(&owner(2, 1), GameMode::PvpTeams);
        assert_ne!(blue.icon, red.icon);
        assert_ne!(blue.team_label, red.team_label);
    }

    #[test]
    fn palette_players_are_four_distinct_colours() {
        let palette = Palette::default();
        let unique: HashSet<(u32, u32, u32)> = palette
            .players
            .iter()
            .map(|color| {
                let rgba = color.to_srgba();
                (
                    rgba.red.to_bits(),
                    rgba.green.to_bits(),
                    rgba.blue.to_bits(),
                )
            })
            .collect();
        assert_eq!(unique.len(), 4);
    }

    #[test]
    fn animation_frames_progress_and_stay_in_bounds() {
        assert_eq!(animation_frame(0.0, 0.6, 3), 0);
        assert_eq!(animation_frame(0.1, 0.6, 3), 0);
        assert_eq!(animation_frame(0.25, 0.6, 3), 1);
        assert_eq!(animation_frame(0.45, 0.6, 3), 2);
        assert_eq!(animation_frame(0.6, 0.6, 3), 2);
        assert_eq!(animation_frame(10.0, 0.6, 3), 2);
        assert_eq!(animation_frame(0.2, 0.0, 3), 0);
        assert_eq!(animation_frame(0.2, 0.6, 0), 0);
    }

    #[test]
    fn track_animation_only_advances_while_moving() {
        assert_eq!(track_frame_index(false, 0.0), 0);
        assert_eq!(track_frame_index(false, 2.5), 0);
        assert_eq!(track_frame_index(true, 0.0), 0);
        assert_eq!(track_frame_index(true, 0.15), 1);
        assert_eq!(track_frame_index(true, 0.25), 2);
        assert_eq!(track_frame_index(true, 0.35), 0);
    }

    #[test]
    fn strip_rects_are_bounded_and_offset() {
        let first = strip_frame_rect(0, 32.0, 3);
        let second = strip_frame_rect(1, 32.0, 3);
        let wrapped = strip_frame_rect(3, 32.0, 3);
        assert_eq!(first.min, Vec2::new(0.0, 0.0));
        assert_eq!(first.max, Vec2::new(32.0, 32.0));
        assert_eq!(second.min.x, 32.0);
        assert_eq!(wrapped, first);
        assert_eq!(strip_frame_rect(0, 32.0, 0), first);
    }

    #[test]
    fn pixel_font_has_glyphs_for_team_labels() {
        for label in ["P1", "P2", "P3", "P4", "ENEMY", "TEAM A", "TEAM B"] {
            for character in label.chars() {
                assert!(
                    pixel_glyph_rect(character).is_some(),
                    "missing glyph for {character:?}"
                );
            }
        }
        let p = pixel_glyph_rect('P').expect("P glyph");
        let one = pixel_glyph_rect('1').expect("1 glyph");
        assert_ne!(p, one);
        assert_eq!(pixel_glyph_rect('p'), Some(p));
        assert!(pixel_glyph_rect('@').is_none());
    }

    #[test]
    fn decoration_system_queries_are_disjoint_at_runtime() {
        use bevy::ecs::system::RunSystemOnce;

        let mut world = World::new();
        let tank = world
            .spawn((Transform::default(), TankVisual { frame: 0 }))
            .id();
        let decoration = world
            .spawn((
                ChildOf(tank),
                TankDecoration {
                    offset: Vec2::new(0.0, 8.0),
                    z: 0.5,
                },
                Transform::default(),
            ))
            .id();
        world
            .run_system_once(sync_tank_decorations)
            .expect("decoration system queries must not conflict");

        let transform = world
            .get::<Transform>(decoration)
            .expect("decoration transform");
        assert_eq!(transform.translation, Vec3::new(0.0, 8.0, 0.5));
    }

    #[test]
    fn cosmetic_projectiles_receive_the_normal_projectile_sprite() {
        use bevy::ecs::system::RunSystemOnce;

        fn image_handle() -> Handle<Image> {
            Handle::Uuid(bevy::asset::uuid::Uuid::nil(), std::marker::PhantomData)
        }

        let mut world = World::new();
        world.insert_resource(SpriteAssets {
            brick: image_handle(),
            steel: image_handle(),
            water: image_handle(),
            forest: image_handle(),
            ice: image_handle(),
            empty: image_handle(),
            eagle: image_handle(),
            projectile: image_handle(),
            explosion: image_handle(),
            pickup_effect: image_handle(),
            tank_p1: image_handle(),
            tank_p2: image_handle(),
            tank_p3: image_handle(),
            tank_p4: image_handle(),
            tank_visuals: HashMap::new(),
            tanks: HashMap::new(),
            powerups: HashMap::new(),
            team_icons: HashMap::new(),
            pixel_font: image_handle(),
        });
        let projectile = |cosmetic| Projectile {
            owner_id: 1,
            team: Team(1),
            damage: 1,
            speed: 256.0,
            direction: Direction::Up,
            can_break_steel: false,
            shot_seq: 1,
            cosmetic,
        };
        let predicted = world.spawn((projectile(true), WorldPos::default())).id();
        let authoritative = world.spawn((projectile(false), WorldPos::default())).id();

        world
            .run_system_once(attach_projectile_visuals)
            .expect("projectile attach system");
        world.flush();

        assert!(world.get::<Sprite>(predicted).is_some());
        assert!(world.get::<Sprite>(authoritative).is_some());
    }
}
