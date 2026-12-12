//! GoldSrcHub VGUI2 desktop windowing, console, dialogs, and GameMenu crate.
//!
//! Implements 1:1 `TrackerScheme.res`, `ClientScheme.res`, `.res` layouts,
//! floating draggable/resizable windows, CS 1.6 `GameMenu`, Scoreboard,
//! Team/Class/Buy menus, and GameUI dialogs (`Options`, `CreateMultiplayerGame`,
//! `ServerBrowser`, `PlayerList`).

#![allow(clippy::needless_pass_by_value)]
#![allow(clippy::type_complexity)]

pub mod contracts;
pub mod dialogs;
pub mod game_menu;
pub mod ingame_menus;
pub mod res_layout;
pub mod scheme;
pub mod scoreboard;
pub mod vdf;

use bevy::prelude::*;
use bevy::ui::FocusPolicy;
use bevy::window::PrimaryWindow;

pub use contracts::{
    BindChangeEvent, ClassSelectRequestEvent, ConnectionState, LiveCvarView, LoadMapRequestEvent,
    TeamSelectRequestEvent, UiDisconnectEvent, UiFocusState, VguiAudioEvent, VguiBuyActionEvent,
    VguiBuyCategory, VguiBuyMenuBridge, VguiConsoleBridge, VguiDialogState, VguiFontResources,
    VguiMatchViewModel, VguiPlayerInfo, VguiRoundResetEvent, VguiSearchPaths,
};
pub use game_menu::VguiGameMenuState;
pub use ingame_menus::{VguiInGameActiveButtons, VguiTeamClassState};
pub use scheme::VguiSchemes;
pub use vdf::VguiLocalization;

/// Cached UI TGA icons loaded from `platform/resource/` or `cstrike/resource/`.
#[derive(Resource, Debug, Default, Clone)]
pub struct VguiIcons {
    pub steam_icon: Option<Handle<Image>>,
    pub close_icon: Option<Handle<Image>>,
    pub resizer_icon: Option<Handle<Image>>,
    pub up_icon: Option<Handle<Image>>,
    pub down_icon: Option<Handle<Image>>,
}

/// Identifies a floating VGUI2 window for dragging, closing, and resizing.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum VguiWindowKind {
    Console,
    Options,
    CreateGame,
    ServerBrowser,
    PlayerList,
}

#[derive(Component, Debug, Default)]
pub struct VguiDraggableWindow {
    pub dragging: bool,
    pub drag_offset: Vec2,
    /// Bitmask of active resize edges: 1=left, 2=right, 4=top, 8=bottom.
    pub resize_edges: u8,
    pub resize_start_cursor: Vec2,
    pub resize_start_rect: Vec4, // (left, top, width, height)
    pub min_size: Vec2,
}

#[derive(Component, Debug, Clone, Copy)]
pub struct VguiTitleBar {
    pub window: Entity,
}

#[derive(Component, Debug, Clone, Copy)]
pub struct VguiResizeHandle {
    pub window: Entity,
}

#[derive(Component, Debug, Clone, Copy)]
pub struct VguiCloseButton {
    pub window: Entity,
    pub kind: VguiWindowKind,
}

#[derive(Component)]
pub struct VguiConsoleSubmitButton;

#[derive(Component)]
pub struct VguiCloseIconSlot;

#[derive(Component)]
pub struct VguiSteamIconSlot;

#[derive(Component)]
pub struct VguiResizerIconSlot;

#[derive(Component)]
pub struct VguiUpIconSlot;

#[derive(Component)]
pub struct VguiDownIconSlot;

/// Spawns 1px VGUI2 3D bevel borders (`RaisedBorder` / `InsetBorder`) inside a container.
pub fn spawn_vgui_bevel_borders(parent: &mut ChildBuilder, top_left: Color, bottom_right: Color) {
    // Top 1px edge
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
        FocusPolicy::Pass,
        ZIndex(2),
    ));
    // Left 1px edge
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
        FocusPolicy::Pass,
        ZIndex(2),
    ));
    // Right 1px edge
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
        FocusPolicy::Pass,
        ZIndex(2),
    ));
    // Bottom 1px edge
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
        FocusPolicy::Pass,
        ZIndex(2),
    ));
}

pub struct Vgui2Plugin;

