//! GoldSrc 4-channel HUD text runtime, localization, hybrid fonts (`QFONT` + `Verdana`), and CS 1.6 scenario rules.

use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};

use bevy::prelude::*;
use goldhub_formats::codecs::AssetDecoder;
use goldhub_formats::codecs::legacy::{QFontData, TYP_QFONT, Wad3Decoder};
use goldhub_game_cstrike::{
    CsGameRules, CsLocalizationTable, CsTeam, RoundEndReason, RoundState, ScenarioTickCounts,
};

use crate::audio::{GameSearchPaths, GoldSrcAudioBank};
use crate::combat::weapon::{ActiveWeaponState, PlantedC4, PlayerWeaponInventory};
use crate::entity::{BombMapParams, RoundResetEvent, ScenarioMapData};
use crate::player::PlayerController;
use crate::sprite::resolve_file_path;
use crate::studio::world_entity::{HostageEntity, HostageState};

const MAX_CONSOLE_LINES: usize = 64;
const MAX_CHAT_LINES: usize = 5;
const MAX_NOTIFY_LINES: usize = 1;

/// GoldSrc engine text channels matching `HUD_PRINT*` (`const.h` / `CHudTextMessage`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HudPrintChannel {
    Center,
    Talk,
    Notify,
    Console,
}

/// Event requesting localized output onto one of the 4 GoldSrc HUD/console text channels.
#[derive(Event, Debug, Clone)]
pub struct HudPrintEvent {
    pub channel: HudPrintChannel,
    pub text: String,
    pub duration: f32,
}

/// Resource storing CS 1.6 UTF-16LE/ASCII localization (`cstrike_russian.txt` -> `cstrike_english.txt` -> `titles.txt`).
#[derive(Resource, Clone, Default)]
pub struct CsLocalizationResource {
    pub table: CsLocalizationTable,
}

