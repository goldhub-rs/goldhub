//! CS 1.6 HUD chat (`SayText`), tutor hints, buy menu overlay, and target status text.

use bevy::prelude::*;
use goldsrc_game_cstrike::get_weapon_def;

use super::{
    ActiveClientTextMessage, ClientHudMessageEvent, ClientHudMessagePool, ClientTextContainerNode,
    ClientTextPrefixSpan, ClientTextTailSpan, ConsoleOverlayState, CsGameRulesState,
    CsLocalizationResource, HudFeedState, HudFontResources, HudNotifySlotBitmap, HudNotifySlotText,
    HudPrintChannel, HudPrintEvent, MAX_CHAT_LINES, MAX_DHUD_SLOTS, MAX_HUD_CHANNELS,
    MAX_NOTIFY_LINES, notify_console::HudDeveloperText, push_console_line, spawn_client_text_slot,
    spawn_console_drawer,
};
use crate::view_model::{
    HudAudioEvent, HudBuyCategory, HudBuyMenuBridge, HudBuyRequestEvent, HudConnectionState,
    HudViewModel,
};

/// `tutor_enable` cvar & active CS 1.6 `CHudTutor` green hint popup state.
#[derive(Resource, Debug)]
pub struct TutorState {
    pub enabled: bool,
    pub timer: f32,
    pub message: String,
    pub seen_bomb_hint: bool,
    pub spot_cooldown: f32,
}

impl Default for TutorState {
    fn default() -> Self {
        Self {
            enabled: true,
            timer: 0.0,
            message: String::new(),
            seen_bomb_hint: false,
            spot_cooldown: 0.0,
        }
    }
}

#[derive(Component)]
pub struct HudTutorRoot;

#[derive(Component)]
pub struct HudTutorText;

/// CS 1.6 `hud_centerid` cvar controlling target StatusText placement (bottom-left vs below crosshair).
#[derive(Resource, Debug, Clone, Copy, Default)]
pub struct HudCenterId(pub bool);

#[derive(Component)]
pub struct HudStatusText;

#[derive(Component)]
pub struct HudStatusShadowText;

#[derive(Component)]
pub struct HudStatusContainer;

#[derive(Component)]
pub struct HudTalkLine(pub usize);

#[derive(Component)]
pub struct HudTalkShadowLine(pub usize);

#[derive(Component)]
pub struct HudTalkSpan(pub usize, pub usize);

const MAX_TALK_SPANS: usize = 4;

fn parse_saytext_segments(raw: &str, team: goldsrc_game_cstrike::CsTeam) -> Vec<(Color, String)> {
    let gold = Color::srgba(1.0, 0.70, 0.0, 1.0);
    let team_col = match team {
        goldsrc_game_cstrike::CsTeam::CounterTerrorist => Color::srgba(0.60, 0.80, 1.0, 1.0),
        goldsrc_game_cstrike::CsTeam::Terrorist => Color::srgba(1.0, 0.25, 0.25, 1.0),
        _ => Color::srgba(0.80, 0.80, 0.80, 1.0),
    };
    let green = Color::srgba(0.0, 1.0, 0.0, 1.0);

    let mut out = Vec::new();
    let mut cur_color = gold;
    let mut cur_text = String::new();
    for ch in raw.chars() {
        match ch {
            '\x01' => {
                if !cur_text.is_empty() {
                    out.push((cur_color, std::mem::take(&mut cur_text)));
                }
                cur_color = gold;
            }
            '\x03' => {
                if !cur_text.is_empty() {
                    out.push((cur_color, std::mem::take(&mut cur_text)));
                }
                cur_color = team_col;
            }
            '\x04' => {
                if !cur_text.is_empty() {
                    out.push((cur_color, std::mem::take(&mut cur_text)));
                }
                cur_color = green;
            }
            _ => cur_text.push(ch),
        }
    }
    if !cur_text.is_empty() || out.is_empty() {
        out.push((cur_color, cur_text));
    }
    out
}

#[derive(Component)]
pub struct HudBuyMenuRoot;

