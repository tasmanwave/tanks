# Tanks

A 2D top-down tank game inspired by the Dendy-era *TANKS* (*Battle City*), built in Rust with Bevy and Lightyear.

## Features

- Five-stage campaign with destructible terrain, an eagle base, enemy waves, four enemy tank types, six power-ups, lives, scoring, and retry.
- One- or two-player local campaign and local PvP (free-for-all or team battle) with Easy/Normal/Hard bots.
- Host-authoritative online play for up to four humans over direct-IP UDP, with a lobby, ready flow, kick, campaign co-op, and PvP.
- Data-driven RON maps, bot profiles, pixel-art sprites, generated sound effects, persistent settings, and local campaign high scores.
- Placeholder-quality generated assets are checked in and reproducible with `tools/generate_assets.py`.

## Requirements

- Rust stable 1.97.1 or newer
- Linux, Windows, or macOS desktop
- On Linux, the usual Bevy system dependencies (X11/Wayland, ALSA, udev, Vulkan drivers). Debian/Ubuntu: `sudo apt install build-essential pkg-config libasound2-dev libudev-dev`.
- On Windows, a recent MSVC build tools installation and the Rust `stable-x86_64-pc-windows-msvc` toolchain. No additional system libraries are required.
- On macOS, the Xcode command-line tools (`xcode-select --install`) and the stable Rust toolchain. The game uses the system graphics stack.

## Build and run

```bash
cargo run -p tanks_app
```

The release binary is named `tanks`:

```bash
cargo build -p tanks_app --release
./target/release/tanks
```

Development shortcuts:

```bash
# Start a local campaign immediately
cargo run -p tanks_app -- --campaign --stage 0

# Start a local PvP match
cargo run -p tanks_app -- --pvp --bots 2

# PvP options: --teams, --arena 0-1, --difficulty easy|normal|hard,
# --score-limit 1-50, --time-limit 1-30
cargo run -p tanks_app -- --pvp --teams --bots 3 --arena 1 --difficulty hard

# Host or join a direct-IP session
cargo run -p tanks_app -- --host 7777
cargo run -p tanks_app -- --connect 127.0.0.1:7777

# Host an online PvP session with two bots (add --teams for Team Battle)
cargo run -p tanks_app -- --host 7777 --pvp --bots 2

# QA helpers: bot-driven campaign play and five-second frame-time logs
cargo run -p tanks_app -- --campaign --stage 4 --autoplay --fps-log

# Full normal-rules campaign soak as used by the QA checklist
cargo run -p tanks_app --release -- --campaign --stage 0 --autoplay \
  --difficulty easy --seed 0 --guard-list '3,5;5,2;6,2;6,3;10,2'

# QA helper: auto-ready/auto-start an online smoke test
cargo run -p tanks_app -- --host 7797 --campaign --auto-net --autoplay
cargo run -p tanks_app -- --connect <host-lan-ip>:7797 --auto-net --autoplay
```

Quality checks:

```bash
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
openspec validate tanks-game --type change --strict
```

Cross-target type checks (the macOS check uses the Linux clang driver to compile the blake3 Darwin assembly objects; it is a type-check, not a link):

```bash
cargo check --workspace --target x86_64-pc-windows-gnu
CC_x86_64_apple_darwin=clang cargo check --workspace --target x86_64-apple-darwin --locked
```

The CI matrix runs the full format/clippy/test suite natively on Ubuntu, Windows, and macOS; only the Linux leg builds the release binary.

## Controls

| Action | Player 1 | Player 2 |
| --- | --- | --- |
| Move | `WASD` | Arrow keys |
| Fire | `Space` | `Enter` |
| Pause (local only) | `Escape` | — |
| Debug overlay (debug builds) | `F3` | — |
| Skip campaign stage (debug builds) | `F2` | — |

Menus use Up/Down and Enter, with mouse buttons available on the main menu and lobby. Settings allow per-player rebinding and reject duplicate bindings for the same player. The online host can kick the newest client with `K` in the lobby or `F8` during a match.

## Workspace

- `crates/tanks_core` — arena content, fixed-tick simulation, combat rules, campaign/PvP state, and bots.
- `crates/tanks_net` — Lightyear protocol, direct-IP host-client sessions, lobby, and authoritative snapshots.
- `crates/tanks_app` — the Bevy application: menus, input, rendering, HUD, audio, settings, and persistence.

The binary can play offline, host a game, or join a game; the host is always a player and there is no dedicated-server mode.

## Documentation

- [Player guide](docs/player-guide.md)
- [Controls](docs/controls.md)
- [Content authoring](docs/content-authoring.md)
- [Networking and hosting](docs/networking.md)
- [QA checklist](docs/qa-checklist.md)
- [Change proposal](openspec/changes/tanks-game/proposal.md)
- [Capability specs](openspec/changes/tanks-game/specs/)
- [Technical design](openspec/changes/tanks-game/design.md)
- [Implementation tasks](openspec/changes/tanks-game/tasks.md)

## Troubleshooting

- **Connection timed out** — confirm the host is in the lobby, the address/port match, and the host firewall allows inbound UDP on that port. Internet play requires forwarding the UDP port to the host machine.
- **"Map content differs from the host"** — both sides must run the same build and the same `assets/` directory.
- **No sound** — check the in-game master/effects volumes and the OS output device. Missing audio files are skipped without crashing.
- **Linux build fails on ALSA/udev** — errors like `failed to run custom build command for alsa-sys` or `libudev-sys` mean the development packages are missing. Install them as listed under Requirements: `sudo apt install build-essential pkg-config libasound2-dev libudev-dev`. The runtime `libasound2` package is not enough, and `alsa-tools` is not required.
- **Low FPS / software rendering** — check the startup log's `AdapterInfo`. If it reports `llvmpipe` or `DeviceType::Cpu`, install the Vulkan driver for your GPU and optionally select it with `WGPU_ADAPTER_NAME="<adapter name>"`. `--fps-log` prints five-second frame-time percentiles.
- **Settings look wrong after an interrupted run** — delete or inspect `settings.ron` in the config directory; corrupt files are moved to `settings.ron.bak` and defaults are restored with an on-screen warning.

## Known limitations

- Online play is direct IP only; internet play requires manual UDP port forwarding. There is no matchmaking, NAT traversal, relay, account system, or reconnect.
- Online traffic is unencrypted and the host is trusted.
- Only desktop native builds are supported.
- Some integration checks in `docs/qa-checklist.md` remain in progress.
