//! Authoritative CS 1.6 CBasePlayerWeapon state machine and weapon definitions.

mod c4_grenade;
mod decals;
mod drop_pickup;
mod fire;
mod grenade_proj;
mod melee_throw;
mod reload_burst;
mod spread;
mod switch_drop;
mod trace;
mod viewmodel_fx;

#[cfg(test)]
mod tests;

pub use c4_grenade::{update_planted_c4_system, update_smoking_canister_system};
pub use decals::{
    spawn_blood_splatter, spawn_bullet_dust_puff, update_brass_casings_system,
    update_bullet_particles_system,
};
pub use drop_pickup::weapon_drop_and_pickup_system;
pub use fire::weapon_fire_and_reload_system;
pub use grenade_proj::update_grenade_projectiles_system;
pub use switch_drop::{handle_round_reset_combat_system, weapon_switch_system};

use crate::audio::{GameSearchPaths, GoldSrcAudioBank};
use crate::entity::{BreakEntityEvent, BreakableEntity, BspSubmodelMesh, FireTargetEvent};
use crate::sprite::BulletHoleDecal;
use crate::studio::animation::StudioAnimatedModel;
use crate::studio::viewmodel::ViewModelWeapon;
use crate::studio::world_entity::{EntityCollisionBounds, HostageEntity, WorldStudioEntity};
use bevy::prelude::*;
use bevy::render::mesh::skinning::SkinnedMeshInverseBindposes;

pub use goldsrc_game_cstrike::{WeaponDef, WeaponId, WeaponSlot, get_weapon_def};
pub use goldsrc_server_cstrike::{PlantedC4, PlantedC4BeepChannel};
/// Active weapon state component managing attack delays, clip, reload, burst fire, and C4 arming.
#[derive(Component, Debug, Clone)]
#[allow(clippy::struct_excessive_bools)]
pub struct ActiveWeaponState {
    pub id: WeaponId,
    pub clip: i32,
    pub reserve: i32,
    pub next_primary_attack: f32,
    pub next_secondary_attack: f32,
    pub in_reload: bool,
    pub reload_timer: f32,
    pub shots_fired: u32,
    pub silenced: bool,
    pub burst_mode: bool,
    pub burst_shots_remaining: u8,
    pub burst_timer: f32,
    pub zoom_level: u8,
    /// Active horizontal FOV in degrees (`90.0` default, `55/40/15/10` when zoomed).
    pub current_fov: f32,
    /// Sniper bolt-action resume-zoom FOV (`Some(prev_fov)` triggers automatic re-scope after shot).
    pub resume_zoom_fov: Option<f32>,
    /// Delay gate before continuous RMB hold advances sniper/scope zoom (`0.3s`).
    pub zoom_hold_timer: f32,
    /// Cooldown timer for empty-clip dryfire clicks while holding LMB (`0.2s`).
    pub next_dryfire_time: f32,
    /// Current ReGameDLL `m_flAccuracy` value.
    pub accuracy: f32,
    /// Elapsed world time when the weapon last fired (`m_flPrevPrimaryAttack` delta).
    pub last_fire_time: f32,
    /// True once at least one round was fired since deploy/reload (used by sniper `G3SG1`/`Sg550`).
    pub has_fired_before: bool,
    /// Shotgun incremental reload FSM (`0 = none`, `1 = start_reload`, `2 = insert shells`).
    pub shotgun_reload_stage: u8,
    /// Grenade pin-pull timer for throwing lifecycle.
    pub pin_pulled: bool,
    pub pin_pull_timer: f32,
    /// Accuracy decay delay after trigger release (`m_flDecreaseShotsFired`).
    pub decrease_shots_timer: f32,
    /// Short delay after grenade throw / C4 drop animation before equipping next item or knife.
    pub pending_knife_swap_timer: Option<f32>,
    /// True while player is holding LMB inside a bombsite arming C4 (`m_bStartedArming`).
    pub c4_arming: bool,
    /// Elapsed C4 arming time (`0.0..3.0` seconds, matching `C4_ARMING_ON_TIME`).
    pub c4_arm_timer: f32,
    /// True during post-plant `C4_DROP` animation before retiring to knife.
    pub c4_placed_anim: bool,
}

