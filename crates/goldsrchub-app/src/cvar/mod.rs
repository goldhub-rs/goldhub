//! Console Variables (`ConVar` / `CvarRegistry`) and `.cfg` parser for GoldHub Runtime.
//!
//! Designed cleanly with zero allocation during idle frames (`generation` dirty counter) so it can
//! be extracted directly into the standalone `GoldSrc.rs` engine core in Milestone 4.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;

use bevy::audio::Volume;
use bevy::prelude::*;

use crate::audio::GameSearchPaths;
use crate::combat::weapon::HudFastSwitch;
use crate::hud::radar::RadarCvarState;
use crate::hud::text_channels::{CsGameRulesState, DeveloperMode, HudCenterId, TutorState};
use crate::hud::{CrosshairCvars, CrosshairSize};
use crate::player::PlayerController;
use crate::sprite::SpriteStore;
use crate::video_settings::VideoSettings;

pub mod flags {
    pub const NONE: u32 = 0;
    pub const ARCHIVE: u32 = 1 << 0;
    pub const SERVER: u32 = 1 << 1;
    pub const CLIENT: u32 = 1 << 2;
    pub const CHEAT: u32 = 1 << 3;
}

/// Single registered console variable entry with default preservation and numeric cache.
#[derive(Debug, Clone)]
pub struct CvarEntry {
    pub name: String,
    pub default_value: String,
    pub string_value: String,
    pub float_value: f32,
    pub flags: u32,
    pub description: &'static str,
}

impl CvarEntry {
    fn new(name: &str, default_value: &str, flags: u32, description: &'static str) -> Self {
        let float_value = default_value.trim().parse::<f32>().unwrap_or(0.0);
        Self {
            name: name.to_ascii_lowercase(),
            default_value: default_value.to_string(),
            string_value: default_value.to_string(),
            float_value,
            flags,
            description,
        }
    }

    #[inline]
    pub fn as_bool(&self) -> bool {
        self.float_value != 0.0
            || self.string_value.eq_ignore_ascii_case("true")
            || self.string_value.eq_ignore_ascii_case("yes")
    }
}

/// Central console variable registry synchronized to engine/game subsystems only on mutation.
#[derive(Resource, Debug)]
pub struct CvarRegistry {
    pub entries: BTreeMap<String, CvarEntry>,
    pub generation: u64,
    pub synced_generation: u64,
}

impl Default for CvarRegistry {
    fn default() -> Self {
        let mut reg = Self {
            entries: BTreeMap::new(),
            generation: 1,
            synced_generation: 0,
        };
        reg.register_defaults();
        reg
    }
}

impl CvarRegistry {
    pub fn register(
        &mut self,
        name: &str,
        default_value: &str,
        flags: u32,
        description: &'static str,
    ) {
        let key = name.to_ascii_lowercase();
        self.entries
            .entry(key.clone())
            .or_insert_with(|| CvarEntry::new(&key, default_value, flags, description));
    }

