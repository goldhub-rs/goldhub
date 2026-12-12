use bevy::prelude::*;
use goldsrc_engine_physics::WorldTrace;

use crate::camera::SpectatorCamera;

use super::collision::CachedWorldCollision;
use super::damage::PlayerController;

/// Active control mode for the engine viewport camera.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CameraControlMode {
    #[default]
    Player,
    Spectator,
}

/// Camera perspective mode (FirstPerson vs ThirdPerson).
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CameraPerspective {
    #[default]
    FirstPerson,
    ThirdPerson,
}

/// Marker component for the in-game speedometer HUD text.
#[derive(Component)]
pub struct SpeedometerText;

/// Tracks the player's flashlight state, battery level (0.0 .. 1.0), and dynamic lighting entities.
#[derive(Component, Debug)]
pub struct PlayerFlashlight {
    pub is_on: bool,
    pub battery: f32, // 1.0 = 100% full, 0.0 = discharged
    pub light_entity: Option<Entity>,
    pub beam_hit_light: Option<Entity>,
    pub decal_entity: Option<Entity>,
}

impl Default for PlayerFlashlight {
    fn default() -> Self {
        Self {
            is_on: false,
            battery: 1.0,
            light_entity: None,
            beam_hit_light: None,
            decal_entity: None,
        }
    }
}

/// Marker component for the projected flashlight wall decal.
#[derive(Component)]
pub struct FlashlightDecalMarker;

/// Marker component for the 3D player character model (rendered in 3rd person).
#[derive(Component, Debug)]
pub struct PlayerCharacterModel;

