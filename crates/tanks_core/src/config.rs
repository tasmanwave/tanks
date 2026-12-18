//! Match configuration, player rosters, and the persistent player registry.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::components::{TankKind, Team};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum GameMode {
    #[default]
    Campaign,
    PvpFfa,
    PvpTeams,
}

impl GameMode {
    pub fn is_pvp(self) -> bool {
        matches!(self, GameMode::PvpFfa | GameMode::PvpTeams)
    }

    pub fn display_name(self) -> &'static str {
        match self {
            GameMode::Campaign => "Campaign Co-op",
            GameMode::PvpFfa => "PvP Free-for-All",
            GameMode::PvpTeams => "PvP Team Battle",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Difficulty {
    Easy,
    #[default]
    Normal,
    Hard,
}

impl Difficulty {
    pub const ALL: [Difficulty; 3] = [Difficulty::Easy, Difficulty::Normal, Difficulty::Hard];

    pub fn display_name(self) -> &'static str {
        match self {
            Difficulty::Easy => "Easy",
            Difficulty::Normal => "Normal",
            Difficulty::Hard => "Hard",
        }
    }
}

#[derive(Resource, Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MatchConfig {
    pub mode: GameMode,
    pub stage_index: usize,
    pub arena_index: usize,
    pub local_players: u8,
    pub bots: u8,
    pub difficulty: Difficulty,
    pub score_limit: u32,
    pub time_limit_secs: u32,
    pub friendly_fire: bool,
}

impl Default for MatchConfig {
    fn default() -> Self {
        Self {
            mode: GameMode::Campaign,
            stage_index: 0,
            arena_index: 0,
            local_players: 1,
            bots: 0,
            difficulty: Difficulty::Normal,
            score_limit: 10,
            time_limit_secs: 5,
            friendly_fire: false,
        }
    }
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ConfigError {
    #[error("local player count must be between 1 and 2")]
    LocalPlayers,
    #[error("bot count must be between 0 and 3")]
    BotCount,
    #[error("a match can have at most 4 total player slots")]
    TooManySlots,
    #[error("campaign stage index must be between 0 and 4")]
    Stage,
    #[error("PvP arena index must be between 0 and 1")]
    Arena,
    #[error("score limit must be between 1 and 50")]
    ScoreLimit,
    #[error("time limit must be between 1 and 30 minutes")]
    TimeLimit,
    #[error("online matches need at least two connected humans")]
    OnlineHumans,
    #[error("online campaign cannot exceed four players")]
    OnlinePlayers,
}

impl MatchConfig {
    pub fn validate_local(&self) -> Result<(), ConfigError> {
        if !(1..=2).contains(&self.local_players) {
            return Err(ConfigError::LocalPlayers);
        }
        if self.mode == GameMode::Campaign {
            if self.stage_index >= 5 {
                return Err(ConfigError::Stage);
            }
            return Ok(());
        }
        self.validate_pvp()
    }

    pub fn validate_pvp(&self) -> Result<(), ConfigError> {
        if !(1..=2).contains(&self.local_players) {
            return Err(ConfigError::LocalPlayers);
        }
        if self.bots > 3 {
            return Err(ConfigError::BotCount);
        }
        if u16::from(self.local_players) + u16::from(self.bots) > 4 {
            return Err(ConfigError::TooManySlots);
        }
        if self.arena_index >= 2 {
            return Err(ConfigError::Arena);
        }
        if !(1..=50).contains(&self.score_limit) {
            return Err(ConfigError::ScoreLimit);
        }
        if !(1..=30).contains(&self.time_limit_secs) {
            return Err(ConfigError::TimeLimit);
        }
        Ok(())
    }

    pub fn validate_online(&self, humans: usize) -> Result<(), ConfigError> {
        if humans < 2 {
            return Err(ConfigError::OnlineHumans);
        }
        let bots = usize::from(self.bots);
        if humans > 4 || bots > 3 || humans + bots > 4 {
            return Err(ConfigError::OnlinePlayers);
        }
        if self.mode == GameMode::Campaign {
            if self.stage_index >= 5 {
                return Err(ConfigError::Stage);
            }
            Ok(())
        } else {
            self.validate_pvp()
        }
    }

