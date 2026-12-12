use bevy::prelude::*;

use crate::audio::{GameSearchPaths, GoldSrcAudioBank};
use crate::studio::store::StudioModelStore;
use crate::studio::world_entity::WorldStudioEntity;

use super::breakable::spawn_gibs;
use super::door_physics::orient_rotating_door_away;
use super::doors::{DOOR_AUDIO_VOLUME, compute_door_pose, spawn_door_sound};
use super::{
    AmbientAudioEntity, ButtonEntity, DefuseKitPickup, DoorEntity, DoorState, EnvRenderEntity,
    EnvShooterEntity, FireTargetEvent, TeleportDestinationEntity, TriggerHurtEntity,
    TriggerMultipleEntity, TriggerOnceEntity, TriggerPushEntity, TriggerTeleportEntity,
    spawn_ambient_player,
};

/// Handles trigger dispatch when a target name is fired.
#[allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    clippy::type_complexity
)]
pub fn handle_fire_target_events(
    mut commands: Commands,
    mut events: EventReader<FireTargetEvent>,
    mut render_query: Query<&EnvRenderEntity>,
    mut audio_query: Query<&mut AmbientAudioEntity>,
    shooter_query: Query<&EnvShooterEntity>,
    mut studio_query: Query<(
        &WorldStudioEntity,
        &mut Visibility,
        Option<&mut crate::studio::world_entity::EntityCollisionBounds>,
    )>,
    mut model_store: ResMut<StudioModelStore>,
    search_paths: Res<GameSearchPaths>,
    mut audio_bank: ResMut<GoldSrcAudioBank>,
    mut audio_sources: ResMut<Assets<AudioSource>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut door_query: Query<&mut DoorEntity>,
    mut sinks: Query<&mut AudioSink>,
) {
    for ev in events.read() {
        if ev.target.is_empty() {
            continue;
        }

        tracing::info!(target = ev.target, "Handling FireTargetEvent");

        // 1. EnvRender: Hide or modify target entities
        for render in &mut render_query {
            if render.targetname == ev.target {
                for (studio_ent, mut vis, bounds_opt) in &mut studio_query {
                    if studio_ent.targetname == render.target {
                        *vis = Visibility::Hidden;
                        if let Some(mut bounds) = bounds_opt {
                            bounds.mins = Vec3::ZERO;
                            bounds.maxs = Vec3::ZERO;
                        }
                        tracing::info!(
                            target = render.target,
                            "Hidden WorldStudioEntity and cleared collision bounds via env_render"
                        );
                    }
                }
            }
        }

        // 2. AmbientAudio: Stop looping audio or play triggered sound
        for mut ambient in &mut audio_query {
            if ambient.targetname == ev.target {
                if ambient.is_playing {
                    // Turn off looping sound (e.g. Radio opera music)
                    if let Some(player_ent) = ambient.player_entity.take() {
                        if let Ok(sink) = sinks.get_mut(player_ent) {
                            sink.stop();
                        }
                        commands.entity(player_ent).despawn_recursive();
                    }
                    ambient.is_playing = false;
                    tracing::info!(
                        sound = ambient.message,
                        "Stopped ambient_generic looping playback"
                    );
                } else if let Some(handle) = audio_bank.get_or_load_sound(
                    &ambient.message,
                    &search_paths.dirs,
                    &mut audio_sources,
                ) {
                    let spawned = spawn_ambient_player(
                        &mut commands,
                        handle,
                        ambient.is_looping,
                        ambient.spatial_scale,
                        ambient.volume,
                        ambient.position,
                    );
                    if ambient.is_looping {
                        ambient.player_entity = Some(spawned);
                        ambient.is_playing = true;
                    }
                    tracing::info!(sound = ambient.message, "Triggered ambient_generic sound");
                }
            }
        }

        // 3. EnvShooter: Shoot gib particles (e.g. feathers, debris)
        for shooter in &shooter_query {
            if shooter.targetname == ev.target {
                spawn_gibs(
                    &mut commands,
                    shooter,
                    &mut model_store,
                    &search_paths,
                    &mut images,
                    &mut materials,
                    &mut meshes,
                );
            }
        }

        // 4. Trigger doors with matching targetname (trigger_multiple / trigger_once / buttons)
        for mut door in &mut door_query {
            if door.targetname == ev.target {
                match door.state {
                    DoorState::Closed => {
                        door.state = DoorState::Opening;
                        let center = (door.bmin + door.bmax) * 0.5;
                        spawn_door_sound(
                            &mut commands,
                            door.move_sound.as_ref(),
                            center,
                            DOOR_AUDIO_VOLUME,
                            &mut audio_bank,
                            &search_paths,
                            &mut audio_sources,
                        );
                    }
                    DoorState::Open if door.is_toggle => {
                        door.state = DoorState::Closing;
                    }
                    DoorState::Open | DoorState::Opening | DoorState::Closing => {
                        // GoldSrc doors.cpp:523: Trigger activations on moving or open doors are strictly ignored!
                        // Doors must fully finish closing to TS_AT_BOTTOM (Closed) before trigger can re-open them.
                    }
                }
            }
        }
    }
}

