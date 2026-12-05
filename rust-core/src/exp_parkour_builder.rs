//! Ola 38B — Pack Experimental `ParkourBuilderMaterials` (Parkour/Escalada estilo ParCool! + materiales de construcción extra).
//! Valida estamina y límites de impulso server-side para evitar vuelo ilegal.

use serde::{Deserialize, Serialize};

pub const MAX_PARKOUR_STAMINA: f32 = 100.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParkourMove {
    WallJump,
    LedgeGrab,
    WallClimb,
    SprintSlide,
    FallRoll,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ParkourOutcome {
    pub accepted: bool,
    pub vertical_boost: f32,
    pub forward_boost: f32,
    pub fall_damage_multiplier: f32,
    pub stamina_remaining: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParkourPlayerState {
    pub stamina: f32,
    pub consecutive_wall_jumps: u8,
    pub on_ground: bool,
}

impl Default for ParkourPlayerState {
    fn default() -> Self {
        Self {
            stamina: MAX_PARKOUR_STAMINA,
            consecutive_wall_jumps: 0,
            on_ground: true,
        }
    }
}

impl ParkourPlayerState {
    pub fn tick_regen(&mut self, resting: bool) {
        let rate = if self.on_ground && resting {
            6.0
        } else if self.on_ground {
            3.0
        } else {
            0.0
        };
        self.stamina = (self.stamina + rate).min(MAX_PARKOUR_STAMINA);
        if self.on_ground {
            self.consecutive_wall_jumps = 0;
        }
    }

    /// Ejecuta una maniobra de parkour con validación anti-fly server-side.
    pub fn perform(
        &mut self,
        enabled: bool,
        mv: ParkourMove,
        adjacent_wall: bool,
        ledge_height_blocks: u8,
    ) -> ParkourOutcome {
        let reject = ParkourOutcome {
            accepted: false,
            vertical_boost: 0.0,
            forward_boost: 0.0,
            fall_damage_multiplier: 1.0,
            stamina_remaining: self.stamina,
        };
        if !enabled {
            return reject;
        }

        let (cost, v_boost, f_boost, fall_mult) = match mv {
            ParkourMove::WallJump => {
                if !adjacent_wall || self.consecutive_wall_jumps >= 2 {
                    return reject;
                }
                (22.0, 0.44, 0.35, 1.0)
            }
            ParkourMove::LedgeGrab => {
                if !(1..=2).contains(&ledge_height_blocks) {
                    return reject;
                }
                (15.0, 0.38, 0.20, 1.0)
            }
            ParkourMove::WallClimb => {
                if !adjacent_wall {
                    return reject;
                }
                (12.0, 0.24, 0.05, 1.0)
            }
            ParkourMove::SprintSlide => {
                if !self.on_ground {
                    return reject;
                }
                (16.0, 0.0, 0.55, 1.0)
            }
            ParkourMove::FallRoll => (18.0, 0.0, 0.25, 0.35),
        };

        if self.stamina < cost {
            return reject;
        }
        self.stamina = (self.stamina - cost).max(0.0);
        if mv == ParkourMove::WallJump {
            self.consecutive_wall_jumps = self.consecutive_wall_jumps.saturating_add(1);
            self.on_ground = false;
        }
        ParkourOutcome {
            accepted: true,
            vertical_boost: v_boost,
            forward_boost: f_boost,
            fall_damage_multiplier: fall_mult,
            stamina_remaining: self.stamina,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BuilderMaterialKind {
    ClayTileRoof,
    SlatePitchedRoof,
    OakTimberBeam,
    CarvedBasaltPillar,
    ChiseledLimestone,
    ClimbingRope,
    ReinforcedScaffold,
}

impl BuilderMaterialKind {
    pub fn block_id(self) -> &'static str {
        match self {
            Self::ClayTileRoof => "bedrockdroid:clay_tile_roof",
            Self::SlatePitchedRoof => "bedrockdroid:slate_pitched_roof",
            Self::OakTimberBeam => "bedrockdroid:oak_timber_beam",
            Self::CarvedBasaltPillar => "bedrockdroid:carved_basalt_pillar",
            Self::ChiseledLimestone => "bedrockdroid:chiseled_limestone",
            Self::ClimbingRope => "bedrockdroid:climbing_rope",
            Self::ReinforcedScaffold => "bedrockdroid:reinforced_scaffold",
        }
    }

    pub fn is_climbable(self) -> bool {
        matches!(self, Self::ClimbingRope | Self::ReinforcedScaffold)
    }

    pub fn all() -> &'static [Self] {
        &[
            Self::ClayTileRoof,
            Self::SlatePitchedRoof,
            Self::OakTimberBeam,
            Self::CarvedBasaltPillar,
            Self::ChiseledLimestone,
            Self::ClimbingRope,
            Self::ReinforcedScaffold,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wall_jump_enforces_anti_fly_cap_and_stamina() {
        let mut p = ParkourPlayerState::default();
        assert!(!p.perform(false, ParkourMove::WallJump, true, 0).accepted);
        assert!(p.perform(true, ParkourMove::WallJump, true, 0).accepted);
        assert!(p.perform(true, ParkourMove::WallJump, true, 0).accepted);
        // 3er wall-jump consecutivo sin tocar suelo -> bloqueado (anti-fly)
        assert!(!p.perform(true, ParkourMove::WallJump, true, 0).accepted);
        p.on_ground = true;
        p.tick_regen(true);
        assert!(p.perform(true, ParkourMove::WallJump, true, 0).accepted);
    }

    #[test]
    fn fall_roll_reduces_damage_and_builder_ropes_are_climbable() {
        let mut p = ParkourPlayerState::default();
        let out = p.perform(true, ParkourMove::FallRoll, false, 0);
        assert!(out.accepted);
        assert!(out.fall_damage_multiplier < 0.5);
        assert!(BuilderMaterialKind::ClimbingRope.is_climbable());
        assert_eq!(BuilderMaterialKind::all().len(), 7);
    }
}
