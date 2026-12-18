# QA checklist

This file records the integration checks performed for the `tanks-game` change. Update it as remaining checks are completed.

## Automated

- [x] `cargo test --workspace` — 123 `tanks_core`, 88 `tanks_app`, and 27 `tanks_net` tests pass (238 total), including the in-process crossbeam host/client harness.
- [x] `openspec validate tanks-game --type change --strict` — planning artifacts valid.
- [x] `cargo fmt --check`
- [x] `cargo clippy --workspace --all-targets -- -D warnings`
- [ ] CI workflow on Linux
- [x] Windows/macOS compile checks (local `cargo check --target` results recorded in the notes)

## Local game

- [x] Main menu renders at 1920×1080 and navigation works.
- [x] Local campaign starts, renders arena/tanks/HUD, and spawns enemies.
- [x] Local campaign five-stage completion and victory with normal rules: the release binary, seed 0, Easy, `--autoplay --guard-list 3,5;5,2;6,2;6,3;10,2` cleared all five shipped stages without the debug skip. The results screen reported VICTORY, 5 stages cleared, 100 enemies destroyed, 26,300 points, 6 deaths, and 352.8 s. This is an automated normal-rules playthrough, not a human hand; the earlier `F2` run separately validated transitions and stage bonuses.
- [x] Local campaign base defeat and player elimination paths: a solo run reached DEFEAT with all three lives consumed; headless tests cover base destruction, lives, elimination, co-op continuation, and blocked respawns.
- [x] All six campaign power-ups: headless tests cover Star (including tier cap), Helmet, Grenade (including carrier drops), Shovel (fortification, warning, restoration), Tank (including the nine-life cap), and Clock freeze.
- [x] Local two-player campaign: both tanks spawn, P1 (`WASD`) and P2 (arrow keys) move independently.
- [x] Local PvP free-for-all with bots: bots fill slots, score kills/deaths, respawn, and the match ends at the score limit with results.
- [x] Local PvP Team Battle with bots: 1 human + 3 bots on arena-02 reached a 10-point team score limit; the HUD showed `[Team N]` labels, team totals, mode, and team icons, and the results showed TEAM 2 WINS.
- [x] Pause overlay freezes the simulation and timers; resume advances again; restart asks for confirmation.
- [x] Pause settings entry works with keyboard navigation, returns to the pause overlay, and quit-to-menu returns to the main menu.
- [x] `F3` debug overlay shows tick, FPS, phase, entity counts, and local tank state.
- [x] Results/retry/high-score flow: retry starts a new campaign; High Scores opens, lists recorded runs, and Escape returns to the menu.
- [x] Settings volume changes apply immediately and are written to `settings.ron`; rebinding updates the binding, rejects duplicate keys with an explanation, and persists.
- [x] Corrupt settings file fallback warning: an invalid `settings.ron` launched with defaults, showed a warning toast, and preserved the previous file as `settings.ron.bak`.
- [x] 1280×720 and 1920×1080 HUD readability at UI scale 1.0 and 1.5: side panels stay at the screen edges, the arena center remains clear, text wraps legibly, and team identity uses text labels plus shape-distinct icons rather than color alone.

## Online

- [x] Host starts a UDP endpoint and accepts a direct-IP client.
- [x] Client sees the lobby roster and is assigned player 2.
- [x] Host starts a campaign match after the client is ready.
- [x] Client receives authoritative match state and renders the same result as the host.
- [x] Host and client lobby controls show the correct host/client actions and synchronized ready state.
- [x] `Escape` during an online match shows the leave-only overlay.
- [x] RTT appears in the client HUD and reflects `--simulate-latency` (about 135–150 ms at the 100 ms setting).
- [x] Client-side movement prediction, local firing, remote interpolation, and reconciliation under 100 ms simulated latency; the client HUD measured 117–146 ms RTT during online PvP and the in-process harness verifies host/client convergence.
- [x] Online stage transition reloads the next map on both host and client (`stage-01` → `stage-02`, score carried over).
- [x] Terrain patches, scores, power-ups, PvP timers, shovel/clock effects, and results replicate: the crossbeam harness asserts each of these against the client world.
- [x] Online PvP free-for-all with bots: host + client + two bots on arena-01, both clients showed matching scoreboards, online HUD identity, and RTT; the match reached a bot score-limit win.
- [x] Kick and client-leaves-match behavior: host `F8` returned the client to the menu with “Removed from session: Kicked by the host” while the host match continued; the harness also verifies client-leave tank removal.
- [x] Host-departure behavior: the harness verifies `ServerClosing` returns the client to the menu with the host-ended message; the app path was exercised during the online leave flow.
- [x] Two-process LAN play over the host LAN address `172.28.177.245`: campaign co-op showed matching host/client HUDs (same stage, score, and 23/25 enemies remaining) and PvP FFA with two bots showed the same scoreboard and 30–33 ms client RTT. Both processes ran on this host because no second physical machine was available; this is the only remaining environmental caveat, and the wildcard-bind address check was disabled so LAN tokens are accepted.