/// Returns the CS 1.6 third-person player model path for the active team.
#[must_use]
pub const fn player_model_for_team(team: goldsrc_game_cstrike::CsTeam) -> &'static str {
    match team {
        goldsrc_game_cstrike::CsTeam::Terrorist => "models/player/terror/terror.mdl",
        goldsrc_game_cstrike::CsTeam::CounterTerrorist
        | goldsrc_game_cstrike::CsTeam::Unassigned
        | goldsrc_game_cstrike::CsTeam::Spectator => "models/player/urban/urban.mdl",
    }
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn player_flashlight_system(
    mut commands: Commands,
    time: Res<Time>,
    keyboard: Res<ButtonInput<KeyCode>>,
    collision_res: Res<CachedWorldCollision>,
    mut camera_query: Query<
        (Entity, &GlobalTransform, &mut PlayerFlashlight),
        (With<Camera3d>, With<PlayerController>),
    >,
    mut hit_light_query: Query<(&mut Transform, &mut PointLight), Without<PlayerController>>,
    mut decal_query: Query<
        (&mut Transform, &mut Visibility),
        (
            With<FlashlightDecalMarker>,
            Without<Camera3d>,
            Without<PointLight>,
        ),
    >,
    mut sprite_store: Option<ResMut<crate::sprite::SpriteStore>>,
    mut meshes: Option<ResMut<Assets<Mesh>>>,
    mut materials: Option<ResMut<Assets<StandardMaterial>>>,
    mut images: Option<ResMut<Assets<Image>>>,
    search_paths: Option<Res<crate::audio::GameSearchPaths>>,
    mut audio_bank: Option<ResMut<crate::audio::GoldSrcAudioBank>>,
    mut audio_sources: Option<ResMut<Assets<AudioSource>>>,
    console: Option<Res<crate::hud::text_channels::ConsoleOverlayState>>,
) {
    const FLASHLIGHT_DRAIN_SECS: f32 = 120.0;
    const FLASHLIGHT_RECHARGE_SECS: f32 = 20.0;
    const FLASHLIGHT_MAX_DIST: f32 = 2000.0;
    const FLASHLIGHT_HIT_BASE_INTENSITY: f32 = 3_500.0;

    let dt = time.delta_secs();
    let Ok((camera_entity, cam_gt, mut flashlight)) = camera_query.get_single_mut() else {
        return;
    };

    // GoldSrc flashlight battery (`FLASH_DRAIN_TIME = 120s`, `FLASH_CHARGE_TIME = 20s`)
    if flashlight.is_on {
        flashlight.battery = (flashlight.battery - dt / FLASHLIGHT_DRAIN_SECS).max(0.0);
        if flashlight.battery <= 0.0 {
            flashlight.is_on = false;
            if let Some(light) = flashlight.light_entity.take() {
                commands.entity(light).despawn_recursive();
            }
            if let Some(hit_light) = flashlight.beam_hit_light.take() {
                commands.entity(hit_light).despawn_recursive();
            }
            if let Some(decal) = flashlight.decal_entity.take() {
                commands.entity(decal).despawn_recursive();
            }
        }
    } else {
        flashlight.battery = (flashlight.battery + dt / FLASHLIGHT_RECHARGE_SECS).min(1.0);
    }

    let console_open = console.as_ref().is_some_and(|c| c.open);
    if !console_open && keyboard.just_pressed(KeyCode::KeyF) {
        if !flashlight.is_on && flashlight.battery <= 0.05 {
            return;
        }

        flashlight.is_on = !flashlight.is_on;

        if flashlight.is_on {
            let spot = commands
                .spawn((
                    SpotLight {
                        color: Color::srgb(1.0, 0.98, 0.94),
                        intensity: 18_000.0,
                        range: 2_000.0,
                        radius: 12.0,
                        inner_angle: 15.0f32.to_radians(),
                        outer_angle: 26.0f32.to_radians(),
                        shadows_enabled: false,
                        ..default()
                    },
                    Transform::from_xyz(0.0, -0.05, -0.3),
                ))
                .id();
            commands.entity(camera_entity).add_child(spot);
            flashlight.light_entity = Some(spot);

            let hit_pt = commands
                .spawn((
                    PointLight {
                        color: Color::srgb(1.0, 0.98, 0.92),
                        intensity: FLASHLIGHT_HIT_BASE_INTENSITY,
                        range: 340.0,
                        shadows_enabled: false,
                        ..default()
                    },
                    Transform::from_translation(
                        cam_gt.translation() + cam_gt.forward().as_vec3() * 128.0,
                    ),
                ))
                .id();
            flashlight.beam_hit_light = Some(hit_pt);

            if let (
                Some(ref mut store),
                Some(ref mut m_assets),
                Some(ref mut mat_assets),
                Some(ref mut img_assets),
            ) = (
                sprite_store.as_mut(),
                meshes.as_mut(),
                materials.as_mut(),
                images.as_mut(),
            ) {
                let quad = store.get_or_create_unit_quad(m_assets);
                let decal_mat = store.get_or_create_flashlight_mat(img_assets, mat_assets);
                let decal = commands
                    .spawn((
                        FlashlightDecalMarker,
                        Mesh3d(quad),
                        MeshMaterial3d(decal_mat),
                        Transform::default().with_scale(Vec3::ZERO),
                        Visibility::Hidden,
                        bevy::render::view::RenderLayers::from_layers(&[0, 2]),
                    ))
                    .id();
                flashlight.decal_entity = Some(decal);
            }
        } else {
            if let Some(light) = flashlight.light_entity.take() {
                commands.entity(light).despawn_recursive();
            }
            if let Some(hit_light) = flashlight.beam_hit_light.take() {
                commands.entity(hit_light).despawn_recursive();
            }
            if let Some(decal) = flashlight.decal_entity.take() {
                commands.entity(decal).despawn_recursive();
            }
        }

        if let (Some(paths), Some(ref mut bank), Some(ref mut sources)) =
            (search_paths, audio_bank.as_mut(), audio_sources.as_mut())
            && let Some(handle) =
                bank.get_or_load_sound("items/flashlight1.wav", &paths.dirs, sources)
        {
            commands.spawn((AudioPlayer::new(handle), PlaybackSettings::DESPAWN));
        }
    }

    // GoldSrc `CL_PlayerFlashlight` surface projection: wide bright pool up to 2000u.
    if flashlight.is_on
        && let Some(hit_light_ent) = flashlight.beam_hit_light
        && let Ok((mut lt, mut pl)) = hit_light_query.get_mut(hit_light_ent)
    {
        let decal_item = if let Some(decal_ent) = flashlight.decal_entity
            && let Ok((dtf, dvis)) = decal_query.get_mut(decal_ent)
        {
            Some((dtf.into_inner(), dvis.into_inner()))
        } else {
            None
        };

        project_flashlight_hit(
            cam_gt,
            &collision_res,
            FLASHLIGHT_MAX_DIST,
            FLASHLIGHT_HIT_BASE_INTENSITY,
            &mut lt,
            &mut pl,
            decal_item,
        );
    }
}

