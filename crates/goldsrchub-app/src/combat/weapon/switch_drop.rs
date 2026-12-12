use super::viewmodel_fx::{commit_weapon_slot_switch, equip_viewmodel_weapon, play_ui_sound};
use super::{
    ActiveWeaponState, BrassCasingProjectile, BulletParticle, CombatAudio, CombatVfxAssets,
    DroppedWeapon, GrenadeProjectile, HudFastSwitch, PendingWeaponSelection, PlantedC4,
    PlantedC4BeepChannel, PlayerWeaponInventory, SmokingCanister, WeaponId, WeaponMenuBlockers,
    WeaponSlotData, get_weapon_def, make_slot_data,
};
use crate::combat::recoil::PlayerRecoil;
use crate::entity::RoundResetEvent;
use crate::player::PlayerController;
use crate::studio::animation::StudioAnimatedModel;
use crate::studio::store::StudioModelStore;
use crate::studio::viewmodel::ViewModelWeapon;
use bevy::input::mouse::MouseWheel;
use bevy::prelude::*;

/// Switches active weapon via CS 1.6 `hud_fastswitch` (`F7` toggle, default `0` menu with LMB/Enter
/// confirm and no timeout), `KeyQ` (`lastinv`), mouse wheel, and syncs C4 membership on team switch.
#[allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::too_many_lines
)]
pub fn weapon_switch_system(
    mut commands: Commands,
    keyboard: Res<ButtonInput<KeyCode>>,
    mouse_button: Res<ButtonInput<MouseButton>>,
    mut mouse_wheel: EventReader<MouseWheel>,
    mut fast_switch: ResMut<HudFastSwitch>,
    mut pending: ResMut<PendingWeaponSelection>,
    mut audio: CombatAudio,
    mut model_store: ResMut<StudioModelStore>,
    mut vfx: CombatVfxAssets,
    mut last_team: Local<Option<goldsrc_game_cstrike::CsTeam>>,
    planted_c4_query: Query<(), With<PlantedC4>>,
    dropped_query: Query<&DroppedWeapon>,
    mut player_query: Query<(
        &mut PlayerWeaponInventory,
        &mut ActiveWeaponState,
        Option<&mut PlayerController>,
    )>,
    mut vm_query: Query<(Entity, &mut StudioAnimatedModel), With<ViewModelWeapon>>,
    blockers: WeaponMenuBlockers,
) {
    if blockers.is_blocked() {
        mouse_wheel.clear();
        return;
    }
    let mut wheel_delta = 0.0f32;
    for ev in mouse_wheel.read() {
        wheel_delta += ev.y;
    }

    let direct_slot = if keyboard.just_pressed(KeyCode::Digit1) {
        Some(1)
    } else if keyboard.just_pressed(KeyCode::Digit2) {
        Some(2)
    } else if keyboard.just_pressed(KeyCode::Digit3) {
        Some(3)
    } else if keyboard.just_pressed(KeyCode::Digit4) {
        Some(4)
    } else if keyboard.just_pressed(KeyCode::Digit5) {
        Some(5)
    } else {
        None
    };

    let quick_switch = keyboard.just_pressed(KeyCode::KeyQ);
    let confirm_lmb = mouse_button.just_pressed(MouseButton::Left);
    let confirm_enter = keyboard.just_pressed(KeyCode::Enter);
    let cancel_esc = keyboard.just_pressed(KeyCode::Escape);

    let toggled_fastswitch = keyboard.just_pressed(KeyCode::F7);
    if toggled_fastswitch {
        fast_switch.0 = !fast_switch.0;
    }

    for (mut inv, mut state, mut player_opt) in &mut player_query {
        if toggled_fastswitch && let Some(ref mut player) = player_opt {
            let msg = if fast_switch.0 {
                "hud_fastswitch 1"
            } else {
                "hud_fastswitch 0"
            };
            player.set_center_message(msg, 1.5);
        }

        // Sync C4 availability when player switches teams (F6)
        if let Some(ref mut player) = player_opt
            && *last_team != Some(player.team)
        {
            let prev_was_some = last_team.is_some();
            *last_team = Some(player.team);
            if prev_was_some {
                player.anim_shoot_timer = 0.0;
                player.anim_shoot_retrigger = false;
                if player.team == goldsrc_game_cstrike::CsTeam::Terrorist {
                    let c4_in_world = !planted_c4_query.is_empty()
                        || dropped_query
                            .iter()
                            .any(|d| d.data.id == Some(WeaponId::C4));
                    if !c4_in_world && inv.slot5.id.is_none() {
                        let c4_data = make_slot_data(WeaponId::C4);
                        inv.slot5 = c4_data;
                        inv.bucket_weapons[4] = vec![c4_data];
                        inv.bucket_cursor[4] = 0;
                    }
                } else {
                    inv.slot5 = WeaponSlotData::empty();
                    inv.bucket_weapons[4].clear();
                    inv.bucket_cursor[4] = 0;
                    if inv.active_slot == 5 {
                        inv.active_slot = 3;
                        if let Some(knife_slot) = inv.get_slot(3).copied() {
                            equip_viewmodel_weapon(
                                &mut commands,
                                &mut state,
                                knife_slot,
                                &audio.search_paths,
                                &mut audio.audio_bank,
                                &mut audio.audio_sources,
                                &mut model_store,
                                &mut vfx.images,
                                &mut vfx.materials,
                                &mut vfx.meshes,
                                &mut vfx.bindposes,
                                &mut vm_query,
                            );
                        }
                    }
                }
            }
        }

        if let Some((target_slot, target_idx)) = inv.pending_switch.take() {
            pending.open = false;
            commit_weapon_slot_switch(
                &mut commands,
                &mut inv,
                &mut state,
                target_slot,
                target_idx,
                &audio.search_paths,
                &mut audio.audio_bank,
                &mut audio.audio_sources,
                &mut model_store,
                &mut vfx.images,
                &mut vfx.materials,
                &mut vfx.meshes,
                &mut vfx.bindposes,
                &mut vm_query,
            );
            continue;
        }

        // CS 1.6 `CanHolster`: block weapon switch/menu while grenade pin is pulled or C4 arming
        if state.pin_pulled {
            pending.open = false;
            continue;
        }

        if pending.open {
            if cancel_esc {
                pending.open = false;
                play_ui_sound(
                    &mut commands,
                    "common/wpn_hudoff.wav",
                    &audio.search_paths,
                    &mut audio.audio_bank,
                    &mut audio.audio_sources,
                );
                continue;
            }
            if confirm_lmb || confirm_enter {
                pending.open = false;
                if confirm_lmb {
                    pending.consume_next_attack = true;
                }
                play_ui_sound(
                    &mut commands,
                    "common/wpn_select.wav",
                    &audio.search_paths,
                    &mut audio.audio_bank,
                    &mut audio.audio_sources,
                );
                commit_weapon_slot_switch(
                    &mut commands,
                    &mut inv,
                    &mut state,
                    pending.slot,
                    pending.bucket_idx,
                    &audio.search_paths,
                    &mut audio.audio_bank,
                    &mut audio.audio_sources,
                    &mut model_store,
                    &mut vfx.images,
                    &mut vfx.materials,
                    &mut vfx.meshes,
                    &mut vfx.bindposes,
                    &mut vm_query,
                );
                continue;
            }
        }

        if let Some(slot) = direct_slot {
            let b_idx = (slot - 1) as usize;
            let len = inv.bucket_weapons[b_idx].len();
            if len == 0 {
                continue;
            }

            if fast_switch.0 && !pending.open && len == 1 {
                if inv.active_slot != slot {
                    commit_weapon_slot_switch(
                        &mut commands,
                        &mut inv,
                        &mut state,
                        slot,
                        0,
                        &audio.search_paths,
                        &mut audio.audio_bank,
                        &mut audio.audio_sources,
                        &mut model_store,
                        &mut vfx.images,
                        &mut vfx.materials,
                        &mut vfx.meshes,
                        &mut vfx.bindposes,
                        &mut vm_query,
                    );
                }
                continue;
            }

            if !pending.open {
                pending.open = true;
                pending.slot = slot;
                pending.bucket_idx = if inv.active_slot == slot && len > 1 {
                    (inv.bucket_cursor[b_idx] + 1) % len
                } else {
                    0
                };
                play_ui_sound(
                    &mut commands,
                    "common/wpn_hudon.wav",
                    &audio.search_paths,
                    &mut audio.audio_bank,
                    &mut audio.audio_sources,
                );
            } else if pending.slot == slot {
                pending.bucket_idx = (pending.bucket_idx + 1) % len;
                play_ui_sound(
                    &mut commands,
                    "common/wpn_moveselect.wav",
                    &audio.search_paths,
                    &mut audio.audio_bank,
                    &mut audio.audio_sources,
                );
            } else {
                pending.slot = slot;
                pending.bucket_idx = if inv.active_slot == slot {
                    inv.bucket_cursor[b_idx].min(len - 1)
                } else {
                    0
                };
                play_ui_sound(
                    &mut commands,
                    "common/wpn_moveselect.wav",
                    &audio.search_paths,
                    &mut audio.audio_bank,
                    &mut audio.audio_sources,
                );
            }
            continue;
        }

        if quick_switch {
            pending.open = false;
            let prev = inv.previous_slot;
            if prev != inv.active_slot && inv.get_slot(prev).and_then(|s| s.id).is_some() {
                let target_cur = inv.bucket_cursor[(prev - 1) as usize];
                commit_weapon_slot_switch(
                    &mut commands,
                    &mut inv,
                    &mut state,
                    prev,
                    target_cur,
                    &audio.search_paths,
                    &mut audio.audio_bank,
                    &mut audio.audio_sources,
                    &mut model_store,
                    &mut vfx.images,
                    &mut vfx.materials,
                    &mut vfx.meshes,
                    &mut vfx.bindposes,
                    &mut vm_query,
                );
            } else if let Some(next_slot) = inv.next_occupied_slot(true) {
                let target_cur = inv.bucket_cursor[(next_slot - 1) as usize];
                commit_weapon_slot_switch(
                    &mut commands,
                    &mut inv,
                    &mut state,
                    next_slot,
                    target_cur,
                    &audio.search_paths,
                    &mut audio.audio_bank,
                    &mut audio.audio_sources,
                    &mut model_store,
                    &mut vfx.images,
                    &mut vfx.materials,
                    &mut vfx.meshes,
                    &mut vfx.bindposes,
                    &mut vm_query,
                );
            }
            continue;
        }

        if wheel_delta.abs() > 0.05 {
            let forward = wheel_delta < 0.0;
            if fast_switch.0 && !pending.open {
                if let Some(next_slot) = inv.next_occupied_slot(forward) {
                    let b_idx = (next_slot - 1) as usize;
                    let target_cur = inv.bucket_cursor[b_idx];
                    commit_weapon_slot_switch(
                        &mut commands,
                        &mut inv,
                        &mut state,
                        next_slot,
                        target_cur,
                        &audio.search_paths,
                        &mut audio.audio_bank,
                        &mut audio.audio_sources,
                        &mut model_store,
                        &mut vfx.images,
                        &mut vfx.materials,
                        &mut vfx.meshes,
                        &mut vfx.bindposes,
                        &mut vm_query,
                    );
                }
            } else {
                // Cycle through all currently held bucket items when menu is open or fastswitch is 0
                let mut flat_items: Vec<(u8, usize)> = Vec::new();
                for s_num in 1u8..=5 {
                    let b = (s_num - 1) as usize;
                    for (idx, item) in inv.bucket_weapons[b].iter().enumerate() {
                        if item.id.is_some() {
                            flat_items.push((s_num, idx));
                        }
                    }
                }
                if !flat_items.is_empty() {
                    let cur_pair = if pending.open {
                        (pending.slot, pending.bucket_idx)
                    } else {
                        let b = (inv.active_slot.saturating_sub(1) as usize).min(4);
                        (inv.active_slot, inv.bucket_cursor[b])
                    };
                    let cur_pos = flat_items.iter().position(|&p| p == cur_pair).unwrap_or(0);
                    let next_pos = if forward {
                        (cur_pos + 1) % flat_items.len()
                    } else {
                        (cur_pos + flat_items.len() - 1) % flat_items.len()
                    };
                    let (ns, nb) = flat_items[next_pos];
                    let was_open = pending.open;
                    pending.open = true;
                    pending.slot = ns;
                    pending.bucket_idx = nb;
                    play_ui_sound(
                        &mut commands,
                        if was_open {
                            "common/wpn_moveselect.wav"
                        } else {
                            "common/wpn_hudon.wav"
                        },
                        &audio.search_paths,
                        &mut audio.audio_bank,
                        &mut audio.audio_sources,
                    );
                }
            }
        }
    }

    if !pending.open && pending.consume_next_attack && !mouse_button.pressed(MouseButton::Left) {
        pending.consume_next_attack = false;
    }
}

