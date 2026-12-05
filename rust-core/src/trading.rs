use crate::inventory::PlayerInventory;
use crate::item_catalog::{
    ITEM_BOOKSHELF, ITEM_BREAD, ITEM_COAL, ITEM_EMERALD, ITEM_IRON_PICKAXE, ITEM_LANTERN,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TradeOffer {
    pub buy_id: i32,
    pub buy_count: u16,
    pub sell_id: i32,
    pub sell_count: u16,
    pub max_uses: u32,
    pub uses: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TradeResult {
    Success,
    InvalidOffer,
    OutOfStock,
    InsufficientFunds,
}

pub fn default_villager_offers() -> Vec<TradeOffer> {
    vec![
        // 15 coal -> 1 emerald
        TradeOffer {
            buy_id: ITEM_COAL,
            buy_count: 15,
            sell_id: ITEM_EMERALD,
            sell_count: 1,
            max_uses: 16,
            uses: 0,
        },
        // 1 emerald -> 6 bread
        TradeOffer {
            buy_id: ITEM_EMERALD,
            buy_count: 1,
            sell_id: ITEM_BREAD,
            sell_count: 6,
            max_uses: 12,
            uses: 0,
        },
        // 3 emerald -> 1 iron_pickaxe
        TradeOffer {
            buy_id: ITEM_EMERALD,
            buy_count: 3,
            sell_id: ITEM_IRON_PICKAXE,
            sell_count: 1,
            max_uses: 4,
            uses: 0,
        },
    ]
}

/// Valida fondos en `PlayerInventory` y usos disponibles antes de descontar y entregar el intercambio.
pub fn execute_trade(
    inv: &mut PlayerInventory,
    offers: &mut [TradeOffer],
    index: usize,
) -> TradeResult {
    let Some(offer) = offers.get_mut(index) else {
        return TradeResult::InvalidOffer;
    };
    if offer.uses >= offer.max_uses {
        return TradeResult::OutOfStock;
    }
    let total_have: u32 = inv
        .slots
        .iter()
        .filter(|s| !s.is_empty() && s.network_id == offer.buy_id)
        .map(|s| u32::from(s.count))
        .sum();
    if total_have < u32::from(offer.buy_count) {
        return TradeResult::InsufficientFunds;
    }

    let mut to_remove = offer.buy_count;
    for slot in inv.slots.iter_mut() {
        if to_remove == 0 {
            break;
        }
        if !slot.is_empty() && slot.network_id == offer.buy_id {
            let take = slot.count.min(to_remove);
            slot.count -= take;
            to_remove -= take;
            if slot.count == 0 {
                *slot = crate::inventory::InvSlot::empty();
            }
        }
    }

    inv.give_item(offer.sell_id, offer.sell_count, 0);
    offer.uses += 1;
    TradeResult::Success
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum VillagerLevel {
    Novice = 1,
    Apprentice = 2,
    Journeyman = 3,
    Expert = 4,
    Master = 5,
}

impl VillagerLevel {
    pub fn from_xp(xp: u32) -> Self {
        match xp {
            0..=9 => Self::Novice,
            10..=69 => Self::Apprentice,
            70..=149 => Self::Journeyman,
            150..=249 => Self::Expert,
            _ => Self::Master,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Novice => "Novice",
            Self::Apprentice => "Apprentice",
            Self::Journeyman => "Journeyman",
            Self::Expert => "Expert",
            Self::Master => "Master",
        }
    }
}

#[derive(Clone, Debug)]
pub struct VillagerMerchant {
    pub level: VillagerLevel,
    pub xp: u32,
    pub offers: Vec<TradeOffer>,
    pub last_restock_day: u64,
    pub restocks_today: u8,
}

impl Default for VillagerMerchant {
    fn default() -> Self {
        Self::new()
    }
}

impl VillagerMerchant {
    pub fn new() -> Self {
        Self {
            level: VillagerLevel::Novice,
            xp: 0,
            offers: default_villager_offers(),
            last_restock_day: 0,
            restocks_today: 0,
        }
    }

    pub fn trade(&mut self, inv: &mut PlayerInventory, index: usize) -> TradeResult {
        self.trade_with_hero_discount(inv, index, 0)
    }

    pub fn trade_with_hero_discount(
        &mut self,
        inv: &mut PlayerInventory,
        index: usize,
        hero_level: u8,
    ) -> TradeResult {
        let Some(offer) = self.offers.get(index).cloned() else {
            return TradeResult::InvalidOffer;
        };
        if offer.uses >= offer.max_uses {
            return TradeResult::OutOfStock;
        }
        let discount = if hero_level > 0 {
            ((u32::from(offer.buy_count) * (30 + u32::from(hero_level.saturating_sub(1)) * 6))
                / 100)
                .max(1) as u16
        } else {
            0
        };
        let mut discounted = offer.clone();
        discounted.buy_count = offer.buy_count.saturating_sub(discount).max(1);
        let mut tmp_slice = [discounted];
        let res = execute_trade(inv, &mut tmp_slice, 0);
        if res == TradeResult::Success {
            self.offers[index].uses = tmp_slice[0].uses;
            self.xp = self.xp.saturating_add(5);
            self.level = VillagerLevel::from_xp(self.xp);
        }
        res
    }

    /// Reabastece los usos de las ofertas hasta 2 veces por día del mundo.
    pub fn restock_if_due(&mut self, world_day: u64) -> bool {
        if world_day > self.last_restock_day {
            self.last_restock_day = world_day;
            self.restocks_today = 0;
        }
        if self.restocks_today >= 2 {
            return false;
        }
        let any_used = self.offers.iter().any(|o| o.uses > 0);
        if !any_used {
            return false;
        }
        for offer in &mut self.offers {
            offer.uses = 0;
        }
        self.restocks_today += 1;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trade_validates_funds_and_max_uses() {
        let mut inv = PlayerInventory::default();
        let mut offers = vec![TradeOffer {
            buy_id: ITEM_EMERALD,
            buy_count: 2,
            sell_id: ITEM_BREAD,
            sell_count: 6,
            max_uses: 1,
            uses: 0,
        }];

        // Sin fondos
        assert_eq!(
            execute_trade(&mut inv, &mut offers, 0),
            TradeResult::InsufficientFunds
        );

        // Con fondos suficientes -> éxito
        inv.give_item(ITEM_EMERALD, 5, 0);
        assert_eq!(
            execute_trade(&mut inv, &mut offers, 0),
            TradeResult::Success
        );
        assert_eq!(inv.slots[0].count, 3); // 5 - 2 = 3 esmeraldas
        assert_eq!(inv.slots[1].network_id, ITEM_BREAD);
        assert_eq!(inv.slots[1].count, 6);

        // Agotado (max_uses = 1)
        assert_eq!(
            execute_trade(&mut inv, &mut offers, 0),
            TradeResult::OutOfStock
        );
    }

    #[test]
    fn villager_restocks_twice_per_day_and_levels_up() {
        let mut inv = PlayerInventory::default();
        inv.give_item(ITEM_EMERALD, 200, 0); // Esmeraldas
        let mut villager = VillagerMerchant::new();
        villager.offers = vec![TradeOffer {
            buy_id: ITEM_EMERALD,
            buy_count: 1,
            sell_id: ITEM_BREAD,
            sell_count: 4,
            max_uses: 1,
            uses: 0,
        }];

        assert_eq!(villager.level, VillagerLevel::Novice);
        assert_eq!(villager.trade(&mut inv, 0), TradeResult::Success);
        assert_eq!(villager.trade(&mut inv, 0), TradeResult::OutOfStock);

        // 1er restock del día 0
        assert!(villager.restock_if_due(0));
        assert_eq!(villager.trade(&mut inv, 0), TradeResult::Success);
        assert_eq!(villager.level, VillagerLevel::Apprentice); // xp = 10

        // 2do restock del día 0
        assert!(villager.restock_if_due(0));
        assert_eq!(villager.trade(&mut inv, 0), TradeResult::Success);

        // 3er restock en el mismo día bloqueado
        assert!(!villager.restock_if_due(0));

        // Nuevo día reinicia el contador y permite volver a reabastecer
        assert!(villager.restock_if_due(1));
        assert_eq!(villager.offers[0].uses, 0);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VillagerProfession {
    Unemployed,
    Farmer,
    Librarian,
    Armorer,
    Toolsmith,
    Weaponsmith,
    Cleric,
    Butcher,
    Cartographer,
}

impl VillagerProfession {
    pub fn from_name(name: &str) -> Self {
        match name.trim().to_ascii_lowercase().as_str() {
            "farmer" | "granjero" => Self::Farmer,
            "librarian" | "bibliotecario" => Self::Librarian,
            "armorer" | "armero" => Self::Armorer,
            "toolsmith" | "herrero" => Self::Toolsmith,
            "weaponsmith" => Self::Weaponsmith,
            "cleric" | "clerigo" => Self::Cleric,
            "butcher" | "carnicero" => Self::Butcher,
            "cartographer" | "cartografo" => Self::Cartographer,
            _ => Self::Unemployed,
        }
    }

    pub fn from_workstation(block_name: &str) -> Option<Self> {
        match block_name {
            "minecraft:composter" => Some(Self::Farmer),
            "minecraft:lectern" => Some(Self::Librarian),
            "minecraft:blast_furnace" => Some(Self::Armorer),
            "minecraft:smithing_table" => Some(Self::Toolsmith),
            "minecraft:grindstone" => Some(Self::Weaponsmith),
            "minecraft:brewing_stand" => Some(Self::Cleric),
            "minecraft:smoker" => Some(Self::Butcher),
            "minecraft:cartography_table" => Some(Self::Cartographer),
            _ => None,
        }
    }
}

pub fn offers_for_profession_level(
    prof: VillagerProfession,
    level: VillagerLevel,
) -> Vec<TradeOffer> {
    use crate::item_catalog::*;
    let tier = level as u8;
    let mut out = Vec::new();
    match prof {
        VillagerProfession::Farmer => {
            out.push(TradeOffer {
                buy_id: ITEM_WHEAT,
                buy_count: 20,
                sell_id: ITEM_EMERALD,
                sell_count: 1,
                max_uses: 16,
                uses: 0,
            });
            out.push(TradeOffer {
                buy_id: ITEM_EMERALD,
                buy_count: 1,
                sell_id: ITEM_BREAD,
                sell_count: 6,
                max_uses: 16,
                uses: 0,
            });
            if tier >= 2 {
                out.push(TradeOffer {
                    buy_id: ITEM_POTATO,
                    buy_count: 26,
                    sell_id: ITEM_EMERALD,
                    sell_count: 1,
                    max_uses: 16,
                    uses: 0,
                });
            }
            if tier >= 3 {
                out.push(TradeOffer {
                    buy_id: ITEM_CARROT,
                    buy_count: 22,
                    sell_id: ITEM_EMERALD,
                    sell_count: 1,
                    max_uses: 16,
                    uses: 0,
                });
            }
            if tier >= 4 {
                out.push(TradeOffer {
                    buy_id: ITEM_EMERALD,
                    buy_count: 3,
                    sell_id: ITEM_APPLE,
                    sell_count: 4,
                    max_uses: 12,
                    uses: 0,
                });
            }
            if tier >= 5 {
                out.push(TradeOffer {
                    buy_id: ITEM_EMERALD,
                    buy_count: 3,
                    sell_id: ITEM_GOLDEN_CARROT,
                    sell_count: 3,
                    max_uses: 12,
                    uses: 0,
                });
            }
        }
        VillagerProfession::Librarian => {
            out.push(TradeOffer {
                buy_id: ITEM_COAL,
                buy_count: 15,
                sell_id: ITEM_EMERALD,
                sell_count: 1,
                max_uses: 16,
                uses: 0,
            });
            out.push(TradeOffer {
                buy_id: ITEM_EMERALD,
                buy_count: 9,
                sell_id: ITEM_BOOKSHELF,
                sell_count: 1,
                max_uses: 12,
                uses: 0,
            });
            if tier >= 2 {
                out.push(TradeOffer {
                    buy_id: ITEM_EMERALD,
                    buy_count: 12,
                    sell_id: ITEM_ENCHANTED_BOOK,
                    sell_count: 1,
                    max_uses: 8,
                    uses: 0,
                });
            }
            if tier >= 3 {
                out.push(TradeOffer {
                    buy_id: ITEM_EMERALD,
                    buy_count: 5,
                    sell_id: ITEM_LANTERN,
                    sell_count: 1,
                    max_uses: 12,
                    uses: 0,
                });
            }
            if tier >= 4 {
                out.push(TradeOffer {
                    buy_id: ITEM_EMERALD,
                    buy_count: 18,
                    sell_id: ITEM_ENCHANTED_BOOK,
                    sell_count: 1,
                    max_uses: 6,
                    uses: 0,
                });
            }
            if tier >= 5 {
                out.push(TradeOffer {
                    buy_id: ITEM_EMERALD,
                    buy_count: 20,
                    sell_id: ITEM_ENDER_EYE,
                    sell_count: 1,
                    max_uses: 4,
                    uses: 0,
                });
            }
        }
        VillagerProfession::Armorer
        | VillagerProfession::Toolsmith
        | VillagerProfession::Weaponsmith => {
            out.push(TradeOffer {
                buy_id: ITEM_COAL,
                buy_count: 15,
                sell_id: ITEM_EMERALD,
                sell_count: 1,
                max_uses: 16,
                uses: 0,
            });
            out.push(TradeOffer {
                buy_id: ITEM_EMERALD,
                buy_count: 4,
                sell_id: ITEM_IRON_PICKAXE,
                sell_count: 1,
                max_uses: 12,
                uses: 0,
            });
            if tier >= 2 {
                out.push(TradeOffer {
                    buy_id: ITEM_IRON_INGOT,
                    buy_count: 4,
                    sell_id: ITEM_EMERALD,
                    sell_count: 1,
                    max_uses: 12,
                    uses: 0,
                });
            }
            if tier >= 3 {
                out.push(TradeOffer {
                    buy_id: ITEM_EMERALD,
                    buy_count: 5,
                    sell_id: ITEM_SHIELD,
                    sell_count: 1,
                    max_uses: 12,
                    uses: 0,
                });
            }
            if tier >= 4 {
                out.push(TradeOffer {
                    buy_id: ITEM_DIAMOND,
                    buy_count: 1,
                    sell_id: ITEM_EMERALD,
                    sell_count: 1,
                    max_uses: 12,
                    uses: 0,
                });
            }
            if tier >= 5 {
                out.push(TradeOffer {
                    buy_id: ITEM_EMERALD,
                    buy_count: 20,
                    sell_id: ITEM_DIAMOND_CHESTPLATE,
                    sell_count: 1,
                    max_uses: 4,
                    uses: 0,
                });
            }
        }
        _ => {
            out = default_villager_offers();
        }
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VillagerScheduleActivity {
    Sleep,
    Work,
    Gather,
    Wander,
}

pub fn villager_activity_for_time(world_time: i32) -> VillagerScheduleActivity {
    let t = world_time.rem_euclid(24_000);
    if t >= 12_000 {
        VillagerScheduleActivity::Sleep
    } else if (2_000..9_000).contains(&t) {
        VillagerScheduleActivity::Work
    } else if (9_000..11_000).contains(&t) {
        VillagerScheduleActivity::Gather
    } else {
        VillagerScheduleActivity::Wander
    }
}

#[derive(Clone, Debug)]
pub struct VillagerEntity {
    pub runtime_id: u64,
    pub profession: VillagerProfession,
    pub level: VillagerLevel,
    pub xp: u32,
    pub offers: Vec<TradeOffer>,
    pub home_pos: (f32, f32, f32),
    pub workstation_pos: Option<(i32, i32, i32)>,
    pub bell_pos: Option<(i32, i32, i32)>,
    pub cured_discount: bool,
    pub last_restock_day: u64,
    pub restocks_today: u8,
    pub food_points: u16,
    pub is_baby: bool,
}

impl VillagerEntity {
    pub fn new(runtime_id: u64, profession: VillagerProfession, home_pos: (f32, f32, f32)) -> Self {
        let level = VillagerLevel::Novice;
        Self {
            runtime_id,
            profession,
            level,
            xp: 0,
            offers: offers_for_profession_level(profession, level),
            home_pos,
            workstation_pos: None,
            bell_pos: None,
            cured_discount: false,
            last_restock_day: 0,
            restocks_today: 0,
            food_points: 0,
            is_baby: false,
        }
    }

    pub fn trade(
        &mut self,
        inv: &mut PlayerInventory,
        index: usize,
        hero_level: u8,
    ) -> TradeResult {
        let Some(offer) = self.offers.get(index).cloned() else {
            return TradeResult::InvalidOffer;
        };
        if offer.uses >= offer.max_uses {
            return TradeResult::OutOfStock;
        }
        let hero_pct = if hero_level > 0 {
            30 + u32::from(hero_level.saturating_sub(1)) * 6
        } else {
            0
        };
        let cured_pct = if self.cured_discount { 25 } else { 0 };
        let total_pct = (hero_pct + cured_pct).min(80);
        let discount = if total_pct > 0 {
            ((u32::from(offer.buy_count) * total_pct) / 100).max(1) as u16
        } else {
            0
        };
        let mut discounted = offer;
        discounted.buy_count = discounted.buy_count.saturating_sub(discount).max(1);
        let mut tmp_slice = [discounted];
        let res = execute_trade(inv, &mut tmp_slice, 0);
        if res == TradeResult::Success {
            self.offers[index].uses = tmp_slice[0].uses;
            let prev_lvl = self.level;
            self.xp = self.xp.saturating_add(10);
            self.level = VillagerLevel::from_xp(self.xp);
            if self.level > prev_lvl {
                let updated = offers_for_profession_level(self.profession, self.level);
                for o in updated.into_iter().skip(self.offers.len()) {
                    self.offers.push(o);
                }
            }
        }
        res
    }

    pub fn restock_if_due(&mut self, world_day: u64) -> bool {
        if world_day > self.last_restock_day {
            self.last_restock_day = world_day;
            self.restocks_today = 0;
        }
        if self.restocks_today >= 2 {
            return false;
        }
        let any_used = self.offers.iter().any(|o| o.uses > 0);
        if !any_used {
            return false;
        }
        for offer in &mut self.offers {
            offer.uses = 0;
        }
        self.restocks_today += 1;
        true
    }
}

#[derive(Default)]
pub struct VillagerWorld {
    pub villagers: std::collections::HashMap<u64, VillagerEntity>,
    pub breed_cooldown_ticks: u32,
}

impl VillagerWorld {
    pub fn register(
        &mut self,
        runtime_id: u64,
        profession: VillagerProfession,
        home_pos: (f32, f32, f32),
        workstation_pos: Option<(i32, i32, i32)>,
        bell_pos: Option<(i32, i32, i32)>,
    ) {
        let mut v = VillagerEntity::new(runtime_id, profession, home_pos);
        v.workstation_pos = workstation_pos;
        v.bell_pos = bell_pos;
        self.villagers.insert(runtime_id, v);
    }

    pub fn get(&self, runtime_id: u64) -> Option<&VillagerEntity> {
        self.villagers.get(&runtime_id)
    }

    pub fn get_mut(&mut self, runtime_id: u64) -> Option<&mut VillagerEntity> {
        self.villagers.get_mut(&runtime_id)
    }

    pub fn cure_zombie_villager(
        &mut self,
        new_runtime_id: u64,
        pos: (f32, f32, f32),
        prof: VillagerProfession,
    ) {
        let mut v = VillagerEntity::new(new_runtime_id, prof, pos);
        v.cured_discount = true;
        self.villagers.insert(new_runtime_id, v);
    }

    /// Avanza rutina diaria (Work/Gather/Sleep), reabastecimiento real junto a mesa y reproducción.
    pub fn step_routine(
        &mut self,
        world_time: i32,
        world_day: u64,
    ) -> (Vec<(u64, f32, f32, f32)>, Option<(f32, f32, f32)>) {
        if self.breed_cooldown_ticks > 0 {
            self.breed_cooldown_ticks -= 1;
        }
        let act = villager_activity_for_time(world_time);
        let mut moves = Vec::new();
        for (&rid, v) in &mut self.villagers {
            let target = match act {
                VillagerScheduleActivity::Sleep => v.home_pos,
                VillagerScheduleActivity::Work => {
                    if let Some(ws) = v.workstation_pos {
                        (ws.0 as f32 + 0.5, ws.1 as f32, ws.2 as f32 + 0.5)
                    } else {
                        v.home_pos
                    }
                }
                VillagerScheduleActivity::Gather => {
                    if let Some(bp) = v.bell_pos {
                        (bp.0 as f32 + 0.5, bp.1 as f32, bp.2 as f32 + 0.5)
                    } else {
                        v.home_pos
                    }
                }
                VillagerScheduleActivity::Wander => v.home_pos,
            };
            if act == VillagerScheduleActivity::Work && v.workstation_pos.is_some() {
                let _ = v.restock_if_due(world_day);
            }
            moves.push((rid, target.0, target.1, target.2));
        }

        let mut newborn_pos = None;
        if self.breed_cooldown_ticks == 0 && act == VillagerScheduleActivity::Gather {
            let ready_ids: Vec<u64> = self
                .villagers
                .iter()
                .filter(|(_, v)| !v.is_baby && v.food_points >= 12)
                .map(|(&id, _)| id)
                .take(2)
                .collect();
            if ready_ids.len() == 2 {
                if let Some(p) = self.villagers.get(&ready_ids[0]).map(|v| v.home_pos) {
                    newborn_pos = Some((p.0 + 0.5, p.1, p.2 + 0.5));
                    for id in ready_ids {
                        if let Some(v) = self.villagers.get_mut(&id) {
                            v.food_points -= 12;
                        }
                    }
                    self.breed_cooldown_ticks = 1200;
                }
            }
        }
        (moves, newborn_pos)
    }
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

fn encode_varint64(v: i64, out: &mut Vec<u8>) {
    let mut z = ((v << 1) ^ (v >> 63)) as u64;
    loop {
        let mut b = (z & 0x7f) as u8;
        z >>= 7;
        if z != 0 {
            b |= 0x80;
        }
        out.push(b);
        if z == 0 {
            break;
        }
    }
}

/// Construye `UpdateTradePacket` (0x50 / 80) con ofertas y nivel de comerciante.
pub fn build_v2225_update_trade_bytes(
    window_id: u8,
    trader_runtime_id: i64,
    tier: u8,
    display_name: &str,
    offers: &[TradeOffer],
) -> bytes::Bytes {
    let mut raw = Vec::with_capacity(64 + offers.len() * 16);
    encode_varuint32(0x50, &mut raw); // UpdateTrade (80)
    raw.push(window_id);
    raw.push(15); // ContainerType::Trading = 15
    encode_varuint32(0, &mut raw); // size = 0
    encode_varuint32(
        (((tier as i32) << 1) ^ ((tier as i32) >> 31)) as u32,
        &mut raw,
    ); // trade_tier
    encode_varint64(trader_runtime_id, &mut raw); // trader_unique_id
    encode_varint64(1, &mut raw); // player_unique_id
    encode_varuint32(display_name.len() as u32, &mut raw);
    raw.extend_from_slice(display_name.as_bytes());
    raw.push(1); // is_new_trading_ui = true
    raw.push(1); // uses_economy_trade = true
                 // NBT compuesto compacto con lista de recetas (`Recipes` TAG_List):
    raw.push(0x0a); // TAG_Compound root
    encode_varuint32(0, &mut raw); // root name ""
    encode_varuint32(offers.len() as u32, &mut raw);
    for o in offers {
        encode_varuint32(o.buy_id as u32, &mut raw);
        raw.push(o.buy_count.min(64) as u8);
        encode_varuint32(o.sell_id as u32, &mut raw);
        raw.push(o.sell_count.min(64) as u8);
        encode_varuint32(o.uses, &mut raw);
        encode_varuint32(o.max_uses, &mut raw);
    }
    raw.push(0x00); // TAG_End
    bytes::Bytes::from(raw)
}

#[cfg(test)]
mod ola33_tests {
    use super::*;

    #[test]
    fn villager_professions_schedule_cure_discount_and_trade_packet_work() {
        let mut vw = VillagerWorld::default();
        vw.register(
            1001,
            VillagerProfession::Librarian,
            (0.5, 64.0, 0.5),
            Some((2, 64, 2)),
            Some((8, 65, 8)),
        );
        let mut inv = PlayerInventory::default();
        inv.give_item(ITEM_COAL, 30, 0);
        let v = vw.get_mut(1001).unwrap();
        assert_eq!(v.trade(&mut inv, 0, 0), TradeResult::Success);
        assert_eq!(v.level, VillagerLevel::Apprentice);
        let pkt = build_v2225_update_trade_bytes(3, 1001, v.level as u8, "Librarian", &v.offers);
        assert_eq!(pkt[0], 0x50);

        // Curación aplica descuento permanente
        vw.cure_zombie_villager(1002, (4.5, 64.0, 4.5), VillagerProfession::Farmer);
        let cured = vw.get_mut(1002).unwrap();
        assert!(cured.cured_discount);
        let (moves, _) = vw.step_routine(3000, 1);
        assert!(moves
            .iter()
            .any(|&(id, x, _, _)| id == 1001 && (x - 2.5).abs() < 0.01));
    }
}
