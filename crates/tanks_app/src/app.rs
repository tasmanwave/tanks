//! Application composition and match lifecycle.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::highscores::HighScoreEntry;
use crate::persistence::{load_high_scores, load_settings, save_high_scores, save_settings};
use crate::settings::WindowMode;
use bevy::asset::AssetPlugin;
use bevy::image::ImagePlugin;
use bevy::prelude::*;
use bevy::window::{PresentMode, WindowMode as BevyWindowMode, WindowResolution};
use clap::Parser;
use tanks_core::{
    MatchConfig, MatchPhase, MatchState, PlayerRegistry, SimulationAuthority, SimulationPaused,
    begin_match_with_score, clear_match,
};

use crate::assets::{AudioAssets, load_bot_profiles, load_content};
use crate::audio::GameAudioPlugin;
use crate::hud::HudPlugin;
use crate::input::InputPlugin;
use crate::render::{GameRenderPlugin, SpriteAssets};
use crate::resources::{
    AutoNet, AutoStart, ConfigPaths, GameSettings, HighScoresState, LastMatchConfig, PauseState,
    PendingMatch, PendingMatchRequest, ResultsState, StartupWarning, ToastState,
};
use crate::states::AppState;
use crate::ui::{RestartRequest, UiPlugin};
use tanks_net::{
    ClientNetResource, HostNet, NetCommand, NetCommands, NetEvent, NetPlugin, NetSimLatency,
};

#[derive(Debug, Parser, Default)]
struct Cli {
    /// Start a local campaign immediately (development/debug shortcut).
    #[arg(long)]
    campaign: bool,
    /// Start a local PvP match immediately (development/debug shortcut).
    #[arg(long)]
    pvp: bool,
    /// Campaign starting stage, 0-4.
    #[arg(long, default_value_t = 0)]
    stage: usize,
    /// Number of local players.
    #[arg(long, default_value_t = 1)]
    players: u8,
    /// Number of PvP bots, 0-3.
    #[arg(long, default_value_t = 0)]
    bots: u8,
    /// PvP arena index for --pvp/--host, 0-1.
    #[arg(long, default_value_t = 0)]
    arena: usize,
    /// Use PvP Team Battle instead of free-for-all.
    #[arg(long)]
    teams: bool,
    /// Bot difficulty: easy, normal, or hard.
    #[arg(long, default_value = "normal")]
    difficulty: String,
    /// PvP score limit (1-50).
    #[arg(long, default_value_t = 10)]
    score_limit: u32,
    /// PvP time limit in minutes (1-30).
    #[arg(long, default_value_t = 5)]
    time_limit: u32,
    /// Host a network game on this UDP port (network milestone).
    #[arg(long)]
    host: Option<u16>,
    /// Join a host at addr:port (network milestone).
    #[arg(long)]
    connect: Option<String>,
    /// Simulate an approximate round-trip latency in milliseconds.
    #[arg(long, default_value_t = 0)]
    simulate_latency: u64,
    /// Drive local campaign players with the QA autoplay controller.
    #[arg(long)]
    autoplay: bool,
    /// Log frame-time percentiles every five seconds.
    #[arg(long)]
    fps_log: bool,
    /// Test/QA helper: auto-ready clients and auto-start the host match.
    #[arg(long)]
    auto_net: bool,
    /// Test/QA helper: autoplay guard macro cell, e.g. `6,2`.
    #[arg(long)]
    guard: Option<String>,
    /// Test/QA helper: semicolon-separated guard cells for stages 1-5.
    #[arg(long)]
    guard_list: Option<String>,
    /// Test/QA helper: deterministic match seed.
    #[arg(long)]
    seed: Option<u64>,
}

#[derive(Resource, Default)]
struct FrameLog {
    enabled: bool,
    elapsed: f32,
    samples: Vec<f32>,
}

