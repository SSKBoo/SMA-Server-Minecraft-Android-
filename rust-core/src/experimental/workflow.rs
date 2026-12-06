use crate::config::{HardwareProfile, HardwareTier};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Write;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemEnvelope {
    pub id: String,
    pub payload_json: String,
    #[serde(default)]
    pub paired_from: Option<(String, usize)>,
    #[serde(default)]
    pub blob_hash: Option<String>,
}

impl ItemEnvelope {
    pub fn new(id: impl Into<String>, payload_json: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            payload_json: payload_json.into(),
            paired_from: None,
            blob_hash: None,
        }
    }

    pub fn with_lineage(mut self, source_id: impl Into<String>, item_idx: usize) -> Self {
        self.paired_from = Some((source_id.into(), item_idx));
        self
    }

    /// Almacena un blob en CAS (`experimental_worlds/<id>/cas/<sha256>`) y fija `blob_hash`.
    pub fn attach_cas_blob(
        &mut self,
        exp_world_dir: &Path,
        bytes: &[u8],
    ) -> std::io::Result<String> {
        let mut hasher = Sha256::new();
        hasher.update(bytes);
        let digest = hasher.finalize();
        let hex: String = digest.iter().map(|b| format!("{:02x}", b)).collect();
        let cas_dir = exp_world_dir.join("cas");
        std::fs::create_dir_all(&cas_dir)?;
        let cas_path = cas_dir.join(&hex);
        if !cas_path.exists() {
            let tmp = cas_dir.join(format!("{}.tmp", hex));
            {
                let mut f = std::fs::File::create(&tmp)?;
                f.write_all(bytes)?;
                f.sync_all()?;
            }
            std::fs::rename(&tmp, &cas_path)?;
        }
        self.blob_hash = Some(hex.clone());
        Ok(hex)
    }

    pub fn read_cas_blob(&self, exp_world_dir: &Path) -> Option<Vec<u8>> {
        let hash = self.blob_hash.as_deref()?;
        if !hash.chars().all(|c| c.is_ascii_hexdigit()) || hash.len() != 64 {
            return None;
        }
        std::fs::read(exp_world_dir.join("cas").join(hash)).ok()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum WfNodeKind {
    Trigger {
        name: String,
    },
    Condition {
        expr: String,
        expected: bool,
    },
    WaitPlanGate {
        plan_id: String,
        summary_json: String,
        approved: bool,
    },
    SubWorkflowStep {
        batch_size: usize,
        total_items: usize,
        cursor: usize,
        pinned_checkpoint: Option<String>,
    },
    ErrorWorkflow {
        retries: u8,
        max_retries: u8,
        last_error: Option<String>,
        safe_paused: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerrPlan {
    pub plan_id: String,
    pub action: String,
    pub args: String,
    pub affected_blocks: usize,
    pub affected_entities: usize,
    pub summary_json: String,
    pub approved: bool,
    pub cancelled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WalEntry {
    pub seq: u64,
    pub plan_id: String,
    pub action: String,
    pub state: String,
    pub cursor: usize,
    pub before_snapshot: String,
    pub after_snapshot: String,
    pub checksum: u32,
}

impl WalEntry {
    pub fn compute_checksum(
        seq: u64,
        plan_id: &str,
        action: &str,
        state: &str,
        cursor: usize,
        before_snapshot: &str,
        after_snapshot: &str,
    ) -> u32 {
        let mut h = crc32fast::Hasher::new();
        h.update(&seq.to_le_bytes());
        h.update(plan_id.as_bytes());
        h.update(action.as_bytes());
        h.update(state.as_bytes());
        h.update(&(cursor as u64).to_le_bytes());
        h.update(before_snapshot.as_bytes());
        h.update(after_snapshot.as_bytes());
        h.finalize()
    }

    pub fn is_valid(&self) -> bool {
        self.checksum
            == Self::compute_checksum(
                self.seq,
                &self.plan_id,
                &self.action,
                &self.state,
                self.cursor,
                &self.before_snapshot,
                &self.after_snapshot,
            )
    }
}

#[derive(Debug, Default)]
pub struct EventWal {
    next_seq: u64,
    entries: Vec<WalEntry>,
}

impl EventWal {
    #[allow(clippy::too_many_arguments)]
    pub fn append(
        &mut self,
        exp_world_dir: &Path,
        plan_id: &str,
        action: &str,
        state: &str,
        cursor: usize,
        before_snapshot: &str,
        after_snapshot: &str,
    ) -> std::io::Result<WalEntry> {
        self.next_seq = self.next_seq.saturating_add(1);
        let seq = self.next_seq;
        let checksum = WalEntry::compute_checksum(
            seq,
            plan_id,
            action,
            state,
            cursor,
            before_snapshot,
            after_snapshot,
        );
        let entry = WalEntry {
            seq,
            plan_id: plan_id.to_string(),
            action: action.to_string(),
            state: state.to_string(),
            cursor,
            before_snapshot: before_snapshot.to_string(),
            after_snapshot: after_snapshot.to_string(),
            checksum,
        };
        std::fs::create_dir_all(exp_world_dir)?;
        let wal_path = exp_world_dir.join("events.wal");
        let line = serde_json::to_string(&entry).map_err(std::io::Error::other)?;
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&wal_path)?;
        writeln!(file, "{}", line)?;
        file.sync_all()?;
        self.entries.push(entry.clone());
        Ok(entry)
    }

    pub fn load_verified(exp_world_dir: &Path) -> Self {
        let wal_path = exp_world_dir.join("events.wal");
        let Ok(raw) = std::fs::read_to_string(wal_path) else {
            return Self::default();
        };
        let mut entries = Vec::new();
        let mut max_seq = 0u64;
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(e) = serde_json::from_str::<WalEntry>(trimmed) {
                if e.is_valid() {
                    max_seq = max_seq.max(e.seq);
                    entries.push(e);
                }
            }
        }
        Self {
            next_seq: max_seq,
            entries,
        }
    }

    pub fn entries(&self) -> &[WalEntry] {
        &self.entries
    }

    pub fn last_committed_before_snapshot(&self) -> Option<(&str, &str)> {
        self.entries
            .iter()
            .rev()
            .find(|e| e.state == "StepCompleted" || e.state == "BatchDone")
            .map(|e| (e.plan_id.as_str(), e.before_snapshot.as_str()))
    }
}

/// Presupuesto de recursos acoplado a `HardwareTier`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResourceGuard {
    pub tier: HardwareTier,
    pub max_ops_per_tick: usize,
    pub tick_budget_us: u64,
}

impl ResourceGuard {
    pub fn from_profile(profile: HardwareProfile) -> Self {
        match profile.effective_tier {
            HardwareTier::Eco | HardwareTier::Auto => Self {
                tier: HardwareTier::Eco,
                max_ops_per_tick: 16,
                tick_budget_us: 1_500,
            },
            HardwareTier::Standard => Self {
                tier: HardwareTier::Standard,
                max_ops_per_tick: 64,
                tick_budget_us: 4_000,
            },
            HardwareTier::Full => Self {
                tier: HardwareTier::Full,
                max_ops_per_tick: 256,
                tick_budget_us: 8_000,
            },
        }
    }

    pub fn allow_ops(&self, remaining: usize, elapsed_us: u64) -> usize {
        if elapsed_us >= self.tick_budget_us {
            return 0;
        }
        remaining.min(self.max_ops_per_tick)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowInstance {
    pub plan_id: String,
    pub action: String,
    pub args: String,
    pub nodes: Vec<WfNodeKind>,
    pub completed: bool,
    pub safe_paused: bool,
    pub current_state_snapshot: String,
}

#[derive(Debug, Default)]
pub struct WorkflowEngine {
    next_plan_seq: u64,
    pub pending_plans: HashMap<String, TerrPlan>,
    pub active_workflows: Vec<WorkflowInstance>,
    pub wal: EventWal,
    pub last_world_snapshot: String,
}

impl WorkflowEngine {
    pub fn new() -> Self {
        Self {
            next_plan_seq: 0,
            pending_plans: HashMap::new(),
            active_workflows: Vec::new(),
            wal: EventWal::default(),
            last_world_snapshot: "clean".to_string(),
        }
    }

    pub fn load_wal(&mut self, exp_world_dir: &Path) {
        self.wal = EventWal::load_verified(exp_world_dir);
        self.next_plan_seq = self.wal.entries().len() as u64;
    }

    /// Observer de solo lectura (`Terr PlanGate`): genera un plan pendiente sin mutar el mundo.
    pub fn plan_action(&mut self, action: &str, args: &str) -> TerrPlan {
        self.next_plan_seq = self.next_plan_seq.saturating_add(1);
        let plan_id = format!("plan_{:04}", self.next_plan_seq);
        let (affected_blocks, affected_entities) = match action.trim().to_ascii_lowercase().as_str()
        {
            "terraform" | "fill" => (64usize, 0usize),
            "spawn_wave" | "event" => (4usize, 12usize),
            _ => (16usize, 2usize),
        };
        let summary_json = serde_json::json!({
            "plan_id": plan_id,
            "action": action.trim(),
            "args": args.trim(),
            "affected_blocks": affected_blocks,
            "affected_entities": affected_entities,
            "requires_confirm": true
        })
        .to_string();
        let plan = TerrPlan {
            plan_id: plan_id.clone(),
            action: action.trim().to_string(),
            args: args.trim().to_string(),
            affected_blocks,
            affected_entities,
            summary_json,
            approved: false,
            cancelled: false,
        };
        self.pending_plans.insert(plan_id, plan.clone());
        plan
    }

    pub fn confirm_plan(&mut self, exp_world_dir: &Path, plan_id: &str) -> Result<String, String> {
        let mut plan = self
            .pending_plans
            .remove(plan_id)
            .ok_or_else(|| format!("Plan '{}' no encontrado o ya procesado", plan_id))?;
        if plan.cancelled {
            return Err(format!("Plan '{}' fue cancelado", plan_id));
        }
        plan.approved = true;
        let total_items = (plan.affected_blocks + plan.affected_entities).max(1);
        let _ = self
            .wal
            .append(
                exp_world_dir,
                &plan.plan_id,
                &plan.action,
                "Confirmed",
                0,
                &self.last_world_snapshot,
                &plan.summary_json,
            )
            .map_err(|e| format!("Error escribiendo WAL: {}", e))?;

        let wf = WorkflowInstance {
            plan_id: plan.plan_id.clone(),
            action: plan.action.clone(),
            args: plan.args.clone(),
            nodes: vec![
                WfNodeKind::Trigger {
                    name: plan.action.clone(),
                },
                WfNodeKind::Condition {
                    expr: "is_experimental_world".to_string(),
                    expected: true,
                },
                WfNodeKind::WaitPlanGate {
                    plan_id: plan.plan_id.clone(),
                    summary_json: plan.summary_json,
                    approved: true,
                },
                WfNodeKind::SubWorkflowStep {
                    batch_size: 16,
                    total_items,
                    cursor: 0,
                    pinned_checkpoint: Some(format!("wal_seq_{}", self.wal.entries().len())),
                },
                WfNodeKind::ErrorWorkflow {
                    retries: 0,
                    max_retries: 2,
                    last_error: None,
                    safe_paused: false,
                },
            ],
            completed: false,
            safe_paused: false,
            current_state_snapshot: self.last_world_snapshot.clone(),
        };
        self.active_workflows.push(wf);
        Ok(format!(
            "Plan '{}' confirmado ({} elementos en cola wf-*).",
            plan.plan_id, total_items
        ))
    }

    pub fn cancel_plan(&mut self, exp_world_dir: &Path, plan_id: &str) -> Result<String, String> {
        let mut plan = self
            .pending_plans
            .remove(plan_id)
            .ok_or_else(|| format!("Plan '{}' no encontrado", plan_id))?;
        plan.cancelled = true;
        let _ = self.wal.append(
            exp_world_dir,
            &plan.plan_id,
            &plan.action,
            "Cancelled",
            0,
            &self.last_world_snapshot,
            "cancelled",
        );
        Ok(format!("Plan '{}' cancelado sin aplicar cambios.", plan_id))
    }

    pub fn rollback_last(&mut self, exp_world_dir: &Path) -> Result<String, String> {
        let Some((pid, before)) = self.wal.last_committed_before_snapshot() else {
            return Err("No hay operaciones experimentales confirmadas en el WAL".to_string());
        };
        let pid_owned = pid.to_string();
        let before_owned = before.to_string();
        self.last_world_snapshot = before_owned.clone();
        self.active_workflows.retain(|w| w.plan_id != pid_owned);
        let _ = self
            .wal
            .append(
                exp_world_dir,
                &pid_owned,
                "rollback",
                "RolledBack",
                0,
                &before_owned,
                &before_owned,
            )
            .map_err(|e| format!("Error registrando rollback en WAL: {}", e))?;
        Ok(format!(
            "Rollback completado para '{}' -> snapshot '{}'.",
            pid_owned, before_owned
        ))
    }

    /// Ejecuta una pasada acotada por `ResourceGuard` con data pinning en `SubWorkflowStep`.
    pub fn step_tick(
        &mut self,
        exp_world_dir: &Path,
        guard: ResourceGuard,
        elapsed_us: u64,
    ) -> usize {
        let mut ops_done = 0usize;
        for wf in &mut self.active_workflows {
            if wf.completed || wf.safe_paused {
                continue;
            }
            let Some(WfNodeKind::SubWorkflowStep {
                batch_size,
                total_items,
                cursor,
                pinned_checkpoint,
            }) = wf
                .nodes
                .iter_mut()
                .find(|n| matches!(n, WfNodeKind::SubWorkflowStep { .. }))
            else {
                continue;
            };
            let remaining = total_items.saturating_sub(*cursor);
            let allowed = guard
                .allow_ops(remaining, elapsed_us)
                .min((*batch_size).max(1));
            if allowed == 0 {
                continue;
            }
            let before = wf.current_state_snapshot.clone();
            *cursor += allowed;
            ops_done += allowed;
            let after = format!("{}:cursor={}", wf.action, *cursor);
            wf.current_state_snapshot = after.clone();
            self.last_world_snapshot = after.clone();
            let state_label = if *cursor >= *total_items {
                wf.completed = true;
                "StepCompleted"
            } else {
                "BatchDone"
            };
            if let Ok(entry) = self.wal.append(
                exp_world_dir,
                &wf.plan_id,
                &wf.action,
                state_label,
                *cursor,
                &before,
                &after,
            ) {
                *pinned_checkpoint = Some(format!("wal_seq_{}", entry.seq));
            }
            break;
        }
        ops_done
    }

    /// Simula un fallo en `ErrorWorkflow`: máximo 2 reintentos antes de escalar a pausa segura.
    pub fn record_workflow_error(&mut self, plan_id: &str, err_msg: &str) -> bool {
        for wf in &mut self.active_workflows {
            if wf.plan_id != plan_id {
                continue;
            }
            if let Some(WfNodeKind::ErrorWorkflow {
                retries,
                max_retries,
                last_error,
                safe_paused,
            }) = wf
                .nodes
                .iter_mut()
                .find(|n| matches!(n, WfNodeKind::ErrorWorkflow { .. }))
            {
                *retries = retries.saturating_add(1);
                *last_error = Some(err_msg.to_string());
                if *retries > *max_retries {
                    *safe_paused = true;
                    wf.safe_paused = true;
                    return true;
                }
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workflow_plangate_wal_cas_resource_guard_and_rollback_work() {
        let tmp = std::env::temp_dir().join(format!("bedrockdroid_wf_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        // CAS + lineage
        let mut env_item =
            ItemEnvelope::new("item_1", "{\"block\":\"stone\"}").with_lineage("src", 0);
        let hash = env_item.attach_cas_blob(&tmp, b"blob_payload_v1").unwrap();
        assert_eq!(hash.len(), 64);
        assert_eq!(
            env_item.read_cas_blob(&tmp).as_deref(),
            Some(b"blob_payload_v1".as_slice())
        );

        // PlanGate + WAL + ResourceGuard (Eco)
        let mut engine = WorkflowEngine::new();
        let plan = engine.plan_action("terraform", "10 64 10");
        assert!(!plan.approved);
        let msg = engine.confirm_plan(&tmp, &plan.plan_id).unwrap();
        assert!(msg.contains("confirmado"));

        let eco_guard = ResourceGuard::from_profile(HardwareTier::Eco.profile(3072, 4));
        assert_eq!(eco_guard.max_ops_per_tick, 16);

        // If tick budget exceeded, 0 ops run
        assert_eq!(engine.step_tick(&tmp, eco_guard, 2_000), 0);
        // Step through all 64 blocks in 16-op batches
        let mut total_ops = 0;
        for _ in 0..4 {
            total_ops += engine.step_tick(&tmp, eco_guard, 100);
        }
        assert_eq!(total_ops, 64);
        assert!(engine.active_workflows[0].completed);

        // Reload WAL and verify checksums
        let reloaded = EventWal::load_verified(&tmp);
        assert!(reloaded.entries().len() >= 5);
        assert!(reloaded.entries().iter().all(|e| e.is_valid()));

        // Rollback
        let rb = engine.rollback_last(&tmp).unwrap();
        assert!(rb.contains("Rollback completado"));

        // ErrorWorkflow max 2 retries -> safe_paused on 3rd error
        let p2 = engine.plan_action("event", "test");
        engine.confirm_plan(&tmp, &p2.plan_id).unwrap();
        assert!(!engine.record_workflow_error(&p2.plan_id, "err1"));
        assert!(!engine.record_workflow_error(&p2.plan_id, "err2"));
        assert!(engine.record_workflow_error(&p2.plan_id, "err3"));

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
