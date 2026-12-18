//! Wire protocol shared by the host and joining clients.

use bevy::prelude::*;
use lightyear::prelude::*;
use serde::{Deserialize, Serialize};
use tanks_core::{
    ArenaEffects, CampaignState, MatchConfig, MatchState, Owner, PlayerRegistry, PlayerSlot,
    PowerUpDrop, Projectile, PvpState, Tank, TankInput, Tile, WorldPos,
};

pub const PROTOCOL_VERSION: u32 = 2;
pub const DEFAULT_PORT: u16 = 7777;
/// Maximum host-tick distance accepted for a client input message.
pub const INPUT_TICK_WINDOW: u64 = 120;
/// A client may be slightly ahead of the host because snapshots are in flight.
pub const INPUT_FUTURE_TICKS: u64 = 30;
/// Per-client input budget; one input per simulation tick is the normal rate.
pub const MAX_INPUTS_PER_SECOND: u32 = 75;
pub const NETCODE_PROTOCOL_ID: u64 = 0x5441_4e4b_5301;
pub const NETCODE_PRIVATE_KEY: [u8; 32] = [0x54; 32];

pub struct ControlChannel;
pub struct InputChannel;
pub struct SnapshotChannel;
pub struct StateChannel;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ClientJoin {
    pub protocol_version: u32,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LobbyPlayer {
    pub id: u32,
    pub name: String,
    pub team: u8,
    pub ready: bool,
    pub is_host: bool,
    pub connected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LobbySnapshot {
    pub players: Vec<LobbyPlayer>,
    pub host_id: u32,
    pub config: MatchConfig,
    pub port: u16,
    pub in_match: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct JoinAccepted {
    pub player_id: u32,
    pub lobby: LobbySnapshot,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct JoinRejected {
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SetReady {
    pub ready: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct KickNotice {
    pub reason: String,
}

/// Sent by the host immediately before it stops its endpoint, so clients can
/// return to the menu without waiting for the netcode timeout.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ServerClosing {
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MatchStartMsg {
    pub config: MatchConfig,
    pub seed: u64,
    pub local_player_id: u32,
    pub slots: Vec<PlayerSlot>,
    pub map_id: String,
    pub content_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PlayerInputMsg {
    /// Sequence number, monotonically increasing for the lifetime of the session.
    pub seq: u32,
    /// Latest host tick observed by the client. The host rejects messages that
    /// are too old or too far in the future and uses this for rate sanity.
    pub tick: u64,
    pub input: TankInput,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NetTank {
    pub owner: Owner,
    pub tank: Tank,
    pub pos: WorldPos,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NetProjectile {
    pub id: u64,
    pub projectile: Projectile,
    pub pos: WorldPos,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NetPowerUp {
    pub id: u64,
    pub drop: PowerUpDrop,
    pub pos: WorldPos,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StateSnapshot {
    /// Host simulation tick that produced this snapshot.
    pub server_tick: u64,
    pub match_state: MatchState,
    pub registry: PlayerRegistry,
    pub campaign: CampaignState,
    pub pvp: PvpState,
    pub effects: ArenaEffects,
    pub tanks: Vec<NetTank>,
    pub projectiles: Vec<NetProjectile>,
    pub powerups: Vec<NetPowerUp>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PingMsg {
    pub client_time_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PongMsg {
    pub client_time_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MapSync {
    pub map_id: String,
    pub content_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TerrainPatch {
    /// Changed tiles only, as `(x, y, new_tile)`.
    pub changes: Vec<(u16, u16, Tile)>,
    pub base_destroyed: bool,
}

#[derive(Clone)]
pub struct ProtocolPlugin;

impl Plugin for ProtocolPlugin {
    fn build(&self, app: &mut App) {
        app.add_channel::<ControlChannel>(ChannelSettings {
            mode: ChannelMode::OrderedReliable(ReliableSettings::default()),
            ..default()
        })
        .add_direction(NetworkDirection::Bidirectional);
        app.add_channel::<InputChannel>(ChannelSettings {
            mode: ChannelMode::SequencedUnreliable,
            ..default()
        })
        .add_direction(NetworkDirection::Bidirectional);
        app.add_channel::<SnapshotChannel>(ChannelSettings {
            mode: ChannelMode::SequencedUnreliable,
            ..default()
        })
        .add_direction(NetworkDirection::Bidirectional);
        app.add_channel::<StateChannel>(ChannelSettings {
            mode: ChannelMode::SequencedReliable(ReliableSettings::default()),
            ..default()
        })
        .add_direction(NetworkDirection::Bidirectional);

        app.register_message::<ClientJoin>()
            .add_direction(NetworkDirection::ClientToServer);
        app.register_message::<SetReady>()
            .add_direction(NetworkDirection::ClientToServer);
        app.register_message::<PlayerInputMsg>()
            .add_direction(NetworkDirection::ClientToServer);
        app.register_message::<JoinAccepted>()
            .add_direction(NetworkDirection::ServerToClient);
        app.register_message::<JoinRejected>()
            .add_direction(NetworkDirection::ServerToClient);
        app.register_message::<LobbySnapshot>()
            .add_direction(NetworkDirection::ServerToClient);
        app.register_message::<KickNotice>()
            .add_direction(NetworkDirection::ServerToClient);
        app.register_message::<ServerClosing>()
            .add_direction(NetworkDirection::ServerToClient);
        app.register_message::<MatchStartMsg>()
            .add_direction(NetworkDirection::ServerToClient);
        app.register_message::<StateSnapshot>()
            .add_direction(NetworkDirection::ServerToClient);
        app.register_message::<TerrainPatch>()
            .add_direction(NetworkDirection::ServerToClient);
        app.register_message::<MapSync>()
            .add_direction(NetworkDirection::ServerToClient);
        app.register_message::<PingMsg>()
            .add_direction(NetworkDirection::ClientToServer);
        app.register_message::<PongMsg>()
            .add_direction(NetworkDirection::ServerToClient);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tanks_core::{CampaignState, MatchState, PlayerRegistry, Team};

    #[test]
    fn protocol_version_is_stable() {
        assert_eq!(PROTOCOL_VERSION, 2);
    }

    #[test]
    fn input_message_carries_sequence_and_tick() {
        let message = PlayerInputMsg {
            seq: 17,
            tick: 900,
            input: TankInput {
                direction: Some(tanks_core::Direction::Left),
                fire: true,
                shot_seq: 3,
            },
        };
        let bytes = postcard::to_allocvec(&message).unwrap();
        assert_eq!(
            postcard::from_bytes::<PlayerInputMsg>(&bytes).unwrap(),
            message
        );
    }

    #[test]
    fn closing_notice_round_trips() {
        let closing = ServerClosing {
            reason: "Host ended the session".into(),
        };
        let bytes = postcard::to_allocvec(&closing).unwrap();
        assert_eq!(
            postcard::from_bytes::<ServerClosing>(&bytes).unwrap(),
            closing
        );
    }

    #[test]
    fn join_messages_round_trip() {
        let join = ClientJoin {
            protocol_version: PROTOCOL_VERSION,
            name: "Player".into(),
        };
        let bytes = postcard::to_allocvec(&join).unwrap();
        assert_eq!(postcard::from_bytes::<ClientJoin>(&bytes).unwrap(), join);

        let rejected = JoinRejected {
            reason: "full".into(),
        };
        let bytes = postcard::to_allocvec(&rejected).unwrap();
        assert_eq!(
            postcard::from_bytes::<JoinRejected>(&bytes).unwrap(),
            rejected
        );
    }

    #[test]
    fn lobby_and_match_start_round_trip() {
        let config = MatchConfig::default();
        let lobby = LobbySnapshot {
            players: vec![LobbyPlayer {
                id: 1,
                name: "Host".into(),
                team: 0,
                ready: true,
                is_host: true,
                connected: true,
            }],
            host_id: 1,
            config: config.clone(),
            port: 7777,
            in_match: false,
        };
        let bytes = postcard::to_allocvec(&lobby).unwrap();
        assert_eq!(
            postcard::from_bytes::<LobbySnapshot>(&bytes).unwrap(),
            lobby
        );

        let start = MatchStartMsg {
            config: config.clone(),
            seed: 42,
            local_player_id: 1,
            slots: vec![PlayerSlot {
                id: 1,
                name: "Host".into(),
                team: Team::DEFENDERS,
                is_bot: false,
                local_slot: Some(0),
            }],
            map_id: "stage-01".into(),
            content_hash: "abc".into(),
        };
        let bytes = postcard::to_allocvec(&start).unwrap();
        assert_eq!(
            postcard::from_bytes::<MatchStartMsg>(&bytes).unwrap(),
            start
        );
    }

    #[test]
    fn terrain_patch_round_trips() {
        let patch = TerrainPatch {
            changes: vec![(3, 4, Tile::Empty), (3, 5, Tile::Steel)],
            base_destroyed: true,
        };
        let bytes = postcard::to_allocvec(&patch).unwrap();
        assert_eq!(postcard::from_bytes::<TerrainPatch>(&bytes).unwrap(), patch);
    }

    #[test]
    fn empty_state_snapshot_round_trips() {
        let snapshot = StateSnapshot {
            server_tick: 42,
            match_state: MatchState::new(&MatchConfig::default(), 7),
            registry: PlayerRegistry::default(),
            campaign: CampaignState::default(),
            pvp: PvpState::default(),
            effects: ArenaEffects::default(),
            tanks: Vec::new(),
            projectiles: Vec::new(),
            powerups: Vec::new(),
        };
        let bytes = postcard::to_allocvec(&snapshot).unwrap();
        assert_eq!(
            postcard::from_bytes::<StateSnapshot>(&bytes).unwrap(),
            snapshot
        );
    }
}
