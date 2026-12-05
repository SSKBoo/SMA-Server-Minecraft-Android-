use std::collections::HashMap;
use std::path::Path;

use serde::Deserialize;

use crate::packs::{extract_all_zip_entries_safe, resolve_safe_pack_path};

pub const MAX_FUNCTION_DEPTH: usize = 16;
pub const MAX_COMMANDS_PER_TICK: usize = 128;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FunctionRunOutcome {
    pub executed_commands: usize,
    pub truncated_by_budget: bool,
    pub hit_depth_limit: bool,
}

#[derive(Debug, Deserialize)]
struct TagFileJson {
    #[serde(default)]
    values: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct DatapackRegistry {
    pub pack_names: Vec<String>,
    pub functions: HashMap<String, Vec<String>>,
    pub load_tag: Vec<String>,
    pub tick_tag: Vec<String>,
}

impl DatapackRegistry {
    pub fn scan(base_dir: &Path) -> Self {
        let mut reg = Self::default();
        let dp_dir = base_dir.join("datapacks");
        let Ok(entries) = std::fs::read_dir(&dp_dir) else {
            return reg;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(safe) = resolve_safe_pack_path(&dp_dir, &path) else {
                continue;
            };
            if safe.is_dir() {
                if safe.join("pack.mcmeta").is_file() {
                    let name = safe
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| "datapack".to_string());
                    reg.pack_names.push(name);
                    reg.scan_folder(&safe, &safe);
                }
            } else if safe
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
            {
                let Ok(meta) = std::fs::symlink_metadata(&safe) else {
                    continue;
                };
                if meta.file_type().is_symlink()
                    || meta.len() > crate::packs::MAX_MCPACK_BYTES as u64
                {
                    continue;
                }
                if let Ok(bytes) = std::fs::read(&safe) {
                    if let Ok(zip_entries) = extract_all_zip_entries_safe(&bytes) {
                        if zip_entries.iter().any(|(n, _)| n == "pack.mcmeta") {
                            let name = safe
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_else(|| "datapack.zip".to_string());
                            reg.pack_names.push(name);
                            for (ename, ebytes) in zip_entries {
                                reg.ingest_entry(&ename, &ebytes);
                            }
                        }
                    }
                }
            }
        }
        reg
    }

