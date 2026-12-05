use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const DEFAULT_MAX_BACKUPS: usize = 10;
pub const MAX_BACKUP_DECOMPRESS_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BackupEntry {
    pub filename: String,
    pub size_bytes: u64,
    pub created_epoch_secs: u64,
}

fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn sanitize_label(raw: &str) -> String {
    let clean: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if clean.is_empty() {
        "manual".to_string()
    } else {
        clean.chars().take(32).collect()
    }
}

fn collect_relative_files(base: &Path, cur: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(entries) = std::fs::read_dir(cur) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        let p = entry.path();
        if ft.is_dir() {
            collect_relative_files(base, &p, out);
        } else if ft.is_file() {
            if let Ok(rel) = p.strip_prefix(base) {
                let rel_str = rel.to_string_lossy().replace('\\', "/");
                out.push((rel_str, p));
            }
        }
    }
}

fn write_tar_entry_to<W: Write>(writer: &mut W, rel_path: &str, data: &[u8]) -> Result<(), String> {
    let name_bytes = rel_path.as_bytes();
    if name_bytes.len() > 100 {
        return Err(format!("ruta demasiado larga para tar ustar: {}", rel_path));
    }
    let mut header = [0u8; 512];
    header[..name_bytes.len()].copy_from_slice(name_bytes);
    header[100..108].copy_from_slice(b"0000644\0");
    header[108..116].copy_from_slice(b"0000000\0");
    header[116..124].copy_from_slice(b"0000000\0");
    let size_oct = format!("{:011o}\0", data.len());
    header[124..136].copy_from_slice(size_oct.as_bytes());
    let mtime_oct = format!("{:011o}\0", now_epoch_secs());
    header[136..148].copy_from_slice(mtime_oct.as_bytes());
    header[148..156].fill(b' ');
    header[156] = b'0';
    header[257..263].copy_from_slice(b"ustar\0");
    header[263..265].copy_from_slice(b"00");

    let cksum: u32 = header.iter().map(|&b| u32::from(b)).sum();
    let cksum_oct = format!("{:06o}\0 ", cksum);
    header[148..156].copy_from_slice(cksum_oct.as_bytes());

    writer
        .write_all(&header)
        .map_err(|e| format!("error escribiendo cabecera tar: {}", e))?;
    writer
        .write_all(data)
        .map_err(|e| format!("error escribiendo payload tar: {}", e))?;
    let rem = data.len() % 512;
    if rem != 0 {
        let pad = [0u8; 512];
        writer
            .write_all(&pad[..512 - rem])
            .map_err(|e| format!("error escribiendo padding tar: {}", e))?;
    }
    Ok(())
}

/// Crea un respaldo `.tar.gz` atómico haciendo streaming directo al `GzEncoder` y aplica retención máxima `max_keep`.
pub fn create_backup(
    world_dir: &Path,
    backups_dir: &Path,
    label: &str,
    max_keep: usize,
) -> Result<BackupEntry, String> {
    std::fs::create_dir_all(backups_dir)
        .map_err(|e| format!("no se pudo crear carpeta de backups: {}", e))?;

    let mut files = Vec::new();
    collect_relative_files(world_dir, world_dir, &mut files);
    files.sort_by(|a, b| a.0.cmp(&b.0));

    let ts = now_epoch_secs();
    let filename = format!("backup_{}_{}.tar.gz", ts, sanitize_label(label));
    let final_path = backups_dir.join(&filename);
    let tmp_path = backups_dir.join(format!("{}.tmp", filename));

    {
        let file = std::fs::File::create(&tmp_path)
            .map_err(|e| format!("error creando backup temporal: {}", e))?;
        let mut gz = GzEncoder::new(file, Compression::default());
        for (rel, path) in files {
            let data = std::fs::read(&path)
                .map_err(|e| format!("error leyendo {}: {}", path.display(), e))?;
            write_tar_entry_to(&mut gz, &rel, &data)?;
        }
        let eof_blocks = [0u8; 1024];
        gz.write_all(&eof_blocks)
            .map_err(|e| format!("error escribiendo fin de tar: {}", e))?;
        let file = gz
            .finish()
            .map_err(|e| format!("error finalizando gzip: {}", e))?;
        file.sync_all()
            .map_err(|e| format!("error sync_all backup: {}", e))?;
    }
    std::fs::rename(&tmp_path, &final_path)
        .map_err(|e| format!("error renombrando backup: {}", e))?;

    let size_bytes = std::fs::metadata(&final_path).map(|m| m.len()).unwrap_or(0);

    let keep = max_keep.max(1);
    let existing = list_backups(backups_dir);
    for old in existing.into_iter().skip(keep) {
        let _ = std::fs::remove_file(backups_dir.join(&old.filename));
    }

    Ok(BackupEntry {
        filename,
        size_bytes,
        created_epoch_secs: ts,
    })
}

