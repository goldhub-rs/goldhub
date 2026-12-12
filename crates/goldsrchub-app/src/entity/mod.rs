//! GoldSrc Entity and Trigger Runtime.
//!
//! Manages interactive BSP entities:
//! - `func_breakable`: takes damage, plays material hit/break sounds, spawns gibs, fires `target`.
//! - `env_render`: modifies rendering visibility of target entities.
//! - `ambient_generic`: plays looping or triggered audio sounds, responds to `USE_TOGGLE`.
//! - `env_shooter`: shoots particle/gib models (e.g. feathers, debris) with directional spread.

mod breakable;
mod buttons;
mod door_physics;
mod doors;
mod reset;
mod spawn;
mod triggers;

#[cfg(test)]
mod tests;

use bevy::prelude::*;

pub use goldsrc_server_cstrike::{
    BombMapParams, BombTargetPointEntity, BombTargetZoneEntity, BreakEntityEvent, BreakableEntity,
    BreakableMaterial, BspSubmodelMesh, BuyZoneEntity, DefuseKitPickup, DoorEntity, DoorState,
    EscapeZoneEntity, FireTargetEvent, HostageRescueZoneEntity, RoundResetEvent, ScenarioMapData,
    TriggerHurtEntity, TriggerMultipleEntity, TriggerOnceEntity, TriggerPushEntity,
    VipSafetyZoneEntity,
};

pub use breakable::{
    handle_break_entity_events, handle_fire_target_breakables_system, update_gib_particles_system,
};
pub use buttons::{update_buttons_system, update_plats_system};
pub use doors::update_doors_system;
pub use reset::{
    RoundResetAudioParams, RoundResetEntityParams, handle_round_reset_entities_system,
};
pub use spawn::spawn_bsp_interactive_entities;
pub use triggers::{
    handle_fire_target_events, interact_door_system, ray_intersects_aabb,
    update_defuse_kit_pickups_system, update_triggers_system,
};

/// Short-lived point light representing an explosion flash.
#[derive(Component, Debug)]
pub struct ExplosionFlash {
    pub lifetime: f32,
    pub max_lifetime: f32,
    pub initial_intensity: f32,
}

/// Expanding fiery explosion fireball sphere.
#[derive(Component, Debug)]
pub struct ExplosionFireball {
    pub lifetime: f32,
    pub max_lifetime: f32,
    pub start_scale: f32,
    pub end_scale: f32,
}

/// Expanding and rising dark smoke particle from an explosion.
#[derive(Component, Debug)]
pub struct ExplosionSmokeParticle {
    pub velocity: Vec3,
    pub lifetime: f32,
    pub max_lifetime: f32,
    pub start_scale: f32,
    pub end_scale: f32,
}

/// Entity modifying rendering properties of targets (`env_render`).
#[derive(Component, Debug, Clone)]
pub struct EnvRenderEntity {
    pub targetname: String,
    pub target: String,
    pub rendermode: u32,
    pub renderamt: u32,
}

/// Spatial or ambient audio entity (`ambient_generic`).
#[derive(Component, Debug, Clone)]
pub struct AmbientAudioEntity {
    pub targetname: String,
    pub message: String,
    pub is_looping: bool,
    pub is_playing: bool,
    pub starts_active: bool,
    /// `None` for map-wide (`everywhere`) playback, `Some(scale)` for spatial attenuation.
    pub spatial_scale: Option<f32>,
    pub volume: f32,
    pub player_entity: Option<Entity>,
    pub position: Vec3,
}

pub(super) fn spawn_ambient_player(
    commands: &mut Commands,
    handle: Handle<AudioSource>,
    is_looping: bool,
    spatial_scale: Option<f32>,
    volume: f32,
    position: Vec3,
) -> Entity {
    let mut settings = if is_looping {
        PlaybackSettings::LOOP
    } else {
        PlaybackSettings::DESPAWN
    }
    .with_volume(bevy::audio::Volume::new(volume));
    if let Some(scale) = spatial_scale {
        settings = settings
            .with_spatial(true)
            .with_spatial_scale(bevy::audio::SpatialScale::new(scale));
    }
    commands
        .spawn((
            AudioPlayer::new(handle),
            settings,
            Transform::from_translation(position),
        ))
        .id()
}

/// Gib and particle shooter entity (`env_shooter`).
#[derive(Component, Debug, Clone)]
pub struct EnvShooterEntity {
    pub targetname: String,
    pub shootmodel: String,
    pub gibs: u32,
    pub variance: f32,
    pub velocity: f32,
    pub origin: Vec3,
}

