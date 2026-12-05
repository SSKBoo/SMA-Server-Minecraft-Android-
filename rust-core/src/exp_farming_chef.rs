//! Ola 38A — Pack Experimental `FarmingChef` (cultivos extra, fertilidad y estación de cocina).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtraCropKind {
    Tomato,
    Onion,
    ShallowRice,
    Corn,
    Strawberry,
    Grape,
    Garlic,
}

impl ExtraCropKind {
    pub fn max_stage(self) -> u8 {
        match self {
            Self::Corn | Self::Grape => 5,
            _ => 4,
        }
    }

    pub fn requires_shallow_water(self) -> bool {
        matches!(self, Self::ShallowRice)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DishKind {
    TomatoSoup,
    OnionStew,
    RiceBowl,
    StreetTaco,
    BerryJuice,
    HeartyPie,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DishRecipe {
    pub dish: DishKind,
    pub ingredients: &'static [(&'static str, u8)],
    pub hunger: u8,
    pub saturation: f32,
    pub comfort_secs: u16,
    pub cook_ticks: u16,
}

pub const CHEF_RECIPES: &[DishRecipe] = &[
    DishRecipe {
        dish: DishKind::TomatoSoup,
        ingredients: &[("tomato", 2), ("garlic", 1)],
        hunger: 7,
        saturation: 8.4,
        comfort_secs: 45,
        cook_ticks: 120,
    },
    DishRecipe {
        dish: DishKind::OnionStew,
        ingredients: &[("onion", 2), ("potato", 1)],
        hunger: 8,
        saturation: 9.6,
        comfort_secs: 60,
        cook_ticks: 140,
    },
    DishRecipe {
        dish: DishKind::RiceBowl,
        ingredients: &[("shallow_rice", 2)],
        hunger: 6,
        saturation: 7.2,
        comfort_secs: 30,
        cook_ticks: 100,
    },
    DishRecipe {
        dish: DishKind::StreetTaco,
        ingredients: &[("corn", 2), ("tomato", 1), ("onion", 1)],
        hunger: 9,
        saturation: 11.0,
        comfort_secs: 90,
        cook_ticks: 100,
    },
    DishRecipe {
        dish: DishKind::BerryJuice,
        ingredients: &[("strawberry", 2), ("grape", 1)],
        hunger: 4,
        saturation: 5.5,
        comfort_secs: 40,
        cook_ticks: 60,
    },
    DishRecipe {
        dish: DishKind::HeartyPie,
        ingredients: &[("strawberry", 2), ("corn", 1), ("sugar", 1)],
        hunger: 10,
        saturation: 12.0,
        comfort_secs: 120,
        cook_ticks: 160,
    },
];

/// Calcula el avance de crecimiento de un cultivo extra respetando agua/lluvia.
pub fn advance_extra_crop(
    enabled: bool,
    crop: ExtraCropKind,
    current_stage: u8,
    has_shallow_water: bool,
    hydrated_soil: bool,
    raining: bool,
) -> u8 {
    if !enabled {
        return current_stage;
    }
    if crop.requires_shallow_water() && !has_shallow_water {
        return current_stage;
    }
    let step: u8 = if hydrated_soil || raining { 1 } else { 0 };
    current_stage.saturating_add(step).min(crop.max_stage())
}

pub fn find_recipe(dish: DishKind) -> Option<&'static DishRecipe> {
    CHEF_RECIPES.iter().find(|r| r.dish == dish)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shallow_rice_requires_water_and_respects_toggle() {
        assert_eq!(
            advance_extra_crop(false, ExtraCropKind::Tomato, 0, false, true, true),
            0
        );
        assert_eq!(
            advance_extra_crop(true, ExtraCropKind::ShallowRice, 0, false, true, true),
            0
        );
        assert_eq!(
            advance_extra_crop(true, ExtraCropKind::ShallowRice, 0, true, true, false),
            1
        );
    }

    #[test]
    fn chef_recipes_are_balanced_and_resolvable() {
        let taco = find_recipe(DishKind::StreetTaco);
        assert!(taco.is_some());
        if let Some(r) = taco {
            assert_eq!(r.hunger, 9);
            assert!(r.comfort_secs <= 120);
        }
    }
}
