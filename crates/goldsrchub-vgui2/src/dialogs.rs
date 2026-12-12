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
use goldsrc_game_cstrike::CsTeam;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OptionsTab {
    #[default]
    Keyboard,
    Mouse,
    Audio,
    Video,
    Multiplayer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ServerBrowserTab {
    #[default]
    Internet,
    Favorites,
    History,
    Spectate,
    Lan,
    Friends,
}

#[derive(Debug, Clone)]
pub struct KeyBindRowState {
    pub context: String,
    pub action: String,
    pub label: &'static str,
    pub trigger: String,
}

#[derive(Debug, Clone)]
pub struct ServerEntry {
    pub name: String,
    pub game: String,
    pub players: String,
    pub map: String,
    pub ping: u32,
    pub address: String,
}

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

fn default_cs16_bind_rows() -> Vec<KeyBindRowState> {
    vec![
        KeyBindRowState {
            context: "in_game".into(),
            action: "+forward".into(),
            label: "Move Forward",
            trigger: "W".into(),
        },
        KeyBindRowState {
            context: "in_game".into(),
            action: "+back".into(),
            label: "Move Backward",
            trigger: "S".into(),
        },
        KeyBindRowState {
            context: "in_game".into(),
            action: "+moveleft".into(),
            label: "Strafe Left",
            trigger: "A".into(),
        },
        KeyBindRowState {
            context: "in_game".into(),
            action: "+moveright".into(),
            label: "Strafe Right",
            trigger: "D".into(),
        },
        KeyBindRowState {
            context: "in_game".into(),
            action: "+jump".into(),
            label: "Jump",
            trigger: "Space".into(),
        },
        KeyBindRowState {
            context: "in_game".into(),
            action: "+duck".into(),
            label: "Duck",
            trigger: "ControlLeft".into(),
        },
        KeyBindRowState {
            context: "in_game".into(),
            action: "+attack".into(),
            label: "Primary Fire",
            trigger: "Mouse1".into(),
        },
        KeyBindRowState {
            context: "in_game".into(),
            action: "+attack2".into(),
            label: "Secondary Fire",
            trigger: "Mouse2".into(),
        },
        KeyBindRowState {
            context: "in_game".into(),
            action: "+reload".into(),
            label: "Reload",
            trigger: "R".into(),
        },
        KeyBindRowState {
            context: "in_game".into(),
            action: "+use".into(),
            label: "Use Item",
            trigger: "E".into(),
        },
        KeyBindRowState {
            context: "in_game".into(),
            action: "drop".into(),
            label: "Drop Weapon",
            trigger: "G".into(),
        },
        KeyBindRowState {
            context: "in_game".into(),
            action: "buy".into(),
            label: "Buy Menu",
            trigger: "B".into(),
        },
        KeyBindRowState {
            context: "in_game".into(),
            action: "chooseteam".into(),
            label: "Choose Team",
            trigger: "M".into(),
        },
        KeyBindRowState {
            context: "in_game".into(),
            action: "+showscores".into(),
            label: "Scoreboard",
            trigger: "Tab".into(),
        },
    ]
}

fn default_sample_servers() -> Vec<ServerEntry> {
    vec![
        ServerEntry {
            name: "Local Listen Server (de_dust2)".into(),
            game: "Counter-Strike".into(),
            players: "1/16".into(),
            map: "de_dust2".into(),
            ping: 5,
            address: "127.0.0.1:27015".into(),
        },
        ServerEntry {
            name: "GoldSrcHub Public Classic".into(),
            game: "Counter-Strike".into(),
            players: "12/24".into(),
            map: "de_inferno".into(),
            ping: 28,
            address: "127.0.0.1:27016".into(),
        },
    ]
}

#[derive(Component)]
pub struct VguiOptionsDialogRoot;
#[derive(Component)]
pub struct VguiCreateGameDialogRoot;
#[derive(Component)]
pub struct VguiServerBrowserDialogRoot;
#[derive(Component)]
pub struct VguiPlayerListDialogRoot;

#[derive(Component)]
pub struct VguiOptionsBodyText;
#[derive(Component)]
pub struct VguiCreateGameBodyText;
#[derive(Component)]
pub struct VguiServerBrowserBodyText;
#[derive(Component)]
pub struct VguiPlayerListBodyText;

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
fn spawn_vgui_dialog_shell(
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

fn spawn_dialog_button(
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

#[allow(clippy::too_many_lines)]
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

    // 1. OptionsDialog
    let (opt_root, opt_body) = spawn_vgui_dialog_shell(
        &mut commands,
        &schemes,
        font.clone(),
        VguiWindowKind::Options,
        "Options",
        Vec2::new(140.0, 90.0),
        Vec2::new(520.0, 400.0),
        Vec2::new(400.0, 300.0),
        94,
    );
    commands.entity(opt_root).insert(VguiOptionsDialogRoot);
    commands.entity(opt_body).with_children(|body| {
        body.spawn(Node {
            flex_direction: FlexDirection::Row,
            column_gap: Val::Px(4.0),
            ..default()
        })
        .with_children(|tabs| {
            spawn_dialog_button(
                tabs,
                &schemes,
                font.clone(),
                "Keyboard",
                DialogButtonAction::SelectOptionsTab(OptionsTab::Keyboard),
            );
            spawn_dialog_button(
                tabs,
                &schemes,
                font.clone(),
                "Mouse",
                DialogButtonAction::SelectOptionsTab(OptionsTab::Mouse),
            );
            spawn_dialog_button(
                tabs,
                &schemes,
                font.clone(),
                "Audio",
                DialogButtonAction::SelectOptionsTab(OptionsTab::Audio),
            );
            spawn_dialog_button(
                tabs,
                &schemes,
                font.clone(),
                "Video",
                DialogButtonAction::SelectOptionsTab(OptionsTab::Video),
            );
            spawn_dialog_button(
                tabs,
                &schemes,
                font.clone(),
                "Multiplayer",
                DialogButtonAction::SelectOptionsTab(OptionsTab::Multiplayer),
            );
        });

        body.spawn((
            VguiOptionsBodyText,
            Text::new(""),
            TextFont {
                font: font.clone(),
                font_size: 12.0,
                font_smoothing: bevy::text::FontSmoothing::None,
            },
            TextColor(text_col),
            Node {
                flex_grow: 1.0,
                ..default()
            },
        ));

        body.spawn(Node {
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::Wrap,
            column_gap: Val::Px(4.0),
            row_gap: Val::Px(4.0),
            ..default()
        })
        .with_children(|row| {
            spawn_dialog_button(
                row,
                &schemes,
                font.clone(),
                "Rebind...",
                DialogButtonAction::RebindNextAction,
            );
            spawn_dialog_button(
                row,
                &schemes,
                font.clone(),
                "Sens -",
                DialogButtonAction::SensitivityDelta(-0.5),
            );
            spawn_dialog_button(
                row,
                &schemes,
                font.clone(),
                "Sens +",
                DialogButtonAction::SensitivityDelta(0.5),
            );
            spawn_dialog_button(
                row,
                &schemes,
                font.clone(),
                "RawInput",
                DialogButtonAction::ToggleRawInput,
            );
            spawn_dialog_button(
                row,
                &schemes,
                font.clone(),
                "Vol -",
                DialogButtonAction::VolumeDelta(-0.1),
            );
            spawn_dialog_button(
                row,
                &schemes,
                font.clone(),
                "Vol +",
                DialogButtonAction::VolumeDelta(0.1),
            );
            spawn_dialog_button(
                row,
                &schemes,
                font.clone(),
                "Res",
                DialogButtonAction::CycleResolution,
            );
            spawn_dialog_button(
                row,
                &schemes,
                font.clone(),
                "Fullscreen",
                DialogButtonAction::ToggleFullscreen,
            );
            spawn_dialog_button(
                row,
                &schemes,
                font.clone(),
                "RightHand",
                DialogButtonAction::ToggleRightHand,
            );
            spawn_dialog_button(
                row,
                &schemes,
                font.clone(),
                "OK",
                DialogButtonAction::CloseOptions,
            );
        });
    });

    // 2. CreateMultiplayerGameDialog
    let (cg_root, cg_body) = spawn_vgui_dialog_shell(
        &mut commands,
        &schemes,
        font.clone(),
        VguiWindowKind::CreateGame,
        "Create Multiplayer Game",
        Vec2::new(180.0, 120.0),
        Vec2::new(420.0, 310.0),
        Vec2::new(340.0, 260.0),
        95,
    );
    commands.entity(cg_root).insert(VguiCreateGameDialogRoot);
    commands.entity(cg_body).with_children(|body| {
        body.spawn((
            VguiCreateGameBodyText,
            Text::new(""),
            TextFont {
                font: font.clone(),
                font_size: 13.0,
                font_smoothing: bevy::text::FontSmoothing::None,
            },
            TextColor(text_col),
            Node {
                flex_grow: 1.0,
                ..default()
            },
        ));
        body.spawn(Node {
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::Wrap,
            column_gap: Val::Px(6.0),
            row_gap: Val::Px(4.0),
            ..default()
        })
        .with_children(|row| {
            spawn_dialog_button(
                row,
                &schemes,
                font.clone(),
                "< Prev Map",
                DialogButtonAction::PrevMap,
            );
            spawn_dialog_button(
                row,
                &schemes,
                font.clone(),
                "Next Map >",
                DialogButtonAction::NextMap,
            );
            spawn_dialog_button(
                row,
                &schemes,
                font.clone(),
                "Players -",
                DialogButtonAction::MaxPlayersDelta(-2),
            );
            spawn_dialog_button(
                row,
                &schemes,
                font.clone(),
                "Players +",
                DialogButtonAction::MaxPlayersDelta(2),
            );
            spawn_dialog_button(
                row,
                &schemes,
                font.clone(),
                "Toggle LAN",
                DialogButtonAction::ToggleLan,
            );
            spawn_dialog_button(
                row,
                &schemes,
                font.clone(),
                "Start",
                DialogButtonAction::StartNewGame,
            );
            spawn_dialog_button(
                row,
                &schemes,
                font.clone(),
                "Cancel",
                DialogButtonAction::CancelCreateGame,
            );
        });
    });

    // 3. ServerBrowserDialog
    let (sb_root, sb_body) = spawn_vgui_dialog_shell(
        &mut commands,
        &schemes,
        font.clone(),
        VguiWindowKind::ServerBrowser,
        "Servers",
        Vec2::new(110.0, 80.0),
        Vec2::new(580.0, 390.0),
        Vec2::new(440.0, 280.0),
        96,
    );
    commands.entity(sb_root).insert(VguiServerBrowserDialogRoot);
    commands.entity(sb_body).with_children(|body| {
        body.spawn(Node {
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::Wrap,
            column_gap: Val::Px(4.0),
            ..default()
        })
        .with_children(|tabs| {
            spawn_dialog_button(
                tabs,
                &schemes,
                font.clone(),
                "Internet",
                DialogButtonAction::SelectBrowserTab(ServerBrowserTab::Internet),
            );
            spawn_dialog_button(
                tabs,
                &schemes,
                font.clone(),
                "Favorites",
                DialogButtonAction::SelectBrowserTab(ServerBrowserTab::Favorites),
            );
            spawn_dialog_button(
                tabs,
                &schemes,
                font.clone(),
                "History",
                DialogButtonAction::SelectBrowserTab(ServerBrowserTab::History),
            );
            spawn_dialog_button(
                tabs,
                &schemes,
                font.clone(),
                "Spectate",
                DialogButtonAction::SelectBrowserTab(ServerBrowserTab::Spectate),
            );
            spawn_dialog_button(
                tabs,
                &schemes,
                font.clone(),
                "LAN",
                DialogButtonAction::SelectBrowserTab(ServerBrowserTab::Lan),
            );
            spawn_dialog_button(
                tabs,
                &schemes,
                font.clone(),
                "Friends",
                DialogButtonAction::SelectBrowserTab(ServerBrowserTab::Friends),
            );
        });

        body.spawn((
            VguiServerBrowserBodyText,
            Text::new(""),
            TextFont {
                font: font.clone(),
                font_size: 12.0,
                font_smoothing: bevy::text::FontSmoothing::None,
            },
            TextColor(text_col),
            Node {
                flex_grow: 1.0,
                ..default()
            },
        ));

        body.spawn(Node {
            flex_direction: FlexDirection::Row,
            column_gap: Val::Px(6.0),
            ..default()
        })
        .with_children(|row| {
            spawn_dialog_button(
                row,
                &schemes,
                font.clone(),
                "Refresh",
                DialogButtonAction::RefreshServers,
            );
            spawn_dialog_button(
                row,
                &schemes,
                font.clone(),
                "Filters",
                DialogButtonAction::ToggleFilterNonEmpty,
            );
            spawn_dialog_button(
                row,
                &schemes,
                font.clone(),
                "Connect",
                DialogButtonAction::ConnectSelectedServer,
            );
            spawn_dialog_button(
                row,
                &schemes,
                font.clone(),
                "Close",
                DialogButtonAction::CloseServerBrowser,
            );
        });
    });

    // 4. PlayerListDialog ("Текущие игроки")
    let (pl_root, pl_body) = spawn_vgui_dialog_shell(
        &mut commands,
        &schemes,
        font.clone(),
        VguiWindowKind::PlayerList,
        "Текущие игроки",
        Vec2::new(220.0, 140.0),
        Vec2::new(400.0, 300.0),
        Vec2::new(320.0, 220.0),
        97,
    );
    commands.entity(pl_root).insert(VguiPlayerListDialogRoot);
    commands.entity(pl_body).with_children(|body| {
        body.spawn((
            VguiPlayerListBodyText,
            Text::new(""),
            TextFont {
                font: font.clone(),
                font_size: 12.0,
                font_smoothing: bevy::text::FontSmoothing::None,
            },
            TextColor(text_col),
            Node {
                flex_grow: 1.0,
                ..default()
            },
        ));

        body.spawn(Node {
            flex_direction: FlexDirection::Row,
            column_gap: Val::Px(6.0),
            ..default()
        })
        .with_children(|row| {
            spawn_dialog_button(
                row,
                &schemes,
                font.clone(),
                "Mute / Unmute",
                DialogButtonAction::ToggleMuteFirstPlayer,
            );
            spawn_dialog_button(
                row,
                &schemes,
                font,
                "Close",
                DialogButtonAction::ClosePlayerList,
            );
        });
    });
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
                    match btn.action.clone() {
                        DialogButtonAction::SelectOptionsTab(tab) => model.options_tab = tab,
                        DialogButtonAction::RebindNextAction => {
                            model.options_tab = OptionsTab::Keyboard;
                            model.capturing_bind_idx = Some(0);
                        }
                        DialogButtonAction::SensitivityDelta(d) => {
                            cvars.sensitivity = (cvars.sensitivity + d).clamp(0.2, 20.0);
                        }
                        DialogButtonAction::ToggleRawInput => cvars.m_rawinput = !cvars.m_rawinput,
                        DialogButtonAction::ToggleMouseFilter => cvars.m_filter = !cvars.m_filter,
                        DialogButtonAction::CycleResolution => {
                            (cvars.width, cvars.height) = match (cvars.width, cvars.height) {
                                (800, 600) => (1024, 768),
                                (1024, 768) => (1280, 720),
                                (1280, 720) => (1920, 1080),
                                _ => (800, 600),
                            };
                        }
                        DialogButtonAction::ToggleFullscreen => {
                            cvars.fullscreen = !cvars.fullscreen;
                        }
                        DialogButtonAction::GammaDelta(d) => {
                            cvars.gamma = (cvars.gamma + d).clamp(0.5, 3.0);
                        }
                        DialogButtonAction::VolumeDelta(d) => {
                            cvars.volume = (cvars.volume + d).clamp(0.0, 1.0);
                        }
                        DialogButtonAction::MusicVolumeDelta(d) => {
                            cvars.mp3volume = (cvars.mp3volume + d).clamp(0.0, 1.0);
                        }
                        DialogButtonAction::ToggleRightHand => {
                            cvars.cl_righthand = !cvars.cl_righthand;
                        }
                        DialogButtonAction::CycleCrosshairSize => {
                            cvars.cl_crosshair_size = match cvars.cl_crosshair_size.as_str() {
                                "auto" => "small".to_string(),
                                "small" => "medium".to_string(),
                                "medium" => "large".to_string(),
                                _ => "auto".to_string(),
                            };
                        }
                        DialogButtonAction::ToggleCrosshairTranslucent => {
                            cvars.cl_crosshair_translucent = !cvars.cl_crosshair_translucent;
                        }
                        DialogButtonAction::CloseOptions => dialogs.options_open = false,
                        DialogButtonAction::PrevMap => {
                            if !model.available_maps.is_empty() {
                                model.selected_map_idx = model
                                    .selected_map_idx
                                    .checked_sub(1)
                                    .unwrap_or(model.available_maps.len() - 1);
                            }
                        }
                        DialogButtonAction::NextMap => {
                            if !model.available_maps.is_empty() {
                                model.selected_map_idx =
                                    (model.selected_map_idx + 1) % model.available_maps.len();
                            }
                        }
                        DialogButtonAction::MaxPlayersDelta(d) => {
                            let next = i16::from(model.create_max_players) + i16::from(d);
                            model.create_max_players = next.clamp(2, 32) as u8;
                        }
                        DialogButtonAction::ToggleLan => {
                            model.create_sv_lan = !model.create_sv_lan;
                        }
                        DialogButtonAction::StartNewGame => {
                            let map_name = model
                                .available_maps
                                .get(model.selected_map_idx)
                                .cloned()
                                .unwrap_or_else(|| "de_dust2".to_string());
                            map_events.send(LoadMapRequestEvent {
                                map_name,
                                hostname: model.create_hostname.clone(),
                                max_players: model.create_max_players,
                                password: model.create_password.clone(),
                                sv_lan: model.create_sv_lan,
                            });
                            dialogs.create_game_open = false;
                        }
                        DialogButtonAction::CancelCreateGame => dialogs.create_game_open = false,
                        DialogButtonAction::SelectBrowserTab(tab) => model.browser_tab = tab,
                        DialogButtonAction::RefreshServers => {
                            model.browser_servers = default_sample_servers();
                        }
                        DialogButtonAction::ToggleFilterNonEmpty => {
                            model.filter_non_empty = !model.filter_non_empty;
                        }
                        DialogButtonAction::ConnectSelectedServer => {
                            if let Some(srv) = model
                                .selected_server_idx
                                .and_then(|i| model.browser_servers.get(i))
                            {
                                map_events.send(LoadMapRequestEvent {
                                    map_name: srv.map.clone(),
                                    hostname: srv.name.clone(),
                                    max_players: 16,
                                    password: String::new(),
                                    sv_lan: model.browser_tab == ServerBrowserTab::Lan,
                                });
                                dialogs.server_browser_open = false;
                            }
                        }
                        DialogButtonAction::CloseServerBrowser => {
                            dialogs.server_browser_open = false;
                        }
                        DialogButtonAction::ToggleMuteFirstPlayer => {
                            if let Some(p) = match_vm.players.first() {
                                if model.muted_player_ids.contains(&p.id) {
                                    model.muted_player_ids.remove(&p.id);
                                } else {
                                    model.muted_player_ids.insert(p.id);
                                }
                            }
                        }
                        DialogButtonAction::ClosePlayerList => dialogs.player_list_open = false,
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

    // Update Options body text
    if dialogs.options_open {
        let body = match model.options_tab {
            OptionsTab::Keyboard => {
                let mut lines = vec![if model.capturing_bind_idx.is_some() {
                    "[Press any key to rebind, Esc to cancel]".to_string()
                } else {
                    "Action                      Key".to_string()
                }];
                for r in &model.key_binds {
                    lines.push(format!("{:<26} [{}]", r.label, r.trigger));
                }
                lines.join("\n")
            }
            OptionsTab::Mouse => format!(
                "Mouse Sensitivity: {:.1}\nRaw Input (m_rawinput): {}\nMouse Filter (m_filter): {}",
                cvars.sensitivity, cvars.m_rawinput, cvars.m_filter
            ),
            OptionsTab::Audio => format!(
                "Sound Effects Volume: {:.0}%\nMP3 / Music Volume: {:.0}%",
                cvars.volume * 100.0,
                cvars.mp3volume * 100.0
            ),
            OptionsTab::Video => format!(
                "Resolution: {}x{}\nDisplay Mode: {}\nGamma: {:.2}",
                cvars.width,
                cvars.height,
                if cvars.fullscreen {
                    "Fullscreen"
                } else {
                    "Windowed"
                },
                cvars.gamma
            ),
            OptionsTab::Multiplayer => format!(
                "Weapon Hand (cl_righthand): {}\nCrosshair Size: {}\nTranslucent Crosshair: {}",
                if cvars.cl_righthand { "Right" } else { "Left" },
                cvars.cl_crosshair_size,
                cvars.cl_crosshair_translucent
            ),
        };
        for mut txt in &mut text_sets.p0() {
            if **txt != body {
                (**txt).clone_from(&body);
            }
        }
    }

    // Update CreateGame body text
    if dialogs.create_game_open {
        let map_name = model
            .available_maps
            .get(model.selected_map_idx)
            .map_or("de_dust2", String::as_str);
        let body = format!(
            "Map: {map_name} ({}/{})\nHostname: {}\nMax Players: {}\nLAN Game (sv_lan): {}",
            model.selected_map_idx + 1,
            model.available_maps.len().max(1),
            model.create_hostname,
            model.create_max_players,
            if model.create_sv_lan { "1" } else { "0" }
        );
        for mut txt in &mut text_sets.p1() {
            if **txt != body {
                (**txt).clone_from(&body);
            }
        }
    }

    // Update ServerBrowser body text
    if dialogs.server_browser_open {
        let mut lines = vec![format!(
            "Tab: {:?} | Filter non-empty: {}\n{:<32} {:<10} {:<12} {:<5}",
            model.browser_tab, model.filter_non_empty, "Server", "Players", "Map", "Ping"
        )];
        for srv in &model.browser_servers {
            if model.filter_non_empty && srv.players.starts_with("0/") {
                continue;
            }
            lines.push(format!(
                "{:<32} {:<10} {:<12} {}",
                srv.name, srv.players, srv.map, srv.ping
            ));
        }
        let body = lines.join("\n");
        for mut txt in &mut text_sets.p2() {
            if **txt != body {
                (**txt).clone_from(&body);
            }
        }
    }

    // Update PlayerList body text
    if dialogs.player_list_open {
        let mut lines = vec!["Name                 Team        Frags  Status".to_string()];
        if match_vm.players.is_empty() {
            let name = if match_vm.local_player_name.is_empty() {
                "LocalPlayer"
            } else {
                match_vm.local_player_name.as_str()
            };
            let team = match match_vm.local_team {
                CsTeam::Terrorist => "T",
                CsTeam::CounterTerrorist => "CT",
                CsTeam::Spectator => "Spec",
                CsTeam::Unassigned => "Unassigned",
            };
            lines.push(format!(
                "{:<20} {:<11} {:<6} Active",
                name, team, match_vm.local_frags
            ));
        } else {
            for p in &match_vm.players {
                let team = match p.team {
                    CsTeam::Terrorist => "T",
                    CsTeam::CounterTerrorist => "CT",
                    CsTeam::Spectator => "Spec",
                    CsTeam::Unassigned => "Unassigned",
                };
                let muted = model.muted_player_ids.contains(&p.id) || p.muted;
                lines.push(format!(
                    "{:<20} {:<11} {:<6} {}",
                    p.name,
                    team,
                    p.frags,
                    if muted { "MUTED" } else { "Active" }
                ));
            }
        }
        let body = lines.join("\n");
        for mut txt in &mut text_sets.p3() {
            if **txt != body {
                (**txt).clone_from(&body);
            }
        }
    }
}
