//! Thin Bevy adapter plugin bridging `goldsrchub-app` engine/gameplay state
//! with the standalone `goldsrchub-vgui2` crate.

use bevy::prelude::*;
use goldsrc_game_cstrike::CsTeam;

pub use goldsrchub_vgui2::{
    BindChangeEvent, ClassSelectRequestEvent, ConnectionState, LiveCvarView, LoadMapRequestEvent,
    TeamSelectRequestEvent, UiDisconnectEvent, UiFocusState, Vgui2Plugin as CoreVgui2Plugin,
    VguiAudioEvent, VguiBuyActionEvent, VguiBuyCategory, VguiBuyMenuBridge, VguiCloseButton,
    VguiCloseIconSlot, VguiConsoleBridge, VguiConsoleSubmitButton, VguiDialogState,
    VguiDownIconSlot, VguiDraggableWindow, VguiFontResources, VguiGameMenuState, VguiIcons,
    VguiInGameActiveButtons, VguiLocalization, VguiMatchViewModel, VguiPlayerInfo,
    VguiResizeHandle, VguiResizerIconSlot, VguiRoundResetEvent, VguiSchemes, VguiSearchPaths,
    VguiSteamIconSlot, VguiTeamClassState, VguiTitleBar, VguiUpIconSlot, VguiWindowKind, contracts,
    dialogs, game_menu, ingame_menus, res_layout, scheme, scoreboard, vdf,
};

use crate::audio::{GameSearchPaths, GoldSrcAudioBank};
use crate::camera::SpectatorCamera;
use crate::combat::{BuyMenuCategory, BuyMenuState};
use crate::cvar::CvarRegistry;
use crate::entity::RoundResetEvent;
use crate::hud::text_channels::{
    ConsoleOverlayState, CsGameRulesState, HudConsoleTitleText, HudFontResources,
};
use crate::hud::{
    HudBuyRequestEvent, HudConsoleCloseBtnTag, HudConsoleCloseIconTag, HudConsoleDownIconTag,
    HudConsoleResizeHandleTag, HudConsoleResizerIconTag, HudConsoleSteamIconTag,
    HudConsoleSubmitBtnTag, HudConsoleTitleBarTag, HudConsoleUpIconTag, HudConsoleWindowTag,
};
use crate::level::CurrentMapInfo;
use crate::player::{CameraControlMode, PlayerController};

pub struct Vgui2Plugin;

impl Plugin for Vgui2Plugin {
    fn build(&self, app: &mut App) {
        if let Some(sp) = app.world().get_resource::<GameSearchPaths>().cloned() {
            app.insert_resource(VguiSearchPaths(sp.dirs));
        }
        app.init_resource::<BuyMenuState>();
        app.add_event::<RoundResetEvent>();
        app.add_plugins(CoreVgui2Plugin);
        app.add_systems(
            PostStartup,
            (sync_vgui_fonts_system, wire_hud_console_vgui_tags_system).chain(),
        );
        app.add_systems(
            PreUpdate,
            (
                sync_vgui_search_paths_system,
                sync_vgui_fonts_system,
                sync_vgui_match_view_model_system,
                sync_console_to_vgui_system,
                sync_buy_to_vgui_system,
                sync_cvars_to_live_view_system,
            ),
        );
        app.add_systems(
            PostUpdate,
            (
                sync_vgui_to_console_system,
                sync_vgui_to_buy_system,
                sync_live_view_to_cvars_system,
                forward_vgui_round_reset_system,
                forward_vgui_buy_actions_system,
                handle_vgui_team_class_events_system,
                play_vgui_audio_events_system,
            ),
        );
    }
}

fn sync_vgui_search_paths_system(
    sp_opt: Option<Res<GameSearchPaths>>,
    mut vgui_sp: ResMut<VguiSearchPaths>,
) {
    if let Some(sp) = sp_opt
        && sp.is_changed()
    {
        vgui_sp.0.clone_from(&sp.dirs);
    }
}

fn sync_vgui_fonts_system(
    hud_fonts_opt: Option<Res<HudFontResources>>,
    mut vgui_fonts: ResMut<VguiFontResources>,
) {
    if let Some(hf) = hud_fonts_opt
        && (hf.is_changed() || vgui_fonts.regular != hf.ui_font)
    {
        vgui_fonts.regular = hf.ui_font.clone();
        vgui_fonts.bold = hf.engine_font.clone();
        vgui_fonts.mono = hf.ui_font.clone();
    }
}

