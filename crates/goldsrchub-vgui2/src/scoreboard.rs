//! CS 1.6 `CCSClientScoreBoardDialog` 1:1 VGUI2 implementation driven by `UI/ScoreBoard.res` and `ClientScheme.res`.

use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use super::res_layout::load_res_controls;
use super::scheme::{VguiSchemes, scale_x, scale_y};
use super::vdf::VguiLocalization;
use crate::contracts::{ConnectionState, VguiFontResources, VguiMatchViewModel, VguiSearchPaths};

const MAX_SCOREBOARD_ROWS: usize = 8;

#[derive(Component)]
pub struct VguiScoreBoardRoot;

#[derive(Component)]
pub struct VguiScoreBoardSectionBox(pub usize);

#[derive(Component)]
pub struct VguiScoreBoardSectionHeader(pub usize); // 0 = T, 1 = CT, 2 = Spec

#[derive(Component)]
pub struct VguiScoreBoardSectionScore(pub usize);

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
    search_paths: Option<Res<VguiSearchPaths>>,
    schemes: Res<VguiSchemes>,
    loc: Res<VguiLocalization>,
    fonts_opt: Option<Res<VguiFontResources>>,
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
        .map_or_else(Handle::default, |f| f.regular.clone());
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

    // Section 0: Server name (`Counter-Strike` default for local game) + Column headers
    let hdr_row = commands
        .spawn((
            Node {
                width: Val::Percent(100.0),
                height: Val::Px(22.0),
                align_items: AlignItems::Center,
                padding: UiRect::horizontal(Val::Px(8.0)),
                border: UiRect::bottom(Val::Px(1.0)),
                ..default()
            },
            BorderColor(divider_col),
        ))
        .with_children(|r| {
            let cols = [
                ("Counter-Strike", 54.0, JustifyText::Left),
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
    // Section divider lines match each team's own color (`t_col`, `ct_col`, `header_col`)
    let sections = [
        (0usize, loc.resolve("#Cstrike_ScoreBoard_Ter"), t_col, t_col),
        (
            1usize,
            loc.resolve("#Cstrike_ScoreBoard_CT"),
            ct_col,
            ct_col,
        ),
        (2usize, loc.resolve("#Spectators"), spec_col, header_col),
    ];
    let mut row_idx = 0usize;
    for (sec_id, sec_title, sec_col, sec_border) in sections {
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
                BorderColor(sec_border),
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
                    TextColor(if sec_id == 2 { header_col } else { sec_col }),
                    Node {
                        width: Val::Percent(64.0),
                        ..default()
                    },
                ));
                s.spawn((
                    VguiScoreBoardSectionScore(sec_id),
                    Text::new("0"),
                    TextFont {
                        font: font.clone(),
                        font_size,
                        font_smoothing: bevy::text::FontSmoothing::None,
                    },
                    TextColor(sec_col),
                    TextLayout::new_with_justify(JustifyText::Right),
                    Node {
                        width: Val::Percent(12.0),
                        ..default()
                    },
                ));
                // Deaths column spacer
                s.spawn(Node {
                    width: Val::Percent(12.0),
                    ..default()
                });
                s.spawn((
                    Text::new(if sec_id == 2 { "" } else { "0" }),
                    TextFont {
                        font: font.clone(),
                        font_size,
                        font_smoothing: bevy::text::FontSmoothing::None,
                    },
                    TextColor(sec_col),
                    TextLayout::new_with_justify(JustifyText::Right),
                    Node {
                        width: Val::Percent(12.0),
                        ..default()
                    },
                ));
            })
            .id();
        commands.entity(root).add_child(sec_hdr);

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
    conn_state: Res<ConnectionState>,
    match_vm: Res<VguiMatchViewModel>,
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
    mut sec_q: Query<
        (&VguiScoreBoardSectionHeader, &mut Text),
        (
            Without<VguiScoreBoardSectionScore>,
            Without<VguiScoreBoardCell>,
        ),
    >,
    mut sec_score_q: Query<
        (&VguiScoreBoardSectionScore, &mut Text),
        (
            Without<VguiScoreBoardSectionHeader>,
            Without<VguiScoreBoardCell>,
        ),
    >,
    mut row_q: Query<
        (&VguiScoreBoardRow, &mut Visibility, &mut Node),
        (
            Without<VguiScoreBoardRoot>,
            Without<VguiScoreBoardSectionBox>,
        ),
    >,
    mut cell_q: Query<
        (&VguiScoreBoardCell, &mut Text, &mut TextColor),
        (
            Without<VguiScoreBoardSectionHeader>,
            Without<VguiScoreBoardSectionScore>,
        ),
    >,
) {
    let show = *conn_state == ConnectionState::Connected && keyboard.pressed(KeyCode::Tab);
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

    let active_sec = match match_vm.local_team {
        goldsrc_game_cstrike::CsTeam::Terrorist => 0usize,
        goldsrc_game_cstrike::CsTeam::CounterTerrorist => 1usize,
        _ => 2usize,
    };

    for (sec, mut txt) in &mut sec_q {
        let count = usize::from(sec.0 == active_sec);
        let label = match sec.0 {
            0 | 1 => {
                let team_name = if sec.0 == 0 {
                    loc.resolve("#Cstrike_ScoreBoard_Ter")
                } else {
                    loc.resolve("#Cstrike_ScoreBoard_CT")
                };
                let tmpl = if count == 1 {
                    loc.resolve("#Cstrike_ScoreBoard_Player")
                } else {
                    loc.resolve("#Cstrike_ScoreBoard_Players")
                };
                tmpl.replace("%s1", team_name)
                    .replace("%s2", &count.to_string())
            }
            _ => loc.resolve("#Spectators").to_string(),
        };
        if **txt != label {
            (**txt) = label;
        }
    }

    for (sec_score, mut txt) in &mut sec_score_q {
        let score_str = match sec_score.0 {
            0 => match_vm.t_score.to_string(),
            1 => match_vm.ct_score.to_string(),
            _ => String::new(),
        };
        if **txt != score_str {
            (**txt) = score_str;
        }
    }

    for (sec_box, mut node) in &mut sec_box_q {
        node.display = if sec_box.0 == active_sec {
            Display::Flex
        } else {
            Display::None
        };
    }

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
    let row_col = if !match_vm.local_alive && active_sec < 2 {
        Color::srgba_u8(135, 135, 135, 255)
    } else {
        alive_col
    };
    let status_str = if !match_vm.local_alive && active_sec < 2 {
        loc.resolve("#Cstrike_DEAD")
    } else if match_vm.local_has_defuser && active_sec == 1 {
        loc.resolve("#Cstrike_DEFUSE_KIT")
    } else {
        ""
    };

    let player_name = if match_vm.local_player_name.is_empty() {
        "LocalPlayer"
    } else {
        match_vm.local_player_name.as_str()
    };
    let frags_str = match_vm.local_frags.to_string();
    let deaths_str = match_vm.local_deaths.to_string();
    let ping_str = match_vm.local_ping.to_string();

    for (cell, mut txt, mut tc) in &mut cell_q {
        if cell.row != active_row {
            continue;
        }
        let val = match cell.col {
            0 => player_name,
            1 => status_str,
            2 => frags_str.as_str(),
            3 => deaths_str.as_str(),
            4 => ping_str.as_str(),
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