/// Ray vs AABB intersection test.
#[must_use]
pub fn ray_intersects_aabb(
    origin: Vec3,
    dir: Vec3,
    max_dist: f32,
    bmin: Vec3,
    bmax: Vec3,
) -> Option<f32> {
    let mut tmin = 0.0f32;
    let mut tmax = max_dist;

    for axis in 0..3 {
        let (o, d, min_v, max_v) = match axis {
            0 => (origin.x, dir.x, bmin.x, bmax.x),
            1 => (origin.y, dir.y, bmin.y, bmax.y),
            _ => (origin.z, dir.z, bmin.z, bmax.z),
        };

        if d.abs() < 1e-6 {
            if o < min_v || o > max_v {
                return None;
            }
        } else {
            let inv_d = 1.0 / d;
            let mut t1 = (min_v - o) * inv_d;
            let mut t2 = (max_v - o) * inv_d;
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }
            tmin = tmin.max(t1);
            tmax = tmax.min(t2);
            if tmin > tmax {
                return None;
            }
        }
    }

    if tmin <= max_dist && tmax >= 0.0 {
        Some(tmin.max(0.0))
    } else {
        None
    }
}

/// Updates player interaction with trigger_push, trigger_hurt, trigger_multiple, and trigger_once zones.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn update_triggers_system(
    mut commands: Commands,
    time: Res<Time>,
    mut player_query: Query<&mut crate::player::PlayerController>,
    push_query: Query<&TriggerPushEntity>,
    mut hurt_query: Query<&mut TriggerHurtEntity>,
    mut multi_query: Query<&mut TriggerMultipleEntity>,
    mut once_query: Query<&mut TriggerOnceEntity>,
    tele_query: Query<&TriggerTeleportEntity>,
    dest_query: Query<&TeleportDestinationEntity>,
    mut fire_events: EventWriter<FireTargetEvent>,
    search_paths: Option<Res<GameSearchPaths>>,
    mut audio_bank: Option<ResMut<GoldSrcAudioBank>>,
    mut audio_sources: Option<ResMut<Assets<AudioSource>>>,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }

    let Ok(mut p_ctrl) = player_query.get_single_mut() else {
        return;
    };
    let gs_ori = p_ctrl.sim.current.origin;
    let p_pos = Vec3::new(gs_ori[0], gs_ori[2], -gs_ori[1]);
    let half_h = if p_ctrl.sim.current.is_ducking {
        18.0
    } else {
        36.0
    };
    let hull_overlaps = |bmin: Vec3, bmax: Vec3| -> bool {
        p_pos.x + 16.0 >= bmin.x
            && p_pos.x - 16.0 <= bmax.x
            && p_pos.y + half_h >= bmin.y
            && p_pos.y - half_h <= bmax.y
            && p_pos.z + 16.0 >= bmin.z
            && p_pos.z - 16.0 <= bmax.z
    };

    // 1. Trigger Push
    for push in &push_query {
        if hull_overlaps(push.bmin, push.bmax) {
            let gs_dir = [push.dir.x, -push.dir.z, push.dir.y];
            p_ctrl.sim.current.velocity[0] += gs_dir[0] * push.speed * dt * 5.0;
            p_ctrl.sim.current.velocity[1] += gs_dir[1] * push.speed * dt * 5.0;
            p_ctrl.sim.current.velocity[2] += gs_dir[2] * push.speed * dt * 5.0;
        }
    }

    // 2. Trigger Hurt (inflicts real damage & pain feedback)
    for mut hurt in &mut hurt_query {
        if hull_overlaps(hurt.bmin, hurt.bmax) && hurt.next_dmg_time <= time.elapsed_secs() {
            hurt.next_dmg_time = time.elapsed_secs() + 0.5;
            p_ctrl.health = (p_ctrl.health - hurt.dmg).max(0.0);
            if let (Some(paths), Some(bank), Some(sources)) = (
                search_paths.as_ref(),
                audio_bank.as_deref_mut(),
                audio_sources.as_deref_mut(),
            ) && let Some(h) =
                bank.get_or_load_sound("player/pl_pain2.wav", &paths.dirs, sources)
            {
                commands.spawn((AudioPlayer::new(h), PlaybackSettings::DESPAWN));
            }
        }
    }

    // 3. Trigger Multiple (e.g. `de_nuke` GlassDoor1..4)
    let now = time.elapsed_secs();
    for mut multi in &mut multi_query {
        if hull_overlaps(multi.bmin, multi.bmax) && now >= multi.next_trigger_time {
            multi.next_trigger_time = now + multi.wait.max(0.1);
            if !multi.target.is_empty() {
                fire_events.send(FireTargetEvent {
                    target: multi.target.clone(),
                });
            }
        }
    }

    // 4. Trigger Once
    for mut once in &mut once_query {
        if !once.triggered && hull_overlaps(once.bmin, once.bmax) {
            once.triggered = true;
            if !once.target.is_empty() {
                fire_events.send(FireTargetEvent {
                    target: once.target.clone(),
                });
            }
        }
    }

    // 5. Trigger Teleport -> info_teleport_destination
    for tele in &tele_query {
        if !tele.target.is_empty()
            && hull_overlaps(tele.bmin, tele.bmax)
            && let Some(dest) = dest_query.iter().find(|d| d.targetname == tele.target)
        {
            p_ctrl.sim.current.origin = dest.origin_gs;
            p_ctrl.sim.current.velocity = [0.0; 3];
            p_ctrl.yaw = (dest.yaw_deg - 90.0).to_radians();
            break;
        }
    }
}