    #[allow(clippy::too_many_lines)]
    fn register_defaults(&mut self) {
        const DEFAULTS: &[(&str, &str, u32, &str)] = &[
            // Server / Physics (`goldsrc-engine-physics` MoveVars parity)
            ("sv_gravity", "800", flags::SERVER, "World gravity"),
            ("sv_accelerate", "5", flags::SERVER, "Ground acceleration"),
            ("sv_airaccelerate", "10", flags::SERVER, "Air acceleration"),
            ("sv_maxspeed", "320", flags::SERVER, "Max player speed"),
            ("sv_stepsize", "18", flags::SERVER, "Max stair step height"),
            (
                "sv_stopspeed",
                "75",
                flags::SERVER,
                "Ground friction stop speed threshold",
            ),
            ("sv_friction", "4", flags::SERVER, "World ground friction"),
            (
                "sv_edgefriction",
                "2",
                flags::SERVER,
                "Edge slowdown multiplier",
            ),
            (
                "sv_maxvelocity",
                "2000",
                flags::SERVER,
                "Absolute velocity clamp per axis",
            ),
            (
                "sv_enablebunnyhopping",
                "0",
                flags::SERVER,
                "Disable bunnyhop speed cap when 1",
            ),
            // Counter-Strike 1.6 Game Rules (`mp_*`)
            (
                "mp_roundtime",
                "1.75",
                flags::SERVER,
                "Round time in minutes",
            ),
            (
                "mp_freezetime",
                "0",
                flags::SERVER,
                "Round start freeze duration in seconds",
            ),
            (
                "mp_buytime",
                "1.5",
                flags::SERVER,
                "Buy window duration in minutes",
            ),
            (
                "mp_c4timer",
                "45",
                flags::SERVER,
                "C4 detonation timer in seconds",
            ),
            (
                "mp_friendlyfire",
                "0",
                flags::SERVER,
                "Allow friendly fire damage",
            ),
            (
                "mp_startmoney",
                "16000",
                flags::SERVER,
                "Starting cash balance",
            ),
            // Client / HUD / Audio / Rendering
            (
                "cl_crosshair_size",
                "auto",
                flags::CLIENT | flags::ARCHIVE,
                "Crosshair size (auto, small, medium, large)",
            ),
            (
                "cl_crosshair_color",
                "50 250 50",
                flags::CLIENT | flags::ARCHIVE,
                "Crosshair RGB color",
            ),
            (
                "cl_crosshair_translucent",
                "1",
                flags::CLIENT | flags::ARCHIVE,
                "Translucent crosshair alpha",
            ),
            (
                "cl_dynamiccrosshair",
                "1",
                flags::CLIENT | flags::ARCHIVE,
                "Expand crosshair dynamically on movement/fire",
            ),
            (
                "cl_radartype",
                "0",
                flags::CLIENT | flags::ARCHIVE,
                "0 = translucent additive radar, 1 = opaque radar",
            ),
            (
                "cl_righthand",
                "1",
                flags::CLIENT | flags::ARCHIVE,
                "1 = right-handed viewmodels, 0 = left-handed viewmodels",
            ),
            (
                "m_rawinput",
                "1",
                flags::CLIENT | flags::ARCHIVE,
                "Use raw mouse input",
            ),
            (
                "m_filter",
                "0",
                flags::CLIENT | flags::ARCHIVE,
                "Mouse movement smoothing filter",
            ),
            (
                "mp3volume",
                "0.6",
                flags::CLIENT | flags::ARCHIVE,
                "Menu and ambient music volume (0.0 - 1.0)",
            ),
            (
                "gamma",
                "1.8",
                flags::CLIENT | flags::ARCHIVE,
                "Display gamma brightness",
            ),
            (
                "hostname",
                "Counter-Strike 1.6 Server",
                flags::SERVER | flags::ARCHIVE,
                "Server display hostname",
            ),
            (
                "sv_lan",
                "0",
                flags::SERVER,
                "Restrict server to local area network",
            ),
            (
                "maxplayers",
                "16",
                flags::SERVER,
                "Maximum player slots on listen server",
            ),
            (
                "hud_centerid",
                "0",
                flags::CLIENT | flags::ARCHIVE,
                "Center target StatusText under crosshair",
            ),
            (
                "hud_fastswitch",
                "0",
                flags::CLIENT | flags::ARCHIVE,
                "Instant weapon switch on slot keys",
            ),
            (
                "tutor_enable",
                "1",
                flags::CLIENT | flags::ARCHIVE,
                "Enable CS 1.6 green Tutor hints",
            ),
            (
                "sensitivity",
                "2.0",
                flags::CLIENT | flags::ARCHIVE,
                "Mouse look sensitivity",
            ),
            (
                "volume",
                "0.8",
                flags::CLIENT | flags::ARCHIVE,
                "Master audio volume (0.0 - 2.0)",
            ),
            (
                "developer",
                "0",
                flags::CLIENT,
                "Enable developer notify logs and F8 overlay",
            ),
            (
                "r_wateralpha",
                "0.65",
                flags::CLIENT | flags::ARCHIVE,
                "Water surface alpha transparency",
            ),
            (
                "r_decal_corner_wrap",
                "1",
                flags::CLIENT | flags::ARCHIVE,
                "Wrap bullet decals cleanly across corners",
            ),
            (
                "r_decal_corner_dist",
                "3.5",
                flags::CLIENT | flags::ARCHIVE,
                "Max orthogonal distance for corner decal projection",
            ),
            (
                "gamma",
                "1.0",
                flags::CLIENT | flags::ARCHIVE,
                "Viewport gamma curve",
            ),
            (
                "brightness",
                "1.0",
                flags::CLIENT | flags::ARCHIVE,
                "Viewport brightness",
            ),
        ];
        for &(name, default_val, fl, desc) in DEFAULTS {
            self.register(name, default_val, fl, desc);
        }
    }

