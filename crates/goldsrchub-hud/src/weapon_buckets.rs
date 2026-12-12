//! CS 1.6 `DrawWList` weapon bucket menu, card specs, and selection system.

use bevy::prelude::*;
use goldsrc_game_cstrike::{WeaponId, get_weapon_def};

use crate::view_model::{HudViewModel, HudWeaponSlotInfo};
use crate::{CS_HUD_AMBER, CS_HUD_RED, HudAdditiveMaterial, HudAtlas, set_additive_mat};

pub const MAX_CARDS_PER_COL: usize = 6;

#[derive(Component)]
pub struct HudWeaponMenuRoot;

#[derive(Component)]
pub struct HudWeaponBucketIcon(pub u8);

#[derive(Component)]
pub struct HudSlotInactiveContainer(pub u8);

#[derive(Component)]
pub struct HudSlotActiveContainer(pub u8);

#[derive(Component)]
pub struct HudSlotInactiveBox(pub u8, pub usize);

#[derive(Component)]
pub struct HudSlotCard(pub u8, pub usize);

#[derive(Component)]
pub struct HudSlotCardSprite(pub u8, pub usize);

#[derive(Component)]
pub struct HudSlotCardSelection(pub u8, pub usize);

#[derive(Component)]
pub struct HudSlotCardAmmoTrack(pub u8, pub usize);

#[derive(Component)]
pub struct HudSlotCardAmmoFill(pub u8, pub usize);

pub const WEAPON_CARD_SPECS: &[(WeaponId, &str, u32, u32, &str, u32, u32, u32, u32)] = &[
    (
        WeaponId::AK47,
        "sprites/640hud10.spr",
        0,
        0,
        "sprites/640hud11.spr",
        0,
        0,
        170,
        45,
    ),
    (
        WeaponId::AWP,
        "sprites/640hud2.spr",
        0,
        135,
        "sprites/640hud5.spr",
        0,
        135,
        170,
        45,
    ),
    (
        WeaponId::G3SG1,
        "sprites/640hud2.spr",
        0,
        180,
        "sprites/640hud5.spr",
        0,
        180,
        170,
        45,
    ),
    (
        WeaponId::M249,
        "sprites/640hud3.spr",
        0,
        0,
        "sprites/640hud6.spr",
        0,
        0,
        170,
        45,
    ),
    (
        WeaponId::M3,
        "sprites/640hud1.spr",
        0,
        135,
        "sprites/640hud4.spr",
        0,
        135,
        170,
        45,
    ),
    (
        WeaponId::M4A1,
        "sprites/640hud2.spr",
        0,
        45,
        "sprites/640hud5.spr",
        0,
        45,
        170,
        45,
    ),
    (
        WeaponId::Mp5,
        "sprites/640hud1.spr",
        0,
        180,
        "sprites/640hud4.spr",
        0,
        180,
        170,
        45,
    ),
    (
        WeaponId::P90,
        "sprites/640hud12.spr",
        0,
        0,
        "sprites/640hud13.spr",
        0,
        0,
        170,
        45,
    ),
    (
        WeaponId::Scout,
        "sprites/640hud12.spr",
        0,
        45,
        "sprites/640hud13.spr",
        0,
        45,
        170,
        45,
    ),
    (
        WeaponId::Sg552,
        "sprites/640hud10.spr",
        0,
        45,
        "sprites/640hud11.spr",
        0,
        45,
        170,
        45,
    ),
    (
        WeaponId::Tmp,
        "sprites/640hud2.spr",
        0,
        0,
        "sprites/640hud5.spr",
        0,
        0,
        170,
        45,
    ),
    (
        WeaponId::XM1014,
        "sprites/640hud12.spr",
        0,
        135,
        "sprites/640hud13.spr",
        0,
        135,
        170,
        45,
    ),
    (
        WeaponId::Mac10,
        "sprites/640hud14.spr",
        0,
        0,
        "sprites/640hud15.spr",
        0,
        0,
        170,
        45,
    ),
    (
        WeaponId::Aug,
        "sprites/640hud14.spr",
        0,
        45,
        "sprites/640hud15.spr",
        0,
        45,
        170,
        45,
    ),
    (
        WeaponId::Ump45,
        "sprites/640hud16.spr",
        0,
        0,
        "sprites/640hud16.spr",
        0,
        0,
        170,
        45,
    ),
    (
        WeaponId::Sg550,
        "sprites/640hud14.spr",
        0,
        180,
        "sprites/640hud15.spr",
        0,
        180,
        170,
        45,
    ),
    (
        WeaponId::Galil,
        "sprites/640hud17.spr",
        0,
        45,
        "sprites/640hud18.spr",
        0,
        45,
        170,
        45,
    ),
    (
        WeaponId::Famas,
        "sprites/640hud17.spr",
        0,
        90,
        "sprites/640hud18.spr",
        0,
        90,
        170,
        45,
    ),
    (
        WeaponId::Deagle,
        "sprites/640hud10.spr",
        0,
        90,
        "sprites/640hud11.spr",
        0,
        90,
        170,
        45,
    ),
    (
        WeaponId::Glock18,
        "sprites/640hud1.spr",
        0,
        45,
        "sprites/640hud4.spr",
        0,
        45,
        170,
        45,
    ),
    (
        WeaponId::Glock,
        "sprites/640hud1.spr",
        0,
        45,
        "sprites/640hud4.spr",
        0,
        45,
        170,
        45,
    ),
    (
        WeaponId::P228,
        "sprites/640hud12.spr",
        0,
        90,
        "sprites/640hud13.spr",
        0,
        90,
        170,
        45,
    ),
    (
        WeaponId::USP45,
        "sprites/640hud1.spr",
        0,
        90,
        "sprites/640hud4.spr",
        0,
        90,
        170,
        45,
    ),
    (
        WeaponId::Elite,
        "sprites/640hud14.spr",
        0,
        90,
        "sprites/640hud15.spr",
        0,
        90,
        170,
        45,
    ),
    (
        WeaponId::FiveSeven,
        "sprites/640hud14.spr",
        0,
        135,
        "sprites/640hud15.spr",
        0,
        135,
        170,
        45,
    ),
    (
        WeaponId::Knife,
        "sprites/640hud10.spr",
        0,
        135,
        "sprites/640hud11.spr",
        0,
        135,
        170,
        45,
    ),
    (
        WeaponId::HeGrenade,
        "sprites/640hud3.spr",
        0,
        45,
        "sprites/640hud6.spr",
        0,
        45,
        170,
        45,
    ),
    (
        WeaponId::Flashbang,
        "sprites/640hud3.spr",
        0,
        90,
        "sprites/640hud6.spr",
        0,
        90,
        170,
        45,
    ),
    (
        WeaponId::SmokeGrenade,
        "sprites/640hud3.spr",
        0,
        135,
        "sprites/640hud6.spr",
        0,
        135,
        170,
        45,
    ),
    (
        WeaponId::C4,
        "sprites/640hud1.spr",
        0,
        0,
        "sprites/640hud4.spr",
        0,
        0,
        170,
        45,
    ),
];