/// Handles picking up map-placed `item_thighpack` defusal kits on CTs (`#Got_defuser`).
pub fn update_defuse_kit_pickups_system(
    mut commands: Commands,
    mut player_q: Query<&mut crate::player::PlayerController>,
    mut pickups: Query<&mut DefuseKitPickup>,
    search_paths: Option<Res<GameSearchPaths>>,
    mut audio_bank: Option<ResMut<GoldSrcAudioBank>>,
    mut audio_sources: Option<ResMut<Assets<AudioSource>>>,
    mut pickup_events: EventWriter<crate::hud::ItemPickupEvent>,
) {
    let Ok(mut player) = player_q.get_single_mut() else {
        return;
    };
    if player.team != goldsrc_game_cstrike::CsTeam::CounterTerrorist || player.has_defuser {
        return;
    }

    let ori = player.sim.current.origin;
    let p_center = Vec3::new(ori[0], ori[2], -ori[1]);
    for mut kit in &mut pickups {
        if !kit.collected && p_center.distance(kit.origin) <= 44.0 {
            kit.collected = true;
            player.has_defuser = true;
            player.set_center_message("#Got_defuser", 3.0);
            pickup_events.send(crate::hud::ItemPickupEvent {
                weapon_id: None,
                ammo_caliber: None,
                is_defuser: true,
                is_kevlar: false,
            });
            if let (Some(paths), Some(bank), Some(sources)) = (
                search_paths.as_ref(),
                audio_bank.as_deref_mut(),
                audio_sources.as_deref_mut(),
            ) && let Some(h) = bank.get_or_load_sound("items/kevlar.wav", &paths.dirs, sources)
            {
                commands.spawn((AudioPlayer::new(h), PlaybackSettings::DESPAWN));
            }
        }
    }
}