    #[must_use]
    pub fn get(&self, name: &str) -> Option<&CvarEntry> {
        self.entries.get(&name.to_ascii_lowercase())
    }

    #[must_use]
    pub fn get_f32(&self, name: &str) -> Option<f32> {
        self.get(name).map(|e| e.float_value)
    }

    #[must_use]
    pub fn get_bool(&self, name: &str) -> Option<bool> {
        self.get(name).map(CvarEntry::as_bool)
    }

    #[must_use]
    pub fn get_str(&self, name: &str) -> Option<&str> {
        self.get(name).map(|e| e.string_value.as_str())
    }

    /// Updates an existing CVar value and bumps `generation`. Returns `false` if unknown.
    pub fn set(&mut self, name: &str, value: &str) -> bool {
        let key = name.to_ascii_lowercase();
        let trimmed = trim_cfg_quotes(value.trim());
        if let Some(entry) = self.entries.get_mut(&key) {
            if entry.string_value != trimmed {
                entry.string_value = trimmed.to_string();
                entry.float_value = trimmed.parse::<f32>().unwrap_or(entry.float_value);
                self.generation = self.generation.wrapping_add(1);
            }
            true
        } else {
            false
        }
    }

    /// Parses `.cfg` script contents, applying known CVars and returning non-CVar lines.
    pub fn apply_cfg_str(&mut self, content: &str) -> Vec<String> {
        let mut leftover_cmds = Vec::new();
        for raw_line in content.lines() {
            let line = strip_cfg_comment(raw_line).trim();
            if line.is_empty() {
                continue;
            }
            for stmt in split_cfg_statements(line) {
                let stmt = stmt.trim();
                if stmt.is_empty() {
                    continue;
                }
                let Some((head, rest)) = split_first_token(stmt) else {
                    continue;
                };
                if let Some(val) = rest {
                    let clean_val = trim_cfg_quotes(val.trim());
                    if !self.set(head, clean_val) {
                        leftover_cmds.push(stmt.to_string());
                    }
                } else {
                    leftover_cmds.push(stmt.to_string());
                }
            }
        }
        leftover_cmds
    }

    /// Formats all `ARCHIVE` CVars into GoldSrc-compatible `config.cfg` lines.
    #[must_use]
    pub fn format_archive_cfg(&self) -> String {
        let mut out = String::from("// Auto-generated by GoldHub ConVar system\n");
        for entry in self.entries.values() {
            if (entry.flags & flags::ARCHIVE) != 0 {
                let _ = writeln!(out, "{} \"{}\"", entry.name, entry.string_value);
            }
        }
        out
    }

    /// Lists CVars matching an optional lowercase prefix filter.
    #[must_use]
    pub fn matching<'a>(&'a self, prefix: &str) -> Vec<&'a CvarEntry> {
        let p = prefix.trim().to_ascii_lowercase();
        self.entries
            .values()
            .filter(|e| p.is_empty() || e.name.starts_with(&p))
            .collect()
    }
}

fn strip_cfg_comment(line: &str) -> &str {
    let mut in_quotes = false;
    let bytes = line.as_bytes();
    let mut i = 0;
    while i + 1 < bytes.len() {
        if bytes[i] == b'"' {
            in_quotes = !in_quotes;
        } else if !in_quotes && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            return &line[..i];
        }
        i += 1;
    }
    line
}

