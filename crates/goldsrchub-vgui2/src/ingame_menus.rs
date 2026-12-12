//! CS 1.6 1:1 VGUI2 In-Game Menus (`MainBuyMenu.res`, `Buy*.res`, `Teammenu.res`, `Classmenu_*.res`, `classes/*.res`).

use std::collections::HashMap;

use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use super::res_layout::{ResControlSpec, load_res_controls};
use super::scheme::{VguiSchemes, scale_x, scale_y};
use super::vdf::{VguiLocalization, load_vgui_tga};
use crate::contracts::{
    ClassSelectRequestEvent, ConnectionState, TeamSelectRequestEvent, VguiBuyCategory,
    VguiBuyMenuBridge, VguiConsoleBridge, VguiFontResources, VguiMatchViewModel,
    VguiRoundResetEvent, VguiSearchPaths,
};
use goldsrc_game_cstrike::{BuyItem, CsTeam, WeaponId};

const HEADER_OFFSET_Y: f32 = 67.0;

/// Which CS 1.6 VGUI2 team/class dialog is open (`M` opens TeamMenu -> ClassMenu).
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum VguiTeamClassState {
    #[default]
    Closed,
    TeamMenu,
    ClassMenu,
}

/// Cached `.res` specs, `classes/*.res` info panels, and `gfx/vgui/*.tga` previews.
#[derive(Resource, Default)]
pub struct VguiMenuResCache {
    pub buy_res: HashMap<String, Vec<ResControlSpec>>,
    pub team_res: Vec<ResControlSpec>,
    pub class_ct_res: Vec<ResControlSpec>,
    pub class_t_res: Vec<ResControlSpec>,
    pub class_infos: HashMap<String, Vec<ResControlSpec>>,
    pub previews: HashMap<String, Handle<Image>>,
    pub cs_logo: Option<Handle<Image>>,
}

#[derive(Component)]
pub struct VguiInGameMenuRoot;

#[derive(Component)]
pub struct VguiInGameLogo;

#[derive(Component)]
pub struct VguiInGameMenuTitle;

#[derive(Component)]
pub struct VguiInGameMenuMoney;

#[derive(Component)]
pub struct VguiInGameMenuDivider;

#[derive(Component)]
pub struct VguiInGameMenuButtonSlot(pub usize);

#[derive(Component)]
pub struct VguiInGameMenuButtonText(pub usize);

#[derive(Component)]
pub struct VguiInGameInfoPanel;

#[derive(Component)]
pub struct VguiInGameInfoImageFrame;

#[derive(Component)]
pub struct VguiInGameInfoImage;

#[derive(Component)]
pub struct VguiInGameInfoTitle;

#[derive(Component)]
pub struct VguiInGameInfoBody;

#[derive(Resource, Default, Debug, Clone)]
pub struct VguiInGameActiveButtons {
    pub commands: [Option<String>; 11],
    pub field_names: [Option<String>; 11],
    pub hovered_field: Option<String>,
    pub hovered_cost: i32,
    pub pending_buy_item: Option<BuyItem>,
}

