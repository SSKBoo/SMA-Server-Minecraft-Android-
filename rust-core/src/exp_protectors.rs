//! Ola 38B — Pack Experimental `ProtectorsPlus` (Copper Golem, Tuff Golem, Obsidian Sentinel y Frost Warden).
//! Incluye validación de patrón 3D de invocación, lealtad al jugador/aldea y límite estricto por chunk.

use serde::{Deserialize, Serialize};

pub const MAX_PROTECTORS_PER_CHUNK: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProtectorKind {
    CopperGolem,
    TuffGolem,
    ObsidianSentinel,
    FrostWarden,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ProtectorStats {
    pub kind: ProtectorKind,
    pub max_hp: f32,
    pub attack_damage: f32,
    pub speed: f32,
    pub blast_resistant: bool,
    pub ranged_slow_secs: u8,
    pub base_block: &'static str,
    pub head_block: &'static str,
}

impl ProtectorKind {
    pub fn stats(self) -> ProtectorStats {
        match self {
            Self::CopperGolem => ProtectorStats {
                kind: self,
                max_hp: 40.0,
                attack_damage: 6.0,
                speed: 0.28,
                blast_resistant: false,
                ranged_slow_secs: 0,
                base_block: "minecraft:copper_block",
                head_block: "minecraft:carved_pumpkin",
            },
            Self::TuffGolem => ProtectorStats {
                kind: self,
                max_hp: 50.0,
                attack_damage: 7.0,
                speed: 0.24,
                blast_resistant: false,
                ranged_slow_secs: 0,
                base_block: "minecraft:tuff",
                head_block: "minecraft:carved_pumpkin",
            },
            Self::ObsidianSentinel => ProtectorStats {
                kind: self,
                max_hp: 160.0,
                attack_damage: 14.0,
                speed: 0.16,
                blast_resistant: true,
                ranged_slow_secs: 0,
                base_block: "minecraft:obsidian",
                head_block: "minecraft:carved_pumpkin",
            },
            Self::FrostWarden => ProtectorStats {
                kind: self,
                max_hp: 80.0,
                attack_damage: 9.0,
                speed: 0.22,
                blast_resistant: false,
                ranged_slow_secs: 4,
                base_block: "minecraft:packed_ice",
                head_block: "minecraft:carved_pumpkin",
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProtectorInstance {
    pub runtime_id: u64,
    pub kind: ProtectorKind,
    pub owner_name: String,
    pub hp: f32,
    pub carried_item: Option<String>,
    pub chunk_x: i32,
    pub chunk_z: i32,
}

#[derive(Debug, Default)]
pub struct ProtectorRegistry {
    next_id: u64,
    protectors: Vec<ProtectorInstance>,
}

impl ProtectorRegistry {
    pub fn new() -> Self {
        Self {
            next_id: 900_000,
            protectors: Vec::new(),
        }
    }

    /// Invoca un protector verificando patrón base+cabeza, toggle activo y cap por chunk.
    pub fn try_summon(
        &mut self,
        enabled: bool,
        base_block: &str,
        head_block: &str,
        owner_name: &str,
        chunk_x: i32,
        chunk_z: i32,
    ) -> Result<ProtectorInstance, &'static str> {
        if !enabled {
            return Err("pack ProtectorsPlus desactivado");
        }
        let kind = [
            ProtectorKind::CopperGolem,
            ProtectorKind::TuffGolem,
            ProtectorKind::ObsidianSentinel,
            ProtectorKind::FrostWarden,
        ]
        .into_iter()
        .find(|k| {
            let s = k.stats();
            s.base_block == base_block && s.head_block == head_block
        })
        .ok_or("patrón de bloques no corresponde a ningún protector")?;

        let in_chunk = self
            .protectors
            .iter()
            .filter(|p| p.chunk_x == chunk_x && p.chunk_z == chunk_z)
            .count();
        if in_chunk >= MAX_PROTECTORS_PER_CHUNK {
            return Err("límite de protectores por chunk alcanzado");
        }

        self.next_id = self.next_id.saturating_add(1);
        let inst = ProtectorInstance {
            runtime_id: self.next_id,
            kind,
            owner_name: owner_name.to_string(),
            hp: kind.stats().max_hp,
            carried_item: None,
            chunk_x,
            chunk_z,
        };
        self.protectors.push(inst.clone());
        Ok(inst)
    }

    pub fn count(&self) -> usize {
        self.protectors.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summon_validates_pattern_toggle_and_chunk_cap() {
        let mut reg = ProtectorRegistry::new();
        assert!(reg
            .try_summon(
                false,
                "minecraft:copper_block",
                "minecraft:carved_pumpkin",
                "Steve",
                0,
                0
            )
            .is_err());

        for _ in 0..MAX_PROTECTORS_PER_CHUNK {
            assert!(reg
                .try_summon(
                    true,
                    "minecraft:obsidian",
                    "minecraft:carved_pumpkin",
                    "Steve",
                    0,
                    0
                )
                .is_ok());
        }
        // El 4º en el mismo chunk se bloquea para proteger TPS
        assert!(reg
            .try_summon(
                true,
                "minecraft:obsidian",
                "minecraft:carved_pumpkin",
                "Steve",
                0,
                0
            )
            .is_err());
        assert_eq!(reg.count(), MAX_PROTECTORS_PER_CHUNK);
    }
}