impl Plugin for Vgui2Plugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ConnectionState>()
            .init_resource::<VguiSearchPaths>()
            .init_resource::<VguiFontResources>()
            .init_resource::<VguiConsoleBridge>()
            .init_resource::<VguiBuyMenuBridge>()
            .init_resource::<VguiMatchViewModel>()
            .init_resource::<LiveCvarView>()
            .init_resource::<VguiDialogState>()
            .init_resource::<UiFocusState>()
            .init_resource::<VguiSchemes>()
            .init_resource::<VguiLocalization>()
            .init_resource::<VguiIcons>()
            .init_resource::<VguiGameMenuState>()
            .init_resource::<VguiTeamClassState>()
            .init_resource::<VguiInGameActiveButtons>()
            .init_resource::<scoreboard::ScoreBoardLayoutSpec>()
            .add_event::<LoadMapRequestEvent>()
            .add_event::<UiDisconnectEvent>()
            .add_event::<BindChangeEvent>()
            .add_event::<TeamSelectRequestEvent>()
            .add_event::<ClassSelectRequestEvent>()
            .add_event::<VguiRoundResetEvent>()
            .add_event::<VguiAudioEvent>()
            .add_event::<VguiBuyActionEvent>()
            .add_systems(
                Startup,
                (
                    load_vgui2_resources_system,
                    game_menu::spawn_game_menu_system,
                    scoreboard::spawn_scoreboard_system,
                    ingame_menus::spawn_ingame_menus_system,
                    dialogs::spawn_vgui_dialogs_system,
                )
                    .chain(),
            )
            .add_systems(PostStartup, bind_vgui_tga_icons_system)
            .add_systems(
                Update,
                (
                    bind_vgui_tga_icons_system,
                    game_menu::update_game_menu_system,
                    dialogs::update_vgui_dialogs_system,
                    scoreboard::update_scoreboard_system,
                    ingame_menus::update_ingame_menus_system,
                    ingame_menus::update_ingame_info_panel_system
                        .after(ingame_menus::update_ingame_menus_system),
                    vgui_window_drag_and_resize_system,
                    vgui_close_button_system,
                    vgui_console_submit_button_system,
                    sync_ui_focus_state_system,
                ),
            );
    }
}

