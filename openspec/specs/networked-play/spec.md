# networked-play Specification

## Purpose

Defines host-client online play over direct IP: hosting and joining, lobby readiness, authoritative simulation and replication, prediction, disconnect and kick handling, and connection validation.

## Requirements

### Requirement: Direct-IP hosting and joining

A player SHALL be able to host an online session on a UDP port that defaults to 7777 and is configurable from 1024 to 65535. The host SHALL remain a participating player. Other players SHALL join by entering the host's address and port. The game MUST use direct address entry without matchmaking, account services, or NAT traversal.

#### Scenario: Hosting a session

- **WHEN** a player starts hosting with the default port
- **THEN** the lobby opens on UDP port 7777 and displays the address players can use to join

#### Scenario: Joining by address

- **WHEN** a client enters a reachable host address and matching port
- **THEN** the client connects and appears in the host's lobby

#### Scenario: Unreachable host

- **WHEN** a client enters an address that cannot be reached before the connection timeout
- **THEN** the client returns to the join screen with a clear connection error

#### Scenario: Invalid port

- **WHEN** a host enters a port outside 1024 to 65535
- **THEN** hosting is rejected with the allowed range

### Requirement: Pre-match lobby

The lobby SHALL support up to four human players and SHALL show each player's display name, ready state, and assigned team. Each client SHALL have a display name of one to sixteen printable characters, with invalid names replaced by a default. The host SHALL configure the match and SHALL be able to start only when every connected client is ready. New clients MUST NOT join after the countdown has started.

#### Scenario: Player joins

- **WHEN** a client completes the connection handshake
- **THEN** the host and all clients see the new player in the lobby

#### Scenario: Start requires readiness

- **WHEN** the host attempts to start while a connected client is not ready
- **THEN** the match does not start and the host is told who is not ready

#### Scenario: All players ready

- **WHEN** every connected client is ready and the host starts
- **THEN** the countdown begins and the configured match loads

#### Scenario: Late join rejected

- **WHEN** a client attempts to join after the countdown has started
- **THEN** the connection is rejected and the client is told the match is in progress

#### Scenario: Invalid display name

- **WHEN** a player supplies an empty or overly long display name
- **THEN** the game uses a valid default name for that player

### Requirement: Connection compatibility and capacity

A client SHALL complete a protocol-version handshake before entering the lobby. The host SHALL reject incompatible protocol versions, extra players beyond four human slots, and handshakes that do not finish within five seconds. Every rejection SHALL show the client a reason.

#### Scenario: Protocol mismatch

- **WHEN** a client with a different protocol version connects
- **THEN** the host rejects the connection and the client is told the versions are incompatible

#### Scenario: Session full

- **WHEN** four human players are connected and a fifth connects
- **THEN** the host rejects the fifth connection with a session-full message

#### Scenario: Handshake timeout

- **WHEN** a connection does not complete the handshake within five seconds
- **THEN** the host closes it

### Requirement: Host authority

The host SHALL own the authoritative simulation, including tank positions, health, lives, weapon tiers, projectile hits, terrain destruction, power-up effects, scores, spawns, and match transitions. Clients SHALL send only their input intentions. The host SHALL validate movement speed, fire cadence, projectile limits, and spawn state, and MUST ignore invalid or excessive input. Random outcomes SHALL be generated only by the host.

#### Scenario: Forged damage ignored

- **WHEN** a modified client attempts to report damage or a score change directly
- **THEN** the host ignores the reported change and keeps its authoritative value

#### Scenario: Excessive fire input

- **WHEN** a client sends fire input faster than the weapon cooldown allows
- **THEN** the host fires only at the allowed cadence

#### Scenario: Impossible movement

- **WHEN** client input would move a tank faster than its allowed speed or through blocking terrain
- **THEN** the host rejects the impossible movement and keeps the tank at a valid position

#### Scenario: Host-only randomness

- **WHEN** a random power-up or spawn choice is required in an online match
- **THEN** the host makes the choice and replicates the result to clients

### Requirement: State replication

The host SHALL replicate the lobby roster, match configuration, match phase, tanks, projectiles, destroyed terrain, power-ups, scores, and timers to every client. A client that completes the pre-match handshake SHALL receive the current lobby state, and during play all clients SHALL converge to the host's authoritative state.

#### Scenario: Terrain destruction synced

- **WHEN** a brick is destroyed on the host
- **THEN** every client removes the same brick tile

#### Scenario: Score synced

- **WHEN** the host awards a kill or campaign score
- **THEN** every client displays the updated score

#### Scenario: Match phase synced

- **WHEN** the host starts the countdown or ends the match
- **THEN** every client enters the same phase

#### Scenario: Power-up synced

- **WHEN** the host spawns or removes a power-up
- **THEN** every client shows or hides that power-up

### Requirement: Prediction and interpolation

Each client SHALL predict its own tank's response to local input so movement and firing begin on the next rendered frame. Remote tanks SHALL be interpolated between host updates. When prediction diverges from the host, the client SHALL reconcile to the authoritative state without leaving the arena or overlapping blocking terrain.

#### Scenario: Immediate local response

- **WHEN** a client presses a movement or fire input
- **THEN** its own tank responds on the next rendered frame without waiting for a host round trip

#### Scenario: Smooth remote movement

- **WHEN** a remote tank moves continuously
- **THEN** clients render its motion smoothly between network updates

#### Scenario: Reconciliation

- **WHEN** the host corrects a client's predicted position
- **THEN** the client applies the correction and remains in a valid arena position

#### Scenario: High latency

- **WHEN** an online match runs at up to 100 milliseconds round-trip latency
- **THEN** local input remains responsive and remote tanks remain smoothly interpolated

### Requirement: Client disconnect

When a client disconnects or quits during a lobby, that client SHALL be removed from the roster. During an active match, the client's tank SHALL be removed and the match SHALL continue while at least one human player remains. A disconnected player MUST NOT be replaced by a bot. Reconnection into an active match is not supported.

#### Scenario: Client leaves lobby

- **WHEN** a client disconnects before the match starts
- **THEN** the remaining players see the updated roster

#### Scenario: Client leaves match

- **WHEN** a client disconnects during an active match
- **THEN** that player's tank is removed and the match continues for the remaining humans

#### Scenario: No bot replacement

- **WHEN** a human disconnects during a match with bots enabled
- **THEN** the empty human slot is not filled by a new bot

#### Scenario: No reconnection

- **WHEN** a disconnected client attempts to reconnect to the same active match
- **THEN** the connection is rejected because mid-match joining is not supported

### Requirement: Host departure

When the host ends the session or disconnects, the session SHALL end for every client. Each client SHALL be returned to the main menu with a message explaining that the host ended the session.

#### Scenario: Host quits

- **WHEN** the host quits during a lobby or match
- **THEN** all clients are disconnected and returned to the main menu

#### Scenario: Host connection lost

- **WHEN** clients lose contact with the host for the disconnect timeout
- **THEN** the session ends and clients see a host-disconnected message

### Requirement: Host kick

The host SHALL be able to remove any client from the lobby or an active match. A kicked client SHALL return to the main menu with a message, and the remaining match SHALL continue under the normal disconnect rules.

#### Scenario: Kick from lobby

- **WHEN** the host kicks a client before the match starts
- **THEN** the client leaves the lobby and the roster updates for everyone

#### Scenario: Kick from match

- **WHEN** the host kicks a client during an active match
- **THEN** the client's tank is removed and the match continues for the remaining players