/// Clears all round-scoped combat entities (dropped guns, thrown/planted explosives, brass) and restores team loadout on `RoundResetEvent`.
#[allow(clippy::too_many_arguments)]
pub fn handle_round_reset_combat_system(
    mut commands: Commands,
    mut reset_events: EventReader<RoundResetEvent>,
    mut pending: ResMut<PendingWeaponSelection>,
    mut audio: CombatAudio,
    mut model_store: ResMut<StudioModelStore>,
    mut vfx: CombatVfxAssets,
    transient_query: Query<
        Entity,
        Or<(
            With<DroppedWeapon>,
            With<PlantedC4>,
            With<PlantedC4BeepChannel>,
            With<SmokingCanister>,
            With<GrenadeProjectile>,
            With<BrassCasingProjectile>,
            With<BulletParticle>,
        )>,
    >,
    transient_models: Query<
        &StudioAnimatedModel,
        (
            Without<ViewModelWeapon>,
            Or<(
                With<DroppedWeapon>,
                With<PlantedC4>,
                With<GrenadeProjectile>,
            )>,
        ),
    >,
    mut player_query: Query<(
        &mut PlayerController,
        &mut PlayerWeaponInventory,
        &mut ActiveWeaponState,
        &mut PlayerRecoil,
    )>,
    mut vm_query: Query<(Entity, &mut StudioAnimatedModel), With<ViewModelWeapon>>,
    mut pickup_events: EventWriter<crate::hud::ItemPickupEvent>,
) {
    if reset_events.read().last().is_none() {
        return;
    }
    pending.open = false;
    pending.consume_next_attack = false;
    for _anim in &transient_models {
        // Shared StudioModelStore GPU meshes remain cached across rounds; entities are despawned recursively below.
    }
    for ent in &transient_query {
        commands.entity(ent).despawn_recursive();
    }
    for (mut player, mut inv, mut state, mut recoil) in &mut player_query {
        *recoil = PlayerRecoil::default();
        let mut fresh = PlayerWeaponInventory::default();
        if player.team != goldsrc_game_cstrike::CsTeam::Terrorist {
            fresh.slot5 = WeaponSlotData::empty();
            fresh.bucket_weapons[4].clear();
            fresh.bucket_cursor[4] = 0;
        }
        fresh.active_slot = 3;
        *inv = fresh;
        for slot_data in [inv.slot3, inv.slot2, inv.slot1, inv.slot5] {
            if let Some(wid) = slot_data.id {
                pickup_events.send(crate::hud::ItemPickupEvent {
                    weapon_id: Some(wid),
                    ammo_caliber: None,
                    is_defuser: false,
                    is_kevlar: false,
                });
                if slot_data.reserve > 0 {
                    let cal = get_weapon_def(wid).caliber;
                    if cal != goldsrc_game_cstrike::AmmoCaliber::None {
                        pickup_events.send(crate::hud::ItemPickupEvent {
                            weapon_id: None,
                            ammo_caliber: Some(cal),
                            is_defuser: false,
                            is_kevlar: false,
                        });
                    }
                }
            }
        }
        player.anim_shoot_timer = 0.0;
        player.anim_shoot_retrigger = false;
        let knife_slot = inv.slot3;
        equip_viewmodel_weapon(
            &mut commands,
            &mut state,
            knife_slot,
            &audio.search_paths,
            &mut audio.audio_bank,
            &mut audio.audio_sources,
            &mut model_store,
            &mut vfx.images,
            &mut vfx.materials,
            &mut vfx.meshes,
            &mut vfx.bindposes,
            &mut vm_query,
        );
    }
}