    pub fn time_limit_seconds(&self) -> f32 {
        self.time_limit_secs as f32 * 60.0
    }
}

/// Slot description used to spawn a player or bot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerSlot {
    pub id: u32,
    pub name: String,
    pub team: Team,
    pub is_bot: bool,
    pub local_slot: Option<u8>,
}

pub fn build_player_slots(config: &MatchConfig, names: &[String]) -> Vec<PlayerSlot> {
    let mut slots = Vec::new();
    let humans = usize::from(config.local_players.min(4));
    let total_teams = config.mode == GameMode::PvpTeams;

    // Humans take the first slots and own their input slots.
    for i in 0..humans {
        let id = (i + 1) as u32;
        let team = if total_teams {
            Team((i % 2) as u8)
        } else if config.mode == GameMode::PvpFfa {
            Team((id % 250 + 1) as u8)
        } else {
            Team::DEFENDERS
        };
        slots.push(PlayerSlot {
            id,
            name: names
                .get(i)
                .cloned()
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| format!("Player {}", i + 1)),
            team,
            is_bot: false,
            local_slot: Some(i as u8),
        });
    }

    // Bots fill the remaining PvP slots, balancing teams in team mode.
    let bot_count = if config.mode.is_pvp() {
        usize::from(config.bots.min(3))
    } else {
        0
    };
    let mut team_counts = [0usize; 2];
    for slot in &slots {
        if total_teams {
            team_counts[slot.team.0 as usize % 2] += 1;
        }
    }
    for b in 0..bot_count {
        let id = (humans + b + 1) as u32;
        let team = if total_teams {
            let team = if team_counts[0] <= team_counts[1] {
                0
            } else {
                1
            };
            team_counts[team] += 1;
            Team(team as u8)
        } else {
            Team((id % 250 + 1) as u8)
        };
        slots.push(PlayerSlot {
            id,
            name: format!("Bot {}", b + 1),
            team,
            is_bot: true,
            local_slot: None,
        });
    }
    slots
}

/// Per-actor persistent stats. Campaign enemy bots are also registered so that
/// kill attribution and scoring work uniformly.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlayerInfo {
    pub id: u32,
    pub name: String,
    pub team: Team,
    pub is_bot: bool,
    pub is_campaign_enemy: bool,
    pub local_slot: Option<u8>,
    pub lives: u8,
    pub eliminated: bool,
    pub score: u64,
    pub kills: u32,
    pub deaths: u32,
}

impl PlayerInfo {
    pub fn is_human(&self) -> bool {
        !self.is_bot
    }

    pub fn is_displayed_player(&self) -> bool {
        !self.is_campaign_enemy
    }
}

#[derive(Resource, Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PlayerRegistry {
    pub players: Vec<PlayerInfo>,
}

impl PlayerRegistry {
    pub fn add(&mut self, slot: &PlayerSlot) {
        if self.get(slot.id).is_some() {
            return;
        }
        self.players.push(PlayerInfo {
            id: slot.id,
            name: slot.name.clone(),
            team: slot.team,
            is_bot: slot.is_bot,
            is_campaign_enemy: false,
            local_slot: slot.local_slot,
            lives: if slot.is_bot { 0 } else { 3 },
            eliminated: false,
            score: 0,
            kills: 0,
            deaths: 0,
        });
    }

    pub fn add_campaign_enemy(&mut self, id: u32, name: String) {
        if self.get(id).is_some() {
            return;
        }
        self.players.push(PlayerInfo {
            id,
            name,
            team: Team::ENEMIES,
            is_bot: true,
            is_campaign_enemy: true,
            local_slot: None,
            lives: 0,
            eliminated: false,
            score: 0,
            kills: 0,
            deaths: 0,
        });
    }

    pub fn get(&self, id: u32) -> Option<&PlayerInfo> {
        self.players.iter().find(|p| p.id == id)
    }

    pub fn get_mut(&mut self, id: u32) -> Option<&mut PlayerInfo> {
        self.players.iter_mut().find(|p| p.id == id)
    }

    pub fn remove(&mut self, id: u32) {
        self.players.retain(|p| p.id != id);
    }

    pub fn displayed(&self) -> impl Iterator<Item = &PlayerInfo> {
        self.players.iter().filter(|p| p.is_displayed_player())
    }

    pub fn human_count(&self) -> usize {
        self.players.iter().filter(|p| p.is_human()).count()
    }