impl CsLocalizationResource {
    /// Loads localization dictionaries in canonical GoldSrc priority order from `search_paths`.
    #[must_use]
    pub fn load_from_search_paths(search_paths: &GameSearchPaths) -> Self {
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
    search_paths: &GameSearchPaths,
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
pub fn load_hud_fonts(
    search_paths: &GameSearchPaths,
    fonts: &mut Assets<Font>,
) -> HudFontResources {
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

/// Toggleable `developer 1` top-right telemetry overlay (`F8` key or console `developer 1`).
#[derive(Resource, Debug, Clone, Copy, Default)]
pub struct DeveloperMode(pub bool);

/// State of the interactive CS 1.6 `~` console dialog (`CGameConsoleDialog` parity).
#[derive(Resource, Debug, Clone)]
pub struct ConsoleOverlayState {
    pub open: bool,
    pub input: String,
    pub lines: VecDeque<String>,
    pub history: Vec<String>,
    pub history_cursor: Option<usize>,
    pub submit_requested: bool,
    pub scroll_offset: usize,
    pub visible_lines: usize,
}

impl Default for ConsoleOverlayState {
    fn default() -> Self {
        let mut lines = VecDeque::with_capacity(MAX_CONSOLE_LINES);
        lines
            .push_back("GoldHub CS 1.6 Engine initialized (~ toggle console, F8 developer)".into());
        Self {
            open: false,
            input: String::new(),
            lines,
            history: Vec::new(),
            history_cursor: None,
            submit_requested: false,
            scroll_offset: 0,
            visible_lines: 18,
        }
    }
}

/// Transient feed lines for `HUD_PRINTTALK` (bottom-left) and `HUD_PRINTNOTIFY` (top-left).
#[derive(Resource, Debug, Clone, Default)]
pub struct HudFeedState {
    pub talk: VecDeque<(String, f32)>,
    pub notify: VecDeque<(String, f32)>,
}

/// Authoritative CS 1.6 round FSM wrapping [`goldhub_game_cstrike::CsGameRules`].
#[derive(Resource, Debug, Clone)]
pub struct CsGameRulesState {
    pub rules: CsGameRules,
    pub synced_map: bool,
}

impl Default for CsGameRulesState {
    fn default() -> Self {
        let mut rules = CsGameRules::new(0.0, 105.0, false);
        rules.state = RoundState::RoundLive;
        rules.round_timer = rules.round_time_limit;
        Self {
            rules,
            synced_map: false,
        }
    }
}

/// `tutor_enable` cvar & active CS 1.6 `CHudTutor` green hint popup state.
#[derive(Resource, Debug)]
pub struct TutorState {
    pub enabled: bool,
    pub timer: f32,
    pub message: String,
    pub seen_bomb_hint: bool,
    pub spot_cooldown: f32,
}

impl Default for TutorState {
    fn default() -> Self {
        Self {
            enabled: true,
            timer: 0.0,
            message: String::new(),
            seen_bomb_hint: false,
            spot_cooldown: 0.0,
        }
    }
}

#[derive(Component)]
pub struct HudTutorRoot;

#[derive(Component)]
pub struct HudTutorText;

/// CS 1.6 `hud_centerid` cvar controlling target StatusText placement (bottom-left vs below crosshair).
#[derive(Resource, Debug, Clone, Copy, Default)]
pub struct HudCenterId(pub bool);

#[derive(Component)]
pub struct HudStatusText;

#[derive(Component)]
pub struct HudStatusShadowText;

#[derive(Component)]
pub struct HudStatusContainer;

#[derive(Component)]
pub struct HudTalkLine(pub usize);

#[derive(Component)]
pub struct HudTalkShadowLine(pub usize);

#[derive(Component)]
pub struct HudTalkSpan(pub usize, pub usize);

const MAX_TALK_SPANS: usize = 4;

fn parse_saytext_segments(raw: &str, team: goldhub_game_cstrike::CsTeam) -> Vec<(Color, String)> {
    let gold = Color::srgba(1.0, 0.70, 0.0, 1.0);
    let team_col = match team {
        goldhub_game_cstrike::CsTeam::CounterTerrorist => Color::srgba(0.60, 0.80, 1.0, 1.0),
        goldhub_game_cstrike::CsTeam::Terrorist => Color::srgba(1.0, 0.25, 0.25, 1.0),
        _ => Color::srgba(0.80, 0.80, 0.80, 1.0),
    };
    let green = Color::srgba(0.0, 1.0, 0.0, 1.0);

    let mut out = Vec::new();
    let mut cur_color = gold;
    let mut cur_text = String::new();
    for ch in raw.chars() {
        match ch {
            '\x01' => {
                if !cur_text.is_empty() {
                    out.push((cur_color, std::mem::take(&mut cur_text)));
                }
                cur_color = gold;
            }
            '\x03' => {
                if !cur_text.is_empty() {
                    out.push((cur_color, std::mem::take(&mut cur_text)));
                }
                cur_color = team_col;
            }
            '\x04' => {
                if !cur_text.is_empty() {
                    out.push((cur_color, std::mem::take(&mut cur_text)));
                }
                cur_color = green;
            }
            _ => cur_text.push(ch),
        }
    }
    if !cur_text.is_empty() || out.is_empty() {
        out.push((cur_color, cur_text));
    }
    out
}

#[derive(Component)]
pub struct HudNotifySlotText(pub usize);

#[derive(Component)]
pub struct HudNotifySlotBitmap {
    pub slot: usize,
    pub last_text: Option<String>,
}

#[derive(Component)]
pub struct HudDeveloperText;

#[derive(Component)]
pub struct HudConsoleRoot;

#[derive(Component)]
pub struct HudConsoleBodyText;

#[derive(Component)]
pub struct HudConsoleInputText;

#[derive(Component)]
pub struct HudConsoleCompletionText;

#[derive(Component)]
pub struct HudConsoleTitleText;

#[derive(Component)]
pub struct HudConsoleScrollTrack;

#[derive(Component, Default)]
pub struct HudConsoleScrollThumb {
    pub dragging: bool,
    pub drag_start_y: f32,
    pub drag_start_offset: usize,
}

#[derive(Component, Default)]
pub struct HudConsoleScrollUpBtn {
    pub was_pressed: bool,
}

#[derive(Component, Default)]
pub struct HudConsoleScrollDownBtn {
    pub was_pressed: bool,
}

#[derive(Component)]
pub struct HudBuyMenuRoot;

#[derive(Component)]
pub struct HudBuyMenuText;

/// Maximum classic HL1/CS 1.6 `HUD` message channels (`1..=4`).
pub const MAX_HUD_CHANNELS: usize = 4;
/// Maximum simultaneous AMXX-style `DHUD` message slots.
pub const MAX_DHUD_SLOTS: usize = 8;

/// GoldSrc `TE_TEXTMESSAGE` / `CHudMessage` display animation modes (`cl_dll/message.cpp`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextMessageEffect {
    /// Classic fade-in -> hold -> fade-out (`effect = 0`).
    #[default]
    FadeInOut = 0,
    /// Periodic `color2` highlight flicker (`effect = 1`).
    Flicker = 1,
    /// Per-character typewriter reveal with `fxtime` `color2 -> color1` scan tail (`effect = 2`).
    Typewriter = 2,
}

/// Plugin / map `HUD` (`channels 1..=4`) or `DHUD` (`CreditsFont`) text event (`TE_TEXTMESSAGE` parity).
#[derive(Event, Debug, Clone)]
pub struct ClientHudMessageEvent {
    /// Explicit channel `1..=4` for HUD messages; `None` selects an auto-slot or DHUD FIFO slot.
    pub channel: Option<u8>,
    /// `true` selects large bold `CreditsFont` (`DHUD`) and the 8-slot pool; `false` selects standard UI font.
    pub is_dhud: bool,
    pub text: String,
    /// Normalized horizontal screen coordinate (`0.0..=1.0`, negative = centered).
    pub x: f32,
    /// Normalized vertical screen coordinate (`0.0..=1.0`, negative = centered).
    pub y: f32,
    pub effect: TextMessageEffect,
    pub color1: Color,
    pub color2: Color,
    /// Seconds to fade in (`FadeInOut`/`Flicker`) or seconds per character (`Typewriter`).
    pub fadein: f32,
    pub fadeout: f32,
    pub holdtime: f32,
    /// Seconds for newly typed characters to transition from `color2` to `color1`.
    pub fxtime: f32,
}

impl Default for ClientHudMessageEvent {
    fn default() -> Self {
        Self {
            channel: Some(1),
            is_dhud: false,
            text: String::new(),
            x: -1.0,
            y: 0.65,
            effect: TextMessageEffect::FadeInOut,
            color1: Color::srgba(1.0, 1.0, 1.0, 1.0),
            color2: Color::srgba(1.0, 1.0, 1.0, 1.0),
            fadein: 0.25,
            fadeout: 0.5,
            holdtime: 3.0,
            fxtime: 0.25,
        }
    }
}

/// Active timer state for a scheduled HUD or DHUD message.
#[derive(Debug, Clone)]
pub struct ActiveClientTextMessage {
    pub msg: ClientHudMessageEvent,
    pub elapsed: f32,
    pub seed: u32,
}

/// Frame-evaluated split text for a HUD/DHUD channel slot.
#[derive(Debug, Clone, PartialEq)]
pub struct EvaluatedClientText {
    pub prefix: String,
    pub prefix_color: Color,
    pub tail: String,
    pub tail_color: Color,
}

impl ActiveClientTextMessage {
    /// Evaluates visibility, revealed prefix/tail substrings, and alpha at `self.elapsed`.
    #[must_use]
    pub fn evaluate(&self) -> Option<EvaluatedClientText> {
        match self.msg.effect {
            TextMessageEffect::FadeInOut | TextMessageEffect::Flicker => {
                self.evaluate_fade_or_flicker()
            }
            TextMessageEffect::Typewriter => self.evaluate_typewriter(),
        }
    }

    fn evaluate_fade_or_flicker(&self) -> Option<EvaluatedClientText> {
        let c1 = self.msg.color1.to_srgba();
        let c2 = self.msg.color2.to_srgba();
        let fadein = self.msg.fadein.max(0.0);
        let hold = self.msg.holdtime.max(0.0);
        let fadeout = self.msg.fadeout.max(0.0);
        let total = fadein + hold + fadeout;
        if self.msg.text.is_empty() || self.elapsed >= total || total <= 0.0 {
            return None;
        }
        let blend = if self.elapsed < fadein && fadein > 0.0 {
            (self.elapsed / fadein).clamp(0.0, 1.0)
        } else if self.elapsed < fadein + hold {
            1.0
        } else if fadeout > 0.0 {
            ((total - self.elapsed) / fadeout).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let use_c2 = if self.msg.effect == TextMessageEffect::Flicker {
            let tick = (self.elapsed * 30.0) as u32;
            let hash = self
                .seed
                .wrapping_mul(747_796_405)
                .wrapping_add(tick.wrapping_mul(2_891_336_453));
            ((hash >> 16) % 100) < 12
        } else {
            false
        };
        let base = if use_c2 { c2 } else { c1 };
        let color = Color::srgba(base.red, base.green, base.blue, base.alpha * blend);
        Some(EvaluatedClientText {
            prefix: self.msg.text.clone(),
            prefix_color: color,
            tail: String::new(),
            tail_color: color,
        })
    }

    fn evaluate_typewriter(&self) -> Option<EvaluatedClientText> {
        let total_chars = self.msg.text.chars().count();
        if total_chars == 0 {
            return None;
        }
        let c1 = self.msg.color1.to_srgba();
        let c2 = self.msg.color2.to_srgba();
        let char_time = self.msg.fadein.max(0.0);
        let scan_duration = char_time * total_chars as f32;
        let hold = self.msg.holdtime.max(0.0);
        let fadeout = self.msg.fadeout.max(0.0);
        let total = scan_duration + hold + fadeout;
        if self.elapsed >= total || total <= 0.0 {
            return None;
        }
        let fade_alpha = if self.elapsed <= scan_duration + hold {
            1.0
        } else if fadeout > 0.0 {
            ((total - self.elapsed) / fadeout).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let visible_chars = if char_time <= 0.0 {
            total_chars
        } else {
            (((self.elapsed / char_time).floor() as usize) + 1).min(total_chars)
        };
        let tail_idx = visible_chars.saturating_sub(1);
        let byte_before_tail = self
            .msg
            .text
            .char_indices()
            .nth(tail_idx)
            .map_or(self.msg.text.len(), |(idx, _)| idx);
        let byte_after_tail = self
            .msg
            .text
            .char_indices()
            .nth(visible_chars)
            .map_or(self.msg.text.len(), |(idx, _)| idx);
        let prefix = self.msg.text[..byte_before_tail].to_string();
        let tail = self.msg.text[byte_before_tail..byte_after_tail].to_string();
        let tail_age = if char_time > 0.0 {
            (self.elapsed - (tail_idx as f32) * char_time).max(0.0)
        } else {
            self.elapsed
        };
        let fx = self.msg.fxtime.max(0.0);
        let tail_blend = if fx > 0.0 && tail_age < fx {
            (1.0 - (tail_age / fx)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let prefix_color = Color::srgba(c1.red, c1.green, c1.blue, c1.alpha * fade_alpha);
        let tail_color = Color::srgba(
            c1.red + (c2.red - c1.red) * tail_blend,
            c1.green + (c2.green - c1.green) * tail_blend,
            c1.blue + (c2.blue - c1.blue) * tail_blend,
            (c1.alpha + (c2.alpha - c1.alpha) * tail_blend) * fade_alpha,
        );
        Some(EvaluatedClientText {
            prefix,
            prefix_color,
            tail,
            tail_color,
        })
    }
}

/// Manages 4 persistent `HUD` channel slots and up to 8 `DHUD` slots without per-frame allocations.
#[derive(Resource, Debug, Default)]
pub struct ClientHudMessagePool {
    pub hud_channels: [Option<ActiveClientTextMessage>; MAX_HUD_CHANNELS],
    pub dhud_slots: VecDeque<ActiveClientTextMessage>,
    next_seed: u32,
}

impl ClientHudMessagePool {
    /// Queues a `ClientHudMessageEvent` into its target HUD channel or DHUD slot.
    pub fn push(&mut self, msg: ClientHudMessageEvent) {
        self.next_seed = self.next_seed.wrapping_add(1);
        let active = ActiveClientTextMessage {
            msg,
            elapsed: 0.0,
            seed: self.next_seed,
        };
        if active.msg.is_dhud {
            while self.dhud_slots.len() >= MAX_DHUD_SLOTS {
                self.dhud_slots.pop_front();
            }
            self.dhud_slots.push_back(active);
            return;
        }
        if let Some(ch) = active.msg.channel {
            let idx = (ch.clamp(1, MAX_HUD_CHANNELS as u8) - 1) as usize;
            self.hud_channels[idx] = Some(active);
            return;
        }
        if let Some(slot) = self.hud_channels.iter_mut().find(|slot| {
            slot.as_ref().is_some_and(|existing| {
                (existing.msg.x - active.msg.x).abs() < 0.0001
                    && (existing.msg.y - active.msg.y).abs() < 0.0001
            })
        }) {
            *slot = Some(active);
            return;
        }
        if let Some(empty) = self.hud_channels.iter_mut().find(|s| s.is_none()) {
            *empty = Some(active);
            return;
        }
        if let Some(oldest) = self.hud_channels.iter_mut().max_by(|a, b| {
            let ea = a.as_ref().map_or(0.0, |m| m.elapsed);
            let eb = b.as_ref().map_or(0.0, |m| m.elapsed);
            ea.total_cmp(&eb)
        }) {
            *oldest = Some(active);
        }
    }

    /// Advances active HUD and DHUD timers by `dt` seconds and expires completed entries.
    pub fn tick(&mut self, dt: f32) {
        for slot in &mut self.hud_channels {
            if let Some(msg) = slot {
                msg.elapsed += dt;
                if msg.evaluate().is_none() {
                    *slot = None;
                }
            }
        }
        self.dhud_slots.retain_mut(|msg| {
            msg.elapsed += dt;
            msg.evaluate().is_some()
        });
    }
}

#[derive(Component)]
pub struct ClientTextContainerNode {
    pub is_dhud: bool,
    pub slot: usize,
}

#[derive(Component)]
pub struct ClientTextPrefixSpan {
    pub is_dhud: bool,
    pub slot: usize,
}

#[derive(Component)]
pub struct ClientTextTailSpan {
    pub is_dhud: bool,
    pub slot: usize,
}

fn spawn_client_text_slot(
    commands: &mut Commands,
    is_dhud: bool,
    slot: usize,
    font: Handle<Font>,
    font_size: f32,
) {
    let smoothing = if is_dhud {
        bevy::text::FontSmoothing::AntiAliased
    } else {
        bevy::text::FontSmoothing::None
    };
    commands
        .spawn((
            ClientTextContainerNode { is_dhud, slot },
            Text::new(""),
            TextFont {
                font: font.clone(),
                font_size,
                font_smoothing: smoothing,
            },
            TextLayout::new_with_justify(JustifyText::Center),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                top: Val::Px(0.0),
                width: Val::Percent(100.0),
                ..default()
            },
            GlobalZIndex(if is_dhud { 73 } else { 72 }),
            Visibility::Hidden,
        ))
        .with_children(|parent| {
            parent.spawn((
                ClientTextPrefixSpan { is_dhud, slot },
                TextSpan::new(""),
                TextFont {
                    font: font.clone(),
                    font_size,
                    font_smoothing: smoothing,
                },
                TextColor::WHITE,
            ));
            parent.spawn((
                ClientTextTailSpan { is_dhud, slot },
                TextSpan::new(""),
                TextFont {
                    font,
                    font_size,
                    font_smoothing: smoothing,
                },
                TextColor::WHITE,
            ));
        });
}

/// Spawns `HUD_PRINTTALK`, `HUD_PRINTNOTIFY`, `developer 1`, `~` `HUD_PRINTCONSOLE`, and `HUD`/`DHUD` overlay nodes.
#[allow(clippy::too_many_lines)]
pub fn spawn_text_channel_nodes(commands: &mut Commands, font_res: &HudFontResources) {
    let ui_font = font_res.ui_font.clone();
    let engine_font = font_res.engine_font.clone();
    let dhud_font = font_res.dhud_font.clone();
    let console_font = font_res.console_font.clone();

    for slot in 0..MAX_HUD_CHANNELS {
        spawn_client_text_slot(commands, false, slot, ui_font.clone(), 11.5);
    }
    for slot in 0..MAX_DHUD_SLOTS {
        spawn_client_text_slot(commands, true, slot, dhud_font.clone(), 19.5);
    }
    // 1. `HUD_PRINTTALK` bottom-left chat feed above Health bar (`EngineFont` Verdana, crisp, 1px dropshadow)
    commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            bottom: Val::Px(68.0),
            left: Val::Px(10.0),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(2.0),
            ..default()
        })
        .with_children(|chat| {
            for idx in 0..MAX_CHAT_LINES {
                chat.spawn(Node {
                    position_type: PositionType::Relative,
                    ..default()
                })
                .with_children(|row| {
                    row.spawn(Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(1.0),
                        top: Val::Px(1.0),
                        ..default()
                    })
                    .with_children(|sh| {
                        sh.spawn((
                            HudTalkShadowLine(idx),
                            Text::new(""),
                            TextFont {
                                font: engine_font.clone(),
                                font_size: 11.5,
                                font_smoothing: bevy::text::FontSmoothing::None,
                            },
                            TextColor(Color::BLACK),
                            Visibility::Hidden,
                        ));
                    });
                    row.spawn((
                        HudTalkLine(idx),
                        Text::new(""),
                        TextFont {
                            font: engine_font.clone(),
                            font_size: 11.5,
                            font_smoothing: bevy::text::FontSmoothing::None,
                        },
                        Visibility::Hidden,
                    ))
                    .with_children(|line_node| {
                        for span_idx in 0..MAX_TALK_SPANS {
                            line_node.spawn((
                                HudTalkSpan(idx, span_idx),
                                TextSpan::new(""),
                                TextFont {
                                    font: engine_font.clone(),
                                    font_size: 11.5,
                                    font_smoothing: bevy::text::FontSmoothing::None,
                                },
                                TextColor(Color::srgba(1.0, 0.70, 0.0, 1.0)),
                            ));
                        }
                    });
                });
            }
        });

    // 2. `HUD_PRINTNOTIFY` top-left right of the radar (`EngineFont` regular text, `Con_DrawNotify`)
    commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            top: Val::Px(8.0),
            left: Val::Px(144.0),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(2.0),
            ..default()
        })
        .with_children(|notify| {
            for idx in 0..MAX_NOTIFY_LINES {
                notify.spawn((
                    HudNotifySlotText(idx),
                    Text::new(""),
                    TextFont {
                        font: engine_font.clone(),
                        font_size: 11.0,
                        font_smoothing: bevy::text::FontSmoothing::None,
                    },
                    TextColor(Color::srgba(0.94, 0.71, 0.09, 0.96)),
                    Visibility::Hidden,
                ));
                notify.spawn((
                    HudNotifySlotBitmap {
                        slot: idx,
                        last_text: None,
                    },
                    ImageNode::default(),
                    Node {
                        height: Val::Px(16.0),
                        width: Val::Auto,
                        display: Display::None,
                        ..default()
                    },
                    Visibility::Hidden,
                ));
            }
        });

    // 2b. `StatusText` target identification (`CHudStatusBar` / `hud_centerid` parity, EngineFont + 1px dropshadow)
    commands
        .spawn((
            HudStatusContainer,
            Node {
                position_type: PositionType::Absolute,
                bottom: Val::Px(132.0),
                left: Val::Px(16.0),
                width: Val::Auto,
                ..default()
            },
        ))
        .with_children(|status_wrap| {
            status_wrap
                .spawn(Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(1.0),
                    top: Val::Px(1.0),
                    width: Val::Percent(100.0),
                    ..default()
                })
                .with_children(|sh| {
                    sh.spawn((
                        HudStatusShadowText,
                        Text::new(""),
                        TextFont {
                            font: engine_font.clone(),
                            font_size: 11.5,
                            font_smoothing: bevy::text::FontSmoothing::None,
                        },
                        TextLayout::new_with_justify(JustifyText::Left),
                        TextColor(Color::BLACK),
                        Visibility::Hidden,
                    ));
                });
            status_wrap.spawn((
                HudStatusText,
                Text::new(""),
                TextFont {
                    font: engine_font.clone(),
                    font_size: 11.5,
                    font_smoothing: bevy::text::FontSmoothing::None,
                },
                TextLayout::new_with_justify(JustifyText::Left),
                TextColor(Color::srgba(1.0, 0.72, 0.0, 0.95)),
                Visibility::Hidden,
            ));
        });

    // 3. Top-right `developer 1` debug HUD (`F8`)
    commands.spawn((
        HudDeveloperText,
        Text::new(""),
        TextFont {
            font: ui_font,
            font_size: 10.5,
            font_smoothing: bevy::text::FontSmoothing::None,
        },
        TextColor(Color::srgba(0.85, 0.95, 0.70, 0.90)),
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(64.0),
            right: Val::Px(24.0),
            ..default()
        },
        Visibility::Hidden,
    ));

    // 4. `~` Half-screen `HUD_PRINTCONSOLE` drawer (`Lucida Console` monospace)
    spawn_console_drawer(commands, console_font);
    spawn_tutor_overlay(commands, engine_font.clone());

    // 5. CS 1.6 Buy Menu
    commands
        .spawn((
            HudBuyMenuRoot,
            BackgroundColor(Color::srgba(0.04, 0.05, 0.06, 0.88)),
            BorderColor(Color::srgba(1.0, 0.65, 0.15, 0.40)),
            Node {
                position_type: PositionType::Absolute,
                top: Val::Percent(20.0),
                left: Val::Px(24.0),
                min_width: Val::Px(260.0),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(Val::Px(14.0)),
                border: UiRect::all(Val::Px(1.0)),
                row_gap: Val::Px(4.0),
                ..default()
            },
            GlobalZIndex(85),
            Visibility::Hidden,
        ))
        .with_children(|menu| {
            menu.spawn((
                HudBuyMenuText,
                Text::new(""),
                TextFont {
                    font: engine_font,
                    font_size: 11.5,
                    font_smoothing: bevy::text::FontSmoothing::None,
                },
                TextColor(Color::srgba(1.0, 0.70, 0.18, 0.96)),
            ));
        });
}

