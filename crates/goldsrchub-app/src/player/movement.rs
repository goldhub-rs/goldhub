use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::prelude::*;
use goldsrc_engine_physics::{
    BspWorldCollision, EntityCompositeTrace, IN_BACK, IN_DUCK, IN_FORWARD, IN_JUMP, IN_MOVELEFT,
    IN_MOVERIGHT, IN_SPEED, IN_USE, PlayerCmd, WorldTrace,
};
use goldsrc_server_cstrike::{CsServerRules, HubSimBlackboardRes, run_hub_sim_tick};

use super::camera_fx::{CameraControlMode, CameraPerspective};
use super::collision::{CachedWorldCollision, FallbackFlatWorld, aabb_overlaps_player_hull};
use super::damage::PlayerController;

#[derive(bevy::ecs::system::SystemParam)]
pub struct ZoneQueries<'w, 's> {
    pub bomb_zones: Query<'w, 's, &'static crate::entity::BombTargetZoneEntity>,
    pub bomb_points: Query<'w, 's, &'static crate::entity::BombTargetPointEntity>,
    pub rescue_zones: Query<'w, 's, &'static crate::entity::HostageRescueZoneEntity>,
    pub buy_zones: Query<'w, 's, &'static crate::entity::BuyZoneEntity>,
    pub vip_zones: Query<'w, 's, &'static crate::entity::VipSafetyZoneEntity>,
    pub escape_zones: Query<'w, 's, &'static crate::entity::EscapeZoneEntity>,
    pub bomb_params: Option<Res<'w, crate::entity::BombMapParams>>,
    pub console: Option<Res<'w, crate::hud::text_channels::ConsoleOverlayState>>,
    pub game_menu: Option<Res<'w, crate::vgui2::VguiGameMenuState>>,
    pub team_menu: Option<Res<'w, crate::vgui2::VguiTeamClassState>>,
    pub buy_menu: Option<Res<'w, crate::combat::buy::BuyMenuState>>,
    pub ui_focus: Option<Res<'w, crate::vgui2::UiFocusState>>,
    pub conn_state: Option<Res<'w, crate::vgui2::ConnectionState>>,
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub fn player_movement_system(
    time: Res<Time>,
    mode: Res<CameraControlMode>,
    perspective: Res<CameraPerspective>,
    mut collision_res: ResMut<CachedWorldCollision>,
    keyboard: Res<ButtonInput<KeyCode>>,
    mouse_motion: Res<AccumulatedMouseMotion>,
    mut query: Query<(
        &mut Transform,
        &mut PlayerController,
        Option<&crate::combat::PlayerRecoil>,
        Option<&crate::combat::ActiveWeaponState>,
    )>,
    zones: ZoneQueries,
    solid_query: Query<
        (
            &Transform,
            &crate::studio::EntityCollisionBounds,
            &crate::studio::WorldStudioEntity,
        ),
        Without<PlayerController>,
    >,
    mut commands: Commands,
    mut audio_bank: ResMut<crate::audio::GoldSrcAudioBank>,
    mut audio_sources: ResMut<Assets<AudioSource>>,
    search_paths: Res<crate::audio::GameSearchPaths>,
    mut sim_bb: ResMut<HubSimBlackboardRes>,
    mut server_rules: ResMut<CsServerRules>,
) {
    if *mode != CameraControlMode::Player {
        return;
    }

    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }

    // Populate preallocated scratch buffer of active solid studio entities
    collision_res.solid_entities.clear();
    for (ent_trans, bounds, studio_ent) in &solid_query {
        if !studio_ent.is_solid {
            continue;
        }
        let p = ent_trans.translation;
        // Bevy to GoldSrc: gx = p.x, gy = -p.z, gz = p.y
        let gx = p.x;
        let gy = -p.z;
        let gz = p.y;
        let gs_mins = [gx + bounds.mins.x, gy - bounds.maxs.z, gz + bounds.mins.y];
        let gs_maxs = [gx + bounds.maxs.x, gy - bounds.mins.z, gz + bounds.maxs.y];
        collision_res.solid_entities.push((gs_mins, gs_maxs));
    }