/// Allows the player to open/close doors and press `func_button` using the +use (E) key.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub fn interact_door_system(
    mut commands: Commands,
    keyboard: Res<ButtonInput<KeyCode>>,
    console_opt: Option<Res<crate::hud::text_channels::ConsoleOverlayState>>,
    menu_opt: Option<Res<crate::vgui2::VguiGameMenuState>>,
    buy_opt: Option<Res<crate::combat::BuyMenuState>>,
    team_opt: Option<Res<crate::vgui2::VguiTeamClassState>>,
    ui_focus: Option<Res<crate::vgui2::UiFocusState>>,
    camera_query: Query<&GlobalTransform, (With<Camera3d>, With<crate::player::PlayerController>)>,
    mut door_query: Query<&mut DoorEntity>,
    mut button_query: Query<&mut ButtonEntity>,
    mut fire_events: EventWriter<FireTargetEvent>,
    search_paths: Res<GameSearchPaths>,
    mut audio_bank: ResMut<GoldSrcAudioBank>,
    mut audio_sources: ResMut<Assets<AudioSource>>,
) {
    const USE_REACH: f32 = 80.0;

    let ui_open = ui_focus.as_ref().is_some_and(|u| u.any_blocking_ui())
        || console_opt.as_ref().is_some_and(|c| c.open)
        || menu_opt.as_ref().is_some_and(|m| m.open)
        || buy_opt.as_ref().is_some_and(|b| b.is_open())
        || team_opt
            .as_ref()
            .is_some_and(|t| **t != crate::vgui2::VguiTeamClassState::Closed);
    if ui_open || !keyboard.just_pressed(KeyCode::KeyE) {
        return;
    }

    let Ok(cam_t) = camera_query.get_single() else {
        return;
    };
    let cam_pos = cam_t.translation();
    let cam_forward = cam_t.forward().as_vec3();

    let mut matched_targetname: Option<String> = None;
    let mut used_any = false;

    for mut btn in &mut button_query {
        if btn.is_pressed {
            continue;
        }
        let offset = btn.move_dir * (btn.move_distance * btn.progress);
        if ray_intersects_aabb(
            cam_pos,
            cam_forward,
            USE_REACH,
            btn.bmin + offset - Vec3::splat(8.0),
            btn.bmax + offset + Vec3::splat(8.0),
        )
        .is_some()
        {
            btn.is_pressed = true;
            btn.wait_timer = btn.wait.max(0.1);
            used_any = true;
            if !btn.target.is_empty() {
                fire_events.send(FireTargetEvent {
                    target: btn.target.clone(),
                });
            }
            if let Some(h) = audio_bank.get_or_load_sound(
                &btn.press_sound,
                &search_paths.dirs,
                &mut audio_sources,
            ) {
                let center = (btn.bmin + btn.bmax) * 0.5 + offset;
                commands.spawn((
                    AudioPlayer::new(h),
                    PlaybackSettings::DESPAWN.with_spatial(true),
                    Transform::from_translation(center),
                ));
            }
            break;
        }
    }

    for mut door in &mut door_query {
        if used_any {
            break;
        }
        // GoldSrc parity: Only doors with SF_DOOR_USE_ONLY (spawnflags & 256) accept +use (E).
        // Sliding doors with triggers (de_nuke) or touch-only doors (de_inferno) ignore +use!
        if !door.use_only {
            continue;
        }

        let (vis_pos, _) = compute_door_pose(&door, door.current_progress);
        let center = (door.bmin + door.bmax) * 0.5 + vis_pos;
        if cam_pos.distance(center) > USE_REACH + 64.0 {
            continue;
        }

        if ray_intersects_aabb(
            cam_pos,
            cam_forward,
            USE_REACH,
            door.bmin + vis_pos - Vec3::splat(16.0),
            door.bmax + vis_pos + Vec3::splat(16.0),
        )
        .is_some()
        {
            if !door.targetname.is_empty() {
                matched_targetname = Some(door.targetname.clone());
            }
            match door.state {
                DoorState::Closed => {
                    orient_rotating_door_away(&mut door, cam_pos);
                    door.state = DoorState::Opening;
                    used_any = true;
                    if let Some(ref snd) = door.move_sound
                        && let Some(h) = audio_bank.get_or_load_sound(
                            snd,
                            &search_paths.dirs,
                            &mut audio_sources,
                        )
                    {
                        commands.spawn((
                            AudioPlayer::new(h),
                            PlaybackSettings::DESPAWN.with_spatial(true),
                            Transform::from_translation(center),
                        ));
                    }
                }
                DoorState::Open => {
                    // ReGameDLL doors.cpp:462: Only SF_DOOR_NO_AUTO_RETURN (is_toggle) doors can be manually closed via USE.
                    // Auto-return doors (e.g. de_inferno wait=4) ignore USE while open and return automatically.
                    if door.is_toggle {
                        door.state = DoorState::Closing;
                        used_any = true;
                        spawn_door_sound(
                            &mut commands,
                            door.move_sound.as_ref(),
                            center,
                            DOOR_AUDIO_VOLUME,
                            &mut audio_bank,
                            &search_paths,
                            &mut audio_sources,
                        );
                    }
                }
                DoorState::Closing | DoorState::Opening => {
                    // GoldSrc doors.cpp:523: USE is ignored while door is moving.
                }
            }
            break;
        }
    }

    if let Some(group) = matched_targetname {
        for mut door in &mut door_query {
            if door.targetname == group && door.state == DoorState::Closed {
                door.state = DoorState::Opening;
            }
        }
    }

    // GoldSrc PlayerUse audio parity: wpn_select on success, wpn_denyselect on empty/fail
    let use_snd = if used_any {
        "common/wpn_select.wav"
    } else {
        "common/wpn_denyselect.wav"
    };
    if let Some(h) = audio_bank.get_or_load_sound(use_snd, &search_paths.dirs, &mut audio_sources) {
        commands.spawn((
            AudioPlayer::new(h),
            PlaybackSettings::DESPAWN.with_volume(bevy::audio::Volume::new(0.55)),
        ));
    }
}
