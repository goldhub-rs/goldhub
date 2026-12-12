//! CS 1.6 Pickup History, Death Notice Killfeed, BarTime, Flashbang, and Nightvision overlays.

use bevy::prelude::*;
use goldsrc_game_cstrike::{AmmoCaliber, WeaponId};

use crate::text_channels;
use crate::view_model::{HudConnectionState, HudViewModel};
use crate::{
    CS_HUD_AMBER, CS_HUD_BARTIME_ORANGE, CS_HUD_RED, HudAdditiveMaterial, HudAtlas,
    set_additive_mat,
};

/// Event fired to append a killfeed entry (`CHudDeathNotice` parity).
#[derive(Event, Debug, Clone)]
pub struct DeathNoticeEvent {
    pub killer: String,
    pub killer_team: goldsrc_game_cstrike::CsTeam,
    pub victim: String,
    pub victim_team: goldsrc_game_cstrike::CsTeam,
    pub weapon: String,
    pub headshot: bool,
}

#[derive(Debug, Clone)]
pub struct DeathNoticeEntry {
    pub text: String,
    pub color: Color,
    pub lifetime: f32,
}

#[derive(Resource, Default)]
pub struct HudDeathNoticePool {
    pub entries: Vec<DeathNoticeEntry>,
}

#[derive(Component)]
pub struct HudDeathNoticeRow(pub usize);

#[derive(Component)]
pub struct HudNvgOverlay;

#[derive(Event, Debug, Clone)]
pub struct ItemPickupEvent {
    pub weapon_id: Option<WeaponId>,
    pub ammo_caliber: Option<AmmoCaliber>,
    pub is_defuser: bool,
    pub is_kevlar: bool,
}

#[derive(Debug, Clone)]
pub struct PickupHistoryEntry {
    pub weapon_id: Option<WeaponId>,
    pub image: Handle<Image>,
    pub size: Vec2,
    pub lifetime: f32,
}

#[derive(Resource, Default)]
pub struct HudHistoryResource {
    pub entries: Vec<PickupHistoryEntry>,
}

#[derive(Component)]
pub struct HudPickupHistoryRoot;

#[derive(Component)]
pub struct HudPickupSlot(pub usize);

#[derive(Component)]
pub struct HudBarTimeRoot;

#[derive(Component)]
pub struct HudBarTimeFill;

#[derive(Component)]
pub struct HudCenterMessage;

#[derive(Component)]
pub struct HudCenterMessageOutline;

#[derive(Component)]
pub struct HudFlashOverlay;

