//! Noclip spectator camera controller with smooth mouse look and 6DoF movement.

use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, PrimaryWindow};

use crate::player::CameraControlMode;

pub struct SpectatorCameraPlugin;

impl Plugin for SpectatorCameraPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ActiveCameraFrustum>().add_systems(
            Update,
            (
                spectator_camera_movement,
                cursor_grab_system,
                update_camera_frustum_system,
            ),
        );
    }
}

/// Six inward-facing frustum planes `(nx, ny, nz, d)` for fast CPU AABB culling.
#[derive(Debug, Clone, Copy, Default)]
pub struct FrustumPlanes {
    pub planes: [Vec4; 6],
}

impl FrustumPlanes {
    /// Extracts 6 inward-facing frustum planes from camera basis and perspective parameters.
    #[allow(clippy::too_many_arguments)]
    #[must_use]
    pub fn from_camera(
        origin: Vec3,
        forward: Vec3,
        right: Vec3,
        up: Vec3,
        fov_y: f32,
        aspect: f32,
        near: f32,
        far: f32,
    ) -> Self {
        let fwd = forward.normalize_or_zero();
        let r = right.normalize_or_zero();
        let u = up.normalize_or_zero();
        let half_v = (fov_y * 0.5).tan().max(1e-4);
        let half_h = (half_v * aspect.max(1e-4)).max(1e-4);

        let make_plane = |n: Vec3, pt: Vec3| -> Vec4 {
            let nn = n.normalize_or_zero();
            Vec4::new(nn.x, nn.y, nn.z, -nn.dot(pt))
        };

        let near_p = make_plane(fwd, origin + fwd * near);
        let far_p = make_plane(-fwd, origin + fwd * far);
        let right_p = make_plane(u.cross(fwd + r * half_h), origin);
        let left_p = make_plane((fwd - r * half_h).cross(u), origin);
        let top_p = make_plane((fwd + u * half_v).cross(r), origin);
        let bottom_p = make_plane(r.cross(fwd - u * half_v), origin);

        Self {
            planes: [near_p, far_p, right_p, left_p, top_p, bottom_p],
        }
    }

    /// Returns `true` if the axis-aligned bounding box `[mins, maxs]` intersects or lies inside the frustum.
    #[inline]
    #[must_use]
    pub fn intersects_aabb(&self, mins: Vec3, maxs: Vec3) -> bool {
        for p in &self.planes {
            let n = p.truncate();
            let px = if n.x >= 0.0 { maxs.x } else { mins.x };
            let py = if n.y >= 0.0 { maxs.y } else { mins.y };
            let pz = if n.z >= 0.0 { maxs.z } else { mins.z };
            if n.x * px + n.y * py + n.z * pz + p.w < 0.0 {
                return false;
            }
        }
        true
    }
}

/// Cached active camera frustum for CPU PVS + frustum culling.
#[derive(Resource, Debug, Clone, Copy, Default)]
pub struct ActiveCameraFrustum {
    pub planes: FrustumPlanes,
    pub camera_pos: Vec3,
    pub valid: bool,
}

/// Updates `ActiveCameraFrustum` from the primary `Camera3d`.
pub fn update_camera_frustum_system(
    mut frustum: ResMut<ActiveCameraFrustum>,
    camera_query: Query<(&GlobalTransform, &Projection), With<Camera3d>>,
) {
    let Ok((gt, proj)) = camera_query.get_single() else {
        frustum.valid = false;
        return;
    };
    let (fov, aspect, near, far) = match proj {
        Projection::Perspective(p) => (p.fov, p.aspect_ratio, p.near, p.far),
        Projection::Orthographic(_) => {
            frustum.valid = false;
            return;
        }
    };
    let origin = gt.translation();
    frustum.camera_pos = origin;
    frustum.planes = FrustumPlanes::from_camera(
        origin,
        gt.forward().as_vec3(),
        gt.right().as_vec3(),
        gt.up().as_vec3(),
        fov,
        aspect,
        near,
        far,
    );
    frustum.valid = true;
}

/// Spectator camera controller component.
#[derive(Component, Debug, Clone)]
pub struct SpectatorCamera {
    pub move_speed: f32,
    pub sprint_multiplier: f32,
    pub look_sensitivity: f32,
    pub pitch: f32,
    pub yaw: f32,
    pub is_active: bool,
    pub velocity: Vec3,
}

