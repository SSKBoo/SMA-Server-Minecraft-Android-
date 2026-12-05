use crate::redstone::block_state_hash_nbtx_props;
use crate::world::ChunkStore;
use bytes::Bytes;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeatherKind {
    Clear,
    Rain,
    Thunder,
}

impl WeatherKind {
    pub fn from_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "clear" | "sun" | "despejado" => Some(Self::Clear),
            "rain" | "lluvia" => Some(Self::Rain),
            "thunder" | "storm" | "tormenta" => Some(Self::Thunder),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct WeatherStepOutcome {
    pub packets: Vec<Bytes>,
    pub lightning_strike: Option<(i32, i32, i32)>,
}

#[derive(Debug, Clone)]
pub struct WeatherState {
    pub kind: WeatherKind,
    pub ticks_remaining: u32,
    pub rain_level: f32,
    lightning_cooldown: u32,
    seed: u64,
}

impl Default for WeatherState {
    fn default() -> Self {
        Self::new(20260401)
    }
}

impl WeatherState {
    pub fn new(seed: u64) -> Self {
        Self {
            kind: WeatherKind::Clear,
            ticks_remaining: 24_000,
            rain_level: 0.0,
            lightning_cooldown: 200,
            seed,
        }
    }

    pub fn is_raining(&self) -> bool {
        matches!(self.kind, WeatherKind::Rain | WeatherKind::Thunder)
    }

    pub fn is_thundering(&self) -> bool {
        self.kind == WeatherKind::Thunder
    }

    pub fn set_weather(&mut self, kind: WeatherKind, duration_ticks: u32) -> Vec<Bytes> {
        self.kind = kind;
        self.ticks_remaining = duration_ticks.max(200);
        self.rain_level = if self.is_raining() { 1.0 } else { 0.0 };
        self.lightning_cooldown = 80;
        self.sync_packets()
    }

    pub fn sync_packets(&self) -> Vec<Bytes> {
        match self.kind {
            WeatherKind::Clear => vec![
                build_v2225_weather_level_event_bytes(3003, 0),
                build_v2225_weather_level_event_bytes(3004, 0),
            ],
            WeatherKind::Rain => vec![
                build_v2225_weather_level_event_bytes(3001, 65535),
                build_v2225_weather_level_event_bytes(3004, 0),
            ],
            WeatherKind::Thunder => vec![
                build_v2225_weather_level_event_bytes(3001, 65535),
                build_v2225_weather_level_event_bytes(3002, 65535),
            ],
        }
    }

    fn next_rand(&mut self) -> u64 {
        self.seed = self
            .seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.seed
    }

    pub fn step(
        &mut self,
        store: Option<&ChunkStore>,
        anchor_xz: Option<(i32, i32)>,
    ) -> WeatherStepOutcome {
        let mut out = WeatherStepOutcome::default();
        if self.ticks_remaining > 0 {
            self.ticks_remaining -= 1;
        } else {
            let r = self.next_rand() % 100;
            let next_kind = match self.kind {
                WeatherKind::Clear => {
                    if r < 25 {
                        WeatherKind::Thunder
                    } else {
                        WeatherKind::Rain
                    }
                }
                WeatherKind::Rain | WeatherKind::Thunder => WeatherKind::Clear,
            };
            let dur = 6000 + ((self.next_rand() % 12_000) as u32);
            out.packets = self.set_weather(next_kind, dur);
        }

        if self.is_thundering() {
            if self.lightning_cooldown > 0 {
                self.lightning_cooldown -= 1;
            } else {
                self.lightning_cooldown = 120 + ((self.next_rand() % 160) as u32);
                if let Some((ax, az)) = anchor_xz {
                    let rx = ax + ((self.next_rand() % 49) as i32) - 24;
                    let rz = az + ((self.next_rand() % 49) as i32) - 24;
                    let target = if let Some(s) = store {
                        strike_lightning(s, (rx, 64, rz), 32)
                    } else {
                        (rx, 64, rz)
                    };
                    out.lightning_strike = Some(target);
                }
            }
        }
        out
    }
}

/// Redirige un rayo al `lightning_rod` más cercano dentro de `radius` o cae en el bloque superior sólido.
pub fn strike_lightning(
    store: &ChunkStore,
    center: (i32, i32, i32),
    radius: i32,
) -> (i32, i32, i32) {
    let rod_id = block_state_hash_nbtx_props("minecraft:lightning_rod", &[]);
    let r = radius.clamp(4, 32);
    let mut best_rod: Option<(i32, i32, i32, i32)> = None;
    for dx in -r..=r {
        for dz in -r..=r {
            let wx = center.0 + dx;
            let wz = center.2 + dz;
            for wy in 40..=120 {
                if store.get_block(wx, wy, wz) == rod_id {
                    let d2 = dx * dx + dz * dz;
                    if best_rod.is_none_or(|b| d2 < b.3) {
                        best_rod = Some((wx, wy, wz, d2));
                    }
                }
            }
        }
    }
    if let Some((rx, ry, rz, _)) = best_rod {
        return (rx, ry, rz);
    }
    for y in (0..=120).rev() {
        if store.is_solid(center.0, y, center.2) {
            return (center.0, y + 1, center.2);
        }
    }
    center
}

fn encode_varuint32(mut v: u32, out: &mut Vec<u8>) {
    loop {
        let mut b = (v & 0x7f) as u8;
        v >>= 7;
        if v != 0 {
            b |= 0x80;
        }
        out.push(b);
        if v == 0 {
            break;
        }
    }
}

#[inline]
fn zigzag32(v: i32) -> u32 {
    ((v << 1) ^ (v >> 31)) as u32
}

/// Construye `LevelEventPacket (0x19)` para clima Bedrock (`3001..=3004`).
pub fn build_v2225_weather_level_event_bytes(event_id: i32, data: i32) -> Bytes {
    let mut raw = Vec::with_capacity(24);
    encode_varuint32(0x19, &mut raw);
    encode_varuint32(zigzag32(event_id), &mut raw);
    for f in [0.0f32, 0.0f32, 0.0f32] {
        raw.extend_from_slice(&f.to_le_bytes());
    }
    encode_varuint32(zigzag32(data), &mut raw);
    Bytes::from(raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weather_transitions_and_lightning_rod_redirect_work() {
        let mut ws = WeatherState::new(42);
        assert!(!ws.is_raining());
        let pkts = ws.set_weather(WeatherKind::Thunder, 300);
        assert_eq!(pkts.len(), 2);
        assert!(ws.is_raining());
        assert!(ws.is_thundering());
        assert_eq!(pkts[0][0], 0x19);

        let mut store = ChunkStore::flat_for_test(0, 1, 2);
        let rod = block_state_hash_nbtx_props("minecraft:lightning_rod", &[]);
        store.set_block(6, 70, 6, rod);
        assert_eq!(strike_lightning(&store, (0, 64, 0), 12), (6, 70, 6));
    }
}
