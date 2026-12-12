//! VGUI2 ServerBrowserDialog.

use bevy::prelude::*;

use super::{DialogButtonAction, VguiDialogsModel, spawn_dialog_button, spawn_vgui_dialog_shell};
use crate::VguiWindowKind;
use crate::contracts::{LoadMapRequestEvent, VguiDialogState};
use crate::scheme::VguiSchemes;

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
pub struct ServerEntry {
    pub name: String,
    pub game: String,
    pub players: String,
    pub map: String,
    pub ping: u32,
    pub address: String,
}

#[derive(Component)]
pub struct VguiServerBrowserDialogRoot;
#[derive(Component)]
pub struct VguiServerBrowserBodyText;

pub(super) fn default_sample_servers() -> Vec<ServerEntry> {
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

#[allow(clippy::too_many_lines)]
pub(super) fn spawn_server_browser_dialog(
    commands: &mut Commands,
    schemes: &VguiSchemes,
    font: Handle<Font>,
    text_col: Color,
) {
    let (sb_root, sb_body) = spawn_vgui_dialog_shell(
        commands,
        schemes,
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
                schemes,
                font.clone(),
                "Internet",
                DialogButtonAction::SelectBrowserTab(ServerBrowserTab::Internet),
            );
            spawn_dialog_button(
                tabs,
                schemes,
                font.clone(),
                "Favorites",
                DialogButtonAction::SelectBrowserTab(ServerBrowserTab::Favorites),
            );
            spawn_dialog_button(
                tabs,
                schemes,
                font.clone(),
                "History",
                DialogButtonAction::SelectBrowserTab(ServerBrowserTab::History),
            );
            spawn_dialog_button(
                tabs,
                schemes,
                font.clone(),
                "Spectate",
                DialogButtonAction::SelectBrowserTab(ServerBrowserTab::Spectate),
            );
            spawn_dialog_button(
                tabs,
                schemes,
                font.clone(),
                "LAN",
                DialogButtonAction::SelectBrowserTab(ServerBrowserTab::Lan),
            );
            spawn_dialog_button(
                tabs,
                schemes,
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
                schemes,
                font.clone(),
                "Refresh",
                DialogButtonAction::RefreshServers,
            );
            spawn_dialog_button(
                row,
                schemes,
                font.clone(),
                "Filters",
                DialogButtonAction::ToggleFilterNonEmpty,
            );
            spawn_dialog_button(
                row,
                schemes,
                font.clone(),
                "Connect",
                DialogButtonAction::ConnectSelectedServer,
            );
            spawn_dialog_button(
                row,
                schemes,
                font.clone(),
                "Close",
                DialogButtonAction::CloseServerBrowser,
            );
        });
    });
}

pub(super) fn format_server_browser_body(model: &VguiDialogsModel) -> String {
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
    lines.join("\n")
}

pub(super) fn handle_server_browser_action(
    action: DialogButtonAction,
    model: &mut VguiDialogsModel,
    dialogs: &mut VguiDialogState,
    map_events: &mut EventWriter<LoadMapRequestEvent>,
) -> Option<DialogButtonAction> {
    match action {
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
        DialogButtonAction::CloseServerBrowser => dialogs.server_browser_open = false,
        other => return Some(other),
    }
    None
}
