//! KDL key bindings runtime, `LiveCvarView` synchronization, and VGUI2 team/class/disconnect handlers.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use bevy::prelude::*;
use goldhub_manifest::InputBindingsGraph;
use goldsrc_game_cstrike::CsTeam;
use goldsrc_server_cstrike::{CsServerRules, ScenarioMapData, select_auto_assign_team};

use crate::cvar::CvarRegistry;
use crate::player::{CameraControlMode, PlayerController, parse_player_spawn_for_team};
use crate::studio::BspEntitiesLump;
use crate::vgui2::{
    BindChangeEvent, ClassSelectRequestEvent, ConnectionState, LiveCvarView,
    TeamSelectRequestEvent, UiDisconnectEvent,
};
use crate::video_settings::VideoSettings;

/// Runtime key-binding table initialized from `manifests/cstrike/bindings.kdl`.
///
/// Supports runtime `bind <trigger> <action>` / `unbind <trigger>` from both the
/// developer console and `goldsrchub-vgui2` `OptionsDialog` (`BindChangeEvent`).
#[derive(Resource, Debug, Default, Clone)]
pub struct KeyBindingsResource {
    /// Maps trigger name (e.g. `"W"`, `"KeyM"`, `"Left"`) -> action (e.g. `"+forward"`, `"chooseteam"`).
    pub trigger_to_action: BTreeMap<String, String>,
}

impl KeyBindingsResource {
    /// Loads canonical bindings from `manifests/cstrike/bindings.kdl` if present on disk.
    pub fn load_from_manifest(&mut self) -> Result<(), String> {
        let Some(path) = find_bindings_manifest_path() else {
            self.seed_fallback_defaults();
            return Err(
                "manifests/cstrike/bindings.kdl not found; using built-in CS 1.6 defaults"
                    .to_string(),
            );
        };
        let graph = InputBindingsGraph::from_file(&path)
            .map_err(|err| format!("Failed to parse {}: {err}", path.display()))?;
        self.trigger_to_action.clear();
        for ctx in &graph.contexts {
            for act in &ctx.actions {
                for trig in &act.triggers {
                    self.trigger_to_action
                        .insert(trig.to_ascii_lowercase(), act.action_name.clone());
                }
            }
        }
        // Enforce canonical CS 1.6 rule: `m` is strictly `chooseteam` (never `noclip`).
        self.trigger_to_action
            .insert("m".to_string(), "chooseteam".to_string());
        Ok(())
    }

    /// Binds a trigger key/mouse string to an action, or unbinds if `action` is empty.
    pub fn set_bind(&mut self, trigger: &str, action: &str) {
        let key = trigger.trim().to_ascii_lowercase();
        if key.is_empty() {
            return;
        }
        let act = action.trim();
        if act.is_empty() {
            self.trigger_to_action.remove(&key);
        } else {
            self.trigger_to_action.insert(key, act.to_string());
        }
    }

    /// Removes any trigger bound to `action` and binds `new_trigger` to `action`.
    pub fn rebind_action(&mut self, action: &str, new_trigger: &str) {
        let act = action.trim();
        self.trigger_to_action.retain(|_, v| v != act);
        let trig = new_trigger.trim().to_ascii_lowercase();
        if !trig.is_empty() {
            self.trigger_to_action.insert(trig, act.to_string());
        }
    }

    /// Looks up the action bound to `trigger`.
    #[must_use]
    pub fn action_for(&self, trigger: &str) -> Option<&str> {
        self.trigger_to_action
            .get(&trigger.trim().to_ascii_lowercase())
            .map(String::as_str)
    }

    fn seed_fallback_defaults(&mut self) {
        for (trig, act) in [
            ("w", "+forward"),
            ("s", "+back"),
            ("a", "+moveleft"),
            ("d", "+moveright"),
            ("space", "+jump"),
            ("controlleft", "+duck"),
            ("shiftleft", "+speed"),
            ("e", "+use"),
            ("r", "+reload"),
            ("g", "drop"),
            ("q", "lastinv"),
            ("b", "buy"),
            ("m", "chooseteam"),
            ("tab", "+showscores"),
            ("1", "slot1"),
            ("2", "slot2"),
            ("3", "slot3"),
            ("4", "slot4"),
            ("5", "slot5"),
        ] {
            self.trigger_to_action
                .insert(trig.to_string(), act.to_string());
        }
    }
}

fn find_bindings_manifest_path() -> Option<PathBuf> {
    let candidates = [
        "manifests/cstrike/bindings.kdl",
        "../manifests/cstrike/bindings.kdl",
        "../../manifests/cstrike/bindings.kdl",
    ];
    for c in candidates {
        let p = Path::new(c);
        if p.exists() {
            return Some(p.to_path_buf());
        }
    }
    None
}

/// Plugin wiring KDL bindings, bidirectional `LiveCvarView` sync, and team/class selection.
pub struct HubIntegrationPlugin;