    pub fn reset_campaign_stage(&mut self) {
        for player in self.players.iter_mut().filter(|p| !p.is_campaign_enemy) {
            if player.eliminated {
                player.lives = 1;
                player.eliminated = false;
            } else {
                player.lives = (player.lives + 1).min(3);
            }
        }
    }

    pub fn reset_for_retry(&mut self, stage_start_score: u64) {
        for player in self.players.iter_mut().filter(|p| !p.is_campaign_enemy) {
            player.lives = 3;
            player.eliminated = false;
            player.score = stage_start_score;
        }
    }
}

/// The larger campaign/PvP lifecycle state. Inserted by `begin_match`.
#[derive(Resource, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MatchState {
    pub phase: MatchPhase,
    pub countdown: f32,
    pub transition_timer: f32,
    pub elapsed: f32,
    pub round_elapsed: f32,
    pub stage_index: usize,
    pub arena_index: usize,
    pub mode: GameMode,
    pub outcome: Option<MatchOutcome>,
    pub score: u64,
    pub stage_start_score: u64,
    pub stages_cleared: u32,
    pub enemies_destroyed: u32,
    pub base_destroyed: bool,
    pub team_scores: [u32; 2],
    pub pending_stage_advance: Option<usize>,
    pub seed: u64,
}

