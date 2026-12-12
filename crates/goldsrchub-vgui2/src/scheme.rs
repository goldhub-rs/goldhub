//! VGUI2 Scheme loader (`TrackerScheme.res` & `ClientScheme.res`) and 640x480 proportional math.

use std::collections::HashMap;

use bevy::prelude::*;

use super::vdf::{VdfNode, VdfValue, decode_vdf_bytes, parse_vdf, resolve_vgui_file};
use crate::contracts::VguiSearchPaths;

/// 1px bevel border edges resolved from a `Scheme`'s `Borders` section.
#[derive(Debug, Clone, Copy)]
pub struct VguiBevelBorder {
    pub top: Color,
    pub left: Color,
    pub right: Color,
    pub bottom: Color,
    pub inset: [f32; 4],
}

impl Default for VguiBevelBorder {
    fn default() -> Self {
        let bright = Color::srgba_u8(136, 145, 128, 255);
        let dark = Color::srgba_u8(40, 46, 34, 255);
        Self {
            top: bright,
            left: bright,
            right: dark,
            bottom: dark,
            inset: [0.0, 0.0, 1.0, 1.0],
        }
    }
}

/// Parsed font specification from `Scheme` `Fonts`.
#[derive(Debug, Clone)]
pub struct VguiFontTier {
    pub name: String,
    pub tall: f32,
    pub weight: u32,
    pub yres_min: Option<u32>,
    pub yres_max: Option<u32>,
    pub antialias: bool,
    pub dropshadow: bool,
}

/// Complete parsed VGUI2 Scheme (`TrackerScheme` or `ClientScheme`).
#[derive(Debug, Clone)]
pub struct VguiScheme {
    pub colors: HashMap<String, Color>,
    pub base_colors: HashMap<String, Color>,
    pub base_strings: HashMap<String, String>,
    pub borders: HashMap<String, VguiBevelBorder>,
    pub fonts: HashMap<String, Vec<VguiFontTier>>,
}

impl VguiScheme {
    /// Parses a `TrackerScheme.res` or `ClientScheme.res` file text.
    #[must_use]
    pub fn from_vdf_str(text: &str) -> Self {
        let roots = parse_vdf(text);
        let mut colors = HashMap::new();
        let mut base_colors = HashMap::new();
        let mut base_strings = HashMap::new();
        let mut borders = HashMap::new();
        let mut fonts = HashMap::new();

        let scheme_node = roots.iter().find(|n| n.key.eq_ignore_ascii_case("Scheme"));
        let Some(scheme_children) = scheme_node.and_then(VdfNode::as_block) else {
            return Self::tracker_fallback();
        };

        if let Some(colors_node) = scheme_children
            .iter()
            .find(|n| n.key.eq_ignore_ascii_case("Colors"))
            && let Some(entries) = colors_node.as_block()
        {
            for entry in entries {
                if let Some(val) = entry.as_str()
                    && let Some(c) = parse_rgba_u8(val)
                {
                    colors.insert(entry.key.to_ascii_lowercase(), c);
                }
            }
        }

        if let Some(base_node) = scheme_children
            .iter()
            .find(|n| n.key.eq_ignore_ascii_case("BaseSettings"))
            && let Some(entries) = base_node.as_block()
        {
            collect_base_settings(entries, "", &colors, &mut base_colors, &mut base_strings);
        }

        if let Some(borders_node) = scheme_children
            .iter()
            .find(|n| n.key.eq_ignore_ascii_case("Borders"))
            && let Some(entries) = borders_node.as_block()
        {
            parse_borders(entries, &colors, &base_colors, &mut borders);
        }

        if let Some(fonts_node) = scheme_children
            .iter()
            .find(|n| n.key.eq_ignore_ascii_case("Fonts"))
            && let Some(entries) = fonts_node.as_block()
        {
            for font_node in entries {
                if let Some(tiers_nodes) = font_node.as_block() {
                    let mut tiers = Vec::new();
                    for tier_node in tiers_nodes {
                        if let Some(tier) = parse_font_tier(tier_node) {
                            tiers.push(tier);
                        }
                    }
                    if !tiers.is_empty() {
                        fonts.insert(font_node.key.to_ascii_lowercase(), tiers);
                    }
                }
            }
        }

        Self {
            colors,
            base_colors,
            base_strings,
            borders,
            fonts,
        }
    }

