use std::collections::HashMap;
use std::path::Path;

use serde_json::Value;

use crate::crafting::{clear_custom_recipes, register_custom_recipe, DynamicCraftRecipe};
use crate::entities::EntityWorld;
use crate::packs::{extract_all_zip_entries_safe, resolve_safe_pack_path, PackKind, PackRegistry};
use crate::redstone::block_state_hash_nbtx_props;

#[derive(Clone, Debug, PartialEq)]
pub struct CustomBlockDef {
    pub identifier: String,
    pub runtime_hash: u32,
    pub destroy_time: f32,
    pub light_emission: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomItemDef {
    pub identifier: String,
    pub network_id: i32,
    pub max_stack_size: u8,
    pub damage: i32,
    pub food_nutrition: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CustomRecipeKind {
    Shaped,
    Shapeless,
    Furnace,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomRecipeDef {
    pub identifier: String,
    pub kind: CustomRecipeKind,
    pub output_item: String,
    pub output_count: u16,
    pub inputs: Vec<(String, u16)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LootEntryDef {
    pub item_name: String,
    pub weight: u32,
    pub count: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LootPoolDef {
    pub rolls: u32,
    pub entries: Vec<LootEntryDef>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomLootTable {
    pub id: String,
    pub pools: Vec<LootPoolDef>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CustomEntityDef {
    pub identifier: String,
    pub max_health: f32,
    pub movement_speed: f32,
    pub attack_damage: f32,
    pub is_hostile: bool,
}

pub fn stable_item_network_id(identifier: &str) -> i32 {
    let mut h: u32 = 2_166_136_261;
    for b in identifier.as_bytes() {
        h ^= u32::from(*b);
        h = h.wrapping_mul(16_777_619);
    }
    20_000 + (h % 40_000) as i32
}

#[derive(Clone, Debug, Default)]
pub struct AddonRegistry {
    pub blocks: HashMap<String, CustomBlockDef>,
    pub items: HashMap<String, CustomItemDef>,
    pub recipes: Vec<CustomRecipeDef>,
    pub loot_tables: HashMap<String, CustomLootTable>,
    pub entities: HashMap<String, CustomEntityDef>,
}

impl AddonRegistry {
    pub fn load_from_pack_registry(pack_reg: &PackRegistry, base_dir: &Path) -> Self {
        let mut reg = Self::default();
        clear_custom_recipes();

        for pack in &pack_reg.packs {
            if pack.kind != PackKind::Behavior {
                continue;
            }
            if let Ok(entries) = extract_all_zip_entries_safe(&pack.data) {
                for (name, bytes) in entries {
                    if name.ends_with(".mcpack") {
                        if let Ok(nested) = extract_all_zip_entries_safe(&bytes) {
                            for (n_name, n_bytes) in nested {
                                reg.ingest_entry(&n_name, &n_bytes);
                            }
                        }
                    } else {
                        reg.ingest_entry(&name, &bytes);
                    }
                }
            }
        }

        // También soportar carpetas sueltas en behavior_packs/
        let bp_dir = base_dir.join("behavior_packs");
        if let Ok(read) = std::fs::read_dir(&bp_dir) {
            for entry in read.flatten() {
                let p = entry.path();
                if p.is_dir() && resolve_safe_pack_path(&bp_dir, &p).is_ok() {
                    reg.scan_folder(&p, &p);
                }
            }
        }

        reg.sync_recipes_to_crafting();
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
                if rel_str.to_ascii_lowercase().ends_with(".json") {
                    if let Ok(bytes) = std::fs::read(&path) {
                        self.ingest_entry(&rel_str, &bytes);
                    }
                }
            }
        }
    }

    pub fn ingest_entry(&mut self, entry_path: &str, json_bytes: &[u8]) {
        let norm = entry_path.replace('\\', "/").to_ascii_lowercase();
        let clean = json_bytes
            .strip_prefix(&[0xEF, 0xBB, 0xBF])
            .unwrap_or(json_bytes);
        let Ok(val) = serde_json::from_slice::<Value>(clean) else {
            return;
        };
        if norm.contains("blocks/") && norm.ends_with(".json") {
            self.parse_block_json(&val);
        } else if norm.contains("items/") && norm.ends_with(".json") {
            self.parse_item_json(&val);
        } else if norm.contains("recipes/") && norm.ends_with(".json") {
            self.parse_recipe_json(&val);
        } else if norm.contains("loot_tables/") && norm.ends_with(".json") {
            let table_id = entry_path
                .split("loot_tables/")
                .nth(1)
                .unwrap_or(entry_path)
                .trim_end_matches(".json")
                .to_string();
            self.parse_loot_table_json(&table_id, &val);
        } else if norm.contains("entities/") && norm.ends_with(".json") {
            self.parse_entity_json(&val);
        }
    }

    fn parse_block_json(&mut self, val: &Value) {
        let Some(blk) = val.get("minecraft:block") else {
            return;
        };
        let Some(id) = blk
            .pointer("/description/identifier")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return;
        };
        let destroy_time = blk
            .pointer("/components/minecraft:destructible_by_mining/seconds_to_destroy")
            .and_then(Value::as_f64)
            .or_else(|| {
                blk.pointer("/components/minecraft:destroy_time")
                    .and_then(Value::as_f64)
            })
            .unwrap_or(1.5) as f32;
        let light_emission = blk
            .pointer("/components/minecraft:light_emission")
            .and_then(Value::as_u64)
            .unwrap_or(0)
            .min(15) as u8;
        self.blocks.insert(
            id.to_string(),
            CustomBlockDef {
                identifier: id.to_string(),
                runtime_hash: block_state_hash_nbtx_props(id, &[]),
                destroy_time,
                light_emission,
            },
        );
    }

    fn parse_item_json(&mut self, val: &Value) {
        let Some(item) = val.get("minecraft:item") else {
            return;
        };
        let Some(id) = item
            .pointer("/description/identifier")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return;
        };
        let max_stack_size = item
            .pointer("/components/minecraft:max_stack_size")
            .and_then(Value::as_u64)
            .unwrap_or(64)
            .clamp(1, 64) as u8;
        let damage = item
            .pointer("/components/minecraft:damage")
            .and_then(Value::as_i64)
            .unwrap_or(0) as i32;
        let food_nutrition = item
            .pointer("/components/minecraft:food/nutrition")
            .and_then(Value::as_u64)
            .unwrap_or(0)
            .min(20) as u8;
        self.items.insert(
            id.to_string(),
            CustomItemDef {
                identifier: id.to_string(),
                network_id: stable_item_network_id(id),
                max_stack_size,
                damage,
                food_nutrition,
            },
        );
    }

    fn parse_recipe_json(&mut self, val: &Value) {
        if let Some(shaped) = val.get("minecraft:recipe_shaped") {
            let id = shaped
                .pointer("/description/identifier")
                .and_then(Value::as_str)
                .unwrap_or("custom:shaped")
                .to_string();
            let result_item = shaped
                .pointer("/result/item")
                .and_then(Value::as_str)
                .unwrap_or("minecraft:stone")
                .to_string();
            let output_count = shaped
                .pointer("/result/count")
                .and_then(Value::as_u64)
                .unwrap_or(1) as u16;
            let mut counts: HashMap<String, u16> = HashMap::new();
            if let (Some(pattern), Some(key_map)) = (
                shaped.get("pattern").and_then(Value::as_array),
                shaped.get("key").and_then(Value::as_object),
            ) {
                for row in pattern.iter().filter_map(Value::as_str) {
                    for ch in row.chars() {
                        if ch == ' ' {
                            continue;
                        }
                        let k = ch.to_string();
                        if let Some(item_id) = key_map
                            .get(&k)
                            .and_then(|v| v.get("item"))
                            .and_then(Value::as_str)
                        {
                            *counts.entry(item_id.to_string()).or_insert(0) += 1;
                        }
                    }
                }
            }
            self.recipes.push(CustomRecipeDef {
                identifier: id,
                kind: CustomRecipeKind::Shaped,
                output_item: result_item,
                output_count,
                inputs: counts.into_iter().collect(),
            });
        } else if let Some(shapeless) = val.get("minecraft:recipe_shapeless") {
            let id = shapeless
                .pointer("/description/identifier")
                .and_then(Value::as_str)
                .unwrap_or("custom:shapeless")
                .to_string();
            let result_item = shapeless
                .pointer("/result/item")
                .and_then(Value::as_str)
                .unwrap_or("minecraft:stone")
                .to_string();
            let output_count = shapeless
                .pointer("/result/count")
                .and_then(Value::as_u64)
                .unwrap_or(1) as u16;
            let mut counts: HashMap<String, u16> = HashMap::new();
            if let Some(ings) = shapeless.get("ingredients").and_then(Value::as_array) {
                for ing in ings {
                    if let Some(item_id) = ing.get("item").and_then(Value::as_str) {
                        *counts.entry(item_id.to_string()).or_insert(0) += 1;
                    }
                }
            }
            self.recipes.push(CustomRecipeDef {
                identifier: id,
                kind: CustomRecipeKind::Shapeless,
                output_item: result_item,
                output_count,
                inputs: counts.into_iter().collect(),
            });
        } else if let Some(furnace) = val.get("minecraft:recipe_furnace") {
            let id = furnace
                .pointer("/description/identifier")
                .and_then(Value::as_str)
                .unwrap_or("custom:furnace")
                .to_string();
            let input = furnace
                .get("input")
                .and_then(Value::as_str)
                .unwrap_or("minecraft:cobblestone")
                .to_string();
            let output = furnace
                .get("output")
                .and_then(Value::as_str)
                .unwrap_or("minecraft:stone")
                .to_string();
            self.recipes.push(CustomRecipeDef {
                identifier: id,
                kind: CustomRecipeKind::Furnace,
                output_item: output,
                output_count: 1,
                inputs: vec![(input, 1)],
            });
        }
    }

    fn parse_loot_table_json(&mut self, table_id: &str, val: &Value) {
        let Some(pools_val) = val.get("pools").and_then(Value::as_array) else {
            return;
        };
        let mut pools = Vec::new();
        for p in pools_val {
            let rolls = p
                .get("rolls")
                .and_then(Value::as_u64)
                .unwrap_or(1)
                .clamp(1, 64) as u32;
            let mut entries = Vec::new();
            if let Some(arr) = p.get("entries").and_then(Value::as_array) {
                for e in arr {
                    let Some(name) = e.get("name").and_then(Value::as_str) else {
                        continue;
                    };
                    let weight = e
                        .get("weight")
                        .and_then(Value::as_u64)
                        .unwrap_or(1)
                        .clamp(1, 10_000) as u32;
                    entries.push(LootEntryDef {
                        item_name: name.to_string(),
                        weight,
                        count: 1,
                    });
                }
            }
            if !entries.is_empty() {
                pools.push(LootPoolDef { rolls, entries });
            }
        }
        if !pools.is_empty() {
            self.loot_tables.insert(
                table_id.to_string(),
                CustomLootTable {
                    id: table_id.to_string(),
                    pools,
                },
            );
        }
    }

    fn parse_entity_json(&mut self, val: &Value) {
        let Some(ent) = val.get("minecraft:entity") else {
            return;
        };
        let Some(id) = ent
            .pointer("/description/identifier")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return;
        };
        let max_health = ent
            .pointer("/components/minecraft:health/max")
            .and_then(Value::as_f64)
            .unwrap_or(20.0) as f32;
        let movement_speed = ent
            .pointer("/components/minecraft:movement/value")
            .and_then(Value::as_f64)
            .unwrap_or(0.25) as f32;
        let attack_damage = ent
            .pointer("/components/minecraft:attack/damage")
            .and_then(Value::as_f64)
            .unwrap_or(0.0) as f32;
        let is_hostile = attack_damage > 0.0
            || ent
                .pointer("/components/minecraft:type_family/family")
                .and_then(Value::as_array)
                .is_some_and(|arr| arr.iter().any(|v| v.as_str() == Some("monster")));
        self.entities.insert(
            id.to_string(),
            CustomEntityDef {
                identifier: id.to_string(),
                max_health,
                movement_speed,
                attack_damage,
                is_hostile,
            },
        );
    }

    pub fn roll_loot(&self, table_id: &str, seed: u64) -> Vec<(String, u16)> {
        let Some(table) = self.loot_tables.get(table_id) else {
            return Vec::new();
        };
        let mut drops = Vec::new();
        let mut state = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        for pool in &table.pools {
            let mut total_weight: u32 = 0;
            for e in &pool.entries {
                total_weight = total_weight.saturating_add(e.weight);
            }
            if total_weight == 0 {
                continue;
            }
            for _ in 0..pool.rolls {
                state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
                let mut pick = ((state >> 32) as u32) % total_weight;
                for entry in &pool.entries {
                    if pick < entry.weight {
                        drops.push((entry.item_name.clone(), entry.count));
                        break;
                    }
                    pick -= entry.weight;
                }
            }
        }
        drops
    }

    pub fn sync_recipes_to_crafting(&self) {
        for (idx, r) in self.recipes.iter().enumerate() {
            let out_id = self
                .items
                .get(&r.output_item)
                .map(|i| i.network_id)
                .unwrap_or_else(|| stable_item_network_id(&r.output_item));
            let ingredients: Vec<(i32, u16)> = r
                .inputs
                .iter()
                .map(|(name, cnt)| {
                    let nid = self
                        .items
                        .get(name)
                        .map(|i| i.network_id)
                        .unwrap_or_else(|| stable_item_network_id(name));
                    (nid, *cnt)
                })
                .collect();
            register_custom_recipe(DynamicCraftRecipe {
                recipe_net_id: 10_000 + idx as u32,
                recipe_id: r.identifier.clone(),
                output_network_id: out_id,
                output_count: r.output_count,
                ingredients,
            });
        }
    }

    /// Genera una entidad personalizada en `EntityWorld` aplicando su salud máxima definida en JSON.
    pub fn spawn_custom_entity(
        &self,
        ew: &mut EntityWorld,
        identifier: &str,
        x: f32,
        y: f32,
        z: f32,
    ) -> Option<crate::entities::MobEntity> {
        let def = self.entities.get(identifier)?;
        let mob = ew.spawn_mob(&def.identifier, x, y, z)?;
        let delta = mob.health - def.max_health;
        if delta > 0.0 {
            let _ = ew.damage_mob(mob.runtime_id, delta);
        }
        ew.get(mob.runtime_id)
    }

    pub fn summary(&self) -> String {
        format!(
            "AddOns: {} bloques, {} ítems, {} recetas, {} loot_tables, {} entidades",
            self.blocks.len(),
            self.items.len(),
            self.recipes.len(),
            self.loot_tables.len(),
            self.entities.len()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn build_test_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut archive = Vec::new();
        let mut cd = Vec::new();
        for (name, data) in entries {
            let local_off = archive.len() as u32;
            let nb = name.as_bytes();
            archive.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            archive.extend_from_slice(&20u16.to_le_bytes());
            archive.extend_from_slice(&0u16.to_le_bytes());
            archive.extend_from_slice(&0u16.to_le_bytes()); // store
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
    fn mcaddon_loads_blocks_items_recipes_loot_entities_and_blocks_traversal() {
        let bp_manifest = br#"{
            "format_version": 2,
            "header": { "name": "Test BP", "uuid": "11111111-2222-3333-4444-555555555555", "version": [1,0,0] },
            "modules": [{ "type": "data", "uuid": "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee", "version": [1,0,0] }]
        }"#;
        let block_json = br#"{
            "minecraft:block": {
                "description": { "identifier": "demo:ruby_ore" },
                "components": { "minecraft:destroy_time": 3.0, "minecraft:light_emission": 7 }
            }
        }"#;
        let item_json = br#"{
            "minecraft:item": {
                "description": { "identifier": "demo:ruby" },
                "components": { "minecraft:max_stack_size": 64, "minecraft:damage": 5, "minecraft:food": { "nutrition": 4 } }
            }
        }"#;
        let recipe_json = br#"{
            "minecraft:recipe_shapeless": {
                "description": { "identifier": "demo:ruby_craft" },
                "ingredients": [{ "item": "demo:ruby" }],
                "result": { "item": "demo:ruby", "count": 2 }
            }
        }"#;
        let loot_json = br#"{
            "pools": [{ "rolls": 2, "entries": [{ "type": "item", "name": "demo:ruby", "weight": 10 }] }]
        }"#;
        let entity_json = br#"{
            "minecraft:entity": {
                "description": { "identifier": "demo:golem" },
                "components": {
                    "minecraft:health": { "max": 40.0 },
                    "minecraft:movement": { "value": 0.3 },
                    "minecraft:attack": { "damage": 6.0 }
                }
            }
        }"#;

