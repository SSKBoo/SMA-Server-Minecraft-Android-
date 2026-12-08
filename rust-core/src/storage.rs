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

fn skip_nbt_payload(tag: u8, buf: &[u8], pos: &mut usize, depth: usize) -> Option<()> {
    if depth > 64 {
        return None;
    }
    match tag {
        0x00 => Some(()),
        0x01 => {
            *pos = pos.checked_add(1)?;
            (*pos <= buf.len()).then_some(())
        }
        0x02 => {
            *pos = pos.checked_add(2)?;
            (*pos <= buf.len()).then_some(())
        }
        0x03 | 0x05 => {
            *pos = pos.checked_add(4)?;
            (*pos <= buf.len()).then_some(())
        }
        0x04 | 0x06 => {
            *pos = pos.checked_add(8)?;
            (*pos <= buf.len()).then_some(())
        }
        0x07 => {
            if *pos + 4 > buf.len() {
                return None;
            }
            let len = i32::from_le_bytes(buf[*pos..*pos + 4].try_into().ok()?);
            *pos += 4;
            let len = usize::try_from(len).ok()?;
            *pos = pos.checked_add(len)?;
            (*pos <= buf.len()).then_some(())
        }
        0x08 => {
            let _ = read_nbt_str(buf, pos)?;
            Some(())
        }
        0x09 => {
            if *pos + 5 > buf.len() {
                return None;
            }
            let elem_tag = buf[*pos];
            let count = i32::from_le_bytes(buf[*pos + 1..*pos + 5].try_into().ok()?);
            *pos += 5;
            if count <= 0 {
                return Some(());
            }
            for _ in 0..count {
                skip_nbt_payload(elem_tag, buf, pos, depth + 1)?;
            }
            Some(())
        }
        0x0a => {
            while *pos < buf.len() {
                let inner_tag = buf[*pos];
                *pos += 1;
                if inner_tag == 0x00 {
                    return Some(());
                }
                let _ = read_nbt_str(buf, pos)?;
                skip_nbt_payload(inner_tag, buf, pos, depth + 1)?;
            }
            None
        }
        0x0b => {
            if *pos + 4 > buf.len() {
                return None;
            }
            let count = i32::from_le_bytes(buf[*pos..*pos + 4].try_into().ok()?);
            *pos += 4;
            let bytes = usize::try_from(count).ok()?.checked_mul(4)?;
            *pos = pos.checked_add(bytes)?;
            (*pos <= buf.len()).then_some(())
        }
        0x0c => {
            if *pos + 4 > buf.len() {
                return None;
            }
            let count = i32::from_le_bytes(buf[*pos..*pos + 4].try_into().ok()?);
            *pos += 4;
            let bytes = usize::try_from(count).ok()?.checked_mul(8)?;
            *pos = pos.checked_add(bytes)?;
            (*pos <= buf.len()).then_some(())
        }
        _ => None,
    }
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

    /// Decodifica `level.dat` tolerando todos los tags NBT estándar de Bedrock (`0x01`..`0x0C`, listas y compounds anidados).
    pub fn decode_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < 12 {
            return None;
        }
        let storage_version = u32::from_le_bytes(bytes[0..4].try_into().ok()?);
        let payload_len = u32::from_le_bytes(bytes[4..8].try_into().ok()?) as usize;
        let payload = bytes
            .get(8..8usize.saturating_add(payload_len))
            .or_else(|| bytes.get(8..))?;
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
                other => {
                    skip_nbt_payload(other, payload, &mut pos, 0)?;
                }
            }
        }
        Some(dat)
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
    slot_stack_ids: Vec<i32>,
    #[serde(default)]
    armor: Vec<ArmorSlotDisk>,
    #[serde(default)]
    armor_stack_ids: Vec<i32>,
    #[serde(default)]
    offhand: Option<ArmorSlotDisk>,
    #[serde(default)]
    offhand_stack_id: i32,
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
    pos: Option<(f32, f32, f32)>,
    #[serde(default)]
    game_mode: u8,
    #[serde(default)]
    effects: Vec<(i32, u8, u32)>,
    #[serde(default)]
    dimension: i32,
    #[serde(default)]
    ender_chest: Vec<ArmorSlotDisk>,
    #[serde(default)]
    ender_stack_ids: Vec<i32>,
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

