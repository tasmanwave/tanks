# Design

## Context

See `proposal.md` for motivation and `specs/tank-health-display/spec.md` for the behavioral contract.

Current constraints discovered in the codebase:

- `Tank` (`crates/tanks_core/src/components.rs`) already carries `hp`, `max_hp`, and `alive`. `TankKind::max_hp` is 1 for Player, Basic, Fast, and Power, and 4 for Armor.
- Host snapshots (`crates/tanks_net/src/protocol.rs`, `session.rs`) serialize the full `Tank`, so clients already receive authoritative `hp` and `max_hp`; no protocol change is needed.
- Tank rendering lives in `crates/tanks_app/src/render.rs`. `attach_tank_visuals` adds a hull/turret, and `sync_tank_visuals` updates transform, visibility, and damage/shield tints. Player labels and team icons are child entities carrying `TankDecoration`, which `sync_tank_decorations` keeps upright and fixed in world-space size while the parent tank rotates.
- The arena floor is dark (`#272D34`); forest tiles draw at world z `3.0`, tanks at `2.0`, projectiles at `4.0`, and effects at `5.0`. Existing tank decorations sit above the tank at world z `2.6`.

## Goals / Non-Goals

**Goals:**

- Readable, proportional health bar above every living tank in local and online play.
- Five-band color ramp consistent with the existing Okabe-Ito-based palette and dark arena.
- Pure, testable health-fraction and band-selection logic with unambiguous threshold handling.
- Child-entity lifecycle so bars rotate independently, hide with dead tanks, and despawn with tanks.

**Non-Goals:**

- Changing tank HP values, damage, balance, HUD text, or network messages.
- Adding numeric health text, floating damage numbers, or new image assets.
- Changing team labels/icons or using health color as team identity.

## Decisions

### 1. Presentation-only changes in `tanks_app::render`

Keep the feature in `crates/tanks_app/src/render.rs` alongside `Palette`, tank visuals, `TankDecoration`, and existing render tests. Health bars read `Tank` directly, so offline, host, and client paths share one implementation without touching `tanks_core` or `tanks_net`.

**Why:** `hp`/`max_hp` are already authoritative and replicated. Adding a separate replicated health component or protocol field would duplicate state and risk desync. A new standalone module was considered, but the existing renderer already owns tank child decorations and theme colors; keeping the code co-located matches project structure.

### 2. Palette and pure health-band helpers

Add health colors to `Palette` in `render.rs`:

| Health | Band enum | Color |
| --- | --- | --- |
| 80–100% | `Healthy` | bluish green `#009E73` |
| 60–<80% | `Wounded` | yellow `#F0E442` |
| 40–<60% | `Damaged` | orange `#E69F00` |
| 20–<40% | `Critical` | vermillion `#D55E00` |
| 0–<20% | `NearDestruction` | dark red `#A11D21` |

Also add dark backing-track and outline colors (`#151B22` and `#0D1117`, reusing the existing shadow tone). The first four colors extend the theme's Okabe-Ito palette; the dark-red endpoint is tuned for contrast against the dark floor. Color is paired with fill width and a high-contrast outline so red/green color-vision differences do not remove the health signal.

Provide pure helpers:

- `health_fraction(hp: i32, max_hp: i32) -> f32`: return `0.0` when `max_hp <= 0`, otherwise `(hp as f32 / max_hp as f32).clamp(0.0, 1.0)`.
- `HealthBand` plus `health_band(fraction: f32) -> HealthBand`: thresholds use `>= 0.8`, `>= 0.6`, `>= 0.4`, `>= 0.2` so exact thresholds belong to the higher band; non-finite inputs fall back to the lowest band.
- `Palette::health_color(&self, band: HealthBand) -> Color`: maps the enum to palette entries.

**Why:** Pure functions make all boundary and clamping rules unit-testable without rendering. Embedding the colors in `Theme`/`Palette` keeps them consistent with the existing visual theme and easy to tune later.

### 3. Sprite-based bar attached as a tank child

Build each bar from three world-space sprites under one child root:

- Root: child of the tank with `TankDecoration`, anchored at `y = 30.0` world pixels above the tank center (`offset = world_offset / RENDER_SCALE`) and at local z `2.5` so its world z (`4.5`) stays above forest/tanks/projectiles and below effects.
- Backing/outline: a `30 x 5` world-pixel dark outline/track sprite.
- Fill: a `28 x 3` maximum-size sprite at local z `0.05` inside the root, left-aligned by setting its width to `28.0 * fraction` and its local x to `(width - 28.0) * 0.5`; hide the fill sprite when fraction is zero.

Reuse `TankDecoration`/`sync_tank_decorations` so the root cancels the tank's rotation and keeps constant world-space size. Shift existing player-only decorations upward to make room: player label from world `y = 30.0` to `42.0`, team icon from `44.0` to `54.0`. Only the bar root uses the higher z layer; existing labels/icons keep their current layer.

Attach one bar per tank entity with a component such as `TankHealthBar { fill: Entity }` plus a `TankHealthBarFill` marker on the fill sprite. Attachment must be idempotent (skip tanks that already have the bar) and happen for all tanks, not only players.

**Why:** Child sprites automatically follow tank position, inherit tank visibility when `alive == false`, and despawn with the tank. Using `TankDecoration` avoids writing new rotation/projection logic. Bevy UI nodes were rejected because they live in screen space, and a bitmap asset was rejected because no new generated assets are needed for simple rectangular bars.

### 4. Update system and integration order

Add `attach_tank_health_bars` and `sync_tank_health_bars` to the existing update chain in `render.rs`:

1. Attach bars to new tank entities (independent of hull asset availability).
2. Let `sync_tank_visuals` update tank visibility/transform.
3. Let `sync_tank_decorations` keep the bar root upright.
4. `sync_tank_health_bars` reads each parent `Tank`, computes fraction/band, updates fill `Sprite.custom_size.x`, `Transform.translation.x`, `Sprite.color`, and visibility.

During respawn or death the tank entity persists or is removed by existing match cleanup; the bar follows the same lifecycle. On each frame the fill is recomputed from current `Tank` state (a handful of sprites, no allocations), so replicated HP changes on clients update on the next render frame with no stale cache to invalidate.

**Why:** Separate attach/update systems mirror the existing renderer pattern, keep queries disjoint, and ensure bars exist even if sprite assets fail to load. Computing from `Tank` every frame avoids synchronization bugs with network snapshots or respawn resets.

### 5. Testing strategy

- Unit-test `health_fraction` clamping, zero/negative `max_hp`, and over-heal/negative HP.
- Unit-test all five `health_band` ranges and exact 80/60/40/20 boundaries plus the 4/4, 3/4, 2/4, 1/4 Armor progression.
- Unit-test palette color bytes and uniqueness across bands.
- Unit-test fill geometry (width and left-anchored center offset) at 0, partial, and full health.
- Add a headless Bevy `World`/`RunSystemOnce` test that syncs a bar after damage and confirms fill width, offset, and color update, and that an alive flag change hides/follows the tank lifecycle.
- Verify online consistency without protocol changes: extend the existing in-process network test in `tanks_net` (or add a focused assertion) to modify a replicated tank's `hp`/`max_hp` on the host and confirm the client receives the same values used by the render helpers.

## Risks / Trade-offs

- **Bars clutter conditions with many tanks:** Limit the bar to `30 x 5` world pixels, keep it thin and anchored above the hull, and keep player labels/icons above it. If playtests show clutter, visual dimensions can be tuned in one set of constants without changing behavior.
- **Dark red has lower contrast on the dark arena floor:** Use a dark outline/backing track plus fill-width shortening and specify `#A11D21` rather than near-black red. Verification screenshots/manual playtests over forest, ice, and dark floor should confirm readability.
- **Current health values only exercise four bands:** One-hit tanks show only the healthy band, and Armor cycles green/yellow/orange/vermillion; the dark-red band is unreachable with current stats. The general threshold helper still implements all five bands for future content or tuning and is unit-tested at the 20% boundary.
- **Bar z layer above forest could look detached from concealed tanks:** Forest currently hides tank sprites at z `3.0`; placing bars at world z `4.5` keeps health readable when a tank is under forest. If forest concealment is intended to hide health too, lower the bar layer to match existing decorations in a follow-up visual polish decision.

## Migration Plan

No data or protocol migration. The change is additive presentation code and can be rolled back by removing the health-bar palette entries, helpers, components/systems, label/icon offset changes, and tests. No save or content file formats change.