fn project_flashlight_hit(
    cam_gt: &GlobalTransform,
    cached_col: &CachedWorldCollision,
    max_dist: f32,
    base_intensity: f32,
    lt: &mut Transform,
    pl: &mut PointLight,
    decal_tf_vis: Option<(&mut Transform, &mut Visibility)>,
) {
    let start = cam_gt.translation();
    let dir = cam_gt.forward().as_vec3();
    let (hit_pos, _hit_norm, hit_dist) = if cached_col.is_loaded() {
        let end = start + dir * max_dist;
        let tr =
            cached_col.trace_player_hull([start.x, -start.z, start.y], [end.x, -end.z, end.y], 0);
        let p = Vec3::new(tr.endpos[0], tr.endpos[2], -tr.endpos[1]);
        let norm = Vec3::new(tr.normal[0], tr.normal[2], -tr.normal[1]).normalize_or_zero();
        let dist = tr.fraction * max_dist;
        (p, norm, dist)
    } else {
        (start + dir * 256.0, -dir, 256.0_f32)
    };
    lt.translation = hit_pos - dir * 16.0;
    if hit_dist >= max_dist - 1.0 {
        pl.intensity = 0.0;
    } else {
        // Keep wall illumination crisp across hallways while attenuating gently toward 2000u max reach
        let falloff = ((max_dist - hit_dist) / (max_dist * 0.75)).clamp(0.45, 1.0);
        pl.intensity = base_intensity * falloff;
    }
    if let Some((_, vis)) = decal_tf_vis {
        *vis = Visibility::Hidden;
    }
}

pub(super) fn setup_speedometer_hud(mut commands: Commands) {
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                bottom: Val::Px(46.0),
                left: Val::Px(0.0),
                width: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            Visibility::Hidden,
        ))
        .with_children(|parent| {
            parent.spawn((
                SpeedometerText,
                Text::new("spd: 0.00 u/s"),
                TextFont {
                    font_size: 16.0,
                    ..default()
                },
                TextColor(Color::srgb(0.0, 1.0, 0.4)),
            ));
        });
}

pub(super) fn update_speedometer_system(
    player_query: Query<&PlayerController>,
    font_res: Option<Res<crate::hud::text_channels::HudFontResources>>,
    mut text_query: Query<(&mut Text, &mut TextFont, &InheritedVisibility), With<SpeedometerText>>,
) {
    if let Ok(player) = player_query.get_single() {
        let spd = player.sim.current.horizontal_speed();
        let engine_font = font_res.as_ref().map(|f| f.engine_font.clone());
        for (mut text, mut font, vis) in &mut text_query {
            if let Some(ref ef) = engine_font
                && font.font != *ef
            {
                font.font = ef.clone();
                font.font_size = 13.5;
                font.font_smoothing = bevy::text::FontSmoothing::None;
            }
            if !vis.get() {
                continue;
            }
            let next = format!("spd: {spd:.2} u/s");
            if **text != next {
                **text = next;
            }
        }
    }
}

