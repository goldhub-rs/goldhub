//! VGUI2 CreateMultiplayerGameDialog.

use bevy::prelude::*;

use super::{DialogButtonAction, VguiDialogsModel, spawn_dialog_button, spawn_vgui_dialog_shell};
use crate::VguiWindowKind;
use crate::contracts::{LoadMapRequestEvent, VguiDialogState};
use crate::scheme::VguiSchemes;

#[derive(Component)]
pub struct VguiCreateGameDialogRoot;
#[derive(Component)]
pub struct VguiCreateGameBodyText;

pub(super) fn spawn_create_game_dialog(
    commands: &mut Commands,
    schemes: &VguiSchemes,
    font: Handle<Font>,
    text_col: Color,
) {
    let (cg_root, cg_body) = spawn_vgui_dialog_shell(
        commands,
        schemes,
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
                schemes,
                font.clone(),
                "< Prev Map",
                DialogButtonAction::PrevMap,
            );
            spawn_dialog_button(
                row,
                schemes,
                font.clone(),
                "Next Map >",
                DialogButtonAction::NextMap,
            );
            spawn_dialog_button(
                row,
                schemes,
                font.clone(),
                "Players -",
                DialogButtonAction::MaxPlayersDelta(-2),
            );
            spawn_dialog_button(
                row,
                schemes,
                font.clone(),
                "Players +",
                DialogButtonAction::MaxPlayersDelta(2),
            );
            spawn_dialog_button(
                row,
                schemes,
                font.clone(),
                "Toggle LAN",
                DialogButtonAction::ToggleLan,
            );
            spawn_dialog_button(
                row,
                schemes,
                font.clone(),
                "Start",
                DialogButtonAction::StartNewGame,
            );
            spawn_dialog_button(
                row,
                schemes,
                font.clone(),
                "Cancel",
                DialogButtonAction::CancelCreateGame,
            );
        });
    });
}

pub(super) fn format_create_game_body(model: &VguiDialogsModel) -> String {
    let map_name = model
        .available_maps
        .get(model.selected_map_idx)
        .map_or("de_dust2", String::as_str);
    format!(
        "Map: {map_name} ({}/{})\nHostname: {}\nMax Players: {}\nLAN Game (sv_lan): {}",
        model.selected_map_idx + 1,
        model.available_maps.len().max(1),
        model.create_hostname,
        model.create_max_players,
        if model.create_sv_lan { "1" } else { "0" }
    )
}

pub(super) fn handle_create_game_action(
    action: DialogButtonAction,
    model: &mut VguiDialogsModel,
    dialogs: &mut VguiDialogState,
    map_events: &mut EventWriter<LoadMapRequestEvent>,
) -> Option<DialogButtonAction> {
    match action {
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
                model.selected_map_idx = (model.selected_map_idx + 1) % model.available_maps.len();
            }
        }
        DialogButtonAction::MaxPlayersDelta(d) => {
            let next = i16::from(model.create_max_players) + i16::from(d);
            model.create_max_players = next.clamp(2, 32) as u8;
        }
        DialogButtonAction::ToggleLan => model.create_sv_lan = !model.create_sv_lan,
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
        other => return Some(other),
    }
    None
}
