//! CS 1.6 localization table and hybrid HUD font loader (`QFONT` + `Verdana`).

use std::fs;
use std::path::{Path, PathBuf};

use bevy::prelude::*;
use goldsrc_formats::codecs::AssetDecoder;
use goldsrc_formats::codecs::legacy::{QFontData, TYP_QFONT, Wad3Decoder};
use goldsrc_game_cstrike::CsLocalizationTable;

use crate::view_model::{HudSearchPaths, resolve_file_path};

/// Resource storing CS 1.6 UTF-16LE/ASCII localization (`cstrike_russian.txt` -> `cstrike_english.txt` -> `titles.txt`).
#[derive(Resource, Clone, Default)]
pub struct CsLocalizationResource {
    pub table: CsLocalizationTable,
}

impl CsLocalizationResource {
    /// Loads localization dictionaries in canonical GoldSrc priority order from `search_paths`.
    #[must_use]
    pub fn load_from_search_paths(search_paths: &HudSearchPaths) -> Self {
        let mut table = CsLocalizationTable::new();
        for (rel_path, is_titles) in [
            ("resource/cstrike_russian.txt", false),
            ("resource/cstrike_english.txt", false),
            ("titles.txt", true),
        ] {
            if let Some(path) = resolve_file_path(rel_path, search_paths)
                && let Ok(bytes) = fs::read(path)
            {
                if is_titles {
                    table.load_titles_txt_bytes(&bytes, false);
                } else {
                    table.load_vdf_bytes(&bytes, false);
                }
            }
        }
        Self { table }
    }

    /// Resolves a localization token (`#Bomb_Planted`, `Weapon_Cannot_Be_Dropped`) or returns plain text.
    #[must_use]
    pub fn tr<'a>(&'a self, key_or_text: &'a str) -> &'a str {
        let first = self.table.resolve(key_or_text);
        if first.starts_with('#') && first != key_or_text {
            self.table.resolve(first)
        } else {
            first
        }
    }
}

/// Loaded GoldSrc `fonts.wad` `QFONT` bitmap fonts (`FONT0..2`) and scheme TrueType fonts (`EngineFont`, UI, Console, `CreditsFont` DHUD).
#[derive(Resource, Clone, Default)]
pub struct HudFontResources {
    pub ui_font: Handle<Font>,
    /// Native CS 1.6 `EngineFont` (Verdana w600 -> GDI Bold) for `CenterPrint`, `SayText`, `StatusText`, `BuyMenu`, and `DeathNotice`.
    pub engine_font: Handle<Font>,
    /// CS 1.6 `CreditsFont` (Trebuchet MS Bold) for large `DHUD` messages.
    pub dhud_font: Handle<Font>,
    /// CS 1.6 `ConsoleText` monospace font (`Lucida Console`).
    pub console_font: Handle<Font>,
    pub qfont0: Option<QFontData>,
    pub qfont1: Option<QFontData>,
    pub qfont2: Option<QFontData>,
}

impl HudFontResources {
    /// Returns the authentic CS 1.6 `TrackerScheme.res` `EngineFont` GDI `tall` value for window height `win_h`.
    #[must_use]
    pub const fn engine_font_size_for_height(win_h: f32) -> f32 {
        if win_h < 600.0 {
            12.0
        } else if win_h < 768.0 {
            13.0
        } else if win_h < 1024.0 {
            14.0
        } else if win_h < 1200.0 {
            20.0
        } else {
            24.0
        }
    }

    /// Converts VGUI2 positive GDI `lfHeight` (`tall`) to equivalent Bevy `em` size (`~0.82 * tall`)
    /// so rendered cap/cell height matches CS 1.6 pixel-for-pixel instead of inflating by internal leading (+21%).
    #[must_use]
    pub fn engine_em_size_for_height(win_h: f32) -> f32 {
        (Self::engine_font_size_for_height(win_h) * 0.82 * 2.0).round() * 0.5
    }