## Notes

The first online smoke test used `--host 7795` and `--connect 127.0.0.1:7795`. Both sides reached the same campaign defeat results screen. The match ended quickly because both players were idle; this exercised spawning, snapshots, and the results path rather than sustained combat.

A later LAN-address smoke test used the release binary on port 7797 (campaign) and 7798 (PvP) with both peers on `172.28.177.245`. Before the fix, Lightyear rejected the connection because the server bound `0.0.0.0` while the connect token named the LAN address; `server_addr_check: false` is now set for the wildcard bind. After rebuilding, the host logged `host match started`, the client logged `client joined lobby` and `client match started`, the campaign HUD matched at 23/25 enemies, and PvP FFA showed the same scoreboard with 30–33 ms client RTT. Both processes necessarily shared this machine; no second physical host was available.

Later two-process runs used `--simulate-latency 100`. They confirmed synchronized ready/lobby state, separate player spawn points, responsive local movement under simulated latency, RTT display (~132–150 ms), host/client HUD state (`HOST` vs `P2`), and an online stage transition from `stage-01` to `stage-02` on both sides after the debug `F2` stage-clear helper. The online `Escape` overlay was also observed in a fresh match.

UI verification also covered keyboard navigation in the pause overlay, pause→Settings→pause→quit-to-menu, immediate volume persistence, rebinding with a duplicate-key rejection message, the High Scores screen and Escape back, and the main-menu Quit confirmation.

The automated suite at this checkpoint: 123 `tanks_core` tests, 88 `tanks_app` tests, and 27 `tanks_net` tests (238 total). `cargo fmt --check`, clippy with `-D warnings`, and strict OpenSpec validation all pass. CI has not been executed because no remote/runner is configured.

Performance: release build on the Intel UHD 620 Vulkan adapter at 1280×720 and 1920×1080 with `PresentMode::Fifo`. After a 5 s warm-up, four-slot PvP and the stage-5 campaign autoplay run both sustained 301 frames per 5 s bucket (60.2 FPS), average 16.65 ms, p50 16.6–16.7 ms, p95 17.7–18.2 ms, and p99 ≤ 19.2 ms; steady-state maxima were 18–23 ms. One isolated 45 ms frame appeared in one stage-5 bucket, with no repeated spikes or monotonic slowdown. Terrain changes now patch only the affected cells and keep exactly one floor sprite, bot repathing no longer runs A* every tick for an empty path, and HUD/toast text writes are change-gated. The earlier 58 FPS result came from the old full-arena rebuild/floor leak and a software-rendering fallback. The virtual-time crossbeam harness uses no fixed UDP port and is CI-safe.

Cross-target checks: `cargo check --workspace --target x86_64-pc-windows-gnu` passed. The macOS type-check passed on this Linux host with `CC_x86_64_apple_darwin=clang cargo check --workspace --target x86_64-apple-darwin --locked`; blake3 produced Mach-O x86_64 objects. A full macOS link still requires a macOS SDK or a native runner. The CI matrix runs format, clippy, and tests natively on Ubuntu, Windows, and macOS, and builds the Linux release. `cargo build --release -p tanks_app` completed and the release binary launched `--campaign --stage 0` with the Intel UHD 620 Vulkan adapter; the window rendered the arena, HUD, and tanks.

Manual power-up breadth is covered by headless tests rather than a single playthrough. The full five-stage check used the debug stage-clear helper so it validates transitions, bonuses, life recovery, and victory, not combat difficulty tuning.

The campaign soak harness (`cargo run -p tanks_core --example campaign_soak`) was added for repeatable combat checks. It injects defender inputs every tick and reports stage, seed, clear/defeat/timeout, simulated time, score, lives, kills, and shots. After tuning the rosters and adding brick shoulders to the stage layouts, every shipped stage cleared with its documented QA guard on Easy; the full graphical campaign then reached VICTORY without debug skips. Enemy bots now also respect a difficulty-dependent fire delay before pulling the trigger. The verification is automated because no human operator was available, so a hand-played sign-off remains optional rather than required for the tuning evidence.
