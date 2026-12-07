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

pub const LEVELDB_TAG_DATA3D: u8 = 0x2b;
pub const LEVELDB_TAG_VERSION: u8 = 0x2c;
pub const LEVELDB_TAG_SUBCHUNK: u8 = 0x2f;
pub const LEVELDB_TAG_BLOCK_ENTITIES: u8 = 0x31;
pub const LEVELDB_TAG_PENDING_TICKS: u8 = 0x33;
pub const LEVELDB_TAG_LIQUID_LAYER1: u8 = 0x3f;
pub const LEVELDB_DIGP_PREFIX: &[u8] = b"digp";
pub const LEVELDB_ACTOR_PREFIX: &[u8] = b"actorprefix";
pub const BEDROCK_CHUNK_VERSION_BYTE: u8 = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LevelDbChunkKey {
    Data3D {
        cx: i32,
        cz: i32,
        dim: i32,
    },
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
    BlockEntities {
        cx: i32,
        cz: i32,
        dim: i32,
    },
    PendingTicks {
        cx: i32,
        cz: i32,
        dim: i32,
    },
    LiquidLayer1 {
        cx: i32,
        cz: i32,
        dim: i32,
        sub_y: i8,
    },
    Digp {
        cx: i32,
        cz: i32,
        dim: i32,
    },
}

fn encode_chunk_tag_key(cx: i32, cz: i32, dim: i32, tag: u8) -> Vec<u8> {
    let mut k = Vec::with_capacity(13);
    k.extend_from_slice(&cx.to_le_bytes());
    k.extend_from_slice(&cz.to_le_bytes());
    if dim != 0 {
        k.extend_from_slice(&dim.to_le_bytes());
    }
    k.push(tag);
    k
}

pub fn encode_data3d_key(cx: i32, cz: i32, dim: i32) -> Vec<u8> {
    encode_chunk_tag_key(cx, cz, dim, LEVELDB_TAG_DATA3D)
}

/// Codifica la clave oficial de versión de chunk `[cx: i32 LE][cz: i32 LE][dim: i32 LE si != 0][0x2c]`.
pub fn encode_chunk_version_key(cx: i32, cz: i32, dim: i32) -> Vec<u8> {
    encode_chunk_tag_key(cx, cz, dim, LEVELDB_TAG_VERSION)
}

pub fn encode_block_entities_key(cx: i32, cz: i32, dim: i32) -> Vec<u8> {
    encode_chunk_tag_key(cx, cz, dim, LEVELDB_TAG_BLOCK_ENTITIES)
}

pub fn encode_pending_ticks_key(cx: i32, cz: i32, dim: i32) -> Vec<u8> {
    encode_chunk_tag_key(cx, cz, dim, LEVELDB_TAG_PENDING_TICKS)
}

pub fn encode_digp_key(cx: i32, cz: i32, dim: i32) -> Vec<u8> {
    let mut k = Vec::with_capacity(16);
    k.extend_from_slice(LEVELDB_DIGP_PREFIX);
    k.extend_from_slice(&cx.to_le_bytes());
    k.extend_from_slice(&cz.to_le_bytes());
    if dim != 0 {
        k.extend_from_slice(&dim.to_le_bytes());
    }
    k
}

pub fn encode_actor_key(actor_id: i64) -> Vec<u8> {
    let mut k = Vec::with_capacity(LEVELDB_ACTOR_PREFIX.len() + 8);
    k.extend_from_slice(LEVELDB_ACTOR_PREFIX);
    k.extend_from_slice(&actor_id.to_be_bytes());
    k
}

