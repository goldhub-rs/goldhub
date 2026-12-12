//! Canonical CS 1.6 weapon specifications, damage tables, and animation parameters.

#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize};

/// Canonical CS 1.6 Weapon Identifiers matching ReGameDLL `weapontype.h`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[repr(u32)]
pub enum WeaponId {
    P228 = 1,
    Glock = 2,
    Scout = 3,
    HeGrenade = 4,
    XM1014 = 5,
    C4 = 6,
    Mac10 = 7,
    Aug = 8,
    SmokeGrenade = 9,
    Elite = 10,
    FiveSeven = 11,
    Ump45 = 12,
    Sg550 = 13,
    Galil = 14,
    Famas = 15,
    USP45 = 16,
    Glock18 = 17,
    AWP = 18,
    Mp5 = 19,
    M249 = 20,
    M3 = 21,
    M4A1 = 22,
    Tmp = 23,
    G3SG1 = 24,
    Flashbang = 25,
    Deagle = 26,
    Sg552 = 27,
    AK47 = 28,
    #[default]
    Knife = 29,
    P90 = 30,
}

/// Weapon classification slot in the player's inventory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub enum WeaponSlot {
    Primary = 1,
    Secondary = 2,
    Melee = 3,
    Grenade = 4,
    C4 = 5,
}

/// Canonical CS 1.6 HUD caliber & grenade icon type (`sprites/640hud7.spr` 24x24 `ammo` rects).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub enum AmmoCaliber {
    None,
    Buckshot12g,
    Ae50,
    Mm9,
    Nato762,
    Acp45,
    Sig357,
    Nato556,
    Magnum338,
    Flashbang,
    HeGrenade,
    C4,
    Mm57,
    SmokeGrenade,
}

impl AmmoCaliber {
    /// Returns the `[x, y]` origin of this 24x24 icon inside `sprites/640hud7.spr`, if any.
    #[must_use]
    pub const fn hud7_rect(self) -> Option<(u32, u32, u32, u32)> {
        match self {
            Self::None => None,
            Self::Buckshot12g => Some((0, 72, 24, 24)),
            Self::Ae50 => Some((24, 72, 24, 24)),
            Self::Mm9 => Some((48, 72, 24, 24)),
            Self::Nato762 => Some((72, 72, 24, 24)),
            Self::Acp45 => Some((96, 72, 24, 24)),
            Self::Sig357 => Some((120, 72, 24, 24)),
            Self::Nato556 => Some((0, 96, 24, 24)),
            Self::Magnum338 => Some((24, 96, 24, 24)),
            Self::Flashbang => Some((48, 96, 24, 24)),
            Self::HeGrenade => Some((72, 96, 24, 24)),
            Self::C4 => Some((96, 96, 24, 24)),
            Self::Mm57 => Some((120, 96, 24, 24)),
            Self::SmokeGrenade => Some((144, 96, 24, 24)),
        }
    }
}

mod ballistics;
mod burst_zoom;
mod definitions;
#[cfg(test)]
mod tests;

pub use ballistics::{
    KickBackParams, RecoilPostures, SpreadContext, SpreadResult, compute_weapon_spread,
    initial_weapon_accuracy,
};
pub use definitions::{WeaponDef, get_weapon_def};

impl WeaponId {
    /// Returns the inventory slot for this weapon.
    #[must_use]
    pub const fn slot(self) -> WeaponSlot {
        match self {
            Self::Knife => WeaponSlot::Melee,
            Self::P228
            | Self::Glock
            | Self::Elite
            | Self::FiveSeven
            | Self::USP45
            | Self::Glock18
            | Self::Deagle => WeaponSlot::Secondary,
            Self::HeGrenade | Self::SmokeGrenade | Self::Flashbang => WeaponSlot::Grenade,
            Self::C4 => WeaponSlot::C4,
            Self::Scout
            | Self::XM1014
            | Self::Mac10
            | Self::Aug
            | Self::Ump45
            | Self::Sg550
            | Self::Galil
            | Self::Famas
            | Self::AWP
            | Self::Mp5
            | Self::M249
            | Self::M3
            | Self::M4A1
            | Self::Tmp
            | Self::G3SG1
            | Self::Sg552
            | Self::AK47
            | Self::P90 => WeaponSlot::Primary,
        }
    }

    /// Returns an array of all 30 canonical weapons.
    #[must_use]
    pub const fn all() -> [Self; 30] {
        [
            Self::P228,
            Self::Glock,
            Self::Scout,
            Self::HeGrenade,
            Self::XM1014,
            Self::C4,
            Self::Mac10,
            Self::Aug,
            Self::SmokeGrenade,
            Self::Elite,
            Self::FiveSeven,
            Self::Ump45,
            Self::Sg550,
            Self::Galil,
            Self::Famas,
            Self::USP45,
            Self::Glock18,
            Self::AWP,
            Self::Mp5,
            Self::M249,
            Self::M3,
            Self::M4A1,
            Self::Tmp,
            Self::G3SG1,
            Self::Flashbang,
            Self::Deagle,
            Self::Sg552,
            Self::AK47,
            Self::Knife,
            Self::P90,
        ]
    }

    /// Returns whether this weapon may be voluntarily dropped (`G` key) per ReGameDLL `CanDrop()`.
    #[must_use]
    pub const fn is_droppable(self) -> bool {
        matches!(
            self.slot(),
            WeaponSlot::Primary | WeaponSlot::Secondary | WeaponSlot::C4
        )
    }

    /// Returns `true` if this weapon draws the HUD crosshair on screen.
    /// In Counter-Strike 1.6 (`ammo.cpp:1736`), only sniper rifles do NOT draw a normal crosshair.
    /// Knives, grenades, and C4 all draw crosshairs.
    #[must_use]
    pub const fn has_crosshair(self) -> bool {
        !matches!(self, Self::AWP | Self::Scout | Self::G3SG1 | Self::Sg550)
    }

    /// Returns `true` if empty dryfire uses `"weapons/dryfire_rifle.wav"` (primary) vs `"weapons/dryfire_pistol.wav"`.
    #[must_use]
    pub const fn is_rifle_dryfire(self) -> bool {
        matches!(self.slot(), WeaponSlot::Primary)
    }
}