impl Default for ActiveWeaponState {
    fn default() -> Self {
        let def = get_weapon_def(WeaponId::Knife);
        Self {
            id: WeaponId::Knife,
            clip: def.clip_size,
            reserve: def.max_reserve,
            next_primary_attack: 0.0,
            next_secondary_attack: 0.0,
            in_reload: false,
            reload_timer: 0.0,
            shots_fired: 0,
            silenced: false,
            burst_mode: false,
            burst_shots_remaining: 0,
            burst_timer: 0.0,
            zoom_level: 0,
            current_fov: 90.0,
            resume_zoom_fov: None,
            zoom_hold_timer: 0.0,
            next_dryfire_time: 0.0,
            accuracy: 0.0,
            last_fire_time: -10.0,
            has_fired_before: false,
            shotgun_reload_stage: 0,
            pin_pulled: false,
            pin_pull_timer: 0.0,
            decrease_shots_timer: 0.0,
            pending_knife_swap_timer: None,
            c4_arming: false,
            c4_arm_timer: 0.0,
            c4_placed_anim: false,
        }
    }
}

/// Toggle resource matching CS 1.6 `hud_fastswitch` (`false` = `"0"` menu confirm, `true` = `"1"` instant).
#[derive(Resource, Debug, Clone, Default)]
pub struct HudFastSwitch(pub bool);

/// CS 1.6 classic two-step weapon selection menu state (`DrawWList`, no auto-hide timeout).
#[derive(Resource, Debug, Clone, Default)]
pub struct PendingWeaponSelection {
    pub open: bool,
    pub slot: u8,
    pub bucket_idx: usize,
    pub consume_next_attack: bool,
}

/// Maps a CS 1.6 weapon ID to its canonical brass shell `.mdl` path (`pshell`, `rshell`, `rshell_big`, `shotgunshell`).
#[must_use]
pub const fn shell_model_for_weapon(id: WeaponId) -> &'static str {
    match id {
        WeaponId::M3 | WeaponId::XM1014 => "models/shotgunshell.mdl",
        WeaponId::AWP | WeaponId::Scout => "models/rshell_big.mdl",
        WeaponId::Glock18
        | WeaponId::USP45
        | WeaponId::P228
        | WeaponId::Deagle
        | WeaponId::Elite
        | WeaponId::FiveSeven
        | WeaponId::Tmp
        | WeaponId::Ump45 => "models/pshell.mdl",
        _ => "models/rshell.mdl",
    }
}

/// Persistent weapon state for an inventory slot.
#[derive(Debug, Clone, Copy)]
pub struct WeaponSlotData {
    pub id: Option<WeaponId>,
    pub clip: i32,
    pub reserve: i32,
    pub silenced: bool,
    pub burst_mode: bool,
    pub next_primary_attack: f32,
}

impl WeaponSlotData {
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            id: None,
            clip: 0,
            reserve: 0,
            silenced: false,
            burst_mode: false,
            next_primary_attack: 0.0,
        }
    }
}

/// Dropped world weapon sitting on the floor, ready to be picked up (`CWeaponBox` parity).
#[derive(Component, Debug)]
pub struct DroppedWeapon {
    pub slot_index: u8,
    pub data: WeaponSlotData,
    pub velocity: Vec3,
    pub pickup_cooldown: f32,
}

/// Resting smoke grenade canister hopping/settling on the floor while emitting `black_smoke1..4.spr`.
#[derive(Component, Debug)]
pub struct SmokingCanister {
    pub velocity: Vec3,
    pub puffs_left: u8,
    pub emit_timer: f32,
    pub bounce_count: u32,
}

