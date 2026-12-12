//! Unit tests for CS 1.6 HUD layout, digits, fade, pickup history, and sniper scope.

use super::*;

#[test]
fn test_leading_zero_suppression_across_widths() {
    assert_eq!(digit_at_and_visible(64, 0, 3, true), (0, false));
    assert_eq!(digit_at_and_visible(64, 1, 3, true), (6, true));
    assert_eq!(digit_at_and_visible(64, 2, 3, true), (4, true));

    assert_eq!(digit_at_and_visible(0, 0, 3, true), (0, false));
    assert_eq!(digit_at_and_visible(0, 1, 3, true), (0, false));
    assert_eq!(digit_at_and_visible(0, 2, 3, true), (0, true));

    assert_eq!(digit_at_and_visible(800, 0, 5, true), (0, false));
    assert_eq!(digit_at_and_visible(800, 1, 5, true), (0, false));
    assert_eq!(digit_at_and_visible(800, 2, 5, true), (8, true));
}

#[test]
fn test_weapon_card_specs_cover_all_weapons() {
    for wid in WeaponId::all() {
        assert!(
            WEAPON_CARD_SPECS.iter().any(|spec| spec.0 == wid),
            "Missing HUD card spec for {wid:?}"
        );
    }
}

fn dummy_test_atlas(
    dummy_img: Handle<Image>,
    minus_handle: Handle<Image>,
    plus_handle: Handle<Image>,
) -> HudAtlas {
    HudAtlas {
        digits: std::array::from_fn(|_| dummy_img.clone()),
        divider: dummy_img.clone(),
        cross: dummy_img.clone(),
        suit_full: dummy_img.clone(),
        suit_empty: dummy_img.clone(),
        suithelmet_full: dummy_img.clone(),
        suithelmet_empty: dummy_img.clone(),
        flash_empty: dummy_img.clone(),
        flash_full: dummy_img.clone(),
        flash_beam: dummy_img.clone(),
        dollar: dummy_img.clone(),
        minus: minus_handle,
        plus: plus_handle,
        c4_icon: dummy_img.clone(),
        defuser_icon: dummy_img.clone(),
        buyzone_icon: dummy_img.clone(),
        rescue_icon: dummy_img.clone(),
        escape_icon: dummy_img.clone(),
        vipsafety_icon: dummy_img.clone(),
        stopwatch: dummy_img.clone(),
        buckets: std::array::from_fn(|_| dummy_img.clone()),
        selection_frame: None,
        sniper_scope: None,
        scope_bezel: dummy_img,
        ammo_icons: HashMap::new(),
        weapon_cards: HashMap::new(),
    }
}

#[test]
fn test_hud_health_cross_and_digits_color_sync() {
    let mut app = App::new();
    app.add_plugins(bevy::time::TimePlugin);
    app.insert_resource(Assets::<HudAdditiveMaterial>::default());

    let dummy_img = Handle::default();
    app.insert_resource(dummy_test_atlas(
        dummy_img.clone(),
        dummy_img.clone(),
        dummy_img.clone(),
    ));

    let cross_mat = app
        .world_mut()
        .resource_mut::<Assets<HudAdditiveMaterial>>()
        .add(HudAdditiveMaterial::new(dummy_img.clone(), CS_HUD_AMBER));
    let digit_mat = app
        .world_mut()
        .resource_mut::<Assets<HudAdditiveMaterial>>()
        .add(HudAdditiveMaterial::new(dummy_img, CS_HUD_AMBER));

    let cross_ent = app
        .world_mut()
        .spawn((HudHealthCrossIcon, MaterialNode(cross_mat.clone())))
        .id();

    let digit_ent = app
        .world_mut()
        .spawn((
            HudHealthDigit(2),
            MaterialNode(digit_mat.clone()),
            Visibility::Inherited,
        ))
        .id();

    app.insert_resource(HudViewModel {
        health: 100.0,
        ..default()
    });

    app.add_systems(Update, update_hud_health_armor_system);
    app.update();

    // Full HP -> amber cross and digits
    let mats = app.world().resource::<Assets<HudAdditiveMaterial>>();
    assert_eq!(
        mats.get(
            app.world()
                .get::<MaterialNode<HudAdditiveMaterial>>(cross_ent)
                .unwrap()
                .id()
        )
        .unwrap()
        .uniform
        .color,
        LinearRgba::from(CS_HUD_AMBER.with_alpha(HUD_MIN_ALPHA))
    );
    assert_eq!(
        mats.get(
            app.world()
                .get::<MaterialNode<HudAdditiveMaterial>>(digit_ent)
                .unwrap()
                .id()
        )
        .unwrap()
        .uniform
        .color,
        LinearRgba::from(CS_HUD_AMBER.with_alpha(HUD_MIN_ALPHA))
    );

    // Low HP (<= 25) -> cross and digits turn red in sync
    app.world_mut().resource_mut::<HudViewModel>().health = 20.0;
    app.update();

    let mats = app.world().resource::<Assets<HudAdditiveMaterial>>();
    let expected_red = LinearRgba::from(CS_HUD_RED);
    let cross_c = mats.get(&cross_mat).unwrap().uniform.color;
    assert_eq!(
        (cross_c.red, cross_c.green, cross_c.blue),
        (expected_red.red, expected_red.green, expected_red.blue)
    );
    assert!(cross_c.alpha >= expected_red.alpha);
    assert_eq!(mats.get(&digit_mat).unwrap().uniform.color, cross_c);
}