    #[must_use]
    pub fn load_tracker_scheme(search_paths: &VguiSearchPaths) -> Self {
        // Prefer authentic platform/resource/TrackerScheme.res first, then fallback to resource/TrackerScheme.res
        for dir in &search_paths.0 {
            if let Some(parent) = std::path::Path::new(dir).parent() {
                let plat = parent.join("platform/resource/TrackerScheme.res");
                if let Ok(bytes) = std::fs::read(&plat) {
                    return Self::from_vdf_str(&decode_vdf_bytes(&bytes));
                }
            }
        }
        if let Some(path) = resolve_vgui_file("resource/TrackerScheme.res", search_paths)
            && let Ok(bytes) = std::fs::read(path)
        {
            return Self::from_vdf_str(&decode_vdf_bytes(&bytes));
        }
        Self::tracker_fallback()
    }

    #[must_use]
    pub fn load_client_scheme(search_paths: &VguiSearchPaths) -> Self {
        if let Some(path) = resolve_vgui_file("resource/ClientScheme.res", search_paths)
            && let Ok(bytes) = std::fs::read(path)
        {
            return Self::from_vdf_str(&decode_vdf_bytes(&bytes));
        }
        Self::client_fallback()
    }

    #[must_use]
    pub fn color(&self, key: &str, fallback: Color) -> Color {
        let lower = key.to_ascii_lowercase();
        self.base_colors
            .get(&lower)
            .or_else(|| self.colors.get(&lower))
            .copied()
            .unwrap_or(fallback)
    }

    #[must_use]
    pub fn string(&self, key: &str) -> Option<&str> {
        self.base_strings
            .get(&key.to_ascii_lowercase())
            .map(String::as_str)
    }

    #[must_use]
    pub fn border(&self, name: &str) -> VguiBevelBorder {
        self.borders
            .get(&name.to_ascii_lowercase())
            .copied()
            .unwrap_or_default()
    }

    /// Selects the exact `yres` font tier tall value for the given screen height (`TrackerScheme`/`ClientScheme`).
    #[must_use]
    pub fn font_tall(&self, name: &str, screen_h: u32, fallback_tall: f32) -> f32 {
        let Some(tiers) = self.fonts.get(&name.to_ascii_lowercase()) else {
            return fallback_tall;
        };
        if let Some(matched) = tiers.iter().find(|t| match (t.yres_min, t.yres_max) {
            (Some(lo), Some(hi)) => screen_h >= lo && screen_h <= hi,
            _ => false,
        }) {
            return matched.tall;
        }
        tiers.first().map_or(fallback_tall, |t| t.tall)
    }

    #[must_use]
    pub fn tracker_fallback() -> Self {
        let sample = r#"
        Scheme {
            Colors {
                BaseText "216 222 211 255"
                BrightBaseText "255 255 255 255"
                DimBaseText "160 170 149 255"
                ControlText "216 222 211 255"
                BrightControlText "196 181 80 255"
                ControlBG "76 88 68 255"
                ControlDarkBG "90 106 80 255"
                WindowBG "62 70 55 255"
                SelectionBG "149 136 49 255"
                BorderBright "136 145 128 255"
                BorderDark "40 46 34 255"
                TitleText "255 255 255 255"
                TitleDimText "136 145 128 255"
            }
            BaseSettings {
                FgColor "ControlText"
                BgColor "ControlBG"
                WindowFgColor "BaseText"
                WindowBgColor "WindowBG"
                TitleBarFgColor "TitleText"
                Frame.BgColor "ControlBG"
                FrameTitleBar.TextColor "TitleText"
                InGameDesktop/MenuColor "200 200 200 255"
                InGameDesktop/ArmedMenuColor "255 255 255 255"
                InGameDesktop/DepressedMenuColor "192 186 80 255"
                InGameDesktop/MenuItemHeight "28"
                InGameDesktop/GameMenuInset "32"
            }
        }
        "#;
        Self::from_vdf_str(sample)
    }

    #[must_use]
    pub fn client_fallback() -> Self {
        let sample = r#"
        Scheme {
            Colors {
                BaseText "255 176 0 255"
                BrightControlText "255 176 0 255"
                ControlBG "0 0 0 0"
                ButtonBG "0 0 0 64"
                ControlDarkBG "0 0 0 128"
                WindowBG "0 0 0 200"
                ListBG "0 0 0 128"
                SelectionBG "255 176 0 100"
                BorderBright "188 112 0 128"
                BorderDark "188 112 0 128"
                team0 "204 204 204 255"
                team1 "255 64 64 255"
                team2 "153 204 255 255"
            }
            BaseSettings {
                FgColor "BaseText"
                ListBgColor "ListBG"
                SectionTextColor "BrightControlText"
                SectionDividerColor "BorderDark"
            }
        }
        "#;
        Self::from_vdf_str(sample)
    }
}

