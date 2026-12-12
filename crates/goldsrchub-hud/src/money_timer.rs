//! CS 1.6 Flashlight, Money, Round/C4 Timer, and Scenario StatusIcon HUD systems.

use bevy::prelude::*;
use goldsrc_game_cstrike::CsTeam;

use crate::text_channels;
use crate::view_model::HudViewModel;
use crate::{
    CS_HUD_AMBER, CS_HUD_C4_GREEN, CS_HUD_GREEN, CS_HUD_RED, HudAdditiveMaterial, HudAtlas,
    StatusIconKind, digit_at_and_visible, set_additive_mat,
};

const FLASHLIGHT_SPRITE_WIDTH: f32 = 32.0;
const FLASHLIGHT_CASING_WIDTH: f32 = 30.0;

#[derive(Resource, Default, Debug)]
pub struct HudBlinkAcct {
    pub timer: f32,
}

#[derive(Component)]
pub struct HudFlashlightRoot;

#[derive(Component)]
pub struct HudFlashlightCasing;

#[derive(Component)]
pub struct HudFlashlightFull;

#[derive(Component)]
pub struct HudFlashlightBeam;

#[derive(Component)]
pub struct HudMoneyRoot;

#[derive(Component)]
pub struct HudMoneyDollar;

#[derive(Component)]
pub struct HudMoneyDigit(pub usize);

#[derive(Component)]
pub struct HudMoneyDeltaRoot;

#[derive(Component)]
pub struct HudMoneyDeltaSign;

#[derive(Component)]
pub struct HudMoneyDeltaDigit(pub usize);

#[derive(Component)]
pub struct HudStatusIcon(pub StatusIconKind);

#[derive(Component)]

pub struct HudTimerDigit(pub usize);

#[derive(Component)]
pub struct HudTimerColonDot;

#[derive(Component)]
pub struct HudTimerStopwatch;

