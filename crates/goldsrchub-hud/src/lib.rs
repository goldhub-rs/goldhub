//! Classic Counter-Strike 1.6 HUD (Health, Armor, Ammo, Timer, DrawWList Weapon Menu, and Dynamic Crosshair).

#![allow(clippy::needless_pass_by_value)]
#![allow(clippy::type_complexity)]

use bevy::asset::load_internal_asset;
use bevy::prelude::*;
use bevy::render::render_asset::RenderAssetUsages;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use goldsrc_formats::codecs::AssetDecoder;
use goldsrc_formats::codecs::legacy::{SpriteData, SpriteDecoder};
use goldsrc_game_cstrike::{AmmoCaliber, CsTeam, WeaponId};
use std::collections::HashMap;
use std::fs;

pub mod radar;
pub mod text_channels;
pub mod view_model;

pub use view_model::{
    HudAudioEvent, HudBuyCategory, HudBuyMenuBridge, HudBuyRequestEvent, HudConnectionState,
    HudConsoleCloseBtnTag, HudConsoleCloseIconTag, HudConsoleDownIconTag,
    HudConsoleResizeHandleTag, HudConsoleResizerIconTag, HudConsoleSteamIconTag,
    HudConsoleSubmitBtnTag, HudConsoleTitleBarTag, HudConsoleUpIconTag, HudConsoleWindowTag,
    HudCvarCommandQueue, HudDroppedWeapon, HudHostage, HudPlantedC4, HudRoundResetEvent,
    HudSearchPaths, HudViewModel, HudWeaponSlotInfo, resolve_file_path,
};

mod health_armor;
mod money_timer;
mod pickup_overlays;
mod scope_crosshair;
#[cfg(test)]
mod tests;
mod weapon_buckets;

pub use health_armor::{
    HudAmmoCaliberIcon, HudAmmoDivider, HudAmmoRoot, HudArmorDigit, HudArmorSuitEmpty,
    HudArmorSuitFull, HudClipDigit, HudHealthCrossIcon, HudHealthDigit, HudReserveDigit,
};
pub use money_timer::{
    HudBlinkAcct, HudFlashlightBeam, HudFlashlightCasing, HudFlashlightFull, HudFlashlightRoot,
    HudMoneyDeltaDigit, HudMoneyDeltaRoot, HudMoneyDeltaSign, HudMoneyDigit, HudMoneyDollar,
    HudMoneyRoot, HudStatusIcon, HudTimerColonDot, HudTimerDigit, HudTimerStopwatch,
};
pub use pickup_overlays::{
    DeathNoticeEntry, DeathNoticeEvent, HudBarTimeFill, HudBarTimeRoot, HudCenterMessage,
    HudCenterMessageOutline, HudDeathNoticePool, HudDeathNoticeRow, HudFlashOverlay,
    HudHistoryResource, HudNvgOverlay, HudPickupHistoryRoot, HudPickupSlot, ItemPickupEvent,
    PickupHistoryEntry, update_hud_pickup_history_system,
};
pub use scope_crosshair::{
    CrosshairBottom, CrosshairCvars, CrosshairDynamicState, CrosshairLeft, CrosshairRight,
    CrosshairRoot, CrosshairSize, CrosshairTop, HudSniperScopeRoot,
};
pub use weapon_buckets::{
    HudSlotActiveContainer, HudSlotCard, HudSlotCardAmmoFill, HudSlotCardAmmoTrack,
    HudSlotCardSelection, HudSlotCardSprite, HudSlotInactiveBox, HudSlotInactiveContainer,
    HudWeaponBucketIcon, HudWeaponMenuRoot,
};

use health_armor::{update_hud_ammo_system, update_hud_health_armor_system};
use money_timer::{
    update_hud_flashlight_system, update_hud_money_system, update_hud_scenario_system,
    update_hud_timer_system,
};
use pickup_overlays::{
    update_hud_bartime_and_flash_system, update_hud_death_notice_system,
    update_hud_nightvision_system,
};
use scope_crosshair::{
    build_sniper_scope_bezel_image, load_sniper_scope_sprite, update_dynamic_crosshair_system,
};
use weapon_buckets::{WEAPON_CARD_SPECS, update_hud_weapon_menu_system};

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
pub(crate) const CS_HUD_AMBER: Color = Color::srgba(1.0, 160.0 / 255.0, 0.0, 0.62);
pub(crate) const CS_HUD_RED: Color = Color::srgba(1.0, 16.0 / 255.0, 16.0 / 255.0, 0.90);
pub(crate) const CS_HUD_GREEN: Color = Color::srgba(0.0, 160.0 / 255.0, 0.0, 0.90);
pub(crate) const CS_HUD_C4_GREEN: Color = Color::srgba(0.0, 165.0 / 255.0, 0.0, 0.82);
pub(crate) const CS_HUD_BARTIME_ORANGE: Color = Color::srgb(1.0, 140.0 / 255.0, 0.0);

