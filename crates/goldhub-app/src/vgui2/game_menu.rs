//! CS 1.6 `CBasePanel` / `CGameMenu` & `BackgroundLayout.txt` 1:1 VGUI2 implementation.
//!
//! Driven directly by `resource/GameMenu.res`, `resource/BackgroundLayout.txt`,
//! `resource/gameui_*.txt`, and `TrackerScheme.res` (`InGameDesktop` / `MainMenu`).

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use super::res_layout::{GameMenuItemSpec, load_background_layout, load_game_menu_res};
use super::scheme::{VguiSchemes, scale_x};
use super::vdf::{VguiLocalization, load_vgui_tga};
use crate::audio::{GameSearchPaths, GoldSrcAudioBank};
use crate::hud::text_channels::{ConsoleOverlayState, HudFontResources};

const CASCADE_STEP_SECS: f32 = 0.035;

#[derive(Component)]
pub struct VguiGameMenuBackdrop;

#[derive(Component)]
pub struct VguiGameMenuListRoot;

#[derive(Component)]
pub struct VguiSteamMenuListRoot;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuCascadeGroup {
    Left,
    Right,
}

#[derive(Component, Debug, Clone, Copy)]
pub struct VguiMenuCascadeItem {
    pub group: MenuCascadeGroup,
    pub order_from_bottom: usize,
}

#[derive(Component, Debug, Clone)]
pub struct VguiGameMenuButton {
    pub command: String,
    pub was_hovered: bool,
    pub was_pressed: bool,
}

#[derive(Component, Debug, Clone)]
pub struct VguiLogoButton {
    pub group: MenuCascadeGroup,
    pub normal_image: Handle<Image>,
    pub hover_image: Handle<Image>,
    pub was_hovered: bool,
    pub was_pressed: bool,
}

#[derive(Resource, Debug)]
pub struct VguiGameMenuState {
    pub open: bool,
    pub prev_console_open: bool,
    pub left_cascade_timer: f32,
    pub right_cascade_timer: f32,
}

impl Default for VguiGameMenuState {
    fn default() -> Self {
        Self {
            open: false,
            prev_console_open: false,
            left_cascade_timer: 10.0,
            right_cascade_timer: 10.0,
        }
    }
}

