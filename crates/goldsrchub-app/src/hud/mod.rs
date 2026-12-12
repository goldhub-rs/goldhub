//! Thin Bevy adapter plugin bridging `goldsrchub-app` engine/gameplay state
//! with the standalone `goldsrchub-hud` crate.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use goldsrc_engine_api::UiBackend;
use goldsrc_game_cstrike::{BuyItem, CsTeam, WeaponId, get_weapon_def};

pub use goldsrchub_hud::{
    CrosshairCvars, CrosshairSize, DeathNoticeEvent, HUD_ADDITIVE_SHADER_HANDLE,
    HudAdditiveMaterial, HudAudioEvent, HudBlinkAcct, HudBuyCategory, HudBuyMenuBridge,
    HudBuyRequestEvent, HudConnectionState, HudConsoleCloseBtnTag, HudConsoleCloseIconTag,
    HudConsoleDownIconTag, HudConsoleResizeHandleTag, HudConsoleResizerIconTag,
    HudConsoleSteamIconTag, HudConsoleSubmitBtnTag, HudConsoleTitleBarTag, HudConsoleUpIconTag,
    HudConsoleWindowTag, HudCvarCommandQueue, HudDroppedWeapon, HudHostage, HudPlantedC4,
    HudRoundResetEvent, HudSearchPaths, HudViewModel, HudWeaponSlotInfo, ItemPickupEvent, radar,
    text_channels, view_model,
};

use crate::audio::{GameSearchPaths, GoldSrcAudioBank};
use crate::combat::recoil::PlayerRecoil;
use crate::combat::weapon::{
    ActiveWeaponState, DroppedWeapon, PendingWeaponSelection, PlantedC4, PlayerWeaponInventory,
};
use crate::combat::{BuyMenuCategory, BuyMenuState, execute_buy_transaction, parse_buy_alias};
use crate::cvar::CvarRegistry;
use crate::entity::{BombMapParams, RoundResetEvent, ScenarioMapData};
use crate::level::CurrentMapInfo;
use crate::player::{CameraControlMode, CameraPerspective, PlayerController, PlayerFlashlight};
use crate::studio::world_entity::HostageEntity;

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        if let Some(sp) = app.world().get_resource::<GameSearchPaths>().cloned() {
            app.insert_resource(HudSearchPaths(sp.dirs));
        }
        app.init_resource::<BuyMenuState>();
        app.init_resource::<radar::HudRadarBackend>();
        app.add_event::<RoundResetEvent>();
        app.add_plugins(goldsrchub_hud::HudPlugin);
        app.add_systems(
            PreUpdate,
            (
                sync_hud_search_paths_system,
                sync_hud_view_model_system,
                sync_buy_menu_to_hud_system,
            ),
        );
        app.add_systems(
            PostUpdate,
            (
                sync_hud_to_buy_menu_system,
                process_hud_buy_requests_system,
                process_hud_cvar_commands_system,
                forward_hud_round_reset_system,
                play_hud_audio_events_system,
                sync_radar_backend_system,
            ),
        );
    }
}

fn sync_hud_search_paths_system(
    sp_opt: Option<Res<GameSearchPaths>>,
    mut hud_sp: ResMut<HudSearchPaths>,
) {
    if let Some(sp) = sp_opt
        && sp.is_changed()
    {
        hud_sp.0.clone_from(&sp.dirs);
    }
}

#[derive(SystemParam)]
struct HudSyncContext<'w, 's> {
    conn_opt: Option<Res<'w, goldsrchub_vgui2::ConnectionState>>,
    menu_opt: Option<Res<'w, goldsrchub_vgui2::VguiGameMenuState>>,
    team_opt: Option<Res<'w, goldsrchub_vgui2::VguiTeamClassState>>,
    mode_opt: Option<Res<'w, CameraControlMode>>,
    persp_opt: Option<Res<'w, CameraPerspective>>,
    map_opt: Option<Res<'w, CurrentMapInfo>>,
    scenario_opt: Option<Res<'w, ScenarioMapData>>,
    bomb_opt: Option<Res<'w, BombMapParams>>,
    cvars_opt: Option<Res<'w, CvarRegistry>>,
    pending_opt: Option<Res<'w, PendingWeaponSelection>>,
    player_q: Query<'w, 's, &'static PlayerController>,
    fl_q: Query<'w, 's, &'static PlayerFlashlight>,
    weapon_q: Query<'w, 's, (&'static ActiveWeaponState, &'static PlayerRecoil)>,
    inv_q: Query<'w, 's, &'static PlayerWeaponInventory>,
    c4_q: Query<'w, 's, (&'static GlobalTransform, &'static PlantedC4)>,
    hostage_q: Query<'w, 's, (&'static GlobalTransform, &'static HostageEntity)>,
    dropped_q: Query<'w, 's, (&'static GlobalTransform, &'static DroppedWeapon)>,
}