    let has_bomb_brushes = !zones.bomb_zones.is_empty();

    for (mut transform, mut player, recoil, active_weapon) in &mut query {
        player.tick_effects(dt);

        if !player.is_active {
            continue;
        }

        // Update ReGameDLL zone flags (`m_bInBombZone`, `m_bInBuyZone`, `m_bInRescueZone`, VIP/Escape)
        let ori = player.sim.current.origin;
        let p_bevy = Vec3::new(ori[0], ori[2], -ori[1]);
        player.in_bomb_zone = if has_bomb_brushes {
            zones
                .bomb_zones
                .iter()
                .any(|z| aabb_overlaps_player_hull(p_bevy, z.bmin, z.bmax))
        } else {
            zones
                .bomb_points
                .iter()
                .any(|pt| p_bevy.distance(pt.origin) <= pt.radius)
        };
        player.in_rescue_zone = zones
            .rescue_zones
            .iter()
            .any(|z| aabb_overlaps_player_hull(p_bevy, z.bmin, z.bmax));
        player.in_vip_safety_zone = zones
            .vip_zones
            .iter()
            .any(|z| aabb_overlaps_player_hull(p_bevy, z.bmin, z.bmax));
        player.in_escape_zone = zones
            .escape_zones
            .iter()
            .any(|z| aabb_overlaps_player_hull(p_bevy, z.bmin, z.bmax));

        let team_blocked = zones
            .bomb_params
            .as_ref()
            .is_some_and(|bp| match player.team {
                goldsrc_game_cstrike::CsTeam::CounterTerrorist => bp.ct_cant_buy,
                goldsrc_game_cstrike::CsTeam::Terrorist => bp.t_cant_buy,
                _ => false,
            });
        player.in_buy_zone = !team_blocked
            && (zones.buy_zones.is_empty()
                || zones
                    .buy_zones
                    .iter()
                    .any(|z| aabb_overlaps_player_hull(p_bevy, z.bmin, z.bmax)));

        // Freeze horizontal movement (`maxspeed = 1.0`) while actively arming C4
        let arming_c4 = active_weapon.is_some_and(|w| w.c4_arming);
        player.sim.vars.maxspeed = if arming_c4 {
            1.0
        } else {
            active_weapon.map_or(250.0, |w| {
                let fov_u8 = w.current_fov.round().clamp(1.0, 120.0) as u8;
                w.id.effective_max_speed(fov_u8)
            })
        };

        let ui_blocks_movement = zones.ui_focus.as_ref().is_some_and(|u| u.blocks_movement())
            || zones.console.as_ref().is_some_and(|c| c.open)
            || zones.game_menu.as_ref().is_some_and(|m| m.open)
            || zones
                .team_menu
                .as_ref()
                .is_some_and(|t| **t != crate::vgui2::VguiTeamClassState::Closed);
        let ui_blocks_use = ui_blocks_movement
            || zones.ui_focus.as_ref().is_some_and(|u| u.any_blocking_ui())
            || zones.buy_menu.as_ref().is_some_and(|b| b.is_open());
        let is_dead = player.health <= 0.0;

        // 1. Mouse Look: Pitch and Yaw (with zoom_sensitivity_ratio proportional scaling)
        let mouse_delta = if ui_blocks_movement || is_dead {
            Vec2::ZERO
        } else {
            mouse_motion.delta
        };
        if mouse_delta.length_squared() > 0.0 {
            let zoom_sens = active_weapon.map_or(1.0, |w| (w.current_fov / 90.0).clamp(0.1, 1.0));
            let sens = player.mouse_sensitivity * zoom_sens;
            player.yaw -= mouse_delta.x * sens;
            player.pitch = (player.pitch - mouse_delta.y * sens)
                .clamp(-89.0_f32.to_radians(), 89.0_f32.to_radians());
        }

        // GoldSrc angles: pitch in degrees [-89, 89], yaw in degrees [0, 360]
        // In GoldSrc convention (and angle_vectors): negative pitch is looking UP (-sp > 0 -> +Z).
        // In Bevy mouse look, looking up gives positive player.pitch.
        // Therefore, pitch_deg must be inverted to match GoldSrc coordinate convention.
        let pitch_deg = -player.pitch.to_degrees();
        let yaw_deg = (player.yaw.to_degrees() + 90.0).rem_euclid(360.0);

        // 2. Keyboard Input mapping to PlayerCmd
        let mut forward_move = 0.0f32;
        let mut side_move = 0.0f32;
        let mut buttons = 0u32;
        let move_scale = player.sim.vars.maxspeed;

        if !ui_blocks_movement && !is_dead {
            if keyboard.pressed(KeyCode::KeyW) {
                forward_move += move_scale;
                buttons |= IN_FORWARD;
            }
            if keyboard.pressed(KeyCode::KeyS) {
                forward_move -= move_scale;
                buttons |= IN_BACK;
            }
            if keyboard.pressed(KeyCode::KeyA) {
                side_move -= move_scale;
                buttons |= IN_MOVELEFT;
            }
            if keyboard.pressed(KeyCode::KeyD) {
                side_move += move_scale;
                buttons |= IN_MOVERIGHT;
            }
            if keyboard.pressed(KeyCode::Space) {
                buttons |= IN_JUMP;
            }
            if keyboard.just_pressed(KeyCode::Space) {
                player.latched_buttons |= IN_JUMP;
            }
            if keyboard.pressed(KeyCode::ControlLeft) || keyboard.pressed(KeyCode::KeyC) {
                buttons |= IN_DUCK;
            }
            if keyboard.just_pressed(KeyCode::ControlLeft) || keyboard.just_pressed(KeyCode::KeyC) {
                player.latched_buttons |= IN_DUCK;
            }
            if keyboard.pressed(KeyCode::ShiftLeft) || keyboard.pressed(KeyCode::ShiftRight) {
                buttons |= IN_SPEED;
            }
            if !ui_blocks_use && keyboard.pressed(KeyCode::KeyE) {
                buttons |= IN_USE;
            }
        }

        // Preserve sub-frame 1-tick pulses (duck/jump taps) when render FPS > 128 Hz
        let will_tick = (player.sim.accumulator + dt.min(player.sim.dt * 8.0)) >= player.sim.dt;
        if will_tick {
            buttons |= player.latched_buttons;
            player.latched_buttons = 0;
        }

        let cmd = PlayerCmd {
            forward_move,
            side_move,
            up_move: 0.0,
            buttons,
            view_angles: [pitch_deg, yaw_deg, 0.0],
            msec: 0,
            impulse: 0,
            weapon_select: 0,
        };

        // 3. Advance fixed 128 Hz simulation via monomorphic stitch-core SMA U-cycle pipeline
        let connected = zones
            .conn_state
            .as_ref()
            .is_none_or(|c| **c == crate::vgui2::ConnectionState::Connected);
        let bb = &mut sim_bb.inner.0;
        bb.sim = player.sim.clone();
        bb.ui_blocks_movement = ui_blocks_movement;
        bb.connected = connected;
        bb.player_active = player.is_active && !is_dead;
        bb.outbox.drain(|_| {});

        let _sma_outcome = if let Some(ref col_model) = collision_res.model {
            let bsp_world = BspWorldCollision::new(col_model);
            let composite = EntityCompositeTrace::new(&bsp_world, &collision_res.solid_entities);
            run_hub_sim_tick(bb, &mut server_rules, &composite, cmd, dt)
        } else {
            let flat_world = FallbackFlatWorld;
            let composite = EntityCompositeTrace::new(&flat_world, &collision_res.solid_entities);
            run_hub_sim_tick(bb, &mut server_rules, &composite, cmd, dt)
        };
        bb.outbox.drain(|_| {});
        player.sim = bb.sim.clone();

        // 4. ReGameDLL authentic fall damage (`PM_PLAYER_MAX_SAFE_FALL_SPEED = 580.0`)
        let pre_land_fvel = player
            .sim
            .previous
            .fall_velocity
            .max(-player.sim.previous.velocity[2]);
        let just_landed = !player.sim.previous.on_ground && player.sim.current.on_ground;
        player.was_on_ground = player.sim.current.on_ground;
        if just_landed && pre_land_fvel > 580.0 {
            let dmg =
                ((pre_land_fvel - 580.0) * (100.0 / (1024.0 - 580.0)) * 1.25).clamp(1.0, 100.0);
            player.health = (player.health - dmg).max(0.0);
            let pain_idx = ((pre_land_fvel as usize) % 3) + 1;
            let pain_snd = if player.health <= 0.0 {
                "common/bodysplat.wav"
            } else {
                match pain_idx {
                    1 => "player/bhit_flesh-1.wav",
                    2 => "player/bhit_flesh-2.wav",
                    _ => "player/bhit_flesh-3.wav",
                }
            };
            if let Some(h) =
                audio_bank.get_or_load_sound(pain_snd, &search_paths.dirs, &mut audio_sources)
            {
                commands.spawn((AudioPlayer::new(h), PlaybackSettings::DESPAWN));
            }
        }

        // 5. Interpolate origin & view height for smooth sub-frame rendering, then apply GoldSrc `oldz`
        // stair-step / post-duck rise smoothing (150 u/s strictly when grounded, preserving instant `dd`!)
        let (gs_pos, view_h) = player.sim.interpolate_for_render();
        let sim_z = gs_pos[2];
        let rise_delta = sim_z - player.view_old_z;
        if player.sim.current.on_ground && rise_delta > 0.0 && rise_delta <= 20.0 {
            player.view_old_z = (player.view_old_z + dt * 150.0)
                .min(sim_z)
                .max(sim_z - 18.0);
        } else {
            player.view_old_z = sim_z;
        }

        // 6. Coordinate system transformation from GoldSrc (Z-up) to Bevy (Y-up)
        let eye_pos = Vec3::new(gs_pos[0], player.view_old_z + view_h, -gs_pos[1]);
        let (recoil_pitch, recoil_yaw) = recoil.map_or((0.0, 0.0), |r| {
            (r.punch_pitch.to_radians(), r.punch_yaw.to_radians())
        });
        // Combine weapon kickback recoil with physical impact landing punch (pitch and roll)
        let sim_punch = player.sim.current.punch_angle;
        let landing_pitch = sim_punch[0].to_radians();
        let landing_roll = sim_punch[2].to_radians();

        let shake_p = if player.screen_shake_timer > 0.0 {
            (time.elapsed_secs() * 55.0).sin() * player.screen_shake_amp
        } else {
            0.0
        };
        let shake_r = if player.screen_shake_timer > 0.0 {
            (time.elapsed_secs() * 41.0).cos() * player.screen_shake_amp * 0.6
        } else {
            0.0
        };

        let total_pitch = player.pitch + recoil_pitch - landing_pitch + shake_p;
        let total_yaw = player.yaw + recoil_yaw;
        let total_roll = landing_roll + shake_r;

        let cam_rot = Quat::from_rotation_y(total_yaw)
            * Quat::from_rotation_x(total_pitch)
            * Quat::from_rotation_z(total_roll);

        // Support GoldSrc Third-Person View (cam_idealdist = 64) with wall-clip protection
        let final_pos = if *perspective == CameraPerspective::ThirdPerson {
            const THIRD_PERSON_DIST: f32 = 64.0;
            let back_dir = cam_rot * Vec3::Z;
            let target_pos = eye_pos + back_dir * THIRD_PERSON_DIST;

            if collision_res.is_loaded() {
                let gs_eye = [eye_pos.x, -eye_pos.z, eye_pos.y];
                let gs_target = [target_pos.x, -target_pos.z, target_pos.y];
                let tr = collision_res.trace_player_hull(gs_eye, gs_target, 0);
                if tr.fraction < 1.0 {
                    let clipped_dist = (tr.fraction * THIRD_PERSON_DIST - 4.0).max(8.0);
                    eye_pos + back_dir * clipped_dist
                } else {
                    target_pos
                }
            } else {
                target_pos
            }
        } else if is_dead {
            eye_pos - Vec3::Y * 20.0
        } else {
            eye_pos
        };

        transform.translation = final_pos;
        transform.rotation = if is_dead {
            cam_rot * Quat::from_rotation_z(80.0_f32.to_radians())
        } else {
            cam_rot
        };
    }
}