/// Active flying gib particle (e.g. chicken feather, shard).
#[derive(Component, Debug, Clone)]
pub struct GibParticle {
    pub velocity: Vec3,
    pub angular_velocity: Vec3,
    pub lifetime: f32,
    pub max_lifetime: f32,
    pub bounce_count: u8,
    pub play_bounce_sound: bool,
    pub is_metal: bool,
    pub on_ground: bool,
}

/// Teleport volume entity (`trigger_teleport`).
#[derive(Component, Debug, Clone)]
pub struct TriggerTeleportEntity {
    pub target: String,
    pub bmin: Vec3,
    pub bmax: Vec3,
}

/// Teleport target landmark (`info_teleport_destination`).
#[derive(Component, Debug, Clone)]
pub struct TeleportDestinationEntity {
    pub targetname: String,
    pub origin_gs: [f32; 3],
    pub yaw_deg: f32,
}

/// Interactive wall/console button (`func_button`).
#[derive(Component, Debug, Clone)]
pub struct ButtonEntity {
    pub model: String,
    pub target: String,
    pub targetname: String,
    pub speed: f32,
    pub wait: f32,
    pub move_dir: Vec3,
    pub move_distance: f32,
    pub bmin: Vec3,
    pub bmax: Vec3,
    pub base_gs_origin: [f32; 3],
    pub base_gs_mins: [f32; 3],
    pub base_gs_maxs: [f32; 3],
    pub press_sound: String,
    pub is_pressed: bool,
    pub progress: f32,
    pub wait_timer: f32,
}

/// Vertical moving platform / elevator (`func_plat`).
#[derive(Component, Debug, Clone)]
pub struct PlatEntity {
    pub model: String,
    pub targetname: String,
    pub speed: f32,
    pub height: f32,
    pub bmin: Vec3,
    pub bmax: Vec3,
    pub base_gs_origin: [f32; 3],
    pub base_gs_mins: [f32; 3],
    pub base_gs_maxs: [f32; 3],
    pub progress: f32,
    pub state: DoorState,
    pub wait_timer: f32,
}

pub struct EntityRuntimePlugin;

impl Plugin for EntityRuntimePlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<goldsrc_server_cstrike::CsServerPlugin>() {
            app.add_plugins(goldsrc_server_cstrike::CsServerPlugin);
        }
        app.add_systems(
            Update,
            (
                handle_fire_target_events,
                handle_fire_target_breakables_system,
                handle_break_entity_events,
                update_gib_particles_system,
                update_doors_system,
                update_buttons_system,
                update_plats_system,
                interact_door_system,
                update_explosion_flashes_system,
                update_explosion_fireballs_system,
                update_explosion_smokes_system,
                update_triggers_system,
                update_defuse_kit_pickups_system,
                handle_round_reset_entities_system,
            ),
        );
    }
}

pub(super) fn parse_bsp_movedir(angles_str: &str) -> Vec3 {
    if angles_str == "-1" || angles_str == "-1 0 0" {
        Vec3::Y
    } else if angles_str == "-2" || angles_str == "-2 0 0" {
        Vec3::NEG_Y
    } else {
        let yaw = angles_str
            .split_whitespace()
            .next()
            .and_then(|s| s.parse::<f32>().ok())
            .unwrap_or(0.0);
        let rad = yaw.to_radians();
        Vec3::new(rad.cos(), 0.0, -rad.sin())
    }
}

#[derive(Default)]
pub(super) struct BspEntityKv<'a> {
    pub classname: &'a str,
    pub target: &'a str,
    pub targetname: &'a str,
    pub model_str: &'a str,
    pub origin_str: &'a str,
    pub message_str: &'a str,
    pub health_str: &'a str,
    pub material_str: &'a str,
    pub rendermode_str: &'a str,
    pub renderfx_str: &'a str,
    pub renderamt_str: &'a str,
    pub rendercolor_str: &'a str,
    pub scale_str: &'a str,
    pub shootmodel_str: &'a str,
    pub gibs_str: &'a str,
    pub variance_str: &'a str,
    pub velocity_str: &'a str,
    pub spawnflags_str: &'a str,
    pub explodemagnitude_str: &'a str,
    pub speed_str: &'a str,
    pub wait_str: &'a str,
    pub movesnd_str: &'a str,
    pub stopsnd_str: &'a str,
    pub distance_str: &'a str,
    pub lip_str: &'a str,
    pub angles_str: &'a str,
    pub dmg_str: &'a str,
    pub buying_str: &'a str,
    pub height_str: &'a str,
}

