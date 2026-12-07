pub use crate::json_packs::*;

use bytes::Bytes;
use flate2::read::DeflateDecoder;
use serde::Deserialize;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

pub const MAX_PACK_CHUNK_SIZE: u32 = 102_400;
const MAX_ZIP_ENTRIES: usize = 2048;
const MAX_ZIP_TOTAL_DECOMPRESSED_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackKind {
    Resources = 6,
    Behavior = 4,
}

#[derive(Debug, Clone)]
pub struct LoadedPack {
    pub uuid: String,
    pub version: String,
    pub name: String,
    pub pack_id: String,
    pub kind: PackKind,
    pub sha256: [u8; 32],
    pub data: Vec<u8>,
}

impl LoadedPack {
    pub fn chunk_count(&self) -> u32 {
        if self.data.is_empty() {
            return 1;
        }
        self.data.len().div_ceil(MAX_PACK_CHUNK_SIZE as usize) as u32
    }
}

#[derive(Debug, Default, Clone)]
pub struct PackRegistry {
    pub packs: Vec<LoadedPack>,
}

impl PackRegistry {
    pub fn scan(base_dir: &Path) -> Self {
        let mut packs = Vec::new();
        for (sub, kind) in [
            ("resource_packs", PackKind::Resources),
            ("behavior_packs", PackKind::Behavior),
            ("addons", PackKind::Behavior),
        ] {
            let dir = base_dir.join(sub);
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let ext = path
                    .extension()
                    .and_then(|s| s.to_str())
                    .map(|s| s.to_ascii_lowercase());
                if !matches!(ext.as_deref(), Some("mcpack" | "mcaddon" | "zip")) {
                    continue;
                }
                let Ok(safe_path) = resolve_safe_pack_path(&dir, &path) else {
                    continue;
                };
                if !std::fs::symlink_metadata(&safe_path)
                    .map(|m| m.len() <= MAX_MCPACK_BYTES as u64)
                    .unwrap_or(false)
                {
                    continue;
                }
                if let Ok(data) = std::fs::read(&safe_path) {
                    if ext.as_deref() == Some("mcaddon") {
                        packs.extend(parse_mcaddon_bytes(&data, kind));
                    } else if let Some(pack) = parse_mcpack_bytes(&data, kind) {
                        packs.push(pack);
                    }
                }
            }
        }
        Self { packs }
    }

    pub fn find_by_id(&self, pack_id: &str) -> Option<&LoadedPack> {
        let uuid_part = pack_id.split('_').next().unwrap_or(pack_id);
        let req_uuid = uuid::Uuid::parse_str(uuid_part).ok();
        self.packs.iter().find(|p| {
            if p.pack_id == pack_id || p.uuid.eq_ignore_ascii_case(uuid_part) {
                return true;
            }
            if let (Some(ru), Ok(pu)) = (req_uuid, uuid::Uuid::parse_str(&p.uuid)) {
                let pb = pu.as_bytes();
                let swapped_2x64 = [
                    pb[7], pb[6], pb[5], pb[4], pb[3], pb[2], pb[1], pb[0], pb[15], pb[14], pb[13],
                    pb[12], pb[11], pb[10], pb[9], pb[8],
                ];
                return ru == pu || ru.to_bytes_le() == *pb || ru.as_bytes() == &swapped_2x64;
            }
            false
        })
    }
}

/// Pre-permuta un `Uuid` para que `bedrock-rs` (2×u64 LE) emita exactamente los bytes estándar en el wire.
pub fn uuid_for_bedrock_wire(uuid_str: &str) -> uuid::Uuid {
    let Ok(u) = uuid::Uuid::parse_str(uuid_str) else {
        return uuid::Uuid::nil();
    };
    let b = u.as_bytes();
    uuid::Uuid::from_bytes([
        b[7], b[6], b[5], b[4], b[3], b[2], b[1], b[0], b[15], b[14], b[13], b[12], b[11], b[10],
        b[9], b[8],
    ])
}