/// Parses player spawn coordinates matching `team` (with fallback to any valid spawn) from BSP entities lump.
#[must_use]
pub fn parse_player_spawn_for_team(
    entities_raw: &[u8],
    team: goldsrc_game_cstrike::CsTeam,
) -> Option<([f32; 3], f32)> {
    let target_classname = match team {
        goldsrc_game_cstrike::CsTeam::Terrorist => "info_player_deathmatch",
        _ => "info_player_start",
    };
    let mut fallback: Option<([f32; 3], f32)> = None;
    let entities_str = std::str::from_utf8(entities_raw).ok()?;

    for block in entities_str.split('}') {
        let mut classname = "";
        let mut origin = None;
        let mut angle = 0.0f32;

        for line in block.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with("\"classname\"")
                && let Some(c_str) = trimmed.split('"').nth(3)
            {
                classname = c_str;
            } else if trimmed.starts_with("\"origin\"")
                && let Some(o_str) = trimmed.split('"').nth(3)
            {
                let mut parts = o_str.split_whitespace();
                if let (Some(x), Some(y), Some(z)) = (parts.next(), parts.next(), parts.next())
                    && let (Ok(fx), Ok(fy), Ok(fz)) =
                        (x.parse::<f32>(), y.parse::<f32>(), z.parse::<f32>())
                {
                    origin = Some([fx, fy, fz]);
                }
            } else if trimmed.starts_with("\"angle\"")
                && let Some(a_str) = trimmed.split('"').nth(3)
                && let Ok(fa) = a_str.parse::<f32>()
            {
                angle = fa;
            }
        }

        if let Some(orig) = origin
            && (classname == "info_player_start" || classname == "info_player_deathmatch")
        {
            if classname == target_classname {
                return Some((orig, angle));
            }
            if fallback.is_none() {
                fallback = Some((orig, angle));
            }
        }
    }

    fallback
}