fn log_frame_times(time: Res<Time<Real>>, mut log: ResMut<FrameLog>) {
    if !log.enabled {
        return;
    }
    log.elapsed += time.delta_secs();
    log.samples.push(time.delta_secs() * 1000.0);
    if log.elapsed < 5.0 {
        return;
    }
    let mut sorted = log.samples.clone();
    sorted.sort_by(f32::total_cmp);
    let percentile = |fraction: f32| {
        let index = ((sorted.len().saturating_sub(1)) as f32 * fraction).round() as usize;
        sorted[index]
    };
    let average = sorted.iter().sum::<f32>() / sorted.len().max(1) as f32;
    info!(
        "frame-time 5s: samples={} avg={average:.2}ms p50={:.2}ms p95={:.2}ms p99={:.2}ms min={:.2}ms max={:.2}ms",
        sorted.len(),
        percentile(0.50),
        percentile(0.95),
        percentile(0.99),
        sorted.first().copied().unwrap_or(0.0),
        sorted.last().copied().unwrap_or(0.0),
    );
    log.elapsed = 0.0;
    log.samples.clear();
}

pub fn run() {
    let cli = Cli::parse();
    let paths = config_paths();
    let settings_load = load_settings(&paths.dir);
    let score_load = load_high_scores(&paths.dir);
    let mut warnings = Vec::new();
    if let Some(warning) = settings_load.warning.clone() {
        warnings.push(warning);
    }
    if let Some(warning) = score_load.warning.clone() {
        warnings.push(warning);
    }
    let warning = (!warnings.is_empty()).then(|| warnings.join(" "));
    let settings = settings_load.settings.clone();
    let difficulty = match cli.difficulty.to_ascii_lowercase().as_str() {
        "easy" => tanks_core::Difficulty::Easy,
        "hard" => tanks_core::Difficulty::Hard,
        _ => tanks_core::Difficulty::Normal,
    };
    let network = cli.host.is_some() || cli.connect.is_some();
    let auto = if network {
        None
    } else if cli.campaign {
        Some(PendingMatchRequest {
            config: MatchConfig {
                mode: tanks_core::GameMode::Campaign,
                stage_index: cli.stage.min(4),
                local_players: cli.players.clamp(1, 2),
                difficulty,
                ..Default::default()
            },
            names: if cli.players >= 2 {
                vec![settings.sanitized_name(), "Player 2".into()]
            } else {
                vec![settings.sanitized_name()]
            },
            initial_score: 0,
            online: false,
        })
    } else if cli.pvp {
        Some(PendingMatchRequest {
            config: MatchConfig {
                mode: if cli.teams {
                    tanks_core::GameMode::PvpTeams
                } else {
                    tanks_core::GameMode::PvpFfa
                },
                arena_index: cli.arena.min(1),
                local_players: cli.players.clamp(1, 2),
                bots: cli.bots.min(3),
                difficulty,
                score_limit: cli.score_limit.clamp(1, 50),
                time_limit_secs: cli.time_limit.clamp(1, 30),
                ..Default::default()
            },
            names: if cli.players >= 2 {
                vec![settings.sanitized_name(), "Player 2".into()]
            } else {
                vec![settings.sanitized_name()]
            },
            initial_score: 0,
            online: false,
        })
    } else {
        None
    };
    let auto_net = if let Some(port) = cli.host {
        let config = if cli.pvp {
            MatchConfig {
                mode: if cli.teams {
                    tanks_core::GameMode::PvpTeams
                } else {
                    tanks_core::GameMode::PvpFfa
                },
                arena_index: cli.arena.min(1),
                local_players: 1,
                bots: cli.bots.min(3),
                difficulty,
                score_limit: cli.score_limit.clamp(1, 50),
                time_limit_secs: cli.time_limit.clamp(1, 30),
                ..Default::default()
            }
        } else {
            MatchConfig {
                mode: tanks_core::GameMode::Campaign,
                stage_index: cli.stage.min(4),
                local_players: 1,
                difficulty,
                ..Default::default()
            }
        };
        AutoNet {
            host: Some((port, config)),
            join: None,
        }
    } else if let Some(endpoint) = cli.connect.as_ref() {
        AutoNet {
            host: None,
            join: endpoint.parse().ok(),
        }
    } else {
        AutoNet::default()
    };

    let content = load_content();
    let mut app = App::new();
    if let Some(catalog) = content.catalog.clone() {
        app.insert_resource(catalog);
    }
    app.insert_resource(content)
        .insert_resource(ClearColor(Color::srgb(0.03, 0.045, 0.035)))
        .add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: "TANKS".into(),
                        // Render at native logical pixels; on HiDPI displays the
                        // OS scale factor would otherwise quadruple fill cost.
                        resolution: WindowResolution::new(1280, 720)
                            .with_scale_factor_override(1.0),
                        resizable: true,
                        present_mode: PresentMode::Fifo,
                        mode: match settings.window_mode {
                            WindowMode::Windowed => BevyWindowMode::Windowed,
                            WindowMode::BorderlessFullscreen => {
                                BevyWindowMode::BorderlessFullscreen(
                                    bevy::window::MonitorSelection::Primary,
                                )
                            }
                        },
                        ..default()
                    }),
                    ..default()
                })
                .set(ImagePlugin::default_nearest())
                .set(AssetPlugin {
                    file_path: crate::assets::assets_dir().to_string_lossy().into_owned(),
                    ..default()
                }),
        )
        .init_state::<AppState>()
        .add_plugins((
            tanks_core::SimPlugin,
            NetPlugin,
            GameRenderPlugin,
            InputPlugin,
            UiPlugin,
            HudPlugin,
            GameAudioPlugin,
        ))
        .insert_resource(ConfigPaths {
            dir: paths.dir.clone(),
        })
        .insert_resource(GameSettings(settings))
        .insert_resource(NetSimLatency(cli.simulate_latency))
        .insert_resource(HighScoresState(score_load.high_scores))
        .insert_resource(StartupWarning(warning))
        .insert_resource(PendingMatch::default())
        .insert_resource(LastMatchConfig::default())
        .insert_resource(PauseState::default())
        .insert_resource(ResultsState::default())
        .insert_resource(ToastState::default())
        .insert_resource(AutoStart(auto))
        .insert_resource(crate::resources::AutoplayEnabled(cli.autoplay))
        .insert_resource(crate::resources::AutoNetFlow(cli.auto_net))
        .insert_resource(crate::resources::AutoplayGuard(
            cli.guard.as_deref().and_then(parse_guard),
        ))
        .insert_resource(crate::resources::AutoplayGuards(
            cli.guard_list
                .as_deref()
                .map(|value| value.split(';').filter_map(parse_guard).collect())
                .unwrap_or_default(),
        ))
        .insert_resource(crate::resources::MatchSeed(cli.seed))
        .insert_resource(FrameLog {
            enabled: cli.fps_log,
            ..default()
        })
        .insert_resource(auto_net)
        .insert_resource(load_bot_profiles())
        .add_systems(Startup, (setup_assets, initial_state.after(setup_assets)))
        .add_systems(OnEnter(AppState::InMatch), start_match_on_enter)
        .add_systems(OnEnter(AppState::MainMenu), (leave_match, leave_network))
        .add_systems(OnEnter(AppState::Results), record_results)
        .add_systems(
            Update,
            (
                transition_to_results,
                pause_hotkey,
                restart_hotkey,
                host_kick_hotkey,
                tick_toast,
                handle_net_events,
                auto_net_flow,
            ),
        )
        .add_systems(Update, (apply_restart, log_frame_times));
    #[cfg(debug_assertions)]
    app.add_systems(Update, debug_stage_skip);
    app.run();
}