#[allow(clippy::too_many_lines)]
fn sync_hud_view_model_system(
    ctx: HudSyncContext,
    mut hud_conn: ResMut<HudConnectionState>,
    mut vm: ResMut<HudViewModel>,
) {
    if let Some(conn) = ctx.conn_opt {
        let mapped = match *conn {
            goldsrchub_vgui2::ConnectionState::Disconnected => HudConnectionState::Disconnected,
            goldsrchub_vgui2::ConnectionState::Connecting => HudConnectionState::Connecting,
            goldsrchub_vgui2::ConnectionState::Connected => HudConnectionState::Connected,
        };
        if *hud_conn != mapped {
            *hud_conn = mapped;
        }
    } else if *hud_conn != HudConnectionState::Connected {
        *hud_conn = HudConnectionState::Connected;
    }

    vm.vgui_game_menu_open = ctx.menu_opt.as_ref().is_some_and(|m| m.open);
    vm.vgui_team_class_open = ctx
        .team_opt
        .as_ref()
        .is_some_and(|t| **t != goldsrchub_vgui2::VguiTeamClassState::Closed);

    vm.camera_first_person = ctx
        .mode_opt
        .as_ref()
        .is_some_and(|m| **m == CameraControlMode::Player)
        && ctx
            .persp_opt
            .as_ref()
            .is_some_and(|p| **p == CameraPerspective::FirstPerson);

    if let Some(ref map) = ctx.map_opt {
        vm.map_name.clone_from(&map.map_name);
    }

    if let Some(ref cvars) = ctx.cvars_opt {
        vm.cl_righthand = cvars
            .get("cl_righthand")
            .is_none_or(crate::cvar::CvarEntry::as_bool);
    }

    if let (Some(scen), Some(bomb)) = (ctx.scenario_opt.as_ref(), ctx.bomb_opt.as_ref()) {
        vm.scenario_flags.has_bomb_target = scen.has_bomb_target;
        vm.scenario_flags.has_bomb_zone = scen.has_bomb_zone;
        vm.scenario_flags.has_rescue_zone = scen.has_rescue_zone;
        vm.scenario_flags.has_vip_safety_zone = scen.has_vip_safety_zone;
        vm.scenario_flags.has_escape_zone = scen.has_escape_zone;
        vm.scenario_flags.has_buy_zone = scen.has_buy_zone;
        vm.scenario_flags.ct_cant_buy = bomb.ct_cant_buy;
        vm.scenario_flags.t_cant_buy = bomb.t_cant_buy;
        vm.scenario_flags.bomb_radius = bomb.bomb_radius;
    }

    if let Ok(p) = ctx.player_q.get_single() {
        vm.is_active = p.is_active;
        vm.is_spectator = p.team == CsTeam::Spectator;
        vm.team = p.team;
        vm.health = p.health;
        vm.armor = p.armor;
        vm.has_helmet = p.has_helmet;
        vm.has_defuser = p.has_defuser;
        vm.money = p.money;
        vm.position = Vec3::new(
            p.sim.current.origin[0],
            p.sim.current.origin[2],
            -p.sim.current.origin[1],
        );
        vm.yaw_deg = p.yaw.to_degrees() + 90.0;
        vm.velocity = Vec3::new(
            p.sim.current.velocity[0],
            p.sim.current.velocity[2],
            -p.sim.current.velocity[1],
        );
        vm.is_ducking = p.sim.current.is_ducking;
        vm.in_air = !p.sim.current.on_ground;
        vm.in_buy_zone = p.in_buy_zone;
        vm.in_bomb_zone = p.in_bomb_zone;
        vm.in_rescue_zone = p.in_rescue_zone;
        vm.in_escape_zone = p.in_escape_zone;
        vm.in_vip_safety_zone = p.in_vip_safety_zone;
        vm.has_nvg = p.has_nvg;
        vm.nightvision_on = p.nvg_on;
        vm.flash_alpha = p.current_flash_fraction();
    }

    if let Ok(fl) = ctx.fl_q.get_single() {
        vm.flashlight_on = fl.is_on;
        vm.flashlight_battery = fl.battery;
    }

    if let Ok((w, recoil)) = ctx.weapon_q.get_single() {
        vm.active_weapon_id = Some(w.id);
        vm.active_clip = w.clip;
        vm.active_reserve = w.reserve;
        vm.active_ammo_caliber = Some(get_weapon_def(w.id).caliber);
        vm.is_reloading = w.reload_timer > 0.0;
        vm.c4_arming = w.c4_arming;
        vm.c4_arm_timer = w.c4_arm_timer;
        vm.recoil_punch_pitch = recoil.punch_pitch;
        vm.recoil_punch_yaw = recoil.punch_yaw;
        vm.fov_deg = w.current_fov;
        vm.is_scoped = w.id.is_sniper_scope() && w.current_fov <= 40.5;
    }

    if let Some(ref pend) = ctx.pending_opt {
        vm.pending_weapon_open = pend.open;
        vm.pending_weapon_slot = pend.slot;
        vm.pending_weapon_bucket_idx = pend.bucket_idx;
    }

    vm.inventory_slots.clear();
    if let Ok(inv) = ctx.inv_q.get_single() {
        vm.has_c4 = inv.slot5.id == Some(WeaponId::C4);
        for (idx, bucket) in inv.bucket_weapons.iter().enumerate() {
            let slot_num = (idx + 1) as u8;
            for (pos, item) in bucket.iter().enumerate() {
                if let Some(wid) = item.id {
                    let def = get_weapon_def(wid);
                    let has_ammo = wid == WeaponId::Knife
                        || wid == WeaponId::C4
                        || if def.uses_clip {
                            item.clip.max(0) + item.reserve.max(0) > 0
                        } else {
                            item.reserve.max(item.clip).max(0) > 0
                        };
                    vm.inventory_slots.push(HudWeaponSlotInfo {
                        weapon_id: wid,
                        slot: slot_num,
                        position: pos as u8,
                        clip: item.clip,
                        reserve: item.reserve,
                        has_ammo,
                    });
                }
            }
        }
    }

    vm.planted_c4 = ctx.c4_q.iter().next().map(|(tf, c4)| HudPlantedC4 {
        position: tf.translation(),
        fuse_remaining: c4.timer,
        is_defusing: c4.is_being_defused,
        defuse_progress: if c4.defuse_duration > 0.0 {
            c4.defuse_progress / c4.defuse_duration
        } else {
            0.0
        },
    });

    vm.hostages.clear();
    for (tf, h) in &ctx.hostage_q {
        vm.hostages.push(HudHostage {
            position: tf.translation(),
            is_alive: !h.is_dead,
            is_following: false,
            is_rescued: false,
            health: h.health,
        });
    }

    vm.dropped_weapons.clear();
    for (tf, dw) in &ctx.dropped_q {
        vm.dropped_weapons.push(HudDroppedWeapon {
            position: tf.translation(),
            is_c4: dw.data.id == Some(WeaponId::C4),
        });
    }
}

