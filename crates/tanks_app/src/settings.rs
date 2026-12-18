//! Player-facing settings and the key-binding model.
//!
//! [`Settings`] is the serializable form persisted by [`crate::persistence`].
//! It deliberately has no Bevy resource wrapper: the app can turn it into a
//! resource at startup, while menus can validate edits against this module
//! before applying or saving them.
//!
//! Key bindings are represented by the small serializable [`GameKey`] enum
//! rather than Bevy's `KeyCode`, so the on-disk format is stable and portable.

use std::fmt;

use bevy::input::keyboard::KeyCode;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Current on-disk schema version for [`Settings`].
pub const SETTINGS_VERSION: u32 = 1;

/// Maximum number of characters in a player name.
pub const MAX_NAME_LEN: usize = 16;

/// Name used when a supplied player name sanitizes to nothing.
pub const DEFAULT_PLAYER_NAME: &str = "Player";

/// Minimum volume accepted by [`Settings::validate`].
pub const MIN_VOLUME: u8 = 0;

/// Maximum volume accepted by [`Settings::validate`].
pub const MAX_VOLUME: u8 = 100;

/// Minimum UI scale accepted by [`Settings::validate`].
pub const MIN_UI_SCALE: f32 = 0.75;

/// Maximum UI scale accepted by [`Settings::validate`].
pub const MAX_UI_SCALE: f32 = 2.0;

/// Master volume used by [`Settings::default`].
pub const DEFAULT_MASTER_VOLUME: u8 = 80;

/// Effects volume used by [`Settings::default`].
pub const DEFAULT_EFFECTS_VOLUME: u8 = 80;

/// UI scale used by [`Settings::default`].
pub const DEFAULT_UI_SCALE: f32 = 1.0;

/// Number of local players that can have bindings.
pub const PLAYER_COUNT: usize = 2;

/// Number of bindable actions per player.
pub const ACTIONS_PER_PLAYER: usize = 5;

/// How the game window is presented.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WindowMode {
    /// A normal resizable window.
    #[default]
    Windowed,
    /// A borderless window covering the full screen.
    BorderlessFullscreen,
}

/// A local player slot that owns a set of bindings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PlayerSlot {
    /// Local player one.
    Player1,
    /// Local player two.
    Player2,
}

impl PlayerSlot {
    /// Every slot in display order.
    pub const ALL: [Self; PLAYER_COUNT] = [Self::Player1, Self::Player2];

    /// Zero-based index into a per-player array.
    pub const fn index(self) -> usize {
        match self {
            Self::Player1 => 0,
            Self::Player2 => 1,
        }
    }
}

impl fmt::Display for PlayerSlot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Player1 => f.write_str("Player 1"),
            Self::Player2 => f.write_str("Player 2"),
        }
    }
}

/// A gameplay action that can be bound to a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PlayerAction {
    /// Move up.
    Up,
    /// Move down.
    Down,
    /// Move left.
    Left,
    /// Move right.
    Right,
    /// Fire the tank's weapon.
    Fire,
}

impl PlayerAction {
    /// Every bindable action in a stable display order.
    pub const ALL: [Self; ACTIONS_PER_PLAYER] =
        [Self::Up, Self::Down, Self::Left, Self::Right, Self::Fire];
}

impl fmt::Display for PlayerAction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Up => f.write_str("up"),
            Self::Down => f.write_str("down"),
            Self::Left => f.write_str("left"),
            Self::Right => f.write_str("right"),
            Self::Fire => f.write_str("fire"),
        }
    }
}