#[cfg(debug_assertions)]
fn debug_stage_skip(
    keys: Res<ButtonInput<KeyCode>>,
    state: Option<Res<MatchState>>,
    campaign: Option<ResMut<tanks_core::CampaignState>>,
) {
    let (Some(state), Some(mut campaign)) = (state, campaign) else {
        return;
    };
    if state.mode == tanks_core::GameMode::Campaign
        && state.phase == MatchPhase::Playing
        && keys.just_pressed(KeyCode::F2)
    {
        campaign.spawned = campaign.roster.len() as u32;
        campaign.destroyed = campaign.spawned;
    }
}

fn auto_net_flow(
    time: Res<Time>,
    enabled: Res<crate::resources::AutoNetFlow>,
    client: Option<Res<ClientNetResource>>,
    host: Option<Res<HostNet>>,
    mut commands: ResMut<NetCommands>,
    mut last_ready: Local<f32>,
) {
    if !enabled.0 {
        return;
    }
    if let Some(client) = client
        && client.0.active
        && let Some(lobby) = client.0.lobby.as_ref()
        && let Some(local) = lobby
            .players
            .iter()
            .find(|player| Some(player.id) == client.0.local_player_id)
        && !local.ready
        && time.elapsed_secs() - *last_ready >= 0.5
    {
        *last_ready = time.elapsed_secs();
        commands.0.push(NetCommand::SetReady(true));
    }
    if let Some(host) = host
        && host.active
        && !host.match_started
        && host
            .players
            .iter()
            .filter(|player| player.connected)
            .count()
            >= 2
        && host
            .players
            .iter()
            .filter(|player| player.connected)
            .all(|player| player.ready)
    {
        commands.0.push(NetCommand::StartMatch);
    }
}