#[derive(Component)]
pub struct HudBuyMenuText;

/// Spawns `HUD_PRINTTALK`, `HUD_PRINTNOTIFY`, `developer 1`, `~` `HUD_PRINTCONSOLE`, and `HUD`/`DHUD` overlay nodes.
#[allow(clippy::too_many_lines)]
pub fn spawn_text_channel_nodes(commands: &mut Commands, font_res: &HudFontResources) {
    let ui_font = font_res.ui_font.clone();
    let engine_font = font_res.engine_font.clone();
    let dhud_font = font_res.dhud_font.clone();
    let console_font = font_res.console_font.clone();

    for slot in 0..MAX_HUD_CHANNELS {
        spawn_client_text_slot(commands, false, slot, ui_font.clone(), 11.5);
    }
    for slot in 0..MAX_DHUD_SLOTS {
        spawn_client_text_slot(commands, true, slot, dhud_font.clone(), 19.5);
    }
    // 1. `HUD_PRINTTALK` bottom-left chat feed above Health bar (`EngineFont` Verdana, crisp, 1px dropshadow)
    commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            bottom: Val::Px(68.0),
            left: Val::Px(10.0),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(2.0),
            ..default()
        })
        .with_children(|chat| {
            for idx in 0..MAX_CHAT_LINES {
                chat.spawn(Node {
                    position_type: PositionType::Relative,
                    ..default()
                })
                .with_children(|row| {
                    row.spawn(Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(1.0),
                        top: Val::Px(1.0),
                        ..default()
                    })
                    .with_children(|sh| {
                        sh.spawn((
                            HudTalkShadowLine(idx),
                            Text::new(""),
                            TextFont {
                                font: engine_font.clone(),
                                font_size: 11.5,
                                font_smoothing: bevy::text::FontSmoothing::None,
                            },
                            TextColor(Color::BLACK),
                            Visibility::Hidden,
                        ));
                    });
                    row.spawn((
                        HudTalkLine(idx),
                        Text::new(""),
                        TextFont {
                            font: engine_font.clone(),
                            font_size: 11.5,
                            font_smoothing: bevy::text::FontSmoothing::None,
                        },
                        Visibility::Hidden,
                    ))
                    .with_children(|line_node| {
                        for span_idx in 0..MAX_TALK_SPANS {
                            line_node.spawn((
                                HudTalkSpan(idx, span_idx),
                                TextSpan::new(""),
                                TextFont {
                                    font: engine_font.clone(),
                                    font_size: 11.5,
                                    font_smoothing: bevy::text::FontSmoothing::None,
                                },
                                TextColor(Color::srgba(1.0, 0.70, 0.0, 1.0)),
                            ));
                        }
                    });
                });
            }
        });

    // 2. `HUD_PRINTNOTIFY` top-left right of the radar (`EngineFont` regular text, `Con_DrawNotify`)
    commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            top: Val::Px(8.0),
            left: Val::Px(144.0),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(2.0),
            ..default()
        })
        .with_children(|notify| {
            for idx in 0..MAX_NOTIFY_LINES {
                notify.spawn((
                    HudNotifySlotText(idx),
                    Text::new(""),
                    TextFont {
                        font: engine_font.clone(),
                        font_size: 11.0,
                        font_smoothing: bevy::text::FontSmoothing::None,
                    },
                    TextColor(Color::srgba(0.94, 0.71, 0.09, 0.96)),
                    Visibility::Hidden,
                ));
                notify.spawn((
                    HudNotifySlotBitmap {
                        slot: idx,
                        last_text: None,
                    },
                    ImageNode::default(),
                    Node {
                        height: Val::Px(16.0),
                        width: Val::Auto,
                        display: Display::None,
                        ..default()
                    },
                    Visibility::Hidden,
                ));
            }
        });

    // 2b. `StatusText` target identification (`CHudStatusBar` / `hud_centerid` parity, EngineFont + 1px dropshadow)
    commands
        .spawn((
            HudStatusContainer,
            Node {
                position_type: PositionType::Absolute,
                bottom: Val::Px(132.0),
                left: Val::Px(16.0),
                width: Val::Auto,
                ..default()
            },
        ))
        .with_children(|status_wrap| {
            status_wrap
                .spawn(Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(1.0),
                    top: Val::Px(1.0),
                    width: Val::Percent(100.0),
                    ..default()
                })
                .with_children(|sh| {
                    sh.spawn((
                        HudStatusShadowText,
                        Text::new(""),
                        TextFont {
                            font: engine_font.clone(),
                            font_size: 11.5,
                            font_smoothing: bevy::text::FontSmoothing::None,
                        },
                        TextLayout::new_with_justify(JustifyText::Left),
                        TextColor(Color::BLACK),
                        Visibility::Hidden,
                    ));
                });
            status_wrap.spawn((
                HudStatusText,
                Text::new(""),
                TextFont {
                    font: engine_font.clone(),
                    font_size: 11.5,
                    font_smoothing: bevy::text::FontSmoothing::None,
                },
                TextLayout::new_with_justify(JustifyText::Left),
                TextColor(Color::srgba(1.0, 0.72, 0.0, 0.95)),
                Visibility::Hidden,
            ));
        });

    // 3. Top-right `developer 1` debug HUD (`F8`)
    commands.spawn((
        HudDeveloperText,
        Text::new(""),
        TextFont {
            font: ui_font,
            font_size: 10.5,
            font_smoothing: bevy::text::FontSmoothing::None,
        },
        TextColor(Color::srgba(0.85, 0.95, 0.70, 0.90)),
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(64.0),
            right: Val::Px(24.0),
            ..default()
        },
        Visibility::Hidden,
    ));

    // 4. `~` Half-screen `HUD_PRINTCONSOLE` drawer (`Lucida Console` monospace)
    spawn_console_drawer(commands, console_font);
    spawn_tutor_overlay(commands, engine_font.clone());

    // 5. CS 1.6 Buy Menu
    commands
        .spawn((
            HudBuyMenuRoot,
            BackgroundColor(Color::srgba(0.04, 0.05, 0.06, 0.88)),
            BorderColor(Color::srgba(1.0, 0.65, 0.15, 0.40)),
            Node {
                position_type: PositionType::Absolute,
                top: Val::Percent(20.0),
                left: Val::Px(24.0),
                min_width: Val::Px(260.0),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(Val::Px(14.0)),
                border: UiRect::all(Val::Px(1.0)),
                row_gap: Val::Px(4.0),
                ..default()
            },
            GlobalZIndex(85),
            Visibility::Hidden,
        ))
        .with_children(|menu| {
            menu.spawn((
                HudBuyMenuText,
                Text::new(""),
                TextFont {
                    font: engine_font,
                    font_size: 11.5,
                    font_smoothing: bevy::text::FontSmoothing::None,
                },
                TextColor(Color::srgba(1.0, 0.70, 0.18, 0.96)),
            ));
        });
}

