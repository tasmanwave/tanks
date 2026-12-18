//! In-match HUD.
//!
//! Text generation is split into a pure [`HudState`] snapshot and a formatter.
//! The snapshot is built by a normal Bevy system and can be exercised in a
//! headless app, while the formatter has no Bevy dependencies and can be
//! unit-tested directly.

use bevy::prelude::*;
use tanks_core::{
    ArenaEffects, ArenaGrid, CampaignState, GameMode, MatchConfig, MatchPhase, MatchState,
    PlayerRegistry, Projectile, SimTick, Tank, WorldPos,
};

use crate::resources::GameSettings;
use crate::states::AppState;
use tanks_net::{ClientNetResource, HostNet};

const HUD_EDGE_PERCENT: f32 = 1.5;
const HUD_SIDE_WIDTH_PERCENT: f32 = 30.0;
const HUD_CENTER_WIDTH_PERCENT: f32 = 34.0;
const HUD_CENTER_LEFT_PERCENT: f32 = 33.0;
const HUD_DEBUG_WIDTH_PERCENT: f32 = 28.0;
const HUD_TOAST_LEFT_PERCENT: f32 = 30.0;
const HUD_TOAST_WIDTH_PERCENT: f32 = 40.0;
const HUD_TOP_MARGIN: f32 = 12.0;

#[derive(Component)]
struct HudRoot;

#[derive(Component, Clone, Copy)]
enum HudField {
    TopLeft,
    TopRight,
    Players,
    Center,
    Toast,
    Debug,
}

#[derive(Resource, Default)]
struct DebugHudVisible(bool);

#[derive(Debug, Clone, PartialEq)]
struct HudPlayer {
    name: String,
    id: u32,
    team: u8,
    eliminated: bool,
    lives: u8,
    kills: u32,
    deaths: u32,
    score: u64,
    tier: u8,
    shield: f32,
    spawn_protection: f32,
    speed_boost: f32,
}

impl HudPlayer {
    fn effect_text(&self) -> String {
        let mut effects = Vec::new();
        if self.shield > 0.0 {
            effects.push(format!("Shield {:.0}s", self.shield));
        }
        if self.spawn_protection > 0.0 {
            effects.push("Spawn guard".to_string());
        }
        if self.speed_boost > 0.0 {
            effects.push(format!("Speed {:.0}s", self.speed_boost));
        }
        effects.join(" | ")
    }
}

#[derive(Debug, Clone, PartialEq)]
struct CampaignProgress {
    spawned: u32,
    roster_len: usize,
    destroyed: u32,
}

/// Display-relevant snapshot of a match. Built by [`refresh_hud_state`].
#[derive(Resource, Debug, Clone, PartialEq)]
struct HudState {
    mode: GameMode,
    map_name: String,
    phase: MatchPhase,
    countdown: f32,
    outcome: Option<String>,
    stage_index: usize,
    enemies_remaining: u32,
    score: u64,
    base_destroyed: bool,
    time_remaining: f32,
    score_limit: u32,
    team_scores: [u32; 2],
    local_player_id: u32,
    local_player_name: String,
    local_second_player: bool,
    online: bool,
    is_host: bool,
    rtt_ms: Option<u32>,
    master_volume: u8,
    effects_volume: u8,
    players: Vec<HudPlayer>,
    campaign_progress: Option<CampaignProgress>,
    clock_timer: f32,
    shovel_active: bool,
    shovel_timer: f32,
    shovel_warning: bool,
    toast: String,
    debug: String,
}

