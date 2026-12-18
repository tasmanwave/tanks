//! Core gameplay components and value types shared by simulation and content.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

/// The four cardinal directions used for tanks, turrets, and projectiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    #[default]
    Up,
    Down,
    Left,
    Right,
}

impl Direction {
    pub const ALL: [Direction; 4] = [
        Direction::Up,
        Direction::Down,
        Direction::Left,
        Direction::Right,
    ];

    pub fn vector(self) -> Vec2 {
        match self {
            Direction::Up => Vec2::new(0.0, 1.0),
            Direction::Down => Vec2::new(0.0, -1.0),
            Direction::Left => Vec2::new(-1.0, 0.0),
            Direction::Right => Vec2::new(1.0, 0.0),
        }
    }

    pub fn opposite(self) -> Self {
        match self {
            Direction::Up => Direction::Down,
            Direction::Down => Direction::Up,
            Direction::Left => Direction::Right,
            Direction::Right => Direction::Left,
        }
    }

    pub fn is_perpendicular(self, other: Direction) -> bool {
        self.vector().dot(other.vector()).abs() < 0.5
    }

    pub fn from_vector(v: Vec2) -> Option<Self> {
        if v.x.abs() > v.y.abs() {
            if v.x > 0.0 {
                Some(Direction::Right)
            } else if v.x < 0.0 {
                Some(Direction::Left)
            } else {
                None
            }
        } else if v.y > 0.0 {
            Some(Direction::Up)
        } else if v.y < 0.0 {
            Some(Direction::Down)
        } else {
            None
        }
    }
}

/// Input intent shared by human players and bots.
#[derive(Component, Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct TankInput {
    pub direction: Option<Direction>,
    pub fire: bool,
    pub shot_seq: u32,
}

/// A tank archetype.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TankKind {
    Player,
    Basic,
    Fast,
    Power,
    Armor,
}

impl TankKind {
    pub fn is_enemy(self) -> bool {
        !matches!(self, TankKind::Player)
    }

    pub fn speed(self) -> f32 {
        match self {
            TankKind::Fast => 96.0,
            _ => 64.0,
        }
    }

    pub fn max_hp(self) -> i32 {
        match self {
            TankKind::Armor => 4,
            _ => 1,
        }
    }

    pub fn points(self) -> u64 {
        match self {
            TankKind::Player => 0,
            TankKind::Basic => 100,
            TankKind::Fast => 200,
            TankKind::Power => 300,
            TankKind::Armor => 400,
        }
    }

    pub fn projectile_speed(self) -> f32 {
        match self {
            TankKind::Power => 384.0,
            _ => 256.0,
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            TankKind::Player => "Player",
            TankKind::Basic => "Basic",
            TankKind::Fast => "Fast",
            TankKind::Power => "Power",
            TankKind::Armor => "Armor",
        }
    }
}

/// Team identifier. Campaign defenders use 0 and enemies use 1. PvP FFA uses
/// a unique team per player so that every other tank is hostile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub struct Team(pub u8);

impl Team {
    pub const DEFENDERS: Team = Team(0);
    pub const ENEMIES: Team = Team(1);
}

/// Stable owner identity used for scoring and network mapping.
#[derive(Component, Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Owner {
    pub player_id: u32,
    pub team: Team,
    pub name: String,
}

/// Position is the center of the tank's 2x2 tile footprint in arena pixels.
#[derive(Component, Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct WorldPos(pub Vec2);

impl WorldPos {
    pub fn new(x: f32, y: f32) -> Self {
        Self(Vec2::new(x, y))
    }
}

/// Runtime state for a live (or waiting-to-respawn) tank entity.
#[derive(Component, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tank {
    pub kind: TankKind,
    pub alive: bool,
    pub facing: Direction,
    pub speed: f32,
    pub velocity: Vec2,
    pub hp: i32,
    pub max_hp: i32,
    pub tier: u8,
    pub cooldown: f32,
    pub spawn_protection: f32,
    pub shield: f32,
    pub speed_boost: f32,
    pub lives: u8,
    pub eliminated: bool,
    pub respawn_timer: f32,
    pub is_bot: bool,
    pub carrier: bool,
    pub local_slot: Option<u8>,
    pub shot_seq: u32,
}

impl Tank {
    pub fn new(kind: TankKind) -> Self {
        Self {
            kind,
            alive: true,
            facing: Direction::Up,
            speed: kind.speed(),
            velocity: Vec2::ZERO,
            hp: kind.max_hp(),
            max_hp: kind.max_hp(),
            tier: 1,
            cooldown: 0.0,
            spawn_protection: 2.0,
            shield: 0.0,
            speed_boost: 0.0,
            lives: if kind == TankKind::Player { 3 } else { 0 },
            eliminated: false,
            respawn_timer: 0.0,
            is_bot: false,
            carrier: false,
            local_slot: None,
            shot_seq: 0,
        }
    }

    pub fn is_vulnerable(&self) -> bool {
        self.alive && self.spawn_protection <= 0.0 && self.shield <= 0.0
    }

    /// Raises the weapon tier by one, capped at tier 4. Returns whether the
    /// tier changed, so callers know when an upgrade had no effect.
    pub fn upgrade_tier(&mut self) -> bool {
        let next = (self.tier + 1).min(4);
        if next == self.tier {
            false
        } else {
            self.tier = next;
            true
        }
    }
}