/// Builds the classic CS 1.6 HUD layout with authentic translucent sprites from `640hud*.spr`.
#[allow(clippy::too_many_lines)]
pub fn spawn_weapon_menu_hud(
    commands: &mut Commands,
    atlas: &HudAtlas,
    additive_mats: &mut Assets<HudAdditiveMaterial>,
) {
    // 8. Top-Left next to Radar (`left = 154, top = 10`): Classic CS 1.6 `DrawWList` Selection Menu
    commands
        .spawn((
            HudWeaponMenuRoot,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(154.0),
                top: Val::Px(10.0),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::FlexStart,
                column_gap: Val::Px(5.0),
                ..default()
            },
            GlobalZIndex(25),
            Visibility::Hidden,
        ))
        .with_children(|menu| {
            let fallback_card = atlas
                .weapon_cards
                .get(&WeaponId::Knife)
                .map_or_else(|| atlas.cross.clone(), |c| c.normal.clone());
            let sel_img = atlas
                .selection_frame
                .clone()
                .unwrap_or_else(|| fallback_card.clone());

            for slot_idx in 1..=5u8 {
                menu.spawn(Node {
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::FlexStart,
                    row_gap: Val::Px(5.0),
                    ..default()
                })
                .with_children(|col| {
                    col.spawn((
                        HudWeaponBucketIcon(slot_idx),
                        MaterialNode(additive_mats.add(HudAdditiveMaterial::new(
                            atlas.buckets[(slot_idx - 1) as usize].clone(),
                            CS_HUD_AMBER,
                        ))),
                        Node {
                            width: Val::Px(20.0),
                            height: Val::Px(20.0),
                            ..default()
                        },
                    ));

                    col.spawn((
                        HudSlotInactiveContainer(slot_idx),
                        Node {
                            flex_direction: FlexDirection::Column,
                            row_gap: Val::Px(5.0),
                            ..default()
                        },
                    ))
                    .with_children(|inactive_col| {
                        for row in 0..MAX_CARDS_PER_COL {
                            inactive_col.spawn((
                                HudSlotInactiveBox(slot_idx, row),
                                BackgroundColor(Color::srgba(1.0, 160.0 / 255.0, 0.0, 0.20)),
                                Node {
                                    width: Val::Px(20.0),
                                    height: Val::Px(20.0),
                                    ..default()
                                },
                            ));
                        }
                    });

                    col.spawn((
                        HudSlotActiveContainer(slot_idx),
                        Node {
                            flex_direction: FlexDirection::Column,
                            row_gap: Val::Px(5.0),
                            display: Display::None,
                            ..default()
                        },
                    ))
                    .with_children(|active_col| {
                        for row in 0..MAX_CARDS_PER_COL {
                            active_col
                                .spawn((
                                    HudSlotCard(slot_idx, row),
                                    Node {
                                        width: Val::Px(170.0),
                                        height: Val::Px(45.0),
                                        position_type: PositionType::Relative,
                                        ..default()
                                    },
                                ))
                                .with_children(|card| {
                                    card.spawn((
                                        HudSlotCardSprite(slot_idx, row),
                                        MaterialNode(additive_mats.add(HudAdditiveMaterial::new(
                                            fallback_card.clone(),
                                            CS_HUD_AMBER,
                                        ))),
                                        Node {
                                            position_type: PositionType::Absolute,
                                            left: Val::Px(0.0),
                                            top: Val::Px(0.0),
                                            width: Val::Px(170.0),
                                            height: Val::Px(45.0),
                                            ..default()
                                        },
                                    ));
                                    card.spawn((
                                        HudSlotCardSelection(slot_idx, row),
                                        MaterialNode(additive_mats.add(HudAdditiveMaterial::new(
                                            sel_img.clone(),
                                            Color::srgba(1.0, 0.78, 0.1, 0.95),
                                        ))),
                                        Node {
                                            position_type: PositionType::Absolute,
                                            left: Val::Px(0.0),
                                            top: Val::Px(0.0),
                                            width: Val::Px(170.0),
                                            height: Val::Px(45.0),
                                            ..default()
                                        },
                                        Visibility::Hidden,
                                    ));
                                    card.spawn((
                                        HudSlotCardAmmoTrack(slot_idx, row),
                                        BackgroundColor(Color::srgba(
                                            1.0,
                                            160.0 / 255.0,
                                            0.0,
                                            0.50,
                                        )),
                                        Node {
                                            position_type: PositionType::Absolute,
                                            left: Val::Px(10.0),
                                            top: Val::Px(4.0),
                                            width: Val::Px(20.0),
                                            height: Val::Px(4.0),
                                            ..default()
                                        },
                                    ))
                                    .with_children(|track| {
                                        track.spawn((
                                            HudSlotCardAmmoFill(slot_idx, row),
                                            BackgroundColor(Color::srgba(0.0, 0.88, 0.0, 0.95)),
                                            Node {
                                                width: Val::Px(20.0),
                                                height: Val::Px(4.0),
                                                ..default()
                                            },
                                        ));
                                    });
                                });
                        }
                    });
                });
            }
        });
}