fn split_cfg_statements(line: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut in_quotes = false;
    let mut start = 0;
    for (idx, ch) in line.char_indices() {
        match ch {
            '"' => in_quotes = !in_quotes,
            ';' if !in_quotes => {
                parts.push(&line[start..idx]);
                start = idx + 1;
            }
            _ => {}
        }
    }
    parts.push(&line[start..]);
    parts
}

fn split_first_token(stmt: &str) -> Option<(&str, Option<&str>)> {
    let trimmed = stmt.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(after_open) = trimmed.strip_prefix('"')
        && let Some(end_q) = after_open.find('"')
    {
        let head = &after_open[..end_q];
        let rest = after_open[end_q + 1..].trim();
        return Some((head, (!rest.is_empty()).then_some(rest)));
    }
    trimmed
        .find(char::is_whitespace)
        .map_or(Some((trimmed, None)), |idx| {
            let head = &trimmed[..idx];
            let rest = trimmed[idx..].trim();
            Some((head, (!rest.is_empty()).then_some(rest)))
        })
}

fn trim_cfg_quotes(val: &str) -> &str {
    if val.len() >= 2 && val.starts_with('"') && val.ends_with('"') {
        &val[1..val.len() - 1]
    } else {
        val
    }
}

/// Sanitizes a user/console-supplied relative path, rejecting NUL bytes,
/// leading `/` or `\`, Windows drive prefixes, and `..` traversal components.
#[must_use]
pub fn sanitize_relative_path(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return None;
    }
    if trimmed.starts_with('/') || trimmed.starts_with('\\') {
        return None;
    }
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return None;
    }
    let mut out = PathBuf::new();
    for seg in trimmed.split(['/', '\\']) {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return None;
        }
        out.push(seg);
    }
    if out.as_os_str().is_empty() {
        return None;
    }
    if out.is_absolute()
        || out.components().any(|c| {
            matches!(
                c,
                std::path::Component::ParentDir
                    | std::path::Component::RootDir
                    | std::path::Component::Prefix(_)
            )
        })
    {
        return None;
    }
    Some(out)
}

/// Resolves a `.cfg` path inside `GameSearchPaths` or local workspace fallback.
pub fn resolve_cfg_path(filename: &str, search_paths: &GameSearchPaths) -> Option<PathBuf> {
    let safe_rel = sanitize_relative_path(filename)?;
    let safe_str = safe_rel.to_string_lossy();
    crate::sprite::resolve_file_path(&safe_str, search_paths)
        .or_else(|| safe_rel.exists().then_some(safe_rel))
}

/// Loads `config.cfg` and `autoexec.cfg` at Startup so saved user preferences apply immediately.
fn load_startup_cfgs_system(
    search_paths: Option<Res<GameSearchPaths>>,
    mut cvars: ResMut<CvarRegistry>,
) {
    let Some(paths) = search_paths else {
        return;
    };
    for cfg in ["config.cfg", "autoexec.cfg"] {
        if let Some(path) = resolve_cfg_path(cfg, &paths)
            && let Ok(content) = fs::read_to_string(&path)
        {
            let _ = cvars.apply_cfg_str(&content);
            tracing::info!(path = %path.display(), "Loaded ConVar configuration file");
        }
    }
}

/// Parses `"R G B"` GoldSrc crosshair colors into a Bevy `Color`.
#[must_use]
pub fn parse_rgb_cvar(raw: &str, alpha: f32) -> Option<Color> {
    let mut nums = raw.split_whitespace().filter_map(|t| t.parse::<f32>().ok());
    let r = (nums.next()? / 255.0).clamp(0.0, 1.0);
    let g = (nums.next()? / 255.0).clamp(0.0, 1.0);
    let b = (nums.next()? / 255.0).clamp(0.0, 1.0);
    Some(Color::srgba(r, g, b, alpha))
}

