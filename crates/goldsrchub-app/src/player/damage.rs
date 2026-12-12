use bevy::prelude::*;
use goldsrc_engine_physics::FixedSubtickSimulator;

/// Player controller component attached to the player camera entity.
#[derive(Component, Debug)]
#[allow(clippy::struct_excessive_bools)]
pub struct PlayerController {
    pub sim: FixedSubtickSimulator,
    pub pitch: f32,
    pub yaw: f32,
    pub mouse_sensitivity: f32,
    pub is_active: bool,
    pub step_controller: goldsrc_engine_audio::StepSoundController,
    pub was_on_ground: bool,
    pub health: f32,
    pub armor: f32,
    pub has_helmet: bool,
    pub has_defuser: bool,
    pub has_nvg: bool,
    pub nvg_on: bool,
    pub is_vip: bool,
    pub money: i32,
    pub team: goldsrc_game_cstrike::CsTeam,
    pub in_bomb_zone: bool,
    pub in_buy_zone: bool,
    pub in_rescue_zone: bool,
    pub in_vip_safety_zone: bool,
    pub in_escape_zone: bool,
    pub flash_blind_alpha: f32,
    pub flash_hold_remaining: f32,
    pub flash_fade_duration: f32,
    pub flash_fade_elapsed: f32,
    pub screen_shake_timer: f32,
    pub screen_shake_amp: f32,
    pub anim_shoot_timer: f32,
    pub anim_shoot_retrigger: bool,
    pub center_hud_msg: String,
    pub center_hud_timer: f32,
    pub view_old_z: f32,
    pub latched_buttons: u32,
    pub seed_step: u8,
    pub seed_vol: u8,
}

impl Default for PlayerController {
    fn default() -> Self {
        Self {
            sim: FixedSubtickSimulator::default(),
            pitch: 0.0,
            yaw: 0.0,
            mouse_sensitivity: 0.002,
            is_active: true,
            step_controller: goldsrc_engine_audio::StepSoundController::default(),
            was_on_ground: false,
            health: 100.0,
            armor: 100.0,
            has_helmet: true,
            has_defuser: false,
            has_nvg: false,
            nvg_on: false,
            is_vip: false,
            money: 16000,
            team: goldsrc_game_cstrike::CsTeam::Terrorist,
            in_bomb_zone: false,
            in_buy_zone: false,
            in_rescue_zone: false,
            in_vip_safety_zone: false,
            in_escape_zone: false,
            flash_blind_alpha: 0.0,
            flash_hold_remaining: 0.0,
            flash_fade_duration: 0.0,
            flash_fade_elapsed: 0.0,
            screen_shake_timer: 0.0,
            screen_shake_amp: 0.0,
            anim_shoot_timer: 0.0,
            anim_shoot_retrigger: false,
            center_hud_msg: String::new(),
            center_hud_timer: 0.0,
            view_old_z: 0.0,
            latched_buttons: 0,
            seed_step: 0,
            seed_vol: 0,
        }
    }
}

impl PlayerController {
    /// Triggers a third-person upper-body shooting/attack one-shot animation window.
    pub fn trigger_third_person_shoot(&mut self, duration: f32) {
        self.anim_shoot_timer = self.anim_shoot_timer.max(duration);
        self.anim_shoot_retrigger = true;
    }

    /// Shows a transient CS 1.6 centered status message (e.g., Glock burst/semi switch).
    pub fn set_center_message(&mut self, msg: impl Into<String>, duration: f32) {
        self.center_hud_msg = msg.into();
        self.center_hud_timer = duration;
    }

    /// Applies CS 1.6 hostage injury/kill cash penalty and center HUD warning (`CHostage::TakeDamage`).
    pub fn apply_hostage_penalty(&mut self, actual_damage: f32, fatal: bool) {
        let dmg_i32 = (actual_damage.round() as i32).max(1);
        let penalty = if fatal {
            20 * (25 + dmg_i32)
        } else {
            20 * dmg_i32
        };
        self.money = (self.money - penalty).max(0);
        self.set_center_message(
            if fatal {
                "#Killed_Hostage"
            } else {
                "#Injured_Hostage"
            },
            3.0,
        );
    }

