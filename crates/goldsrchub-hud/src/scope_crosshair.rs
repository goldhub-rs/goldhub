//! CS 1.6 Sniper Scope (`CHudSniperScope`) and Dynamic Crosshair (`cl_dynamiccrosshair`).

use bevy::prelude::*;
use bevy::render::render_asset::RenderAssetUsages;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use goldsrc_formats::codecs::AssetDecoder;
use goldsrc_formats::codecs::legacy::{SpriteData, SpriteDecoder};
use std::fs;

use crate::HudAtlas;
use crate::view_model::{HudConnectionState, HudSearchPaths, HudViewModel, resolve_file_path};
use goldsrc_game_cstrike::WeaponId;

#[derive(Component)]
pub struct HudSniperScopeRoot;

#[derive(Component)]

pub struct CrosshairTop;

#[derive(Component)]
pub struct CrosshairBottom;

#[derive(Component)]
pub struct CrosshairLeft;

#[derive(Component)]
pub struct CrosshairRight;

#[derive(Component)]
pub struct CrosshairRoot;

const CROSSHAIR_LINE_LEN: f32 = 9.0;
const CROSSHAIR_LINE_THICK: f32 = 1.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CrosshairSize {
    #[default]
    Auto,
    Small,
    Medium,
    Large,
}

/// CS 1.6 crosshair console variables (`cl_crosshair_size`, `cl_crosshair_color`, `cl_crosshair_translucent`).
#[derive(Resource, Debug, Clone)]
pub struct CrosshairCvars {
    pub size: CrosshairSize,
    pub color: Color,
    pub translucent: bool,
}

impl Default for CrosshairCvars {
    fn default() -> Self {
        Self {
            size: CrosshairSize::Auto,
            color: Color::srgba(50.0 / 255.0, 250.0 / 255.0, 50.0 / 255.0, 200.0 / 255.0),
            translucent: true,
        }
    }
}

/// CS 1.6 100Hz dynamic crosshair expansion/decay state (`Distances[30][2]` parity).
#[derive(Resource, Default, Debug)]
pub struct CrosshairDynamicState {
    pub distance: f32,
    pub last_clip: i32,
    pub last_weapon: Option<WeaponId>,
    pub accum_dt: f32,
}

#[inline]
pub fn build_sniper_scope_bezel_image() -> Image {
    const SIZE: u32 = 512;
    let center = (SIZE as f32) * 0.5 - 0.5;
    let aperture_r = 232.0f32;
    let mut rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let dist = (x as f32 - center).hypot(y as f32 - center);
            let alpha = ((dist - aperture_r + 1.5) / 2.5).clamp(0.0, 1.0);
            rgba.extend_from_slice(&[0, 0, 0, (alpha * 255.0).round() as u8]);
        }
    }
    Image::new(
        Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        rgba,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    )
}

pub fn load_sniper_scope_sprite(
    search_paths: &HudSearchPaths,
    images: &mut Assets<Image>,
) -> Option<Handle<Image>> {
    let path = resolve_file_path("sprites/sniper_scope.spr", search_paths)?;
    let raw = fs::read(path).ok()?;
    let sprite: SpriteData = SpriteDecoder.decode(&raw).ok()?;
    let f0 = sprite.frames.first()?;
    Some(images.add(Image::new(
        Extent3d {
            width: f0.width,
            height: f0.height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        f0.rgba_pixels.clone(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    )))
}

#[allow(clippy::too_many_lines)]
pub fn spawn_sniper_scope_hud(commands: &mut Commands, atlas: &HudAtlas) {
    // 7b. Fullscreen `CHudSniperScope` Overlay (53.33vh `sniper_scope.spr` + 1px black crosshairs)
    commands
        .spawn((
            HudSniperScopeRoot,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                top: Val::Px(0.0),
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            GlobalZIndex(2),
            Visibility::Hidden,
        ))
        .with_children(|scope| {
            // Fullscreen 1px black crosshair lines across entire aperture
            scope.spawn((
                BackgroundColor(Color::BLACK),
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(0.0),
                    top: Val::Percent(50.0),
                    width: Val::Percent(100.0),
                    height: Val::Px(1.0),
                    ..default()
                },
            ));
            scope.spawn((
                BackgroundColor(Color::BLACK),
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Percent(50.0),
                    top: Val::Px(0.0),
                    width: Val::Px(1.0),
                    height: Val::Percent(100.0),
                    ..default()
                },
            ));
            scope
                .spawn(Node {
                    width: Val::Vh(53.3333),
                    height: Val::Vh(53.3333),
                    position_type: PositionType::Relative,
                    ..default()
                })
                .with_children(|lens| {
                    lens.spawn((
                        ImageNode::new(atlas.scope_bezel.clone()),
                        Node {
                            position_type: PositionType::Absolute,
                            left: Val::Px(0.0),
                            top: Val::Px(0.0),
                            width: Val::Percent(100.0),
                            height: Val::Percent(100.0),
                            ..default()
                        },
                    ));
                    if let Some(ref reticle_tex) = atlas.sniper_scope {
                        lens.spawn((
                            ImageNode::new(reticle_tex.clone()),
                            Node {
                                position_type: PositionType::Absolute,
                                left: Val::Px(0.0),
                                top: Val::Px(0.0),
                                width: Val::Percent(100.0),
                                height: Val::Percent(100.0),
                                ..default()
                            },
                        ));
                    }
                });
        });
}

