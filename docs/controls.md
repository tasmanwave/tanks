# Controls

## In a local match

| Action | Player 1 | Player 2 |
| --- | --- | --- |
| Move up | `W` | `Arrow Up` |
| Move down | `S` | `Arrow Down` |
| Move left | `A` | `Arrow Left` |
| Move right | `D` | `Arrow Right` |
| Fire | `Space` | `Enter` |

Both players share one screen and one fixed camera. Tanks move on 2×2 tile lanes; a perpendicular turn snaps to the nearest clear lane. Pressing a direction while another is held uses the most recently pressed direction.

## Menus and match

- `Escape` opens the pause/leave overlay during a local match.
- `Escape` returns from setup or settings screens without starting a match.
- `Enter`/mouse activates menu buttons.
- Local matches can be paused; online matches cannot. In an online match, `Escape` opens a leave-only overlay.
- The online host can kick the newest client with `K` in the lobby or `F8` during a match.
- Debug builds only: `F3` toggles the tick/FPS/entity overlay; `F2` clears the current campaign stage to test stage transitions.

## Rebinding

Settings → Controls lets each player rebind Up, Down, Left, Right, and Fire independently. A key already used by another action for the same player is rejected with an explanation. The same key may be used by different players. Reset to Defaults restores the table above.

Player 1 and Player 2 movement and fire bindings are stored in the local settings file and persist across launches. Player 2 is optional; a one-player local match uses Player 1 bindings.
