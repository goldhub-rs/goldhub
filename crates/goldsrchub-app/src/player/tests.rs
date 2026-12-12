use super::*;

#[test]
fn test_flash_fade_hold_stacking_and_decay() {
    let mut pc = PlayerController::default();
    assert!((pc.current_flash_fraction() - 0.0).abs() < 1e-6);

    pc.apply_flash(255.0, 2.0, 1.0);
    assert!((pc.current_flash_fraction() - 1.0).abs() < 1e-6);

    // Stacking full flash extends hold duration
    pc.apply_flash(255.0, 2.0, 0.5);
    assert!((pc.flash_hold_remaining - 1.5).abs() < 1e-6);

    pc.tick_effects(1.5);
    assert!((pc.current_flash_fraction() - 1.0).abs() < 1e-5);

    pc.tick_effects(1.0);
    assert!((pc.current_flash_fraction() - 0.5).abs() < 1e-5);
    assert!((pc.current_flash_render_alpha() - 0.5).abs() < 1e-5);

    // Weaker follow-up flash must not overwrite remaining blind alpha or longer fade duration
    pc.apply_flash(200.0, 1.0, 0.2);
    assert!((pc.flash_blind_alpha - 255.0).abs() < 1e-5);
    assert!((pc.flash_fade_duration - 2.0).abs() < 1e-5);

    pc.tick_effects(1.0);
    assert!((pc.current_flash_fraction() - 0.0).abs() < 1e-5);
}

#[test]
fn test_kevlar_blast_damage_attenuation() {
    let mut pc = PlayerController::default();

    // 80 raw HE damage -> 40 HP taken, 20 armor consumed
    pc.apply_blast_damage(80.0);
    assert!((pc.health - 60.0).abs() < 1e-4);
    assert!((pc.armor - 80.0).abs() < 1e-4);

    // Armor depletion uses `dmg -= armor` (player.cpp:998)
    let mut pc2 = PlayerController {
        health: 100.0,
        armor: 10.0,
        ..default()
    };
    pc2.apply_blast_damage(80.0);
    assert!((pc2.armor - 0.0).abs() < 1e-4);
    assert!((pc2.health - 30.0).abs() < 1e-4);
}

#[test]
fn test_team_player_model_paths() {
    assert_eq!(
        player_model_for_team(goldsrc_game_cstrike::CsTeam::Terrorist),
        "models/player/terror/terror.mdl"
    );
    assert_eq!(
        player_model_for_team(goldsrc_game_cstrike::CsTeam::CounterTerrorist),
        "models/player/urban/urban.mdl"
    );
}

#[test]
fn test_hostage_penalty_math_and_center_message() {
    let mut pc = PlayerController {
        money: 10000,
        ..default()
    };
    pc.apply_hostage_penalty(25.0, false);
    assert_eq!(pc.money, 9500);
    assert_eq!(pc.center_hud_msg, "#Injured_Hostage");

    pc.apply_hostage_penalty(35.0, true);
    assert_eq!(pc.money, 8300);
    assert_eq!(pc.center_hud_msg, "#Killed_Hostage");

    pc.money = 100;
    pc.apply_hostage_penalty(50.0, true);
    assert_eq!(pc.money, 0);
}
