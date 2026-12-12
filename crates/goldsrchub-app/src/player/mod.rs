//! First-person tournament player controller integrated with Bevy.
//!
//! Bridges 128 Hz fixed sub-tick physics (`goldsrc-engine-physics`) to Bevy's rendering pipeline
//! with smooth interpolation, camera mouse look, and seamless switching between
//! player movement and free-fly spectator mode via 'V'.

mod camera_fx;
mod collision;
mod damage;
mod movement;
#[cfg(test)]
mod tests;

pub use camera_fx::{
    CameraControlMode, CameraPerspective, FlashlightDecalMarker, PlayerCharacterModel,
    PlayerFlashlight, SpeedometerText, player_model_for_team,
};
pub use collision::{CachedWorldCollision, LevelCollisionResource};
pub use damage::PlayerController;
pub use movement::{
    ZoneQueries, fixed_server_rules_sma_tick, handle_round_reset_player_system,
    parse_first_player_spawn, parse_player_spawn_for_team, player_movement_system,
};

use bevy::prelude::*;

pub struct PlayerPlugin;

impl Plugin for PlayerPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CameraControlMode>();
        app.init_resource::<CameraPerspective>();
        app.init_resource::<LevelCollisionResource>();
        app.init_resource::<goldsrc_server_cstrike::CsServerRules>();
        app.init_resource::<goldsrc_server_cstrike::HubSimBlackboardRes>();
        app.add_systems(Startup, camera_fx::setup_speedometer_hud);
        app.add_systems(FixedUpdate, fixed_server_rules_sma_tick);
        app.add_systems(
            Update,
            (
                handle_round_reset_player_system.before(player_movement_system),
                player_movement_system,
                camera_fx::controller_toggle_system,
                camera_fx::update_speedometer_system,
                camera_fx::player_flashlight_system,
                camera_fx::spawn_player_character_model_system,
                update_player_character_model_system
                    .after(player_movement_system)
                    .before(crate::studio::studio_animation_system),
                update_third_person_weapon_system.after(crate::studio::studio_animation_system),
            ),
        );
    }
}

/// Marker and state component for the weapon held by the player character in 3rd person.
#[derive(Component, Debug, Default)]
pub struct PlayerThirdPersonWeapon {
    pub current_weapon_id: Option<crate::combat::WeaponId>,
    pub model_id: String,
    pub mesh_entities: Vec<(Entity, usize)>,
    pub skin_root: Option<Entity>,
    pub joint_entities: Vec<Entity>,
}