fn sync_player_physics_cvars(cvars: &CvarRegistry, player_q: &mut Query<&mut PlayerController>) {
    for mut player in player_q {
        if let Some(sens) = cvars.get_f32("sensitivity") {
            player.mouse_sensitivity = (sens * 0.001).clamp(0.0001, 0.02);
        }
        if let Some(g) = cvars.get_f32("sv_gravity") {
            player.sim.vars.gravity = g;
        }
        if let Some(acc) = cvars.get_f32("sv_accelerate") {
            player.sim.vars.accelerate = acc;
        }
        if let Some(aacc) = cvars.get_f32("sv_airaccelerate") {
            player.sim.vars.airaccelerate = aacc;
        }
        if let Some(ms) = cvars.get_f32("sv_maxspeed") {
            player.sim.vars.maxspeed = ms;
        }
        if let Some(ss) = cvars.get_f32("sv_stepsize") {
            player.sim.vars.stepsize = ss;
        }
        if let Some(st) = cvars.get_f32("sv_stopspeed") {
            player.sim.vars.stopspeed = st;
        }
        if let Some(fr) = cvars.get_f32("sv_friction") {
            player.sim.vars.friction = fr;
        }
        if let Some(ef) = cvars.get_f32("sv_edgefriction") {
            player.sim.vars.edgefriction = ef;
        }
        if let Some(mv) = cvars.get_f32("sv_maxvelocity") {
            player.sim.vars.maxvelocity = mv;
        }
        if let Some(bh) = cvars.get_bool("sv_enablebunnyhopping") {
            player.sim.vars.enable_bunnyhopping = bh;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn sync_cvars_to_subsystems_system(
    mut cvars: ResMut<CvarRegistry>,
    mut dev_mode: Option<ResMut<DeveloperMode>>,
    mut fast_switch: Option<ResMut<HudFastSwitch>>,
    mut center_id: Option<ResMut<HudCenterId>>,
    mut tutor: Option<ResMut<TutorState>>,
    mut radar_cvar: Option<ResMut<RadarCvarState>>,
    mut crosshair: Option<ResMut<CrosshairCvars>>,
    mut sprite_store: Option<ResMut<SpriteStore>>,
    mut video: Option<ResMut<VideoSettings>>,
    mut rules_state: Option<ResMut<CsGameRulesState>>,
    mut global_volume: Option<ResMut<GlobalVolume>>,
    mut player_q: Query<&mut PlayerController>,
) {
    if cvars.synced_generation == cvars.generation {
        return;
    }
    cvars.synced_generation = cvars.generation;

    if let (Some(ref mut dev), Some(v)) = (dev_mode.as_deref_mut(), cvars.get_bool("developer")) {
        dev.0 = v;
    }
    if let (Some(ref mut fs), Some(v)) =
        (fast_switch.as_deref_mut(), cvars.get_bool("hud_fastswitch"))
    {
        fs.0 = v;
    }
    if let (Some(ref mut cid), Some(v)) = (center_id.as_deref_mut(), cvars.get_bool("hud_centerid"))
    {
        cid.0 = v;
    }
    if let (Some(ref mut tut), Some(v)) = (tutor.as_deref_mut(), cvars.get_bool("tutor_enable")) {
        tut.enabled = v;
    }
    if let (Some(ref mut rad), Some(v)) =
        (radar_cvar.as_deref_mut(), cvars.get_bool("cl_radartype"))
    {
        rad.opaque = v;
    }
    if let Some(ref mut ch) = crosshair.as_deref_mut() {
        if let Some(s) = cvars.get_str("cl_crosshair_size") {
            ch.size = match s.trim().to_ascii_lowercase().as_str() {
                "1" | "small" => CrosshairSize::Small,
                "2" | "medium" => CrosshairSize::Medium,
                "3" | "large" => CrosshairSize::Large,
                _ => CrosshairSize::Auto,
            };
        }
        if let Some(tr) = cvars.get_bool("cl_crosshair_translucent") {
            ch.translucent = tr;
        }
        if let Some(raw_col) = cvars.get_str("cl_crosshair_color")
            && let Some(parsed) = parse_rgb_cvar(raw_col, 200.0 / 255.0)
        {
            ch.color = parsed;
        }
    }
    if let Some(ref mut st) = sprite_store.as_deref_mut() {
        if let Some(wrap) = cvars.get_bool("r_decal_corner_wrap") {
            st.corner_wrap_enabled = wrap;
        }
        if let Some(dist) = cvars.get_f32("r_decal_corner_dist") {
            st.corner_wrap_dist = dist.clamp(0.5, 16.0);
        }
    }
    if let Some(ref mut vid) = video.as_deref_mut() {
        if let Some(wa) = cvars.get_f32("r_wateralpha") {
            vid.water_alpha = wa.clamp(0.1, 1.0);
        }
        if let Some(g) = cvars.get_f32("gamma") {
            vid.gamma = g.clamp(0.5, 3.5);
        }
        if let Some(b) = cvars.get_f32("brightness") {
            vid.brightness = b.clamp(0.5, 2.5);
        }
    }
    if let Some(ref mut rs) = rules_state.as_deref_mut() {
        if let Some(rt) = cvars.get_f32("mp_roundtime") {
            rs.rules.round_time_limit = (rt * 60.0).clamp(30.0, 540.0);
        }
        if let Some(ft) = cvars.get_f32("mp_freezetime") {
            rs.rules.freeze_time = ft.clamp(0.0, 60.0);
        }
        if let Some(bt) = cvars.get_f32("mp_buytime") {
            rs.rules.buy_time = (bt * 60.0).clamp(5.0, 600.0);
        }
        if let Some(ff) = cvars.get_bool("mp_friendlyfire") {
            rs.rules.friendly_fire = ff;
        }
    }
    if let (Some(ref mut gv), Some(vol)) = (global_volume.as_deref_mut(), cvars.get_f32("volume")) {
        gv.volume = Volume::new(vol.clamp(0.0, 2.0));
    }

    sync_player_physics_cvars(&cvars, &mut player_q);
}

/// Registers `CvarRegistry`, loads `.cfg` files on startup, and syncs updated CVars zero-cost.
pub struct CvarPlugin;

impl Plugin for CvarPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CvarRegistry>();
        app.add_systems(Startup, load_startup_cfgs_system);
        app.add_systems(Update, sync_cvars_to_subsystems_system);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cvar_registry_parse_cfg_and_archive_roundtrip() {
        let mut reg = CvarRegistry::default();
        assert_eq!(reg.get_f32("sv_gravity"), Some(800.0));

        let cfg = r#"
            // User CS 1.6 config
            sv_gravity 250; sensitivity "3.5"
            cl_crosshair_color "255 0 0"
            cl_radartype "1"
            bind "w" "+forward"
        "#;
        let leftover = reg.apply_cfg_str(cfg);
        assert_eq!(leftover, vec!["bind \"w\" \"+forward\""]);
        assert_eq!(reg.get_f32("sv_gravity"), Some(250.0));
        assert_eq!(reg.get_f32("sensitivity"), Some(3.5));
        assert_eq!(reg.get_str("cl_crosshair_color"), Some("255 0 0"));
        assert_eq!(reg.get_bool("cl_radartype"), Some(true));

        let saved = reg.format_archive_cfg();
        assert!(saved.contains("cl_radartype \"1\""));
        assert!(saved.contains("sensitivity \"3.5\""));
        // Server non-archive cvar must not be written into config.cfg
        assert!(!saved.contains("sv_gravity"));
    }

    #[test]
    fn test_parse_rgb_cvar_color() {
        let c = parse_rgb_cvar("255 128 0", 0.5).unwrap().to_srgba();
        assert!((c.red - 1.0).abs() < 1e-3);
        assert!((c.green - 128.0 / 255.0).abs() < 1e-3);
        assert!(c.blue.abs() < 1e-3);
        assert!((c.alpha - 0.5).abs() < 1e-3);
    }
}