/// Guardia anti-traversal: rechaza `..` y verifica que el path canónico permanezca dentro de `base_dir`.
pub fn resolve_safe_pack_path(base_dir: &Path, candidate: &Path) -> Result<PathBuf, String> {
    for comp in candidate.components() {
        if matches!(comp, Component::ParentDir) {
            return Err("Path traversal rechazado ('..')".to_string());
        }
    }
    let canon_base = base_dir
        .canonicalize()
        .map_err(|e| format!("base_dir inválido: {}", e))?;
    let canon_target = candidate
        .canonicalize()
        .map_err(|e| format!("archivo pack inválido: {}", e))?;
    if !canon_target.starts_with(&canon_base) {
        return Err("Escape fuera de base_dir rechazado".to_string());
    }
    Ok(canon_target)
}

#[derive(Debug, Deserialize)]
struct ManifestJson {
    header: ManifestHeader,
    #[serde(default)]
    modules: Vec<ManifestModule>,
}

#[derive(Debug, Deserialize)]
pub struct ManifestModule {
    #[serde(default, rename = "type")]
    pub kind: String,
}

#[derive(Debug, Deserialize)]
struct ManifestHeader {
    uuid: String,
    name: String,
    version: [u32; 3],
}

pub const MAX_MCPACK_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_MANIFEST_DEFLATE_BYTES: u64 = 512 * 1024;

pub fn classify_pack_kind(modules: &[ManifestModule], fallback: PackKind) -> PackKind {
    for m in modules {
        match m.kind.trim().to_ascii_lowercase().as_str() {
            "data" | "script" => return PackKind::Behavior,
            "resources" => return PackKind::Resources,
            _ => {}
        }
    }
    fallback
}

pub fn is_safe_zip_entry_name(name: &str) -> bool {
    if name.is_empty() || name.contains('\0') || name.contains('\\') || name.starts_with('/') {
        return false;
    }
    for comp in Path::new(name).components() {
        match comp {
            Component::Normal(p) => {
                if p.to_string_lossy().contains(':') {
                    return false;
                }
            }
            _ => return false,
        }
    }
    true
}

