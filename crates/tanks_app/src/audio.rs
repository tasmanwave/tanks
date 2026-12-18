//! Sound-effect playback driven by simulation and UI messages.

use bevy::asset::LoadState;
use bevy::audio::{PlaybackSettings, Volume};
use bevy::prelude::*;
use tanks_core::{
    BaseDestroyed, EffectKind, MatchPhase, PhaseChanged, PowerUpCollected, ShotFired,
    TankDestroyed, VisualEffect,
};

use crate::assets::AudioAssets;
use crate::resources::GameSettings;
use crate::states::AppState;

/// A user-facing audio event.
///
/// The simulation/UI emits [`AudioCue`] values; this enum names the sounds the
/// game is expected to produce. Keeping the mapping pure makes it testable
/// without a window, an audio device, or any loaded assets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AudioEvent {
    Fire,
    TankExplosion,
    ImpactExplosion,
    Pickup,
    BaseDestroyed,
    StageStart,
    UiClick,
}

impl AudioEvent {
    /// Asset-relative path of the sound effect for this event.
    pub fn sound_path(self) -> &'static str {
        match self {
            Self::Fire => "audio/fire.wav",
            // Tank deaths and shell impacts deliberately share one effect.
            Self::TankExplosion | Self::ImpactExplosion => "audio/explosion.wav",
            Self::Pickup => "audio/pickup.wav",
            Self::BaseDestroyed => "audio/base_hit.wav",
            Self::StageStart => "audio/stage_start.wav",
            Self::UiClick => "audio/ui_click.wav",
        }
    }
}

#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioCue {
    Fire,
    /// A tank was destroyed.
    Explosion,
    /// A projectile or terrain impact.
    ImpactExplosion,
    Pickup,
    /// The base/eagle was destroyed or hit.
    BaseHit,
    StageStart,
    UiClick,
}

impl AudioCue {
    pub fn event(self) -> AudioEvent {
        match self {
            Self::Fire => AudioEvent::Fire,
            Self::Explosion => AudioEvent::TankExplosion,
            Self::ImpactExplosion => AudioEvent::ImpactExplosion,
            Self::Pickup => AudioEvent::Pickup,
            Self::BaseHit => AudioEvent::BaseDestroyed,
            Self::StageStart => AudioEvent::StageStart,
            Self::UiClick => AudioEvent::UiClick,
        }
    }
}

/// Multiply the master and effects sliders into a linear gain in `0.0..=1.0`.
///
/// Both inputs are percentages (`0..=100`). Out-of-range values are clamped so
/// an invalid setting can never amplify audio or produce a negative gain.
pub fn effective_volume(master_percent: u8, effects_percent: u8) -> f32 {
    let master = f32::from(master_percent.min(100)) / 100.0;
    let effects = f32::from(effects_percent.min(100)) / 100.0;
    master * effects
}

/// Whether a loaded/loading sound handle should be used for playback.
///
/// Missing files must not crash the game. Assets in `NotLoaded`/`Loading` are
/// still handed to Bevy (playback starts once the asset arrives); explicitly
/// failed loads are skipped so a missing file cannot spam playback errors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioLoadState {
    NotStarted,
    Loading,
    Ready,
    Missing,
}

impl AudioLoadState {
    pub fn from_bevy(state: Option<&LoadState>) -> Self {
        match state {
            Some(LoadState::NotLoaded) | None => Self::NotStarted,
            Some(LoadState::Loading) => Self::Loading,
            Some(LoadState::Loaded) => Self::Ready,
            Some(LoadState::Failed(_)) => Self::Missing,
        }
    }

    pub fn should_play(self) -> bool {
        !matches!(self, Self::Missing)
    }
}

/// Reusable helper for any UI or input system that wants the standard click.
///
/// Menu buttons already write this cue on mouse activation. Keyboard-driven
/// menus (whose implementation lives outside this module) can call this helper
/// instead of depending on the internals of the audio plugin.
pub fn queue_ui_click(cues: &mut MessageWriter<AudioCue>) {
    cues.write(AudioCue::UiClick);
}

/// Menu screens where Enter activates the focused item.
pub fn menu_accepts_enter(state: AppState) -> bool {
    matches!(
        state,
        AppState::MainMenu
            | AppState::CampaignSetup
            | AppState::PvpSetup
            | AppState::HostSetup
            | AppState::Join
            | AppState::Results
            | AppState::Settings
            | AppState::HighScores
    )
}

