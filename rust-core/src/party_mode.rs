use serde::{Deserialize, Serialize};

pub const PARTY_SHAKE_THRESHOLD_MPS2: f32 = 17.5;
pub const PARTY_COOLDOWN_MS: u64 = 4_000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SensorSample {
    pub ax: f32,
    pub ay: f32,
    pub az: f32,
    pub timestamp_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PartyTriggerOutcome {
    pub triggered: bool,
    pub magnitude_mps2: f32,
    pub beat_level: u8,
    pub announcement: Option<String>,
}

/// Motor "Modo Fiesta" reactivo al acelerómetro del celular (`SensorManager` -> JNI `pushSensorTelemetry`).
#[derive(Debug, Default)]
pub struct PartyModeEngine {
    pub enabled: bool,
    pub last_sample: Option<SensorSample>,
    pub last_trigger_ms: u64,
    pub combo_count: u32,
}

impl PartyModeEngine {
    pub fn push_accelerometer(
        &mut self,
        ax: f32,
        ay: f32,
        az: f32,
        timestamp_ms: u64,
    ) -> PartyTriggerOutcome {
        let mag = (ax * ax + ay * ay + az * az).sqrt();
        self.last_sample = Some(SensorSample {
            ax,
            ay,
            az,
            timestamp_ms,
        });

        if !self.enabled || !mag.is_finite() {
            return PartyTriggerOutcome {
                triggered: false,
                magnitude_mps2: mag,
                beat_level: 0,
                announcement: None,
            };
        }

        let cooled_down = self.last_trigger_ms == 0
            || timestamp_ms.saturating_sub(self.last_trigger_ms) >= PARTY_COOLDOWN_MS;
        if mag >= PARTY_SHAKE_THRESHOLD_MPS2 && cooled_down {
            self.last_trigger_ms = timestamp_ms;
            self.combo_count = self.combo_count.saturating_add(1);
            let beat_level = ((self.combo_count - 1) % 3) as u8;
            return PartyTriggerOutcome {
                triggered: true,
                magnitude_mps2: mag,
                beat_level,
                announcement: Some(format!(
                    "[Modo Fiesta #{}] ¡Sacudida {:.1} m/s²! Boost Speed/Jump activo.",
                    self.combo_count, mag
                )),
            };
        }

        PartyTriggerOutcome {
            triggered: false,
            magnitude_mps2: mag,
            beat_level: 0,
            announcement: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn party_mode_detects_accelerometer_shake_with_cooldown() {
        let mut pm = PartyModeEngine::default();
        pm.enabled = true;
        // Reposo ~9.81 m/s² -> no dispara
        let idle = pm.push_accelerometer(0.1, 9.8, 0.2, 1_000);
        assert!(!idle.triggered);

        // Sacudida fuerte -> dispara Modo Fiesta #1
        let shake1 = pm.push_accelerometer(15.0, 14.0, 6.0, 2_000);
        assert!(shake1.triggered);
        assert_eq!(pm.combo_count, 1);

        // Debounce dentro de 4s -> ignorado
        let too_soon = pm.push_accelerometer(20.0, 12.0, 0.0, 3_500);
        assert!(!too_soon.triggered);

        // Pasados 4s -> dispara #2
        let shake2 = pm.push_accelerometer(20.0, 12.0, 0.0, 6_500);
        assert!(shake2.triggered);
        assert_eq!(pm.combo_count, 2);
    }
}