pub fn decode_actor_key(key: &[u8]) -> Option<i64> {
    if key.len() == LEVELDB_ACTOR_PREFIX.len() + 8 && key.starts_with(LEVELDB_ACTOR_PREFIX) {
        let bytes: [u8; 8] = key[LEVELDB_ACTOR_PREFIX.len()..].try_into().ok()?;
        Some(i64::from_be_bytes(bytes))
    } else {
        None
    }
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

/// Decodifica una clave binaria de `worlds/<level-name>/db/` (`0x2b`, `0x2c`, `0x2f`, `0x31`, `0x33`, `0x3f`, `digp`).
pub fn decode_chunk_key(key: &[u8]) -> Option<LevelDbChunkKey> {
    if key.starts_with(LEVELDB_DIGP_PREFIX) {
        let rest = &key[LEVELDB_DIGP_PREFIX.len()..];
        if rest.len() == 8 {
            let cx = i32::from_le_bytes(rest[0..4].try_into().ok()?);
            let cz = i32::from_le_bytes(rest[4..8].try_into().ok()?);
            return Some(LevelDbChunkKey::Digp { cx, cz, dim: 0 });
        } else if rest.len() == 12 {
            let cx = i32::from_le_bytes(rest[0..4].try_into().ok()?);
            let cz = i32::from_le_bytes(rest[4..8].try_into().ok()?);
            let dim = i32::from_le_bytes(rest[8..12].try_into().ok()?);
            return Some(LevelDbChunkKey::Digp { cx, cz, dim });
        }
        return None;
    }
    if key.len() < 9 {
        return None;
    }
    let cx = i32::from_le_bytes(key[0..4].try_into().ok()?);
    let cz = i32::from_le_bytes(key[4..8].try_into().ok()?);
    match key.len() {
        9 if key[8] == LEVELDB_TAG_DATA3D => Some(LevelDbChunkKey::Data3D { cx, cz, dim: 0 }),
        9 if key[8] == LEVELDB_TAG_VERSION => Some(LevelDbChunkKey::Version { cx, cz, dim: 0 }),
        9 if key[8] == LEVELDB_TAG_BLOCK_ENTITIES => {
            Some(LevelDbChunkKey::BlockEntities { cx, cz, dim: 0 })
        }
        9 if key[8] == LEVELDB_TAG_PENDING_TICKS => {
            Some(LevelDbChunkKey::PendingTicks { cx, cz, dim: 0 })
        }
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
        13 if matches!(
            key[12],
            LEVELDB_TAG_DATA3D
                | LEVELDB_TAG_VERSION
                | LEVELDB_TAG_BLOCK_ENTITIES
                | LEVELDB_TAG_PENDING_TICKS
        ) =>
        {
            let dim = i32::from_le_bytes(key[8..12].try_into().ok()?);
            match key[12] {
                LEVELDB_TAG_DATA3D => Some(LevelDbChunkKey::Data3D { cx, cz, dim }),
                LEVELDB_TAG_VERSION => Some(LevelDbChunkKey::Version { cx, cz, dim }),
                LEVELDB_TAG_BLOCK_ENTITIES => Some(LevelDbChunkKey::BlockEntities { cx, cz, dim }),
                _ => Some(LevelDbChunkKey::PendingTicks { cx, cz, dim }),
            }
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
            LevelDbChunkKey::Data3D { dim, .. }
                | LevelDbChunkKey::Version { dim, .. }
                | LevelDbChunkKey::SubChunk { dim, .. }
                | LevelDbChunkKey::BlockEntities { dim, .. }
                | LevelDbChunkKey::PendingTicks { dim, .. }
                | LevelDbChunkKey::LiquidLayer1 { dim, .. }
                | LevelDbChunkKey::Digp { dim, .. }
        ) if dim == dim_i32
    )
}

pub const LEVELDB_TABLE_MAGIC: u64 = 0xdb47_7524_8b80_fb57;
pub const MAX_SNAPPY_UNCOMPRESSED_BYTES: usize = 16 * 1024 * 1024;

fn read_u64_varint(buf: &[u8], pos: &mut usize) -> Result<u64, String> {
    let mut val = 0u64;
    let mut shift = 0u32;
    while *pos < buf.len() && shift < 64 {
        let b = buf[*pos];
        *pos += 1;
        val |= u64::from(b & 0x7f) << shift;
        if (b & 0x80) == 0 {
            return Ok(val);
        }
        shift += 7;
    }
    Err("Varint64 truncado o excedido en LevelDB/Snappy".to_string())
}

/// Descompresor Snappy puro en Rust (fail-closed, anti-OOM / anti-zip-bomb).
pub fn snappy_decompress(input: &[u8], max_output: usize) -> Result<Vec<u8>, String> {
    let cap_limit = max_output.min(MAX_SNAPPY_UNCOMPRESSED_BYTES);
    let mut pos = 0usize;
    let expected_len_u64 = read_u64_varint(input, &mut pos)?;
    let expected_len = usize::try_from(expected_len_u64)
        .ok()
        .filter(|&n| n <= cap_limit)
        .ok_or_else(|| {
            format!(
                "Snappy longitud descomprimida ({}) excede límite ({})",
                expected_len_u64, cap_limit
            )
        })?;
    let mut out = Vec::with_capacity(expected_len.min(65536));

    while pos < input.len() {
        let tag = input[pos];
        pos += 1;
        match tag & 0x03 {
            0x00 => {
                // Literal
                let len_bits = usize::from(tag >> 2);
                let lit_len = if len_bits < 60 {
                    len_bits + 1
                } else {
                    let extra = len_bits - 59; // 1..=4
                    if pos + extra > input.len() {
                        return Err("Snappy literal length truncado".to_string());
                    }
                    let mut l = 0usize;
                    for i in 0..extra {
                        l |= usize::from(input[pos + i]) << (i * 8);
                    }
                    pos += extra;
                    l.saturating_add(1)
                };
                if pos.checked_add(lit_len).is_none_or(|e| e > input.len()) {
                    return Err("Snappy literal excede input".to_string());
                }
                if out
                    .len()
                    .checked_add(lit_len)
                    .is_none_or(|e| e > expected_len)
                {
                    return Err("Snappy literal excede longitud esperada".to_string());
                }
                out.extend_from_slice(&input[pos..pos + lit_len]);
                pos += lit_len;
            }
            0x01 => {
                // Copy with 1-byte offset
                if pos >= input.len() {
                    return Err("Snappy copy-1 truncado".to_string());
                }
                let len = ((usize::from(tag) >> 2) & 0x07) + 4;
                let offset = ((usize::from(tag) & 0xe0) << 3) | usize::from(input[pos]);
                pos += 1;
                snappy_copy_from_out(&mut out, offset, len, expected_len)?;
            }
            0x02 => {
                // Copy with 2-byte LE offset
                if pos + 2 > input.len() {
                    return Err("Snappy copy-2 truncado".to_string());
                }
                let len = (usize::from(tag) >> 2) + 1;
                let offset = usize::from(u16::from_le_bytes([input[pos], input[pos + 1]]));
                pos += 2;
                snappy_copy_from_out(&mut out, offset, len, expected_len)?;
            }
            _ => {
                // Copy with 4-byte LE offset
                if pos + 4 > input.len() {
                    return Err("Snappy copy-4 truncado".to_string());
                }
                let len = (usize::from(tag) >> 2) + 1;
                let offset = u32::from_le_bytes([
                    input[pos],
                    input[pos + 1],
                    input[pos + 2],
                    input[pos + 3],
                ]) as usize;
                pos += 4;
                snappy_copy_from_out(&mut out, offset, len, expected_len)?;
            }
        }
    }

    if out.len() != expected_len {
        return Err(format!(
            "Snappy tamaño final ({}) != esperado ({})",
            out.len(),
            expected_len
        ));
    }
    Ok(out)
}

fn snappy_copy_from_out(
    out: &mut Vec<u8>,
    offset: usize,
    len: usize,
    expected_len: usize,
) -> Result<(), String> {
    if offset == 0 || offset > out.len() {
        return Err(format!("Snappy offset inválido: {}", offset));
    }
    if out.len().checked_add(len).is_none_or(|e| e > expected_len) {
        return Err("Snappy copy excede longitud esperada".to_string());
    }
    for _ in 0..len {
        let src_idx = out.len() - offset;
        let b = out[src_idx];
        out.push(b);
    }
    Ok(())
}

fn read_block_handle(buf: &[u8], pos: &mut usize) -> Result<(usize, usize), String> {
    let off = usize::try_from(read_u64_varint(buf, pos)?).map_err(|_| "Offset handle > usize")?;
    let sz = usize::try_from(read_u64_varint(buf, pos)?).map_err(|_| "Size handle > usize")?;
    Ok((off, sz))
}

fn read_and_decompress_sstable_block(
    table: &[u8],
    offset: usize,
    size: usize,
) -> Result<Vec<u8>, String> {
    let end = offset
        .checked_add(size)
        .ok_or_else(|| "Overflow en handle de bloque SSTable".to_string())?;
    let trailer_end = end
        .checked_add(5)
        .filter(|&e| e <= table.len())
        .ok_or_else(|| "Bloque SSTable fuera de rango".to_string())?;
    let raw = &table[offset..end];
    let compression = table[end];
    let _crc = &table[end + 1..trailer_end];
    match compression {
        0x00 => Ok(raw.to_vec()),
        0x01 => snappy_decompress(raw, MAX_SNAPPY_UNCOMPRESSED_BYTES),
        other => Err(format!("Compresión SSTable no soportada: {}", other)),
    }
}

pub type SstEntryList = Vec<(Vec<u8>, Vec<u8>)>;

fn parse_prefix_compressed_block(block: &[u8]) -> Result<SstEntryList, String> {
    if block.len() < 4 {
        return Err("Bloque SSTable < 4 bytes".to_string());
    }
    let num_restarts = u32::from_le_bytes([
        block[block.len() - 4],
        block[block.len() - 3],
        block[block.len() - 2],
        block[block.len() - 1],
    ]) as usize;
    let restarts_bytes = num_restarts
        .checked_mul(4)
        .and_then(|n| n.checked_add(4))
        .filter(|&n| n <= block.len())
        .ok_or_else(|| "Tabla de restarts SSTable corrupta".to_string())?;
    let entries_end = block.len() - restarts_bytes;
    let mut pos = 0usize;
    let mut prev_key: Vec<u8> = Vec::new();
    let mut out = Vec::new();

    while pos < entries_end {
        let shared = usize::try_from(read_u64_varint(block, &mut pos)?).unwrap_or(usize::MAX);
        let non_shared = usize::try_from(read_u64_varint(block, &mut pos)?).unwrap_or(usize::MAX);
        let val_len = usize::try_from(read_u64_varint(block, &mut pos)?).unwrap_or(usize::MAX);
        if shared > prev_key.len() || pos.checked_add(non_shared).is_none_or(|e| e > entries_end) {
            return Err("Entrada prefix-compressed SSTable corrupta".to_string());
        }
        let mut key = Vec::with_capacity(shared + non_shared);
        key.extend_from_slice(&prev_key[..shared]);
        key.extend_from_slice(&block[pos..pos + non_shared]);
        pos += non_shared;
        if pos.checked_add(val_len).is_none_or(|e| e > entries_end) {
            return Err("Valor SSTable truncado".to_string());
        }
        let val = block[pos..pos + val_len].to_vec();
        pos += val_len;
        prev_key = key.clone();
        out.push((key, val));
    }
    Ok(out)
}

/// Parser nativo de tablas LevelDB `.ldb` / `.sst` oficiales de Bedrock Edition.
pub fn parse_sstable_entries(bytes: &[u8]) -> Result<SstEntryList, String> {
    if bytes.len() < 48 {
        return Err("Archivo SSTable/.ldb menor a 48 bytes".to_string());
    }
    let footer = &bytes[bytes.len() - 48..];
    let magic = u64::from_le_bytes(
        footer[40..48]
            .try_into()
            .map_err(|_| "Footer magic SSTable inválido".to_string())?,
    );
    if magic != LEVELDB_TABLE_MAGIC {
        return Err(format!("Magic SSTable inválido: 0x{:016x}", magic));
    }
    let mut fpos = 0usize;
    let _metaindex = read_block_handle(&footer[..40], &mut fpos)?;
    let (index_off, index_sz) = read_block_handle(&footer[..40], &mut fpos)?;
    let index_block = read_and_decompress_sstable_block(bytes, index_off, index_sz)?;
    let index_entries = parse_prefix_compressed_block(&index_block)?;

    let mut latest: BTreeMap<Vec<u8>, (u64, u8, Vec<u8>)> = BTreeMap::new();
    for (_sep_key, handle_bytes) in index_entries {
        let mut hpos = 0usize;
        let (data_off, data_sz) = read_block_handle(&handle_bytes, &mut hpos)?;
        let data_block = read_and_decompress_sstable_block(bytes, data_off, data_sz)?;
        for (internal_key, val) in parse_prefix_compressed_block(&data_block)? {
            if internal_key.len() < 8 {
                continue;
            }
            let user_key = internal_key[..internal_key.len() - 8].to_vec();
            let tag = u64::from_le_bytes(
                internal_key[internal_key.len() - 8..]
                    .try_into()
                    .map_err(|_| "InternalKey tag inválido".to_string())?,
            );
            let seq = tag >> 8;
            let val_type = (tag & 0xff) as u8;
            let replace = latest
                .get(&user_key)
                .is_none_or(|&(prev_seq, _, _)| seq > prev_seq);
            if replace {
                latest.insert(user_key, (seq, val_type, val));
            }
        }
    }

    Ok(latest
        .into_iter()
        .filter(|(_, (_, val_type, _))| *val_type == 1)
        .map(|(k, (_, _, v))| (k, v))
        .collect())
}

impl LevelDbStore {
    pub fn open(db_dir: &Path) -> std::io::Result<Self> {
        std::fs::create_dir_all(db_dir)?;
        let db_file = db_dir.join("bedrockdroid_ldb.bin");
        let mut entries = BTreeMap::new();

        // Cargar archivos oficiales *.ldb / *.sst si existen en db/
        if let Ok(rd) = std::fs::read_dir(db_dir) {
            let mut sst_files: Vec<PathBuf> = rd
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.is_file()
                        && p.extension().and_then(|s| s.to_str()).is_some_and(|ext| {
                            ext.eq_ignore_ascii_case("ldb") || ext.eq_ignore_ascii_case("sst")
                        })
                })
                .collect();
            sst_files.sort();
            for sst in sst_files {
                if let Ok(bytes) = std::fs::read(&sst) {
                    if let Ok(parsed) = parse_sstable_entries(&bytes) {
                        for (k, v) in parsed {
                            entries.insert(k, v);
                        }
                    }
                }
            }
        }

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

    /// Escanea todas las entradas `0x31` (BlockEntities NBT) en todas las coordenadas y dimensiones.
    pub fn iter_block_entities(&self) -> Vec<(i32, i32, i32, Vec<BdsBlockEntity>)> {
        let mut out = Vec::new();
        for (k, v) in &self.entries {
            if let Some(LevelDbChunkKey::BlockEntities { cx, cz, dim }) = decode_chunk_key(k) {
                if let Ok(list) = decode_block_entities_nbt(v) {
                    out.push((cx, cz, dim, list));
                }
            }
        }
        out
    }

    /// Reemplaza todas las entradas `0x31` (evita resurrección de contenedores destruidos).
    pub fn replace_all_block_entities(
        &mut self,
        grouped: &std::collections::HashMap<(i32, i32, i32), Vec<BdsBlockEntity>>,
    ) {
        self.entries.retain(|k, _| {
            !matches!(
                decode_chunk_key(k),
                Some(LevelDbChunkKey::BlockEntities { .. })
            )
        });
        for (&(cx, cz, dim), list) in grouped {
            if !list.is_empty() {
                self.put(
                    encode_block_entities_key(cx, cz, dim),
                    encode_block_entities_nbt(list),
                );
            }
        }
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

/// `0x2b` Data3D: heightmap (256 × i16 LE) + secciones paletizadas de biomas 3D.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BdsData3D {
    pub heightmap: Vec<i16>,
    pub biome_sections: Vec<Vec<u8>>,
}

pub fn encode_data3d(d: &BdsData3D) -> Vec<u8> {
    let mut out = Vec::with_capacity(512 + d.biome_sections.len() * 16);
    for i in 0..256 {
        let h = d.heightmap.get(i).copied().unwrap_or(64);
        out.extend_from_slice(&h.to_le_bytes());
    }
    for sec in &d.biome_sections {
        out.extend_from_slice(&(sec.len() as u16).to_le_bytes());
        out.extend_from_slice(sec);
    }
    out
}

pub fn decode_data3d(data: &[u8]) -> Result<BdsData3D, String> {
    if data.len() < 512 {
        return Err("Data3D (0x2b) truncado (< 512 bytes)".to_string());
    }
    let mut heightmap = Vec::with_capacity(256);
    for i in 0..256 {
        let off = i * 2;
        heightmap.push(i16::from_le_bytes([data[off], data[off + 1]]));
    }
    let mut biome_sections = Vec::new();
    let mut pos = 512usize;
    while pos + 2 <= data.len() {
        let slen = u16::from_le_bytes([data[pos], data[pos + 1]]) as usize;
        pos += 2;
        if pos + slen > data.len() {
            break;
        }
        biome_sections.push(data[pos..pos + slen].to_vec());
        pos += slen;
    }
    Ok(BdsData3D {
        heightmap,
        biome_sections,
    })
}

fn nbt_push_str(out: &mut Vec<u8>, s: &str) {
    let b = s.as_bytes();
    out.extend_from_slice(&(b.len() as u16).to_le_bytes());
    out.extend_from_slice(b);
}

fn nbt_read_str(buf: &[u8], pos: &mut usize) -> Result<String, String> {
    if *pos + 2 > buf.len() {
        return Err("NBT string truncado".to_string());
    }
    let len = u16::from_le_bytes([buf[*pos], buf[*pos + 1]]) as usize;
    *pos += 2;
    if *pos + len > buf.len() {
        return Err("NBT string fuera de rango".to_string());
    }
    let s = std::str::from_utf8(&buf[*pos..*pos + len])
        .map_err(|_| "NBT string UTF-8 inválido".to_string())?
        .to_string();
    *pos += len;
    Ok(s)
}

fn nbt_push_tag_str(out: &mut Vec<u8>, name: &str, val: &str) {
    out.push(0x08);
    nbt_push_str(out, name);
    nbt_push_str(out, val);
}

fn nbt_push_tag_i32(out: &mut Vec<u8>, name: &str, val: i32) {
    out.push(0x03);
    nbt_push_str(out, name);
    out.extend_from_slice(&val.to_le_bytes());
}

fn nbt_push_tag_i64(out: &mut Vec<u8>, name: &str, val: i64) {
    out.push(0x04);
    nbt_push_str(out, name);
    out.extend_from_slice(&val.to_le_bytes());
}

fn nbt_push_tag_f32(out: &mut Vec<u8>, name: &str, val: f32) {
    out.push(0x05);
    nbt_push_str(out, name);
    out.extend_from_slice(&val.to_le_bytes());
}

fn nbt_push_tag_byte(out: &mut Vec<u8>, name: &str, val: u8) {
    out.push(0x01);
    nbt_push_str(out, name);
    out.push(val);
}

fn nbt_push_tag_i16(out: &mut Vec<u8>, name: &str, val: i16) {
    out.push(0x02);
    nbt_push_str(out, name);
    out.extend_from_slice(&val.to_le_bytes());
}

fn nbt_skip_payload(tag: u8, buf: &[u8], pos: &mut usize, depth: usize) -> Result<(), String> {
    if depth > 32 {
        return Err("NBT profundidad excedida".to_string());
    }
    match tag {
        0x00 => Ok(()),
        0x01 => {
            *pos = pos.checked_add(1).ok_or("overflow")?;
            (*pos <= buf.len())
                .then_some(())
                .ok_or_else(|| "eof".to_string())
        }
        0x02 => {
            *pos = pos.checked_add(2).ok_or("overflow")?;
            (*pos <= buf.len())
                .then_some(())
                .ok_or_else(|| "eof".to_string())
        }
        0x03 | 0x05 => {
            *pos = pos.checked_add(4).ok_or("overflow")?;
            (*pos <= buf.len())
                .then_some(())
                .ok_or_else(|| "eof".to_string())
        }
        0x04 | 0x06 => {
            *pos = pos.checked_add(8).ok_or("overflow")?;
            (*pos <= buf.len())
                .then_some(())
                .ok_or_else(|| "eof".to_string())
        }
        0x08 => {
            let _ = nbt_read_str(buf, pos)?;
            Ok(())
        }
        0x09 => {
            if *pos + 5 > buf.len() {
                return Err("NBT list truncada".to_string());
            }
            let etype = buf[*pos];
            let count = i32::from_le_bytes(buf[*pos + 1..*pos + 5].try_into().map_err(|_| "len")?);
            *pos += 5;
            let count = usize::try_from(count).map_err(|_| "neg list".to_string())?;
            for _ in 0..count {
                nbt_skip_payload(etype, buf, pos, depth + 1)?;
            }
            Ok(())
        }
        0x0a => {
            while *pos < buf.len() {
                let t = buf[*pos];
                *pos += 1;
                if t == 0x00 {
                    return Ok(());
                }
                let _ = nbt_read_str(buf, pos)?;
                nbt_skip_payload(t, buf, pos, depth + 1)?;
            }
            Err("NBT compound sin TAG_End".to_string())
        }
        _ => Err(format!("NBT tag desconocido: 0x{:02x}", tag)),
    }
}

/// `0x31` BlockEntity BDS (cofre, barril, tolva, horno, shulker, crafter, letrero).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BdsBlockEntity {
    pub id: String,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub custom_name: String,
    pub items: Vec<(u8, i32, u16)>, // (slot, network_id, count)
    pub sign_text: String,
}

