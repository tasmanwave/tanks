//! Host-client session management, lobby, and snapshot networking.

use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bevy::prelude::*;
use lightyear::connection::client::Disconnecting;
use lightyear::connection::client_of::ClientOf;
use lightyear::netcode::auth::Authentication;
use lightyear::prelude::client::{Client, ClientPlugins, Connect, Disconnect, NetcodeClient};
use lightyear::prelude::server::{
    NetcodeConfig as ServerNetcodeConfig, NetcodeServer, ServerPlugins, ServerUdpIo, Start, Stop,
};
use lightyear::prelude::*;
use tanks_core::{
    ArenaEffects, ArenaGrid, BULLET_SPEED, CampaignState, ContentCatalog, Direction,
    FAST_BULLET_SPEED, MatchConfig, MatchPhase, MatchState, Owner, PendingRespawns, PlayerRegistry,
    PlayerSlot, Projectile, PvpState, SimTick, SimulationAuthority, SimulationPaused, Tank,
    TankInput, Team, WEAPON_COOLDOWN, WorldPos, begin_match_with_slots, remove_network_player,
};

use crate::protocol::*;

#[derive(Debug, Clone, Default)]
pub struct HostPlayer {
    pub id: u32,
    pub name: String,
    pub team: u8,
    pub ready: bool,
    pub is_host: bool,
    pub connected: bool,
}

#[derive(Resource, Debug, Clone, Default)]
pub struct HostNet {
    pub active: bool,
    pub port: u16,
    pub config: MatchConfig,
    pub players: Vec<HostPlayer>,
    pub next_player_id: u32,
    pub peer_to_player: HashMap<PeerId, u32>,
    pub player_to_peer: HashMap<u32, PeerId>,
    pub player_to_link: HashMap<u32, Entity>,
    pub match_started: bool,
    pub last_terrain_revision: u64,
    pub last_terrain_tiles: Vec<tanks_core::Tile>,
    pub lobby_dirty: bool,
    pub last_map_id: String,
}

#[derive(Debug, Clone, Default)]
pub struct ClientNet {
    pub active: bool,
    pub endpoint: Option<Entity>,
    pub name: String,
    pub local_player_id: Option<u32>,
    pub lobby: Option<LobbySnapshot>,
    pub error: Option<String>,
    pub join_timer: f32,
    pub connect_elapsed: f32,
    pub connected: bool,
    pub match_active: bool,
    pub ping_timer: f32,
    pub rtt_ms: Option<u32>,
    /// Latest authoritative simulation tick received from the host.
    pub server_tick: u64,
    /// Monotonic input sequence sent with every `PlayerInputMsg`.
    pub input_seq: u32,
    /// Set when the host explicitly announced shutdown.
    pub host_closing: bool,
}

#[derive(Resource, Debug, Clone, Default)]
pub struct ClientNetResource(pub ClientNet);

#[derive(Debug, Clone)]
pub enum NetCommand {
    Host {
        port: u16,
        config: MatchConfig,
        name: String,
    },
    Join {
        endpoint: SocketAddr,
        name: String,
    },
    StartMatch,
    UpdateConfig(MatchConfig),
    Kick(u32),
    SetReady(bool),
    Leave,
}

#[derive(Resource, Debug, Clone, Default)]
pub struct NetCommands(pub Vec<NetCommand>);

/// Simulated one-way network delay, in milliseconds, applied to incoming packets.
///
/// The round-trip time is approximately this value, because half is applied on
/// each peer. Set from `--simulate-latency`.
#[derive(Resource, Debug, Clone, Copy, Default)]
pub struct NetSimLatency(pub u64);

#[derive(Message, Debug, Clone)]
pub enum NetEvent {
    HostMatchStarted,
    ClientJoinedLobby,
    ClientMatchStarted,
    ClientJoinFailed(String),
    ClientDisconnected(String),
    ClientKicked(String),
    LobbyUpdated,
    /// Informational message for the host (blocked start, config rejected, ...).
    SessionNotice(String),
}

#[derive(Resource, Debug, Clone, Default)]
pub struct HostStartPlan {
    pub requested: bool,
    pub config: MatchConfig,
    pub slots: Vec<PlayerSlot>,
    pub seed: u64,
    pub map_id: String,
    pub content_hash: String,
    pub local_player_ids: Vec<(u32, PeerId)>,
}

#[derive(Resource, Debug, Clone)]
pub struct HostStartedInfo(pub HostStartPlan);

#[derive(Resource, Debug, Clone, Default)]
struct PendingKicks(pub Vec<u32>);

#[derive(Resource, Debug, Clone, Default)]
struct PendingReady(pub Option<bool>);

#[derive(Resource, Debug, Clone, Default)]
struct ShutdownRequested(pub bool);

#[derive(Resource, Debug, Clone, Default)]
struct ShutdownDelay(pub Option<f32>);

#[derive(Resource, Debug, Clone, Default)]
struct PendingDisconnects(pub Vec<(Entity, f32)>);

#[derive(Resource, Debug, Clone, Default)]
struct RemovedPlayers(pub Vec<u32>);

#[derive(Component, Debug)]
struct HandshakeTimer(f32);

#[derive(Component, Debug, Clone, Copy)]
struct NetId(u64);

/// Smooths remote tank motion between 20 Hz snapshots.
#[derive(Component, Debug, Clone, Copy)]
struct RemoteMotion {
    target: Vec2,
    initialized: bool,
}

#[derive(Component, Debug, Clone, Copy)]
struct CosmeticShot {
    shot_seq: u32,
    ttl: f32,
}

#[derive(Resource, Debug, Clone, Default)]
struct InputGuards(HashMap<u32, InputGuard>);

#[derive(Resource, Debug, Clone, Default)]
struct ControlGuards(HashMap<PeerId, ControlGuard>);

#[derive(Debug, Clone, Copy, Default)]
struct ControlGuard {
    window_start: f32,
    count: u32,
}

fn allow_control(guard: &mut ControlGuard, now: f32, max_per_second: u32) -> bool {
    if now - guard.window_start >= 1.0 {
        guard.window_start = now;
        guard.count = 0;
    }
    guard.count += 1;
    guard.count <= max_per_second
}

#[derive(Debug, Clone, Copy, Default)]
struct InputGuard {
    last_seq: u32,
    window_start: f32,
    count: u32,
}

#[derive(Resource, Debug, Clone, Default)]
struct ClientFirePrediction {
    cooldown: f32,
    next_seq: u32,
}

pub struct NetPlugin;

impl Plugin for NetPlugin {
    fn build(&self, app: &mut App) {
        let tick = std::time::Duration::from_secs_f64(1.0 / 60.0);
        app.add_plugins((
            ClientPlugins {
                tick_duration: tick,
            },
            ServerPlugins {
                tick_duration: tick,
            },
            ProtocolPlugin,
        ))
        .init_resource::<HostNet>()
        .init_resource::<ClientNetResource>()
        .init_resource::<NetCommands>()
        .init_resource::<NetSimLatency>()
        .init_resource::<HostStartPlan>()
        .init_resource::<PendingKicks>()
        .init_resource::<PendingReady>()
        .init_resource::<ShutdownRequested>()
        .init_resource::<ShutdownDelay>()
        .init_resource::<PendingDisconnects>()
        .init_resource::<RemovedPlayers>()
        .init_resource::<InputGuards>()
        .init_resource::<ControlGuards>()
        .init_resource::<ClientFirePrediction>()
        .add_message::<NetEvent>()
        .add_observer(on_connected)
        .add_observer(on_disconnected)
        .add_systems(
            Update,
            (handle_commands, apply_host_start, send_match_start).chain(),
        )
        .add_systems(
            Update,
            (
                process_kick,
                process_ready,
                process_shutdown,
                finish_shutdown,
                flush_pending_disconnects,
                apply_removals,
                broadcast_lobby,
                server_receive_join,
                server_receive_ready,
                server_receive_input,
                handshake_timeouts,
            ),
        )
        .add_systems(
            Update,
            (
                client_send_join,
                client_join_timeout,
                client_send_ping,
                receive_pong,
                server_receive_ping,
                receive_join_accepted,
                receive_join_rejected,
                receive_lobby,
                receive_kick,
                receive_match_start,
                receive_map_sync,
                receive_terrain_patch,
                receive_snapshot,
                receive_server_closing,
                interpolate_remote_motion,
                animate_cosmetic_shots,
            ),
        )
        .add_systems(
            FixedUpdate,
            (
                server_send_snapshot,
                client_predict_movement,
                client_predict_fire,
                client_send_input,
            ),
        );
    }
}

fn now_seed() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos() as u64)
        .unwrap_or(0x1234_5678_9abc_def0)
}

fn sanitize_name(name: &str) -> String {
    let name: String = name
        .chars()
        .filter(|ch| ch.is_ascii_graphic() || *ch == ' ')
        .take(16)
        .collect();
    let name = name.trim();
    if name.is_empty() {
        "Player".to_string()
    } else {
        name.to_string()
    }
}

#[derive(Debug, Clone, PartialEq)]
enum JoinDecision {
    Accept {
        player_id: u32,
        lobby: LobbySnapshot,
        created: bool,
    },
    Reject(String),
}

/// Applies the handshake rules and creates (or re-accepts) a lobby roster entry.
/// Kept separate from the ECS systems so every rejection path is unit-testable.
fn evaluate_join(
    host: &mut HostNet,
    peer: PeerId,
    link: Entity,
    message: &ClientJoin,
) -> JoinDecision {
    if message.protocol_version != PROTOCOL_VERSION {
        return JoinDecision::Reject(format!(
            "Protocol mismatch: host {}, client {}",
            PROTOCOL_VERSION, message.protocol_version
        ));
    }
    if message.name.len() > 64 {
        return JoinDecision::Reject("Display name is too long".to_string());
    }
    if host.match_started {
        return JoinDecision::Reject("A match is already in progress".to_string());
    }
    if let Some(player_id) = host.peer_to_player.get(&peer).copied() {
        // The client retries until it receives JoinAccepted; if the first
        // acceptance was lost, answer the retry with the same roster entry.
        return JoinDecision::Accept {
            player_id,
            lobby: build_lobby(host),
            created: false,
        };
    }
    if host.players.iter().filter(|p| p.connected).count() >= 4 {
        return JoinDecision::Reject("Session is full".to_string());
    }
    let id = host.next_player_id;
    host.next_player_id += 1;
    let team = if host.config.mode == tanks_core::GameMode::PvpTeams {
        let zero = host
            .players
            .iter()
            .filter(|p| p.connected && p.team == 0)
            .count();
        let one = host
            .players
            .iter()
            .filter(|p| p.connected && p.team == 1)
            .count();
        if zero <= one { 0 } else { 1 }
    } else if host.config.mode == tanks_core::GameMode::PvpFfa {
        id as u8
    } else {
        0
    };
    host.players.push(HostPlayer {
        id,
        name: sanitize_name(&message.name),
        team,
        ready: false,
        is_host: false,
        connected: true,
    });
    host.peer_to_player.insert(peer, id);
    host.player_to_peer.insert(id, peer);
    host.player_to_link.insert(id, link);
    host.lobby_dirty = true;
    JoinDecision::Accept {
        player_id: id,
        lobby: build_lobby(host),
        created: true,
    }
}

/// Configured bots are fillers: they may never displace a connected human.
/// Return the configuration that will actually be used for the current roster.
fn effective_config(host: &HostNet) -> MatchConfig {
    let mut config = host.config.clone();
    let humans = host.players.iter().filter(|p| p.connected).count();
    if config.mode == tanks_core::GameMode::Campaign {
        // Campaign bots are enemies, not player slots.
        config.bots = 0;
    } else {
        let free = 4usize.saturating_sub(humans);
        config.bots = config.bots.min(free.min(3) as u8);
    }
    config
}

