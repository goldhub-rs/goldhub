//! VGUI2 Theme & Floating Window System (`TrackerScheme.res` / `ClientScheme.res` parity).
//!
//! Strictly separated from the in-game additive sprite HUD (`crate::hud`).

use std::collections::HashMap;
use std::path::Path;

use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use crate::audio::GameSearchPaths;
use crate::hud::text_channels::{ConsoleOverlayState, HudConsoleRoot, HudFontResources};

/// Authentic CS 1.6 / GoldSrc VGUI2 olive-green theme (`TrackerScheme.res` defaults + file overrides).
#[derive(Resource, Debug, Clone)]
pub struct VguiTheme {
    pub frame_bg: Color,
    pub frame_inactive_bg: Color,
    pub control_bg: Color,
    pub control_dark_bg: Color,
    pub border_bright: Color,
    pub border_dark: Color,
    pub title_text: Color,
    pub text: Color,
    pub text_dim: Color,
    pub accent_gold: Color,
    pub button_bg: Color,
    pub button_armed_bg: Color,
    pub button_text: Color,
    pub button_armed_text: Color,
    pub scoreboard_bg: Color,
    pub scoreboard_border: Color,
    pub ct_color: Color,
    pub t_color: Color,
    pub spec_color: Color,
}

impl Default for VguiTheme {
    fn default() -> Self {
        Self {
            frame_bg: Color::srgba_u8(76, 88, 68, 245), // #4C5844
            frame_inactive_bg: Color::srgba_u8(76, 88, 68, 215), // #4C5844
            control_bg: Color::srgba_u8(76, 88, 68, 255), // #4C5844
            control_dark_bg: Color::srgba_u8(62, 70, 55, 255), // #3E4637
            border_bright: Color::srgba_u8(136, 145, 128, 255), // #889180
            border_dark: Color::srgba_u8(40, 46, 34, 255), // #282E22
            title_text: Color::srgba_u8(216, 222, 211, 255), // #D8DED3
            text: Color::srgba_u8(216, 222, 211, 255),  // #D8DED3
            text_dim: Color::srgba_u8(160, 170, 149, 255), // #A0AA95
            accent_gold: Color::srgba_u8(196, 181, 80, 255), // #C4B550
            button_bg: Color::srgba_u8(76, 88, 68, 255), // #4C5844
            button_armed_bg: Color::srgba_u8(90, 106, 80, 255), // #5A6A50
            button_text: Color::srgba_u8(255, 255, 255, 255),
            button_armed_text: Color::srgba_u8(196, 181, 80, 255),
            scoreboard_bg: Color::srgba_u8(14, 16, 18, 200),
            scoreboard_border: Color::srgba_u8(136, 145, 128, 190),
            ct_color: Color::srgba_u8(153, 204, 255, 255), // #99CCFF
            t_color: Color::srgba_u8(255, 64, 64, 255),    // #FF4040
            spec_color: Color::srgba_u8(204, 204, 204, 255), // #CCCCCC
        }
    }
}

impl VguiTheme {
    /// Parses `TrackerScheme.res` / `ClientScheme.res` VDF `Colors` and `BaseSettings` blocks.
    pub fn from_scheme_str(vdf: &str) -> Self {
        let mut theme = Self::default();
        let mut palette: HashMap<String, Color> = HashMap::new();
        let mut section_stack: Vec<String> = Vec::new();
        let mut last_key: Option<String> = None;

        for raw_line in vdf.lines() {
            let line = raw_line.split("//").next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            if line == "{" {
                section_stack.push(last_key.take().unwrap_or_default());
                continue;
            }
            if line == "}" {
                section_stack.pop();
                last_key = None;
                continue;
            }

            let tokens = parse_vdf_quoted_tokens(line);
            match tokens.as_slice() {
                [k] => {
                    last_key = Some(k.to_ascii_lowercase());
                }
                [k, v, ..] => {
                    last_key = None;
                    let key_lower = k.to_ascii_lowercase();
                    let section = section_stack.last().map_or("", String::as_str);
                    if section == "colors" {
                        if let Some(col) = parse_rgba_u8(v) {
                            palette.insert(key_lower, col);
                        }
                    } else if section == "basesettings" {
                        let resolved = palette
                            .get(&v.to_ascii_lowercase())
                            .copied()
                            .or_else(|| parse_rgba_u8(v));
                        if let Some(col) = resolved {
                            theme.apply_base_setting(&key_lower, col);
                        }
                    }
                }
                _ => {}
            }
        }
        theme
    }

