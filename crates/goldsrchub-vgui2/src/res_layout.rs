//! `.res` layout and configuration loaders (`GameMenu.res`, `BackgroundLayout.txt`, `UI/*.res`, `classes/*.res`).

use super::vdf::{VdfNode, VdfValue, decode_vdf_bytes, parse_vdf, resolve_vgui_file};
use crate::contracts::VguiSearchPaths;

/// Parsed entry from `cstrike/resource/GameMenu.res` (matching `CGameMenuItem`).
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct GameMenuItemSpec {
    pub name: String,
    pub label: String,
    pub command: String,
    pub only_in_game: bool,
    pub not_single: bool,
    pub not_multi: bool,
    pub console_only: bool,
    pub in_game_order: i32,
}

/// Parses `resource/GameMenu.res` preserving exact item order.
#[must_use]
pub fn load_game_menu_res(search_paths: &VguiSearchPaths) -> Vec<GameMenuItemSpec> {
    if let Some(path) = resolve_vgui_file("resource/GameMenu.res", search_paths)
        && let Ok(bytes) = std::fs::read(path)
    {
        let text = decode_vdf_bytes(&bytes);
        let items = parse_game_menu_vdf(&text);
        if !items.is_empty() {
            return items;
        }
    }
    default_cs16_game_menu()
}

#[must_use]
pub fn parse_game_menu_vdf(text: &str) -> Vec<GameMenuItemSpec> {
    let roots = parse_vdf(text);
    let Some(root) = roots
        .iter()
        .find(|n| n.key.eq_ignore_ascii_case("GameMenu"))
        .and_then(VdfNode::as_block)
    else {
        return Vec::new();
    };
    let mut items = Vec::with_capacity(root.len());
    for entry in root {
        if entry.as_block().is_none() {
            continue;
        }
        let label = entry.get_str("label").unwrap_or("").to_string();
        let command = entry.get_str("command").unwrap_or("").to_string();
        let name = entry.get_str("name").unwrap_or(&label).to_string();
        items.push(GameMenuItemSpec {
            name,
            label,
            command,
            only_in_game: entry.get_i32("OnlyInGame").unwrap_or(0) != 0,
            not_single: entry.get_i32("notsingle").unwrap_or(0) != 0,
            not_multi: entry.get_i32("notmulti").unwrap_or(0) != 0,
            console_only: entry.get_i32("ConsoleOnly").unwrap_or(0) != 0,
            in_game_order: entry.get_i32("InGameOrder").unwrap_or(0),
        });
    }
    items
}

#[must_use]
pub fn default_cs16_game_menu() -> Vec<GameMenuItemSpec> {
    vec![
        GameMenuItemSpec {
            name: "ResumeGame".into(),
            label: "#GameUI_GameMenu_ResumeGame".into(),
            command: "ResumeGame".into(),
            only_in_game: true,
            not_single: false,
            not_multi: false,
            console_only: false,
            in_game_order: 0,
        },
        GameMenuItemSpec {
            name: "Disconnect".into(),
            label: "#GameUI_GameMenu_Disconnect".into(),
            command: "Disconnect".into(),
            only_in_game: true,
            not_single: true,
            not_multi: false,
            console_only: false,
            in_game_order: 0,
        },
        GameMenuItemSpec {
            name: "Spacer".into(),
            label: String::new(),
            command: String::new(),
            only_in_game: true,
            not_single: false,
            not_multi: false,
            console_only: false,
            in_game_order: 0,
        },
        GameMenuItemSpec {
            name: "NewGame".into(),
            label: "#GameUI_GameMenu_NewGame".into(),
            command: "OpenCreateMultiplayerGameDialog".into(),
            only_in_game: false,
            not_single: false,
            not_multi: false,
            console_only: false,
            in_game_order: 0,
        },
        GameMenuItemSpec {
            name: "FindServers".into(),
            label: "#GameUI_GameMenu_FindServers".into(),
            command: "OpenServerBrowser".into(),
            only_in_game: false,
            not_single: false,
            not_multi: false,
            console_only: false,
            in_game_order: 0,
        },
        GameMenuItemSpec {
            name: "Options".into(),
            label: "#GameUI_GameMenu_Options".into(),
            command: "OpenOptionsDialog".into(),
            only_in_game: false,
            not_single: false,
            not_multi: false,
            console_only: false,
            in_game_order: 0,
        },
        GameMenuItemSpec {
            name: "Quit".into(),
            label: "#GameUI_GameMenu_Quit".into(),
            command: "Quit".into(),
            only_in_game: false,
            not_single: false,
            not_multi: false,
            console_only: false,
            in_game_order: 0,
        },
    ]
}

