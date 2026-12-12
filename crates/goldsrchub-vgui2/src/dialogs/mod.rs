//! CS 1.6 GameUI floating VGUI2 dialogs:
//! `OptionsDialog`, `CreateMultiplayerGameDialog`, `ServerBrowserDialog`, and `PlayerListDialog`.

use std::collections::HashSet;

use bevy::prelude::*;

use crate::contracts::{
    BindChangeEvent, LiveCvarView, LoadMapRequestEvent, VguiAudioEvent, VguiDialogState,
    VguiFontResources, VguiMatchViewModel, VguiSearchPaths,
};
use crate::scheme::VguiSchemes;
use crate::{
    VguiCloseButton, VguiCloseIconSlot, VguiDraggableWindow, VguiResizeHandle, VguiResizerIconSlot,
    VguiSteamIconSlot, VguiTitleBar, VguiWindowKind, spawn_vgui_bevel_borders,
};

mod create_game;
mod options;
mod player_list;
mod server_browser;

pub use create_game::{VguiCreateGameBodyText, VguiCreateGameDialogRoot};
pub use options::{KeyBindRowState, OptionsTab, VguiOptionsBodyText, VguiOptionsDialogRoot};
pub use player_list::{VguiPlayerListBodyText, VguiPlayerListDialogRoot};
pub use server_browser::{
    ServerBrowserTab, ServerEntry, VguiServerBrowserBodyText, VguiServerBrowserDialogRoot,
};

use options::default_cs16_bind_rows;
use server_browser::default_sample_servers;

#[derive(Resource, Debug, Clone)]
pub struct VguiDialogsModel {
    // Options
    pub options_tab: OptionsTab,
    pub key_binds: Vec<KeyBindRowState>,
    pub capturing_bind_idx: Option<usize>,
    // Create Game
    pub available_maps: Vec<String>,
    pub selected_map_idx: usize,
    pub create_hostname: String,
    pub create_max_players: u8,
    pub create_password: String,
    pub create_sv_lan: bool,
    // Server Browser
    pub browser_tab: ServerBrowserTab,
    pub browser_servers: Vec<ServerEntry>,
    pub selected_server_idx: Option<usize>,
    pub filter_non_empty: bool,
    // Player List
    pub muted_player_ids: HashSet<u32>,
}

impl Default for VguiDialogsModel {
    fn default() -> Self {
        Self {
            options_tab: OptionsTab::Keyboard,
            key_binds: default_cs16_bind_rows(),
            capturing_bind_idx: None,
            available_maps: vec![
                "de_dust2".to_string(),
                "de_inferno".to_string(),
                "de_nuke".to_string(),
                "cs_office".to_string(),
                "cs_assault".to_string(),
            ],
            selected_map_idx: 0,
            create_hostname: "Counter-Strike 1.6 Server".to_string(),
            create_max_players: 16,
            create_password: String::new(),
            create_sv_lan: true,
            browser_tab: ServerBrowserTab::Internet,
            browser_servers: default_sample_servers(),
            selected_server_idx: Some(0),
            filter_non_empty: false,
            muted_player_ids: HashSet::new(),
        }
    }
}

#[derive(Component, Debug, Clone)]
pub enum DialogButtonAction {
    // Options
    SelectOptionsTab(OptionsTab),
    RebindNextAction,
    SensitivityDelta(f32),
    ToggleRawInput,
    ToggleMouseFilter,
    CycleResolution,
    ToggleFullscreen,
    GammaDelta(f32),
    VolumeDelta(f32),
    MusicVolumeDelta(f32),
    ToggleRightHand,
    CycleCrosshairSize,
    ToggleCrosshairTranslucent,
    CloseOptions,
    // Create Game
    PrevMap,
    NextMap,
    MaxPlayersDelta(i8),
    ToggleLan,
    StartNewGame,
    CancelCreateGame,
    // Server Browser
    SelectBrowserTab(ServerBrowserTab),
    RefreshServers,
    ToggleFilterNonEmpty,
    ConnectSelectedServer,
    CloseServerBrowser,
    // Player List
    ToggleMuteFirstPlayer,
    ClosePlayerList,
}

