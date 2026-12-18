//! Tile arena model, content definitions, reachability, and validation.

use std::collections::{HashSet, VecDeque};

use bevy::math::IVec2;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::components::TankKind;

pub const GRID_W: usize = 26;
pub const GRID_H: usize = 26;
pub const TILE_SIZE: f32 = 16.0;
pub const TANK_SIZE: f32 = 32.0;
pub const ARENA_PX: f32 = GRID_W as f32 * TILE_SIZE;
pub const CONTENT_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tile {
    Empty,
    Brick,
    Steel,
    Water,
    Forest,
    Ice,
    Base,
}

impl Tile {
    pub fn from_char(c: char) -> Option<Self> {
        match c {
            '.' => Some(Tile::Empty),
            'B' => Some(Tile::Brick),
            'S' => Some(Tile::Steel),
            'W' => Some(Tile::Water),
            'F' => Some(Tile::Forest),
            'I' => Some(Tile::Ice),
            'E' => Some(Tile::Base),
            _ => None,
        }
    }

    pub fn glyph(self) -> char {
        match self {
            Tile::Empty => '.',
            Tile::Brick => 'B',
            Tile::Steel => 'S',
            Tile::Water => 'W',
            Tile::Forest => 'F',
            Tile::Ice => 'I',
            Tile::Base => 'E',
        }
    }

    pub fn blocks_tank(self) -> bool {
        matches!(self, Tile::Brick | Tile::Steel | Tile::Water | Tile::Base)
    }

    pub fn blocks_projectile(self) -> bool {
        matches!(self, Tile::Brick | Tile::Steel | Tile::Base)
    }