pub fn encode_block_entities_nbt(entities: &[BdsBlockEntity]) -> Vec<u8> {
    let mut out = Vec::with_capacity(entities.len() * 64);
    for be in entities {
        out.push(0x0a);
        nbt_push_str(&mut out, "");
        nbt_push_tag_str(&mut out, "id", &be.id);
        nbt_push_tag_i32(&mut out, "x", be.x);
        nbt_push_tag_i32(&mut out, "y", be.y);
        nbt_push_tag_i32(&mut out, "z", be.z);
        if !be.custom_name.is_empty() {
            nbt_push_tag_str(&mut out, "CustomName", &be.custom_name);
        }
        if !be.sign_text.is_empty() {
            nbt_push_tag_str(&mut out, "Text", &be.sign_text);
        }
        if !be.items.is_empty() {
            out.push(0x09);
            nbt_push_str(&mut out, "Items");
            out.push(0x0a); // TAG_Compound
            out.extend_from_slice(&(be.items.len() as i32).to_le_bytes());
            for &(slot, net_id, count) in &be.items {
                nbt_push_tag_byte(&mut out, "Slot", slot);
                nbt_push_tag_i32(&mut out, "NetId", net_id);
                nbt_push_tag_i16(&mut out, "Count", count as i16);
                out.push(0x00);
            }
        }
        out.push(0x00);
    }
    out
}