/// Returns the reason a start request must be refused, or `None` when the
/// lobby is ready to begin.
fn start_block_reason(host: &HostNet) -> Option<String> {
    if !host.active {
        return Some("The host endpoint is not active".into());
    }
    if host.match_started {
        return Some("The match has already started".into());
    }
    let humans = host.players.iter().filter(|p| p.connected).count();
    if humans < 2 {
        return Some("At least two connected humans are required".into());
    }
    let not_ready: Vec<&str> = host
        .players
        .iter()
        .filter(|p| p.connected && !p.is_host && !p.ready)
        .map(|p| p.name.as_str())
        .collect();
    if !not_ready.is_empty() {
        return Some(format!("Waiting for {} to ready up", not_ready.join(", ")));
    }
    if let Err(error) = effective_config(host).validate_online(humans) {
        return Some(error.to_string());
    }
    if build_host_slots(host).is_none() {
        return Some("No player slots are available".into());
    }
    None
}

fn validate_input_message(
    guard: &mut InputGuard,
    message: &PlayerInputMsg,
    host_tick: u64,
    now: f32,
) -> Result<(), &'static str> {
    if message.seq <= guard.last_seq {
        return Err("duplicate or out-of-order input sequence");
    }
    if message.tick == 0 {
        // The first input can race the first snapshot. Only the opening
        // sequence numbers may omit the host tick; otherwise a client could
        // bypass tick validation indefinitely by always sending zero.
        if message.seq > 10 {
            return Err("missing input tick");
        }
    } else {
        if host_tick > message.tick.saturating_add(INPUT_TICK_WINDOW) {
            return Err("stale input tick");
        }
        if message.tick > host_tick.saturating_add(INPUT_FUTURE_TICKS) {
            return Err("input tick is in the future");
        }
    }
    if now - guard.window_start >= 1.0 {
        guard.window_start = now;
        guard.count = 0;
    }
    guard.count += 1;
    if guard.count > MAX_INPUTS_PER_SECOND {
        return Err("input rate limit exceeded");
    }
    guard.last_seq = message.seq;
    Ok(())
}

fn link_conditioner(latency_ms: u64) -> Option<RecvLinkConditioner> {
    (latency_ms > 0).then(|| {
        RecvLinkConditioner::new(LinkConditionerConfig {
            incoming_latency: Duration::from_millis((latency_ms / 2).max(1)),
            ..default()
        })
    })
}

fn spawn_server(commands: &mut Commands, port: u16, latency_ms: u64) {
    let server_addr = SocketAddr::new(Ipv4Addr::UNSPECIFIED.into(), port);
    let entity = commands
        .spawn((
            Name::from("Server"),
            Endpoint::new(link_conditioner(latency_ms)),
            NetcodeServer::new(ServerNetcodeConfig {
                protocol_id: NETCODE_PROTOCOL_ID,
                private_key: NETCODE_PRIVATE_KEY,
                client_timeout_secs: 5,
                // The host binds 0.0.0.0 so it can accept LAN and loopback
                // clients. Netcode would otherwise compare the wildcard bind
                // address against the client's connect-token address and
                // reject every non-loopback join.
                server_addr_check: false,
                ..default()
            }),
            LocalAddr(server_addr),
            ServerUdpIo,
        ))
        .id();
    commands.trigger(Start { entity });
}

fn spawn_client(commands: &mut Commands, endpoint: SocketAddr, latency_ms: u64) -> Option<Entity> {
    let client_id = now_seed();
    let auth = Authentication::Manual {
        server_addr: endpoint,
        client_id,
        private_key: NETCODE_PRIVATE_KEY,
        protocol_id: NETCODE_PROTOCOL_ID,
    };
    let netcode = NetcodeClient::new(
        auth,
        lightyear::prelude::client::NetcodeConfig {
            client_timeout_secs: 6,
            token_expire_secs: -1,
            ..default()
        },
    )
    .ok()?;
    let local = SocketAddr::new(Ipv4Addr::UNSPECIFIED.into(), 0);
    let entity = commands
        .spawn((
            Name::from("Client"),
            Client,
            Link::default().with_conditioner(link_conditioner(latency_ms)),
            LocalAddr(local),
            PeerAddr(endpoint),
            UdpIo::default(),
            netcode,
        ))
        .id();
    commands.trigger(Connect { entity });
    Some(entity)
}

#[allow(clippy::too_many_arguments)]
fn handle_commands(
    mut commands: Commands,
    mut incoming: ResMut<NetCommands>,
    mut host: ResMut<HostNet>,
    mut client: ResMut<ClientNetResource>,
    mut plan: ResMut<HostStartPlan>,
    mut kicks: ResMut<PendingKicks>,
    mut ready: ResMut<PendingReady>,
    mut shutdown: ResMut<ShutdownRequested>,
    mut guards: ResMut<InputGuards>,
    mut events: MessageWriter<NetEvent>,
    latency: Res<NetSimLatency>,
) {
    let commands_to_run = std::mem::take(&mut incoming.0);
    for command in commands_to_run {
        match command {
            NetCommand::Host { port, config, name } => {
                if host.active || client.0.active {
                    continue;
                }
                spawn_server(&mut commands, port, latency.0);
                host.active = true;
                host.port = port;
                host.config = config;
                host.next_player_id = 2;
                host.players = vec![HostPlayer {
                    id: 1,
                    name: sanitize_name(&name),
                    team: 0,
                    ready: true,
                    is_host: true,
                    connected: true,
                }];
                host.match_started = false;
                host.lobby_dirty = true;
            }
            NetCommand::Join { endpoint, name } => {
                if host.active || client.0.active {
                    continue;
                }
                if let Some(entity) = spawn_client(&mut commands, endpoint, latency.0) {
                    client.0 = ClientNet {
                        active: true,
                        endpoint: Some(entity),
                        name: sanitize_name(&name),
                        ..Default::default()
                    };
                } else {
                    client.0.error = Some("Could not create network client".into());
                    commands.write_message(NetEvent::ClientJoinFailed(
                        "Could not create network client".into(),
                    ));
                }
            }
            NetCommand::StartMatch => {
                if let Some(reason) = start_block_reason(&host) {
                    events.write(NetEvent::SessionNotice(reason));
                    continue;
                }
                let Some(slots) = build_host_slots(&host) else {
                    events.write(NetEvent::SessionNotice(
                        "No player slots are available".into(),
                    ));
                    continue;
                };
                guards.0.clear();
                plan.requested = true;
                plan.config = effective_config(&host);
                plan.slots = slots;
                plan.seed = now_seed();
                plan.map_id.clear();
                plan.content_hash.clear();
                plan.local_player_ids = host
                    .player_to_peer
                    .iter()
                    .map(|(id, peer)| (*id, *peer))
                    .collect();
                host.match_started = true;
            }
            NetCommand::UpdateConfig(mut config) => {
                if !host.active || host.match_started {
                    continue;
                }
                let humans = host.players.iter().filter(|p| p.connected).count();
                if config.mode == tanks_core::GameMode::Campaign {
                    config.bots = 0;
                } else {
                    let free = 4usize.saturating_sub(humans);
                    config.bots = config.bots.min(free.min(3) as u8);
                }
                let valid = if humans >= 2 {
                    config.validate_online(humans)
                } else if config.mode.is_pvp() {
                    config.validate_pvp()
                } else {
                    config.validate_local()
                };
                match valid {
                    Ok(()) => {
                        host.config = config;
                        host.lobby_dirty = true;
                    }
                    Err(error) => {
                        events.write(NetEvent::SessionNotice(error.to_string()));
                    }
                }
            }
            NetCommand::Kick(player_id) => {
                if host.player_to_link.contains_key(&player_id) {
                    kicks.0.push(player_id);
                }
            }
            NetCommand::SetReady(value) => {
                if client.0.active {
                    ready.0 = Some(value);
                }
            }
            NetCommand::Leave => {
                shutdown.0 = true;
            }
        }
    }
}

fn build_host_slots(host: &HostNet) -> Option<Vec<PlayerSlot>> {
    let mut slots = Vec::new();
    let mut team_counts = [0usize; 2];
    for player in host.players.iter().filter(|p| p.connected) {
        let team = if host.config.mode == tanks_core::GameMode::PvpTeams {
            let team = if team_counts[0] <= team_counts[1] {
                0
            } else {
                1
            };
            team_counts[team] += 1;
            team as u8
        } else if host.config.mode == tanks_core::GameMode::PvpFfa {
            player.id as u8
        } else {
            0
        };
        slots.push(PlayerSlot {
            id: player.id,
            name: player.name.clone(),
            team: Team(team),
            is_bot: false,
            local_slot: if player.is_host { Some(0) } else { None },
        });
    }
    let humans = slots.len();
    let bots = if host.config.mode.is_pvp() {
        usize::from(host.config.bots.min(3)).min(4usize.saturating_sub(humans))
    } else {
        0
    };
    for index in 0..bots {
        let id = 1000 + index as u32;
        let team = if host.config.mode == tanks_core::GameMode::PvpTeams {
            let team = if team_counts[0] <= team_counts[1] {
                0
            } else {
                1
            };
            team_counts[team] += 1;
            team as u8
        } else {
            (index + 20) as u8
        };
        slots.push(PlayerSlot {
            id,
            name: format!("Bot {}", index + 1),
            team: Team(team),
            is_bot: true,
            local_slot: None,
        });
    }
    (!slots.is_empty()).then_some(slots)
}

fn apply_host_start(world: &mut World) {
    if !world.resource::<HostStartPlan>().requested {
        return;
    }
    let plan = world.resource::<HostStartPlan>().clone();
    let Some(catalog) = world.get_resource::<ContentCatalog>().cloned() else {
        world.resource_mut::<HostStartPlan>().requested = false;
        world.resource_mut::<HostNet>().match_started = false;
        return;
    };
    let (map_id, content_hash) = if plan.config.mode == tanks_core::GameMode::Campaign {
        let Some(stage) = catalog.stage(plan.config.stage_index) else {
            world.resource_mut::<HostStartPlan>().requested = false;
            world.resource_mut::<HostNet>().match_started = false;
            return;
        };
        (stage.def.id.clone(), stage.content_hash.clone())
    } else {
        let Some(arena) = catalog.arena(plan.config.arena_index) else {
            world.resource_mut::<HostStartPlan>().requested = false;
            world.resource_mut::<HostNet>().match_started = false;
            return;
        };
        (arena.def.id.clone(), arena.content_hash.clone())
    };
    let mut started = plan.clone();
    started.map_id = map_id;
    started.content_hash = content_hash;
    started.requested = false;
    world.resource_mut::<HostStartPlan>().requested = false;
    match begin_match_with_slots(world, plan.config.clone(), plan.slots.clone(), plan.seed, 0) {
        Ok(()) => {
            world.insert_resource(HostStartedInfo(started));
            world.write_message(NetEvent::HostMatchStarted);
        }
        Err(error) => {
            warn!("failed to start host match: {error}");
            world.resource_mut::<HostNet>().match_started = false;
        }
    }
}

fn send_match_start(
    mut commands: Commands,
    started: Option<Res<HostStartedInfo>>,
    server: Query<&Endpoint, With<Server>>,
    mut sender: ServerMultiMessageSender,
) {
    let Some(started) = started else {
        return;
    };
    let Ok(endpoint) = server.single() else {
        return;
    };
    let info = &started.0;
    for (player_id, peer) in &info.local_player_ids {
        let message = MatchStartMsg {
            config: info.config.clone(),
            seed: info.seed,
            local_player_id: *player_id,
            slots: info.slots.clone(),
            map_id: info.map_id.clone(),
            content_hash: info.content_hash.clone(),
        };
        if let Err(error) = sender.send::<MatchStartMsg, ControlChannel>(
            &message,
            endpoint,
            &NetworkTarget::Single(*peer),
        ) {
            warn!("failed to send match start: {error}");
        }
    }
    commands.remove_resource::<HostStartedInfo>();
}