pub fn save_player_data_full(
    dir: &Path,
    player_key: &str,
    inv: &PlayerInventory,
    surv: &PlayerSurvival,
    pos: Option<(f32, f32, f32)>,
    game_mode: u8,
) -> std::io::Result<()> {
    let disk = PlayerSaveDisk {
        slots: inv
            .slots
            .iter()
            .map(|s| (s.network_id, s.count, s.block_runtime_id))
            .collect(),
        slot_damages: inv.slots.iter().map(|s| s.damage).collect(),
        slot_enchants: inv.slots.iter().map(slot_enchants_to_vec).collect(),
        slot_stack_ids: inv.slots.iter().map(|s| s.stack_network_id).collect(),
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
        armor_stack_ids: inv.armor.iter().map(|s| s.stack_network_id).collect(),
        offhand: Some((
            inv.offhand.network_id,
            inv.offhand.count,
            inv.offhand.block_runtime_id,
            inv.offhand.damage,
            slot_enchants_to_vec(&inv.offhand),
        )),
        offhand_stack_id: inv.offhand.stack_network_id,
        selected_hotbar_slot: inv.selected_hotbar_slot,
        health: surv.health,
        hunger: surv.hunger,
        saturation: surv.saturation,
        xp_total: surv.xp_total,
        spawn_pos: surv.spawn_pos,
        pos,
        game_mode,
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
        ender_stack_ids: inv.ender_chest.iter().map(|s| s.stack_network_id).collect(),
        advancements: surv.advancements.export_keys(),
    };
    let json = serde_json::to_vec(&disk).map_err(std::io::Error::other)?;
    let path = dir
        .join("players")
        .join(format!("{}.json", sanitize_key(player_key)));
    write_atomic(&path, &json)
}

pub fn save_player_data(
    dir: &Path,
    player_key: &str,
    inv: &PlayerInventory,
    surv: &PlayerSurvival,
) -> std::io::Result<()> {
    save_player_data_full(dir, player_key, inv, surv, None, 0)
}

pub type LoadedPlayerMeta = (Option<(f32, f32, f32)>, u8);