pub fn decode_block_entities_nbt(data: &[u8]) -> Result<Vec<BdsBlockEntity>, String> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < data.len() {
        let root_tag = data[pos];
        pos += 1;
        if root_tag != 0x0a {
            return Err("BlockEntity raíz no es TAG_Compound".to_string());
        }
        let _ = nbt_read_str(data, &mut pos)?;
        let mut be = BdsBlockEntity::default();
        while pos < data.len() {
            let t = data[pos];
            pos += 1;
            if t == 0x00 {
                break;
            }
            let key = nbt_read_str(data, &mut pos)?;
            match (t, key.as_str()) {
                (0x08, "id") => be.id = nbt_read_str(data, &mut pos)?,
                (0x08, "CustomName") => be.custom_name = nbt_read_str(data, &mut pos)?,
                (0x08, "Text") => be.sign_text = nbt_read_str(data, &mut pos)?,
                (0x03, "x") if pos + 4 <= data.len() => {
                    be.x = i32::from_le_bytes(data[pos..pos + 4].try_into().map_err(|_| "x")?);
                    pos += 4;
                }
                (0x03, "y") if pos + 4 <= data.len() => {
                    be.y = i32::from_le_bytes(data[pos..pos + 4].try_into().map_err(|_| "y")?);
                    pos += 4;
                }
                (0x03, "z") if pos + 4 <= data.len() => {
                    be.z = i32::from_le_bytes(data[pos..pos + 4].try_into().map_err(|_| "z")?);
                    pos += 4;
                }
                (0x09, "Items") if pos + 5 <= data.len() => {
                    let etype = data[pos];
                    let cnt =
                        i32::from_le_bytes(data[pos + 1..pos + 5].try_into().map_err(|_| "cnt")?);
                    pos += 5;
                    if etype == 0x0a && cnt >= 0 {
                        for _ in 0..cnt {
                            let (mut slot, mut net_id, mut count) = (0u8, 0i32, 0u16);
                            while pos < data.len() {
                                let st = data[pos];
                                pos += 1;
                                if st == 0x00 {
                                    break;
                                }
                                let sk = nbt_read_str(data, &mut pos)?;
                                match (st, sk.as_str()) {
                                    (0x01, "Slot") if pos < data.len() => {
                                        slot = data[pos];
                                        pos += 1;
                                    }
                                    (0x03, "NetId") if pos + 4 <= data.len() => {
                                        net_id = i32::from_le_bytes(
                                            data[pos..pos + 4].try_into().map_err(|_| "nid")?,
                                        );
                                        pos += 4;
                                    }
                                    (0x02, "Count") if pos + 2 <= data.len() => {
                                        count = i16::from_le_bytes(
                                            data[pos..pos + 2].try_into().map_err(|_| "c")?,
                                        )
                                        .max(0)
                                            as u16;
                                        pos += 2;
                                    }
                                    _ => nbt_skip_payload(st, data, &mut pos, 2)?,
                                }
                            }
                            be.items.push((slot, net_id, count));
                        }
                    }
                }
                _ => nbt_skip_payload(t, data, &mut pos, 1)?,
            }
        }
        out.push(be);
    }
    Ok(out)
}

