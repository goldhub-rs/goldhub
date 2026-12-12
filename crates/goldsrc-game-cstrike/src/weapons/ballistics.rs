//! Weapon kickback, spread calculation, and distance/damage ballistics.

use super::{WeaponId, get_weapon_def};
#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize};

/// Posture-specific kickback parameters passed to [`crate::PlayerRecoil::apply_kickback`].
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct KickBackParams {
    pub up_base: f32,
    pub lateral_base: f32,
    pub up_mod: f32,
    pub lateral_mod: f32,
    pub up_max: f32,
    pub lateral_max: f32,
    pub direction_change: u32,
}

impl KickBackParams {
    /// Creates a complete ReGameDLL `KickBack` parameter tuple.
    #[must_use]
    pub const fn new(
        up_base: f32,
        lateral_base: f32,
        up_mod: f32,
        lateral_mod: f32,
        up_max: f32,
        lateral_max: f32,
        direction_change: u32,
    ) -> Self {
        Self {
            up_base,
            lateral_base,
            up_mod,
            lateral_mod,
            up_max,
            lateral_max,
            direction_change,
        }
    }

    /// Creates an unbounded single-impulse kickback (used by CS 1.6 pistols & bolt-action rifles).
    #[must_use]
    pub const fn uniform_unbounded(up_base: f32) -> Self {
        Self::new(up_base, 0.0, 0.0, 0.0, 0.0, 0.0, 0)
    }
}

/// Posture-aware kickback curves matching ReGameDLL branch priority: moving > airborne > ducking > standing.
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct RecoilPostures {
    pub moving: KickBackParams,
    pub air: KickBackParams,
    pub ducking: KickBackParams,
    pub standing: KickBackParams,
}

impl RecoilPostures {
    /// Uses identical kickback across all four movement states.
    #[must_use]
    pub const fn uniform(params: KickBackParams) -> Self {
        Self {
            moving: params,
            air: params,
            ducking: params,
            standing: params,
        }
    }

    /// Selects the active posture parameters matching ReGameDLL `pev->velocity.Length2D() > 0` check order.
    #[must_use]
    pub const fn select(&self, speed_2d: f32, on_ground: bool, is_ducking: bool) -> KickBackParams {
        if speed_2d > 0.5 {
            self.moving
        } else if !on_ground {
            self.air
        } else if is_ducking {
            self.ducking
        } else {
            self.standing
        }
    }
}

impl WeaponId {
    /// Returns per-shot damage accounting for USP/M4A1 silencer and FAMAS first burst shot (`34.0` vs `30.0`).
    #[must_use]
    pub fn effective_damage(self, silenced: bool, burst_mode: bool, burst_shot_index: u8) -> f32 {
        match self {
            Self::USP45 => {
                if silenced {
                    30.0
                } else {
                    34.0
                }
            }
            Self::M4A1 => {
                if silenced {
                    33.0
                } else {
                    32.0
                }
            }
            Self::Famas => {
                if burst_mode && burst_shot_index == 0 {
                    34.0
                } else {
                    30.0
                }
            }
            _ => get_weapon_def(self).damage,
        }
    }

    /// Returns ReGameDLL `flRangeModifier` per 500u distance attenuation (`dmg *= pow(range_mod, dist/500)`).
    #[must_use]
    pub const fn range_modifier(self, silenced: bool, burst_follow_up: bool) -> f32 {
        match self {
            Self::AWP => 0.99,
            Self::Scout | Self::G3SG1 | Self::Sg550 | Self::AK47 => 0.98,
            Self::M249 => 0.97,
            Self::M4A1 => {
                if silenced {
                    0.95
                } else {
                    0.97
                }
            }
            Self::Aug | Self::Famas | Self::Galil => 0.96,
            Self::Sg552 => 0.955,
            Self::P90 | Self::Tmp | Self::Mp5 | Self::Mac10 | Self::Ump45 => 0.84,
            Self::Deagle => 0.81,
            Self::P228 | Self::FiveSeven | Self::Elite => 0.80,
            Self::USP45 => 0.79,
            Self::Glock | Self::Glock18 => {
                if burst_follow_up {
                    0.90
                } else {
                    0.75
                }
            }
            Self::M3 | Self::XM1014 => 0.70,
            _ => 1.0,
        }
    }