/// Lista y descomprime entradas de un ZIP desde su Central Directory (anti-traversal y tope de 512 KiB/entrada).
pub fn extract_all_zip_entries_safe(zip_bytes: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    if zip_bytes.len() > MAX_MCPACK_BYTES {
        return Err("ZIP excede MAX_MCPACK_BYTES (64 MiB)".to_string());
    }
    if zip_bytes.len() < 22 {
        return Err("ZIP demasiado pequeño".to_string());
    }
    let search_start = zip_bytes.len().saturating_sub(65_557);
    let eocd = (search_start..=zip_bytes.len() - 22)
        .rev()
        .find(|&i| zip_bytes.get(i..i + 4) == Some(&[0x50, 0x4b, 0x05, 0x06]))
        .ok_or_else(|| "EOCD ZIP no encontrado".to_string())?;

    let total_entries = usize::from(u16::from_le_bytes([
        zip_bytes[eocd + 10],
        zip_bytes[eocd + 11],
    ]));
    if total_entries > MAX_ZIP_ENTRIES {
        return Err("Demasiadas entradas ZIP".to_string());
    }
    let cd_size = u32::from_le_bytes([
        zip_bytes[eocd + 12],
        zip_bytes[eocd + 13],
        zip_bytes[eocd + 14],
        zip_bytes[eocd + 15],
    ]) as usize;
    let cd_offset = u32::from_le_bytes([
        zip_bytes[eocd + 16],
        zip_bytes[eocd + 17],
        zip_bytes[eocd + 18],
        zip_bytes[eocd + 19],
    ]) as usize;
    let cd_end = cd_offset
        .checked_add(cd_size)
        .filter(|&e| e <= eocd)
        .ok_or_else(|| "Central Directory fuera de límites".to_string())?;

    let mut out = Vec::new();
    let mut total_decompressed: usize = 0;
    let mut pos = cd_offset;
    for _ in 0..total_entries {
        if pos + 46 > cd_end || zip_bytes.get(pos..pos + 4) != Some(&[0x50, 0x4b, 0x01, 0x02]) {
            return Err("Entrada de Central Directory inválida".to_string());
        }
        let method = u16::from_le_bytes([zip_bytes[pos + 10], zip_bytes[pos + 11]]);
        let comp_size = u32::from_le_bytes([
            zip_bytes[pos + 20],
            zip_bytes[pos + 21],
            zip_bytes[pos + 22],
            zip_bytes[pos + 23],
        ]) as usize;
        let name_len = usize::from(u16::from_le_bytes([
            zip_bytes[pos + 28],
            zip_bytes[pos + 29],
        ]));
        let extra_len = usize::from(u16::from_le_bytes([
            zip_bytes[pos + 30],
            zip_bytes[pos + 31],
        ]));
        let comment_len = usize::from(u16::from_le_bytes([
            zip_bytes[pos + 32],
            zip_bytes[pos + 33],
        ]));
        let ext_attr = u32::from_le_bytes([
            zip_bytes[pos + 38],
            zip_bytes[pos + 39],
            zip_bytes[pos + 40],
            zip_bytes[pos + 41],
        ]);
        let local_off = u32::from_le_bytes([
            zip_bytes[pos + 42],
            zip_bytes[pos + 43],
            zip_bytes[pos + 44],
            zip_bytes[pos + 45],
        ]) as usize;
        let name_start = pos + 46;
        let next_pos = name_start
            .checked_add(name_len)
            .and_then(|v| v.checked_add(extra_len))
            .and_then(|v| v.checked_add(comment_len))
            .filter(|&e| e <= cd_end)
            .ok_or_else(|| "Entrada CD truncada".to_string())?;
        let entry_name = std::str::from_utf8(&zip_bytes[name_start..name_start + name_len])
            .map_err(|_| "Nombre de entrada ZIP no UTF-8".to_string())?;
        pos = next_pos;

        if ((ext_attr >> 16) & 0o17_0000) == 0o12_0000 {
            return Err(format!("Symlink prohibido en ZIP: {}", entry_name));
        }
        if entry_name.ends_with('/') {
            continue;
        }
        if !is_safe_zip_entry_name(entry_name) {
            return Err(format!("Ruta traversal prohibida en ZIP: {}", entry_name));
        }
        if local_off + 30 > zip_bytes.len()
            || zip_bytes.get(local_off..local_off + 4) != Some(&[0x50, 0x4b, 0x03, 0x04])
        {
            return Err(format!("Local File Header inválido: {}", entry_name));
        }
        let l_name_len = usize::from(u16::from_le_bytes([
            zip_bytes[local_off + 26],
            zip_bytes[local_off + 27],
        ]));
        let l_extra_len = usize::from(u16::from_le_bytes([
            zip_bytes[local_off + 28],
            zip_bytes[local_off + 29],
        ]));
        let data_start = local_off
            .checked_add(30)
            .and_then(|v| v.checked_add(l_name_len))
            .and_then(|v| v.checked_add(l_extra_len))
            .ok_or_else(|| "Overflow en offset de datos ZIP".to_string())?;
        let data_end = data_start
            .checked_add(comp_size)
            .filter(|&e| e <= zip_bytes.len())
            .ok_or_else(|| format!("Payload truncado para {}", entry_name))?;
        let decompressed = decompress_zip_entry(&zip_bytes[data_start..data_end], method)
            .ok_or_else(|| format!("Error o exceso de 512 KiB descomprimiendo {}", entry_name))?;
        total_decompressed = total_decompressed
            .checked_add(decompressed.len())
            .filter(|&t| t <= MAX_ZIP_TOTAL_DECOMPRESSED_BYTES)
            .ok_or_else(|| "Exceso de tamaño total descomprimido".to_string())?;
        out.push((entry_name.to_string(), decompressed));
    }
    Ok(out)
}

