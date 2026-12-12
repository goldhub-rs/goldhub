use bevy::prelude::*;

use crate::audio::{GameSearchPaths, GoldSrcAudioBank};
use crate::studio::world_entity::BspEntitiesLump;

use super::doors::spawn_door_entity;
use super::{
    AmbientAudioEntity, BombMapParams, BombTargetPointEntity, BombTargetZoneEntity,
    BreakableEntity, BreakableMaterial, BspEntityKv, ButtonEntity, BuyZoneEntity, DefuseKitPickup,
    DoorState, EnvRenderEntity, EnvShooterEntity, EscapeZoneEntity, HostageRescueZoneEntity,
    PlatEntity, ScenarioMapData, TeleportDestinationEntity, TriggerHurtEntity,
    TriggerMultipleEntity, TriggerOnceEntity, TriggerPushEntity, TriggerTeleportEntity,
    VipSafetyZoneEntity, get_submodel_bounds, get_submodel_raw_gs, parse_bsp_movedir,
    spawn_ambient_player,
};

/// Spawns interactive entities from the active BSP entity lump.
#[allow(
    clippy::too_many_lines,
    clippy::cognitive_complexity,
    clippy::too_many_arguments
)]
pub fn spawn_bsp_interactive_entities(
    mut commands: Commands,
    entities_res: Option<Res<BspEntitiesLump>>,
    collision_res: Option<Res<crate::player::LevelCollisionResource>>,
    mut scenario_data: ResMut<ScenarioMapData>,
    search_paths: Res<GameSearchPaths>,
    mut audio_bank: ResMut<GoldSrcAudioBank>,
    mut audio_sources: ResMut<Assets<AudioSource>>,
    mut sprite_store: ResMut<crate::sprite::SpriteStore>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut glow_materials: ResMut<Assets<crate::sprite::GlowMaterial>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let Some(ref entities_lump) = entities_res else {
        return;
    };
    let Ok(entities_str) = std::str::from_utf8(&entities_lump.0) else {
        return;
    };
    *scenario_data = ScenarioMapData::default();

    for block in entities_str.split('}') {
        let kv = BspEntityKv::parse(block);
        if kv.classname.is_empty() {
            continue;
        }

        // Parse optional origin
        let mut gx = 0.0f32;
        let mut gy = 0.0f32;
        let mut gz = 0.0f32;
        if !kv.origin_str.is_empty() {
            let mut coords = kv.origin_str.split_whitespace();
            if let (Some(x), Some(y), Some(z)) = (coords.next(), coords.next(), coords.next()) {
                gx = x.parse::<f32>().unwrap_or(0.0);
                gy = y.parse::<f32>().unwrap_or(0.0);
                gz = z.parse::<f32>().unwrap_or(0.0);
            }
        }
        let bevy_origin = Vec3::new(gx, gz, -gy);

        match kv.classname {
            "info_player_start" | "info_player_deathmatch" | "info_vip_start" => {
                let yaw = kv
                    .angles_str
                    .split_whitespace()
                    .nth(1)
                    .or_else(|| kv.angles_str.split_whitespace().next())
                    .and_then(|s| s.parse::<f32>().ok())
                    .unwrap_or(0.0);
                let pt = ([gx, gy, gz + 36.0], yaw);
                if kv.classname == "info_player_start" {
                    scenario_data.ct_spawns.push(pt);
                } else if kv.classname == "info_player_deathmatch" {
                    scenario_data.t_spawns.push(pt);
                } else {
                    scenario_data.vip_spawn = Some(pt);
                }
            }
            "hostage_entity" | "monster_scientist" => {
                if kv.classname == "hostage_entity" {
                    scenario_data.hostage_count += 1;
                }
            }
            "item_thighpack" => {
                commands.spawn(DefuseKitPickup {
                    origin: bevy_origin,
                    collected: false,
                });
            }
            "func_breakable" => {
                let health = kv.health_str.parse::<f32>().unwrap_or(1.0).max(1.0);
                let mat_id = kv.material_str.parse::<u32>().unwrap_or(0);
                let material = BreakableMaterial::from_u32(mat_id);
                let rendermode = kv.rendermode_str.parse::<u32>().unwrap_or(0);
                let explodemagnitude = kv.explodemagnitude_str.parse::<u32>().unwrap_or(0);
                let spawnflags = kv.spawnflags_str.parse::<u32>().unwrap_or(0);
                let trigger_only = (spawnflags & 1) != 0;

                // Submodel bounds derived directly from BSP CollisionModel brush_entities
                let (bmin, bmax) = if kv.model_str.starts_with('*') {
                    get_submodel_bounds(kv.model_str, bevy_origin, collision_res.as_ref())
                } else {
                    (
                        bevy_origin - Vec3::splat(16.0),
                        bevy_origin + Vec3::splat(16.0),
                    )
                };

                commands.spawn((
                    BreakableEntity {
                        health,
                        max_health: health,
                        material,
                        rendermode,
                        explodemagnitude,
                        model: kv.model_str.to_string(),
                        target: kv.target.to_string(),
                        targetname: kv.targetname.to_string(),
                        bmin,
                        bmax,
                        is_broken: false,
                        trigger_only,
                    },
                    Transform::from_translation((bmin + bmax) * 0.5),
                    Visibility::default(),
                ));

                tracing::info!(
                    model = kv.model_str,
                    target = kv.target,
                    health = health,
                    explodemagnitude = explodemagnitude,
                    "Spawned func_breakable entity"
                );
            }
            "func_door" | "func_door_rotating" => {
                spawn_door_entity(&mut commands, &kv, bevy_origin, collision_res.as_ref());
            }
            "env_render" => {
                let rendermode = kv.rendermode_str.parse::<u32>().unwrap_or(0);
                let renderamt = kv.renderamt_str.parse::<u32>().unwrap_or(0);
                commands.spawn(EnvRenderEntity {
                    targetname: kv.targetname.to_string(),
                    target: kv.target.to_string(),
                    rendermode,
                    renderamt,
                });
            }
            "ambient_generic" => {
                if !kv.message_str.is_empty() {
                    let spawnflags = kv.spawnflags_str.parse::<u32>().unwrap_or(0);
                    let is_everywhere = (spawnflags & 1) != 0;
                    let is_small_radius = (spawnflags & 2) != 0;
                    let is_large_radius = (spawnflags & 8) != 0;
                    let is_start_off = (spawnflags & 16) != 0;
                    let is_not_looping = (spawnflags & 32) != 0;
                    let is_looping = !is_not_looping;

                    let vol =
                        (kv.health_str.parse::<f32>().unwrap_or(10.0) / 10.0).clamp(0.15, 1.0);
                    let starts_active = !is_start_off && !is_not_looping;
                    // GoldSrc ATTN_IDLE (500u), ATTN_STATIC (800u), ATTN_NORM (1250u)
                    let spatial_scale = if is_everywhere {
                        None
                    } else if is_small_radius {
                        Some(1.0 / 32.0)
                    } else if is_large_radius {
                        Some(1.0 / 96.0)
                    } else {
                        Some(1.0 / 56.0)
                    };

                    let mut player_entity = None;
                    let is_playing = starts_active;

                    if is_playing
                        && let Some(handle) = audio_bank.get_or_load_sound(
                            kv.message_str,
                            &search_paths.dirs,
                            &mut audio_sources,
                        )
                    {
                        let p = spawn_ambient_player(
                            &mut commands,
                            handle,
                            is_looping,
                            spatial_scale,
                            vol,
                            bevy_origin,
                        );
                        player_entity = Some(p);
                        tracing::info!(
                            message = kv.message_str,
                            pos = ?bevy_origin,
                            is_looping,
                            "Spawned active ambient_generic loop"
                        );
                    }

                    commands.spawn(AmbientAudioEntity {
                        targetname: kv.targetname.to_string(),
                        message: kv.message_str.to_string(),
                        is_looping,
                        is_playing,
                        starts_active,
                        spatial_scale,
                        volume: vol,
                        player_entity,
                        position: bevy_origin,
                    });
                }
            }
            "env_glow" => {
                let mut rgb = [255u8; 3];
                if !kv.rendercolor_str.is_empty() {
                    let mut parts = kv.rendercolor_str.split_whitespace();
                    if let (Some(rs), Some(gs), Some(bs)) =
                        (parts.next(), parts.next(), parts.next())
                    {
                        rgb[0] = rs.parse::<u8>().unwrap_or(255);
                        rgb[1] = gs.parse::<u8>().unwrap_or(255);
                        rgb[2] = bs.parse::<u8>().unwrap_or(255);
                    }
                }
                let amt = kv.renderamt_str.parse::<u8>().unwrap_or(150);
                let glow_scale = kv.scale_str.parse::<f32>().unwrap_or(1.0);
                let renderfx = kv.renderfx_str.parse::<u32>().unwrap_or(0);
                crate::sprite::spawn_env_glow_sprite(
                    &mut commands,
                    bevy_origin,
                    kv.model_str,
                    rgb,
                    amt,
                    glow_scale,
                    renderfx,
                    &mut sprite_store,
                    &search_paths,
                    &mut images,
                    &mut materials,
                    &mut glow_materials,
                    &mut meshes,
                );
            }
            "env_shooter" => {
                let gibs = kv.gibs_str.parse::<u32>().unwrap_or(10).max(1);
                let variance = kv.variance_str.parse::<f32>().unwrap_or(5.0);
                let velocity = kv.velocity_str.parse::<f32>().unwrap_or(100.0);
                commands.spawn(EnvShooterEntity {
                    targetname: kv.targetname.to_string(),
                    shootmodel: kv.shootmodel_str.to_string(),
                    gibs,
                    variance,
                    velocity,
                    origin: bevy_origin,
                });
            }
            "func_hostage_rescue" | "info_hostage_rescue" => {
                let (bmin, bmax) = if kv.model_str.starts_with('*') {
                    get_submodel_bounds(kv.model_str, bevy_origin, collision_res.as_ref())
                } else {
                    (
                        bevy_origin - Vec3::splat(256.0),
                        bevy_origin + Vec3::splat(256.0),
                    )
                };
                if kv.classname == "func_hostage_rescue" {
                    scenario_data.has_rescue_zone = true;
                }
                commands.spawn((
                    HostageRescueZoneEntity { bmin, bmax },
                    Transform::from_translation((bmin + bmax) * 0.5),
                    Visibility::default(),
                ));
                tracing::info!(classname = kv.classname, "Spawned Hostage Rescue Zone");
            }
            "trigger_multiple" => {
                let wait = kv.wait_str.parse::<f32>().unwrap_or(0.2);
                let (bmin, bmax) =
                    get_submodel_bounds(kv.model_str, bevy_origin, collision_res.as_ref());
                commands.spawn(TriggerMultipleEntity {
                    target: kv.target.to_string(),
                    wait,
                    next_trigger_time: 0.0,
                    bmin,
                    bmax,
                });
            }
            "trigger_once" => {
                let (bmin, bmax) =
                    get_submodel_bounds(kv.model_str, bevy_origin, collision_res.as_ref());
                commands.spawn(TriggerOnceEntity {
                    target: kv.target.to_string(),
                    triggered: false,
                    bmin,
                    bmax,
                });
            }
            "func_vip_safetyzone" => {
                let (bmin, bmax) =
                    get_submodel_bounds(kv.model_str, bevy_origin, collision_res.as_ref());
                scenario_data.has_vip_safety_zone = true;
                commands.spawn(VipSafetyZoneEntity { bmin, bmax });
            }
            "func_escapezone" => {
                let (bmin, bmax) =
                    get_submodel_bounds(kv.model_str, bevy_origin, collision_res.as_ref());
                scenario_data.has_escape_zone = true;
                commands.spawn(EscapeZoneEntity { bmin, bmax });
            }
            "trigger_push" => {
                let speed = kv.speed_str.parse::<f32>().unwrap_or(100.0).max(10.0);
                let (bmin, bmax) =
                    get_submodel_bounds(kv.model_str, bevy_origin, collision_res.as_ref());
                let yaw = kv
                    .angles_str
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse::<f32>().ok())
                    .unwrap_or(0.0);
                let rad = yaw.to_radians();
                let dir = Vec3::new(rad.cos(), 0.0, -rad.sin());
                commands.spawn(TriggerPushEntity {
                    speed,
                    dir,
                    bmin,
                    bmax,
                });
                tracing::info!(speed = speed, "Spawned trigger_push entity");
            }
            "trigger_hurt" => {
                let dmg = kv
                    .health_str
                    .parse::<f32>()
                    .or_else(|_| kv.dmg_str.parse::<f32>())
                    .unwrap_or(10.0)
                    .max(1.0);
                let (bmin, bmax) =
                    get_submodel_bounds(kv.model_str, bevy_origin, collision_res.as_ref());
                commands.spawn(TriggerHurtEntity {
                    dmg,
                    bmin,
                    bmax,
                    next_dmg_time: 0.0,
                });
                tracing::info!(dmg = dmg, "Spawned trigger_hurt entity");
            }
            "info_teleport_destination" => {
                let yaw_deg = kv
                    .angles_str
                    .split_whitespace()
                    .nth(1)
                    .or_else(|| kv.angles_str.split_whitespace().next())
                    .and_then(|s| s.parse::<f32>().ok())
                    .unwrap_or(0.0);
                commands.spawn(TeleportDestinationEntity {
                    targetname: kv.targetname.to_string(),
                    origin_gs: [gx, gy, gz + 36.0],
                    yaw_deg,
                });
            }
            "trigger_teleport" => {
                let (bmin, bmax) =
                    get_submodel_bounds(kv.model_str, bevy_origin, collision_res.as_ref());
                commands.spawn(TriggerTeleportEntity {
                    target: kv.target.to_string(),
                    bmin,
                    bmax,
                });
            }
            "func_button" => {
                let (bmin, bmax) =
                    get_submodel_bounds(kv.model_str, bevy_origin, collision_res.as_ref());
                let (base_gs_mins, base_gs_maxs, base_gs_origin) =
                    get_submodel_raw_gs(kv.model_str, collision_res.as_ref());
                let speed = kv.speed_str.parse::<f32>().unwrap_or(40.0).max(1.0);
                let wait = kv.wait_str.parse::<f32>().unwrap_or(1.0);
                let lip = kv.lip_str.parse::<f32>().unwrap_or(4.0);
                let move_dir = parse_bsp_movedir(kv.angles_str);
                let size = bmax - bmin;
                let move_distance = (size.x * move_dir.x.abs()
                    + size.y * move_dir.y.abs()
                    + size.z * move_dir.z.abs()
                    - lip)
                    .max(2.0);
                commands.spawn(ButtonEntity {
                    model: kv.model_str.to_string(),
                    target: kv.target.to_string(),
                    targetname: kv.targetname.to_string(),
                    speed,
                    wait,
                    move_dir,
                    move_distance,
                    bmin,
                    bmax,
                    base_gs_origin,
                    base_gs_mins,
                    base_gs_maxs,
                    press_sound: "buttons/button9.wav".to_string(),
                    is_pressed: false,
                    progress: 0.0,
                    wait_timer: 0.0,
                });
            }
            "func_plat" => {
                let (bmin, bmax) =
                    get_submodel_bounds(kv.model_str, bevy_origin, collision_res.as_ref());
                let (base_gs_mins, base_gs_maxs, base_gs_origin) =
                    get_submodel_raw_gs(kv.model_str, collision_res.as_ref());
                let speed = kv.speed_str.parse::<f32>().unwrap_or(150.0).max(1.0);
                let lip = kv.lip_str.parse::<f32>().unwrap_or(8.0);
                let height = kv
                    .height_str
                    .parse::<f32>()
                    .unwrap_or_else(|_| (bmax.y - bmin.y - lip).max(16.0));
                commands.spawn(PlatEntity {
                    model: kv.model_str.to_string(),
                    targetname: kv.targetname.to_string(),
                    speed,
                    height,
                    bmin,
                    bmax,
                    base_gs_origin,
                    base_gs_mins,
                    base_gs_maxs,
                    progress: 0.0,
                    state: DoorState::Closed,
                    wait_timer: 0.0,
                });
            }
            "func_buyzone" => {
                let (bmin, bmax) =
                    get_submodel_bounds(kv.model_str, bevy_origin, collision_res.as_ref());
                scenario_data.has_buy_zone = true;
                commands.spawn(BuyZoneEntity { bmin, bmax });
                tracing::info!("Spawned func_buyzone entity");
            }
            "func_bomb_target" => {
                let (bmin, bmax) =
                    get_submodel_bounds(kv.model_str, bevy_origin, collision_res.as_ref());
                scenario_data.has_bomb_target = true;
                scenario_data.has_bomb_zone = true;
                commands.spawn(BombTargetZoneEntity { bmin, bmax });
                tracing::info!(?bmin, ?bmax, "Spawned func_bomb_target bombsite volume");
            }
            "info_bomb_target" => {
                scenario_data.has_bomb_target = true;
                commands.spawn(BombTargetPointEntity {
                    origin: bevy_origin,
                    radius: 256.0,
                });
                tracing::info!(?bevy_origin, "Spawned info_bomb_target bombsite point");
            }
            "info_map_parameters" => {
                let mut radius = 500.0f32;
                let buying = kv.buying_str.parse::<u32>().unwrap_or(0);
                for line in block.lines() {
                    let trimmed = line.trim();
                    if let Some(rest) = trimmed.strip_prefix("\"bombradius\"") {
                        let val_str = rest.trim().trim_matches('"');
                        if let Ok(r) = val_str.parse::<f32>() {
                            radius = r.clamp(80.0, 2048.0);
                        }
                    }
                }
                commands.insert_resource(BombMapParams {
                    bomb_radius: radius,
                    ct_cant_buy: buying == 2 || buying == 3,
                    t_cant_buy: buying == 1 || buying == 3,
                    ..Default::default()
                });
                tracing::info!(bomb_radius = radius, buying, "Loaded info_map_parameters");
            }
            _ => {}
        }
    }
}
