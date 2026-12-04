//! CS 1.6 `CCSClientScoreBoardDialog` 1:1 VGUI2 implementation driven by `UI/ScoreBoard.res` and `ClientScheme.res`.

use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use super::res_layout::load_res_controls;
use super::scheme::{VguiSchemes, scale_x, scale_y};
use super::vdf::VguiLocalization;
use crate::audio::GameSearchPaths;
use crate::hud::text_channels::{CsGameRulesState, HudFontResources};
use crate::player::PlayerController;

const MAX_SCOREBOARD_ROWS: usize = 8;

#[derive(Component)]
pub struct VguiScoreBoardRoot;

#[derive(Component)]
pub struct VguiScoreBoardHeaderName;

#[derive(Component)]
pub struct VguiScoreBoardSectionBox(pub usize);

#[derive(Component)]
pub struct VguiScoreBoardSectionHeader(pub usize); // 0 = T, 1 = CT, 2 = Spec

#[derive(Component)]
pub struct VguiScoreBoardRow(pub usize);

#[derive(Component)]
pub struct VguiScoreBoardCell {
    pub row: usize,
    pub col: usize, // 0=name, 1=class, 2=frags, 3=deaths, 4=ping
}

#[derive(Resource, Debug, Clone)]
pub struct ScoreBoardLayoutSpec {
    pub base_wide: f32,
    pub base_tall: f32,
    pub line_spacing: f32,
}

impl Default for ScoreBoardLayoutSpec {
    fn default() -> Self {
        Self {
            base_wide: 512.0,
            base_tall: 405.0,
            line_spacing: 10.0,
        }
    }
}

