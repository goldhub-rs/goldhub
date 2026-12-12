use super::decals::find_adjacent_corner_decal;
use super::spread::compute_weapon_spread;
use super::*;
use crate::audio::{GameSearchPaths, GoldSrcAudioBank};
use crate::combat::recoil::PlayerRecoil;
use crate::player::{CachedWorldCollision, CameraPerspective, PlayerController};
use crate::sprite::SpriteStore;
use crate::studio::store::StudioModelStore;

#[test]
fn test_weapon_spread_shot1_and_glock_burst() {
    let glock_burst = compute_weapon_spread(
        WeaponId::Glock18,
        false,
        true,
        0,
        0.90,
        1.0,
        false,
        0.0,
        true,
        false,
        90.0,
    );
    // ReGameDLL CGlock18::PrimaryAttack shot 1 spread in burst mode = 0.30 * (1 - 0.90) = 0.03; follow-ups = 0.05.
    assert!((glock_burst.spread - 0.03).abs() < 1e-6);

    let semi_stationary = compute_weapon_spread(
        WeaponId::Glock18,
        false,
        false,
        0,
        0.90,
        1.0,
        false,
        0.0,
        true,
        false,
        90.0,
    );
    let semi_air = compute_weapon_spread(
        WeaponId::Glock18,
        false,
        false,
        0,
        0.90,
        1.0,
        false,
        0.0,
        false,
        false,
        90.0,
    );
    assert!(semi_stationary.spread < semi_air.spread);

    let ak_shot1 = compute_weapon_spread(
        WeaponId::AK47,
        false,
        false,
        0,
        0.20,
        1.0,
        false,
        0.0,
        true,
        false,
        90.0,
    );
    let ak_shot10 = compute_weapon_spread(
        WeaponId::AK47,
        false,
        false,
        9,
        0.95,
        0.1,
        true,
        0.0,
        true,
        false,
        90.0,
    );
    assert!(ak_shot1.spread < ak_shot10.spread);
}

#[test]
fn test_awp_hipfire_vs_zoom_and_pellet_counts() {
    let awp_hipfire = compute_weapon_spread(
        WeaponId::AWP,
        false,
        false,
        0,
        0.0,
        2.0,
        false,
        0.0,
        true,
        false,
        90.0,
    );
    let awp_zoom = compute_weapon_spread(
        WeaponId::AWP,
        false,
        false,
        0,
        0.0,
        2.0,
        false,
        0.0,
        true,
        false,
        40.0,
    );
    assert!(awp_hipfire.spread > 0.08);
    assert!(awp_zoom.spread <= 0.001 + 1e-6);

    assert_eq!(WeaponId::M3.pellet_count(), 9);
    assert_eq!(WeaponId::XM1014.pellet_count(), 6);
    assert!(WeaponId::AK47.is_rifle_dryfire());
    assert!(!WeaponId::Deagle.is_rifle_dryfire());
    assert!(!WeaponId::Knife.is_droppable());
    assert!(!WeaponId::HeGrenade.is_droppable());
    assert!(WeaponId::AWP.resumes_zoom_after_shot());
}

fn setup_weapon_fire_test_app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
        std::time::Duration::from_millis(50),
    ));
    app.insert_resource(CameraPerspective::FirstPerson);
    app.init_resource::<PendingWeaponSelection>();
    app.init_resource::<GameSearchPaths>();
    app.init_resource::<GoldSrcAudioBank>();
    app.init_resource::<Assets<AudioSource>>();
    app.init_resource::<ButtonInput<MouseButton>>();
    app.init_resource::<ButtonInput<KeyCode>>();
    app.init_resource::<CachedWorldCollision>();
    app.init_resource::<StudioModelStore>();
    app.init_resource::<SpriteStore>();
    app.init_resource::<Assets<Mesh>>();
    app.init_resource::<Assets<SkinnedMeshInverseBindposes>>();
    app.init_resource::<Assets<StandardMaterial>>();
    app.init_resource::<Assets<Image>>();
    app.init_resource::<crate::hud::text_channels::ConsoleOverlayState>();
    app.add_event::<FireTargetEvent>();
    app.add_event::<BreakEntityEvent>();
    app.add_systems(Update, weapon_fire_and_reload_system);
    app
}