#[allow(clippy::too_many_lines)]
pub fn spawn_pickup_and_overlays_hud(
    commands: &mut Commands,
    engine_font: Handle<Font>,
    additive_mats: &mut Assets<HudAdditiveMaterial>,
) {
    // 9. Centered `BarTime` Progress Bar (C4 arm/defuse indicator at 2/3 height, `#FF8C00` 1px frame + 1px inset)
    commands
        .spawn((
            HudBarTimeRoot,
            Node {
                position_type: PositionType::Absolute,
                top: Val::Percent(66.0),
                width: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            GlobalZIndex(30),
            Visibility::Hidden,
        ))
        .with_children(|wrapper| {
            wrapper
                .spawn((
                    BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 153.0 / 255.0)),
                    BorderColor(CS_HUD_BARTIME_ORANGE),
                    Node {
                        width: Val::Percent(50.0),
                        height: Val::Px(10.0),
                        border: UiRect::all(Val::Px(1.0)),
                        padding: UiRect::all(Val::Px(1.0)),
                        ..default()
                    },
                ))
                .with_children(|track| {
                    track.spawn((
                        HudBarTimeFill,
                        BackgroundColor(CS_HUD_BARTIME_ORANGE),
                        Node {
                            width: Val::Percent(0.0),
                            height: Val::Percent(100.0),
                            ..default()
                        },
                    ));
                });
        });

    // 10. Centered transient `HUD_PRINTCENTER` native message (top 33%, GoldSrc orange `con_color` + 1px dropshadow, crisp `EngineFont`)
    commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            top: Val::Percent(33.0),
            width: Val::Percent(100.0),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        })
        .with_children(|wrapper| {
            // Single 1px (+1, +1) black dropshadow matching `TrackerScheme.res` `"dropshadow" "1"`
            wrapper
                .spawn(Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(1.0),
                    top: Val::Px(1.0),
                    width: Val::Percent(100.0),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..default()
                })
                .with_children(|layer| {
                    layer.spawn((
                        HudCenterMessageOutline,
                        Text::new(""),
                        TextFont {
                            font: engine_font.clone(),
                            font_size: 11.5,
                            font_smoothing: bevy::text::FontSmoothing::None,
                        },
                        TextLayout::new_with_justify(JustifyText::Center),
                        TextColor(Color::BLACK),
                        ZIndex(-1),
                        Visibility::Hidden,
                    ));
                });

            wrapper.spawn((
                HudCenterMessage,
                Text::new(""),
                TextFont {
                    font: engine_font.clone(),
                    font_size: 11.5,
                    font_smoothing: bevy::text::FontSmoothing::None,
                },
                TextLayout::new_with_justify(JustifyText::Center),
                TextColor(Color::srgb(1.0, 0.706, 0.118)),
                ZIndex(1),
                Visibility::Hidden,
            ));
        });

    // 11. Fullscreen white flashbang ScreenFade overlay (`V_FadeAlpha` parity)
    commands.spawn((
        HudFlashOverlay,
        BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.0)),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(0.0),
            top: Val::Px(0.0),
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            ..default()
        },
        GlobalZIndex(100),
        Visibility::Hidden,
    ));

    // 12. Pickup history stack (`CHudHistoryResource` parity: right: 8px, native sprite card sizing)
    commands
        .spawn((
            HudPickupHistoryRoot,
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(8.0),
                bottom: Val::Px(135.0),
                flex_direction: FlexDirection::ColumnReverse,
                align_items: AlignItems::FlexEnd,
                row_gap: Val::Px(5.0),
                ..default()
            },
            GlobalZIndex(40),
        ))
        .with_children(|history_col| {
            for slot_idx in 0..4 {
                history_col.spawn((
                    HudPickupSlot(slot_idx),
                    MaterialNode(
                        additive_mats
                            .add(HudAdditiveMaterial::new(Handle::default(), CS_HUD_AMBER)),
                    ),
                    Node {
                        width: Val::Px(24.0),
                        height: Val::Px(24.0),
                        ..default()
                    },
                    Visibility::Hidden,
                ));
            }
        });

    // 13. Fullscreen Nightvision (`KeyN`) green overlay
    commands.spawn((
        HudNvgOverlay,
        BackgroundColor(Color::srgba(
            50.0 / 255.0,
            225.0 / 255.0,
            50.0 / 255.0,
            0.28,
        )),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(0.0),
            top: Val::Px(0.0),
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            ..default()
        },
        GlobalZIndex(1),
        Visibility::Hidden,
    ));

    // 14. Top-Right `CHudDeathNotice` Killfeed (left of flashlight)
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(16.0),
                right: Val::Px(64.0),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::FlexEnd,
                row_gap: Val::Px(2.0),
                ..default()
            },
            GlobalZIndex(26),
        ))
        .with_children(|col| {
            for idx in 0..4 {
                col.spawn((
                    HudDeathNoticeRow(idx),
                    Text::new(""),
                    TextFont {
                        font: engine_font.clone(),
                        font_size: 11.5,
                        font_smoothing: bevy::text::FontSmoothing::None,
                    },
                    TextColor(CS_HUD_AMBER),
                    Visibility::Hidden,
                ));
            }
        });
}