fn parse_manifest_bytes(
    manifest_raw: &[u8],
    fallback_kind: PackKind,
    data: Vec<u8>,
) -> Option<LoadedPack> {
    let clean = manifest_raw
        .strip_prefix(&[0xEF, 0xBB, 0xBF])
        .unwrap_or(manifest_raw);
    let manifest: ManifestJson = serde_json::from_slice(clean).ok()?;
    let uuid_norm = uuid::Uuid::parse_str(&manifest.header.uuid)
        .ok()?
        .hyphenated()
        .to_string();
    let version = format!(
        "{}.{}.{}",
        manifest.header.version[0], manifest.header.version[1], manifest.header.version[2]
    );
    let pack_id = format!("{}_{}", uuid_norm, version);
    let kind = classify_pack_kind(&manifest.modules, fallback_kind);
    let sha256 = sha256_bytes(&data);
    Some(LoadedPack {
        uuid: uuid_norm,
        version,
        name: manifest.header.name,
        pack_id,
        kind,
        sha256,
        data,
    })
}

pub fn parse_mcpack_bytes(data: &[u8], kind: PackKind) -> Option<LoadedPack> {
    if data.len() > MAX_MCPACK_BYTES {
        return None;
    }
    let manifest_raw = extract_zip_entry(data, "manifest.json")?;
    parse_manifest_bytes(&manifest_raw, kind, data.to_vec())
}

/// Parsea un `.mcaddon` (ZIP con subcarpetas `resource_packs`/`behavior_packs` o `.mcpack` anidados).
pub fn parse_mcaddon_bytes(data: &[u8], default_kind: PackKind) -> Vec<LoadedPack> {
    let Ok(entries) = extract_all_zip_entries_safe(data) else {
        return Vec::new();
    };
    let mut packs = Vec::new();
    for (name, content) in &entries {
        if name.to_ascii_lowercase().ends_with(".mcpack") {
            if let Some(p) = parse_mcpack_bytes(content, default_kind) {
                packs.push(p);
            }
        } else if name == "manifest.json" || name.ends_with("/manifest.json") {
            if let Some(p) = parse_manifest_bytes(content, default_kind, data.to_vec()) {
                packs.push(p);
            }
        }
    }
    packs
}

fn decompress_zip_entry(payload: &[u8], method: u16) -> Option<Vec<u8>> {
    match method {
        0 => {
            if payload.len() as u64 > MAX_MANIFEST_DEFLATE_BYTES {
                return None;
            }
            Some(payload.to_vec())
        }
        8 => {
            let mut dec = DeflateDecoder::new(payload).take(MAX_MANIFEST_DEFLATE_BYTES + 1);
            let mut out = Vec::new();
            dec.read_to_end(&mut out).ok()?;
            if out.len() as u64 > MAX_MANIFEST_DEFLATE_BYTES {
                return None;
            }
            Some(out)
        }
        _ => None,
    }
}

