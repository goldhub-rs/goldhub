use super::melee_throw::{handle_c4_arming, handle_grenade_throw, handle_knife_attack};
use super::reload_burst::{
    begin_weapon_reload, handle_secondary_attack, tick_active_reload, tick_burst_fire,
};
use super::spread::{compute_weapon_spread, hash_mix_unit};
use super::trace::fire_single_bullet_trace;
use super::viewmodel_fx::{
    deploy_viewmodel_sequence, play_ui_sound, set_viewmodel_seq, swap_viewmodel_to_knife,
};
use super::{
    ActiveWeaponState, CombatAudio, CombatEvents, CombatQueries, CombatVfxAssets,
    PendingWeaponSelection, WeaponAudioChannel, WeaponDef, WeaponId, WeaponMenuBlockers,
    get_weapon_def,
};
use crate::combat::recoil::PlayerRecoil;
use crate::player::{CachedWorldCollision, CameraPerspective, PlayerController};
use crate::sprite::SpriteStore;
use crate::studio::store::StudioModelStore;
use bevy::prelude::*;

#[allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    clippy::type_complexity
)]
pub fn weapon_fire_and_reload_system(
    mut commands: Commands,
    time: Res<Time>,
    perspective: Res<CameraPerspective>,
    pending_sel: Option<Res<PendingWeaponSelection>>,
    mut audio: CombatAudio,
    mouse_button: Res<ButtonInput<MouseButton>>,
    keyboard: Res<ButtonInput<KeyCode>>,
    collision_res: Res<CachedWorldCollision>,
    mut model_store: ResMut<StudioModelStore>,
    mut sprite_store: ResMut<SpriteStore>,
    mut vfx: CombatVfxAssets,
    mut player_q: Query<(
        &mut ActiveWeaponState,
        &mut PlayerRecoil,
        Option<&mut PlayerController>,
    )>,
    mut queries: CombatQueries,
    mut events: CombatEvents,
    blockers: WeaponMenuBlockers,
    cvars: Option<Res<crate::cvar::CvarRegistry>>,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }

    let Ok((mut state, mut recoil, mut player_ctrl)) = player_q.get_single_mut() else {
        return;
    };

    if state.next_primary_attack > 0.0 {
        state.next_primary_attack = (state.next_primary_attack - dt).max(0.0);
    }
    if state.next_secondary_attack > 0.0 {
        state.next_secondary_attack = (state.next_secondary_attack - dt).max(0.0);
    }

    let right_handed = cvars
        .as_ref()
        .and_then(|c| c.get("cl_righthand"))
        .is_none_or(|e| e.float_value != 0.0);
    let input_blocked_by_menu = blockers.is_blocked()
        || pending_sel
            .as_ref()
            .is_some_and(|p| p.open || p.consume_next_attack);

    // Complete delayed knife draw / next-grenade deploy after throw or C4_DROP animation
    if let Some(ref mut swap_timer) = state.pending_knife_swap_timer {
        *swap_timer -= dt;
        if *swap_timer <= 0.0 {
            state.pending_knife_swap_timer = None;
            let was_c4 = state.c4_placed_anim;
            state.c4_placed_anim = false;
            if !was_c4 && state.reserve > 0 {
                state.pin_pulled = false;
                state.pin_pull_timer = 0.0;
                state.next_primary_attack = 0.5;
                state.next_secondary_attack = 0.5;
                let wid = state.id;
                let sil = state.silenced;
                for (vm_ent, _, mut anim) in &mut queries.vm {
                    deploy_viewmodel_sequence(
                        &mut commands,
                        vm_ent,
                        &mut anim,
                        wid,
                        sil,
                        &mut model_store,
                        &audio.search_paths,
                        &mut vfx.images,
                        &mut vfx.materials,
                        &mut vfx.meshes,
                        &mut vfx.bindposes,
                    );
                }
            } else {
                state.id = WeaponId::Knife;
                state.clip = 0;
                state.reserve = 0;
                state.next_primary_attack = 0.75;
                state.next_secondary_attack = 0.75;
                if let Ok(mut inv) = queries.inventory.get_single_mut() {
                    inv.active_slot = 3;
                }
                swap_viewmodel_to_knife(
                    &mut commands,
                    &mut model_store,
                    &mut audio,
                    &mut vfx,
                    &mut queries.vm,
                );
            }
        }
        return;
    }

    if state.id == WeaponId::Knife {
        handle_knife_attack(
            &mut commands,
            &mouse_button,
            input_blocked_by_menu,
            &mut state,
            &mut player_ctrl,
            &collision_res,
            &mut audio,
            &mut queries,
            &mut events,
        );
        return;
    }

    let is_grenade = matches!(
        state.id,
        WeaponId::HeGrenade | WeaponId::Flashbang | WeaponId::SmokeGrenade
    );
    if is_grenade {
        handle_grenade_throw(
            &mut commands,
            &time,
            dt,
            &mouse_button,
            input_blocked_by_menu,
            &mut state,
            &recoil,
            &mut player_ctrl,
            &collision_res,
            &mut model_store,
            &mut sprite_store,
            &mut audio,
            &mut vfx,
            &mut queries,
        );
        return;
    }

    if state.id == WeaponId::C4 {
        handle_c4_arming(
            &mut commands,
            dt,
            &mouse_button,
            input_blocked_by_menu,
            &mut state,
            &mut player_ctrl,
            &mut model_store,
            &mut audio,
            &mut vfx,
            &mut queries,
        );
        return;
    }

    let def = get_weapon_def(state.id);

    tick_burst_fire(
        &mut commands,
        &time,
        dt,
        *perspective,
        right_handed,
        &def,
        &mut state,
        &recoil,
        &mut player_ctrl,
        &collision_res,
        &mut model_store,
        &mut sprite_store,
        &mut audio,
        &mut vfx,
        &mut queries,
        &mut events,
    );

    let trigger_held = !input_blocked_by_menu && mouse_button.pressed(MouseButton::Left);
    let rmb_held = !input_blocked_by_menu && mouse_button.pressed(MouseButton::Right);

    if state.next_primary_attack <= 0.0
        && !state.in_reload
        && let Some(rfov) = state.resume_zoom_fov.take()
    {
        let fovs = state.id.zoom_fovs();
        if let Some(idx) = fovs.iter().position(|&f| (f32::from(f) - rfov).abs() < 0.5) {
            state.zoom_level = idx as u8;
            state.current_fov = f32::from(fovs[idx]);
            if state.id.has_zoom_sound() {
                play_ui_sound(
                    &mut commands,
                    "weapons/zoom.wav",
                    &audio.search_paths,
                    &mut audio.audio_bank,
                    &mut audio.audio_sources,
                );
            }
        }
    }

    if tick_active_reload(
        &mut commands,
        dt,
        trigger_held,
        &def,
        &mut state,
        &model_store,
        &mut audio,
        &mut queries.vm,
    ) {
        return;
    }

    // 2. Secondary Attack (Right Click): Zoom cycles (`0.3s` continuous hold), Burst toggle, Silencer toggle
    if handle_secondary_attack(
        &mut commands,
        &mouse_button,
        input_blocked_by_menu,
        &mut state,
        player_ctrl.as_deref_mut(),
        &mut audio,
        &mut queries.vm,
    ) {
        return;
    }

    // 3. Accuracy / Shot Count Decay while trigger released
    if !def.is_automatic {
        if !trigger_held && state.shots_fired > 0 {
            state.shots_fired = 0;
            state.decrease_shots_timer = 0.0;
        }
    } else if !trigger_held && state.shots_fired > 0 {
        state.decrease_shots_timer -= dt;
        if state.decrease_shots_timer <= 0.0 {
            state.shots_fired = state.shots_fired.saturating_sub(1);
            state.decrease_shots_timer = 0.0225;
        }
    }

    // 4. Primary Attack (LMB) & Empty-Clip Continuous Dryfire (`ItemPostFrame`: fires before auto-reload!)
    let continuous_hold_fires =
        def.is_automatic || matches!(state.id, WeaponId::AWP | WeaponId::Scout | WeaponId::M3);
    let fire_pressed = if input_blocked_by_menu {
        false
    } else if continuous_hold_fires && !(state.id == WeaponId::Famas && state.burst_mode) {
        trigger_held
    } else {
        mouse_button.just_pressed(MouseButton::Left)
    };

    if (fire_pressed || (state.clip <= 0 && trigger_held))
        && state.next_primary_attack <= 0.0
        && state.burst_shots_remaining == 0
    {
        if state.clip <= 0 {
            let dry_snd = if state.id.is_rifle_dryfire() {
                "weapons/dryfire_rifle.wav"
            } else {
                "weapons/dryfire_pistol.wav"
            };
            play_ui_sound(
                &mut commands,
                dry_snd,
                &audio.search_paths,
                &mut audio.audio_bank,
                &mut audio.audio_sources,
            );
            state.next_primary_attack = 0.2;
            return;
        }

        if fire_pressed {
            fire_weapon_round(
                &mut commands,
                &time,
                *perspective,
                right_handed,
                &def,
                &mut state,
                &mut recoil,
                player_ctrl.as_deref_mut(),
                &collision_res,
                &mut model_store,
                &mut sprite_store,
                &mut audio,
                &mut vfx,
                &mut queries,
                &mut events,
            );
            return;
        }
    }

    // 5. Manual (`R`) or Empty-Clip Auto-Reload (ONLY after releasing both triggers: `!trigger_held && !rmb_held`)
    let wants_manual_reload = !input_blocked_by_menu
        && keyboard.just_pressed(KeyCode::KeyR)
        && state.clip < def.clip_size
        && state.reserve > 0
        && state.next_primary_attack <= 0.0
        && state.burst_shots_remaining == 0;
    let wants_auto_reload = state.clip == 0
        && state.reserve > 0
        && !trigger_held
        && !rmb_held
        && state.next_primary_attack <= 0.0
        && state.burst_shots_remaining == 0;

    if wants_manual_reload || wants_auto_reload {
        begin_weapon_reload(
            &mut commands,
            &def,
            &mut state,
            &model_store,
            &mut audio,
            &mut queries.vm,
        );
    }
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn fire_weapon_round(
    commands: &mut Commands,
    time: &Time,
    perspective: CameraPerspective,
    right_handed: bool,
    def: &WeaponDef,
    state: &mut ActiveWeaponState,
    recoil: &mut PlayerRecoil,
    mut player_ctrl: Option<&mut PlayerController>,
    collision: &CachedWorldCollision,
    model_store: &mut StudioModelStore,
    sprite_store: &mut SpriteStore,
    audio: &mut CombatAudio,
    vfx: &mut CombatVfxAssets,
    queries: &mut CombatQueries,
    events: &mut CombatEvents,
) {
    let now = time.elapsed_secs();
    let is_glock = matches!(state.id, WeaponId::Glock18 | WeaponId::Glock);
    let is_glock_burst = is_glock && state.burst_mode;
    let is_famas_burst = state.id == WeaponId::Famas && state.burst_mode;
    let pre_shots = state.shots_fired;

    state.clip -= 1;
    let fov_u8 = state.current_fov.round().clamp(1.0, 120.0) as u8;
    state.next_primary_attack = state.id.effective_cycle_time(fov_u8, state.burst_mode);
    if is_glock_burst || is_famas_burst {
        state.next_secondary_attack = state.next_primary_attack;
        state.burst_shots_remaining = (state.clip.max(0) as u8).min(2);
        state.burst_timer = if is_famas_burst { 0.05 } else { 0.0 };
    }
    state.decrease_shots_timer = 0.4;

    let hash_base = time.elapsed_secs_f64().to_bits()
        ^ (u64::from(pre_shots).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let seed = hash_mix_unit(hash_base);

    // Single CHAN_WEAPON audio channel parity
    for ch_ent in &queries.audio_channel {
        commands.entity(ch_ent).despawn_recursive();
    }

    let shoot_snd = match state.id {
        WeaponId::USP45 => {
            if state.silenced {
                "weapons/usp1.wav"
            } else {
                "weapons/usp_unsil-1.wav"
            }
        }
        WeaponId::M4A1 => {
            if state.silenced {
                "weapons/m4a1-1.wav"
            } else {
                "weapons/m4a1_unsil-1.wav"
            }
        }
        WeaponId::Glock18 | WeaponId::Glock => {
            if is_glock_burst {
                "weapons/glock18-1.wav"
            } else {
                "weapons/glock18-2.wav"
            }
        }
        WeaponId::Famas => {
            if is_famas_burst {
                "weapons/famas-burst.wav"
            } else {
                def.shoot_sound
            }
        }
        _ => def.shoot_sound,
    };
    if let Some(h) = audio.audio_bank.get_or_load_sound(
        shoot_snd,
        &audio.search_paths.dirs,
        &mut audio.audio_sources,
    ) {
        commands.spawn((
            WeaponAudioChannel,
            AudioPlayer::new(h),
            PlaybackSettings::DESPAWN.with_volume(bevy::audio::Volume::new(0.42)),
        ));
    }

    let shoot_anim_idx = match state.id {
        WeaponId::USP45 => {
            if state.silenced {
                1
            } else {
                9
            }
        }
        WeaponId::M4A1 => {
            if state.silenced {
                1
            } else {
                8
            }
        }
        WeaponId::Glock18 | WeaponId::Glock => {
            if is_glock_burst {
                3
            } else {
                5
            }
        }
        _ => def.shoot_anim,
    };
    set_viewmodel_seq(model_store, &mut queries.vm, def.v_model, shoot_anim_idx);

    let Some(cam_t) = queries.camera.get_single().ok().copied() else {
        return;
    };
    let (eye_pos, player_speed, on_ground, is_ducking, player_pitch, player_yaw) =
        player_ctrl.as_deref().map_or_else(
            || (cam_t.translation(), 0.0, true, false, 0.0, 0.0),
            |p| {
                let o = p.sim.current.origin;
                let v = p.sim.current.velocity;
                (
                    Vec3::new(o[0], o[2] + p.sim.current.view_height, -o[1]),
                    v[0].hypot(v[1]),
                    p.sim.current.on_ground,
                    p.sim.current.is_ducking,
                    p.pitch,
                    p.yaw,
                )
            },
        );

    let spread_res = compute_weapon_spread(
        state.id,
        state.silenced,
        state.burst_mode,
        pre_shots,
        state.accuracy,
        (now - state.last_fire_time).max(0.0),
        state.has_fired_before,
        player_speed,
        on_ground,
        is_ducking,
        state.current_fov,
    );
    state.accuracy = spread_res.next_accuracy;
    state.last_fire_time = now;
    state.has_fired_before = true;

    // 1. Fire trace(s) BEFORE applying recoil kickback so stationary Shot #1 has zero pre-kickback pitch!
    let pellets = state.id.pellet_count().max(1);
    for pellet in 0..pellets {
        let pellet_hash = hash_base ^ (u64::from(pellet).wrapping_mul(0xD6E8_FEB8_6659_FD93));
        fire_single_bullet_trace(
            commands,
            time,
            perspective,
            right_handed,
            def,
            state.id,
            state.silenced,
            state.burst_mode,
            0,
            pellet == 0,
            spread_res.spread,
            pellet_hash,
            &cam_t,
            eye_pos,
            player_pitch,
            player_yaw,
            recoil,
            player_ctrl.as_deref_mut(),
            collision,
            model_store,
            sprite_store,
            audio,
            vfx,
            queries,
            events,
        );
    }

    // 2. Bolt-action snipers (`AWP` / `Scout`) unscope during bolt cycle while preserving `resume_zoom_fov`
    if state.id.resumes_zoom_after_shot() && state.zoom_level > 0 {
        state.resume_zoom_fov = Some(state.current_fov);
        state.zoom_level = 0;
        state.current_fov = 90.0;
    }

    // 3. Apply ReGameDLL `KickBack` AFTER trace completes
    state.shots_fired = pre_shots.saturating_add(1).min(15);
    let kick = def.recoil.select(player_speed, on_ground, is_ducking);
    recoil.apply_kickback_params(kick, state.shots_fired, seed);
    if let Some(ref mut p) = player_ctrl {
        p.trigger_third_person_shoot(0.35);
    }
}