/// A serializable keyboard key usable for gameplay bindings.
///
/// The set intentionally covers the keys the game's default controls need and
/// common alternatives; unsupported Bevy keys convert to `None` via
/// [`GameKey::from_key_code`] or the `TryFrom` implementation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GameKey {
    /// The `A` key.
    A,
    /// The `B` key.
    B,
    /// The `C` key.
    C,
    /// The `D` key.
    D,
    /// The `E` key.
    E,
    /// The `F` key.
    F,
    /// The `G` key.
    G,
    /// The `H` key.
    H,
    /// The `I` key.
    I,
    /// The `J` key.
    J,
    /// The `K` key.
    K,
    /// The `L` key.
    L,
    /// The `M` key.
    M,
    /// The `N` key.
    N,
    /// The `O` key.
    O,
    /// The `P` key.
    P,
    /// The `Q` key.
    Q,
    /// The `R` key.
    R,
    /// The `S` key.
    S,
    /// The `T` key.
    T,
    /// The `U` key.
    U,
    /// The `V` key.
    V,
    /// The `W` key.
    W,
    /// The `X` key.
    X,
    /// The `Y` key.
    Y,
    /// The `Z` key.
    Z,
    /// The `0` key.
    Digit0,
    /// The `1` key.
    Digit1,
    /// The `2` key.
    Digit2,
    /// The `3` key.
    Digit3,
    /// The `4` key.
    Digit4,
    /// The `5` key.
    Digit5,
    /// The `6` key.
    Digit6,
    /// The `7` key.
    Digit7,
    /// The `8` key.
    Digit8,
    /// The `9` key.
    Digit9,
    /// The up arrow key.
    ArrowUp,
    /// The down arrow key.
    ArrowDown,
    /// The left arrow key.
    ArrowLeft,
    /// The right arrow key.
    ArrowRight,
    /// The space bar.
    Space,
    /// The Enter/Return key.
    Enter,
    /// The left Shift key.
    ShiftLeft,
    /// The left Control key.
    ControlLeft,
}

impl GameKey {
    /// Every supported key in a stable order.
    pub const ALL: [Self; 44] = [
        Self::A,
        Self::B,
        Self::C,
        Self::D,
        Self::E,
        Self::F,
        Self::G,
        Self::H,
        Self::I,
        Self::J,
        Self::K,
        Self::L,
        Self::M,
        Self::N,
        Self::O,
        Self::P,
        Self::Q,
        Self::R,
        Self::S,
        Self::T,
        Self::U,
        Self::V,
        Self::W,
        Self::X,
        Self::Y,
        Self::Z,
        Self::Digit0,
        Self::Digit1,
        Self::Digit2,
        Self::Digit3,
        Self::Digit4,
        Self::Digit5,
        Self::Digit6,
        Self::Digit7,
        Self::Digit8,
        Self::Digit9,
        Self::ArrowUp,
        Self::ArrowDown,
        Self::ArrowLeft,
        Self::ArrowRight,
        Self::Space,
        Self::Enter,
        Self::ShiftLeft,
        Self::ControlLeft,
    ];

    /// Translate this serializable key into Bevy's runtime key code.
    pub fn to_key_code(self) -> KeyCode {
        match self {
            Self::A => KeyCode::KeyA,
            Self::B => KeyCode::KeyB,
            Self::C => KeyCode::KeyC,
            Self::D => KeyCode::KeyD,
            Self::E => KeyCode::KeyE,
            Self::F => KeyCode::KeyF,
            Self::G => KeyCode::KeyG,
            Self::H => KeyCode::KeyH,
            Self::I => KeyCode::KeyI,
            Self::J => KeyCode::KeyJ,
            Self::K => KeyCode::KeyK,
            Self::L => KeyCode::KeyL,
            Self::M => KeyCode::KeyM,
            Self::N => KeyCode::KeyN,
            Self::O => KeyCode::KeyO,
            Self::P => KeyCode::KeyP,
            Self::Q => KeyCode::KeyQ,
            Self::R => KeyCode::KeyR,
            Self::S => KeyCode::KeyS,
            Self::T => KeyCode::KeyT,
            Self::U => KeyCode::KeyU,
            Self::V => KeyCode::KeyV,
            Self::W => KeyCode::KeyW,
            Self::X => KeyCode::KeyX,
            Self::Y => KeyCode::KeyY,
            Self::Z => KeyCode::KeyZ,
            Self::Digit0 => KeyCode::Digit0,
            Self::Digit1 => KeyCode::Digit1,
            Self::Digit2 => KeyCode::Digit2,
            Self::Digit3 => KeyCode::Digit3,
            Self::Digit4 => KeyCode::Digit4,
            Self::Digit5 => KeyCode::Digit5,
            Self::Digit6 => KeyCode::Digit6,
            Self::Digit7 => KeyCode::Digit7,
            Self::Digit8 => KeyCode::Digit8,
            Self::Digit9 => KeyCode::Digit9,
            Self::ArrowUp => KeyCode::ArrowUp,
            Self::ArrowDown => KeyCode::ArrowDown,
            Self::ArrowLeft => KeyCode::ArrowLeft,
            Self::ArrowRight => KeyCode::ArrowRight,
            Self::Space => KeyCode::Space,
            Self::Enter => KeyCode::Enter,
            Self::ShiftLeft => KeyCode::ShiftLeft,
            Self::ControlLeft => KeyCode::ControlLeft,
        }
    }

