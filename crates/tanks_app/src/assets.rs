//! Runtime asset discovery and content loading.

use std::path::{Path, PathBuf};

use bevy::prelude::*;
use tanks_core::{BotProfile, BotProfiles, ContentCatalog, load_catalog};

use crate::audio::AudioEvent;
use crate::render::SpriteAssets;

#[derive(Resource, Debug, Clone)]
pub struct ContentState {
    pub catalog: Option<ContentCatalog>,
    pub error: Option<String>,
}

#[derive(Resource)]
pub struct GameAssets {
    pub sprites: SpriteAssets,
}

#[derive(Resource, Debug, Clone)]
pub struct AudioAssets {
    pub fire: Handle<AudioSource>,
    pub explosion: Handle<AudioSource>,
    pub pickup: Handle<AudioSource>,
    pub base_hit: Handle<AudioSource>,
    pub stage_start: Handle<AudioSource>,
    pub ui_click: Handle<AudioSource>,
}

impl AudioAssets {
    pub fn load(asset_server: &AssetServer) -> Self {
        let load = |event: AudioEvent| asset_server.load(event.sound_path().to_string());
        Self {
            fire: load(AudioEvent::Fire),
            explosion: load(AudioEvent::TankExplosion),
            pickup: load(AudioEvent::Pickup),
            base_hit: load(AudioEvent::BaseDestroyed),
            stage_start: load(AudioEvent::StageStart),
            ui_click: load(AudioEvent::UiClick),
        }
    }

    /// Resolve a logical audio event to its loaded handle.
    ///
    /// The returned handle may belong to an asset that is still loading or that
    /// failed to load. Playback checks the asset load state before spawning an
    /// audio entity, so a missing file is skipped rather than crashing.
    pub fn handle_for(&self, event: AudioEvent) -> &Handle<AudioSource> {
        match event {
            AudioEvent::Fire => &self.fire,
            AudioEvent::TankExplosion | AudioEvent::ImpactExplosion => &self.explosion,
            AudioEvent::Pickup => &self.pickup,
            AudioEvent::BaseDestroyed => &self.base_hit,
            AudioEvent::StageStart => &self.stage_start,
            AudioEvent::UiClick => &self.ui_click,
        }
    }
}

pub fn assets_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("TANKS_ASSETS") {
        return PathBuf::from(dir);
    }
    if let Ok(cwd) = std::env::current_dir() {
        let candidate = cwd.join("assets");
        if candidate.is_dir() {
            return candidate;
        }
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let candidate = dir.join("assets");
        if candidate.is_dir() {
            return candidate;
        }
    }
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets")
        .to_path_buf()
}

pub fn load_content() -> ContentState {
    match load_catalog(&assets_dir()) {
        Ok(catalog) => ContentState {
            catalog: Some(catalog),
            error: None,
        },
        Err(error) => {
            error!("failed to load content: {error}");
            ContentState {
                catalog: None,
                error: Some(error.to_string()),
            }
        }
    }
}

pub fn load_bot_profiles() -> BotProfiles {
    let dir = assets_dir().join("bots");
    let load = |name: &str| -> Option<BotProfile> {
        let path = dir.join(format!("{name}.ron"));
        let bytes = std::fs::read(&path).ok()?;
        tanks_core::parse_bot_profile(&bytes).ok()
    };
    BotProfiles {
        easy: load("easy")
            .unwrap_or_else(|| BotProfile::for_difficulty(tanks_core::Difficulty::Easy)),
        normal: load("normal")
            .unwrap_or_else(|| BotProfile::for_difficulty(tanks_core::Difficulty::Normal)),
        hard: load("hard")
            .unwrap_or_else(|| BotProfile::for_difficulty(tanks_core::Difficulty::Hard)),
    }
}

pub fn content_error_for_display(state: &ContentState) -> Option<&str> {
    state.error.as_deref()
}
