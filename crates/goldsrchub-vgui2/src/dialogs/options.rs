//! VGUI2 OptionsDialog (Keyboard, Mouse, Audio, Video, Multiplayer tabs).

use bevy::prelude::*;

use super::{DialogButtonAction, VguiDialogsModel, spawn_dialog_button, spawn_vgui_dialog_shell};
use crate::VguiWindowKind;
use crate::contracts::{LiveCvarView, VguiDialogState};
use crate::scheme::VguiSchemes;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OptionsTab {
    #[default]
    Keyboard,
    Mouse,
    Audio,
    Video,
    Multiplayer,
}

#[derive(Debug, Clone)]
pub struct KeyBindRowState {
    pub context: String,
    pub action: String,
    pub label: &'static str,
    pub trigger: String,
}

#[derive(Component)]
pub struct VguiOptionsDialogRoot;
#[derive(Component)]
pub struct VguiOptionsBodyText;

pub(super) fn default_cs16_bind_rows() -> Vec<KeyBindRowState> {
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

#[allow(clippy::too_many_lines)]
pub(super) fn spawn_options_dialog(
    commands: &mut Commands,
    schemes: &VguiSchemes,
    font: Handle<Font>,
    text_col: Color,
) {
    let (opt_root, opt_body) = spawn_vgui_dialog_shell(
        commands,
        schemes,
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
                schemes,
                font.clone(),
                "Keyboard",
                DialogButtonAction::SelectOptionsTab(OptionsTab::Keyboard),
            );
            spawn_dialog_button(
                tabs,
                schemes,
                font.clone(),
                "Mouse",
                DialogButtonAction::SelectOptionsTab(OptionsTab::Mouse),
            );
            spawn_dialog_button(
                tabs,
                schemes,
                font.clone(),
                "Audio",
                DialogButtonAction::SelectOptionsTab(OptionsTab::Audio),
            );
            spawn_dialog_button(
                tabs,
                schemes,
                font.clone(),
                "Video",
                DialogButtonAction::SelectOptionsTab(OptionsTab::Video),
            );
            spawn_dialog_button(
                tabs,
                schemes,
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
                schemes,
                font.clone(),
                "Rebind...",
                DialogButtonAction::RebindNextAction,
            );
            spawn_dialog_button(
                row,
                schemes,
                font.clone(),
                "Sens -",
                DialogButtonAction::SensitivityDelta(-0.5),
            );
            spawn_dialog_button(
                row,
                schemes,
                font.clone(),
                "Sens +",
                DialogButtonAction::SensitivityDelta(0.5),
            );
            spawn_dialog_button(
                row,
                schemes,
                font.clone(),
                "RawInput",
                DialogButtonAction::ToggleRawInput,
            );
            spawn_dialog_button(
                row,
                schemes,
                font.clone(),
                "Vol -",
                DialogButtonAction::VolumeDelta(-0.1),
            );
            spawn_dialog_button(
                row,
                schemes,
                font.clone(),
                "Vol +",
                DialogButtonAction::VolumeDelta(0.1),
            );
            spawn_dialog_button(
                row,
                schemes,
                font.clone(),
                "Res",
                DialogButtonAction::CycleResolution,
            );
            spawn_dialog_button(
                row,
                schemes,
                font.clone(),
                "Fullscreen",
                DialogButtonAction::ToggleFullscreen,
            );
            spawn_dialog_button(
                row,
                schemes,
                font.clone(),
                "RightHand",
                DialogButtonAction::ToggleRightHand,
            );
            spawn_dialog_button(
                row,
                schemes,
                font.clone(),
                "OK",
                DialogButtonAction::CloseOptions,
            );
        });
    });
}

pub(super) fn format_options_body(model: &VguiDialogsModel, cvars: &LiveCvarView) -> String {
    match model.options_tab {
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
    }
}

pub(super) fn handle_options_action(
    action: DialogButtonAction,
    model: &mut VguiDialogsModel,
    cvars: &mut LiveCvarView,
    dialogs: &mut VguiDialogState,
) -> Option<DialogButtonAction> {
    match action {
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
        DialogButtonAction::ToggleFullscreen => cvars.fullscreen = !cvars.fullscreen,
        DialogButtonAction::GammaDelta(d) => cvars.gamma = (cvars.gamma + d).clamp(0.5, 3.0),
        DialogButtonAction::VolumeDelta(d) => cvars.volume = (cvars.volume + d).clamp(0.0, 1.0),
        DialogButtonAction::MusicVolumeDelta(d) => {
            cvars.mp3volume = (cvars.mp3volume + d).clamp(0.0, 1.0);
        }
        DialogButtonAction::ToggleRightHand => cvars.cl_righthand = !cvars.cl_righthand,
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
        other => return Some(other),
    }
    None
}