/// Dual VGUI2 Scheme resource (`TrackerScheme` for GameUI/Console + `ClientScheme` for CS 1.6 UI).
#[derive(Resource, Debug, Clone)]
pub struct VguiSchemes {
    pub tracker: VguiScheme,
    pub client: VguiScheme,
}

impl Default for VguiSchemes {
    fn default() -> Self {
        Self {
            tracker: VguiScheme::tracker_fallback(),
            client: VguiScheme::client_fallback(),
        }
    }
}

impl VguiSchemes {
    #[must_use]
    pub fn load(search_paths: &VguiSearchPaths) -> Self {
        Self {
            tracker: VguiScheme::load_tracker_scheme(search_paths),
            client: VguiScheme::load_client_scheme(search_paths),
        }
    }
}

/// GoldSrc `GetProportionalScaledValue` using the canonical `640x480` reference resolution.
#[inline]
#[must_use]
pub fn scale_x(val_640: f32, screen_w: f32) -> f32 {
    (val_640 * screen_w / 640.0).round()
}

#[inline]
#[must_use]
pub fn scale_y(val_480: f32, screen_h: f32) -> f32 {
    (val_480 * screen_h / 480.0).round()
}

/// Parses `.res` coordinate strings (`"116"`, `"c-150"`, `"r140"`) into pixels on `screen_dim`
/// using the `640x480` proportional base (`base_dim` = `640.0` or `480.0`).
#[must_use]
pub fn resolve_res_coord(token: &str, base_dim: f32, screen_dim: f32) -> f32 {
    let trimmed = token.trim();
    if let Some(rest) = trimmed.strip_prefix('c') {
        let offset = rest.parse::<f32>().unwrap_or(0.0);
        return ((base_dim * 0.5 + offset) * screen_dim / base_dim).round();
    }
    if let Some(rest) = trimmed.strip_prefix('r') {
        let offset = rest.parse::<f32>().unwrap_or(0.0);
        return ((base_dim - offset) * screen_dim / base_dim).round();
    }
    let v = trimmed.parse::<f32>().unwrap_or(0.0);
    (v * screen_dim / base_dim).round()
}

fn collect_base_settings(
    entries: &[VdfNode],
    prefix: &str,
    colors: &HashMap<String, Color>,
    base_colors: &mut HashMap<String, Color>,
    base_strings: &mut HashMap<String, String>,
) {
    for node in entries {
        let full_key = if prefix.is_empty() {
            node.key.to_ascii_lowercase()
        } else {
            format!("{prefix}/{}", node.key.to_ascii_lowercase())
        };
        match &node.value {
            VdfValue::String(val) => {
                base_strings.insert(full_key.clone(), val.clone());
                if let Some(c) = resolve_color_ref(val, colors) {
                    base_colors.insert(full_key, c);
                }
            }
            VdfValue::Block(children) => {
                collect_base_settings(children, &full_key, colors, base_colors, base_strings);
            }
        }
    }
}

fn parse_borders(
    entries: &[VdfNode],
    colors: &HashMap<String, Color>,
    base_colors: &HashMap<String, Color>,
    out: &mut HashMap<String, VguiBevelBorder>,
) {
    let mut aliases = Vec::new();
    for node in entries {
        match &node.value {
            VdfValue::String(target) => {
                aliases.push((node.key.to_ascii_lowercase(), target.to_ascii_lowercase()));
            }
            VdfValue::Block(children) => {
                let mut border = VguiBevelBorder::default();
                for prop in children {
                    if prop.key.eq_ignore_ascii_case("inset")
                        && let Some(s) = prop.as_str()
                    {
                        let nums: Vec<f32> = s
                            .split_whitespace()
                            .filter_map(|p| p.parse::<f32>().ok())
                            .collect();
                        if nums.len() == 4 {
                            border.inset = [nums[0], nums[1], nums[2], nums[3]];
                        }
                    } else if let Some(side_color) =
                        first_side_layer_color(prop, colors, base_colors)
                    {
                        if prop.key.eq_ignore_ascii_case("Left") {
                            border.left = side_color;
                        } else if prop.key.eq_ignore_ascii_case("Right") {
                            border.right = side_color;
                        } else if prop.key.eq_ignore_ascii_case("Top") {
                            border.top = side_color;
                        } else if prop.key.eq_ignore_ascii_case("Bottom") {
                            border.bottom = side_color;
                        }
                    }
                }
                out.insert(node.key.to_ascii_lowercase(), border);
            }
        }
    }
    for (alias, target) in aliases {
        if let Some(resolved) = out.get(&target).copied() {
            out.insert(alias, resolved);
        }
    }
}

