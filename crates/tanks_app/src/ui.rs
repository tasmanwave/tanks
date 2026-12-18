//! Menus, setup screens, pause overlay, results, settings, and high scores.

use std::net::SocketAddr;

use crate::highscores::HighScores;
use crate::settings::{GameKey, MAX_NAME_LEN, PlayerAction, PlayerSlot, Settings, WindowMode};
use bevy::app::AppExit;
use bevy::prelude::*;
use bevy::ui_widgets::{Activate, ActivateOnPress, Button as UiButton};
use tanks_core::{
    ConfigError, Difficulty, GameMode, MatchConfig, MatchOutcome, MatchState, PlayerRegistry,
    SimulationPaused,
};

use crate::app::persist_settings;
use crate::audio::AudioCue;
use crate::resources::{
    ConfigPaths, GameSettings, HighScoresState, LastMatchConfig, PauseState, PendingMatch,
    PendingMatchRequest, StartupWarning, ToastState,
};
use crate::states::AppState;
use tanks_net::{ClientNetResource, HostNet, NetCommand, NetCommands};

const SETTINGS_ROW_HEIGHT: f32 = 20.0;
const SETTINGS_COLUMN_WIDTH: f32 = 300.0;
const SETTINGS_COLUMN_GAP: f32 = 16.0;
const SETTINGS_ROOT_GAP: f32 = 6.0;
const SETTINGS_BUTTON_HEIGHT: f32 = 34.0;
const SETTINGS_BUTTON_WIDTH: f32 = 260.0;
/// Approximate rendered heights used by the layout regression test. The
/// Settings screen must fit in 360 logical pixels (720p at 2.0 UI scale).
#[cfg(test)]
const SETTINGS_TITLE_HEIGHT: f32 = 48.0;
#[cfg(test)]
const SETTINGS_BODY_HEIGHT: f32 = 19.0;
#[cfg(test)]
const SETTINGS_HINT_HEIGHT: f32 = 18.0;
#[cfg(test)]
const SETTINGS_COLUMN_ONE_ROWS: usize = 8;
#[cfg(test)]
const SETTINGS_COLUMN_TWO_ROWS: usize = 7;
#[cfg(test)]
const SETTINGS_AVAILABLE_LOGICAL_HEIGHT: f32 = 360.0;
#[cfg(test)]
const SETTINGS_AVAILABLE_LOGICAL_WIDTH: f32 = 640.0;

#[cfg(test)]
fn settings_content_height() -> f32 {
    let columns =
        SETTINGS_COLUMN_ONE_ROWS.max(SETTINGS_COLUMN_TWO_ROWS) as f32 * SETTINGS_ROW_HEIGHT;
    let buttons = SETTINGS_BUTTON_HEIGHT * 2.0;
    let children =
        SETTINGS_TITLE_HEIGHT + SETTINGS_BODY_HEIGHT + columns + buttons + SETTINGS_HINT_HEIGHT;
    let gaps = SETTINGS_ROOT_GAP * 5.0;
    children + gaps
}

#[derive(Resource, Clone, Debug)]
pub struct CampaignDraft {
    pub stage: usize,
    pub players: u8,
    pub difficulty: Difficulty,
    pub focus: usize,
}

impl Default for CampaignDraft {
    fn default() -> Self {
        Self {
            stage: 0,
            players: 1,
            difficulty: Difficulty::Normal,
            focus: 0,
        }
    }
}

impl CampaignDraft {
    /// Build the campaign configuration represented by this draft.
    pub fn match_config(&self) -> MatchConfig {
        MatchConfig {
            mode: GameMode::Campaign,
            stage_index: self.stage,
            local_players: self.players,
            difficulty: self.difficulty,
            ..Default::default()
        }
    }

    /// Human-readable validation error for the current draft, if any.
    pub fn validation_message(&self) -> Option<String> {
        self.match_config()
            .validate_local()
            .err()
            .map(|error| error.to_string())
    }

    /// Inline status line shown on the setup screen.
    pub fn status_text(&self) -> String {
        match self.validation_message() {
            Some(error) => format!("Invalid setup: {error}. Enter will not start."),
            None => format!(
                "Ready: Stage {} | {} local player{} | {} difficulty.",
                self.stage + 1,
                self.players,
                if self.players == 1 { "" } else { "s" },
                self.difficulty.display_name()
            ),
        }
    }

    fn normalize(&mut self) {
        self.stage = self.stage.min(4);
        self.players = self.players.clamp(1, 2);
    }
}

#[derive(Resource, Clone, Debug)]
pub struct PvpDraft {
    pub teams: bool,
    pub arena: usize,
    pub players: u8,
    pub bots: u8,
    pub difficulty: Difficulty,
    pub score_limit: u32,
    pub time_minutes: u32,
    pub friendly_fire: bool,
    pub focus: usize,
}

impl Default for PvpDraft {
    fn default() -> Self {
        Self {
            teams: false,
            arena: 0,
            players: 1,
            bots: 1,
            difficulty: Difficulty::Normal,
            score_limit: 10,
            time_minutes: 5,
            friendly_fire: false,
            focus: 0,
        }
    }
}

impl PvpDraft {
    pub fn total_slots(&self) -> u16 {
        u16::from(self.players) + u16::from(self.bots)
    }

    /// Friendly fire only applies to Team Battle; FFA always disables it.
    pub fn effective_friendly_fire(&self) -> bool {
        self.teams && self.friendly_fire
    }

    /// Build the local PvP configuration represented by this draft.
    pub fn match_config(&self) -> MatchConfig {
        MatchConfig {
            mode: if self.teams {
                GameMode::PvpTeams
            } else {
                GameMode::PvpFfa
            },
            arena_index: self.arena,
            local_players: self.players,
            bots: self.bots,
            difficulty: self.difficulty,
            score_limit: self.score_limit,
            time_limit_secs: self.time_minutes,
            friendly_fire: self.effective_friendly_fire(),
            ..Default::default()
        }
    }

    /// Human-readable validation error for the current draft, if any.
    pub fn validation_message(&self) -> Option<String> {
        self.match_config()
            .validate_local()
            .err()
            .map(|error| error.to_string())
    }

    /// Inline status line shown on the setup screen.
    pub fn status_text(&self) -> String {
        let mode = if self.teams {
            "Team Battle"
        } else {
            "Free-for-All"
        };
        match self.validation_message() {
            Some(error) => format!(
                "Invalid setup ({}/4 slots): {error}. Enter will not start.",
                self.total_slots()
            ),
            None => format!(
                "Ready: {mode} | {} local + {} bots ({}/4 slots){}.",
                self.players,
                self.bots,
                self.total_slots(),
                if self.effective_friendly_fire() {
                    " | friendly fire on"
                } else {
                    ""
                }
            ),
        }
    }

    fn field_count(&self) -> usize {
        if self.teams { 8 } else { 7 }
    }

    fn normalize(&mut self) {
        if !self.teams && self.focus >= self.field_count() {
            self.focus = 0;
        }
        self.arena %= 2;
        self.players = self.players.clamp(1, 2);
        self.bots = self.bots.min(3);
        self.score_limit = self.score_limit.clamp(1, 50);
        self.time_minutes = self.time_minutes.clamp(1, 30);
    }
}

/// Editable rows on the Host setup screen. Rows that do not apply to the
/// selected mode are hidden and skipped by keyboard focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HostField {
    Mode,
    Stage,
    Arena,
    Bots,
    Difficulty,
    Score,
    Time,
    FriendlyFire,
    Port,
}

#[derive(Resource, Clone, Debug)]
pub struct HostDraft {
    pub mode: GameMode,
    pub stage: usize,
    pub arena: usize,
    pub bots: u8,
    pub difficulty: Difficulty,
    pub score_limit: u32,
    pub time_minutes: u32,
    pub friendly_fire: bool,
    pub port: u16,
    pub focus: usize,
}

impl Default for HostDraft {
    fn default() -> Self {
        Self {
            mode: GameMode::Campaign,
            stage: 0,
            arena: 0,
            bots: 1,
            difficulty: Difficulty::Normal,
            score_limit: 10,
            time_minutes: 5,
            friendly_fire: false,
            port: 7777,
            focus: 0,
        }
    }
}

impl HostDraft {
    const MODES: [GameMode; 3] = [GameMode::Campaign, GameMode::PvpFfa, GameMode::PvpTeams];

    fn fields(&self) -> Vec<HostField> {
        let mut fields = vec![HostField::Mode];
        match self.mode {
            GameMode::Campaign => {
                fields.push(HostField::Stage);
                fields.push(HostField::Difficulty);
            }
            GameMode::PvpFfa | GameMode::PvpTeams => {
                fields.push(HostField::Arena);
                fields.push(HostField::Bots);
                fields.push(HostField::Difficulty);
                fields.push(HostField::Score);
                fields.push(HostField::Time);
                if self.mode == GameMode::PvpTeams {
                    fields.push(HostField::FriendlyFire);
                }
            }
        }
        fields.push(HostField::Port);
        fields
    }

    fn active_field(&self) -> HostField {
        let fields = self.fields();
        fields[self.focus.min(fields.len() - 1)]
    }

    pub fn total_slots(&self) -> u16 {
        if self.mode.is_pvp() {
            1 + u16::from(self.bots)
        } else {
            1
        }
    }

    pub fn effective_friendly_fire(&self) -> bool {
        self.mode == GameMode::PvpTeams && self.friendly_fire
    }

    /// Build the host match configuration. The host always occupies one local
    /// slot; connected clients are added by the network session later.
    pub fn match_config(&self) -> MatchConfig {
        match self.mode {
            GameMode::Campaign => MatchConfig {
                mode: GameMode::Campaign,
                stage_index: self.stage,
                local_players: 1,
                difficulty: self.difficulty,
                ..Default::default()
            },
            GameMode::PvpFfa | GameMode::PvpTeams => MatchConfig {
                mode: self.mode,
                arena_index: self.arena,
                local_players: 1,
                bots: self.bots,
                difficulty: self.difficulty,
                score_limit: self.score_limit,
                time_limit_secs: self.time_minutes,
                friendly_fire: self.effective_friendly_fire(),
                ..Default::default()
            },
        }
    }

    /// Human-readable validation error for the current draft, if any.
    pub fn validation_message(&self) -> Option<String> {
        if !(1024..=65535).contains(&self.port) {
            return Some("Host port must be between 1024 and 65535".to_string());
        }
        self.match_config()
            .validate_local()
            .err()
            .map(|error| error.to_string())
    }

    /// Inline status line shown on the setup screen.
    pub fn status_text(&self) -> String {
        match self.validation_message() {
            Some(error) => format!("Cannot host: {error}."),
            None => format!(
                "Ready: {} | UDP {} | {}/4 slots{}.",
                self.mode.display_name(),
                self.port,
                self.total_slots(),
                if self.effective_friendly_fire() {
                    " | friendly fire on"
                } else {
                    ""
                }
            ),
        }
    }

    fn cycle_mode(&mut self, forward: bool) {
        let index = Self::MODES
            .iter()
            .position(|mode| *mode == self.mode)
            .unwrap_or(0);
        let next = if forward {
            (index + 1) % Self::MODES.len()
        } else {
            (index + Self::MODES.len() - 1) % Self::MODES.len()
        };
        self.mode = Self::MODES[next];
        self.normalize();
    }

    fn normalize(&mut self) {
        self.stage = self.stage.min(4);
        self.arena %= 2;
        self.bots = self.bots.min(3);
        self.score_limit = self.score_limit.clamp(1, 50);
        self.time_minutes = self.time_minutes.clamp(1, 30);
        self.focus = self.focus.min(self.fields().len() - 1);
    }
}

#[derive(Resource, Clone, Debug, Default)]
pub struct JoinDraft {
    pub address: String,
    pub port: String,
    pub focus: usize,
}

impl JoinDraft {
    /// Host:port endpoint assembled from the retained fields. An address that
    /// already carries a port takes precedence over the separate port field.
    pub fn endpoint(&self) -> String {
        let address = self.address.trim();
        let port = self.port.trim();
        if address.contains(':') {
            address.to_string()
        } else if port.is_empty() {
            format!("{address}:7777")
        } else {
            format!("{address}:{port}")
        }
    }

    /// Parse the currently retained values into a socket address.
    pub fn socket_addr(&self) -> Result<SocketAddr, String> {
        self.endpoint()
            .parse()
            .map_err(|_| "Enter a valid host:port address, for example 127.0.0.1:7777".to_string())
    }

    /// Neutral status text when no connection attempt is underway.
    pub fn idle_status_text(&self) -> String {
        if self.address.trim().is_empty() {
            return "Not connected. Enter a host address and port, then press Enter.".to_string();
        }
        match self.socket_addr() {
            Ok(endpoint) => format!("Not connected. Press Enter to connect to {endpoint}."),
            Err(error) => error,
        }
    }
}

/// Builds a validated local match request, or returns the blocking error.
fn local_match_request(
    config: MatchConfig,
    settings: &Settings,
) -> Result<PendingMatchRequest, ConfigError> {
    config.validate_local()?;
    Ok(PendingMatchRequest {
        names: local_names(settings, config.local_players),
        config,
        initial_score: 0,
        online: false,
    })
}

#[derive(Resource, Clone, Debug, Default)]
pub struct SettingsUi {
    pub focus: usize,
    pub rebind: Option<(usize, PlayerAction)>,
    pub rebind_armed: bool,
    pub return_state: Option<AppState>,
}

#[derive(Resource, Clone, Debug, Default)]
pub struct HighScoreUi {
    pub confirm_clear: bool,
}

#[derive(Resource, Clone, Debug, Default)]
pub struct UiSelection {
    pub actions: Vec<UiAction>,
    pub selected: usize,
}

#[derive(Resource, Clone, Debug, Default)]
pub struct PendingUiAction(pub Option<UiAction>);

#[derive(Resource, Clone, Debug, Default)]
pub struct ConfirmQuit(pub bool);

#[derive(Resource, Clone, Debug, Default)]
pub struct RestartRequest(pub bool);