pub fn load_player_data_full(
    dir: &Path,
    player_key: &str,
    inv: &mut PlayerInventory,
    surv: &mut PlayerSurvival,
) -> Option<LoadedPlayerMeta> {
    let path = dir
        .join("players")
        .join(format!("{}.json", sanitize_key(player_key)));
    let bytes = std::fs::read(path).ok()?;
    let disk = serde_json::from_slice::<PlayerSaveDisk>(&bytes).ok()?;
    for (idx, &(net_id, count, block_rid)) in disk.slots.iter().take(36).enumerate() {
        inv.set_slot(idx, net_id, count, block_rid);
        if let Some(&dmg) = disk.slot_damages.get(idx) {
            inv.slots[idx].damage = dmg;
        }
        if let Some(enchs) = disk.slot_enchants.get(idx) {
            apply_enchants_to_slot(&mut inv.slots[idx], enchs);
        }
        if let Some(&sid) = disk.slot_stack_ids.get(idx) {
            if sid != 0 {
                inv.slots[idx].stack_network_id = sid;
            }
        }
    }
    for (idx, (net_id, count, block_rid, dmg, enchs)) in disk.armor.iter().take(4).enumerate() {
        let sid = disk
            .armor_stack_ids
            .get(idx)
            .copied()
            .filter(|&v| v != 0)
            .unwrap_or(if *count > 0 { 1 } else { 0 });
        inv.armor[idx] = crate::inventory::InvSlot {
            network_id: *net_id,
            count: *count,
            block_runtime_id: *block_rid,
            stack_network_id: sid,
            damage: *dmg,
            enchants: [None; 3],
        };
        apply_enchants_to_slot(&mut inv.armor[idx], enchs);
    }
    if let Some((net_id, count, block_rid, dmg, ref enchs)) = disk.offhand {
        let sid = if disk.offhand_stack_id != 0 {
            disk.offhand_stack_id
        } else if count > 0 {
            1
        } else {
            0
        };
        inv.offhand = crate::inventory::InvSlot {
            network_id: net_id,
            count,
            block_runtime_id: block_rid,
            stack_network_id: sid,
            damage: dmg,
            enchants: [None; 3],
        };
        apply_enchants_to_slot(&mut inv.offhand, enchs);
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
        let sid = disk
            .ender_stack_ids
            .get(idx)
            .copied()
            .filter(|&v| v != 0)
            .unwrap_or(if *count > 0 { 1 } else { 0 });
        inv.ender_chest[idx] = crate::inventory::InvSlot {
            network_id: *net_id,
            count: *count,
            block_runtime_id: *block_rid,
            stack_network_id: sid,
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
    Some((disk.pos, disk.game_mode))
}

pub fn load_player_data(
    dir: &Path,
    player_key: &str,
    inv: &mut PlayerInventory,
    surv: &mut PlayerSurvival,
) -> bool {
    load_player_data_full(dir, player_key, inv, surv).is_some()
}

pub fn save_overrides_atomic(dir: &Path, store: &ChunkStore) -> std::io::Result<usize> {
    let mut text = String::new();
    let mut count = 0usize;
    for ((x, y, z), id) in store.overrides_map().iter() {
        text.push_str(&format!("{},{},{},{}\n", x, y, z, id));
        count += 1;
    }
    write_atomic(&dir.join("overrides.txt"), text.as_bytes())?;

    let mut liq_text = String::new();
    for ((x, y, z), lid) in store.liquid_layer1_map().iter() {
        liq_text.push_str(&format!("{},{},{},{}\n", x, y, z, lid));
    }
    write_atomic(&dir.join("liquid_layer1.txt"), liq_text.as_bytes())?;
    Ok(count)
}

pub fn load_overrides(dir: &Path, store: &mut ChunkStore) -> usize {
    let mut count = 0usize;
    if let Ok(text) = std::fs::read_to_string(dir.join("overrides.txt")) {
        let map = store.overrides_map_mut();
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
    }
    if let Ok(liq_text) = std::fs::read_to_string(dir.join("liquid_layer1.txt")) {
        for line in liq_text.lines() {
            let parts: Vec<_> = line.split(',').collect();
            if parts.len() == 4 {
                if let (Ok(x), Ok(y), Ok(z), Ok(lid)) = (
                    parts[0].parse::<i32>(),
                    parts[1].parse::<i32>(),
                    parts[2].parse::<i32>(),
                    parts[3].parse::<u32>(),
                ) {
                    store.set_waterlogged(x, y, z, lid);
                }
            }
        }
    }
    count
}

pub fn save_generated_structures(
    dir: &Path,
    chunks: &std::collections::HashSet<(i32, i32, i32)>,
) -> std::io::Result<()> {
    let mut text = String::new();
    for &(dim, cx, cz) in chunks {
        text.push_str(&format!("{},{},{}\n", dim, cx, cz));
    }
    write_atomic(&dir.join("generated_structures.txt"), text.as_bytes())
}

pub fn load_generated_structures(dir: &Path) -> std::collections::HashSet<(i32, i32, i32)> {
    let mut set = std::collections::HashSet::new();
    let Ok(text) = std::fs::read_to_string(dir.join("generated_structures.txt")) else {
        return set;
    };
    for line in text.lines() {
        let parts: Vec<_> = line.split(',').collect();
        if parts.len() == 3 {
            if let (Ok(dim), Ok(cx), Ok(cz)) = (
                parts[0].parse::<i32>(),
                parts[1].parse::<i32>(),
                parts[2].parse::<i32>(),
            ) {
                set.insert((dim, cx, cz));
            }
        }
    }
    set
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct WorldMeta {
    pub id: String,
    pub name: String,
    pub seed: i64,
    pub game_type: i32,
    pub size_bytes: u64,
    pub active: bool,
    pub has_level_dat: bool,
    pub packs_count: usize,
}

fn dir_size_bytes(path: &Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(path) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() {
            total = total.saturating_add(dir_size_bytes(&p));
        } else if let Ok(m) = entry.metadata() {
            total = total.saturating_add(m.len());
        }
    }
    total
}

/// Garantiza la estructura aislada (Hermetic Bundle) en `worlds/<world_id>/`.
pub fn ensure_hermetic_world_bundle(world_base: &str, world_id: &str) -> std::io::Result<PathBuf> {
    let id = sanitize_key(world_id);
    let wdir = world_dir(world_base, &id);
    std::fs::create_dir_all(wdir.join("db"))?;
    std::fs::create_dir_all(wdir.join("packs"))?;
    std::fs::create_dir_all(wdir.join("backups"))?;
    std::fs::create_dir_all(wdir.join("players"))?;
    if !wdir.join("level.dat").exists() {
        let dat = LevelDat {
            level_name: world_id.to_string(),
            ..Default::default()
        };
        save_level_dat(&wdir, &dat)?;
    }
    let ops_file = wdir.join("ops.json");
    if !ops_file.exists() {
        write_atomic(&ops_file, b"[]")?;
    }
    let meta_file = wdir.join("world_meta.json");
    if !meta_file.exists() {
        let dat = load_level_dat(&wdir).unwrap_or_default();
        let meta = serde_json::json!({
            "id": id,
            "name": dat.level_name,
            "seed": dat.random_seed,
            "game_type": dat.game_type,
        });
        if let Ok(bytes) = serde_json::to_vec_pretty(&meta) {
            let _ = write_atomic(&meta_file, &bytes);
        }
    }
    Ok(wdir)
}

pub fn active_world_id(world_base: &str, fallback_name: &str) -> String {
    let path = PathBuf::from(world_base).join("active_world.txt");
    if let Ok(raw) = std::fs::read_to_string(path) {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return sanitize_key(trimmed);
        }
    }
    sanitize_key(fallback_name)
}

pub fn set_active_world_id(world_base: &str, world_id: &str) -> std::io::Result<String> {
    let id = sanitize_key(world_id);
    let _ = ensure_hermetic_world_bundle(world_base, &id)?;
    write_atomic(
        &PathBuf::from(world_base).join("active_world.txt"),
        id.as_bytes(),
    )?;
    Ok(id)
}

pub const WORLD_BLUEPRINT_FILENAME: &str = "world_blueprint.json";

/// B-02: ultimo error de lectura/parseo de blueprint, consultable por la UI (Fase 9).
static LAST_BLUEPRINT_PARSE_WARNING: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

pub fn last_blueprint_parse_warning() -> Option<String> {
    LAST_BLUEPRINT_PARSE_WARNING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

pub fn clear_blueprint_parse_warning() {
    let mut guard = LAST_BLUEPRINT_PARSE_WARNING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    *guard = None;
}

pub(crate) fn note_blueprint_parse_warning(message: impl Into<String>) {
    let message = message.into();
    log::warn!("[WorldBlueprint] {}", message);
    let mut guard = LAST_BLUEPRINT_PARSE_WARNING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    *guard = Some(message);
}

pub fn save_world_blueprint(
    world_dir: &Path,
    bp: &crate::packs::WorldBlueprint,
) -> std::io::Result<()> {
    let bytes = serde_json::to_vec_pretty(bp)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    write_atomic(&world_dir.join(WORLD_BLUEPRINT_FILENAME), &bytes)
}

pub fn load_world_blueprint(world_dir: &Path) -> Option<crate::packs::WorldBlueprint> {
    let path = world_dir.join(WORLD_BLUEPRINT_FILENAME);
    let raw = match std::fs::read_to_string(&path) {
        Ok(raw) => raw,
        // Archivo inexistente: silencioso (mundo nuevo o sin freeze todavia).
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return None,
        Err(err) => {
            note_blueprint_parse_warning(format!("no se pudo leer {}: {}", path.display(), err));
            return None;
        }
    };
    match serde_json::from_str::<crate::packs::WorldBlueprint>(&raw) {
        Ok(bp) => Some(bp),
        Err(err) => {
            note_blueprint_parse_warning(format!("JSON inválido en {}: {}", path.display(), err));
            None
        }
    }
}

pub fn create_world_bundle(
    world_base: &str,
    name: &str,
    seed: i64,
    game_type: i32,
) -> std::io::Result<WorldMeta> {
    let id = sanitize_key(name);
    let wdir = ensure_hermetic_world_bundle(world_base, &id)?;

    // D-01: congelar primero el blueprint y calcular la superficie real para el spawn.
    let mut bp = crate::packs::load_selected_world_blueprint(world_base)
        .or_else(crate::packs::active_world_blueprint)
        .unwrap_or_default();
    bp.seed = Some(seed);
    let surface_y = crate::runtime::world_io::surface_y_for_blueprint(Some(&bp), Some(seed));
    let dat = LevelDat {
        level_name: name.trim().to_string(),
        random_seed: seed,
        game_type,
        spawn_x: 0,
        spawn_y: surface_y + 1,
        spawn_z: 0,
        ..Default::default()
    };
    save_level_dat(&wdir, &dat)?;
    save_world_blueprint(&wdir, &bp)?;

    let meta_json = serde_json::json!({
        "id": id,
        "name": dat.level_name,
        "seed": dat.random_seed,
        "game_type": dat.game_type,
        "blueprint_id": bp.id,
        "blueprint_preset": bp.terrain.preset,
    });
    if let Ok(bytes) = serde_json::to_vec_pretty(&meta_json) {
        let _ = write_atomic(&wdir.join("world_meta.json"), &bytes);
    }
    let active = active_world_id(world_base, "BedrockDroid");
    Ok(WorldMeta {
        id: id.clone(),
        name: dat.level_name,
        seed,
        game_type,
        size_bytes: dir_size_bytes(&wdir),
        active: active == id,
        has_level_dat: true,
        packs_count: 0,
    })
}

pub fn list_worlds(world_base: &str, fallback_name: &str) -> Vec<WorldMeta> {
    let worlds_root = PathBuf::from(world_base).join("worlds");
    let active = active_world_id(world_base, fallback_name);
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&worlds_root) {
        for entry in rd.flatten() {
            let p = entry.path();
            if !p.is_dir() {
                continue;
            }
            let id = entry.file_name().to_string_lossy().to_string();
            let dat = load_level_dat(&p);
            let packs_count = std::fs::read_dir(p.join("packs"))
                .map(|r| r.flatten().count())
                .unwrap_or(0);
            out.push(WorldMeta {
                id: id.clone(),
                name: dat
                    .as_ref()
                    .map(|d| d.level_name.clone())
                    .unwrap_or_else(|| id.clone()),
                seed: dat.as_ref().map(|d| d.random_seed).unwrap_or(12345),
                game_type: dat.as_ref().map(|d| d.game_type).unwrap_or(0),
                size_bytes: dir_size_bytes(&p),
                active: id == active,
                has_level_dat: p.join("level.dat").exists(),
                packs_count,
            });
        }
    }
    out.sort_by(|a, b| b.active.cmp(&a.active).then_with(|| a.name.cmp(&b.name)));
    out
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

/// Carga contenedores desde LevelDB `0x31` BlockEntity NBT (todas las dimensiones y tipos) con fallback a `containers.json`.
pub fn load_containers_with_leveldb_fallback(
    world_dir: &Path,
    ldb: Option<&crate::leveldb_store::LevelDbStore>,
    containers: &mut ContainerStore,
) -> usize {
    let mut loaded = 0usize;
    if let Some(store) = ldb {
        for (_cx, _cz, dim_i32, list) in store.iter_block_entities() {
            let dim = match dim_i32 {
                1 => crate::dimensions::DimensionId::Nether,
                2 => crate::dimensions::DimensionId::TheEnd,
                _ => crate::dimensions::DimensionId::Overworld,
            };
            for be in &list {
                if containers.import_leveldb_block_entity(dim, be) {
                    loaded += 1;
                }
            }
        }
    }
    if loaded == 0 {
        containers.load_from_world_dir(world_dir);
    }
    loaded
}

/// Serializa todos los contenedores (Overworld, Nether, TheEnd) como registros `0x31` BlockEntity NBT en LevelDB.
pub fn save_containers_to_leveldb(
    ldb: &mut crate::leveldb_store::LevelDbStore,
    containers: &ContainerStore,
) -> usize {
    let grouped = containers.export_leveldb_block_entities();
    let count: usize = grouped.values().map(Vec::len).sum();
    ldb.replace_all_block_entities(&grouped);
    count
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

    #[test]
    fn tolerant_level_dat_liquid_layer1_full_player_and_hermetic_bundle_work() {
        // 1. LevelDat tolerante con tags NBT desconocidos (byte, float, list, nested compound)
        let mut nbt = Vec::new();
        nbt.push(0x0a);
        nbt.extend_from_slice(&0u16.to_le_bytes());
        // Unknown TAG_Byte "rainLevel"
        nbt.push(0x01);
        push_nbt_str(&mut nbt, "isFromWorldTemplate");
        nbt.push(1);
        // Unknown TAG_Compound "experiments" con TAG_List adentro
        nbt.push(0x0a);
        push_nbt_str(&mut nbt, "experiments");
        nbt.push(0x09);
        push_nbt_str(&mut nbt, "flags");
        nbt.push(0x01);
        nbt.extend_from_slice(&2i32.to_le_bytes());
        nbt.extend_from_slice(&[1, 0]);
        nbt.push(0x00); // end experiments
                        // TAG_String "LevelName"
        nbt.push(0x08);
        push_nbt_str(&mut nbt, "LevelName");
        push_nbt_str(&mut nbt, "OfficialWorld");
        // TAG_Int "SpawnY"
        nbt.push(0x03);
        push_nbt_str(&mut nbt, "SpawnY");
        nbt.extend_from_slice(&72i32.to_le_bytes());
        nbt.push(0x00);

        let mut raw_dat = Vec::new();
        raw_dat.extend_from_slice(&10u32.to_le_bytes());
        raw_dat.extend_from_slice(&(nbt.len() as u32).to_le_bytes());
        raw_dat.extend_from_slice(&nbt);
        let decoded = LevelDat::decode_bytes(&raw_dat).expect("tolerant decode");
        assert_eq!(decoded.level_name, "OfficialWorld");
        assert_eq!(decoded.spawn_y, 72);

        // 2. Hermetic Bundle + liquid_layer1 + PlayerSaveDisk completo (pos, offhand, game_mode)
        let tmp_base = std::env::temp_dir().join(format!(
            "bedrockdroid_ola35_2_storage_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp_base);
        let base_str = tmp_base.to_string_lossy().to_string();
        let meta = create_world_bundle(&base_str, "TerraNova", 999, 1).expect("create world");
        assert!(tmp_base.join("worlds/TerraNova/db").is_dir());
        assert!(tmp_base.join("worlds/TerraNova/packs").is_dir());
        assert!(tmp_base.join("worlds/TerraNova/backups").is_dir());
        assert!(tmp_base.join("worlds/TerraNova/ops.json").is_file());
        assert_eq!(meta.name, "TerraNova");

        let wdir = world_dir(&base_str, &meta.id);
        let mut store = ChunkStore::flat_for_test(0, 1, 2);
        store.set_waterlogged(5, 64, 6, 86);
        let _ = save_overrides_atomic(&wdir, &store).expect("save overrides+liquid");
        let mut store2 = ChunkStore::flat_for_test(0, 1, 2);
        load_overrides(&wdir, &mut store2);
        assert_eq!(store2.get_liquid_layer1(5, 64, 6), Some(86));

        let inv = PlayerInventory {
            offhand: crate::inventory::InvSlot {
                network_id: 355,
                count: 1,
                block_runtime_id: 0,
                stack_network_id: 42,
                damage: 0,
                enchants: [None; 3],
            },
            ..Default::default()
        };
        let mut surv = PlayerSurvival::new();
        surv.dimension = 1;
        save_player_data_full(&wdir, "Alex", &inv, &surv, Some((12.5, 70.0, -4.5)), 1)
            .expect("save player full");

        let mut inv2 = PlayerInventory::default();
        let mut surv2 = PlayerSurvival::new();
        let (pos, gm) =
            load_player_data_full(&wdir, "Alex", &mut inv2, &mut surv2).expect("load player full");
        assert_eq!(pos, Some((12.5, 70.0, -4.5)));
        assert_eq!(gm, 1);
        assert_eq!(surv2.dimension, 1);
        assert_eq!(inv2.offhand.network_id, 355);
        assert_eq!(inv2.offhand.stack_network_id, 42);

        let _ = std::fs::remove_dir_all(&tmp_base);
    }

    #[test]
    fn leveldb_containers_multi_dim_far_coords_and_fallback_roundtrip() {
        use crate::dimensions::DimensionId;
        use crate::inventory::InvSlot;
        use crate::leveldb_store::LevelDbStore;

        let tmp = std::env::temp_dir().join(format!(
            "bedrockdroid_fase4_ldb_containers_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        let db_dir = tmp.join("db");

        let slot = |net_id: i32, count: u16| InvSlot {
            network_id: net_id,
            count,
            ..Default::default()
        };

        let mut src = ContainerStore::new();
        src.chest_mut_in_dim(DimensionId::Overworld, (1024, 65, -2048))[2] = slot(306, 7);
        src.barrel_mut_in_dim(DimensionId::Nether, (-500, 70, 800))[0] = slot(49, 12);
        src.shulker_mut_in_dim(DimensionId::TheEnd, (300, 66, 300))[5] = slot(264, 3);
        src.hopper_mut_in_dim(DimensionId::Overworld, (10, 64, 10))[1] = slot(263, 16);
        src.dispenser_mut_in_dim(DimensionId::Overworld, (12, 64, 10))[4] = slot(262, 32);
        src.crafter_mut_in_dim(DimensionId::Overworld, (14, 64, 10))[8] = slot(5, 9);
        src.furnace_mut_in_dim(DimensionId::Overworld, (16, 64, 10))
            .slots[2] = slot(266, 4);

        {
            let mut ldb = LevelDbStore::open(&db_dir).expect("open db");
            let saved = save_containers_to_leveldb(&mut ldb, &src);
            assert_eq!(saved, 7);
            ldb.flush().expect("flush db");
        }

        // Reabrir desde disco y restaurar todas las dimensiones y coordenadas lejanas (> 512 bloques).
        let reopened = LevelDbStore::open(&db_dir).expect("reopen db");
        let mut dst = ContainerStore::new();
        let loaded = load_containers_with_leveldb_fallback(&tmp, Some(&reopened), &mut dst);
        assert_eq!(loaded, 7);
        assert_eq!(
            dst.chest_in_dim(DimensionId::Overworld, (1024, 65, -2048))
                .expect("ow chest")[2]
                .count,
            7
        );
        assert_eq!(
            dst.barrel_in_dim(DimensionId::Nether, (-500, 70, 800))
                .expect("nether barrel")[0]
                .network_id,
            49
        );
        assert_eq!(
            dst.shulker_in_dim(DimensionId::TheEnd, (300, 66, 300))
                .expect("end shulker")[5]
                .network_id,
            264
        );
        assert_eq!(
            dst.hopper_in_dim(DimensionId::Overworld, (10, 64, 10))
                .expect("hopper")[1]
                .count,
            16
        );
        assert_eq!(
            dst.dispenser_in_dim(DimensionId::Overworld, (12, 64, 10))
                .expect("dispenser")[4]
                .count,
            32
        );
        assert_eq!(
            dst.crafter_in_dim(DimensionId::Overworld, (14, 64, 10))
                .expect("crafter")[8]
                .count,
            9
        );
        assert_eq!(
            dst.furnace_in_dim(DimensionId::Overworld, (16, 64, 10))
                .expect("furnace")
                .slots[2]
                .count,
            4
        );

        // Al eliminar un contenedor y re-guardar, su 0x31 no resucita.
        let _ = dst.take_all_items_at_in_dim(DimensionId::Nether, (-500, 70, 800));
        {
            let mut ldb2 = LevelDbStore::open(&db_dir).expect("reopen db2");
            let saved2 = save_containers_to_leveldb(&mut ldb2, &dst);
            assert_eq!(saved2, 6);
            ldb2.flush().expect("flush db2");
        }
        let reopened2 = LevelDbStore::open(&db_dir).expect("reopen db3");
        let mut dst2 = ContainerStore::new();
        assert_eq!(
            load_containers_with_leveldb_fallback(&tmp, Some(&reopened2), &mut dst2),
            6
        );
        assert!(dst2
            .barrel_in_dim(DimensionId::Nether, (-500, 70, 800))
            .is_none());

        // Fallback transparente a containers.json cuando LevelDB no tiene 0x31.
        src.save_to_world_dir(&tmp).expect("save containers.json");
        let empty_ldb = LevelDbStore::in_memory();
        let mut fb = ContainerStore::new();
        assert_eq!(
            load_containers_with_leveldb_fallback(&tmp, Some(&empty_ldb), &mut fb),
            0
        );
        assert_eq!(
            fb.chest_in_dim(DimensionId::Overworld, (1024, 65, -2048))
                .expect("json fallback chest")[2]
                .count,
            7
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn corrupt_world_blueprint_records_warning_instead_of_silent_none() {
        let _guard = crate::runtime::tests::GLOBAL_WORLD_TEST_MUTEX
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let dir = std::env::temp_dir().join(format!(
            "bdr_storage_bp_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(1)
        ));
        std::fs::create_dir_all(&dir).expect("mkdir");
        std::fs::write(dir.join(WORLD_BLUEPRINT_FILENAME), b"{ corrupto").expect("write");

        clear_blueprint_parse_warning();
        assert!(load_world_blueprint(&dir).is_none());
        let warning = last_blueprint_parse_warning().expect("debe registrar warning");
        assert!(
            warning.contains("world_blueprint.json"),
            "warning inesperado: {}",
            warning
        );
        clear_blueprint_parse_warning();

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn superflat_world_freezes_spawn_y_and_overworld_keeps_64() {
        let _guard = crate::runtime::tests::GLOBAL_WORLD_TEST_MUTEX
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        let base = std::env::temp_dir().join(format!(
            "bdr_spawn_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(1)
        ));
        let base_str = base.to_string_lossy().to_string();
        crate::packs::ensure_default_packs(&base_str).expect("default packs");

        // Superflat de 4 capas desde -64: superficie -61, spawn de pies -60.
        crate::packs::select_active_pack(&base_str, "worlds", "superflat_redstone.bdworld.json")
            .expect("select superflat");
        let flat = create_world_bundle(&base_str, "MundoPlano", 101, 1).expect("flat world");
        let flat_dir = world_dir(&base_str, &flat.id);
        let flat_dat = load_level_dat(&flat_dir).expect("flat level.dat");
        assert_eq!(flat_dat.spawn_y, -60);
        let flat_bp = load_world_blueprint(&flat_dir).expect("frozen flat blueprint");
        let flat_store = crate::runtime::world_io::build_overworld_store_with_blueprint(
            Some(&flat_bp),
            Some(101),
        );
        assert_eq!(flat_store.spawn_surface_y(0, 0), -61);

        // Overworld normal conserva el spawn historico (64).
        crate::packs::select_active_pack(&base_str, "worlds", "vanilla_26_60.bdworld.json")
            .expect("select vanilla");
        let over = create_world_bundle(&base_str, "MundoNormal", 202, 0).expect("over world");
        let over_dir = world_dir(&base_str, &over.id);
        let over_dat = load_level_dat(&over_dir).expect("over level.dat");
        assert_eq!(over_dat.spawn_y, 64);

        let _ = std::fs::remove_dir_all(&base);
    }
}
