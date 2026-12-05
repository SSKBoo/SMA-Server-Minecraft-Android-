use std::collections::HashMap;

/// Generador de terreno base para consultas deterministas en `ChunkStore`.
pub trait WorldGenerator: Send + Sync {
    /// Devuelve el `block_runtime_id` base en `(x, y, z)` cuando no existe override.
    fn base_block(&self, x: i32, y: i32, z: i32) -> u32;
}

/// Generador plano de spawn compatible con `build_spawn_chunk_payload_nbtx`:
/// piedra en `y = -64..=62`, superficie (`dirt`) en `y = 63` y aire fuera de ese rango.
#[derive(Debug, Clone, Copy)]
pub struct FlatSpawnGenerator {
    pub air_id: u32,
    pub stone_id: u32,
    pub surface_id: u32,
}

impl FlatSpawnGenerator {
    pub const MIN_Y: i32 = -64;
    pub const SURFACE_Y: i32 = 63;

    pub fn new(air_id: u32, stone_id: u32, surface_id: u32) -> Self {
        Self {
            air_id,
            stone_id,
            surface_id,
        }
    }
}

impl WorldGenerator for FlatSpawnGenerator {
    fn base_block(&self, _x: i32, y: i32, _z: i32) -> u32 {
        if !(Self::MIN_Y..=Self::SURFACE_Y).contains(&y) {
            self.air_id
        } else if y == Self::SURFACE_Y {
            self.surface_id
        } else {
            self.stone_id
        }
    }
}

/// Generador Overworld determinista por semilla (terreno ondulado, bedrock en `-64`, 13 biomas multi-ruido, cuevas 3D, árboles y vetas de minerales).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Biome {
    Plains,
    Forest,
    BirchForest,
    DarkForest,
    Taiga,
    SnowyPlains,
    Desert,
    Savanna,
    Jungle,
    Swamp,
    Badlands,
    Mountains,
    Ocean,
}

pub struct OverworldGenerator {
    pub seed: i64,
    pub air_id: u32,
    pub bedrock_id: u32,
    pub stone_id: u32,
    pub surface_id: u32,
    pub oak_log_id: u32,
    pub oak_leaves_id: u32,
    pub coal_ore_id: u32,
    pub iron_ore_id: u32,
    pub redstone_ore_id: u32,
    pub sand_id: u32,
    pub sandstone_id: u32,
    pub water_id: u32,
}

impl OverworldGenerator {
    pub fn new(seed: i64, air_id: u32, bedrock_id: u32, stone_id: u32, surface_id: u32) -> Self {
        Self {
            seed,
            air_id,
            bedrock_id,
            stone_id,
            surface_id,
            oak_log_id: 0,
            oak_leaves_id: 0,
            coal_ore_id: 0,
            iron_ore_id: 0,
            redstone_ore_id: 0,
            sand_id: 0,
            sandstone_id: 0,
            water_id: 0,
        }
    }

    pub fn with_survival_blocks(
        mut self,
        oak_log_id: u32,
        oak_leaves_id: u32,
        coal_ore_id: u32,
        iron_ore_id: u32,
        redstone_ore_id: u32,
    ) -> Self {
        self.oak_log_id = oak_log_id;
        self.oak_leaves_id = oak_leaves_id;
        self.coal_ore_id = coal_ore_id;
        self.iron_ore_id = iron_ore_id;
        self.redstone_ore_id = redstone_ore_id;
        self
    }

    pub fn with_biome_blocks(mut self, sand_id: u32, sandstone_id: u32, water_id: u32) -> Self {
        self.sand_id = sand_id;
        self.sandstone_id = sandstone_id;
        self.water_id = water_id;
        self
    }