fn to_hud_buy_cat(cat: BuyMenuCategory) -> HudBuyCategory {
    match cat {
        BuyMenuCategory::Closed => HudBuyCategory::Closed,
        BuyMenuCategory::Main => HudBuyCategory::Main,
        BuyMenuCategory::Pistols => HudBuyCategory::Pistols,
        BuyMenuCategory::Shotguns => HudBuyCategory::Shotguns,
        BuyMenuCategory::Smgs => HudBuyCategory::Smgs,
        BuyMenuCategory::Rifles => HudBuyCategory::Rifles,
        BuyMenuCategory::MachineGuns => HudBuyCategory::MachineGuns,
        BuyMenuCategory::Equipment => HudBuyCategory::Equipment,
    }
}

fn from_hud_buy_cat(cat: HudBuyCategory) -> BuyMenuCategory {
    match cat {
        HudBuyCategory::Closed => BuyMenuCategory::Closed,
        HudBuyCategory::Main => BuyMenuCategory::Main,
        HudBuyCategory::Pistols => BuyMenuCategory::Pistols,
        HudBuyCategory::Shotguns => BuyMenuCategory::Shotguns,
        HudBuyCategory::Smgs => BuyMenuCategory::Smgs,
        HudBuyCategory::Rifles => BuyMenuCategory::Rifles,
        HudBuyCategory::MachineGuns => BuyMenuCategory::MachineGuns,
        HudBuyCategory::Equipment => BuyMenuCategory::Equipment,
    }
}

