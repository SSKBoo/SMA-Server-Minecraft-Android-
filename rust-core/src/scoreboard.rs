use bytes::Bytes;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ObjectiveCriterion {
    Dummy,
    Deaths,
    PlayerKillCount,
    Health,
}

impl ObjectiveCriterion {
    pub fn from_str_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "dummy" => Some(Self::Dummy),
            "deaths" | "deathcount" => Some(Self::Deaths),
            "playerkillcount" | "player_kill_count" => Some(Self::PlayerKillCount),
            "health" => Some(Self::Health),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dummy => "dummy",
            Self::Deaths => "deaths",
            Self::PlayerKillCount => "playerKillCount",
            Self::Health => "health",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DisplaySlot {
    Sidebar,
    List,
    BelowName,
}

impl DisplaySlot {
    pub fn from_str_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "sidebar" => Some(Self::Sidebar),
            "list" => Some(Self::List),
            "belowname" => Some(Self::BelowName),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sidebar => "sidebar",
            Self::List => "list",
            Self::BelowName => "belowname",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ScoreObjective {
    pub name: String,
    pub display_name: String,
    pub criterion: ObjectiveCriterion,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ScoreboardState {
    #[serde(default)]
    pub objectives: HashMap<String, ScoreObjective>,
    #[serde(default)]
    pub display_slots: HashMap<DisplaySlot, String>,
    #[serde(default)]
    pub scores: HashMap<String, HashMap<String, i32>>,
}

impl ScoreboardState {
    pub fn add_objective(
        &mut self,
        name: &str,
        criterion: ObjectiveCriterion,
        display_name: &str,
    ) -> bool {
        if name.trim().is_empty() || self.objectives.contains_key(name) {
            return false;
        }
        self.objectives.insert(
            name.to_string(),
            ScoreObjective {
                name: name.to_string(),
                display_name: if display_name.is_empty() {
                    name.to_string()
                } else {
                    display_name.to_string()
                },
                criterion,
            },
        );
        true
    }

    pub fn remove_objective(&mut self, name: &str) -> bool {
        let removed = self.objectives.remove(name).is_some();
        self.scores.remove(name);
        self.display_slots.retain(|_, obj| obj != name);
        removed
    }

    pub fn set_display(&mut self, slot: DisplaySlot, objective: Option<&str>) -> bool {
        match objective {
            Some(obj) => {
                if !self.objectives.contains_key(obj) {
                    return false;
                }
                self.display_slots.insert(slot, obj.to_string());
                true
            }
            None => {
                self.display_slots.remove(&slot);
                true
            }
        }
    }

    pub fn set_score(&mut self, objective: &str, player: &str, value: i32) -> bool {
        if !self.objectives.contains_key(objective) {
            return false;
        }
        self.scores
            .entry(objective.to_string())
            .or_default()
            .insert(player.to_string(), value);
        true
    }

    pub fn add_score(&mut self, objective: &str, player: &str, delta: i32) -> Option<i32> {
        if !self.objectives.contains_key(objective) {
            return None;
        }
        let map = self.scores.entry(objective.to_string()).or_default();
        let entry = map.entry(player.to_string()).or_insert(0);
        *entry = entry.saturating_add(delta);
        Some(*entry)
    }

    pub fn get_score(&self, objective: &str, player: &str) -> i32 {
        self.scores
            .get(objective)
            .and_then(|m| m.get(player))
            .copied()
            .unwrap_or(0)
    }

    pub fn increment_criterion(&mut self, criterion: ObjectiveCriterion, player: &str, delta: i32) {
        let names: Vec<String> = self
            .objectives
            .values()
            .filter(|o| o.criterion == criterion)
            .map(|o| o.name.clone())
            .collect();
        for n in names {
            let _ = self.add_score(&n, player, delta);
        }
    }

    pub fn save_to_world_dir(&self, world_dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(world_dir)?;
        let path = world_dir.join("scoreboard.json");
        let json = serde_json::to_vec(self).map_err(std::io::Error::other)?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, &json)?;
        std::fs::rename(&tmp, &path)?;
        Ok(())
    }

    pub fn load_from_world_dir(&mut self, world_dir: &Path) -> bool {
        let path = world_dir.join("scoreboard.json");
        let Ok(bytes) = std::fs::read(path) else {
            return false;
        };
        let Ok(loaded) = serde_json::from_slice::<ScoreboardState>(&bytes) else {
            return false;
        };
        *self = loaded;
        true
    }

    pub fn execute_command(&mut self, args: &str) -> String {
        let parts: Vec<&str> = args.split_whitespace().collect();
        match parts.as_slice() {
            ["objectives", "add", name, crit, rest @ ..] => {
                let Some(c) = ObjectiveCriterion::from_str_name(crit) else {
                    return format!("Criterio inválido: {}", crit);
                };
                let disp = rest.join(" ");
                if self.add_objective(name, c, &disp) {
                    format!("Objetivo '{}' agregado ({})", name, c.as_str())
                } else {
                    format!("El objetivo '{}' ya existe", name)
                }
            }
            ["objectives", "remove", name] => {
                if self.remove_objective(name) {
                    format!("Objetivo '{}' eliminado", name)
                } else {
                    format!("Objetivo '{}' no encontrado", name)
                }
            }
            ["objectives", "setdisplay", slot, obj] => {
                let Some(s) = DisplaySlot::from_str_name(slot) else {
                    return format!("Slot inválido: {}", slot);
                };
                if self.set_display(s, Some(obj)) {
                    format!("Mostrando '{}' en {}", obj, s.as_str())
                } else {
                    format!("Objetivo '{}' no existe", obj)
                }
            }
            ["players", "set", player, obj, val] => {
                let Ok(v) = val.parse::<i32>() else {
                    return "Puntaje inválido".to_string();
                };
                if self.set_score(obj, player, v) {
                    format!("{} [{}] = {}", player, obj, v)
                } else {
                    format!("Objetivo '{}' no existe", obj)
                }
            }
            ["players", "add", player, obj, val] => {
                let Ok(v) = val.parse::<i32>() else {
                    return "Delta inválido".to_string();
                };
                match self.add_score(obj, player, v) {
                    Some(nv) => format!("{} [{}] = {}", player, obj, nv),
                    None => format!("Objetivo '{}' no existe", obj),
                }
            }
            _ => "Uso: /scoreboard <objectives|players> ...".to_string(),
        }
    }
}

fn encode_varuint32(mut v: u32, out: &mut Vec<u8>) {
    loop {
        if (v & !0x7f) == 0 {
            out.push(v as u8);
            return;
        }
        out.push(((v & 0x7f) | 0x80) as u8);
        v >>= 7;
    }
}

fn write_str(out: &mut Vec<u8>, s: &str) {
    encode_varuint32(s.len() as u32, out);
    out.extend_from_slice(s.as_bytes());
}

/// `RemoveObjective (0x6a)`
pub fn build_v2225_remove_objective_bytes(objective: &str) -> Bytes {
    let mut raw = Vec::with_capacity(16 + objective.len());
    encode_varuint32(0x6a, &mut raw);
    write_str(&mut raw, objective);
    Bytes::from(raw)
}

/// `SetDisplayObjective (0x6b)`
pub fn build_v2225_set_display_objective_bytes(
    slot: DisplaySlot,
    objective: &str,
    display_name: &str,
    criterion: ObjectiveCriterion,
) -> Bytes {
    let mut raw = Vec::with_capacity(64);
    encode_varuint32(0x6b, &mut raw);
    write_str(&mut raw, slot.as_str());
    write_str(&mut raw, objective);
    write_str(&mut raw, display_name);
    write_str(&mut raw, criterion.as_str());
    raw.push(0); // sort order: ascending
    Bytes::from(raw)
}

/// `SetScore (0x6c)`
pub fn build_v2225_set_score_bytes(objective: &str, entries: &[(&str, i32)]) -> Bytes {
    let mut raw = Vec::with_capacity(32 + entries.len() * 24);
    encode_varuint32(0x6c, &mut raw);
    raw.push(0); // action = Change
    encode_varuint32(entries.len() as u32, &mut raw);
    for (idx, &(player, score)) in entries.iter().enumerate() {
        let id = (idx as i64) + 1;
        encode_varuint32(((id << 1) ^ (id >> 63)) as u32, &mut raw);
        write_str(&mut raw, objective);
        raw.extend_from_slice(&score.to_le_bytes());
        raw.push(3); // FakePlayer / custom name
        write_str(&mut raw, player);
    }
    Bytes::from(raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scoreboard_objectives_scores_packets_and_persistence_work() {
        let mut sb = ScoreboardState::default();
        assert!(sb
            .execute_command("objectives add kills playerKillCount Asesinatos")
            .contains("agregado"));
        assert!(sb
            .execute_command("objectives setdisplay sidebar kills")
            .contains("Mostrando"));
        assert!(sb
            .execute_command("players add Steve kills 3")
            .contains("= 3"));
        assert_eq!(sb.get_score("kills", "Steve"), 3);

        let p_disp = build_v2225_set_display_objective_bytes(
            DisplaySlot::Sidebar,
            "kills",
            "Asesinatos",
            ObjectiveCriterion::PlayerKillCount,
        );
        assert_eq!(p_disp[0], 0x6b);
        let p_score = build_v2225_set_score_bytes("kills", &[("Steve", 3)]);
        assert_eq!(p_score[0], 0x6c);
        let p_rem = build_v2225_remove_objective_bytes("kills");
        assert_eq!(p_rem[0], 0x6a);

        let tmp = std::env::temp_dir().join("bedrockdroid_test_scoreboard_ola29");
        let _ = std::fs::remove_dir_all(&tmp);
        sb.save_to_world_dir(&tmp).expect("save scoreboard");
        let mut sb2 = ScoreboardState::default();
        assert!(sb2.load_from_world_dir(&tmp));
        assert_eq!(sb2.get_score("kills", "Steve"), 3);
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