    /// Translate a Bevy key into a bindable key, if it is supported.
    pub fn from_key_code(code: KeyCode) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|candidate| candidate.to_key_code() == code)
    }
}

impl fmt::Display for GameKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::A => f.write_str("A"),
            Self::B => f.write_str("B"),
            Self::C => f.write_str("C"),
            Self::D => f.write_str("D"),
            Self::E => f.write_str("E"),
            Self::F => f.write_str("F"),
            Self::G => f.write_str("G"),
            Self::H => f.write_str("H"),
            Self::I => f.write_str("I"),
            Self::J => f.write_str("J"),
            Self::K => f.write_str("K"),
            Self::L => f.write_str("L"),
            Self::M => f.write_str("M"),
            Self::N => f.write_str("N"),
            Self::O => f.write_str("O"),
            Self::P => f.write_str("P"),
            Self::Q => f.write_str("Q"),
            Self::R => f.write_str("R"),
            Self::S => f.write_str("S"),
            Self::T => f.write_str("T"),
            Self::U => f.write_str("U"),
            Self::V => f.write_str("V"),
            Self::W => f.write_str("W"),
            Self::X => f.write_str("X"),
            Self::Y => f.write_str("Y"),
            Self::Z => f.write_str("Z"),
            Self::Digit0 => f.write_str("0"),
            Self::Digit1 => f.write_str("1"),
            Self::Digit2 => f.write_str("2"),
            Self::Digit3 => f.write_str("3"),
            Self::Digit4 => f.write_str("4"),
            Self::Digit5 => f.write_str("5"),
            Self::Digit6 => f.write_str("6"),
            Self::Digit7 => f.write_str("7"),
            Self::Digit8 => f.write_str("8"),
            Self::Digit9 => f.write_str("9"),
            Self::ArrowUp => f.write_str("Up arrow"),
            Self::ArrowDown => f.write_str("Down arrow"),
            Self::ArrowLeft => f.write_str("Left arrow"),
            Self::ArrowRight => f.write_str("Right arrow"),
            Self::Space => f.write_str("Space"),
            Self::Enter => f.write_str("Enter"),
            Self::ShiftLeft => f.write_str("Left Shift"),
            Self::ControlLeft => f.write_str("Left Ctrl"),
        }
    }
}

impl From<GameKey> for KeyCode {
    fn from(key: GameKey) -> Self {
        key.to_key_code()
    }
}

/// Error returned when a Bevy key has no serializable [`GameKey`] equivalent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnsupportedKeyCode(pub KeyCode);

impl fmt::Display for UnsupportedKeyCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?} is not a supported game key", self.0)
    }
}

impl std::error::Error for UnsupportedKeyCode {}

impl TryFrom<KeyCode> for GameKey {
    type Error = UnsupportedKeyCode;

    fn try_from(code: KeyCode) -> Result<Self, Self::Error> {
        Self::from_key_code(code).ok_or(UnsupportedKeyCode(code))
    }
}

/// The five bindings belonging to one local player.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerBindings {
    /// Key that moves the tank up.
    pub up: GameKey,
    /// Key that moves the tank down.
    pub down: GameKey,
    /// Key that moves the tank left.
    pub left: GameKey,
    /// Key that moves the tank right.
    pub right: GameKey,
    /// Key that fires.
    pub fire: GameKey,
}