fn handle_net_events(
    mut events: MessageReader<NetEvent>,
    mut next: ResMut<NextState<AppState>>,
    mut toast: ResMut<ToastState>,
    config: Option<Res<MatchConfig>>,
    mut last: ResMut<LastMatchConfig>,
) {
    for event in events.read() {
        match event {
            NetEvent::HostMatchStarted => {
                info!("host match started");
                if let Some(config) = config.as_ref() {
                    last.0 = Some((**config).clone());
                }
                next.set(AppState::InMatch);
            }
            NetEvent::ClientMatchStarted => {
                info!("client match started");
                if let Some(config) = config.as_ref() {
                    last.0 = Some((**config).clone());
                }
                next.set(AppState::InMatch);
            }
            NetEvent::ClientJoinedLobby => {
                info!("client joined lobby");
                next.set(AppState::Lobby);
            }
            NetEvent::LobbyUpdated => {}
            NetEvent::ClientJoinFailed(reason) => {
                toast.show(format!("Could not join: {reason}"));
            }
            NetEvent::ClientDisconnected(reason) => {
                toast.show(format!("Disconnected: {reason}"));
                next.set(AppState::MainMenu);
            }
            NetEvent::ClientKicked(reason) => {
                toast.show(format!("Removed from session: {reason}"));
                next.set(AppState::MainMenu);
            }
            NetEvent::SessionNotice(reason) => {
                toast.show(reason.clone());
            }
        }
    }
}

fn leave_network(
    host: Option<Res<HostNet>>,
    client: Option<Res<ClientNetResource>>,
    mut commands: ResMut<NetCommands>,
) {
    let active = host.as_ref().is_some_and(|host| host.active)
        || client.as_ref().is_some_and(|client| client.0.active);
    if active {
        commands.0.push(NetCommand::Leave);
    }
}

fn parse_guard(value: &str) -> Option<bevy::math::IVec2> {
    let value = value.trim();
    let (x, y) = value.split_once(',')?;
    Some(bevy::math::IVec2::new(x.parse().ok()?, y.parse().ok()?))
}

fn config_paths() -> ConfigPaths {
    let dir = directories::ProjectDirs::from("io", "gpiskun", "tanks")
        .map(|dirs| dirs.config_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    ConfigPaths { dir }
}

fn setup_assets(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    settings: Res<GameSettings>,
    mut windows: Query<&mut Window>,
    mut ui_scale: ResMut<UiScale>,
) {
    ui_scale.0 = settings.0.ui_scale;
    commands.insert_resource(SpriteAssets::load(&asset_server));
    commands.insert_resource(AudioAssets::load(&asset_server));
    if let Ok(mut window) = windows.single_mut() {
        window.mode = match settings.0.window_mode {
            WindowMode::Windowed => BevyWindowMode::Windowed,
            WindowMode::BorderlessFullscreen => {
                BevyWindowMode::BorderlessFullscreen(bevy::window::MonitorSelection::Primary)
            }
        };
    }
}

fn initial_state(
    auto: Res<AutoStart>,
    auto_net: Res<AutoNet>,
    settings: Res<GameSettings>,
    mut pending: ResMut<PendingMatch>,
    mut net: ResMut<NetCommands>,
    mut next: ResMut<NextState<AppState>>,
) {
    if let Some(request) = auto.0.clone() {
        pending.0 = Some(request);
        next.set(AppState::InMatch);
    } else if let Some((port, config)) = auto_net.host.clone() {
        net.0.push(NetCommand::Host {
            port,
            config,
            name: settings.0.sanitized_name(),
        });
        next.set(AppState::Lobby);
    } else if let Some(endpoint) = auto_net.join {
        net.0.push(NetCommand::Join {
            endpoint,
            name: settings.0.sanitized_name(),
        });
        next.set(AppState::Join);
    } else {
        next.set(AppState::MainMenu);
    }
}

fn seed() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos() as u64)
        .unwrap_or(0x5EED_1234_ABCD)
}

