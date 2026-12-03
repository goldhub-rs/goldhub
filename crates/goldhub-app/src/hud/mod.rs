//! Classic Counter-Strike 1.6 HUD (Health, Armor, Ammo, Timer, DrawWList Weapon Menu, and Dynamic Crosshair).

use bevy::asset::load_internal_asset;
use bevy::prelude::*;
use bevy::render::render_asset::RenderAssetUsages;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use goldhub_formats::codecs::AssetDecoder;
use goldhub_formats::codecs::legacy::{SpriteData, SpriteDecoder};
use goldhub_game_cstrike::AmmoCaliber;
use std::collections::HashMap;
use std::fs;

use crate::audio::GameSearchPaths;
use crate::combat::recoil::PlayerRecoil;
use crate::combat::weapon::{
    ActiveWeaponState, PendingWeaponSelection, PlantedC4, PlayerWeaponInventory, WeaponId,
    get_weapon_def,
};
use crate::player::{CameraControlMode, CameraPerspective, PlayerController};
use crate::sprite::resolve_file_path;

pub mod radar;
pub mod text_channels;

mod additive_material {
    #![allow(dead_code)]
    use bevy::prelude::*;
    use bevy::render::render_resource::{
        AsBindGroup, BlendComponent, BlendFactor, BlendOperation, BlendState,
        RenderPipelineDescriptor, ShaderRef, ShaderType,
    };
    use bevy::ui::UiMaterialKey;

    pub const HUD_ADDITIVE_SHADER_HANDLE: Handle<Shader> =
        Handle::weak_from_u128(0x0090_1d52_cb59_0002_dead_beef_0002);

    #[derive(ShaderType, Debug, Clone, Copy, Default)]
    pub struct HudAdditiveUniform {
        pub color: LinearRgba,
        pub uv_rect: Vec4,
    }

    /// Classic CS 1.6 `SPR_ADDITIVE` (`GL_SRC_ALPHA, GL_ONE`) UI material for `640hud*.spr` sprites.
    #[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
    pub struct HudAdditiveMaterial {
        #[uniform(0)]
        pub uniform: HudAdditiveUniform,
        #[texture(1)]
        #[sampler(2)]
        pub texture: Handle<Image>,
    }

    impl HudAdditiveMaterial {
        #[must_use]
        pub fn new(texture: Handle<Image>, color: Color) -> Self {
            Self {
                uniform: HudAdditiveUniform {
                    color: LinearRgba::from(color),
                    uv_rect: Vec4::new(0.0, 0.0, 1.0, 1.0),
                },
                texture,
            }
        }
    }

    impl UiMaterial for HudAdditiveMaterial {
        fn fragment_shader() -> ShaderRef {
            HUD_ADDITIVE_SHADER_HANDLE.into()
        }

        fn specialize(descriptor: &mut RenderPipelineDescriptor, _key: UiMaterialKey<Self>) {
            if let Some(fragment) = descriptor.fragment.as_mut()
                && let Some(Some(target)) = fragment.targets.first_mut()
            {
                target.blend = Some(BlendState {
                    color: BlendComponent {
                        src_factor: BlendFactor::SrcAlpha,
                        dst_factor: BlendFactor::One,
                        operation: BlendOperation::Add,
                    },
                    alpha: BlendComponent {
                        src_factor: BlendFactor::Zero,
                        dst_factor: BlendFactor::One,
                        operation: BlendOperation::Add,
                    },
                });
            }
        }
    }
}

pub use additive_material::{HUD_ADDITIVE_SHADER_HANDLE, HudAdditiveMaterial};

/// Classic CS 1.6 semi-transparent additive-feel glowing amber HUD tint (`RGB_YELLOWISH = 255, 160, 0`).
const CS_HUD_AMBER: Color = Color::srgba(1.0, 160.0 / 255.0, 0.0, 0.62);
const CS_HUD_RED: Color = Color::srgba(1.0, 16.0 / 255.0, 16.0 / 255.0, 0.90);
const CS_HUD_GREEN: Color = Color::srgba(0.0, 160.0 / 255.0, 0.0, 0.90);
const CS_HUD_C4_GREEN: Color = Color::srgba(0.0, 165.0 / 255.0, 0.0, 0.82);
const CS_HUD_BARTIME_ORANGE: Color = Color::srgb(1.0, 140.0 / 255.0, 0.0);
const MAX_CARDS_PER_COL: usize = 6;
const FLASHLIGHT_SPRITE_WIDTH: f32 = 32.0;
const FLASHLIGHT_CASING_WIDTH: f32 = 30.0;

#[inline]
fn set_additive_mat(
    mats: &mut Assets<HudAdditiveMaterial>,
    handle: &Handle<HudAdditiveMaterial>,
    texture: Option<&Handle<Image>>,
    color: Option<Color>,
    uv_rect: Option<Vec4>,
) {
    if let Some(mat) = mats.get_mut(handle) {
        if let Some(tex) = texture
            && mat.texture != *tex
        {
            mat.texture = tex.clone();
        }
        if let Some(col) = color {
            let lin = LinearRgba::from(col);
            if mat.uniform.color != lin {
                mat.uniform.color = lin;
            }
        }
        if let Some(uv) = uv_rect
            && mat.uniform.uv_rect != uv
        {
            mat.uniform.uv_rect = uv;
        }
    }
}

/// Event fired to append a killfeed entry (`CHudDeathNotice` parity).
#[derive(Event, Debug, Clone)]
pub struct DeathNoticeEvent {
    pub killer: String,
    pub killer_team: goldhub_game_cstrike::CsTeam,
    pub victim: String,
    pub victim_team: goldhub_game_cstrike::CsTeam,
    pub weapon: String,
    pub headshot: bool,
}

#[derive(Debug, Clone)]
pub struct DeathNoticeEntry {
    pub text: String,
    pub color: Color,
    pub lifetime: f32,
}

#[derive(Resource, Default)]
pub struct HudDeathNoticePool {
    pub entries: Vec<DeathNoticeEntry>,
}

#[derive(Component)]
pub struct HudDeathNoticeRow(pub usize);

#[derive(Component)]
pub struct HudScoreboardRoot;

#[derive(Component)]
pub struct HudScoreboardBody;

#[derive(Component)]
pub struct HudNvgOverlay;

/// Triggered on `#Not_Enough_Money` (`CHudMoney::BlinkAcct` parity).
#[derive(Resource, Default, Debug)]
pub struct HudBlinkAcct {
    pub timer: f32,
}

/// Event fired when player acquires weapons, ammo, armor, or defusal equipment (`CHudHistoryResource` parity).
#[derive(Event, Debug, Clone)]
pub struct ItemPickupEvent {
    pub weapon_id: Option<WeaponId>,
    pub ammo_caliber: Option<AmmoCaliber>,
    pub is_defuser: bool,
    pub is_kevlar: bool,
}

#[derive(Debug, Clone)]
pub struct PickupHistoryEntry {
    pub weapon_id: Option<WeaponId>,
    pub image: Handle<Image>,
    pub size: Vec2,
    pub lifetime: f32,
}

#[derive(Resource, Default)]
pub struct HudHistoryResource {
    pub entries: Vec<PickupHistoryEntry>,
}

#[derive(Component)]
pub struct HudPickupHistoryRoot;

#[derive(Component)]
pub struct HudPickupSlot(pub usize);

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        if app.world().contains_resource::<Assets<Shader>>() {
            load_internal_asset!(
                app,
                HUD_ADDITIVE_SHADER_HANDLE,
                "hud_additive.wgsl",
                Shader::from_wgsl
            );
            app.add_plugins(UiMaterialPlugin::<HudAdditiveMaterial>::default());
        } else {
            app.insert_resource(Assets::<HudAdditiveMaterial>::default());
        }
        app.init_resource::<text_channels::DeveloperMode>();
        app.init_resource::<text_channels::ConsoleOverlayState>();
        app.init_resource::<text_channels::HudFeedState>();
        app.init_resource::<text_channels::CsGameRulesState>();
        app.init_resource::<text_channels::HudCenterId>();
        app.init_resource::<text_channels::TutorState>();
        app.init_resource::<text_channels::ClientHudMessagePool>();
        app.init_resource::<crate::combat::BuyMenuState>();
        app.init_resource::<HudHistoryResource>();
        app.init_resource::<HudDeathNoticePool>();
        app.init_resource::<HudBlinkAcct>();
        app.init_resource::<CrosshairCvars>();
        app.init_resource::<CrosshairDynamicState>();
        app.add_event::<text_channels::HudPrintEvent>();
        app.add_event::<text_channels::ClientHudMessageEvent>();
        app.add_event::<ItemPickupEvent>();
        app.add_event::<DeathNoticeEvent>();
        app.add_plugins(radar::CsRadarPlugin);
        app.add_systems(Startup, setup_cs_hud);
        app.add_systems(
            Update,
            (
                text_channels::update_cs_game_rules_system
                    .after(crate::combat::weapon::update_planted_c4_system),
                text_channels::process_hud_print_events_system
                    .after(text_channels::update_cs_game_rules_system),
                text_channels::update_client_hud_messages_system,
                text_channels::update_console_and_dev_hud_system,
                text_channels::update_buy_menu_system,
                text_channels::update_hud_target_status_system,
                text_channels::update_hud_tutor_system,
                update_hud_health_armor_system,
                update_hud_ammo_system,
                update_hud_flashlight_system,
                update_hud_money_system,
                update_hud_scenario_system,
                update_hud_timer_system.after(text_channels::update_cs_game_rules_system),
                update_hud_weapon_menu_system,
                update_hud_bartime_and_flash_system,
                update_hud_pickup_history_system,
                update_hud_death_notice_system,
                update_hud_scoreboard_system,
                update_hud_nightvision_system,
                update_dynamic_crosshair_system,
            ),
        );
    }
}

/// Preloaded weapon selection sprite handles `(unselected, selected, width, height)`.
#[derive(Clone)]
pub struct HudWeaponCardImages {
    pub normal: Handle<Image>,
    pub selected: Handle<Image>,
    pub width: u32,
    pub height: u32,
}

/// Canonical CS 1.6 left mid-screen `CHudStatusIcons` slots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StatusIconKind {
    BuyZone,
    C4,
    Defuser,
    Rescue,
    Escape,
    VipSafety,
}

/// Authentic CS 1.6 sliced sprite glyph mask atlas from `sprites/640hud*.spr` & `sniper_scope.spr`.
#[derive(Resource, Clone)]
pub struct HudAtlas {
    pub digits: [Handle<Image>; 10],
    pub divider: Handle<Image>,
    pub cross: Handle<Image>,
    pub suit_full: Handle<Image>,
    pub suit_empty: Handle<Image>,
    pub suithelmet_full: Handle<Image>,
    pub suithelmet_empty: Handle<Image>,
    pub flash_empty: Handle<Image>,
    pub flash_full: Handle<Image>,
    pub flash_beam: Handle<Image>,
    pub dollar: Handle<Image>,
    pub minus: Handle<Image>,
    pub plus: Handle<Image>,
    pub c4_icon: Handle<Image>,
    pub defuser_icon: Handle<Image>,
    pub buyzone_icon: Handle<Image>,
    pub rescue_icon: Handle<Image>,
    pub escape_icon: Handle<Image>,
    pub vipsafety_icon: Handle<Image>,
    pub stopwatch: Handle<Image>,
    pub buckets: [Handle<Image>; 5],
    pub selection_frame: Option<Handle<Image>>,
    pub sniper_scope: Option<Handle<Image>>,
    pub scope_bezel: Handle<Image>,
    pub ammo_icons: HashMap<AmmoCaliber, Handle<Image>>,
    pub weapon_cards: HashMap<WeaponId, HudWeaponCardImages>,
}

#[derive(Component)]
pub struct HudFlashlightRoot;

#[derive(Component)]
pub struct HudFlashlightCasing;

#[derive(Component)]
pub struct HudFlashlightFull;

#[derive(Component)]
pub struct HudFlashlightBeam;

#[derive(Component)]
pub struct HudMoneyRoot;

#[derive(Component)]
pub struct HudMoneyDollar;

#[derive(Component)]
pub struct HudMoneyDigit(pub usize);

#[derive(Component)]
pub struct HudMoneyDeltaRoot;

#[derive(Component)]
pub struct HudMoneyDeltaSign;

#[derive(Component)]
pub struct HudMoneyDeltaDigit(pub usize);

#[derive(Component)]
pub struct HudStatusIcon(pub StatusIconKind);

#[derive(Component)]
pub struct HudSniperScopeRoot;

#[derive(Component)]
pub struct HudTimerDigit(pub usize);

#[derive(Component)]
pub struct HudTimerColonDot;

#[derive(Component)]
pub struct HudTimerStopwatch;

#[derive(Component)]
pub struct HudWeaponMenuRoot;

#[derive(Component)]
pub struct HudWeaponBucketIcon(pub u8);

#[derive(Component)]
pub struct HudSlotInactiveContainer(pub u8);

#[derive(Component)]
pub struct HudSlotActiveContainer(pub u8);

#[derive(Component)]
pub struct HudSlotInactiveBox(pub u8, pub usize);

#[derive(Component)]
pub struct HudSlotCard(pub u8, pub usize);

#[derive(Component)]
pub struct HudSlotCardSprite(pub u8, pub usize);

#[derive(Component)]
pub struct HudSlotCardSelection(pub u8, pub usize);

#[derive(Component)]
pub struct HudSlotCardAmmoTrack(pub u8, pub usize);

#[derive(Component)]
pub struct HudSlotCardAmmoFill(pub u8, pub usize);

#[derive(Component)]
pub struct HudHealthCrossIcon;

#[derive(Component)]
pub struct HudArmorSuitEmpty;

#[derive(Component)]
pub struct HudArmorSuitFull;

#[derive(Component)]
pub struct HudHealthDigit(pub usize);

#[derive(Component)]
pub struct HudArmorDigit(pub usize);

#[derive(Component)]
pub struct HudClipDigit(pub usize);

#[derive(Component)]
pub struct HudAmmoDivider;

#[derive(Component)]
pub struct HudReserveDigit(pub usize);

#[derive(Component)]
pub struct HudAmmoCaliberIcon;

#[derive(Component)]
pub struct HudAmmoRoot;

#[derive(Component)]
pub struct HudBarTimeRoot;

#[derive(Component)]
pub struct HudBarTimeFill;

#[derive(Component)]
pub struct HudCenterMessage;

#[derive(Component)]
pub struct HudCenterMessageOutline;

#[derive(Component)]
pub struct HudFlashOverlay;

#[derive(Component)]
pub struct CrosshairTop;

#[derive(Component)]
pub struct CrosshairBottom;

#[derive(Component)]
pub struct CrosshairLeft;

#[derive(Component)]
pub struct CrosshairRight;

#[derive(Component)]
pub struct CrosshairRoot;

const CROSSHAIR_LINE_LEN: f32 = 9.0;
const CROSSHAIR_LINE_THICK: f32 = 1.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CrosshairSize {
    #[default]
    Auto,
    Small,
    Medium,
    Large,
}

/// CS 1.6 crosshair console variables (`cl_crosshair_size`, `cl_crosshair_color`, `cl_crosshair_translucent`).
#[derive(Resource, Debug, Clone)]
pub struct CrosshairCvars {
    pub size: CrosshairSize,
    pub color: Color,
    pub translucent: bool,
}

impl Default for CrosshairCvars {
    fn default() -> Self {
        Self {
            size: CrosshairSize::Auto,
            color: Color::srgba(50.0 / 255.0, 250.0 / 255.0, 50.0 / 255.0, 200.0 / 255.0),
            translucent: true,
        }
    }
}