/// Menu screens where Escape backs out or closes the screen.
pub fn menu_accepts_escape(state: AppState) -> bool {
    matches!(
        state,
        AppState::CampaignSetup
            | AppState::PvpSetup
            | AppState::HostSetup
            | AppState::Join
            | AppState::Results
            | AppState::Settings
            | AppState::HighScores
    )
}

/// The main menu binds digits 1-7 to its action list.
pub fn menu_accepts_digits(state: AppState) -> bool {
    state == AppState::MainMenu
}

fn digit_key(index: usize) -> Option<KeyCode> {
    Some(match index {
        0 => KeyCode::Digit1,
        1 => KeyCode::Digit2,
        2 => KeyCode::Digit3,
        3 => KeyCode::Digit4,
        4 => KeyCode::Digit5,
        5 => KeyCode::Digit6,
        6 => KeyCode::Digit7,
        _ => return None,
    })
}

pub struct GameAudioPlugin;

impl Plugin for GameAudioPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<AudioCue>().add_systems(
            Update,
            (
                simulation_audio,
                phase_audio,
                keyboard_ui_audio,
                queue_audio,
                play_queued_audio,
            )
                .chain(),
        );
    }
}

fn queue_audio(mut cues: MessageWriter<AudioCue>) {
    // This system exists so other modules can share the same message type.
    let _ = &mut cues;
}

fn simulation_audio(
    mut shots: MessageReader<ShotFired>,
    mut destroyed: MessageReader<TankDestroyed>,
    mut pickups: MessageReader<PowerUpCollected>,
    mut bases: MessageReader<BaseDestroyed>,
    mut visuals: MessageReader<VisualEffect>,
    mut cues: MessageWriter<AudioCue>,
) {
    for _ in shots.read() {
        cues.write(AudioCue::Fire);
    }
    for _ in destroyed.read() {
        cues.write(AudioCue::Explosion);
    }
    for _ in pickups.read() {
        cues.write(AudioCue::Pickup);
    }
    for _ in bases.read() {
        cues.write(AudioCue::BaseHit);
    }
    // The simulation may emit a generic impact explosion in addition to the
    // explicit tank-destruction event. They are separate cues on purpose.
    for effect in visuals.read() {
        if matches!(effect.kind, EffectKind::Explosion) {
            cues.write(AudioCue::ImpactExplosion);
        }
    }
}

fn phase_audio(
    mut phases: MessageReader<PhaseChanged>,
    state: Option<Res<tanks_core::MatchState>>,
    mut cues: MessageWriter<AudioCue>,
) {
    if phases.read().count() == 0 {
        return;
    }
    if state.is_some_and(|state| state.phase == MatchPhase::Countdown) {
        cues.write(AudioCue::StageStart);
    }
}

/// Play the UI click for keyboard-driven menu activation.
///
/// Mouse activation already writes `AudioCue::UiClick` from the UI module. This
/// system covers the keyboard paths (Enter/Escape/digits) without editing the
/// UI module, and the playback system de-duplicates clicks within one frame.
fn keyboard_ui_audio(
    keys: Res<ButtonInput<KeyCode>>,
    state: Res<State<AppState>>,
    mut cues: MessageWriter<AudioCue>,
) {
    let state = *state.get();
    let enter = menu_accepts_enter(state) && keys.just_pressed(KeyCode::Enter);
    let escape = menu_accepts_escape(state) && keys.just_pressed(KeyCode::Escape);
    let digit = menu_accepts_digits(state)
        && (0..7).any(|index| digit_key(index).is_some_and(|key| keys.just_pressed(key)));
    if enter || escape || digit {
        queue_ui_click(&mut cues);
    }
}