fn spawn_tutor_overlay(commands: &mut Commands, engine_font: Handle<Font>) {
    commands
        .spawn((
            HudTutorRoot,
            Node {
                position_type: PositionType::Absolute,
                bottom: Val::Percent(18.0),
                left: Val::Px(0.0),
                width: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            GlobalZIndex(65),
            Visibility::Hidden,
        ))
        .with_children(|tutor| {
            tutor.spawn((
                HudTutorText,
                Text::new(""),
                TextFont {
                    font: engine_font,
                    font_size: 11.5,
                    font_smoothing: bevy::text::FontSmoothing::None,
                },
                TextLayout::new_with_justify(JustifyText::Center),
                TextColor(Color::srgba(0.35, 0.95, 0.35, 0.85)),
            ));
        });
}

/// Dispatches `HudPrintEvent` messages into localized Center, Talk, Notify (`QFONT`), and Console feeds.
#[allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::too_many_lines
)]
pub fn process_hud_print_events_system(
    time: Res<Time>,
    mut events: EventReader<HudPrintEvent>,
    loc: Res<CsLocalizationResource>,
    mut feed: ResMut<HudFeedState>,
    mut console: ResMut<ConsoleOverlayState>,
    windows: Query<&Window>,
    vm: Res<HudViewModel>,
    mut images: ResMut<Assets<Image>>,
    mut talk_q: Query<(&HudTalkLine, &mut TextFont, &mut Visibility)>,
    mut talk_shadow_q: Query<
        (
            &HudTalkShadowLine,
            &mut Text,
            &mut TextFont,
            &mut Visibility,
        ),
        Without<HudTalkLine>,
    >,
    mut talk_spans_q: Query<
        (&HudTalkSpan, &mut TextSpan, &mut TextFont, &mut TextColor),
        (Without<HudTalkLine>, Without<HudTalkShadowLine>),
    >,
    mut notify_text_q: Query<
        (&HudNotifySlotText, &mut Text, &mut Visibility),
        (Without<HudTalkLine>, Without<HudTalkShadowLine>),
    >,
    mut notify_bmp_q: Query<
        (
            &mut HudNotifySlotBitmap,
            &mut ImageNode,
            &mut Node,
            &mut Visibility,
        ),
        (
            Without<HudTalkLine>,
            Without<HudTalkShadowLine>,
            Without<HudNotifySlotText>,
        ),
    >,
) {
    let dt = time.delta_secs();
    let (_, win_h) = windows
        .get_single()
        .map_or((1024.0, 768.0), |w| (w.width(), w.height()));
    let talk_size = HudFontResources::engine_em_size_for_height(win_h);
    let player_team = vm.team;
    for ev in events.read() {
        let localized = loc.tr(&ev.text).to_string();
        match ev.channel {
            HudPrintChannel::Center => {
                feed.center_message = Some((localized, ev.duration.max(1.0)));
            }
            HudPrintChannel::Talk => {
                if feed.talk.len() >= MAX_CHAT_LINES {
                    feed.talk.pop_front();
                }
                feed.talk
                    .push_back((localized.clone(), ev.duration.max(5.0)));
                let clean: String = localized
                    .chars()
                    .filter(|c| !matches!(c, '\x01' | '\x03' | '\x04'))
                    .collect();
                push_console_line(&mut console, &clean);
            }
            HudPrintChannel::Notify => {
                if feed.notify.len() >= MAX_NOTIFY_LINES {
                    feed.notify.pop_front();
                }
                feed.notify
                    .push_back((localized.clone(), ev.duration.max(3.0)));
                push_console_line(&mut console, &localized);
            }
            HudPrintChannel::Console => {
                push_console_line(&mut console, &localized);
            }
        }
    }

    feed.talk.retain_mut(|(_, ttl)| {
        *ttl -= dt;
        *ttl > 0.0
    });
    feed.notify.retain_mut(|(_, ttl)| {
        *ttl -= dt;
        *ttl > 0.0
    });

    for (line, mut font, mut vis) in &mut talk_q {
        if (font.font_size - talk_size).abs() > f32::EPSILON {
            font.font_size = talk_size;
        }
        *vis = if feed.talk.get(line.0).is_some() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }

    for (sh, mut txt, mut font, mut vis) in &mut talk_shadow_q {
        if (font.font_size - talk_size).abs() > f32::EPSILON {
            font.font_size = talk_size;
        }
        if let Some((msg, _)) = feed.talk.get(sh.0) {
            let clean: String = msg
                .chars()
                .filter(|c| !matches!(c, '\x01' | '\x03' | '\x04'))
                .collect();
            if **txt != clean {
                **txt = clean;
            }
            *vis = Visibility::Inherited;
        } else {
            *vis = Visibility::Hidden;
        }
    }

    for (span, mut txt, mut font, mut col) in &mut talk_spans_q {
        if (font.font_size - talk_size).abs() > f32::EPSILON {
            font.font_size = talk_size;
        }
        if let Some((msg, _)) = feed.talk.get(span.0) {
            let segments = parse_saytext_segments(msg, player_team);
            if let Some((seg_col, seg_txt)) = segments.get(span.1) {
                let final_txt = if span.1 + 1 == MAX_TALK_SPANS && segments.len() > MAX_TALK_SPANS {
                    segments[span.1..]
                        .iter()
                        .map(|(_, s)| s.as_str())
                        .collect::<String>()
                } else {
                    seg_txt.clone()
                };
                if **txt != final_txt {
                    **txt = final_txt;
                }
                col.0 = *seg_col;
            } else if !txt.is_empty() {
                txt.clear();
            }
        } else if !txt.is_empty() {
            txt.clear();
        }
    }

    // GoldSrc `Con_DrawNotify` displays `HUD_PRINTNOTIFY` whenever the console drawer is closed.
    let show_notify = !console.open;

    for (slot, mut txt, mut vis) in &mut notify_text_q {
        if show_notify && let Some((msg, _)) = feed.notify.get(slot.0) {
            (**txt).clone_from(msg);
            *vis = Visibility::Inherited;
        } else {
            *vis = Visibility::Hidden;
        }
    }

    for (mut slot, mut img_node, mut ui_node, mut vis) in &mut notify_bmp_q {
        if slot.last_text.is_some() {
            if img_node.image != Handle::default() {
                images.remove(&img_node.image);
                img_node.image = Handle::default();
            }
            slot.last_text = None;
        }
        ui_node.display = Display::None;
        *vis = Visibility::Hidden;
    }
}