impl Default for SpectatorCamera {
    fn default() -> Self {
        Self {
            move_speed: 600.0,
            sprint_multiplier: 2.5,
            look_sensitivity: 0.002,
            pitch: 0.0,
            yaw: 0.0,
            is_active: true,
            velocity: Vec3::ZERO,
        }
    }
}

fn spectator_camera_movement(
    time: Res<Time>,
    mode: Res<CameraControlMode>,
    ui_focus: Option<Res<crate::vgui2::UiFocusState>>,
    keyboard: Res<ButtonInput<KeyCode>>,
    mouse_motion: Res<AccumulatedMouseMotion>,
    mut camera_query: Query<(&mut Transform, &mut SpectatorCamera)>,
) {
    if *mode != CameraControlMode::Spectator
        || ui_focus.as_ref().is_some_and(|u| u.blocks_movement())
    {
        return;
    }

    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }

    for (mut transform, mut cam) in &mut camera_query {
        if !cam.is_active {
            continue;
        }

        // 1. Mouse Look
        let mouse_delta = mouse_motion.delta;
        if mouse_delta.length_squared() > 0.0 {
            cam.yaw -= mouse_delta.x * cam.look_sensitivity;
            cam.pitch = (cam.pitch - mouse_delta.y * cam.look_sensitivity)
                .clamp(-89.0_f32.to_radians(), 89.0_f32.to_radians());

            transform.rotation = Quat::from_rotation_y(cam.yaw) * Quat::from_rotation_x(cam.pitch);
        }

        // 2. Linear Movement
        let mut speed = cam.move_speed;
        if keyboard.pressed(KeyCode::ShiftLeft) || keyboard.pressed(KeyCode::ShiftRight) {
            speed *= cam.sprint_multiplier;
        }

        let forward = transform.forward();
        let right = transform.right();
        let up = Dir3::Y;

        let mut wish_dir = Vec3::ZERO;

        if keyboard.pressed(KeyCode::KeyW) {
            wish_dir += *forward;
        }
        if keyboard.pressed(KeyCode::KeyS) {
            wish_dir -= *forward;
        }
        if keyboard.pressed(KeyCode::KeyD) {
            wish_dir += *right;
        }
        if keyboard.pressed(KeyCode::KeyA) {
            wish_dir -= *right;
        }
        if keyboard.pressed(KeyCode::Space) {
            wish_dir += *up;
        }
        if keyboard.pressed(KeyCode::ControlLeft) || keyboard.pressed(KeyCode::KeyC) {
            wish_dir -= *up;
        }

        if wish_dir.length_squared() > 0.0 {
            let vel = wish_dir.normalize() * speed;
            cam.velocity = vel;
            transform.translation += vel * dt;
        } else {
            cam.velocity = Vec3::ZERO;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn cursor_grab_system(
    mouse_button: Res<ButtonInput<MouseButton>>,
    keyboard: Res<ButtonInput<KeyCode>>,
    mode: Res<CameraControlMode>,
    menu_opt: Option<Res<crate::vgui2::VguiGameMenuState>>,
    team_opt: Option<Res<crate::vgui2::VguiTeamClassState>>,
    buy_opt: Option<Res<crate::combat::buy::BuyMenuState>>,
    console_opt: Option<Res<crate::hud::text_channels::ConsoleOverlayState>>,
    mut window_query: Query<&mut Window, With<PrimaryWindow>>,
    mut camera_query: Query<&mut SpectatorCamera>,
) {
    let Ok(mut window) = window_query.get_single_mut() else {
        return;
    };

    let ui_open = menu_opt.as_ref().is_some_and(|m| m.open)
        || team_opt
            .as_ref()
            .is_some_and(|t| **t != crate::vgui2::VguiTeamClassState::Closed)
        || buy_opt.as_ref().is_some_and(|b| b.is_open())
        || console_opt.as_ref().is_some_and(|c| c.open);

    if ui_open || keyboard.just_pressed(KeyCode::Escape) {
        window.cursor_options.grab_mode = CursorGrabMode::None;
        window.cursor_options.visible = true;
        for mut cam in &mut camera_query {
            cam.is_active = false;
        }
        return;
    }

    if mouse_button.just_pressed(MouseButton::Left) {
        window.cursor_options.grab_mode = CursorGrabMode::Locked;
        window.cursor_options.visible = false;
        if *mode == CameraControlMode::Spectator {
            for mut cam in &mut camera_query {
                cam.is_active = true;
            }
        }
    }
}
