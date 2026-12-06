use crate::dimensions::{DimensionId, DimensionStore};
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use flate2::Compression;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

pub const MAX_MCWORLD_BYTES: usize = 512 * 1024 * 1024;
pub const MAX_MCWORLD_ENTRIES: usize = 16_384;

pub const LEVELDB_TAG_VERSION: u8 = 0x2c;
pub const LEVELDB_TAG_SUBCHUNK: u8 = 0x2f;
pub const LEVELDB_TAG_LIQUID_LAYER1: u8 = 0x3f;
pub const BEDROCK_CHUNK_VERSION_BYTE: u8 = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LevelDbChunkKey {
    Version {
        cx: i32,
        cz: i32,
        dim: i32,
    },
    SubChunk {
        cx: i32,
        cz: i32,
        dim: i32,
        sub_y: i8,
    },
    LiquidLayer1 {
        cx: i32,
        cz: i32,
        dim: i32,
        sub_y: i8,
    },
}

/// Codifica la clave oficial de versión de chunk `[cx: i32 LE][cz: i32 LE][dim: i32 LE si != 0][0x2c]`.
pub fn encode_chunk_version_key(cx: i32, cz: i32, dim: i32) -> Vec<u8> {
    let mut k = Vec::with_capacity(13);
    k.extend_from_slice(&cx.to_le_bytes());
    k.extend_from_slice(&cz.to_le_bytes());
    if dim != 0 {
        k.extend_from_slice(&dim.to_le_bytes());
    }
    k.push(LEVELDB_TAG_VERSION);
    k
}

/// Codifica la clave oficial de subchunk `[cx: i32 LE][cz: i32 LE][dim: i32 LE si != 0][0x2f][subchunk_y: i8]`.
pub fn encode_subchunk_key(cx: i32, cz: i32, dim: i32, sub_y: i8) -> Vec<u8> {
    let mut k = Vec::with_capacity(14);
    k.extend_from_slice(&cx.to_le_bytes());
    k.extend_from_slice(&cz.to_le_bytes());
    if dim != 0 {
        k.extend_from_slice(&dim.to_le_bytes());
    }
    k.push(LEVELDB_TAG_SUBCHUNK);
    k.push(sub_y as u8);
    k
}

/// Codifica la clave de capa 1 de líquidos (waterlogging) `[cx: i32 LE][cz: i32 LE][dim: i32 LE si != 0][0x3f][subchunk_y: i8]`.
pub fn encode_liquid_layer1_key(cx: i32, cz: i32, dim: i32, sub_y: i8) -> Vec<u8> {
    let mut k = Vec::with_capacity(14);
    k.extend_from_slice(&cx.to_le_bytes());
    k.extend_from_slice(&cz.to_le_bytes());
    if dim != 0 {
        k.extend_from_slice(&dim.to_le_bytes());
    }
    k.push(LEVELDB_TAG_LIQUID_LAYER1);
    k.push(sub_y as u8);
    k
}

/// Decodifica una clave binaria de `worlds/<level-name>/db/` (`0x2c` versión, `0x2f` subchunk o `0x3f` capa 1 líquidos).
pub fn decode_chunk_key(key: &[u8]) -> Option<LevelDbChunkKey> {
    if key.len() < 9 {
        return None;
    }
    let cx = i32::from_le_bytes(key[0..4].try_into().ok()?);
    let cz = i32::from_le_bytes(key[4..8].try_into().ok()?);
    match key.len() {
        9 if key[8] == LEVELDB_TAG_VERSION => Some(LevelDbChunkKey::Version { cx, cz, dim: 0 }),
        10 if key[8] == LEVELDB_TAG_SUBCHUNK => Some(LevelDbChunkKey::SubChunk {
            cx,
            cz,
            dim: 0,
            sub_y: key[9] as i8,
        }),
        10 if key[8] == LEVELDB_TAG_LIQUID_LAYER1 => Some(LevelDbChunkKey::LiquidLayer1 {
            cx,
            cz,
            dim: 0,
            sub_y: key[9] as i8,
        }),
        13 if key[12] == LEVELDB_TAG_VERSION => {
            let dim = i32::from_le_bytes(key[8..12].try_into().ok()?);
            Some(LevelDbChunkKey::Version { cx, cz, dim })
        }
        14 if key[12] == LEVELDB_TAG_SUBCHUNK => {
            let dim = i32::from_le_bytes(key[8..12].try_into().ok()?);
            Some(LevelDbChunkKey::SubChunk {
                cx,
                cz,
                dim,
                sub_y: key[13] as i8,
            })
        }
        14 if key[12] == LEVELDB_TAG_LIQUID_LAYER1 => {
            let dim = i32::from_le_bytes(key[8..12].try_into().ok()?);
            Some(LevelDbChunkKey::LiquidLayer1 {
                cx,
                cz,
                dim,
                sub_y: key[13] as i8,
            })
        }
        _ => None,
    }
}

/// Store KV puro en Rust compatible con claves binarias LevelDB Bedrock en `db/`.
#[derive(Debug, Default)]
pub struct LevelDbStore {
    db_file: Option<PathBuf>,
    entries: BTreeMap<Vec<u8>, Vec<u8>>,
}

fn key_belongs_to_dim(key: &[u8], dim_i32: i32) -> bool {
    matches!(
        decode_chunk_key(key),
        Some(
            LevelDbChunkKey::Version { dim, .. }
                | LevelDbChunkKey::SubChunk { dim, .. }
                | LevelDbChunkKey::LiquidLayer1 { dim, .. }
        ) if dim == dim_i32
    )
}

impl LevelDbStore {
    pub fn open(db_dir: &Path) -> std::io::Result<Self> {
        std::fs::create_dir_all(db_dir)?;
        let db_file = db_dir.join("bedrockdroid_ldb.bin");
        let mut entries = BTreeMap::new();
        if let Ok(raw) = std::fs::read(&db_file) {
            let mut pos = 0usize;
            while pos + 8 <= raw.len() {
                let klen = u32::from_le_bytes([raw[pos], raw[pos + 1], raw[pos + 2], raw[pos + 3]])
                    as usize;
                pos += 4;
                let Some(after_k) = pos.checked_add(klen) else {
                    break;
                };
                if after_k.checked_add(4).is_none_or(|end| end > raw.len()) {
                    break;
                }
                let k = raw[pos..after_k].to_vec();
                pos = after_k;
                let vlen = u32::from_le_bytes([raw[pos], raw[pos + 1], raw[pos + 2], raw[pos + 3]])
                    as usize;
                pos += 4;
                let Some(after_v) = pos.checked_add(vlen) else {
                    break;
                };
                if after_v > raw.len() {
                    break;
                }
                let v = raw[pos..after_v].to_vec();
                pos = after_v;
                entries.insert(k, v);
            }
        }
        Ok(Self {
            db_file: Some(db_file),
            entries,
        })
    }

    pub fn in_memory() -> Self {
        Self::default()
    }

    pub fn put(&mut self, key: Vec<u8>, value: Vec<u8>) {
        self.entries.insert(key, value);
    }

    pub fn get(&self, key: &[u8]) -> Option<&[u8]> {
        self.entries.get(key).map(Vec::as_slice)
    }

