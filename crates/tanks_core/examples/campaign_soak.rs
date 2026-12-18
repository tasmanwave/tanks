//! Headless campaign soak/tuning harness.
//!
//! Runs the real fixed-tick simulation with the autoplay controller driving a
//! campaign defender. Use it to check that every shipped stage is completable
//! and to compare tuning values without a window:
//!
//! ```bash
//! cargo run -p tanks_core --example campaign_soak -- --seeds 3
//! cargo run -p tanks_core --example campaign_soak -- --stage 4 --seeds 5
//! ```

use std::path::Path;

use bevy::prelude::*;
use tanks_core::{
    ArenaGrid, AutoplayContext, AutoplayEnemy, AutoplayPowerUp, AutoplayProjectile, ContentCatalog,
    Difficulty, MatchConfig, MatchOutcome, MatchPhase, MatchState, Owner, PlayerRegistry,
    PlayerSlot, PowerUpDrop, Projectile, SimPlugin, Tank, TankInput, Team, WorldPos,
    begin_match_with_slots, campaign_autoplay_input, load_catalog,
};

#[derive(Debug, Clone, Copy)]
struct RunResult {
    cleared: bool,
    ticks: u32,
    score: u64,
    lives: u8,
    kills: u32,
    shots: usize,
    stage_index: usize,
    reason: &'static str,
}

fn main() {
    let mut stage_filter: Option<usize> = None;
    let mut seeds = 3u64;
    let mut max_ticks = 60 * 60 * 12;
    let mut players = 1u8;
    let mut difficulty = Difficulty::Normal;
    let mut guard: Option<IVec2> = None;
    let mut lives_override: Option<u8> = None;
    let mut hunt = false;
    let mut spread = 0i32;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--stage" => stage_filter = args.next().and_then(|value| value.parse().ok()),
            "--seeds" => {
                seeds = args
                    .next()
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(seeds)
            }
            "--ticks" => {
                max_ticks = args
                    .next()
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(max_ticks)
            }
            "--players" => {
                players = args
                    .next()
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(players)
                    .clamp(1, 4)
            }
            "--hunt" => hunt = true,
            "--spread" => {
                spread = args
                    .next()
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(spread)
                    .clamp(0, 3)
            }
            "--lives" => {
                lives_override = args.next().and_then(|value| value.parse().ok());
            }
            "--guard" => {
                guard = args.next().and_then(|value| {
                    let (x, y) = value.split_once(',')?;
                    Some(IVec2::new(x.parse().ok()?, y.parse().ok()?))
                });
            }
            "--difficulty" => {
                difficulty = match args.next().as_deref() {
                    Some("easy") => Difficulty::Easy,
                    Some("hard") => Difficulty::Hard,
                    _ => Difficulty::Normal,
                };
            }
            "--help" | "-h" => {
                println!(
                    "usage: campaign_soak [--stage 0-4] [--seeds N] [--ticks N] [--players 1-4] [--difficulty easy|normal|hard] [--guard X,Y] [--lives N] [--hunt]"
                );
                return;
            }
            other => {
                eprintln!("unknown argument: {other}");
                std::process::exit(2);
            }
        }
    }

    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let catalog = load_catalog(&assets).expect("shipped assets must load");

    println!("stage,seed,players,cleared,ticks,seconds,score,lives,kills,shots,reason");
    let mut total = 0;
    let mut cleared = 0;
    for stage in
        (0..catalog.stages.len()).filter(|stage| stage_filter.is_none_or(|filter| filter == *stage))
    {
        for seed in 0..seeds {
            let result = run_stage(
                &catalog,
                stage,
                seed + stage as u64 * 100,
                players,
                difficulty,
                guard,
                lives_override,
                hunt,
                spread,
                max_ticks,
            );
            total += 1;
            if result.cleared {
                cleared += 1;
            }
            println!(
                "stage-{:02},{},{},{},{},{:.1},{},{},{},{},{}",
                stage + 1,
                seed,
                players,
                if result.cleared { "yes" } else { "no" },
                result.ticks,
                result.ticks as f32 / 60.0,
                result.score,
                result.lives,
                result.kills,
                result.shots,
                result.reason,
            );
            if result.cleared && result.stage_index != stage {
                eprintln!(
                    "warning: stage {} advanced to {} unexpectedly",
                    stage, result.stage_index
                );
            }
        }
    }
    println!();
    println!("{cleared}/{total} runs cleared");
    if cleared != total {
        std::process::exit(1);
    }
}