        let mcaddon = build_test_zip(&[
            ("behavior_pack/manifest.json", bp_manifest),
            ("behavior_pack/blocks/ruby_ore.json", block_json),
            ("behavior_pack/items/ruby.json", item_json),
            ("behavior_pack/recipes/ruby.json", recipe_json),
            ("behavior_pack/loot_tables/entities/golem.json", loot_json),
            ("behavior_pack/entities/golem.json", entity_json),
        ]);

        let tmp = std::env::temp_dir().join("bedrockdroid_test_mcaddon_ola24");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("addons")).unwrap();
        let mut f = std::fs::File::create(tmp.join("addons").join("demo.mcaddon")).unwrap();
        f.write_all(&mcaddon).unwrap();

        let pack_reg = PackRegistry::scan(&tmp);
        assert_eq!(pack_reg.packs.len(), 1);
        assert_eq!(pack_reg.packs[0].kind, PackKind::Behavior);

        let addons = AddonRegistry::load_from_pack_registry(&pack_reg, &tmp);
        assert_eq!(addons.blocks["demo:ruby_ore"].light_emission, 7);
        assert_eq!(addons.items["demo:ruby"].damage, 5);
        assert_eq!(addons.recipes.len(), 1);
        assert!(crate::crafting::custom_recipes_count() >= 1);
        assert_eq!(addons.roll_loot("entities/golem", 1).len(), 2);
        assert!(addons.entities["demo:golem"].is_hostile);

        let mut ew = EntityWorld::new();
        let spawned = addons
            .spawn_custom_entity(&mut ew, "demo:golem", 0.0, 64.0, 0.0)
            .expect("custom entity spawned");
        assert_eq!(spawned.entity_type, "demo:golem");

        // Anti-traversal en ZIP
        let evil_zip = build_test_zip(&[("../escape.json", b"{}")]);
        assert!(extract_all_zip_entries_safe(&evil_zip).is_err());

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
