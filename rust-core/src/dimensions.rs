use crate::world::{ChunkStore, OverworldGenerator, WorldGenerator};
use bytes::Bytes;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[repr(i32)]
pub enum DimensionId {
    #[default]
    Overworld = 0,
    Nether = 1,
    TheEnd = 2,
}

impl DimensionId {
    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "overworld" | "0" => Some(Self::Overworld),
            "nether" | "the_nether" | "1" => Some(Self::Nether),
            "end" | "the_end" | "2" => Some(Self::TheEnd),
            _ => None,
        }
    }

    pub fn as_i32(self) -> i32 {
        self as i32
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NetherBiome {
    NetherWastes,
    CrimsonForest,
    WarpedForest,
    SoulSandValley,
    BasaltDeltas,
}

impl NetherBiome {
    pub fn bedrock_id(self) -> i32 {
        match self {
            Self::NetherWastes => 8,
            Self::SoulSandValley => 178,
            Self::CrimsonForest => 179,
            Self::WarpedForest => 180,
            Self::BasaltDeltas => 181,
        }
    }
}

/// Clasifica un bioma del Nether de forma determinista por temperatura y humedad.
pub fn nether_biome_at(seed: i64, x: i32, z: i32) -> NetherBiome {
    let h_temp = ((seed as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ ((x >> 5) as i64 as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9)
        ^ ((z >> 5) as i64 as u64).wrapping_mul(0x94D0_49BB_1331_11EB))
        % 100;
    let h_hum = ((seed as u64 ^ 0x4e45_5448).wrapping_mul(0xD6E8_FEB8_6659_FD93)
        ^ ((x >> 5) as i64 as u64).wrapping_mul(0x94D0_49BB_1331_11EB)
        ^ ((z >> 5) as i64 as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9))
        % 100;
    match (h_temp, h_hum) {
        (0..=19, _) => NetherBiome::SoulSandValley,
        (20..=39, _) => NetherBiome::BasaltDeltas,
        (40..=64, 0..=49) => NetherBiome::CrimsonForest,
        (40..=64, _) => NetherBiome::WarpedForest,
        _ => NetherBiome::NetherWastes,
    }
}

#[derive(Debug, Clone)]
pub struct NetherGenerator {
    pub seed: i64,
    pub air_id: u32,
    pub bedrock_id: u32,
    pub netherrack_id: u32,
    pub lava_id: u32,
    pub quartz_ore_id: u32,
}

impl NetherGenerator {
    pub fn new(
        seed: i64,
        air_id: u32,
        bedrock_id: u32,
        netherrack_id: u32,
        lava_id: u32,
        quartz_ore_id: u32,
    ) -> Self {
        Self {
            seed,
            air_id,
            bedrock_id,
            netherrack_id,
            lava_id,
            quartz_ore_id,
        }
    }
}

impl WorldGenerator for NetherGenerator {
    fn base_block(&self, x: i32, y: i32, z: i32) -> u32 {
        if !(0..=127).contains(&y) {
            return self.air_id;
        }
        if y == 0 || y == 127 {
            return self.bedrock_id;
        }
        // Plataforma segura de llegada en (0, 64, 0)
        if (-3..=3).contains(&x) && (-3..=3).contains(&z) {
            if y == 63 {
                return self.netherrack_id;
            }
            if (64..=67).contains(&y) {
                return self.air_id;
            }
        }
        if y <= 31 {
            return self.lava_id;
        }
        if (32..=58).contains(&y) || (75..=118).contains(&y) {
            let h = ((self.seed as u64)
                ^ (x as i64 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
                ^ (y as i64 as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9)
                ^ (z as i64 as u64).wrapping_mul(0x94D0_49BB_1331_11EB))
                % 41;
            if self.quartz_ore_id != 0 && h == 0 {
                return self.quartz_ore_id;
            }
            return self.netherrack_id;
        }
        self.air_id
    }

    fn clone_box(&self) -> Box<dyn WorldGenerator> {
        Box::new(self.clone())
    }

    fn column_biome(&self, x: i32, z: i32) -> i32 {
        nether_biome_at(self.seed, x, z).bedrock_id()
    }
}

#[derive(Debug, Clone)]
pub struct TheEndGenerator {
    pub air_id: u32,
    pub end_stone_id: u32,
    pub obsidian_id: u32,
}

impl TheEndGenerator {
    pub fn new(air_id: u32, end_stone_id: u32, obsidian_id: u32) -> Self {
        Self {
            air_id,
            end_stone_id,
            obsidian_id,
        }
    }
}

impl WorldGenerator for TheEndGenerator {
    fn base_block(&self, x: i32, y: i32, z: i32) -> u32 {
        // Plataforma segura en (0, 64, 0)
        if (-3..=3).contains(&x) && (-3..=3).contains(&z) {
            if y == 63 {
                return self.obsidian_id;
            }
            if (64..=67).contains(&y) {
                return self.air_id;
            }
        }
        // Pilares de obsidian en círculo alrededor de (0, 0)
        let dist_sq = i64::from(x) * i64::from(x) + i64::from(z) * i64::from(z);
        if (144..=196).contains(&dist_sq)
            && (x.abs() == 12 || z.abs() == 12)
            && (64..=78).contains(&y)
        {
            return self.obsidian_id;
        }
        // Isla central de end_stone (radio = 24)
        if dist_sq <= 24 * 24 && (52..=63).contains(&y) {
            return self.end_stone_id;
        }
        // Islas exteriores del End más allá de 128 bloques del centro
        if dist_sq > 128 * 128 && (54..=63).contains(&y) {
            let rx = x.div_euclid(64);
            let rz = z.div_euclid(64);
            let h = ((rx as i64 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
                ^ (rz as i64 as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9))
                % 5;
            if h == 0 {
                let cx = rx * 64 + 32;
                let cz = rz * 64 + 32;
                let local_sq =
                    i64::from(x - cx) * i64::from(x - cx) + i64::from(z - cz) * i64::from(z - cz);
                if local_sq <= 14 * 14 {
                    return self.end_stone_id;
                }
            }
        }
        self.air_id
    }

    fn clone_box(&self) -> Box<dyn WorldGenerator> {
        Box::new(self.clone())
    }

    fn column_biome(&self, _x: i32, _z: i32) -> i32 {
        9
    }
}

/// Coordenadas superiores de los pilares de obsidiana del End donde aparecen los End Crystals.
pub fn end_pillar_crystal_positions() -> [(i32, i32, i32); 6] {
    [
        (12, 79, 0),
        (-12, 79, 0),
        (0, 79, 12),
        (0, 79, -12),
        (12, 79, 6),
        (-12, 79, -6),
    ]
}

/// Abre el portal de salida en la fuente central del End al derrotar al Ender Dragon.
pub fn open_end_exit_portal(store: &mut ChunkStore, place_egg: bool) {
    let bedrock_id = crate::redstone::block_state_hash_nbtx_props("minecraft:bedrock", &[]);
    let end_portal_id = crate::redstone::block_state_hash_nbtx_props("minecraft:end_portal", &[]);
    let egg_id = crate::redstone::block_state_hash_nbtx_props("minecraft:dragon_egg", &[]);
    for dx in -2..=2i32 {
        for dz in -2..=2i32 {
            let is_rim = dx.abs() == 2 || dz.abs() == 2;
            if is_rim {
                store.set_block(dx, 63, dz, bedrock_id);
            } else {
                store.set_block(dx, 63, dz, end_portal_id);
            }
        }
    }
    for py in 64..=67 {
        store.set_block(0, py, 0, bedrock_id);
    }
    if place_egg {
        store.set_block(0, 68, 0, egg_id);
    }
}

pub struct DimensionStore {
    pub overworld: ChunkStore,
    pub nether: ChunkStore,
    pub the_end: ChunkStore,
}

impl DimensionStore {
    pub fn new(overworld: ChunkStore, nether: ChunkStore, the_end: ChunkStore) -> Self {
        Self {
            overworld,
            nether,
            the_end,
        }
    }

    pub fn for_test(air_id: u32) -> Self {
        let ow = ChunkStore::new(
            air_id,
            Box::new(OverworldGenerator::new(12345, air_id, 7, 1, 2)),
        );
        let ne = ChunkStore::new(
            air_id,
            Box::new(NetherGenerator::new(12345, air_id, 7, 87, 11, 153)),
        );
        let ed = ChunkStore::new(air_id, Box::new(TheEndGenerator::new(air_id, 121, 49)));
        Self::new(ow, ne, ed)
    }

    pub fn get(&self, dim: DimensionId) -> &ChunkStore {
        match dim {
            DimensionId::Overworld => &self.overworld,
            DimensionId::Nether => &self.nether,
            DimensionId::TheEnd => &self.the_end,
        }
    }

    pub fn get_mut(&mut self, dim: DimensionId) -> &mut ChunkStore {
        match dim {
            DimensionId::Overworld => &mut self.overworld,
            DimensionId::Nether => &mut self.nether,
            DimensionId::TheEnd => &mut self.the_end,
        }
    }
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

/// Construye `ChangeDimensionPacket (0x3d)` en formato `V2225`.
pub fn build_v2225_change_dimension_bytes(
    dim: DimensionId,
    pos: (f32, f32, f32),
    respawn: bool,
) -> Bytes {
    let mut raw = Vec::with_capacity(24);
    encode_varuint32(0x3d, &mut raw); // Packet ID 61 (ChangeDimension)
    encode_varuint32(zigzag32(dim.as_i32()), &mut raw);
    raw.extend_from_slice(&pos.0.to_le_bytes());
    raw.extend_from_slice(&pos.1.to_le_bytes());
    raw.extend_from_slice(&pos.2.to_le_bytes());
    raw.push(if respawn { 1 } else { 0 });
    raw.push(0); // has_loading_screen_id = false
    Bytes::from(raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nether_and_end_generate_expected_terrain_and_safe_platforms() {
        let ds = DimensionStore::for_test(0);
        // Nether: bedrock en techo/suelo, lava en y=31, plataforma en (0, 64, 0)
        assert_eq!(ds.nether.get_block(10, 0, 10), 7);
        assert_eq!(ds.nether.get_block(10, 127, 10), 7);
        assert_eq!(ds.nether.get_block(10, 31, 10), 11);
        assert_eq!(ds.nether.get_block(0, 63, 0), 87);
        assert_eq!(ds.nether.get_block(0, 64, 0), 0);

        // The End: isla central de end_stone (radio 24) + plataforma segura en (0, 64, 0)
        assert_eq!(ds.the_end.get_block(0, 63, 0), 49);
        assert_eq!(ds.the_end.get_block(0, 64, 0), 0);
        assert_eq!(ds.the_end.get_block(15, 60, 0), 121);
        assert_eq!(ds.the_end.get_block(30, 60, 0), 0);

        let pkt = build_v2225_change_dimension_bytes(DimensionId::Nether, (0.5, 65.62, 0.5), false);
        assert_eq!(pkt[0], 0x3d);
        assert_eq!(pkt[1], 0x02); // zigzag32(1) = 2

        let mut nether_biomes = std::collections::HashSet::new();
        for x in (-256..=256).step_by(32) {
            for z in (-256..=256).step_by(32) {
                nether_biomes.insert(nether_biome_at(20260401, x, z));
            }
        }
        assert!(nether_biomes.len() >= 4, "biomas del Nether insuficientes");

        // Islas exteriores del End más allá de 128 bloques
        let mut outer_end_stone = false;
        for rx in 3..=12 {
            let cx = rx * 64 + 32;
            if ds.the_end.get_block(cx, 60, 32) == 121 {
                outer_end_stone = true;
                break;
            }
        }
        assert!(outer_end_stone, "deben existir islas exteriores en The End");
    }
}
