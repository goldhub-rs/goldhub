use super::door_physics::{compute_door_push_on_player, orient_rotating_door_away};
use super::*;
use crate::audio::{GameSearchPaths, GoldSrcAudioBank};
use crate::studio::store::StudioModelStore;
use crate::studio::world_entity::WorldStudioEntity;

fn test_door_base(is_rotating: bool) -> DoorEntity {
    DoorEntity {
        model: "*1".into(),
        targetname: String::new(),
        target: String::new(),
        spawnflags: 0,
        speed: 100.0,
        wait: 4.0,
        dmg: 0.0,
        wait_timer: 0.0,
        blocked_cooldown: 0.0,
        touch_cooldown: 0.0,
        state: DoorState::Opening,
        is_rotating,
        is_toggle: false,
        is_oneway: false,
        use_only: false,
        start_open: false,
        passable: false,
        rot_axis: Vec3::Y,
        hinge_origin: Vec3::ZERO,
        start_pos: Vec3::ZERO,
        target_pos: Vec3::new(0.0, 0.0, 64.0),
        start_rot: Quat::IDENTITY,
        target_rot: Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
        distance: 64.0,
        current_progress: 0.5,
        move_sound: None,
        stop_sound: None,
        bmin: Vec3::new(-4.0, 0.0, -32.0),
        bmax: Vec3::new(4.0, 96.0, 32.0),
        base_gs_mins: [-4.0, -32.0, 0.0],
        base_gs_maxs: [4.0, 32.0, 96.0],
        base_gs_origin: [0.0, 0.0, 0.0],
    }
}

#[test]
fn test_orient_rotating_door_away_quadrants() {
    let mut door = test_door_base(true);
    // Test with real de_inferno non-zero world origin and bounds:
    door.base_gs_origin = [302.0, -314.0, 172.0];
    door.base_gs_mins = [302.0, -316.0, 128.0];
    door.base_gs_maxs = [366.0, -312.0, 236.0];
    door.distance = 90.0;

    // Actor on South side of door blade (GS x = 330, GS y = -340 -> Bevy x = 330, z = 340)
    orient_rotating_door_away(&mut door, Vec3::new(330.0, 172.0, 340.0));
    let (axis, rot_angle) = door.target_rot.to_axis_angle();
    assert!(rot_angle > 0.1, "Door must open away from South actor");

    // Actor on North side of door blade (GS x = 330, GS y = -280 -> Bevy x = 330, z = 280)
    orient_rotating_door_away(&mut door, Vec3::new(330.0, 172.0, 280.0));
    let (axis_rev, rot_angle_rev) = door.target_rot.to_axis_angle();
    assert!(rot_angle_rev > 0.1, "Door must open away from North actor");
    // Rotations from front vs back must have opposite directions around Y
    assert!(
        (axis.y - (-axis_rev.y)).abs() < 1e-4,
        "Rotations from front vs back must be opposite"
    );
}

#[test]
fn test_door_push_sliding_and_passable() {
    let mut door = test_door_base(false);
    // Sliding door traveling +Z pushes intersecting player hull along +Z
    let push = compute_door_push_on_player(&door, 0.25, Vec3::new(0.0, 36.0, 48.0), 36.0);
    let push_v = push.expect("Sliding door must push intersecting player");
    assert!(push_v.z > 0.0, "Expected +Z push, got {push_v:?}");

    door.passable = true;
    assert!(compute_door_push_on_player(&door, 0.25, Vec3::new(0.0, 36.0, 48.0), 36.0).is_none());
}

#[test]
fn test_door_push_rotating_leaf_ejects_player() {
    let door = test_door_base(true);
    // Progress = 0.5 -> blade rotated 45 deg around Y; point near local blade origin intersects
    let push = compute_door_push_on_player(&door, 0.25, Vec3::new(4.0, 36.0, 4.0), 36.0);
    let push_v = push.expect("Rotating door leaf must push overlapping player");
    assert!(push_v.length() > 0.5);
    assert_eq!(push_v.y, 0.0);
}

#[test]
fn test_round_reset_restores_studio_props_and_frees_smoke_materials() {
    let mut app = App::new();
    app.add_event::<RoundResetEvent>();
    app.init_resource::<Assets<Mesh>>();
    app.init_resource::<Assets<StandardMaterial>>();
    app.add_systems(Update, handle_round_reset_entities_system);

    let mat_handle = app
        .world_mut()
        .resource_mut::<Assets<StandardMaterial>>()
        .add(StandardMaterial::default());

    let prop_ent = app
        .world_mut()
        .spawn((
            WorldStudioEntity {
                classname: "cycler_sprite".into(),
                model_path: "models/chick.mdl".into(),
                targetname: "chicken1".into(),
                is_solid: false,
                home_mins: Vec3::new(-8.0, 0.0, -8.0),
                home_maxs: Vec3::new(8.0, 16.0, 8.0),
            },
            crate::studio::world_entity::EntityCollisionBounds {
                mins: Vec3::ZERO,
                maxs: Vec3::ZERO,
            },
            Visibility::Hidden,
        ))
        .id();

    let smoke_ent = app
        .world_mut()
        .spawn((
            crate::sprite::SmokeBillboardParticle {
                velocity: Vec3::ZERO,
                lifetime: 1.0,
                max_lifetime: 10.0,
                hold_fade_at: 5.0,
                start_scale: 1.0,
                end_scale: 2.0,
                grow_duration: 1.0,
                base_rgb: [1.0; 3],
                base_alpha: 0.9,
            },
            crate::sprite::OwnedParticleMaterial(mat_handle.clone()),
        ))
        .id();

    app.world_mut().send_event(RoundResetEvent);
    app.update();

    assert_eq!(
        *app.world().get::<Visibility>(prop_ent).unwrap(),
        Visibility::Inherited
    );
    let restored_bounds = app
        .world()
        .get::<crate::studio::world_entity::EntityCollisionBounds>(prop_ent)
        .unwrap();
    assert_eq!(restored_bounds.maxs, Vec3::new(8.0, 16.0, 8.0));
    assert!(app.world().get_entity(smoke_ent).is_err());
    assert!(
        app.world()
            .resource::<Assets<StandardMaterial>>()
            .get(&mat_handle)
            .is_none(),
        "Owned smoke material must be removed on round reset"
    );
}

