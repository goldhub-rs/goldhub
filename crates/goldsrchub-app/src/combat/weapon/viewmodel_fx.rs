use super::{
    ActiveWeaponState, CombatAudio, CombatVfxAssets, GrenadeProjectile, PlayerWeaponInventory,
    WeaponId, WeaponSlotData, get_weapon_def,
};
use crate::audio::{GameSearchPaths, GoldSrcAudioBank};
use crate::player::CachedWorldCollision;
use crate::sprite::SpriteStore;
use crate::studio::animation::StudioAnimatedModel;
use crate::studio::store::StudioModelStore;
use crate::studio::viewmodel::{VIEWMODEL_RENDER_LAYER, ViewModelWeapon};
use bevy::prelude::*;
use bevy::render::mesh::skinning::SkinnedMeshInverseBindposes;

pub(super) fn play_ui_sound(
    commands: &mut Commands,
    sound_path: &str,
    search_paths: &GameSearchPaths,
    audio_bank: &mut GoldSrcAudioBank,
    audio_sources: &mut Assets<AudioSource>,
) {
    if let Some(h) = audio_bank.get_or_load_sound(sound_path, &search_paths.dirs, audio_sources) {
        commands.spawn((AudioPlayer::new(h), PlaybackSettings::DESPAWN));
    }
}

/// Equips a weapon slot onto [`ActiveWeaponState`] and swaps the Layer 1 ViewModel submeshes (`0.75s` `DefaultDeploy`).
#[allow(clippy::too_many_arguments)]
pub(super) fn equip_viewmodel_weapon(
    commands: &mut Commands,
    state: &mut ActiveWeaponState,
    slot_data: WeaponSlotData,
    search_paths: &GameSearchPaths,
    audio_bank: &mut GoldSrcAudioBank,
    audio_sources: &mut Assets<AudioSource>,
    model_store: &mut StudioModelStore,
    images: &mut ResMut<Assets<Image>>,
    materials: &mut ResMut<Assets<StandardMaterial>>,
    meshes: &mut ResMut<Assets<Mesh>>,
    bindposes: &mut ResMut<Assets<SkinnedMeshInverseBindposes>>,
    vm_query: &mut Query<(Entity, &mut StudioAnimatedModel), With<ViewModelWeapon>>,
) {
    let Some(weapon_id) = slot_data.id else {
        return;
    };
    let def = get_weapon_def(weapon_id);
    state.id = weapon_id;
    state.clip = slot_data.clip;
    state.reserve = slot_data.reserve;
    state.silenced = slot_data.silenced;
    state.burst_mode = slot_data.burst_mode;
    state.burst_shots_remaining = 0;
    state.burst_timer = 0.0;
    state.next_primary_attack = slot_data.next_primary_attack.max(0.75);
    state.next_secondary_attack = slot_data.next_primary_attack.max(0.75);
    state.in_reload = false;
    state.shots_fired = 0;
    state.zoom_level = 0;
    state.current_fov = 90.0;
    state.resume_zoom_fov = None;
    state.zoom_hold_timer = 0.0;
    state.next_dryfire_time = 0.0;
    state.accuracy = goldsrc_game_cstrike::initial_weapon_accuracy(weapon_id);
    state.has_fired_before = false;
    state.shotgun_reload_stage = 0;
    state.pin_pulled = false;
    state.pin_pull_timer = 0.0;
    state.pending_knife_swap_timer = None;
    state.c4_arming = false;
    state.c4_arm_timer = 0.0;
    state.c4_placed_anim = false;

    if weapon_id == WeaponId::Knife {
        play_ui_sound(
            commands,
            "weapons/knife_deploy1.wav",
            search_paths,
            audio_bank,
            audio_sources,
        );
    }

    for (vm_entity, mut anim) in vm_query.iter_mut() {
        anim.despawn_skinned_children(commands);

        if let Some(model_data) =
            model_store.get_or_load(def.v_model, search_paths, images, materials)
        {
            anim.model_id = def.v_model.to_string();
            let (deploy_anim_idx, idle_seq_idx) = match weapon_id {
                WeaponId::USP45 => {
                    if state.silenced {
                        (6, 0)
                    } else {
                        (14, 8)
                    }
                }
                WeaponId::M4A1 => {
                    if state.silenced {
                        (5, 0)
                    } else {
                        (12, 7)
                    }
                }
                _ => (def.deploy_anim, 0),
            };
            anim.idle_sequence_index = idle_seq_idx;
            let deploy_fps = model_data
                .model
                .rig
                .sequences
                .get(deploy_anim_idx)
                .map_or(30.0, |s| s.fps);
            anim.set_sequence(deploy_anim_idx, deploy_fps, false);

            let spawned = model_store.spawn_skinned_model_submesh_children(
                commands,
                vm_entity,
                &model_data,
                def.v_model,
                deploy_anim_idx,
                true,
                Some(VIEWMODEL_RENDER_LAYER),
                meshes,
                bindposes,
            );
            anim.apply_spawned_skin(spawned);
        }
    }
}