    /// Blits an ASCII string into an RGBA bitmap using GoldSrc `FONT0..2` (`fonts.wad`) selected by screen width.
    #[must_use]
    pub fn render_qfont_ascii_rgba_for_width(
        &self,
        text: &str,
        rgb: [u8; 3],
        screen_width: f32,
    ) -> Option<(Vec<u8>, u32, u32)> {
        if !text.is_ascii() || text.is_empty() {
            return None;
        }
        let qf = if screen_width >= 1280.0 {
            self.qfont2
                .as_ref()
                .or(self.qfont1.as_ref())
                .or(self.qfont0.as_ref())
        } else if screen_width > 640.0 {
            self.qfont1.as_ref().or(self.qfont0.as_ref())
        } else {
            self.qfont0.as_ref()
        }?;
        let h = qf.row_height.max(1);
        let sw = qf.sheet_width;
        let glyph_advance = |cw: u16| -> u32 { if cw > 0 { u32::from(cw) } else { 4 } };
        let total_w: u32 = text
            .bytes()
            .map(|b| glyph_advance(qf.glyphs[usize::from(b)].char_width))
            .sum::<u32>()
            .max(1);
        let mut out = vec![0u8; (total_w * h * 4) as usize];
        let mut cursor_x = 0u32;

        for b in text.bytes() {
            let info = qf.glyphs[usize::from(b)];
            let cw = u32::from(info.char_width);
            if cw > 0 && cw <= sw {
                let src_x = u32::from(info.start_offset) % sw;
                let src_y = u32::from(info.start_offset) / sw;
                for row in 0..h {
                    let sy = src_y + row;
                    if sy >= qf.sheet_height {
                        break;
                    }
                    for col in 0..cw {
                        let sx = src_x + col;
                        if sx >= sw || cursor_x + col >= total_w {
                            break;
                        }
                        let src_idx = ((sy * sw + sx) * 4) as usize;
                        let a = qf.rgba_pixels.get(src_idx + 3).copied().unwrap_or(0);
                        if a > 0 {
                            let lum = u16::from(qf.rgba_pixels[src_idx])
                                .max(u16::from(qf.rgba_pixels[src_idx + 1]))
                                .max(u16::from(qf.rgba_pixels[src_idx + 2]));
                            let dst_idx = ((row * total_w + cursor_x + col) * 4) as usize;
                            // Use glyph luminance as true alpha coverage instead of opaque a=255 black blobs
                            out[dst_idx] = rgb[0];
                            out[dst_idx + 1] = rgb[1];
                            out[dst_idx + 2] = rgb[2];
                            out[dst_idx + 3] = ((lum * u16::from(a)) / 255) as u8;
                        }
                    }
                }
            }
            cursor_x += glyph_advance(info.char_width);
        }
        Some((out, total_w, h))
    }

    /// Blits an ASCII string into an RGBA bitmap using GoldSrc `FONT0` (`fonts.wad`).
    #[must_use]
    pub fn render_qfont_ascii_rgba(&self, text: &str, rgb: [u8; 3]) -> Option<(Vec<u8>, u32, u32)> {
        self.render_qfont_ascii_rgba_for_width(text, rgb, 640.0)
    }
}

fn load_font_bytes(
    search_paths: &HudSearchPaths,
    game_rel_paths: &[&str],
    win_files: &[&str],
    unix_paths: &[&str],
) -> Option<Vec<u8>> {
    for rel in game_rel_paths {
        if let Some(p) = resolve_file_path(rel, search_paths)
            && let Ok(bytes) = fs::read(p)
        {
            return Some(bytes);
        }
    }
    if let Some(windir) = std::env::var_os("WINDIR") {
        for font_file in win_files {
            let p = PathBuf::from(&windir).join("Fonts").join(font_file);
            if p.exists()
                && let Ok(bytes) = fs::read(p)
            {
                return Some(bytes);
            }
        }
    }
    for unix_path in unix_paths {
        let p = Path::new(unix_path);
        if p.exists()
            && let Ok(bytes) = fs::read(p)
        {
            return Some(bytes);
        }
    }
    None
}

