use super::WeaponId;

pub(super) const BULLET_REACH: f32 = 8192.0;

/// Computes canonical ReGameDLL weapon spread and updated accuracy via [`goldsrc_game_cstrike::compute_weapon_spread`].
#[must_use]
#[allow(clippy::too_many_arguments, clippy::fn_params_excessive_bools)]
pub(super) fn compute_weapon_spread(
    id: WeaponId,
    silenced: bool,
    burst_mode: bool,
    pre_shots: u32,
    prev_accuracy: f32,
    time_since_last_fire: f32,
    has_fired_before: bool,
    player_speed: f32,
    on_ground: bool,
    is_ducking: bool,
    fov_deg: f32,
) -> goldsrc_game_cstrike::SpreadResult {
    let fov_u8 = fov_deg.round().clamp(1.0, 120.0) as u8;
    goldsrc_game_cstrike::compute_weapon_spread(goldsrc_game_cstrike::SpreadContext {
        weapon: id,
        silenced,
        burst_mode,
        shots_fired: pre_shots,
        prev_accuracy,
        time_since_last_fire,
        has_fired_before,
        speed_2d: player_speed,
        on_ground,
        is_ducking,
        fov: fov_u8,
    })
}

pub(super) fn hash_mix_unit(x: u64) -> f32 {
    let mut z = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    ((z & 0xFFFF) as f32) / 65536.0
}