/// Player weapon slots inventory supporting canonical slots 1..5, multi-weapon buckets, and `lastinv`.
#[derive(Component, Debug, Clone)]
pub struct PlayerWeaponInventory {
    pub slot1: WeaponSlotData, // Primary active weapon
    pub slot2: WeaponSlotData, // Secondary active weapon
    pub slot3: WeaponSlotData, // Knife / Melee
    pub slot4: WeaponSlotData, // Grenades active weapon
    pub slot5: WeaponSlotData, // C4 (Terrorist objective)
    /// Overflow items per slot (`[slot1_list, slot2_list, slot3_list, slot4_list, slot5_list]`).
    pub bucket_weapons: [Vec<WeaponSlotData>; 5],
    pub bucket_cursor: [usize; 5],
    pub active_slot: u8,
    pub previous_slot: u8,
    pub pending_switch: Option<(u8, usize)>,
}

pub(crate) fn make_slot_data(id: WeaponId) -> WeaponSlotData {
    let d = get_weapon_def(id);
    WeaponSlotData {
        id: Some(id),
        clip: d.clip_size,
        reserve: d.max_reserve,
        silenced: false,
        burst_mode: false,
        next_primary_attack: 0.0,
    }
}

impl Default for PlayerWeaponInventory {
    fn default() -> Self {
        let m4 = make_slot_data(WeaponId::M4A1);
        let ak = make_slot_data(WeaponId::AK47);
        let awp = make_slot_data(WeaponId::AWP);
        let glock = make_slot_data(WeaponId::Glock18);
        let usp = make_slot_data(WeaponId::USP45);
        let deagle = make_slot_data(WeaponId::Deagle);
        let knife = make_slot_data(WeaponId::Knife);
        let he = make_slot_data(WeaponId::HeGrenade);
        let flash = make_slot_data(WeaponId::Flashbang);
        let smoke = make_slot_data(WeaponId::SmokeGrenade);
        let c4 = make_slot_data(WeaponId::C4);

        Self {
            slot1: m4,
            slot2: glock,
            slot3: knife,
            slot4: he,
            slot5: c4,
            bucket_weapons: [
                vec![m4, ak, awp],
                vec![glock, usp, deagle],
                vec![knife],
                vec![he, flash, smoke],
                vec![c4],
            ],
            bucket_cursor: [0, 0, 0, 0, 0],
            active_slot: 3,
            previous_slot: 1,
            pending_switch: None,
        }
    }
}

impl PlayerWeaponInventory {
    /// Returns slot data reference for a 1-based index (1..=5).
    #[must_use]
    pub fn get_slot(&self, slot: u8) -> Option<&WeaponSlotData> {
        match slot {
            1 => Some(&self.slot1),
            2 => Some(&self.slot2),
            3 => Some(&self.slot3),
            4 => Some(&self.slot4),
            5 => Some(&self.slot5),
            _ => None,
        }
    }

    /// Returns mutable slot data reference for a 1-based index (1..=5).
    #[must_use]
    pub fn get_slot_mut(&mut self, slot: u8) -> Option<&mut WeaponSlotData> {
        match slot {
            1 => Some(&mut self.slot1),
            2 => Some(&mut self.slot2),
            3 => Some(&mut self.slot3),
            4 => Some(&mut self.slot4),
            5 => Some(&mut self.slot5),
            _ => None,
        }
    }

    /// Cycles to the next weapon within the same slot bucket (if multiple are held), returning `true` if changed.
    pub fn cycle_within_slot(&mut self, slot: u8) -> bool {
        if !(1..=5).contains(&slot) {
            return false;
        }
        let b_idx = (slot - 1) as usize;
        let len = self.bucket_weapons[b_idx].len();
        if len <= 1 {
            return false;
        }
        if let Some(cur) = self.get_slot(slot).copied() {
            let cur_pos = self.bucket_cursor[b_idx].min(len - 1);
            self.bucket_weapons[b_idx][cur_pos] = cur;
        }
        let next_pos = (self.bucket_cursor[b_idx] + 1) % len;
        self.bucket_cursor[b_idx] = next_pos;
        let next_item = self.bucket_weapons[b_idx][next_pos];
        if let Some(s) = self.get_slot_mut(slot) {
            *s = next_item;
        }
        true
    }