    /// Returns number of pellets fired per trigger pull (`9` for M3, `6` for XM1014, `1` for others).
    #[must_use]
    pub const fn pellet_count(self) -> u32 {
        match self {
            Self::M3 => 9,
            Self::XM1014 => 6,
            _ => 1,
        }
    }
}

/// Posture and firing-history context for ReGameDLL `ComputeSpread` calculation.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpreadContext {
    pub weapon: WeaponId,
    pub silenced: bool,
    pub burst_mode: bool,
    pub shots_fired: u32,
    pub prev_accuracy: f32,
    pub time_since_last_fire: f32,
    pub has_fired_before: bool,
    pub speed_2d: f32,
    pub on_ground: bool,
    pub is_ducking: bool,
    pub fov: u8,
}

/// Result of spread calculation: exact spread cone (`flSpread`) and next weapon `m_flAccuracy`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpreadResult {
    pub spread: f32,
    pub next_accuracy: f32,
}

/// Computes canonical ReGameDLL initial `m_flAccuracy` after weapon deploy / reload.
#[must_use]
pub const fn initial_weapon_accuracy(weapon: WeaponId) -> f32 {
    match weapon {
        WeaponId::USP45 => 0.92,
        WeaponId::Glock
        | WeaponId::Glock18
        | WeaponId::Deagle
        | WeaponId::P228
        | WeaponId::FiveSeven
        | WeaponId::Elite => 0.90,
        WeaponId::G3SG1 | WeaponId::Sg550 => 0.98,
        WeaponId::AK47
        | WeaponId::M4A1
        | WeaponId::Aug
        | WeaponId::Sg552
        | WeaponId::Famas
        | WeaponId::Galil
        | WeaponId::M249 => 0.20,
        _ => 0.0,
    }
}