    fn apply_base_setting(&mut self, key: &str, col: Color) {
        match key {
            "frame.bgcolor" => self.frame_bg = col,
            "frame.outoffocusbgcolor" => self.frame_inactive_bg = col,
            "controlbg" => {
                self.control_bg = col;
                self.button_bg = col;
            }
            "controldarkbg" => self.control_dark_bg = col,
            "border.bright" => self.border_bright = col,
            "border.dark" => self.border_dark = col,
            "frametitlebar.textcolor" => self.title_text = col,
            "label.textcolor" | "controltext" => self.text = col,
            "label.textdimcolor" | "controltextdisabled" => self.text_dim = col,
            "label.textbrightcolor" => self.accent_gold = col,
            "button.textcolor" => self.button_text = col,
            "button.armedtextcolor" => self.button_armed_text = col,
            "button.armedbgcolor" => self.button_armed_bg = col,
            _ => {}
        }
    }

    /// Loads `TrackerScheme.res` (checking `search_paths` and sibling `platform/resource/`)
    /// or `ClientScheme.res`, falling back cleanly to authentic CS 1.6 defaults.
    pub fn load_from_search_paths(search_paths: &GameSearchPaths) -> Self {
        let mut candidates = Vec::new();
        for dir in &search_paths.dirs {
            candidates.push(Path::new(dir).join("resource/TrackerScheme.res"));
            if let Some(parent) = Path::new(dir).parent() {
                candidates.push(parent.join("platform/resource/TrackerScheme.res"));
            }
            candidates.push(Path::new(dir).join("resource/ClientScheme.res"));
        }
        for path in candidates {
            if let Ok(bytes) = std::fs::read(&path) {
                let text = String::from_utf8_lossy(&bytes);
                return Self::from_scheme_str(&text);
            }
        }
        Self::default()
    }
}

fn parse_vdf_quoted_tokens(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = line.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
            continue;
        }
        if c == '"' {
            chars.next();
            let mut buf = String::new();
            for ch in chars.by_ref() {
                if ch == '"' {
                    break;
                }
                buf.push(ch);
            }
            out.push(buf);
        } else {
            let mut buf = String::new();
            while let Some(&ch) = chars.peek() {
                if ch.is_whitespace() || ch == '"' {
                    break;
                }
                buf.push(ch);
                chars.next();
            }
            out.push(buf);
        }
    }
    out
}

fn parse_rgba_u8(raw: &str) -> Option<Color> {
    let nums: Vec<u8> = raw
        .split_whitespace()
        .filter_map(|p| p.parse::<u8>().ok())
        .collect();
    match nums.as_slice() {
        [r, g, b] => Some(Color::srgba_u8(*r, *g, *b, 255)),
        [r, g, b, a] => Some(Color::srgba_u8(*r, *g, *b, *a)),
        _ => None,
    }
}

/// Identifies a floating VGUI2 window for dragging, closing, and focus.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum VguiWindowKind {
    Console,
    GameMenu,
}

#[derive(Component, Debug, Default)]
pub struct VguiDraggableWindow {
    pub dragging: bool,
    pub drag_offset: Vec2,
}

#[derive(Component, Debug, Clone, Copy)]
pub struct VguiTitleBar {
    pub window: Entity,
}

#[derive(Component, Debug, Clone, Copy)]
pub struct VguiCloseButton {
    pub window: Entity,
    pub kind: VguiWindowKind,
}

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum VguiGameMenuAction {
    Resume,
    ToggleConsole,
    RestartRound,
    Quit,
}

#[derive(Component)]
pub struct VguiGameMenuRoot;

#[derive(Resource, Debug, Default)]
pub struct VguiGameMenuState {
    pub open: bool,
}

pub struct Vgui2Plugin;

impl Plugin for Vgui2Plugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<VguiTheme>()
            .init_resource::<VguiGameMenuState>()
            .add_systems(Startup, setup_vgui2_theme_and_menu_system)
            .add_systems(
                Update,
                (
                    toggle_game_menu_system,
                    vgui_window_drag_system,
                    vgui_close_button_system,
                    vgui_game_menu_button_system,
                ),
            );
    }
}