#[allow(clippy::too_many_arguments)]
pub fn update_hud_bartime_and_flash_system(
    time: Res<Time>,
    loc_opt: Option<Res<text_channels::CsLocalizationResource>>,
    mut feed: ResMut<text_channels::HudFeedState>,
    windows: Query<&Window>,
    vm: Res<HudViewModel>,
    mut bartime_root: Query<
        &mut Visibility,
        (
            With<HudBarTimeRoot>,
            Without<HudFlashOverlay>,
            Without<HudCenterMessage>,
            Without<HudCenterMessageOutline>,
        ),
    >,
    mut bartime_fill: Query<&mut Node, With<HudBarTimeFill>>,
    mut msg_query: Query<
        (&mut Text, &mut TextFont, &mut Visibility),
        (
            With<HudCenterMessage>,
            Without<HudBarTimeRoot>,
            Without<HudFlashOverlay>,
            Without<HudCenterMessageOutline>,
        ),
    >,
    mut outline_query: Query<
        (&mut Text, &mut TextFont, &mut Visibility),
        (
            With<HudCenterMessageOutline>,
            Without<HudBarTimeRoot>,
            Without<HudFlashOverlay>,
            Without<HudCenterMessage>,
        ),
    >,
    mut flash_query: Query<
        (&mut BackgroundColor, &mut Visibility),
        (
            With<HudFlashOverlay>,
            Without<HudBarTimeRoot>,
            Without<HudCenterMessage>,
            Without<HudCenterMessageOutline>,
        ),
    >,
) {
    let arm_progress = vm
        .c4_arming
        .then(|| (vm.c4_arm_timer / 3.0).clamp(0.0, 1.0));
    let defuse_progress = vm
        .planted_c4
        .filter(|c4| c4.is_defusing)
        .map(|c4| c4.defuse_progress.clamp(0.0, 1.0));
    let bar_progress = arm_progress.or(defuse_progress);

    for mut vis in &mut bartime_root {
        *vis = if bar_progress.is_some() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
    if let Some(prog) = bar_progress {
        for mut fill_node in &mut bartime_fill {
            fill_node.width = Val::Percent(prog * 100.0);
        }
    }

    let dt = time.delta_secs();
    if let Some((_, ref mut timer)) = feed.center_message {
        *timer -= dt;
        if *timer <= 0.0 {
            feed.center_message = None;
        }
    }
    let win_h = windows.get_single().map_or(768.0, Window::height);
    let engine_size = text_channels::HudFontResources::engine_em_size_for_height(win_h);
    let localized_msg = feed
        .center_message
        .as_ref()
        .map(|(raw, _)| loc_opt.as_deref().map_or(raw.as_str(), |l| l.tr(raw)));

    for (mut txt, mut font, mut vis) in &mut msg_query {
        if let Some(localized) = localized_msg {
            if **txt != localized {
                (**txt) = localized.to_string();
            }
            if (font.font_size - engine_size).abs() > f32::EPSILON {
                font.font_size = engine_size;
            }
            *vis = Visibility::Inherited;
        } else {
            *vis = Visibility::Hidden;
        }
    }
    for (mut txt, mut font, mut vis) in &mut outline_query {
        if let Some(localized) = localized_msg {
            if **txt != localized {
                (**txt) = localized.to_string();
            }
            if (font.font_size - engine_size).abs() > f32::EPSILON {
                font.font_size = engine_size;
            }
            *vis = Visibility::Inherited;
        } else {
            *vis = Visibility::Hidden;
        }
    }

    let alpha = vm.flash_alpha.clamp(0.0, 1.0);
    for (mut bg, mut vis) in &mut flash_query {
        if alpha > 0.002 {
            bg.0 = Color::srgba(1.0, 1.0, 1.0, alpha);
            *vis = Visibility::Inherited;
        } else {
            *vis = Visibility::Hidden;
        }
    }
}

/// Updates right-side weapon / ammo / equipment pickup history stack (`CHudHistoryResource` parity).
#[allow(clippy::option_if_let_else)]
pub fn update_hud_pickup_history_system(
    time: Res<Time>,
    atlas_opt: Option<Res<HudAtlas>>,
    mut additive_mats_opt: Option<ResMut<Assets<HudAdditiveMaterial>>>,
    mut pickup_events: EventReader<ItemPickupEvent>,
    mut history: ResMut<HudHistoryResource>,
    vm: Res<HudViewModel>,
    mut slot_query: Query<(
        &HudPickupSlot,
        &MaterialNode<HudAdditiveMaterial>,
        &mut Node,
        &mut Visibility,
    )>,
) {
    let dt = time.delta_secs();
    if dt > 0.0 {
        for entry in &mut history.entries {
            entry.lifetime += dt;
        }
        history.entries.retain(|e| e.lifetime < 5.0);
    }

    let has_c4 = vm.has_c4;

    if let Some(ref atlas) = atlas_opt {
        for ev in pickup_events.read() {
            let entry_opt = if let Some(wid) = ev.weapon_id {
                atlas
                    .weapon_cards
                    .get(&wid)
                    .map(|c| (c.normal.clone(), Vec2::new(c.width as f32, c.height as f32)))
                    .or_else(|| {
                        (wid == WeaponId::C4)
                            .then(|| (atlas.c4_icon.clone(), Vec2::new(32.0, 32.0)))
                    })
            } else if let Some(cal) = ev.ammo_caliber {
                atlas.ammo_icons.get(&cal).map(|img| {
                    let size = cal.hud7_rect().map_or(Vec2::splat(24.0), |(_, _, w, h)| {
                        Vec2::new(w as f32, h as f32)
                    });
                    (img.clone(), size)
                })
            } else if ev.is_defuser {
                Some((atlas.defuser_icon.clone(), Vec2::new(32.0, 32.0)))
            } else if ev.is_kevlar {
                Some((atlas.suit_full.clone(), Vec2::new(24.0, 24.0)))
            } else {
                None
            };

            if let Some((img, size)) = entry_opt {
                // Dropping C4 turns existing C4 history entry red instead of adding a duplicate,
                // while picking up C4 always appends a new entry and restores existing ones to amber.
                if ev.weapon_id == Some(WeaponId::C4)
                    && !has_c4
                    && let Some(existing) = history
                        .entries
                        .iter_mut()
                        .find(|e| e.weapon_id == Some(WeaponId::C4))
                {
                    existing.lifetime = 0.0;
                    continue;
                }
                history.entries.insert(
                    0,
                    PickupHistoryEntry {
                        weapon_id: ev.weapon_id,
                        image: img,
                        size,
                        lifetime: 0.0,
                    },
                );
                if history.entries.len() > 12 {
                    history.entries.truncate(12);
                }
            }
        }
    }

    let Some(mats) = additive_mats_opt.as_deref_mut() else {
        return;
    };
    for (slot, mat_node, mut node, mut vis) in &mut slot_query {
        if let Some(entry) = history.entries.get(slot.0) {
            let fade = ((5.0 - entry.lifetime) * 80.0 / 255.0).clamp(0.0, 1.0);
            let base_col = if entry.weapon_id == Some(WeaponId::C4) && !has_c4 {
                CS_HUD_RED
            } else {
                CS_HUD_AMBER
            };
            node.width = Val::Px(entry.size.x);
            node.height = Val::Px(entry.size.y);
            set_additive_mat(
                mats,
                &mat_node.0,
                Some(&entry.image),
                Some(base_col.with_alpha(0.85 * fade)),
                None,
            );
            *vis = Visibility::Inherited;
        } else {
            *vis = Visibility::Hidden;
        }
    }
}

#[allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    clippy::type_complexity
)]
pub fn update_hud_death_notice_system(
    time: Res<Time>,
    mut events: EventReader<DeathNoticeEvent>,
    mut pool: ResMut<HudDeathNoticePool>,
    mut rows: Query<(
        &HudDeathNoticeRow,
        &mut Text,
        &mut TextColor,
        &mut Visibility,
    )>,
) {
    let dt = time.delta_secs();
    if dt > 0.0 {
        for e in &mut pool.entries {
            e.lifetime += dt;
        }
        pool.entries.retain(|e| e.lifetime < 6.0);
    }

    for ev in events.read() {
        let hs = if ev.headshot { " [HS]" } else { "" };
        let text = if ev.killer.is_empty() {
            format!("{} died ({})", ev.victim, ev.weapon)
        } else {
            format!("{} [{}]{} {}", ev.killer, ev.weapon, hs, ev.victim)
        };
        let color = match ev.killer_team {
            goldsrc_game_cstrike::CsTeam::Terrorist => Color::srgb(1.0, 0.28, 0.25),
            goldsrc_game_cstrike::CsTeam::CounterTerrorist => Color::srgb(0.45, 0.68, 1.0),
            _ => CS_HUD_AMBER,
        };
        pool.entries.insert(
            0,
            DeathNoticeEntry {
                text,
                color,
                lifetime: 0.0,
            },
        );
        if pool.entries.len() > 4 {
            pool.entries.truncate(4);
        }
    }

    for (row, mut txt, mut col, mut vis) in &mut rows {
        if let Some(entry) = pool.entries.get(row.0) {
            if **txt != entry.text {
                (**txt).clone_from(&entry.text);
            }
            col.0 = entry.color;
            *vis = Visibility::Inherited;
        } else {
            *vis = Visibility::Hidden;
        }
    }
}

pub fn update_hud_nightvision_system(
    conn_state: Res<HudConnectionState>,
    vm: Res<HudViewModel>,
    mut overlay_q: Query<&mut Visibility, With<HudNvgOverlay>>,
) {
    let show = *conn_state == HudConnectionState::Connected
        && vm.has_nvg
        && vm.health > 0.0
        && vm.nightvision_on;
    for mut vis in &mut overlay_q {
        let target = if show {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *vis != target {
            *vis = target;
        }
    }
}