impl PlayerBindings {
    /// Default bindings for player one: WASD plus Space.
    pub const PLAYER_ONE: Self = Self {
        up: GameKey::W,
        down: GameKey::S,
        left: GameKey::A,
        right: GameKey::D,
        fire: GameKey::Space,
    };

    /// Default bindings for player two: arrow keys plus Enter.
    pub const PLAYER_TWO: Self = Self {
        up: GameKey::ArrowUp,
        down: GameKey::ArrowDown,
        left: GameKey::ArrowLeft,
        right: GameKey::ArrowRight,
        fire: GameKey::Enter,
    };

    /// Return the key bound to `action`.
    pub const fn get(&self, action: PlayerAction) -> GameKey {
        match action {
            PlayerAction::Up => self.up,
            PlayerAction::Down => self.down,
            PlayerAction::Left => self.left,
            PlayerAction::Right => self.right,
            PlayerAction::Fire => self.fire,
        }
    }

    fn set(&mut self, action: PlayerAction, key: GameKey) {
        match action {
            PlayerAction::Up => self.up = key,
            PlayerAction::Down => self.down = key,
            PlayerAction::Left => self.left = key,
            PlayerAction::Right => self.right = key,
            PlayerAction::Fire => self.fire = key,
        }
    }
}

/// All persisted player preferences.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    /// On-disk schema version. See [`SETTINGS_VERSION`].
    pub version: u32,
    /// Display name used in menus and lobbies.
    pub player_name: String,
    /// Master output volume, `0..=100`.
    pub master_volume: u8,
    /// Sound-effect volume, `0..=100`.
    pub effects_volume: u8,
    /// Window presentation mode.
    pub window_mode: WindowMode,
    /// UI scale multiplier, `0.75..=2.0`.
    pub ui_scale: f32,
    /// Per-player bindings, indexed by [`PlayerSlot::index`].
    pub bindings: [PlayerBindings; PLAYER_COUNT],
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: SETTINGS_VERSION,
            player_name: DEFAULT_PLAYER_NAME.to_owned(),
            master_volume: DEFAULT_MASTER_VOLUME,
            effects_volume: DEFAULT_EFFECTS_VOLUME,
            window_mode: WindowMode::Windowed,
            ui_scale: DEFAULT_UI_SCALE,
            bindings: [PlayerBindings::PLAYER_ONE, PlayerBindings::PLAYER_TWO],
        }
    }
}

impl Settings {
    /// Return the player name in a safe, displayable form.
    ///
    /// Control characters are removed, surrounding whitespace is trimmed, and
    /// the result is truncated to [`MAX_NAME_LEN`] characters. If nothing
    /// remains, [`DEFAULT_PLAYER_NAME`] is returned.
    pub fn sanitized_name(&self) -> String {
        sanitize_player_name(&self.player_name)
    }

    /// Validate every field and all key bindings.
    ///
    /// Duplicate keys are rejected per player; the same key may be used by
    /// different players.
    pub fn validate(&self) -> Result<(), SettingsError> {
        if self.version != SETTINGS_VERSION {
            return Err(SettingsError::UnsupportedVersion {
                found: self.version,
                expected: SETTINGS_VERSION,
            });
        }
        validate_player_name(&self.player_name)?;
        validate_volume("Master volume", self.master_volume)?;
        validate_volume("Effects volume", self.effects_volume)?;
        if !self.ui_scale.is_finite() || !(MIN_UI_SCALE..=MAX_UI_SCALE).contains(&self.ui_scale) {
            return Err(SettingsError::UiScaleOutOfRange {
                value: self.ui_scale,
            });
        }
        for player in PlayerSlot::ALL {
            let bindings = &self.bindings[player.index()];
            for (index, action) in PlayerAction::ALL.into_iter().enumerate() {
                for other in PlayerAction::ALL.into_iter().skip(index + 1) {
                    let key = bindings.get(action);
                    if key == bindings.get(other) {
                        return Err(SettingsError::DuplicateBinding {
                            player,
                            key,
                            existing: other,
                            attempted: action,
                        });
                    }
                }
            }
        }
        Ok(())
    }