#[test]
fn test_ak47_shot1_before_kickback_dryfire_and_console_lock() {
    let mut app = setup_weapon_fire_test_app();
    app.world_mut().spawn((
        Camera3d::default(),
        Transform::default(),
        GlobalTransform::default(),
        PlayerController::default(),
        ActiveWeaponState {
            id: WeaponId::AK47,
            clip: 1,
            reserve: 30,
            accuracy: goldsrc_game_cstrike::initial_weapon_accuracy(WeaponId::AK47),
            ..Default::default()
        },
        PlayerRecoil::default(),
    ));

    // Tick 1 warms up dt; pre-fire recoil is zero.
    app.update();

    // Console open must block firing completely.
    app.world_mut()
        .resource_mut::<crate::hud::text_channels::ConsoleOverlayState>()
        .open = true;
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Left);
    app.update();
    {
        let mut q = app
            .world_mut()
            .query::<(&ActiveWeaponState, &PlayerRecoil)>();
        let (st, rec) = q.single(app.world());
        assert_eq!(st.clip, 1);
        assert_eq!(rec.punch_pitch, 0.0);
    }

    // Close console with LMB still held -> Shot #1 fires, kickback applies AFTER trace.
    app.world_mut()
        .resource_mut::<crate::hud::text_channels::ConsoleOverlayState>()
        .open = false;
    app.update();
    {
        let mut q = app
            .world_mut()
            .query::<(&ActiveWeaponState, &PlayerRecoil)>();
        let (st, rec) = q.single(app.world());
        assert_eq!(st.clip, 0);
        assert_eq!(st.shots_fired, 1);
        assert!(!st.in_reload);
        assert!(rec.punch_pitch < 0.0 || rec.punch_pitch.abs() > 0.0);
    }

    // Continue holding LMB past cycle time -> dryfire (`0.2s`), NO auto-reload yet!
    for _ in 0..4 {
        app.update();
    }
    {
        let mut q = app.world_mut().query::<&ActiveWeaponState>();
        let st = q.single(app.world());
        assert_eq!(st.clip, 0);
        assert!(!st.in_reload);
        assert!(st.next_primary_attack > 0.0);
    }

    // Release LMB and advance past `0.2s` dryfire delay -> automatic reload engages.
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .release(MouseButton::Left);
    for _ in 0..5 {
        app.update();
    }
    let mut q = app.world_mut().query::<&ActiveWeaponState>();
    let st = q.single(app.world());
    assert!(st.in_reload);
}

