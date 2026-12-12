//! Unit tests for CS 1.6 weapon definitions, ballistics, and zoom/burst modifiers.

use super::*;

#[test]
fn test_zoom_and_burst_modifiers() {
    assert_eq!(WeaponId::AWP.zoom_fovs(), &[90, 40, 10]);
    assert!(WeaponId::AWP.is_sniper_scope());
    assert!(WeaponId::AWP.resumes_zoom_after_shot());
    assert!(!WeaponId::Aug.is_sniper_scope());
    assert_eq!(WeaponId::Aug.zoom_fovs(), &[90, 55]);
    assert!(
        WeaponId::Aug.effective_cycle_time(55, false)
            > WeaponId::Aug.effective_cycle_time(90, false)
    );
    assert!(
        WeaponId::Famas.effective_cycle_time(90, true)
            > WeaponId::Famas.effective_cycle_time(90, false)
    );
}

#[test]
fn test_ballistics_and_spread() {
    assert_eq!(WeaponId::M3.pellet_count(), 9);
    assert_eq!(WeaponId::XM1014.pellet_count(), 6);
    assert_eq!(WeaponId::AK47.pellet_count(), 1);
    assert_eq!(WeaponId::USP45.effective_damage(true, false, 0), 30.0);
    assert_eq!(WeaponId::USP45.effective_damage(false, false, 0), 34.0);
    assert_eq!(WeaponId::Famas.effective_damage(false, true, 0), 34.0);
    assert_eq!(WeaponId::Famas.effective_damage(false, true, 1), 30.0);

    let res = compute_weapon_spread(SpreadContext {
        weapon: WeaponId::AK47,
        silenced: false,
        burst_mode: false,
        shots_fired: 0,
        prev_accuracy: 0.2,
        time_since_last_fire: 1.0,
        has_fired_before: false,
        speed_2d: 0.0,
        on_ground: true,
        is_ducking: false,
        fov: 90,
    });
    assert!(res.spread >= 0.0);
    assert!(res.next_accuracy > 0.2);
}