#[derive(Component, Debug, Clone)]
pub struct VguiDialogButton {
    pub action: DialogButtonAction,
    pub was_pressed: bool,
}

/// Scans `VguiSearchPaths` for `maps/*.bsp` files.
#[must_use]
pub fn scan_vfs_maps(search_paths: &VguiSearchPaths) -> Vec<String> {
    let mut maps = HashSet::new();
    for dir in &search_paths.0 {
        let maps_dir = dir.join("maps");
        if let Ok(entries) = std::fs::read_dir(maps_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("bsp"))
                    && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
                {
                    maps.insert(stem.to_string());
                }
            }
        }
    }
    let mut sorted: Vec<String> = maps.into_iter().collect();
    sorted.sort();
    sorted
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn spawn_vgui_dialog_shell(
    commands: &mut Commands,
    schemes: &VguiSchemes,
    font: Handle<Font>,
    kind: VguiWindowKind,
    title: &str,
    pos: Vec2,
    size: Vec2,
    min_size: Vec2,
    z_index: i32,
) -> (Entity, Entity) {
    let tracker = &schemes.tracker;
    let win_bg = tracker.color("WindowBgColor", Color::srgba_u8(62, 70, 55, 255));
    let ctrl_bg = tracker.color("ControlBG", Color::srgba_u8(76, 88, 68, 255));
    let bright = tracker.color("BorderBright", Color::srgba_u8(136, 145, 128, 255));
    let dark = tracker.color("BorderDark", Color::srgba_u8(40, 46, 34, 255));
    let title_col = tracker.color("TitleTextColor", Color::srgba_u8(216, 222, 211, 255));

    let root = commands
        .spawn((
            kind,
            VguiDraggableWindow {
                min_size,
                ..default()
            },
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(pos.x),
                top: Val::Px(pos.y),
                width: Val::Px(size.x),
                height: Val::Px(size.y),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(Val::Px(8.0)),
                row_gap: Val::Px(6.0),
                ..default()
            },
            BackgroundColor(ctrl_bg),
            GlobalZIndex(z_index),
            Visibility::Hidden,
        ))
        .id();

    let mut body_slot = Entity::PLACEHOLDER;

    commands.entity(root).with_children(|win| {
        spawn_vgui_bevel_borders(win, bright, dark);

        // Title bar
        win.spawn((
            VguiTitleBar { window: root },
            Button,
            Node {
                width: Val::Percent(100.0),
                height: Val::Px(24.0),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::SpaceBetween,
                padding: UiRect::horizontal(Val::Px(4.0)),
                ..default()
            },
            BackgroundColor(Color::NONE),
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
                    VguiSteamIconSlot,
                    ImageNode::default(),
                    Node {
                        width: Val::Px(14.0),
                        height: Val::Px(14.0),
                        ..default()
                    },
                    Visibility::Hidden,
                ));
                left.spawn((
                    Text::new(title),
                    TextFont {
                        font: font.clone(),
                        font_size: 13.0,
                        font_smoothing: bevy::text::FontSmoothing::None,
                    },
                    TextColor(title_col),
                ));
            });

            bar.spawn((
                VguiCloseButton { window: root, kind },
                Button,
                Node {
                    width: Val::Px(18.0),
                    height: Val::Px(18.0),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..default()
                },
                BackgroundColor(ctrl_bg),
            ))
            .with_children(|btn| {
                spawn_vgui_bevel_borders(btn, bright, dark);
                btn.spawn((
                    VguiCloseIconSlot,
                    ImageNode::default(),
                    Node {
                        width: Val::Px(12.0),
                        height: Val::Px(12.0),
                        ..default()
                    },
                    Visibility::Hidden,
                ));
            });
        });

        // Inner body container (inset border)
        body_slot = win
            .spawn((
                Node {
                    width: Val::Percent(100.0),
                    flex_grow: 1.0,
                    flex_direction: FlexDirection::Column,
                    padding: UiRect::all(Val::Px(8.0)),
                    row_gap: Val::Px(6.0),
                    ..default()
                },
                BackgroundColor(win_bg),
            ))
            .with_children(|body| {
                spawn_vgui_bevel_borders(body, dark, bright);
            })
            .id();

        // Bottom-right resize grip
        win.spawn((
            VguiResizeHandle { window: root },
            Button,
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
            BackgroundColor(Color::NONE),
            ZIndex(3),
        ))
        .with_children(|grip| {
            grip.spawn((
                VguiResizerIconSlot,
                ImageNode::default(),
                Node {
                    width: Val::Px(12.0),
                    height: Val::Px(12.0),
                    ..default()
                },
                Visibility::Hidden,
            ));
        });
    });

    (root, body_slot)
}