/// Projectile entity. Cosmetic projectiles are never simulated by the authority.
#[derive(Component, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Projectile {
    pub owner_id: u32,
    pub team: Team,
    pub damage: i32,
    pub speed: f32,
    pub direction: Direction,
    pub can_break_steel: bool,
    pub shot_seq: u32,
    pub cosmetic: bool,
}

/// Campaign and PvP power-up types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PowerUpKind {
    Star,
    Helmet,
    Grenade,
    Shovel,
    Tank,
    Clock,
    Shield,
    Speed,
}

impl PowerUpKind {
    pub const CAMPAIGN: [PowerUpKind; 6] = [
        PowerUpKind::Star,
        PowerUpKind::Helmet,
        PowerUpKind::Grenade,
        PowerUpKind::Shovel,
        PowerUpKind::Tank,
        PowerUpKind::Clock,
    ];

    pub const PVP: [PowerUpKind; 3] = [PowerUpKind::Star, PowerUpKind::Shield, PowerUpKind::Speed];

    pub fn display_name(self) -> &'static str {
        match self {
            PowerUpKind::Star => "Star",
            PowerUpKind::Helmet => "Helmet",
            PowerUpKind::Grenade => "Grenade",
            PowerUpKind::Shovel => "Shovel",
            PowerUpKind::Tank => "Tank",
            PowerUpKind::Clock => "Clock",
            PowerUpKind::Shield => "Shield",
            PowerUpKind::Speed => "Speed",
        }
    }
}

/// A collectible power-up on the arena.
#[derive(Component, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PowerUpDrop {
    pub kind: PowerUpKind,
    pub expires_in: Option<f32>,
    pub warning: bool,
}

/// Marker for entities owned by the current match, used for complete cleanup.
#[derive(Component, Debug, Clone, Copy)]
pub struct MatchEntity;

/// Domain events consumed by presentation and networking.
#[derive(Message, Debug, Clone)]
pub struct ShotFired {
    pub position: Vec2,
    pub direction: Direction,
    pub owner_id: u32,
    pub shot_seq: u32,
}

#[derive(Message, Debug, Clone)]
pub struct TankDestroyed {
    pub position: Vec2,
    pub kind: TankKind,
    pub owner_id: u32,
    pub killer_id: Option<u32>,
}

#[derive(Message, Debug, Clone)]
pub struct TileDestroyed {
    pub position: bevy::math::IVec2,
    pub tile: crate::arena::Tile,
}

#[derive(Message, Debug, Clone)]
pub struct PowerUpCollected {
    pub position: Vec2,
    pub kind: PowerUpKind,
    pub player_id: u32,
}

#[derive(Message, Debug, Clone)]
pub struct BaseDestroyed;

#[derive(Message, Debug, Clone)]
pub struct MatchEnded;

#[derive(Message, Debug, Clone)]
pub struct PhaseChanged;

/// Visual effect kinds emitted by the simulation for local presentation.
#[derive(Message, Debug, Clone)]
pub enum EffectKind {
    MuzzleFlash,
    HitSpark,
    Explosion,
    Pickup,
    Spawn,
}

#[derive(Message, Debug, Clone)]
pub struct VisualEffect {
    pub kind: EffectKind,
    pub position: Vec2,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enemy_archetype_stats_match_the_campaign_spec() {
        assert_eq!(TankKind::Basic.speed(), 64.0);
        assert_eq!(TankKind::Power.speed(), 64.0);
        assert_eq!(TankKind::Armor.speed(), 64.0);
        assert_eq!(TankKind::Fast.speed(), 96.0);
        for kind in [
            TankKind::Basic,
            TankKind::Fast,
            TankKind::Power,
            TankKind::Player,
        ] {
            assert_eq!(kind.max_hp(), 1);
        }
        assert_eq!(TankKind::Armor.max_hp(), 4);
        assert_eq!(TankKind::Basic.points(), 100);
        assert_eq!(TankKind::Fast.points(), 200);
        assert_eq!(TankKind::Power.points(), 300);
        assert_eq!(TankKind::Armor.points(), 400);
        assert_eq!(TankKind::Power.projectile_speed(), 384.0);
        assert_eq!(TankKind::Basic.projectile_speed(), 256.0);
        assert_eq!(TankKind::Fast.projectile_speed(), 256.0);
        assert_eq!(TankKind::Armor.projectile_speed(), 256.0);
    }

    #[test]
    fn upgrade_tier_caps_at_four_and_reports_changes() {
        let mut tank = Tank::new(TankKind::Player);
        assert_eq!(tank.tier, 1);
        assert!(tank.upgrade_tier());
        assert_eq!(tank.tier, 2);
        assert!(tank.upgrade_tier());
        assert!(tank.upgrade_tier());
        assert_eq!(tank.tier, 4);
        assert!(!tank.upgrade_tier());
        assert_eq!(tank.tier, 4);
    }

    #[test]
    fn player_and_enemy_tanks_start_with_expected_lives_and_protection() {
        let player = Tank::new(TankKind::Player);
        assert_eq!(player.lives, 3);
        assert_eq!(player.spawn_protection, 2.0);
        let enemy = Tank::new(TankKind::Armor);
        assert_eq!(enemy.lives, 0);
        assert_eq!(enemy.max_hp, 4);
    }

    #[test]
    fn spawn_protection_or_shield_makes_a_tank_invulnerable() {
        let mut tank = Tank::new(TankKind::Player);
        assert!(!tank.is_vulnerable());
        tank.spawn_protection = 0.0;
        assert!(tank.is_vulnerable());
        tank.shield = 5.0;
        assert!(!tank.is_vulnerable());
    }
}