/// CS 1.6 100Hz dynamic crosshair expansion/decay state (`Distances[30][2]` parity).
#[derive(Resource, Default, Debug)]
pub struct CrosshairDynamicState {
    pub distance: f32,
    pub last_clip: i32,
    pub last_weapon: Option<WeaponId>,
    pub accum_dt: f32,
}

#[inline]
fn digit_at_and_visible(
    value: usize,
    idx: usize,
    total_digits: usize,
    draw_zero: bool,
) -> (usize, bool) {
    let divisor = 10usize.pow((total_digits - 1 - idx) as u32);
    let digit = (value / divisor) % 10;
    let is_last = idx + 1 == total_digits;
    let visible = value >= divisor || (is_last && draw_zero);
    (digit, visible)
}

fn extract_sub_image(source: &[u8], src_width: u32, x: u32, y: u32, w: u32, h: u32) -> Image {
    let mut data = Vec::with_capacity((w * h * 4) as usize);
    for row in 0..h {
        let src_row = y + row;
        let start = ((src_row * src_width + x) * 4) as usize;
        let end = start + (w * 4) as usize;
        if end <= source.len() {
            data.extend_from_slice(&source[start..end]);
        } else {
            data.extend(std::iter::repeat_n(0, (w * 4) as usize));
        }
    }
    Image::new(
        Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    )
}

/// Converts a GoldSrc additive HUD sprite frame 0 into a white-RGB alpha mask so UI color tints
/// cleanly without black rectangular backgrounds or dark double attenuation.
fn load_hud_mask_rgba(
    sprite_path: &str,
    search_paths: &GameSearchPaths,
    cache: &mut HashMap<&'static str, (Vec<u8>, u32, u32)>,
    key: &'static str,
) -> Option<(Vec<u8>, u32, u32)> {
    if let Some(cached) = cache.get(key) {
        return Some(cached.clone());
    }
    let path = resolve_file_path(sprite_path, search_paths)?;
    let raw = fs::read(path).ok()?;
    let sprite: SpriteData = SpriteDecoder.decode(&raw).ok()?;
    let f0 = sprite.frames.first()?;
    let mut mask_rgba = Vec::with_capacity(f0.rgba_pixels.len());
    for chunk in f0.rgba_pixels.as_chunks::<4>().0 {
        let lum = chunk[0].max(chunk[1]).max(chunk[2]);
        let a = if lum > 6 { lum } else { 0 };
        mask_rgba.extend_from_slice(&[255, 255, 255, a]);
    }
    let entry = (mask_rgba, f0.width, f0.height);
    cache.insert(key, entry.clone());
    Some(entry)
}

const WEAPON_CARD_SPECS: &[(WeaponId, &str, u32, u32, &str, u32, u32, u32, u32)] = &[
    (
        WeaponId::AK47,
        "sprites/640hud10.spr",
        0,
        0,
        "sprites/640hud11.spr",
        0,
        0,
        170,
        45,
    ),
    (
        WeaponId::AWP,
        "sprites/640hud2.spr",
        0,
        135,
        "sprites/640hud5.spr",
        0,
        135,
        170,
        45,
    ),
    (
        WeaponId::G3SG1,
        "sprites/640hud2.spr",
        0,
        180,
        "sprites/640hud5.spr",
        0,
        180,
        170,
        45,
    ),
    (
        WeaponId::M249,
        "sprites/640hud3.spr",
        0,
        0,
        "sprites/640hud6.spr",
        0,
        0,
        170,
        45,
    ),
    (
        WeaponId::M3,
        "sprites/640hud1.spr",
        0,
        135,
        "sprites/640hud4.spr",
        0,
        135,
        170,
        45,
    ),
    (
        WeaponId::M4A1,
        "sprites/640hud2.spr",
        0,
        45,
        "sprites/640hud5.spr",
        0,
        45,
        170,
        45,
    ),
    (
        WeaponId::Mp5,
        "sprites/640hud1.spr",
        0,
        180,
        "sprites/640hud4.spr",
        0,
        180,
        170,
        45,
    ),
    (
        WeaponId::P90,
        "sprites/640hud12.spr",
        0,
        0,
        "sprites/640hud13.spr",
        0,
        0,
        170,
        45,
    ),
    (
        WeaponId::Scout,
        "sprites/640hud12.spr",
        0,
        45,
        "sprites/640hud13.spr",
        0,
        45,
        170,
        45,
    ),
    (
        WeaponId::Sg552,
        "sprites/640hud10.spr",
        0,
        45,
        "sprites/640hud11.spr",
        0,
        45,
        170,
        45,
    ),
    (
        WeaponId::Tmp,
        "sprites/640hud2.spr",
        0,
        0,
        "sprites/640hud5.spr",
        0,
        0,
        170,
        45,
    ),
    (
        WeaponId::XM1014,
        "sprites/640hud12.spr",
        0,
        135,
        "sprites/640hud13.spr",
        0,
        135,
        170,
        45,
    ),
    (
        WeaponId::Mac10,
        "sprites/640hud14.spr",
        0,
        0,
        "sprites/640hud15.spr",
        0,
        0,
        170,
        45,
    ),
    (
        WeaponId::Aug,
        "sprites/640hud14.spr",
        0,
        45,
        "sprites/640hud15.spr",
        0,
        45,
        170,
        45,
    ),
    (
        WeaponId::Ump45,
        "sprites/640hud16.spr",
        0,
        0,
        "sprites/640hud16.spr",
        0,
        0,
        170,
        45,
    ),
    (
        WeaponId::Sg550,
        "sprites/640hud14.spr",
        0,
        180,
        "sprites/640hud15.spr",
        0,
        180,
        170,
        45,
    ),
    (
        WeaponId::Galil,
        "sprites/640hud17.spr",
        0,
        45,
        "sprites/640hud18.spr",
        0,
        45,
        170,
        45,
    ),
    (
        WeaponId::Famas,
        "sprites/640hud17.spr",
        0,
        90,
        "sprites/640hud18.spr",
        0,
        90,
        170,
        45,
    ),
    (
        WeaponId::Deagle,
        "sprites/640hud10.spr",
        0,
        90,
        "sprites/640hud11.spr",
        0,
        90,
        170,
        45,
    ),
    (
        WeaponId::Glock18,
        "sprites/640hud1.spr",
        0,
        45,
        "sprites/640hud4.spr",
        0,
        45,
        170,
        45,
    ),
    (
        WeaponId::Glock,
        "sprites/640hud1.spr",
        0,
        45,
        "sprites/640hud4.spr",
        0,
        45,
        170,
        45,
    ),
    (
        WeaponId::P228,
        "sprites/640hud12.spr",
        0,
        90,
        "sprites/640hud13.spr",
        0,
        90,
        170,
        45,
    ),
    (
        WeaponId::USP45,
        "sprites/640hud1.spr",
        0,
        90,
        "sprites/640hud4.spr",
        0,
        90,
        170,
        45,
    ),
    (
        WeaponId::Elite,
        "sprites/640hud14.spr",
        0,
        90,
        "sprites/640hud15.spr",
        0,
        90,
        170,
        45,
    ),
    (
        WeaponId::FiveSeven,
        "sprites/640hud14.spr",
        0,
        135,
        "sprites/640hud15.spr",
        0,
        135,
        170,
        45,
    ),
    (
        WeaponId::Knife,
        "sprites/640hud10.spr",
        0,
        135,
        "sprites/640hud11.spr",
        0,
        135,
        170,
        45,
    ),
    (
        WeaponId::HeGrenade,
        "sprites/640hud3.spr",
        0,
        45,
        "sprites/640hud6.spr",
        0,
        45,
        170,
        45,
    ),
    (
        WeaponId::Flashbang,
        "sprites/640hud3.spr",
        0,
        90,
        "sprites/640hud6.spr",
        0,
        90,
        170,
        45,
    ),
    (
        WeaponId::SmokeGrenade,
        "sprites/640hud3.spr",
        0,
        135,
        "sprites/640hud6.spr",
        0,
        135,
        170,
        45,
    ),
    (
        WeaponId::C4,
        "sprites/640hud1.spr",
        0,
        0,
        "sprites/640hud4.spr",
        0,
        0,
        170,
        45,
    ),
];

/// Builds the classic CS 1.6 HUD layout with authentic translucent sprites from `640hud*.spr`.
#[allow(clippy::too_many_lines)]
fn build_sniper_scope_bezel_image() -> Image {
    const SIZE: u32 = 512;
    let center = (SIZE as f32) * 0.5 - 0.5;
    let aperture_r = 232.0f32;
    let mut rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let dist = (x as f32 - center).hypot(y as f32 - center);
            let alpha = ((dist - aperture_r + 1.5) / 2.5).clamp(0.0, 1.0);
            rgba.extend_from_slice(&[0, 0, 0, (alpha * 255.0).round() as u8]);
        }
    }
    Image::new(
        Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        rgba,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    )
}