impl Plugin for HubIntegrationPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<KeyBindingsResource>()
            .add_systems(Startup, init_kdl_bindings_system)
            .add_systems(
                Update,
                (
                    handle_bind_change_events_system,
                    sync_live_cvar_view_system,
                    handle_team_select_request_system,
                    handle_class_select_request_system,
                    handle_ui_disconnect_system,
                ),
            );
    }
}

fn init_kdl_bindings_system(mut bindings: ResMut<KeyBindingsResource>) {
    if let Err(msg) = bindings.load_from_manifest() {
        tracing::warn!("{msg}");
    } else {
        tracing::info!(
            count = bindings.trigger_to_action.len(),
            "Loaded KDL input bindings from manifests/cstrike/bindings.kdl"
        );
    }
}

fn handle_bind_change_events_system(
    mut events: EventReader<BindChangeEvent>,
    mut bindings: ResMut<KeyBindingsResource>,
) {
    for ev in events.read() {
        bindings.rebind_action(&ev.action, &ev.trigger);
        tracing::info!(
            context = %ev.context,
            action = %ev.action,
            trigger = %ev.trigger,
            "Updated runtime key binding"
        );
    }
}

fn sync_live_cvar_view_system(
    mut cvars: ResMut<CvarRegistry>,
    mut live: ResMut<LiveCvarView>,
    mut video: Option<ResMut<VideoSettings>>,
) {
    // 1. Drain pending console commands emitted by OptionsDialog / GameUI
    if !live.pending_commands.is_empty() {
        let cmds = std::mem::take(&mut live.pending_commands);
        for cmd in cmds {
            let mut parts = cmd.splitn(2, char::is_whitespace);
            if let (Some(name), Some(val)) = (parts.next(), parts.next()) {
                cvars.set(name.trim(), val.trim());
            }
        }
    }

    // 2. Push CvarRegistry -> LiveCvarView when Cvars mutate
    if cvars.is_changed() {
        if let Some(e) = cvars.get("sensitivity") {
            live.sensitivity = e.float_value;
        }
        if let Some(e) = cvars.get("m_rawinput") {
            live.m_rawinput = e.as_bool();
        }
        if let Some(e) = cvars.get("m_filter") {
            live.m_filter = e.as_bool();
        }
        if let Some(e) = cvars.get("cl_righthand") {
            live.cl_righthand = e.as_bool();
        }
        if let Some(e) = cvars.get("cl_crosshair_color") {
            live.cl_crosshair_color.clone_from(&e.string_value);
        }
        if let Some(e) = cvars.get("cl_crosshair_size") {
            live.cl_crosshair_size.clone_from(&e.string_value);
        }
        if let Some(e) = cvars.get("cl_crosshair_translucent") {
            live.cl_crosshair_translucent = e.as_bool();
        }
        if let Some(e) = cvars.get("volume") {
            live.volume = e.float_value;
        }
        if let Some(e) = cvars.get("mp3volume") {
            live.mp3volume = e.float_value;
        }
        if let Some(e) = cvars.get("gamma") {
            live.gamma = e.float_value;
        }
        if let Some(e) = cvars.get("hostname") {
            live.hostname.clone_from(&e.string_value);
        }
        if let Some(e) = cvars.get("sv_lan") {
            live.sv_lan = e.as_bool();
        }
        if let Some(e) = cvars.get("maxplayers") {
            live.maxplayers = (e.float_value.round().clamp(1.0, 32.0)) as u8;
        }
    } else if live.is_changed() {
        // 3. Push LiveCvarView -> CvarRegistry & VideoSettings when OptionsDialog edits LiveCvarView directly
        cvars.set("sensitivity", &format!("{:.2}", live.sensitivity));
        cvars.set("m_rawinput", if live.m_rawinput { "1" } else { "0" });
        cvars.set("m_filter", if live.m_filter { "1" } else { "0" });
        cvars.set("cl_righthand", if live.cl_righthand { "1" } else { "0" });
        cvars.set("cl_crosshair_color", &live.cl_crosshair_color);
        cvars.set("cl_crosshair_size", &live.cl_crosshair_size);
        cvars.set(
            "cl_crosshair_translucent",
            if live.cl_crosshair_translucent {
                "1"
            } else {
                "0"
            },
        );
        cvars.set("volume", &format!("{:.2}", live.volume));
        cvars.set("mp3volume", &format!("{:.2}", live.mp3volume));
        cvars.set("gamma", &format!("{:.2}", live.gamma));
        cvars.set("hostname", &live.hostname);
        cvars.set("sv_lan", if live.sv_lan { "1" } else { "0" });
        cvars.set("maxplayers", &live.maxplayers.to_string());
        if let Some(ref mut vid) = video {
            vid.gamma = live.gamma;
        }
    }
}

