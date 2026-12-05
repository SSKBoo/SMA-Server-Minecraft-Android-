use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Season {
    Spring,
    Summer,
    Autumn,
    Winter,
}

impl Season {
    pub fn crop_growth_multiplier(self) -> f32 {
        match self {
            Self::Spring => 1.35,
            Self::Summer => 1.15,
            Self::Autumn => 1.0,
            Self::Winter => 0.45,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FactionState {
    pub name: String,
    pub prosperity: f32,
    pub home_pos: (i32, i32),
    pub active_patrol: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LivingWorldState {
    pub day: u64,
    pub season: Season,
    pub reputation: HashMap<String, i32>,
    pub factions: Vec<FactionState>,
    pub market_scarcity_factor: f32,
}

impl Default for LivingWorldState {
    fn default() -> Self {
        Self {
            day: 0,
            season: Season::Spring,
            reputation: HashMap::new(),
            factions: vec![
                FactionState {
                    name: "Aldea del Valle".to_string(),
                    prosperity: 1.0,
                    home_pos: (0, 0),
                    active_patrol: true,
                },
                FactionState {
                    name: "Mercaderes Errantes".to_string(),
                    prosperity: 0.85,
                    home_pos: (96, -64),
                    active_patrol: false,
                },
            ],
            market_scarcity_factor: 1.0,
        }
    }
}

impl LivingWorldState {
    pub fn on_day_advance(&mut self, world_day: u64) -> Option<String> {
        if world_day <= self.day {
            return None;
        }
        self.day = world_day;
        let next_season = match (world_day / 7) % 4 {
            0 => Season::Spring,
            1 => Season::Summer,
            2 => Season::Autumn,
            _ => Season::Winter,
        };
        let season_changed = next_season != self.season;
        self.season = next_season;

        // Migración determinista de caravanas y actualización de prosperidad según estación
        for (i, f) in self.factions.iter_mut().enumerate() {
            let delta = match self.season {
                Season::Spring | Season::Autumn => 0.04,
                Season::Summer => 0.02,
                Season::Winter => -0.05,
            };
            f.prosperity = (f.prosperity + delta).clamp(0.3, 2.0);
            if i == 1 {
                f.active_patrol = (world_day % 2 == 0);
                f.home_pos.0 = ((world_day as i32 * 37) % 240) - 120;
            }
        }
        self.market_scarcity_factor = match self.season {
            Season::Winter => 1.35,
            Season::Spring => 0.90,
            _ => 1.0,
        };

        if season_changed {
            Some(format!(
                "[Mundo Vivo] Día {} -> Nueva estación: {:?} (crecimiento cultivos x{:.2})",
                world_day,
                self.season,
                self.season.crop_growth_multiplier()
            ))
        } else {
            None
        }
    }

    pub fn adjust_reputation(&mut self, player: &str, delta: i32) -> i32 {
        let entry = self.reputation.entry(player.to_string()).or_insert(0);
        *entry = (*entry + delta).clamp(-100, 100);
        *entry
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn living_world_rotates_seasons_caravans_and_reputation() {
        let mut lw = LivingWorldState::default();
        assert_eq!(lw.season, Season::Spring);
        let msg = lw
            .on_day_advance(7)
            .expect("season should transition to Summer");
        assert!(msg.contains("Summer"));
        let msg_w = lw
            .on_day_advance(21)
            .expect("season should transition to Winter");
        assert!(msg_w.contains("Winter"));
        assert!(lw.market_scarcity_factor > 1.2);
        assert_eq!(lw.adjust_reputation("Steve", 25), 25);
    }
}