#[inline]
pub(crate) fn set_additive_mat(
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

const HUD_MIN_ALPHA: f32 = 100.0 / 255.0;

pub(crate) fn hud_color_with_fade(base: Color, fade: f32) -> Color {
    let rest_alpha = if base.alpha() < 0.85 {
        HUD_MIN_ALPHA
    } else {
        base.alpha()
    };
    let alpha = (rest_alpha + fade.clamp(0.0, 2.0) * 0.5).clamp(0.0, 1.0);
    base.with_alpha(alpha)
}

/// Registers all CS 1.6 HUD systems, resources, and sprites.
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
        app.init_resource::<HudConnectionState>()
            .init_resource::<HudSearchPaths>()
            .init_resource::<HudViewModel>()
            .init_resource::<HudBuyMenuBridge>()
            .init_resource::<HudCvarCommandQueue>()
            .init_resource::<text_channels::DeveloperMode>()
            .init_resource::<text_channels::ConsoleOverlayState>()
            .init_resource::<text_channels::HudFeedState>()
            .init_resource::<text_channels::CsGameRulesState>()
            .init_resource::<text_channels::HudCenterId>()
            .init_resource::<text_channels::TutorState>()
            .init_resource::<text_channels::ClientHudMessagePool>()
            .init_resource::<HudHistoryResource>()
            .init_resource::<HudDeathNoticePool>()
            .init_resource::<HudBlinkAcct>()
            .init_resource::<CrosshairCvars>()
            .init_resource::<CrosshairDynamicState>()
            .add_event::<text_channels::HudPrintEvent>()
            .add_event::<text_channels::ClientHudMessageEvent>()
            .add_event::<ItemPickupEvent>()
            .add_event::<DeathNoticeEvent>()
            .add_event::<HudRoundResetEvent>()
            .add_event::<HudBuyRequestEvent>()
            .add_event::<HudAudioEvent>()
            .add_plugins(radar::CsRadarPlugin)
            .add_systems(Startup, setup_cs_hud)
            .add_systems(
                Update,
                (
                    text_channels::update_cs_game_rules_system,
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
                    update_hud_nightvision_system,
                    update_dynamic_crosshair_system,
                    hide_ingame_hud_on_esc_system,
                ),
            );
        app.add_systems(
            Update,
            text_channels::update_console_scroll_system
                .before(text_channels::update_console_and_dev_hud_system),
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

pub(crate) fn digit_at_and_visible(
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
    search_paths: &HudSearchPaths,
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

#[allow(clippy::too_many_lines)]
fn setup_cs_hud(
    mut commands: Commands,
    search_paths: Res<HudSearchPaths>,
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

        health_armor::spawn_health_armor_ammo_hud(&mut commands, &atlas, &mut additive_mats);
        money_timer::spawn_timer_and_money_hud(&mut commands, &atlas, &mut additive_mats);
        scope_crosshair::spawn_sniper_scope_hud(&mut commands, &atlas);
        weapon_buckets::spawn_weapon_menu_hud(&mut commands, &atlas, &mut additive_mats);
    }

    pickup_overlays::spawn_pickup_and_overlays_hud(&mut commands, engine_font, &mut additive_mats);
    scope_crosshair::spawn_crosshair_hud(&mut commands);
}

/// Hides the entire in-game HUD (radar, health, armor, ammo, timer, money, flashlight, crosshair)
/// while disconnected, in spectator mode, or while the `Esc` `GameMenu` is open.
#[allow(clippy::type_complexity)]
fn hide_ingame_hud_on_esc_system(
    conn_state: Res<HudConnectionState>,
    vm: Res<HudViewModel>,
    mut hud_q: Query<
        &mut Node,
        Or<(
            Or<(
                With<HudHealthCrossIcon>,
                With<HudHealthDigit>,
                With<HudArmorSuitEmpty>,
                With<HudArmorSuitFull>,
                With<HudArmorDigit>,
                With<HudAmmoRoot>,
                With<HudFlashlightRoot>,
                With<HudMoneyRoot>,
                With<HudMoneyDeltaRoot>,
            )>,
            Or<(
                With<HudTimerStopwatch>,
                With<HudTimerDigit>,
                With<HudTimerColonDot>,
                With<radar::HudRadarRoot>,
                With<CrosshairRoot>,
                With<HudPickupHistoryRoot>,
                With<HudWeaponMenuRoot>,
                With<HudBarTimeRoot>,
                With<text_channels::HudTutorRoot>,
            )>,
        )>,
    >,
) {
    let is_spectator = vm.team == CsTeam::Spectator;
    let hide =
        *conn_state != HudConnectionState::Connected || vm.vgui_game_menu_open || is_spectator;
    let target = if hide { Display::None } else { Display::Flex };
    for mut node in &mut hud_q {
        if node.display != target {
            node.display = target;
        }
    }
}
