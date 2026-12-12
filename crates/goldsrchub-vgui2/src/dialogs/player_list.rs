//! VGUI2 PlayerListDialog.

use bevy::prelude::*;
use goldsrc_game_cstrike::CsTeam;

use super::{DialogButtonAction, VguiDialogsModel, spawn_dialog_button, spawn_vgui_dialog_shell};
use crate::VguiWindowKind;
use crate::contracts::{VguiDialogState, VguiMatchViewModel};
use crate::scheme::VguiSchemes;

#[derive(Component)]
pub struct VguiPlayerListDialogRoot;
#[derive(Component)]
pub struct VguiPlayerListBodyText;

pub(super) fn spawn_player_list_dialog(
    commands: &mut Commands,
    schemes: &VguiSchemes,
    font: Handle<Font>,
    text_col: Color,
) {
    // 4. PlayerListDialog ("Текущие игроки")
    let (pl_root, pl_body) = spawn_vgui_dialog_shell(
        commands,
        schemes,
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
                schemes,
                font.clone(),
                "Mute / Unmute",
                DialogButtonAction::ToggleMuteFirstPlayer,
            );
            spawn_dialog_button(
                row,
                schemes,
                font,
                "Close",
                DialogButtonAction::ClosePlayerList,
            );
        });
    });
}

pub(super) fn format_player_list_body(
    model: &VguiDialogsModel,
    match_vm: &VguiMatchViewModel,
) -> String {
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
    lines.join("\n")
}

pub(super) fn handle_player_list_action(
    action: DialogButtonAction,
    model: &mut VguiDialogsModel,
    dialogs: &mut VguiDialogState,
    match_vm: &VguiMatchViewModel,
) -> Option<DialogButtonAction> {
    match action {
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
        other => return Some(other),
    }
    None
}
