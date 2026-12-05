//! CS 1.6 `CBasePanel` / `CGameMenu` & `BackgroundLayout.txt` 1:1 VGUI2 implementation.
//!
//! Driven directly by `resource/GameMenu.res`, `resource/BackgroundLayout.txt`,
//! `resource/gameui_*.txt`, and `TrackerScheme.res` (`InGameDesktop` / `MainMenu`).

use bevy::prelude::*;

use super::res_layout::{GameMenuItemSpec, load_background_layout, load_game_menu_res};
use super::scheme::{VguiSchemes, scale_x};
use super::vdf::{VguiLocalization, load_vgui_tga};
use crate::audio::{GameSearchPaths, GoldSrcAudioBank};
use crate::hud::text_channels::{ConsoleOverlayState, HudFontResources};

#[derive(Component)]
pub struct VguiGameMenuBackdrop;

#[derive(Component)]
pub struct VguiGameMenuListRoot;

#[derive(Component, Debug, Clone)]
pub struct VguiGameMenuButton {
    pub command: String,
    pub was_hovered: bool,
}

#[derive(Component)]
pub struct VguiGameMenuLogoButton;

#[derive(Resource, Debug, Default)]
pub struct VguiGameMenuState {
    pub open: bool,
    pub cascade_timer: f32,
}

/// Spawns `GameMenu.res` bottom-left menu and optional `BackgroundLayout.txt` backdrop.
#[allow(clippy::too_many_lines)]
pub fn spawn_game_menu_system(
    mut commands: Commands,
    search_paths: Option<Res<GameSearchPaths>>,
    schemes: Res<VguiSchemes>,
    loc: Res<VguiLocalization>,
    fonts_opt: Option<Res<HudFontResources>>,
    mut images: ResMut<Assets<Image>>,
) {
    let items: Vec<GameMenuItemSpec> = search_paths.as_deref().map_or_else(
        super::res_layout::default_cs16_game_menu,
        load_game_menu_res,
    );

    let ui_font = fonts_opt
        .as_ref()
        .map_or_else(Handle::default, |f| f.ui_font.clone());
    let tracker = &schemes.tracker;
    let text_color = tracker.color(
        "InGameDesktop/MenuColor",
        Color::srgba_u8(200, 200, 200, 255),
    );
    let item_height = tracker
        .string("InGameDesktop/MenuItemHeight")
        .and_then(|s| s.parse::<f32>().ok())
        .unwrap_or(28.0);
    let menu_tall = 16.0;

    // Optional BackgroundLayout.txt tiles (hidden in-level, matching BasePanel.cpp:414-417)
    if let Some(sp) = search_paths.as_deref() {
        let bg_layout = load_background_layout(sp);
        for tile in bg_layout.tiles {
            let _ = load_vgui_tga(&tile.path, sp, &mut images);
        }
    }

    // Fullscreen backdrop (`m_BackdropColor = (0, 0, 0, 128)`, BasePanel.cpp:881)
    let backdrop = commands
        .spawn((
            VguiGameMenuBackdrop,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                top: Val::Px(0.0),
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
            BackgroundColor(Color::srgba_u8(0, 0, 0, 128)),
            GlobalZIndex(88),
            Visibility::Hidden,
        ))
        .id();

    // GameMenu container (`BasePanel.cpp:808,821,857-859`: x = scale(15), bottom = 8px)
    let menu_root = commands
        .spawn((
            VguiGameMenuListRoot,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(scale_x(15.0, 1024.0)),
                bottom: Val::Px(8.0),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::FlexStart,
                ..default()
            },
            GlobalZIndex(89),
            Visibility::Hidden,
        ))
        .id();

    for item in items {
        if item.console_only || item.not_multi {
            continue;
        }
        if item.label.is_empty() && item.command.is_empty() {
            // Spacer item (`GameMenu.res` `"8" { "label" "" "command" "" }`)
            let spacer = commands
                .spawn(Node {
                    width: Val::Px(120.0),
                    height: Val::Px((item_height * 0.5).round()),
                    ..default()
                })
                .id();
            commands.entity(menu_root).add_child(spacer);
            continue;
        }
        let resolved = loc.resolve(&item.label).to_string();
        let btn = commands
            .spawn((
                VguiGameMenuButton {
                    command: item.command,
                    was_hovered: false,
                },
                Button,
                Node {
                    height: Val::Px(item_height),
                    justify_content: JustifyContent::FlexStart,
                    align_items: AlignItems::Center,
                    padding: UiRect::ZERO,
                    ..default()
                },
                BackgroundColor(Color::NONE),
            ))
            .with_children(|b| {
                b.spawn((
                    Text::new(resolved),
                    TextFont {
                        font: ui_font.clone(),
                        font_size: menu_tall,
                        font_smoothing: bevy::text::FontSmoothing::None,
                    },
                    TextColor(text_color),
                ));
            })
            .id();
        commands.entity(menu_root).add_child(btn);
    }

    // Bottom-left Counter-Strike clickable logo (`resource/game_menu.tga`, 207x32)
    if let Some(sp) = search_paths.as_deref()
        && let Some(logo_handle) = load_vgui_tga("resource/game_menu.tga", sp, &mut images)
    {
        let logo = commands
            .spawn((
                VguiGameMenuLogoButton,
                Button,
                ImageNode::new(logo_handle),
                Node {
                    width: Val::Px(207.0),
                    height: Val::Px(32.0),
                    margin: UiRect::top(Val::Px(8.0)),
                    ..default()
                },
            ))
            .id();
        commands.entity(menu_root).add_child(logo);
    }

    let _ = backdrop;
}

