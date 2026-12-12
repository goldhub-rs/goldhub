//! Shared contracts, events, view-models, and focus state for `goldsrchub-vgui2`.
//!
//! These types decouple VGUI2 UI systems from `goldsrchub-app` engine internals
//! and allow `goldsrchub-app` to synchronize state cleanly.

use std::path::PathBuf;

use bevy::prelude::*;
use goldsrc_game_cstrike::{BuyItem, CsTeam};

/// UI-level Buy Menu category state (including `Closed` and `Main` root menu).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VguiBuyCategory {
    #[default]
    Closed,
    Main,
    Pistols,
    Shotguns,
    Smgs,
    Rifles,
    MachineGuns,
    Equipment,
}

/// Client connection lifecycle state controlling Main Menu vs In-Game UI mode.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ConnectionState {
    #[default]
    Disconnected,
    Connecting,
    Connected,
}

/// Emitted by `CreateMultiplayerGameDialog` or `ServerBrowserDialog` to load a map/server.
#[derive(Event, Debug, Clone)]
pub struct LoadMapRequestEvent {
    pub map_name: String,
    pub hostname: String,
    pub max_players: u8,
    pub password: String,
    pub sv_lan: bool,
}

/// Emitted when the user clicks `Disconnect` in `GameMenu`.
#[derive(Event, Debug, Clone, Copy, Default)]
pub struct UiDisconnectEvent;

/// Emitted when the user rebinds or unbinds an action in `OptionsDialog`.
/// An empty `trigger` string means unbind.
#[derive(Event, Debug, Clone)]
pub struct BindChangeEvent {
    pub context: String,
    pub action: String,
    pub trigger: String,
}

/// Emitted when the user selects a team (or Auto-Assign) in `TeamMenu`.
#[derive(Event, Debug, Clone, Copy)]
pub struct TeamSelectRequestEvent {
    pub team: CsTeam,
    pub auto_assign: bool,
}

/// Emitted when the user selects a player class in `ClassMenu`.
#[derive(Event, Debug, Clone, Copy)]
pub struct ClassSelectRequestEvent {
    pub class_id: u8,
}

/// Emitted by VGUI2 menus when a local round reset is requested.
#[derive(Event, Debug, Clone, Copy, Default)]
pub struct VguiRoundResetEvent;

/// Emitted by VGUI2 widgets to trigger UI sound effects (`UI/buttonclick.wav`, etc.).
#[derive(Event, Debug, Clone)]
pub struct VguiAudioEvent {
    pub sound_path: String,
}

/// Emitted when a purchase is triggered from the VGUI2 Buy Menu.
#[derive(Event, Debug, Clone, Copy)]
pub struct VguiBuyActionEvent {
    pub item: BuyItem,
}

/// Ordered game search paths for resolving VGUI2 `.res`, `.txt`, `.tga`, and `.bsp` files.
#[derive(Resource, Debug, Clone, Default)]
pub struct VguiSearchPaths(pub Vec<PathBuf>);

/// Font handles synced from the host application for consistent text rendering.
#[derive(Resource, Debug, Clone, Default)]
pub struct VguiFontResources {
    pub regular: Handle<Font>,
    pub bold: Handle<Font>,
    pub mono: Handle<Font>,
}

/// Bridge resource synchronizing Console open/submit state between `goldsrchub-hud` and `goldsrchub-vgui2`.
#[derive(Resource, Debug, Clone, Default)]
pub struct VguiConsoleBridge {
    pub open: bool,
    pub submit_requested: bool,
}

/// Bridge resource synchronizing Buy Menu state between `goldsrchub-app` combat and `goldsrchub-vgui2`.
#[derive(Resource, Debug, Clone, Default)]
pub struct VguiBuyMenuBridge {
    pub category: VguiBuyCategory,
}

impl VguiBuyMenuBridge {
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.category != VguiBuyCategory::Closed
    }

    pub fn close(&mut self) {
        self.category = VguiBuyCategory::Closed;
    }
}

