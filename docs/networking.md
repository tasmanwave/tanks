# Networking

The game uses a **host-client** topology over direct UDP. The host runs the authoritative simulation and is also a player. There is no matchmaking, account service, NAT traversal, dedicated server, or reconnection.

## Ports and addresses

- Default host port: **7777**.
- Allowed port range: **1024–65535**.
- Clients connect to the host's IPv4 address and port. On a LAN this is usually `192.168.x.x`; over the internet the host must forward the UDP port on their router.
- The host binds UDP `0.0.0.0` so it accepts both LAN and loopback clients. Lightyear's connect-token address whitelist is disabled for this wildcard bind; the netcode private key and protocol checks still apply, and the host remains trusted.
- The host and client must run the same game build and the same map content. A protocol or content-hash mismatch is rejected with a visible message.

## Running two local instances

Development shortcuts bypass the menus:

```bash
# Terminal 1 — host
cargo run -p tanks_app -- --host 7777

# Terminal 2 — client
cargo run -p tanks_app -- --connect 127.0.0.1:7777
```

In a normal build, use **Host Game** or **Join Game** in the main menu instead.

For a PvP development session, add `--pvp` to the host command. `--bots 0-3`, `--arena 0-1`, and `--teams` select bots, the arena, and Team Battle:

```bash
cargo run -p tanks_app -- --host 7777 --pvp --teams --bots 2
cargo run -p tanks_app -- --connect 127.0.0.1:7777
```

For automated LAN/CI smoke tests, add `--auto-net` to both sides; the client readies itself and the host starts as soon as every connected player is ready. `--autoplay` drives the local campaign tanks so the session needs no keyboard input.

```bash
# Terminal 1: host on the LAN
cargo run -p tanks_app -- --host 7797 --campaign --auto-net --autoplay
# Terminal 2: client using the host's LAN address
cargo run -p tanks_app -- --connect 192.168.1.42:7797 --auto-net --autoplay
```

To test latency handling, add `--simulate-latency <ms>` on both sides. The value is the approximate round-trip time: half is applied to incoming packets on each peer.

```bash
cargo run -p tanks_app -- --host 7777 --simulate-latency 100
cargo run -p tanks_app -- --connect 127.0.0.1:7777 --simulate-latency 100
```

The HUD shows the measured RTT. The client predicts local movement and firing immediately: the local tank moves from input without waiting for a round trip, remote tanks are smoothed between snapshots, and cosmetic shots are removed when the host's authoritative `shot_seq` arrives. Snapshots reconcile the local tank if prediction drifts by more than 64 pixels.

Host keys in the lobby:

- `Enter` / `S` — start the match when at least one client is connected and every client is ready.
- `K` — kick the newest connected client.
- `Esc` — leave the session.

Client keys in the lobby:

- `R` — toggle ready.
- `Esc` — leave the session.

## Authority model

- The host owns movement validation, projectile hits, damage, terrain destruction, power-ups, spawns, scoring, and match transitions.
- Clients send their input intentions only. The host snapshots the authoritative match state (including match phase, registry scores, PvP timers, shovel/clock effects, tanks, projectiles, power-ups, and results) at 20 Hz; clients render snapshots and use the server state for HUD and results.
- Every input carries a monotonic sequence number and the client's latest host tick. The host rejects duplicate/out-of-order sequences, stale or future ticks, and more than 75 inputs per second. Movement speed, lane constraints, cooldowns, active-projectile limits, damage, and scoring are enforced by the authoritative simulation; clients have no messages that can set them directly.
- Lobby control messages are reliable and ordered. Input and state snapshots use Lightyear channels. When the host arena revision changes, a reliable ordered patch containing only the changed `(x, y, tile)` entries is sent (shovel changes and base destruction included); map identity/content hashes are checked before play.
- Random outcomes (power-up type, spawn choices) are generated only by the host.
- A host that leaves sends a `ServerClosing` notice so clients return to the menu immediately; if the process dies, the netcode timeout produces the same host-disconnected result.
- The automated `tanks_net` suite includes an in-process crossbeam harness that hosts, connects, readies, starts campaign and PvP matches, replicates terrain/scores/power-ups/effects/results, exercises prediction/cosmetic cleanup, and tests kick/leave/host shutdown without fixed ports. Run it with `cargo test -p tanks_net`; no UDP port is bound.

## Current limitations

- Traffic is **not encrypted** and identities are not authenticated beyond the Lightyear/netcode session. The host is trusted and can cheat. Play with people you trust.
- No NAT punch-through, relay, Steam, matchmaking, or server browser.
- No reconnect or mid-match join. If a client disconnects, their tank is removed and the match continues. If the host leaves, the session ends.
- Client-side prediction covers movement and cosmetic firing; projectile hits, damage, and scoring are never predicted. The host remains the source of truth and clients reconcile from authoritative snapshots.
- Only desktop native builds are supported.

## Troubleshooting

- **Connection timeout / host did not respond** — verify the address and port, ensure the host is in the lobby (not still starting), and check the OS firewall allows inbound UDP on the host port.
- **Session full** — the lobby accepts at most four human players. Bots are fillers: if joining humans leave no free slot, the configured bot count is reduced automatically rather than blocking the start.
- **Protocol mismatch** — both sides must use the same build.
- **Map content differs** — copy the same `assets/` directory to both sides.
- **Host is unreachable over the internet** — forward the UDP port on the host router and connect to the public address; direct-IP play does not provide NAT traversal.
- **Client cannot rejoin after disconnecting** — reconnection into an active match is intentionally unsupported; create a new session.