pub fn list_backups(backups_dir: &Path) -> Vec<BackupEntry> {
    let Ok(entries) = std::fs::read_dir(backups_dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !name.ends_with(".tar.gz") {
            continue;
        }
        let meta = entry.metadata().ok();
        let size_bytes = meta.as_ref().map(|m| m.len()).unwrap_or(0);
        let created_epoch_secs = meta
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        out.push(BackupEntry {
            filename: name.to_string(),
            size_bytes,
            created_epoch_secs,
        });
    }
    out.sort_by(|a, b| {
        b.created_epoch_secs
            .cmp(&a.created_epoch_secs)
            .then_with(|| b.filename.cmp(&a.filename))
    });
    out
}

fn is_safe_relative_path(rel: &str) -> Option<PathBuf> {
    let p = Path::new(rel);
    let mut clean = PathBuf::new();
    for comp in p.components() {
        match comp {
            Component::Normal(seg) => clean.push(seg),
            Component::CurDir => {}
            _ => return None,
        }
    }
    if clean.as_os_str().is_empty() {
        None
    } else {
        Some(clean)
    }
}

/// Restaura un `.tar.gz` en streaming entrada por entrada validando rutas relativas (sin path traversal ni symlinks/hardlinks),
/// acotando descompresión a 512 MiB y aplicando carpeta staging + rename.
pub fn restore_backup(archive_path: &Path, world_dir: &Path) -> Result<usize, String> {
    let file = std::fs::File::open(archive_path)
        .map_err(|e| format!("no se pudo abrir backup {}: {}", archive_path.display(), e))?;
    let mut gz = GzDecoder::new(file);

    let staging_dir = world_dir.with_extension("restore_staging");
    let _ = std::fs::remove_dir_all(&staging_dir);
    std::fs::create_dir_all(&staging_dir)
        .map_err(|e| format!("error creando staging destino: {}", e))?;

    let mut total_read = 0u64;
    let mut restored = 0usize;
    let mut header = [0u8; 512];
    loop {
        match gz.read_exact(&mut header) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => {
                let _ = std::fs::remove_dir_all(&staging_dir);
                return Err(format!("error leyendo cabecera tar: {}", e));
            }
        }
        total_read = total_read.saturating_add(512);
        if total_read > MAX_BACKUP_DECOMPRESS_BYTES {
            let _ = std::fs::remove_dir_all(&staging_dir);
            return Err("backup excede el límite máximo de descompresión (512 MiB)".to_string());
        }
        if header.iter().all(|&b| b == 0) {
            break;
        }
        let name_end = header[..100].iter().position(|&b| b == 0).unwrap_or(100);
        let name_str = std::str::from_utf8(&header[..name_end])
            .map_err(|_| "nombre UTF-8 inválido en tar".to_string())?;
        let size_end = header[124..136]
            .iter()
            .position(|&b| b == 0 || b == b' ')
            .unwrap_or(12);
        let size_str = std::str::from_utf8(&header[124..124 + size_end])
            .map_err(|_| "tamaño inválido en tar".to_string())?;
        let size = u64::from_str_radix(size_str.trim(), 8).unwrap_or(0);
        let padded = size.div_ceil(512).saturating_mul(512);
        total_read = total_read.saturating_add(padded);
        if total_read > MAX_BACKUP_DECOMPRESS_BYTES {
            let _ = std::fs::remove_dir_all(&staging_dir);
            return Err("backup excede el límite máximo de descompresión (512 MiB)".to_string());
        }

        if header[156] == b'1' || header[156] == b'2' {
            let _ = std::fs::remove_dir_all(&staging_dir);
            return Err(format!("symlink o hardlink prohibido en tar: {}", name_str));
        }

        if header[156] == b'0' || header[156] == 0 {
            let rel = match is_safe_relative_path(name_str) {
                Some(r) => r,
                None => {
                    let _ = std::fs::remove_dir_all(&staging_dir);
                    return Err(format!("ruta insegura en tar: {}", name_str));
                }
            };
            let dest = staging_dir.join(rel);
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("error creando subcarpeta: {}", e))?;
            }
            let mut f = std::fs::File::create(&dest)
                .map_err(|e| format!("error creando archivo restaurado: {}", e))?;
            let copied = std::io::copy(&mut (&mut gz).take(size), &mut f)
                .map_err(|e| format!("error copiando stream tar: {}", e))?;
            if copied != size {
                let _ = std::fs::remove_dir_all(&staging_dir);
                return Err("archivo tar truncado en stream".to_string());
            }
            f.sync_all()
                .map_err(|e| format!("error sync_all restaurado: {}", e))?;
            let pad_rem = padded - size;
            if pad_rem > 0 {
                let mut sink = std::io::sink();
                let _ = std::io::copy(&mut (&mut gz).take(pad_rem), &mut sink);
            }
            restored += 1;
        } else if padded > 0 {
            let mut sink = std::io::sink();
            let _ = std::io::copy(&mut (&mut gz).take(padded), &mut sink);
        }
    }

    if let Some(parent) = world_dir.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let old_dir = world_dir.with_extension("restore_prev");
    let _ = std::fs::remove_dir_all(&old_dir);
    let had_prev = if world_dir.exists() {
        std::fs::rename(world_dir, &old_dir)
            .map_err(|e| format!("error moviendo mundo previo: {}", e))?;
        true
    } else {
        false
    };
    if let Err(e) = std::fs::rename(&staging_dir, world_dir) {
        if had_prev {
            let _ = std::fs::rename(&old_dir, world_dir);
        }
        return Err(format!("error activando staging restaurado: {}", e));
    }
    if had_prev {
        let _ = std::fs::remove_dir_all(&old_dir);
    }
    Ok(restored)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_tar_gz_roundtrip_and_retention_cap() {
        let base =
            std::env::temp_dir().join(format!("bedrockdroid_bak_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let wdir = base.join("world");
        let bdir = base.join("backups");
        std::fs::create_dir_all(wdir.join("players")).unwrap();
        std::fs::write(wdir.join("level.dat"), b"LEVEL_DATA").unwrap();
        std::fs::write(wdir.join("players").join("Steve.json"), b"{\"health\":20}").unwrap();

        let b1 = create_backup(&wdir, &bdir, "one", 2).unwrap();
        let b2 = create_backup(&wdir, &bdir, "two", 2).unwrap();
        let b3 = create_backup(&wdir, &bdir, "three", 2).unwrap();
        assert!(b1.size_bytes > 0 && b2.size_bytes > 0 && b3.size_bytes > 0);
        assert_eq!(list_backups(&bdir).len(), 2);

        let restore_dir = base.join("restored");
        let count = restore_backup(&bdir.join(&b3.filename), &restore_dir).unwrap();
        assert_eq!(count, 2);
        assert_eq!(
            std::fs::read(restore_dir.join("level.dat")).unwrap(),
            b"LEVEL_DATA"
        );
        assert_eq!(
            std::fs::read(restore_dir.join("players").join("Steve.json")).unwrap(),
            b"{\"health\":20}"
        );

        let _ = std::fs::remove_dir_all(&base);
    }
}