pub(super) fn spawn_dialog_button(
    parent: &mut ChildBuilder,
    schemes: &VguiSchemes,
    font: Handle<Font>,
    label: &str,
    action: DialogButtonAction,
) {
    let tracker = &schemes.tracker;
    let ctrl_bg = tracker.color("ControlBG", Color::srgba_u8(76, 88, 68, 255));
    let bright = tracker.color("BorderBright", Color::srgba_u8(136, 145, 128, 255));
    let dark = tracker.color("BorderDark", Color::srgba_u8(40, 46, 34, 255));
    let text_col = tracker.color("LabelTextColor", Color::srgba_u8(216, 222, 211, 255));

    parent
        .spawn((
            VguiDialogButton {
                action,
                was_pressed: false,
            },
            Button,
            Node {
                padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(ctrl_bg),
        ))
        .with_children(|btn| {
            spawn_vgui_bevel_borders(btn, bright, dark);
            btn.spawn((
                Text::new(label),
                TextFont {
                    font,
                    font_size: 12.0,
                    font_smoothing: bevy::text::FontSmoothing::None,
                },
                TextColor(text_col),
            ));
        });
}

pub fn spawn_vgui_dialogs_system(
    mut commands: Commands,
    schemes: Res<VguiSchemes>,
    fonts_opt: Option<Res<VguiFontResources>>,
    search_paths: Option<Res<VguiSearchPaths>>,
) {
    let font = fonts_opt
        .as_ref()
        .map_or_else(Handle::default, |f| f.regular.clone());
    let text_col = schemes
        .tracker
        .color("LabelTextColor", Color::srgba_u8(216, 222, 211, 255));

    let mut model = VguiDialogsModel::default();
    if let Some(sp) = search_paths.as_deref() {
        let scanned = scan_vfs_maps(sp);
        if !scanned.is_empty() {
            model.available_maps = scanned;
        }
    }
    commands.insert_resource(model);

    options::spawn_options_dialog(&mut commands, &schemes, font.clone(), text_col);
    create_game::spawn_create_game_dialog(&mut commands, &schemes, font.clone(), text_col);
    server_browser::spawn_server_browser_dialog(&mut commands, &schemes, font.clone(), text_col);
    player_list::spawn_player_list_dialog(&mut commands, &schemes, font, text_col);
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub fn update_vgui_dialogs_system(
    keyboard: Res<ButtonInput<KeyCode>>,
    schemes: Res<VguiSchemes>,
    mut dialogs: ResMut<VguiDialogState>,
    mut model: ResMut<VguiDialogsModel>,
    mut cvars: ResMut<LiveCvarView>,
    match_vm: Res<VguiMatchViewModel>,
    mut bind_events: EventWriter<BindChangeEvent>,
    mut map_events: EventWriter<LoadMapRequestEvent>,
    mut audio_events: EventWriter<VguiAudioEvent>,
    mut vis_sets: ParamSet<(
        Query<&mut Visibility, With<VguiOptionsDialogRoot>>,
        Query<&mut Visibility, With<VguiCreateGameDialogRoot>>,
        Query<&mut Visibility, With<VguiServerBrowserDialogRoot>>,
        Query<&mut Visibility, With<VguiPlayerListDialogRoot>>,
    )>,
    mut text_sets: ParamSet<(
        Query<&mut Text, With<VguiOptionsBodyText>>,
        Query<&mut Text, With<VguiCreateGameBodyText>>,
        Query<&mut Text, With<VguiServerBrowserBodyText>>,
        Query<&mut Text, With<VguiPlayerListBodyText>>,
    )>,
    mut btn_q: Query<(&Interaction, &mut VguiDialogButton, &mut BackgroundColor)>,
) {
    fn set_vis<F: bevy::ecs::query::QueryFilter>(q: &mut Query<&mut Visibility, F>, open: bool) {
        let target = if open {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        for mut v in q.iter_mut() {
            if *v != target {
                *v = target;
            }
        }
    }

    let ctrl_bg = schemes
        .tracker
        .color("ControlBG", Color::srgba_u8(76, 88, 68, 255));
    let armed_bg = schemes
        .tracker
        .color("ControlDarkBG", Color::srgba_u8(90, 106, 80, 255));
    let dark_bg = schemes
        .tracker
        .color("WindowBgColor", Color::srgba_u8(62, 70, 55, 255));

    set_vis(&mut vis_sets.p0(), dialogs.options_open);
    set_vis(&mut vis_sets.p1(), dialogs.create_game_open);
    set_vis(&mut vis_sets.p2(), dialogs.server_browser_open);
    set_vis(&mut vis_sets.p3(), dialogs.player_list_open);

    if !dialogs.any_open() {
        model.capturing_bind_idx = None;
        return;
    }

    // Handle key capture for OptionsDialog Keyboard rebinding
    if dialogs.options_open
        && let Some(idx) = model.capturing_bind_idx
        && let Some(key) = keyboard.get_just_pressed().next().copied()
    {
        if key != KeyCode::Escape {
            let key_name = format!("{key:?}").replace("Key", "").replace("Digit", "");
            if let Some(row) = model.key_binds.get_mut(idx) {
                row.trigger.clone_from(&key_name);
                bind_events.send(BindChangeEvent {
                    context: row.context.clone(),
                    action: row.action.clone(),
                    trigger: key_name,
                });
            }
        }
        model.capturing_bind_idx = None;
    }

    // Button interactions
    for (interaction, mut btn, mut bg) in &mut btn_q {
        match interaction {
            Interaction::Pressed => {
                bg.0 = dark_bg;
                if !btn.was_pressed {
                    btn.was_pressed = true;
                    audio_events.send(VguiAudioEvent {
                        sound_path: "UI/buttonclick.wav".to_string(),
                    });
                    let rem = options::handle_options_action(
                        btn.action.clone(),
                        &mut model,
                        &mut cvars,
                        &mut dialogs,
                    );
                    let rem = rem.and_then(|a| {
                        create_game::handle_create_game_action(
                            a,
                            &mut model,
                            &mut dialogs,
                            &mut map_events,
                        )
                    });
                    let rem = rem.and_then(|a| {
                        server_browser::handle_server_browser_action(
                            a,
                            &mut model,
                            &mut dialogs,
                            &mut map_events,
                        )
                    });
                    if let Some(a) = rem {
                        let _ = player_list::handle_player_list_action(
                            a,
                            &mut model,
                            &mut dialogs,
                            &match_vm,
                        );
                    }
                }
            }
            Interaction::Hovered => {
                btn.was_pressed = false;
                bg.0 = armed_bg;
            }
            Interaction::None => {
                btn.was_pressed = false;
                bg.0 = ctrl_bg;
            }
        }
    }

    if dialogs.options_open {
        let body = options::format_options_body(&model, &cvars);
        for mut txt in &mut text_sets.p0() {
            if **txt != body {
                (**txt).clone_from(&body);
            }
        }
    }

    if dialogs.create_game_open {
        let body = create_game::format_create_game_body(&model);
        for mut txt in &mut text_sets.p1() {
            if **txt != body {
                (**txt).clone_from(&body);
            }
        }
    }

    if dialogs.server_browser_open {
        let body = server_browser::format_server_browser_body(&model);
        for mut txt in &mut text_sets.p2() {
            if **txt != body {
                (**txt).clone_from(&body);
            }
        }
    }

    if dialogs.player_list_open {
        let body = player_list::format_player_list_body(&model, &match_vm);
        for mut txt in &mut text_sets.p3() {
            if **txt != body {
                (**txt).clone_from(&body);
            }
        }
    }
}
