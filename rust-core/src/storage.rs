use crate::containers::ContainerStore;
use crate::inventory::PlayerInventory;
use crate::survival::PlayerSurvival;
use crate::world::ChunkStore;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};

pub const BEDROCK_LEVEL_DAT_VERSION: u32 = 10;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LevelDat {
    pub storage_version: u32,
    pub level_name: String,
    pub random_seed: i64,
    pub time: i64,
    pub spawn_x: i32,
    pub spawn_y: i32,
    pub spawn_z: i32,
    pub game_type: i32,
    pub difficulty: i32,
}

impl Default for LevelDat {
    fn default() -> Self {
        Self {
            storage_version: BEDROCK_LEVEL_DAT_VERSION,
            level_name: "BedrockDroid".to_string(),
            random_seed: 12345,
            time: 6000,
            spawn_x: 0,
            spawn_y: 64,
            spawn_z: 0,
            game_type: 0,
            difficulty: 2,
        }
    }
}

fn push_nbt_str(out: &mut Vec<u8>, s: &str) {
    let b = s.as_bytes();
    out.extend_from_slice(&(b.len() as u16).to_le_bytes());
    out.extend_from_slice(b);
}

fn read_nbt_str(buf: &[u8], pos: &mut usize) -> Option<String> {
    if *pos + 2 > buf.len() {
        return None;
    }
    let len = u16::from_le_bytes([buf[*pos], buf[*pos + 1]]) as usize;
    *pos += 2;
    if *pos + len > buf.len() {
        return None;
    }
    let s = std::str::from_utf8(&buf[*pos..*pos + len])
        .ok()?
        .to_string();
    *pos += len;
    Some(s)
}

impl LevelDat {
    /// Codifica `level.dat` con cabecera Bedrock de 8 bytes (`storage_version` + `payload_len`) + NBT Little-Endian.
    pub fn encode_bytes(&self) -> Vec<u8> {
        let mut nbt = Vec::with_capacity(160);
        nbt.push(0x0a); // TAG_Compound ""
        nbt.extend_from_slice(&0u16.to_le_bytes());

        // TAG_String "LevelName"
        nbt.push(0x08);
        push_nbt_str(&mut nbt, "LevelName");
        push_nbt_str(&mut nbt, &self.level_name);

        // TAG_Long "RandomSeed"
        nbt.push(0x04);
        push_nbt_str(&mut nbt, "RandomSeed");
        nbt.extend_from_slice(&self.random_seed.to_le_bytes());

        // TAG_Long "Time"
        nbt.push(0x04);
        push_nbt_str(&mut nbt, "Time");
        nbt.extend_from_slice(&self.time.to_le_bytes());

        for (name, val) in [
            ("SpawnX", self.spawn_x),
            ("SpawnY", self.spawn_y),
            ("SpawnZ", self.spawn_z),
            ("GameType", self.game_type),
            ("Difficulty", self.difficulty),
        ] {
            nbt.push(0x03); // TAG_Int
            push_nbt_str(&mut nbt, name);
            nbt.extend_from_slice(&val.to_le_bytes());
        }
        nbt.push(0x00); // TAG_End

        let mut out = Vec::with_capacity(8 + nbt.len());
        out.extend_from_slice(&self.storage_version.to_le_bytes());
        out.extend_from_slice(&(nbt.len() as u32).to_le_bytes());
        out.extend_from_slice(&nbt);
        out
    }

    pub fn decode_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < 12 {
            return None;
        }
        let storage_version = u32::from_le_bytes(bytes[0..4].try_into().ok()?);
        let payload_len = u32::from_le_bytes(bytes[4..8].try_into().ok()?) as usize;
        let payload = bytes.get(8..8 + payload_len)?;
        let mut pos = 0usize;
        if *payload.get(pos)? != 0x0a {
            return None;
        }
        pos += 1;
        let _root_name = read_nbt_str(payload, &mut pos)?;

