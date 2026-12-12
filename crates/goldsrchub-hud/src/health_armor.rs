//! CS 1.6 Health, Armor, and Ammo HUD panels and update systems.

use bevy::prelude::*;
use goldsrc_game_cstrike::{AmmoCaliber, WeaponId, get_weapon_def};

use crate::view_model::HudViewModel;
use crate::{
    CS_HUD_AMBER, CS_HUD_RED, HudAdditiveMaterial, HudAtlas, digit_at_and_visible,
    hud_color_with_fade, set_additive_mat,
};

#[derive(Component)]
pub struct HudHealthCrossIcon;

#[derive(Component)]
pub struct HudArmorSuitEmpty;

#[derive(Component)]
pub struct HudArmorSuitFull;

#[derive(Component)]
pub struct HudHealthDigit(pub usize);

#[derive(Component)]
pub struct HudArmorDigit(pub usize);

#[derive(Component)]
pub struct HudClipDigit(pub usize);

#[derive(Component)]
pub struct HudAmmoDivider;

#[derive(Component)]
pub struct HudReserveDigit(pub usize);

#[derive(Component)]
pub struct HudAmmoCaliberIcon;

#[derive(Component)]
pub struct HudAmmoRoot;

#[derive(Default)]
pub struct HudHealthArmorFadeState {
    prev_hp: Option<usize>,
    hp_fade: f32,
    prev_armor: Option<usize>,
    armor_fade: f32,
}

#[derive(Default)]
pub struct HudAmmoFadeState {
    prev_weapon: Option<WeaponId>,
    prev_clip: Option<i32>,
    prev_reserve: Option<i32>,
    ammo_fade: f32,
}