impl MatchState {
    pub fn new(config: &MatchConfig, seed: u64) -> Self {
        Self {
            phase: MatchPhase::Countdown,
            countdown: 3.0,
            transition_timer: 0.0,
            elapsed: 0.0,
            round_elapsed: 0.0,
            stage_index: config.stage_index,
            arena_index: config.arena_index,
            mode: config.mode,
            outcome: None,
            score: 0,
            stage_start_score: 0,
            stages_cleared: 0,
            enemies_destroyed: 0,
            base_destroyed: false,
            team_scores: [0, 0],
            pending_stage_advance: None,
            seed,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MatchPhase {
    Lobby,
    Countdown,
    Playing,
    StageTransition,
    Results,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum MatchOutcome {
    Victory,
    Defeat,
    Draw,
    Winner(u32),
    TeamWin(u8),
}

impl MatchOutcome {
    pub fn display(&self) -> String {
        match self {
            MatchOutcome::Victory => "VICTORY".into(),
            MatchOutcome::Defeat => "DEFEAT".into(),
            MatchOutcome::Draw => "DRAW".into(),
            MatchOutcome::Winner(id) => format!("PLAYER {id} WINS"),
            MatchOutcome::TeamWin(team) => format!("TEAM {} WINS", team + 1),
        }
    }
}

/// Simulation is paused only for local matches; timers and physics all freeze.
#[derive(Resource, Debug, Clone, Copy, Default)]
pub struct SimulationPaused(pub bool);

/// Whether this app runs the authoritative simulation. Network clients set
/// this to `false` and only render replicated snapshots.
#[derive(Resource, Debug, Clone, Copy)]
pub struct SimulationAuthority(pub bool);

impl Default for SimulationAuthority {
    fn default() -> Self {
        Self(true)
    }
}

/// Campaign wave progress for the current stage.
#[derive(Resource, Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CampaignState {
    pub roster: Vec<TankKind>,
    pub spawned: u32,
    pub destroyed: u32,
    pub spawn_timer: f32,
    pub active_limit: usize,
    pub player_count: usize,
    pub next_enemy_id: u32,
}

/// PvP-only timers.
#[derive(Resource, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PvpState {
    pub powerup_timer: f32,
    pub matched: bool,
}

impl Default for PvpState {
    fn default() -> Self {
        Self {
            powerup_timer: 15.0,
            matched: false,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct PendingRespawn {
    pub player_id: u32,
    pub timer: f32,
    pub pvp: bool,
}

#[derive(Resource, Debug, Clone, Default)]
pub struct PendingRespawns(pub Vec<PendingRespawn>);

/// Timed power-up effects that affect the arena globally.
#[derive(Resource, Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ArenaEffects {
    pub shovel_timer: f32,
    pub clock_timer: f32,
    pub shovel_tiles: Vec<crate::arena::ShovelTile>,
    pub shovel_active: bool,
    /// True during the final three seconds of an active Shovel effect.
    #[serde(default)]
    pub shovel_warning: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn campaign(stage_index: usize) -> MatchConfig {
        MatchConfig {
            mode: GameMode::Campaign,
            stage_index,
            local_players: 1,
            ..Default::default()
        }
    }

    fn pvp(mode: GameMode) -> MatchConfig {
        MatchConfig {
            mode,
            local_players: 1,
            arena_index: 0,
            score_limit: 10,
            time_limit_secs: 5,
            ..Default::default()
        }
    }

    #[test]
    fn campaign_stage_bounds_are_validated() {
        for stage_index in 0..5 {
            assert_eq!(campaign(stage_index).validate_local(), Ok(()));
        }
        assert_eq!(campaign(5).validate_local(), Err(ConfigError::Stage));
    }

    #[test]
    fn arena_bounds_are_validated() {
        for arena_index in 0..2 {
            let mut config = pvp(GameMode::PvpFfa);
            config.arena_index = arena_index;
            assert_eq!(config.validate_pvp(), Ok(()));
        }
        let mut config = pvp(GameMode::PvpFfa);
        config.arena_index = 2;
        assert_eq!(config.validate_pvp(), Err(ConfigError::Arena));
    }

    #[test]
    fn local_player_bounds_are_validated() {
        for local_players in 1..=2 {
            let mut config = pvp(GameMode::PvpFfa);
            config.local_players = local_players;
            assert_eq!(config.validate_pvp(), Ok(()));
        }
        for local_players in [0, 3] {
            let mut config = pvp(GameMode::PvpFfa);
            config.local_players = local_players;
            assert_eq!(config.validate_local(), Err(ConfigError::LocalPlayers));
            assert_eq!(config.validate_pvp(), Err(ConfigError::LocalPlayers));
        }
    }

    #[test]
    fn bot_and_slot_bounds_are_validated() {
        for bots in 0..=3 {
            let mut config = pvp(GameMode::PvpFfa);
            config.bots = bots;
            assert_eq!(config.validate_pvp(), Ok(()));
        }
        let mut config = pvp(GameMode::PvpFfa);
        config.bots = 4;
        assert_eq!(config.validate_pvp(), Err(ConfigError::BotCount));

        let mut config = pvp(GameMode::PvpFfa);
        config.local_players = 2;
        config.bots = 3;
        assert_eq!(config.validate_pvp(), Err(ConfigError::TooManySlots));
    }

    #[test]
    fn score_and_time_limits_are_validated() {
        for score_limit in [1, 10, 50] {
            let mut config = pvp(GameMode::PvpTeams);
            config.score_limit = score_limit;
            assert_eq!(config.validate_pvp(), Ok(()));
        }
        for score_limit in [0, 51] {
            let mut config = pvp(GameMode::PvpTeams);
            config.score_limit = score_limit;
            assert_eq!(config.validate_pvp(), Err(ConfigError::ScoreLimit));
        }
        for time_limit_secs in [1, 5, 30] {
            let mut config = pvp(GameMode::PvpTeams);
            config.time_limit_secs = time_limit_secs;
            assert_eq!(config.validate_pvp(), Ok(()));
        }
        for time_limit_secs in [0, 31] {
            let mut config = pvp(GameMode::PvpTeams);
            config.time_limit_secs = time_limit_secs;
            assert_eq!(config.validate_pvp(), Err(ConfigError::TimeLimit));
        }
    }

    #[test]
    fn online_requires_two_humans_and_caps_total_players() {
        let campaign_config = campaign(0);
        assert_eq!(
            campaign_config.validate_online(1),
            Err(ConfigError::OnlineHumans)
        );
        assert_eq!(campaign_config.validate_online(2), Ok(()));
        assert_eq!(campaign_config.validate_online(4), Ok(()));
        assert_eq!(
            campaign_config.validate_online(5),
            Err(ConfigError::OnlinePlayers)
        );

        let mut config = pvp(GameMode::PvpTeams);
        config.bots = 2;
        assert_eq!(config.validate_online(2), Ok(()));
        assert_eq!(
            config.validate_online(3),
            Err(ConfigError::OnlinePlayers),
            "humans plus bots may not exceed four slots"
        );
        assert_eq!(
            config.validate_online(2),
            Ok(()),
            "two humans plus two bots fills four slots"
        );
    }

    #[test]
    fn online_campaign_stage_bounds_are_validated() {
        assert_eq!(campaign(4).validate_online(2), Ok(()));
        assert_eq!(campaign(5).validate_online(2), Err(ConfigError::Stage));
    }

    #[test]
    fn reset_for_retry_restores_lives_and_stage_start_score() {
        let slot = PlayerSlot {
            id: 1,
            name: "P1".into(),
            team: Team::DEFENDERS,
            is_bot: false,
            local_slot: Some(0),
        };
        let enemy = PlayerSlot {
            id: 1000,
            name: "Basic #1".into(),
            team: Team::ENEMIES,
            is_bot: true,
            local_slot: None,
        };
        let mut registry = PlayerRegistry::default();
        registry.add(&slot);
        registry.add_campaign_enemy(enemy.id, enemy.name.clone());
        registry.get_mut(1).unwrap().lives = 0;
        registry.get_mut(1).unwrap().eliminated = true;
        registry.get_mut(1).unwrap().score = 999;

        registry.reset_for_retry(1_500);

        let player = registry.get(1).unwrap();
        assert_eq!(player.lives, 3);
        assert!(!player.eliminated);
        assert_eq!(player.score, 1_500, "stage-start score must be restored");
        let enemy = registry.get(1000).unwrap();
        assert!(enemy.is_campaign_enemy);
        assert_eq!(enemy.lives, 0);
    }

    #[test]
    fn pvp_bot_slots_fill_after_humans() {
        let config = MatchConfig {
            mode: GameMode::PvpFfa,
            local_players: 1,
            bots: 3,
            ..Default::default()
        };
        let slots = build_player_slots(&config, &["P1".into()]);
        assert_eq!(slots.len(), 4);
        assert!(!slots[0].is_bot);
        assert_eq!(slots[0].local_slot, Some(0));
        assert!(slots[1..].iter().all(|slot| slot.is_bot));
        let unique_teams: std::collections::HashSet<Team> =
            slots.iter().map(|slot| slot.team).collect();
        assert_eq!(unique_teams.len(), 4, "FFA opponents need distinct teams");
    }

    #[test]
    fn team_bots_balance_teams() {
        let config = MatchConfig {
            mode: GameMode::PvpTeams,
            local_players: 1,
            bots: 3,
            ..Default::default()
        };
        let slots = build_player_slots(&config, &["P1".into()]);
        assert_eq!(slots.len(), 4);
        let team0 = slots.iter().filter(|slot| slot.team == Team(0)).count();
        let team1 = slots.iter().filter(|slot| slot.team == Team(1)).count();
        assert_eq!(team0, 2);
        assert_eq!(team1, 2);

        let config = MatchConfig {
            mode: GameMode::PvpTeams,
            local_players: 2,
            bots: 2,
            ..Default::default()
        };
        let slots = build_player_slots(&config, &["P1".into(), "P2".into()]);
        let team0 = slots.iter().filter(|slot| slot.team == Team(0)).count();
        let team1 = slots.iter().filter(|slot| slot.team == Team(1)).count();
        assert_eq!(team0, 2);
        assert_eq!(team1, 2);
    }

    #[test]
    fn campaign_bots_do_not_consume_player_slots() {
        let config = MatchConfig {
            mode: GameMode::Campaign,
            local_players: 2,
            bots: 3,
            ..Default::default()
        };
        let slots = build_player_slots(&config, &["P1".into(), "P2".into()]);
        assert_eq!(slots.len(), 2);
        assert!(slots.iter().all(|slot| !slot.is_bot));
        assert!(slots.iter().all(|slot| slot.team == Team::DEFENDERS));
    }

    #[test]
    fn three_humans_and_one_bot_balance_teams() {
        let config = MatchConfig {
            mode: GameMode::PvpTeams,
            local_players: 3,
            bots: 1,
            ..Default::default()
        };
        let slots = build_player_slots(&config, &["P1".into(), "P2".into(), "P3".into()]);
        assert_eq!(slots.len(), 4);
        assert!(slots[..3].iter().all(|slot| !slot.is_bot));
        assert!(slots[3].is_bot);
        let team0 = slots.iter().filter(|slot| slot.team == Team(0)).count();
        let team1 = slots.iter().filter(|slot| slot.team == Team(1)).count();
        assert_eq!(team0.abs_diff(team1), 0);
    }
}