    /// Finds the next non-empty slot in cycling order.
    #[must_use]
    pub fn next_occupied_slot(&self, forward: bool) -> Option<u8> {
        let total_slots = 5u8;
        let start = self.active_slot;
        for step in 1..total_slots {
            let candidate = if forward {
                (start + step - 1) % total_slots + 1
            } else {
                (start + total_slots - step - 1) % total_slots + 1
            };
            if let Some(slot_data) = self.get_slot(candidate)
                && slot_data.id.is_some()
            {
                return Some(candidate);
            }
        }
        None
    }
}

pub struct CombatPlugin;

impl Plugin for CombatPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<HudFastSwitch>()
            .init_resource::<PendingWeaponSelection>()
            .add_systems(
                Update,
                (
                    handle_round_reset_combat_system.before(weapon_switch_system),
                    super::recoil::decay_punchangle_system.before(weapon_fire_and_reload_system),
                    weapon_switch_system.before(weapon_fire_and_reload_system),
                    weapon_drop_and_pickup_system,
                    weapon_fire_and_reload_system.before(crate::player::player_movement_system),
                    update_bullet_particles_system,
                    update_brass_casings_system,
                    update_grenade_projectiles_system,
                    update_planted_c4_system,
                    update_smoking_canister_system,
                ),
            );
    }
}

/// Maps a CS 1.6 weapon ID to its world `.mdl` path (`models/w_*.mdl`).
#[must_use]
pub const fn world_model_for_weapon(id: WeaponId) -> &'static str {
    match id {
        WeaponId::P228 => "models/w_p228.mdl",
        WeaponId::Glock | WeaponId::Glock18 => "models/w_glock18.mdl",
        WeaponId::Scout => "models/w_scout.mdl",
        WeaponId::HeGrenade => "models/w_hegrenade.mdl",
        WeaponId::XM1014 => "models/w_xm1014.mdl",
        WeaponId::C4 => "models/w_backpack.mdl",
        WeaponId::Mac10 => "models/w_mac10.mdl",
        WeaponId::Aug => "models/w_aug.mdl",
        WeaponId::SmokeGrenade => "models/w_smokegrenade.mdl",
        WeaponId::Elite => "models/w_elite.mdl",
        WeaponId::FiveSeven => "models/w_fiveseven.mdl",
        WeaponId::Ump45 => "models/w_ump45.mdl",
        WeaponId::Sg550 => "models/w_sg550.mdl",
        WeaponId::Galil => "models/w_galil.mdl",
        WeaponId::Famas => "models/w_famas.mdl",
        WeaponId::USP45 => "models/w_usp.mdl",
        WeaponId::AWP => "models/w_awp.mdl",
        WeaponId::Mp5 => "models/w_mp5.mdl",
        WeaponId::M249 => "models/w_m249.mdl",
        WeaponId::M3 => "models/w_m3.mdl",
        WeaponId::M4A1 => "models/w_m4a1.mdl",
        WeaponId::Tmp => "models/w_tmp.mdl",
        WeaponId::G3SG1 => "models/w_g3sg1.mdl",
        WeaponId::Flashbang => "models/w_flashbang.mdl",
        WeaponId::Deagle => "models/w_deagle.mdl",
        WeaponId::Sg552 => "models/w_sg552.mdl",
        WeaponId::AK47 => "models/w_ak47.mdl",
        WeaponId::Knife => "models/w_knife.mdl",
        WeaponId::P90 => "models/w_p90.mdl",
    }
}

#[derive(bevy::ecs::system::SystemParam)]
pub struct WeaponMenuBlockers<'w> {
    console: Option<Res<'w, crate::hud::text_channels::ConsoleOverlayState>>,
    buy_menu: Option<Res<'w, crate::combat::BuyMenuState>>,
    team_menu: Option<Res<'w, crate::vgui2::VguiTeamClassState>>,
    game_menu: Option<Res<'w, crate::vgui2::VguiGameMenuState>>,
    ui_focus: Option<Res<'w, crate::vgui2::UiFocusState>>,
}