/// Parses player spawn coordinates (`info_player_start` / `info_player_deathmatch`) from BSP entities lump.
#[must_use]
pub fn parse_first_player_spawn(entities_raw: &[u8]) -> Option<([f32; 3], f32)> {
    let entities_str = std::str::from_utf8(entities_raw).ok()?;

    for block in entities_str.split('}') {
        let mut is_spawn = false;
        let mut origin = None;
        let mut angle = 0.0f32;

        for line in block.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with("\"classname\"")
                && let Some(c_str) = trimmed.split('"').nth(3)
                && (c_str == "info_player_start" || c_str == "info_player_deathmatch")
            {
                is_spawn = true;
            } else if trimmed.starts_with("\"origin\"")
                && let Some(o_str) = trimmed.split('"').nth(3)
            {
                let mut parts = o_str.split_whitespace();
                if let (Some(x), Some(y), Some(z)) = (parts.next(), parts.next(), parts.next())
                    && let (Ok(fx), Ok(fy), Ok(fz)) =
                        (x.parse::<f32>(), y.parse::<f32>(), z.parse::<f32>())
                {
                    origin = Some([fx, fy, fz]);
                }
            } else if trimmed.starts_with("\"angle\"")
                && let Some(a_str) = trimmed.split('"').nth(3)
                && let Ok(fa) = a_str.parse::<f32>()
            {
                angle = fa;
            }
        }

        if is_spawn && let Some(orig) = origin {
            return Some((orig, angle));
        }
    }

    None
}