fn sync_ui_focus_state_system(
    console: Res<VguiConsoleBridge>,
    menu: Res<VguiGameMenuState>,
    team_class: Res<VguiTeamClassState>,
    buy_menu: Res<VguiBuyMenuBridge>,
    dialogs: Res<VguiDialogState>,
    mut focus: ResMut<UiFocusState>,
) {
    focus.console_open = console.open;
    focus.game_menu_open = menu.open;
    focus.team_class_open = *team_class != VguiTeamClassState::Closed;
    focus.buy_menu_open = buy_menu.is_open();
    focus.dialog_open = dialogs.any_open();
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn bind_vgui_tga_icons_system(
    icons: Res<VguiIcons>,
    mut steam_q: Query<
        (&mut ImageNode, &mut Visibility),
        (
            With<VguiSteamIconSlot>,
            Without<VguiCloseIconSlot>,
            Without<VguiResizerIconSlot>,
            Without<VguiUpIconSlot>,
            Without<VguiDownIconSlot>,
        ),
    >,
    mut close_q: Query<
        (&mut ImageNode, &mut Visibility),
        (
            With<VguiCloseIconSlot>,
            Without<VguiSteamIconSlot>,
            Without<VguiResizerIconSlot>,
            Without<VguiUpIconSlot>,
            Without<VguiDownIconSlot>,
        ),
    >,
    mut resizer_q: Query<
        (&mut ImageNode, &mut Visibility),
        (
            With<VguiResizerIconSlot>,
            Without<VguiSteamIconSlot>,
            Without<VguiCloseIconSlot>,
            Without<VguiUpIconSlot>,
            Without<VguiDownIconSlot>,
        ),
    >,
    mut up_q: Query<
        (&mut ImageNode, &mut Visibility),
        (
            With<VguiUpIconSlot>,
            Without<VguiSteamIconSlot>,
            Without<VguiCloseIconSlot>,
            Without<VguiResizerIconSlot>,
            Without<VguiDownIconSlot>,
        ),
    >,
    mut down_q: Query<
        (&mut ImageNode, &mut Visibility),
        (
            With<VguiDownIconSlot>,
            Without<VguiSteamIconSlot>,
            Without<VguiCloseIconSlot>,
            Without<VguiResizerIconSlot>,
            Without<VguiUpIconSlot>,
        ),
    >,
) {
    if let Some(ref handle) = icons.steam_icon {
        for (mut img, mut vis) in &mut steam_q {
            if img.image != *handle {
                img.image = handle.clone();
            }
            if *vis != Visibility::Inherited {
                *vis = Visibility::Inherited;
            }
        }
    }
    if let Some(ref handle) = icons.close_icon {
        for (mut img, mut vis) in &mut close_q {
            if img.image != *handle {
                img.image = handle.clone();
            }
            if *vis != Visibility::Inherited {
                *vis = Visibility::Inherited;
            }
        }
    }
    if let Some(ref handle) = icons.resizer_icon {
        for (mut img, mut vis) in &mut resizer_q {
            if img.image != *handle {
                img.image = handle.clone();
            }
            if *vis != Visibility::Inherited {
                *vis = Visibility::Inherited;
            }
        }
    }
    if let Some(ref handle) = icons.up_icon {
        for (mut img, mut vis) in &mut up_q {
            if img.image != *handle {
                img.image = handle.clone();
            }
            if *vis != Visibility::Inherited {
                *vis = Visibility::Inherited;
            }
        }
    }
    if let Some(ref handle) = icons.down_icon {
        for (mut img, mut vis) in &mut down_q {
            if img.image != *handle {
                img.image = handle.clone();
            }
            if *vis != Visibility::Inherited {
                *vis = Visibility::Inherited;
            }
        }
    }
}

fn load_vgui2_resources_system(
    search_paths: Option<Res<VguiSearchPaths>>,
    mut images: ResMut<Assets<Image>>,
    mut schemes: ResMut<VguiSchemes>,
    mut loc: ResMut<VguiLocalization>,
    mut icons: ResMut<VguiIcons>,
) {
    let Some(sp) = search_paths.as_deref() else {
        return;
    };
    *schemes = VguiSchemes::load(sp);
    *loc = VguiLocalization::load(sp, "russian");
    *icons = VguiIcons {
        steam_icon: vdf::load_vgui_tga("resource/icon_steam.tga", sp, &mut images),
        close_icon: vdf::load_vgui_tga("resource/icon_close.tga", sp, &mut images),
        resizer_icon: vdf::load_vgui_tga("resource/icon_resizer.tga", sp, &mut images),
        up_icon: vdf::load_vgui_tga("resource/icon_up.tga", sp, &mut images),
        down_icon: vdf::load_vgui_tga("resource/icon_down.tga", sp, &mut images),
    };
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn vgui_window_drag_and_resize_system(
    mut commands: Commands,
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<(Entity, &Window), With<PrimaryWindow>>,
    title_q: Query<(&Interaction, &VguiTitleBar)>,
    resize_q: Query<(&Interaction, &VguiResizeHandle)>,
    mut win_q: Query<(&mut Node, &mut VguiDraggableWindow, &Visibility)>,
) {
    const EDGE_GRIP: f32 = 6.0;
    let Ok((win_ent, win)) = windows.get_single() else {
        return;
    };
    let Some(cursor) = win.cursor_position() else {
        for (_, mut drag, _) in &mut win_q {
            drag.dragging = false;
            drag.resize_edges = 0;
        }
        return;
    };

    let mut hover_edges: u8 = 0;
    for (node, drag, vis) in &win_q {
        if *vis == Visibility::Hidden {
            continue;
        }
        if drag.resize_edges != 0 {
            hover_edges = drag.resize_edges;
            break;
        }
        let Val::Px(left) = node.left else { continue };
        let Val::Px(top) = node.top else { continue };
        let Val::Px(width) = node.width else {
            continue;
        };
        let Val::Px(height) = node.height else {
            continue;
        };
        let in_x = cursor.x >= left - EDGE_GRIP && cursor.x <= left + width + EDGE_GRIP;
        let in_y = cursor.y >= top - EDGE_GRIP && cursor.y <= top + height + EDGE_GRIP;
        if in_x && in_y {
            let mut edges = 0u8;
            if (cursor.x - left).abs() <= EDGE_GRIP {
                edges |= 1;
            } else if (cursor.x - (left + width)).abs() <= EDGE_GRIP {
                edges |= 2;
            }
            if (cursor.y - top).abs() <= EDGE_GRIP {
                edges |= 4;
            } else if (cursor.y - (top + height)).abs() <= EDGE_GRIP {
                edges |= 8;
            }
            if edges != 0 {
                hover_edges = edges;
                break;
            }
        }
    }

    let cursor_icon = match hover_edges {
        1 | 2 => bevy::window::SystemCursorIcon::EwResize,
        4 | 8 => bevy::window::SystemCursorIcon::NsResize,
        5 | 10 => bevy::window::SystemCursorIcon::NwseResize,
        6 | 9 => bevy::window::SystemCursorIcon::NeswResize,
        _ => bevy::window::SystemCursorIcon::Default,
    };
    commands
        .entity(win_ent)
        .insert(bevy::winit::cursor::CursorIcon::System(cursor_icon));

    if mouse.just_pressed(MouseButton::Left) {
        let mut started_resize = false;
        for (node, mut drag, vis) in &mut win_q {
            if *vis == Visibility::Hidden {
                continue;
            }
            let left = match node.left {
                Val::Px(v) => v,
                _ => 40.0,
            };
            let top = match node.top {
                Val::Px(v) => v,
                _ => 40.0,
            };
            let width = match node.width {
                Val::Px(v) => v,
                _ => 560.0,
            };
            let height = match node.height {
                Val::Px(v) => v,
                _ => 400.0,
            };
            let in_x = cursor.x >= left - EDGE_GRIP && cursor.x <= left + width + EDGE_GRIP;
            let in_y = cursor.y >= top - EDGE_GRIP && cursor.y <= top + height + EDGE_GRIP;
            if in_x && in_y {
                let mut edges = 0u8;
                if (cursor.x - left).abs() <= EDGE_GRIP {
                    edges |= 1;
                } else if (cursor.x - (left + width)).abs() <= EDGE_GRIP {
                    edges |= 2;
                }
                if (cursor.y - top).abs() <= EDGE_GRIP {
                    edges |= 4;
                } else if (cursor.y - (top + height)).abs() <= EDGE_GRIP {
                    edges |= 8;
                }
                if edges != 0 {
                    drag.resize_edges = edges;
                    drag.resize_start_cursor = cursor;
                    drag.resize_start_rect = Vec4::new(left, top, width, height);
                    started_resize = true;
                    break;
                }
            }
        }
        if !started_resize {
            for (interaction, handle) in &resize_q {
                if *interaction == Interaction::Pressed
                    && let Ok((node, mut drag, _)) = win_q.get_mut(handle.window)
                {
                    let left = match node.left {
                        Val::Px(v) => v,
                        _ => 40.0,
                    };
                    let top = match node.top {
                        Val::Px(v) => v,
                        _ => 40.0,
                    };
                    let width = match node.width {
                        Val::Px(v) => v,
                        _ => 560.0,
                    };
                    let height = match node.height {
                        Val::Px(v) => v,
                        _ => 400.0,
                    };
                    drag.resize_edges = 2 | 8; // bottom-right
                    drag.resize_start_cursor = cursor;
                    drag.resize_start_rect = Vec4::new(left, top, width, height);
                    started_resize = true;
                }
            }
        }
        if !started_resize {
            for (interaction, title) in &title_q {
                if *interaction == Interaction::Pressed
                    && let Ok((node, mut drag, _)) = win_q.get_mut(title.window)
                {
                    let left = match node.left {
                        Val::Px(v) => v,
                        _ => 40.0,
                    };
                    let top = match node.top {
                        Val::Px(v) => v,
                        _ => 40.0,
                    };
                    drag.dragging = true;
                    drag.drag_offset = cursor - Vec2::new(left, top);
                }
            }
        }
    }

    if !mouse.pressed(MouseButton::Left) {
        for (_, mut drag, _) in &mut win_q {
            drag.dragging = false;
            drag.resize_edges = 0;
        }
        return;
    }

    for (mut node, drag, _) in &mut win_q {
        if drag.dragging {
            let next = cursor - drag.drag_offset;
            node.left = Val::Px(next.x.clamp(0.0, (win.width() - 100.0).max(0.0)));
            node.top = Val::Px(next.y.clamp(0.0, (win.height() - 40.0).max(0.0)));
        } else if drag.resize_edges != 0 {
            let delta = cursor - drag.resize_start_cursor;
            let min_w = drag.min_size.x.max(200.0);
            let min_h = drag.min_size.y.max(140.0);
            let mut l = drag.resize_start_rect.x;
            let mut t = drag.resize_start_rect.y;
            let mut w = drag.resize_start_rect.z;
            let mut h = drag.resize_start_rect.w;

            if (drag.resize_edges & 2) != 0 {
                w = (w + delta.x).clamp(min_w, win.width() - l);
            }
            if (drag.resize_edges & 1) != 0 {
                let max_dx = w - min_w;
                let dx = delta.x.clamp(-l, max_dx);
                l += dx;
                w -= dx;
            }
            if (drag.resize_edges & 8) != 0 {
                h = (h + delta.y).clamp(min_h, win.height() - t);
            }
            if (drag.resize_edges & 4) != 0 {
                let max_dy = h - min_h;
                let dy = delta.y.clamp(-t, max_dy);
                t += dy;
                h -= dy;
            }
            node.left = Val::Px(l);
            node.top = Val::Px(t);
            node.width = Val::Px(w);
            node.height = Val::Px(h);
        }
    }
}

fn vgui_close_button_system(
    schemes: Res<VguiSchemes>,
    mut btn_q: Query<(&Interaction, &VguiCloseButton, &mut BackgroundColor), Changed<Interaction>>,
    mut console_opt: Option<ResMut<VguiConsoleBridge>>,
    mut dialogs_opt: Option<ResMut<VguiDialogState>>,
) {
    let tracker = &schemes.tracker;
    let normal = tracker.color("BgColor", Color::srgba_u8(76, 88, 68, 255));
    let dark = tracker.color("WindowBgColor", Color::srgba_u8(62, 70, 55, 255));
    let armed = tracker.color("ControlDarkBG", Color::srgba_u8(90, 106, 80, 255));

    for (interaction, close_btn, mut bg) in &mut btn_q {
        match interaction {
            Interaction::Pressed => {
                bg.0 = dark;
                match close_btn.kind {
                    VguiWindowKind::Console => {
                        if let Some(ref mut c) = console_opt {
                            c.open = false;
                        }
                    }
                    VguiWindowKind::Options => {
                        if let Some(ref mut d) = dialogs_opt {
                            d.options_open = false;
                        }
                    }
                    VguiWindowKind::CreateGame => {
                        if let Some(ref mut d) = dialogs_opt {
                            d.create_game_open = false;
                        }
                    }
                    VguiWindowKind::ServerBrowser => {
                        if let Some(ref mut d) = dialogs_opt {
                            d.server_browser_open = false;
                        }
                    }
                    VguiWindowKind::PlayerList => {
                        if let Some(ref mut d) = dialogs_opt {
                            d.player_list_open = false;
                        }
                    }
                }
            }
            Interaction::Hovered => bg.0 = armed,
            Interaction::None => bg.0 = normal,
        }
    }
}

fn vgui_console_submit_button_system(
    schemes: Res<VguiSchemes>,
    mut btn_q: Query<
        (&Interaction, &mut BackgroundColor),
        (With<VguiConsoleSubmitButton>, Changed<Interaction>),
    >,
    mut console_opt: Option<ResMut<VguiConsoleBridge>>,
) {
    let tracker = &schemes.tracker;
    let normal = tracker.color("BgColor", Color::srgba_u8(76, 88, 68, 255));
    let dark = tracker.color("WindowBgColor", Color::srgba_u8(62, 70, 55, 255));
    let armed = tracker.color("ControlDarkBG", Color::srgba_u8(90, 106, 80, 255));

    for (interaction, mut bg) in &mut btn_q {
        match interaction {
            Interaction::Pressed => {
                bg.0 = dark;
                if let Some(ref mut c) = console_opt {
                    c.submit_requested = true;
                }
            }
            Interaction::Hovered => bg.0 = armed,
            Interaction::None => bg.0 = normal,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_vgui2_plugin_schedules_without_b0001_conflicts() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.init_resource::<ButtonInput<KeyCode>>();
        app.init_resource::<ButtonInput<MouseButton>>();
        app.init_resource::<Assets<Image>>();
        app.add_plugins(Vgui2Plugin);
        // Initializes every Startup/PostStartup/Update schedule and panics immediately on any B0001 query conflict
        app.update();
    }

    #[test]
    fn test_ui_focus_state_blocks_movement_vs_buy_menu() {
        let mut focus = UiFocusState::default();
        assert!(!focus.any_blocking_ui());
        assert!(!focus.blocks_movement());

        focus.buy_menu_open = true;
        assert!(focus.any_blocking_ui());
        assert!(!focus.blocks_movement(), "buy menu allows buy-while-moving");

        focus.buy_menu_open = false;
        focus.console_open = true;
        assert!(focus.any_blocking_ui());
        assert!(focus.blocks_movement());
    }
}