#[allow(clippy::too_many_arguments)]
fn run_stage(
    catalog: &ContentCatalog,
    stage: usize,
    seed: u64,
    players: u8,
    difficulty: Difficulty,
    guard: Option<IVec2>,
    lives_override: Option<u8>,
    hunt: bool,
    spread: i32,
    max_ticks: u32,
) -> RunResult {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.insert_resource(catalog.clone());
    app.add_plugins(SimPlugin);

    let config = MatchConfig {
        mode: tanks_core::GameMode::Campaign,
        stage_index: stage,
        local_players: players.min(2),
        difficulty,
        ..Default::default()
    };
    let slots: Vec<PlayerSlot> = (0..players)
        .map(|index| PlayerSlot {
            id: u32::from(index) + 1,
            name: format!("P{}", index + 1),
            team: Team::DEFENDERS,
            is_bot: false,
            local_slot: Some(index),
        })
        .collect();
    begin_match_with_slots(app.world_mut(), config, slots, seed, 0)
        .expect("campaign match must start");
    if let Some(lives) = lives_override {
        for player in &mut app.world_mut().resource_mut::<PlayerRegistry>().players {
            if !player.is_campaign_enemy {
                player.lives = lives;
            }
        }
        let mut tanks = app.world_mut().query::<(&mut Tank, &Owner)>();
        for (mut tank, owner) in tanks.iter_mut(app.world_mut()) {
            if owner.team == Team::DEFENDERS {
                tank.lives = lives;
            }
        }
    }

    let mut ticks = 0;
    loop {
        apply_autoplay(&mut app, guard, hunt, spread);
        app.world_mut().run_schedule(FixedUpdate);
        ticks += 1;

        let state = app.world().resource::<MatchState>();
        if state.phase == MatchPhase::StageTransition {
            return snapshot(&app, true, ticks, "stage-cleared");
        }
        if state.phase == MatchPhase::Results {
            let cleared = state.outcome == Some(MatchOutcome::Victory);
            return snapshot(
                &app,
                cleared,
                ticks,
                if cleared { "victory" } else { "defeat" },
            );
        }
        if ticks >= max_ticks {
            return snapshot(&app, false, ticks, "timeout");
        }
    }
}

fn snapshot(app: &App, cleared: bool, ticks: u32, reason: &'static str) -> RunResult {
    let state = app.world().resource::<MatchState>();
    let registry = app.world().resource::<PlayerRegistry>();
    let lives = registry
        .players
        .iter()
        .filter(|player| !player.is_bot && !player.is_campaign_enemy)
        .map(|player| player.lives)
        .max()
        .unwrap_or(0);
    let kills = registry
        .players
        .iter()
        .filter(|player| !player.is_bot && !player.is_campaign_enemy)
        .map(|player| player.kills)
        .sum();
    RunResult {
        cleared,
        ticks,
        score: state.score,
        lives,
        kills,
        shots: app
            .world()
            .resource::<Messages<tanks_core::ShotFired>>()
            .len(),
        stage_index: state.stage_index,
        reason,
    }
}

fn apply_autoplay(app: &mut App, guard: Option<IVec2>, hunt: bool, spread: i32) {
    let Some(state) = app.world().get_resource::<MatchState>() else {
        return;
    };
    if state.phase != MatchPhase::Playing {
        return;
    }
    let time = state.round_elapsed;
    let grid = app.world().resource::<ArenaGrid>().clone();
    let mut enemy_query = app.world_mut().query::<(&Owner, &WorldPos, &Tank)>();
    let enemies: Vec<AutoplayEnemy> = enemy_query
        .iter(app.world())
        .filter(|(owner, _, tank)| owner.team == Team::ENEMIES && tank.alive)
        .map(|(owner, pos, _)| AutoplayEnemy {
            player_id: owner.player_id,
            position: pos.0,
        })
        .collect();
    let mut drop_query = app
        .world_mut()
        .query_filtered::<(&WorldPos, &PowerUpDrop), ()>();
    let powerups: Vec<AutoplayPowerUp> = drop_query
        .iter(app.world())
        .map(|(pos, drop)| AutoplayPowerUp {
            position: pos.0,
            kind: drop.kind,
        })
        .collect();
    let mut projectile_query = app.world_mut().query::<(&Projectile, &WorldPos)>();
    let incoming: Vec<AutoplayProjectile> = projectile_query
        .iter(app.world())
        .filter(|(projectile, _)| projectile.team == Team::ENEMIES)
        .map(|(projectile, pos)| AutoplayProjectile {
            position: pos.0,
            direction: projectile.direction,
            team: projectile.team,
        })
        .collect();
    let base = if hunt { None } else { grid.base_center() };

    let mut players = app
        .world_mut()
        .query::<(&Owner, &WorldPos, &Tank, &mut TankInput)>();
    for (owner, pos, tank, mut input) in players.iter_mut(app.world_mut()) {
        if !tank.alive || owner.team != Team::DEFENDERS {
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
            guard,
            time,
            cooldown: tank.cooldown,
            self_shield: tank.shield,
            self_spawn_protection: tank.spawn_protection,
            guard_offset: match tank.local_slot {
                Some(0) => IVec2::new(-spread, 0),
                Some(1) => IVec2::new(spread, 0),
                _ => IVec2::ZERO,
            },
        });
    }
}
