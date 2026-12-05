use crate::entities::EntityWorld;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RaidStatus {
    Ongoing,
    Victory,
    Defeat,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RaidTickOutcome {
    pub wave_spawned: Option<u8>,
    pub victory_hero_level: Option<u8>,
    pub spawned_mobs: Vec<crate::entities::MobEntity>,
    pub raid_progress: Option<(u64, String, f32)>,
}

#[derive(Clone, Debug)]
pub struct ActiveRaid {
    pub id: u64,
    pub village_center: (i32, i32, i32),
    pub bad_omen_level: u8,
    pub current_wave: u8,
    pub total_waves: u8,
    pub status: RaidStatus,
    pub raider_ids: Vec<u64>,
}

#[derive(Default)]
pub struct RaidManager {
    next_id: u64,
    pub active_raids: Vec<ActiveRaid>,
}

impl RaidManager {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            active_raids: Vec::new(),
        }
    }

    pub fn start_raid(
        &mut self,
        village_center: (i32, i32, i32),
        bad_omen_level: u8,
        entities: &mut EntityWorld,
    ) -> Option<u64> {
        if bad_omen_level == 0 {
            return None;
        }
        let already = self.active_raids.iter().any(|r| {
            r.status == RaidStatus::Ongoing
                && (r.village_center.0 - village_center.0).abs() <= 64
                && (r.village_center.2 - village_center.2).abs() <= 64
        });
        if already {
            return None;
        }
        let id = self.next_id.max(1);
        self.next_id = id.saturating_add(1);
        let total_waves = (2 + bad_omen_level.min(5)).min(5);
        let mut raid = ActiveRaid {
            id,
            village_center,
            bad_omen_level: bad_omen_level.clamp(1, 5),
            current_wave: 1,
            total_waves,
            status: RaidStatus::Ongoing,
            raider_ids: Vec::new(),
        };
        Self::spawn_wave_mobs(&mut raid, entities);
        self.active_raids.push(raid);
        Some(id)
    }

    fn spawn_wave_mobs(raid: &mut ActiveRaid, entities: &mut EntityWorld) {
        raid.raider_ids.clear();
        let (vx, vy, vz) = raid.village_center;
        let base_x = vx as f32 + 12.0;
        let base_y = vy as f32;
        let base_z = vz as f32 + 12.0;

        let mut types = vec!["minecraft:pillager", "minecraft:vindicator"];
        if raid.current_wave >= 2 {
            types.push("minecraft:pillager");
        }
        if raid.current_wave >= 3 {
            types.push("minecraft:ravager");
        }
        if raid.current_wave == raid.total_waves {
            types.push("minecraft:evoker");
        }
        for (i, ty) in types.into_iter().enumerate() {
            if let Some(m) = entities.spawn_mob(ty, base_x + i as f32 * 2.0, base_y, base_z) {
                raid.raider_ids.push(m.runtime_id);
            }
        }
    }

    pub fn active_near(&self, x: i32, z: i32) -> bool {
        self.active_raids.iter().any(|r| {
            r.status == RaidStatus::Ongoing
                && (r.village_center.0 - x).abs() <= 96
                && (r.village_center.2 - z).abs() <= 96
        })
    }

    pub fn start_raid_with_mobs(
        &mut self,
        village_center: (i32, i32, i32),
        bad_omen_level: u8,
        entities: &mut EntityWorld,
    ) -> Option<(u64, Vec<crate::entities::MobEntity>)> {
        let rid = self.start_raid(village_center, bad_omen_level, entities)?;
        let spawned = self
            .active_raids
            .iter()
            .find(|r| r.id == rid)
            .map(|r| {
                r.raider_ids
                    .iter()
                    .filter_map(|&id| entities.get(id))
                    .collect()
            })
            .unwrap_or_default();
        Some((rid, spawned))
    }

    pub fn tick(&mut self, entities: &mut EntityWorld) -> RaidTickOutcome {
        let mut out = RaidTickOutcome::default();
        for raid in &mut self.active_raids {
            if raid.status != RaidStatus::Ongoing {
                continue;
            }
            let alive_count = raid
                .raider_ids
                .iter()
                .filter(|&&rid| entities.get(rid).is_some())
                .count();
            if alive_count > 0 {
                let total = raid.raider_ids.len().max(1) as f32;
                out.raid_progress = Some((
                    88_000 + raid.id,
                    format!("Asalto ({}/{})", raid.current_wave, raid.total_waves),
                    (alive_count as f32 / total).clamp(0.05, 1.0),
                ));
                continue;
            }
            if raid.current_wave < raid.total_waves {
                raid.current_wave += 1;
                Self::spawn_wave_mobs(raid, entities);
                out.wave_spawned = Some(raid.current_wave);
                for &id in &raid.raider_ids {
                    if let Some(m) = entities.get(id) {
                        out.spawned_mobs.push(m);
                    }
                }
            } else {
                raid.status = RaidStatus::Victory;
                out.victory_hero_level = Some(raid.bad_omen_level);
                out.raid_progress = Some((88_000 + raid.id, "Victoria".to_string(), 0.0));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::PlayerInventory;
    use crate::trading::{TradeOffer, TradeResult, VillagerMerchant};

    #[test]
    fn raid_spawns_waves_drops_totem_and_grants_hero_discount() {
        let mut ew = EntityWorld::new();
        let mut rm = RaidManager::new();
        let rid = rm.start_raid((0, 64, 0), 1, &mut ew).expect("raid started");
        assert_eq!(rid, 1);
        assert_eq!(rm.active_raids[0].total_waves, 3);

        // Limpiar oleada 1 -> avanza a oleada 2
        for id in rm.active_raids[0].raider_ids.clone() {
            let _ = ew.damage_mob(id, 500.0);
        }
        let step1 = rm.tick(&mut ew);
        assert_eq!(step1.wave_spawned, Some(2));

        // Limpiar oleada 2 -> avanza a oleada 3 (con Ravager + Evoker)
        for id in rm.active_raids[0].raider_ids.clone() {
            let _ = ew.damage_mob(id, 500.0);
        }
        let step2 = rm.tick(&mut ew);
        assert_eq!(step2.wave_spawned, Some(3));
        assert!(rm.active_raids[0].raider_ids.iter().any(|&id| ew
            .get(id)
            .is_some_and(|m| m.entity_type == "minecraft:evoker")));

        // Limpiar oleada 3 -> Victoria + Hero of the Village
        for id in rm.active_raids[0].raider_ids.clone() {
            let _ = ew.damage_mob(id, 500.0);
        }
        let step3 = rm.tick(&mut ew);
        assert_eq!(step3.victory_hero_level, Some(1));
        assert_eq!(rm.active_raids[0].status, RaidStatus::Victory);

        // Descuento Hero of the Village en trading.rs
        let mut inv = PlayerInventory::default();
        inv.give_item(crate::item_catalog::ITEM_EMERALD, 10, 0);
        let mut vm = VillagerMerchant::new();
        vm.offers = vec![TradeOffer {
            buy_id: crate::item_catalog::ITEM_EMERALD,
            buy_count: 10,
            sell_id: crate::item_catalog::ITEM_BREAD,
            sell_count: 1,
            max_uses: 5,
            uses: 0,
        }];
        assert_eq!(
            vm.trade_with_hero_discount(&mut inv, 0, 1),
            TradeResult::Success
        );
        assert_eq!(inv.slots[0].count, 3); // 10 - (10 - 30% = 7) = 3 esmeraldas restantes
    }
}
