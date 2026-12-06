use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AssetPackStatus {
    NotInstalled,
    Installed,
    HashMismatch,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OptionalAssetManifest {
    pub pack_id: String,
    pub display_name: String,
    pub category: String,
    pub estimated_size_mb: u32,
    pub license: String,
    pub expected_sha256: String,
    pub download_url: Option<String>,
    pub status: AssetPackStatus,
}

/// Catálogo ligero embebido: 0 audios/texturas pesadas dentro del APK; todo bajo demanda.
pub fn embedded_optional_manifests() -> Vec<OptionalAssetManifest> {
    vec![
        OptionalAssetManifest {
            pack_id: "audio_bgm_acestep_mit".to_string(),
            display_name: "BGM Atmosférico (ACE-Step 1.5 MIT)".to_string(),
            category: "audio".to_string(),
            estimated_size_mb: 38,
            license: "MIT".to_string(),
            expected_sha256: String::new(),
            download_url: None,
            status: AssetPackStatus::NotInstalled,
        },
        OptionalAssetManifest {
            pack_id: "audio_sfx_actionfx".to_string(),
            display_name: "SFX Combate ActionFX".to_string(),
            category: "audio".to_string(),
            estimated_size_mb: 14,
            license: "CC0".to_string(),
            expected_sha256: String::new(),
            download_url: None,
            status: AssetPackStatus::NotInstalled,
        },
        OptionalAssetManifest {
            pack_id: "skybox_hd_pack".to_string(),
            display_name: "Cielos HD Living Skies".to_string(),
            category: "textures".to_string(),
            estimated_size_mb: 24,
            license: "CC0".to_string(),
            expected_sha256: String::new(),
            download_url: None,
            status: AssetPackStatus::NotInstalled,
        },
    ]
}

pub fn validate_pack_id(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("pack_id vacío".to_string());
    }
    let p = Path::new(trimmed);
    let mut comps = p.components();
    match (comps.next(), comps.next()) {
        (Some(Component::Normal(s)), None) => {
            let name = s.to_string_lossy();
            if name.contains('/')
                || name.contains('\\')
                || name.contains(':')
                || name == ".."
                || name == "."
            {
                return Err(format!("pack_id inválido: {}", raw));
            }
            Ok(name.to_string())
        }
        _ => Err(format!("Path traversal prohibido en pack_id: {}", raw)),
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    h.finalize().iter().map(|b| format!("{:02x}", b)).collect()
}

pub fn installed_pack_path(exp_world_dir: &Path, pack_id: &str) -> Result<PathBuf, String> {
    let safe_id = validate_pack_id(pack_id)?;
    Ok(exp_world_dir
        .join("packs")
        .join(format!("{}.mcpack", safe_id)))
}

pub fn list_catalog_for_world(exp_world_dir: &Path) -> Vec<OptionalAssetManifest> {
    let mut items = embedded_optional_manifests();
    for item in &mut items {
        if let Ok(p) = installed_pack_path(exp_world_dir, &item.pack_id) {
            if p.is_file() {
                if item.expected_sha256.is_empty() {
                    item.status = AssetPackStatus::Installed;
                } else if let Ok(bytes) = std::fs::read(&p) {
                    if sha256_hex(&bytes).eq_ignore_ascii_case(&item.expected_sha256) {
                        item.status = AssetPackStatus::Installed;
                    } else {
                        item.status = AssetPackStatus::HashMismatch;
                    }
                }
            }
        }
    }
    items
}

pub fn register_optional_pack(
    exp_world_dir: &Path,
    pack_id: &str,
    local_src_path: &Path,
) -> Result<OptionalAssetManifest, String> {
    let safe_id = validate_pack_id(pack_id)?;
    let mut manifest = embedded_optional_manifests()
        .into_iter()
        .find(|m| m.pack_id == safe_id)
        .ok_or_else(|| format!("Pack opcional desconocido: {}", safe_id))?;

    let meta = std::fs::symlink_metadata(local_src_path)
        .map_err(|e| format!("Leyendo archivo .mcpack {:?}: {}", local_src_path, e))?;
    if meta.file_type().is_symlink() {
        return Err("El .mcpack origen no puede ser symlink".to_string());
    }
    let bytes = std::fs::read(local_src_path)
        .map_err(|e| format!("Leyendo {:?}: {}", local_src_path, e))?;
    let actual_hash = sha256_hex(&bytes);
    if !manifest.expected_sha256.is_empty()
        && !actual_hash.eq_ignore_ascii_case(&manifest.expected_sha256)
    {
        manifest.status = AssetPackStatus::HashMismatch;
        return Err(format!(
            "SHA-256 inválido para {}: esperado {}, actual {}",
            safe_id, manifest.expected_sha256, actual_hash
        ));
    }

    let dest = installed_pack_path(exp_world_dir, &safe_id)?;
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp = dest.with_extension("mcpack.tmp");
    {
        let mut f = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
        f.write_all(&bytes).map_err(|e| e.to_string())?;
        f.sync_all().map_err(|e| e.to_string())?;
    }
    std::fs::rename(&tmp, &dest).map_err(|e| e.to_string())?;
    manifest.expected_sha256 = actual_hash;
    manifest.status = AssetPackStatus::Installed;
    Ok(manifest)
}

pub fn remove_optional_pack(exp_world_dir: &Path, pack_id: &str) -> Result<bool, String> {
    let dest = installed_pack_path(exp_world_dir, pack_id)?;
    if dest.exists() {
        std::fs::remove_file(&dest).map_err(|e| e.to_string())?;
        Ok(true)
    } else {
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn optional_asset_catalog_starts_not_installed_and_installs_removes_safely() {
        let tmp =
            std::env::temp_dir().join(format!("bedrockdroid_ola37_assets_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let wdir = tmp.join("experimental_worlds/LabTest");
        std::fs::create_dir_all(&wdir).unwrap();

        // 0 auto-downloads: all start NotInstalled
        let initial = list_catalog_for_world(&wdir);
        assert_eq!(initial.len(), 3);
        assert!(initial
            .iter()
            .all(|m| m.status == AssetPackStatus::NotInstalled));

        // Anti-traversal
        assert!(validate_pack_id("../evil").is_err());

        // Import local .mcpack
        let src_mcpack = tmp.join("bgm.mcpack");
        std::fs::write(&src_mcpack, b"PK\x03\x04_dummy_mcpack_audio").unwrap();
        let installed =
            register_optional_pack(&wdir, "audio_bgm_acestep_mit", &src_mcpack).unwrap();
        assert_eq!(installed.status, AssetPackStatus::Installed);
        assert_eq!(installed.expected_sha256.len(), 64);

        let after = list_catalog_for_world(&wdir);
        assert_eq!(after[0].status, AssetPackStatus::Installed);

        // Remove to free space
        assert!(remove_optional_pack(&wdir, "audio_bgm_acestep_mit").unwrap());
        let after_rm = list_catalog_for_world(&wdir);
        assert_eq!(after_rm[0].status, AssetPackStatus::NotInstalled);

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