/// Unpacks `fonts.wad` (`QFONT`) plus `Tahoma` (UI), `Verdana Bold` (`EngineFont`), and `Trebuchet MS Bold` (`CreditsFont`/DHUD).
#[must_use]
pub fn load_hud_fonts(search_paths: &HudSearchPaths, fonts: &mut Assets<Font>) -> HudFontResources {
    let ui_font = load_font_bytes(
        search_paths,
        &[
            "resource/fonts/tahoma.ttf",
            "fonts/tahoma.ttf",
            "resource/fonts/verdana.ttf",
            "fonts/verdana.ttf",
        ],
        &["tahoma.ttf", "verdana.ttf"],
        &[
            "/usr/share/fonts/truetype/msttcorefonts/Tahoma.ttf",
            "/usr/share/fonts/truetype/msttcorefonts/Verdana.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        ],
    )
    .and_then(|bytes| Font::try_from_bytes(bytes).ok())
    .map_or_else(Handle::default, |f| fonts.add(f));

    let engine_font = load_font_bytes(
        search_paths,
        &[
            "resource/fonts/verdanab.ttf",
            "fonts/verdanab.ttf",
            "resource/fonts/verdana.ttf",
            "fonts/verdana.ttf",
        ],
        &["verdanab.ttf", "tahomabd.ttf", "verdana.ttf"],
        &[
            "/usr/share/fonts/truetype/msttcorefonts/Verdana_Bold.ttf",
            "/usr/share/fonts/truetype/msttcorefonts/Verdana.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        ],
    )
    .and_then(|bytes| Font::try_from_bytes(bytes).ok())
    .map_or_else(|| ui_font.clone(), |f| fonts.add(f));

    let dhud_font = load_font_bytes(
        search_paths,
        &[
            "resource/fonts/trebucbd.ttf",
            "fonts/trebucbd.ttf",
            "resource/fonts/trebuc.ttf",
            "fonts/trebuc.ttf",
        ],
        &["trebucbd.ttf", "trebuc.ttf", "verdanab.ttf"],
        &[
            "/usr/share/fonts/truetype/msttcorefonts/Trebuchet_MS_Bold.ttf",
            "/usr/share/fonts/truetype/msttcorefonts/Trebuchet_MS.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        ],
    )
    .and_then(|bytes| Font::try_from_bytes(bytes).ok())
    .map_or_else(|| engine_font.clone(), |f| fonts.add(f));

    let console_font = load_font_bytes(
        search_paths,
        &["resource/fonts/lucon.ttf", "fonts/lucon.ttf"],
        &["lucon.ttf", "consola.ttf", "cour.ttf"],
        &[
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
            "/usr/share/fonts/truetype/liberation/LiberationMono-Regular.ttf",
        ],
    )
    .and_then(|bytes| Font::try_from_bytes(bytes).ok())
    .map_or_else(|| ui_font.clone(), |f| fonts.add(f));

    let mut qfont0 = None;
    let mut qfont1 = None;
    let mut qfont2 = None;
    if let Some(wad_path) = resolve_file_path("fonts.wad", search_paths)
        && let Ok(raw) = fs::read(wad_path)
        && let Ok(wad) = Wad3Decoder.decode(&raw)
    {
        for (name, dst) in [
            ("FONT0", &mut qfont0),
            ("FONT1", &mut qfont1),
            ("FONT2", &mut qfont2),
        ] {
            if let Some(entry) = wad.find_entry(name)
                && entry.entry_type == TYP_QFONT
            {
                *dst = wad.unpack_qfont(entry).ok();
            }
        }
    }

    HudFontResources {
        ui_font,
        engine_font,
        dhud_font,
        console_font,
        qfont0,
        qfont1,
        qfont2,
    }
}