fn handle_team_select_request_system(
    mut events: EventReader<TeamSelectRequestEvent>,
    mut mode: ResMut<CameraControlMode>,
    server_rules: Option<Res<CsServerRules>>,
    scenario_map: Option<Res<ScenarioMapData>>,
    entities_lump: Option<Res<BspEntitiesLump>>,
    time: Res<Time>,
    mut player_q: Query<(&mut PlayerController, &mut crate::camera::SpectatorCamera)>,
) {
    for ev in events.read() {
        let Ok((mut player, mut spec)) = player_q.get_single_mut() else {
            continue;
        };
        let chosen_team = if ev.auto_assign {
            let (t_wins, ct_wins) = server_rules
                .as_ref()
                .map_or((0, 0), |r| (r.rules().t_score, r.rules().ct_score));
            let (t_count, ct_count) = match player.team {
                CsTeam::Terrorist => (1, 0),
                CsTeam::CounterTerrorist => (0, 1),
                _ => (0, 0),
            };
            let tie_breaker = (time.elapsed_secs() * 100.0) as u32;
            select_auto_assign_team(t_count, ct_count, t_wins, ct_wins, tie_breaker)
        } else {
            ev.team
        };

        player.team = chosen_team;
        if chosen_team == CsTeam::Spectator {
            // Spectator actually puts the player in Spectator fly/observer mode
            player.is_active = false;
            player.health = 0.0;
            spec.yaw = player.yaw;
            spec.pitch = player.pitch;
            spec.is_active = true;
            *mode = CameraControlMode::Spectator;
            tracing::info!("Player entered Spectator mode");
        } else {
            spec.is_active = false;
            player.is_active = true;
            player.health = 100.0;
            player.has_defuser = chosen_team == CsTeam::CounterTerrorist;
            *mode = CameraControlMode::Player;
            if let Some(ref lump) = entities_lump
                && let Some((gs_origin, gs_angle)) =
                    parse_player_spawn_for_team(&lump.0, chosen_team)
            {
                let origin = [gs_origin[0], gs_origin[1], gs_origin[2] + 18.0];
                player.sim.current.origin = origin;
                player.sim.previous.origin = origin;
                player.sim.current.velocity = [0.0; 3];
                player.sim.previous.velocity = [0.0; 3];
                player.yaw = (gs_angle - 90.0).to_radians();
                player.pitch = 0.0;
            } else if let Some(ref map_data) = scenario_map {
                let spawn = match chosen_team {
                    CsTeam::Terrorist => map_data.t_spawns.first().copied(),
                    CsTeam::CounterTerrorist => map_data.ct_spawns.first().copied(),
                    _ => None,
                };
                if let Some((gs_origin, gs_angle)) = spawn {
                    let origin = [gs_origin[0], gs_origin[1], gs_origin[2] + 18.0];
                    player.sim.current.origin = origin;
                    player.sim.previous.origin = origin;
                    player.yaw = (gs_angle - 90.0).to_radians();
                }
            }
            tracing::info!(team = ?chosen_team, "Player joined team");
        }
    }
}

fn handle_class_select_request_system(
    mut events: EventReader<ClassSelectRequestEvent>,
    mut player_q: Query<&mut PlayerController>,
) {
    for ev in events.read() {
        if let Ok(mut player) = player_q.get_single_mut() {
            player.is_active = player.team != CsTeam::Spectator;
            tracing::info!(class_id = ev.class_id, team = ?player.team, "Selected player class");
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_ui_disconnect_system(
    mut events: EventReader<UiDisconnectEvent>,
    mut conn_state: ResMut<ConnectionState>,
    mut cached_col: ResMut<crate::player::CachedWorldCollision>,
    mut server_rules: Option<ResMut<CsServerRules>>,
    mut scenario_map: Option<ResMut<ScenarioMapData>>,
    mut current_map: Option<ResMut<crate::level::CurrentMapInfo>>,
    mut dyn_mats: Option<ResMut<crate::level::BspDynamicMaterials>>,
    mut player_q: Query<&mut PlayerController>,
) {
    for _ in events.read() {
        *conn_state = ConnectionState::Disconnected;
        cached_col.clear();
        if let Some(ref mut rules) = server_rules {
            **rules = CsServerRules::default();
        }
        if let Some(ref mut map_data) = scenario_map {
            **map_data = ScenarioMapData::default();
        }
        if let Some(ref mut cur) = current_map {
            cur.map_name.clear();
            cur.is_aztec = false;
        }
        if let Some(ref mut mats) = dyn_mats {
            mats.all.clear();
            mats.water.clear();
        }
        if let Ok(mut player) = player_q.get_single_mut() {
            player.is_active = false;
            player.team = CsTeam::Unassigned;
        }
        tracing::info!("Disconnected to Main Menu and cleared world collision/state");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_kdl_bindings_key_m_is_chooseteam_no_noclip() {
        let mut res = KeyBindingsResource::default();
        let _ = res.load_from_manifest();
        assert_eq!(res.action_for("m"), Some("chooseteam"));
        assert_ne!(res.action_for("m"), Some("noclip"));
        res.set_bind("k", "say hello");
        assert_eq!(res.action_for("k"), Some("say hello"));
        res.set_bind("k", "");
        assert_eq!(res.action_for("k"), None);
    }
}