    pub fn delete(&mut self, key: &[u8]) -> bool {
        self.entries.remove(key).is_some()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Persiste todas las entradas de forma atómica en `db/bedrockdroid_ldb.bin`.
    pub fn flush(&self) -> std::io::Result<()> {
        let Some(ref db_file) = self.db_file else {
            return Ok(());
        };
        if let Some(parent) = db_file.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let tmp = db_file.with_extension("bin.tmp");
        {
            let mut f = std::fs::File::create(&tmp)?;
            for (k, v) in &self.entries {
                f.write_all(&(k.len() as u32).to_le_bytes())?;
                f.write_all(k)?;
                f.write_all(&(v.len() as u32).to_le_bytes())?;
                f.write_all(v)?;
            }
            f.sync_all()?;
        }
        std::fs::rename(&tmp, db_file)
    }

    /// Serializa los overrides de un `ChunkStore` agrupados por subchunk (`0x2f` + versión `0x2c` = 40).
    pub fn save_dimension_overrides(&mut self, dim: DimensionId, store: &crate::world::ChunkStore) {
        let dim_i32 = dim.as_i32();
        self.entries.retain(|k, _| !key_belongs_to_dim(k, dim_i32));
        type SubChunkBlocks = Vec<(u8, u8, u8, u32)>;
        let mut by_sub: BTreeMap<(i32, i32, i8), SubChunkBlocks> = BTreeMap::new();
        for (&(wx, wy, wz), &bid) in store.overrides_map() {
            let cx = wx.div_euclid(16);
            let cz = wz.div_euclid(16);
            let sub_y = wy.div_euclid(16) as i8;
            let lx = wx.rem_euclid(16) as u8;
            let ly = wy.rem_euclid(16) as u8;
            let lz = wz.rem_euclid(16) as u8;
            by_sub
                .entry((cx, cz, sub_y))
                .or_default()
                .push((lx, ly, lz, bid));
        }
        for ((cx, cz, sub_y), blocks) in by_sub {
            self.put(
                encode_chunk_version_key(cx, cz, dim_i32),
                vec![BEDROCK_CHUNK_VERSION_BYTE],
            );
            let mut val = Vec::with_capacity(2 + blocks.len() * 7);
            val.extend_from_slice(&(blocks.len() as u16).to_le_bytes());
            for (lx, ly, lz, bid) in blocks {
                val.push(lx);
                val.push(ly);
                val.push(lz);
                val.extend_from_slice(&bid.to_le_bytes());
            }
            self.put(encode_subchunk_key(cx, cz, dim_i32, sub_y), val);
        }

        let mut liq_by_sub: BTreeMap<(i32, i32, i8), SubChunkBlocks> = BTreeMap::new();
        for (&(wx, wy, wz), &lid) in store.liquid_layer1_map() {
            let cx = wx.div_euclid(16);
            let cz = wz.div_euclid(16);
            let sub_y = wy.div_euclid(16) as i8;
            let lx = wx.rem_euclid(16) as u8;
            let ly = wy.rem_euclid(16) as u8;
            let lz = wz.rem_euclid(16) as u8;
            liq_by_sub
                .entry((cx, cz, sub_y))
                .or_default()
                .push((lx, ly, lz, lid));
        }
        for ((cx, cz, sub_y), blocks) in liq_by_sub {
            let mut val = Vec::with_capacity(2 + blocks.len() * 7);
            val.extend_from_slice(&(blocks.len() as u16).to_le_bytes());
            for (lx, ly, lz, lid) in blocks {
                val.push(lx);
                val.push(ly);
                val.push(lz);
                val.extend_from_slice(&lid.to_le_bytes());
            }
            self.put(encode_liquid_layer1_key(cx, cz, dim_i32, sub_y), val);
        }
    }

    /// Carga los overrides y capa 1 de líquidos guardados en `db/` hacia `DimensionStore`.
    pub fn load_into_dimensions(&self, dims: &mut DimensionStore) -> usize {
        let mut loaded = 0usize;
        for (k, v) in &self.entries {
            match decode_chunk_key(k) {
                Some(LevelDbChunkKey::SubChunk { cx, cz, dim, sub_y }) => {
                    let target_dim = match dim {
                        1 => DimensionId::Nether,
                        2 => DimensionId::TheEnd,
                        _ => DimensionId::Overworld,
                    };
                    if v.len() < 2 {
                        continue;
                    }
                    let count = u16::from_le_bytes([v[0], v[1]]) as usize;
                    let mut pos = 2usize;
                    let store = dims.get_mut(target_dim);
                    for _ in 0..count {
                        if pos + 7 > v.len() {
                            break;
                        }
                        let lx = i32::from(v[pos]);
                        let ly = i32::from(v[pos + 1]);
                        let lz = i32::from(v[pos + 2]);
                        let bid =
                            u32::from_le_bytes([v[pos + 3], v[pos + 4], v[pos + 5], v[pos + 6]]);
                        pos += 7;
                        let wx = cx * 16 + lx;
                        let wy = i32::from(sub_y) * 16 + ly;
                        let wz = cz * 16 + lz;
                        store.set_block(wx, wy, wz, bid);
                        loaded += 1;
                    }
                }
                Some(LevelDbChunkKey::LiquidLayer1 { cx, cz, dim, sub_y }) => {
                    let target_dim = match dim {
                        1 => DimensionId::Nether,
                        2 => DimensionId::TheEnd,
                        _ => DimensionId::Overworld,
                    };
                    if v.len() < 2 {
                        continue;
                    }
                    let count = u16::from_le_bytes([v[0], v[1]]) as usize;
                    let mut pos = 2usize;
                    let store = dims.get_mut(target_dim);
                    for _ in 0..count {
                        if pos + 7 > v.len() {
                            break;
                        }
                        let lx = i32::from(v[pos]);
                        let ly = i32::from(v[pos + 1]);
                        let lz = i32::from(v[pos + 2]);
                        let lid =
                            u32::from_le_bytes([v[pos + 3], v[pos + 4], v[pos + 5], v[pos + 6]]);
                        pos += 7;
                        let wx = cx * 16 + lx;
                        let wy = i32::from(sub_y) * 16 + ly;
                        let wz = cz * 16 + lz;
                        store.set_waterlogged(wx, wy, wz, lid);
                        loaded += 1;
                    }
                }
                _ => {}
            }
        }
        loaded
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BdsPaletteEntry {
    pub name: String,
    pub states: BTreeMap<String, i32>,
    pub version: i32,
}

impl BdsPaletteEntry {
    pub fn simple(name: &str) -> Self {
        Self {
            name: name.to_string(),
            states: BTreeMap::new(),
            version: 18_090_528,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BdsSubChunk {
    pub version: u8,
    pub sub_y: i8,
    pub blocks: Vec<u16>,
    pub palette: Vec<BdsPaletteEntry>,
}

/// Subchunk BDS con soporte dual-layer (capa 0 = bloque, capa 1 opcional = waterlogging).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BdsSubChunkLayers {
    pub layer0: BdsSubChunk,
    pub layer1: Option<(Vec<u16>, Vec<BdsPaletteEntry>)>,
}

fn encode_storage_layer(
    blocks: &[u16],
    palette: &[BdsPaletteEntry],
    out: &mut Vec<u8>,
) -> Result<(), String> {
    if blocks.len() != 4096 {
        return Err(format!(
            "Se esperan exactamente 4096 bloques, llegaron {}",
            blocks.len()
        ));
    }
    if palette.is_empty() {
        return Err("La paleta del subchunk no puede estar vacía".to_string());
    }
    let bits_per_block: u8 = [1, 2, 3, 4, 5, 6, 8, 16]
        .into_iter()
        .find(|&b| (1usize << b) >= palette.len())
        .ok_or_else(|| "Paleta excede 65536 entradas".to_string())?;
    let blocks_per_word = 32usize / usize::from(bits_per_block);
    let word_count = 4096usize.div_ceil(blocks_per_word);
    let mask = (1u32 << bits_per_block) - 1;
    out.push(bits_per_block << 1); // persistent (disk) storage header
    for w in 0..word_count {
        let mut word = 0u32;
        for slot in 0..blocks_per_word {
            let idx = w * blocks_per_word + slot;
            if idx >= 4096 {
                break;
            }
            let val = usize::from(blocks[idx]);
            if val >= palette.len() {
                return Err(format!("Índice de paleta {} fuera de rango", val));
            }
            word |= ((val as u32) & mask) << (slot * usize::from(bits_per_block));
        }
        out.extend_from_slice(&word.to_le_bytes());
    }
    let pal_len = i32::try_from(palette.len())
        .map_err(|_| "Longitud de paleta excede i32::MAX".to_string())?;
    out.extend_from_slice(&pal_len.to_le_bytes());
    for entry in palette {
        encode_palette_entry_nbt(entry, out)?;
    }
    Ok(())
}

fn decode_storage_layer(
    data: &[u8],
    pos: &mut usize,
) -> Result<(Vec<u16>, Vec<BdsPaletteEntry>), String> {
    let header = *data
        .get(*pos)
        .ok_or_else(|| "Subchunk sin storage header".to_string())?;
    *pos += 1;
    let bits_per_block = header >> 1;
    if !matches!(bits_per_block, 1 | 2 | 3 | 4 | 5 | 6 | 8 | 16) {
        return Err(format!("bits_per_block inválido: {}", bits_per_block));
    }
    let blocks_per_word = 32usize / usize::from(bits_per_block);
    let word_count = 4096usize.div_ceil(blocks_per_word);
    let words_bytes = word_count
        .checked_mul(4)
        .ok_or_else(|| "Overflow en word_count".to_string())?;
    let words_end = pos
        .checked_add(words_bytes)
        .filter(|&e| e <= data.len())
        .ok_or_else(|| "Subchunk truncado en palabras empaquetadas".to_string())?;
    let mask = (1u32 << bits_per_block) - 1;
    let mut blocks = Vec::with_capacity(4096);
    for w in 0..word_count {
        let off = *pos + w * 4;
        let word = u32::from_le_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]]);
        for slot in 0..blocks_per_word {
            if blocks.len() >= 4096 {
                break;
            }
            let val = ((word >> (slot * usize::from(bits_per_block))) & mask) as u16;
            blocks.push(val);
        }
    }
    *pos = words_end;
    let pal_len_i32 = read_nbt_le_i32(data, pos)?;
    if pal_len_i32 <= 0 || pal_len_i32 > 65_536 {
        return Err(format!("Longitud de paleta inválida: {}", pal_len_i32));
    }
    let pal_len = pal_len_i32 as usize;
    let mut palette = Vec::with_capacity(pal_len);
    for _ in 0..pal_len {
        palette.push(decode_palette_entry_nbt(data, pos)?);
    }
    for (idx, &pidx) in blocks.iter().enumerate() {
        if usize::from(pidx) >= palette.len() {
            return Err(format!(
                "Bloque {} referencia índice {} fuera de paleta ({})",
                idx,
                pidx,
                palette.len()
            ));
        }
    }
    Ok((blocks, palette))
}

/// Codifica un subchunk BDS con soporte de capa 1 (waterlogging).
pub fn encode_bds_subchunk_layers(sub: &BdsSubChunkLayers) -> Result<Vec<u8>, String> {
    if sub.layer0.version != 8 && sub.layer0.version != 9 {
        return Err(format!(
            "Versión de subchunk BDS no soportada: {}",
            sub.layer0.version
        ));
    }
    let num_storages = if sub.layer1.is_some() { 2u8 } else { 1u8 };
    let mut out = Vec::with_capacity(256);
    out.push(sub.layer0.version);
    out.push(num_storages);
    if sub.layer0.version == 9 {
        out.push(sub.layer0.sub_y as u8);
    }
    encode_storage_layer(&sub.layer0.blocks, &sub.layer0.palette, &mut out)?;
    if let Some((ref l1_blocks, ref l1_palette)) = sub.layer1 {
        encode_storage_layer(l1_blocks, l1_palette, &mut out)?;
    }
    Ok(out)
}

/// Decodifica un subchunk BDS preservando la capa 1 de waterlogging si `num_storages >= 2`.
pub fn decode_bds_subchunk_layers(data: &[u8]) -> Result<BdsSubChunkLayers, String> {
    let mut pos = 0usize;
    let version = *data.get(pos).ok_or_else(|| "Subchunk vacío".to_string())?;
    pos += 1;
    if version != 8 && version != 9 {
        return Err(format!("Versión de subchunk BDS inválida: {}", version));
    }
    let num_storages = *data
        .get(pos)
        .ok_or_else(|| "Subchunk sin num_storages".to_string())?;
    pos += 1;
    if num_storages == 0 {
        return Err("Subchunk con 0 storages".to_string());
    }
    let sub_y = if version == 9 {
        let y = *data
            .get(pos)
            .ok_or_else(|| "Subchunk v9 sin byte sub_y".to_string())?;
        pos += 1;
        y as i8
    } else {
        0
    };
    let (blocks, palette) = decode_storage_layer(data, &mut pos)?;
    let layer1 = if num_storages >= 2 {
        Some(decode_storage_layer(data, &mut pos)?)
    } else {
        None
    };
    Ok(BdsSubChunkLayers {
        layer0: BdsSubChunk {
            version,
            sub_y,
            blocks,
            palette,
        },
        layer1,
    })
}

fn write_nbt_le_str(s: &str, out: &mut Vec<u8>) -> Result<(), String> {
    let bytes = s.as_bytes();
    let len = u16::try_from(bytes.len()).map_err(|_| "NBT string > u16::MAX".to_string())?;
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(bytes);
    Ok(())
}

fn read_nbt_le_str(buf: &[u8], pos: &mut usize) -> Result<String, String> {
    let len_bytes = buf
        .get(*pos..*pos + 2)
        .ok_or_else(|| "EOF leyendo longitud string NBT".to_string())?;
    *pos += 2;
    let len = usize::from(u16::from_le_bytes([len_bytes[0], len_bytes[1]]));
    let end = pos
        .checked_add(len)
        .filter(|&e| e <= buf.len())
        .ok_or_else(|| "EOF leyendo string NBT".to_string())?;
    let s = std::str::from_utf8(&buf[*pos..end])
        .map_err(|e| format!("UTF-8 inválido en NBT: {}", e))?
        .to_string();
    *pos = end;
    Ok(s)
}

fn read_nbt_le_i32(buf: &[u8], pos: &mut usize) -> Result<i32, String> {
    let b = buf
        .get(*pos..*pos + 4)
        .ok_or_else(|| "EOF leyendo i32 NBT".to_string())?;
    *pos += 4;
    Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn encode_palette_entry_nbt(entry: &BdsPaletteEntry, out: &mut Vec<u8>) -> Result<(), String> {
    out.push(0x0a); // TAG_Compound root
    write_nbt_le_str("", out)?;

    out.push(0x08); // TAG_String "name"
    write_nbt_le_str("name", out)?;
    write_nbt_le_str(&entry.name, out)?;

    out.push(0x0a); // TAG_Compound "states"
    write_nbt_le_str("states", out)?;
    for (k, v) in &entry.states {
        out.push(0x03); // TAG_Int
        write_nbt_le_str(k, out)?;
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.push(0x00); // End "states"

    out.push(0x03); // TAG_Int "version"
    write_nbt_le_str("version", out)?;
    out.extend_from_slice(&entry.version.to_le_bytes());

    out.push(0x00); // End root
    Ok(())
}

fn decode_palette_entry_nbt(buf: &[u8], pos: &mut usize) -> Result<BdsPaletteEntry, String> {
    let root_tag = *buf
        .get(*pos)
        .ok_or_else(|| "EOF leyendo root NBT paleta".to_string())?;
    *pos += 1;
    if root_tag != 0x0a {
        return Err(format!(
            "Se esperaba TAG_Compound (0x0a), llegó {:#x}",
            root_tag
        ));
    }
    let _root_name = read_nbt_le_str(buf, pos)?;
    let mut name = String::new();
    let mut states = BTreeMap::new();
    let mut version = 0i32;

    loop {
        let tag = *buf
            .get(*pos)
            .ok_or_else(|| "EOF dentro de TAG_Compound paleta".to_string())?;
        *pos += 1;
        if tag == 0x00 {
            break;
        }
        let field = read_nbt_le_str(buf, pos)?;
        match (tag, field.as_str()) {
            (0x08, "name") => name = read_nbt_le_str(buf, pos)?,
            (0x03, "version") => version = read_nbt_le_i32(buf, pos)?,
            (0x0a, "states") => loop {
                let stag = *buf
                    .get(*pos)
                    .ok_or_else(|| "EOF dentro de states NBT".to_string())?;
                *pos += 1;
                if stag == 0x00 {
                    break;
                }
                let sname = read_nbt_le_str(buf, pos)?;
                if stag == 0x03 {
                    let sval = read_nbt_le_i32(buf, pos)?;
                    states.insert(sname, sval);
                } else {
                    return Err(format!("Tipo de estado NBT no soportado: {:#x}", stag));
                }
            },
            _ => return Err(format!("Campo NBT inesperado: tag={:#x} {}", tag, field)),
        }
    }
    if name.is_empty() {
        return Err("Entrada de paleta NBT sin 'name'".to_string());
    }
    Ok(BdsPaletteEntry {
        name,
        states,
        version,
    })
}

/// Codifica un subchunk Bedrock LevelDB v8 o v9 con paleta NBT.
pub fn encode_bds_subchunk(sub: &BdsSubChunk) -> Result<Vec<u8>, String> {
    if sub.version != 8 && sub.version != 9 {
        return Err(format!(
            "Versión de subchunk BDS no soportada: {}",
            sub.version
        ));
    }
    if sub.blocks.len() != 4096 {
        return Err(format!(
            "Se esperan exactamente 4096 bloques, llegaron {}",
            sub.blocks.len()
        ));
    }
    if sub.palette.is_empty() {
        return Err("La paleta del subchunk no puede estar vacía".to_string());
    }
    let bits_per_block: u8 = [1, 2, 3, 4, 5, 6, 8, 16]
        .into_iter()
        .find(|&b| (1usize << b) >= sub.palette.len())
        .ok_or_else(|| "Paleta excede 65536 entradas".to_string())?;
    let blocks_per_word = 32usize / usize::from(bits_per_block);
    let word_count = 4096usize.div_ceil(blocks_per_word);
    let mask = (1u32 << bits_per_block) - 1;

    let mut out = Vec::with_capacity(64 + word_count * 4 + sub.palette.len() * 32);
    out.push(sub.version);
    out.push(1); // num_storages
    if sub.version == 9 {
        out.push(sub.sub_y as u8);
    }
    out.push(bits_per_block << 1); // persistent (disk) storage header

    for w in 0..word_count {
        let mut word = 0u32;
        for slot in 0..blocks_per_word {
            let idx = w * blocks_per_word + slot;
            if idx >= 4096 {
                break;
            }
            let val = usize::from(sub.blocks[idx]);
            if val >= sub.palette.len() {
                return Err(format!("Índice de paleta {} fuera de rango", val));
            }
            word |= ((val as u32) & mask) << (slot * usize::from(bits_per_block));
        }
        out.extend_from_slice(&word.to_le_bytes());
    }

    let pal_len = i32::try_from(sub.palette.len())
        .map_err(|_| "Longitud de paleta excede i32::MAX".to_string())?;
    out.extend_from_slice(&pal_len.to_le_bytes());
    for entry in &sub.palette {
        encode_palette_entry_nbt(entry, &mut out)?;
    }
    Ok(out)
}

/// Decodifica un subchunk Bedrock LevelDB v8 o v9 con paleta NBT (sin `.unwrap()`).
pub fn decode_bds_subchunk(data: &[u8]) -> Result<BdsSubChunk, String> {
    let mut pos = 0usize;
    let version = *data.get(pos).ok_or_else(|| "Subchunk vacío".to_string())?;
    pos += 1;
    if version != 8 && version != 9 {
        return Err(format!("Versión de subchunk BDS inválida: {}", version));
    }
    let num_storages = *data
        .get(pos)
        .ok_or_else(|| "Subchunk sin num_storages".to_string())?;
    pos += 1;
    if num_storages == 0 {
        return Err("Subchunk con 0 storages".to_string());
    }
    let sub_y = if version == 9 {
        let y = *data
            .get(pos)
            .ok_or_else(|| "Subchunk v9 sin byte sub_y".to_string())?;
        pos += 1;
        y as i8
    } else {
        0
    };
    let header = *data
        .get(pos)
        .ok_or_else(|| "Subchunk sin storage header".to_string())?;
    pos += 1;
    let bits_per_block = header >> 1;
    if !matches!(bits_per_block, 1 | 2 | 3 | 4 | 5 | 6 | 8 | 16) {
        return Err(format!("bits_per_block inválido: {}", bits_per_block));
    }

    let blocks_per_word = 32usize / usize::from(bits_per_block);
    let word_count = 4096usize.div_ceil(blocks_per_word);
    let words_bytes = word_count
        .checked_mul(4)
        .ok_or_else(|| "Overflow en word_count".to_string())?;
    let words_end = pos
        .checked_add(words_bytes)
        .filter(|&e| e <= data.len())
        .ok_or_else(|| "Subchunk truncado en palabras empaquetadas".to_string())?;

    let mask = (1u32 << bits_per_block) - 1;
    let mut blocks = Vec::with_capacity(4096);
    for w in 0..word_count {
        let off = pos + w * 4;
        let word = u32::from_le_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]]);
        for slot in 0..blocks_per_word {
            if blocks.len() >= 4096 {
                break;
            }
            let val = ((word >> (slot * usize::from(bits_per_block))) & mask) as u16;
            blocks.push(val);
        }
    }
    pos = words_end;

    let pal_len_i32 = read_nbt_le_i32(data, &mut pos)?;
    if pal_len_i32 <= 0 || pal_len_i32 > 65_536 {
        return Err(format!("Longitud de paleta inválida: {}", pal_len_i32));
    }
    let pal_len = pal_len_i32 as usize;
    let mut palette = Vec::with_capacity(pal_len);
    for _ in 0..pal_len {
        palette.push(decode_palette_entry_nbt(data, &mut pos)?);
    }
    for (idx, &pidx) in blocks.iter().enumerate() {
        if usize::from(pidx) >= palette.len() {
            return Err(format!(
                "Bloque {} referencia índice {} fuera de paleta ({})",
                idx,
                pidx,
                palette.len()
            ));
        }
    }

    Ok(BdsSubChunk {
        version,
        sub_y,
        blocks,
        palette,
    })
}

fn sanitize_mcworld_entry_path(raw: &str) -> Result<PathBuf, String> {
    if raw.is_empty() || raw.contains('\0') || raw.contains('\\') || raw.starts_with('/') {
        return Err(format!("Ruta .mcworld inválida: {}", raw));
    }
    let rel = Path::new(raw);
    let mut clean = PathBuf::new();
    for comp in rel.components() {
        match comp {
            Component::Normal(p) => {
                let s = p.to_string_lossy();
                if s.contains(':') {
                    return Err(format!("Prefijo de unidad prohibido en .mcworld: {}", raw));
                }
                clean.push(p);
            }
            _ => return Err(format!("Path traversal prohibido en .mcworld: {}", raw)),
        }
    }
    if clean.as_os_str().is_empty() {
        return Err("Ruta .mcworld vacía".to_string());
    }
    Ok(clean)
}

fn collect_world_files(
    base: &Path,
    cur: &Path,
    out: &mut Vec<(String, PathBuf)>,
) -> Result<(), String> {
    let entries = std::fs::read_dir(cur).map_err(|e| format!("read_dir {:?}: {}", cur, e))?;
    for entry_res in entries {
        let entry = entry_res.map_err(|e| format!("read_dir entry: {}", e))?;
        let path = entry.path();
        let meta = std::fs::symlink_metadata(&path)
            .map_err(|e| format!("symlink_metadata {:?}: {}", path, e))?;
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            collect_world_files(base, &path, out)?;
        } else if meta.is_file() {
            let rel = path
                .strip_prefix(base)
                .map_err(|e| format!("strip_prefix {:?}: {}", path, e))?;
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            out.push((rel_str, path));
            if out.len() > MAX_MCWORLD_ENTRIES {
                return Err("El mundo excede MAX_MCWORLD_ENTRIES".to_string());
            }
        }
    }
    Ok(())
}