#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub enum UiAction {
    OpenCampaign,
    OpenPvp,
    OpenHost,
    OpenJoin,
    OpenHighScores,
    OpenSettings,
    Quit,
    Back,
    StartCampaign,
    StartPvp,
    StartHost,
    Connect,
    Resume,
    RestartMatch,
    ConfirmRestart,
    CancelRestart,
    ReloadStage,
    QuitToMenu,
    LeaveMatch,
    RetryCampaign,
    Rematch,
    NewCampaign,
    ClearScores,
    ResetSettings,
    StartHostMatch,
    ToggleReady,
    KickLast,
}

#[derive(Component, Clone, Copy)]
enum UiValue {
    CampaignStage,
    CampaignPlayers,
    CampaignDifficulty,
    PvpMode,
    PvpArena,
    PvpPlayers,
    PvpBots,
    PvpDifficulty,
    PvpScore,
    PvpTime,
    PvpFriendlyFire,
    PvpStatus,
    CampaignStatus,
    PlayerName,
    MasterVolume,
    EffectsVolume,
    WindowMode,
    UiScale,
    Binding(usize, PlayerAction),
    JoinAddress,
    JoinPort,
    JoinStatus,
    HostMode,
    HostStage,
    HostArena,
    HostBots,
    HostDifficulty,
    HostScore,
    HostTime,
    HostFriendlyFire,
    HostPort,
    HostStatus,
    Lobby,
    Hint,
    HighScores,
}

#[derive(Component)]
struct ScreenRoot;

/// Conditional visibility for a setup row. Rows that do not apply to the
/// selected mode are collapsed with `Display::None` rather than merely hidden
/// so they do not consume layout space.
#[derive(Component, Clone, Copy, Default)]
struct SetupRow {
    teams_friendly_fire: bool,
    host_campaign: bool,
    host_pvp: bool,
}

#[derive(Component)]
struct PauseRoot;

#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum LobbyRole {
    Host,
    Client,
    Either,
    Back,
}

#[derive(Component)]
struct ToastText;

pub struct UiPlugin;

impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CampaignDraft>()
            .init_resource::<PvpDraft>()
            .init_resource::<HostDraft>()
            .init_resource::<JoinDraft>()
            .init_resource::<SettingsUi>()
            .init_resource::<HighScoreUi>()
            .init_resource::<UiSelection>()
            .init_resource::<PendingUiAction>()
            .init_resource::<ConfirmQuit>()
            .init_resource::<RestartRequest>()
            .add_systems(Startup, spawn_toast)
            .add_systems(OnEnter(AppState::MainMenu), spawn_main_menu)
            .add_systems(OnEnter(AppState::CampaignSetup), spawn_campaign_setup)
            .add_systems(OnEnter(AppState::PvpSetup), spawn_pvp_setup)
            .add_systems(OnEnter(AppState::HostSetup), spawn_host_setup)
            .add_systems(OnEnter(AppState::Join), spawn_join)
            .add_systems(OnEnter(AppState::Lobby), spawn_lobby)
            .add_systems(OnEnter(AppState::Settings), spawn_settings)
            .add_systems(OnEnter(AppState::HighScores), spawn_high_scores)
            .add_systems(OnEnter(AppState::Results), spawn_results)
            .add_systems(OnEnter(AppState::InMatch), cleanup_screens)
            .add_observer(on_button_activate)
            .add_systems(
                Update,
                (
                    menu_keyboard,
                    high_scores_keyboard,
                    campaign_keyboard,
                    pvp_keyboard,
                    settings_keyboard,
                    settings_name_input,
                    settings_capture_key,
                    join_keyboard,
                    host_keyboard,
                    refresh_setup_visibility,
                    lobby_keyboard,
                    lobby_config_keyboard,
                    refresh_lobby_controls,
                    update_values,
                    highlight_selection,
                    sync_pause_overlay,
                    pause_keyboard,
                    update_toast,
                    apply_display_settings,
                    save_settings_on_change,
                ),
            )
            .add_systems(
                Update,
                (
                    apply_nav_action,
                    apply_network_action,
                    apply_match_action,
                    apply_score_setting_action,
                ),
            )
            .add_systems(OnEnter(AppState::MainMenu), show_startup_warning);
    }
}

fn screen_root(
    commands: &mut Commands,
    rows: Query<Entity, With<ScreenRoot>>,
    transparent: bool,
) -> Entity {
    screen_root_with_gap(commands, rows, transparent, 8.0)
}

fn screen_root_with_gap(
    commands: &mut Commands,
    rows: Query<Entity, With<ScreenRoot>>,
    transparent: bool,
    row_gap: f32,
) -> Entity {
    for entity in &rows {
        commands.entity(entity).despawn();
    }
    commands
        .spawn((
            ScreenRoot,
            Node {
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                row_gap: px(row_gap),
                ..default()
            },
            BackgroundColor(if transparent {
                Color::srgba(0.01, 0.02, 0.015, 0.94)
            } else {
                Color::srgb(0.025, 0.04, 0.03)
            }),
        ))
        .id()
}

fn title(parent: &mut ChildSpawnerCommands, text: &str, size: f32) {
    parent.spawn((
        Text::new(text),
        TextFont {
            font_size: FontSize::Px(size),
            ..default()
        },
        TextColor(Color::srgb(0.86, 0.92, 0.72)),
    ));
}

fn body_text(parent: &mut ChildSpawnerCommands, text: &str) {
    parent.spawn((
        Text::new(text),
        TextFont {
            font_size: FontSize::Px(16.0),
            ..default()
        },
        TextColor(Color::srgb(0.78, 0.84, 0.72)),
    ));
}

fn value_row(parent: &mut ChildSpawnerCommands, label: &str, field: UiValue) {
    value_row_marked(parent, label, field, SetupRow::default());
}