#[test]
fn test_hud_pickup_history_stack_and_fade() {
    let mut app = App::new();
    app.add_plugins(bevy::time::TimePlugin);
    app.insert_resource(Assets::<HudAdditiveMaterial>::default());
    app.init_resource::<HudHistoryResource>();
    app.init_resource::<HudViewModel>();
    app.add_event::<ItemPickupEvent>();

    let dummy_img = Handle::default();
    app.insert_resource(dummy_test_atlas(
        dummy_img.clone(),
        dummy_img.clone(),
        dummy_img.clone(),
    ));

    let slot_mat = app
        .world_mut()
        .resource_mut::<Assets<HudAdditiveMaterial>>()
        .add(HudAdditiveMaterial::new(dummy_img, CS_HUD_AMBER));
    let slot0 = app
        .world_mut()
        .spawn((
            HudPickupSlot(0),
            MaterialNode(slot_mat),
            Node::default(),
            Visibility::Hidden,
        ))
        .id();

    app.add_systems(Update, update_hud_pickup_history_system);

    app.world_mut().send_event(ItemPickupEvent {
        weapon_id: Some(WeaponId::C4),
        ammo_caliber: None,
        is_defuser: false,
        is_kevlar: false,
    });
    app.update();

    assert_eq!(
        *app.world().get::<Visibility>(slot0).unwrap(),
        Visibility::Inherited
    );
    let history = app.world().resource::<HudHistoryResource>();
    assert_eq!(history.entries.len(), 1);
    assert_eq!(history.entries[0].size, Vec2::new(32.0, 32.0));
    assert_eq!(history.entries[0].lifetime, 0.0);
}

