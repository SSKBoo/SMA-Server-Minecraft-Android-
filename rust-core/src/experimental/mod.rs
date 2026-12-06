pub mod asset_catalog;
pub mod bench_arena;
pub mod chat_bridge;
pub mod guard;
pub mod packs;
pub mod workflow;

use crate::config::HardwareProfile;
use chat_bridge::{format_bilingual, CicadaEvent, ConsentStore, Lang};
use guard::{HibernationController, ThermalTpsGuard, VestaFilter};
use std::path::{Component, Path, PathBuf};
use workflow::{ResourceGuard, WorkflowEngine};

/// Validación fail-closed anti-path-traversal para IDs de mundos experimentales.
pub fn validate_world_id(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("world_id experimental vacío".to_string());
    }
    let p = Path::new(trimmed);
    let mut comps = p.components();
    match (comps.next(), comps.next()) {
        (Some(Component::Normal(s)), None) => {
            let name = s.to_string_lossy();
            if name.contains('/')
                || name.contains('\\')
                || name.contains(':')
                || name == ".."
                || name == "."
            {
                return Err(format!("world_id experimental inválido: {}", raw));
            }
            let clean: String = name
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            if clean.is_empty() {
                Err("world_id experimental inválido".to_string())
            } else {
                Ok(clean)
            }
        }
        _ => Err(format!(
            "Path traversal prohibido en world_id experimental: {}",
            raw
        )),
    }
}

/// Resuelve exclusivamente bajo `<world_base>/experimental_worlds/<world_id>/` (nunca toca `worlds/`).
pub fn experimental_world_dir(world_base: &str, world_id: &str) -> Result<PathBuf, String> {
    let safe_id = validate_world_id(world_id)?;
    Ok(PathBuf::from(world_base)
        .join("experimental_worlds")
        .join(safe_id))
}

/// Crea un mundo aislado dentro de `experimental_worlds/<world_id>/`.
pub fn create_experimental_world(world_base: &str, world_id: &str) -> Result<PathBuf, String> {
    let dir = experimental_world_dir(world_base, world_id)?;
    std::fs::create_dir_all(dir.join("db")).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(dir.join("cas")).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(dir.join("consent")).map_err(|e| e.to_string())?;
    let meta = serde_json::json!({
        "experimental": true,
        "world_id": validate_world_id(world_id)?,
    });
    let bytes = serde_json::to_vec_pretty(&meta).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("experimental_meta.json"), bytes).map_err(|e| e.to_string())?;
    Ok(dir)
}

/// Guard explícito: solo devuelve `true` si el mundo existe en `experimental_worlds/<world_id>/experimental_meta.json`.
pub fn is_experimental_world(world_base: &str, world_id: &str) -> bool {
    let Ok(dir) = experimental_world_dir(world_base, world_id) else {
        return false;
    };
    dir.join("experimental_meta.json").is_file()
}

#[derive(Debug, Default)]
pub struct ExperimentalLab {
    pub workflow: WorkflowEngine,
    pub hibernation: HibernationController,
    pub thermal_guard: ThermalTpsGuard,
    pub vesta: VestaFilter,
    pub consent: ConsentStore,
    pub creative_packs: packs::CreativePacksRegistry,
    pub loaded_world: Option<String>,
}

impl ExperimentalLab {
    pub fn ensure_loaded(&mut self, world_base: &str, world_id: &str) -> Result<PathBuf, String> {
        if !is_experimental_world(world_base, world_id) {
            return Err(
                "Rechazado: el mundo activo es Vanilla (no pertenece a experimental_worlds/)"
                    .to_string(),
            );
        }
        let dir = experimental_world_dir(world_base, world_id)?;
        if self.loaded_world.as_deref() != Some(world_id) {
            self.workflow.load_wal(&dir);
            self.creative_packs = packs::CreativePacksRegistry::load_from_world_dir(&dir);
            self.loaded_world = Some(world_id.to_string());
        }
        Ok(dir)
    }

    pub fn ensure_or_create_exp_dir(
        &mut self,
        world_base: &str,
        world_id: &str,
    ) -> Result<PathBuf, String> {
        let wid = if world_id.trim().is_empty() {
            "LabDefault"
        } else {
            world_id.trim()
        };
        if !is_experimental_world(world_base, wid) {
            let _ = create_experimental_world(world_base, wid)?;
        }
        self.ensure_loaded(world_base, wid)
    }