/// Updates pooled `HUD` (`channels 1..=4`) and `DHUD` (`CreditsFont`) text slots every frame.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn update_client_hud_messages_system(
    time: Res<Time>,
    mut events: EventReader<ClientHudMessageEvent>,
    mut pool: ResMut<ClientHudMessagePool>,
    windows: Query<&Window>,
    mut containers: Query<(
        &ClientTextContainerNode,
        &mut Node,
        &mut TextLayout,
        &mut Visibility,
    )>,
    mut prefix_spans: Query<
        (
            &ClientTextPrefixSpan,
            &mut TextSpan,
            &mut TextFont,
            &mut TextColor,
        ),
        Without<ClientTextTailSpan>,
    >,
    mut tail_spans: Query<
        (
            &ClientTextTailSpan,
            &mut TextSpan,
            &mut TextFont,
            &mut TextColor,
        ),
        Without<ClientTextPrefixSpan>,
    >,
) {
    for ev in events.read() {
        pool.push(ev.clone());
    }
    pool.tick(time.delta_secs());

    let (win_w, win_h) = windows
        .get_single()
        .map_or((1280.0, 720.0), |w| (w.width(), w.height()));
    let hud_size = if win_h < 600.0 { 10.5 } else { 11.5 };
    let dhud_size = if win_h >= 1024.0 {
        23.0
    } else if win_h >= 720.0 {
        19.5
    } else {
        15.0
    };

    for (container, mut ui_node, mut layout, mut vis) in &mut containers {
        let active = if container.is_dhud {
            pool.dhud_slots.get(container.slot)
        } else {
            pool.hud_channels
                .get(container.slot)
                .and_then(Option::as_ref)
        };
        let Some(active) = active else {
            *vis = Visibility::Hidden;
            continue;
        };
        let Some(_eval) = active.evaluate() else {
            *vis = Visibility::Hidden;
            continue;
        };

        let font_size = if container.is_dhud {
            dhud_size
        } else {
            hud_size
        };
        let line_count = active.msg.text.lines().count().max(1) as f32;
        let approx_h = line_count * font_size * 1.25;
        let top_px = if (active.msg.y + 1.0).abs() < 1e-4 {
            (win_h * 0.5 - approx_h * 0.5).max(0.0)
        } else if active.msg.y < 0.0 {
            let y_norm = (1.0 + active.msg.y).clamp(0.0, 1.0);
            (win_h - approx_h).max(0.0) * y_norm
        } else {
            (win_h - approx_h).max(0.0) * active.msg.y.clamp(0.0, 1.0)
        };
        ui_node.top = Val::Px(top_px);
        if (active.msg.x + 1.0).abs() < 1e-4 {
            ui_node.left = Val::Px(0.0);
            ui_node.width = Val::Percent(100.0);
            layout.justify = JustifyText::Center;
        } else {
            let x_norm = if active.msg.x < 0.0 {
                (1.0 + active.msg.x).clamp(0.0, 0.95)
            } else {
                active.msg.x.clamp(0.0, 0.95)
            };
            ui_node.left = Val::Px(win_w * x_norm);
            ui_node.width = Val::Auto;
            layout.justify = JustifyText::Left;
        }
        *vis = Visibility::Inherited;
    }

    for (span, mut text, mut font, mut color) in &mut prefix_spans {
        let active = if span.is_dhud {
            pool.dhud_slots.get(span.slot)
        } else {
            pool.hud_channels.get(span.slot).and_then(Option::as_ref)
        };
        font.font_size = if span.is_dhud { dhud_size } else { hud_size };
        if let Some(eval) = active.and_then(ActiveClientTextMessage::evaluate) {
            if **text != eval.prefix {
                (**text).clone_from(&eval.prefix);
            }
            color.0 = eval.prefix_color;
        } else if !text.is_empty() {
            text.clear();
        }
    }

    for (span, mut text, mut font, mut color) in &mut tail_spans {
        let active = if span.is_dhud {
            pool.dhud_slots.get(span.slot)
        } else {
            pool.hud_channels.get(span.slot).and_then(Option::as_ref)
        };
        font.font_size = if span.is_dhud { dhud_size } else { hud_size };
        if let Some(eval) = active.and_then(ActiveClientTextMessage::evaluate) {
            if **text != eval.tail {
                (**text).clone_from(&eval.tail);
            }
            color.0 = eval.tail_color;
        } else if !text.is_empty() {
            text.clear();
        }
    }
}