pub fn spawn_crosshair_hud(commands: &mut Commands) {
    // 6. Dynamic Crosshair Root & 4 Lines
    // Fullscreen centered flexbox ensures crosshair is always at the true screen center
    let crosshair_root = commands
        .spawn((
            CrosshairRoot,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .id();

    let center_box = commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            left: Val::Percent(50.0),
            top: Val::Percent(50.0),
            width: Val::Px(0.0),
            height: Val::Px(0.0),
            ..default()
        })
        .id();

    let green = Color::srgba(50.0 / 255.0, 250.0 / 255.0, 50.0 / 255.0, 200.0 / 255.0);
    let half_thick = Val::Px(-CROSSHAIR_LINE_THICK * 0.5);

    // Top
    let top = commands
        .spawn((
            CrosshairTop,
            BackgroundColor(green),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Px(CROSSHAIR_LINE_THICK),
                height: Val::Px(CROSSHAIR_LINE_LEN),
                left: half_thick,
                top: Val::Px(-6.0 - CROSSHAIR_LINE_LEN),
                ..default()
            },
        ))
        .id();

    // Bottom
    let bottom = commands
        .spawn((
            CrosshairBottom,
            BackgroundColor(green),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Px(CROSSHAIR_LINE_THICK),
                height: Val::Px(CROSSHAIR_LINE_LEN),
                left: half_thick,
                top: Val::Px(6.0),
                ..default()
            },
        ))
        .id();

    // Left
    let left = commands
        .spawn((
            CrosshairLeft,
            BackgroundColor(green),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Px(CROSSHAIR_LINE_LEN),
                height: Val::Px(CROSSHAIR_LINE_THICK),
                left: Val::Px(-6.0 - CROSSHAIR_LINE_LEN),
                top: half_thick,
                ..default()
            },
        ))
        .id();

    // Right
    let right = commands
        .spawn((
            CrosshairRight,
            BackgroundColor(green),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Px(CROSSHAIR_LINE_LEN),
                height: Val::Px(CROSSHAIR_LINE_THICK),
                left: Val::Px(6.0),
                top: half_thick,
                ..default()
            },
        ))
        .id();

    commands
        .entity(center_box)
        .add_children(&[top, bottom, left, right]);
    commands.entity(crosshair_root).add_child(center_box);
}