/// Exporta un directorio de mundo BDS (`level.dat`, `db/`, etc.) a un archivo `.mcworld` (ZIP).
pub fn export_mcworld_zip(world_dir: &Path, dest_mcworld: &Path) -> Result<usize, String> {
    let mut files = Vec::new();
    collect_world_files(world_dir, world_dir, &mut files)?;
    files.sort_by(|a, b| a.0.cmp(&b.0));

    let mut archive = Vec::new();
    let mut cd_entries: Vec<(Vec<u8>, u32, u32, u32, u32)> = Vec::new();
    let mut total_raw = 0usize;

    for (rel_name, path) in &files {
        let raw = std::fs::read(path).map_err(|e| format!("Leyendo {:?}: {}", path, e))?;
        total_raw = total_raw
            .checked_add(raw.len())
            .filter(|&n| n <= MAX_MCWORLD_BYTES)
            .ok_or_else(|| "Tamaño acumulado excede 512 MiB".to_string())?;

        let crc = crc32fast::hash(&raw);
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
        encoder
            .write_all(&raw)
            .map_err(|e| format!("Deflate {:?}: {}", path, e))?;
        let compressed = encoder
            .finish()
            .map_err(|e| format!("Finish deflate {:?}: {}", path, e))?;

        let local_offset = u32::try_from(archive.len())
            .map_err(|_| "Archivo .mcworld excede límite ZIP32".to_string())?;
        let comp_len = u32::try_from(compressed.len())
            .map_err(|_| "Entrada comprimida excede u32".to_string())?;
        let raw_len =
            u32::try_from(raw.len()).map_err(|_| "Entrada sin comprimir excede u32".to_string())?;
        let name_bytes = rel_name.as_bytes();
        let name_len =
            u16::try_from(name_bytes.len()).map_err(|_| "Nombre de entrada > u16".to_string())?;

        // Local File Header (0x04034b50)
        archive.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        archive.extend_from_slice(&20u16.to_le_bytes()); // version needed
        archive.extend_from_slice(&0u16.to_le_bytes()); // flags
        archive.extend_from_slice(&8u16.to_le_bytes()); // method: Deflate
        archive.extend_from_slice(&0u16.to_le_bytes()); // mod time
        archive.extend_from_slice(&0u16.to_le_bytes()); // mod date
        archive.extend_from_slice(&crc.to_le_bytes());
        archive.extend_from_slice(&comp_len.to_le_bytes());
        archive.extend_from_slice(&raw_len.to_le_bytes());
        archive.extend_from_slice(&name_len.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes()); // extra len
        archive.extend_from_slice(name_bytes);
        archive.extend_from_slice(&compressed);

        cd_entries.push((name_bytes.to_vec(), crc, comp_len, raw_len, local_offset));
    }

    let cd_offset = u32::try_from(archive.len())
        .map_err(|_| "Offset de Central Directory excede u32".to_string())?;
    for (name_bytes, crc, comp_len, raw_len, local_offset) in &cd_entries {
        let name_len = name_bytes.len() as u16;
        archive.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        archive.extend_from_slice(&0x031eu16.to_le_bytes()); // version made by (Unix)
        archive.extend_from_slice(&20u16.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes());
        archive.extend_from_slice(&8u16.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes());
        archive.extend_from_slice(&crc.to_le_bytes());
        archive.extend_from_slice(&comp_len.to_le_bytes());
        archive.extend_from_slice(&raw_len.to_le_bytes());
        archive.extend_from_slice(&name_len.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes()); // extra
        archive.extend_from_slice(&0u16.to_le_bytes()); // comment
        archive.extend_from_slice(&0u16.to_le_bytes()); // disk start
        archive.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        archive.extend_from_slice(&(0o100644u32 << 16).to_le_bytes()); // external attrs (regular file)
        archive.extend_from_slice(&local_offset.to_le_bytes());
        archive.extend_from_slice(name_bytes);
    }
    let cd_size = u32::try_from(archive.len() - cd_offset as usize)
        .map_err(|_| "Tamaño de Central Directory excede u32".to_string())?;
    let count_u16 = u16::try_from(cd_entries.len())
        .map_err(|_| "Cantidad de entradas excede u16".to_string())?;

    // End of Central Directory (0x06054b50)
    archive.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    archive.extend_from_slice(&0u16.to_le_bytes());
    archive.extend_from_slice(&0u16.to_le_bytes());
    archive.extend_from_slice(&count_u16.to_le_bytes());
    archive.extend_from_slice(&count_u16.to_le_bytes());
    archive.extend_from_slice(&cd_size.to_le_bytes());
    archive.extend_from_slice(&cd_offset.to_le_bytes());
    archive.extend_from_slice(&0u16.to_le_bytes());

    if archive.len() > MAX_MCWORLD_BYTES {
        return Err("Archivo .mcworld resultante excede 512 MiB".to_string());
    }
    if let Some(parent) = dest_mcworld.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("create_dir_all {:?}: {}", parent, e))?;
    }
    std::fs::write(dest_mcworld, &archive)
        .map_err(|e| format!("Escribiendo {:?}: {}", dest_mcworld, e))?;
    Ok(cd_entries.len())
}

