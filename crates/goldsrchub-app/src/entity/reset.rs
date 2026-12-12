use bevy::prelude::*;

use crate::audio::{GameSearchPaths, GoldSrcAudioBank};
use crate::studio::world_entity::WorldStudioEntity;

use super::doors::compute_door_pose;
use super::{
    AmbientAudioEntity, BreakableEntity, BspSubmodelMesh, ButtonEntity, DefuseKitPickup,
    DoorEntity, DoorState, GibParticle, PlatEntity, RoundResetEvent, ScenarioMapData,
    TriggerOnceEntity, spawn_ambient_player,
};

/// SystemParam bundle grouping round-reset queries and asset stores to respect Bevy's 16-param cap.
#[derive(bevy::ecs::system::SystemParam)]
#[allow(clippy::type_complexity)]
pub struct RoundResetEntityParams<'w, 's> {
    pub scenario_map: Option<ResMut<'w, ScenarioMapData>>,
    pub meshes: ResMut<'w, Assets<Mesh>>,
    pub materials: ResMut<'w, Assets<StandardMaterial>>,
    pub decals_q: Query<'w, 's, (Entity, &'static crate::sprite::BulletHoleDecal)>,
    pub gibs_q: Query<'w, 's, Entity, With<GibParticle>>,
    pub smoke_q: Query<
        'w,
        's,
        (
            Entity,
            Option<&'static crate::sprite::OwnedParticleMaterial>,
        ),
        With<crate::sprite::SmokeBillboardParticle>,
    >,
    pub studio_props_q: Query<
        'w,
        's,
        (
            &'static WorldStudioEntity,
            &'static mut Visibility,
            &'static mut crate::studio::world_entity::EntityCollisionBounds,
        ),
        (
            Without<BspSubmodelMesh>,
            Without<crate::studio::world_entity::HostageEntity>,
        ),
    >,
}

/// SystemParam bundle grouping round-reset ambient audio queries and assets.
#[derive(bevy::ecs::system::SystemParam)]
pub struct RoundResetAudioParams<'w, 's> {
    pub ambient_q: Query<'w, 's, &'static mut AmbientAudioEntity>,
    pub sinks: Query<'w, 's, &'static mut AudioSink>,
    pub search_paths: Option<Res<'w, GameSearchPaths>>,
    pub audio_bank: Option<ResMut<'w, GoldSrcAudioBank>>,
    pub audio_sources: Option<ResMut<'w, Assets<AudioSource>>>,
    pub collision_res: Option<ResMut<'w, crate::player::LevelCollisionResource>>,
}

/// Executes ReGameDLL `CleanUpMap` for breakables, doors, decals, gibs, smoke, and triggers on `RoundResetEvent`.
#[allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    clippy::type_complexity
)]
pub fn handle_round_reset_entities_system(
    mut commands: Commands,
    mut events: EventReader<RoundResetEvent>,
    mut breakables: Query<&mut BreakableEntity>,
    mut submodels: Query<
        (&BspSubmodelMesh, &mut Visibility, &mut Transform),
        (
            Without<DoorEntity>,
            Without<crate::player::PlayerController>,
        ),
    >,
    mut doors: Query<&mut DoorEntity>,
    mut buttons: Query<&mut ButtonEntity>,
    mut plats: Query<&mut PlatEntity>,
    mut triggers_once: Query<&mut TriggerOnceEntity>,
    mut pickups: Query<&mut DefuseKitPickup>,
    mut p_fx: RoundResetEntityParams,
    mut p_audio: RoundResetAudioParams,
) {
    let mut triggered = false;
    for _ in events.read() {
        triggered = true;
    }
    if !triggered {
        return;
    }
    if let Some(ref mut map_data) = p_fx.scenario_map {
        map_data.hostages_rescued = 0;
        map_data.bomb_defused = false;
        map_data.bomb_exploded = false;
    }

    // 1. Restore all breakables (`func_breakable`: health, visibility, SOLID_BSP collision)
    for mut b in &mut breakables {
        b.health = b.max_health;
        b.is_broken = false;
        if !b.model.is_empty() {
            for (sub, mut vis, _) in &mut submodels {
                if sub.model == b.model {
                    *vis = Visibility::Inherited;
                }
            }
            if let Some(ref mut col_res) = p_audio.collision_res
                && let Some(ref mut col_model) = col_res.model
                && let Some(sub_idx_str) = b.model.strip_prefix('*')
                && let Ok(sub_idx) = sub_idx_str.parse::<usize>()
            {
                for ent in &mut col_model.brush_entities {
                    if ent.model_index == sub_idx {
                        ent.solid = goldsrc_formats::ir::SOLID_BSP;
                    }
                }
            }
        }
    }

    // 2. Reset doors to closed/initial pose
    for mut door in &mut doors {
        door.state = DoorState::Closed;
        door.current_progress = 0.0;
        door.wait_timer = 0.0;
        door.blocked_cooldown = 0.0;
        door.touch_cooldown = 0.0;
        let (vis_pos, vis_rot) = compute_door_pose(&door, 0.0);
        for (sub, _, mut tf) in &mut submodels {
            if sub.model == door.model {
                tf.translation = vis_pos;
                tf.rotation = vis_rot;
            }
        }
        if let Some(ref mut col_res) = p_audio.collision_res
            && let Some(ref mut col_model) = col_res.model
            && let Some(sub_idx_str) = door.model.strip_prefix('*')
            && let Ok(sub_idx) = sub_idx_str.parse::<usize>()
        {
            for ent in &mut col_model.brush_entities {
                if ent.model_index == sub_idx {
                    ent.solid = if door.passable {
                        goldsrc_formats::ir::SOLID_NOT
                    } else {
                        goldsrc_formats::ir::SOLID_BSP
                    };
                    ent.angles = [0.0; 3];
                    ent.origin = door.base_gs_origin;
                    ent.mins = door.base_gs_mins;
                    ent.maxs = door.base_gs_maxs;
                }
            }
        }
    }

    for mut btn in &mut buttons {
        btn.is_pressed = false;
        btn.progress = 0.0;
        btn.wait_timer = 0.0;
        for (sub, _, mut tf) in &mut submodels {
            if sub.model == btn.model {
                tf.translation = Vec3::ZERO;
                tf.rotation = Quat::IDENTITY;
            }
        }
    }
    for mut plat in &mut plats {
        plat.state = DoorState::Closed;
        plat.progress = 0.0;
        plat.wait_timer = 0.0;
        for (sub, _, mut tf) in &mut submodels {
            if sub.model == plat.model {
                tf.translation = Vec3::ZERO;
                tf.rotation = Quat::IDENTITY;
            }
        }
    }

    // 3. Reset one-shot triggers & item pickups, despawn transient round FX (decals, gibs, smoke)
    for mut once in &mut triggers_once {
        once.triggered = false;
    }
    for mut p in &mut pickups {
        p.collected = false;
    }
    for (e, decal) in &p_fx.decals_q {
        crate::sprite::despawn_decal_entity(&mut commands, Some(&mut p_fx.meshes), e, decal);
    }
    for e in &p_fx.gibs_q {
        commands.entity(e).despawn_recursive();
    }
    for (e, owned_mat) in &p_fx.smoke_q {
        if let Some(owned) = owned_mat {
            p_fx.materials.remove(&owned.0);
        }
        commands.entity(e).despawn_recursive();
    }

    // 4. Restore env_render-hidden studio props (e.g. cs_italy chickens, bottles) and looping ambient audio
    for (studio_ent, mut vis, mut bounds) in &mut p_fx.studio_props_q {
        *vis = Visibility::Inherited;
        bounds.mins = studio_ent.home_mins;
        bounds.maxs = studio_ent.home_maxs;
    }
    for mut ambient in &mut p_audio.ambient_q {
        if ambient.is_playing && !ambient.starts_active {
            if let Some(pe) = ambient.player_entity.take() {
                if let Ok(sink) = p_audio.sinks.get_mut(pe) {
                    sink.stop();
                }
                commands.entity(pe).despawn_recursive();
            }
            ambient.is_playing = false;
        } else if !ambient.is_playing
            && ambient.starts_active
            && ambient.is_looping
            && let (Some(paths), Some(bank), Some(sources)) = (
                p_audio.search_paths.as_deref(),
                p_audio.audio_bank.as_deref_mut(),
                p_audio.audio_sources.as_deref_mut(),
            )
            && let Some(h) = bank.get_or_load_sound(&ambient.message, &paths.dirs, sources)
        {
            let pe = spawn_ambient_player(
                &mut commands,
                h,
                true,
                ambient.spatial_scale,
                ambient.volume,
                ambient.position,
            );
            ambient.player_entity = Some(pe);
            ambient.is_playing = true;
        }
    }
}
