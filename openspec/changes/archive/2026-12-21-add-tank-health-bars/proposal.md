# Proposal

## Why

Tanks currently signal damage only with a brief hull tint and a debug-only HUD readout, so players cannot reliably read remaining health at a glance during combat. A compact color-coded bar above every tank makes durability—especially for four-hit Armor enemies—immediately legible without opening the HUD or debug overlay.

## What Changes

- Render a thin horizontal health bar above every living tank (local players, remote players, bots, and campaign enemies), remaining upright and fixed in world space as the tank rotates.
- Size the bar fill proportionally to `hp / max_hp` (clamped to 0–100%) over a dark backing track and outline so it stays visible against every arena tile.
- Map health percentage to five warning bands using an Okabe-Ito-aligned palette that fits the existing theme:
  - 80–100%: bluish green `#009E73`
  - 60–<80%: yellow `#F0E442`
  - 40–<60%: orange `#E69F00`
  - 20–<40%: vermillion/light red `#D55E00`
  - 0–<20%: dark red `#A11D21`
- Keep bar length as the primary quantitative cue alongside color, and reserve team identity to the existing labels/icons so health color is never the only signal.
- Hide bars for dead or respawning tanks and update them from replicated `Tank` state in online play.
- Preserve current combat balance: Basic, Fast, Power, and Player tanks remain one-hit; Armor enemies remain four-hit. The five bands are implemented generally so future health values work without renderer changes.

## Capabilities

### New Capabilities
- `tank-health-display`: Per-tank health bars above living tanks, proportional fill, color-band thresholds and accessibility contrast, lifecycle visibility, and online visual consistency.

### Modified Capabilities
None. The existing `game-shell` HUD behavior is unchanged; this adds an arena-level tank indicator owned by its own capability.

## Impact

- **Code:** `crates/tanks_app/src/render.rs` gains health-bar palette entries, pure health-fraction/band helpers, tank decoration components/systems, and rendering tests. `crates/tanks_app/src/hud.rs` is unchanged.
- **Simulation/networking:** No gameplay rules, `Tank` fields, or protocol changes. `hp` and `max_hp` already live on `Tank` and are replicated in `NetTank`; bars read the existing state on host, client, and offline play.
- **Assets/documentation:** No new image assets are required; bars are Bevy sprites/quads. Player-facing documentation may mention the indicator if the player guide describes combat feedback.
- **Runtime surface:** Extra lightweight child visuals per living tank; no new dependencies.