#[allow(clippy::too_many_lines)]
fn setup_vgui2_theme_and_menu_system(
    mut commands: Commands,
    search_paths: Option<Res<GameSearchPaths>>,
    fonts_opt: Option<Res<HudFontResources>>,
) {
    let theme = search_paths
        .as_deref()
        .map_or_else(VguiTheme::default, VguiTheme::load_from_search_paths);
    let ui_font = fonts_opt
        .as_ref()
        .map_or_else(Handle::default, |f| f.ui_font.clone());
    let engine_font = fonts_opt
        .as_ref()
        .map_or_else(Handle::default, |f| f.engine_font.clone());

    // Spawn classic CS 1.6 Esc GameMenu (bottom-left floating VGUI2 panel)
    let root = commands
        .spawn((
            VguiGameMenuRoot,
            VguiWindowKind::GameMenu,
            VguiDraggableWindow::default(),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(48.0),
                bottom: Val::Px(96.0),
                width: Val::Px(240.0),
                padding: UiRect::all(Val::Px(8.0)),
                border: UiRect::all(Val::Px(1.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.0),
                ..default()
            },
            BackgroundColor(theme.frame_bg),
            BorderColor(theme.border_bright),
            GlobalZIndex(95),
            Visibility::Hidden,
        ))
        .id();

    let title_bar = commands
        .spawn((
            VguiTitleBar { window: root },
            Button,
            Node {
                width: Val::Percent(100.0),
                height: Val::Px(22.0),
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                padding: UiRect::horizontal(Val::Px(4.0)),
                border: UiRect::bottom(Val::Px(1.0)),
                ..default()
            },
            BackgroundColor(theme.control_dark_bg),
            BorderColor(theme.border_dark),
        ))
        .with_children(|bar| {
            bar.spawn((
                Text::new("COUNTER-STRIKE 1.6"),
                TextFont {
                    font: engine_font.clone(),
                    font_size: 11.5,
                    font_smoothing: bevy::text::FontSmoothing::None,
                },
                TextColor(theme.accent_gold),
            ));
            bar.spawn((
                VguiCloseButton {
                    window: root,
                    kind: VguiWindowKind::GameMenu,
                },
                Button,
                Node {
                    width: Val::Px(18.0),
                    height: Val::Px(16.0),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    border: UiRect::all(Val::Px(1.0)),
                    ..default()
                },
                BackgroundColor(theme.button_bg),
                BorderColor(theme.border_bright),
            ))
            .with_children(|btn| {
                btn.spawn((
                    Text::new("X"),
                    TextFont {
                        font: ui_font.clone(),
                        font_size: 10.0,
                        font_smoothing: bevy::text::FontSmoothing::None,
                    },
                    TextColor(theme.button_text),
                ));
            });
        })
        .id();
    commands.entity(root).add_child(title_bar);

    let items = [
        ("Resume Game", VguiGameMenuAction::Resume),
        ("Restart Round", VguiGameMenuAction::RestartRound),
        ("Developer Console", VguiGameMenuAction::ToggleConsole),
        ("Quit", VguiGameMenuAction::Quit),
    ];
    for (label, action) in items {
        let btn = commands
            .spawn((
                action,
                Button,
                Node {
                    width: Val::Percent(100.0),
                    height: Val::Px(24.0),
                    justify_content: JustifyContent::FlexStart,
                    align_items: AlignItems::Center,
                    padding: UiRect::horizontal(Val::Px(8.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    ..default()
                },
                BackgroundColor(theme.button_bg),
                BorderColor(theme.border_dark),
            ))
            .with_children(|b| {
                b.spawn((
                    Text::new(label),
                    TextFont {
                        font: ui_font.clone(),
                        font_size: 12.0,
                        font_smoothing: bevy::text::FontSmoothing::None,
                    },
                    TextColor(theme.button_text),
                ));
            })
            .id();
        commands.entity(root).add_child(btn);
    }

    commands.insert_resource(theme);
}

fn toggle_game_menu_system(
    keyboard: Res<ButtonInput<KeyCode>>,
    mut menu_state: ResMut<VguiGameMenuState>,
    console_opt: Option<Res<ConsoleOverlayState>>,
    buy_opt: Option<Res<crate::combat::buy::BuyMenuState>>,
    mut root_q: Query<&mut Visibility, With<VguiGameMenuRoot>>,
) {
    let console_open = console_opt.as_ref().is_some_and(|c| c.open);
    let buy_open = buy_opt
        .as_ref()
        .is_some_and(|b| b.category != crate::combat::buy::BuyMenuCategory::Closed);
    if keyboard.just_pressed(KeyCode::Escape) && !console_open && !buy_open {
        menu_state.open = !menu_state.open;
    }
    let target = if menu_state.open {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    for mut vis in &mut root_q {
        if *vis != target {
            *vis = target;
        }
    }
}

fn vgui_window_drag_system(
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    title_q: Query<(&Interaction, &VguiTitleBar)>,
    mut win_q: Query<(&mut Node, &mut VguiDraggableWindow)>,
) {
    let Ok(win) = windows.get_single() else {
        return;
    };
    let Some(cursor) = win.cursor_position() else {
        for (_, mut drag) in &mut win_q {
            drag.dragging = false;
        }
        return;
    };

    for (interaction, title) in &title_q {
        if *interaction == Interaction::Pressed
            && mouse.just_pressed(MouseButton::Left)
            && let Ok((node, mut drag)) = win_q.get_mut(title.window)
        {
            let left = match node.left {
                Val::Px(v) => v,
                _ => 48.0,
            };
            let top = match node.top {
                Val::Px(v) => v,
                _ => 48.0,
            };
            drag.dragging = true;
            drag.drag_offset = cursor - Vec2::new(left, top);
        }
    }

    if !mouse.pressed(MouseButton::Left) {
        for (_, mut drag) in &mut win_q {
            drag.dragging = false;
        }
        return;
    }

    for (mut node, drag) in &mut win_q {
        if drag.dragging {
            let next = cursor - drag.drag_offset;
            node.left = Val::Px(next.x.clamp(0.0, (win.width() - 80.0).max(0.0)));
            node.top = Val::Px(next.y.clamp(0.0, (win.height() - 40.0).max(0.0)));
            node.bottom = Val::Auto;
        }
    }
}

fn vgui_close_button_system(
    theme: Res<VguiTheme>,
    mut btn_q: Query<(&Interaction, &VguiCloseButton, &mut BackgroundColor), Changed<Interaction>>,
    mut menu_state: ResMut<VguiGameMenuState>,
    mut console_opt: Option<ResMut<ConsoleOverlayState>>,
    mut win_vis_q: Query<&mut Visibility, With<HudConsoleRoot>>,
) {
    for (interaction, close_btn, mut bg) in &mut btn_q {
        match interaction {
            Interaction::Pressed => {
                bg.0 = theme.control_dark_bg;
                match close_btn.kind {
                    VguiWindowKind::GameMenu => menu_state.open = false,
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
            Interaction::Hovered => bg.0 = theme.button_armed_bg,
            Interaction::None => bg.0 = theme.button_bg,
        }
    }
}

fn vgui_game_menu_button_system(
    theme: Res<VguiTheme>,
    mut btn_q: Query<
        (
            &Interaction,
            &VguiGameMenuAction,
            &mut BackgroundColor,
            &Children,
        ),
        Changed<Interaction>,
    >,
    mut text_q: Query<&mut TextColor>,
    mut menu_state: ResMut<VguiGameMenuState>,
    mut console_opt: Option<ResMut<ConsoleOverlayState>>,
    mut reset_events: EventWriter<crate::entity::RoundResetEvent>,
    mut exit_events: EventWriter<AppExit>,
) {
    for (interaction, action, mut bg, children) in &mut btn_q {
        let text_col = match interaction {
            Interaction::Pressed => {
                bg.0 = theme.control_dark_bg;
                match action {
                    VguiGameMenuAction::Resume => menu_state.open = false,
                    VguiGameMenuAction::ToggleConsole => {
                        menu_state.open = false;
                        if let Some(ref mut c) = console_opt {
                            c.open = !c.open;
                        }
                    }
                    VguiGameMenuAction::RestartRound => {
                        menu_state.open = false;
                        reset_events.send(crate::entity::RoundResetEvent);
                    }
                    VguiGameMenuAction::Quit => {
                        exit_events.send(AppExit::Success);
                    }
                }
                theme.button_armed_text
            }
            Interaction::Hovered => {
                bg.0 = theme.button_armed_bg;
                theme.button_armed_text
            }
            Interaction::None => {
                bg.0 = theme.button_bg;
                theme.button_text
            }
        };
        for &child in children {
            if let Ok(mut tc) = text_q.get_mut(child) {
                tc.0 = text_col;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_tracker_scheme_colors_and_base_settings() {
        let sample = r#"
        Scheme
        {
            Colors
            {
                "DarkGreen" "62 70 55 255"
                "OliveGreen" "76 88 68 255"
                "Gold" "196 181 80 255"
            }
            BaseSettings
            {
                "Frame.BgColor" "OliveGreen"
                "ControlDarkBG" "DarkGreen"
                "Label.TextBrightColor" "Gold"
            }
        }
        "#;
        let theme = VguiTheme::from_scheme_str(sample);
        assert_eq!(theme.frame_bg, Color::srgba_u8(76, 88, 68, 255));
        assert_eq!(theme.control_dark_bg, Color::srgba_u8(62, 70, 55, 255));
        assert_eq!(theme.accent_gold, Color::srgba_u8(196, 181, 80, 255));
    }
}
