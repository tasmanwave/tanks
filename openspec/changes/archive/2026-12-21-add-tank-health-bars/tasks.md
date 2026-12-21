# Tasks

## 1. Health band logic and palette

- [x] 1.1 Add `HealthBand`, `health_fraction`, and `health_band` helpers in `crates/tanks_app/src/render.rs`, using `>=` thresholds at 80/60/40/20, clamping HP ratios to 0–100%, and handling `max_hp <= 0` and non-finite inputs; verify with unit tests for all five bands, exact thresholds, clamping, and the 4/4, 3/4, 2/4, 1/4 Armor progression.
- [x] 1.2 Add the health band, backing-track, and outline colors to `Palette::default` (`#009E73`, `#F0E442`, `#E69F00`, `#D55E00`, `#A11D21`, `#151B22`, `#0D1117`) and `Palette::health_color`; verify with unit tests asserting each band's exact sRGB bytes and that all five band colors are distinct.
- [x] 1.3 Add pure fill-geometry helpers for a `28 x 3` max fill inside the `30 x 5` bar (`health_bar_fill_width`, left-anchored `health_bar_fill_offset_x`) handling zero/partial/full fractions; verify with unit tests that 50% is half width and centered in the left half, and 0%/100% stay within bounds.

## 2. Tank health bar rendering and documentation

- [x] 2.1 Add health-bar layout constants and components (`TankHealthBar`, `TankHealthBarFill`) plus an idempotent `attach_tank_health_bars` system that adds a `TankDecoration` root at world y `30` with dark outline/track and left-aligned fill to every tank; move player label and team icon offsets to world y `42` and `54`; verify with a headless Bevy system test that player and enemy tanks receive exactly one bar, repeated runs do not duplicate bars, and player decorations sit above the bar.
- [x] 2.2 Add `sync_tank_health_bars` and chain it after tank decoration sync so every living tank's fill width, x-offset, color, and visibility follow `Tank.hp`/`max_hp`; verify with a headless Bevy test that damage changes width/offset/color, same-band damage only shortens the fill, healing restores the higher band, and dead/respawned tanks hide/show the bar.
- [x] 2.3 Document the health bar in `docs/player-guide.md` with the five percentage bands and colors, including that bar length also shows remaining health and current one-hit tanks stay green until destroyed; verify the documented thresholds and hex colors match `Palette` and `health_band`.

## 3. Online consistency and integration checks

- [x] 3.1 Confirm health bars require no protocol changes by checking `NetTank`/`receive_snapshot` update client `Tank.hp`/`max_hp`; extend the existing in-process network test in `crates/tanks_net/src/session.rs` (or add a focused harness test next to it) to change a replicated tank's HP on the host and assert the client receives the same `hp`/`max_hp`; verify with `cargo test -p tanks_net crossbeam_harness_joins_readies_starts_and_replicates` (and the new test if separate).
- [x] 3.2 Run the workspace quality gates and verify everything passes: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, and `openspec validate add-tank-health-bars --type change --strict`.
- [x] 3.3 Run a local campaign and a PvP match with bots (for example `cargo run -p tanks_app -- --campaign --stage 0` and `cargo run -p tanks_app -- --pvp --bots 2`) and visually verify bars stay horizontal above every living tank, remain readable over every terrain type, update on Armor hits, and disappear on destruction.

## Workflow follow-up

- Archive `add-tank-health-bars` after implementation and review are complete.