fn load_sniper_scope_sprite(
    search_paths: &GameSearchPaths,
    images: &mut Assets<Image>,
) -> Option<Handle<Image>> {
    let path = resolve_file_path("sprites/sniper_scope.spr", search_paths)?;
    let raw = fs::read(path).ok()?;
    let sprite: SpriteData = SpriteDecoder.decode(&raw).ok()?;
    let f0 = sprite.frames.first()?;
    Some(images.add(Image::new(
        Extent3d {
            width: f0.width,
            height: f0.height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        f0.rgba_pixels.clone(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    )))
}

#[allow(clippy::too_many_lines)]
fn setup_cs_hud(
    mut commands: Commands,
    search_paths: Res<GameSearchPaths>,
    mut images: ResMut<Assets<Image>>,
    mut fonts: ResMut<Assets<Font>>,
    mut additive_mats: ResMut<Assets<HudAdditiveMaterial>>,
) {
    let loc_res = text_channels::CsLocalizationResource::load_from_search_paths(&search_paths);
    let font_res = text_channels::load_hud_fonts(&search_paths, &mut fonts);
    let engine_font = font_res.engine_font.clone();
    text_channels::spawn_text_channel_nodes(&mut commands, &font_res);
    commands.insert_resource(loc_res);
    commands.insert_resource(font_res);
    let atlas_opt = (|| {
        let mut sheet_cache: HashMap<&'static str, (Vec<u8>, u32, u32)> = HashMap::new();
        let (mask_rgba, hud7_w, _) = load_hud_mask_rgba(
            "sprites/640hud7.spr",
            &search_paths,
            &mut sheet_cache,
            "sprites/640hud7.spr",
        )?;

        let coords: [(u32, u32); 10] = [
            (0, 0),
            (23, 0),
            (47, 0),
            (70, 0),
            (95, 0),
            (119, 0),
            (144, 0),
            (169, 0),
            (192, 0),
            (216, 0),
        ];
        let mut digits = Vec::with_capacity(10);
        for &(cx, cy) in &coords {
            let img = extract_sub_image(&mask_rgba, hud7_w, cx, cy, 20, 25);
            digits.push(images.add(img));
        }
        let digits: [Handle<Image>; 10] = digits.try_into().ok()?;
        let divider = images.add(extract_sub_image(&mask_rgba, hud7_w, 240, 0, 2, 25));
        let cross = images.add(extract_sub_image(&mask_rgba, hud7_w, 48, 25, 24, 24));
        let suit_full = images.add(extract_sub_image(&mask_rgba, hud7_w, 0, 25, 24, 24));
        let suit_empty = images.add(extract_sub_image(&mask_rgba, hud7_w, 24, 25, 24, 24));
        let suithelmet_full = images.add(extract_sub_image(&mask_rgba, hud7_w, 0, 124, 24, 24));
        let suithelmet_empty = images.add(extract_sub_image(&mask_rgba, hud7_w, 24, 124, 24, 24));
        let flash_empty = images.add(extract_sub_image(&mask_rgba, hud7_w, 112, 25, 32, 32));
        let flash_full = images.add(extract_sub_image(&mask_rgba, hud7_w, 160, 25, 32, 32));
        let flash_beam = images.add(extract_sub_image(&mask_rgba, hud7_w, 144, 25, 16, 32));
        let dollar = images.add(extract_sub_image(&mask_rgba, hud7_w, 192, 25, 18, 25));
        let minus = images.add(extract_sub_image(&mask_rgba, hud7_w, 210, 25, 13, 23));
        let plus = images.add(extract_sub_image(&mask_rgba, hud7_w, 223, 25, 17, 23));
        let c4_icon = images.add(extract_sub_image(&mask_rgba, hud7_w, 0, 148, 32, 32));
        let defuser_icon = images.add(extract_sub_image(&mask_rgba, hud7_w, 32, 148, 32, 32));
        let rescue_icon = images.add(extract_sub_image(&mask_rgba, hud7_w, 64, 148, 32, 32));
        let buyzone_icon = images.add(extract_sub_image(&mask_rgba, hud7_w, 96, 148, 32, 32));
        let escape_icon = images.add(extract_sub_image(&mask_rgba, hud7_w, 128, 148, 32, 32));
        let vipsafety_icon = images.add(extract_sub_image(&mask_rgba, hud7_w, 160, 148, 32, 32));
        let stopwatch = images.add(extract_sub_image(&mask_rgba, hud7_w, 144, 72, 24, 24));
        let sniper_scope = load_sniper_scope_sprite(&search_paths, &mut images);
        let scope_bezel = images.add(build_sniper_scope_bezel_image());
        let bucket_coords: [(u32, u32); 5] =
            [(168, 72), (188, 72), (208, 72), (168, 92), (188, 92)];
        let mut bucket_handles = Vec::with_capacity(5);
        for &(bx, by) in &bucket_coords {
            bucket_handles.push(images.add(extract_sub_image(&mask_rgba, hud7_w, bx, by, 20, 20)));
        }
        let buckets: [Handle<Image>; 5] = bucket_handles.try_into().ok()?;

        // Slice all 13 caliber / grenade / C4 icons from `640hud7.spr`
        let all_calibers = [
            AmmoCaliber::Buckshot12g,
            AmmoCaliber::Ae50,
            AmmoCaliber::Mm9,
            AmmoCaliber::Nato762,
            AmmoCaliber::Acp45,
            AmmoCaliber::Sig357,
            AmmoCaliber::Nato556,
            AmmoCaliber::Magnum338,
            AmmoCaliber::Flashbang,
            AmmoCaliber::HeGrenade,
            AmmoCaliber::C4,
            AmmoCaliber::Mm57,
            AmmoCaliber::SmokeGrenade,
        ];
        let mut ammo_icons = HashMap::new();
        for cal in all_calibers {
            if let Some((ax, ay, aw, ah)) = cal.hud7_rect() {
                ammo_icons.insert(
                    cal,
                    images.add(extract_sub_image(&mask_rgba, hud7_w, ax, ay, aw, ah)),
                );
            }
        }

        // Slice active selection frame (`640hud3.spr 0,180,170,45`)
        let selection_frame = load_hud_mask_rgba(
            "sprites/640hud3.spr",
            &search_paths,
            &mut sheet_cache,
            "sprites/640hud3.spr",
        )
        .map(|(buf, w, _)| images.add(extract_sub_image(&buf, w, 0, 180, 170, 45)));

        // Slice weapon cards from `640hud1..6, 10..18`
        let mut weapon_cards = HashMap::new();
        for &(wid, spr, x, y, spr_s, sx, sy, cw, ch) in WEAPON_CARD_SPECS {
            if let (Some((n_buf, n_w, _)), Some((s_buf, s_w, _))) = (
                load_hud_mask_rgba(spr, &search_paths, &mut sheet_cache, spr),
                load_hud_mask_rgba(spr_s, &search_paths, &mut sheet_cache, spr_s),
            ) {
                let normal = images.add(extract_sub_image(&n_buf, n_w, x, y, cw, ch));
                let selected = images.add(extract_sub_image(&s_buf, s_w, sx, sy, cw, ch));
                weapon_cards.insert(
                    wid,
                    HudWeaponCardImages {
                        normal,
                        selected,
                        width: cw,
                        height: ch,
                    },
                );
            }
        }

        Some(HudAtlas {
            digits,
            divider,
            cross,
            suit_full,
            suit_empty,
            suithelmet_full,
            suithelmet_empty,
            flash_empty,
            flash_full,
            flash_beam,
            dollar,
            minus,
            plus,
            c4_icon,
            defuser_icon,
            buyzone_icon,
            rescue_icon,
            escape_icon,
            vipsafety_icon,
            stopwatch,
            buckets,
            selection_frame,
            sniper_scope,
            scope_bezel,
            ammo_icons,
            weapon_cards,
        })
    })();

    if let Some(atlas) = atlas_opt {
        commands.insert_resource(atlas.clone());

        // 1. Bottom-Left: Health Row (`left: 12px`, Cross + 3 digits, no leading zeros)
        commands
            .spawn((
                Node {
                    position_type: PositionType::Absolute,
                    bottom: Val::Px(12.0),
                    left: Val::Px(12.0),
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(2.0),
                    ..default()
                },
                GlobalZIndex(25),
            ))
            .with_children(|parent| {
                parent.spawn((
                    HudHealthCrossIcon,
                    MaterialNode(
                        additive_mats
                            .add(HudAdditiveMaterial::new(atlas.cross.clone(), CS_HUD_AMBER)),
                    ),
                    Node {
                        width: Val::Px(24.0),
                        height: Val::Px(24.0),
                        ..default()
                    },
                ));
                for i in 0..3 {
                    let d = usize::from(i == 0);
                    parent.spawn((
                        HudHealthDigit(i),
                        MaterialNode(additive_mats.add(HudAdditiveMaterial::new(
                            atlas.digits[d].clone(),
                            CS_HUD_AMBER,
                        ))),
                        Node {
                            width: Val::Px(20.0),
                            height: Val::Px(25.0),
                            ..default()
                        },
                    ));
                }
            });

        // 2. Bottom-Left: Armor Row (`left: 120px`, Suit + Helmet drain gauge + 3 digits)
        commands
            .spawn((
                Node {
                    position_type: PositionType::Absolute,
                    bottom: Val::Px(12.0),
                    left: Val::Px(120.0),
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(2.0),
                    ..default()
                },
                GlobalZIndex(25),
            ))
            .with_children(|parent| {
                parent
                    .spawn(Node {
                        width: Val::Px(24.0),
                        height: Val::Px(24.0),
                        position_type: PositionType::Relative,
                        ..default()
                    })
                    .with_children(|gauge| {
                        gauge.spawn((
                            HudArmorSuitEmpty,
                            MaterialNode(additive_mats.add(HudAdditiveMaterial::new(
                                atlas.suit_empty.clone(),
                                CS_HUD_AMBER,
                            ))),
                            Node {
                                position_type: PositionType::Absolute,
                                left: Val::Px(0.0),
                                top: Val::Px(0.0),
                                width: Val::Px(24.0),
                                height: Val::Px(24.0),
                                ..default()
                            },
                        ));
                        gauge.spawn((
                            HudArmorSuitFull,
                            MaterialNode(additive_mats.add(HudAdditiveMaterial::new(
                                atlas.suit_full.clone(),
                                CS_HUD_AMBER,
                            ))),
                            Node {
                                position_type: PositionType::Absolute,
                                left: Val::Px(0.0),
                                bottom: Val::Px(0.0),
                                width: Val::Px(24.0),
                                height: Val::Px(0.0),
                                ..default()
                            },
                            Visibility::Hidden,
                        ));
                    });
                for i in 0..3 {
                    let d = usize::from(i == 0);
                    parent.spawn((
                        HudArmorDigit(i),
                        MaterialNode(additive_mats.add(HudAdditiveMaterial::new(
                            atlas.digits[d].clone(),
                            CS_HUD_AMBER,
                        ))),
                        Node {
                            width: Val::Px(20.0),
                            height: Val::Px(25.0),
                            ..default()
                        },
                    ));
                }
            });

        // 3. Bottom-Center: Round / C4 Countdown Timer (stopwatch + MM:SS inside 114px box)
        commands
            .spawn((
                Node {
                    position_type: PositionType::Absolute,
                    bottom: Val::Px(12.0),
                    width: Val::Percent(100.0),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..default()
                },
                GlobalZIndex(25),
            ))
            .with_children(|center| {
                center
                    .spawn(Node {
                        width: Val::Px(114.0),
                        flex_direction: FlexDirection::Row,
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        ..default()
                    })
                    .with_children(|parent| {
                        parent.spawn((
                            HudTimerStopwatch,
                            MaterialNode(additive_mats.add(HudAdditiveMaterial::new(
                                atlas.stopwatch.clone(),
                                CS_HUD_AMBER,
                            ))),
                            Node {
                                width: Val::Px(24.0),
                                height: Val::Px(24.0),
                                margin: UiRect::right(Val::Px(3.0)),
                                ..default()
                            },
                        ));
                        parent.spawn((
                            HudTimerDigit(0),
                            MaterialNode(additive_mats.add(HudAdditiveMaterial::new(
                                atlas.digits[0].clone(),
                                CS_HUD_AMBER,
                            ))),
                            Node {
                                width: Val::Px(20.0),
                                height: Val::Px(25.0),
                                ..default()
                            },
                            Visibility::Hidden,
                        ));
                        parent.spawn((
                            HudTimerDigit(1),
                            MaterialNode(additive_mats.add(HudAdditiveMaterial::new(
                                atlas.digits[2].clone(),
                                CS_HUD_AMBER,
                            ))),
                            Node {
                                width: Val::Px(20.0),
                                height: Val::Px(25.0),
                                ..default()
                            },
                        ));
                        parent
                            .spawn(Node {
                                flex_direction: FlexDirection::Column,
                                justify_content: JustifyContent::SpaceBetween,
                                height: Val::Px(15.0),
                                padding: UiRect::horizontal(Val::Px(2.0)),
                                ..default()
                            })
                            .with_children(|colon| {
                                colon.spawn((
                                    HudTimerColonDot,
                                    BackgroundColor(CS_HUD_AMBER),
                                    Node {
                                        width: Val::Px(2.0),
                                        height: Val::Px(2.0),
                                        ..default()
                                    },
                                ));
                                colon.spawn((
                                    HudTimerColonDot,
                                    BackgroundColor(CS_HUD_AMBER),
                                    Node {
                                        width: Val::Px(2.0),
                                        height: Val::Px(2.0),
                                        ..default()
                                    },
                                ));
                            });
                        parent.spawn((
                            HudTimerDigit(2),
                            MaterialNode(additive_mats.add(HudAdditiveMaterial::new(
                                atlas.digits[0].clone(),
                                CS_HUD_AMBER,
                            ))),
                            Node {
                                width: Val::Px(20.0),
                                height: Val::Px(25.0),
                                ..default()
                            },
                        ));
                        parent.spawn((
                            HudTimerDigit(3),
                            MaterialNode(additive_mats.add(HudAdditiveMaterial::new(
                                atlas.digits[0].clone(),
                                CS_HUD_AMBER,
                            ))),
                            Node {
                                width: Val::Px(20.0),
                                height: Val::Px(25.0),
                                ..default()
                            },
                        ));
                    });
            });

        // 4. Bottom-Right (`right: 8px`): Ammo Row (`[3-digit Clip | Reserve] [24x24 Caliber]` or `[Count] [24x24 Grenade/C4]`)
        commands
            .spawn((
                HudAmmoRoot,
                Node {
                    position_type: PositionType::Absolute,
                    bottom: Val::Px(12.0),
                    right: Val::Px(8.0),
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(2.0),
                    ..default()
                },
                GlobalZIndex(25),
            ))
            .with_children(|parent| {
                for i in 0..3 {
                    let d = if i == 1 { 3 } else { 0 };
                    parent.spawn((
                        HudClipDigit(i),
                        MaterialNode(additive_mats.add(HudAdditiveMaterial::new(
                            atlas.digits[d].clone(),
                            CS_HUD_AMBER,
                        ))),
                        Node {
                            width: Val::Px(20.0),
                            height: Val::Px(25.0),
                            ..default()
                        },
                        if i == 0 {
                            Visibility::Hidden
                        } else {
                            Visibility::Inherited
                        },
                    ));
                }
                parent.spawn((
                    HudAmmoDivider,
                    MaterialNode(additive_mats.add(HudAdditiveMaterial::new(
                        atlas.divider.clone(),
                        CS_HUD_AMBER,
                    ))),
                    Node {
                        width: Val::Px(2.0),
                        height: Val::Px(25.0),
                        margin: UiRect::horizontal(Val::Px(4.0)),
                        ..default()
                    },
                ));
                parent.spawn((
                    HudReserveDigit(0),
                    MaterialNode(additive_mats.add(HudAdditiveMaterial::new(
                        atlas.digits[0].clone(),
                        CS_HUD_AMBER,
                    ))),
                    Visibility::Hidden,
                    Node {
                        width: Val::Px(20.0),
                        height: Val::Px(25.0),
                        ..default()
                    },
                ));
                parent.spawn((
                    HudReserveDigit(1),
                    MaterialNode(additive_mats.add(HudAdditiveMaterial::new(
                        atlas.digits[9].clone(),
                        CS_HUD_AMBER,
                    ))),
                    Node {
                        width: Val::Px(20.0),
                        height: Val::Px(25.0),
                        ..default()
                    },
                ));
                parent.spawn((
                    HudReserveDigit(2),
                    MaterialNode(additive_mats.add(HudAdditiveMaterial::new(
                        atlas.digits[0].clone(),
                        CS_HUD_AMBER,
                    ))),
                    Node {
                        width: Val::Px(20.0),
                        height: Val::Px(25.0),
                        ..default()
                    },
                ));
                let default_cal = atlas
                    .ammo_icons
                    .get(&AmmoCaliber::Nato556)
                    .cloned()
                    .unwrap_or_else(|| atlas.cross.clone());
                parent.spawn((
                    HudAmmoCaliberIcon,
                    MaterialNode(
                        additive_mats.add(HudAdditiveMaterial::new(default_cal, CS_HUD_AMBER)),
                    ),
                    Node {
                        width: Val::Px(24.0),
                        height: Val::Px(24.0),
                        margin: UiRect {
                            left: Val::Px(4.0),
                            bottom: Val::Px(3.0),
                            ..default()
                        },
                        ..default()
                    },
                ));
            });

        // 5. Top-Right: Flashlight Indicator (`right: 0`, fixed 48x32 box so beam never shifts casing)
        let flash_off_col = Color::srgba(1.0, 160.0 / 255.0, 0.0, 100.0 / 255.0);
        let flash_on_col = Color::srgba(1.0, 160.0 / 255.0, 0.0, 225.0 / 255.0);
        commands
            .spawn((
                HudFlashlightRoot,
                Node {
                    position_type: PositionType::Absolute,
                    top: Val::Px(16.0),
                    right: Val::Px(0.0),
                    width: Val::Px(48.0),
                    height: Val::Px(32.0),
                    ..default()
                },
                GlobalZIndex(25),
            ))
            .with_children(|parent| {
                parent
                    .spawn(Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(0.0),
                        top: Val::Px(0.0),
                        width: Val::Px(32.0),
                        height: Val::Px(32.0),
                        ..default()
                    })
                    .with_children(|casing_box| {
                        casing_box.spawn((
                            HudFlashlightCasing,
                            MaterialNode(additive_mats.add(HudAdditiveMaterial::new(
                                atlas.flash_empty.clone(),
                                flash_off_col,
                            ))),
                            Node {
                                position_type: PositionType::Absolute,
                                left: Val::Px(0.0),
                                top: Val::Px(0.0),
                                width: Val::Px(32.0),
                                height: Val::Px(32.0),
                                ..default()
                            },
                        ));
                        casing_box.spawn((
                            HudFlashlightFull,
                            MaterialNode(additive_mats.add(HudAdditiveMaterial::new(
                                atlas.flash_full.clone(),
                                flash_off_col,
                            ))),
                            Node {
                                position_type: PositionType::Absolute,
                                left: Val::Px(0.0),
                                top: Val::Px(0.0),
                                width: Val::Px(32.0),
                                height: Val::Px(32.0),
                                ..default()
                            },
                        ));
                    });
                // CS 1.6 `flashlight.cpp`: `x += m_iWidth` (`32px`)
                parent.spawn((
                    HudFlashlightBeam,
                    MaterialNode(additive_mats.add(HudAdditiveMaterial::new(
                        atlas.flash_beam.clone(),
                        flash_on_col,
                    ))),
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(FLASHLIGHT_CASING_WIDTH),
                        top: Val::Px(0.0),
                        display: Display::None,
                        width: Val::Px(16.0),
                        height: Val::Px(32.0),
                        ..default()
                    },
                    Visibility::Hidden,
                ));
            });

        // 6. Bottom-Right (`right: 8px`): Money Counter ($ + digits) + ± Delta Row
        commands
            .spawn((
                HudMoneyRoot,
                Node {
                    position_type: PositionType::Absolute,
                    bottom: Val::Px(50.0),
                    right: Val::Px(8.0),
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    ..default()
                },
                GlobalZIndex(25),
            ))
            .with_children(|parent| {
                parent.spawn((
                    HudMoneyDollar,
                    MaterialNode(
                        additive_mats
                            .add(HudAdditiveMaterial::new(atlas.dollar.clone(), CS_HUD_AMBER)),
                    ),
                    Node {
                        width: Val::Px(18.0),
                        height: Val::Px(25.0),
                        margin: UiRect::right(Val::Px(4.0)),
                        ..default()
                    },
                ));
                for i in 0..5 {
                    parent.spawn((
                        HudMoneyDigit(i),
                        MaterialNode(additive_mats.add(HudAdditiveMaterial::new(
                            atlas.digits[0].clone(),
                            CS_HUD_AMBER,
                        ))),
                        Node {
                            width: Val::Px(20.0),
                            height: Val::Px(25.0),
                            ..default()
                        },
                    ));
                }
            });

        commands
            .spawn((
                HudMoneyDeltaRoot,
                Node {
                    position_type: PositionType::Absolute,
                    bottom: Val::Px(88.0),
                    right: Val::Px(8.0),
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    ..default()
                },
                Visibility::Hidden,
                GlobalZIndex(25),
            ))
            .with_children(|parent| {
                parent.spawn((
                    HudMoneyDeltaSign,
                    MaterialNode(
                        additive_mats
                            .add(HudAdditiveMaterial::new(atlas.minus.clone(), CS_HUD_RED)),
                    ),
                    Node {
                        width: Val::Px(13.0),
                        height: Val::Px(23.0),
                        margin: UiRect::right(Val::Px(9.0)),
                        ..default()
                    },
                ));
                for i in 0..5 {
                    parent.spawn((
                        HudMoneyDeltaDigit(i),
                        MaterialNode(additive_mats.add(HudAdditiveMaterial::new(
                            atlas.digits[0].clone(),
                            CS_HUD_RED,
                        ))),
                        Node {
                            width: Val::Px(20.0),
                            height: Val::Px(25.0),
                            ..default()
                        },
                    ));
                }
            });

        // 7. Left Mid-Screen (`left: 5px, bottom: 50%`, 37px upward step): CS 1.6 `CHudStatusIcons` stack
        commands
            .spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(5.0),
                    bottom: Val::Percent(50.0),
                    flex_direction: FlexDirection::ColumnReverse,
                    row_gap: Val::Px(5.0),
                    ..default()
                },
                GlobalZIndex(25),
            ))
            .with_children(|stack| {
                for (kind, handle) in [
                    (StatusIconKind::BuyZone, atlas.buyzone_icon.clone()),
                    (StatusIconKind::C4, atlas.c4_icon.clone()),
                    (StatusIconKind::Defuser, atlas.defuser_icon.clone()),
                    (StatusIconKind::Rescue, atlas.rescue_icon.clone()),
                    (StatusIconKind::Escape, atlas.escape_icon.clone()),
                    (StatusIconKind::VipSafety, atlas.vipsafety_icon.clone()),
                ] {
                    stack.spawn((
                        HudStatusIcon(kind),
                        MaterialNode(
                            additive_mats.add(HudAdditiveMaterial::new(handle, CS_HUD_C4_GREEN)),
                        ),
                        Node {
                            width: Val::Px(32.0),
                            height: Val::Px(32.0),
                            display: Display::None,
                            ..default()
                        },
                        Visibility::Hidden,
                    ));
                }
            });

        // 7b. Fullscreen `CHudSniperScope` Overlay (53.33vh `sniper_scope.spr` + 1px black crosshairs)
        commands
            .spawn((
                HudSniperScopeRoot,
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(0.0),
                    top: Val::Px(0.0),
                    width: Val::Percent(100.0),
                    height: Val::Percent(100.0),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..default()
                },
                GlobalZIndex(2),
                Visibility::Hidden,
            ))
            .with_children(|scope| {
                // Fullscreen 1px black crosshair lines across entire aperture
                scope.spawn((
                    BackgroundColor(Color::BLACK),
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(0.0),
                        top: Val::Percent(50.0),
                        width: Val::Percent(100.0),
                        height: Val::Px(1.0),
                        ..default()
                    },
                ));
                scope.spawn((
                    BackgroundColor(Color::BLACK),
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Percent(50.0),
                        top: Val::Px(0.0),
                        width: Val::Px(1.0),
                        height: Val::Percent(100.0),
                        ..default()
                    },
                ));
                scope
                    .spawn(Node {
                        width: Val::Vh(53.3333),
                        height: Val::Vh(53.3333),
                        position_type: PositionType::Relative,
                        ..default()
                    })
                    .with_children(|lens| {
                        lens.spawn((
                            ImageNode::new(atlas.scope_bezel.clone()),
                            Node {
                                position_type: PositionType::Absolute,
                                left: Val::Px(0.0),
                                top: Val::Px(0.0),
                                width: Val::Percent(100.0),
                                height: Val::Percent(100.0),
                                ..default()
                            },
                        ));
                        if let Some(ref reticle_tex) = atlas.sniper_scope {
                            lens.spawn((
                                ImageNode::new(reticle_tex.clone()),
                                Node {
                                    position_type: PositionType::Absolute,
                                    left: Val::Px(0.0),
                                    top: Val::Px(0.0),
                                    width: Val::Percent(100.0),
                                    height: Val::Percent(100.0),
                                    ..default()
                                },
                            ));
                        }
                    });
            });

        // 8. Top-Left next to Radar (`left = 154, top = 10`): Classic CS 1.6 `DrawWList` Selection Menu
        commands
            .spawn((
                HudWeaponMenuRoot,
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(154.0),
                    top: Val::Px(10.0),
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::FlexStart,
                    column_gap: Val::Px(5.0),
                    ..default()
                },
                GlobalZIndex(25),
                Visibility::Hidden,
            ))
            .with_children(|menu| {
                let fallback_card = atlas
                    .weapon_cards
                    .get(&WeaponId::Knife)
                    .map_or_else(|| atlas.cross.clone(), |c| c.normal.clone());
                let sel_img = atlas
                    .selection_frame
                    .clone()
                    .unwrap_or_else(|| fallback_card.clone());

                for slot_idx in 1..=5u8 {
                    menu.spawn(Node {
                        flex_direction: FlexDirection::Column,
                        align_items: AlignItems::FlexStart,
                        row_gap: Val::Px(5.0),
                        ..default()
                    })
                    .with_children(|col| {
                        col.spawn((
                            HudWeaponBucketIcon(slot_idx),
                            MaterialNode(additive_mats.add(HudAdditiveMaterial::new(
                                atlas.buckets[(slot_idx - 1) as usize].clone(),
                                CS_HUD_AMBER,
                            ))),
                            Node {
                                width: Val::Px(20.0),
                                height: Val::Px(20.0),
                                ..default()
                            },
                        ));

                        col.spawn((
                            HudSlotInactiveContainer(slot_idx),
                            Node {
                                flex_direction: FlexDirection::Column,
                                row_gap: Val::Px(5.0),
                                ..default()
                            },
                        ))
                        .with_children(|inactive_col| {
                            for row in 0..MAX_CARDS_PER_COL {
                                inactive_col.spawn((
                                    HudSlotInactiveBox(slot_idx, row),
                                    BackgroundColor(Color::srgba(1.0, 160.0 / 255.0, 0.0, 0.20)),
                                    Node {
                                        width: Val::Px(20.0),
                                        height: Val::Px(20.0),
                                        ..default()
                                    },
                                ));
                            }
                        });

                        col.spawn((
                            HudSlotActiveContainer(slot_idx),
                            Node {
                                flex_direction: FlexDirection::Column,
                                row_gap: Val::Px(5.0),
                                display: Display::None,
                                ..default()
                            },
                        ))
                        .with_children(|active_col| {
                            for row in 0..MAX_CARDS_PER_COL {
                                active_col
                                    .spawn((
                                        HudSlotCard(slot_idx, row),
                                        Node {
                                            width: Val::Px(170.0),
                                            height: Val::Px(45.0),
                                            position_type: PositionType::Relative,
                                            ..default()
                                        },
                                    ))
                                    .with_children(|card| {
                                        card.spawn((
                                            HudSlotCardSprite(slot_idx, row),
                                            MaterialNode(additive_mats.add(
                                                HudAdditiveMaterial::new(
                                                    fallback_card.clone(),
                                                    CS_HUD_AMBER,
                                                ),
                                            )),
                                            Node {
                                                position_type: PositionType::Absolute,
                                                left: Val::Px(0.0),
                                                top: Val::Px(0.0),
                                                width: Val::Px(170.0),
                                                height: Val::Px(45.0),
                                                ..default()
                                            },
                                        ));
                                        card.spawn((
                                            HudSlotCardSelection(slot_idx, row),
                                            MaterialNode(additive_mats.add(
                                                HudAdditiveMaterial::new(
                                                    sel_img.clone(),
                                                    Color::srgba(1.0, 0.78, 0.1, 0.95),
                                                ),
                                            )),
                                            Node {
                                                position_type: PositionType::Absolute,
                                                left: Val::Px(0.0),
                                                top: Val::Px(0.0),
                                                width: Val::Px(170.0),
                                                height: Val::Px(45.0),
                                                ..default()
                                            },
                                            Visibility::Hidden,
                                        ));
                                        card.spawn((
                                            HudSlotCardAmmoTrack(slot_idx, row),
                                            BackgroundColor(Color::srgba(
                                                1.0,
                                                160.0 / 255.0,
                                                0.0,
                                                0.50,
                                            )),
                                            Node {
                                                position_type: PositionType::Absolute,
                                                left: Val::Px(10.0),
                                                top: Val::Px(4.0),
                                                width: Val::Px(20.0),
                                                height: Val::Px(4.0),
                                                ..default()
                                            },
                                        ))
                                        .with_children(
                                            |track| {
                                                track.spawn((
                                                    HudSlotCardAmmoFill(slot_idx, row),
                                                    BackgroundColor(Color::srgba(
                                                        0.0, 0.88, 0.0, 0.95,
                                                    )),
                                                    Node {
                                                        width: Val::Px(20.0),
                                                        height: Val::Px(4.0),
                                                        ..default()
                                                    },
                                                ));
                                            },
                                        );
                                    });
                            }
                        });
                    });
                }
            });
    }

    // 9. Centered `BarTime` Progress Bar (C4 arm/defuse indicator at 2/3 height, `#FF8C00` 1px frame + 1px inset)
    commands
        .spawn((
            HudBarTimeRoot,
            Node {
                position_type: PositionType::Absolute,
                top: Val::Percent(66.0),
                width: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            GlobalZIndex(30),
            Visibility::Hidden,
        ))
        .with_children(|wrapper| {
            wrapper
                .spawn((
                    BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 153.0 / 255.0)),
                    BorderColor(CS_HUD_BARTIME_ORANGE),
                    Node {
                        width: Val::Percent(50.0),
                        height: Val::Px(10.0),
                        border: UiRect::all(Val::Px(1.0)),
                        padding: UiRect::all(Val::Px(1.0)),
                        ..default()
                    },
                ))
                .with_children(|track| {
                    track.spawn((
                        HudBarTimeFill,
                        BackgroundColor(CS_HUD_BARTIME_ORANGE),
                        Node {
                            width: Val::Percent(0.0),
                            height: Val::Percent(100.0),
                            ..default()
                        },
                    ));
                });
        });

    // 10. Centered transient `HUD_PRINTCENTER` native message (top 33%, GoldSrc orange `con_color` + 1px dropshadow, crisp `EngineFont`)
    commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            top: Val::Percent(33.0),
            width: Val::Percent(100.0),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        })
        .with_children(|wrapper| {
            // Single 1px (+1, +1) black dropshadow matching `TrackerScheme.res` `"dropshadow" "1"`
            wrapper
                .spawn(Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(1.0),
                    top: Val::Px(1.0),
                    width: Val::Percent(100.0),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..default()
                })
                .with_children(|layer| {
                    layer.spawn((
                        HudCenterMessageOutline,
                        Text::new(""),
                        TextFont {
                            font: engine_font.clone(),
                            font_size: 11.5,
                            font_smoothing: bevy::text::FontSmoothing::None,
                        },
                        TextLayout::new_with_justify(JustifyText::Center),
                        TextColor(Color::BLACK),
                        ZIndex(-1),
                        Visibility::Hidden,
                    ));
                });

            wrapper.spawn((
                HudCenterMessage,
                Text::new(""),
                TextFont {
                    font: engine_font.clone(),
                    font_size: 11.5,
                    font_smoothing: bevy::text::FontSmoothing::None,
                },
                TextLayout::new_with_justify(JustifyText::Center),
                TextColor(Color::srgb(1.0, 0.706, 0.118)),
                ZIndex(1),
                Visibility::Hidden,
            ));
        });

    // 11. Fullscreen white flashbang ScreenFade overlay (`V_FadeAlpha` parity)
    commands.spawn((
        HudFlashOverlay,
        BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.0)),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(0.0),
            top: Val::Px(0.0),
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            ..default()
        },
        GlobalZIndex(100),
        Visibility::Hidden,
    ));

    // 12. Pickup history stack (`CHudHistoryResource` parity: right: 8px, native sprite card sizing)
    commands
        .spawn((
            HudPickupHistoryRoot,
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(8.0),
                bottom: Val::Px(135.0),
                flex_direction: FlexDirection::ColumnReverse,
                align_items: AlignItems::FlexEnd,
                row_gap: Val::Px(5.0),
                ..default()
            },
            GlobalZIndex(40),
        ))
        .with_children(|history_col| {
            for slot_idx in 0..4 {
                history_col.spawn((
                    HudPickupSlot(slot_idx),
                    MaterialNode(
                        additive_mats
                            .add(HudAdditiveMaterial::new(Handle::default(), CS_HUD_AMBER)),
                    ),
                    Node {
                        width: Val::Px(24.0),
                        height: Val::Px(24.0),
                        ..default()
                    },
                    Visibility::Hidden,
                ));
            }
        });

    // 13. Fullscreen Nightvision (`KeyN`) green overlay
    commands.spawn((
        HudNvgOverlay,
        BackgroundColor(Color::srgba(
            50.0 / 255.0,
            225.0 / 255.0,
            50.0 / 255.0,
            0.28,
        )),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(0.0),
            top: Val::Px(0.0),
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            ..default()
        },
        GlobalZIndex(1),
        Visibility::Hidden,
    ));

    // 14. Top-Right `CHudDeathNotice` Killfeed (left of flashlight)
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(16.0),
                right: Val::Px(64.0),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::FlexEnd,
                row_gap: Val::Px(2.0),
                ..default()
            },
            GlobalZIndex(26),
        ))
        .with_children(|col| {
            for idx in 0..4 {
                col.spawn((
                    HudDeathNoticeRow(idx),
                    Text::new(""),
                    TextFont {
                        font: engine_font.clone(),
                        font_size: 11.5,
                        font_smoothing: bevy::text::FontSmoothing::None,
                    },
                    TextColor(CS_HUD_AMBER),
                    Visibility::Hidden,
                ));
            }
        });

    // 15. Centered `Tab` Scoreboard VGUI2 Panel
    commands
        .spawn((
            HudScoreboardRoot,
            BackgroundColor(Color::srgba_u8(14, 16, 18, 210)),
            BorderColor(Color::srgba_u8(136, 145, 128, 200)),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Percent(18.0),
                top: Val::Percent(14.0),
                width: Val::Percent(64.0),
                padding: UiRect::all(Val::Px(12.0)),
                border: UiRect::all(Val::Px(1.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.0),
                ..default()
            },
            GlobalZIndex(80),
            Visibility::Hidden,
        ))
        .with_children(|sb| {
            sb.spawn((
                HudScoreboardBody,
                Text::new(""),
                TextFont {
                    font: engine_font,
                    font_size: 11.5,
                    font_smoothing: bevy::text::FontSmoothing::None,
                },
                TextColor(Color::srgba_u8(196, 181, 80, 255)),
            ));
        });

    // 6. Dynamic Crosshair Root & 4 Lines
    // Fullscreen centered flexbox ensures crosshair is always at the true screen center
    let crosshair_root = commands
        .spawn((
            CrosshairRoot,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .id();

    let center_box = commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            left: Val::Percent(50.0),
            top: Val::Percent(50.0),
            width: Val::Px(0.0),
            height: Val::Px(0.0),
            ..default()
        })
        .id();

    let green = Color::srgba(50.0 / 255.0, 250.0 / 255.0, 50.0 / 255.0, 200.0 / 255.0);
    let half_thick = Val::Px(-CROSSHAIR_LINE_THICK * 0.5);

    // Top
    let top = commands
        .spawn((
            CrosshairTop,
            BackgroundColor(green),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Px(CROSSHAIR_LINE_THICK),
                height: Val::Px(CROSSHAIR_LINE_LEN),
                left: half_thick,
                top: Val::Px(-6.0 - CROSSHAIR_LINE_LEN),
                ..default()
            },
        ))
        .id();

    // Bottom
    let bottom = commands
        .spawn((
            CrosshairBottom,
            BackgroundColor(green),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Px(CROSSHAIR_LINE_THICK),
                height: Val::Px(CROSSHAIR_LINE_LEN),
                left: half_thick,
                top: Val::Px(6.0),
                ..default()
            },
        ))
        .id();

    // Left
    let left = commands
        .spawn((
            CrosshairLeft,
            BackgroundColor(green),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Px(CROSSHAIR_LINE_LEN),
                height: Val::Px(CROSSHAIR_LINE_THICK),
                left: Val::Px(-6.0 - CROSSHAIR_LINE_LEN),
                top: half_thick,
                ..default()
            },
        ))
        .id();

    // Right
    let right = commands
        .spawn((
            CrosshairRight,
            BackgroundColor(green),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Px(CROSSHAIR_LINE_LEN),
                height: Val::Px(CROSSHAIR_LINE_THICK),
                left: Val::Px(6.0),
                top: half_thick,
                ..default()
            },
        ))
        .id();

    commands
        .entity(center_box)
        .add_children(&[top, bottom, left, right]);
    commands.entity(crosshair_root).add_child(center_box);
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
/// GoldSrc `MIN_ALPHA = 100` (`100 / 255 ≈ 0.392`) for resting HUD elements (`hud.h`).
const HUD_MIN_ALPHA: f32 = 100.0 / 255.0;