    /// Replace every value with the documented defaults.
    pub fn reset_to_defaults(&mut self) {
        *self = Self::default();
    }

    /// Bind `key` to `action` for `player`.
    ///
    /// The assignment is rejected without changing anything if another action
    /// of the same player already uses `key`. Re-binding an action to its
    /// current key succeeds.
    pub fn set_binding(
        &mut self,
        player: PlayerSlot,
        action: PlayerAction,
        key: GameKey,
    ) -> Result<(), SettingsError> {
        let bindings = &mut self.bindings[player.index()];
        for existing in PlayerAction::ALL {
            if existing != action && bindings.get(existing) == key {
                return Err(SettingsError::DuplicateBinding {
                    player,
                    key,
                    existing,
                    attempted: action,
                });
            }
        }
        bindings.set(action, key);
        Ok(())
    }

    /// Return the key bound to `action` for `player`.
    pub fn binding(&self, player: PlayerSlot, action: PlayerAction) -> GameKey {
        self.bindings[player.index()].get(action)
    }

    /// Return all bindings for `player`.
    pub fn bindings_for(&self, player: PlayerSlot) -> &PlayerBindings {
        &self.bindings[player.index()]
    }
}

/// Sanitize an arbitrary display name for safe presentation.
///
/// See [`Settings::sanitized_name`] for the exact rules.
pub fn sanitize_player_name(name: &str) -> String {
    let filtered: String = name.chars().filter(|ch| !ch.is_control()).collect();
    let trimmed = filtered.trim();
    if trimmed.is_empty() {
        return DEFAULT_PLAYER_NAME.to_owned();
    }
    let truncated: String = trimmed.chars().take(MAX_NAME_LEN).collect();
    let result = truncated.trim_end();
    if result.is_empty() {
        DEFAULT_PLAYER_NAME.to_owned()
    } else {
        result.to_owned()
    }
}

fn validate_player_name(name: &str) -> Result<(), SettingsError> {
    if name.chars().any(char::is_control) {
        return Err(SettingsError::PlayerNameHasControlCharacters);
    }
    if name.trim().is_empty() {
        return Err(SettingsError::EmptyPlayerName);
    }
    let length = name.chars().count();
    if length > MAX_NAME_LEN {
        return Err(SettingsError::PlayerNameTooLong {
            length,
            max: MAX_NAME_LEN,
        });
    }
    Ok(())
}

fn validate_volume(field: &'static str, value: u8) -> Result<(), SettingsError> {
    if !(MIN_VOLUME..=MAX_VOLUME).contains(&value) {
        return Err(SettingsError::VolumeOutOfRange { field, value });
    }
    Ok(())
}

