//! Shared application resources.

use std::path::PathBuf;

use crate::highscores::HighScores;
use crate::settings::Settings;
use bevy::prelude::*;
use tanks_core::{Direction, MatchConfig};

#[derive(Resource, Clone)]
pub struct GameSettings(pub Settings);

#[derive(Resource, Clone)]
pub struct ConfigPaths {
    pub dir: PathBuf,
}

#[derive(Resource, Clone)]
pub struct HighScoresState(pub HighScores);

#[derive(Resource, Clone, Default)]
pub struct StartupWarning(pub Option<String>);

#[derive(Resource, Clone, Default)]
pub struct PendingMatch(pub Option<PendingMatchRequest>);

#[derive(Resource, Clone, Default)]
pub struct AutoStart(pub Option<PendingMatchRequest>);

/// Debug/QA controller for local campaign players.
#[derive(Resource, Clone, Copy, Default)]
pub struct AutoplayEnabled(pub bool);

/// Test/QA helper: ready the client and start the host match automatically.
#[derive(Resource, Clone, Copy, Default)]
pub struct AutoNetFlow(pub bool);

/// Optional macro-cell guard override for the QA autoplay controller.
#[derive(Resource, Clone, Copy, Default)]
pub struct AutoplayGuard(pub Option<bevy::math::IVec2>);

/// Optional deterministic match seed for QA and benchmarks.
#[derive(Resource, Clone, Copy, Default)]
pub struct MatchSeed(pub Option<u64>);

/// Per-stage guard hints for a full QA autoplay campaign.
#[derive(Resource, Clone, Default)]
pub struct AutoplayGuards(pub Vec<bevy::math::IVec2>);

#[derive(Resource, Clone, Default)]
pub struct AutoNet {
    pub host: Option<(u16, MatchConfig)>,
    pub join: Option<std::net::SocketAddr>,
}

#[derive(Clone, Debug)]
pub struct PendingMatchRequest {
    pub config: MatchConfig,
    pub names: Vec<String>,
    pub initial_score: u64,
    pub online: bool,
}

#[derive(Resource, Clone, Default)]
pub struct LastMatchConfig(pub Option<MatchConfig>);

#[derive(Resource, Clone, Default)]
pub struct LocalInputState {
    pub last_direction: [Option<Direction>; 2],
}

#[derive(Resource, Clone, Default)]
pub struct PauseState {
    pub open: bool,
    pub confirm_restart: bool,
    pub online: bool,
}

#[derive(Resource, Clone, Default)]
pub struct ResultsState {
    pub recorded: bool,
}

#[derive(Resource, Clone, Default)]
pub struct ToastState {
    pub message: Option<String>,
    pub timer: f32,
}

impl ToastState {
    pub fn show(&mut self, message: impl Into<String>) {
        self.message = Some(message.into());
        self.timer = 4.0;
    }
}
