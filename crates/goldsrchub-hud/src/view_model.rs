//! Decoupled HUD view-model, events, and bridge resources for `goldsrchub-hud`.
//!
//! Synchronized each frame by the host application (`goldsrchub-app`) so `goldsrchub-hud`
//! has zero direct dependencies on engine physics, audio, server, or VGUI2 crates.

use std::path::PathBuf;

use bevy::prelude::*;
use goldsrc_game_cstrike::{
    AmmoCaliber, BuyItem, CsTeam, MapScenarioFlags, RoundState, WeaponId,
};

/// UI-level Buy Menu category state (including `Closed` and `Main` root menu).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HudBuyCategory {
    #[default]
    Closed,
    Main,
    Pistols,
    Shotguns,
    Smgs,
    Rifles,
    MachineGuns,
    Equipment,
}

/// Ordered game search paths for resolving HUD `.spr`, `.txt`, and `.tga` assets.
#[derive(Resource, Debug, Clone, Default)]
pub struct HudSearchPaths(pub Vec<PathBuf>);

/// Resolves a relative asset path (forward slashes) against `HudSearchPaths`.
#[must_use]
pub fn resolve_file_path(rel_path: &str, search_paths: &HudSearchPaths) -> Option<PathBuf> {
    let clean = rel_path.trim_start_matches(['/', '\\']);
    for dir in &search_paths.0 {
        let candidate = dir.join(clean);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Connection lifecycle state mirrored into `goldsrchub-hud` to hide HUD when disconnected.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HudConnectionState {
    #[default]
    Disconnected,
    Connecting,
    Connected,
}

/// Snapshot of a single weapon slot in the player's inventory for `DrawWList`.
#[derive(Debug, Clone)]
pub struct HudWeaponSlotInfo {
    pub weapon_id: WeaponId,
    pub slot: u8,
    pub position: u8,
    pub clip: i32,
    pub reserve: i32,
    pub has_ammo: bool,
}

/// Snapshot of planted C4 for radar, timer, and defuse bar.
#[derive(Debug, Clone, Copy)]
pub struct HudPlantedC4 {
    pub position: Vec3,
    pub fuse_remaining: f32,
    pub is_defusing: bool,
    pub defuse_progress: f32,
}

/// Snapshot of a hostage entity for radar and target ID.
#[derive(Debug, Clone, Copy)]
pub struct HudHostage {
    pub position: Vec3,
    pub is_alive: bool,
    pub is_following: bool,
    pub is_rescued: bool,
    pub health: f32,
}

/// Snapshot of a dropped weapon/C4 for radar blips.
#[derive(Debug, Clone, Copy)]
pub struct HudDroppedWeapon {
    pub position: Vec3,
    pub is_c4: bool,
}

/// Complete read-only HUD view-model populated by `goldsrchub-app` each frame.
#[allow(clippy::struct_excessive_bools)]
#[derive(Resource, Debug, Clone)]
pub struct HudViewModel {
    pub round_state: RoundState,
    pub round_time_remaining: f32,
    pub t_score: u32,
    pub ct_score: u32,
    pub is_scoped: bool,
    pub fov_deg: f32,
    pub cl_righthand: bool,

    pub is_active: bool,
    pub is_spectator: bool,
    pub team: CsTeam,
    pub health: f32,
    pub armor: f32,
    pub has_helmet: bool,
    pub has_defuser: bool,
    pub money: i32,
    pub position: Vec3,
    pub yaw_deg: f32,
    pub velocity: Vec3,
    pub is_ducking: bool,
    pub in_air: bool,
    pub in_buy_zone: bool,
    pub in_bomb_zone: bool,
    pub in_rescue_zone: bool,
    pub in_escape_zone: bool,
    pub in_vip_safety_zone: bool,
    pub has_c4: bool,
    pub has_nvg: bool,
    pub flashlight_on: bool,
    pub flashlight_battery: f32,
    pub nightvision_on: bool,
    pub flash_alpha: f32,
    pub camera_first_person: bool,

    pub active_weapon_id: Option<WeaponId>,
    pub active_clip: i32,
    pub active_reserve: i32,
    pub active_ammo_caliber: Option<AmmoCaliber>,
    pub is_reloading: bool,
    pub c4_arming: bool,
    pub c4_arm_timer: f32,
    pub shots_fired: u32,
    pub recoil_punch_pitch: f32,
    pub recoil_punch_yaw: f32,
    pub spread: f32,
    pub zoom_level: u8,
    pub pending_weapon_open: bool,
    pub pending_weapon_slot: u8,
    pub pending_weapon_bucket_idx: usize,
    pub pending_weapon_selection: Option<WeaponId>,
    pub inventory_slots: Vec<HudWeaponSlotInfo>,

    pub planted_c4: Option<HudPlantedC4>,
    pub hostages: Vec<HudHostage>,
    pub dropped_weapons: Vec<HudDroppedWeapon>,
    pub scenario_flags: MapScenarioFlags,
    pub map_name: String,
    pub vgui_team_class_open: bool,
    pub vgui_game_menu_open: bool,
}

impl Default for HudViewModel {
    fn default() -> Self {
        Self {
            round_state: RoundState::Warmup,
            round_time_remaining: 0.0,
            t_score: 0,
            ct_score: 0,
            is_scoped: false,
            fov_deg: 90.0,
            cl_righthand: true,
            is_active: false,
            is_spectator: false,
            team: CsTeam::Unassigned,
            health: 100.0,
            armor: 0.0,
            has_helmet: false,
            has_defuser: false,
            money: 800,
            position: Vec3::ZERO,
            yaw_deg: 0.0,
            velocity: Vec3::ZERO,
            is_ducking: false,
            in_air: false,
            in_buy_zone: false,
            in_bomb_zone: false,
            in_rescue_zone: false,
            in_escape_zone: false,
            in_vip_safety_zone: false,
            has_c4: false,
            has_nvg: false,
            flashlight_on: false,
            flashlight_battery: 100.0,
            nightvision_on: false,
            flash_alpha: 0.0,
            camera_first_person: true,
            active_weapon_id: None,
            active_clip: 0,
            active_reserve: 0,
            active_ammo_caliber: None,
            is_reloading: false,
            c4_arming: false,
            c4_arm_timer: 0.0,
            shots_fired: 0,
            recoil_punch_pitch: 0.0,
            recoil_punch_yaw: 0.0,
            spread: 0.0,
            zoom_level: 0,
            pending_weapon_open: false,
            pending_weapon_slot: 1,
            pending_weapon_bucket_idx: 0,
            pending_weapon_selection: None,
            inventory_slots: Vec::new(),
            planted_c4: None,
            hostages: Vec::new(),
            dropped_weapons: Vec::new(),
            scenario_flags: MapScenarioFlags::default(),
            map_name: String::new(),
            vgui_team_class_open: false,
            vgui_game_menu_open: false,
        }
    }
}

/// Bridge resource synchronizing Buy Menu state with `goldsrchub-app`.
#[derive(Resource, Debug, Clone, Default)]
pub struct HudBuyMenuBridge {
    pub category: HudBuyCategory,
}

impl HudBuyMenuBridge {
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.category != HudBuyCategory::Closed
    }

    pub fn close(&mut self) {
        self.category = HudBuyCategory::Closed;
    }
}

/// Event emitted by HUD/Console when a round reset is requested.
#[derive(Event, Debug, Clone, Copy, Default)]
pub struct HudRoundResetEvent;

/// Event emitted by HUD Buy Menu / console `buy` command.
#[derive(Event, Debug, Clone, Copy)]
pub struct HudBuyRequestEvent {
    pub item: BuyItem,
}

/// Event emitted by HUD to play a sound effect (`common/wpn_select.wav`, etc.).
#[derive(Event, Debug, Clone)]
pub struct HudAudioEvent {
    pub sound_path: String,
}

/// Queue of console commands/cvars emitted by `text_channels` to be processed by `goldsrchub-app`,
/// plus a cached list of `(name, string_value)` pairs for console Tab autocomplete & hints.
#[derive(Resource, Debug, Clone, Default)]
pub struct HudCvarCommandQueue {
    pub commands: Vec<String>,
    pub known_cvars: Vec<(String, String)>,
}

/// Marker tags on Console UI entities so `goldsrchub-app` can attach `Vgui*` windowing components
/// without creating a dependency from `goldsrchub-hud` to `goldsrchub-vgui2`.
#[derive(Component)]
pub struct HudConsoleWindowTag;
#[derive(Component, Debug, Clone, Copy)]
pub struct HudConsoleTitleBarTag {
    pub window: Entity,
}
#[derive(Component, Debug, Clone, Copy)]
pub struct HudConsoleCloseBtnTag {
    pub window: Entity,
}
#[derive(Component)]
pub struct HudConsoleSubmitBtnTag;
#[derive(Component, Debug, Clone, Copy)]
pub struct HudConsoleResizeHandleTag {
    pub window: Entity,
}
#[derive(Component)]
pub struct HudConsoleSteamIconTag;
#[derive(Component)]
pub struct HudConsoleCloseIconTag;
#[derive(Component)]
pub struct HudConsoleResizerIconTag;
#[derive(Component)]
pub struct HudConsoleUpIconTag;
#[derive(Component)]
pub struct HudConsoleDownIconTag;
