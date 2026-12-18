//! Local keyboard input mapping and the pause hotkey.

use crate::settings::{PlayerAction, PlayerSlot};
use bevy::prelude::*;
use tanks_core::{ActionFrame, Direction, Tank, TankInput};

use crate::resources::{
    AutoplayEnabled, AutoplayGuard, AutoplayGuards, GameSettings, LocalInputState,
};
use crate::states::AppState;
use tanks_core::{
    ArenaGrid, AutoplayContext, AutoplayEnemy, AutoplayPowerUp, AutoplayProjectile, GameMode,
    MatchPhase, MatchState, Owner, PowerUpDrop, Projectile, Team, WorldPos,
    campaign_autoplay_input,
};

pub struct InputPlugin;

impl Plugin for InputPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LocalInputState>()
            .add_systems(
                FixedPreUpdate,
                local_keyboard_input.run_if(in_state(AppState::InMatch)),
            )
            .add_systems(
                FixedPreUpdate,
                autoplay_campaign_input
                    .after(local_keyboard_input)
                    .run_if(in_state(AppState::InMatch)),
            );
    }
}

fn local_keyboard_input(
    keys: Res<ButtonInput<KeyCode>>,
    settings: Res<GameSettings>,
    mut local: ResMut<LocalInputState>,
    mut tanks: Query<(&Tank, &mut TankInput)>,
) {
    for slot in PlayerSlot::ALL {
        let index = slot.index();
        let bindings = settings.0.bindings[index];
        let key_for = |action: PlayerAction| bindings.get(action).to_key_code();
        let frame = ActionFrame {
            up: keys.pressed(key_for(PlayerAction::Up)),
            down: keys.pressed(key_for(PlayerAction::Down)),
            left: keys.pressed(key_for(PlayerAction::Left)),
            right: keys.pressed(key_for(PlayerAction::Right)),
            fire: keys.pressed(key_for(PlayerAction::Fire)),
        };
        for (action, direction) in [
            (PlayerAction::Up, Direction::Up),
            (PlayerAction::Down, Direction::Down),
            (PlayerAction::Left, Direction::Left),
            (PlayerAction::Right, Direction::Right),
        ] {
            if keys.just_pressed(key_for(action)) {
                local.last_direction[index] = Some(direction);
            }
        }
        let input = frame.to_input(local.last_direction[index], 0);
        for (tank, mut tank_input) in &mut tanks {
            if tank.local_slot == Some(index as u8) && tank.alive {
                *tank_input = input;
            }
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn autoplay_campaign_input(
    enabled: Res<AutoplayEnabled>,
    guard_override: Res<AutoplayGuard>,
    guard_list: Res<AutoplayGuards>,
    state: Option<Res<MatchState>>,
    grid: Option<Res<ArenaGrid>>,
    mut set: ParamSet<(
        Query<(&Owner, &WorldPos, &Tank, &mut TankInput)>,
        Query<(&Owner, &WorldPos, &Tank)>,
    )>,
    projectiles: Query<(&Projectile, &WorldPos)>,
    drops: Query<(&WorldPos, &PowerUpDrop)>,
) {
    if !enabled.0 {
        return;
    }
    let (Some(state), Some(grid)) = (state, grid) else {
        return;
    };
    if state.mode != GameMode::Campaign || state.phase != MatchPhase::Playing {
        return;
    }
    let time = state.round_elapsed;
    let enemies: Vec<AutoplayEnemy> = set
        .p1()
        .iter()
        .filter(|(owner, _, tank)| owner.team == Team::ENEMIES && tank.alive)
        .map(|(owner, pos, _)| AutoplayEnemy {
            player_id: owner.player_id,
            position: pos.0,
        })
        .collect();
    let powerups: Vec<AutoplayPowerUp> = drops
        .iter()
        .map(|(pos, drop)| AutoplayPowerUp {
            position: pos.0,
            kind: drop.kind,
        })
        .collect();
    let incoming: Vec<AutoplayProjectile> = projectiles
        .iter()
        .filter(|(projectile, _)| projectile.team == Team::ENEMIES)
        .map(|(projectile, pos)| AutoplayProjectile {
            position: pos.0,
            direction: projectile.direction,
            team: projectile.team,
        })
        .collect();
    let base = grid.base_center();

    for (owner, pos, tank, mut input) in &mut set.p0() {
        if !tank.alive || tank.local_slot.is_none() || owner.team != Team::DEFENDERS {
            continue;
        }
        *input = campaign_autoplay_input(&AutoplayContext {
            grid: &grid,
            self_position: pos.0,
            self_facing: tank.facing,
            enemies: &enemies,
            powerups: &powerups,
            projectiles: &incoming,
            base,
            guard: guard_list
                .0
                .get(state.stage_index)
                .copied()
                .or(guard_override.0),
            time,
            guard_offset: if tank.local_slot == Some(1) {
                bevy::math::IVec2::new(1, 0)
            } else {
                bevy::math::IVec2::ZERO
            },
            cooldown: tank.cooldown,
            self_shield: tank.shield,
            self_spawn_protection: tank.spawn_protection,
        });
    }
}
