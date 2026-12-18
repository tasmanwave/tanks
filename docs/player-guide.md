# Player guide

## Starting a game

The main menu offers:

- **Campaign Co-op** — one or two local players defend the eagle against enemy tanks.
- **Local PvP** — free-for-all or team battle with optional bots.
- **Host Game** — host a direct-IP online session on UDP port 7777 by default.
- **Join Game** — connect to a host address such as `192.168.1.20:7777`.
- **High Scores** — the local campaign top-ten table.
- **Settings** — name, volumes, display, UI scale, and controls.

## Controls

| Action | Player 1 | Player 2 |
| --- | --- | --- |
| Move | `WASD` | Arrow keys |
| Fire | `Space` | `Enter` |
| Pause (local only) | `Escape` | — |
| Debug overlay (debug builds) | `F3` | — |

In a local match, Escape opens the pause menu. Online matches cannot be paused; Escape opens a leave-only overlay. The host and clients can leave a session from the lobby or results screen.

## Campaign

Each player starts with three lives. Destroy enemy tanks, defend the eagle, collect power-ups, and clear all five stages. The base is destroyed by any projectile, including a player's own. Each stage awards a clear bonus and restores one life, up to the three-life cap. Campaign scores are recorded when a campaign ends.

## Online play

The host runs the authoritative game. Clients connect by direct IP; internet play requires forwarding the UDP port on the host router. The lobby supports up to four humans, ready states, and host kick. Late joins and reconnection are not supported. If the host leaves, the session ends.

See [networking.md](networking.md) for ports, troubleshooting, and current limitations.

## Settings and saves

Settings and high scores are stored in the platform configuration directory:

- Linux: `~/.config/tanks/`
- Windows: `%APPDATA%/tanks/`
- macOS: `~/Library/Application Support/tanks/`

The files are `settings.ron` and `highscores.ron`. A corrupt settings file is moved aside as `.bak` and defaults are restored with a warning.