/// Extrae una entrada por nombre desde un ZIP/MCPACK leyendo primero el Central Directory
/// (soporta Data Descriptors `flag & 0x08`) y con respaldo de cabeceras locales.
pub fn extract_zip_entry(zip_bytes: &[u8], target_name: &str) -> Option<Vec<u8>> {
    if zip_bytes.len() >= 22 {
        let search_start = zip_bytes.len().saturating_sub(65_557);
        for eocd in (search_start..=zip_bytes.len() - 22).rev() {
            if zip_bytes[eocd..eocd + 4] != [0x50, 0x4b, 0x05, 0x06] {
                continue;
            }
            let total_entries =
                u16::from_le_bytes([zip_bytes[eocd + 10], zip_bytes[eocd + 11]]) as usize;
            let cd_size =
                u32::from_le_bytes(zip_bytes[eocd + 12..eocd + 16].try_into().ok()?) as usize;
            let cd_offset =
                u32::from_le_bytes(zip_bytes[eocd + 16..eocd + 20].try_into().ok()?) as usize;
            let cd_end = cd_offset.checked_add(cd_size)?;
            if cd_end > eocd {
                continue;
            }
            let mut pos = cd_offset;
            for _ in 0..total_entries {
                if pos + 46 > cd_end || zip_bytes[pos..pos + 4] != [0x50, 0x4b, 0x01, 0x02] {
                    break;
                }
                let method = u16::from_le_bytes([zip_bytes[pos + 10], zip_bytes[pos + 11]]);
                let comp_size =
                    u32::from_le_bytes(zip_bytes[pos + 20..pos + 24].try_into().ok()?) as usize;
                let name_len =
                    u16::from_le_bytes([zip_bytes[pos + 28], zip_bytes[pos + 29]]) as usize;
                let extra_len =
                    u16::from_le_bytes([zip_bytes[pos + 30], zip_bytes[pos + 31]]) as usize;
                let comment_len =
                    u16::from_le_bytes([zip_bytes[pos + 32], zip_bytes[pos + 33]]) as usize;
                let local_off =
                    u32::from_le_bytes(zip_bytes[pos + 42..pos + 46].try_into().ok()?) as usize;
                let name_start = pos + 46;
                let next_pos = name_start
                    .checked_add(name_len)?
                    .checked_add(extra_len)?
                    .checked_add(comment_len)?;
                if next_pos > cd_end {
                    break;
                }
                if let Ok(entry_name) =
                    std::str::from_utf8(&zip_bytes[name_start..name_start + name_len])
                {
                    if (entry_name == target_name
                        || entry_name.ends_with(&format!("/{}", target_name)))
                        && local_off + 30 <= zip_bytes.len()
                        && zip_bytes[local_off..local_off + 4] == [0x50, 0x4b, 0x03, 0x04]
                    {
                        let l_name_len = u16::from_le_bytes([
                            zip_bytes[local_off + 26],
                            zip_bytes[local_off + 27],
                        ]) as usize;
                        let l_extra_len = u16::from_le_bytes([
                            zip_bytes[local_off + 28],
                            zip_bytes[local_off + 29],
                        ]) as usize;
                        let data_start = local_off
                            .checked_add(30)?
                            .checked_add(l_name_len)?
                            .checked_add(l_extra_len)?;
                        let data_end = data_start.checked_add(comp_size)?;
                        if data_end <= zip_bytes.len() {
                            return decompress_zip_entry(&zip_bytes[data_start..data_end], method);
                        }
                    }
                }
                pos = next_pos;
            }
            return None;
        }
    }

    let mut pos = 0usize;
    while pos + 30 <= zip_bytes.len() {
        if zip_bytes[pos..pos + 4] != [0x50, 0x4b, 0x03, 0x04] {
            break;
        }
        let method = u16::from_le_bytes([zip_bytes[pos + 8], zip_bytes[pos + 9]]);
        let comp_size = u32::from_le_bytes(zip_bytes[pos + 18..pos + 22].try_into().ok()?) as usize;
        let name_len = u16::from_le_bytes([zip_bytes[pos + 26], zip_bytes[pos + 27]]) as usize;
        let extra_len = u16::from_le_bytes([zip_bytes[pos + 28], zip_bytes[pos + 29]]) as usize;
        let name_start = pos + 30;
        let data_start = name_start + name_len + extra_len;
        let data_end = data_start.checked_add(comp_size)?;
        if data_end > zip_bytes.len() {
            return None;
        }
        let entry_name = std::str::from_utf8(&zip_bytes[name_start..name_start + name_len]).ok()?;
        let payload = &zip_bytes[data_start..data_end];
        if entry_name == target_name || entry_name.ends_with(&format!("/{}", target_name)) {
            return decompress_zip_entry(payload, method);
        }
        pos = data_end;
    }
    None
}