fn start_match_on_enter(world: &mut World) {
    let was_paused = world
        .get_resource::<SimulationPaused>()
        .is_some_and(|paused| paused.0);
    let online = world
        .get_resource::<HostNet>()
        .is_some_and(|host| host.active)
        || world
            .get_resource::<ClientNetResource>()
            .is_some_and(|client| client.0.active);
    let request = world.resource_mut::<PendingMatch>().0.take();
    let Some(request) = request else {
        if !was_paused {
            *world.resource_mut::<PauseState>() = PauseState {
                online,
                ..Default::default()
            };
        } else {
            world.resource_mut::<PauseState>().online = online;
        }
        return;
    };
    *world.resource_mut::<ResultsState>() = ResultsState::default();
    *world.resource_mut::<SimulationPaused>() = SimulationPaused(false);
    *world.resource_mut::<PauseState>() = PauseState {
        online: request.online,
        ..Default::default()
    };
    let match_seed = world
        .get_resource::<crate::resources::MatchSeed>()
        .and_then(|seed| seed.0)
        .unwrap_or_else(seed);
    let result = begin_match_with_score(
        world,
        request.config.clone(),
        request.names.clone(),
        match_seed,
        request.initial_score,
    );
    if let Err(error) = result {
        error!("failed to start match: {error}");
        world
            .resource_mut::<ToastState>()
            .show(format!("Could not start match: {error}"));
        world
            .resource_mut::<NextState<AppState>>()
            .set(AppState::MainMenu);
        return;
    }
    world.insert_resource(LastMatchConfig(Some(request.config)));
}

fn transition_to_results(
    state: Res<State<AppState>>,
    core_state: Option<Res<MatchState>>,
    mut next: ResMut<NextState<AppState>>,
) {
    if state.get() == &AppState::InMatch
        && core_state
            .as_ref()
            .is_some_and(|state| state.phase == MatchPhase::Results)
    {
        next.set(AppState::Results);
    }
}

fn pause_hotkey(
    keys: Res<ButtonInput<KeyCode>>,
    state: Res<State<AppState>>,
    mut pause: ResMut<PauseState>,
    mut paused: ResMut<SimulationPaused>,
    mut toast: ResMut<ToastState>,
) {
    if state.get() != &AppState::InMatch || !keys.just_pressed(KeyCode::Escape) {
        return;
    }
    if pause.online {
        pause.open = !pause.open;
        pause.confirm_restart = false;
        paused.0 = false;
        if pause.open {
            toast.show("Online matches cannot be paused.");
        }
        return;
    }
    pause.open = !pause.open;
    pause.confirm_restart = false;
    paused.0 = pause.open;
}

fn host_kick_hotkey(
    keys: Res<ButtonInput<KeyCode>>,
    state: Res<State<AppState>>,
    host: Option<Res<HostNet>>,
    mut net: ResMut<NetCommands>,
    mut toast: ResMut<ToastState>,
) {
    if state.get() != &AppState::InMatch || !keys.just_pressed(KeyCode::F8) {
        return;
    }
    let Some(host) = host else {
        return;
    };
    let Some(player) = host
        .players
        .iter()
        .rev()
        .find(|player| player.connected && !player.is_host)
    else {
        toast.show("No connected client to kick");
        return;
    };
    net.0.push(NetCommand::Kick(player.id));
    toast.show(format!("Kicked {}", player.name));
}

