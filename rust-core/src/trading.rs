use crate::inventory::PlayerInventory;
use crate::item_catalog::{
    ITEM_ARROW, ITEM_BOOK, ITEM_BREAD, ITEM_COAL, ITEM_DIAMOND, ITEM_EMERALD, ITEM_ENCHANTED_BOOK,
    ITEM_FLINT, ITEM_GLASS_BOTTLE, ITEM_GOLD_INGOT, ITEM_IRON_PICKAXE, ITEM_WHEAT,
};
use bytes::Bytes;
use std::collections::HashMap;
use std::net::SocketAddr;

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
        TradeOffer {
            buy_id: ITEM_COAL,
            buy_count: 15,
            sell_id: ITEM_EMERALD,
            sell_count: 1,
            max_uses: 16,
            uses: 0,
        },
        TradeOffer {
            buy_id: ITEM_EMERALD,
            buy_count: 1,
            sell_id: ITEM_BREAD,
            sell_count: 6,
            max_uses: 12,
            uses: 0,
        },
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

fn can_fit_reward(inv: &PlayerInventory, sell_id: i32, sell_count: u16) -> bool {
    if sell_count == 0 {
        return true;
    }
    let mut rem = sell_count;
    for slot in &inv.slots {
        if slot.is_empty() {
            rem = rem.saturating_sub(64);
        } else if slot.network_id == sell_id && slot.count < 64 {
            rem = rem.saturating_sub(64 - slot.count);
        }
        if rem == 0 {
            return true;
        }
    }
    false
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
    if !can_fit_reward(inv, offer.sell_id, offer.sell_count) {
        return TradeResult::OutOfStock;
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VillagerProfession {
    Unemployed,
    Farmer,
    Librarian,
    Armorer,
    Toolsmith,
    Weaponsmith,
    Cleric,
    Butcher,
    Fisherman,
    Fletcher,
    Cartographer,
    Leatherworker,
    Mason,
    Shepherd,
}

impl VillagerProfession {
    pub fn from_workstation(block_name: &str) -> Option<Self> {
        match block_name.trim().to_ascii_lowercase().as_str() {
            "minecraft:composter" | "composter" => Some(Self::Farmer),
            "minecraft:lectern" | "lectern" => Some(Self::Librarian),
            "minecraft:blast_furnace" | "blast_furnace" => Some(Self::Armorer),
            "minecraft:smithing_table" | "smithing_table" => Some(Self::Toolsmith),
            "minecraft:grindstone" | "grindstone" => Some(Self::Weaponsmith),
            "minecraft:brewing_stand" | "brewing_stand" => Some(Self::Cleric),
            "minecraft:smoker" | "smoker" => Some(Self::Butcher),
            "minecraft:barrel" | "barrel" => Some(Self::Fisherman),
            "minecraft:fletching_table" | "fletching_table" => Some(Self::Fletcher),
            "minecraft:cartography_table" | "cartography_table" => Some(Self::Cartographer),
            "minecraft:cauldron" | "cauldron" => Some(Self::Leatherworker),
            "minecraft:stonecutter" | "stonecutter" => Some(Self::Mason),
            "minecraft:loom" | "loom" => Some(Self::Shepherd),
            _ => None,
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Unemployed => "Aldeano",
            Self::Farmer => "Granjero",
            Self::Librarian => "Bibliotecario",
            Self::Armorer => "Armero",
            Self::Toolsmith => "Herramientero",
            Self::Weaponsmith => "Armero de Armas",
            Self::Cleric => "Clérigo",
            Self::Butcher => "Carnicero",
            Self::Fisherman => "Pescador",
            Self::Fletcher => "Flechero",
            Self::Cartographer => "Cartógrafo",
            Self::Leatherworker => "Peletero",
            Self::Mason => "Albañil",
            Self::Shepherd => "Pastor",
        }
    }

    pub fn offers_for_level(self, level: VillagerLevel) -> Vec<TradeOffer> {
        let mut offers = match self {
            Self::Farmer => vec![
                TradeOffer {
                    buy_id: ITEM_WHEAT,
                    buy_count: 20,
                    sell_id: ITEM_EMERALD,
                    sell_count: 1,
                    max_uses: 16,
                    uses: 0,
                },
                TradeOffer {
                    buy_id: ITEM_EMERALD,
                    buy_count: 1,
                    sell_id: ITEM_BREAD,
                    sell_count: 6,
                    max_uses: 16,
                    uses: 0,
                },
            ],
            Self::Librarian => vec![
                TradeOffer {
                    buy_id: ITEM_BOOK,
                    buy_count: 4,
                    sell_id: ITEM_EMERALD,
                    sell_count: 1,
                    max_uses: 12,
                    uses: 0,
                },
                TradeOffer {
                    buy_id: ITEM_EMERALD,
                    buy_count: 8,
                    sell_id: ITEM_ENCHANTED_BOOK,
                    sell_count: 1,
                    max_uses: 4,
                    uses: 0,
                },
            ],
            Self::Armorer | Self::Toolsmith | Self::Weaponsmith => vec![
                TradeOffer {
                    buy_id: ITEM_COAL,
                    buy_count: 15,
                    sell_id: ITEM_EMERALD,
                    sell_count: 1,
                    max_uses: 16,
                    uses: 0,
                },
                TradeOffer {
                    buy_id: ITEM_EMERALD,
                    buy_count: 3,
                    sell_id: ITEM_IRON_PICKAXE,
                    sell_count: 1,
                    max_uses: 8,
                    uses: 0,
                },
            ],
            Self::Cleric => vec![
                TradeOffer {
                    buy_id: ITEM_EMERALD,
                    buy_count: 1,
                    sell_id: ITEM_GLASS_BOTTLE,
                    sell_count: 3,
                    max_uses: 12,
                    uses: 0,
                },
                TradeOffer {
                    buy_id: ITEM_GOLD_INGOT,
                    buy_count: 3,
                    sell_id: ITEM_EMERALD,
                    sell_count: 1,
                    max_uses: 12,
                    uses: 0,
                },
            ],
            Self::Fletcher => vec![
                TradeOffer {
                    buy_id: ITEM_FLINT,
                    buy_count: 14,
                    sell_id: ITEM_EMERALD,
                    sell_count: 1,
                    max_uses: 16,
                    uses: 0,
                },
                TradeOffer {
                    buy_id: ITEM_EMERALD,
                    buy_count: 1,
                    sell_id: ITEM_ARROW,
                    sell_count: 16,
                    max_uses: 12,
                    uses: 0,
                },
            ],
            _ => default_villager_offers(),
        };
        if level >= VillagerLevel::Journeyman {
            offers.push(TradeOffer {
                buy_id: ITEM_EMERALD,
                buy_count: 12,
                sell_id: ITEM_DIAMOND,
                sell_count: 1,
                max_uses: 4,
                uses: 0,
            });
        }
        offers
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VillagerScheduleActivity {
    Work,
    GatherAtBell,
    Sleep,
    Wander,
}

impl VillagerScheduleActivity {
    pub fn activity_for_time(world_time: i32) -> Self {
        match world_time.rem_euclid(24_000) {
            0..=8_999 => Self::Work,
            9_000..=11_999 => Self::GatherAtBell,
            12_000..=23_999 => Self::Sleep,
            _ => Self::Wander,
        }
    }
}

#[derive(Clone, Debug)]
pub struct VillagerMerchant {
    pub profession: VillagerProfession,
    pub level: VillagerLevel,
    pub xp: u32,
    pub offers: Vec<TradeOffer>,
    pub last_restock_day: u64,
    pub restocks_today: u8,
    pub workstation: Option<(i32, i32, i32)>,
    pub bed: Option<(i32, i32, i32)>,
    pub cured_discount: u16,
    pub food_points: u8,
}

impl Default for VillagerMerchant {
    fn default() -> Self {
        Self::new()
    }
}

impl VillagerMerchant {
    pub fn new() -> Self {
        Self {
            profession: VillagerProfession::Farmer,
            level: VillagerLevel::Novice,
            xp: 0,
            offers: default_villager_offers(),
            last_restock_day: 0,
            restocks_today: 0,
            workstation: None,
            bed: None,
            cured_discount: 0,
            food_points: 0,
        }
    }

    pub fn set_profession(
        &mut self,
        profession: VillagerProfession,
        workstation: Option<(i32, i32, i32)>,
    ) {
        self.profession = profession;
        self.workstation = workstation;
        self.offers = profession.offers_for_level(self.level);
    }

    /// Cura un aldeano zombi con manzana dorada + efecto Weakness otorgando descuento permanente.
    pub fn cure_zombie_villager(&mut self, has_weakness: bool, has_golden_apple: bool) -> bool {
        if !has_weakness || !has_golden_apple {
            return false;
        }
        self.cured_discount = self.cured_discount.saturating_add(5).min(15);
        true
    }

    pub fn feed_for_breeding(&mut self, points: u8) {
        self.food_points = self.food_points.saturating_add(points);
    }

    pub fn can_breed(&mut self, available_beds: usize, current_villagers: usize) -> bool {
        if available_beds <= current_villagers || self.food_points < 12 {
            return false;
        }
        self.food_points -= 12;
        true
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
        discounted.buy_count = offer
            .buy_count
            .saturating_sub(discount)
            .saturating_sub(self.cured_discount)
            .max(1);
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

fn encode_varuint32_trade(mut v: u32, out: &mut Vec<u8>) {
    loop {
        let b = (v & 0x7F) as u8;
        v >>= 7;
        if v == 0 {
            out.push(b);
            break;
        }
        out.push(b | 0x80);
    }
}

fn encode_zigzag32_trade(v: i32, out: &mut Vec<u8>) {
    let zz = ((v << 1) ^ (v >> 31)) as u32;
    encode_varuint32_trade(zz, out);
}

fn encode_zigzag64_trade(v: i64, out: &mut Vec<u8>) {
    let zz = ((v << 1) ^ (v >> 63)) as u64;
    let mut u = zz;
    loop {
        let b = (u & 0x7F) as u8;
        u >>= 7;
        if u == 0 {
            out.push(b);
            break;
        }
        out.push(b | 0x80);
    }
}

fn write_trade_str(s: &str, out: &mut Vec<u8>) {
    encode_varuint32_trade(s.len() as u32, out);
    out.extend_from_slice(s.as_bytes());
}

/// Construye el paquete Bedrock `UpdateTrade (0x50)` para abrir la UI nativa de intercambio.
#[allow(clippy::too_many_arguments)]
pub fn build_v2225_update_trade_bytes(
    trader_unique_id: i64,
    player_unique_id: i64,
    window_id: u8,
    profession: VillagerProfession,
    level: VillagerLevel,
    offers: &[TradeOffer],
    cured_discount: u16,
) -> Bytes {
    let mut out = Vec::with_capacity(96);
    encode_varuint32_trade(0x50, &mut out);
    out.push(window_id);
    out.push(15); // WindowType::Trading
    encode_zigzag32_trade(offers.len() as i32, &mut out);
    encode_zigzag32_trade(level as i32, &mut out);
    encode_zigzag64_trade(trader_unique_id, &mut out);
    encode_zigzag64_trade(player_unique_id, &mut out);
    write_trade_str(profession.display_name(), &mut out);
    out.push(1); // is_v2_trading = true
    out.push(1); // is_economy_trading = true
    encode_varuint32_trade(offers.len() as u32, &mut out);
    for o in offers {
        encode_zigzag32_trade(o.buy_id, &mut out);
        encode_zigzag32_trade(
            i32::from(o.buy_count.saturating_sub(cured_discount).max(1)),
            &mut out,
        );
        encode_zigzag32_trade(o.sell_id, &mut out);
        encode_zigzag32_trade(i32::from(o.sell_count), &mut out);
        encode_varuint32_trade(o.uses, &mut out);
        encode_varuint32_trade(o.max_uses, &mut out);
    }
    Bytes::from(out)
}

/// Sesiones de comercio aisladas por `(jugador, entidad_aldeano)` sin singleton global compartido.
#[derive(Default, Debug)]
pub struct VillagerTradeRegistry {
    sessions: HashMap<(SocketAddr, u64), VillagerMerchant>,
}

impl VillagerTradeRegistry {
    pub fn new() -> Self {
        Self {
            sessions: HashMap::new(),
        }
    }

    pub fn session_mut(&mut self, player: SocketAddr, villager_id: u64) -> &mut VillagerMerchant {
        self.sessions.entry((player, villager_id)).or_default()
    }

    pub fn remove_player(&mut self, player: SocketAddr) {
        self.sessions.retain(|&(addr, _), _| addr != player);
    }

    pub fn restock_all_if_due(&mut self, world_day: u64) {
        for m in self.sessions.values_mut() {
            let _ = m.restock_if_due(world_day);
        }
    }

    pub fn iter_values(&self) -> impl Iterator<Item = &VillagerMerchant> {
        self.sessions.values()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trade_validates_funds_and_max_uses() {
        let mut inv = PlayerInventory::default();
        let mut offers = vec![TradeOffer {
            buy_id: 406,
            buy_count: 2,
            sell_id: 261,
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
        inv.give_item(406, 5, 0);
        assert_eq!(
            execute_trade(&mut inv, &mut offers, 0),
            TradeResult::Success
        );
        assert_eq!(inv.slots[0].count, 3); // 5 - 2 = 3 esmeraldas
        assert_eq!(inv.slots[1].network_id, 261);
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
        inv.give_item(406, 200, 0); // Esmeraldas
        let mut villager = VillagerMerchant::new();
        villager.offers = vec![TradeOffer {
            buy_id: 406,
            buy_count: 1,
            sell_id: 261,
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

    #[test]
    fn villager_professions_schedules_curing_breeding_and_update_trade_work() {
        assert_eq!(
            VillagerProfession::from_workstation("minecraft:lectern"),
            Some(VillagerProfession::Librarian)
        );
        assert_eq!(
            VillagerScheduleActivity::activity_for_time(2000),
            VillagerScheduleActivity::Work
        );
        assert_eq!(
            VillagerScheduleActivity::activity_for_time(10000),
            VillagerScheduleActivity::GatherAtBell
        );
        assert_eq!(
            VillagerScheduleActivity::activity_for_time(15000),
            VillagerScheduleActivity::Sleep
        );

        let mut vm = VillagerMerchant::new();
        vm.set_profession(VillagerProfession::Librarian, Some((4, 64, 4)));
        assert!(vm.cure_zombie_villager(true, true));
        assert_eq!(vm.cured_discount, 5);
        vm.feed_for_breeding(12);
        assert!(vm.can_breed(4, 2));
        assert!(!vm.can_breed(4, 2));

        let pkt = build_v2225_update_trade_bytes(
            100,
            1,
            2,
            vm.profession,
            vm.level,
            &vm.offers,
            vm.cured_discount,
        );
        assert!(!pkt.is_empty());
        assert_eq!(pkt[0], 0x50);
    }
}
