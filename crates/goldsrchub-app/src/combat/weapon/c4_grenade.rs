use super::viewmodel_fx::play_ui_sound;
use super::{
    CombatAudio, CombatEvents, CombatVfxAssets, PlantedC4, PlantedC4BeepChannel, SmokingCanister,
    WeaponMenuBlockers,
};
use crate::audio::{GameSearchPaths, GoldSrcAudioBank};
use crate::entity::{
    BombMapParams, BreakEntityEvent, BreakableEntity, FireTargetEvent, ScenarioMapData,
};
use crate::player::{CachedWorldCollision, PlayerController};
use crate::sprite::{
    SpriteStore, spawn_black_smoke_puff, spawn_c4_explosion_sprites, spawn_delayed_smoke,
    spawn_ledglow_sprite, spawn_scorch_decal, spawn_spark_shower,
};
use crate::studio::animation::StudioAnimatedModel;
use crate::studio::world_entity::HostageEntity;
use bevy::prelude::*;

/// Applies ReGameDLL-style spherical blast damage to breakables, hostages, and the local player.
#[allow(clippy::too_many_arguments)]
pub(super) fn apply_explosion_radius_damage(
    pos: Vec3,
    max_damage: f32,
    blast_radius: f32,
    shake_duration: f32,
    shake_amp: f32,
    _collision: &CachedWorldCollision,
    breakable_query: &mut Query<(Entity, &mut BreakableEntity)>,
    hostage_query: &mut Query<(
        Entity,
        &mut HostageEntity,
        &mut StudioAnimatedModel,
        &GlobalTransform,
    )>,
    player_query: &mut Query<&mut PlayerController>,
    fire_events: &mut EventWriter<FireTargetEvent>,
    break_events: &mut EventWriter<BreakEntityEvent>,
) {
    for (_b_ent, mut b) in breakable_query.iter_mut() {
        if b.is_broken {
            continue;
        }
        let center = (b.bmin + b.bmax) * 0.5;
        let dist = center.distance(pos);
        if dist < blast_radius {
            let dmg = (1.0 - (dist / blast_radius)) * max_damage;
            b.health -= dmg;
            if b.health <= 0.0 {
                b.is_broken = true;
                break_events.send(BreakEntityEvent {
                    origin: center,
                    material: b.material,
                    model: b.model.clone(),
                    explodemagnitude: b.explodemagnitude,
                });
                fire_events.send(FireTargetEvent {
                    target: b.target.clone(),
                });
            }
        }
    }

    for (_h_ent, mut hostage, mut anim, ht) in hostage_query.iter_mut() {
        if hostage.is_dead {
            continue;
        }
        let dist = ht.translation().distance(pos);
        if dist < blast_radius {
            let dmg = (1.0 - (dist / blast_radius)) * max_damage;
            hostage.health -= dmg;
            if hostage.health <= 0.0 {
                hostage.is_dead = true;
                anim.set_sequence(31, 24.0, false);
                if let Ok(mut pc) = player_query.get_single_mut() {
                    pc.apply_hostage_penalty(dmg, true);
                }
            } else {
                anim.set_sequence(7, 30.0, false);
                if let Ok(mut pc) = player_query.get_single_mut() {
                    pc.apply_hostage_penalty(dmg, false);
                }
            }
        }
    }

    for mut player in player_query.iter_mut() {
        let ori = player.sim.current.origin;
        let player_pos = Vec3::new(ori[0], ori[2], -ori[1]);
        let dist = player_pos.distance(pos);
        if dist < blast_radius {
            let falloff = (1.0 - (dist / blast_radius)).clamp(0.0, 1.0);
            let dmg = max_damage * falloff;
            player.apply_blast_damage(dmg);
            player.screen_shake_timer = player.screen_shake_timer.max(shake_duration);
            player.screen_shake_amp = player.screen_shake_amp.max(shake_amp * falloff);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn detonate_planted_c4(
    commands: &mut Commands,
    ent: Entity,
    pos: Vec3,
    bomb_radius: f32,
    collision: &CachedWorldCollision,
    beep_channels: &Query<Entity, With<PlantedC4BeepChannel>>,
    search_paths: &GameSearchPaths,
    audio_bank: &mut GoldSrcAudioBank,
    audio_sources: &mut Assets<AudioSource>,
    sprite_store: &mut SpriteStore,
    images: &mut ResMut<Assets<Image>>,
    materials: &mut ResMut<Assets<StandardMaterial>>,
    meshes: &mut ResMut<Assets<Mesh>>,
    breakable_query: &mut Query<(Entity, &mut BreakableEntity)>,
    hostage_query: &mut Query<(
        Entity,
        &mut HostageEntity,
        &mut StudioAnimatedModel,
        &GlobalTransform,
    )>,
    player_query: &mut Query<&mut PlayerController>,
    fire_events: &mut EventWriter<FireTargetEvent>,
    break_events: &mut EventWriter<BreakEntityEvent>,
) {
    for ch in beep_channels.iter() {
        commands.entity(ch).despawn();
    }
    if let Some(h) =
        audio_bank.get_or_load_sound("weapons/c4_explode1.wav", &search_paths.dirs, audio_sources)
    {
        commands.spawn((
            AudioPlayer::new(h),
            PlaybackSettings::DESPAWN.with_volume(bevy::audio::Volume::new(1.0)),
        ));
    }
    spawn_c4_explosion_sprites(
        commands,
        pos,
        sprite_store,
        search_paths,
        images,
        materials,
        meshes,
    );
    spawn_scorch_decal(
        commands,
        pos,
        Vec3::Y,
        sprite_store,
        search_paths,
        images,
        materials,
        meshes,
    );
    spawn_spark_shower(commands, pos, Vec3::Y, pos.x.to_bits() ^ pos.z.to_bits());
    spawn_delayed_smoke(commands, pos, 0.85, 7.5, 12.0, "sprites/steam1.spr");

    commands.spawn((
        PointLight {
            color: Color::srgb(1.0, 0.7, 0.25),
            intensity: 90_000.0,
            range: 1400.0,
            shadows_enabled: false,
            ..default()
        },
        Transform::from_translation(pos + Vec3::Y * 24.0),
        crate::entity::ExplosionFlash {
            lifetime: 0.0,
            max_lifetime: 0.65,
            initial_intensity: 90_000.0,
        },
    ));

    let effective_radius = bomb_radius.max(100.0) * 3.5;
    apply_explosion_radius_damage(
        pos,
        bomb_radius.max(100.0),
        effective_radius,
        1.2,
        0.08,
        collision,
        breakable_query,
        hostage_query,
        player_query,
        fire_events,
        break_events,
    );
    commands.entity(ent).despawn_recursive();
}

/// Ticks planted C4 countdown (`C4Think`: `c4_beep1..5.wav`, `MOVETYPE_TOSS` gravity settle, `E` defuse `5s`/`10s`).
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub fn update_planted_c4_system(
    mut commands: Commands,
    time: Res<Time>,
    keyboard: Res<ButtonInput<KeyCode>>,
    collision_res: Res<CachedWorldCollision>,
    bomb_params: Res<BombMapParams>,
    mut scenario_map: Option<ResMut<ScenarioMapData>>,
    mut audio: CombatAudio,
    mut sprite_store: ResMut<SpriteStore>,
    mut vfx: CombatVfxAssets,
    beep_channels: Query<Entity, With<PlantedC4BeepChannel>>,
    mut breakable_query: Query<(Entity, &mut BreakableEntity)>,
    mut hostage_query: Query<(
        Entity,
        &mut HostageEntity,
        &mut StudioAnimatedModel,
        &GlobalTransform,
    )>,
    mut player_query: Query<&mut PlayerController>,
    mut events: CombatEvents,
    mut query: Query<(Entity, &mut PlantedC4, &mut Transform)>,
    blockers: WeaponMenuBlockers,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }
    let console_open = blockers.is_blocked();

    for (ent, mut c4, mut tf) in &mut query {
        // Continuous `MOVETYPE_TOSS` gravity check so C4 drops to floor if a supporting box breaks
        if collision_res.is_loaded() {
            use goldsrc_engine_physics::WorldTrace;
            let p = tf.translation;
            let support =
                collision_res.trace_player_hull([p.x, -p.z, p.y + 1.0], [p.x, -p.z, p.y - 2.0], 0);
            if support.fraction < 1.0 && support.normal[2] > 0.7 {
                c4.on_ground = true;
                c4.velocity = Vec3::ZERO;
                tf.translation.y = support.endpos[2];
            } else {
                c4.on_ground = false;
                c4.velocity.y -= 800.0 * dt;
                let next_p = p + c4.velocity * dt;
                let fall_tr = collision_res.trace_player_hull(
                    [p.x, -p.z, p.y],
                    [next_p.x, -next_p.z, next_p.y],
                    0,
                );
                if fall_tr.fraction < 1.0 {
                    c4.velocity = Vec3::ZERO;
                    c4.on_ground = true;
                    tf.translation =
                        Vec3::new(fall_tr.endpos[0], fall_tr.endpos[2], -fall_tr.endpos[1]);
                } else {
                    tf.translation = next_p;
                }
            }
        }

        c4.timer -= dt;
        c4.beep_timer -= dt;
        c4.blink_timer -= dt;
        let pos = tf.translation;

        // CT +use (`E` key) C4 defusal (`5s` with kit, `10s` without)
        let use_held = !console_open && keyboard.pressed(KeyCode::KeyE);
        if let Ok(mut player) = player_query.get_single_mut() {
            let p_ori = player.sim.current.origin;
            let p_eye = Vec3::new(
                p_ori[0],
                p_ori[2] + player.sim.current.view_height,
                -p_ori[1],
            );
            let p_fwd = (Quat::from_rotation_y(player.yaw) * Quat::from_rotation_x(player.pitch))
                * Vec3::NEG_Z;
            let to_c4 = pos - p_eye;
            let dist = Vec3::new(p_ori[0], p_ori[2], -p_ori[1]).distance(pos);
            let look_dot = p_fwd.dot(to_c4.normalize_or_zero());

            let can_defuse = use_held
                && player.team == goldsrc_game_cstrike::CsTeam::CounterTerrorist
                && player.sim.current.on_ground
                && dist <= 68.0
                && look_dot >= 0.2;

            if can_defuse {
                player.sim.current.velocity[0] = 0.0;
                player.sim.current.velocity[1] = 0.0;
                if !c4.is_being_defused {
                    c4.is_being_defused = true;
                    c4.defuse_progress = 0.0;
                    c4.defuse_duration = if player.has_defuser { 5.0 } else { 10.0 };
                    play_ui_sound(
                        &mut commands,
                        "weapons/c4_disarm.wav",
                        &audio.search_paths,
                        &mut audio.audio_bank,
                        &mut audio.audio_sources,
                    );
                    let msg = if player.has_defuser {
                        "#Defusing_Bomb_With_Defuse_Kit"
                    } else {
                        "#Defusing_Bomb_Without_Defuse_Kit"
                    };
                    player.set_center_message(msg, 2.0);
                }
                c4.defuse_progress += dt;
                if c4.defuse_progress >= c4.defuse_duration {
                    for ch in &beep_channels {
                        commands.entity(ch).despawn_recursive();
                    }
                    play_ui_sound(
                        &mut commands,
                        "weapons/c4_disarmed.wav",
                        &audio.search_paths,
                        &mut audio.audio_bank,
                        &mut audio.audio_sources,
                    );
                    player.set_center_message("#Bomb_Defused", 4.0);
                    if let Some(ref mut map_data) = scenario_map {
                        map_data.bomb_defused = true;
                    }
                    commands.entity(ent).despawn_recursive();
                    continue;
                }
            } else {
                c4.is_being_defused = false;
                c4.defuse_progress = 0.0;
            }
        }

        if c4.timer <= 0.0 {
            if let Some(ref mut map_data) = scenario_map {
                map_data.bomb_exploded = true;
            }
            detonate_planted_c4(
                &mut commands,
                ent,
                pos,
                bomb_params.bomb_radius,
                &collision_res,
                &beep_channels,
                &audio.search_paths,
                &mut audio.audio_bank,
                &mut audio.audio_sources,
                &mut sprite_store,
                &mut vfx.images,
                &mut vfx.materials,
                &mut vfx.meshes,
                &mut breakable_query,
                &mut hostage_query,
                &mut player_query,
                &mut events.fire,
                &mut events.break_ent,
            );
            continue;
        }

        // Advance wave stage (`0 -> 4`) whenever `timer` crosses `next_freq` (`*= 0.9`)
        if c4.cur_wave < 5 && c4.timer <= c4.next_freq {
            c4.next_freq -= c4.next_freq_interval;
            c4.next_freq_interval *= 0.9;
            c4.cur_wave = c4.cur_wave.saturating_add(1);
        }

        // Fixed 1.4s beep trigger matching CS 1.6 1.501s multi-beep clips on a single CHAN_VOICE channel
        if c4.beep_timer <= 0.0 {
            c4.beep_timer = 1.4;
            let wave = c4.cur_wave.saturating_sub(1).min(4);
            let (beep_snd, atten): (&str, f32) = match wave {
                0 => ("weapons/c4_beep1.wav", 1.5),
                1 => ("weapons/c4_beep2.wav", 1.0),
                2 => ("weapons/c4_beep3.wav", 0.8),
                3 => ("weapons/c4_beep4.wav", 0.5),
                _ => ("weapons/c4_beep5.wav", 0.2),
            };
            for ch in &beep_channels {
                commands.entity(ch).despawn();
            }
            if let Some(h) = audio.audio_bank.get_or_load_sound(
                beep_snd,
                &audio.search_paths.dirs,
                &mut audio.audio_sources,
            ) {
                let scale = 1.0 / (180.0 / atten.max(0.2));
                commands.spawn((
                    PlantedC4BeepChannel,
                    AudioPlayer::new(h),
                    PlaybackSettings::DESPAWN
                        .with_spatial(true)
                        .with_spatial_scale(bevy::audio::SpatialScale::new(scale))
                        .with_volume(bevy::audio::Volume::new(0.8)),
                    Transform::from_translation(pos),
                ));
            }
        }

        // LED blink (`TE_GLOWSPRITE` `sprites/ledglow.spr` every 2.0s)
        if c4.blink_timer <= 0.0 {
            c4.blink_timer = 2.0;
            spawn_ledglow_sprite(
                &mut commands,
                pos,
                &mut sprite_store,
                &audio.search_paths,
                &mut vfx.images,
                &mut vfx.materials,
                &mut vfx.meshes,
            );
            commands.spawn((
                PointLight {
                    color: Color::srgb(1.0, 0.1, 0.05),
                    intensity: 3_500.0,
                    range: 96.0,
                    shadows_enabled: false,
                    ..default()
                },
                Transform::from_translation(pos + Vec3::Y * 8.0),
                crate::entity::ExplosionFlash {
                    lifetime: 0.0,
                    max_lifetime: 0.12,
                    initial_intensity: 3_500.0,
                },
            ));
        }
    }
}

/// Integrates hopping/resting smoke grenade canisters and emits 21 x 1.0s `black_smoke1..4.spr` puffs (`SG_Smoke`).
#[allow(clippy::too_many_arguments)]
pub fn update_smoking_canister_system(
    mut commands: Commands,
    time: Res<Time>,
    collision_res: Res<CachedWorldCollision>,
    search_paths: Res<GameSearchPaths>,
    mut sprite_store: ResMut<SpriteStore>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut query: Query<(Entity, &mut SmokingCanister, &mut Transform)>,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }
    for (ent, mut can, mut tf) in &mut query {
        // Smoke canister gravity = 0.5 * 800 = 400 u/s^2, friction = 0.8 -> backoff = 1.2 (`SG_Detonate`)
        if can.velocity.length_squared() > 0.5 {
            can.velocity.y -= 400.0 * dt;
            let old_pos = tf.translation;
            let new_pos = old_pos + can.velocity * dt;
            if collision_res.is_loaded() {
                use goldsrc_engine_physics::WorldTrace;
                let tr = collision_res.trace_player_hull(
                    [old_pos.x, -old_pos.z, old_pos.y],
                    [new_pos.x, -new_pos.z, new_pos.y],
                    0,
                );
                if tr.fraction < 1.0 {
                    let hit_n =
                        Vec3::new(tr.normal[0], tr.normal[2], -tr.normal[1]).normalize_or_zero();
                    let endpos = Vec3::new(tr.endpos[0], tr.endpos[2], -tr.endpos[1]);
                    can.bounce_count += 1;
                    let vn = can.velocity.dot(hit_n);
                    if vn < 0.0 {
                        can.velocity -= hit_n * (1.2 * vn);
                    }
                    if hit_n.y > 0.7 {
                        can.velocity.x *= 0.8;
                        can.velocity.z *= 0.8;
                        if can.velocity.length_squared() < 900.0 || can.bounce_count >= 10 {
                            can.velocity = Vec3::ZERO;
                            tf.translation = endpos;
                            let yaw_only = tf.rotation.to_euler(EulerRot::YXZ).0;
                            tf.rotation = Quat::from_rotation_y(yaw_only);
                        } else {
                            tf.translation = endpos + hit_n * 0.5;
                        }
                    } else {
                        tf.translation = endpos + hit_n * 0.5;
                    }
                } else {
                    tf.translation = new_pos;
                }
            } else {
                tf.translation = new_pos;
            }
        }

        can.emit_timer -= dt;
        if can.emit_timer <= 0.0 {
            if can.puffs_left == 0 {
                commands.entity(ent).despawn_recursive();
                continue;
            }
            let idx = (21 - can.puffs_left) as usize;
            let angle_deg = ((idx * 137) % 360) as f32;
            spawn_black_smoke_puff(
                &mut commands,
                tf.translation,
                idx,
                angle_deg,
                &mut sprite_store,
                &search_paths,
                &mut images,
                &mut materials,
                &mut meshes,
            );
            can.puffs_left -= 1;
            can.emit_timer = 1.0;
        }
    }
}
