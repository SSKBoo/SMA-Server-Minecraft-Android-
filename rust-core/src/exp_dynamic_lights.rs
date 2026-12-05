//! Ola 38A — Pack Experimental `DynamicColoredLights` (antorchas dinámicas de mano y colores).
//! Calcula deltas mínimos de luz por celda para evitar spam de paquetes y soporta tintes de color.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TorchColor {
    ClassicAmber,
    RubyRed,
    SoulBlue,
    EmeraldGreen,
    AmethystPurple,
    QuartzWhite,
    PrismarineCyan,
}

impl TorchColor {
    pub fn from_name(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "amber" | "gold" | "classic" | "dorada" => Some(Self::ClassicAmber),
            "red" | "ruby" | "roja" => Some(Self::RubyRed),
            "blue" | "soul" | "azul" => Some(Self::SoulBlue),
            "green" | "emerald" | "verde" => Some(Self::EmeraldGreen),
            "purple" | "amethyst" | "morada" => Some(Self::AmethystPurple),
            "white" | "quartz" | "blanca" => Some(Self::QuartzWhite),
            "cyan" | "prismarine" | "cian" => Some(Self::PrismarineCyan),
            _ => None,
        }
    }

    pub fn rgb_hex(self) -> &'static str {
        match self {
            Self::ClassicAmber => "#FFB347",
            Self::RubyRed => "#FF3B30",
            Self::SoulBlue => "#38BDF8",
            Self::EmeraldGreen => "#10B981",
            Self::AmethystPurple => "#A855F7",
            Self::QuartzWhite => "#F8FAFC",
            Self::PrismarineCyan => "#06B6D4",
        }
    }

    pub fn particle_id(self) -> &'static str {
        match self {
            Self::ClassicAmber => "minecraft:basic_flame_particle",
            Self::RubyRed => "minecraft:redstone_ore_dust_particle",
            Self::SoulBlue => "minecraft:blue_flame_particle",
            Self::EmeraldGreen => "minecraft:villager_happy",
            Self::AmethystPurple => "minecraft:mobspell_ambient",
            Self::QuartzWhite => "minecraft:endrod",
            Self::PrismarineCyan => "minecraft:spore_blossom_ambient_particle",
        }
    }

    pub fn waterproof(self) -> bool {
        matches!(self, Self::PrismarineCyan | Self::QuartzWhite)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DynamicLightSource {
    pub entity_id: u64,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub base_level: u8,
    pub color: TorchColor,
    pub underwater: bool,
    pub in_rain: bool,
}

impl DynamicLightSource {
    /// Nivel efectivo 0..=15 tomando en cuenta lluvia y sumersión.
    pub fn effective_level(&self) -> u8 {
        let clamped = self.base_level.min(15);
        if self.underwater && !self.color.waterproof() {
            return 0;
        }
        if self.in_rain && !self.color.waterproof() {
            return clamped.saturating_sub(3);
        }
        clamped
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LightCellDelta {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub level: u8,
    pub color: TorchColor,
}

#[derive(Debug, Default)]
pub struct DynamicLightEngine {
    active_by_entity: HashMap<u64, LightCellDelta>,
}

impl DynamicLightEngine {
    pub fn new() -> Self {
        Self::default()
    }

    /// Actualiza la posición de una fuente dinámica y devuelve solo los deltas cambiados (apagar vieja + encender nueva).
    pub fn update_source(&mut self, enabled: bool, src: DynamicLightSource) -> Vec<LightCellDelta> {
        if !enabled {
            return self.remove_entity(src.entity_id).into_iter().collect();
        }
        let level = src.effective_level();
        if level == 0 {
            return self.remove_entity(src.entity_id).into_iter().collect();
        }
        let next = LightCellDelta {
            x: src.x,
            y: src.y,
            z: src.z,
            level,
            color: src.color,
        };
        if let Some(prev) = self.active_by_entity.get(&src.entity_id) {
            if prev == &next {
                return Vec::new();
            }
            let clear_prev = LightCellDelta {
                x: prev.x,
                y: prev.y,
                z: prev.z,
                level: 0,
                color: prev.color,
            };
            self.active_by_entity.insert(src.entity_id, next.clone());
            return vec![clear_prev, next];
        }
        self.active_by_entity.insert(src.entity_id, next.clone());
        vec![next]
    }

    pub fn remove_entity(&mut self, entity_id: u64) -> Option<LightCellDelta> {
        self.active_by_entity
            .remove(&entity_id)
            .map(|prev| LightCellDelta {
                x: prev.x,
                y: prev.y,
                z: prev.z,
                level: 0,
                color: prev.color,
            })
    }

    pub fn active_count(&self) -> usize {
        self.active_by_entity.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn torch_dims_in_rain_and_extinguishes_underwater_unless_waterproof() {
        let normal = DynamicLightSource {
            entity_id: 1,
            x: 0,
            y: 64,
            z: 0,
            base_level: 14,
            color: TorchColor::RubyRed,
            underwater: false,
            in_rain: true,
        };
        assert_eq!(normal.effective_level(), 11);

        let submerged = DynamicLightSource {
            underwater: true,
            ..normal
        };
        assert_eq!(submerged.effective_level(), 0);

        let prismarine = DynamicLightSource {
            color: TorchColor::PrismarineCyan,
            ..submerged
        };
        assert_eq!(prismarine.effective_level(), 14);
    }

    #[test]
    fn emits_minimal_deltas_only_when_cell_changes() {
        let mut eng = DynamicLightEngine::new();
        let src = DynamicLightSource {
            entity_id: 7,
            x: 10,
            y: 64,
            z: 10,
            base_level: 14,
            color: TorchColor::AmethystPurple,
            underwater: false,
            in_rain: false,
        };
        assert_eq!(eng.update_source(true, src).len(), 1);
        // Misma celda -> 0 deltas (sin spam)
        assert!(eng.update_source(true, src).is_empty());
        // Se mueve 1 bloque -> 2 deltas (apaga anterior, enciende nueva)
        let moved = DynamicLightSource { x: 11, ..src };
        let deltas = eng.update_source(true, moved);
        assert_eq!(deltas.len(), 2);
        assert_eq!(deltas[0].level, 0);
        assert_eq!(deltas[1].level, 14);
        // Al desactivar pack limpia todo
        let cleared = eng.update_source(false, moved);
        assert_eq!(cleared.len(), 1);
        assert_eq!(cleared[0].level, 0);
    }
}
