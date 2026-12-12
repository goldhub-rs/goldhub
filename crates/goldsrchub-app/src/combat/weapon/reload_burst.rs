use super::trace::fire_single_bullet_trace;
use super::viewmodel_fx::{play_ui_sound, set_viewmodel_seq};
use super::{
    ActiveWeaponState, CombatAudio, CombatEvents, CombatQueries, CombatVfxAssets, WeaponDef,
    WeaponId,
};
use crate::combat::recoil::PlayerRecoil;
use crate::player::{CachedWorldCollision, CameraPerspective, PlayerController};
use crate::sprite::SpriteStore;
use crate::studio::animation::StudioAnimatedModel;
use crate::studio::store::StudioModelStore;
use crate::studio::viewmodel::ViewModelWeapon;
use bevy::prelude::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn tick_burst_fire(
    commands: &mut Commands,
    time: &Time,
    dt: f32,
    perspective: CameraPerspective,
    right_handed: bool,
    def: &WeaponDef,
    state: &mut ActiveWeaponState,
    recoil: &PlayerRecoil,
    player_ctrl: &mut Option<Mut<PlayerController>>,
    collision_res: &CachedWorldCollision,
    model_store: &mut StudioModelStore,
    sprite_store: &mut SpriteStore,
    audio: &mut CombatAudio,
    vfx: &mut CombatVfxAssets,
    queries: &mut CombatQueries,
    events: &mut CombatEvents,
) {
    if state.burst_shots_remaining == 0 {
        return;
    }
    state.burst_timer -= dt;
    if state.burst_timer <= 0.0 {
        state.burst_shots_remaining -= 1;
        let is_famas = state.id == WeaponId::Famas;
        state.burst_timer = if is_famas { 0.05 } else { 0.0 };
        let burst_spread = if is_famas { 0.03 } else { 0.05 };
        if state.clip > 0 {
            state.clip -= 1;
            if let Some(cam_t) = queries.camera.get_single().ok().copied() {
                let eye_pos = player_ctrl.as_deref().map_or_else(
                    || cam_t.translation(),
                    |p| {
                        Vec3::new(
                            p.sim.current.origin[0],
                            p.sim.current.origin[2] + p.sim.current.view_height,
                            -p.sim.current.origin[1],
                        )
                    },
                );
                let player_pitch = player_ctrl.as_deref().map_or(0.0, |p| p.pitch);
                let player_yaw = player_ctrl.as_deref().map_or(0.0, |p| p.yaw);
                let hash_base = (time.elapsed_secs_f64().to_bits())
                    ^ (u64::from(state.burst_shots_remaining).wrapping_mul(0x517C_C1B7_2722_0A95));
                let burst_idx = 2u8.saturating_sub(state.burst_shots_remaining);
                fire_single_bullet_trace(
                    commands,
                    time,
                    perspective,
                    right_handed,
                    def,
                    state.id,
                    state.silenced,
                    state.burst_mode,
                    burst_idx,
                    true,
                    burst_spread,
                    hash_base,
                    &cam_t,
                    eye_pos,
                    player_pitch,
                    player_yaw,
                    recoil,
                    player_ctrl.as_deref_mut(),
                    collision_res,
                    model_store,
                    sprite_store,
                    audio,
                    vfx,
                    queries,
                    events,
                );
            }
        } else {
            state.burst_shots_remaining = 0;
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn tick_active_reload(
    commands: &mut Commands,
    dt: f32,
    trigger_held: bool,
    def: &WeaponDef,
    state: &mut ActiveWeaponState,
    model_store: &StudioModelStore,
    audio: &mut CombatAudio,
    vm_query: &mut Query<(Entity, &mut ViewModelWeapon, &mut StudioAnimatedModel)>,
) -> bool {
    if !state.in_reload {
        return false;
    }
    if state.shotgun_reload_stage > 0 && state.clip > 0 && trigger_held {
        state.in_reload = false;
        state.shotgun_reload_stage = 0;
        state.reload_timer = 0.0;
        return false;
    }
    state.reload_timer -= dt;
    if state.reload_timer <= 0.0 {
        if state.shotgun_reload_stage == 1 {
            state.shotgun_reload_stage = 2;
            state.reload_timer = 0.45;
            set_viewmodel_seq(model_store, vm_query, def.v_model, 3);
        } else if state.shotgun_reload_stage == 2 {
            if state.clip < def.clip_size && state.reserve > 0 {
                state.clip += 1;
                state.reserve -= 1;
                play_ui_sound(
                    commands,
                    "weapons/m3_insertshell.wav",
                    &audio.search_paths,
                    &mut audio.audio_bank,
                    &mut audio.audio_sources,
                );
            }
            if state.clip < def.clip_size && state.reserve > 0 {
                state.reload_timer = 0.45;
                set_viewmodel_seq(model_store, vm_query, def.v_model, 3);
            } else {
                state.in_reload = false;
                state.shotgun_reload_stage = 0;
                set_viewmodel_seq(model_store, vm_query, def.v_model, 4);
                if state.id == WeaponId::M3 {
                    play_ui_sound(
                        commands,
                        "weapons/m3_pump.wav",
                        &audio.search_paths,
                        &mut audio.audio_bank,
                        &mut audio.audio_sources,
                    );
                }
            }
        } else {
            let needed = def.clip_size - state.clip;
            let transfer = needed.min(state.reserve);
            state.clip += transfer;
            state.reserve -= transfer;
            state.in_reload = false;
            state.accuracy = goldsrc_game_cstrike::initial_weapon_accuracy(state.id);
            state.has_fired_before = false;
        }
    }
    state.in_reload
}

pub(super) fn handle_secondary_attack(
    commands: &mut Commands,
    mouse_button: &ButtonInput<MouseButton>,
    blocked: bool,
    state: &mut ActiveWeaponState,
    player_ctrl: Option<&mut PlayerController>,
    audio: &mut CombatAudio,
    vm_query: &mut Query<(Entity, &mut ViewModelWeapon, &mut StudioAnimatedModel)>,
) -> bool {
    if blocked
        || state.in_reload
        || state.burst_shots_remaining > 0
        || state.next_secondary_attack > 0.0
    {
        return false;
    }

    let zoom_fovs = state.id.zoom_fovs();
    if zoom_fovs.len() > 1 {
        if !mouse_button.pressed(MouseButton::Right) {
            return false;
        }
        state.zoom_level = (state.zoom_level + 1) % (zoom_fovs.len() as u8);
        state.current_fov = f32::from(zoom_fovs[usize::from(state.zoom_level)]);
        state.next_secondary_attack = 0.3;
        if state.id.has_zoom_sound() {
            play_ui_sound(
                commands,
                "weapons/zoom.wav",
                &audio.search_paths,
                &mut audio.audio_bank,
                &mut audio.audio_sources,
            );
        }
        return true;
    }

    if !mouse_button.just_pressed(MouseButton::Right) {
        return false;
    }

    match state.id {
        WeaponId::Glock18 | WeaponId::Glock => {
            state.burst_mode = !state.burst_mode;
            state.next_secondary_attack = 0.3;
            let msg = if state.burst_mode {
                "#Switch_To_BurstFire"
            } else {
                "#Switch_To_SemiAuto"
            };
            if let Some(p) = player_ctrl {
                p.set_center_message(msg, 1.5);
            }
            true
        }
        WeaponId::Famas => {
            state.burst_mode = !state.burst_mode;
            state.next_secondary_attack = 0.3;
            let msg = if state.burst_mode {
                "#Switch_To_BurstFire"
            } else {
                "#Switch_To_FullAuto"
            };
            if let Some(p) = player_ctrl {
                p.set_center_message(msg, 1.5);
            }
            true
        }
        WeaponId::USP45 => {
            state.silenced = !state.silenced;
            let (seq, idle_seq, fps) = if state.silenced {
                (7, 0, 37.0)
            } else {
                (15, 8, 37.0)
            };
            state.next_primary_attack = 3.13;
            state.next_secondary_attack = 3.13;
            for (_, _, mut anim) in vm_query.iter_mut() {
                anim.idle_sequence_index = idle_seq;
                anim.set_sequence(seq, fps, false);
            }
            true
        }
        WeaponId::M4A1 => {
            state.silenced = !state.silenced;
            let (seq, idle_seq, fps) = if state.silenced {
                (6, 0, 30.0)
            } else {
                (13, 7, 30.0)
            };
            state.next_primary_attack = 2.0;
            state.next_secondary_attack = 2.0;
            for (_, _, mut anim) in vm_query.iter_mut() {
                anim.idle_sequence_index = idle_seq;
                anim.set_sequence(seq, fps, false);
            }
            true
        }
        _ => false,
    }
}

pub(super) fn begin_weapon_reload(
    commands: &mut Commands,
    def: &WeaponDef,
    state: &mut ActiveWeaponState,
    model_store: &StudioModelStore,
    audio: &mut CombatAudio,
    vm_query: &mut Query<(Entity, &mut ViewModelWeapon, &mut StudioAnimatedModel)>,
) {
    state.in_reload = true;
    state.shots_fired = 0;
    state.zoom_level = 0;
    state.current_fov = 90.0;
    state.resume_zoom_fov = None;

    if matches!(state.id, WeaponId::M3 | WeaponId::XM1014) {
        state.shotgun_reload_stage = 1;
        state.reload_timer = 0.55;
        set_viewmodel_seq(model_store, vm_query, def.v_model, 5); // start_reload
        return;
    }

    state.shotgun_reload_stage = 0;
    state.reload_timer = def.reload_time;
    if !def.reload_sound.is_empty()
        && let Some(h) = audio.audio_bank.get_or_load_sound(
            def.reload_sound,
            &audio.search_paths.dirs,
            &mut audio.audio_sources,
        )
    {
        commands.spawn((AudioPlayer::new(h), PlaybackSettings::DESPAWN));
    }

    let reload_anim_idx = match state.id {
        WeaponId::USP45 => {
            if state.silenced {
                5
            } else {
                13
            }
        }
        WeaponId::M4A1 => {
            if state.silenced {
                4
            } else {
                11
            }
        }
        _ => def.reload_anim,
    };
    set_viewmodel_seq(model_store, vm_query, def.v_model, reload_anim_idx);
}