    fn hash_2d_u64(seed: i64, x: i32, z: i32) -> u64 {
        let mut h = (seed as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ (x as i64 as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9)
            ^ (z as i64 as u64).wrapping_mul(0x94D0_49BB_1331_11EB);
        h ^= h >> 30;
        h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
        h ^= h >> 27;
        h
    }

    fn hash_3d_u64(seed: i64, x: i32, y: i32, z: i32) -> u64 {
        let mut h =
            Self::hash_2d_u64(seed, x, z) ^ (y as i64 as u64).wrapping_mul(0xD6E8_FEB8_6659_FD93);
        h ^= h >> 29;
        h = h.wrapping_mul(0x94D0_49BB_1331_11EB);
        h ^= h >> 31;
        h
    }

    fn hash_2d(seed: i64, x: i32, z: i32) -> f32 {
        let h = Self::hash_2d_u64(seed, x, z);
        ((h & 0xFFFF) as f32) / 65535.0
    }

    fn smooth_noise_scaled(seed: i64, x: i32, z: i32, scale: f32) -> f32 {
        let fx = (x as f32) / scale;
        let fz = (z as f32) / scale;
        let x0 = fx.floor() as i32;
        let z0 = fz.floor() as i32;
        let tx = fx - x0 as f32;
        let tz = fz - z0 as f32;
        let u = tx * tx * (3.0 - 2.0 * tx);
        let v = tz * tz * (3.0 - 2.0 * tz);

        let a = Self::hash_2d(seed, x0, z0);
        let b = Self::hash_2d(seed, x0 + 1, z0);
        let c = Self::hash_2d(seed, x0, z0 + 1);
        let d = Self::hash_2d(seed, x0 + 1, z0 + 1);
        let ab = a + u * (b - a);
        let cd = c + u * (d - c);
        ab + v * (cd - ab)
    }

    fn smooth_noise(&self, x: i32, z: i32) -> f32 {
        Self::smooth_noise_scaled(self.seed, x, z, 16.0)
    }

    /// Clasifica una columna por temperatura, humedad y continentalidad multi-ruido determinísticas,
    /// preservando `Plains` alrededor de spawn `(0, 0)`.
    pub fn biome_at_seed(seed: i64, x: i32, z: i32) -> Biome {
        if (-16..=16).contains(&x) && (-16..=16).contains(&z) {
            return Biome::Plains;
        }
        let cont = Self::smooth_noise_scaled(seed ^ 0x434f_4e54, x, z, 96.0);
        let temp = Self::smooth_noise_scaled(seed ^ 0x5445_4d50, x, z, 72.0);
        let hum = Self::smooth_noise_scaled(seed ^ 0x4855_4d49, x, z, 72.0);

        if cont < 0.24 {
            return Biome::Ocean;
        }
        if cont > 0.80 {
            return Biome::Mountains;
        }
        if temp < 0.25 {
            if hum < 0.45 {
                Biome::SnowyPlains
            } else {
                Biome::Taiga
            }
        } else if temp < 0.52 {
            if hum < 0.35 {
                Biome::Plains
            } else if hum < 0.60 {
                Biome::Forest
            } else if hum < 0.78 {
                Biome::BirchForest
            } else if hum < 0.90 {
                Biome::DarkForest
            } else {
                Biome::Swamp
            }
        } else if temp < 0.75 {
            if hum < 0.38 {
                Biome::Savanna
            } else if hum < 0.68 {
                Biome::Plains
            } else {
                Biome::Jungle
            }
        } else if hum < 0.48 {
            Biome::Desert
        } else {
            Biome::Badlands
        }
    }

    pub fn biome_at(&self, x: i32, z: i32) -> Biome {
        Self::biome_at_seed(self.seed, x, z)
    }

    /// Ruido 3D determinista para tallar cuevas subterráneas en `y = 10..=52` sin tocar el spawn.
    pub fn is_cave(&self, x: i32, y: i32, z: i32) -> bool {
        if !(10..=52).contains(&y) {
            return false;
        }
        if (-4..=4).contains(&x) && (-4..=4).contains(&z) {
            return false;
        }
        let fx = (x as f32) / 6.0;
        let fy = (y as f32) / 4.0;
        let fz = (z as f32) / 6.0;
        let x0 = fx.floor() as i32;
        let y0 = fy.floor() as i32;
        let z0 = fz.floor() as i32;
        let tx = fx - x0 as f32;
        let ty = fy - y0 as f32;
        let tz = fz - z0 as f32;
        let u = tx * tx * (3.0 - 2.0 * tx);
        let v = ty * ty * (3.0 - 2.0 * ty);
        let w = tz * tz * (3.0 - 2.0 * tz);

        let val = |ix: i32, iy: i32, iz: i32| -> f32 {
            ((Self::hash_3d_u64(self.seed ^ 0x4341_5645, ix, iy, iz) & 0xFFFF) as f32) / 65535.0
        };
        let c000 = val(x0, y0, z0);
        let c100 = val(x0 + 1, y0, z0);
        let c010 = val(x0, y0 + 1, z0);
        let c110 = val(x0 + 1, y0 + 1, z0);
        let c001 = val(x0, y0, z0 + 1);
        let c101 = val(x0 + 1, y0, z0 + 1);
        let c011 = val(x0, y0 + 1, z0 + 1);
        let c111 = val(x0 + 1, y0 + 1, z0 + 1);

        let x00 = c000 + u * (c100 - c000);
        let x10 = c010 + u * (c110 - c010);
        let x01 = c001 + u * (c101 - c001);
        let x11 = c011 + u * (c111 - c011);
        let y0v = x00 + v * (x10 - x00);
        let y1v = x01 + v * (x11 - x01);
        let noise = y0v + w * (y1v - y0v);
        noise > 0.72
    }

    pub fn surface_y(&self, x: i32, z: i32) -> i32 {
        // Mantener (0, 0) en y=63 para que el spawn inicial coincida con SPAWN_EYE_Y.
        if (-4..=4).contains(&x) && (-4..=4).contains(&z) {
            return 63;
        }
        let n = self.smooth_noise(x, z);
        match self.biome_at(x, z) {
            Biome::Ocean => 54 + (n * 5.0).round() as i32,
            Biome::Swamp => 60 + (n * 3.0).round() as i32,
            Biome::Desert | Biome::Savanna => 62 + (n * 4.0).round() as i32,
            Biome::Taiga | Biome::Jungle => 62 + (n * 6.0).round() as i32,
            Biome::Badlands => 63 + (n * 7.0).round() as i32,
            Biome::Mountains => 66 + (n * 16.0).round() as i32,
            Biome::Plains
            | Biome::Forest
            | Biome::BirchForest
            | Biome::DarkForest
            | Biome::SnowyPlains => 61 + (n * 5.0).round() as i32,
        }
    }

    fn tree_block_at(&self, x: i32, y: i32, z: i32) -> Option<u32> {
        if self.oak_log_id == 0 || self.oak_leaves_id == 0 {
            return None;
        }
        // Mantener el área inmediata del spawn libre de árboles.
        if (-8..=8).contains(&x) && (-8..=8).contains(&z) {
            return None;
        }
        let cx = x.div_euclid(16);
        let cz = z.div_euclid(16);
        if cx == 0 && cz == 0 {
            return None;
        }
        let h = Self::hash_2d_u64(self.seed ^ 0x5452_4545, cx, cz);
        if (h % 100) >= 45 {
            return None;
        }
        let tx = cx * 16 + 4 + ((h >> 8) % 8) as i32;
        let tz = cz * 16 + 4 + ((h >> 12) % 8) as i32;
        let dx = (x - tx).abs();
        let dz = (z - tz).abs();
        if dx > 2 || dz > 2 {
            return None;
        }
        let base_y = self.surface_y(tx, tz);
        let trunk_h = 4 + ((h >> 16) % 3) as i32;
        if dx == 0 && dz == 0 && y > base_y && y <= base_y + trunk_h {
            return Some(self.oak_log_id);
        }
        let top_y = base_y + trunk_h;
        if y == top_y - 2 || y == top_y - 1 {
            if !(dx == 2 && dz == 2) {
                return Some(self.oak_leaves_id);
            }
        } else if y == top_y {
            if dx <= 1 && dz <= 1 {
                return Some(self.oak_leaves_id);
            }
        } else if y == top_y + 1 && dx + dz <= 1 {
            return Some(self.oak_leaves_id);
        }
        None
    }

    fn ore_block_at(&self, x: i32, y: i32, z: i32) -> u32 {
        let px = x >> 1;
        let py = y >> 1;
        let pz = z >> 1;
        if self.redstone_ore_id != 0
            && (1..=16).contains(&y)
            && Self::hash_3d_u64(self.seed ^ 0x5245_4453, px, py, pz).is_multiple_of(56)
        {
            return self.redstone_ore_id;
        }
        if self.iron_ore_id != 0
            && (5..=54).contains(&y)
            && Self::hash_3d_u64(self.seed ^ 0x4952_4f4e, px, py, pz).is_multiple_of(40)
        {
            return self.iron_ore_id;
        }
        if self.coal_ore_id != 0
            && (5..=60).contains(&y)
            && Self::hash_3d_u64(self.seed ^ 0x434f_414c, px, py, pz).is_multiple_of(24)
        {
            return self.coal_ore_id;
        }
        self.stone_id
    }
}

impl WorldGenerator for OverworldGenerator {
    fn base_block(&self, x: i32, y: i32, z: i32) -> u32 {
        if y < -64 {
            return self.air_id;
        }
        if y == -64 {
            return self.bedrock_id;
        }
        let top = self.surface_y(x, z);
        let biome = self.biome_at(x, z);
        if y > top {
            if biome == Biome::Ocean && y <= 62 && self.water_id != 0 {
                return self.water_id;
            }
            if matches!(biome, Biome::Desert | Biome::Ocean) {
                return self.air_id;
            }
            self.tree_block_at(x, y, z).unwrap_or(self.air_id)
        } else if y == top {
            match biome {
                Biome::Desert | Biome::Ocean if self.sand_id != 0 => self.sand_id,
                _ => self.surface_id,
            }
        } else {
            if y < top - 3 && self.is_cave(x, y, z) {
                return self.air_id;
            }
            if biome == Biome::Desert && y >= top - 3 && self.sandstone_id != 0 {
                return self.sandstone_id;
            }
            self.ore_block_at(x, y, z)
        }
    }
}

/// Fuente única de verdad para el estado de bloques del mundo (generador base + overrides).
pub struct ChunkStore {
    air_id: u32,
    generator: Box<dyn WorldGenerator>,
    overrides: HashMap<(i32, i32, i32), u32>,
}

impl ChunkStore {
    pub fn new(air_id: u32, generator: Box<dyn WorldGenerator>) -> Self {
        Self {
            air_id,
            generator,
            overrides: HashMap::new(),
        }
    }