fn spawn_tutor_overlay(commands: &mut Commands, engine_font: Handle<Font>) {
    commands
        .spawn((
            HudTutorRoot,
            Node {
                position_type: PositionType::Absolute,
                bottom: Val::Percent(18.0),
                left: Val::Px(0.0),
                width: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            GlobalZIndex(65),
            Visibility::Hidden,
        ))
        .with_children(|tutor| {
            tutor.spawn((
                HudTutorText,
                Text::new(""),
                TextFont {
                    font: engine_font,
                    font_size: 11.5,
                    font_smoothing: bevy::text::FontSmoothing::None,
                },
                TextLayout::new_with_justify(JustifyText::Center),
                TextColor(Color::srgba(0.35, 0.95, 0.35, 0.85)),
            ));
        });
}

#[allow(clippy::too_many_lines)]
fn spawn_console_drawer(commands: &mut Commands, font: Handle<Font>) {
    // Exact TrackerScheme.res & nextclient CGameConsoleDialog metrics:
    // Bounds: (40, 40, 560, 400), minimum 100x100, inset=8, topHeight=28, entryHeight=24, submitWide=64
    let frame_bg = Color::srgba_u8(76, 88, 68, 255); // ControlBG
    let window_bg = Color::srgba_u8(62, 70, 55, 255); // WindowBG
    let track_bg = Color::srgba_u8(54, 62, 48, 255); // Darker scrollbar track so thumb & arrows stand out
    let border_bright = Color::srgba_u8(136, 145, 128, 255); // BorderBright
    let border_dark = Color::srgba_u8(40, 46, 34, 255); // BorderDark
    let text_col = Color::srgba_u8(216, 216, 216, 255); // OffWhite / Console.TextColor
    let title_col = Color::srgba_u8(255, 255, 255, 255); // TitleText
    let gold_col = Color::srgba_u8(196, 181, 80, 255); // BrightControlText

    let root = commands
        .spawn((
            HudConsoleRoot,
            crate::vgui2::VguiWindowKind::Console,
            crate::vgui2::VguiDraggableWindow {
                min_size: Vec2::new(260.0, 180.0),
                ..default()
            },
            BackgroundColor(frame_bg),
            BorderColor(border_bright),
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(40.0),
                left: Val::Px(40.0),
                width: Val::Px(560.0),
                height: Val::Px(400.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.0),
                padding: UiRect::all(Val::Px(8.0)),
                border: UiRect::all(Val::Px(1.0)),
                overflow: Overflow::clip(),
                ..default()
            },
            GlobalZIndex(90),
            Visibility::Hidden,
        ))
        .with_children(|win| {
            crate::vgui2::spawn_vgui_bevel_borders(win, border_bright, border_dark);
        })
        .id();

    let title_bar = commands
        .spawn((
            crate::vgui2::VguiTitleBar { window: root },
            Button,
            BackgroundColor(Color::NONE),
            Node {
                width: Val::Percent(100.0),
                height: Val::Px(22.0),
                flex_shrink: 0.0,
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                padding: UiRect::left(Val::Px(4.0)),
                ..default()
            },
        ))
        .with_children(|bar| {
            bar.spawn(Node {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: Val::Px(6.0),
                ..default()
            })
            .with_children(|left| {
                left.spawn((
                    crate::vgui2::VguiSteamIconSlot,
                    ImageNode::default(),
                    Node {
                        width: Val::Px(16.0),
                        height: Val::Px(16.0),
                        ..default()
                    },
                    Visibility::Hidden,
                ));
                left.spawn((
                    HudConsoleTitleText,
                    Text::new("Консоль"),
                    TextFont {
                        font: font.clone(),
                        font_size: 13.0,
                        font_smoothing: bevy::text::FontSmoothing::None,
                    },
                    TextColor(title_col),
                ));
            });
            bar.spawn((
                crate::vgui2::VguiCloseButton {
                    window: root,
                    kind: crate::vgui2::VguiWindowKind::Console,
                },
                Button,
                BackgroundColor(frame_bg),
                Node {
                    width: Val::Px(18.0),
                    height: Val::Px(18.0),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..default()
                },
            ))
            .with_children(|btn| {
                crate::vgui2::spawn_vgui_bevel_borders(btn, border_bright, border_dark);
                btn.spawn((
                    crate::vgui2::VguiCloseIconSlot,
                    ImageNode::default(),
                    Node {
                        width: Val::Px(14.0),
                        height: Val::Px(14.0),
                        ..default()
                    },
                    Visibility::Hidden,
                ));
            });
        })
        .id();

    // ConsoleHistory (`RichText`) + 17px right ScrollBar (`TrackerScheme`: ScrollBar.Wide = 17)
    let history_row = commands
        .spawn((
            BackgroundColor(window_bg),
            BorderColor(border_dark),
            Node {
                width: Val::Percent(100.0),
                flex_grow: 1.0,
                flex_shrink: 1.0,
                min_height: Val::Px(0.0),
                flex_direction: FlexDirection::Row,
                border: UiRect::all(Val::Px(1.0)),
                overflow: Overflow::clip(),
                ..default()
            },
        ))
        .with_children(|row| {
            crate::vgui2::spawn_vgui_bevel_borders(row, border_dark, border_bright);
            row.spawn(Node {
                flex_grow: 1.0,
                flex_shrink: 1.0,
                min_width: Val::Px(0.0),
                min_height: Val::Px(0.0),
                height: Val::Percent(100.0),
                padding: UiRect::all(Val::Px(6.0)),
                overflow: Overflow::clip(),
                ..default()
            })
            .with_children(|body| {
                body.spawn((
                    HudConsoleBodyText,
                    Text::new(""),
                    TextFont {
                        font: font.clone(),
                        font_size: 12.0,
                        font_smoothing: bevy::text::FontSmoothing::None,
                    },
                    TextColor(text_col),
                ));
            });

            // Scrollbar track (`wide = 17px`)
            row.spawn((
                BackgroundColor(track_bg),
                BorderColor(border_dark),
                Node {
                    width: Val::Px(17.0),
                    flex_shrink: 0.0,
                    height: Val::Percent(100.0),
                    flex_direction: FlexDirection::Column,
                    justify_content: JustifyContent::SpaceBetween,
                    border: UiRect::left(Val::Px(1.0)),
                    ..default()
                },
            ))
            .with_children(|sb| {
                sb.spawn((
                    HudConsoleScrollUpBtn::default(),
                    Button,
                    BackgroundColor(frame_bg),
                    Node {
                        width: Val::Percent(100.0),
                        height: Val::Px(16.0),
                        flex_shrink: 0.0,
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        ..default()
                    },
                ))
                .with_children(|btn| {
                    crate::vgui2::spawn_vgui_bevel_borders(btn, border_bright, border_dark);
                    btn.spawn((
                        crate::vgui2::VguiUpIconSlot,
                        ImageNode::default(),
                        Node {
                            width: Val::Px(9.0),
                            height: Val::Px(6.0),
                            ..default()
                        },
                        Visibility::Hidden,
                    ));
                });
                sb.spawn((
                    HudConsoleScrollTrack,
                    Node {
                        width: Val::Percent(100.0),
                        flex_grow: 1.0,
                        flex_shrink: 1.0,
                        min_height: Val::Px(0.0),
                        margin: UiRect::vertical(Val::Px(1.0)),
                        position_type: PositionType::Relative,
                        overflow: Overflow::clip(),
                        ..default()
                    },
                ))
                .with_children(|track| {
                    track
                        .spawn((
                            HudConsoleScrollThumb::default(),
                            Button,
                            BackgroundColor(frame_bg),
                            Node {
                                position_type: PositionType::Absolute,
                                left: Val::Px(0.0),
                                top: Val::Percent(0.0),
                                width: Val::Percent(100.0),
                                height: Val::Percent(100.0),
                                ..default()
                            },
                        ))
                        .with_children(|thumb| {
                            crate::vgui2::spawn_vgui_bevel_borders(
                                thumb,
                                border_bright,
                                border_dark,
                            );
                        });
                });
                sb.spawn((
                    HudConsoleScrollDownBtn::default(),
                    Button,
                    BackgroundColor(frame_bg),
                    Node {
                        width: Val::Percent(100.0),
                        height: Val::Px(16.0),
                        flex_shrink: 0.0,
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        ..default()
                    },
                ))
                .with_children(|btn| {
                    crate::vgui2::spawn_vgui_bevel_borders(btn, border_bright, border_dark);
                    btn.spawn((
                        crate::vgui2::VguiDownIconSlot,
                        ImageNode::default(),
                        Node {
                            width: Val::Px(9.0),
                            height: Val::Px(6.0),
                            ..default()
                        },
                        Visibility::Hidden,
                    ));
                });
            });
        })
        .id();

    let bottom_row = commands
        .spawn(Node {
            width: Val::Percent(100.0),
            height: Val::Px(24.0),
            flex_shrink: 0.0,
            flex_direction: FlexDirection::Row,
            column_gap: Val::Px(8.0),
            align_items: AlignItems::Center,
            ..default()
        })
        .with_children(|row| {
            row.spawn((
                BackgroundColor(window_bg),
                BorderColor(border_dark),
                Node {
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    min_width: Val::Px(0.0),
                    height: Val::Px(24.0),
                    align_items: AlignItems::Center,
                    padding: UiRect::horizontal(Val::Px(8.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    ..default()
                },
            ))
            .with_children(|inp| {
                crate::vgui2::spawn_vgui_bevel_borders(inp, border_dark, border_bright);
                inp.spawn(Node {
                    width: Val::Percent(100.0),
                    overflow: Overflow::clip(),
                    ..default()
                })
                .with_children(|clip| {
                    clip.spawn((
                        HudConsoleInputText,
                        Text::new(""),
                        TextFont {
                            font: font.clone(),
                            font_size: 12.0,
                            font_smoothing: bevy::text::FontSmoothing::None,
                        },
                        TextColor(text_col),
                    ));
                });
            });

            row.spawn((
                crate::vgui2::VguiConsoleSubmitButton,
                Button,
                BackgroundColor(frame_bg),
                Node {
                    width: Val::Px(78.0),
                    min_width: Val::Px(78.0),
                    flex_shrink: 0.0,
                    height: Val::Px(24.0),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..default()
                },
            ))
            .with_children(|btn| {
                crate::vgui2::spawn_vgui_bevel_borders(btn, border_bright, border_dark);
                btn.spawn((
                    Text::new("Отправить"),
                    TextFont {
                        font: font.clone(),
                        font_size: 12.0,
                        font_smoothing: bevy::text::FontSmoothing::None,
                    },
                    TextColor(Color::WHITE),
                ));
            });
        })
        .id();

    // Autocomplete hint bar (hidden when empty) + borderless resizer triangle overlaid on bottom-right corner
    let completion_row = commands
        .spawn((
            HudConsoleCompletionText,
            Text::new(""),
            TextFont {
                font,
                font_size: 11.0,
                font_smoothing: bevy::text::FontSmoothing::None,
            },
            TextColor(gold_col),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(8.0),
                bottom: Val::Px(-18.0),
                ..default()
            },
        ))
        .id();

    let resize_grip = commands
        .spawn((
            crate::vgui2::VguiResizeHandle { window: root },
            Button,
            BackgroundColor(Color::NONE),
            ZIndex(20),
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(2.0),
                bottom: Val::Px(2.0),
                width: Val::Px(14.0),
                height: Val::Px(14.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .with_children(|grip| {
            grip.spawn((
                crate::vgui2::VguiResizerIconSlot,
                ImageNode::default(),
                Node {
                    width: Val::Px(14.0),
                    height: Val::Px(14.0),
                    ..default()
                },
                Visibility::Hidden,
            ));
        })
        .id();

    commands.entity(root).add_children(&[
        title_bar,
        history_row,
        bottom_row,
        completion_row,
        resize_grip,
    ]);
}

/// Dispatches `HudPrintEvent` messages into localized Center, Talk, Notify (`QFONT`), and Console feeds.
#[allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::too_many_lines
)]
pub fn process_hud_print_events_system(
    time: Res<Time>,
    mut events: EventReader<HudPrintEvent>,
    loc: Res<CsLocalizationResource>,
    mut feed: ResMut<HudFeedState>,
    mut console: ResMut<ConsoleOverlayState>,
    windows: Query<&Window>,
    mut player_query: Query<&mut PlayerController>,
    mut images: ResMut<Assets<Image>>,
    mut talk_q: Query<(&HudTalkLine, &mut TextFont, &mut Visibility)>,
    mut talk_shadow_q: Query<
        (
            &HudTalkShadowLine,
            &mut Text,
            &mut TextFont,
            &mut Visibility,
        ),
        Without<HudTalkLine>,
    >,
    mut talk_spans_q: Query<
        (&HudTalkSpan, &mut TextSpan, &mut TextFont, &mut TextColor),
        (Without<HudTalkLine>, Without<HudTalkShadowLine>),
    >,
    mut notify_text_q: Query<
        (&HudNotifySlotText, &mut Text, &mut Visibility),
        (Without<HudTalkLine>, Without<HudTalkShadowLine>),
    >,
    mut notify_bmp_q: Query<
        (
            &mut HudNotifySlotBitmap,
            &mut ImageNode,
            &mut Node,
            &mut Visibility,
        ),
        (
            Without<HudTalkLine>,
            Without<HudTalkShadowLine>,
            Without<HudNotifySlotText>,
        ),
    >,
) {
    let dt = time.delta_secs();
    let (_, win_h) = windows
        .get_single()
        .map_or((1024.0, 768.0), |w| (w.width(), w.height()));
    let talk_size = HudFontResources::engine_em_size_for_height(win_h);
    let player_team = player_query
        .get_single()
        .map_or(goldhub_game_cstrike::CsTeam::Terrorist, |p| p.team);
    for ev in events.read() {
        let localized = loc.tr(&ev.text).to_string();
        match ev.channel {
            HudPrintChannel::Center => {
                if let Ok(mut p) = player_query.get_single_mut() {
                    p.set_center_message(localized, ev.duration.max(1.0));
                }
            }
            HudPrintChannel::Talk => {
                if feed.talk.len() >= MAX_CHAT_LINES {
                    feed.talk.pop_front();
                }
                feed.talk
                    .push_back((localized.clone(), ev.duration.max(5.0)));
                let clean: String = localized
                    .chars()
                    .filter(|c| !matches!(c, '\x01' | '\x03' | '\x04'))
                    .collect();
                push_console_line(&mut console, &clean);
            }
            HudPrintChannel::Notify => {
                if feed.notify.len() >= MAX_NOTIFY_LINES {
                    feed.notify.pop_front();
                }
                feed.notify
                    .push_back((localized.clone(), ev.duration.max(3.0)));
                push_console_line(&mut console, &localized);
            }
            HudPrintChannel::Console => {
                push_console_line(&mut console, &localized);
            }
        }
    }

    feed.talk.retain_mut(|(_, ttl)| {
        *ttl -= dt;
        *ttl > 0.0
    });
    feed.notify.retain_mut(|(_, ttl)| {
        *ttl -= dt;
        *ttl > 0.0
    });

    for (line, mut font, mut vis) in &mut talk_q {
        if (font.font_size - talk_size).abs() > f32::EPSILON {
            font.font_size = talk_size;
        }
        *vis = if feed.talk.get(line.0).is_some() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }

    for (sh, mut txt, mut font, mut vis) in &mut talk_shadow_q {
        if (font.font_size - talk_size).abs() > f32::EPSILON {
            font.font_size = talk_size;
        }
        if let Some((msg, _)) = feed.talk.get(sh.0) {
            let clean: String = msg
                .chars()
                .filter(|c| !matches!(c, '\x01' | '\x03' | '\x04'))
                .collect();
            if **txt != clean {
                **txt = clean;
            }
            *vis = Visibility::Inherited;
        } else {
            *vis = Visibility::Hidden;
        }
    }

    for (span, mut txt, mut font, mut col) in &mut talk_spans_q {
        if (font.font_size - talk_size).abs() > f32::EPSILON {
            font.font_size = talk_size;
        }
        if let Some((msg, _)) = feed.talk.get(span.0) {
            let segments = parse_saytext_segments(msg, player_team);
            if let Some((seg_col, seg_txt)) = segments.get(span.1) {
                let final_txt = if span.1 + 1 == MAX_TALK_SPANS && segments.len() > MAX_TALK_SPANS {
                    segments[span.1..]
                        .iter()
                        .map(|(_, s)| s.as_str())
                        .collect::<String>()
                } else {
                    seg_txt.clone()
                };
                if **txt != final_txt {
                    **txt = final_txt;
                }
                col.0 = *seg_col;
            } else if !txt.is_empty() {
                txt.clear();
            }
        } else if !txt.is_empty() {
            txt.clear();
        }
    }

    // GoldSrc `Con_DrawNotify` displays `HUD_PRINTNOTIFY` whenever the console drawer is closed.
    let show_notify = !console.open;

    for (slot, mut txt, mut vis) in &mut notify_text_q {
        if show_notify && let Some((msg, _)) = feed.notify.get(slot.0) {
            (**txt).clone_from(msg);
            *vis = Visibility::Inherited;
        } else {
            *vis = Visibility::Hidden;
        }
    }

    for (mut slot, mut img_node, mut ui_node, mut vis) in &mut notify_bmp_q {
        if slot.last_text.is_some() {
            if img_node.image != Handle::default() {
                images.remove(&img_node.image);
                img_node.image = Handle::default();
            }
            slot.last_text = None;
        }
        ui_node.display = Display::None;
        *vis = Visibility::Hidden;
    }
}

/// Updates pooled `HUD` (`channels 1..=4`) and `DHUD` (`CreditsFont`) text slots every frame.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn update_client_hud_messages_system(
    time: Res<Time>,
    mut events: EventReader<ClientHudMessageEvent>,
    mut pool: ResMut<ClientHudMessagePool>,
    windows: Query<&Window>,
    mut containers: Query<(
        &ClientTextContainerNode,
        &mut Node,
        &mut TextLayout,
        &mut Visibility,
    )>,
    mut prefix_spans: Query<
        (
            &ClientTextPrefixSpan,
            &mut TextSpan,
            &mut TextFont,
            &mut TextColor,
        ),
        Without<ClientTextTailSpan>,
    >,
    mut tail_spans: Query<
        (
            &ClientTextTailSpan,
            &mut TextSpan,
            &mut TextFont,
            &mut TextColor,
        ),
        Without<ClientTextPrefixSpan>,
    >,
) {
    for ev in events.read() {
        pool.push(ev.clone());
    }
    pool.tick(time.delta_secs());

    let (win_w, win_h) = windows
        .get_single()
        .map_or((1280.0, 720.0), |w| (w.width(), w.height()));
    let hud_size = if win_h < 600.0 { 10.5 } else { 11.5 };
    let dhud_size = if win_h >= 1024.0 {
        23.0
    } else if win_h >= 720.0 {
        19.5
    } else {
        15.0
    };

    for (container, mut ui_node, mut layout, mut vis) in &mut containers {
        let active = if container.is_dhud {
            pool.dhud_slots.get(container.slot)
        } else {
            pool.hud_channels
                .get(container.slot)
                .and_then(Option::as_ref)
        };
        let Some(active) = active else {
            *vis = Visibility::Hidden;
            continue;
        };
        let Some(_eval) = active.evaluate() else {
            *vis = Visibility::Hidden;
            continue;
        };

        let font_size = if container.is_dhud {
            dhud_size
        } else {
            hud_size
        };
        let line_count = active.msg.text.lines().count().max(1) as f32;
        let approx_h = line_count * font_size * 1.25;
        let top_px = if (active.msg.y + 1.0).abs() < 1e-4 {
            (win_h * 0.5 - approx_h * 0.5).max(0.0)
        } else if active.msg.y < 0.0 {
            let y_norm = (1.0 + active.msg.y).clamp(0.0, 1.0);
            (win_h - approx_h).max(0.0) * y_norm
        } else {
            (win_h - approx_h).max(0.0) * active.msg.y.clamp(0.0, 1.0)
        };
        ui_node.top = Val::Px(top_px);
        if (active.msg.x + 1.0).abs() < 1e-4 {
            ui_node.left = Val::Px(0.0);
            ui_node.width = Val::Percent(100.0);
            layout.justify = JustifyText::Center;
        } else {
            let x_norm = if active.msg.x < 0.0 {
                (1.0 + active.msg.x).clamp(0.0, 0.95)
            } else {
                active.msg.x.clamp(0.0, 0.95)
            };
            ui_node.left = Val::Px(win_w * x_norm);
            ui_node.width = Val::Auto;
            layout.justify = JustifyText::Left;
        }
        *vis = Visibility::Inherited;
    }

    for (span, mut text, mut font, mut color) in &mut prefix_spans {
        let active = if span.is_dhud {
            pool.dhud_slots.get(span.slot)
        } else {
            pool.hud_channels.get(span.slot).and_then(Option::as_ref)
        };
        font.font_size = if span.is_dhud { dhud_size } else { hud_size };
        if let Some(eval) = active.and_then(ActiveClientTextMessage::evaluate) {
            if **text != eval.prefix {
                (**text).clone_from(&eval.prefix);
            }
            color.0 = eval.prefix_color;
        } else if !text.is_empty() {
            text.clear();
        }
    }

    for (span, mut text, mut font, mut color) in &mut tail_spans {
        let active = if span.is_dhud {
            pool.dhud_slots.get(span.slot)
        } else {
            pool.hud_channels.get(span.slot).and_then(Option::as_ref)
        };
        font.font_size = if span.is_dhud { dhud_size } else { hud_size };
        if let Some(eval) = active.and_then(ActiveClientTextMessage::evaluate) {
            if **text != eval.tail {
                (**text).clone_from(&eval.tail);
            }
            color.0 = eval.tail_color;
        } else if !text.is_empty() {
            text.clear();
        }
    }
}

fn push_console_line(console: &mut ConsoleOverlayState, line: &str) {
    for sub in line.lines() {
        if console.lines.len() >= MAX_CONSOLE_LINES {
            console.lines.pop_front();
        }
        console.lines.push_back(sub.to_string());
    }
    console.scroll_offset = 0;
}

/// Handles `~` (`Backquote`) console toggle & commands, plus `F8` `developer 1` HUD telemetry.
/// Updates console buffer mouse-wheel scrolling, LMB thumb dragging, arrow buttons, and thumb geometry.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn update_console_scroll_system(
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    mut wheel_events: EventReader<bevy::input::mouse::MouseWheel>,
    mut console: ResMut<ConsoleOverlayState>,
    track_q: Query<&ComputedNode, With<HudConsoleScrollTrack>>,
    mut up_q: Query<(&Interaction, &mut HudConsoleScrollUpBtn)>,
    mut down_q: Query<(&Interaction, &mut HudConsoleScrollDownBtn)>,
    mut thumb_q: Query<
        (
            &Interaction,
            &mut HudConsoleScrollThumb,
            &mut Node,
            &mut Visibility,
        ),
        Without<HudConsoleScrollTrack>,
    >,
) {
    if !console.open {
        wheel_events.clear();
        for (_, mut thumb, _, _) in &mut thumb_q {
            thumb.dragging = false;
        }
        return;
    }
    let vis_lines = console.visible_lines.max(1);
    let total = console.lines.len();
    let max_scroll = total.saturating_sub(vis_lines);

    for ev in wheel_events.read() {
        if ev.y > 0.0 {
            console.scroll_offset = (console.scroll_offset + 3).min(max_scroll);
        } else if ev.y < 0.0 {
            console.scroll_offset = console.scroll_offset.saturating_sub(3);
        }
    }

    for (interaction, mut btn) in &mut up_q {
        if *interaction == Interaction::Pressed {
            if !btn.was_pressed {
                btn.was_pressed = true;
                console.scroll_offset = (console.scroll_offset + 1).min(max_scroll);
            }
        } else {
            btn.was_pressed = false;
        }
    }
    for (interaction, mut btn) in &mut down_q {
        if *interaction == Interaction::Pressed {
            if !btn.was_pressed {
                btn.was_pressed = true;
                console.scroll_offset = console.scroll_offset.saturating_sub(1);
            }
        } else {
            btn.was_pressed = false;
        }
    }

    let thumb_pct = if total <= vis_lines {
        100.0
    } else {
        (vis_lines as f32 / total as f32 * 100.0).clamp(12.0, 100.0)
    };
    let track_h = track_q.get_single().map_or(200.0, |c| c.size().y.max(20.0));
    let free_px = (track_h * (1.0 - thumb_pct / 100.0)).max(1.0);
    let cursor_y = windows
        .get_single()
        .ok()
        .and_then(Window::cursor_position)
        .map(|p| p.y);

    for (interaction, mut thumb, mut node, mut vis) in &mut thumb_q {
        if total <= vis_lines {
            thumb.dragging = false;
            if *vis != Visibility::Hidden {
                *vis = Visibility::Hidden;
            }
            continue;
        }
        if *vis != Visibility::Inherited {
            *vis = Visibility::Inherited;
        }
        if !mouse.pressed(MouseButton::Left) {
            thumb.dragging = false;
        } else if *interaction == Interaction::Pressed
            && !thumb.dragging
            && let Some(cy) = cursor_y
        {
            thumb.dragging = true;
            thumb.drag_start_y = cy;
            thumb.drag_start_offset = console.scroll_offset;
        }
        if thumb.dragging
            && let Some(cy) = cursor_y
            && max_scroll > 0
        {
            let dy = cy - thumb.drag_start_y;
            let delta_lines = ((-dy / free_px) * max_scroll as f32).round() as isize;
            console.scroll_offset = thumb
                .drag_start_offset
                .saturating_add_signed(delta_lines)
                .min(max_scroll);
        }
        console.scroll_offset = console.scroll_offset.min(max_scroll);
        let top_pct = if max_scroll == 0 {
            0.0
        } else {
            ((max_scroll - console.scroll_offset) as f32 / max_scroll as f32) * (100.0 - thumb_pct)
        };
        node.height = Val::Percent(thumb_pct);
        node.top = Val::Percent(top_pct);
    }
}