/// Importa un archivo `.mcworld` (ZIP) validando anti-traversal, anti-symlink y tope de 512 MiB.
pub fn import_mcworld_zip(src_mcworld: &Path, dest_world_dir: &Path) -> Result<usize, String> {
    let meta = std::fs::symlink_metadata(src_mcworld)
        .map_err(|e| format!("Leyendo metadata {:?}: {}", src_mcworld, e))?;
    if meta.file_type().is_symlink() {
        return Err("El .mcworld origen no puede ser symlink".to_string());
    }
    if meta.len() > MAX_MCWORLD_BYTES as u64 {
        return Err("El .mcworld excede 512 MiB".to_string());
    }
    let data =
        std::fs::read(src_mcworld).map_err(|e| format!("Leyendo {:?}: {}", src_mcworld, e))?;
    if data.len() > MAX_MCWORLD_BYTES {
        return Err("El .mcworld excede 512 MiB".to_string());
    }

    // Buscar End of Central Directory (0x06054b50)
    let search_start = data.len().saturating_sub(65_557);
    let eocd_pos = (search_start..=data.len().saturating_sub(22))
        .rev()
        .find(|&i| data.get(i..i + 4) == Some(&0x0605_4b50u32.to_le_bytes()))
        .ok_or_else(|| "EOCD ZIP no encontrado en .mcworld".to_string())?;

    let entry_count = usize::from(u16::from_le_bytes([
        data[eocd_pos + 10],
        data[eocd_pos + 11],
    ]));
    if entry_count > MAX_MCWORLD_ENTRIES {
        return Err("El .mcworld excede MAX_MCWORLD_ENTRIES".to_string());
    }
    let cd_size = u32::from_le_bytes([
        data[eocd_pos + 12],
        data[eocd_pos + 13],
        data[eocd_pos + 14],
        data[eocd_pos + 15],
    ]) as usize;
    let cd_offset = u32::from_le_bytes([
        data[eocd_pos + 16],
        data[eocd_pos + 17],
        data[eocd_pos + 18],
        data[eocd_pos + 19],
    ]) as usize;
    let cd_end = cd_offset
        .checked_add(cd_size)
        .filter(|&e| e <= eocd_pos)
        .ok_or_else(|| "Central Directory fuera de límites".to_string())?;

    std::fs::create_dir_all(dest_world_dir)
        .map_err(|e| format!("create_dir_all {:?}: {}", dest_world_dir, e))?;

    let mut pos = cd_offset;
    let mut cumulative_out = 0usize;
    let mut extracted = 0usize;

    for _ in 0..entry_count {
        if pos + 46 > cd_end || data.get(pos..pos + 4) != Some(&0x0201_4b50u32.to_le_bytes()) {
            return Err("Entrada de Central Directory inválida".to_string());
        }
        let method = u16::from_le_bytes([data[pos + 10], data[pos + 11]]);
        let expected_crc = u32::from_le_bytes([
            data[pos + 16],
            data[pos + 17],
            data[pos + 18],
            data[pos + 19],
        ]);
        let comp_size = u32::from_le_bytes([
            data[pos + 20],
            data[pos + 21],
            data[pos + 22],
            data[pos + 23],
        ]) as usize;
        let uncomp_size = u32::from_le_bytes([
            data[pos + 24],
            data[pos + 25],
            data[pos + 26],
            data[pos + 27],
        ]) as usize;
        let name_len = usize::from(u16::from_le_bytes([data[pos + 28], data[pos + 29]]));
        let extra_len = usize::from(u16::from_le_bytes([data[pos + 30], data[pos + 31]]));
        let comment_len = usize::from(u16::from_le_bytes([data[pos + 32], data[pos + 33]]));
        let ext_attr = u32::from_le_bytes([
            data[pos + 38],
            data[pos + 39],
            data[pos + 40],
            data[pos + 41],
        ]);
        let local_offset = u32::from_le_bytes([
            data[pos + 42],
            data[pos + 43],
            data[pos + 44],
            data[pos + 45],
        ]) as usize;

        let name_start = pos + 46;
        let name_end = name_start
            .checked_add(name_len)
            .filter(|&e| e <= cd_end)
            .ok_or_else(|| "Nombre de entrada truncado en CD".to_string())?;
        let raw_name = std::str::from_utf8(&data[name_start..name_end])
            .map_err(|_| "Nombre de entrada no UTF-8".to_string())?;

        pos = name_end
            .checked_add(extra_len)
            .and_then(|v| v.checked_add(comment_len))
            .filter(|&e| e <= cd_end)
            .ok_or_else(|| "Metadata de entrada truncada en CD".to_string())?;

        // Anti-symlink (Unix mode S_IFLNK = 0o120000)
        if ((ext_attr >> 16) & 0o17_0000) == 0o12_0000 {
            return Err(format!("Symlink prohibido en .mcworld: {}", raw_name));
        }

        if raw_name.ends_with('/') {
            let trimmed = raw_name.trim_end_matches('/');
            if !trimmed.is_empty() {
                let clean = sanitize_mcworld_entry_path(trimmed)?;
                std::fs::create_dir_all(dest_world_dir.join(clean))
                    .map_err(|e| format!("create_dir_all dir: {}", e))?;
            }
            continue;
        }

        let clean_rel = sanitize_mcworld_entry_path(raw_name)?;
        cumulative_out = cumulative_out
            .checked_add(uncomp_size)
            .filter(|&n| n <= MAX_MCWORLD_BYTES)
            .ok_or_else(|| "Descompresión .mcworld excede 512 MiB".to_string())?;

        if local_offset + 30 > data.len()
            || data.get(local_offset..local_offset + 4) != Some(&0x0403_4b50u32.to_le_bytes())
        {
            return Err(format!("Local File Header inválido para {}", raw_name));
        }
        let l_name_len = usize::from(u16::from_le_bytes([
            data[local_offset + 26],
            data[local_offset + 27],
        ]));
        let l_extra_len = usize::from(u16::from_le_bytes([
            data[local_offset + 28],
            data[local_offset + 29],
        ]));
        let payload_start = local_offset + 30 + l_name_len + l_extra_len;
        let payload_end = payload_start
            .checked_add(comp_size)
            .filter(|&e| e <= data.len())
            .ok_or_else(|| format!("Payload truncado para {}", raw_name))?;
        let comp_slice = &data[payload_start..payload_end];

        let out_bytes = match method {
            0 => {
                if comp_slice.len() != uncomp_size {
                    return Err(format!(
                        "Tamaño Stored no coincide en {} ({} != {})",
                        raw_name,
                        comp_slice.len(),
                        uncomp_size
                    ));
                }
                comp_slice.to_vec()
            }
            8 => {
                let mut dec = DeflateDecoder::new(comp_slice).take((uncomp_size as u64) + 1);
                let mut buf = Vec::with_capacity(uncomp_size.min(1024 * 1024));
                dec.read_to_end(&mut buf)
                    .map_err(|e| format!("Deflate error en {}: {}", raw_name, e))?;
                if buf.len() != uncomp_size {
                    return Err(format!("Tamaño descomprimido no coincide en {}", raw_name));
                }
                buf
            }
            other => {
                return Err(format!(
                    "Método ZIP no soportado ({}) en {}",
                    other, raw_name
                ))
            }
        };

        if crc32fast::hash(&out_bytes) != expected_crc {
            return Err(format!("CRC32 inválido en {}", raw_name));
        }

        let target = dest_world_dir.join(clean_rel);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("create_dir_all parent: {}", e))?;
        }
        std::fs::write(&target, &out_bytes)
            .map_err(|e| format!("Escribiendo {:?}: {}", target, e))?;
        extracted += 1;
    }

    Ok(extracted)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct McworldImportPlan {
    pub valid: bool,
    pub world_name: String,
    pub target_world_id: String,
    pub chunks_detected: usize,
    pub size_bytes: u64,
    pub entry_count: usize,
    pub warnings: Vec<String>,
    pub backup_required: bool,
}

