//! Weapon zoom FOV rings, sniper scope behavior, and burst/zoom cycle modifiers.

use super::{WeaponId, get_weapon_def};

impl WeaponId {
    /// Returns the FOV zoom ring (`[90, ...]`) cycled by SecondaryAttack (`IN_ATTACK2`).
    #[must_use]
    pub const fn zoom_fovs(self) -> &'static [u8] {
        match self {
            Self::AWP => &[90, 40, 10],
            Self::Scout | Self::G3SG1 | Self::Sg550 => &[90, 40, 15],
            Self::Aug | Self::Sg552 => &[90, 55],
            _ => &[90],
        }
    }

    /// Returns `true` if this weapon uses the full-screen sniper scope black mask & reticle when FOV <= 40.
    #[must_use]
    pub const fn is_sniper_scope(self) -> bool {
        matches!(self, Self::AWP | Self::Scout | Self::G3SG1 | Self::Sg550)
    }

    /// Returns `true` if secondary zoom plays `"weapons/zoom.wav"`.
    #[must_use]
    pub const fn has_zoom_sound(self) -> bool {
        self.is_sniper_scope()
    }

    /// Returns `true` if scope unzooms and automatically resumes zoom after firing bolt-action (`m_bResumeZoom`).
    #[must_use]
    pub const fn resumes_zoom_after_shot(self) -> bool {
        matches!(self, Self::AWP | Self::Scout)
    }

    /// Returns movement `maxspeed` when zoomed (or standard `max_speed` when unzoomed / no zoom penalty).
    #[must_use]
    pub fn effective_max_speed(self, fov: u8) -> f32 {
        if fov >= 90 {
            return get_weapon_def(self).max_speed;
        }
        match self {
            Self::AWP | Self::G3SG1 | Self::Sg550 => 150.0,
            Self::Scout => 220.0,
            Self::Sg552 => 200.0,
            _ => get_weapon_def(self).max_speed,
        }
    }

    /// Returns `cycle_time` factoring AUG/SG552 zoomed fire-rate slowdown and Glock18/FAMAS burst vs auto.
    #[must_use]
    pub fn effective_cycle_time(self, fov: u8, burst_mode: bool) -> f32 {
        match self {
            Self::Aug | Self::Sg552 => {
                if fov < 90 {
                    0.135
                } else {
                    0.0825
                }
            }
            Self::Famas => {
                if burst_mode {
                    0.55
                } else {
                    0.0825
                }
            }
            Self::Glock | Self::Glock18 => {
                if burst_mode {
                    0.50
                } else {
                    0.15
                }
            }
            _ => get_weapon_def(self).cycle_time,
        }
    }
}