#[allow(clippy::too_many_arguments)]
fn wire_hud_console_vgui_tags_system(
    mut commands: Commands,
    win_q: Query<Entity, With<HudConsoleWindowTag>>,
    bar_q: Query<(Entity, &HudConsoleTitleBarTag)>,
    close_q: Query<(Entity, &HudConsoleCloseBtnTag)>,
    submit_q: Query<Entity, With<HudConsoleSubmitBtnTag>>,
    resize_q: Query<(Entity, &HudConsoleResizeHandleTag)>,
    steam_q: Query<Entity, With<HudConsoleSteamIconTag>>,
    close_icon_q: Query<Entity, With<HudConsoleCloseIconTag>>,
    resizer_icon_q: Query<Entity, With<HudConsoleResizerIconTag>>,
    up_icon_q: Query<Entity, With<HudConsoleUpIconTag>>,
    down_icon_q: Query<Entity, With<HudConsoleDownIconTag>>,
) {
    for ent in &win_q {
        commands.entity(ent).insert((
            VguiWindowKind::Console,
            VguiDraggableWindow {
                min_size: Vec2::new(260.0, 180.0),
                ..default()
            },
        ));
    }
    for (ent, tag) in &bar_q {
        commands
            .entity(ent)
            .insert(VguiTitleBar { window: tag.window });
    }
    for (ent, tag) in &close_q {
        commands.entity(ent).insert(VguiCloseButton {
            window: tag.window,
            kind: VguiWindowKind::Console,
        });
    }
    for ent in &submit_q {
        commands.entity(ent).insert(VguiConsoleSubmitButton);
    }
    for (ent, tag) in &resize_q {
        commands
            .entity(ent)
            .insert(VguiResizeHandle { window: tag.window });
    }
    for ent in &steam_q {
        commands.entity(ent).insert(VguiSteamIconSlot);
    }
    for ent in &close_icon_q {
        commands.entity(ent).insert(VguiCloseIconSlot);
    }
    for ent in &resizer_icon_q {
        commands.entity(ent).insert(VguiResizerIconSlot);
    }
    for ent in &up_icon_q {
        commands.entity(ent).insert(VguiUpIconSlot);
    }
    for ent in &down_icon_q {
        commands.entity(ent).insert(VguiDownIconSlot);
    }
}

fn sync_console_to_vgui_system(
    console_opt: Option<Res<ConsoleOverlayState>>,
    mut bridge: ResMut<VguiConsoleBridge>,
    loc: Res<VguiLocalization>,
    mut title_q: Query<&mut Text, With<HudConsoleTitleText>>,
) {
    if let Some(c) = console_opt {
        bridge.open = c.open;
    }
    let console_title = loc.resolve("#GameUI_Console");
    for mut txt in &mut title_q {
        if **txt != console_title {
            (**txt) = console_title.to_string();
        }
    }
}

fn sync_vgui_to_console_system(
    bridge: Res<VguiConsoleBridge>,
    mut console_opt: Option<ResMut<ConsoleOverlayState>>,
) {
    if let Some(ref mut c) = console_opt {
        if bridge.is_changed() && c.open != bridge.open {
            c.open = bridge.open;
        }
        if bridge.submit_requested {
            c.submit_requested = true;
        }
    }
}

fn to_vgui_buy_cat(cat: BuyMenuCategory) -> VguiBuyCategory {
    match cat {
        BuyMenuCategory::Closed => VguiBuyCategory::Closed,
        BuyMenuCategory::Main => VguiBuyCategory::Main,
        BuyMenuCategory::Pistols => VguiBuyCategory::Pistols,
        BuyMenuCategory::Shotguns => VguiBuyCategory::Shotguns,
        BuyMenuCategory::Smgs => VguiBuyCategory::Smgs,
        BuyMenuCategory::Rifles => VguiBuyCategory::Rifles,
        BuyMenuCategory::MachineGuns => VguiBuyCategory::MachineGuns,
        BuyMenuCategory::Equipment => VguiBuyCategory::Equipment,
    }
}

fn from_vgui_buy_cat(cat: VguiBuyCategory) -> BuyMenuCategory {
    match cat {
        VguiBuyCategory::Closed => BuyMenuCategory::Closed,
        VguiBuyCategory::Main => BuyMenuCategory::Main,
        VguiBuyCategory::Pistols => BuyMenuCategory::Pistols,
        VguiBuyCategory::Shotguns => BuyMenuCategory::Shotguns,
        VguiBuyCategory::Smgs => BuyMenuCategory::Smgs,
        VguiBuyCategory::Rifles => BuyMenuCategory::Rifles,
        VguiBuyCategory::MachineGuns => BuyMenuCategory::MachineGuns,
        VguiBuyCategory::Equipment => BuyMenuCategory::Equipment,
    }
}

fn sync_buy_to_vgui_system(buy_menu: Res<BuyMenuState>, mut bridge: ResMut<VguiBuyMenuBridge>) {
    if buy_menu.is_changed() {
        bridge.category = to_vgui_buy_cat(buy_menu.category);
    }
}

fn sync_vgui_to_buy_system(bridge: Res<VguiBuyMenuBridge>, mut buy_menu: ResMut<BuyMenuState>) {
    if bridge.is_changed() {
        let mapped = from_vgui_buy_cat(bridge.category);
        if buy_menu.category != mapped {
            buy_menu.category = mapped;
        }
    }
}