/// Spawns `GameMenu.res` bottom-left menu, bottom-right Steam/Servers menu, and backdrop.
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

    // Bottom-left GameMenu container (`BasePanel.cpp:808,821,857-859`: x = scale(15), bottom = 8px)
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

    let visible_items: Vec<GameMenuItemSpec> = items
        .into_iter()
        .filter(|it| !it.console_only && !it.not_multi)
        .collect();
    let total_left = visible_items.len();

    for (idx, item) in visible_items.into_iter().enumerate() {
        let order_from_bottom = total_left.saturating_sub(1 + idx);
        if item.label.is_empty() && item.command.is_empty() {
            let spacer = commands
                .spawn((
                    VguiMenuCascadeItem {
                        group: MenuCascadeGroup::Left,
                        order_from_bottom,
                    },
                    Node {
                        width: Val::Px(120.0),
                        height: Val::Px((item_height * 0.5).round()),
                        ..default()
                    },
                ))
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
                    was_pressed: false,
                },
                VguiMenuCascadeItem {
                    group: MenuCascadeGroup::Left,
                    order_from_bottom,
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

    // Bottom-left Counter-Strike clickable logo (`resource/game_menu.tga` & `game_menu_mouseover.tga`, 207x32)
    if let Some(sp) = search_paths.as_deref()
        && let Some(normal_handle) = load_vgui_tga("resource/game_menu.tga", sp, &mut images)
    {
        let hover_handle = load_vgui_tga("resource/game_menu_mouseover.tga", sp, &mut images)
            .unwrap_or_else(|| normal_handle.clone());
        let logo = commands
            .spawn((
                VguiLogoButton {
                    group: MenuCascadeGroup::Left,
                    normal_image: normal_handle.clone(),
                    hover_image: hover_handle,
                    was_hovered: false,
                    was_pressed: false,
                },
                Button,
                ImageNode::new(normal_handle),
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

    // Bottom-right Steam & Servers panel (`BasePanel.cpp`: "Серверы" above `steam_menu.tga`)
    let steam_root = commands
        .spawn((
            VguiSteamMenuListRoot,
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(scale_x(15.0, 1024.0)),
                bottom: Val::Px(8.0),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::FlexEnd,
                ..default()
            },
            GlobalZIndex(89),
            Visibility::Hidden,
        ))
        .id();

    let servers_label = {
        let s = loc.resolve("#GameUI_GameMenu_Servers");
        if s == "#GameUI_GameMenu_Servers" {
            "Серверы".to_string()
        } else {
            s.to_string()
        }
    };
    let servers_btn = commands
        .spawn((
            VguiGameMenuButton {
                command: "OpenServerBrowser".to_string(),
                was_hovered: false,
                was_pressed: false,
            },
            VguiMenuCascadeItem {
                group: MenuCascadeGroup::Right,
                order_from_bottom: 0,
            },
            Button,
            Node {
                height: Val::Px(item_height),
                justify_content: JustifyContent::FlexEnd,
                align_items: AlignItems::Center,
                padding: UiRect::ZERO,
                ..default()
            },
            BackgroundColor(Color::NONE),
        ))
        .with_children(|b| {
            b.spawn((
                Text::new(servers_label),
                TextFont {
                    font: ui_font,
                    font_size: menu_tall,
                    font_smoothing: bevy::text::FontSmoothing::None,
                },
                TextColor(text_color),
            ));
        })
        .id();
    commands.entity(steam_root).add_child(servers_btn);

    if let Some(sp) = search_paths.as_deref()
        && let Some(steam_normal) = load_vgui_tga("resource/steam_menu.tga", sp, &mut images)
    {
        let steam_hover = load_vgui_tga("resource/steam_menu_mouseover.tga", sp, &mut images)
            .unwrap_or_else(|| steam_normal.clone());
        let steam_logo = commands
            .spawn((
                VguiLogoButton {
                    group: MenuCascadeGroup::Right,
                    normal_image: steam_normal.clone(),
                    hover_image: steam_hover,
                    was_hovered: false,
                    was_pressed: false,
                },
                Button,
                ImageNode::new(steam_normal),
                Node {
                    width: Val::Px(196.0),
                    height: Val::Px(32.0),
                    margin: UiRect::top(Val::Px(8.0)),
                    ..default()
                },
            ))
            .id();
        commands.entity(steam_root).add_child(steam_logo);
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

#[derive(SystemParam)]
pub struct GameMenuUiQueries<'w, 's> {
    pub btn_q: Query<
        'w,
        's,
        (
            &'static Interaction,
            &'static mut VguiGameMenuButton,
            &'static Children,
        ),
    >,
    pub logo_q: Query<
        'w,
        's,
        (
            &'static Interaction,
            &'static mut VguiLogoButton,
            &'static mut ImageNode,
        ),
    >,
    pub cascade_q: Query<
        'w,
        's,
        (&'static VguiMenuCascadeItem, &'static mut Visibility),
        (
            Without<VguiGameMenuBackdrop>,
            Without<VguiGameMenuListRoot>,
            Without<VguiSteamMenuListRoot>,
        ),
    >,
    pub text_q: Query<'w, 's, &'static mut TextColor>,
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub fn update_game_menu_system(
    mut commands: Commands,
    time: Res<Time>,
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
        Query<(&mut Visibility, &mut Node), With<VguiSteamMenuListRoot>>,
    )>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    mut ui: GameMenuUiQueries,
    mut reset_events: EventWriter<crate::entity::RoundResetEvent>,
    mut exit_events: EventWriter<AppExit>,
) {
    let console_open = console_opt.as_ref().is_some_and(|c| c.open);
    // CS 1.6 `CGameConsole::Activate()`: opening console with `~` also activates GameUI (`Esc` screen).
    if console_open && !menu_state.prev_console_open && !menu_state.open {
        menu_state.open = true;
        menu_state.left_cascade_timer = 0.0;
        menu_state.right_cascade_timer = 0.0;
    }
    menu_state.prev_console_open = console_open;

    let buy_open = buy_opt
        .as_ref()
        .is_some_and(|b| b.category != crate::combat::buy::BuyMenuCategory::Closed);
    if keyboard.just_pressed(KeyCode::Escape) && !buy_open {
        // CS 1.6 `CGameUI::HideGameUI()`: pressing Esc closes both GameMenu and Console together.
        if menu_state.open || console_open {
            menu_state.open = false;
            if let Some(ref mut c) = console_opt {
                c.open = false;
            }
        } else {
            menu_state.open = true;
            menu_state.left_cascade_timer = 0.0;
            menu_state.right_cascade_timer = 0.0;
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
    let side_margin = scale_x(15.0, sw);
    for (mut vis, mut node) in &mut vis_q.p1() {
        if *vis != target_vis {
            *vis = target_vis;
        }
        node.left = Val::Px(side_margin);
        node.bottom = Val::Px(8.0);
    }
    for (mut vis, mut node) in &mut vis_q.p2() {
        if *vis != target_vis {
            *vis = target_vis;
        }
        node.right = Val::Px(side_margin);
        node.bottom = Val::Px(8.0);
    }

    if !menu_state.open {
        return;
    }

    let dt = time.delta_secs();
    menu_state.left_cascade_timer = (menu_state.left_cascade_timer + dt).min(10.0);
    menu_state.right_cascade_timer = (menu_state.right_cascade_timer + dt).min(10.0);

    // Update bottom-up cascade visibility for menu items above Counter-Strike / Steam logos
    for (item, mut vis) in &mut ui.cascade_q {
        let timer = match item.group {
            MenuCascadeGroup::Left => menu_state.left_cascade_timer,
            MenuCascadeGroup::Right => menu_state.right_cascade_timer,
        };
        let threshold = item.order_from_bottom as f32 * CASCADE_STEP_SECS;
        let next = if timer >= threshold {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *vis != next {
            *vis = next;
        }
    }

    // Handle Counter-Strike & Steam logo buttons (hover -> white mouseover texture + SFX, press -> cascade)
    for (interaction, mut logo, mut img_node) in &mut ui.logo_q {
        match interaction {
            Interaction::Pressed => {
                if img_node.image != logo.hover_image {
                    img_node.image = logo.hover_image.clone();
                }
                if !logo.was_pressed {
                    logo.was_pressed = true;
                    play_menu_sfx(
                        &mut commands,
                        "UI/buttonclick.wav",
                        search_paths.as_deref(),
                        audio_bank.as_deref_mut(),
                        audio_sources.as_deref_mut(),
                    );
                    match logo.group {
                        MenuCascadeGroup::Left => menu_state.left_cascade_timer = 0.0,
                        MenuCascadeGroup::Right => menu_state.right_cascade_timer = 0.0,
                    }
                }
            }
            Interaction::Hovered => {
                logo.was_pressed = false;
                if img_node.image != logo.hover_image {
                    img_node.image = logo.hover_image.clone();
                }
                if !logo.was_hovered {
                    logo.was_hovered = true;
                    play_menu_sfx(
                        &mut commands,
                        "UI/buttonrollover.wav",
                        search_paths.as_deref(),
                        audio_bank.as_deref_mut(),
                        audio_sources.as_deref_mut(),
                    );
                }
            }
            Interaction::None => {
                logo.was_hovered = false;
                logo.was_pressed = false;
                if img_node.image != logo.normal_image {
                    img_node.image = logo.normal_image.clone();
                }
            }
        }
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

    for (interaction, mut item, children) in &mut ui.btn_q {
        let col = match interaction {
            Interaction::Pressed => {
                if !item.was_pressed {
                    item.was_pressed = true;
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
                            if let Some(ref mut c) = console_opt {
                                c.open = true;
                            }
                        }
                        "Quit" => {
                            exit_events.send(AppExit::Success);
                        }
                        _ => {}
                    }
                }
                depressed_col
            }
            Interaction::Hovered => {
                item.was_pressed = false;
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
                item.was_pressed = false;
                normal_col
            }
        };
        for &child in children {
            if let Ok(mut tc) = ui.text_q.get_mut(child)
                && tc.0 != col
            {
                tc.0 = col;
            }
        }
    }
}