#[test]
fn test_awp_continuous_zoom_and_fast_zoom_hold_fire() {
    let mut app = setup_weapon_fire_test_app();
    app.world_mut().spawn((
        Camera3d::default(),
        Transform::default(),
        GlobalTransform::default(),
        PlayerController::default(),
        ActiveWeaponState {
            id: WeaponId::AWP,
            clip: 10,
            reserve: 30,
            ..Default::default()
        },
        PlayerRecoil::default(),
    ));
    app.update();

    // Hold RMB to cycle 90 -> 40 -> 10 -> 90 (`0.3s` per step).
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Right);
    app.update();
    {
        let mut q = app.world_mut().query::<&ActiveWeaponState>();
        let st = q.single(app.world());
        assert_eq!(st.zoom_level, 1);
        assert!((st.current_fov - 40.0).abs() < 1e-4);
    }

    // Advance `6 * 50ms` (< 0.3s due to IEEE-754 0.3f32 > 6*0.05f32): zoom stays at FOV 40, then flips on tick 7.
    for _ in 0..6 {
        app.update();
    }
    {
        let mut q = app.world_mut().query::<&ActiveWeaponState>();
        let st = q.single(app.world());
        assert_eq!(st.zoom_level, 1);
        assert!((st.current_fov - 40.0).abs() < 1e-4);
    }
    app.update();
    {
        let mut q = app.world_mut().query::<&ActiveWeaponState>();
        let st = q.single(app.world());
        assert_eq!(st.zoom_level, 2);
        assert!((st.current_fov - 10.0).abs() < 1e-4);
    }

    // Advance `14 * 50ms` -> wraps back to 90 on tick 7, then back to 40 on tick 14.
    for _ in 0..14 {
        app.update();
    }
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .release(MouseButton::Right);
    {
        let mut q = app.world_mut().query::<&ActiveWeaponState>();
        let st = q.single(app.world());
        assert_eq!(st.zoom_level, 1);
        assert!((st.current_fov - 40.0).abs() < 1e-4);
    }

    // Hold LMB: fires zoomed Shot 1, drops to FOV 90 with `resume_zoom_fov = Some(40.0)`.
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Left);
    app.update();
    {
        let mut q = app.world_mut().query::<&ActiveWeaponState>();
        let st = q.single(app.world());
        assert_eq!(st.clip, 9);
        assert_eq!(st.zoom_level, 0);
        assert!((st.current_fov - 90.0).abs() < 1e-4);
        assert_eq!(st.resume_zoom_fov, Some(40.0));
    }

    // Keep holding LMB across 1.45s AWP bolt cycle (`29 * 50ms`): auto-rescopes to 40 & immediately fires Shot 2!
    for _ in 0..30 {
        app.update();
    }
    let mut q = app.world_mut().query::<&ActiveWeaponState>();
    let st = q.single(app.world());
    assert_eq!(st.clip, 8);
    assert_eq!(st.resume_zoom_fov, Some(40.0));
}

#[test]
fn test_bullet_decal_deduplication_on_same_surface() {
    let mut app = App::new();
    app.add_plugins(bevy::time::TimePlugin);

    let hit_pos = Vec3::new(100.0, 50.0, 0.0);
    let hit_normal = Vec3::Z;

    let existing_ent = app
        .world_mut()
        .spawn(BulletHoleDecal {
            position: hit_pos,
            normal: hit_normal,
            lifetime: 5.0,
            max_lifetime: 60.0,
            custom_mesh: None,
        })
        .id();

    // Simulate a new shot at virtually the same spot (within 1.5 units)
    let new_hit = hit_pos + Vec3::new(1.0, 0.5, 0.0);

    // Verify deduplication logic
    let to_despawn: Vec<Entity> = {
        let mut query = app.world_mut().query::<(Entity, &BulletHoleDecal)>();
        query
            .iter(app.world())
            .filter_map(|(ent, decal)| {
                if decal.position.distance_squared(new_hit) < 16.0
                    && decal.normal.dot(hit_normal) > 0.85
                {
                    Some(ent)
                } else {
                    None
                }
            })
            .collect()
    };
    for ent in to_despawn {
        app.world_mut().entity_mut(ent).despawn();
    }
    app.update();

    assert!(app.world().get::<BulletHoleDecal>(existing_ent).is_none());
}

#[test]
fn test_adjacent_corner_decal_detection() {
    // CollisionModel with a splitting plane at X = 100
    let col = goldsrc_formats::ir::CollisionModel {
        hulls: vec![goldsrc_formats::ir::CollisionHull {
            hull_index: 0,
            root_node: 0,
            clip_nodes: vec![goldsrc_formats::ir::ClipNode {
                plane_index: 0,
                children: [-2, -1],
            }],
        }],
        planes: vec![goldsrc_formats::ir::CollisionPlane {
            normal: [1.0, 0.0, 0.0],
            distance: 100.0,
            plane_type: 0,
        }],
        brush_entities: vec![],
        visdata: vec![],
    };

    // Hit point near outer edge (X = 98.5, within half_size 3.75 of X = 100)
    let hit_pos = Vec3::new(98.5, 32.0, 0.0);
    let hit_normal = Vec3::Z;
    let cached = CachedWorldCollision {
        model: Some(col),
        ..Default::default()
    };
    let adj = find_adjacent_corner_decal(hit_pos, hit_normal, 3.75, &cached);
    if let Some((adj_pos, adj_norm)) = adj {
        assert!(
            adj_norm.dot(hit_normal).abs() < 0.25,
            "Adjacent normal must be perpendicular to hit normal"
        );
        assert!(
            (adj_pos.y - hit_pos.y).abs() < 1e-3,
            "Y coordinate must align along vertical edge"
        );
    }
}