    fn scan_folder(&mut self, root: &Path, dir: &Path) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                self.scan_folder(root, &path);
            } else if meta.is_file() {
                let Ok(rel) = path.strip_prefix(root) else {
                    continue;
                };
                let rel_str = rel.to_string_lossy().replace('\\', "/");
                if let Ok(bytes) = std::fs::read(&path) {
                    self.ingest_entry(&rel_str, &bytes);
                }
            }
        }
    }

    pub fn ingest_entry(&mut self, entry_path: &str, bytes: &[u8]) {
        let norm = entry_path.replace('\\', "/");
        if let Some(rest) = norm.strip_prefix("data/") {
            let mut parts = rest.splitn(3, '/');
            let (Some(ns), Some(cat), Some(sub)) = (parts.next(), parts.next(), parts.next())
            else {
                return;
            };
            if (cat == "functions" || cat == "function") && sub.ends_with(".mcfunction") {
                let fn_name = sub.trim_end_matches(".mcfunction");
                let key = format!("{}:{}", ns, fn_name);
                if let Ok(text) = std::str::from_utf8(bytes) {
                    let cmds: Vec<String> = text
                        .lines()
                        .map(str::trim)
                        .filter(|l| !l.is_empty() && !l.starts_with('#'))
                        .map(|l| {
                            if l.starts_with('/') {
                                l.to_string()
                            } else {
                                format!("/{}", l)
                            }
                        })
                        .collect();
                    self.functions.insert(key, cmds);
                }
            } else if cat == "tags" && ns == "minecraft" {
                if sub == "functions/load.json" || sub == "function/load.json" {
                    if let Ok(tag) = serde_json::from_slice::<TagFileJson>(bytes) {
                        self.load_tag.extend(tag.values);
                    }
                } else if sub == "functions/tick.json" || sub == "function/tick.json" {
                    if let Ok(tag) = serde_json::from_slice::<TagFileJson>(bytes) {
                        self.tick_tag.extend(tag.values);
                    }
                }
            }
        }
    }

    pub fn execute_function<F>(&self, ns_name: &str, dispatch: &mut F) -> FunctionRunOutcome
    where
        F: FnMut(&str),
    {
        let mut outcome = FunctionRunOutcome::default();
        self.exec_recursive(ns_name.trim_start_matches('#'), 0, dispatch, &mut outcome);
        outcome
    }

    fn exec_recursive<F>(
        &self,
        ns_name: &str,
        depth: usize,
        dispatch: &mut F,
        outcome: &mut FunctionRunOutcome,
    ) where
        F: FnMut(&str),
    {
        if depth >= MAX_FUNCTION_DEPTH {
            outcome.hit_depth_limit = true;
            return;
        }
        let Some(cmds) = self.functions.get(ns_name) else {
            return;
        };
        for cmd in cmds {
            if outcome.executed_commands >= MAX_COMMANDS_PER_TICK {
                outcome.truncated_by_budget = true;
                return;
            }
            if let Some(sub) = cmd.strip_prefix("/function ") {
                outcome.executed_commands += 1;
                let target = sub.trim();
                self.exec_recursive(target, depth + 1, dispatch, outcome);
            } else {
                dispatch(cmd);
                outcome.executed_commands += 1;
            }
        }
    }

    pub fn run_load_tag<F>(&self, dispatch: &mut F) -> FunctionRunOutcome
    where
        F: FnMut(&str),
    {
        let mut total = FunctionRunOutcome::default();
        for fn_id in &self.load_tag {
            self.exec_recursive(fn_id.trim_start_matches('#'), 0, dispatch, &mut total);
            if total.executed_commands >= MAX_COMMANDS_PER_TICK {
                total.truncated_by_budget = true;
                break;
            }
        }
        total
    }

    pub fn run_tick_tag<F>(&self, dispatch: &mut F) -> FunctionRunOutcome
    where
        F: FnMut(&str),
    {
        let mut total = FunctionRunOutcome::default();
        for fn_id in &self.tick_tag {
            self.exec_recursive(fn_id.trim_start_matches('#'), 0, dispatch, &mut total);
            if total.executed_commands >= MAX_COMMANDS_PER_TICK {
                total.truncated_by_budget = true;
                break;
            }
        }
        total
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn build_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut archive = Vec::new();
        let mut cd = Vec::new();
        for (name, data) in entries {
            let local_off = archive.len() as u32;
            let nb = name.as_bytes();
            archive.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            archive.extend_from_slice(&20u16.to_le_bytes());
            archive.extend_from_slice(&0u16.to_le_bytes());
            archive.extend_from_slice(&0u16.to_le_bytes());
            archive.extend_from_slice(&0u32.to_le_bytes());
            archive.extend_from_slice(&0u32.to_le_bytes());
            archive.extend_from_slice(&(data.len() as u32).to_le_bytes());
            archive.extend_from_slice(&(data.len() as u32).to_le_bytes());
            archive.extend_from_slice(&(nb.len() as u16).to_le_bytes());
            archive.extend_from_slice(&0u16.to_le_bytes());
            archive.extend_from_slice(nb);
            archive.extend_from_slice(data);

            cd.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            cd.extend_from_slice(&0x031eu16.to_le_bytes());
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&(data.len() as u32).to_le_bytes());
            cd.extend_from_slice(&(data.len() as u32).to_le_bytes());
            cd.extend_from_slice(&(nb.len() as u16).to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&(0o100644u32 << 16).to_le_bytes());
            cd.extend_from_slice(&local_off.to_le_bytes());
            cd.extend_from_slice(nb);
        }
        let cd_off = archive.len() as u32;
        let cd_len = cd.len() as u32;
        archive.extend_from_slice(&cd);
        archive.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        archive.extend_from_slice(&0u32.to_le_bytes());
        archive.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        archive.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        archive.extend_from_slice(&cd_len.to_le_bytes());
        archive.extend_from_slice(&cd_off.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes());
        archive
    }

    #[test]
    fn datapack_zip_runs_load_tag_and_cuts_infinite_recursion() {
        let mcmeta = br#"{"pack":{"pack_format":61,"description":"Test DP"}}"#;
        let load_json = br#"{"values":["demo:init"]}"#;
        let tick_json = br#"{"values":["demo:loop"]}"#;
        let init_fn = b"# comentario\nsay Datapack cargado\ntime set day\n";
        let loop_fn = b"say tick\nfunction demo:loop\n";

        let zip_bytes = build_zip(&[
            ("pack.mcmeta", mcmeta),
            ("data/minecraft/tags/function/load.json", load_json),
            ("data/minecraft/tags/function/tick.json", tick_json),
            ("data/demo/function/init.mcfunction", init_fn),
            ("data/demo/function/loop.mcfunction", loop_fn),
        ]);

        let tmp = std::env::temp_dir().join("bedrockdroid_test_datapack_ola24");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("datapacks")).unwrap();
        let mut f = std::fs::File::create(tmp.join("datapacks").join("demo.zip")).unwrap();
        f.write_all(&zip_bytes).unwrap();

        let dp = DatapackRegistry::scan(&tmp);
        assert_eq!(dp.pack_names, vec!["demo.zip"]);

        let mut ran = Vec::new();
        let load_res = dp.run_load_tag(&mut |cmd| ran.push(cmd.to_string()));
        assert_eq!(load_res.executed_commands, 2);
        assert_eq!(ran, vec!["/say Datapack cargado", "/time set day"]);

        let mut tick_ran = Vec::new();
        let tick_res = dp.run_tick_tag(&mut |cmd| tick_ran.push(cmd.to_string()));
        assert!(tick_res.hit_depth_limit);
        assert_eq!(tick_ran.len(), MAX_FUNCTION_DEPTH);

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