fn process_kick(
    mut kicks: ResMut<PendingKicks>,
    mut removals: ResMut<RemovedPlayers>,
    mut disconnects: ResMut<PendingDisconnects>,
    mut host: ResMut<HostNet>,
    server: Query<&Endpoint, With<Server>>,
    mut sender: ServerMultiMessageSender,
) {
    for player_id in std::mem::take(&mut kicks.0) {
        if let Some(peer) = host.player_to_peer.get(&player_id).copied() {
            let Ok(endpoint) = server.single() else {
                continue;
            };
            let _ = sender.send::<KickNotice, ControlChannel>(
                &KickNotice {
                    reason: "Kicked by the host".into(),
                },
                endpoint,
                &NetworkTarget::Single(peer),
            );
            if let Some(link) = host.player_to_link.get(&player_id).copied() {
                // Let the reliable kick notice flush before closing the link.
                disconnects.0.push((link, 0.2));
            }
            host.players.retain(|p| p.id != player_id);
            host.peer_to_player.retain(|_, id| *id != player_id);
            host.player_to_peer.remove(&player_id);
            host.player_to_link.remove(&player_id);
            host.lobby_dirty = true;
            // The disconnect observer can no longer map the peer back to the
            // player, so queue the authoritative removal here.
            removals.0.push(player_id);
        }
    }
}

fn process_ready(
    mut ready: ResMut<PendingReady>,
    client: Res<ClientNetResource>,
    senders: Query<&mut MessageSender<SetReady>, With<Client>>,
) {
    let Some(value) = ready.0 else {
        return;
    };
    if !client.0.active {
        return;
    }
    for mut sender in senders {
        sender.send::<ControlChannel>(SetReady { ready: value });
    }
    ready.0 = None;
}

fn process_shutdown(
    mut shutdown: ResMut<ShutdownRequested>,
    mut delay: ResMut<ShutdownDelay>,
    host: Res<HostNet>,
    mut client: ResMut<ClientNetResource>,
    mut commands: Commands,
    server: Query<(Entity, &Endpoint), With<Server>>,
    mut sender: ServerMultiMessageSender,
) {
    if !shutdown.0 {
        return;
    }
    shutdown.0 = false;
    if host.active {
        // Give the reliable control channel a couple of frames to deliver the
        // notice before the endpoint is torn down.
        if let Ok((_, endpoint)) = server.single() {
            let _ = sender.send::<ServerClosing, ControlChannel>(
                &ServerClosing {
                    reason: "Host ended the session".into(),
                },
                endpoint,
                &NetworkTarget::All,
            );
        }
        delay.0 = Some(0.2);
        return;
    }
    for (entity, _) in &server {
        commands.trigger(Stop { entity });
    }
    if let Some(entity) = client.0.endpoint.take() {
        commands.trigger(Disconnect { entity });
    }
    client.0 = ClientNet::default();
}

fn flush_pending_disconnects(
    time: Res<Time>,
    mut pending: ResMut<PendingDisconnects>,
    mut commands: Commands,
) {
    let mut remaining = Vec::new();
    for (entity, timer) in pending.0.drain(..) {
        let timer = timer - time.delta_secs();
        if timer <= 0.0 {
            // The client may already have disconnected itself after receiving
            // the notice, despawning the link entity.
            commands.entity(entity).try_insert(Disconnecting);
        } else {
            remaining.push((entity, timer));
        }
    }
    pending.0 = remaining;
}

fn finish_shutdown(
    time: Res<Time>,
    mut delay: ResMut<ShutdownDelay>,
    mut host: ResMut<HostNet>,
    mut client: ResMut<ClientNetResource>,
    mut commands: Commands,
    server: Query<Entity, With<Server>>,
) {
    let Some(remaining) = delay.0.as_mut() else {
        return;
    };
    *remaining -= time.delta_secs();
    if *remaining > 0.0 {
        return;
    }
    delay.0 = None;
    for entity in &server {
        commands.trigger(Stop { entity });
    }
    if let Some(entity) = client.0.endpoint.take() {
        commands.trigger(Disconnect { entity });
    }
    *host = HostNet::default();
    client.0 = ClientNet::default();
}

fn receive_server_closing(
    mut client: ResMut<ClientNetResource>,
    mut commands: Commands,
    mut receivers: Query<&mut MessageReceiver<ServerClosing>, With<Client>>,
    mut events: MessageWriter<NetEvent>,
) {
    for mut receiver in &mut receivers {
        for message in receiver.receive() {
            if !client.0.active {
                continue;
            }
            client.0.host_closing = true;
            client.0.connected = false;
            client.0.active = false;
            client.0.match_active = false;
            if let Some(endpoint) = client.0.endpoint.take() {
                commands.trigger(Disconnect { entity: endpoint });
            }
            events.write(NetEvent::ClientDisconnected(message.reason.clone()));
        }
    }
}

fn apply_removals(world: &mut World) {
    let ids = {
        let mut removals = world.resource_mut::<RemovedPlayers>();
        std::mem::take(&mut removals.0)
    };
    if ids.is_empty() {
        return;
    }
    {
        let mut host = world.resource_mut::<HostNet>();
        for id in &ids {
            host.players.retain(|p| p.id != *id);
            host.peer_to_player.retain(|_, player| *player != *id);
            host.player_to_peer.remove(id);
            host.player_to_link.remove(id);
            host.lobby_dirty = true;
        }
    }
    for id in ids {
        remove_network_player(world, id);
    }
}

fn on_connected(
    trigger: On<Add<Connected>>,
    clients: Query<(), With<Client>>,
    client_of: Query<(), With<ClientOf>>,
    mut client: ResMut<ClientNetResource>,
    mut commands: Commands,
) {
    if clients.get(trigger.entity).is_ok() {
        client.0.connected = true;
        return;
    }
    if client_of.get(trigger.entity).is_ok() {
        commands.entity(trigger.entity).insert(HandshakeTimer(5.0));
    }
}

fn on_disconnected(
    trigger: On<Add<Disconnected>>,
    clients: Query<(), With<Client>>,
    remote_ids: Query<&RemoteId>,
    mut client: ResMut<ClientNetResource>,
    mut removals: ResMut<RemovedPlayers>,
    host: Res<HostNet>,
    mut events: MessageWriter<NetEvent>,
) {
    if clients.get(trigger.entity).is_ok() {
        if !client.0.connected {
            return;
        }
        client.0.connected = false;
        client.0.active = false;
        client.0.endpoint = None;
        client.0.match_active = false;
        events.write(NetEvent::ClientDisconnected(
            "Connection to host lost".into(),
        ));
        return;
    }
    if let Ok(remote_id) = remote_ids.get(trigger.entity)
        && let Some(player_id) = host.peer_to_player.get(&remote_id.0).copied()
    {
        removals.0.push(player_id);
        events.write(NetEvent::LobbyUpdated);
    }
}

fn client_send_join(
    time: Res<Time>,
    mut client: ResMut<ClientNetResource>,
    senders: Query<&mut MessageSender<ClientJoin>, With<Client>>,
) {
    if !client.0.active || client.0.lobby.is_some() || client.0.error.is_some() {
        return;
    }
    client.0.connect_elapsed += time.delta_secs();
    client.0.join_timer -= time.delta_secs();
    if client.0.join_timer > 0.0 {
        return;
    }
    client.0.join_timer = 0.5;
    for mut sender in senders {
        sender.send::<ControlChannel>(ClientJoin {
            protocol_version: PROTOCOL_VERSION,
            name: client.0.name.clone(),
        });
        trace!("queued join message");
    }
}

fn client_join_timeout(
    mut client: ResMut<ClientNetResource>,
    mut commands: Commands,
    mut events: MessageWriter<NetEvent>,
) {
    if !client.0.active || client.0.lobby.is_some() || client.0.error.is_some() {
        return;
    }
    if client.0.connect_elapsed > 5.0 {
        client.0.error = Some("Host did not respond within 5 seconds".into());
        client.0.connected = false;
        if let Some(endpoint) = client.0.endpoint.take() {
            commands.trigger(Disconnect { entity: endpoint });
        }
        client.0.active = false;
        events.write(NetEvent::ClientJoinFailed(
            "Host did not respond within 5 seconds".into(),
        ));
    }
}

fn receive_join_accepted(
    mut client: ResMut<ClientNetResource>,
    mut receivers: Query<&mut MessageReceiver<JoinAccepted>, With<Client>>,
    mut events: MessageWriter<NetEvent>,
) {
    for mut receiver in &mut receivers {
        for message in receiver.receive() {
            client.0.local_player_id = Some(message.player_id);
            client.0.lobby = Some(message.lobby.clone());
            client.0.error = None;
            events.write(NetEvent::ClientJoinedLobby);
        }
    }
}

fn receive_join_rejected(
    mut client: ResMut<ClientNetResource>,
    mut receivers: Query<&mut MessageReceiver<JoinRejected>, With<Client>>,
    mut commands: Commands,
    mut events: MessageWriter<NetEvent>,
) {
    for mut receiver in &mut receivers {
        for message in receiver.receive() {
            client.0.error = Some(message.reason.clone());
            client.0.connected = false;
            if let Some(endpoint) = client.0.endpoint.take() {
                commands.trigger(Disconnect { entity: endpoint });
            }
            client.0.active = false;
            events.write(NetEvent::ClientJoinFailed(message.reason.clone()));
        }
    }
}

fn receive_lobby(
    mut client: ResMut<ClientNetResource>,
    mut receivers: Query<&mut MessageReceiver<LobbySnapshot>, With<Client>>,
    mut events: MessageWriter<NetEvent>,
) {
    for mut receiver in &mut receivers {
        for message in receiver.receive() {
            client.0.lobby = Some(message.clone());
            events.write(NetEvent::LobbyUpdated);
        }
    }
}

fn receive_kick(
    mut client: ResMut<ClientNetResource>,
    mut receivers: Query<&mut MessageReceiver<KickNotice>, With<Client>>,
    mut commands: Commands,
    mut events: MessageWriter<NetEvent>,
) {
    for mut receiver in &mut receivers {
        for message in receiver.receive() {
            client.0.error = Some(message.reason.clone());
            client.0.connected = false;
            client.0.match_active = false;
            if let Some(endpoint) = client.0.endpoint.take() {
                commands.trigger(Disconnect { entity: endpoint });
            }
            client.0.active = false;
            events.write(NetEvent::ClientKicked(message.reason.clone()));
        }
    }
}

fn fail_client_match(
    commands: &mut Commands,
    client: &mut ClientNetResource,
    events: &mut MessageWriter<NetEvent>,
    reason: &str,
) {
    client.0.error = Some(reason.to_string());
    client.0.connected = false;
    client.0.active = false;
    client.0.match_active = false;
    if let Some(endpoint) = client.0.endpoint.take() {
        commands.trigger(Disconnect { entity: endpoint });
    }
    events.write(NetEvent::ClientJoinFailed(reason.to_string()));
}

