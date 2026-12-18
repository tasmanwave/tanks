# Asset generation

The placeholder pixel art and sound effects for Tanks are generated from
source rather than checked in as hand-edited binaries. They are owned by this
repository and dedicated to the public domain; see
[`assets/LICENSES.md`](../assets/LICENSES.md).

## Regenerate

The generator uses only the Python 3 standard library (no Pillow, NumPy, or
external tools):

```bash
python3 tools/generate_assets.py
```

This writes 48 PNG files to `assets/sprites/`, a pixel-font atlas and glyph
metadata to `assets/fonts/`, and 6 WAV files to `assets/audio/`. The script has
no randomness or timestamps, so the same script produces the same pixel and
sample data every run.

Validate the checked-in outputs without rewriting them:

```bash
python3 tools/generate_assets.py --check
```

The check verifies that every expected file exists, that each PNG has a valid
signature, chunk CRCs, IHDR, RGBA pixel format, and the expected dimensions,
and that each WAV opens with Python's `wave` module at 22050 Hz, mono, 16-bit
PCM with a duration between 0.1 and 1.5 seconds.

To change an asset, edit the relevant drawing or synthesis function in
`tools/generate_assets.py`, regenerate, inspect the result, and run `--check`.
Do not hand-edit the generated PNG or WAV files.

## Sprite conventions

- PNG, 8-bit RGBA, hard-edged pixels, and nearest-neighbor-friendly.
- Transparent background for entities; opaque floor-like backgrounds for
  terrain and the eagle base.
- One-pixel dark outlines, a small fixed palette per asset, and no
  anti-aliasing.
- Tanks face up. Hull strips are three 32x32 tread frames; turret overlays are
  separate 32x32 sprites rotated to the tank's facing. The renderer picks one
  of four player variants and distinct enemy archetype sprites.
- Team badges are 16x16 shape-distinct icons (diamond, square, triangle,
  cross, skull, shield) so team identity is not conveyed by color alone.
- `assets/fonts/pixel_font.png` is a 128x32 bitmap atlas with glyph metrics in
  `pixel_font.ron`, used for on-tank player/team labels.

## Sprite usage

| File | Size | Intended use |
| --- | --- | --- |
| `assets/sprites/brick.png` | 16x16 | Destructible brick terrain tile. |
| `assets/sprites/steel.png` | 16x16 | Indestructible steel terrain tile. |
| `assets/sprites/water.png` | 16x16 | Water terrain tile (not traversable by tanks). |
| `assets/sprites/forest.png` | 16x16 | Forest tile; tanks pass through and are visually concealed. |
| `assets/sprites/ice.png` | 16x16 | Ice terrain tile with reduced traction. |
| `assets/sprites/empty.png` | 16x16 | Subtle walkable floor tile. |
| `assets/sprites/eagle.png` | 32x32 | Base/eagle objective, drawn over the arena floor. |
| `assets/sprites/tank_p1.png` | 32x32 | Local player 1 tank (green). |
| `assets/sprites/tank_p2.png` | 32x32 | Local player 2 tank (amber). |
| `assets/sprites/tank_enemy_basic.png` | 32x32 | Basic enemy archetype (grey). |
| `assets/sprites/tank_enemy_fast.png` | 32x32 | Fast enemy archetype (light blue). |
| `assets/sprites/tank_enemy_power.png` | 32x32 | Power enemy archetype (purple). |
| `assets/sprites/tank_enemy_armor.png` | 32x32 | Armored enemy archetype (dark red). |
| `assets/sprites/tank_p3.png`, `tank_p4.png` | 32x32 | Additional distinct player variants for four-player PvP. |
| `assets/sprites/tank_*_hull.png` | 96x32 | Three animated tank tread frames per tank variant. |
| `assets/sprites/tank_*_turret.png` | 32x32 | Separate turret overlay rotated to firing direction. |
| `assets/sprites/team_*.png` | 16x16 | Shape-distinct team/archetype badges. |
| `assets/sprites/projectile.png` | 8x8 | Cannon shell / projectile, pointing up. |
| `assets/sprites/explosion.png` | 96x32 | Three 32x32 explosion frames in a horizontal strip, left to right. |
| `assets/sprites/pickup_effect.png` | 96x32 | Three 32x32 pickup-flash frames in a horizontal strip. |
| `assets/sprites/powerup_star.png` | 16x16 | Star power-up (weapon upgrade). |
| `assets/sprites/powerup_helmet.png` | 16x16 | Helmet power-up (temporary shield). |
| `assets/sprites/powerup_grenade.png` | 16x16 | Grenade power-up (damage enemies). |
| `assets/sprites/powerup_shovel.png` | 16x16 | Shovel power-up (fortify the base). |
| `assets/sprites/powerup_tank.png` | 16x16 | Tank power-up (extra life). |
| `assets/sprites/powerup_clock.png` | 16x16 | Clock power-up (freeze enemies). |
| `assets/sprites/powerup_shield.png` | 16x16 | Shield power-up (base or player protection). |
| `assets/sprites/powerup_speed.png` | 16x16 | Speed power-up (movement boost). |

These files are intended for the rendering/presentation layer in
`crates/tanks_app` (arena tiles, tank entities, projectiles, power-up pickups,
base objective, and explosion animation). The simulation crates do not depend
on asset files.

## Audio usage

All effects are generated at 22050 Hz, mono, 16-bit signed little-endian PCM
and are normalized to roughly 80% full scale to leave headroom. They have no
external samples or music.

| File | Duration | Intended event |
| --- | --- | --- |
| `assets/audio/fire.wav` | 0.19 s | Player or enemy fires a shot. |
| `assets/audio/explosion.wav` | 0.90 s | Tank, projectile, or terrain explosion. |
| `assets/audio/pickup.wav` | 0.52 s | Power-up collected. |
| `assets/audio/base_hit.wav` | 0.62 s | Base/eagle takes damage. |
| `assets/audio/stage_start.wav` | 1.40 s | Campaign stage begins. |
| `assets/audio/ui_click.wav` | 0.11 s | Menu button or UI action. |

These map to the audio feedback requirement in the `game-shell` capability
and are intended for the `tanks_app` audio plugin, including the master/effects
volume controls.