fn restart_hotkey(
    keys: Res<ButtonInput<KeyCode>>,
    state: Res<State<AppState>>,
    mut pause: ResMut<PauseState>,
    mut paused: ResMut<SimulationPaused>,
) {
    if state.get() != &AppState::InMatch {
        return;
    }
    if keys.just_pressed(KeyCode::KeyR) && pause.open {
        pause.confirm_restart = true;
    }
    if keys.just_pressed(KeyCode::Escape) && pause.confirm_restart {
        pause.confirm_restart = false;
        paused.0 = pause.open;
    }
}

fn apply_restart(world: &mut World) {
    let requested = world
        .get_resource::<RestartRequest>()
        .is_some_and(|request| request.0);
    if !requested {
        return;
    }
    world.resource_mut::<RestartRequest>().0 = false;
    let Some(config) = world
        .get_resource::<LastMatchConfig>()
        .and_then(|config| config.0.clone())
    else {
        return;
    };
    let score = if config.mode == tanks_core::GameMode::Campaign {
        world
            .get_resource::<MatchState>()
            .map(|state| state.stage_start_score)
            .unwrap_or(0)
    } else {
        0
    };
    let player_count = config.local_players;
    let mut names = vec![
        world
            .get_resource::<GameSettings>()
            .map(|settings| settings.0.sanitized_name())
            .unwrap_or_else(|| "Player".to_string()),
    ];
    if player_count >= 2 {
        names.push("Player 2".to_string());
    }
    if let Err(error) = begin_match_with_score(world, config, names, seed(), score) {
        world
            .resource_mut::<ToastState>()
            .show(format!("Could not restart: {error}"));
        world
            .resource_mut::<NextState<AppState>>()
            .set(AppState::MainMenu);
        return;
    }
    *world.resource_mut::<SimulationPaused>() = SimulationPaused(false);
    *world.resource_mut::<PauseState>() = PauseState::default();
}

fn tick_toast(time: Res<Time>, mut toast: ResMut<ToastState>) {
    if toast.message.is_some() {
        toast.timer -= time.delta_secs();
        if toast.timer <= 0.0 {
            toast.message = None;
        }
    }
}

fn leave_match(world: &mut World) {
    clear_match(world);
    *world.resource_mut::<SimulationPaused>() = SimulationPaused(false);
    *world.resource_mut::<PauseState>() = PauseState::default();
    *world.resource_mut::<ResultsState>() = ResultsState::default();
}

fn record_results(world: &mut World) {
    // Only the authority records a run; network clients receive the host's
    // result and must not create a duplicate local high-score entry.
    if world
        .get_resource::<SimulationAuthority>()
        .is_some_and(|authority| !authority.0)
    {
        return;
    }
    let Some(results) = world.get_resource::<ResultsState>() else {
        return;
    };
    if results.recorded {
        return;
    }
    let Some(state) = world.get_resource::<MatchState>() else {
        return;
    };
    if state.mode != tanks_core::GameMode::Campaign {
        return;
    }
    let Some(registry) = world.get_resource::<PlayerRegistry>() else {
        return;
    };
    let participants: Vec<String> = registry
        .players
        .iter()
        .filter(|player| !player.is_bot && !player.is_campaign_enemy)
        .map(|player| player.name.clone())
        .collect();
    let participants = if participants.is_empty() {
        vec!["Player".to_string()]
    } else {
        participants
    };
    let stage_reached = (state.stage_index + 1).min(5) as u8;
    let Ok(entry) = HighScoreEntry::new(state.score, stage_reached, current_date(), participants)
    else {
        return;
    };
    let dir = world.resource::<ConfigPaths>().dir.clone();
    let recorded = {
        let mut scores = world.resource_mut::<HighScoresState>();
        scores.0.record(entry)
    };
    if recorded {
        let scores = world.resource::<HighScoresState>().0.clone();
        if let Err(error) = save_high_scores(&dir, &scores) {
            warn!("could not save high scores: {error}");
        }
    }
    world.resource_mut::<ResultsState>().recorded = true;
}

fn current_date() -> String {
    // A small civil-date conversion from Unix days, avoiding a chrono dependency.
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let y = y + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

pub fn persist_settings(settings: &crate::settings::Settings, dir: &std::path::Path) {
    if let Err(error) = save_settings(dir, settings) {
        warn!("could not save settings: {error}");
    }
}

#[allow(dead_code)]
fn _keep_config_type(_: MatchConfig) {}
