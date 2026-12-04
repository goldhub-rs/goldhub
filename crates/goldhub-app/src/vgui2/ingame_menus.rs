//! CS 1.6 1:1 VGUI2 In-Game Menus (`MainBuyMenu.res`, `Buy*.res`, `Teammenu.res`, `Classmenu_*.res`, `classes/*.res`).

use std::collections::HashMap;

use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use super::res_layout::{ResControlSpec, load_res_controls};
use super::scheme::{VguiSchemes, scale_x, scale_y};
use super::vdf::{VguiLocalization, load_vgui_tga};
use crate::audio::GameSearchPaths;
use crate::combat::{BuyMenuCategory, BuyMenuState, parse_buy_alias};
use crate::hud::text_channels::{ConsoleOverlayState, CsGameRulesState, HudFontResources};
use crate::player::PlayerController;
use goldhub_game_cstrike::BuyItem;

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
}

#[derive(Component)]
pub struct VguiInGameMenuRoot;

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

#[allow(clippy::too_many_lines)]
pub fn spawn_ingame_menus_system(
    mut commands: Commands,
    search_paths: Option<Res<GameSearchPaths>>,
    schemes: Res<VguiSchemes>,
    fonts_opt: Option<Res<HudFontResources>>,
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
    commands.insert_resource(cache);
    commands.init_resource::<VguiInGameActiveButtons>();

    let client = &schemes.client;
    let window_bg = client.color("WindowBG", Color::srgba_u8(0, 0, 0, 200));
    let btn_bg = client.color("ButtonBG", Color::srgba_u8(0, 0, 0, 64));
    let border_col = client.color("BorderBright", Color::srgba_u8(188, 112, 0, 128));
    let amber = client.color("BaseText", Color::srgba_u8(255, 176, 0, 255));
    let font = fonts_opt
        .as_ref()
        .map_or_else(Handle::default, |f| f.engine_font.clone());
    let small_font = fonts_opt
        .as_ref()
        .map_or_else(Handle::default, |f| f.ui_font.clone());

    // Centered rounded VGUI2 window (`left/right/top/bottom: 32px`, `BorderRadius(12px)`)
    let root = commands
        .spawn((
            VguiInGameMenuRoot,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(32.0),
                right: Val::Px(32.0),
                top: Val::Px(32.0),
                bottom: Val::Px(32.0),
                border: UiRect::all(Val::Px(1.0)),
                ..default()
            },
            BorderRadius::all(Val::Px(12.0)),
            BorderColor(border_col),
            BackgroundColor(window_bg),
            GlobalZIndex(85),
            Visibility::Hidden,
        ))
        .id();

    let title = commands
        .spawn((
            VguiInGameMenuTitle,
            Text::new("BUY MENU"),
            TextFont {
                font: font.clone(),
                font_size: 24.0,
                font_smoothing: bevy::text::FontSmoothing::None,
            },
            TextColor(amber),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(scale_x(76.0, 1024.0)),
                top: Val::Px(scale_y(22.0, 768.0)),
                ..default()
            },
        ))
        .id();

    let money = commands
        .spawn((
            VguiInGameMenuMoney,
            Text::new(""),
            TextFont {
                font: small_font.clone(),
                font_size: 14.0,
                font_smoothing: bevy::text::FontSmoothing::None,
            },
            TextColor(amber),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(scale_x(200.0, 1024.0)),
                top: Val::Px(scale_y(36.0, 768.0)),
                ..default()
            },
        ))
        .id();

    let divider = commands
        .spawn((
            VguiInGameMenuDivider,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(scale_x(236.0, 1024.0)),
                top: Val::Px(scale_y(116.0, 768.0)),
                width: Val::Px(2.0),
                height: Val::Px(scale_y(284.0, 768.0)),
                ..default()
            },
            BackgroundColor(border_col),
        ))
        .id();

    commands.entity(root).add_children(&[title, money, divider]);

    // 11 reusable left-column MouseOverPanelButton slots (ypos = 116 + i*32, Cancel at 380)
    for idx in 0..11 {
        let btn = commands
            .spawn((
                VguiInGameMenuButtonSlot(idx),
                Button,
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(scale_x(76.0, 1024.0)),
                    top: Val::Px(scale_y(116.0 + (idx as f32) * 32.0, 768.0)),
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
        commands.entity(root).add_child(btn);
    }

    // Right-hand `ItemInfo` / `ClassInfo` panel (`xpos=244, ypos=116, wide=300, tall=380`)
    let info_panel = commands
        .spawn((
            VguiInGameInfoPanel,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(scale_x(244.0, 1024.0)),
                top: Val::Px(scale_y(116.0, 768.0)),
                width: Val::Px(scale_x(300.0, 1024.0)),
                height: Val::Px(scale_y(340.0, 768.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(8.0),
                ..default()
            },
            Visibility::Hidden,
        ))
        .with_children(|info| {
            info.spawn((
                VguiInGameInfoImage,
                ImageNode::default(),
                Node {
                    width: Val::Px(scale_x(256.0, 1024.0)),
                    height: Val::Px(scale_y(128.0, 768.0)),
                    ..default()
                },
                BackgroundColor(Color::srgba_u8(0, 0, 0, 128)),
            ));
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
    commands.entity(root).add_child(info_panel);
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub fn update_ingame_menus_system(
    keyboard: Res<ButtonInput<KeyCode>>,
    console: Res<ConsoleOverlayState>,
    schemes: Res<VguiSchemes>,
    loc: Res<VguiLocalization>,
    cache: Res<VguiMenuResCache>,
    mut buy_menu: ResMut<BuyMenuState>,
    mut team_class: ResMut<VguiTeamClassState>,
    mut active_btns: ResMut<VguiInGameActiveButtons>,
    mut player_q: Query<&mut PlayerController>,
    rules_state: Res<CsGameRulesState>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut ui_sets: ParamSet<(
        Query<&mut Visibility, With<VguiInGameMenuRoot>>,
        Query<(&mut Text, &mut Node), With<VguiInGameMenuTitle>>,
        Query<(&mut Text, &mut Node), With<VguiInGameMenuMoney>>,
        Query<(
            &VguiInGameMenuButtonSlot,
            &Interaction,
            &mut Visibility,
            &mut BackgroundColor,
            &mut Node,
        )>,
        Query<(&VguiInGameMenuButtonText, &mut Text)>,
    )>,
    mut reset_events: EventWriter<crate::entity::RoundResetEvent>,
) {
    if console.open {
        *team_class = VguiTeamClassState::Closed;
    } else if keyboard.just_pressed(KeyCode::KeyM) && !buy_menu.is_open() {
        *team_class = match *team_class {
            VguiTeamClassState::Closed => VguiTeamClassState::TeamMenu,
            _ => VguiTeamClassState::Closed,
        };
    } else if keyboard.just_pressed(KeyCode::Escape) && *team_class != VguiTeamClassState::Closed {
        *team_class = VguiTeamClassState::Closed;
    }

    let Ok(mut player) = player_q.get_single_mut() else {
        return;
    };

    let show_buy = buy_menu.is_open();
    let show_tc = !show_buy && *team_class != VguiTeamClassState::Closed;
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
    let is_ct = player.team == goldhub_game_cstrike::CsTeam::CounterTerrorist;

    // Pick `.res` file path matching current active menu
    let (title_str, controls): (String, Vec<ResControlSpec>) = if show_buy {
        let res_key = match buy_menu.category {
            BuyMenuCategory::Main | BuyMenuCategory::Closed => "resource/UI/MainBuyMenu.res",
            BuyMenuCategory::Pistols => {
                if is_ct {
                    "resource/UI/BuyPistols_CT.res"
                } else {
                    "resource/UI/BuyPistols_TER.res"
                }
            }
            BuyMenuCategory::Shotguns => "resource/UI/BuyShotguns.res",
            BuyMenuCategory::Smgs => {
                if is_ct {
                    "resource/UI/BuySubMachineguns_CT.res"
                } else {
                    "resource/UI/BuySubMachineguns_TER.res"
                }
            }
            BuyMenuCategory::Rifles => {
                if is_ct {
                    "resource/UI/BuyRifles_CT.res"
                } else {
                    "resource/UI/BuyRifles_TER.res"
                }
            }
            BuyMenuCategory::MachineGuns => "resource/UI/BuyMachineguns.res",
            BuyMenuCategory::Equipment => {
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

    for (mut txt, mut node) in &mut ui_sets.p1() {
        if **txt != title_str {
            (**txt).clone_from(&title_str);
        }
        node.left = Val::Px(scale_x(76.0, sw));
        node.top = Val::Px(scale_y(22.0, sh));
    }

    let money_str = if show_buy {
        format!("Money: ${}", player.money)
    } else {
        format!(
            "CT {} : {} T",
            rules_state.rules.ct_score, rules_state.rules.t_score
        )
    };
    for (mut txt, mut node) in &mut ui_sets.p2() {
        if **txt != money_str {
            (**txt).clone_from(&money_str);
        }
        node.left = Val::Px(scale_x(200.0, sw));
        node.top = Val::Px(scale_y(36.0, sh));
    }

    // Collect interactive buttons from `.res` (preserving exact MainBuyMenu Autobuy/Rebuy right column;
    // hiding Condition Zero 5th classes `spetsnaz`/`militia` per CS 1.6 rules).
    let btn_specs: Vec<&ResControlSpec> = controls
        .iter()
        .filter(|c| {
            c.visible
                && (c.control_name == "MouseOverPanelButton" || c.control_name == "Button")
                && !c.field_name.eq_ignore_ascii_case("spetsnaz")
                && !c.field_name.eq_ignore_ascii_case("militia")
                && !c.field_name.eq_ignore_ascii_case("vipbutton")
        })
        .take(11)
        .collect();

    let client = &schemes.client;
    let btn_normal = client.color("ButtonBG", Color::srgba_u8(0, 0, 0, 64));
    let btn_armed = client.color("SelectionBG", Color::srgba_u8(255, 176, 0, 100));

    let mut clicked_cmd: Option<String> = None;
    for (slot, interaction, mut vis, mut bg, mut node) in &mut ui_sets.p3() {
        if let Some(spec) = btn_specs.get(slot.0) {
            *vis = Visibility::Inherited;
            let x = spec.xpos.parse::<f32>().unwrap_or(76.0);
            let y = spec.ypos.parse::<f32>().unwrap_or(116.0);
            let w = spec.wide.parse::<f32>().unwrap_or(148.0);
            let h = spec.tall.parse::<f32>().unwrap_or(20.0);
            node.left = Val::Px(scale_x(x, sw));
            node.top = Val::Px(scale_y(y, sh));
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

    for (bt, mut txt) in &mut ui_sets.p4() {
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

    // Handle mouse click actions for `.res` commands
    if let Some(cmd) = clicked_cmd {
        let lower = cmd.to_ascii_lowercase();
        if lower == "vguicancel" || lower.starts_with("vguicancel;") {
            buy_menu.close();
            *team_class = VguiTeamClassState::Closed;
        } else if lower.contains("buypistols") {
            buy_menu.category = BuyMenuCategory::Pistols;
        } else if lower.contains("buyshotguns") {
            buy_menu.category = BuyMenuCategory::Shotguns;
        } else if lower.contains("buysubmachineguns") {
            buy_menu.category = BuyMenuCategory::Smgs;
        } else if lower.contains("buyrifles") {
            buy_menu.category = BuyMenuCategory::Rifles;
        } else if lower.contains("buymachineguns") {
            buy_menu.category = BuyMenuCategory::MachineGuns;
        } else if lower.contains("buyequipment") {
            buy_menu.category = BuyMenuCategory::Equipment;
        } else if let Some(rest) = lower.strip_prefix("jointeam ") {
            let team_id = rest.trim().parse::<u8>().unwrap_or(5);
            player.team = match team_id {
                1 => goldhub_game_cstrike::CsTeam::Terrorist,
                6 => goldhub_game_cstrike::CsTeam::Spectator,
                _ => goldhub_game_cstrike::CsTeam::CounterTerrorist,
            };
            if team_id == 6 {
                *team_class = VguiTeamClassState::Closed;
            } else {
                *team_class = VguiTeamClassState::ClassMenu;
            }
        } else if lower.starts_with("joinclass ") {
            *team_class = VguiTeamClassState::Closed;
            reset_events.send(crate::entity::RoundResetEvent);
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

/// Updates the right-hand `ItemInfo` / `ClassInfo` panel (`classes/<field>.res` + `gfx/vgui/*.tga`)
/// in a separate system to avoid Bevy `B0001` query conflicts on `Visibility`, `Node`, and `Text`.
#[allow(clippy::too_many_arguments)]
pub fn update_ingame_info_panel_system(
    loc: Res<VguiLocalization>,
    cache: Res<VguiMenuResCache>,
    buy_menu: Res<BuyMenuState>,
    team_class: Res<VguiTeamClassState>,
    active_btns: Res<VguiInGameActiveButtons>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut info_sets: ParamSet<(
        Query<(&mut Visibility, &mut Node), With<VguiInGameInfoPanel>>,
        Query<(&mut ImageNode, &mut Visibility), With<VguiInGameInfoImage>>,
        Query<&mut Text, (With<VguiInGameInfoTitle>, Without<VguiInGameInfoBody>)>,
        Query<&mut Text, (With<VguiInGameInfoBody>, Without<VguiInGameInfoTitle>)>,
    )>,
) {
    let show_buy = buy_menu.is_open();
    let show_info = (show_buy && buy_menu.category != BuyMenuCategory::Main)
        || (!show_buy && *team_class == VguiTeamClassState::ClassMenu);
    let (sw, sh) = windows
        .get_single()
        .map_or((1024.0, 768.0), |w| (w.width(), w.height()));

    for (mut vis, mut node) in &mut info_sets.p0() {
        *vis = if show_info {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        node.left = Val::Px(scale_x(244.0, sw));
        node.top = Val::Px(scale_y(116.0, sh));
        node.width = Val::Px(scale_x(300.0, sw));
        node.height = Val::Px(scale_y(340.0, sh));
    }
    if show_info {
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
        for (mut img_node, mut vis) in &mut info_sets.p1() {
            if let Some(ref handle) = preview_img {
                img_node.image = handle.clone();
                *vis = Visibility::Inherited;
            } else {
                *vis = Visibility::Hidden;
            }
        }

        let mut info_title = preview_key.to_ascii_uppercase();
        let mut info_lines = Vec::new();
        if let Some(specs) = cache.class_infos.get(&preview_key) {
            let labels: Vec<&ResControlSpec> = specs
                .iter()
                .filter(|s| s.control_name == "Label" && !s.label_text.is_empty())
                .collect();
            let mut idx = 0;
            while idx < labels.len() {
                let s = labels[idx];
                let resolved = loc.resolve(&s.label_text);
                if s.field_name.eq_ignore_ascii_case("className") {
                    info_title = resolved.to_string();
                    idx += 1;
                } else if idx + 1 < labels.len() && labels[idx + 1].ypos == s.ypos {
                    // Pair left stat label (`xpos=0`) with right stat value (`xpos=140`) on the same row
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

        for mut t in &mut info_sets.p2() {
            if **t != info_title {
                (**t).clone_from(&info_title);
            }
        }
        let body_joined = info_lines.join("\n");
        for mut t in &mut info_sets.p3() {
            if **t != body_joined {
                (**t).clone_from(&body_joined);
            }
        }
    }
}