/// Synchronizes `CsGameRulesState` from the authoritative `HudViewModel`.
pub fn update_cs_game_rules_system(
    vm: Res<HudViewModel>,
    mut rules_state: ResMut<CsGameRulesState>,
) {
    rules_state.rules.state = vm.round_state;
    rules_state.rules.round_timer = vm.round_time_remaining;
    rules_state.rules.t_score = vm.t_score;
    rules_state.rules.ct_score = vm.ct_score;
    rules_state.rules.map_flags = vm.scenario_flags;
    rules_state.synced_map = true;
}

/// Interactive CS 1.6 VGUI/Text Buy Menu controller system.
/// Handles `KeyB` toggle, `Escape` back/close, and emits `HudBuyRequestEvent`.
#[allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::too_many_lines
)]
pub fn update_buy_menu_system(
    keyboard: Res<ButtonInput<KeyCode>>,
    conn_state: Res<HudConnectionState>,
    mut buy_menu: ResMut<HudBuyMenuBridge>,
    rules_state: Res<CsGameRulesState>,
    vm: Res<HudViewModel>,
    console: Res<ConsoleOverlayState>,
    mut audio_events: EventWriter<HudAudioEvent>,
    mut root_q: Query<&mut Visibility, (With<HudBuyMenuRoot>, Without<HudBuyMenuText>)>,
    mut text_q: Query<&mut Text, (With<HudBuyMenuText>, Without<HudBuyMenuRoot>)>,
    mut print_events: EventWriter<HudPrintEvent>,
    mut buy_events: EventWriter<HudBuyRequestEvent>,
    loc: Res<CsLocalizationResource>,
) {
    if *conn_state != HudConnectionState::Connected || console.open || !vm.is_active {
        if buy_menu.is_open() {
            buy_menu.close();
        }
        for mut vis in &mut root_q {
            if *vis != Visibility::Hidden {
                *vis = Visibility::Hidden;
            }
        }
        return;
    }

    // Toggle with KeyB
    if keyboard.just_pressed(KeyCode::KeyB) {
        if buy_menu.is_open() {
            buy_menu.close();
            audio_events.send(HudAudioEvent {
                sound_path: "common/wpn_hudoff.wav".to_string(),
            });
        } else {
            let can_buy = rules_state.rules.can_team_buy(vm.team, vm.in_buy_zone);
            if !vm.in_buy_zone {
                audio_events.send(HudAudioEvent {
                    sound_path: "common/wpn_denyselect.wav".to_string(),
                });
                print_events.send(HudPrintEvent {
                    channel: HudPrintChannel::Center,
                    text: loc.tr("#Cannot_Buy_This").to_string(),
                    duration: 3.0,
                });
            } else if !can_buy {
                audio_events.send(HudAudioEvent {
                    sound_path: "common/wpn_denyselect.wav".to_string(),
                });
                let buy_sec = rules_state.rules.buy_time.round() as u32;
                let msg = loc.tr("#Cant_buy").replace("%s1", &buy_sec.to_string());
                print_events.send(HudPrintEvent {
                    channel: HudPrintChannel::Center,
                    text: msg,
                    duration: 3.0,
                });
            } else {
                buy_menu.category = HudBuyCategory::Main;
                audio_events.send(HudAudioEvent {
                    sound_path: "common/wpn_hudon.wav".to_string(),
                });
            }
        }
    }

    if buy_menu.is_open() && keyboard.just_pressed(KeyCode::Escape) {
        buy_menu.close();
        audio_events.send(HudAudioEvent {
            sound_path: "common/wpn_hudoff.wav".to_string(),
        });
    }

    let _ = (&mut buy_events, &get_weapon_def);
    // Legacy flat text buy menu is superseded by `goldsrchub-vgui2` (`MainBuyMenu.res` + `Buy*.res`)
    for mut vis in &mut root_q {
        if *vis != Visibility::Hidden {
            *vis = Visibility::Hidden;
        }
    }
    for mut txt in &mut text_q {
        if !txt.is_empty() {
            txt.clear();
        }
    }
}