/// Single player row for Scoreboard and `PlayerListDialog`.
#[derive(Debug, Clone)]
pub struct VguiPlayerInfo {
    pub id: u32,
    pub name: String,
    pub team: CsTeam,
    pub class_name: String,
    pub frags: i32,
    pub deaths: i32,
    pub ping: u32,
    pub alive: bool,
    pub muted: bool,
}

/// Read-only match and local-player snapshot consumed by Scoreboard, Team/Class menus, and PlayerList.
#[derive(Resource, Debug, Clone, Default)]
pub struct VguiMatchViewModel {
    pub map_name: String,
    pub local_player_name: String,
    pub local_team: CsTeam,
    pub local_money: i32,
    pub local_alive: bool,
    pub local_has_defuser: bool,
    pub local_frags: i32,
    pub local_deaths: i32,
    pub local_ping: u32,
    pub t_score: u32,
    pub ct_score: u32,
    pub players: Vec<VguiPlayerInfo>,
}

/// Live Cvar view synchronized bidirectionally between `OptionsDialog` and `CvarRegistry`.
#[allow(clippy::struct_excessive_bools)]
#[derive(Resource, Debug, Clone)]
pub struct LiveCvarView {
    pub sensitivity: f32,
    pub m_rawinput: bool,
    pub m_filter: bool,
    pub cl_righthand: bool,
    pub cl_crosshair_color: String,
    pub cl_crosshair_size: String,
    pub cl_crosshair_translucent: bool,
    pub volume: f32,
    pub mp3volume: f32,
    pub gamma: f32,
    pub width: u32,
    pub height: u32,
    pub fullscreen: bool,
    pub hostname: String,
    pub sv_lan: bool,
    pub maxplayers: u8,
    pub pending_commands: Vec<String>,
}

impl Default for LiveCvarView {
    fn default() -> Self {
        Self {
            sensitivity: 3.0,
            m_rawinput: true,
            m_filter: false,
            cl_righthand: true,
            cl_crosshair_color: "50 250 50".to_string(),
            cl_crosshair_size: "auto".to_string(),
            cl_crosshair_translucent: true,
            volume: 0.8,
            mp3volume: 0.6,
            gamma: 1.8,
            width: 1024,
            height: 768,
            fullscreen: false,
            hostname: "Counter-Strike 1.6 Server".to_string(),
            sv_lan: false,
            maxplayers: 16,
            pending_commands: Vec::new(),
        }
    }
}

/// Tracks open GameUI modal/floating dialogs.
#[allow(clippy::struct_excessive_bools)]
#[derive(Resource, Debug, Clone, Default)]
pub struct VguiDialogState {
    pub options_open: bool,
    pub create_game_open: bool,
    pub server_browser_open: bool,
    pub player_list_open: bool,
}

impl VguiDialogState {
    #[must_use]
    pub const fn any_open(&self) -> bool {
        self.options_open
            || self.create_game_open
            || self.server_browser_open
            || self.player_list_open
    }

    pub fn close_all(&mut self) {
        self.options_open = false;
        self.create_game_open = false;
        self.server_browser_open = false;
        self.player_list_open = false;
    }
}

/// Unified UI input-blocking state consumed by gameplay/input systems.
#[allow(clippy::struct_excessive_bools)]
#[derive(Resource, Debug, Clone, Copy, Default)]
pub struct UiFocusState {
    pub console_open: bool,
    pub game_menu_open: bool,
    pub team_class_open: bool,
    pub buy_menu_open: bool,
    pub dialog_open: bool,
}

impl UiFocusState {
    /// Returns `true` when any UI overlay blocks weapon firing, `+use`, or slot hotkeys.
    #[must_use]
    pub const fn any_blocking_ui(&self) -> bool {
        self.console_open
            || self.game_menu_open
            || self.team_class_open
            || self.buy_menu_open
            || self.dialog_open
    }

    /// Returns `true` when UI blocks player movement (`buy_menu_open` allows buy-while-moving).
    #[must_use]
    pub const fn blocks_movement(&self) -> bool {
        self.console_open || self.game_menu_open || self.team_class_open || self.dialog_open
    }
}