#[allow(clippy::too_many_lines)]
pub fn spawn_timer_and_money_hud(
    commands: &mut Commands,
    atlas: &HudAtlas,
    additive_mats: &mut Assets<HudAdditiveMaterial>,
) {
    // 3. Bottom-Center: Round / C4 Countdown Timer (stopwatch + MM:SS inside 114px box)
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                bottom: Val::Px(12.0),
                width: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            GlobalZIndex(25),
        ))
        .with_children(|center| {
            center
                .spawn(Node {
                    width: Val::Px(114.0),
                    flex_direction: FlexDirection::Row,
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..default()
                })
                .with_children(|parent| {
                    parent.spawn((
                        HudTimerStopwatch,
                        MaterialNode(additive_mats.add(HudAdditiveMaterial::new(
                            atlas.stopwatch.clone(),
                            CS_HUD_AMBER,
                        ))),
                        Node {
                            width: Val::Px(24.0),
                            height: Val::Px(24.0),
                            margin: UiRect::right(Val::Px(3.0)),
                            ..default()
                        },
                    ));
                    parent.spawn((
                        HudTimerDigit(0),
                        MaterialNode(additive_mats.add(HudAdditiveMaterial::new(
                            atlas.digits[0].clone(),
                            CS_HUD_AMBER,
                        ))),
                        Node {
                            width: Val::Px(20.0),
                            height: Val::Px(25.0),
                            ..default()
                        },
                        Visibility::Hidden,
                    ));
                    parent.spawn((
                        HudTimerDigit(1),
                        MaterialNode(additive_mats.add(HudAdditiveMaterial::new(
                            atlas.digits[2].clone(),
                            CS_HUD_AMBER,
                        ))),
                        Node {
                            width: Val::Px(20.0),
                            height: Val::Px(25.0),
                            ..default()
                        },
                    ));
                    parent
                        .spawn(Node {
                            flex_direction: FlexDirection::Column,
                            justify_content: JustifyContent::SpaceBetween,
                            height: Val::Px(15.0),
                            padding: UiRect::horizontal(Val::Px(2.0)),
                            ..default()
                        })
                        .with_children(|colon| {
                            colon.spawn((
                                HudTimerColonDot,
                                BackgroundColor(CS_HUD_AMBER),
                                Node {
                                    width: Val::Px(2.0),
                                    height: Val::Px(2.0),
                                    ..default()
                                },
                            ));
                            colon.spawn((
                                HudTimerColonDot,
                                BackgroundColor(CS_HUD_AMBER),
                                Node {
                                    width: Val::Px(2.0),
                                    height: Val::Px(2.0),
                                    ..default()
                                },
                            ));
                        });
                    parent.spawn((
                        HudTimerDigit(2),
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
                    parent.spawn((
                        HudTimerDigit(3),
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
                });
        });

    // 5. Top-Right: Flashlight Indicator (`right: 0`, fixed 48x32 box so beam never shifts casing)
    let flash_off_col = Color::srgba(1.0, 160.0 / 255.0, 0.0, 100.0 / 255.0);
    let flash_on_col = Color::srgba(1.0, 160.0 / 255.0, 0.0, 225.0 / 255.0);
    commands
        .spawn((
            HudFlashlightRoot,
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(16.0),
                right: Val::Px(0.0),
                width: Val::Px(48.0),
                height: Val::Px(32.0),
                ..default()
            },
            GlobalZIndex(25),
        ))
        .with_children(|parent| {
            parent
                .spawn(Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(0.0),
                    top: Val::Px(0.0),
                    width: Val::Px(32.0),
                    height: Val::Px(32.0),
                    ..default()
                })
                .with_children(|casing_box| {
                    casing_box.spawn((
                        HudFlashlightCasing,
                        MaterialNode(additive_mats.add(HudAdditiveMaterial::new(
                            atlas.flash_empty.clone(),
                            flash_off_col,
                        ))),
                        Node {
                            position_type: PositionType::Absolute,
                            left: Val::Px(0.0),
                            top: Val::Px(0.0),
                            width: Val::Px(32.0),
                            height: Val::Px(32.0),
                            ..default()
                        },
                    ));
                    casing_box.spawn((
                        HudFlashlightFull,
                        MaterialNode(additive_mats.add(HudAdditiveMaterial::new(
                            atlas.flash_full.clone(),
                            flash_off_col,
                        ))),
                        Node {
                            position_type: PositionType::Absolute,
                            left: Val::Px(0.0),
                            top: Val::Px(0.0),
                            width: Val::Px(32.0),
                            height: Val::Px(32.0),
                            ..default()
                        },
                    ));
                });
            // CS 1.6 `flashlight.cpp`: `x += m_iWidth` (`32px`)
            parent.spawn((
                HudFlashlightBeam,
                MaterialNode(additive_mats.add(HudAdditiveMaterial::new(
                    atlas.flash_beam.clone(),
                    flash_on_col,
                ))),
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(FLASHLIGHT_CASING_WIDTH),
                    top: Val::Px(0.0),
                    display: Display::None,
                    width: Val::Px(16.0),
                    height: Val::Px(32.0),
                    ..default()
                },
                Visibility::Hidden,
            ));
        });

    // 6. Bottom-Right (`right: 8px`): Money Counter ($ + digits) + ± Delta Row
    commands
        .spawn((
            HudMoneyRoot,
            Node {
                position_type: PositionType::Absolute,
                bottom: Val::Px(50.0),
                right: Val::Px(8.0),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                ..default()
            },
            GlobalZIndex(25),
        ))
        .with_children(|parent| {
            parent.spawn((
                HudMoneyDollar,
                MaterialNode(
                    additive_mats.add(HudAdditiveMaterial::new(atlas.dollar.clone(), CS_HUD_AMBER)),
                ),
                Node {
                    width: Val::Px(18.0),
                    height: Val::Px(25.0),
                    margin: UiRect::right(Val::Px(4.0)),
                    ..default()
                },
            ));
            for i in 0..5 {
                parent.spawn((
                    HudMoneyDigit(i),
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
            }
        });

    commands
        .spawn((
            HudMoneyDeltaRoot,
            Node {
                position_type: PositionType::Absolute,
                bottom: Val::Px(88.0),
                right: Val::Px(8.0),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                ..default()
            },
            Visibility::Hidden,
            GlobalZIndex(25),
        ))
        .with_children(|parent| {
            parent.spawn((
                HudMoneyDeltaSign,
                MaterialNode(
                    additive_mats.add(HudAdditiveMaterial::new(atlas.minus.clone(), CS_HUD_RED)),
                ),
                Node {
                    width: Val::Px(13.0),
                    height: Val::Px(23.0),
                    margin: UiRect::right(Val::Px(9.0)),
                    ..default()
                },
            ));
            for i in 0..5 {
                parent.spawn((
                    HudMoneyDeltaDigit(i),
                    MaterialNode(additive_mats.add(HudAdditiveMaterial::new(
                        atlas.digits[0].clone(),
                        CS_HUD_RED,
                    ))),
                    Node {
                        width: Val::Px(20.0),
                        height: Val::Px(25.0),
                        ..default()
                    },
                ));
            }
        });

    // 7. Left Mid-Screen (`left: 5px, bottom: 50%`, 37px upward step): CS 1.6 `CHudStatusIcons` stack
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(5.0),
                bottom: Val::Percent(50.0),
                flex_direction: FlexDirection::ColumnReverse,
                row_gap: Val::Px(5.0),
                ..default()
            },
            GlobalZIndex(25),
        ))
        .with_children(|stack| {
            for (kind, handle) in [
                (StatusIconKind::BuyZone, atlas.buyzone_icon.clone()),
                (StatusIconKind::C4, atlas.c4_icon.clone()),
                (StatusIconKind::Defuser, atlas.defuser_icon.clone()),
                (StatusIconKind::Rescue, atlas.rescue_icon.clone()),
                (StatusIconKind::Escape, atlas.escape_icon.clone()),
                (StatusIconKind::VipSafety, atlas.vipsafety_icon.clone()),
            ] {
                stack.spawn((
                    HudStatusIcon(kind),
                    MaterialNode(
                        additive_mats.add(HudAdditiveMaterial::new(handle, CS_HUD_C4_GREEN)),
                    ),
                    Node {
                        width: Val::Px(32.0),
                        height: Val::Px(32.0),
                        display: Display::None,
                        ..default()
                    },
                    Visibility::Hidden,
                ));
            }
        });
}