/// A rejected settings edit.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum SettingsError {
    /// The player name contained only whitespace.
    #[error("player name must not be empty")]
    EmptyPlayerName,
    /// The player name is longer than [`MAX_NAME_LEN`] characters.
    #[error("player name must be at most {max} characters (got {length})")]
    PlayerNameTooLong {
        /// Actual character count.
        length: usize,
        /// Allowed character count.
        max: usize,
    },
    /// The player name contains control characters that cannot be displayed.
    #[error("player name may not contain control characters")]
    PlayerNameHasControlCharacters,
    /// A volume is outside `0..=100`.
    #[error("{field} must be between {min} and {max} (got {value})", min = MIN_VOLUME, max = MAX_VOLUME)]
    VolumeOutOfRange {
        /// Human-readable field name.
        field: &'static str,
        /// Rejected value.
        value: u8,
    },
    /// The UI scale is outside the supported range (or is not finite).
    #[error(
        "UI scale must be between {min} and {max} (got {value})",
        min = MIN_UI_SCALE,
        max = MAX_UI_SCALE
    )]
    UiScaleOutOfRange {
        /// Rejected value.
        value: f32,
    },
    /// The settings file came from an unsupported schema version.
    #[error("unsupported settings version {found} (expected {expected})")]
    UnsupportedVersion {
        /// Version read from the file.
        found: u32,
        /// Version this build understands.
        expected: u32,
    },
    /// Two actions for one player use the same key.
    #[error("{player} already binds {key} to {existing}; choose a different key for {attempted}")]
    DuplicateBinding {
        /// Player whose bindings conflict.
        player: PlayerSlot,
        /// The conflicting key.
        key: GameKey,
        /// Action that currently owns the key.
        existing: PlayerAction,
        /// Action that was being assigned.
        attempted: PlayerAction,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_settings_are_valid_with_expected_keys() {
        let settings = Settings::default();
        assert_eq!(settings.version, SETTINGS_VERSION);
        assert_eq!(settings.player_name, DEFAULT_PLAYER_NAME);
        assert!(settings.validate().is_ok());

        assert_eq!(
            settings.binding(PlayerSlot::Player1, PlayerAction::Up),
            GameKey::W
        );
        assert_eq!(
            settings.binding(PlayerSlot::Player1, PlayerAction::Down),
            GameKey::S
        );
        assert_eq!(
            settings.binding(PlayerSlot::Player1, PlayerAction::Left),
            GameKey::A
        );
        assert_eq!(
            settings.binding(PlayerSlot::Player1, PlayerAction::Right),
            GameKey::D
        );
        assert_eq!(
            settings.binding(PlayerSlot::Player1, PlayerAction::Fire),
            GameKey::Space
        );

        assert_eq!(
            settings.binding(PlayerSlot::Player2, PlayerAction::Up),
            GameKey::ArrowUp
        );
        assert_eq!(
            settings.binding(PlayerSlot::Player2, PlayerAction::Down),
            GameKey::ArrowDown
        );
        assert_eq!(
            settings.binding(PlayerSlot::Player2, PlayerAction::Left),
            GameKey::ArrowLeft
        );
        assert_eq!(
            settings.binding(PlayerSlot::Player2, PlayerAction::Right),
            GameKey::ArrowRight
        );
        assert_eq!(
            settings.binding(PlayerSlot::Player2, PlayerAction::Fire),
            GameKey::Enter
        );
    }

    #[test]
    fn name_sanitization_falls_back_and_truncates() {
        let mut settings = Settings {
            player_name: "   ".into(),
            ..Settings::default()
        };
        assert_eq!(settings.sanitized_name(), DEFAULT_PLAYER_NAME);

        settings.player_name = "bad\tname\n".into();
        assert_eq!(settings.sanitized_name(), "badname");

        settings.player_name = "A".repeat(MAX_NAME_LEN + 10);
        assert_eq!(
            settings.sanitized_name(),
            "A".repeat(MAX_NAME_LEN),
            "long names are truncated to the limit"
        );

        settings.player_name = "\u{7f}\u{1f}".into();
        assert_eq!(settings.sanitized_name(), DEFAULT_PLAYER_NAME);
    }

    #[test]
    fn invalid_names_are_rejected() {
        let mut settings = Settings::default();

        settings.player_name.clear();
        assert_eq!(settings.validate(), Err(SettingsError::EmptyPlayerName));

        settings.player_name = "    ".into();
        assert_eq!(settings.validate(), Err(SettingsError::EmptyPlayerName));

        settings.player_name = "bad\tname".into();
        assert_eq!(
            settings.validate(),
            Err(SettingsError::PlayerNameHasControlCharacters)
        );

        settings.player_name = "A".repeat(MAX_NAME_LEN + 1);
        assert!(matches!(
            settings.validate(),
            Err(SettingsError::PlayerNameTooLong { .. })
        ));

        settings.player_name = "A".repeat(MAX_NAME_LEN);
        assert!(settings.validate().is_ok());
    }

    #[test]
    fn volumes_and_ui_scale_must_be_in_range() {
        let mut settings = Settings {
            master_volume: MAX_VOLUME,
            effects_volume: MIN_VOLUME,
            ui_scale: MIN_UI_SCALE,
            ..Default::default()
        };
        assert!(settings.validate().is_ok());

        settings.ui_scale = MAX_UI_SCALE;
        assert!(settings.validate().is_ok());

        settings.master_volume = MAX_VOLUME + 1;
        assert!(matches!(
            settings.validate(),
            Err(SettingsError::VolumeOutOfRange { field, .. }) if field == "Master volume"
        ));

        settings.master_volume = DEFAULT_MASTER_VOLUME;
        settings.effects_volume = MAX_VOLUME + 1;
        assert!(matches!(
            settings.validate(),
            Err(SettingsError::VolumeOutOfRange { field, .. }) if field == "Effects volume"
        ));

        settings.effects_volume = DEFAULT_EFFECTS_VOLUME;

        settings.ui_scale = MIN_UI_SCALE - 0.01;
        assert!(matches!(
            settings.validate(),
            Err(SettingsError::UiScaleOutOfRange { .. })
        ));

        settings.ui_scale = MAX_UI_SCALE + 0.01;
        assert!(matches!(
            settings.validate(),
            Err(SettingsError::UiScaleOutOfRange { .. })
        ));

        settings.ui_scale = f32::NAN;
        assert!(matches!(
            settings.validate(),
            Err(SettingsError::UiScaleOutOfRange { .. })
        ));
    }

    #[test]
    fn duplicate_binding_within_a_player_is_rejected() {
        let mut settings = Settings::default();
        let before = settings.clone();

        let error = settings
            .set_binding(PlayerSlot::Player1, PlayerAction::Fire, GameKey::W)
            .expect_err("W is already used for up");

        assert!(matches!(
            error,
            SettingsError::DuplicateBinding {
                player: PlayerSlot::Player1,
                key: GameKey::W,
                existing: PlayerAction::Up,
                attempted: PlayerAction::Fire,
            }
        ));
        assert_eq!(settings, before, "a rejected edit must not mutate settings");
        assert!(error.to_string().contains("already binds W"));
    }

    #[test]
    fn rebinding_to_the_same_key_is_allowed() {
        let mut settings = Settings::default();
        settings
            .set_binding(PlayerSlot::Player1, PlayerAction::Up, GameKey::W)
            .expect("re-binding an action to its current key is a no-op");
        assert!(settings.validate().is_ok());
    }

    #[test]
    fn the_same_key_may_be_shared_across_players() {
        let mut settings = Settings::default();
        settings
            .set_binding(PlayerSlot::Player2, PlayerAction::Fire, GameKey::Space)
            .expect("player two may reuse player one's fire key");
        settings
            .set_binding(PlayerSlot::Player2, PlayerAction::Up, GameKey::W)
            .expect("player two may reuse player one's movement keys");

        assert_eq!(
            settings.binding(PlayerSlot::Player1, PlayerAction::Fire),
            settings.binding(PlayerSlot::Player2, PlayerAction::Fire)
        );
        assert!(settings.validate().is_ok());
    }

    #[test]
    fn reset_restores_every_default() {
        let mut settings = Settings {
            player_name: "Renamed".into(),
            master_volume: 5,
            effects_volume: 0,
            window_mode: WindowMode::BorderlessFullscreen,
            ui_scale: 1.75,
            ..Settings::default()
        };
        settings
            .set_binding(PlayerSlot::Player1, PlayerAction::Fire, GameKey::Q)
            .expect("Q is free");

        settings.reset_to_defaults();

        assert_eq!(settings, Settings::default());
    }

    #[test]
    fn game_keys_convert_to_and_from_bevy_key_codes() {
        for key in GameKey::ALL {
            let code = key.to_key_code();
            assert_eq!(GameKey::from_key_code(code), Some(key));
            assert_eq!(GameKey::try_from(code), Ok(key));
            assert_eq!(KeyCode::from(key), code);
        }

        assert_eq!(GameKey::from_key_code(KeyCode::F1), None);
        assert!(matches!(
            GameKey::try_from(KeyCode::F1),
            Err(UnsupportedKeyCode(KeyCode::F1))
        ));
    }

    #[test]
    fn unsupported_version_fails_validation() {
        let settings = Settings {
            version: SETTINGS_VERSION + 1,
            ..Settings::default()
        };
        assert!(matches!(
            settings.validate(),
            Err(SettingsError::UnsupportedVersion { .. })
        ));
    }
}