fn weapon_has_ammo(item: &HudWeaponSlotInfo) -> bool {
    if item.weapon_id == WeaponId::Knife || item.weapon_id == WeaponId::C4 {
        return true;
    }
    let def = get_weapon_def(item.weapon_id);
    if def.uses_clip {
        item.clip.max(0) + item.reserve.max(0) > 0
    } else {
        item.reserve.max(item.clip).max(0) > 0
    }
}

#[allow(clippy::type_complexity, clippy::too_many_lines)]
pub fn update_hud_weapon_menu_system(
    atlas_opt: Option<Res<HudAtlas>>,
    mut additive_mats_opt: Option<ResMut<Assets<HudAdditiveMaterial>>>,
    vm: Res<HudViewModel>,
    mut root_query: Query<&mut Visibility, With<HudWeaponMenuRoot>>,
    icon_query: Query<
        (&HudWeaponBucketIcon, &MaterialNode<HudAdditiveMaterial>),
        Without<HudSlotCardSprite>,
    >,
    mut slot_nodes: ParamSet<(
        Query<(&HudSlotInactiveContainer, &mut Node)>,
        Query<(&HudSlotActiveContainer, &mut Node)>,
        Query<(&HudSlotInactiveBox, &mut Node, &mut BackgroundColor)>,
        Query<(&HudSlotCard, &mut Node)>,
        Query<
            (&HudSlotCardSprite, &MaterialNode<HudAdditiveMaterial>),
            Without<HudWeaponBucketIcon>,
        >,
        Query<(&HudSlotCardSelection, &mut Visibility), Without<HudWeaponMenuRoot>>,
        Query<(&HudSlotCardAmmoTrack, &mut Visibility), Without<HudWeaponMenuRoot>>,
        Query<(&HudSlotCardAmmoFill, &mut Node, &mut BackgroundColor)>,
    )>,
) {
    let show = vm.pending_weapon_open;
    for mut vis in &mut root_query {
        let target = if show {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *vis != target {
            *vis = target;
        }
    }
    if !show {
        return;
    }
    let (Some(atlas), Some(mats)) = (atlas_opt, additive_mats_opt.as_deref_mut()) else {
        return;
    };

    let sel_slot = vm.pending_weapon_slot;
    let sel_row = vm.pending_weapon_bucket_idx;

    let bucket_for_slot = |slot_num: u8| -> Vec<&HudWeaponSlotInfo> {
        vm.inventory_slots
            .iter()
            .filter(|it| it.slot == slot_num)
            .collect()
    };

    for (bucket_icon, mat_node) in &icon_query {
        let has_any = !bucket_for_slot(bucket_icon.0).is_empty();
        let color = if sel_slot == bucket_icon.0 {
            Color::srgba(1.0, 0.78, 0.0, 0.95)
        } else if has_any {
            CS_HUD_AMBER
        } else {
            Color::srgba(1.0, 0.65, 0.0, 0.25)
        };
        set_additive_mat(mats, &mat_node.0, None, Some(color), None);
    }

    for (c, mut node) in &mut slot_nodes.p0() {
        node.display = if c.0 == sel_slot {
            Display::None
        } else {
            Display::Flex
        };
    }
    for (c, mut node) in &mut slot_nodes.p1() {
        node.display = if c.0 == sel_slot {
            Display::Flex
        } else {
            Display::None
        };
    }
    for (b, mut node, mut bg) in &mut slot_nodes.p2() {
        let items = bucket_for_slot(b.0);
        let len = items.len().min(MAX_CARDS_PER_COL);
        node.display = if b.1 < len {
            if let Some(item) = items.get(b.1) {
                bg.0 = if weapon_has_ammo(item) {
                    Color::srgba(1.0, 160.0 / 255.0, 0.0, 0.20)
                } else {
                    Color::srgba(1.0, 16.0 / 255.0, 16.0 / 255.0, 0.35)
                };
            }
            Display::Flex
        } else {
            Display::None
        };
    }
    for (c, mut node) in &mut slot_nodes.p3() {
        let len = bucket_for_slot(c.0).len().min(MAX_CARDS_PER_COL);
        node.display = if c.0 == sel_slot && c.1 < len {
            Display::Flex
        } else {
            Display::None
        };
    }

    for (s, mat_node) in &slot_nodes.p4() {
        if s.0 != sel_slot {
            continue;
        }
        let items = bucket_for_slot(s.0);
        if let Some(item) = items.get(s.1)
            && let Some(card) = atlas.weapon_cards.get(&item.weapon_id)
        {
            let is_selected = s.1 == sel_row;
            let has_ammo = weapon_has_ammo(item);
            let tex = if is_selected {
                &card.selected
            } else {
                &card.normal
            };
            let color = if !has_ammo {
                CS_HUD_RED
            } else if is_selected {
                Color::srgba(1.0, 0.78, 0.05, 0.96)
            } else {
                CS_HUD_AMBER
            };
            set_additive_mat(mats, &mat_node.0, Some(tex), Some(color), None);
        }
    }

    for (sel, mut vis) in &mut slot_nodes.p5() {
        *vis = if sel.0 == sel_slot && sel.1 == sel_row {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }

    for (trk, mut vis) in &mut slot_nodes.p6() {
        let items = bucket_for_slot(trk.0);
        let visible = trk.0 == sel_slot
            && items
                .get(trk.1)
                .is_some_and(|it| it.weapon_id != WeaponId::Knife);
        *vis = if visible {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }

    for (fill, mut node, mut bg) in &mut slot_nodes.p7() {
        if fill.0 != sel_slot {
            continue;
        }
        let items = bucket_for_slot(fill.0);
        if let Some(item) = items.get(fill.1)
            && item.weapon_id != WeaponId::Knife
        {
            let def = get_weapon_def(item.weapon_id);
            let (total, max_total) = if def.uses_clip {
                (
                    (item.clip.max(0) + item.reserve.max(0)) as f32,
                    (def.clip_size + def.max_reserve).max(1) as f32,
                )
            } else {
                let count = item.reserve.max(item.clip).max(0) as f32;
                (count, def.max_reserve.max(1) as f32)
            };
            let ratio = (total / max_total).clamp(0.0, 1.0);
            node.width = Val::Px(if total > 0.0 {
                (ratio * 20.0).max(3.0)
            } else {
                0.0
            });
            bg.0 = if total > 0.0 {
                Color::srgba(0.0, 0.88, 0.0, 0.95)
            } else {
                CS_HUD_RED
            };
        }
    }
}
