use super::viewmodel_fx::{equip_viewmodel_weapon, play_ui_sound};
use super::{
    ActiveWeaponState, CombatAudio, DroppedWeapon, PendingWeaponSelection, PlayerWeaponInventory,
    WeaponId, WeaponSlotData, world_model_for_weapon,
};
use crate::player::{CachedWorldCollision, PlayerController};
use crate::studio::animation::StudioAnimatedModel;
use crate::studio::store::StudioModelStore;
use crate::studio::viewmodel::ViewModelWeapon;
use bevy::prelude::*;
use bevy::render::mesh::skinning::SkinnedMeshInverseBindposes;

/// Handles dropping active primary/secondary/C4 (`G`) and picking up dropped world weapons.
#[allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::too_many_lines
)]
pub fn weapon_drop_and_pickup_system(
    mut commands: Commands,
    time: Res<Time>,
    keyboard: Res<ButtonInput<KeyCode>>,
    collision_res: Res<CachedWorldCollision>,
    mut pending: ResMut<PendingWeaponSelection>,
    mut audio: CombatAudio,
    mut model_store: ResMut<StudioModelStore>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    (mut meshes, mut bindposes): (
        ResMut<Assets<Mesh>>,
        ResMut<Assets<SkinnedMeshInverseBindposes>>,
    ),
    mut player_query: Query<(
        &mut PlayerController,
        &mut PlayerWeaponInventory,
        &mut ActiveWeaponState,
    )>,
    mut dropped_query: Query<(Entity, &mut DroppedWeapon, &mut Transform)>,
    mut vm_query: Query<(Entity, &mut StudioAnimatedModel), With<ViewModelWeapon>>,
    console: Option<Res<crate::hud::text_channels::ConsoleOverlayState>>,
    mut fallback_cache: Local<(Option<Handle<Mesh>>, Option<Handle<StandardMaterial>>)>,
    mut pickup_events: EventWriter<crate::hud::ItemPickupEvent>,
) {
    let dt = time.delta_secs();
    let Ok((mut player, mut inv, mut state)) = player_query.get_single_mut() else {
        return;
    };

    let console_open = console.as_ref().is_some_and(|c| c.open);
    let gs_ori = player.sim.current.origin;
    let player_origin = Vec3::new(gs_ori[0], gs_ori[2], -gs_ori[1]);

    // 1. Handle dropping active weapon with 'G' (`DropPlayerItem`: waist origin + (-v_angle.x / 3), 400 u/s)
    if !console_open && keyboard.just_pressed(KeyCode::KeyG) {
        let cur_slot = inv.active_slot;
        let droppable = state.id.is_droppable() && matches!(cur_slot, 1 | 2 | 5);
        if !droppable {
            player.set_center_message("#Weapon_Cannot_Be_Dropped", 2.0);
        } else if !state.pin_pulled && !state.c4_arming {
            pending.open = false;
            player.anim_shoot_timer = 0.0;
            player.anim_shoot_retrigger = false;
            let drop_data = WeaponSlotData {
                id: Some(state.id),
                clip: state.clip,
                reserve: state.reserve,
                silenced: state.silenced,
                burst_mode: state.burst_mode,
                next_primary_attack: 0.0,
            };
            // CS 1.6 `DropPlayerItem` uses `pev->angles[PITCH] = -v_angle.x / 3.0`:
            // looking down throws further forward, looking up drops shorter; spawn at waist `pev->origin` (below eye height).
            let fwd_1_3 = Quat::from_rotation_y(player.yaw)
                * Quat::from_rotation_x(-player.pitch / 3.0)
                * Vec3::NEG_Z;
            let spawn_pos = player_origin + fwd_1_3 * 10.0;
            let drop_vel = fwd_1_3 * 400.0;

            let w_mdl = world_model_for_weapon(state.id);
            if state.id == WeaponId::C4 {
                pickup_events.send(crate::hud::ItemPickupEvent {
                    weapon_id: Some(WeaponId::C4),
                    ammo_caliber: None,
                    is_defuser: false,
                    is_kevlar: false,
                });
            }
            let parent = commands
                .spawn((
                    DroppedWeapon {
                        slot_index: cur_slot,
                        data: drop_data,
                        velocity: drop_vel,
                        pickup_cooldown: 0.75,
                    },
                    Transform::from_translation(spawn_pos)
                        .with_rotation(Quat::from_rotation_y(player.yaw)),
                    Visibility::Inherited,
                ))
                .id();

            if let Some(md) =
                model_store.get_or_load(w_mdl, &audio.search_paths, &mut images, &mut materials)
            {
                model_store.spawn_static_model_submesh_children(
                    &mut commands,
                    parent,
                    &md,
                    w_mdl,
                    false,
                    Some(2),
                    &mut meshes,
                );
            } else {
                let mesh_h = fallback_cache
                    .0
                    .get_or_insert_with(|| meshes.add(Cuboid::new(14.0, 4.0, 4.0).mesh()))
                    .clone();
                let mat_h = fallback_cache
                    .1
                    .get_or_insert_with(|| {
                        materials.add(StandardMaterial {
                            base_color: Color::srgb(0.35, 0.35, 0.35),
                            ..default()
                        })
                    })
                    .clone();
                commands
                    .entity(parent)
                    .insert((Mesh3d(mesh_h), MeshMaterial3d(mat_h)));
            }

            if cur_slot == 5 {
                player.set_center_message("#Game_dropped_bomb", 3.0);
            }

            // Remove dropped weapon from current bucket and fall back to next item or remaining slot
            let b_idx = (cur_slot - 1) as usize;
            if !inv.bucket_weapons[b_idx].is_empty() {
                let pos = inv.bucket_cursor[b_idx].min(inv.bucket_weapons[b_idx].len() - 1);
                inv.bucket_weapons[b_idx].remove(pos);
            }
            if inv.bucket_weapons[b_idx].is_empty() {
                inv.bucket_cursor[b_idx] = 0;
                if let Some(s) = inv.get_slot_mut(cur_slot) {
                    *s = WeaponSlotData::empty();
                }
                let fallback_slot = [1u8, 2, 3, 4, 5]
                    .into_iter()
                    .find(|&s| inv.get_slot(s).and_then(|d| d.id).is_some())
                    .unwrap_or(3);
                inv.active_slot = fallback_slot;
                if let Some(fb) = inv.get_slot(fallback_slot).copied() {
                    equip_viewmodel_weapon(
                        &mut commands,
                        &mut state,
                        fb,
                        &audio.search_paths,
                        &mut audio.audio_bank,
                        &mut audio.audio_sources,
                        &mut model_store,
                        &mut images,
                        &mut materials,
                        &mut meshes,
                        &mut bindposes,
                        &mut vm_query,
                    );
                }
            } else {
                inv.bucket_cursor[b_idx] %= inv.bucket_weapons[b_idx].len();
                let next_item = inv.bucket_weapons[b_idx][inv.bucket_cursor[b_idx]];
                if let Some(s) = inv.get_slot_mut(cur_slot) {
                    *s = next_item;
                }
                equip_viewmodel_weapon(
                    &mut commands,
                    &mut state,
                    next_item,
                    &audio.search_paths,
                    &mut audio.audio_bank,
                    &mut audio.audio_sources,
                    &mut model_store,
                    &mut images,
                    &mut materials,
                    &mut meshes,
                    &mut bindposes,
                    &mut vm_query,
                );
            }
        }
    }

    // 2. Step dropped weapon gravity/BSP resting + `CWeaponBox::Touch` AABB overlap (works standing & crouched)
    if dt <= 0.0 {
        return;
    }
    let player_half_h = if player.sim.current.is_ducking {
        18.0
    } else {
        36.0
    };
    let p_min = player_origin + Vec3::new(-16.0, -player_half_h, -16.0);
    let p_max = player_origin + Vec3::new(16.0, player_half_h, 16.0);

    for (ent, mut dropped, mut dt_tf) in &mut dropped_query {
        if dropped.pickup_cooldown > 0.0 {
            dropped.pickup_cooldown = (dropped.pickup_cooldown - dt).max(0.0);
        }

        if dropped.velocity.length_squared() > 1.0 {
            // Authentic GoldSrc `sv_gravity 800` MOVETYPE_TOSS
            dropped.velocity.y -= 800.0 * dt;
            let old_pos = dt_tf.translation;
            let new_pos = old_pos + dropped.velocity * dt;
            if collision_res.is_loaded() {
                use goldsrc_engine_physics::WorldTrace;
                let tr = collision_res.trace_player_hull(
                    [old_pos.x, -old_pos.z, old_pos.y],
                    [new_pos.x, -new_pos.z, new_pos.y],
                    0,
                );
                if tr.fraction < 1.0 {
                    let n =
                        Vec3::new(tr.normal[0], tr.normal[2], -tr.normal[1]).normalize_or_zero();
                    let endpos = Vec3::new(tr.endpos[0], tr.endpos[2], -tr.endpos[1]);
                    if n.y > 0.7 {
                        // Vanilla CS 1.6 CWeaponBox (`MOVETYPE_TOSS` + `backoff = 1.0`): stops dead on floor with zero bounce
                        dt_tf.translation = endpos;
                        dropped.velocity = Vec3::ZERO;
                        let yaw_only = dt_tf.rotation.to_euler(EulerRot::YXZ).0;
                        dt_tf.rotation = Quat::from_rotation_y(yaw_only);
                    } else {
                        dt_tf.translation = endpos + n * 0.5;
                        let vn = dropped.velocity.dot(n);
                        if vn < 0.0 {
                            dropped.velocity -= n * vn;
                        }
                    }
                } else {
                    dt_tf.translation = new_pos;
                }
            } else {
                dt_tf.translation = new_pos;
            }
        }

        // Check `CWeaponBox` (`-16,-16,0..16,16,16`) AABB overlap with player hull once settled
        if dropped.pickup_cooldown <= 0.0 && dropped.velocity.length_squared() <= 4.0 {
            let dp = dt_tf.translation;
            let w_min = dp + Vec3::new(-16.0, 0.0, -16.0);
            let w_max = dp + Vec3::new(16.0, 16.0, 16.0);
            let overlaps = w_min.x <= p_max.x
                && w_max.x >= p_min.x
                && w_min.y <= p_max.y
                && w_max.y >= p_min.y
                && w_min.z <= p_max.z
                && w_max.z >= p_min.z;

            if overlaps && let Some(w_id) = dropped.data.id {
                if w_id == WeaponId::C4 && player.team != goldsrc_game_cstrike::CsTeam::Terrorist {
                    continue;
                }
                let s_idx = dropped.slot_index;
                let b_idx = (s_idx.saturating_sub(1) as usize).min(4);
                // Enforce strict 1-weapon-per-slot on ground pickup for Primary (1), Pistol (2), C4 (5)
                let slot_occupied =
                    matches!(s_idx, 1 | 2 | 5) && !inv.bucket_weapons[b_idx].is_empty();
                let already_held = inv.bucket_weapons[b_idx]
                    .iter()
                    .any(|item| item.id == Some(w_id));

                if !slot_occupied && !already_held {
                    inv.bucket_weapons[b_idx].push(dropped.data);
                    pickup_events.send(crate::hud::ItemPickupEvent {
                        weapon_id: Some(w_id),
                        ammo_caliber: None,
                        is_defuser: false,
                        is_kevlar: false,
                    });
                    let empty_slot = inv.get_slot(s_idx).and_then(|d| d.id).is_none();
                    if empty_slot {
                        inv.bucket_cursor[b_idx] = inv.bucket_weapons[b_idx].len() - 1;
                        if let Some(s) = inv.get_slot_mut(s_idx) {
                            *s = dropped.data;
                        }
                        if s_idx == 1 && inv.active_slot != 1 {
                            inv.previous_slot = inv.active_slot;
                            inv.active_slot = 1;
                            equip_viewmodel_weapon(
                                &mut commands,
                                &mut state,
                                dropped.data,
                                &audio.search_paths,
                                &mut audio.audio_bank,
                                &mut audio.audio_sources,
                                &mut model_store,
                                &mut images,
                                &mut materials,
                                &mut meshes,
                                &mut bindposes,
                                &mut vm_query,
                            );
                        }
                    }
                    if w_id == WeaponId::C4 {
                        player.set_center_message("#Got_bomb", 2.0);
                    }
                    play_ui_sound(
                        &mut commands,
                        "items/gunpickup2.wav",
                        &audio.search_paths,
                        &mut audio.audio_bank,
                        &mut audio.audio_sources,
                    );
                    commands.entity(ent).despawn_recursive();
                }
            }
        }
    }
}