/// Allows toggling between authentic Player movement and Spectator noclip camera with 'M' / 'F3',
/// and toggling First-Person vs Third-Person with 'F5'.
pub(super) fn controller_toggle_system(
    keyboard: Res<ButtonInput<KeyCode>>,
    console: Option<Res<crate::hud::text_channels::ConsoleOverlayState>>,
    mut mode: ResMut<CameraControlMode>,
    mut perspective: ResMut<CameraPerspective>,
    mut query: Query<(&Transform, &mut PlayerController, &mut SpectatorCamera)>,
) {
    if console.as_ref().is_some_and(|c| c.open) {
        return;
    }

    if keyboard.just_pressed(KeyCode::F5) {
        *perspective = match *perspective {
            CameraPerspective::FirstPerson => {
                tracing::info!("Camera perspective: ThirdPerson (GoldSrc cam_command 1)");
                CameraPerspective::ThirdPerson
            }
            CameraPerspective::ThirdPerson => {
                tracing::info!("Camera perspective: FirstPerson");
                CameraPerspective::FirstPerson
            }
        };
    }

    if keyboard.just_pressed(KeyCode::F6)
        && let Ok((_, mut player, _)) = query.get_single_mut()
    {
        player.team = match player.team {
            goldsrc_game_cstrike::CsTeam::Terrorist => {
                goldsrc_game_cstrike::CsTeam::CounterTerrorist
            }
            goldsrc_game_cstrike::CsTeam::CounterTerrorist => {
                goldsrc_game_cstrike::CsTeam::Terrorist
            }
            _ => goldsrc_game_cstrike::CsTeam::Terrorist,
        };
        player.has_defuser = player.team == goldsrc_game_cstrike::CsTeam::CounterTerrorist;
        tracing::info!(team = ?player.team, has_defuser = player.has_defuser, "Switched player team (F6)");
    }

    if keyboard.just_pressed(KeyCode::F3) {
        let Ok((transform, mut player, mut spec)) = query.get_single_mut() else {
            return;
        };

        *mode = match *mode {
            CameraControlMode::Player => {
                tracing::info!("Switched to Spectator Noclip Camera (Fly mode)");
                spec.yaw = player.yaw;
                spec.pitch = player.pitch;
                spec.is_active = true;
                player.is_active = false;
                CameraControlMode::Spectator
            }
            CameraControlMode::Spectator => {
                tracing::info!(
                    "Switched to First-Person Player Controller (128 Hz Tournament CS 1.6)"
                );
                // Convert back from Bevy coordinates to GoldSrc coordinates
                let gs_x = transform.translation.x;
                let gs_y = -transform.translation.z;
                let gs_z = transform.translation.y - player.sim.current.view_height;
                player.sim.current.origin = [gs_x, gs_y, gs_z];
                player.sim.previous.origin = [gs_x, gs_y, gs_z];
                player.view_old_z = gs_z;
                player.latched_buttons = 0;
                // Seamlessly transfer spectator flight inertia into player simulation velocity
                // Bevy X = GS X, Bevy Y = GS Z, Bevy Z = -GS Y
                let gs_vx = spec.velocity.x;
                let gs_vy = -spec.velocity.z;
                let gs_vz = spec.velocity.y;
                player.sim.current.velocity = [gs_vx, gs_vy, gs_vz];
                player.sim.previous.velocity = [gs_vx, gs_vy, gs_vz];
                player.sim.current.on_ground = false;
                player.yaw = spec.yaw;
                player.pitch = spec.pitch;
                player.is_active = true;
                spec.is_active = false;
                CameraControlMode::Player
            }
        };
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn spawn_player_character_model_system(
    mut commands: Commands,
    player_model_query: Query<Entity, With<PlayerCharacterModel>>,
    player_query: Query<(&PlayerController, &Transform)>,
    mut model_store: ResMut<crate::studio::StudioModelStore>,
    search_paths: Option<Res<crate::audio::GameSearchPaths>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut bindposes: ResMut<Assets<bevy::render::mesh::skinning::SkinnedMeshInverseBindposes>>,
) {
    if !player_model_query.is_empty() {
        return;
    }
    let Some(ref paths) = search_paths else {
        return;
    };
    let Ok((player, player_transform)) = player_query.get_single() else {
        return;
    };

    let model_path = player_model_for_team(player.team);
    let Some(model_data) = model_store.get_or_load(model_path, paths, &mut images, &mut materials)
    else {
        return;
    };

    let mut anim_component = crate::studio::StudioAnimatedModel::new(model_path, false);
    anim_component.set_sequence(1, 15.0, true); // initial idle1

    let parent = commands
        .spawn((
            PlayerCharacterModel,
            Transform::from_translation(player_transform.translation).with_rotation(
                Quat::from_rotation_y(player.yaw + std::f32::consts::FRAC_PI_2),
            ),
            Visibility::Hidden, // Hidden in 1st person by default
        ))
        .id();

    let spawned = model_store.spawn_skinned_model_submesh_children(
        &mut commands,
        parent,
        &model_data,
        model_path,
        1,
        false,
        Some(2),
        &mut meshes,
        &mut bindposes,
    );

    anim_component.apply_spawned_skin(spawned);
    commands.entity(parent).insert(anim_component);
    tracing::info!(
        model_path,
        "Spawned PlayerCharacterModel for third-person view"
    );
}