#[allow(clippy::too_many_arguments)]
fn receive_match_start(
    mut commands: Commands,
    mut client: ResMut<ClientNetResource>,
    mut receivers: Query<&mut MessageReceiver<MatchStartMsg>, With<Client>>,
    catalog: Option<Res<ContentCatalog>>,
    mut prediction: ResMut<ClientFirePrediction>,
    mut events: MessageWriter<NetEvent>,
) {
    let Some(catalog) = catalog else {
        return;
    };
    for mut receiver in &mut receivers {
        for message in receiver.receive() {
            let (def_id, hash, grid) = if message.config.mode == tanks_core::GameMode::Campaign {
                let Some(stage) = catalog.stage(message.config.stage_index) else {
                    fail_client_match(
                        &mut commands,
                        &mut client,
                        &mut events,
                        "Campaign content is missing locally",
                    );
                    continue;
                };
                (
                    stage.def.id.clone(),
                    stage.content_hash.clone(),
                    stage.grid.clone(),
                )
            } else {
                let Some(arena) = catalog.arena(message.config.arena_index) else {
                    fail_client_match(
                        &mut commands,
                        &mut client,
                        &mut events,
                        "PvP arena content is missing locally",
                    );
                    continue;
                };
                (
                    arena.def.id.clone(),
                    arena.content_hash.clone(),
                    arena.grid.clone(),
                )
            };
            if def_id != message.map_id || hash != message.content_hash {
                fail_client_match(
                    &mut commands,
                    &mut client,
                    &mut events,
                    "Map content differs from the host",
                );
                continue;
            }
            let mut registry = PlayerRegistry::default();
            for slot in &message.slots {
                registry.add(slot);
            }
            let mut state = MatchState::new(&message.config, message.seed);
            state.phase = tanks_core::MatchPhase::Countdown;
            commands.insert_resource(message.config.clone());
            commands.insert_resource(registry);
            commands.insert_resource(state);
            commands.insert_resource(grid);
            commands.insert_resource(CampaignState::default());
            commands.insert_resource(PvpState::default());
            commands.insert_resource(PendingRespawns::default());
            commands.insert_resource(SimulationAuthority(false));
            commands.insert_resource(SimulationPaused(false));
            client.0.local_player_id = Some(message.local_player_id);
            client.0.match_active = true;
            client.0.server_tick = 0;
            client.0.input_seq = 0;
            client.0.host_closing = false;
            *prediction = ClientFirePrediction::default();
            events.write(NetEvent::ClientMatchStarted);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn server_receive_join(
    time: Res<Time>,
    mut commands: Commands,
    mut host: ResMut<HostNet>,
    mut guards: ResMut<ControlGuards>,
    mut disconnects: ResMut<PendingDisconnects>,
    mut receivers: Query<(Entity, &RemoteId, &mut MessageReceiver<ClientJoin>)>,
    server: Query<&Endpoint, With<Server>>,
    mut sender: ServerMultiMessageSender,
) {
    for (link, remote_id, mut receiver) in &mut receivers {
        let guard = guards.0.entry(remote_id.0).or_default();
        for message in receiver.receive() {
            if !allow_control(guard, time.elapsed_secs(), 5) {
                trace!("dropped join flood from {:?}", remote_id.0);
                continue;
            }
            trace!(
                "received join from {:?}: protocol {} name {:?}",
                remote_id.0, message.protocol_version, message.name
            );
            let decision = evaluate_join(&mut host, remote_id.0, link, &message);
            let Ok(endpoint) = server.single() else {
                continue;
            };
            match decision {
                JoinDecision::Accept {
                    player_id,
                    lobby,
                    created,
                } => {
                    if created {
                        commands.entity(link).remove::<HandshakeTimer>();
                    }
                    let _ = sender.send::<JoinAccepted, ControlChannel>(
                        &JoinAccepted { player_id, lobby },
                        endpoint,
                        &NetworkTarget::Single(remote_id.0),
                    );
                }
                JoinDecision::Reject(reason) => {
                    let _ = sender.send::<JoinRejected, ControlChannel>(
                        &JoinRejected {
                            reason: reason.clone(),
                        },
                        endpoint,
                        &NetworkTarget::Single(remote_id.0),
                    );
                    debug!("rejected client join: {reason}");
                    disconnects.0.push((link, 0.2));
                }
            }
        }
    }
}

fn build_lobby(host: &HostNet) -> LobbySnapshot {
    LobbySnapshot {
        players: host
            .players
            .iter()
            .map(|p| LobbyPlayer {
                id: p.id,
                name: p.name.clone(),
                team: p.team,
                ready: p.ready,
                is_host: p.is_host,
                connected: p.connected,
            })
            .collect(),
        host_id: 1,
        config: effective_config(host),
        port: host.port,
        in_match: host.match_started,
    }
}

fn server_receive_ready(
    time: Res<Time>,
    mut host: ResMut<HostNet>,
    mut guards: ResMut<ControlGuards>,
    mut receivers: Query<(&RemoteId, &mut MessageReceiver<SetReady>)>,
) {
    for (remote_id, mut receiver) in &mut receivers {
        let guard = guards.0.entry(remote_id.0).or_default();
        for message in receiver.receive() {
            if !allow_control(guard, time.elapsed_secs(), 10) {
                continue;
            }
            if let Some(player_id) = host.peer_to_player.get(&remote_id.0).copied()
                && let Some(player) = host.players.iter_mut().find(|p| p.id == player_id)
            {
                player.ready = message.ready;
                host.lobby_dirty = true;
            }
        }
    }
}

fn server_receive_input(
    time: Res<Time>,
    host: Res<HostNet>,
    tick: Option<Res<SimTick>>,
    mut guards: ResMut<InputGuards>,
    mut receivers: Query<(&RemoteId, &mut MessageReceiver<PlayerInputMsg>)>,
    mut tanks: Query<(&mut TankInput, &Owner)>,
) {
    if !host.active {
        return;
    }
    let host_tick = tick.as_ref().map_or(0, |tick| tick.0);
    for (remote_id, mut receiver) in &mut receivers {
        let Some(player_id) = host.peer_to_player.get(&remote_id.0).copied() else {
            // Drain messages from peers that are still connecting or have just
            // been kicked so Lightyear does not report them as unhandled.
            for _ in receiver.receive() {}
            continue;
        };
        let guard = guards.0.entry(player_id).or_insert(InputGuard {
            last_seq: 0,
            window_start: time.elapsed_secs(),
            count: 0,
        });
        for message in receiver.receive() {
            match validate_input_message(guard, &message, host_tick, time.elapsed_secs()) {
                Ok(()) => {
                    for (mut input, owner) in &mut tanks {
                        if owner.player_id == player_id {
                            *input = message.input;
                        }
                    }
                }
                Err(reason) => trace!(
                    "ignored input from player {player_id} (seq {}, tick {}): {reason}",
                    message.seq, message.tick
                ),
            }
        }
    }
}

fn broadcast_lobby(
    mut host: ResMut<HostNet>,
    server: Query<&Endpoint, With<Server>>,
    mut sender: ServerMultiMessageSender,
) {
    if !host.lobby_dirty || !host.active {
        return;
    }
    host.lobby_dirty = false;
    let Ok(endpoint) = server.single() else {
        return;
    };
    let lobby = build_lobby(&host);
    let _ = sender.send::<LobbySnapshot, ControlChannel>(&lobby, endpoint, &NetworkTarget::All);
}

#[allow(clippy::type_complexity)]
fn handshake_timeouts(
    time: Res<Time>,
    host: Res<HostNet>,
    mut timers: Query<(Entity, &mut HandshakeTimer, &RemoteId), (With<Connected>, With<ClientOf>)>,
    mut commands: Commands,
) {
    for (entity, mut timer, remote) in &mut timers {
        if host.peer_to_player.contains_key(&remote.0) {
            commands.entity(entity).remove::<HandshakeTimer>();
            continue;
        }
        timer.0 -= time.delta_secs();
        if timer.0 <= 0.0 {
            commands.entity(entity).insert(Disconnecting);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn server_send_snapshot(
    tick: Option<Res<tanks_core::SimTick>>,
    state: Option<Res<MatchState>>,
    registry: Option<Res<PlayerRegistry>>,
    campaign: Option<Res<CampaignState>>,
    pvp: Option<Res<PvpState>>,
    effects: Option<Res<ArenaEffects>>,
    tanks: Query<(&Tank, &WorldPos, &Owner)>,
    projectiles: Query<(Entity, &tanks_core::Projectile, &WorldPos)>,
    powerups: Query<(Entity, &tanks_core::PowerUpDrop, &WorldPos)>,
    server: Query<&Endpoint, With<Server>>,
    mut sender: ServerMultiMessageSender,
    mut host_mut: ResMut<HostNet>,
    mut grid_mut: Option<ResMut<ArenaGrid>>,
) {
    if !host_mut.active || !host_mut.match_started {
        return;
    }
    let Some(tick) = tick else {
        return;
    };
    if tick.0 % 3 != 0 {
        return;
    }
    let (Some(state), Some(registry), Some(campaign)) = (state, registry, campaign) else {
        return;
    };
    let Ok(endpoint) = server.single() else {
        return;
    };
    let tank_list = tanks
        .iter()
        .map(|(tank, pos, owner)| NetTank {
            owner: owner.clone(),
            tank: tank.clone(),
            pos: *pos,
        })
        .collect();
    let projectile_list = projectiles
        .iter()
        .map(|(entity, projectile, pos)| NetProjectile {
            id: entity.to_bits(),
            projectile: projectile.clone(),
            pos: *pos,
        })
        .collect();
    let powerup_list = powerups
        .iter()
        .map(|(entity, drop, pos)| NetPowerUp {
            id: entity.to_bits(),
            drop: drop.clone(),
            pos: *pos,
        })
        .collect();
    let snapshot = StateSnapshot {
        server_tick: tick.0,
        match_state: state.clone(),
        registry: registry.clone(),
        campaign: campaign.clone(),
        pvp: pvp.as_deref().cloned().unwrap_or_default(),
        effects: effects.as_deref().cloned().unwrap_or_default(),
        tanks: tank_list,
        projectiles: projectile_list,
        powerups: powerup_list,
    };
    let peers: Vec<PeerId> = host_mut.player_to_peer.values().copied().collect();
    for peer in peers {
        let _ = sender.send::<StateSnapshot, StateChannel>(
            &snapshot,
            endpoint,
            &NetworkTarget::Single(peer),
        );
    }
    if let Some(grid) = grid_mut.as_mut() {
        if grid.map_id != host_mut.last_map_id {
            host_mut.last_map_id = grid.map_id.clone();
            host_mut.last_terrain_revision = 0;
            host_mut.last_terrain_tiles = grid.tiles().to_vec();
            let peers: Vec<PeerId> = host_mut.player_to_peer.values().copied().collect();
            for peer in peers {
                let _ = sender.send::<MapSync, ControlChannel>(
                    &MapSync {
                        map_id: grid.map_id.clone(),
                        content_hash: grid.content_hash.clone(),
                    },
                    endpoint,
                    &NetworkTarget::Single(peer),
                );
            }
        }
        if grid.revision != host_mut.last_terrain_revision {
            host_mut.last_terrain_revision = grid.revision;
            let previous =
                std::mem::replace(&mut host_mut.last_terrain_tiles, grid.tiles().to_vec());
            let changes: Vec<(u16, u16, tanks_core::Tile)> = grid
                .tiles()
                .iter()
                .enumerate()
                .filter_map(|(index, tile)| {
                    let old = previous.get(index);
                    (old != Some(tile)).then_some((
                        (index % tanks_core::GRID_W) as u16,
                        (index / tanks_core::GRID_W) as u16,
                        *tile,
                    ))
                })
                .collect();
            if !changes.is_empty() || grid.base_destroyed {
                let peers: Vec<PeerId> = host_mut.player_to_peer.values().copied().collect();
                for peer in peers {
                    let _ = sender.send::<TerrainPatch, ControlChannel>(
                        &TerrainPatch {
                            changes: changes.clone(),
                            base_destroyed: grid.base_destroyed,
                        },
                        endpoint,
                        &NetworkTarget::Single(peer),
                    );
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn receive_snapshot(
    mut commands: Commands,
    mut client: ResMut<ClientNetResource>,
    mut receivers: Query<&mut MessageReceiver<StateSnapshot>, With<Client>>,
    mut tanks: Query<
        (
            Entity,
            &Owner,
            &mut Tank,
            &mut WorldPos,
            Option<&mut RemoteMotion>,
        ),
        Without<Projectile>,
    >,
    mut projectiles: Query<
        (
            Entity,
            &NetId,
            &mut Projectile,
            &mut WorldPos,
            Option<&mut RemoteMotion>,
        ),
        With<Projectile>,
    >,
    powerups: Query<(Entity, &NetId), With<tanks_core::PowerUpDrop>>,
    cosmetics: Query<(Entity, &CosmeticShot), With<tanks_core::Projectile>>,
    mut prediction: ResMut<ClientFirePrediction>,
    mut pvp: Option<ResMut<PvpState>>,
    mut effects: Option<ResMut<ArenaEffects>>,
) {
    for mut receiver in &mut receivers {
        for snapshot in receiver.receive() {
            client.0.server_tick = client.0.server_tick.max(snapshot.server_tick);
            let existing: Vec<(Entity, u32)> = tanks
                .iter()
                .map(|(entity, owner, _, _, _)| (entity, owner.player_id))
                .collect();
            let mut local_authoritative_seq = None;
            for net_tank in &snapshot.tanks {
                let local = Some(net_tank.owner.player_id) == client.0.local_player_id;
                if let Some((entity, _, mut tank, mut pos, remote)) = tanks
                    .iter_mut()
                    .find(|(_, owner, _, _, _)| owner.player_id == net_tank.owner.player_id)
                {
                    *tank = net_tank.tank.clone();
                    tank.local_slot = if local { Some(0) } else { None };
                    if local {
                        local_authoritative_seq = Some(tank.shot_seq);
                        let error = pos.0.distance(net_tank.pos.0);
                        if error > 64.0 {
                            pos.0 = net_tank.pos.0;
                        } else if error > 8.0 {
                            // Smooth small reconciliations instead of keeping
                            // prediction drift until it becomes a large snap.
                            pos.0 = pos.0.lerp(net_tank.pos.0, 0.25);
                        }
                        prediction.cooldown = prediction.cooldown.max(tank.cooldown);
                        prediction.next_seq = prediction.next_seq.max(tank.shot_seq + 1);
                    } else if let Some(mut motion) = remote {
                        motion.target = net_tank.pos.0;
                        motion.initialized = true;
                    } else {
                        commands.entity(entity).insert(RemoteMotion {
                            target: net_tank.pos.0,
                            initialized: false,
                        });
                    }
                } else {
                    let mut tank = net_tank.tank.clone();
                    tank.local_slot = if local { Some(0) } else { None };
                    if local {
                        local_authoritative_seq = Some(tank.shot_seq);
                        prediction.next_seq = tank.shot_seq + 1;
                    }
                    let mut entity = commands.spawn((
                        tanks_core::MatchEntity,
                        tank,
                        TankInput::default(),
                        net_tank.pos,
                        net_tank.owner.clone(),
                    ));
                    if !local {
                        entity.insert(RemoteMotion {
                            target: net_tank.pos.0,
                            initialized: false,
                        });
                    }
                }
            }
            let live_ids: Vec<u32> = snapshot.tanks.iter().map(|t| t.owner.player_id).collect();
            for (entity, id) in &existing {
                if !live_ids.contains(id) {
                    commands.entity(*entity).despawn();
                }
            }
            // Cosmetic shots are redundant once the host's authoritative shot
            // sequence has caught up with them.
            if let Some(seq) = local_authoritative_seq {
                for (entity, cosmetic) in &cosmetics {
                    if cosmetic.shot_seq <= seq {
                        commands.entity(entity).despawn();
                    }
                }
            }

            let projectile_ids: Vec<u64> = snapshot.projectiles.iter().map(|p| p.id).collect();
            for (entity, id, _, _, _) in &projectiles {
                if !projectile_ids.contains(&id.0) {
                    commands.entity(entity).despawn();
                }
            }
            for net in &snapshot.projectiles {
                if let Some((entity, _, mut projectile, mut pos, motion)) = projectiles
                    .iter_mut()
                    .find(|(_, id, _, _, _)| id.0 == net.id)
                {
                    *projectile = net.projectile.clone();
                    if let Some(mut motion) = motion {
                        motion.target = net.pos.0;
                        motion.initialized = true;
                    } else {
                        pos.0 = net.pos.0;
                        commands.entity(entity).insert(RemoteMotion {
                            target: net.pos.0,
                            initialized: true,
                        });
                    }
                    continue;
                }
                commands.spawn((
                    tanks_core::MatchEntity,
                    NetId(net.id),
                    net.projectile.clone(),
                    net.pos,
                    RemoteMotion {
                        target: net.pos.0,
                        initialized: true,
                    },
                ));
            }

            let powerup_ids: Vec<u64> = snapshot.powerups.iter().map(|p| p.id).collect();
            for (entity, id) in &powerups {
                if !powerup_ids.contains(&id.0) {
                    commands.entity(entity).despawn();
                }
            }
            for net in &snapshot.powerups {
                if powerups.iter().any(|(_, id)| id.0 == net.id) {
                    continue;
                }
                commands.spawn((
                    tanks_core::MatchEntity,
                    NetId(net.id),
                    net.drop.clone(),
                    net.pos,
                ));
            }

            commands.insert_resource(snapshot.match_state.clone());
            commands.insert_resource(snapshot.registry.clone());
            commands.insert_resource(snapshot.campaign.clone());
            if let Some(pvp) = pvp.as_mut() {
                **pvp = snapshot.pvp.clone();
            }
            if let Some(effects) = effects.as_mut() {
                **effects = snapshot.effects.clone();
            }
        }
    }
}

fn receive_map_sync(
    mut commands: Commands,
    catalog: Option<Res<ContentCatalog>>,
    mut receivers: Query<&mut MessageReceiver<MapSync>, With<Client>>,
) {
    let Some(catalog) = catalog else {
        return;
    };
    for mut receiver in &mut receivers {
        for message in receiver.receive() {
            let found = catalog
                .stages
                .iter()
                .find(|stage| stage.def.id == message.map_id)
                .map(|stage| (&stage.grid, &stage.content_hash))
                .or_else(|| {
                    catalog
                        .arenas
                        .iter()
                        .find(|arena| arena.def.id == message.map_id)
                        .map(|arena| (&arena.grid, &arena.content_hash))
                });
            if let Some((grid, hash)) = found
                && hash == &message.content_hash
            {
                commands.insert_resource(grid.clone());
            }
        }
    }
}

fn receive_terrain_patch(
    mut grid: Option<ResMut<ArenaGrid>>,
    mut receivers: Query<&mut MessageReceiver<TerrainPatch>, With<Client>>,
) {
    for mut receiver in &mut receivers {
        for message in receiver.receive() {
            if let Some(grid) = grid.as_mut() {
                for (x, y, tile) in &message.changes {
                    grid.set_tile(i32::from(*x), i32::from(*y), *tile);
                }
                grid.base_destroyed = message.base_destroyed;
            }
        }
    }
}

fn client_send_ping(
    time: Res<Time>,
    mut client: ResMut<ClientNetResource>,
    senders: Query<&mut MessageSender<PingMsg>, With<Client>>,
) {
    if !client.0.active {
        return;
    }
    client.0.ping_timer -= time.delta_secs();
    if client.0.ping_timer > 0.0 {
        return;
    }
    client.0.ping_timer = 1.0;
    let now = (time.elapsed_secs() * 1000.0) as u64;
    for mut sender in senders {
        sender.send::<ControlChannel>(PingMsg {
            client_time_ms: now,
        });
    }
}

fn receive_pong(
    time: Res<Time>,
    mut client: ResMut<ClientNetResource>,
    mut receivers: Query<&mut MessageReceiver<PongMsg>, With<Client>>,
) {
    let now = (time.elapsed_secs() * 1000.0) as u64;
    for mut receiver in &mut receivers {
        for message in receiver.receive() {
            client.0.rtt_ms = Some(now.saturating_sub(message.client_time_ms) as u32);
        }
    }
}

fn server_receive_ping(
    time: Res<Time>,
    host: Res<HostNet>,
    mut guards: ResMut<ControlGuards>,
    server: Query<&Endpoint, With<Server>>,
    mut sender: ServerMultiMessageSender,
    mut receivers: Query<(&RemoteId, &mut MessageReceiver<PingMsg>)>,
) {
    if !host.active {
        return;
    }
    let Ok(endpoint) = server.single() else {
        return;
    };
    for (remote, mut receiver) in &mut receivers {
        let guard = guards.0.entry(remote.0).or_default();
        for message in receiver.receive() {
            if !allow_control(guard, time.elapsed_secs(), 5) {
                continue;
            }
            let _ = sender.send::<PongMsg, ControlChannel>(
                &PongMsg {
                    client_time_ms: message.client_time_ms,
                },
                endpoint,
                &NetworkTarget::Single(remote.0),
            );
        }
    }
}

fn interpolate_remote_motion(
    time: Res<Time>,
    mut tanks: Query<(&mut WorldPos, &mut RemoteMotion)>,
) {
    let factor = (time.delta_secs() * 18.0).clamp(0.05, 1.0);
    for (mut pos, mut motion) in &mut tanks {
        if !motion.initialized {
            pos.0 = motion.target;
            motion.initialized = true;
            continue;
        }
        pos.0 = interpolate_position(pos.0, motion.target, factor);
        if pos.0.distance_squared(motion.target) < 0.01 {
            pos.0 = motion.target;
        }
    }
}

fn interpolate_position(current: Vec2, target: Vec2, factor: f32) -> Vec2 {
    current.lerp(target, factor.clamp(0.0, 1.0))
}

fn animate_cosmetic_shots(
    time: Res<Time>,
    mut commands: Commands,
    mut shots: Query<(Entity, &mut Projectile, &mut WorldPos, &mut CosmeticShot)>,
) {
    let dt = time.delta_secs();
    for (entity, projectile, mut pos, mut cosmetic) in &mut shots {
        if !projectile.cosmetic {
            continue;
        }
        pos.0 += projectile.direction.vector() * projectile.speed * dt;
        cosmetic.ttl -= dt;
        if cosmetic.ttl <= 0.0 {
            commands.entity(entity).despawn();
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn client_predict_fire(
    mut commands: Commands,
    client: Res<ClientNetResource>,
    state: Option<Res<MatchState>>,
    mut prediction: ResMut<ClientFirePrediction>,
    tanks: Query<(&Tank, &TankInput, &Owner, &WorldPos)>,
    mut visuals: MessageWriter<tanks_core::VisualEffect>,
) {
    if !client.0.active || !client.0.match_active {
        return;
    }
    if state
        .as_ref()
        .is_none_or(|state| state.phase != MatchPhase::Playing)
    {
        return;
    }
    prediction.cooldown = (prediction.cooldown - 1.0 / 60.0).max(0.0);
    let Some(local_id) = client.0.local_player_id else {
        return;
    };
    let Some((tank, input, owner, pos)) = tanks
        .iter()
        .find(|(tank, _, owner, _)| tank.local_slot == Some(0) && owner.player_id == local_id)
    else {
        return;
    };
    if !tank.alive || !input.fire || prediction.cooldown > 0.0 {
        return;
    }
    let tier = usize::from(tank.tier.saturating_sub(1).min(3));
    prediction.cooldown = WEAPON_COOLDOWN[tier];
    prediction.next_seq = prediction.next_seq.max(tank.shot_seq + 1);
    let shot_seq = prediction.next_seq;
    prediction.next_seq = prediction.next_seq.wrapping_add(1);
    let speed = if tank.tier >= 2 {
        FAST_BULLET_SPEED
    } else {
        BULLET_SPEED
    };
    let muzzle = pos.0 + tank.facing.vector() * (tanks_core::TANK_SIZE * 0.5 + 4.0);
    commands.spawn((
        tanks_core::MatchEntity,
        Projectile {
            owner_id: owner.player_id,
            team: owner.team,
            damage: 1,
            speed,
            direction: tank.facing,
            can_break_steel: tank.tier >= 4,
            shot_seq,
            cosmetic: true,
        },
        WorldPos(muzzle),
        CosmeticShot { shot_seq, ttl: 0.5 },
    ));
    visuals.write(tanks_core::VisualEffect {
        kind: tanks_core::EffectKind::MuzzleFlash,
        position: muzzle,
    });
}

#[allow(clippy::type_complexity)]
fn client_predict_movement(
    client: Res<ClientNetResource>,
    state: Option<Res<MatchState>>,
    grid: Option<Res<ArenaGrid>>,
    mut set: ParamSet<(
        Query<(Entity, &mut Tank, &mut WorldPos, &TankInput, &Owner)>,
        Query<(Entity, &Tank, &WorldPos)>,
    )>,
) {
    let (Some(state), Some(grid)) = (state, grid) else {
        return;
    };
    if !client.0.active || !client.0.match_active || state.phase != tanks_core::MatchPhase::Playing
    {
        return;
    }
    let Some(local_id) = client.0.local_player_id else {
        return;
    };
    let mut positions: Vec<(Entity, Vec2)> = set
        .p1()
        .iter()
        .filter(|(_, tank, _)| tank.alive)
        .map(|(entity, _, pos)| (entity, pos.0))
        .collect();
    for (entity, mut tank, mut pos, input, owner) in &mut set.p0() {
        if owner.player_id != local_id || !tank.alive {
            continue;
        }
        let speed = tank.speed * if tank.speed_boost > 0.0 { 1.3 } else { 1.0 };
        let Some(direction) = input.direction else {
            if grid.is_on_ice(pos.0) {
                let decel = 300.0 / 60.0;
                tank.velocity = approach_zero(tank.velocity, decel);
            } else {
                tank.velocity = Vec2::ZERO;
            }
            continue;
        };
        let same_axis = direction == tank.facing || direction == tank.facing.opposite();
        let mut accepted = same_axis;
        let mut moving = tank.facing;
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
                || positions.iter().any(|(other, other_pos)| {
                    *other != entity
                        && (candidate.x - other_pos.x).abs() < tanks_core::TANK_SIZE - 0.01
                        && (candidate.y - other_pos.y).abs() < tanks_core::TANK_SIZE - 0.01
                });
            if !blocked {
                pos.0 = candidate;
                accepted = true;
                moving = direction;
            }
        } else if direction == tank.facing.opposite() {
            moving = direction;
        }
        if accepted {
            tank.facing = moving;
        }
        if grid.is_on_ice(pos.0) {
            tank.velocity = approach(tank.velocity, moving.vector() * speed, 450.0 / 60.0);
        } else {
            tank.velocity = moving.vector() * speed;
        }
        let next = pos.0 + tank.velocity / 60.0;
        let blocked = grid.tank_blocked(next)
            || positions.iter().any(|(other, other_pos)| {
                *other != entity
                    && (next.x - other_pos.x).abs() < tanks_core::TANK_SIZE - 0.01
                    && (next.y - other_pos.y).abs() < tanks_core::TANK_SIZE - 0.01
            });
        if blocked {
            tank.velocity = Vec2::ZERO;
        } else {
            pos.0 = next;
            if let Some((_, position)) = positions.iter_mut().find(|(other, _)| *other == entity) {
                *position = next;
            }
        }
    }
}

fn snap_lane(value: f32) -> f32 {
    ((value - 16.0) / 32.0).round() * 32.0 + 16.0
}

fn approach(current: Vec2, target: Vec2, max_delta: f32) -> Vec2 {
    let delta = target - current;
    if delta.length() <= max_delta {
        target
    } else {
        current + delta.normalize() * max_delta
    }
}

fn approach_zero(current: Vec2, max_delta: f32) -> Vec2 {
    if current.length() <= max_delta {
        Vec2::ZERO
    } else {
        current - current.normalize() * max_delta
    }
}

fn client_send_input(
    mut client: ResMut<ClientNetResource>,
    tanks: Query<(&Tank, &TankInput, &Owner)>,
    senders: Query<&mut MessageSender<PlayerInputMsg>, With<Client>>,
) {
    if !client.0.active || !client.0.match_active {
        return;
    }
    let Some(local_id) = client.0.local_player_id else {
        return;
    };
    let input = tanks
        .iter()
        .find(|(tank, _, owner)| tank.local_slot == Some(0) && owner.player_id == local_id)
        .map(|(_, input, _)| *input)
        .unwrap_or_default();
    client.0.input_seq = client.0.input_seq.wrapping_add(1);
    let message = PlayerInputMsg {
        seq: client.0.input_seq,
        tick: client.0.server_tick,
        input,
    };
    for mut sender in senders {
        sender.send::<InputChannel>(message.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::time::TimeUpdateStrategy;
    use lightyear::prelude::client::NetcodeClient;
    use std::time::Duration;
    use tanks_core::content::load_catalog;

    fn host_with_players(mode: tanks_core::GameMode, humans: usize) -> HostNet {
        let mut host = HostNet {
            active: true,
            port: DEFAULT_PORT,
            config: MatchConfig {
                mode,
                ..Default::default()
            },
            ..Default::default()
        };
        host.players.push(HostPlayer {
            id: 1,
            name: "Host".into(),
            team: 0,
            ready: true,
            is_host: true,
            connected: true,
        });
        host.next_player_id = 2;
        for index in 1..humans {
            let id = index as u32 + 1;
            host.players.push(HostPlayer {
                id,
                name: format!("Player {id}"),
                team: (index % 2) as u8,
                ready: false,
                is_host: false,
                connected: true,
            });
            host.player_to_peer.insert(id, PeerId::Netcode(id as u64));
            host.peer_to_player.insert(PeerId::Netcode(id as u64), id);
            host.next_player_id = id + 1;
        }
        host
    }

    #[test]
    fn names_are_sanitized_and_fall_back() {
        assert_eq!(sanitize_name(""), "Player");
        assert_eq!(sanitize_name("   "), "Player");
        assert_eq!(sanitize_name("A\u{7}B"), "AB");
        assert_eq!(sanitize_name("0123456789abcdefghij").len(), 16);
        assert_eq!(sanitize_name(" Valid Name "), "Valid Name");
    }

    #[test]
    fn join_rejects_protocol_mismatch() {
        let mut host = host_with_players(tanks_core::GameMode::Campaign, 1);
        let decision = evaluate_join(
            &mut host,
            PeerId::Netcode(9),
            Entity::PLACEHOLDER,
            &ClientJoin {
                protocol_version: PROTOCOL_VERSION + 1,
                name: "Client".into(),
            },
        );
        assert!(matches!(decision, JoinDecision::Reject(reason) if reason.contains("Protocol")));
    }

    #[test]
    fn join_rejects_full_and_in_progress_sessions() {
        let mut host = host_with_players(tanks_core::GameMode::Campaign, 4);
        let full = evaluate_join(
            &mut host,
            PeerId::Netcode(9),
            Entity::PLACEHOLDER,
            &ClientJoin {
                protocol_version: PROTOCOL_VERSION,
                name: "Client".into(),
            },
        );
        assert!(matches!(full, JoinDecision::Reject(reason) if reason.contains("full")));

        host.match_started = true;
        let in_progress = evaluate_join(
            &mut host,
            PeerId::Netcode(10),
            Entity::PLACEHOLDER,
            &ClientJoin {
                protocol_version: PROTOCOL_VERSION,
                name: "Client".into(),
            },
        );
        assert!(matches!(in_progress, JoinDecision::Reject(reason) if reason.contains("progress")));
    }

    #[test]
    fn join_rejects_oversized_names_before_sanitizing() {
        let mut host = host_with_players(tanks_core::GameMode::Campaign, 1);
        let decision = evaluate_join(
            &mut host,
            PeerId::Netcode(9),
            Entity::PLACEHOLDER,
            &ClientJoin {
                protocol_version: PROTOCOL_VERSION,
                name: "x".repeat(65),
            },
        );
        assert!(matches!(decision, JoinDecision::Reject(reason) if reason.contains("too long")));
        assert_eq!(host.players.len(), 1);
    }

    #[test]
    fn control_message_rate_limiter_caps_each_peer() {
        let mut guard = ControlGuard::default();
        for _ in 0..5 {
            assert!(allow_control(&mut guard, 0.2, 5));
        }
        assert!(!allow_control(&mut guard, 0.2, 5));
        assert!(allow_control(&mut guard, 1.3, 5));
    }

    #[test]
    fn join_creates_roster_entry_and_repeats_acceptance() {
        let mut host = host_with_players(tanks_core::GameMode::Campaign, 1);
        let message = ClientJoin {
            protocol_version: PROTOCOL_VERSION,
            name: "  Client  ".into(),
        };
        let first = evaluate_join(&mut host, PeerId::Netcode(9), Entity::PLACEHOLDER, &message);
        assert!(matches!(first, JoinDecision::Accept { created: true, .. }));
        assert_eq!(host.players.len(), 2);
        assert_eq!(host.players[1].name, "Client");
        assert_eq!(host.peer_to_player.get(&PeerId::Netcode(9)), Some(&2));

        let retry = evaluate_join(&mut host, PeerId::Netcode(9), Entity::PLACEHOLDER, &message);
        assert!(matches!(
            retry,
            JoinDecision::Accept {
                created: false,
                player_id: 2,
                ..
            }
        ));
        assert_eq!(host.players.len(), 2);
    }

    #[test]
    fn start_requires_two_ready_humans() {
        let mut host = host_with_players(tanks_core::GameMode::Campaign, 1);
        assert!(start_block_reason(&host).unwrap().contains("two"));

        host = host_with_players(tanks_core::GameMode::Campaign, 2);
        assert!(start_block_reason(&host).unwrap().contains("ready"));

        host.players[1].ready = true;
        assert_eq!(start_block_reason(&host), None);
    }

    #[test]
    fn start_rejects_invalid_pvp_config() {
        let mut host = host_with_players(tanks_core::GameMode::PvpFfa, 2);
        host.players[1].ready = true;
        host.config.score_limit = 99;
        assert!(start_block_reason(&host).unwrap().contains("score limit"));
    }

    #[test]
    fn online_team_slots_balance_humans_and_bots() {
        let mut host = host_with_players(tanks_core::GameMode::PvpTeams, 3);
        host.config.bots = 1;
        let slots = build_host_slots(&host).unwrap();
        assert_eq!(slots.len(), 4);
        let team_zero = slots.iter().filter(|slot| slot.team.0 == 0).count();
        let team_one = slots.iter().filter(|slot| slot.team.0 == 1).count();
        assert!(team_zero.abs_diff(team_one) <= 1);
        assert_eq!(slots.iter().filter(|slot| slot.is_bot).count(), 1);
    }

    #[test]
    fn configured_bots_never_block_four_humans_from_starting() {
        let mut host = host_with_players(tanks_core::GameMode::PvpTeams, 4);
        host.config.bots = 3;
        for player in host.players.iter_mut().skip(1) {
            player.ready = true;
        }
        assert_eq!(start_block_reason(&host), None);
        let slots = build_host_slots(&host).unwrap();
        assert_eq!(slots.len(), 4);
        assert!(slots.iter().all(|slot| !slot.is_bot));
        assert_eq!(effective_config(&host).bots, 0);
    }

    #[test]
    fn campaign_bot_configuration_does_not_consume_player_slots() {
        let mut host = host_with_players(tanks_core::GameMode::Campaign, 2);
        host.config.bots = 3;
        host.players[1].ready = true;
        assert_eq!(start_block_reason(&host), None);
        assert_eq!(effective_config(&host).bots, 0);
    }

    #[test]
    fn campaign_slots_are_all_defenders_and_do_not_add_bots() {
        let mut host = host_with_players(tanks_core::GameMode::Campaign, 2);
        host.config.bots = 3;
        let slots = build_host_slots(&host).unwrap();
        assert_eq!(slots.len(), 2);
        assert!(slots.iter().all(|slot| slot.team == Team::DEFENDERS));
        assert!(slots.iter().all(|slot| !slot.is_bot));
    }

    #[test]
    fn input_validation_rejects_stale_future_duplicate_and_flood() {
        let mut guard = InputGuard {
            last_seq: 5,
            window_start: 0.0,
            count: 0,
        };
        let input = TankInput::default();
        let good = PlayerInputMsg {
            seq: 6,
            tick: 100,
            input,
        };
        assert_eq!(validate_input_message(&mut guard, &good, 100, 0.2), Ok(()));
        assert!(
            validate_input_message(&mut guard, &good, 100, 0.3)
                .unwrap_err()
                .contains("duplicate")
        );
        let stale = PlayerInputMsg {
            seq: 7,
            tick: 10,
            input,
        };
        assert!(
            validate_input_message(&mut guard, &stale, 300, 0.4)
                .unwrap_err()
                .contains("stale")
        );
        let future = PlayerInputMsg {
            seq: 8,
            tick: 500,
            input,
        };
        assert!(
            validate_input_message(&mut guard, &future, 300, 0.5)
                .unwrap_err()
                .contains("future")
        );
        guard.count = MAX_INPUTS_PER_SECOND;
        let flood = PlayerInputMsg {
            seq: 9,
            tick: 300,
            input,
        };
        assert!(
            validate_input_message(&mut guard, &flood, 300, 0.6)
                .unwrap_err()
                .contains("rate")
        );
    }

    #[test]
    fn remote_interpolation_moves_toward_the_target() {
        let current = Vec2::new(10.0, 20.0);
        let target = Vec2::new(50.0, 60.0);
        assert_eq!(
            interpolate_position(current, target, 0.0),
            current,
            "zero factor keeps the current position"
        );
        assert_eq!(
            interpolate_position(current, target, 1.0),
            target,
            "full factor snaps"
        );
        let midpoint = interpolate_position(current, target, 0.5);
        assert!(midpoint.x > current.x && midpoint.x < target.x);
        assert!(midpoint.y > current.y && midpoint.y < target.y);
    }

    #[test]
    fn server_closes_handshakes_that_take_longer_than_five_seconds() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            16,
        )));
        app.init_resource::<HostNet>();
        app.add_systems(Update, handshake_timeouts);
        let link = app
            .world_mut()
            .spawn((
                Connected,
                ClientOf,
                RemoteId(PeerId::Netcode(9)),
                HandshakeTimer(5.0),
            ))
            .id();
        for _ in 0..330 {
            app.update();
        }
        assert!(
            app.world().entity(link).contains::<Disconnecting>(),
            "unfinished handshake must be closed"
        );
    }

    #[test]
    fn input_validation_accepts_unknown_initial_tick() {
        let mut guard = InputGuard::default();
        let message = PlayerInputMsg {
            seq: 1,
            tick: 0,
            input: TankInput::default(),
        };
        assert_eq!(
            validate_input_message(&mut guard, &message, 1000, 0.0),
            Ok(())
        );
        assert_eq!(guard.last_seq, 1);
        let late_zero = PlayerInputMsg {
            seq: 11,
            tick: 0,
            input: TankInput::default(),
        };
        assert!(
            validate_input_message(&mut guard, &late_zero, 1000, 0.1)
                .unwrap_err()
                .contains("missing")
        );
    }

    fn app_with_networking() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            16,
        )));
        let catalog =
            load_catalog(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets"))
                .expect("content must load");
        app.insert_resource(catalog);
        app.add_plugins(tanks_core::SimPlugin);
        app.add_plugins(NetPlugin);
        app.finish();
        app
    }

    struct Harness {
        host: App,
        client: App,
        server: Entity,
        client_entity: Entity,
    }

    impl Harness {
        fn new() -> Self {
            Self::new_with_config(MatchConfig::default())
        }

        fn new_with_config(config: MatchConfig) -> Self {
            let mut host = app_with_networking();
            let server_addr: SocketAddr = "127.0.0.1:0".parse().unwrap();
            let server = host
                .world_mut()
                .spawn((
                    Server,
                    Endpoint::new(None),
                    NetcodeServer::new(ServerNetcodeConfig {
                        protocol_id: NETCODE_PROTOCOL_ID,
                        private_key: NETCODE_PRIVATE_KEY,
                        client_timeout_secs: 5,
                        server_addr_check: false,
                        ..default()
                    }),
                    LocalAddr(server_addr),
                ))
                .id();
            host.world_mut().trigger(Start { entity: server });
            {
                let mut net = host.world_mut().resource_mut::<HostNet>();
                net.active = true;
                net.port = 0;
                net.config = config;
                net.players = vec![HostPlayer {
                    id: 1,
                    name: "Host".into(),
                    team: 0,
                    ready: true,
                    is_host: true,
                    connected: true,
                }];
                net.next_player_id = 2;
                net.lobby_dirty = true;
            }

            let mut client = app_with_networking();
            let (client_io, server_io) = lightyear::crossbeam::CrossbeamIo::new_pair();
            let mirror = host
                .world_mut()
                .spawn((LinkOf { endpoint: server }, Link::default(), server_io))
                .id();
            host.world_mut()
                .trigger(lightyear::link::LinkStart { entity: mirror });

            let auth = Authentication::Manual {
                server_addr,
                client_id: 77,
                private_key: NETCODE_PRIVATE_KEY,
                protocol_id: NETCODE_PROTOCOL_ID,
            };
            let netcode = NetcodeClient::new(
                auth,
                lightyear::prelude::client::NetcodeConfig {
                    client_timeout_secs: 6,
                    token_expire_secs: -1,
                    ..default()
                },
            )
            .unwrap();
            let client_entity = client
                .world_mut()
                .spawn((Client, Link::default(), client_io, netcode))
                .id();
            client.world_mut().trigger(Connect {
                entity: client_entity,
            });
            {
                let mut net = client.world_mut().resource_mut::<ClientNetResource>();
                net.0 = ClientNet {
                    active: true,
                    endpoint: Some(client_entity),
                    name: "Client".into(),
                    ..Default::default()
                };
            }
            let sender_count = {
                let mut query = client
                    .world_mut()
                    .query_filtered::<(), (With<Client>, With<MessageSender<ClientJoin>>)>();
                query.iter(client.world()).count()
            };
            let entity = client.world().entity(client_entity);
            assert!(
                entity.contains::<Transport>(),
                "client is missing Transport"
            );
            assert!(
                entity.contains::<MessageManager>(),
                "client is missing MessageManager"
            );
            let link_count = {
                let mut query = client
                    .world_mut()
                    .query_filtered::<(), (With<Client>, With<Link>)>();
                query.iter(client.world()).count()
            };
            assert!(sender_count > 0, "client is missing ClientJoin sender");
            assert!(link_count > 0, "client is missing Link");
            Self {
                host,
                client,
                server,
                client_entity,
            }
        }

        fn run(&mut self, frames: usize) {
            for _ in 0..frames {
                self.host.update();
                self.client.update();
            }
        }

        fn join(&mut self) {
            for _ in 0..600 {
                self.run(1);
                if self
                    .client
                    .world()
                    .resource::<ClientNetResource>()
                    .0
                    .lobby
                    .is_some()
                    && self.host.world().resource::<HostNet>().players.len() == 2
                {
                    return;
                }
            }
            let connected = self
                .client
                .world()
                .entity(self.client_entity)
                .contains::<Connected>();
            panic!(
                "client did not join: connected={connected} client={:?} host players={:?}",
                self.client.world().resource::<ClientNetResource>().0,
                self.host.world().resource::<HostNet>().players
            );
        }

        fn start(&mut self) {
            self.client
                .world_mut()
                .resource_mut::<NetCommands>()
                .0
                .push(NetCommand::SetReady(true));
            for _ in 0..120 {
                self.run(1);
                if self.host.world().resource::<HostNet>().players[1].ready {
                    break;
                }
            }
            assert!(self.host.world().resource::<HostNet>().players[1].ready);
            self.host
                .world_mut()
                .resource_mut::<NetCommands>()
                .0
                .push(NetCommand::StartMatch);
            for _ in 0..600 {
                self.run(1);
                if self
                    .client
                    .world()
                    .resource::<ClientNetResource>()
                    .0
                    .match_active
                    && self.client.world().get_resource::<MatchState>().is_some()
                {
                    // One extra second beyond the three-second countdown, then
                    // let snapshots/replication settle.
                    self.run(240);
                    return;
                }
            }
            panic!("match did not start on the client");
        }
    }

    #[test]
    fn crossbeam_harness_joins_readies_starts_and_replicates() {
        let mut harness = Harness::new();
        harness.join();
        harness.start();
        let host_state = harness.host.world().resource::<MatchState>().clone();
        let client_state = harness.client.world().resource::<MatchState>().clone();
        assert_eq!(host_state.phase, client_state.phase);
        assert_eq!(host_state.mode, client_state.mode);

        let host_tank = {
            let mut query = harness
                .host
                .world_mut()
                .query::<(&Tank, &WorldPos, &Owner)>();
            query
                .iter(harness.host.world())
                .find(|(_, _, owner)| owner.player_id == 2)
                .map(|(_, pos, _)| pos.0)
                .expect("host must spawn the remote player")
        };
        let client_tank = {
            let mut query = harness
                .client
                .world_mut()
                .query::<(&Tank, &WorldPos, &Owner)>();
            query
                .iter(harness.client.world())
                .find(|(_, _, owner)| owner.player_id == 2)
                .map(|(_, pos, _)| pos.0)
                .expect("client must receive its tank")
        };
        assert!(
            host_tank.distance(client_tank) < 2.0,
            "host {host_tank:?} client {client_tank:?}"
        );

        // Drive the local tank through the real input path and confirm the
        // host authority moves it and the client converges.
        {
            let mut query = harness
                .client
                .world_mut()
                .query::<(&mut TankInput, &Owner)>();
            for (mut input, owner) in query.iter_mut(harness.client.world_mut()) {
                if owner.player_id == 2 {
                    input.direction = Some(Direction::Up);
                }
            }
        }
        harness.run(90);
        let host_moved = {
            let mut query = harness
                .host
                .world_mut()
                .query::<(&Tank, &WorldPos, &Owner)>();
            query
                .iter(harness.host.world())
                .find(|(_, _, owner)| owner.player_id == 2)
                .map(|(_, pos, _)| pos.0)
                .expect("host tank")
        };
        assert!(
            host_moved.distance(host_tank) > 4.0,
            "host did not apply client input"
        );
        let client_pos = {
            let mut query = harness
                .client
                .world_mut()
                .query::<(&Tank, &WorldPos, &Owner)>();
            query
                .iter(harness.client.world())
                .find(|(_, _, owner)| owner.player_id == 2)
                .map(|(_, pos, _)| pos.0)
                .expect("client tank")
        };
        assert!(
            client_pos.distance(host_moved) < 12.0,
            "client did not converge: {client_pos:?} vs {host_moved:?}"
        );

        // Health changes made by the authority are replicated as part of Tank
        // and feed the same health-bar mapping used by the renderer.
        {
            let mut query = harness.host.world_mut().query::<(&mut Tank, &Owner)>();
            let mut updated = false;
            for (mut tank, owner) in query.iter_mut(harness.host.world_mut()) {
                if owner.player_id == 2 {
                    tank.hp = 2;
                    tank.max_hp = 4;
                    updated = true;
                }
            }
            assert!(updated, "host must have the remote player's tank");
        }
        let mut health_synced = false;
        for _ in 0..120 {
            harness.run(1);
            let mut query = harness.client.world_mut().query::<(&Tank, &Owner)>();
            let health = query
                .iter(harness.client.world())
                .find(|(_, owner)| owner.player_id == 2)
                .map(|(tank, _)| (tank.hp, tank.max_hp));
            if health == Some((2, 4)) {
                health_synced = true;
                break;
            }
        }
        assert!(
            health_synced,
            "client did not receive replicated tank hp/max_hp"
        );

        // Kick the client and verify the roster/tank cleanup path.
        harness
            .host
            .world_mut()
            .resource_mut::<NetCommands>()
            .0
            .push(NetCommand::Kick(2));
        for _ in 0..300 {
            harness.run(1);
            if !harness
                .client
                .world()
                .resource::<ClientNetResource>()
                .0
                .active
            {
                break;
            }
        }
        for _ in 0..60 {
            harness.run(1);
            let host_tanks = {
                let mut query = harness.host.world_mut().query::<&Owner>();
                query.iter(harness.host.world()).count()
            };
            if harness.host.world().resource::<HostNet>().players.len() == 1 && host_tanks == 1 {
                break;
            }
        }
        assert!(
            !harness
                .client
                .world()
                .resource::<ClientNetResource>()
                .0
                .active
        );
        assert_eq!(
            harness
                .client
                .world()
                .resource::<ClientNetResource>()
                .0
                .error
                .as_deref(),
            Some("Kicked by the host")
        );
        assert_eq!(harness.host.world().resource::<HostNet>().players.len(), 1);
        let tanks = {
            let mut query = harness.host.world_mut().query::<&Owner>();
            query.iter(harness.host.world()).count()
        };
        assert_eq!(tanks, 1, "kicked player tank must be removed");
    }

    #[test]
    fn crossbeam_harness_syncs_pvp_bots_effects_terrain_and_cosmetic_shots() {
        let mut harness = Harness::new_with_config(MatchConfig {
            mode: tanks_core::GameMode::PvpTeams,
            arena_index: 1,
            bots: 2,
            score_limit: 20,
            time_limit_secs: 5,
            ..Default::default()
        });
        harness.join();

        // Lobby configuration broadcasts reach the client.
        let mut updated = harness.host.world().resource::<HostNet>().config.clone();
        updated.score_limit = 12;
        harness
            .host
            .world_mut()
            .resource_mut::<NetCommands>()
            .0
            .push(NetCommand::UpdateConfig(updated));
        for _ in 0..120 {
            harness.run(1);
            let lobby = harness
                .client
                .world()
                .resource::<ClientNetResource>()
                .0
                .lobby
                .clone();
            if lobby.is_some_and(|lobby| lobby.config.score_limit == 12) {
                break;
            }
        }
        assert_eq!(
            harness
                .client
                .world()
                .resource::<ClientNetResource>()
                .0
                .lobby
                .as_ref()
                .unwrap()
                .config
                .score_limit,
            12
        );

        harness.start();
        let tank_count = {
            let mut query = harness
                .client
                .world_mut()
                .query_filtered::<(), With<Tank>>();
            query.iter(harness.client.world()).count()
        };
        assert_eq!(tank_count, 4, "two humans plus two bots must replicate");
        let teams: Vec<Team> = {
            let mut query = harness.client.world_mut().query::<&Owner>();
            query
                .iter(harness.client.world())
                .map(|owner| owner.team)
                .collect()
        };
        let team_zero = teams.iter().filter(|team| **team == Team(0)).count();
        let team_one = teams.iter().filter(|team| **team == Team(1)).count();
        assert!(team_zero.abs_diff(team_one) <= 1, "teams: {teams:?}");

        // Global effects and PvP timers replicate.
        harness
            .host
            .world_mut()
            .resource_mut::<ArenaEffects>()
            .clock_timer = 4.0;
        harness
            .host
            .world_mut()
            .resource_mut::<PvpState>()
            .powerup_timer = 7.0;
        harness.run(12);
        assert!(
            harness
                .client
                .world()
                .resource::<ArenaEffects>()
                .clock_timer
                > 0.0
        );
        assert!(harness.client.world().resource::<PvpState>().powerup_timer <= 7.0);

        // Terrain patches replicate.
        let (x, y) = {
            let grid = harness.host.world().resource::<ArenaGrid>();
            (0..26)
                .flat_map(|y| (0..26).map(move |x| (x, y)))
                .find(|(x, y)| grid.tile(*x, *y) == Some(tanks_core::Tile::Steel))
                .unwrap()
        };
        harness
            .host
            .world_mut()
            .resource_mut::<ArenaGrid>()
            .set_tile(x, y, tanks_core::Tile::Empty);
        harness.run(12);
        assert_eq!(
            harness.client.world().resource::<ArenaGrid>().tile(x, y),
            Some(tanks_core::Tile::Empty)
        );

        // Registry scores and power-up entities replicate.
        if let Some(player) = harness
            .host
            .world_mut()
            .resource_mut::<PlayerRegistry>()
            .get_mut(2)
        {
            player.score = 7;
        }
        let powerup = harness
            .host
            .world_mut()
            .spawn((
                tanks_core::MatchEntity,
                tanks_core::PowerUpDrop {
                    kind: tanks_core::PowerUpKind::Star,
                    expires_in: Some(20.0),
                    warning: false,
                },
                WorldPos(Vec2::splat(208.0)),
            ))
            .id();
        harness.run(12);
        assert_eq!(
            harness
                .client
                .world()
                .resource::<PlayerRegistry>()
                .get(2)
                .unwrap()
                .score,
            7
        );
        let client_powerups = {
            let mut query = harness
                .client
                .world_mut()
                .query_filtered::<(), With<tanks_core::PowerUpDrop>>();
            query.iter(harness.client.world()).count()
        };
        assert_eq!(client_powerups, 1);
        harness.host.world_mut().despawn(powerup);
        harness.run(12);
        let client_powerups = {
            let mut query = harness
                .client
                .world_mut()
                .query_filtered::<(), With<tanks_core::PowerUpDrop>>();
            query.iter(harness.client.world()).count()
        };
        assert_eq!(client_powerups, 0);

        // Keep the local player alive while exercising the fire path; bots may
        // otherwise have killed it during the preceding replication checks.
        for _ in 0..300 {
            let alive = {
                let mut query = harness.host.world_mut().query::<(&mut Tank, &Owner)>();
                let mut found = false;
                for (mut tank, owner) in query.iter_mut(harness.host.world_mut()) {
                    if owner.player_id == 2 && tank.alive {
                        tank.spawn_protection = 999.0;
                        found = true;
                    }
                }
                found
            };
            if alive {
                break;
            }
            harness.run(1);
        }
        harness.run(6);

        // Cosmetic local fire clears when the host's authoritative shot arrives.
        {
            let mut query = harness
                .client
                .world_mut()
                .query::<(&mut TankInput, &Owner)>();
            for (mut input, owner) in query.iter_mut(harness.client.world_mut()) {
                if owner.player_id == 2 {
                    input.fire = true;
                }
            }
        }
        harness.run(1);
        let cosmetic_before = {
            let mut query = harness
                .client
                .world_mut()
                .query_filtered::<(), (With<Projectile>, With<CosmeticShot>)>();
            query.iter(harness.client.world()).count()
        };
        if cosmetic_before == 0 {
            let phase = harness
                .client
                .world()
                .get_resource::<MatchState>()
                .map(|state| state.phase);
            let local = harness
                .client
                .world()
                .resource::<ClientNetResource>()
                .0
                .local_player_id;
            let mut info = Vec::new();
            let mut query = harness
                .client
                .world_mut()
                .query::<(&Tank, &TankInput, &Owner)>();
            for (tank, input, owner) in query.iter(harness.client.world()) {
                if owner.player_id == 2 {
                    info.push((
                        tank.alive,
                        tank.local_slot,
                        input.fire,
                        tank.cooldown,
                        tank.shot_seq,
                    ));
                }
            }
            panic!(
                "client must predict a cosmetic shot: phase={phase:?} local={local:?} tank={info:?}"
            );
        }
        {
            let mut query = harness
                .client
                .world_mut()
                .query::<(&mut TankInput, &Owner)>();
            for (mut input, owner) in query.iter_mut(harness.client.world_mut()) {
                if owner.player_id == 2 {
                    input.fire = false;
                }
            }
        }
        harness.run(45);
        let cosmetic_after = {
            let mut query = harness
                .client
                .world_mut()
                .query_filtered::<(), (With<Projectile>, With<CosmeticShot>)>();
            query.iter(harness.client.world()).count()
        };
        assert_eq!(
            cosmetic_after, 0,
            "authoritative shot must replace cosmetic"
        );
        let host_seq = {
            let mut query = harness.host.world_mut().query::<(&Tank, &Owner)>();
            query
                .iter(harness.host.world())
                .find(|(_, owner)| owner.player_id == 2)
                .map(|(tank, _)| tank.shot_seq)
                .unwrap()
        };
        assert!(host_seq > 0, "host must accept the client shot");

        // Match results replicate with the same definitive outcome.
        {
            let mut state = harness.host.world_mut().resource_mut::<MatchState>();
            state.phase = MatchPhase::Results;
            state.outcome = Some(tanks_core::MatchOutcome::TeamWin(0));
        }
        harness.run(12);
        let client_state = harness.client.world().resource::<MatchState>();
        assert_eq!(client_state.phase, MatchPhase::Results);
        assert_eq!(
            client_state.outcome,
            Some(tanks_core::MatchOutcome::TeamWin(0))
        );
    }

    #[test]
    fn client_leave_removes_its_tank() {
        let mut harness = Harness::new();
        harness.join();
        harness.start();
        harness
            .client
            .world_mut()
            .resource_mut::<NetCommands>()
            .0
            .push(NetCommand::Leave);
        for _ in 0..300 {
            harness.run(1);
            if harness.host.world().resource::<HostNet>().players.len() == 1 {
                break;
            }
        }
        assert_eq!(harness.host.world().resource::<HostNet>().players.len(), 1);
        let host_tanks = {
            let mut query = harness.host.world_mut().query::<&Owner>();
            query.iter(harness.host.world()).count()
        };
        assert_eq!(host_tanks, 1, "the disconnected player's tank is removed");
    }

    #[test]
    fn host_shutdown_notifies_client() {
        let mut harness = Harness::new();
        harness.join();
        harness
            .host
            .world_mut()
            .resource_mut::<NetCommands>()
            .0
            .push(NetCommand::Leave);
        for _ in 0..120 {
            harness.run(1);
            if !harness
                .client
                .world()
                .resource::<ClientNetResource>()
                .0
                .active
            {
                break;
            }
        }
        let net = &harness.client.world().resource::<ClientNetResource>().0;
        assert!(!net.active);
        assert!(net.host_closing);
        let mut events = harness
            .client
            .world_mut()
            .resource_mut::<Messages<NetEvent>>();
        let texts: Vec<String> = events.drain().map(|event| format!("{event:?}")).collect();
        assert!(
            texts
                .iter()
                .any(|text| text.contains("Host ended the session")),
            "events: {texts:?}"
        );
        let _ = harness.server;
        let _ = harness.client_entity;
    }
}