#[test]
fn test_hud_money_delta_animation_show_and_fade() {
    let mut app = App::new();
    app.init_resource::<Time>();
    app.init_resource::<HudBlinkAcct>();
    app.insert_resource(Assets::<HudAdditiveMaterial>::default());

    let dummy_img = Handle::default();
    let minus_handle = Handle::weak_from_u128(0x1111_2222);
    let plus_handle = Handle::weak_from_u128(0x3333_4444);
    app.insert_resource(dummy_test_atlas(
        dummy_img.clone(),
        minus_handle.clone(),
        plus_handle,
    ));

    app.insert_resource(HudViewModel {
        money: 10000,
        ..default()
    });
    let delta_root = app
        .world_mut()
        .spawn((HudMoneyDeltaRoot, Visibility::Hidden))
        .id();
    let sign_mat = app
        .world_mut()
        .resource_mut::<Assets<HudAdditiveMaterial>>()
        .add(HudAdditiveMaterial::new(dummy_img.clone(), CS_HUD_AMBER));
    let delta_digit_mat = app
        .world_mut()
        .resource_mut::<Assets<HudAdditiveMaterial>>()
        .add(HudAdditiveMaterial::new(dummy_img.clone(), CS_HUD_AMBER));
    let dollar_mat = app
        .world_mut()
        .resource_mut::<Assets<HudAdditiveMaterial>>()
        .add(HudAdditiveMaterial::new(dummy_img, CS_HUD_AMBER));
    let _delta_sign = app
        .world_mut()
        .spawn((
            HudMoneyDeltaSign,
            MaterialNode(sign_mat.clone()),
            Node::default(),
        ))
        .id();
    let delta_digit = app
        .world_mut()
        .spawn((
            HudMoneyDeltaDigit(2),
            MaterialNode(delta_digit_mat),
            Visibility::Hidden,
        ))
        .id();
    let _dollar_ent = app
        .world_mut()
        .spawn((HudMoneyDollar, MaterialNode(dollar_mat.clone())))
        .id();

    app.add_systems(Update, update_hud_money_system);
    // Frame 1 initializes prev_money without triggering delta popup
    app.update();
    assert_eq!(
        *app.world().get::<Visibility>(delta_root).unwrap(),
        Visibility::Hidden
    );

    // Penalty deducts $200 -> red delta row + red `$` appears
    app.world_mut().resource_mut::<HudViewModel>().money = 9800;
    app.update();
    assert_eq!(
        *app.world().get::<Visibility>(delta_root).unwrap(),
        Visibility::Inherited
    );
    let mats = app.world().resource::<Assets<HudAdditiveMaterial>>();
    assert_eq!(mats.get(&sign_mat).unwrap().texture, minus_handle);
    assert_eq!(
        *app.world().get::<Visibility>(delta_digit).unwrap(),
        Visibility::Inherited
    );
    assert!(mats.get(&dollar_mat).unwrap().uniform.color.red > 0.9);

    // Advance past 5.0s fade window -> delta hides and `$` settles back to CS_HUD_AMBER
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(std::time::Duration::from_secs_f32(5.1));
    app.update();
    assert_eq!(
        *app.world().get::<Visibility>(delta_root).unwrap(),
        Visibility::Hidden
    );
    let mats = app.world().resource::<Assets<HudAdditiveMaterial>>();
    assert_eq!(
        mats.get(&dollar_mat).unwrap().uniform.color,
        LinearRgba::from(CS_HUD_AMBER)
    );
}

#[test]
fn test_hud_phase2_3digit_clip_and_armor_helmet_gauge() {
    let mut app = App::new();
    app.insert_resource(Assets::<HudAdditiveMaterial>::default());
    let dummy_img = Handle::default();
    let helmet_handle = Handle::weak_from_u128(0x5555_6666);
    let mut atlas = dummy_test_atlas(dummy_img.clone(), dummy_img.clone(), dummy_img);
    atlas.suithelmet_full = helmet_handle.clone();
    let digit1_handle = Handle::weak_from_u128(0x7777_8888);
    atlas.digits[1] = digit1_handle.clone();
    app.insert_resource(atlas);

    let clip0_mat = app
        .world_mut()
        .resource_mut::<Assets<HudAdditiveMaterial>>()
        .add(HudAdditiveMaterial::new(Handle::default(), CS_HUD_AMBER));
    let clip0_ent = app
        .world_mut()
        .spawn((
            HudClipDigit(0),
            MaterialNode(clip0_mat.clone()),
            Visibility::Hidden,
            Node::default(),
        ))
        .id();
    app.insert_resource(HudViewModel {
        active_weapon_id: Some(WeaponId::M249),
        active_clip: 100,
        active_reserve: 200,
        health: 100.0,
        armor: 50.0,
        has_helmet: true,
        ..default()
    });

    let suit_full_mat = app
        .world_mut()
        .resource_mut::<Assets<HudAdditiveMaterial>>()
        .add(HudAdditiveMaterial::new(Handle::default(), CS_HUD_AMBER));
    let suit_full_ent = app
        .world_mut()
        .spawn((
            HudArmorSuitFull,
            MaterialNode(suit_full_mat.clone()),
            Node::default(),
            Visibility::Hidden,
        ))
        .id();
    app.add_systems(
        Update,
        (update_hud_ammo_system, update_hud_health_armor_system),
    );
    app.update();

    let mats = app.world().resource::<Assets<HudAdditiveMaterial>>();
    assert_eq!(
        *app.world().get::<Visibility>(clip0_ent).unwrap(),
        Visibility::Inherited
    );
    assert_eq!(mats.get(&clip0_mat).unwrap().texture, digit1_handle);
    assert_eq!(
        *app.world().get::<Visibility>(suit_full_ent).unwrap(),
        Visibility::Inherited
    );
    assert_eq!(mats.get(&suit_full_mat).unwrap().texture, helmet_handle);
    assert!((mats.get(&suit_full_mat).unwrap().uniform.uv_rect.y - 0.5).abs() < 1e-4);
}