/// Persists outgoing active weapon state into its bucket slot and equips the requested `(slot, bucket_idx)`.
#[allow(clippy::too_many_arguments)]
pub(super) fn commit_weapon_slot_switch(
    commands: &mut Commands,
    inv: &mut PlayerWeaponInventory,
    state: &mut ActiveWeaponState,
    target_slot: u8,
    target_bucket_idx: usize,
    search_paths: &GameSearchPaths,
    audio_bank: &mut GoldSrcAudioBank,
    audio_sources: &mut Assets<AudioSource>,
    model_store: &mut StudioModelStore,
    images: &mut ResMut<Assets<Image>>,
    materials: &mut ResMut<Assets<StandardMaterial>>,
    meshes: &mut ResMut<Assets<Mesh>>,
    bindposes: &mut ResMut<Assets<SkinnedMeshInverseBindposes>>,
    vm_query: &mut Query<(Entity, &mut StudioAnimatedModel), With<ViewModelWeapon>>,
) {
    let old_slot = inv.active_slot;
    let cur_item = WeaponSlotData {
        id: Some(state.id),
        clip: state.clip,
        reserve: state.reserve,
        silenced: state.silenced,
        burst_mode: state.burst_mode,
        next_primary_attack: state.next_primary_attack,
    };
    if let Some(out_slot) = inv.get_slot_mut(old_slot) {
        *out_slot = cur_item;
    }
    if (1..=5).contains(&old_slot) {
        let old_b = (old_slot - 1) as usize;
        let old_cur = inv.bucket_cursor[old_b];
        if let Some(updated) = inv.bucket_weapons[old_b].get_mut(old_cur) {
            *updated = cur_item;
        }
    }

    let b_idx = (target_slot - 1) as usize;
    let len = inv.bucket_weapons[b_idx].len();
    if len == 0 {
        return;
    }
    let chosen_idx = target_bucket_idx.min(len - 1);
    if target_slot == old_slot && chosen_idx == inv.bucket_cursor[b_idx] {
        return;
    }

    if target_slot != old_slot {
        inv.previous_slot = old_slot;
    }
    inv.active_slot = target_slot;
    inv.bucket_cursor[b_idx] = chosen_idx;
    let incoming_slot = inv.bucket_weapons[b_idx][chosen_idx];
    if let Some(s) = inv.get_slot_mut(target_slot) {
        *s = incoming_slot;
    }

    equip_viewmodel_weapon(
        commands,
        state,
        incoming_slot,
        search_paths,
        audio_bank,
        audio_sources,
        model_store,
        images,
        materials,
        meshes,
        bindposes,
        vm_query,
    );
    if let Some(id) = incoming_slot.id {
        tracing::info!(
            slot = target_slot,
            weapon = get_weapon_def(id).name,
            "Switched active weapon"
        );
    }
}