#[test]
fn test_break_entity_explosion_causes_no_hostage_damage_or_recoil() {
    let mut app = App::new();
    app.add_event::<BreakEntityEvent>();
    app.init_resource::<StudioModelStore>();
    app.init_resource::<crate::sprite::SpriteStore>();
    app.init_resource::<GameSearchPaths>();
    app.init_resource::<GoldSrcAudioBank>();
    app.init_resource::<Assets<AudioSource>>();
    app.init_resource::<Assets<Image>>();
    app.init_resource::<Assets<StandardMaterial>>();
    app.init_resource::<Assets<Mesh>>();
    app.add_systems(Update, handle_break_entity_events);

    let hostage_ent = app
        .world_mut()
        .spawn(crate::studio::world_entity::HostageEntity {
            health: 100.0,
            max_health: 100.0,
            is_dead: false,
            touched: false,
            pain_cooldown: 0.0,
            state: crate::studio::world_entity::HostageState::Stand,
            leader: None,
            velocity: Vec3::ZERO,
            next_use_time: 0.0,
            home_pos: Vec3::ZERO,
            home_rot: Quat::IDENTITY,
        })
        .id();

    let player_ent = app
        .world_mut()
        .spawn((
            crate::player::PlayerController::default(),
            crate::combat::PlayerRecoil::default(),
            Transform::from_translation(Vec3::ZERO),
        ))
        .id();

    app.world_mut().send_event(BreakEntityEvent {
        origin: Vec3::new(10.0, 0.0, 0.0),
        material: BreakableMaterial::Computer,
        model: "*65".into(),
        explodemagnitude: 1,
    });
    app.update();

    let hostage = app
        .world()
        .get::<crate::studio::world_entity::HostageEntity>(hostage_ent)
        .unwrap();
    assert!((hostage.health - 100.0).abs() < 1e-6);
    assert!(!hostage.is_dead);
    let recoil = app
        .world()
        .get::<crate::combat::PlayerRecoil>(player_ent)
        .unwrap();
    assert_eq!(recoil.punch_pitch, 0.0);
    assert_eq!(recoil.punch_yaw, 0.0);
}

#[test]
fn test_button_and_teleport_entities() {
    let mut app = App::new();
    app.init_resource::<Time>();
    app.init_resource::<GameSearchPaths>();
    app.init_resource::<GoldSrcAudioBank>();
    app.init_resource::<Assets<AudioSource>>();
    app.add_event::<FireTargetEvent>();

    let mut player = crate::player::PlayerController::default();
    player.sim.current.origin = [0.0, 0.0, 0.0];
    let player_ent = app.world_mut().spawn(player).id();

    app.world_mut().spawn(TriggerTeleportEntity {
        target: "dest_a".to_string(),
        bmin: Vec3::splat(-32.0),
        bmax: Vec3::splat(32.0),
    });
    app.world_mut().spawn(TeleportDestinationEntity {
        targetname: "dest_a".to_string(),
        origin_gs: [200.0, 300.0, 64.0],
        yaw_deg: 180.0,
    });
    let btn_ent = app
        .world_mut()
        .spawn(ButtonEntity {
            model: "*1".to_string(),
            target: "door_a".to_string(),
            targetname: String::new(),
            speed: 40.0,
            wait: 1.0,
            move_dir: Vec3::X,
            move_distance: 8.0,
            bmin: Vec3::ZERO,
            bmax: Vec3::splat(8.0),
            base_gs_origin: [0.0; 3],
            base_gs_mins: [0.0; 3],
            base_gs_maxs: [8.0; 3],
            press_sound: "buttons/button9.wav".to_string(),
            is_pressed: true,
            progress: 0.0,
            wait_timer: 1.0,
        })
        .id();

    app.add_systems(Update, (update_triggers_system, update_buttons_system));
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(std::time::Duration::from_secs_f32(0.1));
    app.update();

    let p = app
        .world()
        .get::<crate::player::PlayerController>(player_ent)
        .unwrap();
    assert_eq!(p.sim.current.origin, [200.0, 300.0, 64.0]);
    let btn = app.world().get::<ButtonEntity>(btn_ent).unwrap();
    assert!(btn.progress > 0.0);
}