/// Computes exact ReGameDLL `flSpread` and updated `m_flAccuracy` across all CS 1.6 weapons.
#[allow(clippy::too_many_lines)]
#[must_use]
pub fn compute_weapon_spread(ctx: SpreadContext) -> SpreadResult {
    let s = (ctx.shots_fired.saturating_add(1)) as f32;
    let s3 = s * s * s;

    match ctx.weapon {
        WeaponId::AWP => {
            let mut spread = if !ctx.on_ground {
                0.85
            } else if ctx.speed_2d > 140.0 {
                0.25
            } else if ctx.speed_2d > 10.0 {
                0.10
            } else if ctx.is_ducking {
                0.0
            } else {
                0.001
            };
            if ctx.fov >= 90 {
                spread += 0.08;
            }
            SpreadResult {
                spread,
                next_accuracy: 0.0,
            }
        }
        WeaponId::Scout => {
            let mut spread = if !ctx.on_ground {
                0.20
            } else if ctx.speed_2d > 170.0 {
                0.075
            } else if ctx.is_ducking {
                0.0
            } else {
                0.007
            };
            if ctx.fov >= 90 {
                spread += 0.025;
            }
            SpreadResult {
                spread,
                next_accuracy: 0.0,
            }
        }
        WeaponId::G3SG1 => {
            let acc = if ctx.has_fired_before {
                (ctx.time_since_last_fire * 0.3 + 0.55).min(0.98)
            } else {
                0.98
            };
            let base = if !ctx.on_ground {
                0.45
            } else if ctx.speed_2d > 0.0 {
                0.15
            } else if ctx.is_ducking {
                0.035
            } else {
                0.055
            };
            let mut spread = (1.0 - acc) * base;
            if ctx.fov >= 90 {
                spread += 0.025;
            }
            SpreadResult {
                spread,
                next_accuracy: acc,
            }
        }
        WeaponId::Sg550 => {
            let acc = if ctx.has_fired_before {
                (ctx.time_since_last_fire * 0.35 + 0.65).min(0.98)
            } else {
                0.90
            };
            let mut spread = if !ctx.on_ground {
                0.45 * (1.0 - acc)
            } else if ctx.speed_2d > 0.0 {
                0.15
            } else if ctx.is_ducking {
                0.04 * (1.0 - acc)
            } else {
                0.05 * (1.0 - acc)
            };
            if ctx.fov >= 90 {
                spread += 0.025;
            }
            SpreadResult {
                spread,
                next_accuracy: acc,
            }
        }
        WeaponId::AK47 => {
            let cur_acc = if ctx.shots_fired == 0 {
                0.20
            } else {
                ctx.prev_accuracy
            };
            let spread = if !ctx.on_ground {
                0.04 + 0.4 * cur_acc
            } else if ctx.speed_2d > 140.0 {
                0.04 + 0.07 * cur_acc
            } else {
                0.0275 * cur_acc
            };
            let next_accuracy = (s3 / 200.0 + 0.35).min(1.25);
            SpreadResult {
                spread,
                next_accuracy,
            }
        }
        WeaponId::M4A1 => {
            let cur_acc = if ctx.shots_fired == 0 {
                0.20
            } else {
                ctx.prev_accuracy
            };
            let spread = if !ctx.on_ground {
                0.035 + 0.4 * cur_acc
            } else if ctx.speed_2d > 140.0 {
                0.035 + 0.07 * cur_acc
            } else if ctx.silenced {
                0.025 * cur_acc
            } else {
                0.02 * cur_acc
            };
            let next_accuracy = (s3 / 220.0 + 0.30).min(1.0);
            SpreadResult {
                spread,
                next_accuracy,
            }
        }
        WeaponId::Aug => {
            let cur_acc = if ctx.shots_fired == 0 {
                0.20
            } else {
                ctx.prev_accuracy
            };
            let spread = if !ctx.on_ground {
                0.035 + 0.4 * cur_acc
            } else if ctx.speed_2d > 140.0 {
                0.035 + 0.07 * cur_acc
            } else {
                0.02 * cur_acc
            };
            let next_accuracy = (s3 / 215.0 + 0.30).min(1.0);
            SpreadResult {
                spread,
                next_accuracy,
            }
        }
        WeaponId::Sg552 => {
            let cur_acc = if ctx.shots_fired == 0 {
                0.20
            } else {
                ctx.prev_accuracy
            };
            let spread = if !ctx.on_ground {
                0.035 + 0.45 * cur_acc
            } else if ctx.speed_2d > 140.0 {
                0.035 + 0.075 * cur_acc
            } else {
                0.02 * cur_acc
            };
            let next_accuracy = (s3 / 220.0 + 0.30).min(1.0);
            SpreadResult {
                spread,
                next_accuracy,
            }
        }
        WeaponId::Famas => {
            let cur_acc = if ctx.shots_fired == 0 {
                0.20
            } else {
                ctx.prev_accuracy
            };
            let mut spread = if !ctx.on_ground {
                0.030 + 0.3 * cur_acc
            } else if ctx.speed_2d > 140.0 {
                0.030 + 0.07 * cur_acc
            } else {
                0.02 * cur_acc
            };
            if !ctx.burst_mode {
                spread += 0.01;
            }
            let next_accuracy = (s3 / 215.0 + 0.30).min(1.0);
            SpreadResult {
                spread,
                next_accuracy,
            }
        }
        WeaponId::Galil => {
            let cur_acc = if ctx.shots_fired == 0 {
                0.20
            } else {
                ctx.prev_accuracy
            };
            let spread = if !ctx.on_ground {
                0.04 + 0.3 * cur_acc
            } else if ctx.speed_2d > 140.0 {
                0.04 + 0.07 * cur_acc
            } else {
                0.0375 * cur_acc
            };
            let next_accuracy = (s3 / 200.0 + 0.35).min(1.25);
            SpreadResult {
                spread,
                next_accuracy,
            }
        }
        WeaponId::M249 => {
            let cur_acc = if ctx.shots_fired == 0 {
                0.20
            } else {
                ctx.prev_accuracy
            };
            let spread = if !ctx.on_ground {
                0.045 + 0.5 * cur_acc
            } else if ctx.speed_2d > 140.0 {
                0.045 + 0.095 * cur_acc
            } else {
                0.03 * cur_acc
            };
            let next_accuracy = (s3 / 175.0 + 0.40).min(0.90);
            SpreadResult {
                spread,
                next_accuracy,
            }
        }
        WeaponId::USP45 => {
            let cur_acc = if ctx.has_fired_before {
                (ctx.prev_accuracy - (0.30 - ctx.time_since_last_fire) * 0.275).clamp(0.60, 0.92)
            } else {
                0.92
            };
            let base = if ctx.silenced {
                if !ctx.on_ground {
                    1.3
                } else if ctx.speed_2d > 0.0 {
                    0.25
                } else if ctx.is_ducking {
                    0.125
                } else {
                    0.15
                }
            } else if !ctx.on_ground {
                1.2
            } else if ctx.speed_2d > 0.0 {
                0.225
            } else if ctx.is_ducking {
                0.08
            } else {
                0.10
            };
            SpreadResult {
                spread: base * (1.0 - cur_acc),
                next_accuracy: cur_acc,
            }
        }
        WeaponId::Glock | WeaponId::Glock18 => {
            let cur_acc = if ctx.has_fired_before {
                (ctx.prev_accuracy - (0.325 - ctx.time_since_last_fire) * 0.275).clamp(0.60, 0.90)
            } else {
                0.90
            };
            let base = if ctx.burst_mode {
                if !ctx.on_ground {
                    1.2
                } else if ctx.speed_2d > 0.0 {
                    0.185
                } else if ctx.is_ducking {
                    0.095
                } else {
                    0.30
                }
            } else if !ctx.on_ground {
                1.0
            } else if ctx.speed_2d > 0.0 {
                0.165
            } else if ctx.is_ducking {
                0.075
            } else {
                0.10
            };
            SpreadResult {
                spread: base * (1.0 - cur_acc),
                next_accuracy: cur_acc,
            }
        }
        WeaponId::Deagle => {
            let cur_acc = if ctx.has_fired_before {
                (ctx.prev_accuracy - (0.40 - ctx.time_since_last_fire) * 0.35).clamp(0.55, 0.90)
            } else {
                0.90
            };
            let base = if !ctx.on_ground {
                1.5
            } else if ctx.speed_2d > 0.0 {
                0.25
            } else if ctx.is_ducking {
                0.115
            } else {
                0.13
            };
            SpreadResult {
                spread: base * (1.0 - cur_acc),
                next_accuracy: cur_acc,
            }
        }
        WeaponId::P228 | WeaponId::FiveSeven | WeaponId::Elite => {
            let cur_acc = if ctx.has_fired_before {
                (ctx.prev_accuracy - (0.325 - ctx.time_since_last_fire) * 0.275).clamp(0.60, 0.90)
            } else {
                0.90
            };
            let base = if !ctx.on_ground {
                1.5
            } else if ctx.speed_2d > 0.0 {
                0.255
            } else if ctx.is_ducking {
                0.075
            } else {
                0.15
            };
            SpreadResult {
                spread: base * (1.0 - cur_acc),
                next_accuracy: cur_acc,
            }
        }
        WeaponId::Mp5 | WeaponId::Mac10 | WeaponId::Tmp | WeaponId::Ump45 | WeaponId::P90 => {
            let spread = if ctx.on_ground {
                0.04 * (0.2 + s * 0.06).min(1.0)
            } else {
                0.20 * (0.2 + s * 0.08).min(1.0)
            };
            SpreadResult {
                spread,
                next_accuracy: (s3 / 210.0).min(1.0),
            }
        }
        WeaponId::M3 | WeaponId::XM1014 => SpreadResult {
            spread: 0.0675,
            next_accuracy: 0.0,
        },
        _ => SpreadResult {
            spread: 0.0,
            next_accuracy: 0.0,
        },
    }
}