/// Resets player health, armor, flash/shake effects, defuser state, and spawn position on round restart.
pub fn handle_round_reset_player_system(
    mut reset_events: EventReader<crate::entity::RoundResetEvent>,
    entities_lump: Option<Res<crate::studio::BspEntitiesLump>>,
    mut query: Query<&mut PlayerController>,
) {
    if reset_events.read().last().is_none() {
        return;
    }
    for mut player in &mut query {
        player.health = 100.0;
        player.armor = 100.0;
        player.flash_blind_alpha = 0.0;
        player.flash_hold_remaining = 0.0;
        player.flash_fade_duration = 0.0;
        player.flash_fade_elapsed = 0.0;
        player.screen_shake_timer = 0.0;
        player.screen_shake_amp = 0.0;
        player.anim_shoot_timer = 0.0;
        player.anim_shoot_retrigger = false;
        player.latched_buttons = 0;
        player.has_defuser = player.team == goldsrc_game_cstrike::CsTeam::CounterTerrorist;
        if let Some(ref lump) = entities_lump
            && let Some((gs_origin, gs_angle)) = parse_player_spawn_for_team(&lump.0, player.team)
        {
            let origin = [gs_origin[0], gs_origin[1], gs_origin[2] + 18.0];
            player.sim.current.origin = origin;
            player.sim.previous.origin = origin;
            player.sim.current.velocity = [0.0; 3];
            player.sim.previous.velocity = [0.0; 3];
            player.sim.current.is_ducking = false;
            player.sim.current.in_duck = false;
            player.sim.current.duck_time_ms = 0.0;
            player.sim.current.view_height = goldsrc_engine_physics::VEC_VIEW_STANDING;
            player.sim.previous.is_ducking = false;
            player.sim.previous.in_duck = false;
            player.sim.previous.duck_time_ms = 0.0;
            player.sim.previous.view_height = goldsrc_engine_physics::VEC_VIEW_STANDING;
            player.view_old_z = origin[2];
            player.yaw = (gs_angle - 90.0).to_radians();
            player.pitch = 0.0;
        }
    }
}