fn first_side_layer_color(
    side_node: &VdfNode,
    colors: &HashMap<String, Color>,
    base_colors: &HashMap<String, Color>,
) -> Option<Color> {
    let layers = side_node.as_block()?;
    let layer1 = layers.first()?;
    let col_str = layer1.get_str("color")?;
    base_colors
        .get(&col_str.to_ascii_lowercase())
        .copied()
        .or_else(|| resolve_color_ref(col_str, colors))
}

fn parse_font_tier(node: &VdfNode) -> Option<VguiFontTier> {
    let _ = node.as_block()?;
    let name = node.get_str("name")?.to_string();
    let tall = node
        .get_str("tall")
        .and_then(|s| s.parse::<f32>().ok())
        .unwrap_or(14.0);
    let weight = node.get_i32("weight").unwrap_or(0).max(0) as u32;
    let (yres_min, yres_max) = node
        .get_str("yres")
        .and_then(|s| {
            let mut it = s.split_whitespace().filter_map(|p| p.parse::<u32>().ok());
            Some((it.next()?, it.next()?))
        })
        .map_or((None, None), |(a, b)| (Some(a), Some(b)));
    let antialias = node.get_bool("antialias").unwrap_or(false);
    let dropshadow = node.get_bool("dropshadow").unwrap_or(false);
    Some(VguiFontTier {
        name,
        tall,
        weight,
        yres_min,
        yres_max,
        antialias,
        dropshadow,
    })
}

fn resolve_color_ref(val: &str, colors: &HashMap<String, Color>) -> Option<Color> {
    colors
        .get(&val.trim().to_ascii_lowercase())
        .copied()
        .or_else(|| parse_rgba_u8(val))
}

#[must_use]
pub fn parse_rgba_u8(raw: &str) -> Option<Color> {
    let nums: Vec<u8> = raw
        .split_whitespace()
        .filter_map(|p| p.parse::<u8>().ok())
        .collect();
    match nums.as_slice() {
        [red, green, blue] => Some(Color::srgba_u8(*red, *green, *blue, 255)),
        [red, green, blue, alpha] => Some(Color::srgba_u8(*red, *green, *blue, *alpha)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_proportional_coords_and_res_tokens() {
        assert_eq!(resolve_res_coord("116", 480.0, 960.0), 232.0);
        assert_eq!(resolve_res_coord("c-150", 640.0, 1280.0), 340.0);
        assert_eq!(resolve_res_coord("r140", 640.0, 1280.0), 1000.0);
    }

    #[test]
    fn test_scheme_parses_borders_and_yres_fonts() {
        let sample = r#"
        Scheme {
            Colors {
                BorderBright "136 145 128 255"
                BorderDark "40 46 34 255"
            }
            Borders {
                RaisedBorder {
                    inset "0 0 1 1"
                    Left { "1" { color "BorderBright" } }
                    Right { "1" { color "BorderDark" } }
                    Top { "1" { color "BorderBright" } }
                    Bottom { "1" { color "BorderDark" } }
                }
                FrameBorder "RaisedBorder"
            }
            Fonts {
                EngineFont {
                    "1" { "name" "Verdana" "tall" "12" "yres" "480 599" }
                    "3" { "name" "Verdana" "tall" "14" "yres" "768 1023" }
                }
            }
        }
        "#;
        let scheme = VguiScheme::from_vdf_str(sample);
        assert_eq!(
            scheme.border("FrameBorder").top,
            Color::srgba_u8(136, 145, 128, 255)
        );
        assert_eq!(
            scheme.border("FrameBorder").bottom,
            Color::srgba_u8(40, 46, 34, 255)
        );
        assert_eq!(scheme.font_tall("EngineFont", 768, 12.0), 14.0);
        assert_eq!(scheme.font_tall("EngineFont", 480, 14.0), 12.0);
    }
}