#[allow(clippy::too_many_lines)]
pub fn spawn_scoreboard_system(
    mut commands: Commands,
    search_paths: Option<Res<GameSearchPaths>>,
    schemes: Res<VguiSchemes>,
    loc: Res<VguiLocalization>,
    fonts_opt: Option<Res<HudFontResources>>,
) {
    let mut spec = ScoreBoardLayoutSpec::default();
    if let Some(sp) = search_paths.as_deref() {
        let ctrls = load_res_controls("resource/UI/ScoreBoard.res", sp);
        if let Some(root) = ctrls
            .iter()
            .find(|c| c.field_name.eq_ignore_ascii_case("ClientScoreBoard"))
        {
            spec.base_wide = root.wide.parse::<f32>().unwrap_or(512.0);
            spec.base_tall = root.tall.parse::<f32>().unwrap_or(405.0);
        }
        if let Some(list) = ctrls
            .iter()
            .find(|c| c.field_name.eq_ignore_ascii_case("PlayerList"))
            && list.line_spacing > 0
        {
            spec.line_spacing = list.line_spacing as f32;
        }
    }
    commands.insert_resource(spec.clone());

    let client = &schemes.client;
    let bg_col = client.color("ListBgColor", Color::srgba_u8(0, 0, 0, 128));
    let border_col = client.color("BorderDark", Color::srgba_u8(188, 112, 0, 128));
    let header_col = client.color("SectionTextColor", Color::srgba_u8(255, 176, 0, 255));
    let divider_col = client.color("SectionDividerColor", Color::srgba_u8(188, 112, 0, 128));
    let t_col = client.color("team1", Color::srgba_u8(255, 64, 64, 255));
    let ct_col = client.color("team2", Color::srgba_u8(153, 204, 255, 255));
    let spec_col = client.color("team0", Color::srgba_u8(204, 204, 204, 255));

    let font = fonts_opt
        .as_ref()
        .map_or_else(Handle::default, |f| f.ui_font.clone());
    let font_size = client.font_tall("DefaultSmall", 768, 14.0);

    let root = commands
        .spawn((
            VguiScoreBoardRoot,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px((1024.0 - scale_x(spec.base_wide, 1024.0)) * 0.5),
                top: Val::Px((768.0 - scale_y(spec.base_tall, 768.0)) * 0.5),
                width: Val::Px(scale_x(spec.base_wide, 1024.0)),
                height: Val::Px(scale_y(spec.base_tall, 768.0)),
                padding: UiRect::all(Val::Px(10.0)),
                border: UiRect::all(Val::Px(1.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(4.0),
                ..default()
            },
            BorderRadius::all(Val::Px(12.0)),
            BackgroundColor(bg_col),
            BorderColor(border_col),
            GlobalZIndex(80),
            Visibility::Hidden,
        ))
        .id();

    // Section 0: Column headers (ClientScoreBoardDialog::AddHeader)
    let hdr_row = commands
        .spawn(Node {
            width: Val::Percent(100.0),
            height: Val::Px(22.0),
            align_items: AlignItems::Center,
            padding: UiRect::horizontal(Val::Px(8.0)),
            border: UiRect::bottom(Val::Px(1.0)),
            ..default()
        })
        .insert(BorderColor(divider_col))
        .with_children(|r| {
            let cols = [
                ("", 54.0, JustifyText::Left),
                ("", 10.0, JustifyText::Left),
                (loc.resolve("#PlayerScore"), 12.0, JustifyText::Right),
                (loc.resolve("#PlayerDeath"), 12.0, JustifyText::Right),
                (loc.resolve("#PlayerPing"), 12.0, JustifyText::Right),
            ];
            for (label, pct, justify) in cols {
                r.spawn((
                    Text::new(label.to_string()),
                    TextFont {
                        font: font.clone(),
                        font_size,
                        font_smoothing: bevy::text::FontSmoothing::None,
                    },
                    TextColor(header_col),
                    TextLayout::new_with_justify(justify),
                    Node {
                        width: Val::Percent(pct),
                        ..default()
                    },
                ));
            }
        })
        .id();
    commands.entity(root).add_child(hdr_row);

    // Sections 1 (Terrorists), 2 (Counter-Terrorists), 3 (Spectators)
    let sections = [
        (0usize, loc.resolve("#Cstrike_ScoreBoard_Ter"), t_col),
        (1usize, loc.resolve("#Cstrike_ScoreBoard_CT"), ct_col),
        (2usize, loc.resolve("#Spectators"), spec_col),
    ];
    let mut row_idx = 0usize;
    for (sec_id, sec_title, sec_col) in sections {
        let sec_hdr = commands
            .spawn((
                VguiScoreBoardSectionBox(sec_id),
                Node {
                    width: Val::Percent(100.0),
                    height: Val::Px(22.0),
                    align_items: AlignItems::Center,
                    margin: UiRect::top(Val::Px(6.0)),
                    padding: UiRect::horizontal(Val::Px(8.0)),
                    border: UiRect::bottom(Val::Px(1.0)),
                    ..default()
                },
                BorderColor(divider_col),
            ))
            .with_children(|s| {
                s.spawn((
                    VguiScoreBoardSectionHeader(sec_id),
                    Text::new(sec_title.to_string()),
                    TextFont {
                        font: font.clone(),
                        font_size,
                        font_smoothing: bevy::text::FontSmoothing::None,
                    },
                    TextColor(sec_col),
                ));
            })
            .id();
        commands.entity(root).add_child(sec_hdr);

        // Reserve player rows under each section (first slot holds LocalPlayer when in that team)
        let slots = if sec_id < 2 { 2 } else { 1 };
        for _ in 0..slots {
            if row_idx >= MAX_SCOREBOARD_ROWS {
                break;
            }
            let r_ent = commands
                .spawn((
                    VguiScoreBoardRow(row_idx),
                    Node {
                        width: Val::Percent(100.0),
                        height: Val::Px(20.0),
                        align_items: AlignItems::Center,
                        padding: UiRect::horizontal(Val::Px(8.0)),
                        ..default()
                    },
                    Visibility::Hidden,
                ))
                .with_children(|r| {
                    let widths = [54.0, 10.0, 12.0, 12.0, 12.0];
                    let aligns = [
                        JustifyText::Left,
                        JustifyText::Left,
                        JustifyText::Right,
                        JustifyText::Right,
                        JustifyText::Right,
                    ];
                    for c in 0..5 {
                        r.spawn((
                            VguiScoreBoardCell {
                                row: row_idx,
                                col: c,
                            },
                            Text::new(""),
                            TextFont {
                                font: font.clone(),
                                font_size,
                                font_smoothing: bevy::text::FontSmoothing::None,
                            },
                            TextColor(sec_col),
                            TextLayout::new_with_justify(aligns[c]),
                            Node {
                                width: Val::Percent(widths[c]),
                                ..default()
                            },
                        ));
                    }
                })
                .id();
            commands.entity(root).add_child(r_ent);
            row_idx += 1;
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub fn update_scoreboard_system(
    keyboard: Res<ButtonInput<KeyCode>>,
    spec: Res<ScoreBoardLayoutSpec>,
    schemes: Res<VguiSchemes>,
    loc: Res<VguiLocalization>,
    rules_state: Res<CsGameRulesState>,
    player_query: Query<&PlayerController>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut root_q: Query<
        (&mut Visibility, &mut Node),
        (
            With<VguiScoreBoardRoot>,
            Without<VguiScoreBoardSectionBox>,
            Without<VguiScoreBoardRow>,
        ),
    >,
    mut sec_box_q: Query<
        (&VguiScoreBoardSectionBox, &mut Node),
        (Without<VguiScoreBoardRoot>, Without<VguiScoreBoardRow>),
    >,
    mut sec_q: Query<(&VguiScoreBoardSectionHeader, &mut Text)>,
    mut row_q: Query<
        (&VguiScoreBoardRow, &mut Visibility, &mut Node),
        (
            Without<VguiScoreBoardRoot>,
            Without<VguiScoreBoardSectionBox>,
        ),
    >,
    mut cell_q: Query<
        (&VguiScoreBoardCell, &mut Text, &mut TextColor),
        Without<VguiScoreBoardSectionHeader>,
    >,
) {
    let show = keyboard.pressed(KeyCode::Tab);
    let (sw, sh) = windows
        .get_single()
        .map_or((1024.0, 768.0), |w| (w.width(), w.height()));
    let scaled_w = scale_x(spec.base_wide, sw);
    let scaled_h = scale_y(spec.base_tall, sh);

    for (mut vis, mut node) in &mut root_q {
        let target = if show {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *vis != target {
            *vis = target;
        }
        node.left = Val::Px(((sw - scaled_w) * 0.5).max(0.0));
        node.top = Val::Px(((sh - scaled_h) * 0.5).max(0.0));
        node.width = Val::Px(scaled_w);
        node.height = Val::Px(scaled_h);
    }

    if !show {
        return;
    }

    let Ok(player) = player_query.get_single() else {
        return;
    };
    let active_sec = match player.team {
        goldhub_game_cstrike::CsTeam::Terrorist => 0usize,
        goldhub_game_cstrike::CsTeam::CounterTerrorist => 1usize,
        _ => 2usize,
    };

    for (sec, mut txt) in &mut sec_q {
        let count = usize::from(sec.0 == active_sec);
        let label = match sec.0 {
            0 => format!(
                "{}    -   {} player(s)   |   Score: {}",
                loc.resolve("#Cstrike_ScoreBoard_Ter"),
                count,
                rules_state.rules.t_score
            ),
            1 => format!(
                "{}    -   {} player(s)   |   Score: {}",
                loc.resolve("#Cstrike_ScoreBoard_CT"),
                count,
                rules_state.rules.ct_score
            ),
            _ => format!("{} ({})", loc.resolve("#Spectators"), count),
        };
        if **txt != label {
            (**txt) = label;
        }
    }

    for (sec_box, mut node) in &mut sec_box_q {
        node.display = if sec_box.0 == active_sec {
            Display::Flex
        } else {
            Display::None
        };
    }

    // Row 0 = first row of Terrorists, Row 2 = first row of CT, Row 4 = first row of Spectators
    let active_row = match active_sec {
        0 => 0usize,
        1 => 2usize,
        _ => 4usize,
    };
    for (row, mut vis, mut node) in &mut row_q {
        let is_active = row.0 == active_row;
        let target = if is_active {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *vis != target {
            *vis = target;
        }
        node.display = if is_active {
            Display::Flex
        } else {
            Display::None
        };
    }

    let client = &schemes.client;
    let alive_col = match active_sec {
        0 => client.color("team1", Color::srgba_u8(255, 64, 64, 255)),
        1 => client.color("team2", Color::srgba_u8(153, 204, 255, 255)),
        _ => client.color("team0", Color::srgba_u8(204, 204, 204, 255)),
    };
    let row_col = if player.health <= 0.0 && active_sec < 2 {
        Color::srgba_u8(135, 135, 135, 255)
    } else {
        alive_col
    };
    let status_str = if player.health <= 0.0 && active_sec < 2 {
        loc.resolve("#Cstrike_DEAD")
    } else if player.has_defuser && active_sec == 1 {
        loc.resolve("#Cstrike_DEFUSE_KIT")
    } else {
        ""
    };

    for (cell, mut txt, mut tc) in &mut cell_q {
        if cell.row != active_row {
            continue;
        }
        let val = match cell.col {
            0 => "LocalPlayer",
            1 => status_str,
            2..=4 => "0",
            _ => "",
        };
        if **txt != val {
            (**txt) = val.to_string();
        }
        if tc.0 != row_col {
            tc.0 = row_col;
        }
    }
}
