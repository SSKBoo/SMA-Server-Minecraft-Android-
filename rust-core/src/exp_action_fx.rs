//! Ola 38A — Pack Experimental `ActionFx` (estilo Actions & Stuff, 100% server-side).
//! Emite eventos de partículas y sonido deterministas con rate-limit por jugador para no saturar TPS.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionFxKind {
    SprintDust,
    LandingPuff,
    ShieldBlockSparks,
    CriticalBurst,
    WaterSplash,
    TreeChopLeaves,
    AmbientStep,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParticleBurstEvent {
    pub kind: ActionFxKind,
    pub particle_id: &'static str,
    pub sound_id: &'static str,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub count: u8,
    pub spread: f32,
}

#[derive(Debug, Clone, Default)]
pub struct ActionFxEngine {
    last_emit_tick: HashMap<(u64, ActionFxKind), u64>,
    pub max_events_per_tick: usize,
    emitted_this_tick: usize,
    current_tick: u64,
}

impl ActionFxEngine {
    pub fn new() -> Self {
        Self {
            last_emit_tick: HashMap::new(),
            max_events_per_tick: 48,
            emitted_this_tick: 0,
            current_tick: 0,
        }
    }

    pub fn begin_tick(&mut self, tick: u64) {
        if tick != self.current_tick {
            self.current_tick = tick;
            self.emitted_this_tick = 0;
        }
    }

    fn cooldown_ticks(kind: ActionFxKind) -> u64 {
        match kind {
            ActionFxKind::SprintDust => 4,
            ActionFxKind::LandingPuff => 6,
            ActionFxKind::ShieldBlockSparks => 2,
            ActionFxKind::CriticalBurst => 2,
            ActionFxKind::WaterSplash => 5,
            ActionFxKind::TreeChopLeaves => 3,
            ActionFxKind::AmbientStep => 8,
        }
    }

    fn descriptor(kind: ActionFxKind) -> (&'static str, &'static str, u8, f32) {
        match kind {
            ActionFxKind::SprintDust => ("minecraft:basic_smoke_particle", "step.grass", 3, 0.25),
            ActionFxKind::LandingPuff => {
                ("minecraft:knockback_roar_particle", "fall.small", 6, 0.45)
            }
            ActionFxKind::ShieldBlockSparks => (
                "minecraft:critical_hit_emitter",
                "item.shield.block",
                8,
                0.35,
            ),
            ActionFxKind::CriticalBurst => (
                "minecraft:critical_hit_emitter",
                "game.player.attack.strong",
                10,
                0.4,
            ),
            ActionFxKind::WaterSplash => {
                ("minecraft:water_splash_particle", "random.splash", 9, 0.5)
            }
            ActionFxKind::TreeChopLeaves => (
                "minecraft:falling_dust_top_snow_particle",
                "dig.wood",
                7,
                0.6,
            ),
            ActionFxKind::AmbientStep => ("minecraft:basic_smoke_particle", "step.stone", 2, 0.15),
        }
    }

    /// Genera un evento de partículas si el pack está habilitado y respeta cooldown y presupuesto TPS.
    pub fn emit(
        &mut self,
        enabled: bool,
        player_id: u64,
        kind: ActionFxKind,
        x: f32,
        y: f32,
        z: f32,
    ) -> Option<ParticleBurstEvent> {
        if !enabled || self.emitted_this_tick >= self.max_events_per_tick {
            return None;
        }
        let cd = Self::cooldown_ticks(kind);
        if let Some(&prev) = self.last_emit_tick.get(&(player_id, kind)) {
            if self.current_tick.saturating_sub(prev) < cd {
                return None;
            }
        }
        self.last_emit_tick
            .insert((player_id, kind), self.current_tick);
        self.emitted_this_tick = self.emitted_this_tick.saturating_add(1);
        let (particle_id, sound_id, count, spread) = Self::descriptor(kind);
        Some(ParticleBurstEvent {
            kind,
            particle_id,
            sound_id,
            x,
            y,
            z,
            count,
            spread,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_pack_emits_nothing_preserving_vanilla() {
        let mut fx = ActionFxEngine::new();
        fx.begin_tick(10);
        assert!(fx
            .emit(false, 1, ActionFxKind::SprintDust, 0.0, 64.0, 0.0)
            .is_none());
    }

    #[test]
    fn cooldown_and_budget_cap_prevent_packet_spam() {
        let mut fx = ActionFxEngine::new();
        fx.max_events_per_tick = 2;
        fx.begin_tick(10);
        assert!(fx
            .emit(true, 1, ActionFxKind::SprintDust, 0.0, 64.0, 0.0)
            .is_some());
        // Mismo jugador dentro del cooldown de 4 ticks -> bloqueado
        assert!(fx
            .emit(true, 1, ActionFxKind::SprintDust, 1.0, 64.0, 0.0)
            .is_none());
        // Segundo evento distinto dentro del presupuesto -> permitido
        assert!(fx
            .emit(true, 1, ActionFxKind::CriticalBurst, 1.0, 64.0, 0.0)
            .is_some());
        // Tercer evento excede presupuesto del tick -> bloqueado
        assert!(fx
            .emit(true, 2, ActionFxKind::WaterSplash, 2.0, 64.0, 0.0)
            .is_none());
        // Al avanzar 4 ticks el cooldown expira y el presupuesto se reinicia
        fx.begin_tick(14);
        assert!(fx
            .emit(true, 1, ActionFxKind::SprintDust, 2.0, 64.0, 0.0)
            .is_some());
    }
}
