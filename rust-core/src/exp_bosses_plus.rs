//! Ola 38B — Pack Experimental `BossesPlus` (Frostmaw, Ferrous Wroughtnaut y Void Blossom).
//! Jefes opcionales con fases telegráficas justas, vulnerabilidad posicional y recompensas únicas balanceadas.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtraBossKind {
    Frostmaw,
    FerrousWroughtnaut,
    VoidBlossom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BossActionPhase {
    Idle,
    Telegraphing,
    Striking,
    Recovering,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExtraBossState {
    pub kind: ExtraBossKind,
    pub hp: f32,
    pub max_hp: f32,
    pub phase: BossActionPhase,
    pub phase_ticks_left: u16,
    pub enraged: bool,
}

impl ExtraBossKind {
    pub fn arena_biome(self) -> &'static str {
        match self {
            Self::Frostmaw => "snowy_plains",
            Self::FerrousWroughtnaut => "underground_chamber",
            Self::VoidBlossom => "deep_lush_cave",
        }
    }

    pub fn unique_reward(self) -> &'static str {
        match self {
            Self::Frostmaw => "bedrockdroid:frost_crystal_core",
            Self::FerrousWroughtnaut => "bedrockdroid:wrought_helm",
            Self::VoidBlossom => "bedrockdroid:void_lily_staff",
        }
    }

    pub fn max_hp(self) -> f32 {
        match self {
            Self::Frostmaw => 240.0,
            Self::FerrousWroughtnaut => 180.0,
            Self::VoidBlossom => 280.0,
        }
    }
}

impl ExtraBossState {
    pub fn spawn(enabled: bool, kind: ExtraBossKind) -> Option<Self> {
        if !enabled {
            return None;
        }
        let max_hp = kind.max_hp();
        Some(Self {
            kind,
            hp: max_hp,
            max_hp,
            phase: BossActionPhase::Idle,
            phase_ticks_left: 20,
            enraged: false,
        })
    }

    /// Avanza la máquina de estados telegráfica del jefe (Idle -> Telegraphing -> Striking -> Recovering).
    pub fn tick(&mut self) -> BossActionPhase {
        if self.phase_ticks_left > 0 {
            self.phase_ticks_left -= 1;
            return self.phase;
        }
        self.phase = match self.phase {
            BossActionPhase::Idle => {
                self.phase_ticks_left = if self.enraged { 18 } else { 26 };
                BossActionPhase::Telegraphing
            }
            BossActionPhase::Telegraphing => {
                self.phase_ticks_left = 10;
                BossActionPhase::Striking
            }
            BossActionPhase::Striking => {
                self.phase_ticks_left = 30;
                BossActionPhase::Recovering
            }
            BossActionPhase::Recovering => {
                self.phase_ticks_left = 20;
                BossActionPhase::Idle
            }
        };
        self.phase
    }

    /// Aplica daño respetando la mecánica del Wroughtnaut (solo vulnerable por la espalda mientras se recupera).
    pub fn apply_damage(&mut self, raw_damage: f32, hit_from_behind: bool) -> f32 {
        if raw_damage <= 0.0 || self.hp <= 0.0 {
            return 0.0;
        }
        if self.kind == ExtraBossKind::FerrousWroughtnaut
            && !(hit_from_behind && self.phase == BossActionPhase::Recovering)
        {
            return 0.0;
        }
        let applied = raw_damage.min(self.hp);
        self.hp = (self.hp - applied).max(0.0);
        if self.hp <= self.max_hp * 0.45 {
            self.enraged = true;
        }
        applied
    }

    pub fn bossbar_progress(&self) -> f32 {
        if self.max_hp <= 0.0 {
            return 0.0;
        }
        (self.hp / self.max_hp).clamp(0.0, 1.0)
    }

    pub fn is_defeated(&self) -> bool {
        self.hp <= 0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wroughtnaut_blocks_frontal_hits_and_takes_back_damage_in_recovery() {
        assert!(ExtraBossState::spawn(false, ExtraBossKind::FerrousWroughtnaut).is_none());
        let mut boss = ExtraBossState::spawn(true, ExtraBossKind::FerrousWroughtnaut).unwrap_or(
            ExtraBossState {
                kind: ExtraBossKind::FerrousWroughtnaut,
                hp: 180.0,
                max_hp: 180.0,
                phase: BossActionPhase::Idle,
                phase_ticks_left: 0,
                enraged: false,
            },
        );
        assert_eq!(boss.apply_damage(25.0, false), 0.0);
        boss.phase = BossActionPhase::Recovering;
        assert_eq!(boss.apply_damage(25.0, true), 25.0);
        assert!(boss.bossbar_progress() < 1.0);
    }

    #[test]
    fn boss_cycles_through_telegraph_before_strike() {
        let mut boss =
            ExtraBossState::spawn(true, ExtraBossKind::Frostmaw).unwrap_or(ExtraBossState {
                kind: ExtraBossKind::Frostmaw,
                hp: 240.0,
                max_hp: 240.0,
                phase: BossActionPhase::Idle,
                phase_ticks_left: 0,
                enraged: false,
            });
        boss.phase_ticks_left = 0;
        assert_eq!(boss.tick(), BossActionPhase::Telegraphing);
    }
}
