//! VGUI2 UI Engine 1:1 (`TrackerScheme.res`, `ClientScheme.res`, `.res` layouts).
//!
//! Strictly separated from the in-game additive sprite HUD (`crate::hud`).

pub mod game_menu;
pub mod ingame_menus;
pub mod res_layout;
pub mod scheme;
pub mod scoreboard;
pub mod vdf;

use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use crate::audio::GameSearchPaths;
use crate::hud::text_channels::{ConsoleOverlayState, HudConsoleRoot};

pub use game_menu::VguiGameMenuState;
pub use ingame_menus::{VguiInGameActiveButtons, VguiTeamClassState};
pub use scheme::VguiSchemes;
pub use vdf::VguiLocalization;

/// Cached UI TGA icons loaded from `platform/resource/` or `cstrike/resource/`.
#[derive(Resource, Debug, Default, Clone)]
pub struct VguiIcons {
    pub close_icon: Option<Handle<Image>>,
    pub resizer_icon: Option<Handle<Image>>,
}

/// Identifies a floating VGUI2 window for dragging, closing, and resizing.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum VguiWindowKind {
    Console,
}

#[derive(Component, Debug, Default)]
pub struct VguiDraggableWindow {
    pub dragging: bool,
    pub drag_offset: Vec2,
    pub resizing: bool,
    pub resize_start_cursor: Vec2,
    pub resize_start_size: Vec2,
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
pub struct VguiResizerIconSlot;

pub struct Vgui2Plugin;

impl Plugin for Vgui2Plugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<VguiSchemes>()
            .init_resource::<VguiLocalization>()
            .init_resource::<VguiIcons>()
            .init_resource::<VguiGameMenuState>()
            .init_resource::<VguiTeamClassState>()
            .init_resource::<VguiInGameActiveButtons>()
            .init_resource::<scoreboard::ScoreBoardLayoutSpec>()
            .add_systems(
                Startup,
                (
                    load_vgui2_resources_system,
                    game_menu::spawn_game_menu_system,
                    scoreboard::spawn_scoreboard_system,
                    ingame_menus::spawn_ingame_menus_system,
                )
                    .chain(),
            )
            .add_systems(PostStartup, bind_vgui_console_tga_icons_system)
            .add_systems(
                Update,
                (
                    game_menu::update_game_menu_system,
                    scoreboard::update_scoreboard_system,
                    ingame_menus::update_ingame_menus_system,
                    ingame_menus::update_ingame_info_panel_system
                        .after(ingame_menus::update_ingame_menus_system),
                    vgui_window_drag_and_resize_system,
                    vgui_close_button_system,
                    vgui_console_submit_button_system,
                ),
            );
    }
}

fn bind_vgui_console_tga_icons_system(
    icons: Res<VguiIcons>,
    mut close_q: Query<
        (&mut ImageNode, &mut Visibility),
        (With<VguiCloseIconSlot>, Without<VguiResizerIconSlot>),
    >,
    mut resizer_q: Query<
        (&mut ImageNode, &mut Visibility),
        (With<VguiResizerIconSlot>, Without<VguiCloseIconSlot>),
    >,
) {
    if let Some(ref handle) = icons.close_icon {
        for (mut img, mut vis) in &mut close_q {
            img.image = handle.clone();
            *vis = Visibility::Inherited;
        }
    }
    if let Some(ref handle) = icons.resizer_icon {
        for (mut img, mut vis) in &mut resizer_q {
            img.image = handle.clone();
            *vis = Visibility::Inherited;
        }
    }
}

fn load_vgui2_resources_system(
    mut commands: Commands,
    search_paths: Option<Res<GameSearchPaths>>,
    mut images: ResMut<Assets<Image>>,
) {
    let Some(sp) = search_paths.as_deref() else {
        return;
    };
    let schemes = VguiSchemes::load(sp);
    let loc = VguiLocalization::load(sp, "english");
    let icons = VguiIcons {
        close_icon: vdf::load_vgui_tga("resource/icon_close.tga", sp, &mut images),
        resizer_icon: vdf::load_vgui_tga("resource/icon_resizer.tga", sp, &mut images),
    };
    commands.insert_resource(schemes);
    commands.insert_resource(loc);
    commands.insert_resource(icons);
}