    /// Crea un `ChunkStore` plano con ids simbólicos para tests sin depender del hash NBTX.
    pub fn flat_for_test(air_id: u32, stone_id: u32, surface_id: u32) -> Self {
        Self::new(
            air_id,
            Box::new(FlatSpawnGenerator::new(air_id, stone_id, surface_id)),
        )
    }

    pub fn air_id(&self) -> u32 {
        self.air_id
    }

    /// Devuelve el `block_runtime_id` efectivo en `(x, y, z)`.
    /// La convención histórica `0` en overrides se normaliza a `air_id`.
    pub fn get_block(&self, x: i32, y: i32, z: i32) -> u32 {
        match self.overrides.get(&(x, y, z)) {
            Some(&0) => self.air_id,
            Some(&id) => id,
            None => self.generator.base_block(x, y, z),
        }
    }

    /// Mutación única de bloque en `(x, y, z)` dentro de los límites Overworld `(-64..=319)`.
    /// Si el bloque coincide con el bloque base del generador, elimina el override redundante.
    pub fn set_block(&mut self, x: i32, y: i32, z: i32, runtime_id: u32) {
        if !(-64..=319).contains(&y) {
            return;
        }
        let effective = if runtime_id == 0 {
            self.air_id
        } else {
            runtime_id
        };
        if effective == self.generator.base_block(x, y, z) {
            self.overrides.remove(&(x, y, z));
        } else {
            self.overrides.insert((x, y, z), effective);
        }
    }