fn sync_vgui_match_view_model_system(
    map_opt: Option<Res<CurrentMapInfo>>,
    rules_opt: Option<Res<CsGameRulesState>>,
    player_q: Query<&PlayerController>,
    mut vm: ResMut<VguiMatchViewModel>,
) {
    if let Some(ref map) = map_opt {
        vm.map_name.clone_from(&map.map_name);
    }
    if let Some(ref rules) = rules_opt {
        vm.t_score = rules.rules.t_score;
        vm.ct_score = rules.rules.ct_score;
    }
    if let Ok(p) = player_q.get_single() {
        vm.local_team = p.team;
        vm.local_money = p.money;
        vm.local_alive = p.health > 0.0;
        vm.local_has_defuser = p.has_defuser;
    }
}

fn sync_cvars_to_live_view_system(
    cvars_opt: Option<Res<CvarRegistry>>,
    mut view: ResMut<LiveCvarView>,
) {
    let Some(cvars) = cvars_opt else {
        return;
    };
    if !cvars.is_changed() {
        return;
    }
    if let Some(e) = cvars.get("sensitivity") {
        view.sensitivity = e.float_value;
    }
    if let Some(e) = cvars.get("m_rawinput") {
        view.m_rawinput = e.as_bool();
    }
    if let Some(e) = cvars.get("m_filter") {
        view.m_filter = e.as_bool();
    }
    if let Some(e) = cvars.get("cl_righthand") {
        view.cl_righthand = e.as_bool();
    }
    if let Some(e) = cvars.get("cl_crosshair_translucent") {
        view.cl_crosshair_translucent = e.as_bool();
    }
    if let Some(e) = cvars.get("volume") {
        view.volume = e.float_value;
    }
    if let Some(e) = cvars.get("mp3volume") {
        view.mp3volume = e.float_value;
    }
    if let Some(e) = cvars.get("gamma") {
        view.gamma = e.float_value;
    }
}

fn sync_live_view_to_cvars_system(
    view: Res<LiveCvarView>,
    mut cvars_opt: Option<ResMut<CvarRegistry>>,
) {
    let Some(ref mut cvars) = cvars_opt else {
        return;
    };
    if !view.is_changed() {
        return;
    }
    cvars.set("sensitivity", &format!("{:.2}", view.sensitivity));
    cvars.set("m_rawinput", if view.m_rawinput { "1" } else { "0" });
    cvars.set("m_filter", if view.m_filter { "1" } else { "0" });
    cvars.set("cl_righthand", if view.cl_righthand { "1" } else { "0" });
    cvars.set(
        "cl_crosshair_translucent",
        if view.cl_crosshair_translucent {
            "1"
        } else {
            "0"
        },
    );
    cvars.set("volume", &format!("{:.2}", view.volume));
    cvars.set("mp3volume", &format!("{:.2}", view.mp3volume));
    cvars.set("gamma", &format!("{:.2}", view.gamma));
}

fn forward_vgui_round_reset_system(
    mut vgui_reset: EventReader<VguiRoundResetEvent>,
    mut app_reset: EventWriter<RoundResetEvent>,
) {
    for _ in vgui_reset.read() {
        app_reset.send(RoundResetEvent);
    }
}

fn forward_vgui_buy_actions_system(
    mut active_btns: ResMut<VguiInGameActiveButtons>,
    mut buy_events: EventWriter<HudBuyRequestEvent>,
) {
    if let Some(item) = active_btns.pending_buy_item.take() {
        buy_events.send(HudBuyRequestEvent { item });
    }
}

fn handle_vgui_team_class_events_system(
    mut team_ev: EventReader<TeamSelectRequestEvent>,
    mut class_ev: EventReader<ClassSelectRequestEvent>,
    mut player_q: Query<(&mut PlayerController, &mut SpectatorCamera)>,
    mut cam_mode: Option<ResMut<CameraControlMode>>,
) {
    let Ok((mut p, mut spec)) = player_q.get_single_mut() else {
        team_ev.clear();
        class_ev.clear();
        return;
    };
    for ev in team_ev.read() {
        p.team = ev.team;
        if ev.team == CsTeam::Spectator {
            spec.yaw = p.yaw;
            spec.pitch = p.pitch;
            spec.is_active = true;
            p.is_active = false;
            if let Some(ref mut cm) = cam_mode {
                **cm = CameraControlMode::Spectator;
            }
        }
    }
    for _ev in class_ev.read() {
        spec.is_active = false;
        p.is_active = true;
        if let Some(ref mut cm) = cam_mode {
            **cm = CameraControlMode::Player;
        }
    }
}

fn play_vgui_audio_events_system(
    mut commands: Commands,
    mut events: EventReader<VguiAudioEvent>,
    sp_opt: Option<Res<GameSearchPaths>>,
    mut bank_opt: Option<ResMut<GoldSrcAudioBank>>,
    mut sources_opt: Option<ResMut<Assets<AudioSource>>>,
) {
    let (Some(sp), Some(bank), Some(sources)) = (
        sp_opt.as_deref(),
        bank_opt.as_deref_mut(),
        sources_opt.as_deref_mut(),
    ) else {
        events.clear();
        return;
    };
    for ev in events.read() {
        if let Some(h) = bank.get_or_load_sound(&ev.sound_path, &sp.dirs, sources) {
            commands.spawn((AudioPlayer::new(h), PlaybackSettings::DESPAWN));
        }
    }
}