#[derive(Default)]
struct HudHealthArmorFadeState {
    prev_hp: Option<usize>,
    hp_fade: f32,
    prev_armor: Option<usize>,
    armor_fade: f32,
}

#[derive(Default)]
struct HudAmmoFadeState {
    prev_weapon: Option<WeaponId>,
    prev_clip: Option<i32>,
    prev_reserve: Option<i32>,
    ammo_fade: f32,
}

/// Applies GoldSrc-style `m_fFade` (`2.0 -> 0.0`) brightness pulse on top of resting `MIN_ALPHA`.
fn hud_color_with_fade(base: Color, fade: f32) -> Color {
    let rest_alpha = if base.alpha() < 0.85 {
        HUD_MIN_ALPHA
    } else {
        base.alpha()
    };
    let alpha = (rest_alpha + fade.clamp(0.0, 2.0) * 0.5).clamp(0.0, 1.0);
    base.with_alpha(alpha)
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn update_hud_health_armor_system(
    time_opt: Option<Res<Time>>,
    mut fade_state: Local<HudHealthArmorFadeState>,
    atlas_opt: Option<Res<HudAtlas>>,
    mut additive_mats_opt: Option<ResMut<Assets<HudAdditiveMaterial>>>,
    player_query: Query<&PlayerController>,
    hp_cross_query: Query<
        &MaterialNode<HudAdditiveMaterial>,
        (
            With<HudHealthCrossIcon>,
            Without<HudHealthDigit>,
            Without<HudArmorDigit>,
            Without<HudArmorSuitEmpty>,
            Without<HudArmorSuitFull>,
        ),
    >,
    mut hp_digits: Query<
        (
            &HudHealthDigit,
            &MaterialNode<HudAdditiveMaterial>,
            &mut Visibility,
        ),
        (
            Without<HudArmorDigit>,
            Without<HudArmorSuitEmpty>,
            Without<HudArmorSuitFull>,
        ),
    >,
    armor_empty_q: Query<
        &MaterialNode<HudAdditiveMaterial>,
        (
            With<HudArmorSuitEmpty>,
            Without<HudHealthCrossIcon>,
            Without<HudHealthDigit>,
            Without<HudArmorDigit>,
            Without<HudArmorSuitFull>,
        ),
    >,
    mut armor_full_q: Query<
        (
            &MaterialNode<HudAdditiveMaterial>,
            &mut Node,
            &mut Visibility,
        ),
        (
            With<HudArmorSuitFull>,
            Without<HudHealthCrossIcon>,
            Without<HudHealthDigit>,
            Without<HudArmorDigit>,
            Without<HudArmorSuitEmpty>,
        ),
    >,
    mut armor_digits: Query<
        (
            &HudArmorDigit,
            &MaterialNode<HudAdditiveMaterial>,
            &mut Visibility,
        ),
        (
            Without<HudHealthDigit>,
            Without<HudArmorSuitEmpty>,
            Without<HudArmorSuitFull>,
        ),
    >,
) {
    let (Some(atlas), Some(mats)) = (atlas_opt, additive_mats_opt.as_deref_mut()) else {
        return;
    };
    let Ok(player) = player_query.get_single() else {
        return;
    };

    let dt = time_opt.as_ref().map_or(0.0, |t| t.delta_secs());
    let hp = (player.health.round() as usize).min(999);
    if fade_state.prev_hp.is_some_and(|prev| prev != hp) {
        fade_state.hp_fade = 2.0;
    }
    fade_state.prev_hp = Some(hp);
    fade_state.hp_fade = (fade_state.hp_fade - dt * 0.4).max(0.0);

    let base_hp_color = if player.health <= 25.0 {
        CS_HUD_RED
    } else {
        CS_HUD_AMBER
    };
    let hp_color = hud_color_with_fade(base_hp_color, fade_state.hp_fade);
    for mat_node in &hp_cross_query {
        set_additive_mat(mats, &mat_node.0, None, Some(hp_color), None);
    }
    for (digit, mat_node, mut vis) in &mut hp_digits {
        let (d, show) = digit_at_and_visible(hp, digit.0, 3, true);
        set_additive_mat(
            mats,
            &mat_node.0,
            Some(&atlas.digits[d]),
            Some(hp_color),
            None,
        );
        *vis = if show {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }

    let armor = (player.armor.round() as usize).min(999);
    if fade_state.prev_armor.is_some_and(|prev| prev != armor) {
        fade_state.armor_fade = 2.0;
    }
    fade_state.prev_armor = Some(armor);
    fade_state.armor_fade = (fade_state.armor_fade - dt * 0.4).max(0.0);
    let armor_color = hud_color_with_fade(CS_HUD_AMBER, fade_state.armor_fade);

    let empty_tex = if player.has_helmet {
        &atlas.suithelmet_empty
    } else {
        &atlas.suit_empty
    };
    let full_tex = if player.has_helmet {
        &atlas.suithelmet_full
    } else {
        &atlas.suit_full
    };
    for mat_node in &armor_empty_q {
        set_additive_mat(mats, &mat_node.0, Some(empty_tex), Some(armor_color), None);
    }
    let filled_px = ((24.0 * (armor.min(100) as f32)) / 100.0).round();
    let crop_top = (24.0 - filled_px).clamp(0.0, 24.0);
    for (mat_node, mut node, mut vis) in &mut armor_full_q {
        if filled_px > 0.0 {
            node.height = Val::Px(filled_px);
            set_additive_mat(
                mats,
                &mat_node.0,
                Some(full_tex),
                Some(armor_color),
                Some(Vec4::new(0.0, crop_top / 24.0, 1.0, 1.0)),
            );
            *vis = Visibility::Inherited;
        } else {
            *vis = Visibility::Hidden;
        }
    }
    for (digit, mat_node, mut vis) in &mut armor_digits {
        let (d, show) = digit_at_and_visible(armor, digit.0, 3, true);
        set_additive_mat(
            mats,
            &mat_node.0,
            Some(&atlas.digits[d]),
            Some(armor_color),
            None,
        );
        *vis = if show {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
}

#[allow(clippy::type_complexity)]
fn update_hud_flashlight_system(
    fl_query: Query<&crate::player::PlayerFlashlight>,
    mut additive_mats_opt: Option<ResMut<Assets<HudAdditiveMaterial>>>,
    mut casing_query: Query<
        (
            &MaterialNode<HudAdditiveMaterial>,
            &mut Node,
            &mut Visibility,
        ),
        (
            With<HudFlashlightCasing>,
            Without<HudFlashlightFull>,
            Without<HudFlashlightBeam>,
        ),
    >,
    mut full_query: Query<
        (
            &MaterialNode<HudAdditiveMaterial>,
            &mut Node,
            &mut Visibility,
        ),
        (
            With<HudFlashlightFull>,
            Without<HudFlashlightCasing>,
            Without<HudFlashlightBeam>,
        ),
    >,
    mut beam_query: Query<
        (
            &MaterialNode<HudAdditiveMaterial>,
            &mut Node,
            &mut Visibility,
        ),
        (
            With<HudFlashlightBeam>,
            Without<HudFlashlightFull>,
            Without<HudFlashlightCasing>,
        ),
    >,
) {
    let (Ok(fl), Some(mats)) = (fl_query.get_single(), additive_mats_opt.as_deref_mut()) else {
        return;
    };

    let bat = fl.battery.clamp(0.0, 1.0);
    // Authentic CS 1.6 `flashlight.cpp`: RGB_YELLOWISH (255, 160, 0) / RGB_REDISH (255, 16, 16)
    let (r, g, b) = if bat < 0.20 {
        (1.0, 16.0 / 255.0, 16.0 / 255.0)
    } else {
        (1.0, 160.0 / 255.0, 0.0)
    };
    let bar_color = Color::srgb(r, g, b);
    let alpha = if fl.is_on {
        225.0 / 255.0
    } else {
        100.0 / 255.0
    };

    for (mat_node, mut ui_node, mut vis) in &mut beam_query {
        if fl.is_on {
            *vis = Visibility::Inherited;
            ui_node.display = Display::Flex;
            set_additive_mat(
                mats,
                &mat_node.0,
                None,
                Some(bar_color.with_alpha(alpha)),
                None,
            );
        } else {
            *vis = Visibility::Hidden;
            ui_node.display = Display::None;
        }
    }

    let offset = (FLASHLIGHT_CASING_WIDTH * (1.0 - bat)).round();
    let max_u = FLASHLIGHT_CASING_WIDTH / FLASHLIGHT_SPRITE_WIDTH;
    for (mat_node, mut ui_node, mut vis) in &mut casing_query {
        *vis = Visibility::Inherited;
        set_additive_mat(
            mats,
            &mat_node.0,
            None,
            Some(bar_color.with_alpha(alpha)),
            Some(Vec4::new(0.0, 0.0, max_u, 1.0)),
        );
        ui_node.width = Val::Px(FLASHLIGHT_CASING_WIDTH);
    }

    for (mat_node, mut ui_node, mut vis) in &mut full_query {
        if offset < FLASHLIGHT_CASING_WIDTH {
            *vis = Visibility::Inherited;
            set_additive_mat(
                mats,
                &mat_node.0,
                None,
                Some(bar_color.with_alpha(alpha)),
                Some(Vec4::new(offset / FLASHLIGHT_SPRITE_WIDTH, 0.0, max_u, 1.0)),
            );
            ui_node.left = Val::Px(offset);
            ui_node.width = Val::Px((FLASHLIGHT_CASING_WIDTH - offset).max(0.0));
        } else {
            *vis = Visibility::Hidden;
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn update_hud_timer_system(
    time: Res<Time>,
    atlas_opt: Option<Res<HudAtlas>>,
    mut additive_mats_opt: Option<ResMut<Assets<HudAdditiveMaterial>>>,
    rules_state: Res<text_channels::CsGameRulesState>,
    planted_c4: Query<&PlantedC4>,
    stopwatch_q: Query<
        &MaterialNode<HudAdditiveMaterial>,
        (With<HudTimerStopwatch>, Without<HudTimerDigit>),
    >,
    mut colon_q: Query<&mut BackgroundColor, With<HudTimerColonDot>>,
    mut digits_q: Query<
        (
            &HudTimerDigit,
            &MaterialNode<HudAdditiveMaterial>,
            &mut Visibility,
            &mut Node,
        ),
        Without<HudTimerStopwatch>,
    >,
) {
    let (Some(atlas), Some(mats)) = (atlas_opt, additive_mats_opt.as_deref_mut()) else {
        return;
    };

    let c4_opt = planted_c4.iter().next();
    let is_round_end = rules_state.rules.state == goldhub_game_cstrike::RoundState::RoundEnd;
    let is_c4_planted = !is_round_end && c4_opt.is_some();
    let secs = if is_round_end {
        // CS 1.6 CHudTimer holds at 0:00 after round ends rather than counting down round_restart_delay
        0.0
    } else {
        rules_state.rules.round_timer.max(0.0)
    };
    // CS 1.6 CHudTimer hides when C4 is planted and blinks red when round timer <= 20s
    let color = if is_c4_planted {
        Color::NONE
    } else if !is_round_end && secs <= 20.0 {
        // CS 1.6 CHudTimer steady blink (~0.45s half-period)
        if ((time.elapsed_secs() / 0.45) as u32).is_multiple_of(2) {
            CS_HUD_RED
        } else {
            CS_HUD_AMBER
        }
    } else {
        CS_HUD_AMBER
    };

    let total = secs.ceil() as usize;
    let mins = (total / 60).min(99);
    let m_tens = mins / 10;
    let m_units = mins % 10;
    let rem_s = total % 60;
    let s_tens = rem_s / 10;
    let s_units = rem_s % 10;

    for mat_node in &stopwatch_q {
        set_additive_mat(mats, &mat_node.0, None, Some(color), None);
    }
    for mut dot in &mut colon_q {
        dot.0 = color;
    }
    for (digit, mat_node, mut vis, mut node) in &mut digits_q {
        let (d, show) = match digit.0 {
            0 => (m_tens, !is_c4_planted && m_tens > 0),
            1 => (m_units, !is_c4_planted),
            2 => (s_tens, !is_c4_planted),
            _ => (s_units, !is_c4_planted),
        };
        if digit.0 == 0 {
            node.display = if show { Display::Flex } else { Display::None };
        }
        *vis = if show {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        set_additive_mat(mats, &mat_node.0, Some(&atlas.digits[d]), Some(color), None);
    }
}

#[inline]
fn weapon_has_ammo(item: &crate::combat::weapon::WeaponSlotData) -> bool {
    let Some(id) = item.id else {
        return false;
    };
    if id == WeaponId::Knife || id == WeaponId::C4 {
        return true;
    }
    let def = get_weapon_def(id);
    if def.uses_clip {
        item.clip.max(0) + item.reserve.max(0) > 0
    } else {
        item.reserve.max(item.clip).max(0) > 0
    }
}

#[allow(clippy::type_complexity, clippy::too_many_lines)]
fn update_hud_weapon_menu_system(
    atlas_opt: Option<Res<HudAtlas>>,
    mut additive_mats_opt: Option<ResMut<Assets<HudAdditiveMaterial>>>,
    pending_opt: Option<Res<PendingWeaponSelection>>,
    inv_query: Query<&PlayerWeaponInventory>,
    mut root_query: Query<&mut Visibility, With<HudWeaponMenuRoot>>,
    icon_query: Query<
        (&HudWeaponBucketIcon, &MaterialNode<HudAdditiveMaterial>),
        Without<HudSlotCardSprite>,
    >,
    mut slot_nodes: ParamSet<(
        Query<(&HudSlotInactiveContainer, &mut Node)>,
        Query<(&HudSlotActiveContainer, &mut Node)>,
        Query<(&HudSlotInactiveBox, &mut Node, &mut BackgroundColor)>,
        Query<(&HudSlotCard, &mut Node)>,
        Query<
            (&HudSlotCardSprite, &MaterialNode<HudAdditiveMaterial>),
            Without<HudWeaponBucketIcon>,
        >,
        Query<(&HudSlotCardSelection, &mut Visibility), Without<HudWeaponMenuRoot>>,
        Query<(&HudSlotCardAmmoTrack, &mut Visibility), Without<HudWeaponMenuRoot>>,
        Query<(&HudSlotCardAmmoFill, &mut Node, &mut BackgroundColor)>,
    )>,
) {
    let show = pending_opt.as_ref().is_some_and(|p| p.open);
    for mut vis in &mut root_query {
        let target = if show {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *vis != target {
            *vis = target;
        }
    }
    if !show {
        return;
    }
    let (Some(atlas), Some(mats), Some(pending), Ok(inv)) = (
        atlas_opt,
        additive_mats_opt.as_deref_mut(),
        pending_opt,
        inv_query.get_single(),
    ) else {
        return;
    };

    let sel_slot = pending.slot;
    let sel_row = pending.bucket_idx;

    for (bucket_icon, mat_node) in &icon_query {
        let b_idx = (bucket_icon.0.saturating_sub(1) as usize).min(4);
        let has_any = !inv.bucket_weapons[b_idx].is_empty();
        let color = if sel_slot == bucket_icon.0 {
            Color::srgba(1.0, 0.78, 0.0, 0.95)
        } else if has_any {
            CS_HUD_AMBER
        } else {
            Color::srgba(1.0, 0.65, 0.0, 0.25)
        };
        set_additive_mat(mats, &mat_node.0, None, Some(color), None);
    }

    for (c, mut node) in &mut slot_nodes.p0() {
        node.display = if c.0 == sel_slot {
            Display::None
        } else {
            Display::Flex
        };
    }
    for (c, mut node) in &mut slot_nodes.p1() {
        node.display = if c.0 == sel_slot {
            Display::Flex
        } else {
            Display::None
        };
    }
    for (b, mut node, mut bg) in &mut slot_nodes.p2() {
        let b_idx = (b.0.saturating_sub(1) as usize).min(4);
        let len = inv.bucket_weapons[b_idx].len().min(MAX_CARDS_PER_COL);
        node.display = if b.1 < len {
            if let Some(item) = inv.bucket_weapons[b_idx].get(b.1) {
                bg.0 = if weapon_has_ammo(item) {
                    Color::srgba(1.0, 160.0 / 255.0, 0.0, 0.20)
                } else {
                    Color::srgba(1.0, 16.0 / 255.0, 16.0 / 255.0, 0.35)
                };
            }
            Display::Flex
        } else {
            Display::None
        };
    }
    for (c, mut node) in &mut slot_nodes.p3() {
        let b_idx = (c.0.saturating_sub(1) as usize).min(4);
        let len = inv.bucket_weapons[b_idx].len().min(MAX_CARDS_PER_COL);
        node.display = if c.0 == sel_slot && c.1 < len {
            Display::Flex
        } else {
            Display::None
        };
    }

    for (s, mat_node) in &slot_nodes.p4() {
        if s.0 != sel_slot {
            continue;
        }
        let b_idx = (s.0.saturating_sub(1) as usize).min(4);
        if let Some(item) = inv.bucket_weapons[b_idx].get(s.1)
            && let Some(id) = item.id
            && let Some(card) = atlas.weapon_cards.get(&id)
        {
            let is_selected = s.1 == sel_row;
            let has_ammo = weapon_has_ammo(item);
            let tex = if is_selected {
                &card.selected
            } else {
                &card.normal
            };
            let color = if !has_ammo {
                CS_HUD_RED
            } else if is_selected {
                Color::srgba(1.0, 0.78, 0.05, 0.96)
            } else {
                CS_HUD_AMBER
            };
            set_additive_mat(mats, &mat_node.0, Some(tex), Some(color), None);
        }
    }

    for (sel, mut vis) in &mut slot_nodes.p5() {
        *vis = if sel.0 == sel_slot && sel.1 == sel_row {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }

    for (trk, mut vis) in &mut slot_nodes.p6() {
        let b_idx = (trk.0.saturating_sub(1) as usize).min(4);
        let visible = trk.0 == sel_slot
            && inv.bucket_weapons[b_idx]
                .get(trk.1)
                .and_then(|it| it.id)
                .is_some_and(|id| id != WeaponId::Knife);
        *vis = if visible {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }

    for (fill, mut node, mut bg) in &mut slot_nodes.p7() {
        if fill.0 != sel_slot {
            continue;
        }
        let b_idx = (fill.0.saturating_sub(1) as usize).min(4);
        if let Some(item) = inv.bucket_weapons[b_idx].get(fill.1)
            && let Some(id) = item.id
            && id != WeaponId::Knife
        {
            let def = get_weapon_def(id);
            let (total, max_total) = if def.uses_clip {
                (
                    (item.clip.max(0) + item.reserve.max(0)) as f32,
                    (def.clip_size + def.max_reserve).max(1) as f32,
                )
            } else {
                let count = item.reserve.max(item.clip).max(0) as f32;
                (count, def.max_reserve.max(1) as f32)
            };
            let ratio = (total / max_total).clamp(0.0, 1.0);
            node.width = Val::Px(if total > 0.0 {
                (ratio * 20.0).max(3.0)
            } else {
                0.0
            });
            bg.0 = if total > 0.0 {
                Color::srgba(0.0, 0.88, 0.0, 0.95)
            } else {
                CS_HUD_RED
            };
        }
    }
}

#[derive(Default)]
struct HudMoneyAnimState {
    prev_money: Option<i32>,
    delta: i32,
    fade_timer: f32,
}

#[allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    clippy::type_complexity
)]
fn update_hud_money_system(
    time: Res<Time>,
    atlas_opt: Option<Res<HudAtlas>>,
    mut additive_mats_opt: Option<ResMut<Assets<HudAdditiveMaterial>>>,
    mut blink_acct: ResMut<HudBlinkAcct>,
    player_query: Query<&PlayerController>,
    mut anim_state: Local<HudMoneyAnimState>,
    dollar_q: Query<
        &MaterialNode<HudAdditiveMaterial>,
        (
            With<HudMoneyDollar>,
            Without<HudMoneyDigit>,
            Without<HudMoneyDeltaSign>,
            Without<HudMoneyDeltaDigit>,
        ),
    >,
    mut money_digits: Query<
        (
            &HudMoneyDigit,
            &MaterialNode<HudAdditiveMaterial>,
            &mut Visibility,
        ),
        (Without<HudMoneyDeltaDigit>, Without<HudMoneyDeltaRoot>),
    >,
    mut delta_root: Query<
        &mut Visibility,
        (
            With<HudMoneyDeltaRoot>,
            Without<HudMoneyDigit>,
            Without<HudMoneyDeltaSign>,
            Without<HudMoneyDeltaDigit>,
        ),
    >,
    delta_sign: Query<
        (&MaterialNode<HudAdditiveMaterial>, &mut Node),
        (
            With<HudMoneyDeltaSign>,
            Without<HudMoneyDigit>,
            Without<HudMoneyDollar>,
            Without<HudMoneyDeltaDigit>,
        ),
    >,
    mut delta_digits: Query<
        (
            &HudMoneyDeltaDigit,
            &MaterialNode<HudAdditiveMaterial>,
            &mut Visibility,
        ),
        (
            Without<HudMoneyDigit>,
            Without<HudMoneyDeltaRoot>,
            Without<HudMoneyDollar>,
            Without<HudMoneyDeltaSign>,
        ),
    >,
) {
    let (Some(atlas), Some(mats)) = (atlas_opt, additive_mats_opt.as_deref_mut()) else {
        return;
    };
    let Ok(player) = player_query.get_single() else {
        return;
    };

    let clamped = player.money.clamp(0, 16000);
    if let Some(prev) = anim_state.prev_money {
        if clamped != prev {
            anim_state.delta = clamped - prev;
            anim_state.fade_timer = 5.0;
            anim_state.prev_money = Some(clamped);
        }
    } else {
        anim_state.prev_money = Some(clamped);
    }

    let dt = time.delta_secs();
    if dt > 0.0 && anim_state.fade_timer > 0.0 {
        anim_state.fade_timer -= dt;
        if anim_state.fade_timer <= 0.0 {
            anim_state.fade_timer = 0.0;
            anim_state.delta = 0;
        }
    }
    if dt > 0.0 && blink_acct.timer > 0.0 {
        blink_acct.timer = (blink_acct.timer - dt).max(0.0);
    }

    // CS 1.6 CHudMoney::Draw color & alpha fade over 5.0s + BlinkAcct
    let (mut bal_color, delta_color_opt) = if anim_state.delta != 0 && anim_state.fade_timer > 0.0 {
        let interp = ((5.0 - anim_state.fade_timer) / 5.0).clamp(0.0, 1.0);
        let bal_alpha = 0.90 - interp * (0.90 - 0.62);
        let delta_alpha = (1.0 - interp) * 0.90;

        let default_g = 160.0 / 255.0;
        if anim_state.delta > 0 {
            let bal = Color::srgba(interp, default_g, 0.0, bal_alpha);
            let del = CS_HUD_GREEN.with_alpha(delta_alpha);
            (bal, Some((del, true)))
        } else {
            let g_col = (16.0 / 255.0) + interp * (default_g - 16.0 / 255.0);
            let b_col = (16.0 / 255.0) * (1.0 - interp);
            let bal = Color::srgba(1.0, g_col, b_col, bal_alpha);
            let del = CS_HUD_RED.with_alpha(delta_alpha);
            (bal, Some((del, false)))
        }
    } else {
        (CS_HUD_AMBER, None)
    };
    if blink_acct.timer > 0.0 && ((blink_acct.timer * 10.0) as u32).is_multiple_of(2) {
        bal_color = CS_HUD_RED;
    }

    for mat_node in &dollar_q {
        set_additive_mat(mats, &mat_node.0, None, Some(bal_color), None);
    }

    let money = clamped as usize;
    for (digit, mat_node, mut vis) in &mut money_digits {
        let (d, show) = digit_at_and_visible(money, digit.0, 5, true);
        set_additive_mat(
            mats,
            &mat_node.0,
            Some(&atlas.digits[d]),
            Some(bal_color),
            None,
        );
        *vis = if show {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }

    if let Some((d_color, is_gain)) = delta_color_opt {
        for mut vis in &mut delta_root {
            *vis = Visibility::Inherited;
        }
        let mut delta_sign_mut = delta_sign;
        for (mat_node, mut sign_node) in &mut delta_sign_mut {
            if is_gain {
                set_additive_mat(mats, &mat_node.0, Some(&atlas.plus), Some(d_color), None);
                sign_node.width = Val::Px(17.0);
                sign_node.margin = UiRect::right(Val::Px(5.0));
            } else {
                set_additive_mat(mats, &mat_node.0, Some(&atlas.minus), Some(d_color), None);
                sign_node.width = Val::Px(13.0);
                sign_node.margin = UiRect::right(Val::Px(9.0));
            }
        }
        let abs_delta = anim_state.delta.unsigned_abs() as usize;
        for (digit, mat_node, mut vis) in &mut delta_digits {
            let (d, show) = digit_at_and_visible(abs_delta, digit.0, 5, true);
            set_additive_mat(
                mats,
                &mat_node.0,
                Some(&atlas.digits[d]),
                Some(d_color),
                None,
            );
            *vis = if show {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
        }
    } else {
        for mut vis in &mut delta_root {
            *vis = Visibility::Hidden;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn update_hud_scenario_system(
    time: Res<Time>,
    mut additive_mats_opt: Option<ResMut<Assets<HudAdditiveMaterial>>>,
    rules_state: Res<text_channels::CsGameRulesState>,
    player_query: Query<&PlayerController>,
    inv_query: Query<&PlayerWeaponInventory>,
    planted_c4: Query<&PlantedC4>,
    mut status_query: Query<(
        &HudStatusIcon,
        &MaterialNode<HudAdditiveMaterial>,
        &mut Node,
        &mut Visibility,
    )>,
) {
    let (Ok(player), Some(mats)) = (player_query.get_single(), additive_mats_opt.as_deref_mut())
    else {
        return;
    };
    let has_c4 = inv_query
        .get_single()
        .is_ok_and(|inv| inv.slot5.id == Some(WeaponId::C4));
    let is_planted = !planted_c4.is_empty();
    let c4_blink = player.in_bomb_zone && ((time.elapsed_secs() * 10.0) as u32).is_multiple_of(2);

    for (icon, mat_node, mut node, mut vis) in &mut status_query {
        let (active, color) = match icon.0 {
            StatusIconKind::BuyZone => (
                rules_state
                    .rules
                    .can_team_buy(player.team, player.in_buy_zone),
                CS_HUD_C4_GREEN,
            ),
            StatusIconKind::C4 => (
                has_c4 && !is_planted,
                if c4_blink {
                    CS_HUD_RED
                } else {
                    CS_HUD_C4_GREEN
                },
            ),
            StatusIconKind::Defuser => (
                player.team == goldhub_game_cstrike::CsTeam::CounterTerrorist && player.has_defuser,
                CS_HUD_C4_GREEN,
            ),
            StatusIconKind::Rescue => (player.in_rescue_zone, CS_HUD_C4_GREEN),
            StatusIconKind::Escape => (player.in_escape_zone, CS_HUD_C4_GREEN),
            StatusIconKind::VipSafety => (player.in_vip_safety_zone, CS_HUD_C4_GREEN),
        };

        let target_disp = if active { Display::Flex } else { Display::None };
        let target_vis = if active {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if node.display != target_disp {
            node.display = target_disp;
        }
        if *vis != target_vis {
            *vis = target_vis;
        }
        if active {
            set_additive_mat(mats, &mat_node.0, None, Some(color), None);
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn update_hud_ammo_system(
    time_opt: Option<Res<Time>>,
    mut fade_state: Local<HudAmmoFadeState>,
    atlas_opt: Option<Res<HudAtlas>>,
    mut additive_mats_opt: Option<ResMut<Assets<HudAdditiveMaterial>>>,
    weapon_query: Query<&ActiveWeaponState>,
    mut ammo_nodes: ParamSet<(
        Query<&mut Visibility, With<HudAmmoRoot>>,
        Query<(
            &HudClipDigit,
            &MaterialNode<HudAdditiveMaterial>,
            &mut Visibility,
            &mut Node,
        )>,
        Query<&mut Node, With<HudAmmoDivider>>,
        Query<(
            &HudReserveDigit,
            &MaterialNode<HudAdditiveMaterial>,
            &mut Visibility,
        )>,
        Query<
            (
                &MaterialNode<HudAdditiveMaterial>,
                &mut Visibility,
                &mut Node,
            ),
            With<HudAmmoCaliberIcon>,
        >,
    )>,
) {
    let (Ok(state), Some(atlas), Some(mats)) = (
        weapon_query.get_single(),
        atlas_opt,
        additive_mats_opt.as_deref_mut(),
    ) else {
        return;
    };

    if state.id == WeaponId::Knife {
        fade_state.prev_weapon = Some(state.id);
        for mut vis in &mut ammo_nodes.p0() {
            *vis = Visibility::Hidden;
        }
        return;
    }
    for mut vis in &mut ammo_nodes.p0() {
        *vis = Visibility::Inherited;
    }

    let dt = time_opt.as_ref().map_or(0.0, |t| t.delta_secs());
    let changed = fade_state.prev_weapon.is_some_and(|w| w != state.id)
        || fade_state.prev_clip.is_some_and(|c| c != state.clip)
        || fade_state.prev_reserve.is_some_and(|r| r != state.reserve);
    if changed {
        fade_state.ammo_fade = 2.0;
    }
    fade_state.prev_weapon = Some(state.id);
    fade_state.prev_clip = Some(state.clip);
    fade_state.prev_reserve = Some(state.reserve);
    fade_state.ammo_fade = (fade_state.ammo_fade - dt * 0.4).max(0.0);

    let def = get_weapon_def(state.id);
    let base_clip_color = if def.uses_clip && state.clip <= 0 {
        CS_HUD_RED
    } else {
        CS_HUD_AMBER
    };
    let clip_color = hud_color_with_fade(base_clip_color, fade_state.ammo_fade);
    let ammo_color = hud_color_with_fade(CS_HUD_AMBER, fade_state.ammo_fade);

    if def.uses_clip {
        let clip = state.clip.clamp(0, 999) as usize;
        for (digit, mat_node, mut vis, mut node) in &mut ammo_nodes.p1() {
            node.display = Display::Flex;
            let (d, show) = digit_at_and_visible(clip, digit.0, 3, true);
            set_additive_mat(
                mats,
                &mat_node.0,
                Some(&atlas.digits[d]),
                Some(clip_color),
                None,
            );
            *vis = if show {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
        }
        for mut div_node in &mut ammo_nodes.p2() {
            div_node.display = Display::Flex;
        }
    } else {
        for (_, _, _, mut node) in &mut ammo_nodes.p1() {
            node.display = Display::None;
        }
        for mut div_node in &mut ammo_nodes.p2() {
            div_node.display = Display::None;
        }
    }

    let count_val = if def.uses_clip {
        state.reserve.clamp(0, 999) as usize
    } else {
        state.reserve.max(state.clip).clamp(0, 999) as usize
    };
    for (digit, mat_node, mut vis) in &mut ammo_nodes.p3() {
        let (d, show) = digit_at_and_visible(count_val, digit.0, 3, true);
        set_additive_mat(
            mats,
            &mat_node.0,
            Some(&atlas.digits[d]),
            Some(ammo_color),
            None,
        );
        *vis = if show {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }

    for (mat_node, mut cal_vis, mut cal_node) in &mut ammo_nodes.p4() {
        if let Some(icon) = atlas.ammo_icons.get(&def.caliber) {
            set_additive_mat(mats, &mat_node.0, Some(icon), Some(ammo_color), None);
            if let Some((_, _, w, h)) = def.caliber.hud7_rect() {
                cal_node.width = Val::Px(w as f32);
                cal_node.height = Val::Px(h as f32);
            }
            *cal_vis = Visibility::Inherited;
        } else {
            *cal_vis = Visibility::Hidden;
        }
    }
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn update_hud_bartime_and_flash_system(
    loc_opt: Option<Res<text_channels::CsLocalizationResource>>,
    windows: Query<&Window>,
    player_query: Query<&PlayerController>,
    weapon_query: Query<&ActiveWeaponState>,
    planted_c4_query: Query<&PlantedC4>,
    mut bartime_root: Query<
        &mut Visibility,
        (
            With<HudBarTimeRoot>,
            Without<HudFlashOverlay>,
            Without<HudCenterMessage>,
            Without<HudCenterMessageOutline>,
        ),
    >,
    mut bartime_fill: Query<&mut Node, With<HudBarTimeFill>>,
    mut msg_query: Query<
        (&mut Text, &mut TextFont, &mut Visibility),
        (
            With<HudCenterMessage>,
            Without<HudBarTimeRoot>,
            Without<HudFlashOverlay>,
            Without<HudCenterMessageOutline>,
        ),
    >,
    mut outline_query: Query<
        (&mut Text, &mut TextFont, &mut Visibility),
        (
            With<HudCenterMessageOutline>,
            Without<HudBarTimeRoot>,
            Without<HudFlashOverlay>,
            Without<HudCenterMessage>,
        ),
    >,
    mut flash_query: Query<
        (&mut BackgroundColor, &mut Visibility),
        (
            With<HudFlashOverlay>,
            Without<HudBarTimeRoot>,
            Without<HudCenterMessage>,
            Without<HudCenterMessageOutline>,
        ),
    >,
) {
    let arm_progress = weapon_query
        .get_single()
        .ok()
        .filter(|w| w.c4_arming)
        .map(|w| (w.c4_arm_timer / 3.0).clamp(0.0, 1.0));
    let defuse_progress = planted_c4_query
        .iter()
        .find(|c4| c4.is_being_defused && c4.defuse_duration > 0.0)
        .map(|c4| (c4.defuse_progress / c4.defuse_duration).clamp(0.0, 1.0));
    let bar_progress = arm_progress.or(defuse_progress);

    for mut vis in &mut bartime_root {
        *vis = if bar_progress.is_some() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
    if let Some(prog) = bar_progress {
        for mut fill_node in &mut bartime_fill {
            fill_node.width = Val::Percent(prog * 100.0);
        }
    }

    if let Ok(player) = player_query.get_single() {
        let win_h = windows.get_single().map_or(768.0, Window::height);
        let engine_size = text_channels::HudFontResources::engine_em_size_for_height(win_h);
        let show_msg = player.center_hud_timer > 0.0 && !player.center_hud_msg.is_empty();
        let localized_msg = if show_msg {
            Some(
                loc_opt
                    .as_deref()
                    .map_or(player.center_hud_msg.as_str(), |l| {
                        l.tr(&player.center_hud_msg)
                    }),
            )
        } else {
            None
        };

        for (mut txt, mut font, mut vis) in &mut msg_query {
            if let Some(localized) = localized_msg {
                if **txt != localized {
                    (**txt) = localized.to_string();
                }
                if (font.font_size - engine_size).abs() > f32::EPSILON {
                    font.font_size = engine_size;
                }
                *vis = Visibility::Inherited;
            } else {
                *vis = Visibility::Hidden;
            }
        }
        for (mut txt, mut font, mut vis) in &mut outline_query {
            if let Some(localized) = localized_msg {
                if **txt != localized {
                    (**txt) = localized.to_string();
                }
                if (font.font_size - engine_size).abs() > f32::EPSILON {
                    font.font_size = engine_size;
                }
                *vis = Visibility::Inherited;
            } else {
                *vis = Visibility::Hidden;
            }
        }

        let alpha = player.current_flash_fraction();
        for (mut bg, mut vis) in &mut flash_query {
            if alpha > 0.002 {
                bg.0 = Color::srgba(1.0, 1.0, 1.0, alpha);
                *vis = Visibility::Inherited;
            } else {
                *vis = Visibility::Hidden;
            }
        }
    }
}

/// Updates right-side weapon / ammo / equipment pickup history stack (`CHudHistoryResource` parity).
#[allow(clippy::option_if_let_else)]
pub fn update_hud_pickup_history_system(
    time: Res<Time>,
    atlas_opt: Option<Res<HudAtlas>>,
    mut additive_mats_opt: Option<ResMut<Assets<HudAdditiveMaterial>>>,
    mut pickup_events: EventReader<ItemPickupEvent>,
    mut history: ResMut<HudHistoryResource>,
    inv_query: Query<&PlayerWeaponInventory>,
    mut slot_query: Query<(
        &HudPickupSlot,
        &MaterialNode<HudAdditiveMaterial>,
        &mut Node,
        &mut Visibility,
    )>,
) {
    let dt = time.delta_secs();
    if dt > 0.0 {
        for entry in &mut history.entries {
            entry.lifetime += dt;
        }
        history.entries.retain(|e| e.lifetime < 5.0);
    }

    let has_c4 = inv_query
        .get_single()
        .is_ok_and(|inv| inv.slot5.id == Some(WeaponId::C4));

    if let Some(ref atlas) = atlas_opt {
        for ev in pickup_events.read() {
            let entry_opt = if let Some(wid) = ev.weapon_id {
                atlas
                    .weapon_cards
                    .get(&wid)
                    .map(|c| (c.normal.clone(), Vec2::new(c.width as f32, c.height as f32)))
                    .or_else(|| {
                        (wid == WeaponId::C4)
                            .then(|| (atlas.c4_icon.clone(), Vec2::new(32.0, 32.0)))
                    })
            } else if let Some(cal) = ev.ammo_caliber {
                atlas.ammo_icons.get(&cal).map(|img| {
                    let size = cal.hud7_rect().map_or(Vec2::splat(24.0), |(_, _, w, h)| {
                        Vec2::new(w as f32, h as f32)
                    });
                    (img.clone(), size)
                })
            } else if ev.is_defuser {
                Some((atlas.defuser_icon.clone(), Vec2::new(32.0, 32.0)))
            } else if ev.is_kevlar {
                Some((atlas.suit_full.clone(), Vec2::new(24.0, 24.0)))
            } else {
                None
            };

            if let Some((img, size)) = entry_opt {
                // Dropping C4 turns existing C4 history entry red instead of adding a duplicate,
                // while picking up C4 always appends a new entry and restores existing ones to amber.
                if ev.weapon_id == Some(WeaponId::C4)
                    && !has_c4
                    && let Some(existing) = history
                        .entries
                        .iter_mut()
                        .find(|e| e.weapon_id == Some(WeaponId::C4))
                {
                    existing.lifetime = 0.0;
                    continue;
                }
                history.entries.insert(
                    0,
                    PickupHistoryEntry {
                        weapon_id: ev.weapon_id,
                        image: img,
                        size,
                        lifetime: 0.0,
                    },
                );
                if history.entries.len() > 12 {
                    history.entries.truncate(12);
                }
            }
        }
    }

    let Some(mats) = additive_mats_opt.as_deref_mut() else {
        return;
    };
    for (slot, mat_node, mut node, mut vis) in &mut slot_query {
        if let Some(entry) = history.entries.get(slot.0) {
            let fade = ((5.0 - entry.lifetime) * 80.0 / 255.0).clamp(0.0, 1.0);
            let base_col = if entry.weapon_id == Some(WeaponId::C4) && !has_c4 {
                CS_HUD_RED
            } else {
                CS_HUD_AMBER
            };
            node.width = Val::Px(entry.size.x);
            node.height = Val::Px(entry.size.y);
            set_additive_mat(
                mats,
                &mat_node.0,
                Some(&entry.image),
                Some(base_col.with_alpha(0.85 * fade)),
                None,
            );
            *vis = Visibility::Inherited;
        } else {
            *vis = Visibility::Hidden;
        }
    }
}

#[allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    clippy::type_complexity
)]
fn update_dynamic_crosshair_system(
    time: Res<Time>,
    mode: Res<CameraControlMode>,
    perspective: Res<CameraPerspective>,
    cvars: Res<CrosshairCvars>,
    mut dyn_state: ResMut<CrosshairDynamicState>,
    player_query: Query<&PlayerController>,
    weapon_query: Query<(&ActiveWeaponState, &PlayerRecoil)>,
    mut root_query: Query<&mut Visibility, (With<CrosshairRoot>, Without<HudSniperScopeRoot>)>,
    mut scope_query: Query<&mut Visibility, (With<HudSniperScopeRoot>, Without<CrosshairRoot>)>,
    mut top_query: Query<
        (&mut Node, &mut BackgroundColor),
        (
            With<CrosshairTop>,
            Without<CrosshairBottom>,
            Without<CrosshairLeft>,
            Without<CrosshairRight>,
        ),
    >,
    mut bottom_query: Query<
        (&mut Node, &mut BackgroundColor),
        (
            With<CrosshairBottom>,
            Without<CrosshairTop>,
            Without<CrosshairLeft>,
            Without<CrosshairRight>,
        ),
    >,
    mut left_query: Query<
        (&mut Node, &mut BackgroundColor),
        (
            With<CrosshairLeft>,
            Without<CrosshairTop>,
            Without<CrosshairBottom>,
            Without<CrosshairRight>,
        ),
    >,
    mut right_query: Query<
        (&mut Node, &mut BackgroundColor),
        (
            With<CrosshairRight>,
            Without<CrosshairTop>,
            Without<CrosshairBottom>,
            Without<CrosshairLeft>,
        ),
    >,
) {
    let Ok(mut root_vis) = root_query.get_single_mut() else {
        return;
    };

    let first_person_player =
        *mode == CameraControlMode::Player && *perspective == CameraPerspective::FirstPerson;
    let default_state = ActiveWeaponState::default();
    let default_recoil = PlayerRecoil::default();
    let (state, recoil) = weapon_query
        .get_single()
        .unwrap_or((&default_state, &default_recoil));

    let is_sniper = state.id.is_sniper_scope();
    let scope_active = first_person_player && is_sniper && state.current_fov <= 40.5;
    for mut s_vis in &mut scope_query {
        let target = if scope_active {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *s_vis != target {
            *s_vis = target;
        }
    }

    if !first_person_player || !state.id.has_crosshair() || scope_active {
        *root_vis = Visibility::Hidden;
        return;
    }
    *root_vis = Visibility::Inherited;

    let Ok(player) = player_query.get_single() else {
        return;
    };

    let base_min_dist = match cvars.size {
        CrosshairSize::Small => 4.0,
        CrosshairSize::Medium => 6.0,
        CrosshairSize::Large => 8.0,
        CrosshairSize::Auto => {
            if player.sim.current.is_ducking {
                4.0
            } else {
                6.0
            }
        }
    };
    if dyn_state.last_weapon != Some(state.id) {
        dyn_state.last_weapon = Some(state.id);
        dyn_state.last_clip = state.clip;
        dyn_state.distance = base_min_dist;
    } else if state.clip < dyn_state.last_clip {
        dyn_state.distance = (dyn_state.distance + 4.0).min(24.0);
        dyn_state.last_clip = state.clip;
    } else {
        dyn_state.last_clip = state.clip;
    }

    dyn_state.accum_dt += time.delta_secs();
    if dyn_state.accum_dt >= 0.01 {
        let steps = (dyn_state.accum_dt / 0.01).floor();
        dyn_state.accum_dt -= steps * 0.01;
        dyn_state.distance = (dyn_state.distance - steps * 0.13).max(base_min_dist);
    }

    let speed_gap = if player.sim.current.on_ground {
        (player.sim.current.horizontal_speed() * 0.035).min(12.0)
    } else {
        14.0
    };
    let recoil_gap = (recoil.punch_pitch.abs() * 6.0).min(16.0);
    let total_gap = (dyn_state.distance + speed_gap + recoil_gap).round();
    let half_thick = Val::Px(-CROSSHAIR_LINE_THICK * 0.5);
    let line_len = match cvars.size {
        CrosshairSize::Small => 7.0,
        CrosshairSize::Medium | CrosshairSize::Auto => CROSSHAIR_LINE_LEN,
        CrosshairSize::Large => 12.0,
    };
    let color = if player.nvg_on {
        Color::srgba(250.0 / 255.0, 50.0 / 255.0, 50.0 / 255.0, 0.85)
    } else if cvars.translucent {
        cvars.color
    } else {
        cvars.color.with_alpha(1.0)
    };

    for (mut n, mut bg) in &mut top_query {
        n.top = Val::Px(-total_gap - line_len);
        n.left = half_thick;
        n.height = Val::Px(line_len);
        bg.0 = color;
    }
    for (mut n, mut bg) in &mut bottom_query {
        n.top = Val::Px(total_gap);
        n.left = half_thick;
        n.height = Val::Px(line_len);
        bg.0 = color;
    }
    for (mut n, mut bg) in &mut left_query {
        n.left = Val::Px(-total_gap - line_len);
        n.top = half_thick;
        n.width = Val::Px(line_len);
        bg.0 = color;
    }
    for (mut n, mut bg) in &mut right_query {
        n.left = Val::Px(total_gap);
        n.top = half_thick;
        n.width = Val::Px(line_len);
        bg.0 = color;
    }
}

fn update_hud_death_notice_system(
    time: Res<Time>,
    mut events: EventReader<DeathNoticeEvent>,
    mut pool: ResMut<HudDeathNoticePool>,
    mut rows: Query<(
        &HudDeathNoticeRow,
        &mut Text,
        &mut TextColor,
        &mut Visibility,
    )>,
) {
    let dt = time.delta_secs();
    if dt > 0.0 {
        for e in &mut pool.entries {
            e.lifetime += dt;
        }
        pool.entries.retain(|e| e.lifetime < 6.0);
    }

    for ev in events.read() {
        let hs = if ev.headshot { " [HS]" } else { "" };
        let text = if ev.killer.is_empty() {
            format!("{} died ({})", ev.victim, ev.weapon)
        } else {
            format!("{} [{}]{} {}", ev.killer, ev.weapon, hs, ev.victim)
        };
        let color = match ev.killer_team {
            goldhub_game_cstrike::CsTeam::Terrorist => Color::srgb(1.0, 0.28, 0.25),
            goldhub_game_cstrike::CsTeam::CounterTerrorist => Color::srgb(0.45, 0.68, 1.0),
            _ => CS_HUD_AMBER,
        };
        pool.entries.insert(
            0,
            DeathNoticeEntry {
                text,
                color,
                lifetime: 0.0,
            },
        );
        if pool.entries.len() > 4 {
            pool.entries.truncate(4);
        }
    }

    for (row, mut txt, mut col, mut vis) in &mut rows {
        if let Some(entry) = pool.entries.get(row.0) {
            if **txt != entry.text {
                (**txt).clone_from(&entry.text);
            }
            col.0 = entry.color;
            *vis = Visibility::Inherited;
        } else {
            *vis = Visibility::Hidden;
        }
    }
}

fn update_hud_scoreboard_system(
    keyboard: Res<ButtonInput<KeyCode>>,
    rules_state: Res<text_channels::CsGameRulesState>,
    player_query: Query<&PlayerController>,
    mut root_q: Query<&mut Visibility, With<HudScoreboardRoot>>,
    mut body_q: Query<&mut Text, With<HudScoreboardBody>>,
) {
    let show = keyboard.pressed(KeyCode::Tab);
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
    if !show {
        return;
    }

    let Ok(player) = player_query.get_single() else {
        return;
    };
    let team_label = match player.team {
        goldhub_game_cstrike::CsTeam::Terrorist => "Terrorists",
        goldhub_game_cstrike::CsTeam::CounterTerrorist => "Counter-Terrorists",
        _ => "Spectator",
    };
    let text = format!(
        "Counter-Strike 1.6  |  CT {} : {} T\n\
         --------------------------------------------------------------\n\
         {:<24} {:>8} {:>8} {:>10}\n\
         --------------------------------------------------------------\n\
         [{team_label}]\n\
         {:<24} {:>8} {:>8} {:>10}",
        rules_state.rules.ct_score,
        rules_state.rules.t_score,
        "Player",
        "Score",
        "Deaths",
        "Latency",
        "LocalPlayer",
        0,
        0,
        "0 ms",
    );
    for mut body in &mut body_q {
        if **body != text {
            (**body).clone_from(&text);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn update_hud_nightvision_system(
    mut commands: Commands,
    keyboard: Res<ButtonInput<KeyCode>>,
    console: Res<text_channels::ConsoleOverlayState>,
    mut player_query: Query<&mut PlayerController>,
    mut overlay_q: Query<&mut Visibility, With<HudNvgOverlay>>,
    search_paths: Option<Res<GameSearchPaths>>,
    mut audio_bank: Option<ResMut<crate::audio::GoldSrcAudioBank>>,
    mut audio_sources: Option<ResMut<Assets<AudioSource>>>,
) {
    let Ok(mut player) = player_query.get_single_mut() else {
        return;
    };
    if !console.open
        && keyboard.just_pressed(KeyCode::KeyN)
        && player.has_nvg
        && player.health > 0.0
    {
        player.nvg_on = !player.nvg_on;
        let snd = if player.nvg_on {
            "items/nvg_on.wav"
        } else {
            "items/nvg_off.wav"
        };
        if let (Some(paths), Some(bank), Some(sources)) = (
            search_paths.as_ref(),
            audio_bank.as_deref_mut(),
            audio_sources.as_deref_mut(),
        ) && let Some(h) = bank.get_or_load_sound(snd, &paths.dirs, sources)
        {
            commands.spawn((AudioPlayer::new(h), PlaybackSettings::DESPAWN));
        }
    }
    if !player.has_nvg || player.health <= 0.0 {
        player.nvg_on = false;
    }
    for mut vis in &mut overlay_q {
        let target = if player.nvg_on {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *vis != target {
            *vis = target;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_leading_zero_suppression_across_widths() {
        assert_eq!(digit_at_and_visible(64, 0, 3, true), (0, false));
        assert_eq!(digit_at_and_visible(64, 1, 3, true), (6, true));
        assert_eq!(digit_at_and_visible(64, 2, 3, true), (4, true));

        assert_eq!(digit_at_and_visible(0, 0, 3, true), (0, false));
        assert_eq!(digit_at_and_visible(0, 1, 3, true), (0, false));
        assert_eq!(digit_at_and_visible(0, 2, 3, true), (0, true));

        assert_eq!(digit_at_and_visible(800, 0, 5, true), (0, false));
        assert_eq!(digit_at_and_visible(800, 1, 5, true), (0, false));
        assert_eq!(digit_at_and_visible(800, 2, 5, true), (8, true));
    }

    #[test]
    fn test_weapon_card_specs_cover_all_weapons() {
        for wid in WeaponId::all() {
            assert!(
                WEAPON_CARD_SPECS.iter().any(|spec| spec.0 == wid),
                "Missing HUD card spec for {wid:?}"
            );
        }
    }

    fn dummy_test_atlas(
        dummy_img: Handle<Image>,
        minus_handle: Handle<Image>,
        plus_handle: Handle<Image>,
    ) -> HudAtlas {
        HudAtlas {
            digits: std::array::from_fn(|_| dummy_img.clone()),
            divider: dummy_img.clone(),
            cross: dummy_img.clone(),
            suit_full: dummy_img.clone(),
            suit_empty: dummy_img.clone(),
            suithelmet_full: dummy_img.clone(),
            suithelmet_empty: dummy_img.clone(),
            flash_empty: dummy_img.clone(),
            flash_full: dummy_img.clone(),
            flash_beam: dummy_img.clone(),
            dollar: dummy_img.clone(),
            minus: minus_handle,
            plus: plus_handle,
            c4_icon: dummy_img.clone(),
            defuser_icon: dummy_img.clone(),
            buyzone_icon: dummy_img.clone(),
            rescue_icon: dummy_img.clone(),
            escape_icon: dummy_img.clone(),
            vipsafety_icon: dummy_img.clone(),
            stopwatch: dummy_img.clone(),
            buckets: std::array::from_fn(|_| dummy_img.clone()),
            selection_frame: None,
            sniper_scope: None,
            scope_bezel: dummy_img,
            ammo_icons: HashMap::new(),
            weapon_cards: HashMap::new(),
        }
    }

    #[test]
    fn test_hud_health_cross_and_digits_color_sync() {
        let mut app = App::new();
        app.add_plugins(bevy::time::TimePlugin);
        app.insert_resource(Assets::<HudAdditiveMaterial>::default());

        let dummy_img = Handle::default();
        app.insert_resource(dummy_test_atlas(
            dummy_img.clone(),
            dummy_img.clone(),
            dummy_img.clone(),
        ));

        let cross_mat = app
            .world_mut()
            .resource_mut::<Assets<HudAdditiveMaterial>>()
            .add(HudAdditiveMaterial::new(dummy_img.clone(), CS_HUD_AMBER));
        let digit_mat = app
            .world_mut()
            .resource_mut::<Assets<HudAdditiveMaterial>>()
            .add(HudAdditiveMaterial::new(dummy_img, CS_HUD_AMBER));

        let cross_ent = app
            .world_mut()
            .spawn((HudHealthCrossIcon, MaterialNode(cross_mat.clone())))
            .id();

        let digit_ent = app
            .world_mut()
            .spawn((
                HudHealthDigit(2),
                MaterialNode(digit_mat.clone()),
                Visibility::Inherited,
            ))
            .id();

        let player_ent = app
            .world_mut()
            .spawn(PlayerController {
                health: 100.0,
                ..default()
            })
            .id();

        app.add_systems(Update, update_hud_health_armor_system);
        app.update();

        // Full HP -> amber cross and digits
        let mats = app.world().resource::<Assets<HudAdditiveMaterial>>();
        assert_eq!(
            mats.get(
                app.world()
                    .get::<MaterialNode<HudAdditiveMaterial>>(cross_ent)
                    .unwrap()
                    .id()
            )
            .unwrap()
            .uniform
            .color,
            LinearRgba::from(CS_HUD_AMBER.with_alpha(HUD_MIN_ALPHA))
        );
        assert_eq!(
            mats.get(
                app.world()
                    .get::<MaterialNode<HudAdditiveMaterial>>(digit_ent)
                    .unwrap()
                    .id()
            )
            .unwrap()
            .uniform
            .color,
            LinearRgba::from(CS_HUD_AMBER.with_alpha(HUD_MIN_ALPHA))
        );

        // Low HP (<= 25) -> cross and digits turn red in sync
        app.world_mut()
            .get_mut::<PlayerController>(player_ent)
            .unwrap()
            .health = 20.0;
        app.update();

        let mats = app.world().resource::<Assets<HudAdditiveMaterial>>();
        let expected_red = LinearRgba::from(CS_HUD_RED);
        let cross_c = mats.get(&cross_mat).unwrap().uniform.color;
        assert_eq!(
            (cross_c.red, cross_c.green, cross_c.blue),
            (expected_red.red, expected_red.green, expected_red.blue)
        );
        assert!(cross_c.alpha >= expected_red.alpha);
        assert_eq!(mats.get(&digit_mat).unwrap().uniform.color, cross_c);
    }

    #[test]
    fn test_hud_pickup_history_stack_and_fade() {
        let mut app = App::new();
        app.add_plugins(bevy::time::TimePlugin);
        app.insert_resource(Assets::<HudAdditiveMaterial>::default());
        app.init_resource::<HudHistoryResource>();
        app.add_event::<ItemPickupEvent>();

        let dummy_img = Handle::default();
        app.insert_resource(dummy_test_atlas(
            dummy_img.clone(),
            dummy_img.clone(),
            dummy_img.clone(),
        ));

        let slot_mat = app
            .world_mut()
            .resource_mut::<Assets<HudAdditiveMaterial>>()
            .add(HudAdditiveMaterial::new(dummy_img, CS_HUD_AMBER));
        let slot0 = app
            .world_mut()
            .spawn((
                HudPickupSlot(0),
                MaterialNode(slot_mat),
                Node::default(),
                Visibility::Hidden,
            ))
            .id();

        app.add_systems(Update, update_hud_pickup_history_system);

        app.world_mut().send_event(ItemPickupEvent {
            weapon_id: Some(WeaponId::C4),
            ammo_caliber: None,
            is_defuser: false,
            is_kevlar: false,
        });
        app.update();

        assert_eq!(
            *app.world().get::<Visibility>(slot0).unwrap(),
            Visibility::Inherited
        );
        let history = app.world().resource::<HudHistoryResource>();
        assert_eq!(history.entries.len(), 1);
        assert_eq!(history.entries[0].size, Vec2::new(32.0, 32.0));
        assert_eq!(history.entries[0].lifetime, 0.0);
    }

    #[test]
    fn test_hud_money_delta_animation_show_and_fade() {
        let mut app = App::new();
        app.init_resource::<Time>();
        app.init_resource::<HudBlinkAcct>();
        app.insert_resource(Assets::<HudAdditiveMaterial>::default());

        let dummy_img = Handle::default();
        let minus_handle = Handle::weak_from_u128(0x1111_2222);
        let plus_handle = Handle::weak_from_u128(0x3333_4444);
        app.insert_resource(dummy_test_atlas(
            dummy_img.clone(),
            minus_handle.clone(),
            plus_handle,
        ));

        let player_ent = app
            .world_mut()
            .spawn(PlayerController {
                money: 10000,
                ..default()
            })
            .id();
        let delta_root = app
            .world_mut()
            .spawn((HudMoneyDeltaRoot, Visibility::Hidden))
            .id();
        let sign_mat = app
            .world_mut()
            .resource_mut::<Assets<HudAdditiveMaterial>>()
            .add(HudAdditiveMaterial::new(dummy_img.clone(), CS_HUD_AMBER));
        let delta_digit_mat = app
            .world_mut()
            .resource_mut::<Assets<HudAdditiveMaterial>>()
            .add(HudAdditiveMaterial::new(dummy_img.clone(), CS_HUD_AMBER));
        let dollar_mat = app
            .world_mut()
            .resource_mut::<Assets<HudAdditiveMaterial>>()
            .add(HudAdditiveMaterial::new(dummy_img, CS_HUD_AMBER));
        let _delta_sign = app
            .world_mut()
            .spawn((
                HudMoneyDeltaSign,
                MaterialNode(sign_mat.clone()),
                Node::default(),
            ))
            .id();
        let delta_digit = app
            .world_mut()
            .spawn((
                HudMoneyDeltaDigit(2),
                MaterialNode(delta_digit_mat),
                Visibility::Hidden,
            ))
            .id();
        let _dollar_ent = app
            .world_mut()
            .spawn((HudMoneyDollar, MaterialNode(dollar_mat.clone())))
            .id();

        app.add_systems(Update, update_hud_money_system);
        // Frame 1 initializes prev_money without triggering delta popup
        app.update();
        assert_eq!(
            *app.world().get::<Visibility>(delta_root).unwrap(),
            Visibility::Hidden
        );

        // Penalty deducts $200 -> red delta row + red `$` appears
        app.world_mut()
            .get_mut::<PlayerController>(player_ent)
            .unwrap()
            .money = 9800;
        app.update();
        assert_eq!(
            *app.world().get::<Visibility>(delta_root).unwrap(),
            Visibility::Inherited
        );
        let mats = app.world().resource::<Assets<HudAdditiveMaterial>>();
        assert_eq!(mats.get(&sign_mat).unwrap().texture, minus_handle);
        assert_eq!(
            *app.world().get::<Visibility>(delta_digit).unwrap(),
            Visibility::Inherited
        );
        assert!(mats.get(&dollar_mat).unwrap().uniform.color.red > 0.9);

        // Advance past 5.0s fade window -> delta hides and `$` settles back to CS_HUD_AMBER
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs_f32(5.1));
        app.update();
        assert_eq!(
            *app.world().get::<Visibility>(delta_root).unwrap(),
            Visibility::Hidden
        );
        let mats = app.world().resource::<Assets<HudAdditiveMaterial>>();
        assert_eq!(
            mats.get(&dollar_mat).unwrap().uniform.color,
            LinearRgba::from(CS_HUD_AMBER)
        );
    }

    #[test]
    fn test_hud_phase2_3digit_clip_and_armor_helmet_gauge() {
        let mut app = App::new();
        app.insert_resource(Assets::<HudAdditiveMaterial>::default());
        let dummy_img = Handle::default();
        let helmet_handle = Handle::weak_from_u128(0x5555_6666);
        let mut atlas = dummy_test_atlas(dummy_img.clone(), dummy_img.clone(), dummy_img);
        atlas.suithelmet_full = helmet_handle.clone();
        let digit1_handle = Handle::weak_from_u128(0x7777_8888);
        atlas.digits[1] = digit1_handle.clone();
        app.insert_resource(atlas);

        let clip0_mat = app
            .world_mut()
            .resource_mut::<Assets<HudAdditiveMaterial>>()
            .add(HudAdditiveMaterial::new(Handle::default(), CS_HUD_AMBER));
        let clip0_ent = app
            .world_mut()
            .spawn((
                HudClipDigit(0),
                MaterialNode(clip0_mat.clone()),
                Visibility::Hidden,
                Node::default(),
            ))
            .id();
        app.world_mut().spawn(ActiveWeaponState {
            id: WeaponId::M249,
            clip: 100,
            reserve: 200,
            ..default()
        });

        let suit_full_mat = app
            .world_mut()
            .resource_mut::<Assets<HudAdditiveMaterial>>()
            .add(HudAdditiveMaterial::new(Handle::default(), CS_HUD_AMBER));
        let suit_full_ent = app
            .world_mut()
            .spawn((
                HudArmorSuitFull,
                MaterialNode(suit_full_mat.clone()),
                Node::default(),
                Visibility::Hidden,
            ))
            .id();
        app.world_mut().spawn(PlayerController {
            health: 100.0,
            armor: 50.0,
            has_helmet: true,
            ..default()
        });

        app.add_systems(
            Update,
            (update_hud_ammo_system, update_hud_health_armor_system),
        );
        app.update();

        let mats = app.world().resource::<Assets<HudAdditiveMaterial>>();
        assert_eq!(
            *app.world().get::<Visibility>(clip0_ent).unwrap(),
            Visibility::Inherited
        );
        assert_eq!(mats.get(&clip0_mat).unwrap().texture, digit1_handle);
        assert_eq!(
            *app.world().get::<Visibility>(suit_full_ent).unwrap(),
            Visibility::Inherited
        );
        assert_eq!(mats.get(&suit_full_mat).unwrap().texture, helmet_handle);
        assert!((mats.get(&suit_full_mat).unwrap().uniform.uv_rect.y - 0.5).abs() < 1e-4);
    }
}
