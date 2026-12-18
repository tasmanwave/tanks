//! Application screen state.

use bevy::prelude::*;

#[derive(Debug, Clone, Copy, Default, Eq, PartialEq, Hash, States)]
pub enum AppState {
    #[default]
    Boot,
    MainMenu,
    CampaignSetup,
    PvpSetup,
    HostSetup,
    Join,
    Lobby,
    InMatch,
    Results,
    Settings,
    HighScores,
}

impl AppState {
    pub fn is_match_like(self) -> bool {
        matches!(self, AppState::InMatch | AppState::Results)
    }
}