fn play_menu_sfx(
    commands: &mut Commands,
    rel: &str,
    sp: Option<&GameSearchPaths>,
    bank: Option<&mut GoldSrcAudioBank>,
    sources: Option<&mut Assets<AudioSource>>,
) {
    if let (Some(sp), Some(bank), Some(sources)) = (sp, bank, sources)
        && let Some(handle) = bank.get_or_load_sound(rel, &sp.dirs, sources)
    {
        commands.spawn((AudioPlayer::new(handle), PlaybackSettings::DESPAWN));
    }
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub fn update_game_menu_system(
    mut commands: Commands,
    keyboard: Res<ButtonInput<KeyCode>>,
    schemes: Res<VguiSchemes>,
    mut menu_state: ResMut<VguiGameMenuState>,
    mut console_opt: Option<ResMut<ConsoleOverlayState>>,
    buy_opt: Option<Res<crate::combat::buy::BuyMenuState>>,
    search_paths: Option<Res<GameSearchPaths>>,
    mut audio_bank: Option<ResMut<GoldSrcAudioBank>>,
    mut audio_sources: Option<ResMut<Assets<AudioSource>>>,
    mut vis_q: ParamSet<(
        Query<&mut Visibility, With<VguiGameMenuBackdrop>>,
        Query<(&mut Visibility, &mut Node), With<VguiGameMenuListRoot>>,
    )>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    mut btn_q: Query<(&Interaction, &mut VguiGameMenuButton, &Children)>,
    mut text_q: Query<&mut TextColor>,
    mut reset_events: EventWriter<crate::entity::RoundResetEvent>,
    mut exit_events: EventWriter<AppExit>,
) {
    let console_open = console_opt.as_ref().is_some_and(|c| c.open);
    let buy_open = buy_opt
        .as_ref()
        .is_some_and(|b| b.category != crate::combat::buy::BuyMenuCategory::Closed);
    if keyboard.just_pressed(KeyCode::Escape) && !buy_open {
        // CS 1.6 `CGameUI::HideGameUI()`: pressing Esc closes both GameMenu and Console together
        if menu_state.open || console_open {
            menu_state.open = false;
            if let Some(ref mut c) = console_opt {
                c.open = false;
            }
        } else {
            menu_state.open = true;
        }
    }

    let target_vis = if menu_state.open {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    for mut vis in &mut vis_q.p0() {
        if *vis != target_vis {
            *vis = target_vis;
        }
    }
    let (sw, _sh) = windows
        .get_single()
        .map_or((1024.0, 768.0), |w| (w.width(), w.height()));
    for (mut vis, mut node) in &mut vis_q.p1() {
        if *vis != target_vis {
            *vis = target_vis;
        }
        node.left = Val::Px(scale_x(15.0, sw));
        node.bottom = Val::Px(8.0);
    }

    if !menu_state.open {
        return;
    }

    let normal_col = schemes.tracker.color(
        "InGameDesktop/MenuColor",
        Color::srgba_u8(200, 200, 200, 255),
    );
    let armed_col = schemes.tracker.color(
        "InGameDesktop/ArmedMenuColor",
        Color::srgba_u8(255, 255, 255, 255),
    );
    let depressed_col = schemes.tracker.color(
        "InGameDesktop/DepressedMenuColor",
        Color::srgba_u8(192, 186, 80, 255),
    );

    for (interaction, mut item, children) in &mut btn_q {
        let col = match interaction {
            Interaction::Pressed => {
                play_menu_sfx(
                    &mut commands,
                    "UI/buttonclick.wav",
                    search_paths.as_deref(),
                    audio_bank.as_deref_mut(),
                    audio_sources.as_deref_mut(),
                );
                match item.command.as_str() {
                    "ResumeGame" => menu_state.open = false,
                    "Disconnect" | "OpenCreateMultiplayerGameDialog" => {
                        menu_state.open = false;
                        reset_events.send(crate::entity::RoundResetEvent);
                    }
                    "OpenOptionsDialog" | "OpenPlayerListDialog" | "OpenServerBrowser" => {
                        menu_state.open = false;
                        if let Some(ref mut c) = console_opt {
                            c.open = true;
                        }
                    }
                    "Quit" => {
                        exit_events.send(AppExit::Success);
                    }
                    _ => {}
                }
                depressed_col
            }
            Interaction::Hovered => {
                if !item.was_hovered {
                    item.was_hovered = true;
                    play_menu_sfx(
                        &mut commands,
                        "UI/buttonrollover.wav",
                        search_paths.as_deref(),
                        audio_bank.as_deref_mut(),
                        audio_sources.as_deref_mut(),
                    );
                }
                armed_col
            }
            Interaction::None => {
                item.was_hovered = false;
                normal_col
            }
        };
        for &child in children {
            if let Ok(mut tc) = text_q.get_mut(child)
                && tc.0 != col
            {
                tc.0 = col;
            }
        }
    }
}