pub fn update_hud_flashlight_system(
    vm: Res<HudViewModel>,
    mut additive_mats_opt: Option<ResMut<Assets<HudAdditiveMaterial>>>,
    mut casing_query: Query<
        (
            &MaterialNode<HudAdditiveMaterial>,
            &mut Node,
            &mut Visibility,
        ),
        (
            With<HudFlashlightCasing>,
            Without<HudFlashlightFull>,
            Without<HudFlashlightBeam>,
        ),
    >,
    mut full_query: Query<
        (
            &MaterialNode<HudAdditiveMaterial>,
            &mut Node,
            &mut Visibility,
        ),
        (
            With<HudFlashlightFull>,
            Without<HudFlashlightCasing>,
            Without<HudFlashlightBeam>,
        ),
    >,
    mut beam_query: Query<
        (
            &MaterialNode<HudAdditiveMaterial>,
            &mut Node,
            &mut Visibility,
        ),
        (
            With<HudFlashlightBeam>,
            Without<HudFlashlightFull>,
            Without<HudFlashlightCasing>,
        ),
    >,
) {
    let Some(mats) = additive_mats_opt.as_deref_mut() else {
        return;
    };

    let bat = vm.flashlight_battery.clamp(0.0, 1.0);
    // Authentic CS 1.6 `flashlight.cpp`: RGB_YELLOWISH (255, 160, 0) / RGB_REDISH (255, 16, 16)
    let (r, g, b) = if bat < 0.20 {
        (1.0, 16.0 / 255.0, 16.0 / 255.0)
    } else {
        (1.0, 160.0 / 255.0, 0.0)
    };
    let bar_color = Color::srgb(r, g, b);
    let alpha = if vm.flashlight_on {
        225.0 / 255.0
    } else {
        100.0 / 255.0
    };

    for (mat_node, mut ui_node, mut vis) in &mut beam_query {
        if vm.flashlight_on {
            *vis = Visibility::Inherited;
            ui_node.display = Display::Flex;
            set_additive_mat(
                mats,
                &mat_node.0,
                None,
                Some(bar_color.with_alpha(alpha)),
                None,
            );
        } else {
            *vis = Visibility::Hidden;
            ui_node.display = Display::None;
        }
    }

    let offset = (FLASHLIGHT_CASING_WIDTH * (1.0 - bat)).round();
    let max_u = FLASHLIGHT_CASING_WIDTH / FLASHLIGHT_SPRITE_WIDTH;
    for (mat_node, mut ui_node, mut vis) in &mut casing_query {
        *vis = Visibility::Inherited;
        set_additive_mat(
            mats,
            &mat_node.0,
            None,
            Some(bar_color.with_alpha(alpha)),
            Some(Vec4::new(0.0, 0.0, max_u, 1.0)),
        );
        ui_node.width = Val::Px(FLASHLIGHT_CASING_WIDTH);
    }

    for (mat_node, mut ui_node, mut vis) in &mut full_query {
        if offset < FLASHLIGHT_CASING_WIDTH {
            *vis = Visibility::Inherited;
            set_additive_mat(
                mats,
                &mat_node.0,
                None,
                Some(bar_color.with_alpha(alpha)),
                Some(Vec4::new(offset / FLASHLIGHT_SPRITE_WIDTH, 0.0, max_u, 1.0)),
            );
            ui_node.left = Val::Px(offset);
            ui_node.width = Val::Px((FLASHLIGHT_CASING_WIDTH - offset).max(0.0));
        } else {
            *vis = Visibility::Hidden;
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn update_hud_timer_system(
    time: Res<Time>,
    atlas_opt: Option<Res<HudAtlas>>,
    mut additive_mats_opt: Option<ResMut<Assets<HudAdditiveMaterial>>>,
    rules_state: Res<text_channels::CsGameRulesState>,
    vm: Res<HudViewModel>,
    stopwatch_q: Query<
        &MaterialNode<HudAdditiveMaterial>,
        (With<HudTimerStopwatch>, Without<HudTimerDigit>),
    >,
    mut colon_q: Query<&mut BackgroundColor, With<HudTimerColonDot>>,
    mut digits_q: Query<
        (
            &HudTimerDigit,
            &MaterialNode<HudAdditiveMaterial>,
            &mut Visibility,
            &mut Node,
        ),
        Without<HudTimerStopwatch>,
    >,
) {
    let (Some(atlas), Some(mats)) = (atlas_opt, additive_mats_opt.as_deref_mut()) else {
        return;
    };

    let is_round_end = rules_state.rules.state == goldsrc_game_cstrike::RoundState::RoundEnd;
    let is_c4_planted = !is_round_end && vm.planted_c4.is_some();
    let secs = if is_round_end {
        // CS 1.6 CHudTimer holds at 0:00 after round ends rather than counting down round_restart_delay
        0.0
    } else {
        rules_state.rules.round_timer.max(0.0)
    };
    // CS 1.6 CHudTimer hides when C4 is planted and blinks red when round timer <= 20s
    let color = if is_c4_planted {
        Color::NONE
    } else if !is_round_end && secs <= 20.0 {
        // CS 1.6 CHudTimer steady blink (~0.45s half-period)
        if ((time.elapsed_secs() / 0.45) as u32).is_multiple_of(2) {
            CS_HUD_RED
        } else {
            CS_HUD_AMBER
        }
    } else {
        CS_HUD_AMBER
    };

    let total = secs.ceil() as usize;
    let mins = (total / 60).min(99);
    let m_tens = mins / 10;
    let m_units = mins % 10;
    let rem_s = total % 60;
    let s_tens = rem_s / 10;
    let s_units = rem_s % 10;

    for mat_node in &stopwatch_q {
        set_additive_mat(mats, &mat_node.0, None, Some(color), None);
    }
    for mut dot in &mut colon_q {
        dot.0 = color;
    }
    for (digit, mat_node, mut vis, mut node) in &mut digits_q {
        let (d, show) = match digit.0 {
            0 => (m_tens, !is_c4_planted && m_tens > 0),
            1 => (m_units, !is_c4_planted),
            2 => (s_tens, !is_c4_planted),
            _ => (s_units, !is_c4_planted),
        };
        if digit.0 == 0 {
            node.display = if show { Display::Flex } else { Display::None };
        }
        *vis = if show {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        set_additive_mat(mats, &mat_node.0, Some(&atlas.digits[d]), Some(color), None);
    }
}

#[derive(Default)]
pub struct HudMoneyAnimState {
    prev_money: Option<i32>,
    delta: i32,
    fade_timer: f32,
}

#[allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    clippy::type_complexity
)]
pub fn update_hud_money_system(
    time: Res<Time>,
    atlas_opt: Option<Res<HudAtlas>>,
    mut additive_mats_opt: Option<ResMut<Assets<HudAdditiveMaterial>>>,
    mut blink_acct: ResMut<HudBlinkAcct>,
    vm: Res<HudViewModel>,
    mut anim_state: Local<HudMoneyAnimState>,
    dollar_q: Query<
        &MaterialNode<HudAdditiveMaterial>,
        (
            With<HudMoneyDollar>,
            Without<HudMoneyDigit>,
            Without<HudMoneyDeltaSign>,
            Without<HudMoneyDeltaDigit>,
        ),
    >,
    mut money_digits: Query<
        (
            &HudMoneyDigit,
            &MaterialNode<HudAdditiveMaterial>,
            &mut Visibility,
        ),
        (Without<HudMoneyDeltaDigit>, Without<HudMoneyDeltaRoot>),
    >,
    mut delta_root: Query<
        &mut Visibility,
        (
            With<HudMoneyDeltaRoot>,
            Without<HudMoneyDigit>,
            Without<HudMoneyDeltaSign>,
            Without<HudMoneyDeltaDigit>,
        ),
    >,
    delta_sign: Query<
        (&MaterialNode<HudAdditiveMaterial>, &mut Node),
        (
            With<HudMoneyDeltaSign>,
            Without<HudMoneyDigit>,
            Without<HudMoneyDollar>,
            Without<HudMoneyDeltaDigit>,
        ),
    >,
    mut delta_digits: Query<
        (
            &HudMoneyDeltaDigit,
            &MaterialNode<HudAdditiveMaterial>,
            &mut Visibility,
        ),
        (
            Without<HudMoneyDigit>,
            Without<HudMoneyDeltaRoot>,
            Without<HudMoneyDollar>,
            Without<HudMoneyDeltaSign>,
        ),
    >,
) {
    let (Some(atlas), Some(mats)) = (atlas_opt, additive_mats_opt.as_deref_mut()) else {
        return;
    };
    let clamped = vm.money.clamp(0, 16000);
    if let Some(prev) = anim_state.prev_money {
        if clamped != prev {
            anim_state.delta = clamped - prev;
            anim_state.fade_timer = 5.0;
            anim_state.prev_money = Some(clamped);
        }
    } else {
        anim_state.prev_money = Some(clamped);
    }

    let dt = time.delta_secs();
    if dt > 0.0 && anim_state.fade_timer > 0.0 {
        anim_state.fade_timer -= dt;
        if anim_state.fade_timer <= 0.0 {
            anim_state.fade_timer = 0.0;
            anim_state.delta = 0;
        }
    }
    if dt > 0.0 && blink_acct.timer > 0.0 {
        blink_acct.timer = (blink_acct.timer - dt).max(0.0);
    }

    // CS 1.6 CHudMoney::Draw color & alpha fade over 5.0s + BlinkAcct
    let (mut bal_color, delta_color_opt) = if anim_state.delta != 0 && anim_state.fade_timer > 0.0 {
        let interp = ((5.0 - anim_state.fade_timer) / 5.0).clamp(0.0, 1.0);
        let bal_alpha = 0.90 - interp * (0.90 - 0.62);
        let delta_alpha = (1.0 - interp) * 0.90;

        let default_g = 160.0 / 255.0;
        if anim_state.delta > 0 {
            let bal = Color::srgba(interp, default_g, 0.0, bal_alpha);
            let del = CS_HUD_GREEN.with_alpha(delta_alpha);
            (bal, Some((del, true)))
        } else {
            let g_col = (16.0 / 255.0) + interp * (default_g - 16.0 / 255.0);
            let b_col = (16.0 / 255.0) * (1.0 - interp);
            let bal = Color::srgba(1.0, g_col, b_col, bal_alpha);
            let del = CS_HUD_RED.with_alpha(delta_alpha);
            (bal, Some((del, false)))
        }
    } else {
        (CS_HUD_AMBER, None)
    };
    if blink_acct.timer > 0.0 && ((blink_acct.timer * 10.0) as u32).is_multiple_of(2) {
        bal_color = CS_HUD_RED;
    }

    for mat_node in &dollar_q {
        set_additive_mat(mats, &mat_node.0, None, Some(bal_color), None);
    }

    let money = clamped as usize;
    for (digit, mat_node, mut vis) in &mut money_digits {
        let (d, show) = digit_at_and_visible(money, digit.0, 5, true);
        set_additive_mat(
            mats,
            &mat_node.0,
            Some(&atlas.digits[d]),
            Some(bal_color),
            None,
        );
        *vis = if show {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }

    if let Some((d_color, is_gain)) = delta_color_opt {
        for mut vis in &mut delta_root {
            *vis = Visibility::Inherited;
        }
        let mut delta_sign_mut = delta_sign;
        for (mat_node, mut sign_node) in &mut delta_sign_mut {
            if is_gain {
                set_additive_mat(mats, &mat_node.0, Some(&atlas.plus), Some(d_color), None);
                sign_node.width = Val::Px(17.0);
                sign_node.margin = UiRect::right(Val::Px(5.0));
            } else {
                set_additive_mat(mats, &mat_node.0, Some(&atlas.minus), Some(d_color), None);
                sign_node.width = Val::Px(13.0);
                sign_node.margin = UiRect::right(Val::Px(9.0));
            }
        }
        let abs_delta = anim_state.delta.unsigned_abs() as usize;
        for (digit, mat_node, mut vis) in &mut delta_digits {
            let (d, show) = digit_at_and_visible(abs_delta, digit.0, 5, true);
            set_additive_mat(
                mats,
                &mat_node.0,
                Some(&atlas.digits[d]),
                Some(d_color),
                None,
            );
            *vis = if show {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
        }
    } else {
        for mut vis in &mut delta_root {
            *vis = Visibility::Hidden;
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn update_hud_scenario_system(
    time: Res<Time>,
    mut additive_mats_opt: Option<ResMut<Assets<HudAdditiveMaterial>>>,
    rules_state: Res<text_channels::CsGameRulesState>,
    vm: Res<HudViewModel>,
    mut status_query: Query<(
        &HudStatusIcon,
        &MaterialNode<HudAdditiveMaterial>,
        &mut Node,
        &mut Visibility,
    )>,
) {
    let Some(mats) = additive_mats_opt.as_deref_mut() else {
        return;
    };
    let has_c4 = vm.has_c4;
    let is_planted = vm.planted_c4.is_some();
    let c4_blink = vm.in_bomb_zone && ((time.elapsed_secs() * 10.0) as u32).is_multiple_of(2);

    for (icon, mat_node, mut node, mut vis) in &mut status_query {
        let (active, color) = match icon.0 {
            StatusIconKind::BuyZone => (
                rules_state.rules.can_team_buy(vm.team, vm.in_buy_zone),
                CS_HUD_C4_GREEN,
            ),
            StatusIconKind::C4 => (
                has_c4 && !is_planted,
                if c4_blink {
                    CS_HUD_RED
                } else {
                    CS_HUD_C4_GREEN
                },
            ),
            StatusIconKind::Defuser => (
                vm.team == CsTeam::CounterTerrorist && vm.has_defuser,
                CS_HUD_C4_GREEN,
            ),
            StatusIconKind::Rescue => (vm.in_rescue_zone, CS_HUD_C4_GREEN),
            StatusIconKind::Escape => (vm.in_escape_zone, CS_HUD_C4_GREEN),
            StatusIconKind::VipSafety => (vm.in_vip_safety_zone, CS_HUD_C4_GREEN),
        };

        let target_disp = if active { Display::Flex } else { Display::None };
        let target_vis = if active {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if node.display != target_disp {
            node.display = target_disp;
        }
        if *vis != target_vis {
            *vis = target_vis;
        }
        if active {
            set_additive_mat(mats, &mat_node.0, None, Some(color), None);
        }
    }
}