#[allow(clippy::too_many_lines)]
pub fn spawn_health_armor_ammo_hud(
    commands: &mut Commands,
    atlas: &HudAtlas,
    additive_mats: &mut Assets<HudAdditiveMaterial>,
) {
    // 1. Bottom-Left: Health Row (`left: 12px`, Cross + 3 digits, no leading zeros)
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                bottom: Val::Px(12.0),
                left: Val::Px(12.0),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: Val::Px(2.0),
                ..default()
            },
            GlobalZIndex(25),
        ))
        .with_children(|parent| {
            parent.spawn((
                HudHealthCrossIcon,
                MaterialNode(
                    additive_mats.add(HudAdditiveMaterial::new(atlas.cross.clone(), CS_HUD_AMBER)),
                ),
                Node {
                    width: Val::Px(24.0),
                    height: Val::Px(24.0),
                    ..default()
                },
            ));
            for i in 0..3 {
                let d = usize::from(i == 0);
                parent.spawn((
                    HudHealthDigit(i),
                    MaterialNode(additive_mats.add(HudAdditiveMaterial::new(
                        atlas.digits[d].clone(),
                        CS_HUD_AMBER,
                    ))),
                    Node {
                        width: Val::Px(20.0),
                        height: Val::Px(25.0),
                        ..default()
                    },
                ));
            }
        });

    // 2. Bottom-Left: Armor Row (`left: 120px`, Suit + Helmet drain gauge + 3 digits)
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                bottom: Val::Px(12.0),
                left: Val::Px(120.0),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: Val::Px(2.0),
                ..default()
            },
            GlobalZIndex(25),
        ))
        .with_children(|parent| {
            parent
                .spawn(Node {
                    width: Val::Px(24.0),
                    height: Val::Px(24.0),
                    position_type: PositionType::Relative,
                    ..default()
                })
                .with_children(|gauge| {
                    gauge.spawn((
                        HudArmorSuitEmpty,
                        MaterialNode(additive_mats.add(HudAdditiveMaterial::new(
                            atlas.suit_empty.clone(),
                            CS_HUD_AMBER,
                        ))),
                        Node {
                            position_type: PositionType::Absolute,
                            left: Val::Px(0.0),
                            top: Val::Px(0.0),
                            width: Val::Px(24.0),
                            height: Val::Px(24.0),
                            ..default()
                        },
                    ));
                    gauge.spawn((
                        HudArmorSuitFull,
                        MaterialNode(additive_mats.add(HudAdditiveMaterial::new(
                            atlas.suit_full.clone(),
                            CS_HUD_AMBER,
                        ))),
                        Node {
                            position_type: PositionType::Absolute,
                            left: Val::Px(0.0),
                            bottom: Val::Px(0.0),
                            width: Val::Px(24.0),
                            height: Val::Px(0.0),
                            ..default()
                        },
                        Visibility::Hidden,
                    ));
                });
            for i in 0..3 {
                let d = usize::from(i == 0);
                parent.spawn((
                    HudArmorDigit(i),
                    MaterialNode(additive_mats.add(HudAdditiveMaterial::new(
                        atlas.digits[d].clone(),
                        CS_HUD_AMBER,
                    ))),
                    Node {
                        width: Val::Px(20.0),
                        height: Val::Px(25.0),
                        ..default()
                    },
                ));
            }
        });

    // 4. Bottom-Right (`right: 8px`): Ammo Row (`[3-digit Clip | Reserve] [24x24 Caliber]` or `[Count] [24x24 Grenade/C4]`)
    commands
        .spawn((
            HudAmmoRoot,
            Node {
                position_type: PositionType::Absolute,
                bottom: Val::Px(12.0),
                right: Val::Px(8.0),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: Val::Px(2.0),
                ..default()
            },
            GlobalZIndex(25),
        ))
        .with_children(|parent| {
            for i in 0..3 {
                let d = if i == 1 { 3 } else { 0 };
                parent.spawn((
                    HudClipDigit(i),
                    MaterialNode(additive_mats.add(HudAdditiveMaterial::new(
                        atlas.digits[d].clone(),
                        CS_HUD_AMBER,
                    ))),
                    Node {
                        width: Val::Px(20.0),
                        height: Val::Px(25.0),
                        ..default()
                    },
                    if i == 0 {
                        Visibility::Hidden
                    } else {
                        Visibility::Inherited
                    },
                ));
            }
            parent.spawn((
                HudAmmoDivider,
                MaterialNode(additive_mats.add(HudAdditiveMaterial::new(
                    atlas.divider.clone(),
                    CS_HUD_AMBER,
                ))),
                Node {
                    width: Val::Px(2.0),
                    height: Val::Px(25.0),
                    margin: UiRect::horizontal(Val::Px(4.0)),
                    ..default()
                },
            ));
            parent.spawn((
                HudReserveDigit(0),
                MaterialNode(additive_mats.add(HudAdditiveMaterial::new(
                    atlas.digits[0].clone(),
                    CS_HUD_AMBER,
                ))),
                Visibility::Hidden,
                Node {
                    width: Val::Px(20.0),
                    height: Val::Px(25.0),
                    ..default()
                },
            ));
            parent.spawn((
                HudReserveDigit(1),
                MaterialNode(additive_mats.add(HudAdditiveMaterial::new(
                    atlas.digits[9].clone(),
                    CS_HUD_AMBER,
                ))),
                Node {
                    width: Val::Px(20.0),
                    height: Val::Px(25.0),
                    ..default()
                },
            ));
            parent.spawn((
                HudReserveDigit(2),
                MaterialNode(additive_mats.add(HudAdditiveMaterial::new(
                    atlas.digits[0].clone(),
                    CS_HUD_AMBER,
                ))),
                Node {
                    width: Val::Px(20.0),
                    height: Val::Px(25.0),
                    ..default()
                },
            ));
            let default_cal = atlas
                .ammo_icons
                .get(&AmmoCaliber::Nato556)
                .cloned()
                .unwrap_or_else(|| atlas.cross.clone());
            parent.spawn((
                HudAmmoCaliberIcon,
                MaterialNode(
                    additive_mats.add(HudAdditiveMaterial::new(default_cal, CS_HUD_AMBER)),
                ),
                Node {
                    width: Val::Px(24.0),
                    height: Val::Px(24.0),
                    margin: UiRect {
                        left: Val::Px(4.0),
                        bottom: Val::Px(3.0),
                        ..default()
                    },
                    ..default()
                },
            ));
        });
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub fn update_hud_health_armor_system(
    time_opt: Option<Res<Time>>,
    mut fade_state: Local<HudHealthArmorFadeState>,
    atlas_opt: Option<Res<HudAtlas>>,
    mut additive_mats_opt: Option<ResMut<Assets<HudAdditiveMaterial>>>,
    vm: Res<HudViewModel>,
    hp_cross_query: Query<
        &MaterialNode<HudAdditiveMaterial>,
        (
            With<HudHealthCrossIcon>,
            Without<HudHealthDigit>,
            Without<HudArmorDigit>,
            Without<HudArmorSuitEmpty>,
            Without<HudArmorSuitFull>,
        ),
    >,
    mut hp_digits: Query<
        (
            &HudHealthDigit,
            &MaterialNode<HudAdditiveMaterial>,
            &mut Visibility,
        ),
        (
            Without<HudArmorDigit>,
            Without<HudArmorSuitEmpty>,
            Without<HudArmorSuitFull>,
        ),
    >,
    armor_empty_q: Query<
        &MaterialNode<HudAdditiveMaterial>,
        (
            With<HudArmorSuitEmpty>,
            Without<HudHealthCrossIcon>,
            Without<HudHealthDigit>,
            Without<HudArmorDigit>,
            Without<HudArmorSuitFull>,
        ),
    >,
    mut armor_full_q: Query<
        (
            &MaterialNode<HudAdditiveMaterial>,
            &mut Node,
            &mut Visibility,
        ),
        (
            With<HudArmorSuitFull>,
            Without<HudHealthCrossIcon>,
            Without<HudHealthDigit>,
            Without<HudArmorDigit>,
            Without<HudArmorSuitEmpty>,
        ),
    >,
    mut armor_digits: Query<
        (
            &HudArmorDigit,
            &MaterialNode<HudAdditiveMaterial>,
            &mut Visibility,
        ),
        (
            Without<HudHealthDigit>,
            Without<HudArmorSuitEmpty>,
            Without<HudArmorSuitFull>,
        ),
    >,
) {
    let (Some(atlas), Some(mats)) = (atlas_opt, additive_mats_opt.as_deref_mut()) else {
        return;
    };
    let dt = time_opt.as_ref().map_or(0.0, |t| t.delta_secs());
    let hp = (vm.health.round() as usize).min(999);
    if fade_state.prev_hp.is_some_and(|prev| prev != hp) {
        fade_state.hp_fade = 2.0;
    }
    fade_state.prev_hp = Some(hp);
    fade_state.hp_fade = (fade_state.hp_fade - dt * 0.4).max(0.0);

    let base_hp_color = if vm.health <= 25.0 {
        CS_HUD_RED
    } else {
        CS_HUD_AMBER
    };
    let hp_color = hud_color_with_fade(base_hp_color, fade_state.hp_fade);
    for mat_node in &hp_cross_query {
        set_additive_mat(mats, &mat_node.0, None, Some(hp_color), None);
    }
    for (digit, mat_node, mut vis) in &mut hp_digits {
        let (d, show) = digit_at_and_visible(hp, digit.0, 3, true);
        set_additive_mat(
            mats,
            &mat_node.0,
            Some(&atlas.digits[d]),
            Some(hp_color),
            None,
        );
        *vis = if show {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }

    let armor = (vm.armor.round() as usize).min(999);
    if fade_state.prev_armor.is_some_and(|prev| prev != armor) {
        fade_state.armor_fade = 2.0;
    }
    fade_state.prev_armor = Some(armor);
    fade_state.armor_fade = (fade_state.armor_fade - dt * 0.4).max(0.0);
    let armor_color = hud_color_with_fade(CS_HUD_AMBER, fade_state.armor_fade);

    let empty_tex = if vm.has_helmet {
        &atlas.suithelmet_empty
    } else {
        &atlas.suit_empty
    };
    let full_tex = if vm.has_helmet {
        &atlas.suithelmet_full
    } else {
        &atlas.suit_full
    };
    for mat_node in &armor_empty_q {
        set_additive_mat(mats, &mat_node.0, Some(empty_tex), Some(armor_color), None);
    }
    let filled_px = ((24.0 * (armor.min(100) as f32)) / 100.0).round();
    let crop_top = (24.0 - filled_px).clamp(0.0, 24.0);
    for (mat_node, mut node, mut vis) in &mut armor_full_q {
        if filled_px > 0.0 {
            node.height = Val::Px(filled_px);
            set_additive_mat(
                mats,
                &mat_node.0,
                Some(full_tex),
                Some(armor_color),
                Some(Vec4::new(0.0, crop_top / 24.0, 1.0, 1.0)),
            );
            *vis = Visibility::Inherited;
        } else {
            *vis = Visibility::Hidden;
        }
    }
    for (digit, mat_node, mut vis) in &mut armor_digits {
        let (d, show) = digit_at_and_visible(armor, digit.0, 3, true);
        set_additive_mat(
            mats,
            &mat_node.0,
            Some(&atlas.digits[d]),
            Some(armor_color),
            None,
        );
        *vis = if show {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
}

#[allow(clippy::type_complexity, clippy::too_many_lines)]
pub fn update_hud_ammo_system(
    time_opt: Option<Res<Time>>,
    mut fade_state: Local<HudAmmoFadeState>,
    atlas_opt: Option<Res<HudAtlas>>,
    mut additive_mats_opt: Option<ResMut<Assets<HudAdditiveMaterial>>>,
    vm: Res<HudViewModel>,
    mut ammo_nodes: ParamSet<(
        Query<&mut Visibility, With<HudAmmoRoot>>,
        Query<(
            &HudClipDigit,
            &MaterialNode<HudAdditiveMaterial>,
            &mut Visibility,
            &mut Node,
        )>,
        Query<&mut Node, With<HudAmmoDivider>>,
        Query<(
            &HudReserveDigit,
            &MaterialNode<HudAdditiveMaterial>,
            &mut Visibility,
        )>,
        Query<
            (
                &MaterialNode<HudAdditiveMaterial>,
                &mut Visibility,
                &mut Node,
            ),
            With<HudAmmoCaliberIcon>,
        >,
    )>,
) {
    let (Some(weapon_id), Some(atlas), Some(mats)) = (
        vm.active_weapon_id,
        atlas_opt,
        additive_mats_opt.as_deref_mut(),
    ) else {
        for mut vis in &mut ammo_nodes.p0() {
            *vis = Visibility::Hidden;
        }
        return;
    };

    if weapon_id == WeaponId::Knife {
        fade_state.prev_weapon = Some(weapon_id);
        for mut vis in &mut ammo_nodes.p0() {
            *vis = Visibility::Hidden;
        }
        return;
    }
    for mut vis in &mut ammo_nodes.p0() {
        *vis = Visibility::Inherited;
    }

    let dt = time_opt.as_ref().map_or(0.0, |t| t.delta_secs());
    let changed = fade_state.prev_weapon.is_some_and(|w| w != weapon_id)
        || fade_state.prev_clip.is_some_and(|c| c != vm.active_clip)
        || fade_state
            .prev_reserve
            .is_some_and(|r| r != vm.active_reserve);
    if changed {
        fade_state.ammo_fade = 2.0;
    }
    fade_state.prev_weapon = Some(weapon_id);
    fade_state.prev_clip = Some(vm.active_clip);
    fade_state.prev_reserve = Some(vm.active_reserve);
    fade_state.ammo_fade = (fade_state.ammo_fade - dt * 0.4).max(0.0);

    let def = get_weapon_def(weapon_id);
    let base_clip_color = if def.uses_clip && vm.active_clip <= 0 {
        CS_HUD_RED
    } else {
        CS_HUD_AMBER
    };
    let clip_color = hud_color_with_fade(base_clip_color, fade_state.ammo_fade);
    let ammo_color = hud_color_with_fade(CS_HUD_AMBER, fade_state.ammo_fade);

    if def.uses_clip {
        let clip = vm.active_clip.clamp(0, 999) as usize;
        for (digit, mat_node, mut vis, mut node) in &mut ammo_nodes.p1() {
            node.display = Display::Flex;
            let (d, show) = digit_at_and_visible(clip, digit.0, 3, true);
            set_additive_mat(
                mats,
                &mat_node.0,
                Some(&atlas.digits[d]),
                Some(clip_color),
                None,
            );
            *vis = if show {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
        }
        for mut div_node in &mut ammo_nodes.p2() {
            div_node.display = Display::Flex;
        }
    } else {
        for (_, _, _, mut node) in &mut ammo_nodes.p1() {
            node.display = Display::None;
        }
        for mut div_node in &mut ammo_nodes.p2() {
            div_node.display = Display::None;
        }
    }

    let count_val = if def.uses_clip {
        vm.active_reserve.clamp(0, 999) as usize
    } else {
        vm.active_reserve.max(vm.active_clip).clamp(0, 999) as usize
    };
    for (digit, mat_node, mut vis) in &mut ammo_nodes.p3() {
        let (d, show) = digit_at_and_visible(count_val, digit.0, 3, true);
        set_additive_mat(
            mats,
            &mat_node.0,
            Some(&atlas.digits[d]),
            Some(ammo_color),
            None,
        );
        *vis = if show {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }

    for (mat_node, mut cal_vis, mut cal_node) in &mut ammo_nodes.p4() {
        if let Some(icon) = atlas.ammo_icons.get(&def.caliber) {
            set_additive_mat(mats, &mat_node.0, Some(icon), Some(ammo_color), None);
            if let Some((_, _, w, h)) = def.caliber.hud7_rect() {
                cal_node.width = Val::Px(w as f32);
                cal_node.height = Val::Px(h as f32);
            }
            *cal_vis = Visibility::Inherited;
        } else {
            *cal_vis = Visibility::Hidden;
        }
    }
}