#[allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::too_many_lines
)]
pub fn update_console_and_dev_hud_system(
    time: Res<Time>,
    keyboard: Res<ButtonInput<KeyCode>>,
    mut dev_mode: ResMut<DeveloperMode>,
    mut console: ResMut<ConsoleOverlayState>,
    mut cvars_opt: Option<ResMut<crate::cvar::CvarRegistry>>,
    search_paths: Option<Res<GameSearchPaths>>,
    mut reset_events: EventWriter<RoundResetEvent>,
    mut print_events: EventWriter<HudPrintEvent>,
    mut hud_msg_events: EventWriter<ClientHudMessageEvent>,
    mut rules_state: ResMut<CsGameRulesState>,
    mut player_query: Query<(
        &mut PlayerController,
        Option<&mut PlayerWeaponInventory>,
        Option<&ActiveWeaponState>,
    )>,
    loc: Res<CsLocalizationResource>,
    mut root_q: Query<(&mut Visibility, &Node), (With<HudConsoleRoot>, Without<HudDeveloperText>)>,
    mut body_q: Query<
        &mut Text,
        (
            With<HudConsoleBodyText>,
            Without<HudDeveloperText>,
            Without<HudConsoleInputText>,
        ),
    >,
    mut input_q: Query<
        &mut Text,
        (
            With<HudConsoleInputText>,
            Without<HudDeveloperText>,
            Without<HudConsoleBodyText>,
            Without<HudConsoleCompletionText>,
        ),
    >,
    mut completion_q: Query<
        &mut Text,
        (
            With<HudConsoleCompletionText>,
            Without<HudDeveloperText>,
            Without<HudConsoleBodyText>,
            Without<HudConsoleInputText>,
        ),
    >,
) {
    if keyboard.just_pressed(KeyCode::F8) {
        dev_mode.0 = !dev_mode.0;
        let v_str = if dev_mode.0 { "1" } else { "0" };
        if let Some(ref mut cvars) = cvars_opt {
            cvars.set("developer", v_str);
        }
        let line = format!("developer {v_str}");
        push_console_line(&mut console, &line);
        if dev_mode.0 {
            print_events.send(HudPrintEvent {
                channel: HudPrintChannel::Notify,
                text: line,
                duration: 3.0,
            });
        }
    }

    if keyboard.just_pressed(KeyCode::Backquote) {
        console.open = !console.open;
    }

    if console.open {
        let mut trigger_submit = console.submit_requested;
        console.submit_requested = false;
        for key in keyboard.get_just_pressed() {
            match key {
                KeyCode::Backspace => {
                    console.input.pop();
                    console.history_cursor = None;
                }
                KeyCode::ArrowUp => {
                    if !console.history.is_empty() {
                        let next_idx = match console.history_cursor {
                            None => console.history.len() - 1,
                            Some(i) => i.saturating_sub(1),
                        };
                        console.history_cursor = Some(next_idx);
                        let cmd = console.history[next_idx].clone();
                        console.input = cmd;
                    }
                }
                KeyCode::ArrowDown => {
                    if let Some(i) = console.history_cursor {
                        if i + 1 < console.history.len() {
                            let next_idx = i + 1;
                            console.history_cursor = Some(next_idx);
                            let cmd = console.history[next_idx].clone();
                            console.input = cmd;
                        } else {
                            console.history_cursor = None;
                            console.input.clear();
                        }
                    }
                }
                KeyCode::Tab => {
                    let prefix = console.input.trim();
                    if !prefix.is_empty() && !prefix.contains(' ') {
                        let builtins = [
                            "clear",
                            "developer",
                            "kill",
                            "noclip",
                            "god",
                            "sv_cheats",
                            "sv_gravity",
                            "restart",
                            "quit",
                        ];
                        let mut matches: Vec<String> = builtins
                            .iter()
                            .filter(|c| c.starts_with(prefix))
                            .map(|s| (*s).to_string())
                            .collect();
                        if let Some(ref cvars) = cvars_opt {
                            for entry in cvars.matching(prefix) {
                                if !matches.iter().any(|m| m.eq_ignore_ascii_case(&entry.name)) {
                                    matches.push(entry.name.clone());
                                }
                            }
                        }
                        if let Some(first) = matches.first() {
                            console.input = format!("{first} ");
                        }
                    }
                }
                KeyCode::Enter => {
                    trigger_submit = true;
                }
                other => {
                    if let Some(ch) = console_key_char(*other) {
                        console.input.push(ch);
                        console.history_cursor = None;
                    }
                }
            }
        }
        if trigger_submit {
            let cmd = console.input.trim().to_string();
            console.input.clear();
            console.history_cursor = None;
            if cmd.is_empty() {
                push_console_line(&mut console, "] ");
            } else {
                if console.history.last().is_none_or(|prev| prev != &cmd) {
                    console.history.push(cmd.clone());
                    if console.history.len() > 100 {
                        console.history.remove(0);
                    }
                }
                push_console_line(&mut console, &format!("] {cmd}"));
                let player_opt = player_query
                    .get_single_mut()
                    .ok()
                    .map(|(p, inv, _)| (p.into_inner(), inv.map(bevy::prelude::Mut::into_inner)));
                execute_console_command(
                    &cmd,
                    &mut dev_mode,
                    &mut console,
                    cvars_opt.as_deref_mut(),
                    search_paths.as_deref(),
                    &mut rules_state,
                    &mut reset_events,
                    &mut print_events,
                    &mut hud_msg_events,
                    player_opt,
                    &loc,
                );
            }
        }
    }

    let mut vis_lines = 18_usize;
    for (mut vis, node) in &mut root_q {
        *vis = if console.open {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if let Val::Px(h) = node.height {
            vis_lines = ((h - 90.0) / 14.5).floor().max(1.0) as usize;
        }
    }
    console.visible_lines = vis_lines;

    if console.open {
        let total = console.lines.len();
        let max_scroll = total.saturating_sub(vis_lines);
        let scroll_offset = console.scroll_offset.min(max_scroll);
        let end = total.saturating_sub(scroll_offset);
        let start = end.saturating_sub(vis_lines);
        let joined: String = console
            .lines
            .iter()
            .skip(start)
            .take(end.saturating_sub(start))
            .cloned()
            .collect::<Vec<_>>()
            .join("\n");
        for mut txt in &mut body_q {
            if **txt != joined {
                (**txt).clone_from(&joined);
            }
        }
        // `ConsoleEntry` does NOT contain `] ` prefix inside the input box (`GameConsoleDialog.cpp:582`)
        let cursor = if ((time.elapsed_secs() * 2.0) as u32).is_multiple_of(2) {
            "|"
        } else {
            ""
        };
        let prompt = format!("{}{}", console.input, cursor);
        for mut txt in &mut input_q {
            if **txt != prompt {
                (**txt).clone_from(&prompt);
            }
        }
        let hint = {
            let prefix = console.input.trim();
            if prefix.is_empty() || prefix.contains(' ') {
                String::new()
            } else if let Some(ref cvars) = cvars_opt {
                let mut m: Vec<String> = cvars
                    .matching(prefix)
                    .into_iter()
                    .take(6)
                    .map(|e| format!("{} \"{}\"", e.name, e.string_value))
                    .collect();
                if m.len() == 6 {
                    m.push("...".to_string());
                }
                m.join("   ")
            } else {
                String::new()
            }
        };
        for mut txt in &mut completion_q {
            if **txt != hint {
                (**txt).clone_from(&hint);
            }
        }
    }
}

const fn console_key_char(key: KeyCode) -> Option<char> {
    Some(match key {
        KeyCode::Space => ' ',
        KeyCode::Minus => '_',
        KeyCode::Period => '.',
        KeyCode::Digit0 => '0',
        KeyCode::Digit1 => '1',
        KeyCode::Digit2 => '2',
        KeyCode::Digit3 => '3',
        KeyCode::Digit4 => '4',
        KeyCode::Digit5 => '5',
        KeyCode::Digit6 => '6',
        KeyCode::Digit7 => '7',
        KeyCode::Digit8 => '8',
        KeyCode::Digit9 => '9',
        KeyCode::KeyA => 'a',
        KeyCode::KeyB => 'b',
        KeyCode::KeyC => 'c',
        KeyCode::KeyD => 'd',
        KeyCode::KeyE => 'e',
        KeyCode::KeyF => 'f',
        KeyCode::KeyG => 'g',
        KeyCode::KeyH => 'h',
        KeyCode::KeyI => 'i',
        KeyCode::KeyJ => 'j',
        KeyCode::KeyK => 'k',
        KeyCode::KeyL => 'l',
        KeyCode::KeyM => 'm',
        KeyCode::KeyN => 'n',
        KeyCode::KeyO => 'o',
        KeyCode::KeyP => 'p',
        KeyCode::KeyQ => 'q',
        KeyCode::KeyR => 'r',
        KeyCode::KeyS => 's',
        KeyCode::KeyT => 't',
        KeyCode::KeyU => 'u',
        KeyCode::KeyV => 'v',
        KeyCode::KeyW => 'w',
        KeyCode::KeyX => 'x',
        KeyCode::KeyY => 'y',
        KeyCode::KeyZ => 'z',
        _ => return None,
    })
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn execute_console_command(
    cmd: &str,
    dev_mode: &mut DeveloperMode,
    console: &mut ConsoleOverlayState,
    mut cvars_opt: Option<&mut crate::cvar::CvarRegistry>,
    search_paths: Option<&GameSearchPaths>,
    rules_state: &mut CsGameRulesState,
    reset_events: &mut EventWriter<RoundResetEvent>,
    print_events: &mut EventWriter<HudPrintEvent>,
    hud_msg_events: &mut EventWriter<ClientHudMessageEvent>,
    mut player_opt: Option<(&mut PlayerController, Option<&mut PlayerWeaponInventory>)>,
    loc: &CsLocalizationResource,
) {
    let mut parts = cmd.split_whitespace();
    let Some(head) = parts.next() else {
        return;
    };
    let rest_val = cmd
        .trim()
        .strip_prefix(head)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    match head {
        "clear" => console.lines.clear(),
        "kill" => {
            if let Some((ref mut p, _)) = player_opt {
                p.health = 0.0;
            }
        }
        "developer" => {
            if let Some(v) = rest_val {
                dev_mode.0 = v != "0";
                if let Some(ref mut cvars) = cvars_opt {
                    cvars.set("developer", v);
                }
            }
            push_console_line(
                console,
                &format!("\"developer\" is \"{}\"", u8::from(dev_mode.0)),
            );
        }
        "cvarlist" => {
            if let Some(ref cvars) = cvars_opt {
                let list = cvars.matching(rest_val.unwrap_or(""));
                push_console_line(console, &format!("CVar List ({}):", list.len()));
                for entry in list {
                    push_console_line(
                        console,
                        &format!("  {:<24} = \"{}\"", entry.name, entry.string_value),
                    );
                }
            }
        }
        "writecfg" => {
            if let Some(ref cvars) = cvars_opt {
                let body = cvars.format_archive_cfg();
                let out_path = rest_val.unwrap_or("config.cfg");
                match std::fs::write(out_path, body) {
                    Ok(()) => push_console_line(console, &format!("Wrote config to {out_path}")),
                    Err(e) => {
                        push_console_line(console, &format!("Failed writing {out_path}: {e}"));
                    }
                }
            }
        }
        "exec" => {
            let Some(file) = rest_val else {
                push_console_line(console, "Usage: exec <filename.cfg>");
                return;
            };
            let content_opt = search_paths
                .and_then(|sp| crate::cvar::resolve_cfg_path(file, sp))
                .and_then(|p| std::fs::read_to_string(p).ok())
                .or_else(|| std::fs::read_to_string(file).ok());
            if let (Some(content), Some(ref mut cvars)) = (content_opt, cvars_opt.as_deref_mut()) {
                let _ = cvars.apply_cfg_str(&content);
                push_console_line(console, &format!("Executed {file}"));
            } else {
                push_console_line(console, &format!("Couldn't exec {file}"));
            }
        }
        "say" => {
            let body = cmd.strip_prefix("say").unwrap_or("").trim();
            if !body.is_empty() {
                print_events.send(HudPrintEvent {
                    channel: HudPrintChannel::Talk,
                    text: format!("Player: {body}"),
                    duration: 5.0,
                });
            }
        }
        "center_msg" => {
            let body = cmd.strip_prefix("center_msg").unwrap_or("").trim();
            let text = if body.is_empty() {
                "Bomb has been planted!"
            } else {
                body
            };
            print_events.send(HudPrintEvent {
                channel: HudPrintChannel::Center,
                text: text.to_string(),
                duration: 4.0,
            });
        }
        "hud_msg" => {
            let body = cmd.strip_prefix("hud_msg").unwrap_or("").trim();
            let text = if body.is_empty() {
                "DMG: -48 HP\nHUD Channel 1 Typewriter"
            } else {
                body
            };
            hud_msg_events.send(ClientHudMessageEvent {
                channel: Some(1),
                is_dhud: false,
                text: text.to_string(),
                x: 0.04,
                y: 0.58,
                effect: TextMessageEffect::Typewriter,
                color1: Color::srgba(0.15, 0.95, 0.30, 0.95),
                color2: Color::srgba(1.0, 1.0, 1.0, 1.0),
                fadein: 0.04,
                fadeout: 0.5,
                holdtime: 3.0,
                fxtime: 0.25,
            });
        }
        "dhud_msg" => {
            let body = cmd.strip_prefix("dhud_msg").unwrap_or("").trim();
            let text = if body.is_empty() {
                "HEADSHOT! +100% DHUD"
            } else {
                body
            };
            hud_msg_events.send(ClientHudMessageEvent {
                channel: None,
                is_dhud: true,
                text: text.to_string(),
                x: -1.0,
                y: 0.20,
                effect: TextMessageEffect::Typewriter,
                color1: Color::srgba(0.15, 0.80, 1.0, 1.0),
                color2: Color::srgba(1.0, 0.92, 0.35, 1.0),
                fadein: 0.04,
                fadeout: 0.6,
                holdtime: 3.0,
                fxtime: 0.30,
            });
        }
        "sv_restart" | "sv_restartround" => {
            rules_state.rules.t_score = 0;
            rules_state.rules.ct_score = 0;
            rules_state.rules.state = RoundState::RoundLive;
            rules_state.rules.round_timer = rules_state.rules.round_time_limit;
            rules_state.rules.round_terminating = false;
            reset_events.send(RoundResetEvent);
            push_console_line(console, "The game will restart in 1 SECOND");
        }
        "status" => {
            push_console_line(
                console,
                &format!(
                    "scenario={:?} state={:?} T={} CT={} round_timer={:.1}",
                    rules_state.rules.map_flags.primary_kind(),
                    rules_state.rules.state,
                    rules_state.rules.t_score,
                    rules_state.rules.ct_score,
                    rules_state.rules.round_timer
                ),
            );
        }
        "money" => {
            if let Some(amt_str) = rest_val {
                if let Ok(amt) = amt_str.parse::<i32>()
                    && let Some((ref mut p, _)) = player_opt
                {
                    p.money = amt.clamp(0, 16000);
                    push_console_line(console, &format!("Player money set to ${}", p.money));
                }
            } else if let Some((ref p, _)) = player_opt {
                push_console_line(console, &format!("Current balance: ${}", p.money));
            }
        }
        "buy" => {
            if let Some(target) = rest_val {
                if let Some(item) = crate::combat::parse_buy_alias(target) {
                    if let Some((ref mut p, ref mut inv)) = player_opt {
                        match crate::combat::execute_buy_transaction(
                            p,
                            inv.as_deref_mut(),
                            &rules_state.rules,
                            item,
                        ) {
                            Ok((cost, _)) => push_console_line(
                                console,
                                &format!("Bought {} for ${cost} (balance: ${})", target, p.money),
                            ),
                            Err(loc_key) => {
                                let buy_sec = rules_state.rules.buy_time.round() as u32;
                                let msg = loc.tr(loc_key).replace("%s1", &buy_sec.to_string());
                                push_console_line(console, &msg);
                            }
                        }
                    } else {
                        push_console_line(console, "No active player found for transaction");
                    }
                } else {
                    push_console_line(console, &format!("Unknown buy alias: '{target}'"));
                }
            } else {
                push_console_line(
                    console,
                    "Usage: buy <item> (e.g. ak47, m4a1, awp, deagle, vest, vesthelm, defuser)",
                );
            }
        }
        "buyammo1" | "primammo" => {
            if let Some((ref mut p, ref mut inv)) = player_opt {
                match crate::combat::execute_buy_transaction(
                    p,
                    inv.as_deref_mut(),
                    &rules_state.rules,
                    goldhub_game_cstrike::BuyItem::PrimaryAmmo,
                ) {
                    Ok((cost, _)) => push_console_line(
                        console,
                        &format!("Bought primary ammunition for ${cost}"),
                    ),
                    Err(loc_key) => {
                        let buy_sec = rules_state.rules.buy_time.round() as u32;
                        let msg = loc.tr(loc_key).replace("%s1", &buy_sec.to_string());
                        push_console_line(console, &msg);
                    }
                }
            }
        }
        "buyammo2" | "secammo" => {
            if let Some((ref mut p, ref mut inv)) = player_opt {
                match crate::combat::execute_buy_transaction(
                    p,
                    inv.as_deref_mut(),
                    &rules_state.rules,
                    goldhub_game_cstrike::BuyItem::SecondaryAmmo,
                ) {
                    Ok((cost, _)) => push_console_line(
                        console,
                        &format!("Bought secondary ammunition for ${cost}"),
                    ),
                    Err(loc_key) => {
                        let buy_sec = rules_state.rules.buy_time.round() as u32;
                        let msg = loc.tr(loc_key).replace("%s1", &buy_sec.to_string());
                        push_console_line(console, &msg);
                    }
                }
            }
        }
        "autobuy" => {
            if let Some((ref mut p, ref mut inv)) = player_opt {
                let team = p.team;
                let weapons_to_try: &[&str] = match team {
                    goldhub_game_cstrike::CsTeam::CounterTerrorist => &[
                        "m4a1", "famas", "mp5", "vesthelm", "defuser", "primammo", "secammo",
                    ],
                    _ => &["ak47", "galil", "mp5", "vesthelm", "primammo", "secammo"],
                };
                for alias in weapons_to_try {
                    if let Some(item) = crate::combat::parse_buy_alias(alias) {
                        let _ = crate::combat::execute_buy_transaction(
                            p,
                            inv.as_deref_mut(),
                            &rules_state.rules,
                            item,
                        );
                    }
                }
                push_console_line(
                    console,
                    &format!("Autobuy completed. Balance: ${}", p.money),
                );
            }
        }
        _ => {
            if let Some(ref mut cvars) = cvars_opt {
                if let Some(val) = rest_val
                    && cvars.set(head, val)
                {
                    if let Some(entry) = cvars.get(head) {
                        push_console_line(
                            console,
                            &format!("\"{}\" changed to \"{}\"", entry.name, entry.string_value),
                        );
                    }
                    return;
                }
                if let Some(entry) = cvars.get(head) {
                    push_console_line(
                        console,
                        &format!(
                            "\"{}\" is \"{}\" (def. \"{}\")",
                            entry.name, entry.string_value, entry.default_value
                        ),
                    );
                    return;
                }
            }
            push_console_line(console, &format!("Unknown command: {head}"));
        }
    }
}

/// Evaluates `CsGameRules` every tick across `de_`, `cs_`, `as_`, `es_`, plays win audio/banners, and triggers `RoundResetEvent`.
#[allow(clippy::too_many_arguments)]
pub fn update_cs_game_rules_system(
    mut commands: Commands,
    time: Res<Time>,
    map_data: Res<ScenarioMapData>,
    bomb_params: Res<BombMapParams>,
    mut rules_state: ResMut<CsGameRulesState>,
    mut player_query: Query<&mut PlayerController>,
    planted_c4_query: Query<(), With<PlantedC4>>,
    hostage_query: Query<&HostageEntity>,
    mut print_events: EventWriter<HudPrintEvent>,
    mut reset_events: EventWriter<RoundResetEvent>,
    search_paths: Option<Res<GameSearchPaths>>,
    mut audio_bank: Option<ResMut<GoldSrcAudioBank>>,
    mut audio_sources: Option<ResMut<Assets<AudioSource>>>,
) {
    if !rules_state.synced_map {
        rules_state.rules.map_flags = goldhub_game_cstrike::MapScenarioFlags {
            has_bomb_target: map_data.has_bomb_target,
            has_bomb_zone: map_data.has_bomb_zone,
            has_rescue_zone: map_data.has_rescue_zone,
            has_vip_safety_zone: map_data.has_vip_safety_zone,
            has_escape_zone: map_data.has_escape_zone,
            has_buy_zone: map_data.has_buy_zone,
            ct_cant_buy: bomb_params.ct_cant_buy,
            t_cant_buy: bomb_params.t_cant_buy,
            bomb_radius: bomb_params.bomb_radius,
            hostage_count: hostage_query.iter().count() as u32,
        };
        rules_state.synced_map = true;
    }

    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }

    let prev_state = rules_state.rules.state;
    let Ok(mut player) = player_query.get_single_mut() else {
        return;
    };

    let mut counts = ScenarioTickCounts {
        bomb_planted: !planted_c4_query.is_empty(),
        target_bombed: map_data.bomb_exploded,
        bomb_defused: map_data.bomb_defused,
        hostages_total: hostage_query.iter().count() as u32,
        hostages_alive: hostage_query
            .iter()
            .filter(|h| !h.is_dead && h.state != HostageState::Rescued)
            .count() as u32,
        hostages_rescued: map_data.hostages_rescued,
        vip_present: player.is_vip,
        vip_escaped: player.is_vip && player.in_vip_safety_zone,
        vip_dead: player.is_vip && player.health <= 0.0,
        ..Default::default()
    };

    match player.team {
        CsTeam::Terrorist => {
            counts.spawnable_t = 1;
            if player.health > 0.0 {
                counts.alive_t = 1;
            } else {
                counts.dead_t = 1;
            }
        }
        CsTeam::CounterTerrorist => {
            counts.spawnable_ct = 1;
            if player.health > 0.0 {
                counts.alive_ct = 1;
            } else {
                counts.dead_ct = 1;
            }
        }
        _ => {}
    }

    if let Some(outcome) = rules_state.rules.evaluate_scenario(dt, counts) {
        let reward = match player.team {
            CsTeam::Terrorist => outcome.t_reward,
            CsTeam::CounterTerrorist => outcome.ct_reward,
            _ => 0,
        };
        player.money = (player.money + reward).clamp(0, 16000);
        let key = outcome.localization_key();
        print_events.send(HudPrintEvent {
            channel: HudPrintChannel::Center,
            text: key.to_string(),
            duration: 5.0,
        });
        print_events.send(HudPrintEvent {
            channel: HudPrintChannel::Console,
            text: format!(
                "{:?} (T:{} CT:{})",
                outcome.reason, rules_state.rules.t_score, rules_state.rules.ct_score
            ),
            duration: 0.0,
        });

        if let (Some(paths), Some(ref mut bank), Some(ref mut sources)) =
            (search_paths, audio_bank.as_mut(), audio_sources.as_mut())
        {
            if outcome.reason == RoundEndReason::BombDefused
                && let Some(h) = bank.get_or_load_sound("radio/bombdef.wav", &paths.dirs, sources)
            {
                commands.spawn((AudioPlayer::new(h), PlaybackSettings::DESPAWN));
            }
            if let Some(h) = bank.get_or_load_sound(outcome.radio_sound(), &paths.dirs, sources) {
                commands.spawn((AudioPlayer::new(h), PlaybackSettings::DESPAWN));
            }
        }
    }

    // RoundEnd 5.0s intermission finished -> transition back to active round and trigger `CleanUpMap`
    if prev_state == RoundState::RoundEnd && rules_state.rules.state != RoundState::RoundEnd {
        if rules_state.rules.state == RoundState::FreezeTime && rules_state.rules.freeze_time <= 0.0
        {
            rules_state.rules.state = RoundState::RoundLive;
            rules_state.rules.round_timer = rules_state.rules.round_time_limit;
        }
        reset_events.send(RoundResetEvent);
    }
}

/// Interactive CS 1.6 VGUI/Text Buy Menu controller system.
/// Handles `KeyB` toggle, `Escape` back/close, and numeric digits `0..9` to navigate categories and buy items.
#[allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::too_many_lines
)]
pub fn update_buy_menu_system(
    mut commands: Commands,
    keyboard: Res<ButtonInput<KeyCode>>,
    mut buy_menu: ResMut<crate::combat::BuyMenuState>,
    rules_state: Res<CsGameRulesState>,
    mut player_query: Query<(&mut PlayerController, Option<&mut PlayerWeaponInventory>)>,
    console: Res<ConsoleOverlayState>,
    search_paths: Option<Res<GameSearchPaths>>,
    mut audio_bank: Option<ResMut<GoldSrcAudioBank>>,
    mut audio_sources: Option<ResMut<Assets<AudioSource>>>,
    mut root_q: Query<&mut Visibility, (With<HudBuyMenuRoot>, Without<HudBuyMenuText>)>,
    mut text_q: Query<&mut Text, (With<HudBuyMenuText>, Without<HudBuyMenuRoot>)>,
    mut print_events: EventWriter<HudPrintEvent>,
    mut pickup_events: EventWriter<super::ItemPickupEvent>,
    mut blink_acct: ResMut<super::HudBlinkAcct>,
    loc: Res<CsLocalizationResource>,
    mut vgui_buy_opt: Option<ResMut<crate::vgui2::VguiInGameActiveButtons>>,
) {
    if console.open {
        if buy_menu.is_open() {
            buy_menu.close();
        }
        for mut vis in &mut root_q {
            *vis = Visibility::Hidden;
        }
        return;
    }

    let Ok((mut player, mut inv_opt)) = player_query.get_single_mut() else {
        return;
    };

    let mut play_sound = |snd_path: &str| {
        if let (Some(paths), Some(ref mut bank), Some(ref mut sources)) = (
            search_paths.as_ref(),
            audio_bank.as_mut(),
            audio_sources.as_mut(),
        ) && let Some(h) = bank.get_or_load_sound(snd_path, &paths.dirs, sources)
        {
            commands.spawn((AudioPlayer::new(h), PlaybackSettings::DESPAWN));
        }
    };

    // Toggle with KeyB
    if keyboard.just_pressed(KeyCode::KeyB) {
        if buy_menu.is_open() {
            buy_menu.close();
            play_sound("common/wpn_hudoff.wav");
        } else {
            let can_buy = rules_state
                .rules
                .can_team_buy(player.team, player.in_buy_zone);
            if !player.in_buy_zone {
                play_sound("common/wpn_denyselect.wav");
                print_events.send(HudPrintEvent {
                    channel: HudPrintChannel::Center,
                    text: loc.tr("#Cannot_Buy_This").to_string(),
                    duration: 3.0,
                });
            } else if !can_buy {
                play_sound("common/wpn_denyselect.wav");
                let buy_sec = rules_state.rules.buy_time.round() as u32;
                let msg = loc.tr("#Cant_buy").replace("%s1", &buy_sec.to_string());
                print_events.send(HudPrintEvent {
                    channel: HudPrintChannel::Center,
                    text: msg,
                    duration: 3.0,
                });
            } else {
                buy_menu.category = crate::combat::BuyMenuCategory::Main;
                play_sound("common/wpn_hudon.wav");
            }
        }
    }

    if buy_menu.is_open() {
        if keyboard.just_pressed(KeyCode::Escape) {
            buy_menu.close();
            play_sound("common/wpn_hudoff.wav");
        } else {
            let pressed_digit = if keyboard.just_pressed(KeyCode::Digit0)
                || keyboard.just_pressed(KeyCode::Numpad0)
            {
                Some(0)
            } else if keyboard.just_pressed(KeyCode::Digit1)
                || keyboard.just_pressed(KeyCode::Numpad1)
            {
                Some(1)
            } else if keyboard.just_pressed(KeyCode::Digit2)
                || keyboard.just_pressed(KeyCode::Numpad2)
            {
                Some(2)
            } else if keyboard.just_pressed(KeyCode::Digit3)
                || keyboard.just_pressed(KeyCode::Numpad3)
            {
                Some(3)
            } else if keyboard.just_pressed(KeyCode::Digit4)
                || keyboard.just_pressed(KeyCode::Numpad4)
            {
                Some(4)
            } else if keyboard.just_pressed(KeyCode::Digit5)
                || keyboard.just_pressed(KeyCode::Numpad5)
            {
                Some(5)
            } else if keyboard.just_pressed(KeyCode::Digit6)
                || keyboard.just_pressed(KeyCode::Numpad6)
            {
                Some(6)
            } else if keyboard.just_pressed(KeyCode::Digit7)
                || keyboard.just_pressed(KeyCode::Numpad7)
            {
                Some(7)
            } else if keyboard.just_pressed(KeyCode::Digit8)
                || keyboard.just_pressed(KeyCode::Numpad8)
            {
                Some(8)
            } else if keyboard.just_pressed(KeyCode::Digit9)
                || keyboard.just_pressed(KeyCode::Numpad9)
            {
                Some(9)
            } else {
                None
            };

            let clicked_item = vgui_buy_opt
                .as_mut()
                .and_then(|b| b.pending_buy_item.take());
            let action_opt = clicked_item.map_or_else(
                || pressed_digit.map(|digit| buy_menu.handle_key(digit, player.team)),
                |item| Some(crate::combat::BuyMenuInputResult::Purchase(item)),
            );
            if let Some(action) = action_opt {
                match action {
                    crate::combat::BuyMenuInputResult::Close => {
                        play_sound("common/wpn_hudoff.wav");
                    }
                    crate::combat::BuyMenuInputResult::Navigated => {
                        play_sound("common/wpn_hudon.wav");
                    }
                    crate::combat::BuyMenuInputResult::Purchase(item) => {
                        match crate::combat::execute_buy_transaction(
                            &mut player,
                            inv_opt.as_deref_mut(),
                            &rules_state.rules,
                            item,
                        ) {
                            Ok((_cost, _)) => {
                                let snd = match item {
                                    goldhub_game_cstrike::BuyItem::PrimaryAmmo
                                    | goldhub_game_cstrike::BuyItem::SecondaryAmmo => {
                                        "items/ammopickup1.wav"
                                    }
                                    goldhub_game_cstrike::BuyItem::Kevlar
                                    | goldhub_game_cstrike::BuyItem::KevlarHelmet => {
                                        "items/kevlar.wav"
                                    }
                                    _ => "items/gunpickup2.wav",
                                };
                                play_sound(snd);
                                let (wid, cal, is_def, is_kev) = match item {
                                    goldhub_game_cstrike::BuyItem::Weapon(w) => {
                                        (Some(w), None, false, false)
                                    }
                                    goldhub_game_cstrike::BuyItem::PrimaryAmmo => (
                                        None,
                                        inv_opt
                                            .as_deref()
                                            .and_then(|inv| inv.slot1.id)
                                            .map(|w| crate::combat::get_weapon_def(w).caliber),
                                        false,
                                        false,
                                    ),
                                    goldhub_game_cstrike::BuyItem::SecondaryAmmo => (
                                        None,
                                        inv_opt
                                            .as_deref()
                                            .and_then(|inv| inv.slot2.id)
                                            .map(|w| crate::combat::get_weapon_def(w).caliber),
                                        false,
                                        false,
                                    ),
                                    goldhub_game_cstrike::BuyItem::Kevlar
                                    | goldhub_game_cstrike::BuyItem::KevlarHelmet => {
                                        (None, None, false, true)
                                    }
                                    goldhub_game_cstrike::BuyItem::Flashbang => (
                                        Some(crate::combat::WeaponId::Flashbang),
                                        None,
                                        false,
                                        false,
                                    ),
                                    goldhub_game_cstrike::BuyItem::HeGrenade => (
                                        Some(crate::combat::WeaponId::HeGrenade),
                                        None,
                                        false,
                                        false,
                                    ),
                                    goldhub_game_cstrike::BuyItem::SmokeGrenade => (
                                        Some(crate::combat::WeaponId::SmokeGrenade),
                                        None,
                                        false,
                                        false,
                                    ),
                                    goldhub_game_cstrike::BuyItem::DefusalKit => {
                                        (None, None, true, false)
                                    }
                                    goldhub_game_cstrike::BuyItem::NightVision => {
                                        (None, None, false, false)
                                    }
                                };
                                if wid.is_some() || cal.is_some() || is_def || is_kev {
                                    pickup_events.send(super::ItemPickupEvent {
                                        weapon_id: wid,
                                        ammo_caliber: cal,
                                        is_defuser: is_def,
                                        is_kevlar: is_kev,
                                    });
                                }
                                match item {
                                    goldhub_game_cstrike::BuyItem::PrimaryAmmo
                                    | goldhub_game_cstrike::BuyItem::SecondaryAmmo => {}
                                    _ => {
                                        buy_menu.close();
                                    }
                                }
                            }
                            Err(loc_key) => {
                                play_sound("common/wpn_denyselect.wav");
                                if loc_key == "#Not_Enough_Money" {
                                    blink_acct.timer = 1.0;
                                }
                                let buy_sec = rules_state.rules.buy_time.round() as u32;
                                let msg = loc.tr(loc_key).replace("%s1", &buy_sec.to_string());
                                print_events.send(HudPrintEvent {
                                    channel: HudPrintChannel::Center,
                                    text: msg,
                                    duration: 3.0,
                                });
                            }
                        }
                    }
                    crate::combat::BuyMenuInputResult::None => {}
                }
            }
        }
    }

    // Legacy flat text buy menu is superseded by `vgui2::ingame_menus` (`MainBuyMenu.res` + `Buy*.res`)
    for mut vis in &mut root_q {
        if *vis != Visibility::Hidden {
            *vis = Visibility::Hidden;
        }
    }
    for mut txt in &mut text_q {
        if !txt.is_empty() {
            txt.clear();
        }
    }
}

