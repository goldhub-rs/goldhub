//! GoldSrc 4-channel HUD text runtime, localization, hybrid fonts (`QFONT` + `Verdana`), and CS 1.6 scenario rules.

use std::collections::VecDeque;

use bevy::prelude::*;
use goldsrc_game_cstrike::{CsGameRules, RoundState};

mod chat_tutor;
mod localization;
mod notify_console;
#[cfg(test)]
mod tests;

pub use chat_tutor::{
    HudBuyMenuRoot, HudBuyMenuText, HudCenterId, HudStatusContainer, HudStatusShadowText,
    HudStatusText, HudTalkLine, HudTalkShadowLine, HudTalkSpan, HudTutorRoot, HudTutorText,
    TutorState, process_hud_print_events_system, spawn_text_channel_nodes, update_buy_menu_system,
    update_client_hud_messages_system, update_cs_game_rules_system,
    update_hud_target_status_system, update_hud_tutor_system,
};
pub use localization::{CsLocalizationResource, HudFontResources, load_hud_fonts};
pub use notify_console::{
    ConsoleOverlayState, DeveloperMode, HudConsoleBodyText, HudConsoleCompletionText,
    HudConsoleInputText, HudConsoleRoot, HudConsoleScrollDownBtn, HudConsoleScrollThumb,
    HudConsoleScrollTrack, HudConsoleScrollUpBtn, HudConsoleTitleText, HudDeveloperText,
    HudNotifySlotBitmap, HudNotifySlotText, update_console_and_dev_hud_system,
    update_console_scroll_system,
};
use notify_console::{push_console_line, spawn_console_drawer};

pub(super) const MAX_CHAT_LINES: usize = 5;
pub(super) const MAX_NOTIFY_LINES: usize = 1;

/// GoldSrc engine text channels matching `HUD_PRINT*` (`const.h` / `CHudTextMessage`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HudPrintChannel {
    Center,
    Talk,
    Notify,
    Console,
}

/// Event requesting localized output onto one of the 4 GoldSrc HUD/console text channels.
#[derive(Event, Debug, Clone)]
pub struct HudPrintEvent {
    pub channel: HudPrintChannel,
    pub text: String,
    pub duration: f32,
}

/// Transient feed lines for `HUD_PRINTTALK` (bottom-left) and `HUD_PRINTNOTIFY` (top-left).
#[derive(Resource, Debug, Clone, Default)]
pub struct HudFeedState {
    pub talk: VecDeque<(String, f32)>,
    pub notify: VecDeque<(String, f32)>,
    pub center_message: Option<(String, f32)>,
}

/// Authoritative CS 1.6 round FSM wrapping [`goldsrc_game_cstrike::CsGameRules`].
#[derive(Resource, Debug, Clone)]
pub struct CsGameRulesState {
    pub rules: CsGameRules,
    pub synced_map: bool,
}

impl Default for CsGameRulesState {
    fn default() -> Self {
        let mut rules = CsGameRules::new(0.0, 105.0, false);
        rules.state = RoundState::RoundLive;
        rules.round_timer = rules.round_time_limit;
        Self {
            rules,
            synced_map: false,
        }
    }
}

pub const MAX_HUD_CHANNELS: usize = 4;
/// Maximum simultaneous AMXX-style `DHUD` message slots.
pub const MAX_DHUD_SLOTS: usize = 8;

/// GoldSrc `TE_TEXTMESSAGE` / `CHudMessage` display animation modes (`cl_dll/message.cpp`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextMessageEffect {
    /// Classic fade-in -> hold -> fade-out (`effect = 0`).
    #[default]
    FadeInOut = 0,
    /// Periodic `color2` highlight flicker (`effect = 1`).
    Flicker = 1,
    /// Per-character typewriter reveal with `fxtime` `color2 -> color1` scan tail (`effect = 2`).
    Typewriter = 2,
}

/// Plugin / map `HUD` (`channels 1..=4`) or `DHUD` (`CreditsFont`) text event (`TE_TEXTMESSAGE` parity).
#[derive(Event, Debug, Clone)]
pub struct ClientHudMessageEvent {
    /// Explicit channel `1..=4` for HUD messages; `None` selects an auto-slot or DHUD FIFO slot.
    pub channel: Option<u8>,
    /// `true` selects large bold `CreditsFont` (`DHUD`) and the 8-slot pool; `false` selects standard UI font.
    pub is_dhud: bool,
    pub text: String,
    /// Normalized horizontal screen coordinate (`0.0..=1.0`, negative = centered).
    pub x: f32,
    /// Normalized vertical screen coordinate (`0.0..=1.0`, negative = centered).
    pub y: f32,
    pub effect: TextMessageEffect,
    pub color1: Color,
    pub color2: Color,
    /// Seconds to fade in (`FadeInOut`/`Flicker`) or seconds per character (`Typewriter`).
    pub fadein: f32,
    pub fadeout: f32,
    pub holdtime: f32,
    /// Seconds for newly typed characters to transition from `color2` to `color1`.
    pub fxtime: f32,
}