/// Patrón `Terr PlanGate` (Observer read-only): inspecciona un `.mcworld` sin modificar el mundo destino.
pub fn inspect_mcworld_plan(
    src_mcworld: &Path,
    target_worlds_root: &Path,
    override_world_name: Option<&str>,
) -> Result<McworldImportPlan, String> {
    let meta = std::fs::symlink_metadata(src_mcworld)
        .map_err(|e| format!("Leyendo metadata {:?}: {}", src_mcworld, e))?;
    if meta.file_type().is_symlink() {
        return Err("El .mcworld origen no puede ser symlink".to_string());
    }
    if meta.len() > MAX_MCWORLD_BYTES as u64 {
        return Err("El .mcworld excede 512 MiB".to_string());
    }
    let data =
        std::fs::read(src_mcworld).map_err(|e| format!("Leyendo {:?}: {}", src_mcworld, e))?;
    if data.len() > MAX_MCWORLD_BYTES {
        return Err("El .mcworld excede 512 MiB".to_string());
    }

    let search_start = data.len().saturating_sub(65_557);
    let eocd_pos = (search_start..=data.len().saturating_sub(22))
        .rev()
        .find(|&i| data.get(i..i + 4) == Some(&0x0605_4b50u32.to_le_bytes()))
        .ok_or_else(|| "EOCD ZIP no encontrado en .mcworld".to_string())?;

    let entry_count = usize::from(u16::from_le_bytes([
        data[eocd_pos + 10],
        data[eocd_pos + 11],
    ]));
    if entry_count > MAX_MCWORLD_ENTRIES {
        return Err("El .mcworld excede MAX_MCWORLD_ENTRIES".to_string());
    }
    let cd_size = u32::from_le_bytes([
        data[eocd_pos + 12],
        data[eocd_pos + 13],
        data[eocd_pos + 14],
        data[eocd_pos + 15],
    ]) as usize;
    let cd_offset = u32::from_le_bytes([
        data[eocd_pos + 16],
        data[eocd_pos + 17],
        data[eocd_pos + 18],
        data[eocd_pos + 19],
    ]) as usize;
    let cd_end = cd_offset
        .checked_add(cd_size)
        .filter(|&end| end <= eocd_pos)
        .ok_or_else(|| "Central Directory ZIP corrupto en .mcworld".to_string())?;

    let mut pos = cd_offset;
    let mut total_uncompressed: usize = 0;
    let mut chunks_detected: usize = 0;
    let mut has_level_dat = false;
    let mut detected_name: Option<String> = None;
    let mut warnings: Vec<String> = Vec::new();

    for _ in 0..entry_count {
        if pos + 46 > cd_end || data.get(pos..pos + 4) != Some(&0x0201_4b50u32.to_le_bytes()) {
            return Err("Entrada Central Directory inválida en .mcworld".to_string());
        }
        let method = u16::from_le_bytes([data[pos + 10], data[pos + 11]]);
        let comp_size = u32::from_le_bytes([
            data[pos + 20],
            data[pos + 21],
            data[pos + 22],
            data[pos + 23],
        ]) as usize;
        let uncomp_size = u32::from_le_bytes([
            data[pos + 24],
            data[pos + 25],
            data[pos + 26],
            data[pos + 27],
        ]) as usize;
        let name_len = u16::from_le_bytes([data[pos + 28], data[pos + 29]]) as usize;
        let extra_len = u16::from_le_bytes([data[pos + 30], data[pos + 31]]) as usize;
        let comment_len = u16::from_le_bytes([data[pos + 32], data[pos + 33]]) as usize;
        let ext_attrs = u32::from_le_bytes([
            data[pos + 38],
            data[pos + 39],
            data[pos + 40],
            data[pos + 41],
        ]);
        let local_offset = u32::from_le_bytes([
            data[pos + 42],
            data[pos + 43],
            data[pos + 44],
            data[pos + 45],
        ]) as usize;
        let name_start = pos + 46;
        let name_end = name_start
            .checked_add(name_len)
            .filter(|&e| e <= cd_end)
            .ok_or_else(|| "Nombre truncado en ZIP".to_string())?;
        let raw_name = std::str::from_utf8(&data[name_start..name_end])
            .map_err(|_| "Nombre UTF-8 inválido en .mcworld".to_string())?;
        pos = name_end + extra_len + comment_len;

        let mode = (ext_attrs >> 16) & 0o170000;
        if mode == 0o120000 {
            return Err(format!("Symlink prohibido en .mcworld: {}", raw_name));
        }
        if raw_name.ends_with('/') {
            let trimmed = raw_name.trim_end_matches('/');
            if !trimmed.is_empty() {
                let _ = sanitize_mcworld_entry_path(trimmed)?;
            }
            continue;
        }
        let clean_rel = sanitize_mcworld_entry_path(raw_name)?;
        total_uncompressed = total_uncompressed
            .checked_add(uncomp_size)
            .filter(|&n| n <= MAX_MCWORLD_BYTES)
            .ok_or_else(|| "Descompresión .mcworld excede 512 MiB".to_string())?;

        let rel_str = clean_rel.to_string_lossy();
        if rel_str == "level.dat" || rel_str.ends_with("/level.dat") {
            has_level_dat = true;
            if let Some(lh) = data.get(local_offset..local_offset + 30) {
                if lh.get(0..4) == Some(&0x0403_4b50u32.to_le_bytes()) {
                    let ln = u16::from_le_bytes([lh[26], lh[27]]) as usize;
                    let le = u16::from_le_bytes([lh[28], lh[29]]) as usize;
                    let dstart = local_offset + 30 + ln + le;
                    if let Some(comp) = data.get(dstart..dstart + comp_size) {
                        let raw_dat = match method {
                            0 => Some(comp.to_vec()),
                            8 => {
                                let mut dec = DeflateDecoder::new(comp)
                                    .take((uncomp_size as u64).saturating_add(1));
                                let mut buf = Vec::new();
                                dec.read_to_end(&mut buf).ok().map(|_| buf)
                            }
                            _ => None,
                        };
                        if let Some(bytes) = raw_dat {
                            if let Some(dat) = crate::storage::LevelDat::decode_bytes(&bytes) {
                                if !dat.level_name.trim().is_empty() {
                                    detected_name = Some(dat.level_name);
                                }
                            } else {
                                warnings.push(
                                    "level.dat presente pero con cabecera no estándar".to_string(),
                                );
                            }
                        }
                    }
                }
            }
        }
        if rel_str.ends_with(".ldb")
            || rel_str.contains("db/")
            || rel_str.contains("db\\")
            || rel_str.ends_with("bedrockdroid_ldb.bin")
        {
            chunks_detected += 1;
        }
    }

    if !has_level_dat {
        warnings
            .push("No se encontró level.dat; se generará uno por defecto al importar".to_string());
    }
    if chunks_detected == 0 {
        warnings
            .push("No se detectaron tablas LevelDB en db/; el mundo iniciará vacío".to_string());
    }

    let world_name = override_world_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .or(detected_name)
        .or_else(|| {
            src_mcworld
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
        })
        .unwrap_or_else(|| "ImportedWorld".to_string());
    let target_world_id = crate::storage::sanitize_key(&world_name);
    let target_dir = target_worlds_root.join(&target_world_id);
    let backup_required = target_dir.exists();
    if backup_required {
        warnings.push(format!(
            "El mundo '{}' ya existe; se creará backup previo automático",
            target_world_id
        ));
    }

    Ok(McworldImportPlan {
        valid: true,
        world_name,
        target_world_id,
        chunks_detected,
        size_bytes: total_uncompressed as u64,
        entry_count,
        warnings,
        backup_required,
    })
}