/// Swaps viewmodel entities cleanly to the combat knife and triggers draw animation + deploy sound.
pub(super) fn swap_viewmodel_to_knife(
    commands: &mut Commands,
    model_store: &mut StudioModelStore,
    audio: &mut CombatAudio,
    vfx: &mut CombatVfxAssets,
    vm_query: &mut Query<(Entity, &mut ViewModelWeapon, &mut StudioAnimatedModel)>,
) {
    play_ui_sound(
        commands,
        "weapons/knife_deploy1.wav",
        &audio.search_paths,
        &mut audio.audio_bank,
        &mut audio.audio_sources,
    );

    let Some(model_data) = model_store.get_or_load(
        "models/v_knife.mdl",
        &audio.search_paths,
        &mut vfx.images,
        &mut vfx.materials,
    ) else {
        return;
    };

    for (vm_ent, _, mut anim) in vm_query.iter_mut() {
        anim.despawn_skinned_children(commands);
        anim.model_id = "models/v_knife.mdl".to_string();
        anim.idle_sequence_index = 0;
        let fps = model_data
            .model
            .rig
            .sequences
            .get(3)
            .map_or(30.0, |s| s.fps);
        anim.set_sequence(3, fps, false);
        let spawned = model_store.spawn_skinned_model_submesh_children(
            commands,
            vm_ent,
            &model_data,
            "models/v_knife.mdl",
            3,
            true,
            Some(VIEWMODEL_RENDER_LAYER),
            &mut vfx.meshes,
            &mut vfx.bindposes,
        );
        anim.apply_spawned_skin(spawned);
    }
}

/// Spawns a grenade projectile using static sideways horizontal orientation (`idle` seq 0, `fps = 0`).
#[allow(clippy::too_many_arguments)]
pub(super) fn spawn_grenade_entity(
    commands: &mut Commands,
    weapon_id: WeaponId,
    launch_pos: Vec3,
    launch_vel: Vec3,
    player_yaw: f32,
    _player_pitch: f32,
    _seed_bits: u32,
    model_store: &mut StudioModelStore,
    sprite_store: &mut SpriteStore,
    search_paths: &GameSearchPaths,
    vfx: &mut CombatVfxAssets,
) {
    let w_model_path = match weapon_id {
        WeaponId::Flashbang => "models/w_flashbang.mdl",
        WeaponId::SmokeGrenade => "models/w_smokegrenade.mdl",
        _ => "models/w_hegrenade.mdl",
    };

    // CS 1.6: Grenade lies horizontally on its side across the player's view (a horizontal log / dash `-`)
    let init_rot = Quat::from_rotation_y(player_yaw + std::f32::consts::FRAC_PI_2);

    if let Some(model_data) = model_store.get_or_load(
        w_model_path,
        search_paths,
        &mut vfx.images,
        &mut vfx.materials,
    ) {
        let mut anim = StudioAnimatedModel::new(w_model_path, false);
        // CS 1.6: Grenade maintains static side-profile orientation in flight without rolling spin
        anim.set_sequence(0, 0.0, false);

        let parent = commands
            .spawn((
                GrenadeProjectile {
                    velocity: launch_vel,
                    fuse_timer: 1.5,
                    bounce_count: 0,
                    weapon_id,
                    on_ground: false,
                    yaw: player_yaw,
                },
                Transform::from_translation(launch_pos).with_rotation(init_rot),
                Visibility::Inherited,
            ))
            .id();
        model_store.spawn_static_model_submesh_children(
            commands,
            parent,
            &model_data,
            w_model_path,
            false,
            Some(2),
            &mut vfx.meshes,
        );
        commands.entity(parent).insert(anim);
    } else {
        let mesh_handle = sprite_store.get_or_create_unit_sphere(&mut vfx.meshes);
        let mat_handle = sprite_store.get_or_create_grenade_mat(&mut vfx.materials);
        commands.spawn((
            GrenadeProjectile {
                velocity: launch_vel,
                fuse_timer: 1.5,
                bounce_count: 0,
                weapon_id,
                on_ground: false,
                yaw: player_yaw,
            },
            Mesh3d(mesh_handle),
            MeshMaterial3d(mat_handle),
            Transform::from_translation(launch_pos)
                .with_rotation(init_rot)
                .with_scale(Vec3::splat(3.5)),
        ));
    }
}

