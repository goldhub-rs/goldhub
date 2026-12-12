//! Unit tests for HUD text channels, localization, QFONT blitter, and game rules sync.

use super::*;
use crate::HudViewModel;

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
fn test_hud_view_model_syncs_game_rules_state() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.insert_resource(HudViewModel {
        round_state: RoundState::RoundLive,
        round_time_remaining: 115.0,
        t_score: 2,
        ct_score: 3,
        ..Default::default()
    });
    app.init_resource::<CsGameRulesState>();
    app.add_systems(Update, update_cs_game_rules_system);
    app.update();

    let rules = &app.world().resource::<CsGameRulesState>().rules;
    assert_eq!(rules.state, RoundState::RoundLive);
    assert_eq!(rules.t_score, 2);
    assert_eq!(rules.ct_score, 3);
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