fn parse_buy_alias(cmd: &str) -> Option<BuyItem> {
    let trimmed = cmd.trim().to_ascii_lowercase();
    let token = trimmed.strip_prefix("buy ").unwrap_or(&trimmed).trim();
    match token {
        "glock" | "9x19mm" => Some(BuyItem::Weapon(WeaponId::Glock18)),
        "usp" | "km45" => Some(BuyItem::Weapon(WeaponId::USP45)),
        "p228" | "228compact" => Some(BuyItem::Weapon(WeaponId::P228)),
        "deagle" | "nighthawk" => Some(BuyItem::Weapon(WeaponId::Deagle)),
        "elites" => Some(BuyItem::Weapon(WeaponId::Elite)),
        "fn57" | "fiveseven" => Some(BuyItem::Weapon(WeaponId::FiveSeven)),
        "m3" | "12gauge" => Some(BuyItem::Weapon(WeaponId::M3)),
        "xm1014" | "autoshotgun" => Some(BuyItem::Weapon(WeaponId::XM1014)),
        "mac10" => Some(BuyItem::Weapon(WeaponId::Mac10)),
        "tmp" | "mp" => Some(BuyItem::Weapon(WeaponId::Tmp)),
        "mp5" | "mp5navy" | "smg" => Some(BuyItem::Weapon(WeaponId::Mp5)),
        "ump45" => Some(BuyItem::Weapon(WeaponId::Ump45)),
        "p90" | "c90" => Some(BuyItem::Weapon(WeaponId::P90)),
        "galil" | "defender" => Some(BuyItem::Weapon(WeaponId::Galil)),
        "famas" | "clarion" => Some(BuyItem::Weapon(WeaponId::Famas)),
        "ak47" | "cv47" => Some(BuyItem::Weapon(WeaponId::AK47)),
        "m4a1" | "m4a4" => Some(BuyItem::Weapon(WeaponId::M4A1)),
        "sg552" | "krieg552" => Some(BuyItem::Weapon(WeaponId::Sg552)),
        "aug" | "bullpup" => Some(BuyItem::Weapon(WeaponId::Aug)),
        "scout" => Some(BuyItem::Weapon(WeaponId::Scout)),
        "awp" | "magnum" => Some(BuyItem::Weapon(WeaponId::AWP)),
        "g3sg1" | "d3au1" => Some(BuyItem::Weapon(WeaponId::G3SG1)),
        "sg550" | "krieg550" => Some(BuyItem::Weapon(WeaponId::Sg550)),
        "m249" => Some(BuyItem::Weapon(WeaponId::M249)),
        "vest" => Some(BuyItem::Kevlar),
        "vesthelm" => Some(BuyItem::KevlarHelmet),
        "flash" => Some(BuyItem::Flashbang),
        "hegren" => Some(BuyItem::HeGrenade),
        "sgren" => Some(BuyItem::SmokeGrenade),
        "defuser" => Some(BuyItem::DefusalKit),
        "nvgs" => Some(BuyItem::NightVision),
        "primammo" | "buyammo1" => Some(BuyItem::PrimaryAmmo),
        "secammo" | "buyammo2" => Some(BuyItem::SecondaryAmmo),
        _ => None,
    }
}

