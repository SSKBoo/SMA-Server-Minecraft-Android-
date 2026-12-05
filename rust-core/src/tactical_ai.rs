use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BtStatus {
    Success,
    Failure,
    Running,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TacticalAction {
    AdvanceDirect,
    FlankLeft,
    FlankRight,
    RangedSuppress,
    HoldShieldWall,
    RetreatAndRegroup,
}

#[derive(Debug, Clone)]
pub struct TacticalUnitContext {
    pub runtime_id: u64,
    pub hp_ratio: f32,
    pub dist_to_target: f32,
    pub nearby_allies: usize,
    pub has_ranged: bool,
    pub target_blocking: bool,
}

/// Árbol de comportamiento clásico (Selector / Sequence / Condition / Action) 100% determinista (0 IA).
pub enum BehaviorNode {
    Sequence(Vec<BehaviorNode>),
    Selector(Vec<BehaviorNode>),
    Condition(fn(&TacticalUnitContext) -> bool),
    Action(TacticalAction),
}

impl BehaviorNode {
    pub fn evaluate(&self, ctx: &TacticalUnitContext) -> (BtStatus, Option<TacticalAction>) {
        match self {
            Self::Condition(pred) => {
                if pred(ctx) {
                    (BtStatus::Success, None)
                } else {
                    (BtStatus::Failure, None)
                }
            }
            Self::Action(act) => (BtStatus::Success, Some(*act)),
            Self::Sequence(children) => {
                let mut picked = None;
                for c in children {
                    let (st, act) = c.evaluate(ctx);
                    if act.is_some() {
                        picked = act;
                    }
                    if st == BtStatus::Failure {
                        return (BtStatus::Failure, None);
                    }
                }
                (BtStatus::Success, picked)
            }
            Self::Selector(children) => {
                for c in children {
                    let (st, act) = c.evaluate(ctx);
                    if st != BtStatus::Failure {
                        return (st, act);
                    }
                }
                (BtStatus::Failure, None)
            }
        }
    }
}

pub fn default_squad_behavior_tree() -> BehaviorNode {
    BehaviorNode::Selector(vec![
        // 1) Retirada si vida < 22% y hay aliados cubriendo
        BehaviorNode::Sequence(vec![
            BehaviorNode::Condition(|c| c.hp_ratio < 0.22 && c.nearby_allies > 0),
            BehaviorNode::Action(TacticalAction::RetreatAndRegroup),
        ]),
        // 2) Flanquear si el objetivo está bloqueando con escudo
        BehaviorNode::Sequence(vec![
            BehaviorNode::Condition(|c| c.target_blocking && c.dist_to_target < 6.0),
            BehaviorNode::Action(TacticalAction::FlankLeft),
        ]),
        // 3) Fuego de supresión si tiene ataque a distancia y está entre 6 y 20 bloques
        BehaviorNode::Sequence(vec![
            BehaviorNode::Condition(|c| c.has_ranged && c.dist_to_target >= 6.0),
            BehaviorNode::Action(TacticalAction::RangedSuppress),
        ]),
        // 4) Avance directo
        BehaviorNode::Action(TacticalAction::AdvanceDirect),
    ])
}

/// Puntúa acciones tácticas mediante curvas de utilidad combinadas con asignación de escuadrón.
pub fn score_tactical_utilities(ctx: &TacticalUnitContext) -> Vec<(TacticalAction, f32)> {
    let retreat_u = if ctx.hp_ratio < 0.25 {
        0.92 * (1.0 - ctx.hp_ratio) + if ctx.nearby_allies > 0 { 0.12 } else { 0.0 }
    } else {
        0.05
    };
    let ranged_u = if ctx.has_ranged {
        ((ctx.dist_to_target - 4.0) / 14.0).clamp(0.1, 0.95)
    } else {
        0.0
    };
    let flank_bonus = if ctx.target_blocking || ctx.nearby_allies >= 1 {
        0.78
    } else {
        0.35
    };
    let shield_wall_u = if ctx.nearby_allies >= 2 && ctx.dist_to_target <= 6.5 {
        0.72
    } else {
        0.2
    };
    let direct_u = if ctx.dist_to_target < 6.0 && !ctx.target_blocking {
        0.82
    } else {
        0.40
    };

    let mut scores = vec![
        (TacticalAction::RetreatAndRegroup, retreat_u),
        (TacticalAction::RangedSuppress, ranged_u),
        (
            TacticalAction::FlankLeft,
            flank_bonus * (if (ctx.runtime_id % 2 == 0) { 1.0 } else { 0.85 }),
        ),
        (
            TacticalAction::FlankRight,
            flank_bonus
                * (if !(ctx.runtime_id % 2 == 0) {
                    1.0
                } else {
                    0.85
                }),
        ),
        (TacticalAction::HoldShieldWall, shield_wall_u),
        (TacticalAction::AdvanceDirect, direct_u),
    ];
    scores.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    scores
}

#[derive(Debug, Default)]
pub struct TacticalSquadCoordinator {
    pub unit_roles: HashMap<u64, TacticalAction>,
}

impl TacticalSquadCoordinator {
    /// Calcula vector de dirección táctica `(dx, dz)` normalizado en base al árbol BT + Utility AI.
    pub fn decide_unit_vector(
        &mut self,
        ctx: &TacticalUnitContext,
        ux: f32,
        uz: f32,
        tx: f32,
        tz: f32,
    ) -> (TacticalAction, f32, f32) {
        let bt = default_squad_behavior_tree();
        let (_, bt_act) = bt.evaluate(ctx);
        let utils = score_tactical_utilities(ctx);
        let best = utils
            .first()
            .map(|(a, s)| if *s >= 0.80 { *a } else { bt_act.unwrap_or(*a) })
            .or(bt_act)
            .unwrap_or(TacticalAction::AdvanceDirect);
        self.unit_roles.insert(ctx.runtime_id, best);

        let rx = tx - ux;
        let rz = tz - uz;
        let len = (rx * rx + rz * rz).sqrt().max(0.001);
        let nx = rx / len;
        let nz = rz / len;
        // Perpendicular izquierda/derecha
        let lx = -nz;
        let lz = nx;

        match best {
            TacticalAction::AdvanceDirect => (best, nx, nz),
            TacticalAction::FlankLeft => (best, (nx * 0.45 + lx * 0.89), (nz * 0.45 + lz * 0.89)),
            TacticalAction::FlankRight => (best, (nx * 0.45 - lx * 0.89), (nz * 0.45 - lz * 0.89)),
            TacticalAction::RetreatAndRegroup => (best, -nx, -nz),
            TacticalAction::RangedSuppress | TacticalAction::HoldShieldWall => {
                if ctx.dist_to_target < 6.0 {
                    (best, -nx * 0.6, -nz * 0.6)
                } else {
                    (best, lx * 0.4, lz * 0.4)
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tactical_bt_and_utility_ai_coordinate_flanks_and_retreat() {
        let mut coord = TacticalSquadCoordinator::default();
        let low_hp = TacticalUnitContext {
            runtime_id: 1,
            hp_ratio: 0.15,
            dist_to_target: 4.0,
            nearby_allies: 2,
            has_ranged: false,
            target_blocking: false,
        };
        let (act1, vx, _vz) = coord.decide_unit_vector(&low_hp, 0.0, 0.0, 4.0, 0.0);
        assert_eq!(act1, TacticalAction::RetreatAndRegroup);
        assert!(vx < 0.0);

        let flanker_a = TacticalUnitContext {
            runtime_id: 2,
            hp_ratio: 1.0,
            dist_to_target: 4.5,
            nearby_allies: 1,
            has_ranged: false,
            target_blocking: true,
        };
        let flanker_b = TacticalUnitContext {
            runtime_id: 3,
            ..flanker_a.clone()
        };
        let (act_a, _, _) = coord.decide_unit_vector(&flanker_a, 0.0, 0.0, 4.5, 0.0);
        let (act_b, _, _) = coord.decide_unit_vector(&flanker_b, 0.0, 0.0, 4.5, 0.0);
        assert_eq!(act_a, TacticalAction::FlankLeft);
        assert_eq!(act_b, TacticalAction::FlankRight);
    }
}