        let mut dat = Self {
            storage_version,
            ..Default::default()
        };
        while pos < payload.len() {
            let tag = payload[pos];
            pos += 1;
            if tag == 0x00 {
                return Some(dat);
            }
            let key = read_nbt_str(payload, &mut pos)?;
            match tag {
                0x03 => {
                    if pos + 4 > payload.len() {
                        return None;
                    }
                    let v = i32::from_le_bytes(payload[pos..pos + 4].try_into().ok()?);
                    pos += 4;
                    match key.as_str() {
                        "SpawnX" => dat.spawn_x = v,
                        "SpawnY" => dat.spawn_y = v,
                        "SpawnZ" => dat.spawn_z = v,
                        "GameType" => dat.game_type = v,
                        "Difficulty" => dat.difficulty = v,
                        _ => {}
                    }
                }
                0x04 => {
                    if pos + 8 > payload.len() {
                        return None;
                    }
                    let v = i64::from_le_bytes(payload[pos..pos + 8].try_into().ok()?);
                    pos += 8;
                    match key.as_str() {
                        "RandomSeed" => dat.random_seed = v,
                        "Time" => dat.time = v,
                        _ => {}
                    }
                }
                0x08 => {
                    let s = read_nbt_str(payload, &mut pos)?;
                    if key == "LevelName" {
                        dat.level_name = s;
                    }
                }
                _ => return None,
            }
        }
        None
    }
}

pub fn sanitize_key(raw: &str) -> String {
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
        "default".to_string()
    } else {
        clean
    }
}

pub fn world_dir(world_base: &str, level_name: &str) -> PathBuf {
    PathBuf::from(world_base)
        .join("worlds")
        .join(sanitize_key(level_name))
}

pub fn experimental_world_dir(world_base: &str, level_name: &str) -> PathBuf {
    PathBuf::from(world_base)
        .join("experimental_worlds")
        .join(sanitize_key(level_name))
}

pub fn is_experimental_world_path(path: &Path) -> bool {
    path.components()
        .any(|c| c.as_os_str() == "experimental_worlds")
}

fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("tmp");
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path)?;
    Ok(())
}

pub fn save_level_dat(dir: &Path, dat: &LevelDat) -> std::io::Result<()> {
    write_atomic(&dir.join("level.dat"), &dat.encode_bytes())
}

pub fn load_level_dat(dir: &Path) -> Option<LevelDat> {
    let bytes = std::fs::read(dir.join("level.dat")).ok()?;
    LevelDat::decode_bytes(&bytes)
}

type ArmorSlotDisk = (i32, u16, i32, u16, Vec<(u8, u8)>);

#[derive(Debug, Serialize, Deserialize, Default)]
struct PlayerSaveDisk {
    #[serde(default)]
    slots: Vec<(i32, u16, i32)>,
    #[serde(default)]
    slot_damages: Vec<u16>,
    #[serde(default)]
    slot_enchants: Vec<Vec<(u8, u8)>>,
    #[serde(default)]
    armor: Vec<ArmorSlotDisk>,
    #[serde(default)]
    selected_hotbar_slot: u8,
    #[serde(default)]
    health: f32,
    #[serde(default)]
    hunger: f32,
    #[serde(default)]
    saturation: f32,
    #[serde(default)]
    xp_total: u32,
    #[serde(default)]
    spawn_pos: Option<(i32, i32, i32)>,
    #[serde(default)]
    effects: Vec<(i32, u8, u32)>,
    #[serde(default)]
    dimension: i32,
    #[serde(default)]
    ender_chest: Vec<ArmorSlotDisk>,
    #[serde(default)]
    advancements: Vec<String>,
}

fn slot_enchants_to_vec(slot: &crate::inventory::InvSlot) -> Vec<(u8, u8)> {
    slot.enchants
        .iter()
        .flatten()
        .map(|e| (e.id as u8, e.level))
        .collect()
}

fn apply_enchants_to_slot(slot: &mut crate::inventory::InvSlot, raw: &[(u8, u8)]) {
    slot.enchants = [None; 3];
    for (i, &(id_u8, lvl)) in raw.iter().take(3).enumerate() {
        if let Some(id) = crate::enchanting::EnchantId::from_u8(id_u8) {
            slot.enchants[i] = Some(crate::enchanting::Enchantment { id, level: lvl });
        }
    }
}