/// Parsed `BackgroundLayout.txt` tile grid (`resolution 1024 768` + 4x3 TGA tiles).
#[derive(Debug, Clone)]
pub struct BackgroundTileSpec {
    pub path: String,
    pub scaled: bool,
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone)]
pub struct BackgroundLayoutSpec {
    pub base_w: f32,
    pub base_h: f32,
    pub tiles: Vec<BackgroundTileSpec>,
}

impl Default for BackgroundLayoutSpec {
    fn default() -> Self {
        Self {
            base_w: 1024.0,
            base_h: 768.0,
            tiles: Vec::new(),
        }
    }
}

#[must_use]
pub fn load_background_layout(search_paths: &VguiSearchPaths) -> BackgroundLayoutSpec {
    let Some(path) = resolve_vgui_file("resource/BackgroundLayout.txt", search_paths) else {
        return BackgroundLayoutSpec::default();
    };
    let Ok(bytes) = std::fs::read(path) else {
        return BackgroundLayoutSpec::default();
    };
    parse_background_layout(&decode_vdf_bytes(&bytes))
}

#[must_use]
pub fn parse_background_layout(text: &str) -> BackgroundLayoutSpec {
    let mut spec = BackgroundLayoutSpec::default();
    for raw in text.lines() {
        let line = raw.split("//").next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 3 && parts[0].eq_ignore_ascii_case("resolution") {
            spec.base_w = parts[1].parse::<f32>().unwrap_or(1024.0);
            spec.base_h = parts[2].parse::<f32>().unwrap_or(768.0);
        } else if parts.len() >= 4 {
            let scaled = parts[1].eq_ignore_ascii_case("scaled");
            let x = parts[2].parse::<f32>().unwrap_or(0.0);
            let y = parts[3].parse::<f32>().unwrap_or(0.0);
            spec.tiles.push(BackgroundTileSpec {
                path: parts[0].to_string(),
                scaled,
                x,
                y,
            });
        }
    }
    spec
}

/// Generic VGUI2 `.res` control descriptor (`LoadControlSettings` parity).
#[derive(Debug, Clone)]
#[allow(clippy::struct_excessive_bools)]
pub struct ResControlSpec {
    pub section_name: String,
    pub control_name: String,
    pub field_name: String,
    pub xpos: String,
    pub ypos: String,
    pub wide: String,
    pub tall: String,
    pub visible: bool,
    pub enabled: bool,
    pub zpos: i32,
    pub auto_resize: i32,
    pub pin_corner: i32,
    pub label_text: String,
    pub text_alignment: String,
    pub font: String,
    pub command: String,
    pub cost: i32,
    pub image: String,
    pub fill_color: String,
    pub scale_image: bool,
    pub brighttext: bool,
    pub dulltext: bool,
    pub line_spacing: i32,
}

/// Parses a `resource/UI/*.res` or `classes/*.res` layout file into a flat list of controls.
#[must_use]
pub fn load_res_controls(rel_path: &str, search_paths: &VguiSearchPaths) -> Vec<ResControlSpec> {
    let Some(path) = resolve_vgui_file(rel_path, search_paths) else {
        return Vec::new();
    };
    let Ok(bytes) = std::fs::read(path) else {
        return Vec::new();
    };
    parse_res_controls(&decode_vdf_bytes(&bytes))
}

