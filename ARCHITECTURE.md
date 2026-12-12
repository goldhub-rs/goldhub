# GoldSrcHub.rs Architecture

Technical reference for crate boundaries, authoritative server state machines, IPC transport, collision caching, UI/HUD decoupling, and CS 1.6 gameplay parity invariants.

---

## 1. Crate Dependency Topology

```text
                +----------------------+
                |    goldsrchub-app    |  (Bevy Runtime, Rendering, Audio, Input, Adapters)
                +---+------+------+----+
                    |      |      |
        +-----------+      |      +------------------+
        |                  |                         |
        v                  v                         v
+---------------+  +---------------+   +-------------------------+
| goldsrchub-   |  | goldsrchub-   |   | goldsrc-server-cstrike  |
| hud           |  | vgui2         |   | (FSM, C4, Entities,     |
+-------+-------+  +-------+-------+   |  wire-ring Transport)   |
        |                  |           +------------+------------+
        |                  |                        |
        +--------+---------+------------------------+
                 |
                 v
     +-----------------------+         +--------------------+
     | goldsrc-game-cstrike  |         | goldhub-manifest   |
     | (no_std rules/weapons)|         | (TOML / KDL)       |
     +-----------+-----------+         +--------------------+
                 |
                 v
     +-----------------------+
     | GoldSrc.rs Workspace  |  (formats-ir, formats, vfs, engine-api,
     |                       |   engine-core, engine-physics, engine-audio,
     |                       |   engine-net, engine)
     +-----------------------+
```

### Separation of Concerns

- **`goldsrc-game-cstrike`**: Zero Bevy dependencies (`#![cfg_attr(not(feature = "std"), no_std)]`). Defines canonical `WeaponId` (30 weapons), `WeaponDef`, `PlayerRecoil`, `CsGameRules`, `BuyItem`, `PlayerAccount`, and `HitboxGroup`.
- **`goldsrc-server-cstrike`**: Single authoritative owner of:
  - `RoundFsm` (`machine_core::Machine` driving `Warmup` -> `FreezeTime` -> `RoundLive` -> `RoundEnd`).
  - `CsServerRules` Bevy `Resource`.
  - `select_auto_assign_team` (ReGameDLL `SelectDefaultTeam` parity: balances player counts, then fewer round wins, then tie-breaker).
  - `PlantedC4`, `BreakableEntity`, `DoorEntity`, `ScenarioMapData`, `BombMapParams`, and trigger/zone components.
  - `InProcessTransport` backed by lock-free `wire-ring` SPSC ring buffers (`64 KiB` `c2s` and `s2c` channels).
- **`goldsrchub-hud` & `goldsrchub-vgui2`**: Pure presentation/UI crates decoupled from `goldsrchub-app` internals via `contracts.rs` (`HudViewModel`, `VguiMatchViewModel`, `LiveCvarView`, `UiFocusState`, `ConnectionState`, and request events).

---

## 2. Authoritative Server & `wire-ring` IPC

### Framing Protocol (`InProcessTransport`)

Messages between the client simulation and `goldsrc-server-cstrike` traverse two `wire_ring::Ring::heap(64 * 1024)` SPSC channels:

```text
+----------------+----------------+-----------------------------+
| client_id: u32 | length: u32    | payload: [u8; length]       |
| (little-endian)| (little-endian)|                             |
+----------------+----------------+-----------------------------+
```

### Lifecycle State Machine (`ConnectionState` & `RoundState`)

- **`ConnectionState::Disconnected`**: Client boots into Main Menu (`BackgroundLayout.txt`), all world HUD elements and `OnlyInGame` menu items are hidden, and `CachedWorldCollision` is empty.
- **`LoadMapRequestEvent`** (`New Game` or `map <name>`): Despawns any lingering world entities, loads the `.bsp` via `resolve_bsp_path`, rebuilds `CachedWorldCollision`, populates `BspEntitiesLump`, transitions `ConnectionState` to `Connected`, and spawns the player.
- **`UiDisconnectEvent`**: Despawns all world entities (`WorldLevelEntity`, `WorldStudioEntity`, `BreakableEntity`, `DoorEntity`, `PlantedC4`, `DroppedWeapon`, `BulletHoleDecal`, `AmbientAudioEntity`, `GibParticle`, `HostageEntity`), calls `CachedWorldCollision::clear()`, resets `CsServerRules` and `ScenarioMapData`, and returns to `ConnectionState::Disconnected`.

---

## 3. Collision Caching & Memory Hygiene

Per-frame `BspWorldCollision::new(...)` construction across `player/`, `combat/`, `entity/`, `studio/`, `sprite/`, and `level/` is replaced by a single persistent `CachedWorldCollision` Bevy `Resource`:

- **Map Load**: `CachedWorldCollision::rebuild(Some(model))` stores the compiled `CollisionModel` once.
- **Disconnect / Unload**: `CachedWorldCollision::clear()` drops the model and clears the scratch buffer.
- **Per-Frame Trace**: `CachedWorldCollision` implements `goldsrc_engine_physics::WorldTrace` directly.
- **Zero-Allocation Solid Entity List**: `CachedWorldCollision::solid_entities: Vec<([f32; 3], [f32; 3])>` is preallocated (`capacity = 64`) and cleared/reused on every `player_movement_system` tick without heap reallocation.

---

## 4. CS 1.6 Gameplay & Input Parity

### Input Isolation (`UiFocusState` & KDL Bindings)

- Startup loads `manifests/cstrike/bindings.kdl` into `KeyBindingsResource` (`KeyM` strictly bound to `chooseteam`, never `noclip`).
- Runtime `bind` / `unbind` and `OptionsDialog` changes emit `BindChangeEvent` to update `KeyBindingsResource`.
- `UiFocusState` enforces two distinct gating levels:
  - `blocks_movement()`: `true` when Console, GameMenu, Team/Class menu, or any GameUI dialog is open (blocks WASD, jump/duck, and mouse look; `false` when only Buy Menu is open so CS 1.6 buy-while-moving works).
  - `any_blocking_ui()`: `true` when any UI overlay (including Buy Menu) is open (strictly blocks `+use` / `KeyE`, weapon slots `0-9`, firing, and reloading).

### Weapon & Camera Parity

- **Glock-18 3-Round Burst**: Follows ReGameDLL `m_flGlock18Shoot` / `FireRemaining` (`0.1s` interval between shots 1-2-3, `0.50s` cycle time, single `weapons/glock18-1.wav` playback without chopping). FAMAS retains `0.05s` burst interval.
- **Brass Ejection & `cl_righthand`**: Both `viewmodel_bob_and_sway_system` and `fire_single_bullet_trace` read the `cl_righthand` Cvar (`CvarRegistry`), matching GoldSrc `EV_GetDefaultShellInfo` origin/velocity handedness and `g_bHoldingKnife` viewmodel mirroring.
- **Hor+ Widescreen FOV**: `widescreen_horplus_fov_system` derives vertical FOV from the 4:3 horizontal FOV (`2 * atan(tan(hfov / 2) * 0.75)`), syncing `HudViewModel::is_scoped` and `fov_deg` for circular sniper scope rendering.