#[allow(clippy::too_many_arguments)]
fn vgui_window_drag_and_resize_system(
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    title_q: Query<(&Interaction, &VguiTitleBar)>,
    resize_q: Query<(&Interaction, &VguiResizeHandle)>,
    mut win_q: Query<(&mut Node, &mut VguiDraggableWindow)>,
) {
    let Ok(win) = windows.get_single() else {
        return;
    };
    let Some(cursor) = win.cursor_position() else {
        for (_, mut drag) in &mut win_q {
            drag.dragging = false;
            drag.resizing = false;
        }
        return;
    };

    if mouse.just_pressed(MouseButton::Left) {
        for (interaction, title) in &title_q {
            if *interaction == Interaction::Pressed
                && let Ok((node, mut drag)) = win_q.get_mut(title.window)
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
        for (interaction, handle) in &resize_q {
            if *interaction == Interaction::Pressed
                && let Ok((node, mut drag)) = win_q.get_mut(handle.window)
            {
                let width = match node.width {
                    Val::Px(v) => v,
                    _ => 560.0,
                };
                let height = match node.height {
                    Val::Px(v) => v,
                    _ => 400.0,
                };
                drag.resizing = true;
                drag.resize_start_cursor = cursor;
                drag.resize_start_size = Vec2::new(width, height);
            }
        }
    }

    if !mouse.pressed(MouseButton::Left) {
        for (_, mut drag) in &mut win_q {
            drag.dragging = false;
            drag.resizing = false;
        }
        return;
    }

    for (mut node, drag) in &mut win_q {
        if drag.dragging {
            let next = cursor - drag.drag_offset;
            node.left = Val::Px(next.x.clamp(0.0, (win.width() - 100.0).max(0.0)));
            node.top = Val::Px(next.y.clamp(0.0, (win.height() - 40.0).max(0.0)));
        } else if drag.resizing {
            let delta = cursor - drag.resize_start_cursor;
            let min_w = drag.min_size.x.max(200.0);
            let min_h = drag.min_size.y.max(140.0);
            let new_w = (drag.resize_start_size.x + delta.x).clamp(min_w, win.width());
            let new_h = (drag.resize_start_size.y + delta.y).clamp(min_h, win.height());
            node.width = Val::Px(new_w);
            node.height = Val::Px(new_h);
        }
    }
}

fn vgui_close_button_system(
    schemes: Res<VguiSchemes>,
    mut btn_q: Query<(&Interaction, &VguiCloseButton, &mut BackgroundColor), Changed<Interaction>>,
    mut console_opt: Option<ResMut<ConsoleOverlayState>>,
    mut win_vis_q: Query<&mut Visibility, With<HudConsoleRoot>>,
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
                        for mut vis in &mut win_vis_q {
                            *vis = Visibility::Hidden;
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
    mut console_opt: Option<ResMut<ConsoleOverlayState>>,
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
    fn test_real_goldclient_vgui2_res_and_schemes_when_present() {
        let sp = GameSearchPaths::default();
        if vdf::resolve_vgui_file("resource/ClientScheme.res", &sp).is_none() {
            return;
        }
        let schemes = VguiSchemes::load(&sp);
        assert_eq!(
            schemes.tracker.color("ControlBG", Color::BLACK),
            Color::srgba_u8(76, 88, 68, 255)
        );
        assert_eq!(
            schemes.client.color("team1", Color::BLACK),
            Color::srgba_u8(255, 64, 64, 255)
        );
        assert_eq!(
            schemes.client.color("team2", Color::BLACK),
            Color::srgba_u8(153, 204, 255, 255)
        );
        let menu = res_layout::load_game_menu_res(&sp);
        assert!(menu.iter().any(|i| i.command == "ResumeGame"));
        assert!(menu.iter().any(|i| i.command == "Quit"));

        let sb = res_layout::load_res_controls("resource/UI/ScoreBoard.res", &sp);
        assert!(sb.iter().any(|c| c.field_name == "PlayerList"));

        let buy = res_layout::load_res_controls("resource/UI/MainBuyMenu.res", &sp);
        assert!(buy.iter().any(|c| c.field_name == "pistols"));
        assert!(buy.iter().any(|c| c.field_name == "AutobuyButton"));

        let ak = res_layout::load_res_controls("classes/ak47.res", &sp);
        assert!(ak.iter().any(|c| c.control_name == "ImagePanel"));
    }

    #[test]
    fn test_vgui2_plugin_schedules_without_b0001_conflicts() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.init_resource::<ButtonInput<KeyCode>>();
        app.init_resource::<ButtonInput<MouseButton>>();
        app.init_resource::<Assets<Image>>();
        app.init_resource::<crate::combat::BuyMenuState>();
        app.init_resource::<crate::hud::text_channels::ConsoleOverlayState>();
        app.init_resource::<crate::hud::text_channels::CsGameRulesState>();
        app.add_event::<crate::entity::RoundResetEvent>();
        app.add_plugins(Vgui2Plugin);
        // Initializes every Startup/PostStartup/Update schedule and panics immediately on any B0001 query conflict
        app.update();
    }
}