fn sync_buy_menu_to_hud_system(buy_menu: Res<BuyMenuState>, mut bridge: ResMut<HudBuyMenuBridge>) {
    if buy_menu.is_changed() {
        bridge.category = to_hud_buy_cat(buy_menu.category);
    }
}

fn sync_hud_to_buy_menu_system(bridge: Res<HudBuyMenuBridge>, mut buy_menu: ResMut<BuyMenuState>) {
    if bridge.is_changed() {
        let mapped = from_hud_buy_cat(bridge.category);
        if buy_menu.category != mapped {
            buy_menu.category = mapped;
        }
    }
}

fn sync_radar_backend_system(
    windows: Query<&Window>,
    radar_buf: Res<radar::RadarDialBuffer>,
    mut backend: ResMut<radar::HudRadarBackend>,
) {
    let (w, h) = windows.get_single().map_or((1024, 768), |win| {
        (win.physical_width(), win.physical_height())
    });
    backend.begin_frame(w, h);
    for marker in &radar_buf.markers {
        backend.draw_radar_marker(marker);
    }
    backend.end_frame();
}

fn process_hud_buy_requests_system(
    mut events: EventReader<HudBuyRequestEvent>,
    rules: Res<text_channels::CsGameRulesState>,
    mut player_q: Query<(&mut PlayerController, Option<&mut PlayerWeaponInventory>)>,
    mut console: ResMut<text_channels::ConsoleOverlayState>,
    mut pickup_events: EventWriter<ItemPickupEvent>,
    mut blink_acct: ResMut<HudBlinkAcct>,
    loc: Res<text_channels::CsLocalizationResource>,
) {
    let Ok((mut p, mut inv)) = player_q.get_single_mut() else {
        events.clear();
        return;
    };
    for ev in events.read() {
        match execute_buy_transaction(&mut p, inv.as_deref_mut(), &rules.rules, ev.item) {
            Ok((_cost, _)) => {
                let (wid, is_def, is_kev) = match ev.item {
                    BuyItem::Weapon(w) => (Some(w), false, false),
                    BuyItem::Kevlar | BuyItem::KevlarHelmet => (None, false, true),
                    BuyItem::DefusalKit => (None, true, false),
                    BuyItem::Flashbang => (Some(WeaponId::Flashbang), false, false),
                    BuyItem::HeGrenade => (Some(WeaponId::HeGrenade), false, false),
                    BuyItem::SmokeGrenade => (Some(WeaponId::SmokeGrenade), false, false),
                    _ => (None, false, false),
                };
                if wid.is_some() || is_def || is_kev {
                    pickup_events.send(ItemPickupEvent {
                        weapon_id: wid,
                        ammo_caliber: None,
                        is_defuser: is_def,
                        is_kevlar: is_kev,
                    });
                }
            }
            Err(loc_key) => {
                if loc_key == "#Not_Enough_Money" {
                    blink_acct.timer = 1.0;
                }
                let buy_sec = rules.rules.buy_time.round() as u32;
                let msg = loc.tr(loc_key).replace("%s1", &buy_sec.to_string());
                console.lines.push_back(msg);
            }
        }
    }
}

