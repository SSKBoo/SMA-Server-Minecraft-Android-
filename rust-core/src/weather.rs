use crate::dimensions::DimensionId;
use crate::world::ChunkStore;
use bytes::Bytes;
use std::collections::HashSet;

pub const LEVEL_EVENT_START_RAIN: i32 = 3001;
pub const LEVEL_EVENT_START_THUNDER: i32 = 3002;
pub const LEVEL_EVENT_STOP_RAIN: i32 = 3003;
pub const LEVEL_EVENT_STOP_THUNDER: i32 = 3004;
pub const LIGHTNING_ROD_RADIUS_SQ: i64 = 128 * 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WeatherKind {
    #[default]
    Clear,
    Rain,
    Thunder,
}

impl WeatherKind {
    pub fn from_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "clear" | "sun" => Some(Self::Clear),
            "rain" => Some(Self::Rain),
            "thunder" | "storm" => Some(Self::Thunder),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Clear => "clear",
            Self::Rain => "rain",
            Self::Thunder => "thunder",
        }
    }
}

fn encode_varuint32(mut v: u32, out: &mut Vec<u8>) {
    loop {
        let b = (v & 0x7F) as u8;
        v >>= 7;
        if v == 0 {
            out.push(b);
            break;
        }
        out.push(b | 0x80);
    }
}

fn encode_zigzag32(v: i32, out: &mut Vec<u8>) {
    let zz = ((v << 1) ^ (v >> 31)) as u32;
    encode_varuint32(zz, out);
}

/// Construye un paquete Bedrock `LevelEvent` (0x19) para cambios de clima.
pub fn build_level_event_bytes(event_id: i32, x: f32, y: f32, z: f32, data: i32) -> Bytes {
    let mut out = Vec::with_capacity(24);
    encode_varuint32(0x19, &mut out);
    encode_zigzag32(event_id, &mut out);
    out.extend_from_slice(&x.to_le_bytes());
    out.extend_from_slice(&y.to_le_bytes());
    out.extend_from_slice(&z.to_le_bytes());
    encode_zigzag32(data, &mut out);
    Bytes::from(out)
}

#[derive(Debug, Clone)]
pub struct WeatherState {
    pub kind: WeatherKind,
    pub remaining_ticks: u32,
    rng_state: u64,
    pub lightning_rods: HashSet<(DimensionId, i32, i32, i32)>,
}

impl Default for WeatherState {
    fn default() -> Self {
        Self::new(0x5745_4154_4845_5232)
    }
}

impl WeatherState {
    pub fn new(seed: u64) -> Self {
        Self {
            kind: WeatherKind::Clear,
            remaining_ticks: 12_000,
            rng_state: seed.max(1),
            lightning_rods: HashSet::new(),
        }
    }

    fn next_u32(&mut self) -> u32 {
        let mut x = self.rng_state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng_state = x.max(1);
        (x >> 32) as u32
    }

    pub fn is_raining(&self) -> bool {
        matches!(self.kind, WeatherKind::Rain | WeatherKind::Thunder)
    }

    pub fn is_thundering(&self) -> bool {
        self.kind == WeatherKind::Thunder
    }

    pub fn register_lightning_rod_in_dim(&mut self, dim: DimensionId, pos: (i32, i32, i32)) {
        self.lightning_rods.insert((dim, pos.0, pos.1, pos.2));
    }

    pub fn unregister_lightning_rod_in_dim(&mut self, dim: DimensionId, pos: (i32, i32, i32)) {
        self.lightning_rods.remove(&(dim, pos.0, pos.1, pos.2));
    }

    pub fn register_lightning_rod(&mut self, pos: (i32, i32, i32)) {
        self.register_lightning_rod_in_dim(DimensionId::Overworld, pos);
    }

    pub fn unregister_lightning_rod(&mut self, pos: (i32, i32, i32)) {
        self.unregister_lightning_rod_in_dim(DimensionId::Overworld, pos);
    }

    pub fn set_weather(
        &mut self,
        new_kind: WeatherKind,
        duration_ticks: Option<u32>,
    ) -> Vec<Bytes> {
        let prev = self.kind;
        self.kind = new_kind;
        self.remaining_ticks = duration_ticks.unwrap_or_else(|| match new_kind {
            WeatherKind::Clear => 12_000 + (self.next_u32() % 12_000),
            WeatherKind::Rain => 6_000 + (self.next_u32() % 6_000),
            WeatherKind::Thunder => 3_600 + (self.next_u32() % 6_000),
        });
        let mut pkts = Vec::new();
        if prev != new_kind {
            match new_kind {
                WeatherKind::Clear => {
                    if prev == WeatherKind::Thunder {
                        pkts.push(build_level_event_bytes(
                            LEVEL_EVENT_STOP_THUNDER,
                            0.0,
                            0.0,
                            0.0,
                            0,
                        ));
                    }
                    pkts.push(build_level_event_bytes(
                        LEVEL_EVENT_STOP_RAIN,
                        0.0,
                        0.0,
                        0.0,
                        0,
                    ));
                }
                WeatherKind::Rain => {
                    if prev == WeatherKind::Thunder {
                        pkts.push(build_level_event_bytes(
                            LEVEL_EVENT_STOP_THUNDER,
                            0.0,
                            0.0,
                            0.0,
                            0,
                        ));
                    } else {
                        pkts.push(build_level_event_bytes(
                            LEVEL_EVENT_START_RAIN,
                            0.0,
                            0.0,
                            0.0,
                            65_535,
                        ));
                    }
                }
                WeatherKind::Thunder => {
                    if prev == WeatherKind::Clear {
                        pkts.push(build_level_event_bytes(
                            LEVEL_EVENT_START_RAIN,
                            0.0,
                            0.0,
                            0.0,
                            65_535,
                        ));
                    }
                    pkts.push(build_level_event_bytes(
                        LEVEL_EVENT_START_THUNDER,
                        0.0,
                        0.0,
                        0.0,
                        65_535,
                    ));
                }
            }
        }
        pkts
    }