/// `0x33` PendingTicks NBT para Redstone/fluidos programados.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BdsPendingTick {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub time: i64,
    pub block_name: String,
    pub priority: i32,
}

pub fn encode_pending_ticks_nbt(ticks: &[BdsPendingTick]) -> Vec<u8> {
    let mut out = Vec::with_capacity(32 + ticks.len() * 48);
    out.push(0x0a);
    nbt_push_str(&mut out, "");
    out.push(0x09);
    nbt_push_str(&mut out, "tickList");
    out.push(0x0a);
    out.extend_from_slice(&(ticks.len() as i32).to_le_bytes());
    for tk in ticks {
        nbt_push_tag_i32(&mut out, "x", tk.x);
        nbt_push_tag_i32(&mut out, "y", tk.y);
        nbt_push_tag_i32(&mut out, "z", tk.z);
        nbt_push_tag_i64(&mut out, "t", tk.time);
        nbt_push_tag_i32(&mut out, "p", tk.priority);
        nbt_push_tag_str(&mut out, "block", &tk.block_name);
        out.push(0x00);
    }
    out.push(0x00);
    out
}

pub fn decode_pending_ticks_nbt(data: &[u8]) -> Result<Vec<BdsPendingTick>, String> {
    let mut pos = 0usize;
    if data.is_empty() || data[pos] != 0x0a {
        return Err("PendingTicks raíz no es TAG_Compound".to_string());
    }
    pos += 1;
    let _ = nbt_read_str(data, &mut pos)?;
    let mut out = Vec::new();
    while pos < data.len() {
        let t = data[pos];
        pos += 1;
        if t == 0x00 {
            break;
        }
        let key = nbt_read_str(data, &mut pos)?;
        if t == 0x09 && key == "tickList" && pos + 5 <= data.len() {
            let etype = data[pos];
            let cnt = i32::from_le_bytes(data[pos + 1..pos + 5].try_into().map_err(|_| "cnt")?);
            pos += 5;
            if etype == 0x0a && cnt >= 0 {
                for _ in 0..cnt {
                    let mut tk = BdsPendingTick::default();
                    while pos < data.len() {
                        let st = data[pos];
                        pos += 1;
                        if st == 0x00 {
                            break;
                        }
                        let sk = nbt_read_str(data, &mut pos)?;
                        match (st, sk.as_str()) {
                            (0x03, "x") if pos + 4 <= data.len() => {
                                tk.x = i32::from_le_bytes(
                                    data[pos..pos + 4].try_into().map_err(|_| "x")?,
                                );
                                pos += 4;
                            }
                            (0x03, "y") if pos + 4 <= data.len() => {
                                tk.y = i32::from_le_bytes(
                                    data[pos..pos + 4].try_into().map_err(|_| "y")?,
                                );
                                pos += 4;
                            }
                            (0x03, "z") if pos + 4 <= data.len() => {
                                tk.z = i32::from_le_bytes(
                                    data[pos..pos + 4].try_into().map_err(|_| "z")?,
                                );
                                pos += 4;
                            }
                            (0x04, "t") if pos + 8 <= data.len() => {
                                tk.time = i64::from_le_bytes(
                                    data[pos..pos + 8].try_into().map_err(|_| "t")?,
                                );
                                pos += 8;
                            }
                            (0x03, "p") if pos + 4 <= data.len() => {
                                tk.priority = i32::from_le_bytes(
                                    data[pos..pos + 4].try_into().map_err(|_| "p")?,
                                );
                                pos += 4;
                            }
                            (0x08, "block") => tk.block_name = nbt_read_str(data, &mut pos)?,
                            _ => nbt_skip_payload(st, data, &mut pos, 2)?,
                        }
                    }
                    out.push(tk);
                }
            }
        } else {
            nbt_skip_payload(t, data, &mut pos, 1)?;
        }
    }
    Ok(out)
}