fn value_row_marked(
    parent: &mut ChildSpawnerCommands,
    label: &str,
    field: UiValue,
    setup_row: SetupRow,
) {
    parent
        .spawn((
            setup_row,
            Node {
                width: percent(100),
                max_width: px(520),
                flex_direction: FlexDirection::Row,
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .with_children(|row| {
            row.spawn((
                Text::new(label),
                TextFont {
                    font_size: FontSize::Px(17.0),
                    ..default()
                },
                TextColor(Color::srgb(0.72, 0.8, 0.7)),
            ));
            row.spawn((
                Text::new(""),
                TextFont {
                    font_size: FontSize::Px(17.0),
                    ..default()
                },
                TextColor(Color::srgb(1.0, 0.9, 0.55)),
                field,
            ));
        });
}

fn status_text(parent: &mut ChildSpawnerCommands, field: UiValue) {
    parent.spawn((
        Text::new(""),
        TextFont {
            font_size: FontSize::Px(15.0),
            ..default()
        },
        TextColor(Color::srgb(0.94, 0.78, 0.45)),
        Node {
            width: percent(80),
            max_width: px(720),
            ..default()
        },
        field,
    ));
}

/// Compact row used by the Settings screen so all 15 fields fit at 720p,
/// including at 2.0 UI scale.
fn compact_value_row(parent: &mut ChildSpawnerCommands, label: &str, field: UiValue) {
    parent
        .spawn(Node {
            width: percent(100),
            height: px(SETTINGS_ROW_HEIGHT),
            flex_direction: FlexDirection::Row,
            justify_content: JustifyContent::SpaceBetween,
            align_items: AlignItems::Center,
            ..default()
        })
        .with_children(|row| {
            row.spawn((
                Text::new(label),
                TextFont {
                    font_size: FontSize::Px(15.0),
                    ..default()
                },
                TextColor(Color::srgb(0.72, 0.8, 0.7)),
            ));
            row.spawn((
                Text::new(""),
                TextFont {
                    font_size: FontSize::Px(15.0),
                    ..default()
                },
                TextColor(Color::srgb(1.0, 0.9, 0.55)),
                field,
            ));
        });
}

fn spawn_button(parent: &mut ChildSpawnerCommands, label: &str, action: UiAction) {
    parent
        .spawn((
            UiButton,
            ActivateOnPress,
            action,
            Node {
                width: px(340),
                height: px(42),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(Color::srgb(0.10, 0.16, 0.12)),
        ))
        .with_children(|button| {
            button.spawn((
                Text::new(label),
                TextFont {
                    font_size: FontSize::Px(19.0),
                    ..default()
                },
                TextColor(Color::srgb(0.9, 0.95, 0.82)),
            ));
        });
}

fn spawn_compact_button(parent: &mut ChildSpawnerCommands, label: &str, action: UiAction) {
    parent
        .spawn((
            UiButton,
            ActivateOnPress,
            action,
            Node {
                width: px(SETTINGS_BUTTON_WIDTH),
                height: px(SETTINGS_BUTTON_HEIGHT),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(Color::srgb(0.10, 0.16, 0.12)),
        ))
        .with_children(|button| {
            button.spawn((
                Text::new(label),
                TextFont {
                    font_size: FontSize::Px(17.0),
                    ..default()
                },
                TextColor(Color::srgb(0.9, 0.95, 0.82)),
            ));
        });
}

fn spawn_lobby_button(
    parent: &mut ChildSpawnerCommands,
    label: &str,
    action: UiAction,
    role: LobbyRole,
) {
    parent
        .spawn((
            UiButton,
            ActivateOnPress,
            action,
            role,
            Visibility::Hidden,
            Node {
                width: px(340),
                height: px(42),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(Color::srgb(0.10, 0.16, 0.12)),
        ))
        .with_children(|button| {
            button.spawn((
                Text::new(label),
                TextFont {
                    font_size: FontSize::Px(19.0),
                    ..default()
                },
                TextColor(Color::srgb(0.9, 0.95, 0.82)),
            ));
        });
}

fn spawn_main_menu(
    mut commands: Commands,
    rows: Query<Entity, With<ScreenRoot>>,
    mut selection: ResMut<UiSelection>,
    content: Res<crate::assets::ContentState>,
) {
    let actions = vec![
        UiAction::OpenCampaign,
        UiAction::OpenPvp,
        UiAction::OpenHost,
        UiAction::OpenJoin,
        UiAction::OpenHighScores,
        UiAction::OpenSettings,
        UiAction::Quit,
    ];
    *selection = UiSelection {
        actions: actions.clone(),
        selected: 0,
    };
    let root = screen_root(&mut commands, rows, false);
    commands.entity(root).with_children(|parent| {
        title(parent, "TANKS", 62.0);
        body_text(parent, "Battle City-style co-op and PvP | Rust + Bevy");
        body_text(
            parent,
            "Up/Down selects | Enter activates | mouse works | 1-7 quick select",
        );
        for (label, action) in [
            ("Campaign Co-op", UiAction::OpenCampaign),
            ("Local PvP", UiAction::OpenPvp),
            ("Host Game", UiAction::OpenHost),
            ("Join Game", UiAction::OpenJoin),
            ("High Scores", UiAction::OpenHighScores),
            ("Settings", UiAction::OpenSettings),
            ("Quit", UiAction::Quit),
        ] {
            spawn_button(parent, label, action);
        }
        if let Some(error) = content.error.as_deref() {
            body_text(parent, &format!("Content load error: {error}"));
        }
        body_text(parent, "Esc: back");
    });
}

fn spawn_campaign_setup(mut commands: Commands, rows: Query<Entity, With<ScreenRoot>>) {
    let root = screen_root(&mut commands, rows, false);
    commands.entity(root).with_children(|parent| {
        title(parent, "Campaign Co-op", 40.0);
        body_text(
            parent,
            "Up/Down choose a row | Left/Right change | Enter start | Esc back",
        );
        value_row(parent, "Starting stage", UiValue::CampaignStage);
        value_row(parent, "Local players", UiValue::CampaignPlayers);
        value_row(parent, "Enemy difficulty", UiValue::CampaignDifficulty);
        status_text(parent, UiValue::CampaignStatus);
        spawn_button(parent, "Start Campaign", UiAction::StartCampaign);
        spawn_button(parent, "Back", UiAction::Back);
    });
}

fn spawn_pvp_setup(mut commands: Commands, rows: Query<Entity, With<ScreenRoot>>) {
    let root = screen_root(&mut commands, rows, false);
    commands.entity(root).with_children(|parent| {
        title(parent, "Local PvP", 40.0);
        body_text(
            parent,
            "Up/Down choose a row | Left/Right change | Enter start | Esc back",
        );
        value_row(parent, "Mode", UiValue::PvpMode);
        value_row(parent, "Arena", UiValue::PvpArena);
        value_row(parent, "Local players", UiValue::PvpPlayers);
        value_row(parent, "Bots", UiValue::PvpBots);
        value_row(parent, "Bot difficulty", UiValue::PvpDifficulty);
        value_row(parent, "Score limit", UiValue::PvpScore);
        value_row(parent, "Time limit", UiValue::PvpTime);
        value_row_marked(
            parent,
            "Friendly fire",
            UiValue::PvpFriendlyFire,
            SetupRow {
                teams_friendly_fire: true,
                ..Default::default()
            },
        );
        status_text(parent, UiValue::PvpStatus);
        spawn_button(parent, "Start PvP", UiAction::StartPvp);
        spawn_button(parent, "Back", UiAction::Back);
    });
}

fn spawn_host_setup(mut commands: Commands, rows: Query<Entity, With<ScreenRoot>>) {
    let root = screen_root(&mut commands, rows, false);
    commands.entity(root).with_children(|parent| {
        title(parent, "Host Game", 40.0);
        body_text(
            parent,
            "Up/Down choose a row | Left/Right change | M cycles mode | digits edit port | Enter creates lobby",
        );
        value_row(parent, "Mode", UiValue::HostMode);
        value_row_marked(
            parent,
            "Starting stage",
            UiValue::HostStage,
            SetupRow {
                host_campaign: true,
                ..Default::default()
            },
        );
        value_row_marked(
            parent,
            "Arena",
            UiValue::HostArena,
            SetupRow {
                host_pvp: true,
                ..Default::default()
            },
        );
        value_row_marked(
            parent,
            "Bots",
            UiValue::HostBots,
            SetupRow {
                host_pvp: true,
                ..Default::default()
            },
        );
        value_row(parent, "Difficulty", UiValue::HostDifficulty);
        value_row_marked(
            parent,
            "Score limit",
            UiValue::HostScore,
            SetupRow {
                host_pvp: true,
                ..Default::default()
            },
        );
        value_row_marked(
            parent,
            "Time limit",
            UiValue::HostTime,
            SetupRow {
                host_pvp: true,
                ..Default::default()
            },
        );
        value_row_marked(
            parent,
            "Friendly fire",
            UiValue::HostFriendlyFire,
            SetupRow {
                teams_friendly_fire: true,
                host_pvp: true,
                ..Default::default()
            },
        );
        value_row(parent, "Host port (1024-65535)", UiValue::HostPort);
        status_text(parent, UiValue::HostStatus);
        spawn_button(parent, "Create Lobby", UiAction::StartHost);
        spawn_button(parent, "Back", UiAction::Back);
    });
}

fn spawn_join(mut commands: Commands, rows: Query<Entity, With<ScreenRoot>>) {
    let root = screen_root(&mut commands, rows, false);
    commands.entity(root).with_children(|parent| {
        title(parent, "Join Game", 40.0);
        body_text(
            parent,
            "Type the host address and port. Enter connects; Esc goes back.",
        );
        value_row(parent, "Host address", UiValue::JoinAddress);
        value_row(parent, "Port", UiValue::JoinPort);
        value_row(parent, "Status", UiValue::JoinStatus);
        spawn_button(parent, "Connect", UiAction::Connect);
        spawn_button(parent, "Back", UiAction::Back);
    });
}

fn spawn_lobby(mut commands: Commands, rows: Query<Entity, With<ScreenRoot>>) {
    let root = screen_root(&mut commands, rows, false);
    commands.entity(root).with_children(|parent| {
        title(parent, "Lobby", 40.0);
        body_text(
            parent,
            "Host: Enter starts · K kicks · M mode · A arena · B bots · -/+ score · [/] time · T teams\nClient: R toggles ready · Esc leaves the session",
        );
        parent.spawn((
            Text::new(""),
            TextFont {
                font_size: FontSize::Px(17.0),
                ..default()
            },
            TextColor(Color::srgb(0.86, 0.9, 0.72)),
            UiValue::Lobby,
        ));
        spawn_lobby_button(
            parent,
            "Start Match",
            UiAction::StartHostMatch,
            LobbyRole::Host,
        );
        spawn_lobby_button(
            parent,
            "Kick Newest Client",
            UiAction::KickLast,
            LobbyRole::Host,
        );
        spawn_lobby_button(
            parent,
            "Toggle Ready",
            UiAction::ToggleReady,
            LobbyRole::Client,
        );
        spawn_lobby_button(
            parent,
            "Leave Session",
            UiAction::LeaveMatch,
            LobbyRole::Either,
        );
        spawn_lobby_button(parent, "Back", UiAction::Back, LobbyRole::Back);
    });
}

fn refresh_lobby_controls(
    state: Res<State<AppState>>,
    host: Option<Res<HostNet>>,
    client: Option<Res<ClientNetResource>>,
    mut last: Local<(bool, bool)>,
    mut selection: ResMut<UiSelection>,
    mut buttons: Query<(&LobbyRole, &mut Visibility)>,
) {
    if state.get() != &AppState::Lobby {
        *last = (false, false);
        return;
    }
    let is_host = host.as_ref().is_some_and(|host| host.active);
    let is_client = client.as_ref().is_some_and(|client| client.0.active);
    for (role, mut visibility) in &mut buttons {
        let visible = match role {
            LobbyRole::Host => is_host,
            LobbyRole::Client => is_client,
            LobbyRole::Either => is_host || is_client,
            LobbyRole::Back => !is_host && !is_client,
        };
        *visibility = if visible {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
    if *last == (is_host, is_client) {
        return;
    }
    *last = (is_host, is_client);
    let actions = if is_host {
        vec![
            UiAction::StartHostMatch,
            UiAction::KickLast,
            UiAction::LeaveMatch,
        ]
    } else if is_client {
        vec![UiAction::ToggleReady, UiAction::LeaveMatch]
    } else {
        vec![UiAction::Back]
    };
    *selection = UiSelection {
        actions,
        selected: 0,
    };
}

fn setup_row_visible(
    setup_row: &SetupRow,
    state: &AppState,
    pvp: &PvpDraft,
    host: &HostDraft,
) -> bool {
    let on_pvp_setup = state == &AppState::PvpSetup;
    let on_host_setup = state == &AppState::HostSetup;
    let teams_friendly_fire =
        (on_pvp_setup && pvp.teams) || (on_host_setup && host.mode == GameMode::PvpTeams);
    let host_campaign = on_host_setup && host.mode == GameMode::Campaign;
    let host_pvp = on_host_setup && host.mode.is_pvp();
    (!setup_row.teams_friendly_fire || teams_friendly_fire)
        && (!setup_row.host_campaign || host_campaign)
        && (!setup_row.host_pvp || host_pvp)
}

fn refresh_setup_visibility(
    state: Res<State<AppState>>,
    pvp: Res<PvpDraft>,
    host: Res<HostDraft>,
    mut rows: Query<(&SetupRow, &mut Node)>,
) {
    for (setup_row, mut node) in &mut rows {
        node.display = if setup_row_visible(setup_row, state.get(), &pvp, &host) {
            Display::Flex
        } else {
            Display::None
        };
    }
}

fn spawn_settings(
    mut commands: Commands,
    rows: Query<Entity, With<ScreenRoot>>,
    mut ui: ResMut<SettingsUi>,
) {
    ui.focus = 0;
    ui.rebind = None;
    ui.rebind_armed = false;
    let root = screen_root_with_gap(&mut commands, rows, false, SETTINGS_ROOT_GAP);
    commands.entity(root).with_children(|parent| {
        title(parent, "Settings", 40.0);
        body_text(
            parent,
            "Up/Down | Left/Right | Enter rebind | F5 reset | Esc saves",
        );
        parent
            .spawn(Node {
                flex_direction: FlexDirection::Row,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::FlexStart,
                column_gap: px(SETTINGS_COLUMN_GAP),
                ..default()
            })
            .with_children(|columns| {
                columns
                    .spawn(Node {
                        width: px(SETTINGS_COLUMN_WIDTH),
                        flex_direction: FlexDirection::Column,
                        row_gap: px(0),
                        ..default()
                    })
                    .with_children(|column| {
                        compact_value_row(column, "Player name", UiValue::PlayerName);
                        compact_value_row(column, "Master volume", UiValue::MasterVolume);
                        compact_value_row(column, "Effects volume", UiValue::EffectsVolume);
                        compact_value_row(column, "Window mode", UiValue::WindowMode);
                        compact_value_row(column, "UI scale", UiValue::UiScale);
                        for action in &PlayerAction::ALL[..3] {
                            compact_value_row(
                                column,
                                &format!("{} {action:?}", PlayerSlot::Player1),
                                UiValue::Binding(0, *action),
                            );
                        }
                    });
                columns
                    .spawn(Node {
                        width: px(SETTINGS_COLUMN_WIDTH),
                        flex_direction: FlexDirection::Column,
                        row_gap: px(0),
                        ..default()
                    })
                    .with_children(|column| {
                        for action in &PlayerAction::ALL[3..] {
                            compact_value_row(
                                column,
                                &format!("{} {action:?}", PlayerSlot::Player1),
                                UiValue::Binding(0, *action),
                            );
                        }
                        for action in PlayerAction::ALL {
                            compact_value_row(
                                column,
                                &format!("{} {action:?}", PlayerSlot::Player2),
                                UiValue::Binding(1, action),
                            );
                        }
                    });
            });
        spawn_compact_button(parent, "Reset to Defaults", UiAction::ResetSettings);
        spawn_compact_button(parent, "Back", UiAction::Back);
        parent.spawn((
            Text::new(""),
            TextFont {
                font_size: FontSize::Px(14.0),
                ..default()
            },
            TextColor(Color::srgb(0.6, 0.8, 0.6)),
            UiValue::Hint,
        ));
    });
}

fn spawn_high_scores(
    mut commands: Commands,
    rows: Query<Entity, With<ScreenRoot>>,
    mut ui: ResMut<HighScoreUi>,
    mut selection: ResMut<UiSelection>,
) {
    ui.confirm_clear = false;
    *selection = UiSelection {
        actions: vec![UiAction::ClearScores, UiAction::Back],
        selected: 0,
    };
    let root = screen_root(&mut commands, rows, false);
    commands.entity(root).with_children(|parent| {
        title(parent, "High Scores", 40.0);
        parent.spawn((
            Text::new(""),
            TextFont {
                font_size: FontSize::Px(17.0),
                ..default()
            },
            TextColor(Color::srgb(0.86, 0.9, 0.72)),
            UiValue::HighScores,
        ));
        spawn_button(
            parent,
            "Clear Scores (confirm with a second press)",
            UiAction::ClearScores,
        );
        spawn_button(parent, "Back", UiAction::Back);
    });
}

fn result_title(state: &MatchState, registry: Option<&PlayerRegistry>) -> String {
    match state.outcome.as_ref() {
        Some(MatchOutcome::Winner(id)) => registry
            .and_then(|registry| registry.get(*id))
            .map(|player| format!("{} WINS", player.name.to_uppercase()))
            .unwrap_or_else(|| MatchOutcome::Winner(*id).display()),
        Some(outcome) => outcome.display(),
        None => "MATCH ENDED".to_string(),
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_results(
    mut commands: Commands,
    rows: Query<Entity, With<ScreenRoot>>,
    state: Option<Res<MatchState>>,
    registry: Option<Res<PlayerRegistry>>,
    config: Option<Res<MatchConfig>>,
    host_net: Option<Res<HostNet>>,
    client_net: Option<Res<ClientNetResource>>,
    mut selection: ResMut<UiSelection>,
) {
    let Some(state) = state else {
        return;
    };
    let online = host_net.as_ref().is_some_and(|host| host.active)
        || client_net.as_ref().is_some_and(|client| client.0.active);
    if online {
        *selection = UiSelection {
            actions: vec![UiAction::QuitToMenu],
            selected: 0,
        };
        let root = screen_root(&mut commands, rows, true);
        commands.entity(root).with_children(|parent| {
            title(parent, &result_title(&state, registry.as_deref()), 48.0);
            body_text(
                parent,
                &format!(
                    "Online session | score {} | enemies destroyed {}",
                    state.score, state.enemies_destroyed
                ),
            );
            if let Some(registry) = registry.as_ref() {
                for player in registry.displayed() {
                    body_text(
                        parent,
                        &format!(
                            "{}#{}  kills {}  deaths {}  score {}",
                            player.name, player.id, player.kills, player.deaths, player.score
                        ),
                    );
                }
            }
            if let Some(config) = config.as_ref() {
                body_text(parent, &format!("Mode: {}", config.mode.display_name()));
                if config.mode == GameMode::PvpTeams {
                    body_text(
                        parent,
                        &format!(
                            "Team 1  {} : {}  Team 2",
                            state.team_scores[0], state.team_scores[1]
                        ),
                    );
                }
            }
            spawn_button(parent, "Leave Session", UiAction::QuitToMenu);
        });
        return;
    }
    let mut actions = Vec::new();
    if let Some(config) = config.as_ref() {
        if config.mode == GameMode::Campaign {
            actions.push(if state.outcome == Some(MatchOutcome::Victory) {
                UiAction::NewCampaign
            } else {
                UiAction::RetryCampaign
            });
        } else {
            actions.push(UiAction::Rematch);
        }
    }
    actions.push(UiAction::OpenHighScores);
    actions.push(UiAction::QuitToMenu);
    *selection = UiSelection {
        actions: actions.clone(),
        selected: 0,
    };
    let root = screen_root(&mut commands, rows, true);
    commands.entity(root).with_children(|parent| {
        let outcome = result_title(&state, registry.as_deref());
        title(parent, &outcome, 48.0);
        body_text(
            parent,
            &format!(
                "Score {}   Stages cleared {}   Enemies destroyed {}   Time {:.1}s",
                state.score, state.stages_cleared, state.enemies_destroyed, state.elapsed
            ),
        );
        if let Some(registry) = registry.as_ref() {
            for player in registry.displayed() {
                body_text(
                    parent,
                    &format!(
                        "{}#{}  kills {}  deaths {}  score {}",
                        player.name, player.id, player.kills, player.deaths, player.score
                    ),
                );
            }
        }
        if let Some(config) = config.as_ref() {
            body_text(parent, &format!("Mode: {}", config.mode.display_name()));
            if config.mode == GameMode::PvpTeams {
                body_text(
                    parent,
                    &format!(
                        "Team 1  {} : {}  Team 2",
                        state.team_scores[0], state.team_scores[1]
                    ),
                );
            }
        }
        if config
            .as_ref()
            .is_some_and(|config| config.mode == GameMode::Campaign)
        {
            spawn_button(parent, "Retry / New Campaign", actions[0].clone());
        } else {
            spawn_button(parent, "Rematch", actions[0].clone());
        }
        spawn_button(parent, "High Scores", UiAction::OpenHighScores);
        spawn_button(parent, "Main Menu", UiAction::QuitToMenu);
    });
}

fn cleanup_screens(mut commands: Commands, rows: Query<Entity, With<ScreenRoot>>) {
    for entity in &rows {
        commands.entity(entity).despawn();
    }
}

fn spawn_toast(mut commands: Commands) {
    commands.spawn((
        ToastText,
        Text::new(""),
        TextFont {
            font_size: FontSize::Px(18.0),
            ..default()
        },
        TextColor(Color::srgb(1.0, 0.86, 0.45)),
        Node {
            position_type: PositionType::Absolute,
            bottom: px(22),
            left: percent(30),
            width: percent(40),
            justify_content: JustifyContent::Center,
            ..default()
        },
        GlobalZIndex(1000),
    ));
}

fn show_startup_warning(
    warning: Res<StartupWarning>,
    mut toast: ResMut<ToastState>,
    mut shown: Local<bool>,
) {
    if *shown {
        return;
    }
    *shown = true;
    if let Some(warning) = warning.0.clone() {
        toast.show(warning);
    }
}

fn on_button_activate(
    trigger: On<Activate>,
    actions: Query<&UiAction>,
    mut pending: ResMut<PendingUiAction>,
    mut cue: MessageWriter<AudioCue>,
) {
    if let Ok(action) = actions.get(trigger.entity) {
        pending.0 = Some(action.clone());
        cue.write(AudioCue::UiClick);
    }
}

fn menu_keyboard(
    keys: Res<ButtonInput<KeyCode>>,
    state: Res<State<AppState>>,
    mut selection: ResMut<UiSelection>,
    mut pending: ResMut<PendingUiAction>,
) {
    if !matches!(state.get(), AppState::MainMenu | AppState::Results) {
        return;
    }
    let len = selection.actions.len().max(1);
    if keys.just_pressed(KeyCode::ArrowDown) || keys.just_pressed(KeyCode::KeyS) {
        selection.selected = (selection.selected + 1) % len;
    }
    if keys.just_pressed(KeyCode::ArrowUp) || keys.just_pressed(KeyCode::KeyW) {
        selection.selected = (selection.selected + len - 1) % len;
    }
    if keys.just_pressed(KeyCode::Enter)
        && let Some(action) = selection.actions.get(selection.selected)
    {
        pending.0 = Some(action.clone());
    }
    if state.get() == &AppState::MainMenu {
        for (index, key) in [
            KeyCode::Digit1,
            KeyCode::Digit2,
            KeyCode::Digit3,
            KeyCode::Digit4,
            KeyCode::Digit5,
            KeyCode::Digit6,
            KeyCode::Digit7,
        ]
        .into_iter()
        .enumerate()
        {
            if keys.just_pressed(key)
                && let Some(action) = selection.actions.get(index)
            {
                pending.0 = Some(action.clone());
            }
        }
    }
    if keys.just_pressed(KeyCode::Escape) && state.get() == &AppState::Results {
        pending.0 = Some(UiAction::QuitToMenu);
    }
}

fn high_scores_keyboard(
    keys: Res<ButtonInput<KeyCode>>,
    state: Res<State<AppState>>,
    mut selection: ResMut<UiSelection>,
    mut pending: ResMut<PendingUiAction>,
) {
    if state.get() != &AppState::HighScores {
        return;
    }
    let len = selection.actions.len().max(1);
    if keys.just_pressed(KeyCode::ArrowDown) || keys.just_pressed(KeyCode::KeyS) {
        selection.selected = (selection.selected + 1) % len;
    }
    if keys.just_pressed(KeyCode::ArrowUp) || keys.just_pressed(KeyCode::KeyW) {
        selection.selected = (selection.selected + len - 1) % len;
    }
    if keys.just_pressed(KeyCode::Enter)
        && let Some(action) = selection.actions.get(selection.selected)
    {
        pending.0 = Some(action.clone());
    }
    if keys.just_pressed(KeyCode::Escape) {
        pending.0 = Some(UiAction::Back);
    }
}

fn campaign_keyboard(
    keys: Res<ButtonInput<KeyCode>>,
    state: Res<State<AppState>>,
    mut draft: ResMut<CampaignDraft>,
    mut pending: ResMut<PendingUiAction>,
) {
    if state.get() != &AppState::CampaignSetup {
        return;
    }
    if keys.just_pressed(KeyCode::Escape) {
        pending.0 = Some(UiAction::Back);
        return;
    }
    if keys.just_pressed(KeyCode::Enter) {
        pending.0 = Some(UiAction::StartCampaign);
        return;
    }
    if keys.just_pressed(KeyCode::ArrowUp) || keys.just_pressed(KeyCode::Tab) {
        draft.focus = (draft.focus + 2) % 3;
    }
    if keys.just_pressed(KeyCode::ArrowDown) {
        draft.focus = (draft.focus + 1) % 3;
    }
    let increase = keys.just_pressed(KeyCode::ArrowRight) || keys.just_pressed(KeyCode::KeyD);
    let decrease = keys.just_pressed(KeyCode::ArrowLeft) || keys.just_pressed(KeyCode::KeyA);
    match draft.focus {
        0 => {
            if increase {
                draft.stage = (draft.stage + 1).min(4);
            }
            if decrease {
                draft.stage = draft.stage.saturating_sub(1);
            }
        }
        1 => {
            if increase {
                draft.players = 2;
            }
            if decrease {
                draft.players = 1;
            }
        }
        _ => {
            if increase {
                draft.difficulty = next_difficulty(draft.difficulty);
            }
            if decrease {
                draft.difficulty = prev_difficulty(draft.difficulty);
            }
        }
    }
    draft.normalize();
}

fn pvp_keyboard(
    keys: Res<ButtonInput<KeyCode>>,
    state: Res<State<AppState>>,
    mut draft: ResMut<PvpDraft>,
    mut pending: ResMut<PendingUiAction>,
) {
    if state.get() != &AppState::PvpSetup {
        return;
    }
    if keys.just_pressed(KeyCode::Escape) {
        pending.0 = Some(UiAction::Back);
        return;
    }
    if keys.just_pressed(KeyCode::Enter) {
        pending.0 = Some(UiAction::StartPvp);
        return;
    }
    let field_count = draft.field_count();
    if keys.just_pressed(KeyCode::ArrowUp) || keys.just_pressed(KeyCode::Tab) {
        draft.focus = (draft.focus + field_count - 1) % field_count;
    }
    if keys.just_pressed(KeyCode::ArrowDown) {
        draft.focus = (draft.focus + 1) % field_count;
    }
    let increase = keys.just_pressed(KeyCode::ArrowRight) || keys.just_pressed(KeyCode::KeyD);
    let decrease = keys.just_pressed(KeyCode::ArrowLeft) || keys.just_pressed(KeyCode::KeyA);
    if !increase && !decrease {
        return;
    }
    match draft.focus {
        0 => draft.teams = !draft.teams,
        1 => {
            draft.arena = (draft.arena + 1) % 2;
        }
        2 => {
            if increase {
                draft.players = 2;
            } else {
                draft.players = 1;
            }
        }
        3 => {
            if increase {
                draft.bots = (draft.bots + 1).min(3);
            } else {
                draft.bots = draft.bots.saturating_sub(1);
            }
        }
        4 => {
            draft.difficulty = if increase {
                next_difficulty(draft.difficulty)
            } else {
                prev_difficulty(draft.difficulty)
            };
        }
        5 => {
            if increase {
                draft.score_limit = (draft.score_limit + 1).min(50);
            } else {
                draft.score_limit = draft.score_limit.saturating_sub(1).max(1);
            }
        }
        6 => {
            if increase {
                draft.time_minutes = (draft.time_minutes + 1).min(30);
            } else {
                draft.time_minutes = draft.time_minutes.saturating_sub(1).max(1);
            }
        }
        7 if draft.teams => draft.friendly_fire = !draft.friendly_fire,
        _ => {}
    }
    draft.normalize();
}

fn settings_keyboard(
    keys: Res<ButtonInput<KeyCode>>,
    state: Res<State<AppState>>,
    mut ui: ResMut<SettingsUi>,
    mut settings: ResMut<GameSettings>,
    mut pending: ResMut<PendingUiAction>,
    mut toast: ResMut<ToastState>,
) {
    if state.get() != &AppState::Settings {
        return;
    }
    if let Some((player, action)) = ui.rebind {
        if keys.just_pressed(KeyCode::Escape) {
            ui.rebind = None;
            ui.rebind_armed = false;
            toast.show("Rebinding cancelled");
        }
        let _ = (player, action);
        return;
    }
    if keys.just_pressed(KeyCode::Escape) {
        pending.0 = Some(UiAction::Back);
        return;
    }
    if keys.just_pressed(KeyCode::F5) {
        settings.0.reset_to_defaults();
        toast.show("Settings reset to defaults");
        return;
    }
    if keys.just_pressed(KeyCode::ArrowUp) || keys.just_pressed(KeyCode::Tab) {
        ui.focus = (ui.focus + 14) % 15;
    }
    if keys.just_pressed(KeyCode::ArrowDown) {
        ui.focus = (ui.focus + 1) % 15;
    }
    let increase = keys.just_pressed(KeyCode::ArrowRight) || keys.just_pressed(KeyCode::KeyD);
    let decrease = keys.just_pressed(KeyCode::ArrowLeft) || keys.just_pressed(KeyCode::KeyA);
    if keys.just_pressed(KeyCode::Enter) && ui.focus >= 5 && ui.focus <= 14 {
        let player = (ui.focus - 5) / 5;
        let action = PlayerAction::ALL[(ui.focus - 5) % 5];
        ui.rebind = Some((player, action));
        ui.rebind_armed = false;
        toast.show("Press a key to bind, Esc to cancel");
        return;
    }
    if ui.focus == 0 {
        // Name editing uses character keys; handled by settings_name_input.
        return;
    }
    match ui.focus {
        1 => {
            if increase {
                settings.0.master_volume = (settings.0.master_volume + 5).min(100);
            } else if decrease {
                settings.0.master_volume = settings.0.master_volume.saturating_sub(5);
            }
        }
        2 => {
            if increase {
                settings.0.effects_volume = (settings.0.effects_volume + 5).min(100);
            } else if decrease {
                settings.0.effects_volume = settings.0.effects_volume.saturating_sub(5);
            }
        }
        3 => {
            if increase || decrease {
                settings.0.window_mode = match settings.0.window_mode {
                    WindowMode::Windowed => WindowMode::BorderlessFullscreen,
                    WindowMode::BorderlessFullscreen => WindowMode::Windowed,
                };
            }
        }
        4 => {
            if increase {
                settings.0.ui_scale = (settings.0.ui_scale + 0.25).min(2.0);
            } else if decrease {
                settings.0.ui_scale = (settings.0.ui_scale - 0.25).max(0.75);
            }
        }
        _ => {}
    }
}

fn settings_name_input(
    keys: Res<ButtonInput<KeyCode>>,
    state: Res<State<AppState>>,
    ui: Res<SettingsUi>,
    mut settings: ResMut<GameSettings>,
) {
    if state.get() != &AppState::Settings || ui.focus != 0 || ui.rebind.is_some() {
        return;
    }
    let mut name = settings.0.player_name.clone();
    if keys.just_pressed(KeyCode::Backspace) {
        name.pop();
    }
    for code in keys.get_just_pressed() {
        if let Some(ch) = keycode_char(*code)
            && name.chars().count() < MAX_NAME_LEN
        {
            name.push(ch);
        }
    }
    if name.chars().count() > MAX_NAME_LEN {
        name = name.chars().take(MAX_NAME_LEN).collect();
    }
    settings.0.player_name = name;
}

fn settings_capture_key(
    keys: Res<ButtonInput<KeyCode>>,
    state: Res<State<AppState>>,
    mut ui: ResMut<SettingsUi>,
    mut settings: ResMut<GameSettings>,
    mut toast: ResMut<ToastState>,
    mut cue: MessageWriter<AudioCue>,
) {
    if state.get() != &AppState::Settings {
        return;
    }
    let Some((player, action)) = ui.rebind else {
        return;
    };
    if !ui.rebind_armed {
        if !keys.get_just_pressed().next().is_some() {
            ui.rebind_armed = true;
        }
        return;
    }
    let Some(&code) = keys.get_just_pressed().next() else {
        return;
    };
    if code == KeyCode::Escape {
        ui.rebind = None;
        ui.rebind_armed = false;
        return;
    }
    let Some(key) = GameKey::from_key_code(code) else {
        toast.show("That key cannot be bound; choose a letter, number, arrow, Space, Enter, Shift, or Control.");
        return;
    };
    match settings.0.set_binding(PlayerSlot::ALL[player], action, key) {
        Ok(()) => {
            ui.rebind = None;
            ui.rebind_armed = false;
            toast.show(format!(
                "{} {:?} bound to {:?}",
                PlayerSlot::ALL[player],
                action,
                key
            ));
            cue.write(AudioCue::UiClick);
        }
        Err(error) => toast.show(error.to_string()),
    }
}

fn host_keyboard(
    keys: Res<ButtonInput<KeyCode>>,
    state: Res<State<AppState>>,
    mut draft: ResMut<HostDraft>,
    mut pending: ResMut<PendingUiAction>,
) {
    if state.get() != &AppState::HostSetup {
        return;
    }
    if keys.just_pressed(KeyCode::Escape) {
        pending.0 = Some(UiAction::Back);
        return;
    }
    if keys.just_pressed(KeyCode::Enter) {
        pending.0 = Some(UiAction::StartHost);
        return;
    }
    if keys.just_pressed(KeyCode::KeyM) {
        draft.cycle_mode(true);
    }
    let field_count = draft.fields().len();
    if keys.just_pressed(KeyCode::ArrowUp) || keys.just_pressed(KeyCode::Tab) {
        draft.focus = (draft.focus + field_count - 1) % field_count;
    }
    if keys.just_pressed(KeyCode::ArrowDown) {
        draft.focus = (draft.focus + 1) % field_count;
    }
    let increase = keys.just_pressed(KeyCode::ArrowRight) || keys.just_pressed(KeyCode::KeyD);
    let decrease = keys.just_pressed(KeyCode::ArrowLeft) || keys.just_pressed(KeyCode::KeyA);
    if increase || decrease {
        match draft.active_field() {
            HostField::Mode => draft.cycle_mode(increase),
            HostField::Stage => {
                draft.stage = if increase {
                    (draft.stage + 1).min(4)
                } else {
                    draft.stage.saturating_sub(1)
                };
            }
            HostField::Arena => draft.arena = (draft.arena + 1) % 2,
            HostField::Bots => {
                draft.bots = if increase {
                    (draft.bots + 1).min(3)
                } else {
                    draft.bots.saturating_sub(1)
                };
            }
            HostField::Difficulty => {
                draft.difficulty = if increase {
                    next_difficulty(draft.difficulty)
                } else {
                    prev_difficulty(draft.difficulty)
                };
            }
            HostField::Score => {
                draft.score_limit = if increase {
                    (draft.score_limit + 1).min(50)
                } else {
                    draft.score_limit.saturating_sub(1).max(1)
                };
            }
            HostField::Time => {
                draft.time_minutes = if increase {
                    (draft.time_minutes + 1).min(30)
                } else {
                    draft.time_minutes.saturating_sub(1).max(1)
                };
            }
            HostField::FriendlyFire => draft.friendly_fire = !draft.friendly_fire,
            HostField::Port => {}
        }
        draft.normalize();
    }
    if keys.just_pressed(KeyCode::Backspace) && draft.active_field() == HostField::Port {
        draft.port /= 10;
    }
    if draft.active_field() == HostField::Port {
        for code in keys.get_just_pressed() {
            if let Some(ch) = keycode_char(*code)
                && ch.is_ascii_digit()
            {
                let digit = ch.to_digit(10).unwrap_or(0) as u16;
                let next = u32::from(draft.port) * 10 + u32::from(digit);
                if next <= 65535 {
                    draft.port = next as u16;
                }
            }
        }
    }
}

fn join_keyboard(
    keys: Res<ButtonInput<KeyCode>>,
    state: Res<State<AppState>>,
    mut draft: ResMut<JoinDraft>,
    mut pending: ResMut<PendingUiAction>,
) {
    if state.get() != &AppState::Join {
        return;
    }
    if keys.just_pressed(KeyCode::Escape) {
        pending.0 = Some(UiAction::Back);
        return;
    }
    if keys.just_pressed(KeyCode::Enter) {
        pending.0 = Some(UiAction::Connect);
        return;
    }
    if keys.just_pressed(KeyCode::Tab) || keys.just_pressed(KeyCode::ArrowDown) {
        draft.focus = (draft.focus + 1) % 2;
    }
    if keys.just_pressed(KeyCode::Backspace) {
        if draft.focus == 0 {
            draft.address.pop();
        } else {
            draft.port.pop();
        }
    }
    for code in keys.get_just_pressed() {
        if let Some(ch) = keycode_char(*code) {
            if draft.focus == 0 && draft.address.len() < 64 {
                draft.address.push(ch);
            } else if draft.focus == 1 && draft.port.len() < 5 && ch.is_ascii_digit() {
                draft.port.push(ch);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_nav_action(
    mut pending: ResMut<PendingUiAction>,
    state: Res<State<AppState>>,
    mut next: ResMut<NextState<AppState>>,
    mut settings_ui: ResMut<SettingsUi>,
    mut pause: ResMut<PauseState>,
    mut paused: ResMut<SimulationPaused>,
    mut restart: ResMut<RestartRequest>,
    mut confirm_quit: ResMut<ConfirmQuit>,
    mut toast: ResMut<ToastState>,
    mut exit: MessageWriter<AppExit>,
) {
    let action = take_action(&mut pending, is_nav_action);
    let Some(action) = action else {
        return;
    };
    if action != UiAction::Quit {
        confirm_quit.0 = false;
    }
    match action {
        UiAction::OpenCampaign => next.set(AppState::CampaignSetup),
        UiAction::OpenPvp => next.set(AppState::PvpSetup),
        UiAction::OpenHost => next.set(AppState::HostSetup),
        UiAction::OpenJoin => next.set(AppState::Join),
        UiAction::OpenHighScores => next.set(AppState::HighScores),
        UiAction::OpenSettings => {
            settings_ui.return_state = Some(*state.get());
            next.set(AppState::Settings);
        }
        UiAction::Quit => {
            if confirm_quit.0 {
                exit.write(AppExit::Success);
            } else {
                confirm_quit.0 = true;
                toast.show("Press Quit again to confirm.");
            }
        }
        UiAction::Back => {
            if state.get() == &AppState::Settings {
                let return_to = settings_ui
                    .return_state
                    .take()
                    .unwrap_or(AppState::MainMenu);
                next.set(return_to);
            } else {
                next.set(AppState::MainMenu);
            }
        }
        UiAction::Resume => {
            pause.open = false;
            pause.confirm_restart = false;
            paused.0 = false;
        }
        UiAction::RestartMatch | UiAction::ReloadStage => {
            pause.confirm_restart = true;
        }
        UiAction::ConfirmRestart => {
            restart.0 = true;
            pause.open = false;
            pause.confirm_restart = false;
            paused.0 = false;
        }
        UiAction::CancelRestart => {
            pause.confirm_restart = false;
        }
        UiAction::StartCampaign
        | UiAction::StartPvp
        | UiAction::RetryCampaign
        | UiAction::Rematch
        | UiAction::NewCampaign
        | UiAction::ClearScores
        | UiAction::ResetSettings => {}
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_match_action(
    mut pending: ResMut<PendingUiAction>,
    mut next: ResMut<NextState<AppState>>,
    campaign: Res<CampaignDraft>,
    pvp: Res<PvpDraft>,
    settings: Res<GameSettings>,
    mut pending_match: ResMut<PendingMatch>,
    last_config: Res<LastMatchConfig>,
    core_state: Option<Res<MatchState>>,
    mut toast: ResMut<ToastState>,
) {
    let action = take_action(&mut pending, is_match_action);
    let Some(action) = action else {
        return;
    };
    match action {
        UiAction::StartCampaign => {
            match local_match_request(campaign.match_config(), &settings.0) {
                Ok(request) => {
                    pending_match.0 = Some(request);
                    next.set(AppState::InMatch);
                }
                Err(error) => toast.show(error.to_string()),
            }
        }
        UiAction::StartPvp => match local_match_request(pvp.match_config(), &settings.0) {
            Ok(request) => {
                pending_match.0 = Some(request);
                next.set(AppState::InMatch);
            }
            Err(error) => toast.show(error.to_string()),
        },
        UiAction::RetryCampaign => {
            let Some(config) = last_config.0.clone() else {
                toast.show("No campaign configuration to retry.");
                return;
            };
            let stage = core_state
                .as_ref()
                .map_or(config.stage_index, |state| state.stage_index);
            let score = core_state
                .as_ref()
                .map_or(0, |state| state.stage_start_score);
            let retry = MatchConfig {
                stage_index: stage,
                ..config
            };
            let names = local_names(&settings.0, retry.local_players);
            pending_match.0 = Some(PendingMatchRequest {
                config: retry,
                names,
                initial_score: score,
                online: false,
            });
            next.set(AppState::InMatch);
        }
        UiAction::Rematch => {
            let Some(config) = last_config.0.clone() else {
                next.set(AppState::MainMenu);
                return;
            };
            let names = local_names(&settings.0, config.local_players);
            pending_match.0 = Some(PendingMatchRequest {
                config,
                names,
                initial_score: 0,
                online: false,
            });
            next.set(AppState::InMatch);
        }
        UiAction::NewCampaign => {
            let Some(mut config) = last_config.0.clone() else {
                next.set(AppState::MainMenu);
                return;
            };
            config.stage_index = 0;
            let names = local_names(&settings.0, config.local_players);
            pending_match.0 = Some(PendingMatchRequest {
                config,
                names,
                initial_score: 0,
                online: false,
            });
            next.set(AppState::InMatch);
        }
        _ => {}
    }
}

fn apply_score_setting_action(
    mut pending: ResMut<PendingUiAction>,
    mut high_scores: ResMut<HighScoresState>,
    mut high_score_ui: ResMut<HighScoreUi>,
    mut settings: ResMut<GameSettings>,
    config_paths: Res<ConfigPaths>,
    mut toast: ResMut<ToastState>,
) {
    let action = take_action(&mut pending, is_score_setting_action);
    let Some(action) = action else {
        return;
    };
    match action {
        UiAction::ClearScores => {
            if high_score_ui.confirm_clear {
                high_scores.0 = HighScores::new();
                if let Err(error) =
                    crate::persistence::save_high_scores(&config_paths.dir, &high_scores.0)
                {
                    toast.show(format!("Could not clear high scores: {error}"));
                } else {
                    toast.show("High scores cleared.");
                }
                high_score_ui.confirm_clear = false;
            } else {
                high_score_ui.confirm_clear = true;
                toast.show("Press Clear Scores again to confirm.");
            }
        }
        UiAction::ResetSettings => {
            settings.0 = Settings::default();
            toast.show("Settings reset to defaults.");
        }
        _ => {}
    }
}

fn take_action(
    pending: &mut PendingUiAction,
    predicate: fn(&UiAction) -> bool,
) -> Option<UiAction> {
    let should_take = pending.0.as_ref().is_some_and(predicate);
    if should_take { pending.0.take() } else { None }
}

#[allow(clippy::too_many_arguments)]
fn apply_network_action(
    mut pending: ResMut<PendingUiAction>,
    state: Res<State<AppState>>,
    mut next: ResMut<NextState<AppState>>,
    mut net: ResMut<NetCommands>,
    host_draft: Res<HostDraft>,
    join: Res<JoinDraft>,
    settings: Res<GameSettings>,
    host_net: Option<Res<HostNet>>,
    client_net: Option<Res<ClientNetResource>>,
    mut pause: ResMut<PauseState>,
    mut paused: ResMut<SimulationPaused>,
    mut toast: ResMut<ToastState>,
) {
    let action = take_action(&mut pending, is_network_action);
    let Some(action) = action else {
        return;
    };
    match action {
        UiAction::StartHost => {
            if let Some(error) = host_draft.validation_message() {
                toast.show(error);
                return;
            }
            let config = host_draft.match_config();
            net.0.push(NetCommand::Host {
                port: host_draft.port,
                config,
                name: settings.0.sanitized_name(),
            });
            next.set(AppState::Lobby);
        }
        UiAction::Connect => match join.socket_addr() {
            Ok(endpoint) => {
                net.0.push(NetCommand::Join {
                    endpoint,
                    name: settings.0.sanitized_name(),
                });
            }
            Err(error) => toast.show(error),
        },
        UiAction::StartHostMatch => {
            let Some(host) = host_net.as_ref() else {
                toast.show("No host session is active.");
                return;
            };
            if host.players.iter().filter(|p| p.connected).count() < 2 {
                toast.show("At least one client must join before starting an online match.");
                return;
            }
            if host
                .players
                .iter()
                .any(|p| p.connected && !p.is_host && !p.ready)
            {
                toast.show("Every connected client must be ready.");
                return;
            }
            net.0.push(NetCommand::StartMatch);
        }
        UiAction::ToggleReady => {
            let ready = client_net
                .as_ref()
                .and_then(|client| client.0.lobby.as_ref())
                .and_then(|lobby| {
                    let local = client_net.as_ref()?.0.local_player_id?;
                    lobby
                        .players
                        .iter()
                        .find(|p| p.id == local)
                        .map(|p| p.ready)
                })
                .unwrap_or(false);
            net.0.push(NetCommand::SetReady(!ready));
        }
        UiAction::KickLast => {
            let Some(host) = host_net.as_ref() else {
                return;
            };
            if let Some(player) = host
                .players
                .iter()
                .filter(|p| !p.is_host && p.connected)
                .max_by_key(|p| p.id)
            {
                net.0.push(NetCommand::Kick(player.id));
            } else {
                toast.show("No connected clients to kick.");
            }
        }
        UiAction::QuitToMenu | UiAction::LeaveMatch => {
            pause.open = false;
            paused.0 = false;
            next.set(AppState::MainMenu);
        }
        _ => {}
    }
    let _ = state;
}

fn is_nav_action(action: &UiAction) -> bool {
    matches!(
        action,
        UiAction::OpenCampaign
            | UiAction::OpenPvp
            | UiAction::OpenHost
            | UiAction::OpenJoin
            | UiAction::OpenHighScores
            | UiAction::OpenSettings
            | UiAction::Quit
            | UiAction::Back
            | UiAction::Resume
            | UiAction::RestartMatch
            | UiAction::ConfirmRestart
            | UiAction::CancelRestart
            | UiAction::ReloadStage
    )
}

fn is_network_action(action: &UiAction) -> bool {
    matches!(
        action,
        UiAction::StartHost
            | UiAction::Connect
            | UiAction::StartHostMatch
            | UiAction::ToggleReady
            | UiAction::KickLast
            | UiAction::QuitToMenu
            | UiAction::LeaveMatch
    )
}

fn is_match_action(action: &UiAction) -> bool {
    matches!(
        action,
        UiAction::StartCampaign
            | UiAction::StartPvp
            | UiAction::RetryCampaign
            | UiAction::Rematch
            | UiAction::NewCampaign
    )
}

fn is_score_setting_action(action: &UiAction) -> bool {
    matches!(action, UiAction::ClearScores | UiAction::ResetSettings)
}

fn local_names(settings: &Settings, players: u8) -> Vec<String> {
    let mut names = vec![settings.sanitized_name()];
    if players >= 2 {
        names.push("Player 2".to_string());
    }
    names
}

fn next_difficulty(difficulty: Difficulty) -> Difficulty {
    match difficulty {
        Difficulty::Easy => Difficulty::Normal,
        Difficulty::Normal => Difficulty::Hard,
        Difficulty::Hard => Difficulty::Easy,
    }
}

fn prev_difficulty(difficulty: Difficulty) -> Difficulty {
    match difficulty {
        Difficulty::Easy => Difficulty::Hard,
        Difficulty::Normal => Difficulty::Easy,
        Difficulty::Hard => Difficulty::Normal,
    }
}

fn keycode_char(code: KeyCode) -> Option<char> {
    match code {
        KeyCode::KeyA => Some('a'),
        KeyCode::KeyB => Some('b'),
        KeyCode::KeyC => Some('c'),
        KeyCode::KeyD => Some('d'),
        KeyCode::KeyE => Some('e'),
        KeyCode::KeyF => Some('f'),
        KeyCode::KeyG => Some('g'),
        KeyCode::KeyH => Some('h'),
        KeyCode::KeyI => Some('i'),
        KeyCode::KeyJ => Some('j'),
        KeyCode::KeyK => Some('k'),
        KeyCode::KeyL => Some('l'),
        KeyCode::KeyM => Some('m'),
        KeyCode::KeyN => Some('n'),
        KeyCode::KeyO => Some('o'),
        KeyCode::KeyP => Some('p'),
        KeyCode::KeyQ => Some('q'),
        KeyCode::KeyR => Some('r'),
        KeyCode::KeyS => Some('s'),
        KeyCode::KeyT => Some('t'),
        KeyCode::KeyU => Some('u'),
        KeyCode::KeyV => Some('v'),
        KeyCode::KeyW => Some('w'),
        KeyCode::KeyX => Some('x'),
        KeyCode::KeyY => Some('y'),
        KeyCode::KeyZ => Some('z'),
        KeyCode::Digit0 => Some('0'),
        KeyCode::Digit1 => Some('1'),
        KeyCode::Digit2 => Some('2'),
        KeyCode::Digit3 => Some('3'),
        KeyCode::Digit4 => Some('4'),
        KeyCode::Digit5 => Some('5'),
        KeyCode::Digit6 => Some('6'),
        KeyCode::Digit7 => Some('7'),
        KeyCode::Digit8 => Some('8'),
        KeyCode::Digit9 => Some('9'),
        KeyCode::Space => Some(' '),
        KeyCode::Minus => Some('-'),
        KeyCode::Period => Some('.'),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LobbyConfigAction {
    CycleMode,
    CycleArena,
    CycleBots,
    ScoreUp,
    ScoreDown,
    TimeUp,
    TimeDown,
    ToggleTeams,
}

fn lobby_config_action_for_key(code: KeyCode) -> Option<LobbyConfigAction> {
    match code {
        KeyCode::KeyM => Some(LobbyConfigAction::CycleMode),
        KeyCode::KeyA => Some(LobbyConfigAction::CycleArena),
        KeyCode::KeyB => Some(LobbyConfigAction::CycleBots),
        KeyCode::Minus => Some(LobbyConfigAction::ScoreDown),
        KeyCode::Equal => Some(LobbyConfigAction::ScoreUp),
        KeyCode::BracketLeft => Some(LobbyConfigAction::TimeDown),
        KeyCode::BracketRight => Some(LobbyConfigAction::TimeUp),
        KeyCode::KeyT => Some(LobbyConfigAction::ToggleTeams),
        _ => None,
    }
}

fn apply_lobby_config_action(config: &MatchConfig, action: LobbyConfigAction) -> MatchConfig {
    let mut updated = config.clone();
    match action {
        LobbyConfigAction::CycleMode => {
            updated.mode = match updated.mode {
                GameMode::Campaign => GameMode::PvpFfa,
                GameMode::PvpFfa => GameMode::PvpTeams,
                GameMode::PvpTeams => GameMode::Campaign,
            };
        }
        LobbyConfigAction::CycleArena => updated.arena_index = (updated.arena_index + 1) % 2,
        LobbyConfigAction::CycleBots => updated.bots = (updated.bots + 1) % 4,
        LobbyConfigAction::ScoreUp => {
            updated.score_limit = (updated.score_limit + 1).min(50);
        }
        LobbyConfigAction::ScoreDown => {
            updated.score_limit = updated.score_limit.saturating_sub(1).max(1);
        }
        LobbyConfigAction::TimeUp => {
            updated.time_limit_secs = (updated.time_limit_secs + 1).min(30);
        }
        LobbyConfigAction::TimeDown => {
            updated.time_limit_secs = updated.time_limit_secs.saturating_sub(1).max(1);
        }
        LobbyConfigAction::ToggleTeams => {
            updated.mode = if updated.mode == GameMode::PvpTeams {
                GameMode::PvpFfa
            } else {
                GameMode::PvpTeams
            };
        }
    }
    if updated.mode != GameMode::PvpTeams {
        updated.friendly_fire = false;
    }
    updated
}

fn host_can_edit_lobby_config(host: Option<&HostNet>) -> bool {
    host.is_some_and(|host| host.active && !host.match_started)
}

fn lobby_config_keyboard(
    keys: Res<ButtonInput<KeyCode>>,
    state: Res<State<AppState>>,
    host: Option<Res<HostNet>>,
    mut net: ResMut<NetCommands>,
) {
    if state.get() != &AppState::Lobby {
        return;
    }
    let Some(host) = host
        .as_ref()
        .filter(|host| host_can_edit_lobby_config(Some(host)))
    else {
        return;
    };
    let Some(action) = keys
        .get_just_pressed()
        .find_map(|code| lobby_config_action_for_key(*code))
    else {
        return;
    };
    net.0
        .push(NetCommand::UpdateConfig(apply_lobby_config_action(
            &host.config,
            action,
        )));
}

fn lobby_keyboard(
    keys: Res<ButtonInput<KeyCode>>,
    state: Res<State<AppState>>,
    host: Option<Res<HostNet>>,
    client: Option<Res<ClientNetResource>>,
    mut pending: ResMut<PendingUiAction>,
) {
    if state.get() != &AppState::Lobby {
        return;
    }
    if keys.just_pressed(KeyCode::Escape) {
        pending.0 = Some(UiAction::LeaveMatch);
        return;
    }
    if host.as_ref().is_some_and(|host| host.active) {
        if keys.just_pressed(KeyCode::Enter) || keys.just_pressed(KeyCode::KeyS) {
            pending.0 = Some(UiAction::StartHostMatch);
        }
        if keys.just_pressed(KeyCode::KeyK) {
            pending.0 = Some(UiAction::KickLast);
        }
    }
    if client.as_ref().is_some_and(|client| client.0.active) && keys.just_pressed(KeyCode::KeyR) {
        pending.0 = Some(UiAction::ToggleReady);
    }
}

#[allow(clippy::too_many_arguments)]
fn update_values(
    campaign: Res<CampaignDraft>,
    pvp: Res<PvpDraft>,
    host: Res<HostDraft>,
    join: Res<JoinDraft>,
    settings: Res<GameSettings>,
    settings_ui: Res<SettingsUi>,
    high_scores: Res<HighScoresState>,
    host_net: Option<Res<HostNet>>,
    client_net: Option<Res<ClientNetResource>>,
    mut values: Query<(&UiValue, &mut Text)>,
) {
    let host_field = host.active_field();
    let host_marker = |field: HostField| if host_field == field { "> " } else { "" };
    for (field, mut text) in &mut values {
        let focus = match field {
            UiValue::CampaignStage | UiValue::CampaignPlayers | UiValue::CampaignDifficulty => {
                Some(campaign.focus)
            }
            UiValue::PvpMode
            | UiValue::PvpArena
            | UiValue::PvpPlayers
            | UiValue::PvpBots
            | UiValue::PvpDifficulty
            | UiValue::PvpScore
            | UiValue::PvpTime
            | UiValue::PvpFriendlyFire => Some(pvp.focus),
            _ => None,
        };
        let marker = |index: usize| {
            if focus == Some(index) { "> " } else { "" }
        };
        text.0 = match field {
            UiValue::CampaignStage => {
                format!("{}Stage {}", marker(0), campaign.stage + 1)
            }
            UiValue::CampaignPlayers => {
                format!(
                    "{}Player{}",
                    marker(1),
                    if campaign.players == 1 { " 1" } else { "s 1-2" }
                )
            }
            UiValue::CampaignDifficulty => {
                format!("{}{}", marker(2), campaign.difficulty.display_name())
            }
            UiValue::PvpMode => {
                format!(
                    "{}{}",
                    marker(0),
                    if pvp.teams {
                        "Team Battle"
                    } else {
                        "Free-for-All"
                    }
                )
            }
            UiValue::PvpArena => format!("{}Arena {}", marker(1), pvp.arena + 1),
            UiValue::PvpPlayers => {
                format!("{}{} local", marker(2), pvp.players)
            }
            UiValue::PvpBots => format!("{}{}", marker(3), pvp.bots),
            UiValue::PvpDifficulty => {
                format!("{}{}", marker(4), pvp.difficulty.display_name())
            }
            UiValue::PvpScore => format!("{}{}", marker(5), pvp.score_limit),
            UiValue::PvpTime => format!("{}{} min", marker(6), pvp.time_minutes),
            UiValue::PvpFriendlyFire => {
                format!(
                    "{}{}",
                    marker(7),
                    if pvp.effective_friendly_fire() {
                        "On"
                    } else if pvp.teams {
                        "Off"
                    } else {
                        "Off (FFA)"
                    }
                )
            }
            UiValue::PvpStatus => pvp.status_text(),
            UiValue::CampaignStatus => campaign.status_text(),
            UiValue::PlayerName => format!(
                "{}{}",
                if settings_ui.focus == 0 { "> " } else { "" },
                settings.0.sanitized_name()
            ),
            UiValue::MasterVolume => format!(
                "{}{}",
                if settings_ui.focus == 1 { "> " } else { "" },
                settings.0.master_volume
            ),
            UiValue::EffectsVolume => format!(
                "{}{}",
                if settings_ui.focus == 2 { "> " } else { "" },
                settings.0.effects_volume
            ),
            UiValue::WindowMode => format!(
                "{}{}",
                if settings_ui.focus == 3 { "> " } else { "" },
                match settings.0.window_mode {
                    WindowMode::Windowed => "Windowed",
                    WindowMode::BorderlessFullscreen => "Borderless Fullscreen",
                }
            ),
            UiValue::UiScale => format!(
                "{}{:.2}",
                if settings_ui.focus == 4 { "> " } else { "" },
                settings.0.ui_scale
            ),
            UiValue::Binding(slot, action) => {
                let field_index = 5
                    + slot * 5
                    + PlayerAction::ALL
                        .iter()
                        .position(|a| a == action)
                        .unwrap_or(0);
                let value = settings.0.binding(PlayerSlot::ALL[*slot], *action);
                let rebinding = settings_ui
                    .rebind
                    .is_some_and(|(s, a)| s == *slot && a == *action);
                format!(
                    "{}{}",
                    if settings_ui.focus == field_index {
                        "> "
                    } else {
                        ""
                    },
                    if rebinding {
                        "PRESS A KEY".to_string()
                    } else {
                        format!("{value:?}")
                    }
                )
            }
            UiValue::JoinAddress => format!(
                "{}{}",
                if join.focus == 0 { "> " } else { "" },
                if join.address.is_empty() {
                    "127.0.0.1"
                } else {
                    &join.address
                }
            ),
            UiValue::JoinPort => format!(
                "{}{}",
                if join.focus == 1 { "> " } else { "" },
                if join.port.is_empty() {
                    "7777"
                } else {
                    &join.port
                }
            ),
            UiValue::HostMode => format!(
                "{}{}",
                host_marker(HostField::Mode),
                host.mode.display_name()
            ),
            UiValue::HostStage => {
                format!("{}Stage {}", host_marker(HostField::Stage), host.stage + 1)
            }
            UiValue::HostArena => {
                format!("{}Arena {}", host_marker(HostField::Arena), host.arena + 1)
            }
            UiValue::HostBots => format!("{}{}", host_marker(HostField::Bots), host.bots),
            UiValue::HostDifficulty => format!(
                "{}{}",
                host_marker(HostField::Difficulty),
                host.difficulty.display_name()
            ),
            UiValue::HostScore => format!("{}{}", host_marker(HostField::Score), host.score_limit),
            UiValue::HostTime => {
                format!("{}{} min", host_marker(HostField::Time), host.time_minutes)
            }
            UiValue::HostFriendlyFire => format!(
                "{}{}",
                host_marker(HostField::FriendlyFire),
                if host.effective_friendly_fire() {
                    "On"
                } else if host.mode == GameMode::PvpTeams {
                    "Off"
                } else {
                    "Off (not in this mode)"
                }
            ),
            UiValue::HostPort => format!("{}{}", host_marker(HostField::Port), host.port),
            UiValue::HostStatus => host.status_text(),
            UiValue::JoinStatus => join_status_text(client_net.as_deref(), &join),
            UiValue::Lobby => format_lobby(host_net.as_deref(), client_net.as_deref()),
            UiValue::Hint => {
                if settings_ui.rebind.is_some() {
                    "Press a key to bind. Esc cancels.".to_string()
                } else {
                    format!("Focused field {}/15", settings_ui.focus + 1)
                }
            }
            UiValue::HighScores => format_high_scores(&high_scores.0),
        };
    }
}

fn join_status_text(client: Option<&ClientNetResource>, join: &JoinDraft) -> String {
    if let Some(client) = client {
        if let Some(error) = client.0.error.as_ref() {
            format!("Connection failed: {error}")
        } else if !client.0.active {
            join.idle_status_text()
        } else if client.0.lobby.is_some() {
            "Connected. Waiting for the host to start.".to_string()
        } else {
            format!("Connecting... {:.1}s", client.0.connect_elapsed)
        }
    } else {
        join.idle_status_text()
    }
}

fn lobby_team_label(mode: GameMode, team: u8) -> String {
    match mode {
        GameMode::Campaign => "[Defenders]".to_string(),
        GameMode::PvpFfa => "[FFA]".to_string(),
        GameMode::PvpTeams => format!("[Team {}]", team + 1),
    }
}

fn format_lobby_config(config: &MatchConfig) -> String {
    let mut parts = Vec::new();
    if config.mode == GameMode::Campaign {
        parts.push(format!("Stage {}", config.stage_index + 1));
    } else {
        parts.push(format!("Arena {}", config.arena_index + 1));
        parts.push(format!("Bots {}", config.bots));
    }
    parts.push(format!("Difficulty {}", config.difficulty.display_name()));
    if config.mode.is_pvp() {
        parts.push(format!("Score {}", config.score_limit));
        parts.push(format!("Time {} min", config.time_limit_secs));
        if config.mode == GameMode::PvpTeams {
            parts.push(format!(
                "Friendly fire {}",
                if config.friendly_fire { "on" } else { "off" }
            ));
        }
    }
    parts.join(" | ")
}

fn format_lobby(host: Option<&HostNet>, client: Option<&ClientNetResource>) -> String {
    if let Some(host) = host.filter(|h| h.active) {
        let mut text = format!(
            "Hosting on port {} | {} | {} players\n{}\n",
            host.port,
            host.config.mode.display_name(),
            host.players.len(),
            format_lobby_config(&host.config)
        );
        for player in &host.players {
            text.push_str(&format!(
                "  {}#{}  {}  {}{}\n",
                player.name,
                player.id,
                lobby_team_label(host.config.mode, player.team),
                if player.is_host { "host, " } else { "" },
                if player.ready { "READY" } else { "not ready" }
            ));
        }
        if host.match_started {
            text.push_str("Match in progress.\n");
        } else {
            text.push_str(
                "Host keys: M mode | A arena | B bots | -/+ score | [/] time | T teams\n",
            );
        }
        text
    } else if let Some(client) = client.filter(|c| c.0.active) {
        if let Some(lobby) = client.0.lobby.as_ref() {
            let mut text = format!(
                "Connected on port {} | {} | {} players\n{}\n",
                lobby.port,
                lobby.config.mode.display_name(),
                lobby.players.len(),
                format_lobby_config(&lobby.config)
            );
            for player in &lobby.players {
                text.push_str(&format!(
                    "  {}#{}  {}  {}{}\n",
                    player.name,
                    player.id,
                    lobby_team_label(lobby.config.mode, player.team),
                    if player.is_host { "host, " } else { "" },
                    if player.ready { "READY" } else { "not ready" }
                ));
            }
            text
        } else if let Some(error) = client.0.error.as_ref() {
            error.clone()
        } else {
            "Connecting to host...".to_string()
        }
    } else {
        "No network session.".to_string()
    }
}

fn format_high_scores(scores: &HighScores) -> String {
    if scores.entries.is_empty() {
        return "No campaign scores yet.".to_string();
    }
    let mut text = String::new();
    for (index, entry) in scores.entries.iter().enumerate() {
        text.push_str(&format!(
            "{:>2}. {:>7}  stage {}  {}  {}\n",
            index + 1,
            entry.score,
            entry.stage_reached,
            entry.date,
            entry.participants.join(", ")
        ));
    }
    text
}

fn highlight_selection(
    selection: Res<UiSelection>,
    mut buttons: Query<(&UiAction, &mut BackgroundColor)>,
) {
    let selected = selection.actions.get(selection.selected);
    for (action, mut background) in &mut buttons {
        if Some(action) == selected {
            *background = BackgroundColor(Color::srgb(0.19, 0.30, 0.18));
        } else {
            *background = BackgroundColor(Color::srgb(0.10, 0.16, 0.12));
        }
    }
}

fn sync_pause_overlay(
    mut commands: Commands,
    state: Res<State<AppState>>,
    pause: Res<PauseState>,
    mut selection: ResMut<UiSelection>,
    roots: Query<Entity, With<PauseRoot>>,
) {
    let should_show = state.get() == &AppState::InMatch && pause.open;
    if !should_show {
        for root in &roots {
            commands.entity(root).despawn();
        }
        return;
    }
    if !pause.is_changed() && !roots.is_empty() {
        return;
    }
    for root in &roots {
        commands.entity(root).despawn();
    }
    let actions = if pause.online {
        vec![UiAction::LeaveMatch]
    } else if pause.confirm_restart {
        vec![UiAction::ConfirmRestart, UiAction::CancelRestart]
    } else {
        vec![
            UiAction::Resume,
            UiAction::RestartMatch,
            UiAction::OpenSettings,
            UiAction::QuitToMenu,
        ]
    };
    *selection = UiSelection {
        actions,
        selected: 0,
    };
    commands
        .spawn((
            PauseRoot,
            Node {
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                row_gap: px(9),
                ..default()
            },
            BackgroundColor(Color::srgba(0.01, 0.02, 0.015, 0.82)),
            GlobalZIndex(500),
        ))
        .with_children(|parent| {
            if pause.online {
                title(parent, "ONLINE MATCH", 42.0);
                body_text(parent, "Online play cannot be paused.");
                spawn_button(parent, "Leave Match", UiAction::LeaveMatch);
            } else if pause.confirm_restart {
                title(parent, "RESTART MATCH?", 42.0);
                body_text(parent, "The current stage will restart.");
                spawn_button(parent, "Confirm Restart", UiAction::ConfirmRestart);
                spawn_button(parent, "Cancel", UiAction::CancelRestart);
            } else {
                title(parent, "PAUSED", 48.0);
                spawn_button(parent, "Resume", UiAction::Resume);
                spawn_button(parent, "Restart Match", UiAction::RestartMatch);
                spawn_button(parent, "Settings", UiAction::OpenSettings);
                spawn_button(parent, "Quit to Main Menu", UiAction::QuitToMenu);
                body_text(parent, "Esc resumes | R asks to restart");
            }
        });
}

fn pause_keyboard(
    keys: Res<ButtonInput<KeyCode>>,
    state: Res<State<AppState>>,
    pause: Res<PauseState>,
    mut selection: ResMut<UiSelection>,
    mut pending: ResMut<PendingUiAction>,
) {
    if state.get() != &AppState::InMatch || !pause.open {
        return;
    }
    let len = selection.actions.len().max(1);
    if keys.just_pressed(KeyCode::ArrowDown) || keys.just_pressed(KeyCode::KeyS) {
        selection.selected = (selection.selected + 1) % len;
    }
    if keys.just_pressed(KeyCode::ArrowUp) || keys.just_pressed(KeyCode::KeyW) {
        selection.selected = (selection.selected + len - 1) % len;
    }
    if keys.just_pressed(KeyCode::Enter)
        && let Some(action) = selection.actions.get(selection.selected)
    {
        pending.0 = Some(action.clone());
    }
}

fn update_toast(toast: Res<ToastState>, mut texts: Query<&mut Text, With<ToastText>>) {
    let message = toast.message.as_deref().unwrap_or("");
    for mut text in &mut texts {
        if text.0 != message {
            text.0 = message.to_owned();
        }
    }
}

fn apply_display_settings(
    settings: Res<GameSettings>,
    mut windows: Query<&mut Window>,
    mut ui_scale: ResMut<UiScale>,
) {
    if !settings.is_changed() {
        return;
    }
    ui_scale.0 = settings.0.ui_scale;
    if let Ok(mut window) = windows.single_mut() {
        window.mode = match settings.0.window_mode {
            WindowMode::Windowed => bevy::window::WindowMode::Windowed,
            WindowMode::BorderlessFullscreen => bevy::window::WindowMode::BorderlessFullscreen(
                bevy::window::MonitorSelection::Primary,
            ),
        };
    }
}

fn save_settings_on_change(settings: Res<GameSettings>, paths: Res<ConfigPaths>) {
    if settings.is_changed() {
        persist_settings(&settings.0, &paths.dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tanks_net::{ClientNet, HostPlayer, LobbyPlayer, LobbySnapshot};

    #[test]
    fn campaign_draft_propagates_every_setting() {
        let draft = CampaignDraft {
            stage: 3,
            players: 2,
            difficulty: Difficulty::Hard,
            focus: 1,
        };
        let config = draft.match_config();

        assert_eq!(config.mode, GameMode::Campaign);
        assert_eq!(config.stage_index, 3);
        assert_eq!(config.local_players, 2);
        assert_eq!(config.difficulty, Difficulty::Hard);
        assert_eq!(config.bots, 0);
        assert!(config.validate_local().is_ok());
        assert!(draft.validation_message().is_none());
        assert!(draft.status_text().contains("Stage 4"));
        assert!(draft.status_text().contains("2 local players"));

        let settings = Settings::default();
        let request = local_match_request(config, &settings).expect("valid campaign request");
        assert_eq!(request.config.stage_index, 3);
        assert_eq!(request.names.len(), 2);
        assert!(!request.online);
    }

    #[test]
    fn campaign_draft_blocks_out_of_range_stage() {
        let draft = CampaignDraft {
            stage: 5,
            ..Default::default()
        };
        assert_eq!(
            draft.validation_message().as_deref(),
            Some("campaign stage index must be between 0 and 4")
        );
        assert!(draft.status_text().starts_with("Invalid setup:"));
        assert_eq!(
            local_match_request(draft.match_config(), &Settings::default()).unwrap_err(),
            ConfigError::Stage
        );
    }

    #[test]
    fn pvp_draft_propagates_every_setting() {
        let draft = PvpDraft {
            teams: true,
            arena: 1,
            players: 2,
            bots: 1,
            difficulty: Difficulty::Hard,
            score_limit: 25,
            time_minutes: 12,
            friendly_fire: true,
            focus: 0,
        };
        let config = draft.match_config();

        assert_eq!(config.mode, GameMode::PvpTeams);
        assert_eq!(config.arena_index, 1);
        assert_eq!(config.local_players, 2);
        assert_eq!(config.bots, 1);
        assert_eq!(config.difficulty, Difficulty::Hard);
        assert_eq!(config.score_limit, 25);
        assert_eq!(config.time_limit_secs, 12);
        assert!(config.friendly_fire);
        assert_eq!(draft.total_slots(), 3);
        assert!(draft.validation_message().is_none());

        let request = local_match_request(config, &Settings::default()).expect("valid pvp request");
        assert_eq!(request.config.mode, GameMode::PvpTeams);
        assert_eq!(request.names.len(), 2);
    }

    #[test]
    fn ffa_hides_and_disables_friendly_fire() {
        let draft = PvpDraft {
            teams: false,
            friendly_fire: true,
            ..Default::default()
        };
        let config = draft.match_config();
        assert_eq!(config.mode, GameMode::PvpFfa);
        assert!(!config.friendly_fire, "FFA must never enable friendly fire");
        assert!(!draft.effective_friendly_fire());
        assert!(!draft.status_text().contains("friendly fire on"));

        let row = SetupRow {
            teams_friendly_fire: true,
            ..Default::default()
        };
        let host = HostDraft::default();
        assert!(!setup_row_visible(&row, &AppState::PvpSetup, &draft, &host));
        assert!(setup_row_visible(
            &row,
            &AppState::PvpSetup,
            &PvpDraft {
                teams: true,
                ..Default::default()
            },
            &host
        ));
    }

    #[test]
    fn pvp_draft_blocks_invalid_slots_and_limits() {
        let too_many = PvpDraft {
            players: 2,
            bots: 3,
            ..Default::default()
        };
        assert_eq!(too_many.total_slots(), 5);
        assert_eq!(
            too_many.match_config().validate_local().unwrap_err(),
            ConfigError::TooManySlots
        );
        assert!(too_many.status_text().contains("Invalid setup (5/4 slots)"));
        assert!(local_match_request(too_many.match_config(), &Settings::default()).is_err());

        let invalid_arena = PvpDraft {
            arena: 2,
            ..Default::default()
        };
        assert_eq!(
            invalid_arena.match_config().validate_local().unwrap_err(),
            ConfigError::Arena
        );
        let invalid_score = PvpDraft {
            score_limit: 0,
            ..Default::default()
        };
        assert_eq!(
            invalid_score.match_config().validate_local().unwrap_err(),
            ConfigError::ScoreLimit
        );
        let invalid_time = PvpDraft {
            time_minutes: 31,
            ..Default::default()
        };
        assert_eq!(
            invalid_time.match_config().validate_local().unwrap_err(),
            ConfigError::TimeLimit
        );
    }

    #[test]
    fn host_draft_propagates_full_pvp_settings() {
        let draft = HostDraft {
            mode: GameMode::PvpTeams,
            stage: 3,
            arena: 1,
            bots: 2,
            difficulty: Difficulty::Hard,
            score_limit: 22,
            time_minutes: 14,
            friendly_fire: true,
            port: 9000,
            focus: 0,
        };
        let config = draft.match_config();

        assert_eq!(config.mode, GameMode::PvpTeams);
        assert_eq!(config.arena_index, 1);
        assert_eq!(config.local_players, 1);
        assert_eq!(config.bots, 2);
        assert_eq!(config.difficulty, Difficulty::Hard);
        assert_eq!(config.score_limit, 22);
        assert_eq!(config.time_limit_secs, 14);
        assert!(config.friendly_fire);
        assert_eq!(draft.total_slots(), 3);
        assert!(draft.validation_message().is_none());
        assert!(draft.status_text().contains("UDP 9000"));
    }

    #[test]
    fn host_campaign_draft_uses_stage_and_ignores_pvp_only_settings() {
        let draft = HostDraft {
            mode: GameMode::Campaign,
            stage: 4,
            arena: 1,
            bots: 3,
            difficulty: Difficulty::Easy,
            score_limit: 40,
            time_minutes: 25,
            friendly_fire: true,
            port: 8888,
            focus: 0,
        };
        let config = draft.match_config();

        assert_eq!(config.mode, GameMode::Campaign);
        assert_eq!(config.stage_index, 4);
        assert_eq!(config.local_players, 1);
        assert_eq!(config.difficulty, Difficulty::Easy);
        assert_eq!(config.bots, 0);
        assert_eq!(config.score_limit, MatchConfig::default().score_limit);
        assert_eq!(
            config.time_limit_secs,
            MatchConfig::default().time_limit_secs
        );
        assert!(!config.friendly_fire);
        assert!(draft.validation_message().is_none());
    }

    #[test]
    fn host_ffa_hides_and_disables_friendly_fire() {
        let draft = HostDraft {
            mode: GameMode::PvpFfa,
            friendly_fire: true,
            ..Default::default()
        };
        assert!(!draft.match_config().friendly_fire);
        assert!(!draft.effective_friendly_fire());
        assert!(!draft.status_text().contains("friendly fire on"));

        let row = SetupRow {
            teams_friendly_fire: true,
            host_pvp: true,
            ..Default::default()
        };
        assert!(!setup_row_visible(
            &row,
            &AppState::HostSetup,
            &PvpDraft::default(),
            &draft
        ));
        assert!(setup_row_visible(
            &row,
            &AppState::HostSetup,
            &PvpDraft::default(),
            &HostDraft {
                mode: GameMode::PvpTeams,
                ..Default::default()
            }
        ));
    }

    #[test]
    fn host_draft_retains_values_when_switching_modes() {
        let mut draft = HostDraft {
            mode: GameMode::Campaign,
            stage: 2,
            arena: 1,
            bots: 2,
            difficulty: Difficulty::Hard,
            score_limit: 17,
            time_minutes: 9,
            friendly_fire: true,
            port: 9999,
            focus: 0,
        };
        draft.cycle_mode(true); // PvP FFA
        assert_eq!(draft.mode, GameMode::PvpFfa);
        assert_eq!(draft.stage, 2);
        assert_eq!(draft.arena, 1);
        assert_eq!(draft.port, 9999);
        draft.cycle_mode(true); // PvP Teams
        assert_eq!(draft.mode, GameMode::PvpTeams);
        assert_eq!(draft.bots, 2);
        assert!(draft.effective_friendly_fire());
        draft.cycle_mode(true); // back to Campaign
        assert_eq!(draft.mode, GameMode::Campaign);
        assert_eq!(draft.score_limit, 17);
        assert_eq!(draft.time_minutes, 9);
        assert_eq!(draft.port, 9999);
    }

    #[test]
    fn host_draft_blocks_invalid_port_and_settings() {
        let draft = HostDraft {
            port: 80,
            ..Default::default()
        };
        assert!(draft.status_text().starts_with("Cannot host:"));
        assert!(
            draft
                .validation_message()
                .expect("invalid port")
                .contains("1024")
        );
        assert_eq!(draft.port, 80, "invalid values are retained for correction");

        let invalid_pvp = HostDraft {
            mode: GameMode::PvpFfa,
            bots: 4,
            ..Default::default()
        };
        assert_eq!(
            invalid_pvp.match_config().validate_local().unwrap_err(),
            ConfigError::BotCount
        );
        assert!(invalid_pvp.validation_message().is_some());
    }

    #[test]
    fn host_fields_skip_friendly_fire_outside_team_battle() {
        let campaign = HostDraft::default();
        assert_eq!(
            campaign.fields(),
            vec![
                HostField::Mode,
                HostField::Stage,
                HostField::Difficulty,
                HostField::Port
            ]
        );
        let ffa = HostDraft {
            mode: GameMode::PvpFfa,
            ..Default::default()
        };
        assert!(!ffa.fields().contains(&HostField::FriendlyFire));
        let teams = HostDraft {
            mode: GameMode::PvpTeams,
            ..Default::default()
        };
        assert!(teams.fields().contains(&HostField::FriendlyFire));
    }

    #[test]
    fn join_draft_parses_and_retains_endpoint_values() {
        let mut join = JoinDraft {
            address: "127.0.0.1".into(),
            port: "9000".into(),
            focus: 0,
        };
        assert_eq!(join.endpoint(), "127.0.0.1:9000");
        assert_eq!(
            join.socket_addr().unwrap(),
            "127.0.0.1:9000".parse().unwrap()
        );
        assert_eq!(join.address, "127.0.0.1");
        assert_eq!(join.port, "9000");
        assert!(join.idle_status_text().contains("127.0.0.1:9000"));

        join.port.clear();
        assert_eq!(join.endpoint(), "127.0.0.1:7777");
        assert_eq!(
            join.socket_addr().unwrap(),
            "127.0.0.1:7777".parse().unwrap()
        );

        join.address = "192.168.1.20:8123".into();
        join.port = "9000".into();
        assert_eq!(join.endpoint(), "192.168.1.20:8123");
        assert_eq!(
            join.socket_addr().unwrap(),
            "192.168.1.20:8123".parse().unwrap()
        );

        join.address = "not an address".into();
        assert!(join.socket_addr().is_err());
        assert_eq!(
            join.address, "not an address",
            "failed parsing must not discard entered values"
        );
        assert_eq!(join.port, "9000");
        assert!(join.idle_status_text().starts_with("Enter a valid"));
    }

    #[test]
    fn join_draft_empty_address_has_neutral_status() {
        let join = JoinDraft::default();
        assert!(join.idle_status_text().contains("Enter a host address"));
        assert!(join.socket_addr().is_err());
    }

    #[test]
    fn join_status_reports_failures_and_uses_neutral_text_when_idle() {
        let join = JoinDraft {
            address: "127.0.0.1".into(),
            port: "7777".into(),
            focus: 0,
        };
        assert_eq!(join_status_text(None, &join), join.idle_status_text());

        let failed = ClientNetResource(ClientNet {
            active: false,
            error: Some("Session is full".into()),
            ..Default::default()
        });
        assert_eq!(
            join_status_text(Some(&failed), &join),
            "Connection failed: Session is full",
            "a join failure remains visible after the client becomes inactive"
        );

        let connecting = ClientNetResource(ClientNet {
            active: true,
            connect_elapsed: 1.2,
            ..Default::default()
        });
        assert_eq!(
            join_status_text(Some(&connecting), &join),
            "Connecting... 1.2s"
        );
    }

    #[test]
    fn lobby_team_labels_identify_every_mode() {
        assert_eq!(lobby_team_label(GameMode::Campaign, 0), "[Defenders]");
        assert_eq!(lobby_team_label(GameMode::PvpFfa, 3), "[FFA]");
        assert_eq!(lobby_team_label(GameMode::PvpTeams, 0), "[Team 1]");
        assert_eq!(lobby_team_label(GameMode::PvpTeams, 1), "[Team 2]");
    }

    #[test]
    fn lobby_config_summary_shows_mode_specific_limits() {
        let campaign = MatchConfig {
            mode: GameMode::Campaign,
            stage_index: 2,
            difficulty: Difficulty::Hard,
            ..Default::default()
        };
        let summary = format_lobby_config(&campaign);
        assert!(summary.contains("Stage 3"));
        assert!(summary.contains("Difficulty Hard"));
        assert!(!summary.contains("Arena"));
        assert!(!summary.contains("Score"));

        let teams = MatchConfig {
            mode: GameMode::PvpTeams,
            arena_index: 1,
            bots: 2,
            difficulty: Difficulty::Normal,
            score_limit: 25,
            time_limit_secs: 12,
            friendly_fire: true,
            ..Default::default()
        };
        let summary = format_lobby_config(&teams);
        assert!(summary.contains("Arena 2"));
        assert!(summary.contains("Bots 2"));
        assert!(summary.contains("Score 25"));
        assert!(summary.contains("Time 12 min"));
        assert!(summary.contains("Friendly fire on"));

        let ffa = MatchConfig {
            mode: GameMode::PvpFfa,
            ..teams
        };
        let summary = format_lobby_config(&ffa);
        assert!(!summary.contains("Friendly fire"));
    }

    #[test]
    fn lobby_config_actions_update_values_and_stay_in_range() {
        let base = MatchConfig {
            mode: GameMode::PvpTeams,
            arena_index: 0,
            bots: 0,
            difficulty: Difficulty::Normal,
            score_limit: 10,
            time_limit_secs: 5,
            friendly_fire: true,
            ..Default::default()
        };

        let mode = apply_lobby_config_action(&base, LobbyConfigAction::CycleMode);
        assert_eq!(mode.mode, GameMode::Campaign);
        assert!(!mode.friendly_fire);
        let arena = apply_lobby_config_action(&base, LobbyConfigAction::CycleArena);
        assert_eq!(arena.arena_index, 1);
        let arena = apply_lobby_config_action(&arena, LobbyConfigAction::CycleArena);
        assert_eq!(arena.arena_index, 0);
        let bots = apply_lobby_config_action(&base, LobbyConfigAction::CycleBots);
        assert_eq!(bots.bots, 1);
        let max_bots = MatchConfig {
            bots: 3,
            ..base.clone()
        };
        assert_eq!(
            apply_lobby_config_action(&max_bots, LobbyConfigAction::CycleBots).bots,
            0
        );

        let score_down = apply_lobby_config_action(
            &MatchConfig {
                score_limit: 1,
                ..base.clone()
            },
            LobbyConfigAction::ScoreDown,
        );
        assert_eq!(score_down.score_limit, 1);
        let score_up = apply_lobby_config_action(
            &MatchConfig {
                score_limit: 50,
                ..base.clone()
            },
            LobbyConfigAction::ScoreUp,
        );
        assert_eq!(score_up.score_limit, 50);
        let time_down = apply_lobby_config_action(
            &MatchConfig {
                time_limit_secs: 1,
                ..base.clone()
            },
            LobbyConfigAction::TimeDown,
        );
        assert_eq!(time_down.time_limit_secs, 1);
        let time_up = apply_lobby_config_action(
            &MatchConfig {
                time_limit_secs: 30,
                ..base.clone()
            },
            LobbyConfigAction::TimeUp,
        );
        assert_eq!(time_up.time_limit_secs, 30);

        let ffa = apply_lobby_config_action(&base, LobbyConfigAction::ToggleTeams);
        assert_eq!(ffa.mode, GameMode::PvpFfa);
        assert!(!ffa.friendly_fire);
        let teams = apply_lobby_config_action(&ffa, LobbyConfigAction::ToggleTeams);
        assert_eq!(teams.mode, GameMode::PvpTeams);

        assert_eq!(base.mode, GameMode::PvpTeams);
        assert_eq!(base.bots, 0);
    }

    #[test]
    fn lobby_config_keys_map_to_host_actions() {
        assert_eq!(
            lobby_config_action_for_key(KeyCode::KeyM),
            Some(LobbyConfigAction::CycleMode)
        );
        assert_eq!(
            lobby_config_action_for_key(KeyCode::KeyA),
            Some(LobbyConfigAction::CycleArena)
        );
        assert_eq!(
            lobby_config_action_for_key(KeyCode::KeyB),
            Some(LobbyConfigAction::CycleBots)
        );
        assert_eq!(
            lobby_config_action_for_key(KeyCode::Minus),
            Some(LobbyConfigAction::ScoreDown)
        );
        assert_eq!(
            lobby_config_action_for_key(KeyCode::Equal),
            Some(LobbyConfigAction::ScoreUp)
        );
        assert_eq!(
            lobby_config_action_for_key(KeyCode::BracketLeft),
            Some(LobbyConfigAction::TimeDown)
        );
        assert_eq!(
            lobby_config_action_for_key(KeyCode::BracketRight),
            Some(LobbyConfigAction::TimeUp)
        );
        assert_eq!(
            lobby_config_action_for_key(KeyCode::KeyT),
            Some(LobbyConfigAction::ToggleTeams)
        );
        assert_eq!(lobby_config_action_for_key(KeyCode::Space), None);
    }

    #[test]
    fn lobby_config_is_host_only() {
        assert!(!host_can_edit_lobby_config(None));
        let inactive = HostNet::default();
        assert!(!host_can_edit_lobby_config(Some(&inactive)));
        let active = HostNet {
            active: true,
            ..Default::default()
        };
        assert!(host_can_edit_lobby_config(Some(&active)));
        let in_match = HostNet {
            active: true,
            match_started: true,
            ..Default::default()
        };
        assert!(!host_can_edit_lobby_config(Some(&in_match)));
    }

    #[test]
    fn lobby_format_shows_teams_and_host_configuration() {
        let config = MatchConfig {
            mode: GameMode::PvpTeams,
            arena_index: 1,
            bots: 2,
            score_limit: 25,
            time_limit_secs: 12,
            friendly_fire: true,
            ..Default::default()
        };
        let host = HostNet {
            active: true,
            port: 7777,
            config: config.clone(),
            players: vec![
                HostPlayer {
                    id: 1,
                    name: "Ada".into(),
                    team: 0,
                    ready: true,
                    is_host: true,
                    connected: true,
                },
                HostPlayer {
                    id: 2,
                    name: "Bob".into(),
                    team: 1,
                    ready: false,
                    is_host: false,
                    connected: true,
                },
            ],
            ..Default::default()
        };
        let host_text = format_lobby(Some(&host), None);
        assert!(host_text.contains("Hosting on port 7777"));
        assert!(host_text.contains("PvP Team Battle"));
        assert!(host_text.contains("Arena 2"));
        assert!(host_text.contains("Bots 2"));
        assert!(host_text.contains("Score 25"));
        assert!(host_text.contains("Time 12 min"));
        assert!(host_text.contains("Friendly fire on"));
        assert!(host_text.contains("Ada#1  [Team 1]  host, READY"));
        assert!(host_text.contains("Bob#2  [Team 2]  not ready"));
        assert!(host_text.contains("Host keys:"));

        let lobby = LobbySnapshot {
            players: vec![
                LobbyPlayer {
                    id: 1,
                    name: "Ada".into(),
                    team: 0,
                    ready: true,
                    is_host: true,
                    connected: true,
                },
                LobbyPlayer {
                    id: 2,
                    name: "Bob".into(),
                    team: 1,
                    ready: true,
                    is_host: false,
                    connected: true,
                },
            ],
            host_id: 1,
            config: MatchConfig {
                mode: GameMode::PvpTeams,
                ..config
            },
            port: 7777,
            in_match: false,
        };
        let client = ClientNetResource(ClientNet {
            active: true,
            lobby: Some(lobby),
            ..Default::default()
        });
        let client_text = format_lobby(None, Some(&client));
        assert!(client_text.contains("Connected on port 7777"));
        assert!(client_text.contains("Ada#1  [Team 1]  host, READY"));
        assert!(client_text.contains("Bob#2  [Team 2]  READY"));
        assert!(!client_text.contains("Host keys:"));
    }

    #[test]
    fn settings_layout_fits_720p_at_2x_ui_scale() {
        assert_eq!(SETTINGS_COLUMN_ONE_ROWS, 8);
        assert_eq!(SETTINGS_COLUMN_TWO_ROWS, 7);
        assert_eq!(
            SETTINGS_COLUMN_ONE_ROWS + SETTINGS_COLUMN_TWO_ROWS,
            5 + PlayerSlot::ALL.len() * PlayerAction::ALL.len()
        );
        let columns_width = SETTINGS_COLUMN_WIDTH * 2.0 + SETTINGS_COLUMN_GAP;
        assert!(
            columns_width <= SETTINGS_AVAILABLE_LOGICAL_WIDTH,
            "two settings columns must fit a 16:9 logical width of 640"
        );
        assert!(
            settings_content_height() <= SETTINGS_AVAILABLE_LOGICAL_HEIGHT,
            "settings content must fit 360 logical pixels, got {}",
            settings_content_height()
        );
    }
}