/// Updates CS 1.6 `CHudTutor` (`tutor_enable`) green hint popups (bomb carrier, spotted friend/enemy).
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn update_hud_tutor_system(
    time: Res<Time>,
    mut tutor: ResMut<TutorState>,
    vm: Res<HudViewModel>,
    mut root_q: Query<&mut Visibility, (With<HudTutorRoot>, Without<HudTutorText>)>,
    mut text_q: Query<&mut Text, (With<HudTutorText>, Without<HudTutorRoot>)>,
) {
    let dt = time.delta_secs();
    if dt > 0.0 {
        tutor.timer = (tutor.timer - dt).max(0.0);
        tutor.spot_cooldown = (tutor.spot_cooldown - dt).max(0.0);
    }
    if !tutor.enabled {
        tutor.timer = 0.0;
    }

    if tutor.enabled && vm.is_active {
        let has_c4 = vm.has_c4;
        if has_c4 && !tutor.seen_bomb_hint && vm.health > 0.0 {
            tutor.seen_bomb_hint = true;
            tutor.message =
                "You have the bomb!\nFind the target zone or drop the bomb for another Terrorist."
                    .to_string();
            tutor.timer = 5.0;
        } else if !has_c4 {
            tutor.seen_bomb_hint = false;
        }
    }

    let show = tutor.enabled && tutor.timer > 0.0 && !tutor.message.is_empty();
    for mut vis in &mut root_q {
        let target = if show {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *vis != target {
            *vis = target;
        }
    }
    if show {
        for mut txt in &mut text_q {
            if **txt != tutor.message {
                (**txt).clone_from(&tutor.message);
            }
        }
    }
}

/// Updates CS 1.6 `StatusText` target identification (`Hostage: Health %`, `Friend`/`Enemy`) with `hud_centerid` positioning and 1px dropshadow.
fn ray_aabb_hit_distance(
    origin: Vec3,
    dir: Vec3,
    bmin: Vec3,
    bmax: Vec3,
    max_t: f32,
) -> Option<f32> {
    let mut tmin = 0.0f32;
    let mut tmax = max_t;
    for axis in 0..3 {
        let (o, d, mn, mx) = (origin[axis], dir[axis], bmin[axis], bmax[axis]);
        if d.abs() < 1e-6 {
            if o < mn || o > mx {
                return None;
            }
        } else {
            let inv = 1.0 / d;
            let mut t1 = (mn - o) * inv;
            let mut t2 = (mx - o) * inv;
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }
            tmin = tmin.max(t1);
            tmax = tmax.min(t2);
            if tmin > tmax {
                return None;
            }
        }
    }
    Some(tmin)
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn update_hud_target_status_system(
    center_id: Res<HudCenterId>,
    windows: Query<&Window>,
    vm: Res<HudViewModel>,
    camera_q: Query<&GlobalTransform, With<Camera3d>>,
    mut container_q: Query<&mut Node, With<HudStatusContainer>>,
    mut status_q: Query<
        (
            &mut Text,
            &mut TextFont,
            &mut TextColor,
            &mut TextLayout,
            &mut Visibility,
        ),
        (With<HudStatusText>, Without<HudStatusShadowText>),
    >,
    mut status_shadow_q: Query<
        (&mut Text, &mut TextFont, &mut TextLayout, &mut Visibility),
        (With<HudStatusShadowText>, Without<HudStatusText>),
    >,
) {
    let Ok(cam_tf) = camera_q.get_single() else {
        return;
    };
    let origin = cam_tf.translation();
    let dir = cam_tf.forward().as_vec3();

    let mut hit_hp: Option<f32> = None;
    let mut best_t = 1024.0f32;
    let mins = Vec3::new(-16.0, 0.0, -16.0);
    let maxs = Vec3::new(16.0, 72.0, 16.0);
    for hostage in &vm.hostages {
        if !hostage.is_alive || hostage.health <= 0.0 {
            continue;
        }
        let pos = hostage.position;
        if let Some(tmin) = ray_aabb_hit_distance(origin, dir, pos + mins, pos + maxs, best_t)
            && tmin < best_t
        {
            best_t = tmin;
            hit_hp = Some(hostage.health);
        }
    }

    let hit_msg = hit_hp.map(|hp| format!("Hostage: Health {:.0}%", hp.round().max(1.0)));
    if let Some(msg) = hit_msg {
        let win_h = windows.get_single().map_or(768.0, Window::height);
        let status_size = HudFontResources::engine_em_size_for_height(win_h);
        for (mut txt, mut font, mut color, mut layout, mut vis) in &mut status_q {
            if **txt != msg {
                (**txt).clone_from(&msg);
            }
            if (font.font_size - status_size).abs() > f32::EPSILON {
                font.font_size = status_size;
            }
            color.0 = Color::srgba(1.0, 0.72, 0.0, 0.95);
            layout.justify = if center_id.0 {
                JustifyText::Center
            } else {
                JustifyText::Left
            };
            *vis = Visibility::Inherited;
        }
        for (mut txt, mut font, mut layout, mut vis) in &mut status_shadow_q {
            if **txt != msg {
                (**txt).clone_from(&msg);
            }
            if (font.font_size - status_size).abs() > f32::EPSILON {
                font.font_size = status_size;
            }
            layout.justify = if center_id.0 {
                JustifyText::Center
            } else {
                JustifyText::Left
            };
            *vis = Visibility::Inherited;
        }
        for mut node in &mut container_q {
            if center_id.0 {
                node.top = Val::Percent(56.0);
                node.bottom = Val::Auto;
                node.left = Val::Px(0.0);
                node.width = Val::Percent(100.0);
            } else {
                node.top = Val::Auto;
                node.bottom = Val::Px(132.0);
                node.left = Val::Px(16.0);
                node.width = Val::Auto;
            }
        }
    } else {
        for (_, _, _, _, mut vis) in &mut status_q {
            if *vis != Visibility::Hidden {
                *vis = Visibility::Hidden;
            }
        }
        for (_, _, _, mut vis) in &mut status_shadow_q {
            if *vis != Visibility::Hidden {
                *vis = Visibility::Hidden;
            }
        }
    }
}
