use crate::item_catalog::*;
use std::collections::HashMap;

pub const MAX_BOBBERS: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatchCategory {
    Fish,
    Treasure,
    Junk,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FishingCatch {
    pub network_id: i32,
    pub count: u16,
    pub xp: u32,
    pub category: CatchCategory,
}

#[derive(Debug, Clone)]
pub struct FishingBobber {
    pub id: u64,
    pub owner: String,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub ticks_until_bite: u16,
    pub bite_window_ticks: u16,
    pub lure_level: u8,
    pub luck_level: u8,
}

#[derive(Debug, Default)]
pub struct FishingWorld {
    next_id: u64,
    bobbers: HashMap<String, FishingBobber>,
}

impl FishingWorld {
    pub fn new() -> Self {
        Self {
            next_id: 50_000,
            bobbers: HashMap::new(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn cast(
        &mut self,
        owner: &str,
        x: f32,
        y: f32,
        z: f32,
        lure_level: u8,
        luck_level: u8,
        roll: u32,
    ) -> u64 {
        if self.bobbers.len() >= MAX_BOBBERS && !self.bobbers.contains_key(owner) {
            if let Some(oldest_key) = self.bobbers.keys().next().cloned() {
                self.bobbers.remove(&oldest_key);
            }
        }
        let id = self.next_id.max(50_000);
        self.next_id = id.saturating_add(1);
        let base_wait = 100 + (roll % 501) as u16;
        let lure_reduction = u16::from(lure_level.min(3)) * 100;
        let wait = base_wait.saturating_sub(lure_reduction).max(20);
        self.bobbers.insert(
            owner.to_string(),
            FishingBobber {
                id,
                owner: owner.to_string(),
                x,
                y,
                z,
                ticks_until_bite: wait,
                bite_window_ticks: 0,
                lure_level: lure_level.min(3),
                luck_level: luck_level.min(3),
            },
        );
        id
    }

    pub fn get(&self, owner: &str) -> Option<&FishingBobber> {
        self.bobbers.get(owner)
    }

    /// Avanza 1 tick (20 TPS) todos los anzuelos; devuelve `(bobber_id, owner)` cuando empieza a picar.
    pub fn step(&mut self) -> Vec<(u64, String)> {
        let mut bites = Vec::new();
        for b in self.bobbers.values_mut() {
            if b.ticks_until_bite > 0 {
                b.ticks_until_bite -= 1;
                if b.ticks_until_bite == 0 {
                    b.bite_window_ticks = 40;
                    bites.push((b.id, b.owner.clone()));
                }
            } else if b.bite_window_ticks > 0 {
                b.bite_window_ticks -= 1;
            }
        }
        bites
    }

    pub fn reel_in(&mut self, owner: &str, roll: u32) -> Option<FishingCatch> {
        let bobber = self.bobbers.remove(owner)?;
        if bobber.bite_window_ticks == 0 {
            return None;
        }
        let pct = roll % 100;
        let treasure_pct = 5 + u32::from(bobber.luck_level) * 2;
        let junk_pct = 10u32.saturating_sub(u32::from(bobber.luck_level) * 2);
        let xp = 1 + (roll % 6);

        if pct < treasure_pct {
            let treasure = [
                ITEM_ENCHANTED_BOOK,
                ITEM_NAME_TAG,
                ITEM_SADDLE,
                ITEM_BOW,
                ITEM_NAUTILUS_SHELL,
            ];
            let item = treasure[(roll as usize) % treasure.len()];
            Some(FishingCatch {
                network_id: item,
                count: 1,
                xp,
                category: CatchCategory::Treasure,
            })
        } else if pct < treasure_pct + junk_pct {
            let junk = [ITEM_LEATHER_BOOTS, ITEM_BOWL, ITEM_STICK, ITEM_WATERLILY];
            let item = junk[(roll as usize) % junk.len()];
            Some(FishingCatch {
                network_id: item,
                count: 1,
                xp,
                category: CatchCategory::Junk,
            })
        } else {
            let fish = [ITEM_COD, ITEM_SALMON, ITEM_TROPICAL_FISH, ITEM_PUFFERFISH];
            let item = fish[(roll as usize) % fish.len()];
            Some(FishingCatch {
                network_id: item,
                count: 1,
                xp,
                category: CatchCategory::Fish,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lure_reduces_wait_and_luck_increases_treasure() {
        let mut fw = FishingWorld::new();
        fw.cast("Steve", 0.0, 62.0, 0.0, 0, 0, 200);
        let wait0 = fw.get("Steve").unwrap().ticks_until_bite;
        fw.cast("Steve", 0.0, 62.0, 0.0, 3, 3, 200);
        let wait3 = fw.get("Steve").unwrap().ticks_until_bite;
        assert!(wait3 < wait0);

        for _ in 0..wait3 {
            let _ = fw.step();
        }
        // roll % 100 == 8 < 5 + 3*2 = 11 -> Treasure
        let catch = fw.reel_in("Steve", 108).expect("captura válida");
        assert_eq!(catch.category, CatchCategory::Treasure);
        assert!(catch.xp >= 1);
    }
}