    pub fn dispatch_lab_command(
        &mut self,
        world_base: &str,
        world_id: &str,
        op_level: u8,
        args_str: &str,
        hw_profile: HardwareProfile,
        lang: Lang,
    ) -> String {
        if op_level < 2 {
            return "Permiso denegado: /lab requiere nivel OP >= 2 en ops.json.".to_string();
        }
        let exp_dir = match self.ensure_loaded(world_base, world_id) {
            Ok(d) => d,
            Err(e) => return e,
        };
        let guard = ResourceGuard::from_profile(hw_profile);
        let parts: Vec<&str> = args_str.split_whitespace().collect();
        let sub = parts.first().copied().unwrap_or("status");

        match sub.to_ascii_lowercase().as_str() {
            "status" => serde_json::json!({
                "experimental_isolation": true,
                "world_id": world_id,
                "hardware_tier": guard.tier.as_str(),
                "max_ops_per_tick": guard.max_ops_per_tick,
                "tick_budget_us": guard.tick_budget_us,
                "hibernated": self.hibernation.is_hibernated(),
                "pending_plans": self.workflow.pending_plans.len(),
                "active_workflows": self.workflow.active_workflows.len(),
                "wal_entries": self.workflow.wal.entries().len(),
            })
            .to_string(),
            "plan" => {
                let action = parts.get(1).copied().unwrap_or("terraform");
                let rest = if parts.len() > 2 {
                    parts[2..].join(" ")
                } else {
                    String::new()
                };
                let clean_args = self.vesta.sanitize(&rest);
                let plan = self.workflow.plan_action(action, &clean_args);
                format_bilingual(lang, CicadaEvent::PlanCreated, &plan.summary_json)
            }
            "confirm" => {
                let pid = parts.get(1).copied().unwrap_or("");
                match self.workflow.confirm_plan(&exp_dir, pid) {
                    Ok(msg) => {
                        let _ = self.workflow.step_tick(&exp_dir, guard, 0);
                        format_bilingual(lang, CicadaEvent::PlanConfirmed, &msg)
                    }
                    Err(e) => e,
                }
            }
            "cancel" => {
                let pid = parts.get(1).copied().unwrap_or("");
                match self.workflow.cancel_plan(&exp_dir, pid) {
                    Ok(msg) => format_bilingual(lang, CicadaEvent::PlanCancelled, &msg),
                    Err(e) => e,
                }
            }
            "rollback" => match self.workflow.rollback_last(&exp_dir) {
                Ok(msg) => format_bilingual(lang, CicadaEvent::RollbackDone, &msg),
                Err(e) => e,
            },
            _ => "Uso: /lab <status|plan <accion> [args]|confirm <plan_id>|cancel <plan_id>|rollback>".to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::HardwareTier;

    #[test]
    fn lab_enforces_vanilla_isolation_op_level_and_plangate_lifecycle() {
        let tmp = std::env::temp_dir().join(format!("bedrockdroid_exp_mod_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let base_str = tmp.to_string_lossy().to_string();

        // Anti-path-traversal
        assert!(validate_world_id("../escape").is_err());
        assert!(validate_world_id("a/b").is_err());

        // Create Vanilla world and verify fail-closed rejection
        let _ = crate::storage::create_world_bundle(&base_str, "VanillaWorld", 123, 0).unwrap();
        assert!(!is_experimental_world(&base_str, "VanillaWorld"));

        let mut lab = ExperimentalLab::default();
        let hw = HardwareTier::Eco.profile(3072, 4);
        let vanilla_res =
            lab.dispatch_lab_command(&base_str, "VanillaWorld", 4, "status", hw, Lang::Es);
        assert!(vanilla_res.contains("Vanilla"));

        // Create Experimental world and verify op_level >= 2 guard
        let _exp_dir = create_experimental_world(&base_str, "LabAlpha").unwrap();
        assert!(is_experimental_world(&base_str, "LabAlpha"));
        assert!(!tmp.join("worlds/LabAlpha").exists());

        let denied = lab.dispatch_lab_command(&base_str, "LabAlpha", 1, "status", hw, Lang::Es);
        assert!(denied.contains("Permiso denegado"));

        // Plan -> Confirm -> Rollback
        let plan_out = lab.dispatch_lab_command(
            &base_str,
            "LabAlpha",
            2,
            "plan terraform 0 64 0",
            hw,
            Lang::Es,
        );
        assert!(plan_out.contains("plan_0001"));

        let conf_out =
            lab.dispatch_lab_command(&base_str, "LabAlpha", 2, "confirm plan_0001", hw, Lang::Es);
        assert!(conf_out.contains("aprobado"));

        let rb_out = lab.dispatch_lab_command(&base_str, "LabAlpha", 2, "rollback", hw, Lang::Es);
        assert!(rb_out.contains("Rollback completado"));

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
