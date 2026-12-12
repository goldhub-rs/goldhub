use super::*;

#[test]
fn test_wall_puff_scale_expansion() {
    let mut app = App::new();
    app.add_plugins(bevy::time::TimePlugin);

    let entity = app
        .world_mut()
        .spawn((
            Transform::from_scale(Vec3::splat(10.0)),
            WallPuffParticle {
                velocity: Vec3::ZERO,
                x_wind_direction: true,
                y_wind_direction: true,
                x_wind_magnitude: 0.0,
                y_wind_magnitude: 0.0,
                frame_counter: 0.0,
            },
        ))
        .id();

    app.add_systems(Update, update_wall_puff_particles_system);

    // Advance several frames
    for _ in 0..10 {
        app.update();
    }

    let tf = app.world().get::<Transform>(entity).unwrap();
    // Scale must have grown from initial 10.0
    assert!(
        tf.scale.x > 10.0,
        "Wall puff must expand as it dissipates: {:?}",
        tf.scale
    );
    assert!(
        tf.scale.x <= 28.0,
        "Wall puff scale must be bounded: {:?}",
        tf.scale
    );
}

#[test]
fn test_bullet_decals_fifo_pruning() {
    let mut app = App::new();
    app.add_plugins(bevy::time::TimePlugin);

    // Spawn 135 decals
    for i in 0..135 {
        app.world_mut().spawn(BulletHoleDecal {
            position: Vec3::new(i as f32, 0.0, 0.0),
            normal: Vec3::Z,
            lifetime: i as f32 * 0.1, // oldest has largest lifetime
            max_lifetime: 60.0,
            custom_mesh: None,
        });
    }

    app.add_systems(Update, update_bullet_decals_system);

    // Run system enough times to prune to 128
    for _ in 0..10 {
        app.update();
    }

    let remaining = app
        .world_mut()
        .query::<&BulletHoleDecal>()
        .iter(app.world())
        .count();
    assert_eq!(remaining, 128, "Active decals must be bounded to 128 max");
}

#[test]
fn test_sutherland_hodgman_edge_and_corner_clipping() {
    // Wall face ending at X = 100.0 (facing +Z)
    let front_face = BspDecalFace {
        model_index: 0,
        aabb_min: Vec3::new(0.0, 0.0, -0.5),
        aabb_max: Vec3::new(100.0, 128.0, 0.5),
        normal: Vec3::Z,
        plane_dist: 0.0,
        vertices: vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(100.0, 0.0, 0.0),
            Vec3::new(100.0, 128.0, 0.0),
            Vec3::new(0.0, 128.0, 0.0),
        ],
    };
    // Return L-corner face at X = 100.0 going back along -Z (facing +X)
    let return_face = BspDecalFace {
        model_index: 0,
        aabb_min: Vec3::new(99.5, 0.0, -100.0),
        aabb_max: Vec3::new(100.5, 128.0, 0.0),
        normal: Vec3::X,
        plane_dist: 100.0,
        vertices: vec![
            Vec3::new(100.0, 0.0, 0.0),
            Vec3::new(100.0, 0.0, -100.0),
            Vec3::new(100.0, 128.0, -100.0),
            Vec3::new(100.0, 128.0, 0.0),
        ],
    };

    // Shoot 2 units away from vertical corner edge X = 100 with a 16-unit decal (half = 8)
    let hit_pos = Vec3::new(98.0, 64.0, 0.0);

    let (front_pts, _, front_area) =
        clip_decal_polygon_to_face(&front_face, hit_pos, 16.0).expect("clips front face");
    // Must clip strictly at X = 100.0 without protruding past edge!
    assert!(front_pts.iter().all(|p| p.x <= 100.0 + 1e-4));
    assert!(front_area > 0.55 && front_area < 0.70);

    // Project onto return face at X = 100.0
    let proj_return = Vec3::new(100.0, 64.0, 0.0);
    let (ret_pts, _, ret_area) =
        clip_decal_polygon_to_face(&return_face, proj_return, 16.0).expect("wraps corner");
    assert!(ret_pts.iter().all(|p| p.z <= 1e-4));
    assert!(ret_area > 0.45 && ret_area < 0.55);
}

#[test]
fn test_aztec_weather_rain_streaks_and_splashes() {
    let mut app = App::new();
    app.add_plugins(bevy::time::TimePlugin);
    app.add_plugins(bevy::asset::AssetPlugin::default());
    app.init_resource::<Assets<Mesh>>();
    app.init_resource::<Assets<StandardMaterial>>();
    app.init_resource::<Assets<Image>>();
    app.init_resource::<WeatherRainStore>();

    app.insert_resource(crate::level::CurrentMapInfo {
        map_name: "de_aztec".to_string(),
        is_aztec: true,
    });

    app.world_mut().spawn((
        crate::player::PlayerController::default(),
        Transform::from_xyz(0.0, 50.0, 0.0),
    ));

    app.add_systems(Update, update_weather_rain_system);
    app.update();
    app.update();

    // Streaks should have spawned
    let streak_count = app
        .world_mut()
        .query::<&RainStreakParticle>()
        .iter(app.world())
        .count();
    assert!(
        streak_count > 0,
        "Aztec rain must spawn rain streak particles"
    );

    // Manually place a streak at ground level and simulate frame
    let streak_ent = app
        .world_mut()
        .query_filtered::<Entity, With<RainStreakParticle>>()
        .iter(app.world())
        .next()
        .unwrap();

    app.world_mut()
        .get_mut::<Transform>(streak_ent)
        .unwrap()
        .translation
        .y = -700.0;
    app.update();

    // A ripple splash particle should be spawned
    let splash_count = app
        .world_mut()
        .query::<&RainSplashParticle>()
        .iter(app.world())
        .count();
    assert!(
        splash_count > 0,
        "Ground impact must spawn a RainSplashParticle"
    );
}