    /// Tiles that block bot navigation when treated as permanent obstacles.
    pub fn blocks_navigation(self) -> bool {
        matches!(self, Tile::Steel | Tile::Water | Tile::Base)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct GridPos {
    pub x: i32,
    pub y: i32,
}

impl GridPos {
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }

    pub fn macro_cell(self) -> IVec2 {
        IVec2::new(self.x / 2, self.y / 2)
    }

    pub fn center(self) -> Vec2 {
        Vec2::new(
            self.x as f32 * TILE_SIZE + TANK_SIZE * 0.5,
            self.y as f32 * TILE_SIZE + TANK_SIZE * 0.5,
        )
    }

    pub fn rect(self) -> (Vec2, Vec2) {
        let min = Vec2::new(self.x as f32 * TILE_SIZE, self.y as f32 * TILE_SIZE);
        (min, min + Vec2::splat(TANK_SIZE))
    }

    pub fn is_in_bounds(self) -> bool {
        self.x >= 0 && self.y >= 0 && self.x as usize + 2 <= GRID_W && self.y as usize + 2 <= GRID_H
    }

    pub fn manhattan(self, other: GridPos) -> i32 {
        (self.x - other.x).abs() + (self.y - other.y).abs()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StageDef {
    pub version: u32,
    pub id: String,
    pub name: String,
    pub tiles: Vec<String>,
    pub player_spawns: Vec<GridPos>,
    pub enemy_spawns: Vec<GridPos>,
    pub enemy_roster: Vec<TankKind>,
    pub theme: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArenaDef {
    pub version: u32,
    pub id: String,
    pub name: String,
    pub tiles: Vec<String>,
    /// First two spawns belong to team 0, the last two to team 1.
    pub spawns: Vec<GridPos>,
    pub theme: String,
}

#[derive(Debug, Clone)]
pub struct StageBundle {
    pub def: StageDef,
    pub grid: ArenaGrid,
    pub content_hash: String,
}

#[derive(Debug, Clone)]
pub struct ArenaBundle {
    pub def: ArenaDef,
    pub grid: ArenaGrid,
    pub content_hash: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShovelTile {
    pub x: i32,
    pub y: i32,
    pub original: Tile,
}

#[derive(Resource, Debug, Clone, Default)]
pub struct ContentCatalog {
    pub stages: Vec<StageBundle>,
    pub arenas: Vec<ArenaBundle>,
}

impl ContentCatalog {
    pub fn stage(&self, index: usize) -> Option<&StageBundle> {
        self.stages.get(index)
    }

    pub fn arena(&self, index: usize) -> Option<&ArenaBundle> {
        self.arenas.get(index)
    }
}

#[derive(Debug, Error, Clone, PartialEq)]
pub enum ContentError {
    #[error("failed to parse map content: {0}")]
    Parse(String),
    #[error("map '{map}' uses content version {version}; expected {expected}")]
    Version {
        map: String,
        version: u32,
        expected: u32,
    },
    #[error("map '{map}' must have 26 rows, found {rows}")]
    RowCount { map: String, rows: usize },
    #[error("map '{map}' row {row} must have 26 characters, found {len}")]
    RowLength { map: String, row: usize, len: usize },
    #[error("map '{map}' has unknown tile '{symbol}' at ({x},{y})")]
    UnknownTile {
        map: String,
        symbol: char,
        x: i32,
        y: i32,
    },
    #[error("campaign map '{map}' must contain exactly one 2x2 base, found {found} base tiles")]
    BaseCount { map: String, found: usize },
    #[error("campaign map '{map}' base tiles must form a 2x2 block")]
    BaseShape { map: String },
    #[error("PvP map '{map}' must not contain a base")]
    PvpBase { map: String },
    #[error("map '{map}' must define {expected} {kind} spawns, found {found}")]
    SpawnCount {
        map: String,
        kind: &'static str,
        expected: usize,
        found: usize,
    },
    #[error("map '{map}' has spawn {index} at ({x},{y}) outside the arena or on blocking terrain")]
    SpawnBlocked {
        map: String,
        index: usize,
        x: i32,
        y: i32,
    },
    #[error("map '{map}' has overlapping spawn footprints at index {index}")]
    SpawnOverlap { map: String, index: usize },
    #[error(
        "map '{map}' has spawn {index} at an unaligned position ({x},{y}); tank spawns must use even coordinates"
    )]
    SpawnAlignment {
        map: String,
        index: usize,
        x: i32,
        y: i32,
    },
    #[error("campaign map '{map}' has an invalid enemy roster of {len} entries")]
    Roster { map: String, len: usize },
    #[error("campaign map '{map}' enemy roster contains a non-enemy tank type")]
    RosterKind { map: String },
    #[error("map '{map}' is unreachable from spawn {spawn} to its required target")]
    Unreachable { map: String, spawn: usize },
    #[error("PvP map '{map}' is not symmetric under a 180-degree rotation")]
    Asymmetry { map: String },
    #[error("PvP map '{map}' must group team 0 spawns together and team 1 spawns together")]
    TeamSpawns { map: String },
    #[error("content catalog is missing {kind} index {index}")]
    MissingContent { kind: &'static str, index: usize },
    #[error("failed to read content at {path}: {message}")]
    Io { path: String, message: String },
}

/// Parses coordinates into a tile grid and checks dimensions/symbols.
fn parse_tiles(map: &str, rows: &[String]) -> Result<Vec<Tile>, ContentError> {
    if rows.len() != GRID_H {
        return Err(ContentError::RowCount {
            map: map.to_string(),
            rows: rows.len(),
        });
    }
    let mut tiles = Vec::with_capacity(GRID_W * GRID_H);
    for (y, row) in rows.iter().enumerate() {
        let chars: Vec<char> = row.chars().collect();
        if chars.len() != GRID_W {
            return Err(ContentError::RowLength {
                map: map.to_string(),
                row: y,
                len: chars.len(),
            });
        }
        for (x, ch) in chars.into_iter().enumerate() {
            let tile = Tile::from_char(ch).ok_or_else(|| ContentError::UnknownTile {
                map: map.to_string(),
                symbol: ch,
                x: x as i32,
                y: y as i32,
            })?;
            tiles.push(tile);
        }
    }
    Ok(tiles)
}

fn base_anchor(map: &str, tiles: &[Tile]) -> Result<GridPos, ContentError> {
    let positions: Vec<(i32, i32)> = tiles
        .iter()
        .enumerate()
        .filter(|(_, t)| **t == Tile::Base)
        .map(|(i, _)| ((i % GRID_W) as i32, (i / GRID_W) as i32))
        .collect();
    if positions.len() != 4 {
        return Err(ContentError::BaseCount {
            map: map.to_string(),
            found: positions.len(),
        });
    }
    let min_x = positions.iter().map(|p| p.0).min().unwrap();
    let min_y = positions.iter().map(|p| p.1).min().unwrap();
    let expected: HashSet<(i32, i32)> = HashSet::from([
        (min_x, min_y),
        (min_x + 1, min_y),
        (min_x, min_y + 1),
        (min_x + 1, min_y + 1),
    ]);
    if positions.iter().copied().collect::<HashSet<_>>() != expected {
        return Err(ContentError::BaseShape {
            map: map.to_string(),
        });
    }
    Ok(GridPos::new(min_x, min_y))
}

fn validate_spawns(
    map: &str,
    tiles: &[Tile],
    spawns: &[GridPos],
    expected: usize,
    kind: &'static str,
) -> Result<(), ContentError> {
    if spawns.len() != expected {
        return Err(ContentError::SpawnCount {
            map: map.to_string(),
            kind,
            expected,
            found: spawns.len(),
        });
    }
    let mut rects: Vec<(Vec2, Vec2)> = Vec::new();
    for (index, spawn) in spawns.iter().copied().enumerate() {
        if spawn.x % 2 != 0 || spawn.y % 2 != 0 {
            return Err(ContentError::SpawnAlignment {
                map: map.to_string(),
                index,
                x: spawn.x,
                y: spawn.y,
            });
        }
        if !spawn.is_in_bounds() {
            return Err(ContentError::SpawnBlocked {
                map: map.to_string(),
                index,
                x: spawn.x,
                y: spawn.y,
            });
        }
        let mut blocked = false;
        for dy in 0..2 {
            for dx in 0..2 {
                let tx = spawn.x + dx;
                let ty = spawn.y + dy;
                if tiles[ty as usize * GRID_W + tx as usize].blocks_tank() {
                    blocked = true;
                }
            }
        }
        if blocked {
            return Err(ContentError::SpawnBlocked {
                map: map.to_string(),
                index,
                x: spawn.x,
                y: spawn.y,
            });
        }
        let (min, max) = spawn.rect();
        for (other_index, (other_min, other_max)) in rects.iter().enumerate() {
            if min.x < other_max.x
                && max.x > other_min.x
                && min.y < other_max.y
                && max.y > other_min.y
            {
                return Err(ContentError::SpawnOverlap {
                    map: map.to_string(),
                    index: other_index.max(index),
                });
            }
        }
        rects.push((min, max));
    }
    Ok(())
}

fn macro_cell_walkable(tiles: &[Tile], cell: IVec2) -> bool {
    if cell.x < 0 || cell.y < 0 || cell.x >= (GRID_W / 2) as i32 || cell.y >= (GRID_H / 2) as i32 {
        return false;
    }
    for dy in 0..2 {
        for dx in 0..2 {
            let x = cell.x * 2 + dx;
            let y = cell.y * 2 + dy;
            if tiles[y as usize * GRID_W + x as usize].blocks_navigation() {
                return false;
            }
        }
    }
    true
}

fn reachable_to(tiles: &[Tile], start: GridPos, target: IVec2) -> bool {
    let start = start.macro_cell();
    if !macro_cell_walkable(tiles, start) {
        return false;
    }
    if start == target {
        return true;
    }
    let mut seen = HashSet::from([start]);
    let mut queue = VecDeque::from([start]);
    while let Some(cell) = queue.pop_front() {
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let next = cell + IVec2::new(dx, dy);
            if seen.contains(&next) || !macro_cell_walkable(tiles, next) {
                continue;
            }
            if next == target {
                return true;
            }
            seen.insert(next);
            queue.push_back(next);
        }
    }
    false
}

/// PvP arenas are rotated 180 degrees at runtime, so the authored terrain must
/// already be symmetric under that rotation.
fn is_rotationally_symmetric(tiles: &[Tile]) -> bool {
    for y in 0..GRID_H {
        for x in 0..GRID_W {
            let opposite = (GRID_H - 1 - y) * GRID_W + (GRID_W - 1 - x);
            if tiles[y * GRID_W + x] != tiles[opposite] {
                return false;
            }
        }
    }
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Half {
    Top,
    Bottom,
    Left,
    Right,
}

impl Half {
    fn opposite(self) -> Half {
        match self {
            Half::Top => Half::Bottom,
            Half::Bottom => Half::Top,
            Half::Left => Half::Right,
            Half::Right => Half::Left,
        }
    }
}

fn spawn_halves(spawn: GridPos) -> Vec<Half> {
    let center = spawn.center();
    let mid = ARENA_PX * 0.5;
    let mut halves = Vec::new();
    if center.y < mid {
        halves.push(Half::Top);
    } else if center.y > mid {
        halves.push(Half::Bottom);
    }
    if center.x < mid {
        halves.push(Half::Left);
    } else if center.x > mid {
        halves.push(Half::Right);
    }
    halves
}

fn common_halves(a: GridPos, b: GridPos) -> Vec<Half> {
    let halves = spawn_halves(b);
    spawn_halves(a)
        .into_iter()
        .filter(|half| halves.contains(half))
        .collect()
}

/// Verifies that the first two spawns form a team group and the last two form
/// the opposing group. Each group must share a half of the arena and the two
/// groups must occupy opposite halves.
fn team_spawns_are_grouped(spawns: &[GridPos]) -> bool {
    let group_a = common_halves(spawns[0], spawns[1]);
    let group_b = common_halves(spawns[2], spawns[3]);
    if group_a.is_empty() || group_b.is_empty() {
        return false;
    }
    group_a
        .iter()
        .any(|half| group_b.contains(&half.opposite()))
}

fn base_adjacent_cells(anchor: GridPos) -> HashSet<IVec2> {
    let base = anchor.macro_cell();
    [
        IVec2::new(1, 0),
        IVec2::new(-1, 0),
        IVec2::new(0, 1),
        IVec2::new(0, -1),
    ]
    .into_iter()
    .map(|offset| base + offset)
    .collect()
}

fn flip_tiles(tiles: &[Tile]) -> Vec<Tile> {
    let mut flipped = vec![Tile::Empty; GRID_W * GRID_H];
    for y in 0..GRID_H {
        for x in 0..GRID_W {
            flipped[(GRID_H - 1 - y) * GRID_W + x] = tiles[y * GRID_W + x];
        }
    }
    flipped
}

fn flip_spawn(spawn: GridPos) -> GridPos {
    GridPos::new(spawn.x, GRID_H as i32 - (spawn.y + 2))
}

pub fn parse_stage_def(bytes: &[u8]) -> Result<StageDef, ContentError> {
    ron::de::from_bytes(bytes).map_err(|e| ContentError::Parse(e.to_string()))
}

pub fn parse_arena_def(bytes: &[u8]) -> Result<ArenaDef, ContentError> {
    ron::de::from_bytes(bytes).map_err(|e| ContentError::Parse(e.to_string()))
}

pub fn load_stage(bytes: &[u8]) -> Result<StageBundle, ContentError> {
    let def = parse_stage_def(bytes)?;
    if def.version != CONTENT_VERSION {
        return Err(ContentError::Version {
            map: def.id.clone(),
            version: def.version,
            expected: CONTENT_VERSION,
        });
    }
    let tiles = parse_tiles(&def.id, &def.tiles)?;
    let anchor = base_anchor(&def.id, &tiles)?;
    validate_spawns(&def.id, &tiles, &def.player_spawns, 2, "player")?;
    validate_spawns(&def.id, &tiles, &def.enemy_spawns, 3, "enemy")?;
    if def.enemy_roster.len() != 20 {
        return Err(ContentError::Roster {
            map: def.id.clone(),
            len: def.enemy_roster.len(),
        });
    }
    if def.enemy_roster.iter().any(|kind| !kind.is_enemy()) {
        return Err(ContentError::RosterKind {
            map: def.id.clone(),
        });
    }
    let targets = base_adjacent_cells(anchor);
    for (index, spawn) in def.player_spawns.iter().copied().enumerate() {
        if !targets
            .iter()
            .any(|target| reachable_to(&tiles, spawn, *target))
        {
            return Err(ContentError::Unreachable {
                map: def.id.clone(),
                spawn: index,
            });
        }
    }
    let runtime_tiles = flip_tiles(&tiles);
    let runtime_anchor = flip_spawn(anchor);
    let mut runtime_def = def.clone();
    runtime_def.player_spawns = def.player_spawns.iter().copied().map(flip_spawn).collect();
    runtime_def.enemy_spawns = def.enemy_spawns.iter().copied().map(flip_spawn).collect();
    let hash = content_hash(bytes);
    let grid = ArenaGrid::from_stage_data(
        &runtime_def,
        runtime_tiles,
        Some(runtime_anchor),
        hash.clone(),
    );
    Ok(StageBundle {
        content_hash: hash,
        def,
        grid,
    })
}

pub fn load_arena(bytes: &[u8]) -> Result<ArenaBundle, ContentError> {
    let def = parse_arena_def(bytes)?;
    if def.version != CONTENT_VERSION {
        return Err(ContentError::Version {
            map: def.id.clone(),
            version: def.version,
            expected: CONTENT_VERSION,
        });
    }
    let tiles = parse_tiles(&def.id, &def.tiles)?;
    if tiles.contains(&Tile::Base) {
        return Err(ContentError::PvpBase {
            map: def.id.clone(),
        });
    }
    validate_spawns(&def.id, &tiles, &def.spawns, 4, "PvP")?;
    if !team_spawns_are_grouped(&def.spawns) {
        return Err(ContentError::TeamSpawns {
            map: def.id.clone(),
        });
    }
    for (index, spawn) in def.spawns.iter().copied().enumerate() {
        for (other_index, other) in def.spawns.iter().copied().enumerate() {
            if index != other_index && !reachable_to(&tiles, spawn, other.macro_cell()) {
                return Err(ContentError::Unreachable {
                    map: def.id.clone(),
                    spawn: index,
                });
            }
        }
    }
    if !is_rotationally_symmetric(&tiles) {
        return Err(ContentError::Asymmetry {
            map: def.id.clone(),
        });
    }
    let runtime_tiles = flip_tiles(&tiles);
    let mut runtime_def = def.clone();
    runtime_def.spawns = def.spawns.iter().copied().map(flip_spawn).collect();
    let hash = content_hash(bytes);
    let grid = ArenaGrid::from_arena_data(&runtime_def, runtime_tiles, hash.clone());
    Ok(ArenaBundle {
        content_hash: hash,
        def,
        grid,
    })
}

pub fn content_hash(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(bytes);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// Runtime tile grid. The original layout is retained so stage resets and
/// Shovel expiry can restore it.
#[derive(Resource, Debug, Clone)]
pub struct ArenaGrid {
    tiles: Vec<Tile>,
    original: Vec<Tile>,
    pub map_id: String,
    pub map_name: String,
    pub content_hash: String,
    pub theme: String,
    pub player_spawns: Vec<GridPos>,
    pub enemy_spawns: Vec<GridPos>,
    pub pvp_spawns: Vec<GridPos>,
    pub base_anchor: Option<GridPos>,
    pub base_walls: Vec<ShovelTile>,
    pub base_destroyed: bool,
    pub revision: u64,
}

impl ArenaGrid {
    fn from_stage_data(
        def: &StageDef,
        tiles: Vec<Tile>,
        anchor: Option<GridPos>,
        content_hash: String,
    ) -> Self {
        let base_walls = anchor
            .map(|anchor| collect_base_walls(&tiles, anchor))
            .unwrap_or_default();
        Self {
            original: tiles.clone(),
            tiles,
            map_id: def.id.clone(),
            map_name: def.name.clone(),
            content_hash,
            theme: def.theme.clone(),
            player_spawns: def.player_spawns.clone(),
            enemy_spawns: def.enemy_spawns.clone(),
            pvp_spawns: Vec::new(),
            base_anchor: anchor,
            base_walls,
            base_destroyed: false,
            revision: 1,
        }
    }

    fn from_arena_data(def: &ArenaDef, tiles: Vec<Tile>, content_hash: String) -> Self {
        Self {
            original: tiles.clone(),
            tiles,
            map_id: def.id.clone(),
            map_name: def.name.clone(),
            content_hash,
            theme: def.theme.clone(),
            player_spawns: Vec::new(),
            enemy_spawns: Vec::new(),
            pvp_spawns: def.spawns.clone(),
            base_anchor: None,
            base_walls: Vec::new(),
            base_destroyed: false,
            revision: 1,
        }
    }

    pub fn tile(&self, x: i32, y: i32) -> Option<Tile> {
        if x < 0 || y < 0 || x >= GRID_W as i32 || y >= GRID_H as i32 {
            return None;
        }
        Some(self.tiles[y as usize * GRID_W + x as usize])
    }

    pub fn original_tile(&self, x: i32, y: i32) -> Option<Tile> {
        if x < 0 || y < 0 || x >= GRID_W as i32 || y >= GRID_H as i32 {
            return None;
        }
        Some(self.original[y as usize * GRID_W + x as usize])
    }

    pub fn set_tile(&mut self, x: i32, y: i32, tile: Tile) -> bool {
        if x < 0 || y < 0 || x >= GRID_W as i32 || y >= GRID_H as i32 {
            return false;
        }
        self.tiles[y as usize * GRID_W + x as usize] = tile;
        self.revision = self.revision.wrapping_add(1);
        true
    }

    pub fn replace_tiles(&mut self, tiles: Vec<Tile>, base_destroyed: bool) {
        if tiles.len() != GRID_W * GRID_H {
            return;
        }
        self.tiles = tiles;
        self.base_destroyed = base_destroyed;
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn restore(&mut self) {
        self.tiles.clone_from(&self.original);
        self.base_destroyed = false;
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn tile_at_world(&self, point: Vec2) -> Option<(i32, i32, Tile)> {
        if point.x < 0.0 || point.y < 0.0 || point.x >= ARENA_PX || point.y >= ARENA_PX {
            return None;
        }
        let x = (point.x / TILE_SIZE).floor() as i32;
        let y = (point.y / TILE_SIZE).floor() as i32;
        self.tile(x, y).map(|tile| (x, y, tile))
    }

    pub fn tank_blocked(&self, center: Vec2) -> bool {
        let half = TANK_SIZE * 0.5;
        let min = center - Vec2::splat(half);
        let max = center + Vec2::splat(half);
        if min.x < 0.0 || min.y < 0.0 || max.x > ARENA_PX || max.y > ARENA_PX {
            return true;
        }
        let start_x = (min.x / TILE_SIZE).floor() as i32;
        let start_y = (min.y / TILE_SIZE).floor() as i32;
        let end_x = ((max.x - 0.001) / TILE_SIZE).floor() as i32;
        let end_y = ((max.y - 0.001) / TILE_SIZE).floor() as i32;
        for y in start_y..=end_y {
            for x in start_x..=end_x {
                if self.tile(x, y).is_none_or(|tile| tile.blocks_tank()) {
                    return true;
                }
            }
        }
        false
    }

    pub fn is_on_ice(&self, center: Vec2) -> bool {
        self.tile_at_world(center)
            .is_some_and(|(_, _, tile)| tile == Tile::Ice)
    }

    pub fn is_on_water_edge(&self, center: Vec2) -> bool {
        self.tile_at_world(center)
            .is_some_and(|(_, _, tile)| tile == Tile::Water)
    }

    pub fn base_center(&self) -> Option<Vec2> {
        self.base_anchor.map(GridPos::center)
    }

    pub fn spawn_center(&self, spawn: GridPos) -> Vec2 {
        spawn.center()
    }

    pub fn free_spawn(&self, spawns: &[GridPos], occupied: &[Vec2]) -> Option<GridPos> {
        spawns.iter().copied().find(|spawn| {
            let center = spawn.center();
            !occupied
                .iter()
                .any(|other| other.distance(center) < TANK_SIZE)
        })
    }

    /// Selects a free authored spawn when possible; otherwise scans every
    /// aligned 2-by-2 cell and chooses the free one nearest to the supplied
    /// anchor points (player spawns and the base, typically).
    pub fn free_spawn_with_fallback(
        &self,
        preferred: &[GridPos],
        occupied: &[Vec2],
        anchors: &[Vec2],
    ) -> Option<GridPos> {
        if let Some(spawn) = self.free_spawn(preferred, occupied) {
            return Some(spawn);
        }
        let mut candidates: Vec<(GridPos, f32)> = (0..GRID_H as i32 / 2)
            .flat_map(|y| (0..GRID_W as i32 / 2).map(move |x| GridPos::new(x * 2, y * 2)))
            .filter(|spawn| {
                let center = spawn.center();
                !self.tank_blocked(center)
                    && !occupied
                        .iter()
                        .any(|other| other.distance(center) < TANK_SIZE)
            })
            .map(|spawn| {
                let distance = anchors
                    .iter()
                    .map(|anchor| anchor.distance_squared(spawn.center()))
                    .fold(f32::INFINITY, f32::min);
                (spawn, distance)
            })
            .collect();
        candidates.sort_by(|(a_pos, a_distance), (b_pos, b_distance)| {
            a_distance
                .total_cmp(b_distance)
                .then_with(|| a_pos.y.cmp(&b_pos.y))
                .then_with(|| a_pos.x.cmp(&b_pos.x))
        });
        candidates.first().map(|(spawn, _)| *spawn)
    }

    /// Collects alignment-safe 2x2 cells whose terrain is entirely in
    /// `allowed`, excluding cells occupied by a tank.
    pub fn powerup_spawn_cells(
        &self,
        allowed: impl Fn(Tile) -> bool,
        occupied: &[Vec2],
    ) -> Vec<GridPos> {
        (0..GRID_H as i32 / 2)
            .flat_map(|y| (0..GRID_W as i32 / 2).map(move |x| GridPos::new(x * 2, y * 2)))
            .filter(|spawn| {
                let center = spawn.center();
                let terrain_ok = (0..2).all(|dy| {
                    (0..2).all(|dx| self.tile(spawn.x + dx, spawn.y + dy).is_some_and(&allowed))
                });
                terrain_ok
                    && !occupied
                        .iter()
                        .any(|other| other.distance(center) < TANK_SIZE)
            })
            .collect()
    }

    pub fn apply_shovel(&mut self) -> f32 {
        if self.base_walls.is_empty() {
            return 0.0;
        }
        let walls = self.base_walls.clone();
        for wall in walls {
            self.set_tile(wall.x, wall.y, Tile::Steel);
        }
        15.0
    }

    pub fn restore_shovel_walls(&mut self) {
        let walls = self.base_walls.clone();
        for wall in walls {
            self.set_tile(wall.x, wall.y, wall.original);
        }
    }

    pub fn base_wall_warning(&self) -> bool {
        !self.base_walls.is_empty()
    }

    /// Returns true when a point-to-point cardinal line of fire is free of the
    /// terrain types that block projectiles. Water and forest do not block.
    pub fn projectile_line_clear(&self, from: Vec2, to: Vec2) -> bool {
        let delta = to - from;
        let steps = (delta.length() / 4.0).ceil().max(1.0) as i32;
        for i in 0..=steps {
            let p = from + delta * (i as f32 / steps as f32);
            if let Some((_, _, tile)) = self.tile_at_world(p) {
                if tile.blocks_projectile() {
                    return false;
                }
            } else {
                return false;
            }
        }
        true
    }

    /// A slightly stricter line used by bots: water also counts as an obstacle
    /// for target evaluation, as required by the bot behavior spec.
    pub fn bot_line_clear(&self, from: Vec2, to: Vec2) -> bool {
        self.bot_line_clear_impl(from, to, false)
    }

    /// Line of fire for an enemy aiming at the eagle. Unlike the normal bot
    /// line check, the base footprint itself is a valid target; brick, steel,
    /// and water still stop the shot.
    pub fn base_attack_line_clear(&self, from: Vec2, to: Vec2) -> bool {
        self.bot_line_clear_impl(from, to, true)
    }

    fn bot_line_clear_impl(&self, from: Vec2, to: Vec2, allow_base: bool) -> bool {
        let delta = to - from;
        let steps = (delta.length() / 4.0).ceil().max(1.0) as i32;
        for i in 0..=steps {
            let p = from + delta * (i as f32 / steps as f32);
            if let Some((_, _, tile)) = self.tile_at_world(p) {
                let blocked = match tile {
                    Tile::Brick | Tile::Steel | Tile::Water => true,
                    Tile::Base => !allow_base,
                    Tile::Empty | Tile::Forest | Tile::Ice => false,
                };
                if blocked {
                    return false;
                }
            } else {
                return false;
            }
        }
        true
    }

    pub fn tiles(&self) -> &[Tile] {
        &self.tiles
    }
}

fn collect_base_walls(tiles: &[Tile], anchor: GridPos) -> Vec<ShovelTile> {
    let mut walls = Vec::new();
    for y in (anchor.y - 2)..=(anchor.y + 3) {
        for x in (anchor.x - 2)..=(anchor.x + 3) {
            if x < 0 || y < 0 || x >= GRID_W as i32 || y >= GRID_H as i32 {
                continue;
            }
            if x >= anchor.x && x <= anchor.x + 1 && y >= anchor.y && y <= anchor.y + 1 {
                continue;
            }
            let tile = tiles[y as usize * GRID_W + x as usize];
            if tile == Tile::Brick {
                walls.push(ShovelTile {
                    x,
                    y,
                    original: tile,
                });
            }
        }
    }
    walls
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blank_rows() -> Vec<String> {
        vec![".".repeat(GRID_W); GRID_H]
    }

    fn valid_stage() -> StageDef {
        let mut rows = blank_rows();
        // Base at bottom center: 2x2 E.
        rows[24].replace_range(12..14, "EE");
        rows[25].replace_range(12..14, "EE");
        StageDef {
            version: CONTENT_VERSION,
            id: "test".into(),
            name: "Test".into(),
            tiles: rows,
            player_spawns: vec![GridPos::new(8, 22), GridPos::new(16, 22)],
            enemy_spawns: vec![GridPos::new(0, 0), GridPos::new(12, 0), GridPos::new(24, 0)],
            enemy_roster: vec![TankKind::Basic; 20],
            theme: "test".into(),
        }
    }

    fn encode(def: &StageDef) -> Vec<u8> {
        ron::ser::to_string(def).unwrap().into_bytes()
    }

    #[test]
    fn base_attack_line_allows_the_eagle_but_not_walls() {
        let bundle = load_stage(&encode(&valid_stage())).unwrap();
        let grid = bundle.grid;
        let base = grid.base_center().unwrap();
        let from = Vec2::new(base.x, base.y + 32.0);
        assert!(grid.base_attack_line_clear(from, base));
        assert!(!grid.bot_line_clear(from, base));

        let mut blocked = grid;
        blocked.set_tile(13, 2, Tile::Steel);
        assert!(!blocked.base_attack_line_clear(from, base));
    }

    #[test]
    fn parses_and_validates_a_stage() {
        let def = valid_stage();
        let bundle = load_stage(&encode(&def)).unwrap();
        assert_eq!(bundle.grid.base_anchor, Some(GridPos::new(12, 0)));
        assert_eq!(bundle.grid.player_spawns.len(), 2);
        assert_eq!(bundle.content_hash.len(), 64);
    }

    #[test]
    fn rejects_wrong_dimensions() {
        let mut def = valid_stage();
        def.tiles.pop();
        let err = load_stage(&encode(&def)).unwrap_err();
        assert!(matches!(err, ContentError::RowCount { .. }));
    }

    #[test]
    fn rejects_unknown_tile() {
        let mut def = valid_stage();
        def.tiles[0].replace_range(0..1, "X");
        let err = load_stage(&encode(&def)).unwrap_err();
        assert!(matches!(err, ContentError::UnknownTile { symbol: 'X', .. }));
    }

    #[test]
    fn rejects_missing_base() {
        let mut def = valid_stage();
        for row in &mut def.tiles {
            *row = row.replace('E', ".");
        }
        assert!(matches!(
            load_stage(&encode(&def)).unwrap_err(),
            ContentError::BaseCount { .. }
        ));
    }

    #[test]
    fn rejects_three_base_tiles() {
        let mut def = valid_stage();
        def.tiles[25].replace_range(12..14, "..");
        assert!(matches!(
            load_stage(&encode(&def)).unwrap_err(),
            ContentError::BaseCount { .. }
        ));
    }

    #[test]
    fn rejects_unreachable_base() {
        let mut def = valid_stage();
        // Fully enclose the base with steel while leaving the base and spawns intact.
        for row in def.tiles.iter_mut().take(24).skip(22) {
            row.replace_range(10..16, "SSSSSS");
        }
        def.tiles[24].replace_range(10..12, "SS");
        def.tiles[24].replace_range(14..16, "SS");
        def.tiles[25].replace_range(10..12, "SS");
        def.tiles[25].replace_range(14..16, "SS");
        let err = load_stage(&encode(&def)).unwrap_err();
        assert!(matches!(err, ContentError::Unreachable { .. }));
    }

    #[test]
    fn brick_does_not_block_validation_reachability() {
        let mut def = valid_stage();
        for row in def.tiles.iter_mut().take(24).skip(22) {
            row.replace_range(10..16, "BBBBBB");
        }
        assert!(load_stage(&encode(&def)).is_ok());
    }

    #[test]
    fn rejects_spawn_on_blocking_tile() {
        let mut def = valid_stage();
        def.tiles[22].replace_range(8..10, "WW");
        let err = load_stage(&encode(&def)).unwrap_err();
        assert!(matches!(err, ContentError::SpawnBlocked { .. }));
    }

    #[test]
    fn rejects_bad_roster() {
        let mut def = valid_stage();
        def.enemy_roster.pop();
        assert!(matches!(
            load_stage(&encode(&def)).unwrap_err(),
            ContentError::Roster { .. }
        ));
        let mut def = valid_stage();
        def.enemy_roster[0] = TankKind::Player;
        assert!(matches!(
            load_stage(&encode(&def)).unwrap_err(),
            ContentError::RosterKind { .. }
        ));
    }

    #[test]
    fn parses_a_valid_arena() {
        let rows = blank_rows();
        let def = ArenaDef {
            version: CONTENT_VERSION,
            id: "arena".into(),
            name: "Arena".into(),
            tiles: rows,
            spawns: team_spawns(),
            theme: "test".into(),
        };
        let bundle = load_arena(ron::ser::to_string(&def).unwrap().as_bytes()).unwrap();
        assert!(bundle.grid.base_anchor.is_none());
        assert_eq!(bundle.grid.pvp_spawns.len(), 4);
    }

    fn team_spawns() -> Vec<GridPos> {
        vec![
            GridPos::new(0, 0),
            GridPos::new(24, 0),
            GridPos::new(0, 24),
            GridPos::new(24, 24),
        ]
    }

    #[test]
    fn rejects_asymmetric_arena_terrain() {
        let mut rows = blank_rows();
        rows[5].replace_range(5..6, "B");
        let def = ArenaDef {
            version: CONTENT_VERSION,
            id: "arena".into(),
            name: "Arena".into(),
            tiles: rows,
            spawns: team_spawns(),
            theme: "test".into(),
        };
        assert!(matches!(
            load_arena(ron::ser::to_string(&def).unwrap().as_bytes()).unwrap_err(),
            ContentError::Asymmetry { .. }
        ));
    }

    #[test]
    fn rejects_interleaved_team_spawns() {
        let def = ArenaDef {
            version: CONTENT_VERSION,
            id: "arena".into(),
            name: "Arena".into(),
            tiles: blank_rows(),
            spawns: vec![
                GridPos::new(0, 0),
                GridPos::new(24, 24),
                GridPos::new(24, 0),
                GridPos::new(0, 24),
            ],
            theme: "test".into(),
        };
        assert!(matches!(
            load_arena(ron::ser::to_string(&def).unwrap().as_bytes()).unwrap_err(),
            ContentError::TeamSpawns { .. }
        ));
    }

    #[test]
    fn rejects_isolated_spawn() {
        let mut rows = blank_rows();
        // Wall off the bottom-left corner spawn at (0,24) with steel, mirrored
        // at the 180-degree opposite top-right corner.
        for row in rows.iter_mut().take(24).skip(22) {
            row.replace_range(0..2, "SS");
        }
        for row in rows.iter_mut().skip(24) {
            row.replace_range(2..4, "SS");
        }
        for row in rows.iter_mut().take(4).skip(2) {
            row.replace_range(24..26, "SS");
        }
        for row in rows.iter_mut().take(2) {
            row.replace_range(22..24, "SS");
        }
        let def = ArenaDef {
            version: CONTENT_VERSION,
            id: "arena".into(),
            name: "Arena".into(),
            tiles: rows,
            spawns: team_spawns(),
            theme: "test".into(),
        };
        assert!(matches!(
            load_arena(ron::ser::to_string(&def).unwrap().as_bytes()).unwrap_err(),
            ContentError::Unreachable { .. }
        ));
    }

    #[test]
    fn rejects_base_in_arena() {
        let mut rows = blank_rows();
        rows[24].replace_range(12..14, "EE");
        rows[25].replace_range(12..14, "EE");
        let def = ArenaDef {
            version: CONTENT_VERSION,
            id: "arena".into(),
            name: "Arena".into(),
            tiles: rows,
            spawns: vec![
                GridPos::new(0, 0),
                GridPos::new(24, 0),
                GridPos::new(0, 24),
                GridPos::new(24, 24),
            ],
            theme: "test".into(),
        };
        assert!(matches!(
            load_arena(ron::ser::to_string(&def).unwrap().as_bytes()).unwrap_err(),
            ContentError::PvpBase { .. }
        ));
    }

    #[test]
    fn spawn_footprint_collision_is_detected() {
        let mut def = valid_stage();
        def.tiles[20].replace_range(6..8, "BB");
        let grid = load_stage(&encode(&def)).unwrap().grid;
        // Authored row 20 (top-left) is runtime row 4 after the vertical flip.
        assert!(!grid.tank_blocked(GridPos::new(8, 2).center()));
        assert!(grid.tank_blocked(GridPos::new(6, 4).center()));
    }

    #[test]
    fn shovel_walls_round_trip() {
        let mut def = valid_stage();
        // Add a brick ring around the base.
        for row in def.tiles.iter_mut().take(24).skip(22) {
            row.replace_range(10..16, "BBBBBB");
        }
        for row in def.tiles.iter_mut().skip(24) {
            row.replace_range(10..12, "BB");
            row.replace_range(14..16, "BB");
        }
        let mut grid = load_stage(&encode(&def)).unwrap().grid;
        assert!(!grid.base_walls.is_empty());
        grid.apply_shovel();
        assert!(
            grid.base_walls
                .iter()
                .all(|w| grid.tile(w.x, w.y) == Some(Tile::Steel))
        );
        grid.restore_shovel_walls();
        assert!(
            grid.base_walls
                .iter()
                .all(|w| grid.tile(w.x, w.y) == Some(w.original))
        );
    }
}