impl<'a> BspEntityKv<'a> {
    pub fn parse(block: &'a str) -> Self {
        let mut kv = Self::default();
        for line in block.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with('"') {
                let parts: Vec<&str> = trimmed.split('"').collect();
                if parts.len() >= 4 {
                    match parts[1] {
                        "classname" => kv.classname = parts[3],
                        "target" => kv.target = parts[3],
                        "targetname" => kv.targetname = parts[3],
                        "model" => kv.model_str = parts[3],
                        "origin" => kv.origin_str = parts[3],
                        "message" => kv.message_str = parts[3],
                        "health" => kv.health_str = parts[3],
                        "material" => kv.material_str = parts[3],
                        "rendermode" => kv.rendermode_str = parts[3],
                        "renderfx" => kv.renderfx_str = parts[3],
                        "renderamt" => kv.renderamt_str = parts[3],
                        "rendercolor" => kv.rendercolor_str = parts[3],
                        "scale" => kv.scale_str = parts[3],
                        "shootmodel" => kv.shootmodel_str = parts[3],
                        "m_iGibs" => kv.gibs_str = parts[3],
                        "m_flVariance" => kv.variance_str = parts[3],
                        "m_flVelocity" => kv.velocity_str = parts[3],
                        "spawnflags" => kv.spawnflags_str = parts[3],
                        "explodemagnitude" => kv.explodemagnitude_str = parts[3],
                        "speed" => kv.speed_str = parts[3],
                        "wait" => kv.wait_str = parts[3],
                        "movesnd" => kv.movesnd_str = parts[3],
                        "stopsnd" => kv.stopsnd_str = parts[3],
                        "distance" => kv.distance_str = parts[3],
                        "lip" => kv.lip_str = parts[3],
                        "dmg" => kv.dmg_str = parts[3],
                        "buying" => kv.buying_str = parts[3],
                        "height" => kv.height_str = parts[3],
                        "angle" | "angles" if kv.angles_str.is_empty() => {
                            kv.angles_str = parts[3];
                        }
                        _ => {}
                    }
                }
            }
        }
        kv
    }
}

/// Extracts raw GoldSrc `(mins, maxs, origin)` for a BSP submodel brush entity.
pub(super) fn get_submodel_raw_gs(
    model_str: &str,
    collision_res: Option<&Res<crate::player::LevelCollisionResource>>,
) -> ([f32; 3], [f32; 3], [f32; 3]) {
    if let Some(sub_num_str) = model_str.strip_prefix('*')
        && let Ok(sub_num) = sub_num_str.parse::<usize>()
        && let Some(col_res) = collision_res
        && let Some(ref col_model) = col_res.model
        && let Some(ent) = col_model
            .brush_entities
            .iter()
            .find(|e| e.model_index == sub_num)
    {
        return (ent.mins, ent.maxs, ent.origin);
    }
    ([0.0; 3], [0.0; 3], [0.0; 3])
}

/// Helper extracting exact world bounds for any BSP submodel brush entity from `CollisionModel`.
pub(super) fn get_submodel_bounds(
    model_str: &str,
    fallback_origin: Vec3,
    collision_res: Option<&Res<crate::player::LevelCollisionResource>>,
) -> (Vec3, Vec3) {
    if let Some(sub_num_str) = model_str.strip_prefix('*')
        && let Ok(sub_num) = sub_num_str.parse::<usize>()
        && let Some(col_res) = collision_res
        && let Some(ref col_model) = col_res.model
        && let Some(ent) = col_model
            .brush_entities
            .iter()
            .find(|e| e.model_index == sub_num)
    {
        // Exact GoldSrc bounds from BSP submodel:
        // Bevy X = GS X, Bevy Y = GS Z, Bevy Z = -GS Y
        let bmin = Vec3::new(ent.mins[0], ent.mins[2], -ent.maxs[1]);
        let bmax = Vec3::new(ent.maxs[0], ent.maxs[2], -ent.mins[1]);
        return (bmin, bmax);
    }

    get_submodel_bounds_or_fallback(model_str, fallback_origin)
}