pub fn encode_digp_actor_ids(ids: &[i64]) -> Vec<u8> {
    let mut out = Vec::with_capacity(ids.len() * 8);
    for &id in ids {
        out.extend_from_slice(&id.to_le_bytes());
    }
    out
}

pub fn decode_digp_actor_ids(data: &[u8]) -> Result<Vec<i64>, String> {
    if !data.len().is_multiple_of(8) {
        return Err("digp payload debe ser múltiplo de 8 bytes".to_string());
    }
    let mut out = Vec::with_capacity(data.len() / 8);
    for &chunk in data.as_chunks::<8>().0 {
        out.push(i64::from_le_bytes(chunk));
    }
    Ok(out)
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct BdsActorNbt {
    pub unique_id: i64,
    pub identifier: String,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub health: f32,
}

pub fn encode_actor_nbt(a: &BdsActorNbt) -> Vec<u8> {
    let mut out = Vec::with_capacity(96);
    out.push(0x0a);
    nbt_push_str(&mut out, "");
    nbt_push_tag_i64(&mut out, "UniqueID", a.unique_id);
    nbt_push_tag_str(&mut out, "identifier", &a.identifier);
    nbt_push_tag_f32(&mut out, "x", a.x);
    nbt_push_tag_f32(&mut out, "y", a.y);
    nbt_push_tag_f32(&mut out, "z", a.z);
    nbt_push_tag_f32(&mut out, "yaw", a.yaw);
    nbt_push_tag_f32(&mut out, "pitch", a.pitch);
    nbt_push_tag_f32(&mut out, "Health", a.health);
    out.push(0x00);
    out
}

pub fn decode_actor_nbt(data: &[u8]) -> Result<BdsActorNbt, String> {
    let mut pos = 0usize;
    if data.is_empty() || data[pos] != 0x0a {
        return Err("Actor NBT raíz no es TAG_Compound".to_string());
    }
    pos += 1;
    let _ = nbt_read_str(data, &mut pos)?;
    let mut actor = BdsActorNbt::default();
    while pos < data.len() {
        let t = data[pos];
        pos += 1;
        if t == 0x00 {
            break;
        }
        let key = nbt_read_str(data, &mut pos)?;
        match (t, key.as_str()) {
            (0x04, "UniqueID") if pos + 8 <= data.len() => {
                actor.unique_id =
                    i64::from_le_bytes(data[pos..pos + 8].try_into().map_err(|_| "uid")?);
                pos += 8;
            }
            (0x08, "identifier") => actor.identifier = nbt_read_str(data, &mut pos)?,
            (0x05, "x") if pos + 4 <= data.len() => {
                actor.x = f32::from_le_bytes(data[pos..pos + 4].try_into().map_err(|_| "x")?);
                pos += 4;
            }
            (0x05, "y") if pos + 4 <= data.len() => {
                actor.y = f32::from_le_bytes(data[pos..pos + 4].try_into().map_err(|_| "y")?);
                pos += 4;
            }
            (0x05, "z") if pos + 4 <= data.len() => {
                actor.z = f32::from_le_bytes(data[pos..pos + 4].try_into().map_err(|_| "z")?);
                pos += 4;
            }
            (0x05, "yaw") if pos + 4 <= data.len() => {
                actor.yaw = f32::from_le_bytes(data[pos..pos + 4].try_into().map_err(|_| "yaw")?);
                pos += 4;
            }
            (0x05, "pitch") if pos + 4 <= data.len() => {
                actor.pitch =
                    f32::from_le_bytes(data[pos..pos + 4].try_into().map_err(|_| "pitch")?);
                pos += 4;
            }
            (0x05, "Health") if pos + 4 <= data.len() => {
                actor.health = f32::from_le_bytes(data[pos..pos + 4].try_into().map_err(|_| "hp")?);
                pos += 4;
            }
            _ => nbt_skip_payload(t, data, &mut pos, 1)?,
        }
    }
    Ok(actor)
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
        if rel_str.ends_with(".ldb") || rel_str.ends_with(".sst") {
            let mut subchunks_in_table = 0usize;
            if let Some(lh) = data.get(local_offset..local_offset + 30) {
                if lh.get(0..4) == Some(&0x0403_4b50u32.to_le_bytes()) {
                    let ln = u16::from_le_bytes([lh[26], lh[27]]) as usize;
                    let le = u16::from_le_bytes([lh[28], lh[29]]) as usize;
                    let dstart = local_offset + 30 + ln + le;
                    if let Some(comp) = data.get(dstart..dstart + comp_size) {
                        let raw_sst = match method {
                            0 => Some(comp.to_vec()),
                            8 => {
                                let mut dec = DeflateDecoder::new(comp)
                                    .take((uncomp_size as u64).saturating_add(1));
                                let mut buf = Vec::new();
                                dec.read_to_end(&mut buf).ok().map(|_| buf)
                            }
                            _ => None,
                        };
                        if let Some(bytes) = raw_sst {
                            if let Ok(parsed) = parse_sstable_entries(&bytes) {
                                subchunks_in_table = parsed
                                    .iter()
                                    .filter(|(k, _)| {
                                        matches!(
                                            decode_chunk_key(k),
                                            Some(
                                                LevelDbChunkKey::SubChunk { .. }
                                                    | LevelDbChunkKey::Data3D { .. }
                                                    | LevelDbChunkKey::BlockEntities { .. }
                                                    | LevelDbChunkKey::PendingTicks { .. }
                                                    | LevelDbChunkKey::Digp { .. }
                                            )
                                        ) || decode_actor_key(k).is_some()
                                    })
                                    .count();
                            }
                        }
                    }
                }
            }
            chunks_detected += subchunks_in_table.max(1);
        } else if rel_str.contains("db/")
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

    fn write_test_varint64(mut v: u64, out: &mut Vec<u8>) {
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

    fn snappy_encode_literal_only(raw: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        write_test_varint64(raw.len() as u64, &mut out);
        let mut pos = 0usize;
        while pos < raw.len() {
            let chunk = (raw.len() - pos).min(60);
            out.push(((chunk - 1) as u8) << 2);
            out.extend_from_slice(&raw[pos..pos + chunk]);
            pos += chunk;
        }
        out
    }

    fn build_test_sstable_block(entries: &[(&[u8], &[u8])]) -> Vec<u8> {
        let mut blk = Vec::new();
        for &(k, v) in entries {
            write_test_varint64(0, &mut blk);
            write_test_varint64(k.len() as u64, &mut blk);
            write_test_varint64(v.len() as u64, &mut blk);
            blk.extend_from_slice(k);
            blk.extend_from_slice(v);
        }
        blk.extend_from_slice(&0u32.to_le_bytes()); // restart 0
        blk.extend_from_slice(&1u32.to_le_bytes()); // num_restarts = 1
        blk
    }

    #[test]
    fn snappy_decompressor_and_ldb_sstable_parser_and_mcworld_plan_work() {
        // 1. Snappy literal + 1-byte back-reference copy ("abcdabcd")
        // len=8, literal 4 bytes ("abcd"), copy-1 len=4 offset=4 -> tag=(0<<2)|1=0x01, off=4
        let snappy_stream = [0x08u8, (3 << 2), b'a', b'b', b'c', b'd', 0x01, 0x04];
        let decoded = snappy_decompress(&snappy_stream, 1024).unwrap();
        assert_eq!(decoded, b"abcdabcd");
        // Anti-OOM check
        assert!(snappy_decompress(&snappy_stream, 4).is_err());

        // 2. Build a real .ldb SSTable with Snappy-compressed data block and 2 subchunk keys
        let sub1 = encode_subchunk_key(0, 0, 0, 4);
        let sub2 = encode_subchunk_key(1, 0, 0, 4);
        let mut ikey1 = sub1.clone();
        ikey1.extend_from_slice(&((10u64 << 8) | 1).to_le_bytes());
        let mut ikey2 = sub2.clone();
        ikey2.extend_from_slice(&((11u64 << 8) | 1).to_le_bytes());

        let data_raw = build_test_sstable_block(&[(&ikey1, b"sub1_val"), (&ikey2, b"sub2_val")]);
        let data_comp = snappy_encode_literal_only(&data_raw);

        let mut sst = Vec::new();
        let data_off = sst.len() as u64;
        let data_sz = data_comp.len() as u64;
        sst.extend_from_slice(&data_comp);
        sst.push(0x01); // Snappy compression
        sst.extend_from_slice(&[0u8; 4]); // CRC placeholder

        let mut data_handle = Vec::new();
        write_test_varint64(data_off, &mut data_handle);
        write_test_varint64(data_sz, &mut data_handle);

        let index_raw = build_test_sstable_block(&[(&ikey2, &data_handle)]);
        let index_off = sst.len() as u64;
        let index_sz = index_raw.len() as u64;
        sst.extend_from_slice(&index_raw);
        sst.push(0x00); // uncompressed
        sst.extend_from_slice(&[0u8; 4]);

        let mut footer = Vec::new();
        write_test_varint64(0, &mut footer); // metaindex off
        write_test_varint64(0, &mut footer); // metaindex sz
        write_test_varint64(index_off, &mut footer);
        write_test_varint64(index_sz, &mut footer);
        footer.resize(40, 0);
        footer.extend_from_slice(&LEVELDB_TABLE_MAGIC.to_le_bytes());
        sst.extend_from_slice(&footer);

        let parsed = parse_sstable_entries(&sst).unwrap();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].0, sub1);
        assert_eq!(parsed[0].1, b"sub1_val");

        // 3. Load from db/*.ldb via LevelDbStore::open and inspect_mcworld_plan
        let base =
            std::env::temp_dir().join(format!("bedrockdroid_ola38_ldb_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let src_dir = base.join("world_src");
        std::fs::create_dir_all(src_dir.join("db")).unwrap();
        std::fs::write(src_dir.join("db/000005.ldb"), &sst).unwrap();

        let store = LevelDbStore::open(&src_dir.join("db")).unwrap();
        assert_eq!(store.get(&sub1), Some(b"sub1_val".as_slice()));
        assert_eq!(store.get(&sub2), Some(b"sub2_val".as_slice()));

        let mcworld = base.join("official.mcworld");
        export_mcworld_zip(&src_dir, &mcworld).unwrap();
        let plan = inspect_mcworld_plan(&mcworld, &base.join("worlds"), None).unwrap();
        assert!(plan.chunks_detected >= 2);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn leveldb_data3d_block_entities_and_pending_ticks_roundtrip() {
        let mut store = LevelDbStore::in_memory();

        let d3d = BdsData3D {
            heightmap: vec![64i16; 256],
            biome_sections: vec![vec![0x01, 0x02], vec![0x01, 0x04]],
        };
        let d3d_key = encode_data3d_key(3, -2, 0);
        store.put(d3d_key.clone(), encode_data3d(&d3d));
        let d3d_dec = decode_data3d(store.get(&d3d_key).unwrap()).unwrap();
        assert_eq!(d3d_dec.heightmap.len(), 256);
        assert_eq!(d3d_dec.heightmap[0], 64);
        assert_eq!(d3d_dec.biome_sections.len(), 2);

        let bes = vec![
            BdsBlockEntity {
                id: "Chest".to_string(),
                x: 10,
                y: 64,
                z: 10,
                custom_name: "Botín".to_string(),
                items: vec![(0, 264, 12), (5, 265, 3)],
                sign_text: String::new(),
            },
            BdsBlockEntity {
                id: "Sign".to_string(),
                x: 11,
                y: 64,
                z: 10,
                custom_name: String::new(),
                items: Vec::new(),
                sign_text: "Hola Bedrock".to_string(),
            },
        ];
        let be_key = encode_block_entities_key(0, 0, 0);
        store.put(be_key.clone(), encode_block_entities_nbt(&bes));
        let be_dec = decode_block_entities_nbt(store.get(&be_key).unwrap()).unwrap();
        assert_eq!(be_dec.len(), 2);
        assert_eq!(be_dec[0].id, "Chest");
        assert_eq!(be_dec[0].custom_name, "Botín");
        assert_eq!(be_dec[0].items, vec![(0, 264, 12), (5, 265, 3)]);
        assert_eq!(be_dec[1].sign_text, "Hola Bedrock");

        let ticks = vec![BdsPendingTick {
            x: 1,
            y: 65,
            z: 2,
            time: 1042,
            block_name: "minecraft:powered_repeater".to_string(),
            priority: 1,
        }];
        let pt_key = encode_pending_ticks_key(0, 0, 1);
        store.put(pt_key.clone(), encode_pending_ticks_nbt(&ticks));
        let pt_dec = decode_pending_ticks_nbt(store.get(&pt_key).unwrap()).unwrap();
        assert_eq!(pt_dec.len(), 1);
        assert_eq!(pt_dec[0].time, 1042);
        assert_eq!(pt_dec[0].block_name, "minecraft:powered_repeater");
    }

    #[test]
    fn leveldb_digp_actorprefix_entities_roundtrip() {
        let mut store = LevelDbStore::in_memory();
        let digp_key = encode_digp_key(2, -1, 0);
        let ids = vec![1001i64, -2002i64];
        store.put(digp_key.clone(), encode_digp_actor_ids(&ids));
        assert_eq!(
            decode_digp_actor_ids(store.get(&digp_key).unwrap()).unwrap(),
            ids
        );

        let actor = BdsActorNbt {
            unique_id: 1001,
            identifier: "minecraft:villager_v2".to_string(),
            x: 34.5,
            y: 64.0,
            z: -12.25,
            yaw: 90.0,
            pitch: 0.0,
            health: 20.0,
        };
        let akey = encode_actor_key(actor.unique_id);
        assert_eq!(decode_actor_key(&akey), Some(1001));
        store.put(akey.clone(), encode_actor_nbt(&actor));
        let dec = decode_actor_nbt(store.get(&akey).unwrap()).unwrap();
        assert_eq!(dec.unique_id, 1001);
        assert_eq!(dec.identifier, "minecraft:villager_v2");
        assert!((dec.x - 34.5).abs() < 1e-4);
        assert!((dec.health - 20.0).abs() < 1e-4);
    }
}