#[allow(clippy::too_many_lines)]
pub fn spawn_ingame_menus_system(
    mut commands: Commands,
    search_paths: Option<Res<VguiSearchPaths>>,
    schemes: Res<VguiSchemes>,
    fonts_opt: Option<Res<VguiFontResources>>,
    mut images: ResMut<Assets<Image>>,
) {
    let mut cache = VguiMenuResCache::default();
    if let Some(sp) = search_paths.as_deref() {
        let buy_files = [
            "resource/UI/MainBuyMenu.res",
            "resource/UI/BuyPistols_CT.res",
            "resource/UI/BuyPistols_TER.res",
            "resource/UI/BuyShotguns.res",
            "resource/UI/BuySubMachineguns_CT.res",
            "resource/UI/BuySubMachineguns_TER.res",
            "resource/UI/BuyRifles_CT.res",
            "resource/UI/BuyRifles_TER.res",
            "resource/UI/BuyMachineguns.res",
            "resource/UI/BuyEquipment_CT.res",
            "resource/UI/BuyEquipment_TER.res",
        ];
        for path in buy_files {
            let ctrls = load_res_controls(path, sp);
            cache.buy_res.insert(path.to_string(), ctrls);
        }
        cache.team_res = load_res_controls("resource/UI/Teammenu.res", sp);
        cache.class_ct_res = load_res_controls("resource/UI/Classmenu_CT.res", sp);
        cache.class_t_res = load_res_controls("resource/UI/Classmenu_TER.res", sp);
        cache.cs_logo = load_vgui_tga("gfx/vgui/CS_logo.tga", sp, &mut images);

        // Preload `classes/*.res` and `gfx/vgui/*.tga` previews for all buttons
        let mut all_fields = Vec::new();
        for ctrls in cache.buy_res.values() {
            for c in ctrls {
                if c.control_name == "MouseOverPanelButton" {
                    all_fields.push(c.field_name.clone());
                }
            }
        }
        for c in cache.class_ct_res.iter().chain(cache.class_t_res.iter()) {
            if c.control_name == "MouseOverPanelButton" {
                all_fields.push(c.field_name.clone());
            }
        }
        for name in all_fields {
            let key = name.to_ascii_lowercase();
            let class_res = load_res_controls(&format!("classes/{key}.res"), sp);
            if !class_res.is_empty() {
                for cr in &class_res {
                    if !cr.image.is_empty()
                        && let Some(img) = load_vgui_tga(&cr.image, sp, &mut images)
                    {
                        cache.previews.insert(key.clone(), img);
                    }
                }
                cache.class_infos.insert(key.clone(), class_res);
            }
            if !cache.previews.contains_key(&key)
                && let Some(img) = load_vgui_tga(&format!("gfx/vgui/{key}.tga"), sp, &mut images)
            {
                cache.previews.insert(key, img);
            }
        }
    }
    let logo_handle = cache.cs_logo.clone();
    commands.insert_resource(cache);
    commands.init_resource::<VguiInGameActiveButtons>();

    let client = &schemes.client;
    let window_bg = client.color("WindowBG", Color::srgba_u8(0, 0, 0, 215));
    let btn_bg = client.color("ButtonBG", Color::srgba_u8(0, 0, 0, 64));
    let border_col = client.color("BorderBright", Color::srgba_u8(188, 112, 0, 128));
    let amber = client.color("BaseText", Color::srgba_u8(255, 176, 0, 255));
    let font = fonts_opt
        .as_ref()
        .map_or_else(Handle::default, |f| f.bold.clone());
    let small_font = fonts_opt
        .as_ref()
        .map_or_else(Handle::default, |f| f.regular.clone());

    // Borderless root container split into top Header + 3px transparent gap + bottom Body (CS 1.6 1:1)
    let root = commands
        .spawn((
            VguiInGameMenuRoot,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(32.0),
                right: Val::Px(32.0),
                top: Val::Px(32.0),
                bottom: Val::Px(32.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(3.0),
                ..default()
            },
            BackgroundColor(Color::NONE),
            GlobalZIndex(85),
            Visibility::Hidden,
        ))
        .id();

    let header_panel = commands
        .spawn((
            Node {
                width: Val::Percent(100.0),
                height: Val::Px(64.0),
                flex_shrink: 0.0,
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                padding: UiRect::horizontal(Val::Px(24.0)),
                column_gap: Val::Px(18.0),
                ..default()
            },
            BorderRadius::top(Val::Px(12.0)),
            BackgroundColor(window_bg),
        ))
        .with_children(|hdr| {
            hdr.spawn((
                VguiInGameLogo,
                ImageNode {
                    image: logo_handle.unwrap_or_default(),
                    ..default()
                },
                Node {
                    width: Val::Px(42.0),
                    height: Val::Px(42.0),
                    flex_shrink: 0.0,
                    ..default()
                },
            ));
            hdr.spawn((
                VguiInGameMenuTitle,
                Text::new("BUY MENU"),
                TextFont {
                    font: font.clone(),
                    font_size: 24.0,
                    font_smoothing: bevy::text::FontSmoothing::None,
                },
                TextColor(amber),
            ));
            hdr.spawn((
                VguiInGameMenuMoney,
                Text::new(""),
                TextFont {
                    font: small_font.clone(),
                    font_size: 14.0,
                    font_smoothing: bevy::text::FontSmoothing::None,
                },
                TextColor(amber),
                Node {
                    margin: UiRect::left(Val::Px(16.0)),
                    ..default()
                },
            ));
        })
        .id();

    let body_panel = commands
        .spawn((
            Node {
                width: Val::Percent(100.0),
                flex_grow: 1.0,
                position_type: PositionType::Relative,
                overflow: Overflow::clip(),
                ..default()
            },
            BorderRadius::bottom(Val::Px(12.0)),
            BackgroundColor(window_bg),
        ))
        .id();

    let divider = commands
        .spawn((
            VguiInGameMenuDivider,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(scale_x(236.0, 1024.0)),
                top: Val::Px(scale_y(116.0 - HEADER_OFFSET_Y, 768.0)),
                width: Val::Px(2.0),
                height: Val::Px(scale_y(284.0, 768.0)),
                ..default()
            },
            BackgroundColor(border_col),
        ))
        .id();
    commands.entity(body_panel).add_child(divider);

    // 11 reusable left-column MouseOverPanelButton slots
    for idx in 0..11 {
        let btn = commands
            .spawn((
                VguiInGameMenuButtonSlot(idx),
                Button,
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(scale_x(76.0, 1024.0)),
                    top: Val::Px(scale_y(
                        116.0 - HEADER_OFFSET_Y + (idx as f32) * 32.0,
                        768.0,
                    )),
                    width: Val::Px(scale_x(148.0, 1024.0)),
                    height: Val::Px(scale_y(20.0, 768.0)),
                    align_items: AlignItems::Center,
                    padding: UiRect::horizontal(Val::Px(6.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    ..default()
                },
                BackgroundColor(btn_bg),
                BorderColor(border_col),
                Visibility::Hidden,
            ))
            .with_children(|b| {
                b.spawn((
                    VguiInGameMenuButtonText(idx),
                    Text::new(""),
                    TextFont {
                        font: small_font.clone(),
                        font_size: 13.0,
                        font_smoothing: bevy::text::FontSmoothing::None,
                    },
                    TextColor(amber),
                ));
            })
            .id();
        commands.entity(body_panel).add_child(btn);
    }

    // Right-hand `MapInfo` / `ItemInfo` / `ClassInfo` panel
    let info_panel = commands
        .spawn((
            VguiInGameInfoPanel,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(scale_x(244.0, 1024.0)),
                top: Val::Px(scale_y(116.0 - HEADER_OFFSET_Y, 768.0)),
                width: Val::Px(scale_x(320.0, 1024.0)),
                height: Val::Px(scale_y(340.0, 768.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(10.0),
                padding: UiRect::ZERO,
                border: UiRect::ZERO,
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(Color::NONE),
            BorderColor(border_col),
            Visibility::Hidden,
        ))
        .with_children(|info| {
            info.spawn((
                VguiInGameInfoImageFrame,
                Node {
                    width: Val::Px(scale_x(300.0, 1024.0)),
                    height: Val::Px(scale_y(196.0, 768.0)),
                    flex_shrink: 0.0,
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    border: UiRect::all(Val::Px(1.0)),
                    overflow: Overflow::clip(),
                    ..default()
                },
                BorderColor(border_col),
                BackgroundColor(Color::BLACK),
            ))
            .with_children(|frame| {
                frame.spawn((
                    VguiInGameInfoImage,
                    ImageNode::default(),
                    Node {
                        width: Val::Percent(100.0),
                        height: Val::Percent(100.0),
                        ..default()
                    },
                ));
            });
            info.spawn((
                VguiInGameInfoTitle,
                Text::new(""),
                TextFont {
                    font: font.clone(),
                    font_size: 15.0,
                    font_smoothing: bevy::text::FontSmoothing::None,
                },
                TextColor(amber),
            ));
            info.spawn((
                VguiInGameInfoBody,
                Text::new(""),
                TextFont {
                    font: small_font,
                    font_size: 12.5,
                    font_smoothing: bevy::text::FontSmoothing::None,
                },
                TextColor(amber),
            ));
        })
        .id();
    commands.entity(body_panel).add_child(info_panel);
    commands
        .entity(root)
        .add_children(&[header_panel, body_panel]);
}

fn slot_digit_hotkey(keyboard: &ButtonInput<KeyCode>) -> Option<char> {
    const MAP: [(KeyCode, KeyCode, char); 10] = [
        (KeyCode::Digit1, KeyCode::Numpad1, '1'),
        (KeyCode::Digit2, KeyCode::Numpad2, '2'),
        (KeyCode::Digit3, KeyCode::Numpad3, '3'),
        (KeyCode::Digit4, KeyCode::Numpad4, '4'),
        (KeyCode::Digit5, KeyCode::Numpad5, '5'),
        (KeyCode::Digit6, KeyCode::Numpad6, '6'),
        (KeyCode::Digit7, KeyCode::Numpad7, '7'),
        (KeyCode::Digit8, KeyCode::Numpad8, '8'),
        (KeyCode::Digit9, KeyCode::Numpad9, '9'),
        (KeyCode::Digit0, KeyCode::Numpad0, '0'),
    ];
    for (k1, k2, ch) in MAP {
        if keyboard.just_pressed(k1) || keyboard.just_pressed(k2) {
            return Some(ch);
        }
    }
    None
}

fn load_map_briefing(map_name: &str, sp: &VguiSearchPaths) -> Option<String> {
    if map_name.is_empty() {
        return None;
    }
    for dir in &sp.0 {
        let p = dir.join("maps").join(format!("{map_name}.txt"));
        if let Ok(bytes) = std::fs::read(&p) {
            let text = String::from_utf8_lossy(&bytes).into_owned();
            if !text.trim().is_empty() {
                return Some(text);
            }
        }
    }
    None
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub fn update_ingame_menus_system(
    time: Res<Time>,
    keyboard: Res<ButtonInput<KeyCode>>,
    conn_state: Res<ConnectionState>,
    console: Res<VguiConsoleBridge>,
    schemes: Res<VguiSchemes>,
    loc: Res<VguiLocalization>,
    cache: Res<VguiMenuResCache>,
    mut buy_menu: ResMut<VguiBuyMenuBridge>,
    mut team_class: ResMut<VguiTeamClassState>,
    mut active_btns: ResMut<VguiInGameActiveButtons>,
    match_vm: Res<VguiMatchViewModel>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut ui_sets: ParamSet<(
        Query<&mut Visibility, With<VguiInGameMenuRoot>>,
        Query<&mut Text, With<VguiInGameMenuTitle>>,
        Query<&mut Text, With<VguiInGameMenuMoney>>,
        Query<(&mut Visibility, &mut Node), With<VguiInGameMenuDivider>>,
        Query<(
            &VguiInGameMenuButtonSlot,
            &Interaction,
            &mut Visibility,
            &mut BackgroundColor,
            &mut Node,
        )>,
        Query<(&VguiInGameMenuButtonText, &mut Text)>,
    )>,
    mut team_events: EventWriter<TeamSelectRequestEvent>,
    mut class_events: EventWriter<ClassSelectRequestEvent>,
    mut reset_events: EventWriter<VguiRoundResetEvent>,
) {
    if *conn_state != ConnectionState::Connected || console.open {
        *team_class = VguiTeamClassState::Closed;
    } else if keyboard.just_pressed(KeyCode::KeyM) && !buy_menu.is_open() {
        *team_class = match *team_class {
            VguiTeamClassState::Closed => VguiTeamClassState::TeamMenu,
            _ => VguiTeamClassState::Closed,
        };
    } else if keyboard.just_pressed(KeyCode::Escape) && *team_class != VguiTeamClassState::Closed {
        *team_class = VguiTeamClassState::Closed;
    }

    let show_buy = *conn_state == ConnectionState::Connected && buy_menu.is_open();
    let show_tc = *conn_state == ConnectionState::Connected
        && !show_buy
        && *team_class != VguiTeamClassState::Closed;
    let is_visible = show_buy || show_tc;

    for mut vis in &mut ui_sets.p0() {
        let target = if is_visible {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *vis != target {
            *vis = target;
        }
    }
    if !is_visible {
        active_btns.hovered_field = None;
        return;
    }

    let (sw, sh) = windows
        .get_single()
        .map_or((1024.0, 768.0), |w| (w.width(), w.height()));
    let is_ct = match_vm.local_team == CsTeam::CounterTerrorist;

    // Pick `.res` file path matching current active menu
    let (title_str, controls): (String, Vec<ResControlSpec>) = if show_buy {
        let res_key = match buy_menu.category {
            VguiBuyCategory::Main | VguiBuyCategory::Closed => "resource/UI/MainBuyMenu.res",
            VguiBuyCategory::Pistols => {
                if is_ct {
                    "resource/UI/BuyPistols_CT.res"
                } else {
                    "resource/UI/BuyPistols_TER.res"
                }
            }
            VguiBuyCategory::Shotguns => "resource/UI/BuyShotguns.res",
            VguiBuyCategory::Smgs => {
                if is_ct {
                    "resource/UI/BuySubMachineguns_CT.res"
                } else {
                    "resource/UI/BuySubMachineguns_TER.res"
                }
            }
            VguiBuyCategory::Rifles => {
                if is_ct {
                    "resource/UI/BuyRifles_CT.res"
                } else {
                    "resource/UI/BuyRifles_TER.res"
                }
            }
            VguiBuyCategory::MachineGuns => "resource/UI/BuyMachineguns.res",
            VguiBuyCategory::Equipment => {
                if is_ct {
                    "resource/UI/BuyEquipment_CT.res"
                } else {
                    "resource/UI/BuyEquipment_TER.res"
                }
            }
        };
        let list = cache.buy_res.get(res_key).cloned().unwrap_or_default();
        let t = list
            .iter()
            .find(|c| c.field_name.eq_ignore_ascii_case("Title"))
            .map_or("Buy Menu", |c| loc.resolve(&c.label_text))
            .to_string();
        (t, list)
    } else if *team_class == VguiTeamClassState::TeamMenu {
        (
            loc.resolve("#Cstrike_Join_Team").to_string(),
            cache.team_res.clone(),
        )
    } else {
        let list = if is_ct {
            &cache.class_ct_res
        } else {
            &cache.class_t_res
        };
        (loc.resolve("#Cstrike_Join_Class").to_string(), list.clone())
    };

    for mut txt in &mut ui_sets.p1() {
        if **txt != title_str {
            (**txt).clone_from(&title_str);
        }
    }

    let money_str = if show_buy {
        format!("Money: ${}", match_vm.local_money)
    } else {
        String::new()
    };
    for mut txt in &mut ui_sets.p2() {
        if **txt != money_str {
            (**txt).clone_from(&money_str);
        }
    }

    for (mut div_vis, mut div_node) in &mut ui_sets.p3() {
        let target = if show_buy {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *div_vis != target {
            *div_vis = target;
        }
        div_node.left = Val::Px(scale_x(236.0, sw));
        div_node.top = Val::Px(scale_y(116.0 - HEADER_OFFSET_Y, sh));
        div_node.height = Val::Px(scale_y(284.0, sh));
    }

    // Collect interactive buttons from `.res` (hiding Condition Zero 5th classes, VIP, and ClassMenu Cancel).
    let hide_cancel = !show_buy && *team_class == VguiTeamClassState::ClassMenu;
    let btn_specs: Vec<&ResControlSpec> = controls
        .iter()
        .filter(|c| {
            c.visible
                && (c.control_name == "MouseOverPanelButton" || c.control_name == "Button")
                && !c.field_name.eq_ignore_ascii_case("spetsnaz")
                && !c.field_name.eq_ignore_ascii_case("militia")
                && !c.field_name.eq_ignore_ascii_case("vipbutton")
                && !(hide_cancel && c.field_name.eq_ignore_ascii_case("CancelButton"))
        })
        .take(11)
        .collect();

    let client = &schemes.client;
    let btn_normal = client.color("ButtonBG", Color::srgba_u8(0, 0, 0, 64));
    let btn_armed = client.color("SelectionBG", Color::srgba_u8(255, 176, 0, 100));

    let mut clicked_cmd: Option<String> = None;
    for (slot, interaction, mut vis, mut bg, mut node) in &mut ui_sets.p4() {
        if let Some(spec) = btn_specs.get(slot.0) {
            *vis = Visibility::Inherited;
            let x = spec.xpos.parse::<f32>().unwrap_or(76.0);
            let y = spec.ypos.parse::<f32>().unwrap_or(116.0);
            let w = spec.wide.parse::<f32>().unwrap_or(148.0);
            let h = spec.tall.parse::<f32>().unwrap_or(20.0);
            node.left = Val::Px(scale_x(x, sw));
            node.top = Val::Px(scale_y((y - HEADER_OFFSET_Y).max(12.0), sh));
            node.width = Val::Px(scale_x(w, sw));
            node.height = Val::Px(scale_y(h, sh));

            active_btns.commands[slot.0] = Some(spec.command.clone());
            active_btns.field_names[slot.0] = Some(spec.field_name.clone());

            match interaction {
                Interaction::Hovered => {
                    bg.0 = btn_armed;
                    active_btns.hovered_field = Some(spec.field_name.to_ascii_lowercase());
                    active_btns.hovered_cost = spec.cost;
                }
                Interaction::Pressed => {
                    bg.0 = btn_armed;
                    clicked_cmd = Some(spec.command.clone());
                }
                Interaction::None => {
                    bg.0 = btn_normal;
                }
            }
        } else {
            *vis = Visibility::Hidden;
            active_btns.commands[slot.0] = None;
            active_btns.field_names[slot.0] = None;
        }
    }

    for (bt, mut txt) in &mut ui_sets.p5() {
        if let Some(spec) = btn_specs.get(bt.0) {
            let label = loc.resolve(&spec.label_text);
            let formatted = if spec.cost > 0 {
                format!("{label}  (${})", spec.cost)
            } else {
                label.to_string()
            };
            if **txt != formatted {
                (**txt) = formatted;
            }
        }
    }

    // Keyboard slot selection (`0-9`, `Space`, `Enter`) in TeamMenu & ClassMenu
    if show_tc && clicked_cmd.is_none() {
        if let Some(ch) = slot_digit_hotkey(&keyboard) {
            let mut prefix = String::with_capacity(2);
            prefix.push(ch);
            prefix.push(' ');
            if let Some(spec) = btn_specs.iter().find(|s| {
                let lbl = loc.resolve(&s.label_text);
                lbl.starts_with(&prefix)
                    || (ch == '0' && s.command.eq_ignore_ascii_case("vguicancel"))
                    || s.command.to_ascii_lowercase().ends_with(&format!(" {ch}"))
            }) {
                clicked_cmd = Some(spec.command.clone());
            }
        } else if keyboard.just_pressed(KeyCode::Enter)
            || keyboard.just_pressed(KeyCode::NumpadEnter)
            || keyboard.just_pressed(KeyCode::Space)
        {
            if let Some(ref hf) = active_btns.hovered_field
                && let Some(spec) = btn_specs
                    .iter()
                    .find(|s| s.field_name.eq_ignore_ascii_case(hf))
            {
                clicked_cmd = Some(spec.command.clone());
            } else if let Some(first) = btn_specs.first() {
                clicked_cmd = Some(first.command.clone());
            }
        }
    }

    // Handle click / hotkey actions for `.res` commands
    if let Some(cmd) = clicked_cmd {
        let lower = cmd.to_ascii_lowercase();
        if lower == "vguicancel" || lower.starts_with("vguicancel;") {
            buy_menu.close();
            *team_class = VguiTeamClassState::Closed;
        } else if lower.contains("buypistols") {
            buy_menu.category = VguiBuyCategory::Pistols;
        } else if lower.contains("buyshotguns") {
            buy_menu.category = VguiBuyCategory::Shotguns;
        } else if lower.contains("buysubmachineguns") {
            buy_menu.category = VguiBuyCategory::Smgs;
        } else if lower.contains("buyrifles") {
            buy_menu.category = VguiBuyCategory::Rifles;
        } else if lower.contains("buymachineguns") {
            buy_menu.category = VguiBuyCategory::MachineGuns;
        } else if lower.contains("buyequipment") {
            buy_menu.category = VguiBuyCategory::Equipment;
        } else if let Some(rest) = lower.strip_prefix("jointeam ") {
            let team_id = rest.trim().parse::<u8>().unwrap_or(5);
            let (team, auto_assign) = match team_id {
                1 => (CsTeam::Terrorist, false),
                2 => (CsTeam::CounterTerrorist, false),
                6 => (CsTeam::Spectator, false),
                _ => {
                    let bits = time.elapsed_secs_f64().to_bits() ^ 0x9E37_79B9_7F4A_7C15;
                    let fallback = if bits & 1 == 0 {
                        CsTeam::Terrorist
                    } else {
                        CsTeam::CounterTerrorist
                    };
                    (fallback, true)
                }
            };
            team_events.send(TeamSelectRequestEvent { team, auto_assign });
            if team_id == 6 {
                *team_class = VguiTeamClassState::Closed;
            } else {
                *team_class = VguiTeamClassState::ClassMenu;
            }
        } else if let Some(rest) = lower.strip_prefix("joinclass ") {
            let class_id = rest.trim().parse::<u8>().unwrap_or(1);
            class_events.send(ClassSelectRequestEvent { class_id });
            *team_class = VguiTeamClassState::Closed;
            reset_events.send(VguiRoundResetEvent);
        } else if let Some(item) = parse_buy_alias(&lower) {
            active_btns.pending_buy_item = Some(item);
        } else if lower == "primammo" || lower == "secammo" {
            let item = if lower == "primammo" {
                BuyItem::PrimaryAmmo
            } else {
                BuyItem::SecondaryAmmo
            };
            active_btns.pending_buy_item = Some(item);
        }
    }
}

/// Updates the right-hand `MapInfo` / `ItemInfo` / `ClassInfo` panel
/// in a separate system to avoid Bevy `B0001` query conflicts on `Visibility`, `Node`, and `Text`.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub fn update_ingame_info_panel_system(
    loc: Res<VguiLocalization>,
    cache: Res<VguiMenuResCache>,
    conn_state: Res<ConnectionState>,
    buy_menu: Res<VguiBuyMenuBridge>,
    team_class: Res<VguiTeamClassState>,
    active_btns: Res<VguiInGameActiveButtons>,
    search_paths: Option<Res<VguiSearchPaths>>,
    match_vm: Res<VguiMatchViewModel>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut info_sets: ParamSet<(
        Query<(&mut Visibility, &mut Node, &mut BackgroundColor), With<VguiInGameInfoPanel>>,
        Query<(&mut Visibility, &mut Node), With<VguiInGameInfoImageFrame>>,
        Query<&mut ImageNode, With<VguiInGameInfoImage>>,
        Query<
            (&mut Text, &mut Visibility, &mut Node),
            (
                With<VguiInGameInfoTitle>,
                Without<VguiInGameInfoBody>,
                Without<VguiInGameInfoPanel>,
                Without<VguiInGameInfoImageFrame>,
            ),
        >,
        Query<&mut Text, (With<VguiInGameInfoBody>, Without<VguiInGameInfoTitle>)>,
    )>,
) {
    let show_buy = *conn_state == ConnectionState::Connected && buy_menu.is_open();
    let show_team = *conn_state == ConnectionState::Connected
        && !show_buy
        && *team_class == VguiTeamClassState::TeamMenu;
    let show_class = *conn_state == ConnectionState::Connected
        && !show_buy
        && *team_class == VguiTeamClassState::ClassMenu;
    let show_info =
        show_team || show_class || (show_buy && buy_menu.category != VguiBuyCategory::Main);
    let (sw, sh) = windows
        .get_single()
        .map_or((1024.0, 768.0), |w| (w.width(), w.height()));

    for (mut vis, mut node, mut bg) in &mut info_sets.p0() {
        *vis = if show_info {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if show_team {
            node.left = Val::Px(scale_x(240.0, sw));
            node.top = Val::Px(scale_y(116.0 - HEADER_OFFSET_Y, sh));
            node.width = Val::Px(scale_x(360.0, sw));
            node.height = Val::Px(scale_y(286.0, sh));
            node.padding = UiRect::all(Val::Px(10.0));
            node.border = UiRect::all(Val::Px(1.0));
            bg.0 = Color::srgba_u8(0, 0, 0, 240);
        } else {
            node.left = Val::Px(scale_x(244.0, sw));
            node.top = Val::Px(scale_y(116.0 - HEADER_OFFSET_Y, sh));
            node.width = Val::Px(scale_x(320.0, sw));
            node.height = Val::Px(scale_y(340.0, sh));
            node.padding = UiRect::ZERO;
            node.border = UiRect::ZERO;
            bg.0 = Color::NONE;
        }
    }
    if !show_info {
        return;
    }

    if show_team {
        for (mut vis, mut frame_node) in &mut info_sets.p1() {
            *vis = Visibility::Hidden;
            frame_node.display = Display::None;
        }
        let map_name = match_vm.map_name.as_str();
        let briefing = search_paths
            .as_deref()
            .and_then(|sp| load_map_briefing(map_name, sp))
            .unwrap_or_else(|| format!("{map_name} - Counter-Strike"));
        for (mut t, mut vis, mut tnode) in &mut info_sets.p3() {
            if !t.is_empty() {
                t.clear();
            }
            *vis = Visibility::Hidden;
            tnode.display = Display::None;
        }
        for mut t in &mut info_sets.p4() {
            if **t != briefing {
                (**t).clone_from(&briefing);
            }
        }
        return;
    }

    let preview_key = active_btns
        .hovered_field
        .clone()
        .or_else(|| {
            active_btns.field_names[0]
                .as_ref()
                .map(|s| s.to_ascii_lowercase())
        })
        .unwrap_or_default();
    let preview_img = cache.previews.get(&preview_key).cloned();
    for (mut vis, mut frame_node) in &mut info_sets.p1() {
        frame_node.width = Val::Px(scale_x(300.0, sw));
        frame_node.height = Val::Px(scale_y(196.0, sh));
        if preview_img.is_some() {
            *vis = Visibility::Inherited;
            frame_node.display = Display::Flex;
        } else {
            *vis = Visibility::Hidden;
            frame_node.display = Display::None;
        }
    }
    if let Some(ref handle) = preview_img {
        for mut img_node in &mut info_sets.p2() {
            img_node.image = handle.clone();
        }
    }

    let mut info_title = if show_class {
        String::new()
    } else {
        preview_key.to_ascii_uppercase()
    };
    let mut info_lines = Vec::new();
    if let Some(specs) = cache.class_infos.get(&preview_key) {
        let labels: Vec<&ResControlSpec> = specs
            .iter()
            .filter(|s| s.control_name == "Label" && !s.label_text.is_empty())
            .collect();
        let mut idx = 0;
        while idx < labels.len() {
            let s = labels[idx];
            if s.field_name.eq_ignore_ascii_case("className") || s.label_text.ends_with("_Name") {
                if !show_class {
                    info_title = loc.resolve(&s.label_text).to_string();
                }
                idx += 1;
                continue;
            }
            let resolved = loc.resolve(&s.label_text);
            if idx + 1 < labels.len() && labels[idx + 1].ypos == s.ypos {
                let rhs = loc.resolve(&labels[idx + 1].label_text);
                info_lines.push(format!("{resolved}  {rhs}"));
                idx += 2;
            } else {
                info_lines.push(resolved.to_string());
                idx += 1;
            }
        }
    } else if active_btns.hovered_cost > 0 {
        info_lines.push(format!("Price: ${}", active_btns.hovered_cost));
    }

    for (mut t, mut vis, mut tnode) in &mut info_sets.p3() {
        if **t != info_title {
            (**t).clone_from(&info_title);
        }
        if info_title.is_empty() {
            *vis = Visibility::Hidden;
            tnode.display = Display::None;
        } else {
            *vis = Visibility::Inherited;
            tnode.display = Display::Flex;
        }
    }
    let body_joined = info_lines.join("\n");
    for mut t in &mut info_sets.p4() {
        if **t != body_joined {
            (**t).clone_from(&body_joined);
        }
    }
}