#[allow(clippy::too_many_lines)]
fn process_hud_cvar_commands_system(
    mut queue: ResMut<HudCvarCommandQueue>,
    mut cvars_opt: Option<ResMut<CvarRegistry>>,
    search_paths: Option<Res<GameSearchPaths>>,
    mut player_q: Query<(&mut PlayerController, Option<&mut PlayerWeaponInventory>)>,
    rules: Res<text_channels::CsGameRulesState>,
    mut console: ResMut<text_channels::ConsoleOverlayState>,
) {
    if queue.commands.is_empty() {
        if let Some(ref cvars) = cvars_opt
            && (cvars.is_changed() || queue.known_cvars.is_empty())
        {
            queue.known_cvars = cvars
                .matching("")
                .into_iter()
                .map(|e| (e.name.clone(), e.string_value.clone()))
                .collect();
        }
        return;
    }
    let cmds = std::mem::take(&mut queue.commands);
    for cmd in cmds {
        let mut parts = cmd.split_whitespace();
        let Some(head) = parts.next() else {
            continue;
        };
        let rest_val = cmd
            .trim()
            .strip_prefix(head)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        match head {
            "kill" => {
                if let Ok((mut p, _)) = player_q.get_single_mut() {
                    p.health = 0.0;
                }
            }
            "money" => {
                if let Ok((mut p, _)) = player_q.get_single_mut() {
                    if let Some(amt_str) = rest_val
                        && let Ok(amt) = amt_str.parse::<i32>()
                    {
                        p.money = amt.clamp(0, 16000);
                    }
                    console
                        .lines
                        .push_back(format!("Current balance: ${}", p.money));
                }
            }
            "autobuy" => {
                if let Ok((mut p, mut inv)) = player_q.get_single_mut() {
                    let list: &[&str] = match p.team {
                        CsTeam::CounterTerrorist => &[
                            "m4a1", "famas", "mp5", "vesthelm", "defuser", "primammo", "secammo",
                        ],
                        _ => &["ak47", "galil", "mp5", "vesthelm", "primammo", "secammo"],
                    };
                    for alias in list {
                        if let Some(item) = parse_buy_alias(alias)
                            && let Err(reason) = execute_buy_transaction(
                                &mut p,
                                inv.as_deref_mut(),
                                &rules.rules,
                                item,
                            )
                        {
                            tracing::debug!(%alias, reason, "autobuy skipped item");
                        }
                    }
                }
            }
            "cvarlist" => {
                if let Some(ref cvars) = cvars_opt {
                    let list = cvars.matching(rest_val.unwrap_or(""));
                    console
                        .lines
                        .push_back(format!("CVar List ({}):", list.len()));
                    for e in list {
                        console
                            .lines
                            .push_back(format!("  {:<24} = \"{}\"", e.name, e.string_value));
                    }
                }
            }
            "writecfg" => {
                if let Some(ref cvars) = cvars_opt {
                    let out = rest_val.unwrap_or("config.cfg");
                    if let Some(safe_path) = crate::cvar::sanitize_relative_path(out) {
                        if let Err(e) = std::fs::write(&safe_path, cvars.format_archive_cfg()) {
                            console
                                .lines
                                .push_back(format!("Failed writing {out}: {e}"));
                        }
                    } else {
                        console.lines.push_back(format!(
                            "Invalid config path (must be relative without '..'): {out}"
                        ));
                    }
                }
            }
            "exec" => {
                if let Some(file) = rest_val {
                    let Some(safe_rel) = crate::cvar::sanitize_relative_path(file) else {
                        console.lines.push_back(format!(
                            "Invalid config path (must be relative without '..'): {file}"
                        ));
                        continue;
                    };
                    let safe_str = safe_rel.to_string_lossy();
                    let content_opt = search_paths
                        .as_deref()
                        .and_then(|sp| crate::cvar::resolve_cfg_path(&safe_str, sp))
                        .and_then(|p| std::fs::read_to_string(p).ok())
                        .or_else(|| std::fs::read_to_string(&safe_rel).ok());
                    if let (Some(content), Some(ref mut cvars)) =
                        (content_opt, cvars_opt.as_deref_mut())
                    {
                        let leftover = cvars.apply_cfg_str(&content);
                        if !leftover.is_empty() {
                            tracing::debug!(
                                file = %safe_str,
                                count = leftover.len(),
                                "exec skipped non-cvar statements"
                            );
                        }
                        console.lines.push_back(format!("Executed {file}"));
                    } else {
                        console.lines.push_back(format!("Couldn't exec {file}"));
                    }
                }
            }
            _ => {
                if let Some(ref mut cvars) = cvars_opt {
                    if let Some(val) = rest_val
                        && cvars.set(head, val)
                    {
                        if let Some(e) = cvars.get(head) {
                            console.lines.push_back(format!(
                                "\"{}\" changed to \"{}\"",
                                e.name, e.string_value
                            ));
                        }
                        continue;
                    }
                    if let Some(e) = cvars.get(head) {
                        console.lines.push_back(format!(
                            "\"{}\" is \"{}\" (def. \"{}\")",
                            e.name, e.string_value, e.default_value
                        ));
                        continue;
                    }
                }
                console.lines.push_back(format!("Unknown command: {head}"));
            }
        }
    }
}

fn forward_hud_round_reset_system(
    mut hud_reset: EventReader<HudRoundResetEvent>,
    mut app_reset: EventWriter<RoundResetEvent>,
) {
    for _ in hud_reset.read() {
        app_reset.send(RoundResetEvent);
    }
}

fn play_hud_audio_events_system(
    mut commands: Commands,
    mut events: EventReader<HudAudioEvent>,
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