/// Helper mapping known cs_italy breakable brush submodels to exact Bevy world bounds.
fn get_submodel_bounds_or_fallback(model_str: &str, fallback_origin: Vec3) -> (Vec3, Vec3) {
    // Exact GoldSrc bounds from cs_italy.bsp:
    // Bevy X = GS X, Bevy Y = GS Z, Bevy Z = -GS Y
    match model_str {
        "*39" => (
            // Bottle 2: GS X: [-578, -558], Y: [617, 637], Z: [46, 62]
            Vec3::new(-578.0, 46.0, -637.0),
            Vec3::new(-558.0, 62.0, -617.0),
        ),
        "*40" => (
            // Bottle 1: GS X: [-570, -550], Y: [587, 607], Z: [46, 62]
            Vec3::new(-570.0, 46.0, -607.0),
            Vec3::new(-550.0, 62.0, -587.0),
        ),
        "*63" => (
            // Chicken 2: GS X: [1016, 1032], Y: [-72, -56], Z: [-152, -128]
            Vec3::new(1016.0, -152.0, 56.0),
            Vec3::new(1032.0, -128.0, 72.0),
        ),
        "*65" => (
            // Radio: GS X: [967, 1023], Y: [2306, 2362], Z: [128, 192]
            Vec3::new(967.0, 128.0, -2362.0),
            Vec3::new(1023.0, 192.0, -2306.0),
        ),
        "*66" => (
            // Chicken 1: GS X: [176, 192], Y: [-544, -528], Z: [-152, -128]
            Vec3::new(176.0, -152.0, 528.0),
            Vec3::new(192.0, -128.0, 544.0),
        ),
        _ => (
            fallback_origin - Vec3::splat(16.0),
            fallback_origin + Vec3::splat(16.0),
        ),
    }
}

/// Advances explosion flash light decay and despawns when expired.
pub fn update_explosion_flashes_system(
    mut commands: Commands,
    time: Res<Time>,
    mut query: Query<(Entity, &mut ExplosionFlash, &mut PointLight)>,
) {
    let dt = time.delta_secs();
    for (entity, mut flash, mut light) in &mut query {
        flash.lifetime += dt;
        if flash.lifetime >= flash.max_lifetime {
            commands.entity(entity).despawn();
        } else {
            let frac = 1.0 - (flash.lifetime / flash.max_lifetime);
            light.intensity = flash.initial_intensity * frac;
        }
    }
}

/// Advances explosion fireball expansion and emissive color fade.
pub fn update_explosion_fireballs_system(
    mut commands: Commands,
    time: Res<Time>,
    mut fireballs: Query<(
        Entity,
        &mut ExplosionFireball,
        &mut Transform,
        &MeshMaterial3d<StandardMaterial>,
    )>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }

    for (entity, mut fb, mut transform, mat_handle) in &mut fireballs {
        fb.lifetime += dt;
        if fb.lifetime >= fb.max_lifetime {
            commands.entity(entity).despawn();
        } else {
            let t = fb.lifetime / fb.max_lifetime;
            let current_scale = fb.start_scale + (fb.end_scale - fb.start_scale) * t.sqrt();
            transform.scale = Vec3::splat(current_scale);
            if let Some(mat) = materials.get_mut(mat_handle.0.id()) {
                let intensity = ((1.0 - t) * 6.0).max(0.0);
                mat.emissive = LinearRgba::new(intensity, intensity * 0.4, intensity * 0.05, 1.0);
                mat.base_color = Color::srgba(1.0, 0.45, 0.1, (1.0 - t).max(0.0));
            }
        }
    }
}

/// Advances explosion smoke particle drift, expansion, and alpha fade.
pub fn update_explosion_smokes_system(
    mut commands: Commands,
    time: Res<Time>,
    mut smokes: Query<(
        Entity,
        &mut ExplosionSmokeParticle,
        &mut Transform,
        &MeshMaterial3d<StandardMaterial>,
    )>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }

    for (entity, mut smoke, mut transform, mat_handle) in &mut smokes {
        smoke.lifetime += dt;
        if smoke.lifetime >= smoke.max_lifetime {
            commands.entity(entity).despawn();
        } else {
            let t = smoke.lifetime / smoke.max_lifetime;
            transform.translation += smoke.velocity * dt;
            smoke.velocity.y += 18.0 * dt;
            let current_scale = smoke.start_scale + (smoke.end_scale - smoke.start_scale) * t;
            transform.scale = Vec3::splat(current_scale);
            if let Some(mat) = materials.get_mut(mat_handle.0.id()) {
                let alpha = ((1.0 - t) * 0.6).max(0.0);
                mat.base_color = Color::srgba(0.2, 0.18, 0.17, alpha);
            }
        }
    }
}