/// Updates CS 1.6 `CHudTutor` (`tutor_enable`) green hint popups (bomb carrier, spotted friend/enemy).
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn update_hud_tutor_system(
    time: Res<Time>,
    mut tutor: ResMut<TutorState>,
    player_query: Query<&PlayerController>,
    inv_query: Query<&crate::combat::weapon::PlayerWeaponInventory>,
    mut root_q: Query<&mut Visibility, (With<HudTutorRoot>, Without<HudTutorText>)>,
    mut text_q: Query<&mut Text, (With<HudTutorText>, Without<HudTutorRoot>)>,
) {
    let dt = time.delta_secs();
    if dt > 0.0 {
        tutor.timer = (tutor.timer - dt).max(0.0);
        tutor.spot_cooldown = (tutor.spot_cooldown - dt).max(0.0);
    }
    if !tutor.enabled {
        tutor.timer = 0.0;
    }

    if tutor.enabled
        && let Ok(player) = player_query.get_single()
    {
        let has_c4 = inv_query
            .get_single()
            .is_ok_and(|inv| inv.slot5.id == Some(crate::combat::weapon::WeaponId::C4));
        if has_c4 && !tutor.seen_bomb_hint && player.health > 0.0 {
            tutor.seen_bomb_hint = true;
            tutor.message =
                "You have the bomb!\nFind the target zone or drop the bomb for another Terrorist."
                    .to_string();
            tutor.timer = 5.0;
        } else if !has_c4 {
            tutor.seen_bomb_hint = false;
        }
    }

    let show = tutor.enabled && tutor.timer > 0.0 && !tutor.message.is_empty();
    for mut vis in &mut root_q {
        let target = if show {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *vis != target {
            *vis = target;
        }
    }
    if show {
        for mut txt in &mut text_q {
            if **txt != tutor.message {
                (**txt).clone_from(&tutor.message);
            }
        }
    }
}

/// Updates CS 1.6 `StatusText` target identification (`Hostage: Health %`, `Friend`/`Enemy`) with `hud_centerid` positioning and 1px dropshadow.
fn ray_aabb_hit_distance(
    origin: Vec3,
    dir: Vec3,
    bmin: Vec3,
    bmax: Vec3,
    max_t: f32,
) -> Option<f32> {
    let mut tmin = 0.0f32;
    let mut tmax = max_t;
    for axis in 0..3 {
        let (o, d, mn, mx) = (origin[axis], dir[axis], bmin[axis], bmax[axis]);
        if d.abs() < 1e-6 {
            if o < mn || o > mx {
                return None;
            }
        } else {
            let inv = 1.0 / d;
            let mut t1 = (mn - o) * inv;
            let mut t2 = (mx - o) * inv;
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }
            tmin = tmin.max(t1);
            tmax = tmax.min(t2);
            if tmin > tmax {
                return None;
            }
        }
    }
    Some(tmin)
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn update_hud_target_status_system(
    center_id: Res<HudCenterId>,
    windows: Query<&Window>,
    camera_q: Query<&GlobalTransform, (With<Camera3d>, With<PlayerController>)>,
    hostage_q: Query<(
        &crate::studio::HostageEntity,
        &crate::studio::world_entity::EntityCollisionBounds,
        &GlobalTransform,
    )>,
    mut container_q: Query<&mut Node, With<HudStatusContainer>>,
    mut status_q: Query<
        (
            &mut Text,
            &mut TextFont,
            &mut TextColor,
            &mut TextLayout,
            &mut Visibility,
        ),
        (With<HudStatusText>, Without<HudStatusShadowText>),
    >,
    mut status_shadow_q: Query<
        (&mut Text, &mut TextFont, &mut TextLayout, &mut Visibility),
        (With<HudStatusShadowText>, Without<HudStatusText>),
    >,
) {
    let Ok(cam_tf) = camera_q.get_single() else {
        return;
    };
    let origin = cam_tf.translation();
    let dir = cam_tf.forward().as_vec3();

    let mut hit_hp: Option<f32> = None;
    let mut best_t = 1024.0f32;
    for (hostage, bounds, h_tf) in &hostage_q {
        if hostage.is_dead || hostage.health <= 0.0 {
            continue;
        }
        let pos = h_tf.translation();
        if let Some(tmin) =
            ray_aabb_hit_distance(origin, dir, pos + bounds.mins, pos + bounds.maxs, best_t)
            && tmin < best_t
        {
            best_t = tmin;
            hit_hp = Some(hostage.health);
        }
    }

    let hit_msg = hit_hp.map(|hp| format!("Hostage: Health {:.0}%", hp.round().max(1.0)));
    if let Some(msg) = hit_msg {
        let win_h = windows.get_single().map_or(768.0, Window::height);
        let status_size = HudFontResources::engine_em_size_for_height(win_h);
        for (mut txt, mut font, mut color, mut layout, mut vis) in &mut status_q {
            if **txt != msg {
                (**txt).clone_from(&msg);
            }
            if (font.font_size - status_size).abs() > f32::EPSILON {
                font.font_size = status_size;
            }
            color.0 = Color::srgba(1.0, 0.72, 0.0, 0.95);
            layout.justify = if center_id.0 {
                JustifyText::Center
            } else {
                JustifyText::Left
            };
            *vis = Visibility::Inherited;
        }
        for (mut txt, mut font, mut layout, mut vis) in &mut status_shadow_q {
            if **txt != msg {
                (**txt).clone_from(&msg);
            }
            if (font.font_size - status_size).abs() > f32::EPSILON {
                font.font_size = status_size;
            }
            layout.justify = if center_id.0 {
                JustifyText::Center
            } else {
                JustifyText::Left
            };
            *vis = Visibility::Inherited;
        }
        for mut node in &mut container_q {
            if center_id.0 {
                node.top = Val::Percent(56.0);
                node.bottom = Val::Auto;
                node.left = Val::Px(0.0);
                node.width = Val::Percent(100.0);
            } else {
                node.top = Val::Auto;
                node.bottom = Val::Px(132.0);
                node.left = Val::Px(16.0);
                node.width = Val::Auto;
            }
        }
    } else {
        for (_, _, _, _, mut vis) in &mut status_q {
            if *vis != Visibility::Hidden {
                *vis = Visibility::Hidden;
            }
        }
        for (_, _, _, mut vis) in &mut status_shadow_q {
            if *vis != Visibility::Hidden {
                *vis = Visibility::Hidden;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_localization_fallback_and_redirect() {
        let mut res = CsLocalizationResource::default();
        assert_eq!(res.tr("#Bomb_Planted"), "The bomb has been planted!");
        res.table.load_vdf_bytes(
            b"\"Cstrike_TitlesTXT_Bomb_Planted\"\t\"Bomb is planted!\"",
            false,
        );
        assert_eq!(res.tr("#Bomb_Planted"), "Bomb is planted!");
    }

    #[test]
    fn test_qfont_blitter_ignores_empty_and_non_ascii() {
        let fonts = HudFontResources::default();
        assert!(fonts.render_qfont_ascii_rgba("", [255, 180, 45]).is_none());
        assert!(
            fonts
                .render_qfont_ascii_rgba("Бомба", [255, 180, 45])
                .is_none()
        );
    }

    #[test]
    fn test_cs_game_rules_bomb_defusal_and_round_reset_fsm() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.init_resource::<BombMapParams>();
        app.insert_resource(ScenarioMapData {
            has_bomb_target: true,
            has_bomb_zone: true,
            ..Default::default()
        });
        app.init_resource::<CsGameRulesState>();
        app.init_resource::<GameSearchPaths>();
        app.init_resource::<GoldSrcAudioBank>();
        app.init_resource::<Assets<AudioSource>>();
        app.add_event::<HudPrintEvent>();
        app.add_event::<RoundResetEvent>();
        app.add_systems(Update, update_cs_game_rules_system);

        app.world_mut().spawn(PlayerController {
            team: CsTeam::CounterTerrorist,
            money: 800,
            ..Default::default()
        });

        // Tick 1 syncs map flags without terminating live round
        app.update();
        assert_eq!(
            app.world().resource::<CsGameRulesState>().rules.state,
            RoundState::RoundLive
        );

        // Defuse bomb -> immediate RoundEnd (CTs +3250, ct_score = 1, banner emitted)
        app.world_mut()
            .resource_mut::<ScenarioMapData>()
            .bomb_defused = true;
        app.update();
        let rules = &app.world().resource::<CsGameRulesState>().rules;
        assert_eq!(rules.state, RoundState::RoundEnd);
        assert_eq!(rules.ct_score, 1);

        let ct_money = app
            .world_mut()
            .query::<&PlayerController>()
            .single(app.world())
            .money;
        assert_eq!(ct_money, 4050);

        // Advance `round_timer` past 5.0s intermission -> transitions back to live round + emits RoundResetEvent
        app.world_mut()
            .resource_mut::<ScenarioMapData>()
            .bomb_defused = false;
        app.world_mut()
            .resource_mut::<CsGameRulesState>()
            .rules
            .round_timer = 0.0001;
        std::thread::sleep(std::time::Duration::from_millis(2));
        app.update();
        assert_eq!(
            app.world().resource::<CsGameRulesState>().rules.state,
            RoundState::RoundLive
        );
        let reset_count = app.world().resource::<Events<RoundResetEvent>>().len();
        assert_eq!(reset_count, 1);
    }

    #[test]
    fn test_round_end_routes_to_center_not_notify() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.init_resource::<BombMapParams>();
        app.insert_resource(ScenarioMapData {
            has_bomb_target: true,
            has_bomb_zone: true,
            ..Default::default()
        });
        app.init_resource::<CsGameRulesState>();
        app.init_resource::<GameSearchPaths>();
        app.init_resource::<GoldSrcAudioBank>();
        app.init_resource::<Assets<AudioSource>>();
        app.add_event::<HudPrintEvent>();
        app.add_event::<RoundResetEvent>();
        app.add_systems(Update, update_cs_game_rules_system);

        app.world_mut().spawn(PlayerController {
            team: CsTeam::CounterTerrorist,
            money: 800,
            ..Default::default()
        });
        app.update();

        app.world_mut()
            .resource_mut::<ScenarioMapData>()
            .bomb_defused = true;
        app.update();

        let events = app.world().resource::<Events<HudPrintEvent>>();
        let mut reader = events.get_cursor();
        let emitted: Vec<HudPrintEvent> = reader.read(events).cloned().collect();
        assert!(emitted.iter().any(|e| e.channel == HudPrintChannel::Center));
        assert!(!emitted.iter().any(|e| e.channel == HudPrintChannel::Notify));
    }

    #[test]
    fn test_client_hud_message_typewriter_and_pool_channels() {
        let mut pool = ClientHudMessagePool::default();
        pool.push(ClientHudMessageEvent {
            channel: Some(1),
            is_dhud: false,
            text: "ABCD".into(),
            x: 0.1,
            y: 0.5,
            effect: TextMessageEffect::Typewriter,
            color1: Color::srgba(0.0, 1.0, 0.0, 1.0),
            color2: Color::srgba(1.0, 1.0, 1.0, 1.0),
            fadein: 0.1,
            holdtime: 1.0,
            fadeout: 0.2,
            fxtime: 0.2,
        });

        let eval0 = pool.hud_channels[0]
            .as_ref()
            .and_then(ActiveClientTextMessage::evaluate)
            .expect("char 1 revealed at t=0");
        assert_eq!(eval0.prefix, "");
        assert_eq!(eval0.tail, "A");

        pool.tick(0.25);
        let eval2 = pool.hud_channels[0]
            .as_ref()
            .and_then(ActiveClientTextMessage::evaluate)
            .expect("3 chars revealed at t=0.25");
        assert_eq!(eval2.prefix, "AB");
        assert_eq!(eval2.tail, "C");

        // Replacing channel 1 overwrites active message cleanly
        pool.push(ClientHudMessageEvent {
            channel: Some(1),
            text: "NEW".into(),
            ..Default::default()
        });
        assert_eq!(
            pool.hud_channels[0].as_ref().map(|m| m.msg.text.as_str()),
            Some("NEW")
        );

        // DHUD pool caps at MAX_DHUD_SLOTS (8) in FIFO order
        for i in 0..10 {
            pool.push(ClientHudMessageEvent {
                channel: None,
                is_dhud: true,
                text: format!("D{i}"),
                ..Default::default()
            });
        }
        assert_eq!(pool.dhud_slots.len(), MAX_DHUD_SLOTS);
        assert_eq!(pool.dhud_slots.front().unwrap().msg.text, "D2");
        assert_eq!(pool.dhud_slots.back().unwrap().msg.text, "D9");
    }

    #[test]
    fn test_engine_font_size_matches_tracker_scheme_thresholds() {
        assert_eq!(HudFontResources::engine_font_size_for_height(480.0), 12.0);
        assert_eq!(HudFontResources::engine_font_size_for_height(600.0), 13.0);
        assert_eq!(HudFontResources::engine_font_size_for_height(768.0), 14.0);
        assert_eq!(HudFontResources::engine_font_size_for_height(1080.0), 20.0);
        assert_eq!(HudFontResources::engine_font_size_for_height(1440.0), 24.0);
    }
}
