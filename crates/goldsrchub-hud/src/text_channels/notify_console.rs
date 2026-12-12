//! CS 1.6 `~` console drawer, notify slots, developer telemetry, and cvar command execution.

use std::collections::VecDeque;

use bevy::prelude::*;
use goldsrc_game_cstrike::{BuyItem, RoundState, WeaponId};

use super::{
    ClientHudMessageEvent, CsGameRulesState, HudPrintChannel, HudPrintEvent, TextMessageEffect,
};
use crate::view_model::{
    HudBuyRequestEvent, HudConsoleCloseBtnTag, HudConsoleCloseIconTag, HudConsoleDownIconTag,
    HudConsoleResizeHandleTag, HudConsoleResizerIconTag, HudConsoleSteamIconTag,
    HudConsoleSubmitBtnTag, HudConsoleTitleBarTag, HudConsoleUpIconTag, HudConsoleWindowTag,
    HudCvarCommandQueue, HudRoundResetEvent, HudViewModel,
};

pub(super) const MAX_CONSOLE_LINES: usize = 64;

fn spawn_hud_bevel_borders(parent: &mut ChildBuilder, top_left: Color, bottom_right: Color) {
    parent.spawn((
        BackgroundColor(top_left),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(0.0),
            right: Val::Px(0.0),
            top: Val::Px(0.0),
            height: Val::Px(1.0),
            ..default()
        },
        bevy::ui::FocusPolicy::Pass,
        ZIndex(2),
    ));
    parent.spawn((
        BackgroundColor(top_left),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(0.0),
            top: Val::Px(0.0),
            bottom: Val::Px(0.0),
            width: Val::Px(1.0),
            ..default()
        },
        bevy::ui::FocusPolicy::Pass,
        ZIndex(2),
    ));
    parent.spawn((
        BackgroundColor(bottom_right),
        Node {
            position_type: PositionType::Absolute,
            right: Val::Px(0.0),
            top: Val::Px(0.0),
            bottom: Val::Px(0.0),
            width: Val::Px(1.0),
            ..default()
        },
        bevy::ui::FocusPolicy::Pass,
        ZIndex(2),
    ));
    parent.spawn((
        BackgroundColor(bottom_right),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(0.0),
            right: Val::Px(0.0),
            bottom: Val::Px(0.0),
            height: Val::Px(1.0),
            ..default()
        },
        bevy::ui::FocusPolicy::Pass,
        ZIndex(2),
    ));
}

fn parse_buy_alias(cmd: &str) -> Option<BuyItem> {
    let trimmed = cmd.trim().to_ascii_lowercase();
    let token = trimmed.strip_prefix("buy ").unwrap_or(&trimmed).trim();
    match token {
        "glock" | "9x19mm" => Some(BuyItem::Weapon(WeaponId::Glock18)),
        "usp" | "km45" => Some(BuyItem::Weapon(WeaponId::USP45)),
        "p228" | "228compact" => Some(BuyItem::Weapon(WeaponId::P228)),
        "deagle" | "nighthawk" => Some(BuyItem::Weapon(WeaponId::Deagle)),
        "elites" => Some(BuyItem::Weapon(WeaponId::Elite)),
        "fn57" | "fiveseven" => Some(BuyItem::Weapon(WeaponId::FiveSeven)),
        "m3" | "12gauge" => Some(BuyItem::Weapon(WeaponId::M3)),
        "xm1014" | "autoshotgun" => Some(BuyItem::Weapon(WeaponId::XM1014)),
        "mac10" => Some(BuyItem::Weapon(WeaponId::Mac10)),
        "tmp" | "mp" => Some(BuyItem::Weapon(WeaponId::Tmp)),
        "mp5" | "mp5navy" | "smg" => Some(BuyItem::Weapon(WeaponId::Mp5)),
        "ump45" => Some(BuyItem::Weapon(WeaponId::Ump45)),
        "p90" | "c90" => Some(BuyItem::Weapon(WeaponId::P90)),
        "galil" | "defender" => Some(BuyItem::Weapon(WeaponId::Galil)),
        "famas" | "clarion" => Some(BuyItem::Weapon(WeaponId::Famas)),
        "ak47" | "cv47" => Some(BuyItem::Weapon(WeaponId::AK47)),
        "m4a1" | "m4a4" => Some(BuyItem::Weapon(WeaponId::M4A1)),
        "sg552" | "krieg552" => Some(BuyItem::Weapon(WeaponId::Sg552)),
        "aug" | "bullpup" => Some(BuyItem::Weapon(WeaponId::Aug)),
        "scout" => Some(BuyItem::Weapon(WeaponId::Scout)),
        "awp" | "magnum" => Some(BuyItem::Weapon(WeaponId::AWP)),
        "g3sg1" | "d3au1" => Some(BuyItem::Weapon(WeaponId::G3SG1)),
        "sg550" | "krieg550" => Some(BuyItem::Weapon(WeaponId::Sg550)),
        "m249" => Some(BuyItem::Weapon(WeaponId::M249)),
        "vest" => Some(BuyItem::Kevlar),
        "vesthelm" => Some(BuyItem::KevlarHelmet),
        "flash" => Some(BuyItem::Flashbang),
        "hegren" => Some(BuyItem::HeGrenade),
        "sgren" => Some(BuyItem::SmokeGrenade),
        "defuser" => Some(BuyItem::DefusalKit),
        "nvgs" => Some(BuyItem::NightVision),
        "primammo" | "buyammo1" => Some(BuyItem::PrimaryAmmo),
        "secammo" | "buyammo2" => Some(BuyItem::SecondaryAmmo),
        _ => None,
    }
}