pub fn save_player_data(
    dir: &Path,
    player_key: &str,
    inv: &PlayerInventory,
    surv: &PlayerSurvival,
) -> std::io::Result<()> {
    let disk = PlayerSaveDisk {
        slots: inv
            .slots
            .iter()
            .map(|s| (s.network_id, s.count, s.block_runtime_id))
            .collect(),
        slot_damages: inv.slots.iter().map(|s| s.damage).collect(),
        slot_enchants: inv.slots.iter().map(slot_enchants_to_vec).collect(),
        armor: inv
            .armor
            .iter()
            .map(|s| {
                (
                    s.network_id,
                    s.count,
                    s.block_runtime_id,
                    s.damage,
                    slot_enchants_to_vec(s),
                )
            })
            .collect(),
        selected_hotbar_slot: inv.selected_hotbar_slot,
        health: surv.health,
        hunger: surv.hunger,
        saturation: surv.saturation,
        xp_total: surv.xp_total,
        spawn_pos: surv.spawn_pos,
        effects: surv
            .effects
            .iter()
            .map(|e| (e.kind.as_i32(), e.amplifier, e.duration_ticks))
            .collect(),
        dimension: surv.dimension,
        ender_chest: inv
            .ender_chest
            .iter()
            .map(|s| {
                (
                    s.network_id,
                    s.count,
                    s.block_runtime_id,
                    s.damage,
                    slot_enchants_to_vec(s),
                )
            })
            .collect(),
        advancements: surv.advancements.export_keys(),
    };
    let json = serde_json::to_vec(&disk).map_err(std::io::Error::other)?;
    let path = dir
        .join("players")
        .join(format!("{}.json", sanitize_key(player_key)));
    write_atomic(&path, &json)
}

pub fn load_player_data(
    dir: &Path,
    player_key: &str,
    inv: &mut PlayerInventory,
    surv: &mut PlayerSurvival,
) -> bool {
    let path = dir
        .join("players")
        .join(format!("{}.json", sanitize_key(player_key)));
    let Ok(bytes) = std::fs::read(path) else {
        return false;
    };
    let Ok(disk) = serde_json::from_slice::<PlayerSaveDisk>(&bytes) else {
        return false;
    };
    for (idx, &(net_id, count, block_rid)) in disk.slots.iter().take(36).enumerate() {
        inv.set_slot(idx, net_id, count, block_rid);
        if let Some(&dmg) = disk.slot_damages.get(idx) {
            inv.slots[idx].damage = dmg;
        }
        if let Some(enchs) = disk.slot_enchants.get(idx) {
            apply_enchants_to_slot(&mut inv.slots[idx], enchs);
        }
    }
    for (idx, (net_id, count, block_rid, dmg, enchs)) in disk.armor.iter().take(4).enumerate() {
        inv.armor[idx] = crate::inventory::InvSlot {
            network_id: *net_id,
            count: *count,
            block_runtime_id: *block_rid,
            stack_network_id: if *count > 0 { 1 } else { 0 },
            damage: *dmg,
            enchants: [None; 3],
        };
        apply_enchants_to_slot(&mut inv.armor[idx], enchs);
    }
    inv.selected_hotbar_slot = disk.selected_hotbar_slot.min(8);
    if disk.health.is_finite() && disk.health > 0.0 {
        surv.health = disk.health.clamp(1.0, 20.0);
        surv.dead = false;
    }
    if disk.hunger.is_finite() {
        surv.hunger = disk.hunger.clamp(0.0, 20.0);
    }
    if disk.saturation.is_finite() {
        surv.saturation = disk.saturation.clamp(0.0, 20.0);
    }
    if disk.xp_total > 0 {
        surv.xp_total = 0;
        surv.xp_level = 0;
        surv.xp_progress = 0.0;
        surv.add_xp(disk.xp_total);
    }
    surv.spawn_pos = disk.spawn_pos;
    surv.dimension = disk.dimension;
    for (idx, (net_id, count, block_rid, dmg, enchs)) in
        disk.ender_chest.iter().take(27).enumerate()
    {
        inv.ender_chest[idx] = crate::inventory::InvSlot {
            network_id: *net_id,
            count: *count,
            block_runtime_id: *block_rid,
            stack_network_id: if *count > 0 { 1 } else { 0 },
            damage: *dmg,
            enchants: [None; 3],
        };
        apply_enchants_to_slot(&mut inv.ender_chest[idx], enchs);
    }
    surv.advancements.import_keys(&disk.advancements);
    for &(kind_i32, amp, dur) in &disk.effects {
        if let Some(kind) = crate::effects::EffectKind::from_i32(kind_i32) {
            surv.effects.apply(kind, amp, dur);
        }
    }
    surv.mark_attributes_dirty();
    true
}

pub fn save_overrides_atomic(dir: &Path, store: &ChunkStore) -> std::io::Result<usize> {
    let mut text = String::new();
    let mut count = 0usize;
    for ((x, y, z), id) in store.overrides_map().iter() {
        text.push_str(&format!("{},{},{},{}\n", x, y, z, id));
        count += 1;
    }
    write_atomic(&dir.join("overrides.txt"), text.as_bytes())?;
    Ok(count)
}