#[allow(clippy::too_many_arguments)]
pub fn update_dynamic_crosshair_system(
    time: Res<Time>,
    conn_state: Res<HudConnectionState>,
    cvars: Res<CrosshairCvars>,
    mut dyn_state: ResMut<CrosshairDynamicState>,
    vm: Res<HudViewModel>,
    mut root_query: Query<&mut Visibility, (With<CrosshairRoot>, Without<HudSniperScopeRoot>)>,
    mut scope_query: Query<&mut Visibility, (With<HudSniperScopeRoot>, Without<CrosshairRoot>)>,
    mut top_query: Query<
        (&mut Node, &mut BackgroundColor),
        (
            With<CrosshairTop>,
            Without<CrosshairBottom>,
            Without<CrosshairLeft>,
            Without<CrosshairRight>,
        ),
    >,
    mut bottom_query: Query<
        (&mut Node, &mut BackgroundColor),
        (
            With<CrosshairBottom>,
            Without<CrosshairTop>,
            Without<CrosshairLeft>,
            Without<CrosshairRight>,
        ),
    >,
    mut left_query: Query<
        (&mut Node, &mut BackgroundColor),
        (
            With<CrosshairLeft>,
            Without<CrosshairTop>,
            Without<CrosshairBottom>,
            Without<CrosshairRight>,
        ),
    >,
    mut right_query: Query<
        (&mut Node, &mut BackgroundColor),
        (
            With<CrosshairRight>,
            Without<CrosshairTop>,
            Without<CrosshairBottom>,
            Without<CrosshairLeft>,
        ),
    >,
) {
    let Ok(mut root_vis) = root_query.get_single_mut() else {
        return;
    };

    let first_person_player =
        *conn_state == HudConnectionState::Connected && vm.is_active && vm.camera_first_person;
    let weapon_id = vm.active_weapon_id.unwrap_or(WeaponId::Knife);
    let is_sniper = matches!(
        weapon_id,
        WeaponId::Scout | WeaponId::AWP | WeaponId::G3SG1 | WeaponId::Sg550
    );
    let scope_active = first_person_player && is_sniper && (vm.is_scoped || vm.fov_deg <= 40.5);
    for mut s_vis in &mut scope_query {
        let target = if scope_active {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *s_vis != target {
            *s_vis = target;
        }
    }

    let has_crosshair = !is_sniper;
    if !first_person_player || !has_crosshair || scope_active {
        *root_vis = Visibility::Hidden;
        return;
    }
    *root_vis = Visibility::Inherited;

    let base_min_dist = match cvars.size {
        CrosshairSize::Small => 4.0,
        CrosshairSize::Medium => 6.0,
        CrosshairSize::Large => 8.0,
        CrosshairSize::Auto => {
            if vm.is_ducking {
                4.0
            } else {
                6.0
            }
        }
    };
    if dyn_state.last_weapon != Some(weapon_id) {
        dyn_state.last_weapon = Some(weapon_id);
        dyn_state.last_clip = vm.active_clip;
        dyn_state.distance = base_min_dist;
    } else if vm.active_clip < dyn_state.last_clip {
        dyn_state.distance = (dyn_state.distance + 4.0).min(24.0);
        dyn_state.last_clip = vm.active_clip;
    } else {
        dyn_state.last_clip = vm.active_clip;
    }

    dyn_state.accum_dt += time.delta_secs();
    if dyn_state.accum_dt >= 0.01 {
        let steps = (dyn_state.accum_dt / 0.01).floor();
        dyn_state.accum_dt -= steps * 0.01;
        dyn_state.distance = (dyn_state.distance - steps * 0.13).max(base_min_dist);
    }

    let horiz_speed = Vec2::new(vm.velocity.x, vm.velocity.z).length();
    let speed_gap = if vm.in_air {
        14.0
    } else {
        (horiz_speed * 0.035).min(12.0)
    };
    let recoil_gap = (vm.recoil_punch_pitch.abs() * 6.0).min(16.0);
    let total_gap = (dyn_state.distance + speed_gap + recoil_gap).round();
    let half_thick = Val::Px(-CROSSHAIR_LINE_THICK * 0.5);
    let line_len = match cvars.size {
        CrosshairSize::Small => 7.0,
        CrosshairSize::Medium | CrosshairSize::Auto => CROSSHAIR_LINE_LEN,
        CrosshairSize::Large => 12.0,
    };
    let color = if vm.nightvision_on {
        Color::srgba(250.0 / 255.0, 50.0 / 255.0, 50.0 / 255.0, 0.85)
    } else if cvars.translucent {
        cvars.color
    } else {
        cvars.color.with_alpha(1.0)
    };

    for (mut n, mut bg) in &mut top_query {
        n.top = Val::Px(-total_gap - line_len);
        n.left = half_thick;
        n.height = Val::Px(line_len);
        bg.0 = color;
    }
    for (mut n, mut bg) in &mut bottom_query {
        n.top = Val::Px(total_gap);
        n.left = half_thick;
        n.height = Val::Px(line_len);
        bg.0 = color;
    }
    for (mut n, mut bg) in &mut left_query {
        n.left = Val::Px(-total_gap - line_len);
        n.top = half_thick;
        n.width = Val::Px(line_len);
        bg.0 = color;
    }
    for (mut n, mut bg) in &mut right_query {
        n.left = Val::Px(total_gap);
        n.top = half_thick;
        n.width = Val::Px(line_len);
        bg.0 = color;
    }
}