/// Patrón `Terr PlanGate` (Ejecución con confirmación explícita + backup previo + staging atómico).
pub fn apply_mcworld_import(
    src_mcworld: &Path,
    world_base: &str,
    override_world_name: Option<&str>,
    confirmed: bool,
) -> Result<McworldImportPlan, String> {
    if !confirmed {
        return Err(
            "Terr PlanGate: se requiere confirmación explícita del plan antes de importar"
                .to_string(),
        );
    }
    let worlds_root = PathBuf::from(world_base).join("worlds");
    let plan = inspect_mcworld_plan(src_mcworld, &worlds_root, override_world_name)?;
    let target_dir = worlds_root.join(&plan.target_world_id);

    if target_dir.exists() {
        let backups_dir = target_dir.join("backups");
        std::fs::create_dir_all(&backups_dir)
            .map_err(|e| format!("Creando directorio de backups: {}", e))?;
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let pre_backup = backups_dir.join(format!("pre_import_{}.mcworld", ts));
        let _ = export_mcworld_zip(&target_dir, &pre_backup)?;
    }

    let staging_dir = worlds_root.join(format!(".staging_{}", plan.target_world_id));
    if staging_dir.exists() {
        let _ = std::fs::remove_dir_all(&staging_dir);
    }
    if let Err(err) = import_mcworld_zip(src_mcworld, &staging_dir) {
        let _ = std::fs::remove_dir_all(&staging_dir);
        return Err(err);
    }

    std::fs::create_dir_all(&target_dir).map_err(|e| format!("Creando mundo destino: {}", e))?;
    // Mover archivos extraídos al Hermetic Bundle destino preservando backups/
    fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dst)?;
        for entry in std::fs::read_dir(src)? {
            let entry = entry?;
            let sp = entry.path();
            let dp = dst.join(entry.file_name());
            if sp.is_dir() {
                copy_dir_recursive(&sp, &dp)?;
            } else {
                std::fs::copy(&sp, &dp)?;
            }
        }
        Ok(())
    }
    let copy_res = copy_dir_recursive(&staging_dir, &target_dir);
    let _ = std::fs::remove_dir_all(&staging_dir);
    copy_res.map_err(|e| format!("Aplicando staging .mcworld: {}", e))?;

    let _ = crate::storage::ensure_hermetic_world_bundle(world_base, &plan.target_world_id)
        .map_err(|e| format!("Inicializando Hermetic Bundle: {}", e))?;
    let _ = crate::storage::set_active_world_id(world_base, &plan.target_world_id)
        .map_err(|e| format!("Activando mundo importado: {}", e))?;
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_and_decodes_overworld_and_nether_keys_and_roundtrips_db() {
        let ow_ver = encode_chunk_version_key(-2, 5, 0);
        assert_eq!(ow_ver.len(), 9);
        assert_eq!(
            decode_chunk_key(&ow_ver),
            Some(LevelDbChunkKey::Version {
                cx: -2,
                cz: 5,
                dim: 0
            })
        );

        let ne_sub = encode_subchunk_key(3, -4, 1, 4);
        assert_eq!(ne_sub.len(), 14);
        assert_eq!(
            decode_chunk_key(&ne_sub),
            Some(LevelDbChunkKey::SubChunk {
                cx: 3,
                cz: -4,
                dim: 1,
                sub_y: 4
            })
        );

        let tmp = std::env::temp_dir().join("bedrockdroid_test_ldb_ola14");
        let _ = std::fs::remove_dir_all(&tmp);
        {
            let mut db = LevelDbStore::open(&tmp).unwrap();
            let mut ds = DimensionStore::for_test(0);
            ds.overworld.set_block(1, 64, 2, 5);
            ds.nether.set_block(3, 65, 4, 87);
            db.save_dimension_overrides(DimensionId::Overworld, &ds.overworld);
            db.save_dimension_overrides(DimensionId::Nether, &ds.nether);
            db.flush().unwrap();
        }
        {
            let db = LevelDbStore::open(&tmp).unwrap();
            assert_eq!(
                db.get(&encode_chunk_version_key(0, 0, 0)),
                Some(&[BEDROCK_CHUNK_VERSION_BYTE][..])
            );
            let mut ds2 = DimensionStore::for_test(0);
            let count = db.load_into_dimensions(&mut ds2);
            assert_eq!(count, 2);
            assert_eq!(ds2.overworld.get_block(1, 64, 2), 5);
            assert_eq!(ds2.nether.get_block(3, 65, 4), 87);
        }
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn bds_v8_v9_subchunk_and_mcworld_zip_roundtrip_and_rejects_traversal() {
        let mut blocks = vec![0u16; 4096];
        blocks[0] = 1;
        blocks[4095] = 2;
        let mut stone_states = BTreeMap::new();
        stone_states.insert("stone_type".to_string(), 0);
        let palette = vec![
            BdsPaletteEntry::simple("minecraft:air"),
            BdsPaletteEntry {
                name: "minecraft:stone".to_string(),
                states: stone_states,
                version: 18_090_528,
            },
            BdsPaletteEntry::simple("minecraft:grass_block"),
        ];

        for ver in [8u8, 9u8] {
            let sub = BdsSubChunk {
                version: ver,
                sub_y: 4,
                blocks: blocks.clone(),
                palette: palette.clone(),
            };
            let encoded = encode_bds_subchunk(&sub).expect("encode subchunk");
            let decoded = decode_bds_subchunk(&encoded).expect("decode subchunk");
            assert_eq!(decoded.version, ver);
            if ver == 9 {
                assert_eq!(decoded.sub_y, 4);
            }
            assert_eq!(decoded.blocks, blocks);
            assert_eq!(decoded.palette, palette);
        }

        // Roundtrip .mcworld export/import
        let base = std::env::temp_dir().join("bedrockdroid_test_mcworld_ola23");
        let src_dir = base.join("src_world");
        let dst_dir = base.join("dst_world");
        let mcworld_path = base.join("test_world.mcworld");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(src_dir.join("db")).unwrap();
        std::fs::write(src_dir.join("levelname.txt"), b"BedrockDroid BDS").unwrap();
        std::fs::write(src_dir.join("db").join("bedrockdroid_ldb.bin"), b"LDB_DATA").unwrap();

        let exported = export_mcworld_zip(&src_dir, &mcworld_path).expect("export mcworld");
        assert_eq!(exported, 2);
        let imported = import_mcworld_zip(&mcworld_path, &dst_dir).expect("import mcworld");
        assert_eq!(imported, 2);
        assert_eq!(
            std::fs::read(dst_dir.join("levelname.txt")).unwrap(),
            b"BedrockDroid BDS"
        );
        assert_eq!(
            std::fs::read(dst_dir.join("db").join("bedrockdroid_ldb.bin")).unwrap(),
            b"LDB_DATA"
        );

        // Anti-traversal check
        assert!(sanitize_mcworld_entry_path("../evil.txt").is_err());
        assert!(sanitize_mcworld_entry_path("C:/evil.txt").is_err());
        assert!(sanitize_mcworld_entry_path("/abs/evil.txt").is_err());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn mcworld_stored_zip_size_mismatch_is_rejected() {
        let mut archive = Vec::new();
        let name = b"bad.txt";
        let payload = b"abc";
        archive.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        archive.extend_from_slice(&20u16.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes()); // method 0 (Stored)
        archive.extend_from_slice(&0u32.to_le_bytes());
        archive.extend_from_slice(&0u32.to_le_bytes());
        archive.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        archive.extend_from_slice(&999u32.to_le_bytes()); // mismatch uncomp_size
        archive.extend_from_slice(&(name.len() as u16).to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes());
        archive.extend_from_slice(name);
        archive.extend_from_slice(payload);

        let cd_off = archive.len() as u32;
        archive.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        archive.extend_from_slice(&0x031eu16.to_le_bytes());
        archive.extend_from_slice(&20u16.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes());
        archive.extend_from_slice(&0u32.to_le_bytes());
        archive.extend_from_slice(&crc32fast::hash(payload).to_le_bytes());
        archive.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        archive.extend_from_slice(&999u32.to_le_bytes()); // mismatch uncomp_size
        archive.extend_from_slice(&(name.len() as u16).to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes());
        archive.extend_from_slice(&(0o100644u32 << 16).to_le_bytes());
        archive.extend_from_slice(&0u32.to_le_bytes());
        archive.extend_from_slice(name);

        let cd_len = (archive.len() as u32) - cd_off;
        archive.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        archive.extend_from_slice(&0u32.to_le_bytes());
        archive.extend_from_slice(&1u16.to_le_bytes());
        archive.extend_from_slice(&1u16.to_le_bytes());
        archive.extend_from_slice(&cd_len.to_le_bytes());
        archive.extend_from_slice(&cd_off.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes());

        let base = std::env::temp_dir().join("bedrockdroid_test_stored_mismatch_ola30");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let bad_zip = base.join("bad.mcworld");
        std::fs::write(&bad_zip, &archive).unwrap();
        assert!(import_mcworld_zip(&bad_zip, &base.join("out")).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn bds_subchunk_dual_layer_waterlogging_roundtrip() {
        let mut blocks0 = vec![0u16; 4096];
        blocks0[10] = 1;
        let mut blocks1 = vec![0u16; 4096];
        blocks1[10] = 1;
        let layers = BdsSubChunkLayers {
            layer0: BdsSubChunk {
                version: 9,
                sub_y: 4,
                blocks: blocks0,
                palette: vec![
                    BdsPaletteEntry::simple("minecraft:air"),
                    BdsPaletteEntry::simple("minecraft:oak_slab"),
                ],
            },
            layer1: Some((
                blocks1,
                vec![
                    BdsPaletteEntry::simple("minecraft:air"),
                    BdsPaletteEntry::simple("minecraft:water"),
                ],
            )),
        };
        let encoded = encode_bds_subchunk_layers(&layers).unwrap();
        let decoded = decode_bds_subchunk_layers(&encoded).unwrap();
        assert_eq!(decoded, layers);
    }

    #[test]
    fn leveldb_liquid_layer1_and_terr_plangate_mcworld_work() {
        let base =
            std::env::temp_dir().join(format!("bedrockdroid_ola35_2_ldb_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let base_str = base.to_string_lossy().to_string();
        let src_dir = base.join("src_world");
        std::fs::create_dir_all(src_dir.join("db")).unwrap();
        crate::storage::save_level_dat(
            &src_dir,
            &crate::storage::LevelDat {
                level_name: "PlanGateWorld".to_string(),
                ..Default::default()
            },
        )
        .unwrap();

        let mut db = LevelDbStore::open(&src_dir.join("db")).unwrap();
        let mut ow = crate::world::ChunkStore::flat_for_test(0, 1, 2);
        ow.set_block(4, 64, 4, 55);
        ow.set_waterlogged(4, 64, 4, 86);
        db.save_dimension_overrides(DimensionId::Overworld, &ow);
        db.flush().unwrap();

        let db2 = LevelDbStore::open(&src_dir.join("db")).unwrap();
        let mut dims = DimensionStore::new(
            crate::world::ChunkStore::flat_for_test(0, 1, 2),
            crate::world::ChunkStore::flat_for_test(0, 1, 2),
            crate::world::ChunkStore::flat_for_test(0, 1, 2),
        );
        db2.load_into_dimensions(&mut dims);
        assert_eq!(dims.overworld.get_block(4, 64, 4), 55);
        assert_eq!(dims.overworld.get_liquid_layer1(4, 64, 4), Some(86));

        let mcworld_path = base.join("export.mcworld");
        export_mcworld_zip(&src_dir, &mcworld_path).unwrap();

        // Observer (read-only)
        let plan = inspect_mcworld_plan(&mcworld_path, &base.join("worlds"), None).unwrap();
        assert!(plan.valid);
        assert_eq!(plan.world_name, "PlanGateWorld");
        assert!(plan.chunks_detected >= 1);
        assert!(!plan.backup_required);

        // Unconfirmed must fail
        assert!(apply_mcworld_import(&mcworld_path, &base_str, None, false).is_err());

        // Confirmed import creates Hermetic Bundle
        let applied = apply_mcworld_import(&mcworld_path, &base_str, None, true).unwrap();
        assert_eq!(applied.target_world_id, "PlanGateWorld");
        assert!(base.join("worlds/PlanGateWorld/db").is_dir());

        // Second import detects existing world -> backup_required = true and creates backup
        let plan2 = inspect_mcworld_plan(&mcworld_path, &base.join("worlds"), None).unwrap();
        assert!(plan2.backup_required);
        let _ = apply_mcworld_import(&mcworld_path, &base_str, None, true).unwrap();
        assert!(
            std::fs::read_dir(base.join("worlds/PlanGateWorld/backups"))
                .unwrap()
                .count()
                >= 1
        );

        let _ = std::fs::remove_dir_all(&base);
    }
}