pub fn load_overrides(dir: &Path, store: &mut ChunkStore) -> usize {
    let Ok(text) = std::fs::read_to_string(dir.join("overrides.txt")) else {
        return 0;
    };
    let map = store.overrides_map_mut();
    let mut count = 0usize;
    for line in text.lines() {
        let parts: Vec<_> = line.split(',').collect();
        if parts.len() == 4 {
            if let (Ok(x), Ok(y), Ok(z), Ok(id)) = (
                parts[0].parse::<i32>(),
                parts[1].parse::<i32>(),
                parts[2].parse::<i32>(),
                parts[3].parse::<u32>(),
            ) {
                map.insert((x, y, z), id);
                count += 1;
            }
        }
    }
    count
}

/// Guardado unificado de `level.dat`, overrides y cofres/hornos/tolvas/dispensadores.
pub fn save_world_bundle(
    dir: &Path,
    dat: &LevelDat,
    store: &ChunkStore,
    containers: &ContainerStore,
    _legacy_base: &str,
) -> std::io::Result<()> {
    save_level_dat(dir, dat)?;
    let _ = save_overrides_atomic(dir, store)?;
    containers.save_to_world_dir(dir)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_dat_8_byte_header_and_nbt_roundtrip() {
        let dat = LevelDat {
            storage_version: 10,
            level_name: "TestWorld".to_string(),
            random_seed: 987654321,
            time: 13500,
            spawn_x: 12,
            spawn_y: 65,
            spawn_z: -8,
            game_type: 0,
            difficulty: 2,
        };
        let encoded = dat.encode_bytes();
        assert!(encoded.len() > 8);
        assert_eq!(u32::from_le_bytes(encoded[0..4].try_into().unwrap()), 10);
        let payload_len = u32::from_le_bytes(encoded[4..8].try_into().unwrap()) as usize;
        assert_eq!(payload_len + 8, encoded.len());

        let decoded = LevelDat::decode_bytes(&encoded).expect("decode level.dat");
        assert_eq!(decoded, dat);
    }

    #[test]
    fn unified_persistence_reloads_overrides_chests_and_player_inventory() {
        let tmp_base =
            std::env::temp_dir().join(format!("bedrockdroid_storage_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp_base);
        let dir = world_dir(tmp_base.to_str().unwrap(), "BedrockDroid");

        let mut store = ChunkStore::flat_for_test(0, 1, 2);
        store.set_block(3, 64, 4, 54);

        let mut cs = ContainerStore::new();
        cs.chest_mut((3, 64, 4))[0] = crate::inventory::InvSlot {
            network_id: 274,
            count: 5,
            block_runtime_id: 0,
            stack_network_id: 1,
            damage: 0,
            enchants: [None; 3],
        };

        let mut inv = PlayerInventory::default();
        inv.set_slot(2, 304, 16, 0);
        inv.selected_hotbar_slot = 2;
        let mut surv = PlayerSurvival::new();
        surv.health = 14.0;
        surv.hunger = 12.0;

        let dat = LevelDat {
            time: 14000,
            ..Default::default()
        };
        save_world_bundle(&dir, &dat, &store, &cs, tmp_base.to_str().unwrap())
            .expect("save bundle");
        save_player_data(&dir, "PlayerOne", &inv, &surv).expect("save player");

        // Simular reinicio recargando desde disco.
        let loaded_dat = load_level_dat(&dir).expect("reload level.dat");
        assert_eq!(loaded_dat.time, 14000);

        let mut store2 = ChunkStore::flat_for_test(0, 1, 2);
        assert_eq!(load_overrides(&dir, &mut store2), 1);
        assert_eq!(store2.get_block(3, 64, 4), 54);

        let mut cs2 = ContainerStore::new();
        cs2.load_from_world_dir(&dir);
        assert_eq!(cs2.chest_mut((3, 64, 4))[0].network_id, 274);
        assert_eq!(cs2.chest_mut((3, 64, 4))[0].count, 5);

        let mut inv2 = PlayerInventory::default();
        let mut surv2 = PlayerSurvival::new();
        assert!(load_player_data(&dir, "PlayerOne", &mut inv2, &mut surv2));
        assert_eq!(inv2.slots[2].network_id, 304);
        assert_eq!(inv2.slots[2].count, 16);
        assert_eq!(inv2.selected_hotbar_slot, 2);
        assert_eq!(surv2.health, 14.0);
        assert_eq!(surv2.hunger, 12.0);

        let _ = std::fs::remove_dir_all(&tmp_base);
    }
}