    /// Avanza 1 tick de clima y realiza transición automática cuando vence `remaining_ticks`.
    pub fn tick(&mut self) -> Vec<Bytes> {
        if self.remaining_ticks > 1 {
            self.remaining_ticks -= 1;
            return Vec::new();
        }
        let roll = self.next_u32() % 10;
        let next_kind = match self.kind {
            WeatherKind::Clear => {
                if roll < 3 {
                    WeatherKind::Thunder
                } else {
                    WeatherKind::Rain
                }
            }
            WeatherKind::Rain => {
                if roll < 3 {
                    WeatherKind::Thunder
                } else {
                    WeatherKind::Clear
                }
            }
            WeatherKind::Thunder => WeatherKind::Clear,
        };
        self.set_weather(next_kind, None)
    }

    pub fn strike_lightning_in_dim(
        &self,
        dim: DimensionId,
        store: &ChunkStore,
        x: i32,
        z: i32,
        rod_id: u32,
    ) -> (i32, i32, i32, bool) {
        let mut best: Option<((i32, i32, i32), i64)> = None;
        for &(rdim, rx, ry, rz) in &self.lightning_rods {
            if rdim != dim {
                continue;
            }
            if rod_id != 0 && store.get_block(rx, ry, rz) != rod_id {
                continue;
            }
            let dx = i64::from(rx - x);
            let dz = i64::from(rz - z);
            let d2 = dx * dx + dz * dz;
            if d2 <= LIGHTNING_ROD_RADIUS_SQ && best.is_none_or(|(_, bd2)| d2 < bd2) {
                best = Some(((rx, ry, rz), d2));
            }
        }
        if let Some(((rx, ry, rz), _)) = best {
            return (rx, ry + 1, rz, true);
        }
        let mut surface_y = 64;
        for y in (-63..=319).rev() {
            if store.is_solid(x, y, z) {
                surface_y = y + 1;
                break;
            }
        }
        (x, surface_y, z, false)
    }

    /// Calcula el punto de impacto de un rayo en `(x, z)` (Overworld), redirigiendo al pararrayos más cercano
    /// dentro de un radio de 128 bloques si existe un `lightning_rod` activo.
    pub fn strike_lightning(
        &self,
        store: &ChunkStore,
        x: i32,
        z: i32,
        rod_id: u32,
    ) -> (i32, i32, i32, bool) {
        self.strike_lightning_in_dim(DimensionId::Overworld, store, x, z, rod_id)
    }

    pub fn parse_weather_command(cmd: &str) -> Option<(WeatherKind, Option<u32>)> {
        let parts: Vec<&str> = cmd.split_whitespace().collect();
        if parts.len() < 2 || !parts[0].eq_ignore_ascii_case("/weather") {
            return None;
        }
        let kind = WeatherKind::from_name(parts[1])?;
        let secs = parts.get(2).and_then(|s| s.parse::<u32>().ok());
        let ticks = secs.map(|s| s.saturating_mul(20).clamp(20, 1_000_000));
        Some((kind, ticks))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weather_transitions_commands_and_lightning_rod_redirection() {
        let mut ws = WeatherState::new(42);
        assert_eq!(ws.kind, WeatherKind::Clear);

        let (k, dur) = WeatherState::parse_weather_command("/weather thunder 10").unwrap();
        assert_eq!(k, WeatherKind::Thunder);
        assert_eq!(dur, Some(200));

        let pkts = ws.set_weather(k, dur);
        assert_eq!(pkts.len(), 2);
        assert!(ws.is_raining() && ws.is_thundering());

        let mut store = ChunkStore::flat_for_test(0, 1, 2);
        let rod_id = 777;
        store.set_block(30, 65, 30, rod_id);
        ws.register_lightning_rod((30, 65, 30));
        let (tx, ty, tz, redirected) = ws.strike_lightning(&store, 10, 10, rod_id);
        assert!(redirected);
        assert_eq!((tx, ty, tz), (30, 66, 30));

        for _ in 0..200 {
            let _ = ws.tick();
        }
        assert_eq!(ws.kind, WeatherKind::Clear);
    }
}