impl Default for ClientHudMessageEvent {
    fn default() -> Self {
        Self {
            channel: Some(1),
            is_dhud: false,
            text: String::new(),
            x: -1.0,
            y: 0.65,
            effect: TextMessageEffect::FadeInOut,
            color1: Color::srgba(1.0, 1.0, 1.0, 1.0),
            color2: Color::srgba(1.0, 1.0, 1.0, 1.0),
            fadein: 0.25,
            fadeout: 0.5,
            holdtime: 3.0,
            fxtime: 0.25,
        }
    }
}

/// Active timer state for a scheduled HUD or DHUD message.
#[derive(Debug, Clone)]
pub struct ActiveClientTextMessage {
    pub msg: ClientHudMessageEvent,
    pub elapsed: f32,
    pub seed: u32,
}

/// Frame-evaluated split text for a HUD/DHUD channel slot.
#[derive(Debug, Clone, PartialEq)]
pub struct EvaluatedClientText {
    pub prefix: String,
    pub prefix_color: Color,
    pub tail: String,
    pub tail_color: Color,
}

impl ActiveClientTextMessage {
    /// Evaluates visibility, revealed prefix/tail substrings, and alpha at `self.elapsed`.
    #[must_use]
    pub fn evaluate(&self) -> Option<EvaluatedClientText> {
        match self.msg.effect {
            TextMessageEffect::FadeInOut | TextMessageEffect::Flicker => {
                self.evaluate_fade_or_flicker()
            }
            TextMessageEffect::Typewriter => self.evaluate_typewriter(),
        }
    }