/// `FixedUpdate` SMA simulation tick driving [`CsServerRules`] when not actively stepped by
/// `player_movement_system` (e.g., Spectator mode or headless simulation).
pub fn fixed_server_rules_sma_tick(
    time: Res<Time<Fixed>>,
    mode: Res<CameraControlMode>,
    collision_res: Res<CachedWorldCollision>,
    ui_focus: Option<Res<crate::vgui2::UiFocusState>>,
    conn_state: Option<Res<crate::vgui2::ConnectionState>>,
    mut sim_bb: ResMut<HubSimBlackboardRes>,
    mut server_rules: ResMut<CsServerRules>,
) {
    if *mode == CameraControlMode::Player {
        return;
    }
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }
    let bb = &mut sim_bb.inner.0;
    bb.ui_blocks_movement = ui_focus.as_ref().is_some_and(|u| u.blocks_movement());
    bb.connected = conn_state
        .as_ref()
        .is_none_or(|c| **c == crate::vgui2::ConnectionState::Connected);
    bb.player_active = false;
    bb.outbox.drain(|_| {});
    let _ = run_hub_sim_tick(
        bb,
        &mut server_rules,
        &*collision_res,
        PlayerCmd::default(),
        dt,
    );
    bb.outbox.drain(|_| {});
}