/// Swaps the Layer 1 ViewModel submeshes and plays the matching draw sequence.
#[allow(clippy::too_many_arguments)]
pub(super) fn deploy_viewmodel_sequence(
    commands: &mut Commands,
    vm_entity: Entity,
    anim: &mut StudioAnimatedModel,
    weapon_id: WeaponId,
    silenced: bool,
    model_store: &mut StudioModelStore,
    search_paths: &GameSearchPaths,
    images: &mut ResMut<Assets<Image>>,
    materials: &mut ResMut<Assets<StandardMaterial>>,
    meshes: &mut ResMut<Assets<Mesh>>,
    bindposes: &mut ResMut<Assets<SkinnedMeshInverseBindposes>>,
) {
    let def = get_weapon_def(weapon_id);
    anim.despawn_skinned_children(commands);
    if let Some(model_data) = model_store.get_or_load(def.v_model, search_paths, images, materials)
    {
        anim.model_id = def.v_model.to_string();
        let (deploy_anim_idx, idle_seq_idx) = match weapon_id {
            WeaponId::USP45 => {
                if silenced {
                    (6, 0)
                } else {
                    (14, 8)
                }
            }
            WeaponId::M4A1 => {
                if silenced {
                    (5, 0)
                } else {
                    (12, 7)
                }
            }
            _ => (def.deploy_anim, 0),
        };
        anim.idle_sequence_index = idle_seq_idx;
        let deploy_fps = model_data
            .model
            .rig
            .sequences
            .get(deploy_anim_idx)
            .map_or(30.0, |s| s.fps);
        anim.set_sequence(deploy_anim_idx, deploy_fps, false);
        let spawned = model_store.spawn_skinned_model_submesh_children(
            commands,
            vm_entity,
            &model_data,
            def.v_model,
            deploy_anim_idx,
            true,
            Some(VIEWMODEL_RENDER_LAYER),
            meshes,
            bindposes,
        );
        anim.apply_spawned_skin(spawned);
    }
}

pub(super) fn set_viewmodel_seq(
    model_store: &StudioModelStore,
    vm_query: &mut Query<(Entity, &mut ViewModelWeapon, &mut StudioAnimatedModel)>,
    v_model: &str,
    seq_idx: usize,
) {
    for (_, _, mut anim) in vm_query.iter_mut() {
        if let Some(model_data) = model_store.models.get(v_model) {
            let fps = model_data
                .model
                .rig
                .sequences
                .get(seq_idx)
                .map_or(30.0, |s| s.fps);
            anim.set_sequence(seq_idx, fps, false);
        }
    }
}

pub(super) fn is_point_in_water(cached_col: &CachedWorldCollision, pos: Vec3) -> bool {
    use goldsrc_engine_physics::WorldTrace;
    if !cached_col.is_loaded() {
        return false;
    }
    cached_col.point_contents([pos.x, -pos.z, pos.y])
        == i32::from(goldsrc_engine_physics::trace::CONTENTS_WATER)
}

pub(super) fn trace_grenade_blast_surface(
    cached_col: &CachedWorldCollision,
    det_pos: Vec3,
    damage: f32,
) -> (Vec3, Vec3, Option<Vec3>) {
    let pull_dist = (damage - 24.0).max(0.0) * 0.6;
    if cached_col.is_loaded() {
        use goldsrc_engine_physics::WorldTrace;
        let tr = cached_col.trace_player_hull(
            [det_pos.x, -det_pos.z, det_pos.y + 8.0],
            [det_pos.x, -det_pos.z, det_pos.y - 32.0],
            0,
        );
        if tr.fraction < 1.0 {
            let hit_pos = Vec3::new(tr.endpos[0], tr.endpos[2], -tr.endpos[1]);
            let mut hit_n =
                Vec3::new(tr.normal[0], tr.normal[2], -tr.normal[1]).normalize_or_zero();
            if hit_n.length_squared() < 0.1 {
                hit_n = Vec3::Y;
            }
            return (hit_pos + hit_n * pull_dist, hit_n, Some(hit_pos));
        }
    }
    (det_pos, Vec3::Y, None)
}

pub(super) fn spawn_spatial_grenade_sound(
    commands: &mut Commands,
    audio: &mut CombatAudio,
    sound_path: &str,
    pos: Vec3,
    volume: f32,
) {
    if let Some(h) = audio.audio_bank.get_or_load_sound(
        sound_path,
        &audio.search_paths.dirs,
        &mut audio.audio_sources,
    ) {
        commands.spawn((
            AudioPlayer::new(h),
            PlaybackSettings::DESPAWN
                .with_spatial(true)
                .with_spatial_scale(bevy::audio::SpatialScale::new(1.0 / 128.0))
                .with_volume(bevy::audio::Volume::new(volume)),
            Transform::from_translation(pos),
        ));
    }
}
