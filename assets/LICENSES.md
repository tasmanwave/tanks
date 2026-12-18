# Asset licenses

All sprites in `assets/sprites/`, the bitmap font in `assets/fonts/`, and all
sounds in `assets/audio/` were generated specifically for this project by
[`tools/generate_assets.py`](../tools/generate_assets.py). They contain no
third-party source material.

The generated pixel-art sprites, bitmap font, and procedural sound effects are
dedicated to the public domain under **CC0 1.0 Universal (CC0-1.0)**:
<https://creativecommons.org/publicdomain/zero/1.0/>.

To the extent possible under law, all copyright and related rights in these
generated assets are waived. They may be copied, modified, distributed, and
used commercially without attribution.

## Generated files

- 48 PNG sprites in `assets/sprites/` (terrain, eagle base, eight static tank
  sprites, eight three-frame animated tank hull strips, eight tank turret
  overlays, projectile, eight power-ups, a three-frame explosion strip, a
  three-frame pickup flash, and six team icons).
- 1 PNG pixel-font atlas in `assets/fonts/` (`pixel_font.png`) with
  `pixel_font.ron` metadata describing its glyph order and cell size.
- 6 WAV sound effects in `assets/audio/` (`fire`, `explosion`, `pickup`,
  `base_hit`, `stage_start`, and `ui_click`).

No third-party fonts, sprites, music, or sound effects are bundled here.
See [`docs/asset-generation.md`](../docs/asset-generation.md) for regeneration
instructions and intended usage.