    /// Applies flashbang `ScreenFade` parameters matching `CBasePlayer::RadiusFlash` / `PlayerBlind`.
    pub fn apply_flash(&mut self, alpha: f32, fade_time: f32, mut hold_time: f32) {
        let already_holding = self.flash_hold_remaining > 0.0;
        let still_blind = already_holding
            || (self.flash_fade_duration > 0.0
                && self.flash_fade_elapsed < self.flash_fade_duration);

        if alpha >= 255.0 && already_holding {
            hold_time += self.flash_hold_remaining;
        }
        if still_blind {
            // ReGameDLL RadiusFlash: ignore weaker flashes (`m_blindFadeTime > fadeTime && m_blindAlpha >= alpha`)
            if !(self.flash_fade_duration > fade_time && self.flash_blind_alpha >= alpha) {
                if fade_time > self.flash_fade_duration {
                    self.flash_fade_duration = fade_time;
                    self.flash_fade_elapsed = 0.0;
                }
                if alpha >= self.flash_blind_alpha {
                    self.flash_blind_alpha = alpha;
                }
                self.flash_hold_remaining = self.flash_hold_remaining.max(hold_time);
            } else if alpha >= 255.0 && already_holding {
                self.flash_hold_remaining = hold_time;
            }
        } else {
            self.flash_fade_duration = fade_time;
            self.flash_fade_elapsed = 0.0;
            self.flash_blind_alpha = alpha;
            self.flash_hold_remaining = hold_time;
        }
    }

    /// Evaluates current fullscreen white flash opacity (`0.0..=1.0`) matching GoldSrc `V_FadeAlpha`.
    #[must_use]
    pub fn current_flash_fraction(&self) -> f32 {
        if self.flash_blind_alpha <= 0.0 {
            return 0.0;
        }
        let max_alpha = (self.flash_blind_alpha / 255.0).clamp(0.0, 1.0);
        if self.flash_hold_remaining > 0.0 {
            return max_alpha;
        }
        if self.flash_fade_duration <= 0.0 || self.flash_fade_elapsed >= self.flash_fade_duration {
            return 0.0;
        }
        let frac = 1.0 - (self.flash_fade_elapsed / self.flash_fade_duration);
        (max_alpha * frac).clamp(0.0, 1.0)
    }

    /// Returns linear flashbang screen-fade alpha (`current_flash_fraction`) matching GoldSrc `V_FadeAlpha`.
    #[must_use]
    pub fn current_flash_render_alpha(&self) -> f32 {
        self.current_flash_fraction()
    }

    /// Applies explosive/blast damage with CS 1.6 kevlar attenuation (`player.cpp:990-1019`:
    /// `ARMOR_RATIO = 0.5`, `ARMOR_BONUS = 0.5`, `flDamage -= armorvalue` when depleted).
    pub fn apply_blast_damage(&mut self, damage: f32) {
        if damage < 1.0 {
            return;
        }
        let mut dmg = damage;
        if self.armor > 0.0 {
            let fl_new = dmg * 0.5;
            let fl_armor = (dmg - fl_new) * 0.5;
            if fl_armor > self.armor {
                dmg -= self.armor;
                self.armor = 0.0;
            } else {
                self.armor = (self.armor - fl_armor).max(0.0);
                dmg = fl_new;
            }
        }
        let loss = dmg.floor().max(0.0);
        if loss >= 1.0 {
            self.health = (self.health - loss).max(0.0);
        }
    }

    /// Ticks flashbang fade, camera shake, 3rd-person shoot timer, and center HUD timer.
    pub fn tick_effects(&mut self, dt: f32) {
        if dt <= 0.0 {
            return;
        }
        if self.anim_shoot_timer > 0.0 {
            self.anim_shoot_timer = (self.anim_shoot_timer - dt).max(0.0);
        }
        if self.center_hud_timer > 0.0 {
            self.center_hud_timer = (self.center_hud_timer - dt).max(0.0);
        }
        if self.screen_shake_timer > 0.0 {
            self.screen_shake_timer = (self.screen_shake_timer - dt).max(0.0);
            if self.screen_shake_timer <= 0.0 {
                self.screen_shake_amp = 0.0;
            }
        }
        if self.flash_hold_remaining > 0.0 {
            self.flash_hold_remaining = (self.flash_hold_remaining - dt).max(0.0);
        } else if self.flash_fade_duration > 0.0
            && self.flash_fade_elapsed < self.flash_fade_duration
        {
            self.flash_fade_elapsed += dt;
            if self.flash_fade_elapsed >= self.flash_fade_duration {
                self.flash_blind_alpha = 0.0;
                self.flash_fade_duration = 0.0;
                self.flash_fade_elapsed = 0.0;
            }
        }
    }
}