/// Construye un archivo `.mcpack` (ZIP Stored válido) mínimo con `manifest.json` para tests/E2E.
pub fn build_test_mcpack_zip(uuid: &str, name: &str, version: [u32; 3]) -> Vec<u8> {
    let manifest = serde_json::json!({
        "format_version": 2,
        "header": {
            "name": name,
            "description": "BedrockDroid Test Pack",
            "uuid": uuid,
            "version": version,
            "min_engine_version": [1, 21, 0]
        },
        "modules": [{
            "type": "resources",
            "uuid": "11111111-2222-3333-4444-555555555555",
            "version": version
        }]
    })
    .to_string();
    let file_name = b"manifest.json";
    let content = manifest.as_bytes();
    let crc = crc32_ieee(content);

    let mut out = Vec::new();
    // Local file header
    out.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04]);
    out.extend_from_slice(&20u16.to_le_bytes()); // version needed
    out.extend_from_slice(&0u16.to_le_bytes()); // flags
    out.extend_from_slice(&0u16.to_le_bytes()); // method = Stored
    out.extend_from_slice(&0u16.to_le_bytes()); // time
    out.extend_from_slice(&0u16.to_le_bytes()); // date
    out.extend_from_slice(&crc.to_le_bytes());
    out.extend_from_slice(&(content.len() as u32).to_le_bytes());
    out.extend_from_slice(&(content.len() as u32).to_le_bytes());
    out.extend_from_slice(&(file_name.len() as u16).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // extra len
    out.extend_from_slice(file_name);
    out.extend_from_slice(content);

    let cd_offset = out.len() as u32;
    // Central directory header
    out.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02]);
    out.extend_from_slice(&20u16.to_le_bytes());
    out.extend_from_slice(&20u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&crc.to_le_bytes());
    out.extend_from_slice(&(content.len() as u32).to_le_bytes());
    out.extend_from_slice(&(content.len() as u32).to_le_bytes());
    out.extend_from_slice(&(file_name.len() as u16).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(file_name);
    let cd_size = (out.len() as u32) - cd_offset;

    // End of central directory
    out.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06]);
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if (crc & 1) != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// SHA-256 (FIPS 180-4) en Rust puro sin dependencias externas.
pub fn sha256_bytes(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (slot, &bytes) in w.iter_mut().take(16).zip(chunk.as_chunks::<4>().0.iter()) {
            *slot = u32::from_be_bytes(bytes);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        for (slot, val) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(val);
        }
    }
    let mut digest = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        digest[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    digest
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

fn read_varuint32(buf: &[u8], pos: &mut usize) -> Option<u32> {
    let mut res = 0u32;
    let mut shift = 0u32;
    for _ in 0..5 {
        let b = *buf.get(*pos)?;
        *pos += 1;
        res |= u32::from(b & 0x7f) << shift;
        if (b & 0x80) == 0 {
            return Some(res);
        }
        shift += 7;
    }
    None
}

fn write_string(out: &mut Vec<u8>, s: &str) {
    encode_varuint32(s.len() as u32, out);
    out.extend_from_slice(s.as_bytes());
}

/// Construye `ResourcePackDataInfoPacket (0x52 / 82)`.
pub fn build_v2225_resource_pack_data_info_bytes(pack: &LoadedPack) -> Bytes {
    let mut raw = Vec::with_capacity(96);
    encode_varuint32(0x52, &mut raw);
    write_string(&mut raw, &pack.pack_id);
    raw.extend_from_slice(&MAX_PACK_CHUNK_SIZE.to_le_bytes());
    raw.extend_from_slice(&pack.chunk_count().to_le_bytes());
    raw.extend_from_slice(&(pack.data.len() as u64).to_le_bytes());
    encode_varuint32(pack.sha256.len() as u32, &mut raw);
    raw.extend_from_slice(&pack.sha256);
    raw.push(0); // is_premium = false
    raw.push(pack.kind as u8);
    Bytes::from(raw)
}

/// Construye `ResourcePackChunkDataPacket (0x53 / 83)`.
pub fn build_v2225_resource_pack_chunk_data_bytes(
    pack: &LoadedPack,
    chunk_index: u32,
) -> Option<Bytes> {
    let start = (chunk_index as usize).checked_mul(MAX_PACK_CHUNK_SIZE as usize)?;
    if start > pack.data.len() {
        return None;
    }
    let end = (start + MAX_PACK_CHUNK_SIZE as usize).min(pack.data.len());
    let slice = &pack.data[start..end];

    let mut raw = Vec::with_capacity(64 + slice.len());
    encode_varuint32(0x53, &mut raw);
    write_string(&mut raw, &pack.pack_id);
    raw.extend_from_slice(&chunk_index.to_le_bytes());
    raw.extend_from_slice(&(start as u64).to_le_bytes());
    encode_varuint32(slice.len() as u32, &mut raw);
    raw.extend_from_slice(slice);
    Some(Bytes::from(raw))
}

/// Parsea el cuerpo de `ResourcePackChunkRequest (0x54 / 84)` -> `(pack_id, chunk_index)`.
pub fn parse_resource_pack_chunk_request(body: &[u8]) -> Option<(String, u32)> {
    let mut pos = 0usize;
    let len = read_varuint32(body, &mut pos)? as usize;
    let end = pos.checked_add(len)?;
    let pack_id = std::str::from_utf8(body.get(pos..end)?).ok()?.to_string();
    pos = end;
    let idx_bytes: [u8; 4] = body.get(pos..pos + 4)?.try_into().ok()?;
    Some((pack_id, u32::from_le_bytes(idx_bytes)))
}

/// Extrae `resourcepackids` de `ResourcePackClientResponse (0x08)` en formato 1.26.60 (`response_status` + `response_status_name` + `lu16 count` + strings) o v662 (`u8 status` + `lu16 count` + strings).
pub fn parse_resource_pack_client_response_ids(body: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    // Intentar formato 1.26.60: status (varint=1), status_name (string), count (u16 LE), strings
    let mut pos = 0usize;
    if let Some(status) = read_varuint32(body, &mut pos) {
        if status == 1 || status == 2 {
            if let Some(slen) = read_varuint32(body, &mut pos) {
                if let Some(mut p) = pos.checked_add(slen as usize) {
                    if let Some(cnt) = read_varuint32(body, &mut p) {
                        for _ in 0..cnt.min(64) {
                            let Some(id_len) = read_varuint32(body, &mut p) else {
                                break;
                            };
                            let Some(end) = p.checked_add(id_len as usize) else {
                                break;
                            };
                            let Some(s) =
                                body.get(p..end).and_then(|b| std::str::from_utf8(b).ok())
                            else {
                                break;
                            };
                            out.push(s.to_string());
                            p = end;
                        }
                        if !out.is_empty() {
                            return out;
                        }
                    }
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_mcpack_computes_sha256_chunks_and_blocks_traversal() {
        let tmp = std::env::temp_dir().join("bedrockdroid_test_packs_ola14");
        let _ = std::fs::remove_dir_all(&tmp);
        let rp_dir = tmp.join("resource_packs");
        std::fs::create_dir_all(&rp_dir).unwrap();

        let pack_bytes = build_test_mcpack_zip(
            "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee",
            "TestPack",
            [1, 0, 0],
        );
        let pack_path = rp_dir.join("test.mcpack");
        std::fs::write(&pack_path, &pack_bytes).unwrap();

        // Anti-traversal: rechazar '..'
        assert!(resolve_safe_pack_path(&rp_dir, Path::new("../evil.mcpack")).is_err());
        assert!(resolve_safe_pack_path(&rp_dir, &pack_path).is_ok());

        let reg = PackRegistry::scan(&tmp);
        assert_eq!(reg.packs.len(), 1);
        let p = &reg.packs[0];
        assert_eq!(p.name, "TestPack");
        assert_eq!(p.sha256, sha256_bytes(&pack_bytes));

        let info = build_v2225_resource_pack_data_info_bytes(p);
        assert_eq!(info[0], 0x52);
        let chunk = build_v2225_resource_pack_chunk_data_bytes(p, 0).unwrap();
        assert_eq!(chunk[0], 0x53);

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