/// Toggleable `developer 1` top-right telemetry overlay (`F8` key or console `developer 1`).
#[derive(Resource, Debug, Clone, Copy, Default)]
pub struct DeveloperMode(pub bool);

/// State of the interactive CS 1.6 `~` console dialog (`CGameConsoleDialog` parity).
#[derive(Resource, Debug, Clone)]
pub struct ConsoleOverlayState {
    pub open: bool,
    pub input: String,
    pub lines: VecDeque<String>,
    pub history: Vec<String>,
    pub history_cursor: Option<usize>,
    pub submit_requested: bool,
    pub scroll_offset: usize,
    pub visible_lines: usize,
}

impl Default for ConsoleOverlayState {
    fn default() -> Self {
        let mut lines = VecDeque::with_capacity(MAX_CONSOLE_LINES);
        lines
            .push_back("GoldHub CS 1.6 Engine initialized (~ toggle console, F8 developer)".into());
        Self {
            open: false,
            input: String::new(),
            lines,
            history: Vec::new(),
            history_cursor: None,
            submit_requested: false,
            scroll_offset: 0,
            visible_lines: 18,
        }
    }
}

#[derive(Component)]
pub struct HudNotifySlotText(pub usize);

#[derive(Component)]
pub struct HudNotifySlotBitmap {
    pub slot: usize,
    pub last_text: Option<String>,
}

#[derive(Component)]
pub struct HudDeveloperText;

#[derive(Component)]
pub struct HudConsoleRoot;

#[derive(Component)]
pub struct HudConsoleBodyText;

#[derive(Component)]
pub struct HudConsoleInputText;

#[derive(Component)]
pub struct HudConsoleCompletionText;

#[derive(Component)]
pub struct HudConsoleTitleText;

#[derive(Component)]
pub struct HudConsoleScrollTrack;

#[derive(Component, Default)]
pub struct HudConsoleScrollThumb {
    pub dragging: bool,
    pub drag_start_y: f32,
    pub drag_start_offset: usize,
}

#[derive(Component, Default)]
pub struct HudConsoleScrollUpBtn {
    pub was_pressed: bool,
}

#[derive(Component, Default)]
pub struct HudConsoleScrollDownBtn {
    pub was_pressed: bool,
}