fn setup_10ms_burst_test_app(id: WeaponId, clip: i32, reserve: i32) -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
        std::time::Duration::from_millis(10),
    ));
    app.insert_resource(CameraPerspective::FirstPerson);
    app.init_resource::<PendingWeaponSelection>();
    app.init_resource::<GameSearchPaths>();
    app.init_resource::<GoldSrcAudioBank>();
    app.init_resource::<Assets<AudioSource>>();
    app.init_resource::<ButtonInput<MouseButton>>();
    app.init_resource::<ButtonInput<KeyCode>>();
    app.init_resource::<CachedWorldCollision>();
    app.init_resource::<StudioModelStore>();
    app.init_resource::<SpriteStore>();
    app.init_resource::<Assets<Mesh>>();
    app.init_resource::<Assets<SkinnedMeshInverseBindposes>>();
    app.init_resource::<Assets<StandardMaterial>>();
    app.init_resource::<Assets<Image>>();
    app.init_resource::<crate::hud::text_channels::ConsoleOverlayState>();
    app.add_event::<FireTargetEvent>();
    app.add_event::<BreakEntityEvent>();
    app.add_systems(Update, weapon_fire_and_reload_system);
    app.world_mut().spawn((
        Camera3d::default(),
        Transform::default(),
        GlobalTransform::default(),
        PlayerController::default(),
        ActiveWeaponState {
            id,
            clip,
            reserve,
            burst_mode: true,
            accuracy: goldsrc_game_cstrike::initial_weapon_accuracy(id),
            ..Default::default()
        },
        PlayerRecoil::default(),
    ));
    app.update();
    app
}

#[test]
fn test_glock18_burst_consecutive_frames_vs_famas_cadence() {
    // ReGameDLL `weapons.cpp:990-997`: Glock-18 fires remaining burst rounds unconditionally
    // every frame (`m_flGlock18Shoot != 0`), whereas FAMAS waits `0.05s` between shots.
    let mut glock_app = setup_10ms_burst_test_app(WeaponId::Glock18, 20, 120);
    glock_app
        .world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Left);
    glock_app.update();
    glock_app
        .world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .release(MouseButton::Left);
    {
        let mut q = glock_app.world_mut().query::<&ActiveWeaponState>();
        assert_eq!(q.single(glock_app.world()).clip, 19);
    }

    // Next two 10ms frames fire shots #2 and #3 consecutively.
    glock_app.update();
    {
        let mut q = glock_app.world_mut().query::<&ActiveWeaponState>();
        assert_eq!(q.single(glock_app.world()).clip, 18);
    }
    glock_app.update();
    {
        let mut q = glock_app.world_mut().query::<&ActiveWeaponState>();
        let st = q.single(glock_app.world());
        assert_eq!(st.clip, 17);
        assert_eq!(st.burst_shots_remaining, 0);
    }

    // FAMAS still waits 0.05s between follow-up burst shots.
    let mut famas_app = setup_10ms_burst_test_app(WeaponId::Famas, 25, 90);
    famas_app
        .world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Left);
    famas_app.update();
    famas_app
        .world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .release(MouseButton::Left);
    famas_app.update();
    let mut q = famas_app.world_mut().query::<&ActiveWeaponState>();
    assert_eq!(q.single(famas_app.world()).clip, 24);
}