    /// Indica si el bloque en `(x, y, z)` es sólido para colisiones AABB.
    pub fn is_solid(&self, x: i32, y: i32, z: i32) -> bool {
        let id = self.get_block(x, y, z);
        id != 0 && id != self.air_id
    }

    pub fn overrides_map(&self) -> &HashMap<(i32, i32, i32), u32> {
        &self.overrides
    }

    pub fn overrides_map_mut(&mut self) -> &mut HashMap<(i32, i32, i32), u32> {
        &mut self.overrides
    }

    /// Serializa un chunk `(cx, cz)` completo (9 subchunks `-4..=4` + biomas + border_blocks=0)
    /// directamente desde `ChunkStore` (generador + overrides).
    pub fn build_chunk_payload(&self, cx: i32, cz: i32, biome_id: i32) -> Vec<u8> {
        self.build_chunk_payload_for_dim(cx, cz, biome_id, 0)
    }

    pub fn build_chunk_payload_for_dim(
        &self,
        cx: i32,
        cz: i32,
        biome_id: i32,
        dim_id: i32,
    ) -> Vec<u8> {
        let (sub_start, sub_end, biome_sections) = match dim_id {
            1 => (0i8, 7i8, 8usize),
            2 => (0i8, 15i8, 16usize),
            _ => (-4i8, 19i8, 24usize),
        };
        let mut out = Vec::with_capacity(19200);
        let base_x = cx * 16;
        let base_z = cz * 16;

        for sub_y in sub_start..=sub_end {
            let base_y = (sub_y as i32) * 16;
            let mut palette: Vec<u32> = Vec::with_capacity(8);
            let mut palette_map: HashMap<u32, u16> = HashMap::with_capacity(8);
            let mut indices = [0u16; 4096];

            for lx in 0..16i32 {
                for lz in 0..16i32 {
                    for ly in 0..16i32 {
                        let id = self.get_block(base_x + lx, base_y + ly, base_z + lz);
                        let p_idx = if let Some(&idx) = palette_map.get(&id) {
                            idx
                        } else {
                            let idx = palette.len() as u16;
                            palette.push(id);
                            palette_map.insert(id, idx);
                            idx
                        };
                        let idx = ((lx as usize) << 8) | ((lz as usize) << 4) | (ly as usize);
                        indices[idx] = p_idx;
                    }
                }
            }

            // Elegimos bits/bloque dinámicamente (1/2/3/4/5/6/8/16) según tamaño de paleta.
            let bits_per_block: u8 = match palette.len() {
                0..=2 => 1,
                3..=4 => 2,
                5..=8 => 3,
                9..=16 => 4,
                17..=32 => 5,
                33..=64 => 6,
                65..=256 => 8,
                _ => 16,
            };
            let blocks_per_word = 32usize / (bits_per_block as usize);
            let words_count = 4096usize.div_ceil(blocks_per_word);

            out.push(0x09); // SubChunk v9
            out.push(0x01); // 1 capa
            out.push(sub_y as u8);
            out.push((bits_per_block << 1) | 1); // network Little-Endian

            let mask = if bits_per_block >= 32 {
                u32::MAX
            } else {
                (1u32 << bits_per_block) - 1
            };
            for w in 0..words_count {
                let mut word = 0u32;
                let base_i = w * blocks_per_word;
                for slot in 0..blocks_per_word {
                    if let Some(&p_idx) = indices.get(base_i + slot) {
                        word |= (u32::from(p_idx) & mask) << (slot * (bits_per_block as usize));
                    }
                }
                out.extend_from_slice(&word.to_le_bytes());
            }

            encode_varuint32(zigzag32(palette.len() as i32), &mut out);
            for &pid in &palette {
                encode_varuint32(zigzag32(pid as i32), &mut out);
            }
        }

        // Secciones de bioma por dimensión + border_blocks = 0.
        for _ in 0..biome_sections {
            out.push(0x01);
            encode_varuint32(zigzag32(biome_id), &mut out);
        }
        out.push(0x00);
        out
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overworld_generator_keeps_spawn_flat_and_varies_elsewhere() {
        let gen = OverworldGenerator::new(12345, 0, 7, 1, 2);
        assert_eq!(gen.base_block(0, 63, 0), 2);
        assert_eq!(gen.base_block(0, 64, 0), 0);
        assert_eq!(gen.base_block(0, -64, 0), 7);
        let y_far = gen.surface_y(64, 64);
        assert!((61..=66).contains(&y_far));
    }

    #[test]
    fn overworld_generator_places_trees_and_ore_veins_deterministically() {
        let gen =
            OverworldGenerator::new(12345, 0, 7, 1, 2).with_survival_blocks(17, 18, 16, 15, 73);
        // Spawn inmediato sigue libre de árboles.
        for x in -2..=2 {
            for z in -2..=2 {
                assert_eq!(gen.base_block(x, 63, z), 2);
                assert_eq!(gen.base_block(x, 64, z), 0);
            }
        }
        // En varios chunks alrededor debe haber árboles (tronco y hojas).
        let mut saw_log = false;
        let mut saw_leaves = false;
        for cx in 1..=8 {
            for cz in 1..=8 {
                for lx in 0..16 {
                    for lz in 0..16 {
                        let wx = cx * 16 + lx;
                        let wz = cz * 16 + lz;
                        for y in 62..=74 {
                            let b = gen.base_block(wx, y, wz);
                            if b == 17 {
                                saw_log = true;
                            } else if b == 18 {
                                saw_leaves = true;
                            }
                        }
                    }
                }
            }
        }
        assert!(saw_log, "se esperaba al menos un tronco oak_log");
        assert!(saw_leaves, "se esperaban hojas oak_leaves");

        // Debajo de la superficie deben existir vetas de coal, iron y redstone.
        let mut saw_coal = false;
        let mut saw_iron = false;
        let mut saw_redstone = false;
        for x in -32..=32 {
            for z in -32..=32 {
                for y in 1..=60 {
                    let b = gen.base_block(x, y, z);
                    if b == 16 {
                        saw_coal = true;
                    } else if b == 15 {
                        saw_iron = true;
                    } else if b == 73 {
                        saw_redstone = true;
                    }
                }
            }
        }
        assert!(saw_coal, "se esperaba coal_ore en y=5..60");
        assert!(saw_iron, "se esperaba iron_ore en y=5..54");
        assert!(saw_redstone, "se esperaba redstone_ore en y=1..16");
    }

    #[test]
    fn chunk_store_serializes_real_chunk_with_overrides() {
        let mut store = ChunkStore::flat_for_test(0, 1, 2);
        store.set_block(1, 64, 1, 5);
        assert_eq!(store.get_block(1, 64, 1), 5);
        // Restaurar al bloque base (aire=0) limpia el override redundante.
        store.set_block(1, 64, 1, 0);
        assert!(store.overrides_map().is_empty());
        // Fuera de rango (-64..=319) no muta overrides.
        store.set_block(1, -65, 1, 5);
        store.set_block(1, 320, 1, 5);
        assert!(store.overrides_map().is_empty());

        store.set_block(1, 64, 1, 5);
        let payload = store.build_chunk_payload(0, 0, 1);
        assert!(payload.len() > 4000);
    }

    #[test]
    fn biomes_and_3d_caves_preserve_spawn() {
        let gen = OverworldGenerator::new(20260401, 0, 7, 1, 2)
            .with_survival_blocks(17, 18, 16, 15, 73)
            .with_biome_blocks(12, 24, 9);

        // Spawn (0, 64, 0) intacto y plano en Plains
        assert_eq!(gen.biome_at(0, 0), Biome::Plains);
        assert_eq!(gen.surface_y(0, 0), 63);
        assert_eq!(gen.base_block(0, 63, 0), 2);
        assert_eq!(gen.base_block(0, 64, 0), 0);

        let mut seen = std::collections::HashSet::new();
        let mut saw_sand = false;
        let mut saw_sandstone = false;
        let mut saw_water = false;
        let mut saw_cave = false;

        for x in (-200..=200).step_by(8) {
            for z in (-200..=200).step_by(8) {
                let b = gen.biome_at(x, z);
                seen.insert(b);
                if b == Biome::Desert {
                    let top = gen.surface_y(x, z);
                    if gen.base_block(x, top, z) == 12 {
                        saw_sand = true;
                    }
                    if gen.base_block(x, top - 1, z) == 24 {
                        saw_sandstone = true;
                    }
                } else if b == Biome::Ocean && gen.base_block(x, 62, z) == 9 {
                    saw_water = true;
                }
            }
        }
        for x in -48..=48 {
            for z in -48..=48 {
                for y in 12..=48 {
                    if gen.is_cave(x, y, z) && gen.base_block(x, y, z) == 0 {
                        saw_cave = true;
                        break;
                    }
                }
                if saw_cave {
                    break;
                }
            }
        }

        assert!(
            seen.len() >= 5,
            "deben aparecer al menos 5 biomas multi-ruido (vistos={})",
            seen.len()
        );
        assert!(saw_sand, "el desierto debe generar sand");
        assert!(saw_sandstone, "el desierto debe generar sandstone");
        assert!(saw_water, "el océano debe generar agua hasta y=62");
        assert!(saw_cave, "deben existir cuevas 3D en y=10..52");
    }
}