#[must_use]
pub fn parse_res_controls(text: &str) -> Vec<ResControlSpec> {
    let roots = parse_vdf(text);
    let Some(root_block) = roots.first().and_then(|n| match &n.value {
        VdfValue::Block(children) => Some(children),
        VdfValue::String(_) => None,
    }) else {
        return Vec::new();
    };

    let mut out = Vec::with_capacity(root_block.len());
    for node in root_block {
        if node.as_block().is_none() {
            continue;
        }
        let Some(control_name) = node.get_str("ControlName") else {
            continue;
        };
        out.push(ResControlSpec {
            section_name: node.key.clone(),
            control_name: control_name.to_string(),
            field_name: node.get_str("fieldName").unwrap_or(&node.key).to_string(),
            xpos: node.get_str("xpos").unwrap_or("0").to_string(),
            ypos: node.get_str("ypos").unwrap_or("0").to_string(),
            wide: node.get_str("wide").unwrap_or("64").to_string(),
            tall: node.get_str("tall").unwrap_or("24").to_string(),
            visible: node.get_i32("visible").unwrap_or(1) != 0,
            enabled: node.get_i32("enabled").unwrap_or(1) != 0,
            zpos: node.get_i32("zpos").unwrap_or(0),
            auto_resize: node.get_i32("autoResize").unwrap_or(0),
            pin_corner: node.get_i32("pinCorner").unwrap_or(0),
            label_text: node.get_last_str("labelText").unwrap_or("").to_string(),
            text_alignment: node.get_str("textAlignment").unwrap_or("west").to_string(),
            font: node.get_str("font").unwrap_or("Default").to_string(),
            command: node
                .get_str("command")
                .or_else(|| node.get_str("Command"))
                .unwrap_or("")
                .to_string(),
            cost: node.get_i32("cost").unwrap_or(0),
            image: node.get_str("image").unwrap_or("").to_string(),
            fill_color: node.get_str("fillColor").unwrap_or("").to_string(),
            scale_image: node.get_i32("scaleImage").unwrap_or(0) != 0,
            brighttext: node.get_i32("brighttext").unwrap_or(0) != 0,
            dulltext: node.get_i32("dulltext").unwrap_or(0) != 0,
            line_spacing: node.get_i32("linespacing").unwrap_or(0),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_game_menu_and_background_layout() {
        let menu_vdf = r##"
        "GameMenu"
        {
            "1" { "label" "#GameUI_GameMenu_ResumeGame" "command" "ResumeGame" "OnlyInGame" "1" }
            "8" { "label" "" "command" "" "OnlyInGame" "1" }
            "12" { "label" "#GameUI_GameMenu_Quit" "command" "Quit" }
        }
        "##;
        let items = parse_game_menu_vdf(menu_vdf);
        assert_eq!(items.len(), 3);
        assert!(items[0].only_in_game);
        assert!(items[1].label.is_empty());
        assert_eq!(items[2].command, "Quit");

        let bg_txt = "resolution 1024 768\nresource/background/1024_1_a_loading.tga scaled 0 0\n";
        let bg = parse_background_layout(bg_txt);
        assert_eq!((bg.base_w, bg.base_h), (1024.0, 768.0));
        assert_eq!(bg.tiles.len(), 1);
        assert!(bg.tiles[0].scaled);
    }

    #[test]
    fn test_parse_scoreboard_res_controls() {
        let sb_res = r#"
        "Resource/UI/ScoreBoard.res"
        {
            "ClientScoreBoard" { "ControlName" "CClientScoreBoardDialog" "wide" "512" "tall" "405" }
            "PlayerList" { "ControlName" "SectionedListPanel" "wide" "512" "tall" "405" "linespacing" "10" }
        }
        "#;
        let ctrls = parse_res_controls(sb_res);
        assert_eq!(ctrls.len(), 2);
        assert_eq!(ctrls[0].control_name, "CClientScoreBoardDialog");
        assert_eq!(ctrls[1].line_spacing, 10);
    }
}