fn play_queued_audio(
    mut cues: MessageReader<AudioCue>,
    assets: Option<Res<AudioAssets>>,
    asset_server: Res<AssetServer>,
    settings: Res<GameSettings>,
    time: Res<Time>,
    mut last_ui_click: Local<f32>,
    mut commands: Commands,
) {
    let Some(assets) = assets else {
        cues.clear();
        return;
    };
    let volume = effective_volume(settings.0.master_volume, settings.0.effects_volume);
    if volume <= 0.0 {
        // Zero volume is a hard mute: do not spawn audio entities at all.
        cues.clear();
        return;
    }
    let now = time.elapsed_secs();
    for cue in cues.read() {
        if *cue == AudioCue::UiClick {
            // Mouse activation writes its own cue and the keyboard bridge may
            // also see the same frame; coalesce that into one click.
            if now - *last_ui_click < 0.05 {
                continue;
            }
            *last_ui_click = now;
        }
        let event = cue.event();
        let source = assets.handle_for(event);
        let load_state =
            AudioLoadState::from_bevy(asset_server.get_load_state(source.id()).as_ref());
        if !load_state.should_play() {
            continue;
        }
        commands.spawn((
            AudioPlayer::new(source.clone()),
            PlaybackSettings {
                volume: Volume::Linear(volume),
                ..PlaybackSettings::DESPAWN
            },
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_cue_has_a_complete_event_mapping() {
        let cues = [
            AudioCue::Fire,
            AudioCue::Explosion,
            AudioCue::ImpactExplosion,
            AudioCue::Pickup,
            AudioCue::BaseHit,
            AudioCue::StageStart,
            AudioCue::UiClick,
        ];
        let events: Vec<AudioEvent> = cues.iter().map(|cue| cue.event()).collect();
        assert_eq!(
            events,
            vec![
                AudioEvent::Fire,
                AudioEvent::TankExplosion,
                AudioEvent::ImpactExplosion,
                AudioEvent::Pickup,
                AudioEvent::BaseDestroyed,
                AudioEvent::StageStart,
                AudioEvent::UiClick,
            ]
        );
        for event in events {
            assert!(!event.sound_path().is_empty());
            assert!(event.sound_path().starts_with("audio/"));
            assert!(event.sound_path().ends_with(".wav"));
        }
    }

    #[test]
    fn event_paths_match_the_documented_assets() {
        assert_eq!(AudioEvent::Fire.sound_path(), "audio/fire.wav");
        assert_eq!(
            AudioEvent::TankExplosion.sound_path(),
            "audio/explosion.wav"
        );
        assert_eq!(
            AudioEvent::ImpactExplosion.sound_path(),
            "audio/explosion.wav"
        );
        assert_eq!(AudioEvent::Pickup.sound_path(), "audio/pickup.wav");
        assert_eq!(AudioEvent::BaseDestroyed.sound_path(), "audio/base_hit.wav");
        assert_eq!(AudioEvent::StageStart.sound_path(), "audio/stage_start.wav");
        assert_eq!(AudioEvent::UiClick.sound_path(), "audio/ui_click.wav");
    }

    #[test]
    fn volume_is_master_times_effects() {
        assert!((effective_volume(100, 100) - 1.0).abs() < f32::EPSILON);
        assert!((effective_volume(50, 50) - 0.25).abs() < f32::EPSILON);
        assert!((effective_volume(80, 25) - 0.20).abs() < f32::EPSILON);
        assert!((effective_volume(35, 40) - 0.14).abs() < 0.0001);
    }

    #[test]
    fn either_volume_at_zero_is_a_hard_mute() {
        assert_eq!(effective_volume(0, 100), 0.0);
        assert_eq!(effective_volume(100, 0), 0.0);
        assert_eq!(effective_volume(0, 0), 0.0);
    }

    #[test]
    fn out_of_range_volume_values_are_clamped() {
        assert_eq!(effective_volume(255, 100), 1.0);
        assert_eq!(effective_volume(100, 255), 1.0);
        assert_eq!(effective_volume(255, 255), 1.0);
    }

    #[test]
    fn missing_audio_handles_are_skipped_but_loading_handles_play() {
        assert!(!AudioLoadState::Missing.should_play());
        assert!(AudioLoadState::NotStarted.should_play());
        assert!(AudioLoadState::Loading.should_play());
        assert!(AudioLoadState::Ready.should_play());
        assert_eq!(AudioLoadState::from_bevy(None), AudioLoadState::NotStarted);
        assert_eq!(
            AudioLoadState::from_bevy(Some(&LoadState::NotLoaded)),
            AudioLoadState::NotStarted
        );
        assert_eq!(
            AudioLoadState::from_bevy(Some(&LoadState::Loading)),
            AudioLoadState::Loading
        );
        assert_eq!(
            AudioLoadState::from_bevy(Some(&LoadState::Loaded)),
            AudioLoadState::Ready
        );
        let failed = LoadState::Failed(std::sync::Arc::new(
            bevy::asset::AssetLoadError::AssetMetaReadError,
        ));
        assert_eq!(
            AudioLoadState::from_bevy(Some(&failed)),
            AudioLoadState::Missing
        );
    }

    #[test]
    fn keyboard_activation_states_are_limited_to_menus() {
        assert!(menu_accepts_enter(AppState::MainMenu));
        assert!(menu_accepts_escape(AppState::Results));
        assert!(menu_accepts_digits(AppState::MainMenu));
        assert!(!menu_accepts_digits(AppState::HighScores));
        assert!(!menu_accepts_enter(AppState::InMatch));
        assert!(!menu_accepts_escape(AppState::Lobby));
    }
}