    fn evaluate_fade_or_flicker(&self) -> Option<EvaluatedClientText> {
        let c1 = self.msg.color1.to_srgba();
        let c2 = self.msg.color2.to_srgba();
        let fadein = self.msg.fadein.max(0.0);
        let hold = self.msg.holdtime.max(0.0);
        let fadeout = self.msg.fadeout.max(0.0);
        let total = fadein + hold + fadeout;
        if self.msg.text.is_empty() || self.elapsed >= total || total <= 0.0 {
            return None;
        }
        let blend = if self.elapsed < fadein && fadein > 0.0 {
            (self.elapsed / fadein).clamp(0.0, 1.0)
        } else if self.elapsed < fadein + hold {
            1.0
        } else if fadeout > 0.0 {
            ((total - self.elapsed) / fadeout).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let use_c2 = if self.msg.effect == TextMessageEffect::Flicker {
            let tick = (self.elapsed * 30.0) as u32;
            let hash = self
                .seed
                .wrapping_mul(747_796_405)
                .wrapping_add(tick.wrapping_mul(2_891_336_453));
            ((hash >> 16) % 100) < 12
        } else {
            false
        };
        let base = if use_c2 { c2 } else { c1 };
        let color = Color::srgba(base.red, base.green, base.blue, base.alpha * blend);
        Some(EvaluatedClientText {
            prefix: self.msg.text.clone(),
            prefix_color: color,
            tail: String::new(),
            tail_color: color,
        })
    }

    fn evaluate_typewriter(&self) -> Option<EvaluatedClientText> {
        let total_chars = self.msg.text.chars().count();
        if total_chars == 0 {
            return None;
        }
        let c1 = self.msg.color1.to_srgba();
        let c2 = self.msg.color2.to_srgba();
        let char_time = self.msg.fadein.max(0.0);
        let scan_duration = char_time * total_chars as f32;
        let hold = self.msg.holdtime.max(0.0);
        let fadeout = self.msg.fadeout.max(0.0);
        let total = scan_duration + hold + fadeout;
        if self.elapsed >= total || total <= 0.0 {
            return None;
        }
        let fade_alpha = if self.elapsed <= scan_duration + hold {
            1.0
        } else if fadeout > 0.0 {
            ((total - self.elapsed) / fadeout).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let visible_chars = if char_time <= 0.0 {
            total_chars
        } else {
            (((self.elapsed / char_time).floor() as usize) + 1).min(total_chars)
        };
        let tail_idx = visible_chars.saturating_sub(1);
        let byte_before_tail = self
            .msg
            .text
            .char_indices()
            .nth(tail_idx)
            .map_or(self.msg.text.len(), |(idx, _)| idx);
        let byte_after_tail = self
            .msg
            .text
            .char_indices()
            .nth(visible_chars)
            .map_or(self.msg.text.len(), |(idx, _)| idx);
        let prefix = self.msg.text[..byte_before_tail].to_string();
        let tail = self.msg.text[byte_before_tail..byte_after_tail].to_string();
        let tail_age = if char_time > 0.0 {
            (self.elapsed - (tail_idx as f32) * char_time).max(0.0)
        } else {
            self.elapsed
        };
        let fx = self.msg.fxtime.max(0.0);
        let tail_blend = if fx > 0.0 && tail_age < fx {
            (1.0 - (tail_age / fx)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let prefix_color = Color::srgba(c1.red, c1.green, c1.blue, c1.alpha * fade_alpha);
        let tail_color = Color::srgba(
            c1.red + (c2.red - c1.red) * tail_blend,
            c1.green + (c2.green - c1.green) * tail_blend,
            c1.blue + (c2.blue - c1.blue) * tail_blend,
            (c1.alpha + (c2.alpha - c1.alpha) * tail_blend) * fade_alpha,
        );
        Some(EvaluatedClientText {
            prefix,
            prefix_color,
            tail,
            tail_color,
        })
    }
}

/// Manages 4 persistent `HUD` channel slots and up to 8 `DHUD` slots without per-frame allocations.
#[derive(Resource, Debug, Default)]
pub struct ClientHudMessagePool {
    pub hud_channels: [Option<ActiveClientTextMessage>; MAX_HUD_CHANNELS],
    pub dhud_slots: VecDeque<ActiveClientTextMessage>,
    next_seed: u32,
}

impl ClientHudMessagePool {
    /// Queues a `ClientHudMessageEvent` into its target HUD channel or DHUD slot.
    pub fn push(&mut self, msg: ClientHudMessageEvent) {
        self.next_seed = self.next_seed.wrapping_add(1);
        let active = ActiveClientTextMessage {
            msg,
            elapsed: 0.0,
            seed: self.next_seed,
        };
        if active.msg.is_dhud {
            while self.dhud_slots.len() >= MAX_DHUD_SLOTS {
                self.dhud_slots.pop_front();
            }
            self.dhud_slots.push_back(active);
            return;
        }
        if let Some(ch) = active.msg.channel {
            let idx = (ch.clamp(1, MAX_HUD_CHANNELS as u8) - 1) as usize;
            self.hud_channels[idx] = Some(active);
            return;
        }
        if let Some(slot) = self.hud_channels.iter_mut().find(|slot| {
            slot.as_ref().is_some_and(|existing| {
                (existing.msg.x - active.msg.x).abs() < 0.0001
                    && (existing.msg.y - active.msg.y).abs() < 0.0001
            })
        }) {
            *slot = Some(active);
            return;
        }
        if let Some(empty) = self.hud_channels.iter_mut().find(|s| s.is_none()) {
            *empty = Some(active);
            return;
        }
        if let Some(oldest) = self.hud_channels.iter_mut().max_by(|a, b| {
            let ea = a.as_ref().map_or(0.0, |m| m.elapsed);
            let eb = b.as_ref().map_or(0.0, |m| m.elapsed);
            ea.total_cmp(&eb)
        }) {
            *oldest = Some(active);
        }
    }

    /// Advances active HUD and DHUD timers by `dt` seconds and expires completed entries.
    pub fn tick(&mut self, dt: f32) {
        for slot in &mut self.hud_channels {
            if let Some(msg) = slot {
                msg.elapsed += dt;
                if msg.evaluate().is_none() {
                    *slot = None;
                }
            }
        }
        self.dhud_slots.retain_mut(|msg| {
            msg.elapsed += dt;
            msg.evaluate().is_some()
        });
    }
}

#[derive(Component)]
pub struct ClientTextContainerNode {
    pub is_dhud: bool,
    pub slot: usize,
}

#[derive(Component)]
pub struct ClientTextPrefixSpan {
    pub is_dhud: bool,
    pub slot: usize,
}

#[derive(Component)]
pub struct ClientTextTailSpan {
    pub is_dhud: bool,
    pub slot: usize,
}

pub(super) fn spawn_client_text_slot(
    commands: &mut Commands,
    is_dhud: bool,
    slot: usize,
    font: Handle<Font>,
    font_size: f32,
) {
    let smoothing = if is_dhud {
        bevy::text::FontSmoothing::AntiAliased
    } else {
        bevy::text::FontSmoothing::None
    };
    commands
        .spawn((
            ClientTextContainerNode { is_dhud, slot },
            Text::new(""),
            TextFont {
                font: font.clone(),
                font_size,
                font_smoothing: smoothing,
            },
            TextLayout::new_with_justify(JustifyText::Center),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                top: Val::Px(0.0),
                width: Val::Percent(100.0),
                ..default()
            },
            GlobalZIndex(if is_dhud { 73 } else { 72 }),
            Visibility::Hidden,
        ))
        .with_children(|parent| {
            parent.spawn((
                ClientTextPrefixSpan { is_dhud, slot },
                TextSpan::new(""),
                TextFont {
                    font: font.clone(),
                    font_size,
                    font_smoothing: smoothing,
                },
                TextColor::WHITE,
            ));
            parent.spawn((
                ClientTextTailSpan { is_dhud, slot },
                TextSpan::new(""),
                TextFont {
                    font,
                    font_size,
                    font_smoothing: smoothing,
                },
                TextColor::WHITE,
            ));
        });
}
