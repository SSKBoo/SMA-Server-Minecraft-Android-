use crc32fast::Hasher as Crc32Hasher;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use flate2::Compression;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};

pub const BDPACK_FORMAT_VERSION: u32 = 1;
pub const BDPACK_TARGET_PROTOCOL: u32 = 2225;
pub const MAX_BDPACK_FILE_BYTES: usize = 128 * 1024 * 1024;
pub const MAX_BDPACK_ENTRIES: usize = 256;
pub const MAX_BDPACK_ENTRY_UNCOMPRESSED: usize = 64 * 1024 * 1024;
pub const MAX_BDPACK_TOTAL_UNCOMPRESSED: usize = 128 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BdpackManifest {
    pub format_version: u32,
    pub pack_id: String,
    pub kind: String,
    pub target_protocol: u32,
    pub created_utc: String,
    pub size_bytes: u64,
    pub sha256_entries: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BdpackInspection {
    pub valid: bool,
    pub error: Option<String>,
    pub pack_id: String,
    pub format_version: u32,
    pub kind: String,
    pub target_protocol: u32,
    pub size_bytes: u64,
    pub entry_count: usize,
    pub global_sha256: String,
    pub sha256_verified: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledBdpackInfo {
    pub pack_id: String,
    pub kind: String,
    pub format_version: u32,
    pub target_protocol: u32,
    pub size_bytes: u64,
    pub global_sha256: String,
    pub active: bool,
    pub installed_path: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct ActiveBdpacksFile {
    #[serde(default)]
    pub active_pack_ids: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ActiveWorldPackRegistry {
    pub active_pack_ids: Vec<String>,
    pub item_registry_bytes: Option<Vec<u8>>,
    pub biome_definitions_bytes: Option<Vec<u8>>,
    pub entity_identifiers_bytes: Option<Vec<u8>>,
    pub block_catalog_json: Option<Vec<u8>>,
    pub recipes_json: Option<Vec<u8>>,
}

static ACTIVE_BDPACK_REGISTRY: OnceLock<RwLock<ActiveWorldPackRegistry>> = OnceLock::new();

fn registry_lock() -> &'static RwLock<ActiveWorldPackRegistry> {
    ACTIVE_BDPACK_REGISTRY.get_or_init(|| RwLock::new(ActiveWorldPackRegistry::default()))
}

pub fn active_item_registry_bytes() -> Option<Vec<u8>> {
    registry_lock()
        .read()
        .ok()
        .and_then(|g| g.item_registry_bytes.clone())
}

pub fn active_biome_definitions_bytes() -> Option<Vec<u8>> {
    registry_lock()
        .read()
        .ok()
        .and_then(|g| g.biome_definitions_bytes.clone())
}

pub fn active_entity_identifiers_bytes() -> Option<Vec<u8>> {
    registry_lock()
        .read()
        .ok()
        .and_then(|g| g.entity_identifiers_bytes.clone())
}

pub fn active_bdpack_ids() -> Vec<String> {
    registry_lock()
        .read()
        .ok()
        .map(|g| g.active_pack_ids.clone())
        .unwrap_or_default()
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    let dig = h.finalize();
    let mut out = String::with_capacity(64);
    for b in dig {
        out.push_str(&format!("{:02x}", b));
    }
    out
}

pub fn validate_pack_id(id: &str) -> Result<(), String> {
    let trimmed = id.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return Err("pack_id vacío o excede 64 caracteres".to_string());
    }
    if trimmed == "." || trimmed == ".." || trimmed.contains("..") {
        return Err("pack_id inválido (..)".to_string());
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-')
    {
        return Err("pack_id solo permite [a-zA-Z0-9._-]".to_string());
    }
    Ok(())
}

pub fn validate_entry_rel_path(raw: &str) -> Result<String, String> {
    if raw.is_empty() || raw.contains('\0') || raw.contains('\\') || raw.contains(':') {
        return Err(format!("Ruta ZIP inválida: '{}'", raw));
    }
    let clean = raw.trim_end_matches('/');
    if clean.is_empty() || clean.starts_with('/') {
        return Err(format!("Ruta ZIP absoluta no permitida: '{}'", raw));
    }
    let parts: Vec<&str> = clean.split('/').collect();
    for part in &parts {
        if part.is_empty() || *part == "." || *part == ".." {
            return Err(format!("Path traversal detectado en ZIP: '{}'", raw));
        }
    }
    Ok(parts.join("/"))
}

fn validate_kind(kind: &str) -> Result<(), String> {
    match kind {
        "world_core" | "world_assets" | "world_bundle" => Ok(()),
        other => Err(format!("kind .bdpack inválido: '{}'", other)),
    }
}

fn atomic_write_bytes(dest: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("create_dir_all {:?}: {}", parent, e))?;
    }
    let tmp = dest.with_extension("bdpack.tmp");
    {
        let mut f = std::fs::File::create(&tmp).map_err(|e| format!("create {:?}: {}", tmp, e))?;
        f.write_all(bytes)
            .map_err(|e| format!("write {:?}: {}", tmp, e))?;
        f.sync_all().map_err(|e| format!("sync {:?}: {}", tmp, e))?;
    }
    std::fs::rename(&tmp, dest).map_err(|e| format!("rename {:?}->{:?}: {}", tmp, dest, e))
}

fn build_zip_bytes(entries: &BTreeMap<String, Vec<u8>>) -> Result<Vec<u8>, String> {
    if entries.len() > MAX_BDPACK_ENTRIES {
        return Err("Excede MAX_BDPACK_ENTRIES".to_string());
    }
    let mut archive: Vec<u8> = Vec::with_capacity(64 * 1024);
    let mut cd_entries: Vec<(Vec<u8>, u32, u32, u32, u32)> = Vec::new();
    let mut total_uncompressed = 0usize;

    for (rel_raw, raw) in entries {
        let rel = validate_entry_rel_path(rel_raw)?;
        if raw.len() > MAX_BDPACK_ENTRY_UNCOMPRESSED {
            return Err(format!("Entrada '{}' excede 64 MiB", rel));
        }
        total_uncompressed = total_uncompressed
            .checked_add(raw.len())
            .filter(|&t| t <= MAX_BDPACK_TOTAL_UNCOMPRESSED)
            .ok_or_else(|| "Tamaño total sin comprimir excede 128 MiB".to_string())?;

        let mut hasher = Crc32Hasher::new();
        hasher.update(raw);
        let crc = hasher.finalize();

        let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
        enc.write_all(raw)
            .map_err(|e| format!("deflate write '{}': {}", rel, e))?;
        let compressed = enc
            .finish()
            .map_err(|e| format!("deflate finish '{}': {}", rel, e))?;

        let local_offset =
            u32::try_from(archive.len()).map_err(|_| "Archivo .bdpack excede 4 GiB".to_string())?;
        let comp_len = u32::try_from(compressed.len())
            .map_err(|_| "Entrada comprimida excede u32".to_string())?;
        let raw_len =
            u32::try_from(raw.len()).map_err(|_| "Entrada sin comprimir excede u32".to_string())?;
        let name_bytes = rel.as_bytes();
        let name_len =
            u16::try_from(name_bytes.len()).map_err(|_| "Nombre de entrada > u16".to_string())?;

        archive.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        archive.extend_from_slice(&20u16.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes());
        archive.extend_from_slice(&8u16.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes());
        archive.extend_from_slice(&crc.to_le_bytes());
        archive.extend_from_slice(&comp_len.to_le_bytes());
        archive.extend_from_slice(&raw_len.to_le_bytes());
        archive.extend_from_slice(&name_len.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes());
        archive.extend_from_slice(name_bytes);
        archive.extend_from_slice(&compressed);

        cd_entries.push((name_bytes.to_vec(), crc, comp_len, raw_len, local_offset));
    }

    let cd_offset = u32::try_from(archive.len())
        .map_err(|_| "Central Directory offset excede u32".to_string())?;
    for (name_bytes, crc, comp_len, raw_len, local_offset) in &cd_entries {
        let name_len = name_bytes.len() as u16;
        archive.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        archive.extend_from_slice(&0x031eu16.to_le_bytes());
        archive.extend_from_slice(&20u16.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes());
        archive.extend_from_slice(&8u16.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes());
        archive.extend_from_slice(&crc.to_le_bytes());
        archive.extend_from_slice(&comp_len.to_le_bytes());
        archive.extend_from_slice(&raw_len.to_le_bytes());
        archive.extend_from_slice(&name_len.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes());
        archive.extend_from_slice(&(0o100_644u32 << 16).to_le_bytes());
        archive.extend_from_slice(&local_offset.to_le_bytes());
        archive.extend_from_slice(name_bytes);
    }
    let cd_size = u32::try_from(archive.len() - cd_offset as usize)
        .map_err(|_| "Central Directory size excede u32".to_string())?;
    let count_u16 =
        u16::try_from(cd_entries.len()).map_err(|_| "Cantidad de entradas > u16".to_string())?;

    archive.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    archive.extend_from_slice(&0u16.to_le_bytes());
    archive.extend_from_slice(&0u16.to_le_bytes());
    archive.extend_from_slice(&count_u16.to_le_bytes());
    archive.extend_from_slice(&count_u16.to_le_bytes());
    archive.extend_from_slice(&cd_size.to_le_bytes());
    archive.extend_from_slice(&cd_offset.to_le_bytes());
    archive.extend_from_slice(&0u16.to_le_bytes());

    if archive.len() > MAX_BDPACK_FILE_BYTES {
        return Err("Archivo .bdpack excede 128 MiB".to_string());
    }
    Ok(archive)
}

fn read_zip_entries(src_path: &Path) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let meta = std::fs::symlink_metadata(src_path)
        .map_err(|e| format!("Leyendo metadata {:?}: {}", src_path, e))?;
    if meta.file_type().is_symlink() {
        return Err("El .bdpack origen no puede ser symlink".to_string());
    }
    if meta.len() > MAX_BDPACK_FILE_BYTES as u64 {
        return Err("El .bdpack excede 128 MiB".to_string());
    }
    let data = std::fs::read(src_path).map_err(|e| format!("Leyendo {:?}: {}", src_path, e))?;
    if data.len() > MAX_BDPACK_FILE_BYTES {
        return Err("El .bdpack excede 128 MiB".to_string());
    }

    let search_start = data.len().saturating_sub(65_557);
    let eocd_pos = (search_start..=data.len().saturating_sub(22))
        .rev()
        .find(|&i| data.get(i..i + 4) == Some(&0x0605_4b50u32.to_le_bytes()))
        .ok_or_else(|| "EOCD ZIP no encontrado en .bdpack".to_string())?;

    let entry_count = usize::from(u16::from_le_bytes([
        data[eocd_pos + 10],
        data[eocd_pos + 11],
    ]));
    if entry_count > MAX_BDPACK_ENTRIES {
        return Err("El .bdpack excede MAX_BDPACK_ENTRIES".to_string());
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

    let mut pos = cd_offset;
    let mut cumulative_out = 0usize;
    let mut out_entries = BTreeMap::new();

    for _ in 0..entry_count {
        if pos + 46 > cd_end || data.get(pos..pos + 4) != Some(&0x0201_4b50u32.to_le_bytes()) {
            return Err("Entrada Central Directory inválida en .bdpack".to_string());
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
        let next_pos = name_start + name_len + extra_len + comment_len;
        if next_pos > cd_end {
            return Err("Cabecera Central Directory truncada".to_string());
        }
        let raw_name = std::str::from_utf8(&data[name_start..name_start + name_len])
            .map_err(|_| "Nombre de archivo no UTF-8 en .bdpack".to_string())?;
        pos = next_pos;

        let mode = (ext_attrs >> 16) & 0o170_000;
        if mode == 0o120_000 {
            return Err(format!("Symlink ZIP no permitido: {}", raw_name));
        }
        if raw_name.ends_with('/') {
            let _ = validate_entry_rel_path(raw_name)?;
            continue;
        }
        let rel = validate_entry_rel_path(raw_name)?;

        if uncomp_size > MAX_BDPACK_ENTRY_UNCOMPRESSED {
            return Err(format!("Entrada '{}' excede 64 MiB", rel));
        }
        if local_offset + 30 > data.len()
            || data.get(local_offset..local_offset + 4) != Some(&0x0403_4b50u32.to_le_bytes())
        {
            return Err(format!("Local File Header inválido para '{}'", rel));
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
            .ok_or_else(|| format!("Payload fuera de límites para '{}'", rel))?;
        let compressed = &data[payload_start..payload_end];

        let mut payload = Vec::new();
        match method {
            0 => {
                if compressed.len() > MAX_BDPACK_ENTRY_UNCOMPRESSED {
                    return Err(format!("Zip bomb / stored overflow en '{}'", rel));
                }
                payload.extend_from_slice(compressed);
            }
            8 => {
                let mut dec = DeflateDecoder::new(compressed)
                    .take((MAX_BDPACK_ENTRY_UNCOMPRESSED as u64).saturating_add(1));
                dec.read_to_end(&mut payload)
                    .map_err(|e| format!("Error inflate '{}': {}", rel, e))?;
                if payload.len() > MAX_BDPACK_ENTRY_UNCOMPRESSED {
                    return Err(format!("Zip bomb detectado en '{}'", rel));
                }
            }
            other => {
                return Err(format!(
                    "Método ZIP no soportado ({}) para '{}'",
                    other, rel
                ));
            }
        }
        if payload.len() != uncomp_size {
            return Err(format!("Tamaño real != cabecera en '{}'", rel));
        }
        let mut crc_h = Crc32Hasher::new();
        crc_h.update(&payload);
        if crc_h.finalize() != expected_crc {
            return Err(format!("CRC32 inválido en '{}'", rel));
        }
        cumulative_out = cumulative_out
            .checked_add(payload.len())
            .filter(|&t| t <= MAX_BDPACK_TOTAL_UNCOMPRESSED)
            .ok_or_else(|| "Cuota total de descompresión (128 MiB) excedida".to_string())?;
        out_entries.insert(rel, payload);
    }

    Ok(out_entries)
}

/// Construye y firma un archivo `.bdpack` v1 atómicamente a partir de sus entradas payload.
pub fn write_bdpack_v1(
    out_path: &Path,
    pack_id: &str,
    kind: &str,
    payload_entries: &BTreeMap<String, Vec<u8>>,
) -> Result<BdpackInspection, String> {
    validate_pack_id(pack_id)?;
    validate_kind(kind)?;

    let mut sha256_entries = BTreeMap::new();
    let mut total_payload_bytes = 0_u64;
    let mut archive_entries = BTreeMap::new();

    for (raw_rel, bytes) in payload_entries {
        let rel = validate_entry_rel_path(raw_rel)?;
        if rel == "manifest.json" || rel == "integrity.sha256" {
            return Err(format!(
                "Entrada reservada no puede incluirse manualmente: {}",
                rel
            ));
        }
        total_payload_bytes = total_payload_bytes.saturating_add(bytes.len() as u64);
        sha256_entries.insert(rel.clone(), sha256_hex(bytes));
        archive_entries.insert(rel, bytes.clone());
    }

    let manifest = BdpackManifest {
        format_version: BDPACK_FORMAT_VERSION,
        pack_id: pack_id.trim().to_string(),
        kind: kind.to_string(),
        target_protocol: BDPACK_TARGET_PROTOCOL,
        created_utc: format!(
            "{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0)
        ),
        size_bytes: total_payload_bytes,
        sha256_entries,
    };
    let manifest_bytes = serde_json::to_vec_pretty(&manifest)
        .map_err(|e| format!("serializing manifest.json: {}", e))?;
    let global_sha = sha256_hex(&manifest_bytes);

    archive_entries.insert("manifest.json".to_string(), manifest_bytes);
    archive_entries.insert("integrity.sha256".to_string(), global_sha.into_bytes());

    let zip_bytes = build_zip_bytes(&archive_entries)?;
    atomic_write_bytes(out_path, &zip_bytes)?;
    Ok(inspect_bdpack_plan(out_path))
}

fn validate_entries_map(
    entries: &BTreeMap<String, Vec<u8>>,
) -> Result<(BdpackManifest, String), String> {
    let manifest_raw = entries
        .get("manifest.json")
        .ok_or_else(|| "Falta manifest.json en .bdpack".to_string())?;
    let integrity_raw = entries
        .get("integrity.sha256")
        .ok_or_else(|| "Falta integrity.sha256 en .bdpack".to_string())?;

    let expected_global = std::str::from_utf8(integrity_raw)
        .map_err(|_| "integrity.sha256 no es UTF-8".to_string())?
        .trim()
        .to_ascii_lowercase();
    let actual_global = sha256_hex(manifest_raw);
    if expected_global != actual_global {
        return Err(format!(
            "SHA-256 global inválido (esperado {}, real {})",
            expected_global, actual_global
        ));
    }

    let manifest: BdpackManifest = serde_json::from_slice(manifest_raw)
        .map_err(|e| format!("manifest.json inválido: {}", e))?;
    if manifest.format_version != BDPACK_FORMAT_VERSION {
        return Err(format!(
            "format_version={} no soportado (esperado {})",
            manifest.format_version, BDPACK_FORMAT_VERSION
        ));
    }
    if manifest.target_protocol != BDPACK_TARGET_PROTOCOL {
        return Err(format!(
            "Protocolo incompatible ({} != {})",
            manifest.target_protocol, BDPACK_TARGET_PROTOCOL
        ));
    }
    validate_pack_id(&manifest.pack_id)?;
    validate_kind(&manifest.kind)?;

    for (rel, expected_hash) in &manifest.sha256_entries {
        let rel_clean = validate_entry_rel_path(rel)?;
        let bytes = entries
            .get(&rel_clean)
            .ok_or_else(|| format!("Entrada declarada faltante: {}", rel_clean))?;
        let got = sha256_hex(bytes);
        if got != expected_hash.trim().to_ascii_lowercase() {
            return Err(format!("Checksum SHA-256 corrupto en '{}'", rel_clean));
        }
    }

    Ok((manifest, actual_global))
}

/// Inspecciona herméticamente un `.bdpack` v1 sin escribir nada en disco (fail-closed).
pub fn inspect_bdpack_plan(src_path: &Path) -> BdpackInspection {
    let fail = |msg: String| BdpackInspection {
        valid: false,
        error: Some(msg),
        pack_id: String::new(),
        format_version: 0,
        kind: String::new(),
        target_protocol: 0,
        size_bytes: 0,
        entry_count: 0,
        global_sha256: String::new(),
        sha256_verified: false,
    };

    let entries = match read_zip_entries(src_path) {
        Ok(e) => e,
        Err(e) => return fail(e),
    };
    let (manifest, global_sha) = match validate_entries_map(&entries) {
        Ok(m) => m,
        Err(e) => return fail(e),
    };

    BdpackInspection {
        valid: true,
        error: None,
        pack_id: manifest.pack_id,
        format_version: manifest.format_version,
        kind: manifest.kind,
        target_protocol: manifest.target_protocol,
        size_bytes: manifest.size_bytes,
        entry_count: entries.len(),
        global_sha256: global_sha,
        sha256_verified: true,
    }
}

fn bdpacks_root(engine_dir: &Path) -> PathBuf {
    engine_dir.join("bdpacks")
}

fn active_bdpacks_path(engine_dir: &Path) -> PathBuf {
    bdpacks_root(engine_dir).join("active_bdpacks.json")
}

fn load_active_file(engine_dir: &Path) -> ActiveBdpacksFile {
    let path = active_bdpacks_path(engine_dir);
    std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice::<ActiveBdpacksFile>(&b).ok())
        .unwrap_or_default()
}

fn save_active_file(engine_dir: &Path, data: &ActiveBdpacksFile) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(data)
        .map_err(|e| format!("serializing active_bdpacks.json: {}", e))?;
    atomic_write_bytes(&active_bdpacks_path(engine_dir), &bytes)
}

/// Importa y valida atómicamente un `.bdpack` a `<engine_dir>/bdpacks/<pack_id>/`.
pub fn import_and_activate_bdpack(
    src_path: &Path,
    engine_dir: &Path,
    auto_activate: bool,
) -> Result<InstalledBdpackInfo, String> {
    let entries = read_zip_entries(src_path)?;
    let (manifest, global_sha) = validate_entries_map(&entries)?;
    // B-06: validar los blueprints ANTES de tocar el destino: si fallan, no queda nada a medias.
    let bundled_blueprints = collect_bundled_blueprints(&entries)?;
    let root = bdpacks_root(engine_dir);
    std::fs::create_dir_all(&root).map_err(|e| format!("create_dir_all {:?}: {}", root, e))?;

    let final_dir = root.join(&manifest.pack_id);
    let tmp_dir = root.join(format!("{}.importing", manifest.pack_id));
    if tmp_dir.exists() {
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
    std::fs::create_dir_all(&tmp_dir)
        .map_err(|e| format!("create_dir_all {:?}: {}", tmp_dir, e))?;

    for (rel, bytes) in &entries {
        let clean = validate_entry_rel_path(rel)?;
        let out_file = tmp_dir.join(&clean);
        atomic_write_bytes(&out_file, bytes)?;
    }

    if final_dir.exists() {
        std::fs::remove_dir_all(&final_dir)
            .map_err(|e| format!("removing old {:?}: {}", final_dir, e))?;
    }
    std::fs::rename(&tmp_dir, &final_dir)
        .map_err(|e| format!("rename {:?}->{:?}: {}", tmp_dir, final_dir, e))?;

    if let Err(err) = install_bundled_blueprints(engine_dir, &bundled_blueprints) {
        // Rollback: el pack no debe quedar instalado si sus blueprints fallan.
        let _ = std::fs::remove_dir_all(&final_dir);
        return Err(err);
    }

    let mut active_file = load_active_file(engine_dir);
    if auto_activate {
        if !active_file.active_pack_ids.contains(&manifest.pack_id) {
            active_file.active_pack_ids.push(manifest.pack_id.clone());
        }
        save_active_file(engine_dir, &active_file)?;
        let _ = reload_active_bdpacks(engine_dir)?;
    }

    let is_active = active_file.active_pack_ids.contains(&manifest.pack_id);
    Ok(InstalledBdpackInfo {
        pack_id: manifest.pack_id,
        kind: manifest.kind,
        format_version: manifest.format_version,
        target_protocol: manifest.target_protocol,
        size_bytes: manifest.size_bytes,
        global_sha256: global_sha,
        active: is_active,
        installed_path: final_dir.display().to_string(),
    })
}

/// B-06: valida nombre, UTF-8 y esquema de cada blueprint sin escribir nada.
fn collect_bundled_blueprints(
    entries: &BTreeMap<String, Vec<u8>>,
) -> Result<Vec<(String, String)>, String> {
    let mut collected = Vec::new();
    for (rel, raw_bytes) in entries {
        let clean = validate_entry_rel_path(rel)?;
        let Some(fname) = clean.strip_prefix("blueprints/") else {
            continue;
        };
        if fname.contains('/') || !fname.ends_with(".bdworld.json") {
            continue;
        }
        let valid_name = crate::json_packs::validate_pack_filename(fname)?;
        let content = std::str::from_utf8(raw_bytes)
            .map_err(|_| format!("Blueprint '{}' no es UTF-8 válido", clean))?;
        crate::json_packs::validate_pack_schema("worlds", content)
            .map_err(|err| format!("Blueprint '{}' inválido: {}", clean, err))?;
        collected.push((valid_name, content.to_string()));
    }
    Ok(collected)
}

/// B-06: instala los blueprints ya validados (idempotente, no sobrescribe recetas locales).
fn install_bundled_blueprints(
    engine_dir: &Path,
    blueprints: &[(String, String)],
) -> Result<(), String> {
    if blueprints.is_empty() {
        return Ok(());
    }
    let engine_str = engine_dir.to_string_lossy();
    crate::json_packs::ensure_default_packs(&engine_str)?;
    let worlds_dir = engine_dir.join("packs").join("worlds");
    std::fs::create_dir_all(&worlds_dir)
        .map_err(|e| format!("create_dir_all {:?}: {}", worlds_dir, e))?;

    let mut installed = Vec::new();
    for (name, content) in blueprints {
        let dest = worlds_dir.join(name);
        if dest.exists() {
            log::info!(
                "[bdpack] Omitiendo blueprint '{}' porque ya existe una receta local en packs/worlds/",
                name
            );
            continue;
        }
        atomic_write_bytes(&dest, content.as_bytes())?;
        installed.push(name.clone());
    }
    log::info!(
        "[bdpack] {} blueprints instalados: {}",
        installed.len(),
        if installed.is_empty() {
            "(ninguno nuevo)".to_string()
        } else {
            installed.join(", ")
        }
    );
    Ok(())
}

pub fn list_installed_bdpacks(engine_dir: &Path) -> Vec<InstalledBdpackInfo> {
    let root = bdpacks_root(engine_dir);
    let Ok(rd) = std::fs::read_dir(&root) else {
        return Vec::new();
    };
    let active_ids: HashSet<String> = load_active_file(engine_dir)
        .active_pack_ids
        .into_iter()
        .collect();
    let mut out = Vec::new();
    for entry in rd.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let manifest_path = path.join("manifest.json");
        let integrity_path = path.join("integrity.sha256");
        let (Ok(m_bytes), Ok(i_bytes)) = (
            std::fs::read(&manifest_path),
            std::fs::read_to_string(&integrity_path),
        ) else {
            continue;
        };
        if sha256_hex(&m_bytes) != i_bytes.trim().to_ascii_lowercase() {
            continue;
        }
        let Ok(manifest) = serde_json::from_slice::<BdpackManifest>(&m_bytes) else {
            continue;
        };
        let active = active_ids.contains(&manifest.pack_id);
        out.push(InstalledBdpackInfo {
            pack_id: manifest.pack_id,
            kind: manifest.kind,
            format_version: manifest.format_version,
            target_protocol: manifest.target_protocol,
            size_bytes: manifest.size_bytes,
            global_sha256: i_bytes.trim().to_ascii_lowercase(),
            active,
            installed_path: path.display().to_string(),
        });
    }
    out.sort_by(|a, b| a.pack_id.cmp(&b.pack_id));
    out
}

pub fn set_bdpack_active(engine_dir: &Path, pack_id: &str, active: bool) -> Result<bool, String> {
    validate_pack_id(pack_id)?;
    let pack_dir = bdpacks_root(engine_dir).join(pack_id);
    if active && !pack_dir.join("manifest.json").is_file() {
        return Err(format!("Paquete '{}' no instalado", pack_id));
    }
    let mut active_file = load_active_file(engine_dir);
    active_file.active_pack_ids.retain(|id| id != pack_id);
    if active {
        active_file.active_pack_ids.push(pack_id.to_string());
    }
    save_active_file(engine_dir, &active_file)?;
    let _ = reload_active_bdpacks(engine_dir)?;
    Ok(active)
}

pub fn build_registry_from_engine_dir(engine_dir: &Path) -> ActiveWorldPackRegistry {
    let active_file = load_active_file(engine_dir);
    let root = bdpacks_root(engine_dir);
    let mut loaded = ActiveWorldPackRegistry::default();

    for pack_id in &active_file.active_pack_ids {
        if validate_pack_id(pack_id).is_err() {
            continue;
        }
        let pdir = root.join(pack_id);
        let Ok(m_bytes) = std::fs::read(pdir.join("manifest.json")) else {
            continue;
        };
        let Ok(i_str) = std::fs::read_to_string(pdir.join("integrity.sha256")) else {
            continue;
        };
        if sha256_hex(&m_bytes) != i_str.trim().to_ascii_lowercase() {
            continue;
        }
        let Ok(manifest) = serde_json::from_slice::<BdpackManifest>(&m_bytes) else {
            continue;
        };
        if manifest.target_protocol != BDPACK_TARGET_PROTOCOL {
            continue;
        }
        let verify_read = |rel: &str| -> Option<Vec<u8>> {
            let expected = manifest.sha256_entries.get(rel)?;
            let bytes = std::fs::read(pdir.join(rel)).ok()?;
            if sha256_hex(&bytes) == expected.trim().to_ascii_lowercase() {
                Some(bytes)
            } else {
                None
            }
        };

        if let Some(b) = verify_read("registries/item_registry.bin.z") {
            if b.starts_with(&[0xa2, 0x01]) {
                loaded.item_registry_bytes = Some(b);
            }
        }
        if let Some(b) = verify_read("registries/biome_definitions.bin.z") {
            if b.starts_with(&[0x7a]) {
                loaded.biome_definitions_bytes = Some(b);
            }
        }
        if let Some(b) = verify_read("registries/entity_identifiers.bin.z") {
            if b.starts_with(&[0x77]) {
                loaded.entity_identifiers_bytes = Some(b);
            }
        }
        if let Some(b) = verify_read("registries/block_catalog.json.z") {
            loaded.block_catalog_json = Some(b);
        }
        if let Some(b) = verify_read("registries/recipes.json.z") {
            loaded.recipes_json = Some(b);
        }
        loaded.active_pack_ids.push(pack_id.clone());
    }
    loaded
}

pub fn reload_active_bdpacks(engine_dir: &Path) -> Result<usize, String> {
    let loaded = build_registry_from_engine_dir(engine_dir);
    let count = loaded.active_pack_ids.len();
    if let Ok(mut guard) = registry_lock().write() {
        *guard = loaded;
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "bdr_bdpack_test_{}_{}",
            name,
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(1)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        dir
    }

    #[test]
    fn bdpack_build_inspect_import_activate_and_toggle() {
        let dir = temp_dir("roundtrip");
        let bdpack_file = dir.join("core_26_60.bdpack");
        let engine_dir = dir.join("engine");

        let mut entries = BTreeMap::new();
        entries.insert(
            "registries/item_registry.bin.z".to_string(),
            vec![0xa2, 0x01, 0x00],
        );
        entries.insert(
            "registries/biome_definitions.bin.z".to_string(),
            vec![0x7a, 0x00, 0x00],
        );
        entries.insert(
            "registries/entity_identifiers.bin.z".to_string(),
            vec![0x77, 0x0a, 0x00],
        );

        let ins = write_bdpack_v1(&bdpack_file, "vanilla_core_26_60", "world_core", &entries)
            .expect("write bdpack");
        assert!(ins.valid);
        assert!(ins.sha256_verified);
        assert_eq!(ins.target_protocol, 2225);

        let imported =
            import_and_activate_bdpack(&bdpack_file, &engine_dir, false).expect("import bdpack");
        assert!(!imported.active);
        let reg0 = build_registry_from_engine_dir(&engine_dir);
        assert!(reg0.item_registry_bytes.is_none());

        // Usar active_bdpacks.json directamente sin contaminar el singleton global durante tests en paralelo
        save_active_file(
            &engine_dir,
            &ActiveBdpacksFile {
                active_pack_ids: vec!["vanilla_core_26_60".to_string()],
            },
        )
        .expect("activate local");
        let reg1 = build_registry_from_engine_dir(&engine_dir);
        assert_eq!(
            reg1.item_registry_bytes.as_deref(),
            Some(&[0xa2, 0x01, 0x00][..])
        );
        assert_eq!(
            reg1.biome_definitions_bytes.as_deref(),
            Some(&[0x7a, 0x00, 0x00][..])
        );
        assert_eq!(
            reg1.entity_identifiers_bytes.as_deref(),
            Some(&[0x77, 0x0a, 0x00][..])
        );
        assert_eq!(list_installed_bdpacks(&engine_dir).len(), 1);

        save_active_file(&engine_dir, &ActiveBdpacksFile::default()).expect("deactivate local");
        let reg2 = build_registry_from_engine_dir(&engine_dir);
        assert!(reg2.item_registry_bytes.is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bdpack_rejects_traversal_bad_sha_and_wrong_protocol_fail_closed() {
        let dir = temp_dir("failclosed");

        // 1. Path traversal in write_bdpack_v1
        let mut evil = BTreeMap::new();
        evil.insert("../escape.bin".to_string(), b"bad".to_vec());
        assert!(write_bdpack_v1(&dir.join("evil.bdpack"), "evil", "world_core", &evil).is_err());

        // 2. Tampered integrity hash
        let tampered = dir.join("tampered.bdpack");
        let m = BdpackManifest {
            format_version: 1,
            pack_id: "tampered".to_string(),
            kind: "world_core".to_string(),
            target_protocol: 2225,
            created_utc: "0".to_string(),
            size_bytes: 3,
            sha256_entries: BTreeMap::new(),
        };
        let mut zip_map = BTreeMap::new();
        zip_map.insert("manifest.json".to_string(), serde_json::to_vec(&m).unwrap());
        zip_map.insert("integrity.sha256".to_string(), b"0000bad".to_vec());
        let raw_zip = build_zip_bytes(&zip_map).unwrap();
        std::fs::write(&tampered, raw_zip).unwrap();

        let ins = inspect_bdpack_plan(&tampered);
        assert!(!ins.valid);
        assert!(import_and_activate_bdpack(&tampered, &dir.join("eng"), true).is_err());

        // 3. Incompatible protocol
        let wrong_proto = dir.join("wrong_proto.bdpack");
        let m2 = BdpackManifest {
            format_version: 1,
            pack_id: "old_proto".to_string(),
            kind: "world_core".to_string(),
            target_protocol: 800,
            created_utc: "0".to_string(),
            size_bytes: 0,
            sha256_entries: BTreeMap::new(),
        };
        let m2_bytes = serde_json::to_vec(&m2).unwrap();
        let mut zip_map2 = BTreeMap::new();
        zip_map2.insert(
            "integrity.sha256".to_string(),
            sha256_hex(&m2_bytes).into_bytes(),
        );
        zip_map2.insert("manifest.json".to_string(), m2_bytes);
        std::fs::write(&wrong_proto, build_zip_bytes(&zip_map2).unwrap()).unwrap();
        let ins2 = inspect_bdpack_plan(&wrong_proto);
        assert!(!ins2.valid);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bdpack_extracts_bundled_bdworld_json_without_overwriting_local_edits() {
        let dir = temp_dir("bundled_bp");
        let bdpack_file = dir.join("combo_sky.bdpack");
        let engine_dir = dir.join("engine");

        let sky_bp = crate::json_packs::WorldBlueprint {
            id: "community_sky".to_string(),
            name: "Community Skyblock".to_string(),
            terrain: crate::json_packs::TerrainBlueprint {
                preset: crate::json_packs::WorldPreset::VoidSkyblock,
                ..Default::default()
            },
            ..Default::default()
        };
        let sky_json = serde_json::to_vec_pretty(&sky_bp).unwrap();

        let mut entries = BTreeMap::new();
        entries.insert(
            "registries/item_registry.bin.z".to_string(),
            vec![0xa2, 0x01, 0x00],
        );
        entries.insert(
            "blueprints/community_sky.bdworld.json".to_string(),
            sky_json,
        );

        let ins = write_bdpack_v1(&bdpack_file, "combo_sky", "world_bundle", &entries)
            .expect("write combo");
        assert!(ins.valid);

        let info =
            import_and_activate_bdpack(&bdpack_file, &engine_dir, false).expect("import combo");
        assert_eq!(info.pack_id, "combo_sky");

        let installed_bp = engine_dir
            .join("packs")
            .join("worlds")
            .join("community_sky.bdworld.json");
        assert!(installed_bp.is_file());

        // Editar receta local y reimportar: NO debe sobrescribir la edición local
        let custom_edited = crate::json_packs::WorldBlueprint {
            name: "Edición Local Protegida".to_string(),
            ..sky_bp
        };
        std::fs::write(
            &installed_bp,
            serde_json::to_string_pretty(&custom_edited).unwrap(),
        )
        .unwrap();
        let _ = import_and_activate_bdpack(&bdpack_file, &engine_dir, false).expect("reimport");
        let after: crate::json_packs::WorldBlueprint =
            serde_json::from_str(&std::fs::read_to_string(&installed_bp).unwrap()).unwrap();
        assert_eq!(after.name, "Edición Local Protegida");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bdpack_invalid_blueprint_does_not_leave_half_installed_pack() {
        let dir = temp_dir("bp_atomic");
        let engine_dir = dir.join("engine");
        let bdpack_file = dir.join("bad_blueprint.bdpack");

        let mut entries = BTreeMap::new();
        entries.insert(
            "registries/item_registry.bin.z".to_string(),
            vec![0xa2, 0x01, 0x00],
        );
        entries.insert(
            "blueprints/evil.bdworld.json".to_string(),
            b"{ no es json valido".to_vec(),
        );
        let inspection =
            write_bdpack_v1(&bdpack_file, "bad_bp", "world_bundle", &entries).expect("write");
        assert!(inspection.valid);

        let result = import_and_activate_bdpack(&bdpack_file, &engine_dir, true);
        assert!(
            result.is_err(),
            "el blueprint invalido debe abortar la importacion"
        );
        assert!(!engine_dir.join("bdpacks").join("bad_bp").exists());
        assert!(!engine_dir
            .join("packs")
            .join("worlds")
            .join("evil.bdworld.json")
            .exists());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