fn resolve_player_upper_body_sequence(
    model_store: &crate::studio::StudioModelStore,
    normalized_id: &str,
    active_weapon: Option<&crate::combat::ActiveWeaponState>,
    shoot_anim_active: bool,
    is_crouching: bool,
) -> (usize, f32, bool) {
    let anim_ext = active_weapon.map_or("knife", |w| {
        crate::combat::get_weapon_def(w.id).anim_extension
    });
    let in_reload = active_weapon.is_some_and(|w| w.in_reload);

    let (action_prefix, fallback_prefix, looping) = if in_reload {
        (
            if is_crouching {
                "crouch_reload"
            } else {
                "ref_reload"
            },
            if is_crouching {
                "crouch_aim"
            } else {
                "ref_aim"
            },
            false,
        )
    } else if shoot_anim_active {
        (
            if is_crouching {
                "crouch_shoot"
            } else {
                "ref_shoot"
            },
            if is_crouching {
                "crouch_aim"
            } else {
                "ref_aim"
            },
            false,
        )
    } else {
        (
            if is_crouching {
                "crouch_aim"
            } else {
                "ref_aim"
            },
            "ref_aim",
            true,
        )
    };

    let target_seq_name = format!("{action_prefix}_{anim_ext}");
    let fallback_seq_name = format!("{fallback_prefix}_{anim_ext}");
    let alt_target_seq_name =
        (anim_ext == "dualpistols").then(|| format!("{action_prefix}_dualpistols_1"));
    let alt_fallback_seq_name =
        (anim_ext == "dualpistols").then(|| format!("{fallback_prefix}_dualpistols_1"));

    let (seq_idx, seq_fps) = model_store
        .models
        .get(normalized_id)
        .and_then(|m| {
            let seqs = &m.model.rig.sequences;
            let idx = seqs
                .iter()
                .position(|s| s.name.eq_ignore_ascii_case(&target_seq_name))
                .or_else(|| {
                    alt_target_seq_name
                        .as_ref()
                        .and_then(|alt| seqs.iter().position(|s| s.name.eq_ignore_ascii_case(alt)))
                })
                .or_else(|| {
                    seqs.iter()
                        .position(|s| s.name.eq_ignore_ascii_case(&fallback_seq_name))
                })
                .or_else(|| {
                    alt_fallback_seq_name
                        .as_ref()
                        .and_then(|alt| seqs.iter().position(|s| s.name.eq_ignore_ascii_case(alt)))
                })
                .or_else(|| {
                    seqs.iter()
                        .position(|s| s.name.eq_ignore_ascii_case("ref_aim_knife"))
                })?;
            Some((idx, seqs.get(idx).map_or(30.0, |s| s.fps)))
        })
        .unwrap_or((if is_crouching { 2 } else { 1 }, 15.0));

    (seq_idx, seq_fps, looping)
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn update_player_character_model_system(
    mut commands: Commands,
    mode: Res<CameraControlMode>,
    perspective: Res<CameraPerspective>,
    mut player_query: Query<(
        &mut PlayerController,
        Option<&crate::combat::ActiveWeaponState>,
        Option<&crate::combat::weapon::PlayerWeaponInventory>,
    )>,
    mut model_store: ResMut<crate::studio::StudioModelStore>,
    search_paths: Option<Res<crate::audio::GameSearchPaths>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut bindposes: ResMut<Assets<bevy::render::mesh::skinning::SkinnedMeshInverseBindposes>>,
    mut model_query: Query<
        (
            Entity,
            &mut Transform,
            &mut crate::studio::StudioAnimatedModel,
            &mut Visibility,
        ),
        With<PlayerCharacterModel>,
    >,
    mut submesh_vis_query: Query<&mut Visibility, Without<PlayerCharacterModel>>,
) {
    let Ok((mut player, active_weapon, inventory)) = player_query.get_single_mut() else {
        return;
    };
    let Ok((parent_entity, mut transform, mut anim, mut visibility)) = model_query.get_single_mut()
    else {
        return;
    };

    // Hot-swap player skin (terror.mdl <-> urban.mdl) when team changes (F6)
    let desired_model = player_model_for_team(player.team);
    let desired_norm = desired_model.replace('\\', "/").to_lowercase();
    if anim.model_id != desired_norm
        && let Some(ref paths) = search_paths
        && let Some(model_data) =
            model_store.get_or_load(desired_model, paths, &mut images, &mut materials)
    {
        anim.despawn_skinned_children(&mut commands);
        let spawned = model_store.spawn_skinned_model_submesh_children(
            &mut commands,
            parent_entity,
            &model_data,
            desired_model,
            1,
            false,
            Some(2),
            &mut meshes,
            &mut bindposes,
        );
        anim.model_id.clone_from(&desired_norm);
        anim.apply_spawned_skin(spawned);
        anim.current_bone_transforms.clear();
        anim.prev_bone_transforms.clear();
        anim.blend_timer = 0.0;
        anim.sequence_index = usize::MAX;
        tracing::info!(model = desired_model, "Swapped third-person player model");
    }

    if *mode == CameraControlMode::Spectator {
        *visibility = Visibility::Hidden;
        return;
    }

    let gs_pos = player.sim.interpolate_third_person_origin();
    let base_origin = Vec3::new(gs_pos[0], gs_pos[2], -gs_pos[1]);

    // Align StudioModel rest pose (+X) to Bevy camera forward (-Z)
    transform.rotation = Quat::from_rotation_y(player.yaw + std::f32::consts::FRAC_PI_2);

    // CS 1.6 StudioPlayerBlend pitch (blending[1]): 0 = looking +45° up, 128 = level, 255 = -45° down
    let pitch_deg = player.pitch.to_degrees();
    let pitch_blend = if pitch_deg <= -45.0 {
        255u8
    } else if pitch_deg >= 45.0 {
        0u8
    } else {
        ((45.0 - pitch_deg) * (255.0 / 90.0))
            .round()
            .clamp(0.0, 255.0) as u8
    };
    anim.blending = [128, pitch_blend];

    let on_ground = player.sim.current.on_ground;
    // Authentic ReGameDLL / GoldSrc parity: 3rd-person crouch animations strictly follow FL_DUCKING
    // (`is_ducking`) so feet match the active hull (-18 vs -36) with zero origin pop or shake on Ctrl taps.
    let is_crouching = player.sim.current.is_ducking;
    let speed = player.sim.current.horizontal_speed();

    // 1. Lower-body locomotion gait sequence (idle1 / crouch_idle / walk / run / crouchrun / jump)
    let (gait_seq, gait_fps) = if !on_ground {
        if is_crouching {
            (2, 10.0) // crouch_idle tucks legs during crouch-jump without floating tilt
        } else {
            (6, 30.0) // jump
        }
    } else if speed > 1.0 {
        if is_crouching {
            (5, 30.0) // crouchrun
        } else if speed > 135.0 {
            (4, 60.0) // run
        } else {
            (3, 30.0) // walk
        }
    } else if is_crouching {
        (2, 10.0) // crouch_idle
    } else {
        (1, 15.0) // idle1
    };
    anim.set_gait_sequence(gait_seq, gait_fps);

    // 2. Upper-body weapon pose (split cleanly at Bip01 Spine in studio_animation_system)
    let arming_c4 = active_weapon.is_some_and(|w| w.c4_arming);
    let shoot_anim_active = arming_c4
        || player.anim_shoot_timer > 0.0
        || active_weapon
            .is_some_and(|w| !w.in_reload && w.shots_fired > 0 && w.next_primary_attack > 0.01);
    let retrigger = std::mem::take(&mut player.anim_shoot_retrigger);

    let (seq_idx, seq_fps, looping) = resolve_player_upper_body_sequence(
        &model_store,
        &desired_norm,
        active_weapon,
        shoot_anim_active,
        is_crouching,
    );

    if anim.sequence_index != seq_idx || retrigger || (looping && !anim.is_looping) {
        anim.set_sequence(seq_idx, seq_fps, looping);
    }

    // Toggle `backpack` bodygroup (submodel 1 = C4 bomb for T carrier / defuse kit for CT)
    let show_backpack = match player.team {
        goldsrc_game_cstrike::CsTeam::Terrorist => inventory.is_some_and(|inv| {
            inv.slot5.id == Some(crate::combat::WeaponId::C4)
                || inv.bucket_weapons[4]
                    .iter()
                    .any(|s| s.id == Some(crate::combat::WeaponId::C4))
        }),
        goldsrc_game_cstrike::CsTeam::CounterTerrorist => player.has_defuser,
        _ => false,
    };
    if let Some(model_data) = model_store.models.get(&desired_norm) {
        let active_sub = usize::from(show_backpack);
        for &(child, submesh_idx) in &anim.mesh_entities {
            if let Some(tpl) = model_data.submeshes.get(submesh_idx)
                && tpl.body_part_name.eq_ignore_ascii_case("backpack")
                && let Ok(mut vis) = submesh_vis_query.get_mut(child)
            {
                let target = if tpl.submodel_index == active_sub {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                };
                if *vis != target {
                    *vis = target;
                }
            }
        }
    }

    if *perspective == CameraPerspective::ThirdPerson {
        transform.translation = base_origin;
        *visibility = Visibility::Inherited;
    } else {
        *visibility = Visibility::Hidden;
    }
}

#[allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::too_many_lines
)]
fn update_third_person_weapon_system(
    mut commands: Commands,
    perspective: Res<CameraPerspective>,
    player_query: Query<Option<&crate::combat::ActiveWeaponState>, With<PlayerController>>,
    model_parent_query: Query<
        (Entity, &crate::studio::StudioAnimatedModel),
        With<PlayerCharacterModel>,
    >,
    mut weapon_query: Query<(Entity, &mut PlayerThirdPersonWeapon)>,
    mut visibility_query: Query<&mut Visibility, Without<PlayerCharacterModel>>,
    mut model_store: ResMut<crate::studio::StudioModelStore>,
    search_paths: Option<Res<crate::audio::GameSearchPaths>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut bindposes: ResMut<Assets<bevy::render::mesh::skinning::SkinnedMeshInverseBindposes>>,
    mut joint_transforms: Query<&mut Transform>,
) {
    let Ok(active_weapon) = player_query.get_single() else {
        return;
    };
    let Ok((parent_entity, player_anim)) = model_parent_query.get_single() else {
        return;
    };
    let Some(ref paths) = search_paths else {
        return;
    };

    let current_id = active_weapon.map_or(crate::combat::WeaponId::Knife, |w| w.id);
    let def = crate::combat::get_weapon_def(current_id);

    // 1. Ensure weapon tracker component exists
    let Ok((_, mut weapon_data)) = weapon_query.get_single_mut() else {
        let wid = commands
            .spawn((
                PlayerThirdPersonWeapon::default(),
                Transform::IDENTITY,
                Visibility::Inherited,
            ))
            .id();
        commands.entity(parent_entity).add_child(wid);
        return;
    };

    // 2. Check if weapon model needs switching
    if weapon_data.current_weapon_id != Some(current_id) {
        for (child, _) in weapon_data.mesh_entities.drain(..) {
            commands.entity(child).despawn_recursive();
        }
        if let Some(root) = weapon_data.skin_root.take() {
            commands.entity(root).despawn_recursive();
        }
        weapon_data.joint_entities.clear();
        weapon_data.current_weapon_id = Some(current_id);
        weapon_data.model_id = def.p_model.to_string();

        if let Some(model_data) =
            model_store.get_or_load(def.p_model, paths, &mut images, &mut materials)
        {
            let spawned = model_store.spawn_skinned_model_submesh_children(
                &mut commands,
                parent_entity,
                &model_data,
                def.p_model,
                0,
                false,
                Some(2),
                &mut meshes,
                &mut bindposes,
            );
            weapon_data.mesh_entities = spawned.mesh_entities;
            weapon_data.skin_root = spawned.skin_root;
            weapon_data.joint_entities = spawned.joint_entities;
        }
    }

    // 3. Update visibility and bone-name attachment against active player model (terror.mdl / urban.mdl)
    let is_tp = *perspective == CameraPerspective::ThirdPerson;
    for &(child, _) in &weapon_data.mesh_entities {
        if let Ok(mut vis) = visibility_query.get_mut(child) {
            let target_vis = if is_tp {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
            if *vis != target_vis {
                *vis = target_vis;
            }
        }
    }

    if !is_tp {
        return;
    }

    let player_model_norm = player_anim.model_id.replace('\\', "/").to_lowercase();
    let player_bones = model_store
        .models
        .get(&player_model_norm)
        .map(|m| &m.model.rig.bones);

    let normalized_id = def.p_model.replace('\\', "/").to_lowercase();
    let Some(p_model_data) = model_store.models.get(&normalized_id) else {
        return;
    };

    let char_bones = &player_anim.current_bone_transforms;
    if char_bones.is_empty() {
        return;
    }

    let p_bones = &p_model_data.model.rig.bones;
    let mut merged_matrices = Vec::with_capacity(p_bones.len());
    for b in p_bones {
        let matched_mat = player_bones.and_then(|pb_list| {
            pb_list
                .iter()
                .position(|pb| pb.name.eq_ignore_ascii_case(&b.name))
                .and_then(|idx| char_bones.get(idx).copied())
        });

        if let Some(m) = matched_mat {
            merged_matrices.push(m);
        } else if b.parent_index >= 0 && (b.parent_index as usize) < merged_matrices.len() {
            let parent_m = merged_matrices[b.parent_index as usize];
            let local_m = Mat4::from_cols_array(&b.local_matrix);
            merged_matrices.push(parent_m * local_m);
        } else {
            merged_matrices.push(Mat4::from_cols_array(&b.local_matrix));
        }
    }

    for (&joint_ent, bm) in weapon_data
        .joint_entities
        .iter()
        .zip(merged_matrices.iter())
    {
        if let Ok(mut tf) = joint_transforms.get_mut(joint_ent) {
            let (_, rot, trans) = bm.to_scale_rotation_translation();
            *tf = Transform::from_rotation(rot).with_translation(trans);
        }
    }
}