impl Default for HudState {
    fn default() -> Self {
        Self {
            mode: GameMode::Campaign,
            map_name: "Arena".to_string(),
            phase: MatchPhase::Lobby,
            countdown: 0.0,
            outcome: None,
            stage_index: 0,
            enemies_remaining: 0,
            score: 0,
            base_destroyed: false,
            time_remaining: 0.0,
            score_limit: 0,
            team_scores: [0, 0],
            local_player_id: 1,
            local_player_name: "Player 1".to_string(),
            local_second_player: false,
            online: false,
            is_host: false,
            rtt_ms: None,
            master_volume: 100,
            effects_volume: 100,
            players: Vec::new(),
            campaign_progress: None,
            clock_timer: 0.0,
            shovel_active: false,
            shovel_timer: 0.0,
            shovel_warning: false,
            toast: String::new(),
            debug: String::new(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct HudText {
    top_left: String,
    top_right: String,
    player_lines: String,
    center: String,
    toast: String,
    debug: String,
}

impl HudState {
    fn render(&self) -> HudText {
        let mut top_left = format!("{}\n{}", self.mode.display_name(), self.map_name);
        match self.mode {
            GameMode::Campaign => {
                top_left.push_str(&format!(
                    "\nStage {}   Enemies: {}\nScore: {}   Base: {}",
                    self.stage_index + 1,
                    self.enemies_remaining,
                    self.score,
                    if self.base_destroyed {
                        "DESTROYED"
                    } else {
                        "ALIVE"
                    }
                ));
            }
            GameMode::PvpFfa | GameMode::PvpTeams => {
                top_left.push_str(&format!(
                    "\nTime {}   Limit {} kills",
                    format_countdown(self.time_remaining),
                    self.score_limit
                ));
                if self.mode == GameMode::PvpTeams {
                    top_left.push_str(&format!(
                        "\nTeam 1 {} : {} Team 2",
                        self.team_scores[0], self.team_scores[1]
                    ));
                }
            }
        }
        if self.clock_timer > 0.0 {
            top_left.push_str(&format!(
                "\nClock freeze: {}s",
                self.clock_timer.ceil() as u32
            ));
        }
        if self.shovel_active {
            top_left.push_str(&format!(
                "\nShovel fortification: {}s{}",
                self.shovel_timer.ceil() as u32,
                if self.shovel_warning {
                    " (expiring!)"
                } else {
                    ""
                }
            ));
        }

        let mut top_right = format!("P{} {}", self.local_player_id, self.local_player_name);
        if self.local_second_player {
            top_right.push_str("\nP2 Player 2");
        }
        if self.online {
            if self.is_host {
                top_right.push_str("\nONLINE | HOST");
            } else if let Some(rtt) = self.rtt_ms {
                top_right.push_str(&format!("\nONLINE | RTT {rtt} ms"));
            } else {
                top_right.push_str("\nONLINE | RTT measuring...");
            }
        }
        top_right.push_str(&format!(
            "\nMaster {}  FX {}",
            self.master_volume, self.effects_volume
        ));
        if self.online {
            top_right.push_str("\nESC: leave (online pause unavailable)");
        } else {
            top_right.push_str("\nESC: pause");
        }

        let mut player_lines = String::new();
        for player in &self.players {
            let status = if player.eliminated {
                "ELIMINATED".to_string()
            } else if self.mode == GameMode::Campaign {
                format!("Lives {}", player.lives)
            } else {
                format!(
                    "Kills {}  Deaths {}  Score {}",
                    player.kills, player.deaths, player.score
                )
            };
            let team = if self.mode == GameMode::PvpTeams {
                format!(" [Team {}]", player.team + 1)
            } else {
                String::new()
            };
            player_lines.push_str(&format!(
                "{}#{}{}  {status}  Tier {}",
                player.name, player.id, team, player.tier
            ));
            let effects = player.effect_text();
            if !effects.is_empty() {
                player_lines.push_str("  ");
                player_lines.push_str(&effects);
            }
            player_lines.push('\n');
        }
        if let Some(progress) = self.campaign_progress.as_ref() {
            player_lines.push_str(&format!(
                "\nSpawned {}/{}  Destroyed {}",
                progress.spawned, progress.roster_len, progress.destroyed
            ));
        }

        let center = match self.phase {
            MatchPhase::Countdown => format!("{}", self.countdown.ceil().max(1.0) as u32),
            MatchPhase::StageTransition => "STAGE CLEAR".to_string(),
            MatchPhase::Results => self
                .outcome
                .clone()
                .unwrap_or_else(|| "MATCH ENDED".to_string()),
            MatchPhase::Playing | MatchPhase::Lobby => String::new(),
        };

        HudText {
            top_left,
            top_right,
            player_lines,
            center,
            toast: self.toast.clone(),
            debug: self.debug.clone(),
        }
    }
}

fn format_countdown(seconds: f32) -> String {
    let remaining = seconds.max(0.0);
    let minutes = (remaining / 60.0).floor() as u32;
    let seconds = (remaining % 60.0).floor() as u32;
    format!("{minutes}:{seconds:02}")
}

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<DebugHudVisible>()
            .init_resource::<HudState>()
            .add_systems(OnEnter(AppState::InMatch), spawn_hud)
            .add_systems(OnExit(AppState::InMatch), cleanup_hud)
            .add_systems(
                Update,
                (toggle_debug_hud, refresh_hud_state, apply_hud_text)
                    .chain()
                    .run_if(in_state(AppState::InMatch)),
            );
    }
}

fn spawn_text(parent: &mut ChildSpawnerCommands, field: HudField, node: Node, justify: Justify) {
    parent.spawn((
        Text::new(""),
        TextFont {
            font_size: FontSize::Px(16.0),
            ..default()
        },
        TextColor(Color::srgb(0.88, 0.94, 0.82)),
        TextLayout::justify(justify),
        node,
        field,
    ));
}

/// Side panels are anchored to the screen edges with percentage widths so
/// they work at 1280x720, 1920x1080, and under UI scaling.
fn hud_side_panel(left: bool) -> Node {
    let mut node = Node {
        position_type: PositionType::Absolute,
        top: px(HUD_TOP_MARGIN),
        width: percent(HUD_SIDE_WIDTH_PERCENT),
        flex_direction: FlexDirection::Column,
        row_gap: px(8),
        ..default()
    };
    if left {
        node.left = percent(HUD_EDGE_PERCENT);
    } else {
        node.right = percent(HUD_EDGE_PERCENT);
    }
    node
}

/// The center banner sits between the side panels near the top edge rather
/// than over the middle of the arena.
fn hud_center_banner() -> Node {
    Node {
        position_type: PositionType::Absolute,
        top: px(HUD_TOP_MARGIN),
        left: percent(HUD_CENTER_LEFT_PERCENT),
        width: percent(HUD_CENTER_WIDTH_PERCENT),
        justify_content: JustifyContent::Center,
        ..default()
    }
}

fn hud_toast_node() -> Node {
    Node {
        position_type: PositionType::Absolute,
        bottom: px(24),
        left: percent(HUD_TOAST_LEFT_PERCENT),
        width: percent(HUD_TOAST_WIDTH_PERCENT),
        justify_content: JustifyContent::Center,
        ..default()
    }
}

fn hud_debug_node() -> Node {
    Node {
        position_type: PositionType::Absolute,
        bottom: px(10),
        right: percent(HUD_EDGE_PERCENT),
        width: percent(HUD_DEBUG_WIDTH_PERCENT),
        ..default()
    }
}

fn spawn_hud(mut commands: Commands) {
    commands
        .spawn((
            HudRoot,
            Node {
                width: percent(100),
                height: percent(100),
                ..default()
            },
        ))
        .with_children(|root| {
            root.spawn(hud_side_panel(true)).with_children(|left| {
                spawn_text(
                    left,
                    HudField::TopLeft,
                    Node {
                        width: percent(100),
                        ..default()
                    },
                    Justify::Left,
                );
                spawn_text(
                    left,
                    HudField::Players,
                    Node {
                        width: percent(100),
                        ..default()
                    },
                    Justify::Left,
                );
            });
            root.spawn(hud_side_panel(false)).with_children(|right| {
                spawn_text(
                    right,
                    HudField::TopRight,
                    Node {
                        width: percent(100),
                        ..default()
                    },
                    Justify::Right,
                );
            });
            spawn_text(root, HudField::Center, hud_center_banner(), Justify::Center);
            spawn_text(root, HudField::Toast, hud_toast_node(), Justify::Center);
            spawn_text(root, HudField::Debug, hud_debug_node(), Justify::Left);
        });
}

fn toggle_debug_hud(keys: Res<ButtonInput<KeyCode>>, mut visible: ResMut<DebugHudVisible>) {
    if cfg!(debug_assertions) && keys.just_pressed(KeyCode::F3) {
        visible.0 = !visible.0;
    }
}

fn cleanup_hud(mut commands: Commands, roots: Query<Entity, With<HudRoot>>) {
    for root in &roots {
        commands.entity(root).despawn();
    }
}

/// Build the HUD snapshot from the current match resources. This is a plain
/// system so tests can run it in a headless Bevy app.
#[allow(clippy::too_many_arguments)]
#[allow(clippy::type_complexity)]
fn refresh_hud_state(
    state: Option<Res<MatchState>>,
    config: Option<Res<MatchConfig>>,
    registry: Option<Res<PlayerRegistry>>,
    grid: Option<Res<ArenaGrid>>,
    campaign: Option<Res<CampaignState>>,
    effects: Option<Res<ArenaEffects>>,
    settings: Res<GameSettings>,
    debug_visible: Res<DebugHudVisible>,
    host_net: Option<Res<HostNet>>,
    client_net: Option<Res<ClientNetResource>>,
    tick: Option<Res<SimTick>>,
    time: Res<Time>,
    tanks: Query<(&Tank, &tanks_core::Owner, &WorldPos)>,
    entities: Query<Entity, Or<(With<Tank>, With<Projectile>, With<tanks_core::PowerUpDrop>)>>,
    mut last_refresh: Local<f32>,
    mut hud: ResMut<HudState>,
) {
    let now = time.elapsed_secs();
    if *last_refresh > 0.0 && now - *last_refresh < 0.2 {
        return;
    }
    *last_refresh = now.max(0.001);
    let (Some(state), Some(config), Some(registry)) = (state, config, registry) else {
        *hud = HudState::default();
        return;
    };
    let map_name = grid
        .as_ref()
        .map(|grid| format!("{} | {}", grid.map_name, grid.map_id))
        .unwrap_or_else(|| "Arena".to_string());

    let enemies_remaining = campaign
        .as_ref()
        .map(|campaign| (campaign.roster.len() as u32).saturating_sub(campaign.destroyed))
        .unwrap_or(0);
    let base_destroyed =
        grid.as_ref().is_some_and(|grid| grid.base_destroyed) || state.base_destroyed;

    let active_client = client_net.as_ref().filter(|client| client.0.active);
    let local_online_id = active_client.and_then(|client| client.0.local_player_id);
    let local_name = local_online_id
        .and_then(|id| {
            registry
                .displayed()
                .find(|player| player.id == id)
                .map(|player| player.name.clone())
        })
        .unwrap_or_else(|| settings.0.sanitized_name());
    let online = host_net.as_ref().is_some_and(|host| host.active) || active_client.is_some();
    let is_host = host_net.as_ref().is_some_and(|host| host.active);
    let rtt_ms = active_client.and_then(|client| client.0.rtt_ms);

    let players = registry
        .displayed()
        .map(|player| {
            let tank = tanks
                .iter()
                .find(|(_, owner, _)| owner.player_id == player.id)
                .map(|(tank, _, _)| tank);
            HudPlayer {
                name: player.name.clone(),
                id: player.id,
                team: player.team.0,
                eliminated: player.eliminated,
                lives: player.lives,
                kills: player.kills,
                deaths: player.deaths,
                score: player.score,
                tier: tank.map_or(1, |tank| tank.tier),
                shield: tank.map_or(0.0, |tank| tank.shield),
                spawn_protection: tank.map_or(0.0, |tank| tank.spawn_protection),
                speed_boost: tank.map_or(0.0, |tank| tank.speed_boost),
            }
        })
        .collect();

    let campaign_progress = if state.mode == GameMode::Campaign {
        campaign.as_ref().map(|campaign| CampaignProgress {
            spawned: campaign.spawned,
            roster_len: campaign.roster.len(),
            destroyed: campaign.destroyed,
        })
    } else {
        None
    };

    let (clock_timer, shovel_active, shovel_timer, shovel_warning) =
        effects
            .as_ref()
            .map_or((0.0, false, 0.0, false), |effects| {
                (
                    effects.clock_timer,
                    effects.shovel_active,
                    effects.shovel_timer,
                    effects.shovel_warning,
                )
            });

    let debug = if cfg!(debug_assertions) && debug_visible.0 {
        let tick = tick.as_ref().map_or(0, |tick| tick.0);
        let local = tanks
            .iter()
            .find(|(tank, _owner, _pos)| tank.local_slot.is_some() && tank.alive)
            .map(|(tank, owner, pos)| {
                format!(
                    "{}#{} pos({:.0},{:.0}) tier {} hp {}",
                    owner.name, owner.player_id, pos.0.x, pos.0.y, tank.tier, tank.hp
                )
            })
            .unwrap_or_else(|| "no local tank".to_string());
        format!(
            "F3 DEBUG\ntick {tick}  fps {:.0}\nphase {:?}\ntanks {}  entities {}\n{}",
            1.0 / time.delta_secs().max(0.0001),
            state.phase,
            tanks.iter().filter(|(tank, _, _)| tank.alive).count(),
            entities.iter().count(),
            local
        )
    } else {
        String::new()
    };

    let next = HudState {
        mode: config.mode,
        map_name,
        phase: state.phase,
        countdown: state.countdown,
        outcome: state.outcome.as_ref().map(|outcome| outcome.display()),
        stage_index: state.stage_index,
        enemies_remaining,
        score: state.score,
        base_destroyed,
        time_remaining: (config.time_limit_seconds() - state.round_elapsed).max(0.0),
        score_limit: config.score_limit,
        team_scores: state.team_scores,
        local_player_id: local_online_id.unwrap_or(1),
        local_player_name: local_name,
        local_second_player: config.local_players >= 2,
        online,
        is_host,
        rtt_ms,
        master_volume: settings.0.master_volume,
        effects_volume: settings.0.effects_volume,
        players,
        campaign_progress,
        clock_timer,
        shovel_active,
        shovel_timer,
        shovel_warning,
        // The global UI toast is visible in-match as well; keeping a second
        // copy here would render the same message twice.
        toast: String::new(),
        debug,
    };
    if *hud != next {
        *hud = next;
    }
}

fn apply_hud_text(
    time: Res<Time>,
    hud: Res<HudState>,
    mut texts: Query<(&HudField, &mut Text)>,
    mut last_update: Local<f32>,
) {
    let now = time.elapsed_secs();
    if !hud.is_changed() || now - *last_update < 0.2 {
        return;
    }
    *last_update = now;
    let rendered = hud.render();
    for (field, mut text) in &mut texts {
        let next = match field {
            HudField::TopLeft => &rendered.top_left,
            HudField::TopRight => &rendered.top_right,
            HudField::Players => &rendered.player_lines,
            HudField::Center => &rendered.center,
            HudField::Toast => &rendered.toast,
            HudField::Debug => &rendered.debug,
        };
        if text.0 != *next {
            text.0.clone_from(next);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resources::ToastState;
    use bevy::prelude::MinimalPlugins;
    use tanks_core::{Owner, PlayerInfo, TankKind, Team};
    use tanks_net::ClientNet;

    use crate::settings::Settings;

    fn player(
        id: u32,
        name: &str,
        team: u8,
        lives: u8,
        kills: u32,
        deaths: u32,
        score: u64,
    ) -> PlayerInfo {
        PlayerInfo {
            id,
            name: name.to_string(),
            team: Team(team),
            is_bot: false,
            is_campaign_enemy: false,
            local_slot: Some((id - 1) as u8),
            lives,
            eliminated: false,
            score,
            kills,
            deaths,
        }
    }

    fn campaign_state(roster: Vec<TankKind>) -> CampaignState {
        CampaignState {
            roster,
            spawned: 2,
            destroyed: 1,
            ..Default::default()
        }
    }

    fn hud_app(
        config: MatchConfig,
        state: MatchState,
        registry: PlayerRegistry,
        campaign: Option<CampaignState>,
        effects: ArenaEffects,
    ) -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(config)
            .insert_resource(state)
            .insert_resource(registry)
            .insert_resource(effects)
            .insert_resource(GameSettings(Settings::default()))
            .insert_resource(ToastState::default())
            .insert_resource(DebugHudVisible::default())
            .init_resource::<HudState>()
            .add_systems(Update, refresh_hud_state);
        if let Some(campaign) = campaign {
            app.insert_resource(campaign);
        }
        app
    }

    fn spawn_player_tank(app: &mut App, id: u32, name: &str, team: u8) -> Entity {
        let mut tank = Tank::new(TankKind::Player);
        tank.tier = 3;
        tank.shield = 5.0;
        app.world_mut()
            .spawn((
                tank,
                Owner {
                    player_id: id,
                    team: Team(team),
                    name: name.to_string(),
                },
                WorldPos::default(),
            ))
            .id()
    }

    fn refresh(app: &mut App) -> HudState {
        app.update();
        app.world().resource::<HudState>().clone()
    }

    #[test]
    fn campaign_hud_shows_stage_enemies_score_lives_tier_and_base() {
        let config = MatchConfig {
            mode: GameMode::Campaign,
            local_players: 2,
            ..Default::default()
        };
        let mut state = MatchState::new(&config, 7);
        state.phase = MatchPhase::Playing;
        state.stage_index = 2;
        state.score = 1234;
        let mut registry = PlayerRegistry::default();
        registry.players.push(player(1, "Ada", 0, 2, 4, 1, 600));
        registry.players.push(player(2, "Bob", 0, 3, 1, 2, 300));
        let campaign = campaign_state(vec![TankKind::Basic; 4]);
        let mut app = hud_app(
            config,
            state,
            registry,
            Some(campaign),
            ArenaEffects::default(),
        );
        spawn_player_tank(&mut app, 1, "Ada", 0);
        let hud = refresh(&mut app);

        assert_eq!(hud.mode, GameMode::Campaign);
        assert_eq!(hud.enemies_remaining, 3);
        let text = hud.render();
        assert!(text.top_left.contains("Campaign Co-op"));
        assert!(text.top_left.contains("Stage 3   Enemies: 3"));
        assert!(text.top_left.contains("Score: 1234   Base: ALIVE"));
        assert!(text.top_right.contains("P1 Player"));
        assert!(text.top_right.contains("P2 Player 2"));
        assert!(
            text.player_lines
                .contains("Ada#1  Lives 2  Tier 3  Shield 5s")
        );
        assert!(text.player_lines.contains("Bob#2  Lives 3  Tier 1"));
        assert!(text.player_lines.contains("Spawned 2/4  Destroyed 1"));
        assert!(text.center.is_empty());
    }

    #[test]
    fn pvp_ffa_hud_shows_time_limit_and_per_player_score() {
        let config = MatchConfig {
            mode: GameMode::PvpFfa,
            local_players: 1,
            bots: 1,
            score_limit: 10,
            time_limit_secs: 5,
            ..Default::default()
        };
        let mut state = MatchState::new(&config, 7);
        state.phase = MatchPhase::Playing;
        state.round_elapsed = 65.0;
        let mut registry = PlayerRegistry::default();
        registry.players.push(player(1, "Ada", 1, 3, 2, 1, 40));
        registry.players.push(player(2, "Bot", 2, 3, 1, 2, 20));
        let mut app = hud_app(config, state, registry, None, ArenaEffects::default());
        spawn_player_tank(&mut app, 1, "Ada", 1);
        let text = refresh(&mut app).render();

        assert!(text.top_left.contains("PvP Free-for-All"));
        assert!(text.top_left.contains("Time 3:55   Limit 10 kills"));
        assert!(!text.top_left.contains("Team 1"));
        assert!(
            text.player_lines
                .contains("Ada#1  Kills 2  Deaths 1  Score 40  Tier 3")
        );
        assert!(
            text.player_lines
                .contains("Bot#2  Kills 1  Deaths 2  Score 20  Tier 1")
        );
    }

    #[test]
    fn team_battle_hud_shows_team_labels_and_totals() {
        let config = MatchConfig {
            mode: GameMode::PvpTeams,
            local_players: 2,
            score_limit: 20,
            time_limit_secs: 5,
            ..Default::default()
        };
        let mut state = MatchState::new(&config, 7);
        state.phase = MatchPhase::Playing;
        state.team_scores = [3, 5];
        let mut registry = PlayerRegistry::default();
        registry.players.push(player(1, "Ada", 0, 3, 2, 1, 30));
        registry.players.push(player(2, "Bob", 1, 3, 4, 2, 50));
        let mut app = hud_app(config, state, registry, None, ArenaEffects::default());
        let text = refresh(&mut app).render();

        assert!(text.top_left.contains("Team 1 3 : 5 Team 2"));
        assert!(text.player_lines.contains("Ada#1 [Team 1]"));
        assert!(text.player_lines.contains("Bob#2 [Team 2]"));
        assert!(text.player_lines.contains("Score 30"));
        assert!(text.player_lines.contains("Score 50"));
    }

    #[test]
    fn online_hud_shows_connection_and_rtt() {
        let config = MatchConfig {
            mode: GameMode::PvpFfa,
            local_players: 1,
            time_limit_secs: 5,
            ..Default::default()
        };
        let mut state = MatchState::new(&config, 7);
        state.phase = MatchPhase::Playing;
        let mut registry = PlayerRegistry::default();
        registry.players.push(player(7, "Ada", 1, 3, 0, 0, 0));
        let mut app = hud_app(config, state, registry, None, ArenaEffects::default());
        app.insert_resource(ClientNetResource(ClientNet {
            active: true,
            local_player_id: Some(7),
            rtt_ms: Some(42),
            ..Default::default()
        }));
        let text = refresh(&mut app).render();

        assert!(text.top_right.contains("P7 Ada"));
        assert!(text.top_right.contains("ONLINE | RTT 42 ms"));
        assert!(
            text.top_right
                .contains("ESC: leave (online pause unavailable)")
        );
    }

    #[test]
    fn online_hud_marks_missing_rtt_as_measuring() {
        let config = MatchConfig {
            mode: GameMode::PvpFfa,
            local_players: 1,
            time_limit_secs: 5,
            ..Default::default()
        };
        let mut state = MatchState::new(&config, 7);
        state.phase = MatchPhase::Playing;
        let mut registry = PlayerRegistry::default();
        registry.players.push(player(7, "Ada", 1, 3, 0, 0, 0));
        let mut app = hud_app(config, state, registry, None, ArenaEffects::default());
        app.insert_resource(ClientNetResource(ClientNet {
            active: true,
            local_player_id: Some(7),
            rtt_ms: None,
            ..Default::default()
        }));
        let text = refresh(&mut app).render();

        assert!(text.top_right.contains("ONLINE | RTT measuring..."));
    }

    #[test]
    fn hud_shows_global_clock_and_shovel_effects_with_warning() {
        let config = MatchConfig {
            mode: GameMode::Campaign,
            ..Default::default()
        };
        let mut state = MatchState::new(&config, 7);
        state.phase = MatchPhase::Playing;
        let registry = PlayerRegistry::default();
        let effects = ArenaEffects {
            clock_timer: 8.0,
            shovel_timer: 2.0,
            shovel_active: true,
            shovel_warning: true,
            ..Default::default()
        };
        let mut app = hud_app(config, state, registry, None, effects);
        let hud = refresh(&mut app);
        let text = hud.render();

        assert!(hud.shovel_warning);
        assert!(text.top_left.contains("Clock freeze: 8s"));
        assert!(
            text.top_left
                .contains("Shovel fortification: 2s (expiring!)")
        );
    }

    #[test]
    fn hud_does_not_warn_while_shovel_has_time_left() {
        let config = MatchConfig {
            mode: GameMode::Campaign,
            ..Default::default()
        };
        let mut state = MatchState::new(&config, 7);
        state.phase = MatchPhase::Playing;
        let effects = ArenaEffects {
            shovel_timer: 12.0,
            shovel_active: true,
            ..Default::default()
        };
        let mut app = hud_app(config, state, PlayerRegistry::default(), None, effects);
        let hud = refresh(&mut app);
        let text = hud.render();

        assert!(!hud.shovel_warning);
        assert!(text.top_left.contains("Shovel fortification: 12s"));
        assert!(!text.top_left.contains("(expiring!)"));
    }

    #[test]
    fn countdown_and_results_use_the_center_banner() {
        let config = MatchConfig::default();
        let mut state = MatchState::new(&config, 7);
        state.phase = MatchPhase::Countdown;
        state.countdown = 2.2;
        let mut app = hud_app(
            config.clone(),
            state,
            PlayerRegistry::default(),
            None,
            ArenaEffects::default(),
        );
        assert_eq!(refresh(&mut app).render().center, "3");

        let mut state = MatchState::new(&config, 7);
        state.phase = MatchPhase::Results;
        state.outcome = Some(tanks_core::MatchOutcome::Victory);
        let mut app = hud_app(
            config,
            state,
            PlayerRegistry::default(),
            None,
            ArenaEffects::default(),
        );
        assert_eq!(refresh(&mut app).render().center, "VICTORY");
    }

    #[test]
    fn hud_layout_keeps_panels_at_edges_and_center_clear() {
        let left = hud_side_panel(true);
        let right = hud_side_panel(false);
        let center = hud_center_banner();

        assert_eq!(left.left, percent(HUD_EDGE_PERCENT));
        assert_eq!(right.right, percent(HUD_EDGE_PERCENT));
        assert_eq!(left.top, px(HUD_TOP_MARGIN));
        assert_eq!(center.left, percent(HUD_CENTER_LEFT_PERCENT));
        assert_eq!(center.width, percent(HUD_CENTER_WIDTH_PERCENT));
        assert!(matches!(
            left.width,
            Val::Percent(width) if width <= 30.0
        ));
        assert!(matches!(
            right.width,
            Val::Percent(width) if width <= 30.0
        ));

        let left_edge = HUD_EDGE_PERCENT + HUD_SIDE_WIDTH_PERCENT;
        let right_edge = 100.0 - HUD_EDGE_PERCENT - HUD_SIDE_WIDTH_PERCENT;
        let center_edge = HUD_CENTER_LEFT_PERCENT + HUD_CENTER_WIDTH_PERCENT;
        assert!(left_edge <= HUD_CENTER_LEFT_PERCENT);
        assert!(center_edge <= right_edge);
        assert_eq!(
            HUD_CENTER_LEFT_PERCENT * 2.0 + HUD_CENTER_WIDTH_PERCENT,
            100.0,
            "the center banner is horizontally centered"
        );
        for window_width in [1280.0_f32, 1920.0] {
            let side_right = window_width * left_edge / 100.0;
            let center_left = window_width * HUD_CENTER_LEFT_PERCENT / 100.0;
            let center_right = window_width * center_edge / 100.0;
            let side_left = window_width * right_edge / 100.0;
            assert!(
                side_right < center_left,
                "left side panel at {window_width}px"
            );
            assert!(
                center_right < side_left,
                "right side panel at {window_width}px"
            );
            let center_midpoint = (center_left + center_right) / 2.0;
            assert!((center_midpoint - window_width / 2.0).abs() < 0.01);
        }

        let toast = hud_toast_node();
        assert_eq!(toast.left, percent(HUD_TOAST_LEFT_PERCENT));
        assert_eq!(toast.width, percent(HUD_TOAST_WIDTH_PERCENT));
        assert_eq!(toast.bottom, px(24.0));
        let debug = hud_debug_node();
        assert_eq!(debug.right, percent(HUD_EDGE_PERCENT));
        let Val::Percent(toast_left) = toast.left else {
            panic!("toast is positioned with a percentage");
        };
        let Val::Percent(toast_width) = toast.width else {
            panic!("toast has a percentage width");
        };
        let Val::Percent(debug_edge) = debug.right else {
            panic!("debug panel is anchored with a percentage");
        };
        let Val::Percent(debug_width) = debug.width else {
            panic!("debug panel has a percentage width");
        };
        assert!(
            debug_width <= 30.0 && toast_left + toast_width < 100.0 - debug_edge - debug_width,
            "bottom toast and debug overlay must not overlap"
        );
    }
}