#[allow(clippy::too_many_lines)]
pub(super) fn spawn_console_drawer(commands: &mut Commands, font: Handle<Font>) {
    // Exact TrackerScheme.res & nextclient CGameConsoleDialog metrics:
    // Bounds: (40, 40, 560, 400), minimum 100x100, inset=8, topHeight=28, entryHeight=24, submitWide=64
    let frame_bg = Color::srgba_u8(76, 88, 68, 255); // ControlBG
    let window_bg = Color::srgba_u8(62, 70, 55, 255); // WindowBG
    let track_bg = Color::srgba_u8(54, 62, 48, 255); // Darker scrollbar track so thumb & arrows stand out
    let border_bright = Color::srgba_u8(136, 145, 128, 255); // BorderBright
    let border_dark = Color::srgba_u8(40, 46, 34, 255); // BorderDark
    let text_col = Color::srgba_u8(216, 216, 216, 255); // OffWhite / Console.TextColor
    let title_col = Color::srgba_u8(255, 255, 255, 255); // TitleText
    let gold_col = Color::srgba_u8(196, 181, 80, 255); // BrightControlText

    let root = commands
        .spawn((
            HudConsoleRoot,
            HudConsoleWindowTag,
            BackgroundColor(frame_bg),
            BorderColor(border_bright),
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(40.0),
                left: Val::Px(40.0),
                width: Val::Px(560.0),
                height: Val::Px(400.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.0),
                padding: UiRect::all(Val::Px(8.0)),
                border: UiRect::all(Val::Px(1.0)),
                overflow: Overflow::clip(),
                ..default()
            },
            GlobalZIndex(90),
            Visibility::Hidden,
        ))
        .with_children(|win| {
            spawn_hud_bevel_borders(win, border_bright, border_dark);
        })
        .id();

    let title_bar = commands
        .spawn((
            HudConsoleTitleBarTag { window: root },
            Button,
            BackgroundColor(Color::NONE),
            Node {
                width: Val::Percent(100.0),
                height: Val::Px(22.0),
                flex_shrink: 0.0,
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                padding: UiRect::left(Val::Px(4.0)),
                ..default()
            },
        ))
        .with_children(|bar| {
            bar.spawn(Node {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: Val::Px(6.0),
                ..default()
            })
            .with_children(|left| {
                left.spawn((
                    HudConsoleSteamIconTag,
                    ImageNode::default(),
                    Node {
                        width: Val::Px(16.0),
                        height: Val::Px(16.0),
                        ..default()
                    },
                    Visibility::Hidden,
                ));
                left.spawn((
                    HudConsoleTitleText,
                    Text::new("Консоль"),
                    TextFont {
                        font: font.clone(),
                        font_size: 13.0,
                        font_smoothing: bevy::text::FontSmoothing::None,
                    },
                    TextColor(title_col),
                ));
            });
            bar.spawn((
                HudConsoleCloseBtnTag { window: root },
                Button,
                BackgroundColor(frame_bg),
                Node {
                    width: Val::Px(18.0),
                    height: Val::Px(18.0),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..default()
                },
            ))
            .with_children(|btn| {
                spawn_hud_bevel_borders(btn, border_bright, border_dark);
                btn.spawn((
                    HudConsoleCloseIconTag,
                    ImageNode::default(),
                    Node {
                        width: Val::Px(14.0),
                        height: Val::Px(14.0),
                        ..default()
                    },
                    Visibility::Hidden,
                ));
            });
        })
        .id();

    // ConsoleHistory (`RichText`) + 17px right ScrollBar (`TrackerScheme`: ScrollBar.Wide = 17)
    let history_row = commands
        .spawn((
            BackgroundColor(window_bg),
            BorderColor(border_dark),
            Node {
                width: Val::Percent(100.0),
                flex_grow: 1.0,
                flex_shrink: 1.0,
                min_height: Val::Px(0.0),
                flex_direction: FlexDirection::Row,
                border: UiRect::all(Val::Px(1.0)),
                overflow: Overflow::clip(),
                ..default()
            },
        ))
        .with_children(|row| {
            spawn_hud_bevel_borders(row, border_dark, border_bright);
            row.spawn(Node {
                flex_grow: 1.0,
                flex_shrink: 1.0,
                min_width: Val::Px(0.0),
                min_height: Val::Px(0.0),
                height: Val::Percent(100.0),
                padding: UiRect::all(Val::Px(6.0)),
                overflow: Overflow::clip(),
                ..default()
            })
            .with_children(|body| {
                body.spawn((
                    HudConsoleBodyText,
                    Text::new(""),
                    TextFont {
                        font: font.clone(),
                        font_size: 12.0,
                        font_smoothing: bevy::text::FontSmoothing::None,
                    },
                    TextColor(text_col),
                ));
            });

            // Scrollbar track (`wide = 17px`)
            row.spawn((
                BackgroundColor(track_bg),
                BorderColor(border_dark),
                Node {
                    width: Val::Px(17.0),
                    flex_shrink: 0.0,
                    height: Val::Percent(100.0),
                    flex_direction: FlexDirection::Column,
                    justify_content: JustifyContent::SpaceBetween,
                    border: UiRect::left(Val::Px(1.0)),
                    ..default()
                },
            ))
            .with_children(|sb| {
                sb.spawn((
                    HudConsoleScrollUpBtn::default(),
                    Button,
                    BackgroundColor(frame_bg),
                    Node {
                        width: Val::Percent(100.0),
                        height: Val::Px(16.0),
                        flex_shrink: 0.0,
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        ..default()
                    },
                ))
                .with_children(|btn| {
                    spawn_hud_bevel_borders(btn, border_bright, border_dark);
                    btn.spawn((
                        HudConsoleUpIconTag,
                        ImageNode::default(),
                        Node {
                            width: Val::Px(9.0),
                            height: Val::Px(6.0),
                            ..default()
                        },
                        Visibility::Hidden,
                    ));
                });
                sb.spawn((
                    HudConsoleScrollTrack,
                    Node {
                        width: Val::Percent(100.0),
                        flex_grow: 1.0,
                        flex_shrink: 1.0,
                        min_height: Val::Px(0.0),
                        margin: UiRect::vertical(Val::Px(1.0)),
                        position_type: PositionType::Relative,
                        overflow: Overflow::clip(),
                        ..default()
                    },
                ))
                .with_children(|track| {
                    track
                        .spawn((
                            HudConsoleScrollThumb::default(),
                            Button,
                            BackgroundColor(frame_bg),
                            Node {
                                position_type: PositionType::Absolute,
                                left: Val::Px(0.0),
                                top: Val::Percent(0.0),
                                width: Val::Percent(100.0),
                                height: Val::Percent(100.0),
                                ..default()
                            },
                        ))
                        .with_children(|thumb| {
                            spawn_hud_bevel_borders(thumb, border_bright, border_dark);
                        });
                });
                sb.spawn((
                    HudConsoleScrollDownBtn::default(),
                    Button,
                    BackgroundColor(frame_bg),
                    Node {
                        width: Val::Percent(100.0),
                        height: Val::Px(16.0),
                        flex_shrink: 0.0,
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        ..default()
                    },
                ))
                .with_children(|btn| {
                    spawn_hud_bevel_borders(btn, border_bright, border_dark);
                    btn.spawn((
                        HudConsoleDownIconTag,
                        ImageNode::default(),
                        Node {
                            width: Val::Px(9.0),
                            height: Val::Px(6.0),
                            ..default()
                        },
                        Visibility::Hidden,
                    ));
                });
            });
        })
        .id();

    let bottom_row = commands
        .spawn(Node {
            width: Val::Percent(100.0),
            height: Val::Px(24.0),
            flex_shrink: 0.0,
            flex_direction: FlexDirection::Row,
            column_gap: Val::Px(8.0),
            align_items: AlignItems::Center,
            ..default()
        })
        .with_children(|row| {
            row.spawn((
                BackgroundColor(window_bg),
                BorderColor(border_dark),
                Node {
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    min_width: Val::Px(0.0),
                    height: Val::Px(24.0),
                    align_items: AlignItems::Center,
                    padding: UiRect::horizontal(Val::Px(8.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    ..default()
                },
            ))
            .with_children(|inp| {
                spawn_hud_bevel_borders(inp, border_dark, border_bright);
                inp.spawn(Node {
                    width: Val::Percent(100.0),
                    overflow: Overflow::clip(),
                    ..default()
                })
                .with_children(|clip| {
                    clip.spawn((
                        HudConsoleInputText,
                        Text::new(""),
                        TextFont {
                            font: font.clone(),
                            font_size: 12.0,
                            font_smoothing: bevy::text::FontSmoothing::None,
                        },
                        TextColor(text_col),
                    ));
                });
            });

            row.spawn((
                HudConsoleSubmitBtnTag,
                Button,
                BackgroundColor(frame_bg),
                Node {
                    width: Val::Px(78.0),
                    min_width: Val::Px(78.0),
                    flex_shrink: 0.0,
                    height: Val::Px(24.0),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..default()
                },
            ))
            .with_children(|btn| {
                spawn_hud_bevel_borders(btn, border_bright, border_dark);
                btn.spawn((
                    Text::new("Отправить"),
                    TextFont {
                        font: font.clone(),
                        font_size: 12.0,
                        font_smoothing: bevy::text::FontSmoothing::None,
                    },
                    TextColor(Color::WHITE),
                ));
            });
        })
        .id();

    // Autocomplete hint bar (hidden when empty) + borderless resizer triangle overlaid on bottom-right corner
    let completion_row = commands
        .spawn((
            HudConsoleCompletionText,
            Text::new(""),
            TextFont {
                font,
                font_size: 11.0,
                font_smoothing: bevy::text::FontSmoothing::None,
            },
            TextColor(gold_col),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(8.0),
                bottom: Val::Px(-18.0),
                ..default()
            },
        ))
        .id();

    let resize_grip = commands
        .spawn((
            HudConsoleResizeHandleTag { window: root },
            Button,
            BackgroundColor(Color::NONE),
            ZIndex(20),
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(2.0),
                bottom: Val::Px(2.0),
                width: Val::Px(14.0),
                height: Val::Px(14.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .with_children(|grip| {
            grip.spawn((
                HudConsoleResizerIconTag,
                ImageNode::default(),
                Node {
                    width: Val::Px(14.0),
                    height: Val::Px(14.0),
                    ..default()
                },
                Visibility::Hidden,
            ));
        })
        .id();

    commands.entity(root).add_children(&[
        title_bar,
        history_row,
        bottom_row,
        completion_row,
        resize_grip,
    ]);
}

pub(super) fn push_console_line(console: &mut ConsoleOverlayState, line: &str) {
    for sub in line.lines() {
        if console.lines.len() >= MAX_CONSOLE_LINES {
            console.lines.pop_front();
        }
        console.lines.push_back(sub.to_string());
    }
    console.scroll_offset = 0;
}

/// Handles `~` (`Backquote`) console toggle & commands, plus `F8` `developer 1` HUD telemetry.
/// Updates console buffer mouse-wheel scrolling, LMB thumb dragging, arrow buttons, and thumb geometry.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn update_console_scroll_system(
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    mut wheel_events: EventReader<bevy::input::mouse::MouseWheel>,
    mut console: ResMut<ConsoleOverlayState>,
    track_q: Query<&ComputedNode, With<HudConsoleScrollTrack>>,
    mut up_q: Query<(&Interaction, &mut HudConsoleScrollUpBtn)>,
    mut down_q: Query<(&Interaction, &mut HudConsoleScrollDownBtn)>,
    mut thumb_q: Query<
        (
            &Interaction,
            &mut HudConsoleScrollThumb,
            &mut Node,
            &mut Visibility,
        ),
        Without<HudConsoleScrollTrack>,
    >,
) {
    if !console.open {
        wheel_events.clear();
        for (_, mut thumb, _, _) in &mut thumb_q {
            thumb.dragging = false;
        }
        return;
    }
    let vis_lines = console.visible_lines.max(1);
    let total = console.lines.len();
    let max_scroll = total.saturating_sub(vis_lines);

    for ev in wheel_events.read() {
        if ev.y > 0.0 {
            console.scroll_offset = (console.scroll_offset + 3).min(max_scroll);
        } else if ev.y < 0.0 {
            console.scroll_offset = console.scroll_offset.saturating_sub(3);
        }
    }

    for (interaction, mut btn) in &mut up_q {
        if *interaction == Interaction::Pressed {
            if !btn.was_pressed {
                btn.was_pressed = true;
                console.scroll_offset = (console.scroll_offset + 1).min(max_scroll);
            }
        } else {
            btn.was_pressed = false;
        }
    }
    for (interaction, mut btn) in &mut down_q {
        if *interaction == Interaction::Pressed {
            if !btn.was_pressed {
                btn.was_pressed = true;
                console.scroll_offset = console.scroll_offset.saturating_sub(1);
            }
        } else {
            btn.was_pressed = false;
        }
    }

    let thumb_pct = if total <= vis_lines {
        100.0
    } else {
        (vis_lines as f32 / total as f32 * 100.0).clamp(12.0, 100.0)
    };
    let track_h = track_q.get_single().map_or(200.0, |c| c.size().y.max(20.0));
    let free_px = (track_h * (1.0 - thumb_pct / 100.0)).max(1.0);
    let cursor_y = windows
        .get_single()
        .ok()
        .and_then(Window::cursor_position)
        .map(|p| p.y);

    for (interaction, mut thumb, mut node, mut vis) in &mut thumb_q {
        if total <= vis_lines {
            thumb.dragging = false;
            if *vis != Visibility::Hidden {
                *vis = Visibility::Hidden;
            }
            continue;
        }
        if *vis != Visibility::Inherited {
            *vis = Visibility::Inherited;
        }
        if !mouse.pressed(MouseButton::Left) {
            thumb.dragging = false;
        } else if *interaction == Interaction::Pressed
            && !thumb.dragging
            && let Some(cy) = cursor_y
        {
            thumb.dragging = true;
            thumb.drag_start_y = cy;
            thumb.drag_start_offset = console.scroll_offset;
        }
        if thumb.dragging
            && let Some(cy) = cursor_y
            && max_scroll > 0
        {
            let dy = cy - thumb.drag_start_y;
            let delta_lines = ((-dy / free_px) * max_scroll as f32).round() as isize;
            console.scroll_offset = thumb
                .drag_start_offset
                .saturating_add_signed(delta_lines)
                .min(max_scroll);
        }
        console.scroll_offset = console.scroll_offset.min(max_scroll);
        let top_pct = if max_scroll == 0 {
            0.0
        } else {
            ((max_scroll - console.scroll_offset) as f32 / max_scroll as f32) * (100.0 - thumb_pct)
        };
        node.height = Val::Percent(thumb_pct);
        node.top = Val::Percent(top_pct);
    }
}

#[allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::too_many_lines
)]
pub fn update_console_and_dev_hud_system(
    time: Res<Time>,
    keyboard: Res<ButtonInput<KeyCode>>,
    mut dev_mode: ResMut<DeveloperMode>,
    mut console: ResMut<ConsoleOverlayState>,
    mut cvar_queue: ResMut<HudCvarCommandQueue>,
    mut reset_events: EventWriter<HudRoundResetEvent>,
    mut buy_events: EventWriter<HudBuyRequestEvent>,
    mut print_events: EventWriter<HudPrintEvent>,
    mut hud_msg_events: EventWriter<ClientHudMessageEvent>,
    mut rules_state: ResMut<CsGameRulesState>,
    vm: Res<HudViewModel>,
    mut root_q: Query<(&mut Visibility, &Node), (With<HudConsoleRoot>, Without<HudDeveloperText>)>,
    mut body_q: Query<
        &mut Text,
        (
            With<HudConsoleBodyText>,
            Without<HudDeveloperText>,
            Without<HudConsoleInputText>,
        ),
    >,
    mut input_q: Query<
        &mut Text,
        (
            With<HudConsoleInputText>,
            Without<HudDeveloperText>,
            Without<HudConsoleBodyText>,
            Without<HudConsoleCompletionText>,
        ),
    >,
    mut completion_q: Query<
        &mut Text,
        (
            With<HudConsoleCompletionText>,
            Without<HudDeveloperText>,
            Without<HudConsoleBodyText>,
            Without<HudConsoleInputText>,
        ),
    >,
) {
    if keyboard.just_pressed(KeyCode::F8) {
        dev_mode.0 = !dev_mode.0;
        let v_str = if dev_mode.0 { "1" } else { "0" };
        let line = format!("developer {v_str}");
        cvar_queue.commands.push(line.clone());
        push_console_line(&mut console, &line);
        if dev_mode.0 {
            print_events.send(HudPrintEvent {
                channel: HudPrintChannel::Notify,
                text: line,
                duration: 3.0,
            });
        }
    }

    if keyboard.just_pressed(KeyCode::Backquote) {
        console.open = !console.open;
    }

    if console.open {
        let mut trigger_submit = console.submit_requested;
        console.submit_requested = false;
        for key in keyboard.get_just_pressed() {
            match key {
                KeyCode::Backspace => {
                    console.input.pop();
                    console.history_cursor = None;
                }
                KeyCode::ArrowUp => {
                    if !console.history.is_empty() {
                        let next_idx = match console.history_cursor {
                            None => console.history.len() - 1,
                            Some(i) => i.saturating_sub(1),
                        };
                        console.history_cursor = Some(next_idx);
                        let cmd = console.history[next_idx].clone();
                        console.input = cmd;
                    }
                }
                KeyCode::ArrowDown => {
                    if let Some(i) = console.history_cursor {
                        if i + 1 < console.history.len() {
                            let next_idx = i + 1;
                            console.history_cursor = Some(next_idx);
                            let cmd = console.history[next_idx].clone();
                            console.input = cmd;
                        } else {
                            console.history_cursor = None;
                            console.input.clear();
                        }
                    }
                }
                KeyCode::Tab => {
                    let prefix = console.input.trim();
                    if !prefix.is_empty() && !prefix.contains(' ') {
                        let builtins = [
                            "clear",
                            "developer",
                            "kill",
                            "noclip",
                            "god",
                            "sv_cheats",
                            "sv_gravity",
                            "restart",
                            "quit",
                        ];
                        let mut matches: Vec<String> = builtins
                            .iter()
                            .filter(|c| c.starts_with(prefix))
                            .map(|s| (*s).to_string())
                            .collect();
                        for (name, _) in &cvar_queue.known_cvars {
                            if name.starts_with(prefix)
                                && !matches.iter().any(|m| m.eq_ignore_ascii_case(name))
                            {
                                matches.push(name.clone());
                            }
                        }
                        if let Some(first) = matches.first() {
                            console.input = format!("{first} ");
                        }
                    }
                }
                KeyCode::Enter => {
                    trigger_submit = true;
                }
                other => {
                    if let Some(ch) = console_key_char(*other) {
                        console.input.push(ch);
                        console.history_cursor = None;
                    }
                }
            }
        }
        if trigger_submit {
            let cmd = console.input.trim().to_string();
            console.input.clear();
            console.history_cursor = None;
            if cmd.is_empty() {
                push_console_line(&mut console, "] ");
            } else {
                if console.history.last().is_none_or(|prev| prev != &cmd) {
                    console.history.push(cmd.clone());
                    if console.history.len() > 100 {
                        console.history.remove(0);
                    }
                }
                push_console_line(&mut console, &format!("] {cmd}"));
                execute_console_command(
                    &cmd,
                    &mut dev_mode,
                    &mut console,
                    &mut cvar_queue,
                    &mut rules_state,
                    &mut reset_events,
                    &mut buy_events,
                    &mut print_events,
                    &mut hud_msg_events,
                    &vm,
                );
            }
        }
    }

    let mut vis_lines = 18_usize;
    for (mut vis, node) in &mut root_q {
        *vis = if console.open {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if let Val::Px(h) = node.height {
            vis_lines = ((h - 90.0) / 14.5).floor().max(1.0) as usize;
        }
    }
    console.visible_lines = vis_lines;

    if console.open {
        let total = console.lines.len();
        let max_scroll = total.saturating_sub(vis_lines);
        let scroll_offset = console.scroll_offset.min(max_scroll);
        let end = total.saturating_sub(scroll_offset);
        let start = end.saturating_sub(vis_lines);
        let joined: String = console
            .lines
            .iter()
            .skip(start)
            .take(end.saturating_sub(start))
            .cloned()
            .collect::<Vec<_>>()
            .join("\n");
        for mut txt in &mut body_q {
            if **txt != joined {
                (**txt).clone_from(&joined);
            }
        }
        // `ConsoleEntry` does NOT contain `] ` prefix inside the input box (`GameConsoleDialog.cpp:582`)
        let cursor = if ((time.elapsed_secs() * 2.0) as u32).is_multiple_of(2) {
            "|"
        } else {
            ""
        };
        let prompt = format!("{}{}", console.input, cursor);
        for mut txt in &mut input_q {
            if **txt != prompt {
                (**txt).clone_from(&prompt);
            }
        }
        let hint = {
            let prefix = console.input.trim();
            if prefix.is_empty() || prefix.contains(' ') {
                String::new()
            } else {
                let mut m: Vec<String> = cvar_queue
                    .known_cvars
                    .iter()
                    .filter(|(name, _)| name.starts_with(prefix))
                    .take(6)
                    .map(|(name, val)| format!("{name} \"{val}\""))
                    .collect();
                if m.len() == 6 {
                    m.push("...".to_string());
                }
                m.join("   ")
            }
        };
        for mut txt in &mut completion_q {
            if **txt != hint {
                (**txt).clone_from(&hint);
            }
        }
    }
}

const fn console_key_char(key: KeyCode) -> Option<char> {
    Some(match key {
        KeyCode::Space => ' ',
        KeyCode::Minus => '_',
        KeyCode::Period => '.',
        KeyCode::Digit0 => '0',
        KeyCode::Digit1 => '1',
        KeyCode::Digit2 => '2',
        KeyCode::Digit3 => '3',
        KeyCode::Digit4 => '4',
        KeyCode::Digit5 => '5',
        KeyCode::Digit6 => '6',
        KeyCode::Digit7 => '7',
        KeyCode::Digit8 => '8',
        KeyCode::Digit9 => '9',
        KeyCode::KeyA => 'a',
        KeyCode::KeyB => 'b',
        KeyCode::KeyC => 'c',
        KeyCode::KeyD => 'd',
        KeyCode::KeyE => 'e',
        KeyCode::KeyF => 'f',
        KeyCode::KeyG => 'g',
        KeyCode::KeyH => 'h',
        KeyCode::KeyI => 'i',
        KeyCode::KeyJ => 'j',
        KeyCode::KeyK => 'k',
        KeyCode::KeyL => 'l',
        KeyCode::KeyM => 'm',
        KeyCode::KeyN => 'n',
        KeyCode::KeyO => 'o',
        KeyCode::KeyP => 'p',
        KeyCode::KeyQ => 'q',
        KeyCode::KeyR => 'r',
        KeyCode::KeyS => 's',
        KeyCode::KeyT => 't',
        KeyCode::KeyU => 'u',
        KeyCode::KeyV => 'v',
        KeyCode::KeyW => 'w',
        KeyCode::KeyX => 'x',
        KeyCode::KeyY => 'y',
        KeyCode::KeyZ => 'z',
        _ => return None,
    })
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn execute_console_command(
    cmd: &str,
    dev_mode: &mut DeveloperMode,
    console: &mut ConsoleOverlayState,
    cvar_queue: &mut HudCvarCommandQueue,
    rules_state: &mut CsGameRulesState,
    reset_events: &mut EventWriter<HudRoundResetEvent>,
    buy_events: &mut EventWriter<HudBuyRequestEvent>,
    print_events: &mut EventWriter<HudPrintEvent>,
    hud_msg_events: &mut EventWriter<ClientHudMessageEvent>,
    vm: &HudViewModel,
) {
    let mut parts = cmd.split_whitespace();
    let Some(head) = parts.next() else {
        return;
    };
    let rest_val = cmd
        .trim()
        .strip_prefix(head)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    match head {
        "clear" => console.lines.clear(),
        "developer" => {
            if let Some(v) = rest_val {
                dev_mode.0 = v != "0";
                cvar_queue.commands.push(cmd.to_string());
            }
            push_console_line(
                console,
                &format!("\"developer\" is \"{}\"", u8::from(dev_mode.0)),
            );
        }
        "say" => {
            let body = cmd.strip_prefix("say").unwrap_or("").trim();
            if !body.is_empty() {
                print_events.send(HudPrintEvent {
                    channel: HudPrintChannel::Talk,
                    text: format!("Player: {body}"),
                    duration: 5.0,
                });
            }
        }
        "center_msg" => {
            let body = cmd.strip_prefix("center_msg").unwrap_or("").trim();
            let text = if body.is_empty() {
                "Bomb has been planted!"
            } else {
                body
            };
            print_events.send(HudPrintEvent {
                channel: HudPrintChannel::Center,
                text: text.to_string(),
                duration: 4.0,
            });
        }
        "hud_msg" => {
            let body = cmd.strip_prefix("hud_msg").unwrap_or("").trim();
            let text = if body.is_empty() {
                "DMG: -48 HP\nHUD Channel 1 Typewriter"
            } else {
                body
            };
            hud_msg_events.send(ClientHudMessageEvent {
                channel: Some(1),
                is_dhud: false,
                text: text.to_string(),
                x: 0.04,
                y: 0.58,
                effect: TextMessageEffect::Typewriter,
                color1: Color::srgba(0.15, 0.95, 0.30, 0.95),
                color2: Color::srgba(1.0, 1.0, 1.0, 1.0),
                fadein: 0.04,
                fadeout: 0.5,
                holdtime: 3.0,
                fxtime: 0.25,
            });
        }
        "dhud_msg" => {
            let body = cmd.strip_prefix("dhud_msg").unwrap_or("").trim();
            let text = if body.is_empty() {
                "HEADSHOT! +100% DHUD"
            } else {
                body
            };
            hud_msg_events.send(ClientHudMessageEvent {
                channel: None,
                is_dhud: true,
                text: text.to_string(),
                x: -1.0,
                y: 0.20,
                effect: TextMessageEffect::Typewriter,
                color1: Color::srgba(0.15, 0.80, 1.0, 1.0),
                color2: Color::srgba(1.0, 0.92, 0.35, 1.0),
                fadein: 0.04,
                fadeout: 0.6,
                holdtime: 3.0,
                fxtime: 0.30,
            });
        }
        "sv_restart" | "sv_restartround" => {
            rules_state.rules.t_score = 0;
            rules_state.rules.ct_score = 0;
            rules_state.rules.state = RoundState::RoundLive;
            rules_state.rules.round_timer = rules_state.rules.round_time_limit;
            rules_state.rules.round_terminating = false;
            reset_events.send(HudRoundResetEvent);
            push_console_line(console, "The game will restart in 1 SECOND");
        }
        "status" => {
            push_console_line(
                console,
                &format!(
                    "scenario={:?} state={:?} T={} CT={} round_timer={:.1}",
                    vm.scenario_flags.primary_kind(),
                    rules_state.rules.state,
                    rules_state.rules.t_score,
                    rules_state.rules.ct_score,
                    rules_state.rules.round_timer
                ),
            );
        }
        "buy" => {
            if let Some(target) = rest_val {
                if let Some(item) = parse_buy_alias(target) {
                    buy_events.send(HudBuyRequestEvent { item });
                } else {
                    push_console_line(console, &format!("Unknown buy alias: '{target}'"));
                }
            } else {
                push_console_line(
                    console,
                    "Usage: buy <item> (e.g. ak47, m4a1, awp, deagle, vest, vesthelm, defuser)",
                );
            }
        }
        "buyammo1" | "primammo" => {
            buy_events.send(HudBuyRequestEvent {
                item: BuyItem::PrimaryAmmo,
            });
        }
        "buyammo2" | "secammo" => {
            buy_events.send(HudBuyRequestEvent {
                item: BuyItem::SecondaryAmmo,
            });
        }
        _ => {
            // Forward kill, money, autobuy, cvarlist, writecfg, exec, map, and cvar mutations to host
            cvar_queue.commands.push(cmd.to_string());
        }
    }
}