impl WeaponMenuBlockers<'_> {
    #[must_use]
    pub fn is_blocked(&self) -> bool {
        self.ui_focus.as_ref().is_some_and(|u| u.any_blocking_ui())
            || self.console.as_ref().is_some_and(|c| c.open)
            || self.buy_menu.as_ref().is_some_and(|m| m.is_open())
            || self
                .team_menu
                .as_ref()
                .is_some_and(|t| **t != crate::vgui2::VguiTeamClassState::Closed)
            || self.game_menu.as_ref().is_some_and(|g| g.open)
    }
}

#[derive(Component, Debug)]
pub struct WeaponAudioChannel;

/// Bouncing projectile entity for thrown grenades (HE, Flash, Smoke).
#[derive(Component, Debug)]
pub struct GrenadeProjectile {
    pub velocity: Vec3,
    pub fuse_timer: f32,
    pub bounce_count: u32,
    pub weapon_id: WeaponId,
    pub on_ground: bool,
    pub yaw: f32,
}

/// Ejected physical brass casing from fired weapons.
#[derive(Component, Debug)]
pub struct BrassCasingProjectile {
    pub velocity: Vec3,
    pub lifetime: f32,
    pub max_lifetime: f32,
    pub bounce_count: u32,
}

#[derive(Component, Debug)]
pub struct BulletParticle {
    pub velocity: Vec3,
    pub lifetime: f32,
    pub max_lifetime: f32,
    pub gravity: f32,
}

/// SystemParam bundling audio resources for weapon sounds.
#[derive(bevy::ecs::system::SystemParam)]
pub struct CombatAudio<'w> {
    pub search_paths: Res<'w, GameSearchPaths>,
    pub audio_bank: ResMut<'w, GoldSrcAudioBank>,
    pub audio_sources: ResMut<'w, Assets<AudioSource>>,
}

/// SystemParam bundling combat event writers.
#[derive(bevy::ecs::system::SystemParam)]
pub struct CombatEvents<'w> {
    pub fire: EventWriter<'w, FireTargetEvent>,
    pub break_ent: EventWriter<'w, BreakEntityEvent>,
}

/// SystemParam bundling mesh and material assets for combat VFX.
#[derive(bevy::ecs::system::SystemParam)]
pub struct CombatVfxAssets<'w> {
    pub meshes: ResMut<'w, Assets<Mesh>>,
    pub bindposes: ResMut<'w, Assets<SkinnedMeshInverseBindposes>>,
    pub materials: ResMut<'w, Assets<StandardMaterial>>,
    pub images: ResMut<'w, Assets<Image>>,
    pub decal_faces: Option<Res<'w, crate::sprite::LevelDecalSurfaceIndex>>,
}

/// SystemParam bundling combat scene queries.
#[derive(bevy::ecs::system::SystemParam)]
pub struct CombatQueries<'w, 's> {
    pub audio_channel: Query<'w, 's, Entity, With<WeaponAudioChannel>>,
    pub camera: Query<
        'w,
        's,
        &'static GlobalTransform,
        (With<Camera3d>, With<crate::player::PlayerController>),
    >,
    pub breakable: Query<'w, 's, (Entity, &'static mut BreakableEntity)>,
    pub hostage: Query<
        'w,
        's,
        (
            Entity,
            &'static mut HostageEntity,
            &'static mut StudioAnimatedModel,
            &'static mut EntityCollisionBounds,
            &'static mut WorldStudioEntity,
            &'static GlobalTransform,
        ),
        (
            Without<ViewModelWeapon>,
            Without<crate::player::PlayerController>,
        ),
    >,
    pub props: Query<
        'w,
        's,
        (
            Entity,
            &'static GlobalTransform,
            &'static EntityCollisionBounds,
            &'static WorldStudioEntity,
        ),
        Without<HostageEntity>,
    >,
    pub vm: Query<
        'w,
        's,
        (
            Entity,
            &'static mut ViewModelWeapon,
            &'static mut StudioAnimatedModel,
        ),
    >,
    pub inventory: Query<'w, 's, &'static mut PlayerWeaponInventory>,
    pub submodels: Query<'w, 's, (Entity, &'static BspSubmodelMesh, &'static GlobalTransform)>,
    pub decals: Query<'w, 's, (Entity, &'static BulletHoleDecal)>,
}
