//! GoldSrc Sprite (`.spr`) and Decal runtime for GoldHub.
//!
//! Provides authentic CS 1.6:
//! - Muzzle flashes (`sprites/muzzleflash1.spr`)
//! - Blood impacts (`sprites/blood.spr`)
//! - Explosions (`sprites/zerogxplode.spr`)
//! - Bullet hole decals on walls (`{shot1`..`{shot5` from `decals.wad`)

use bevy::pbr::MaterialPlugin;
use bevy::prelude::*;

mod clip;
mod decals;
mod parser;
mod particles;
mod spawners;
mod systems;
mod weather;

#[cfg(test)]
mod tests;

pub use clip::*;
pub use decals::*;
pub use parser::*;
pub use particles::*;
pub use spawners::*;
pub use systems::*;
pub use weather::*;

pub struct SpritePlugin;

impl Plugin for SpritePlugin {
    fn build(&self, app: &mut App) {
        if app.is_plugin_added::<AssetPlugin>() {
            app.add_plugins(MaterialPlugin::<GlowMaterial>::default());
        } else {
            app.init_resource::<Assets<GlowMaterial>>();
        }
        app.init_resource::<SpriteStore>()
            .init_resource::<WeatherRainStore>()
            .add_systems(
                Update,
                (
                    update_animated_sprites_system,
                    update_billboard_sprites_system,
                    update_env_glows_system,
                    update_smoke_particles_system,
                    update_spark_streaks_system,
                    update_spark_showers_system,
                    update_delayed_smokes_system,
                    update_rising_smoke_sprites_system,
                    update_wall_puff_particles_system,
                    update_weather_rain_system,
                    update_flicker_particles_system,
                    update_bullet_decals_system,
                ),
            );
    }
}
